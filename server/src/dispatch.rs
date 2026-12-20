use oxide_core::systems::combat::{CombatOutcome, CombatOutcomeKind};
use oxide_core::{Entity, Health, Inventory, World};
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::persistence::save_player_progress;
use crate::registry::ConnectionRegistry;

/// Process combat outcomes generated from `run_combat_pulse`.
/// Handles kill events (quest/faction progress, XP awards, looting) and sends output messages/prompts to involved players.
pub fn process_combat_pulse_results(
    world: &mut World,
    registry: &mut ConnectionRegistry,
    db: &Option<Arc<Mutex<oxide_data::Database>>>,
    outcomes: Vec<CombatOutcome>,
) {
    // Collect involved controlled entities before consuming outcomes
    let mut involved_players: Vec<Entity> = Vec::new();
    for o in &outcomes {
        if o.attacker_is_controlled && !involved_players.contains(&o.attacker) {
            involved_players.push(o.attacker);
        }
        let target_recipient = match &o.kind {
            CombatOutcomeKind::Killed {
                switched_original: Some(orig),
                ..
            } => Some(*orig),
            _ if o.target_is_controlled => Some(o.target),
            _ => None,
        };
        if let Some(t) = target_recipient {
            if !involved_players.contains(&t) {
                involved_players.push(t);
            }
        }
    }

    // Process kills (quest progress, faction standing, XP award, progress save)
    for outcome in &outcomes {
        if let CombatOutcomeKind::Killed {
            ref mob_template_id,
            ..
        } = &outcome.kind
        {
            if outcome.attacker_is_player {
                // Determine all conscious, non-dead players in the room to credit kill hooks and XP
                let players_to_award: Vec<Entity> =
                    oxide_core::eligible_group_members_in_room(world, outcome.attacker)
                        .into_iter()
                        .filter(|&ent| {
                            world
                                .query_one::<&oxide_core::Player>(ent)
                                .is_ok_and(|mut q| q.get().is_some())
                        })
                        .collect();

                if let Some(templates) = crate::get_templates() {
                    if let Some(ref mob_id) = mob_template_id {
                        for &player in &players_to_award {
                            let quest_msgs =
                                oxide_core::handle_kill_event(world, player, mob_id, &templates);
                            for msg in &quest_msgs {
                                if let Some(tx) = registry.sender(player) {
                                    let _ = tx.send(format!("{msg}\r\n").into_bytes());
                                }
                            }

                            let faction_msgs =
                                oxide_core::handle_faction_kill(world, player, mob_id, &templates);
                            for msg in &faction_msgs {
                                if let Some(tx) = registry.sender(player) {
                                    let _ = tx.send(format!("{msg}\r\n").into_bytes());
                                }
                            }
                        }
                    }
                }

                for player in players_to_award {
                    let msgs = crate::award_xp(world, player);
                    for msg in &msgs {
                        if let Some(tx) = registry.sender(player) {
                            let _ = tx.send(format!("{msg}\r\n").into_bytes());
                        }
                    }
                    let mut saved = false;
                    if let Some(ref db) = db {
                        if let Ok(db_guard) = db.try_lock() {
                            match save_player_progress(world, player, &db_guard) {
                                Ok(()) => {
                                    let _ = world.remove_one::<oxide_core::Dirty>(player);
                                    saved = true;
                                }
                                Err(e) => {
                                    tracing::error!(?player, error = %e, "Failed to save combat kill progress");
                                }
                            }
                        }
                    }
                    if !saved {
                        let _ = world.insert(player, (oxide_core::Dirty,));
                    }
                }
            }
        }
    }

    dispatch_combat_outcomes(registry, world, outcomes);

    // Send prompt to players involved in combat outcomes
    for entity in involved_players {
        crate::prompt::send_player_prompt(world, entity, registry);
    }
}

fn format_hit_verbs(attack_verb: Option<&oxide_core::AttackVerb>) -> (&str, &str, String, String) {
    match attack_verb {
        Some(v) => {
            let (self_inst, other_inst) = match &v.instrument {
                Some(inst) => (
                    format!(" with your {inst}"),
                    format!(" with {} {inst}", v.possessive),
                ),
                None => (String::new(), String::new()),
            };
            (
                v.verb_first.as_str(),
                v.verb_third.as_str(),
                self_inst,
                other_inst,
            )
        }
        None => ("hit", "hits", String::new(), String::new()),
    }
}

pub fn dispatch_combat_outcomes(
    registry: &mut ConnectionRegistry,
    world: &mut World,
    outcomes: Vec<CombatOutcome>,
) {
    for outcome in outcomes {
        let (verb_first, verb_third, self_inst, other_inst) =
            format_hit_verbs(outcome.attack_verb.as_ref());
        match outcome.kind {
            CombatOutcomeKind::Hit {
                damage,
                unconscious,
                is_crit,
                ..
            } => {
                if outcome.attacker_is_controlled {
                    if let Some(tx) = registry.sender(outcome.attacker) {
                        let line = if is_crit {
                            format!(
                                "CRITICAL HIT! You {verb_first} {}{self_inst} for {damage} damage!\r\n",
                                outcome.target_name
                            )
                        } else {
                            format!(
                                "You {verb_first} {}{self_inst} for {damage} damage.\r\n",
                                outcome.target_name
                            )
                        };
                        let _ = tx.send(line.into_bytes());
                    }
                }
                if outcome.target_is_controlled {
                    if let Some(tx) = registry.sender(outcome.target) {
                        let line = if is_crit {
                            format!(
                                "{} critically {verb_third} you{other_inst} for {damage} damage!\r\n",
                                outcome.attacker_name
                            )
                        } else {
                            format!(
                                "{} {verb_third} you{other_inst} for {damage} damage.\r\n",
                                outcome.attacker_name
                            )
                        };
                        let _ = tx.send(line.into_bytes());
                        if unconscious {
                            let mut msg = "You fall unconscious!\r\n".to_string();
                            let mut room_msg =
                                format!("{} falls unconscious!\r\n", outcome.target_name);
                            if let Ok(mut q) = world.query_one::<&Health>(outcome.target) {
                                if let Some(hp) = q.get() {
                                    if hp.is_incapacitated() {
                                        msg = "You are incapacitated and will slowly die, if not aided.\r\n".to_string();
                                        room_msg = format!("{} is incapacitated and will slowly die, if not aided.\r\n", outcome.target_name);
                                    } else if hp.is_mortally_wounded() {
                                        msg = "You are mortally wounded and will slowly die, if not aided.\r\n".to_string();
                                        room_msg = format!("{} is mortally wounded and will slowly die, if not aided.\r\n", outcome.target_name);
                                    }
                                }
                            }
                            let _ = tx.send(msg.into_bytes());

                            registry.broadcast_to_room_except(
                                world,
                                outcome.room,
                                &room_msg,
                                &[outcome.target],
                            );
                        }
                    }
                }
                let bystander_hit = if is_crit {
                    format!(
                        "{} critically {verb_third} {}{other_inst}!\r\n",
                        outcome.attacker_name, outcome.target_name
                    )
                } else {
                    format!(
                        "{} {verb_third} {}{other_inst}.\r\n",
                        outcome.attacker_name, outcome.target_name
                    )
                };
                registry.broadcast_to_room_except(
                    world,
                    outcome.room,
                    &bystander_hit,
                    &[outcome.attacker, outcome.target],
                );
            }
            CombatOutcomeKind::Miss => {
                if outcome.attacker_is_controlled {
                    if let Some(tx) = registry.sender(outcome.attacker) {
                        let _ =
                            tx.send(format!("You miss {}.\r\n", outcome.target_name).into_bytes());
                    }
                }
                if outcome.target_is_controlled {
                    if let Some(tx) = registry.sender(outcome.target) {
                        let _ = tx.send(
                            format!("{} misses you.\r\n", outcome.attacker_name).into_bytes(),
                        );
                    }
                }
            }
            CombatOutcomeKind::Killed {
                damage,
                xp_gained,
                corpse,
                mob_template_id,
                mob_level,
                is_crit,
                switched_original,
                ..
            } => {
                if outcome.attacker_is_controlled {
                    if let Some(tx) = registry.sender(outcome.attacker) {
                        let line = if is_crit {
                            format!(
                                "CRITICAL HIT! You {verb_first} {}{self_inst} for {damage} damage!\r\n",
                                outcome.target_name
                            )
                        } else {
                            format!(
                                "You {verb_first} {}{self_inst} for {damage} damage.\r\n",
                                outcome.target_name
                            )
                        };
                        let _ = tx.send(line.into_bytes());
                        let kill_line = if outcome.attacker_is_player {
                            format!(
                                "You kill {}! You gain {} experience.\r\n",
                                outcome.target_name, xp_gained
                            )
                        } else {
                            format!("You kill {}!\r\n", outcome.target_name)
                        };
                        let _ = tx.send(kill_line.into_bytes());
                    }
                }
                if outcome.target_is_controlled {
                    if let Some(tx) = registry.sender(outcome.target) {
                        let line = if is_crit {
                            format!(
                                "{} critically {verb_third} you{other_inst} for {damage} damage!\r\n",
                                outcome.attacker_name
                            )
                        } else {
                            format!(
                                "{} {verb_third} you{other_inst} for {damage} damage.\r\n",
                                outcome.attacker_name
                            )
                        };
                        let _ = tx.send(line.into_bytes());
                        if switched_original.is_some() {
                            let _ = tx.send(
                                b"Your possessed body has been slain! You return to your original form.\r\n"
                                    .to_vec(),
                            );
                        } else {
                            let _ = tx.send(
                                format!("You have been slain by {}!\r\n", outcome.attacker_name)
                                    .into_bytes(),
                            );
                            let _ =
                                tx.send(b"Alas, you are dead! You are a ghost now...\r\n".to_vec());
                        }
                    }
                }
                if let Some(orig) = switched_original {
                    registry.transfer_entity(outcome.target, orig);
                    registry.record_rebind(outcome.target, orig);
                }

                // Broadcast death to others in the room
                let room_msg = format!(
                    "{} has slain {}! {} is dead! R.I.P.\r\n",
                    outcome.attacker_name, outcome.target_name, outcome.target_name
                );
                registry.broadcast_to_room_except(
                    world,
                    outcome.room,
                    &room_msg,
                    &[outcome.attacker, outcome.target],
                );

                // Loot spawning for NPC kills
                if let Some(corpse_ent) = corpse {
                    if let Some(ref mob_tmpl_id) = mob_template_id {
                        if let Some(templates) = crate::get_templates() {
                            if let Some(mob_tmpl) = templates.get_mob(mob_tmpl_id) {
                                if !mob_tmpl.loot.entries.is_empty() {
                                    let spawns = oxide_core::systems::loot::roll_loot(
                                        &mob_tmpl.loot,
                                        mob_level,
                                        &templates,
                                    );
                                    for spawn in spawns {
                                        for _ in 0..spawn.count.max(1) {
                                            if let Some(item) =
                                                oxide_core::systems::loot::spawn_loot_item(
                                                    world, &spawn, &templates,
                                                )
                                            {
                                                // Add item to corpse's inventory
                                                if let Ok(mut q) =
                                                    world.query_one::<&mut Inventory>(corpse_ent)
                                                {
                                                    if let Some(inv) = q.get() {
                                                        inv.0.push(item);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            CombatOutcomeKind::FleeSuccess {
                dest,
                moved,
                direction,
            } => {
                if outcome.attacker_is_controlled {
                    if let Some(tx) = registry.sender(outcome.attacker) {
                        if moved {
                            let _ = tx.send("You flee from combat!\r\n".to_string().into_bytes());
                        } else {
                            let _ = tx.send(
                                "You flee from combat, but there is nowhere to go!\r\n"
                                    .to_string()
                                    .into_bytes(),
                            );
                        }
                    }
                }
                if outcome.target_is_controlled {
                    if let Some(tx) = registry.sender(outcome.target) {
                        let _ = tx.send(
                            format!("{} flees from combat!\r\n", outcome.attacker_name)
                                .into_bytes(),
                        );
                    }
                }
                if moved {
                    let leave_msg = match direction {
                        Some(dir) => {
                            format!("{} flees {}!\r\n", outcome.attacker_name, dir.long_name())
                        }
                        None => format!("{} flees!\r\n", outcome.attacker_name),
                    };
                    registry.broadcast_to_room_except(
                        world,
                        outcome.room,
                        &leave_msg,
                        &[outcome.attacker, outcome.target],
                    );
                    registry.broadcast_to_room(
                        world,
                        dest,
                        &format!(
                            "{} arrives, fleeing from combat!\r\n",
                            outcome.attacker_name
                        ),
                        Some(outcome.attacker),
                    );
                }
            }
            CombatOutcomeKind::FleeFail { attempts } => {
                if outcome.attacker_is_controlled {
                    if let Some(tx) = registry.sender(outcome.attacker) {
                        let _ = tx.send(
                            format!("You failed to flee! (Attempt {})\r\n", attempts).into_bytes(),
                        );
                    }
                }
                if outcome.target_is_controlled {
                    if let Some(tx) = registry.sender(outcome.target) {
                        let _ = tx.send(
                            format!("{} attempts to flee, but fails!\r\n", outcome.attacker_name)
                                .into_bytes(),
                        );
                    }
                }
                registry.broadcast_to_room_except(
                    world,
                    outcome.room,
                    &format!("{} tries to flee, but fails!\r\n", outcome.attacker_name),
                    &[outcome.attacker, outcome.target],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::templates::{
        FactionDef, MobTemplate, QuestDef, QuestObjective, QuestRewards, TemplateRegistry,
    };
    use oxide_core::{
        accept_quest, handle_group_accept, handle_group_invite, DamageType, DbId, Experience,
        FactionStanding, Health, Level, Name, Player, PlayerState, Position, QuestLog,
    };
    use std::collections::HashMap;

    #[test]
    fn test_combat_kill_shares_quest_faction_and_xp_with_group() {
        let _lock = crate::server::TEMPLATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::config::init(std::path::Path::new(""));

        let mut reg = TemplateRegistry::new();
        reg.factions.insert(
            "bandits".to_string(),
            FactionDef {
                id: "bandits".to_string(),
                name: "Bandits".to_string(),
                description: "Bandits".to_string(),
                starting_standing: 0,
                min_standing: -1000,
                max_standing: 1000,
                ranks: vec![],
                relationships: HashMap::new(),
                aggro_below: -500,
            },
        );
        let mut mob: MobTemplate = toml::from_str(
            r#"
id = "bandit"
name = "Bandit"
description = "A bandit."
short_desc = "a bandit"
level = 1
health = { current = 10, max = 10 }
faction = "bandits"
"#,
        )
        .unwrap();
        mob.faction = Some("bandits".to_string());
        reg.mobs.insert("bandit".to_string(), mob);
        reg.quests.insert(
            "bandit_hunt".to_string(),
            QuestDef {
                id: "bandit_hunt".to_string(),
                name: "Bandit Hunt".to_string(),
                description: "Hunt bandits.".to_string(),
                level_requirement: 1,
                repeatable: false,
                auto_complete: false,
                giver_npc: None,
                turn_in_npc: None,
                prerequisites: vec![],
                objectives: vec![QuestObjective::Kill {
                    mob: "bandit".to_string(),
                    count: 1,
                }],
                rewards: QuestRewards {
                    xp: 10,
                    gold: 0,
                    items: vec![],
                    faction: vec![],
                },
                scripts: None,
                params: HashMap::new(),
            },
        );

        let arc_reg = Arc::new(reg.clone());
        if let Some(lock) = crate::server::TEMPLATES.get() {
            let mut g = lock.write().unwrap_or_else(|e| e.into_inner());
            *g = arc_reg.clone();
        } else {
            let _ = crate::server::TEMPLATES.set(std::sync::RwLock::new(arc_reg.clone()));
        }

        let mut world = World::new();
        let _gm = oxide_core::systems::group::get_or_create_group_manager(&mut world);
        let room = world.spawn(());
        let killer = world.spawn((
            Position::new(room),
            Name::new("Killer"),
            Player::new(1),
            DbId(1),
            Level(1),
            Experience(0),
            Health::new(100),
            PlayerState::default(),
            QuestLog::new(),
            FactionStanding::new(),
        ));
        let mate = world.spawn((
            Position::new(room),
            Name::new("Mate"),
            Player::new(2),
            DbId(2),
            Level(1),
            Experience(1000),
            Health::new(100),
            PlayerState::default(),
            QuestLog::new(),
            FactionStanding::new(),
        ));

        accept_quest(&mut world, killer, "bandit_hunt", &reg).unwrap();
        accept_quest(&mut world, mate, "bandit_hunt", &reg).unwrap();
        handle_group_invite(&mut world, killer, "Mate").unwrap();
        handle_group_accept(&mut world, mate).unwrap();

        let mut registry = ConnectionRegistry::new();
        let (tx_k, _rx_k) = tokio::sync::mpsc::unbounded_channel();
        let (tx_m, mut rx_m) = tokio::sync::mpsc::unbounded_channel();
        registry.register(killer, tx_k);
        registry.register(mate, tx_m);

        let dummy_target = world.spawn(());
        let outcomes = vec![CombatOutcome {
            attacker: killer,
            target: dummy_target,
            room,
            attacker_name: "Killer".to_string(),
            target_name: "Bandit".to_string(),
            attacker_is_player: true,
            target_is_player: false,
            attacker_is_controlled: true,
            target_is_controlled: false,
            attack_verb: None,
            kind: CombatOutcomeKind::Killed {
                damage: 20,
                damage_type: DamageType::Slash,
                xp_gained: 50,
                corpse: None,
                mob_template_id: Some("bandit".to_string()),
                mob_level: 1,
                is_crit: false,
                switched_original: None,
            },
        }];

        process_combat_pulse_results(&mut world, &mut registry, &None, outcomes);

        // Both killer and group mate progressed kill quest, lost bandits faction standing, and mate leveled up
        assert!(
            world
                .query_one::<&QuestLog>(mate)
                .unwrap()
                .get()
                .unwrap()
                .active["bandit_hunt"]
                .objectives[0]
                .completed
        );
        assert_eq!(
            world
                .query_one::<&FactionStanding>(mate)
                .unwrap()
                .get()
                .unwrap()
                .standing("bandits"),
            -10
        );
        assert_eq!(world.query_one::<&Level>(mate).unwrap().get().unwrap().0, 2);
        assert!(rx_m.try_recv().is_ok());
    }

    #[test]
    fn test_phase6_combat_broadcasts_pvp_hit_miss_flee_kill() {
        let mut world = World::new();
        let origin = world.spawn(());
        let dest = world.spawn(());

        let attacker = world.spawn((Position::new(origin), Name::new("Attacker"), Player::new(1)));
        let target = world.spawn((Position::new(origin), Name::new("Target"), Player::new(2)));
        let bystander = world.spawn((
            Position::new(origin),
            Name::new("Bystander"),
            Player::new(3),
        ));
        let dest_watcher = world.spawn((Position::new(dest), Name::new("Watcher"), Player::new(4)));

        let mut registry = ConnectionRegistry::new();
        let (tx_a, mut rx_a) = tokio::sync::mpsc::unbounded_channel();
        let (tx_t, mut rx_t) = tokio::sync::mpsc::unbounded_channel();
        let (tx_b, mut rx_b) = tokio::sync::mpsc::unbounded_channel();
        let (tx_w, mut rx_w) = tokio::sync::mpsc::unbounded_channel();
        registry.register(attacker, tx_a);
        registry.register(target, tx_t);
        registry.register(bystander, tx_b);
        registry.register(dest_watcher, tx_w);

        let drain = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>| -> String {
            let mut out = String::new();
            while let Ok(bytes) = rx.try_recv() {
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
            out
        };

        // 1. PvP Hit: reaches attacker, PvP target, and bystander
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker,
                target,
                room: origin,
                attacker_name: "Attacker".into(),
                target_name: "Target".into(),
                attacker_is_player: true,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::Hit {
                    damage: 12,
                    damage_type: DamageType::Slash,
                    unconscious: false,
                    is_crit: false,
                },
            }],
        );
        assert!(drain(&mut rx_a).contains("You hit Target for 12 damage."));
        assert!(drain(&mut rx_t).contains("Attacker hits you for 12 damage."));
        assert!(drain(&mut rx_b).contains("Attacker hits Target."));

        // 2. PvP Miss: reaches attacker and target, squelched for bystander
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker,
                target,
                room: origin,
                attacker_name: "Attacker".into(),
                target_name: "Target".into(),
                attacker_is_player: true,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::Miss,
            }],
        );
        assert!(drain(&mut rx_a).contains("You miss Target."));
        assert!(drain(&mut rx_t).contains("Attacker misses you."));
        assert!(drain(&mut rx_b).is_empty());

        // 3. FleeFail: notifies fleer, target, and origin bystander
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker,
                target,
                room: origin,
                attacker_name: "Attacker".into(),
                target_name: "Target".into(),
                attacker_is_player: true,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::FleeFail { attempts: 1 },
            }],
        );
        assert!(drain(&mut rx_a).contains("You failed to flee! (Attempt 1)"));
        assert!(drain(&mut rx_t).contains("Attacker attempts to flee, but fails!"));
        assert!(drain(&mut rx_b).contains("Attacker tries to flee, but fails!"));

        // 4. FleeSuccess: departure with direction to origin bystander & arrival to dest watcher
        let _ = world.insert(attacker, (Position::new(dest),));
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker,
                target,
                room: origin,
                attacker_name: "Attacker".into(),
                target_name: "Target".into(),
                attacker_is_player: true,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::FleeSuccess {
                    dest,
                    moved: true,
                    direction: Some(oxide_core::Direction::North),
                },
            }],
        );
        assert!(drain(&mut rx_a).contains("You flee from combat!"));
        assert!(drain(&mut rx_t).contains("Attacker flees from combat!"));
        assert!(drain(&mut rx_b).contains("Attacker flees north!"));
        assert!(drain(&mut rx_w).contains("Attacker arrives, fleeing from combat!"));

        // 5. Killed: uses outcome.room even though attacker moved away, and names killer
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker,
                target,
                room: origin,
                attacker_name: "Attacker".into(),
                target_name: "Target".into(),
                attacker_is_player: true,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::Killed {
                    damage: 25,
                    damage_type: DamageType::Slash,
                    xp_gained: 100,
                    corpse: None,
                    mob_template_id: None,
                    mob_level: 1,
                    is_crit: true,
                    switched_original: None,
                },
            }],
        );
        assert!(drain(&mut rx_a).contains("You kill Target!"));
        assert!(drain(&mut rx_t).contains("You have been slain by Attacker!"));
        assert!(drain(&mut rx_b).contains("Attacker has slain Target! Target is dead! R.I.P."));
    }

    #[test]
    fn test_unarmed_attack_verbs_and_switched_death_rebind() {
        let mut world = World::new();
        let room = world.spawn(());
        let staff = world.spawn((Position::new(room), Name::new("Admin"), Player::new(1)));
        let wolf = world.spawn((Position::new(room), Name::new("Wolf")));
        let target = world.spawn((Position::new(room), Name::new("Hero"), Player::new(2)));

        let mut registry = ConnectionRegistry::new();
        let (tx_w, mut rx_w) = tokio::sync::mpsc::unbounded_channel();
        let (tx_t, mut rx_t) = tokio::sync::mpsc::unbounded_channel();
        registry.register(staff, tx_w);
        registry.transfer_entity(staff, wolf);
        registry.register(target, tx_t);

        let drain = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>| -> String {
            let mut out = String::new();
            while let Ok(bytes) = rx.try_recv() {
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
            out
        };

        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker: wolf,
                target,
                room,
                attacker_name: "Wolf".into(),
                target_name: "Hero".into(),
                attacker_is_player: false,
                target_is_player: true,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: Some(oxide_core::AttackVerb {
                    verb_first: "scratch".into(),
                    verb_third: "scratches".into(),
                    instrument: Some("claws".into()),
                    possessive: "its".into(),
                }),
                kind: CombatOutcomeKind::Hit {
                    damage: 6,
                    damage_type: DamageType::Slash,
                    unconscious: false,
                    is_crit: false,
                },
            }],
        );
        assert!(drain(&mut rx_w).contains("You scratch Hero with your claws for 6 damage."));
        assert!(drain(&mut rx_t).contains("Wolf scratches you with its claws for 6 damage."));

        // Slaying a possessed mob auto-transfers registry back & queues rebind
        dispatch_combat_outcomes(
            &mut registry,
            &mut world,
            vec![CombatOutcome {
                attacker: target,
                target: wolf,
                room,
                attacker_name: "Hero".into(),
                target_name: "Wolf".into(),
                attacker_is_player: true,
                target_is_player: false,
                attacker_is_controlled: true,
                target_is_controlled: true,
                attack_verb: None,
                kind: CombatOutcomeKind::Killed {
                    damage: 50,
                    damage_type: DamageType::Slash,
                    xp_gained: 0,
                    corpse: None,
                    mob_template_id: None,
                    mob_level: 1,
                    is_crit: false,
                    switched_original: Some(staff),
                },
            }],
        );
        assert!(drain(&mut rx_w).contains("Your possessed body has been slain!"));
        assert!(registry.is_connected(staff));
        assert!(!registry.is_connected(wolf));
        assert_eq!(registry.take_rebind(wolf), Some(staff));
    }
}
