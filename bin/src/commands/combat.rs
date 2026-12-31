use oxide_core as core;
use oxide_core::{AccessLevel, World, get_pos_room};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

pub const HELP_STANCE: &str = "Usage: stance [normal|defensive|aggressive|berserk]\n  normal      Balanced offense and defense\n  defensive   Less damage, reduced offense\n  aggressive  More damage, reduced defense\n  berserk     Maximum offense, minimum defense";

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "kill",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Combat",
        help: CommandHelp {
            short: "Attack a target",
            body: Some("Usage:\n  kill <target>\n  kill goblin"),
        },
        handler: cmd_kill,
    });
    server.register_command(Command {
        name: "flee",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Combat",
        help: CommandHelp {
            short: "Attempt to flee from combat",
            body: Some("Usage:\n  flee"),
        },
        handler: cmd_flee,
    });
    server.register_command(Command {
        name: "stance",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Combat",
        help: CommandHelp {
            short: "View or change combat stance",
            body: Some(HELP_STANCE),
        },
        handler: cmd_stance,
    });
}

pub fn cmd_kill(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if core::is_void_isolated(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if let Ok(mut q) = world.query_one::<&core::PlayerState>(entity)
        && let Some(state) = q.get()
    {
        match state {
            core::PlayerState::Dead => {
                conn.send_line("You are a ghost! You cannot attack anything.");
                return;
            }
            core::PlayerState::Resting(rest) => match rest {
                core::RestState::Standing | core::RestState::Sitting => {}
                core::RestState::Resting => {
                    conn.send_line("You cannot attack while resting.");
                    return;
                }
                core::RestState::Sleeping => {
                    conn.send_line("You cannot attack while sleeping.");
                    return;
                }
                core::RestState::Unconscious => {
                    conn.send_line("You cannot attack while unconscious.");
                    return;
                }
                core::RestState::Dead => {
                    conn.send_line("You are a ghost! You cannot attack anything.");
                    return;
                }
            },
            core::PlayerState::Stunned { .. } => {
                conn.send_line("You are stunned and cannot attack.");
                return;
            }
            core::PlayerState::Casting { .. } => {
                conn.send_line("You are busy casting a spell.");
                return;
            }
        }
    }

    if args.trim().is_empty() {
        conn.send_line("Kill what?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let is_imm_plus = conn.access_level() >= AccessLevel::Immortal
        || core::effective_access_level(world, entity) >= AccessLevel::Immortal;

    if !is_imm_plus
        && let Ok(mut q) = world.query_one::<&core::RoomFlags>(room)
        && let Some(flags) = q.get()
        && flags.is_safe()
    {
        conn.send_line("Violence is not permitted here.");
        return;
    }

    let target = {
        let mut q = world.query::<(core::Entity, (&core::Name, &core::Position, &core::Health))>();
        let candidates: Vec<(String, core::Entity)> = q
            .iter()
            .filter(|(raw, (_, pos, _))| {
                let e = *raw;
                pos.room == room
                    && e != entity
                    && super::common::can_observer_see_entity(world, entity, conn.access_level(), e)
            })
            .map(|(raw, (name, _, _))| (name.as_str().to_lowercase(), raw))
            .collect();
        match core::trie::trie_match(args.trim(), candidates) {
            core::trie::TrieMatch::One(e) => Some(e),
            core::trie::TrieMatch::Many(items) => items.into_iter().next(),
            core::trie::TrieMatch::None => None,
        }
    };

    let target = match target {
        Some(t) => t,
        None => {
            conn.send_line("They aren't here.");
            return;
        }
    };

    if let Ok(mut q) = world.query_one::<&core::Health>(target)
        && q.get().is_some_and(|h| h.is_dead())
    {
        conn.send_line("They are already dead.");
        return;
    }

    if world
        .query_one::<&core::Switched>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| s.original_entity))
        == Some(target)
    {
        conn.send_line("You cannot attack your own body.");
        return;
    }

    if !is_imm_plus
        && !core::game_rules().combat.pvp_enabled
        && let Ok(mut q) = world.query_one::<&core::Player>(target)
        && q.get().is_some()
    {
        conn.send_line("You cannot attack other players yet.");
        return;
    }

    core::clear_reclaim_grace(world, entity);
    let attacker_stance = core::systems::stance::get_active_stance(world, entity);
    core::systems::combat::transition_combat_state(
        world,
        entity,
        core::CombatState::Engaged {
            target,
            round_started: std::time::Instant::now(),
            stance: attacker_stance,
        },
    );
    if world
        .query_one::<&core::Npc>(target)
        .is_ok_and(|mut q| q.get().is_some())
        && !world
            .query_one::<&core::Friendly>(target)
            .is_ok_and(|mut q| q.get().is_some())
    {
        let current_target_state = world
            .query_one::<&core::CombatState>(target)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or(core::CombatState::NotInCombat);
        if current_target_state == core::CombatState::NotInCombat {
            let target_stance = core::systems::stance::get_active_stance(world, target);
            core::systems::combat::transition_combat_state(
                world,
                target,
                core::CombatState::Engaged {
                    target: entity,
                    round_started: std::time::Instant::now(),
                    stance: target_stance,
                },
            );
        }
    }
    conn.send_line("You attack!");
    let attacker_name = core::get_name(world, entity)
        .map(|n| n.0)
        .unwrap_or_else(|| "Someone".to_string());
    let target_name = core::get_name(world, target)
        .map(|n| n.0)
        .unwrap_or_else(|| "them".to_string());
    if let Some(tx) = registry.sender(target) {
        let _ = tx.send(format!("{attacker_name} attacks you!\r\n").into_bytes());
    }
    let occupants = registry.occupants(world, room);
    for &other in &occupants {
        if other == entity || other == target {
            continue;
        }
        let other_access = core::effective_access_level(world, other);
        let other_hl = super::common::has_holy_light(world, other, other_access);
        let a_vis = core::evaluate_visibility(world, Some(other), other_access, other_hl, entity);
        let t_vis = core::evaluate_visibility(world, Some(other), other_access, other_hl, target);
        if a_vis.undetectable || t_vis.undetectable {
            continue;
        }
        let shown_a = if a_vis.can_see {
            attacker_name.as_str()
        } else {
            "Someone"
        };
        let shown_t = if t_vis.can_see {
            target_name.as_str()
        } else {
            "Someone"
        };
        if let Some(tx) = registry.sender(other) {
            let _ = tx.send(format!("{shown_a} attacks {shown_t}!\r\n").into_bytes());
        }
    }
}

pub fn cmd_flee(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if core::is_void_isolated(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let combat_state = world
        .query_one::<&core::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(core::CombatState::NotInCombat);

    let target = match combat_state {
        core::CombatState::Engaged { target, .. } => target,
        core::CombatState::Fleeing { .. } => {
            conn.send_line("You are already trying to flee!");
            return;
        }
        core::CombatState::NotInCombat => {
            conn.send_line("You aren't in combat.");
            return;
        }
    };

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let exits_exist = match world.query_one::<&core::RoomExits>(room) {
        Ok(mut q) => q.get().is_some_and(|e| {
            e.0.iter()
                .any(|x| !x.is_hidden() && !x.is_closed() && !x.is_locked())
        }),
        Err(_) => false,
    };

    if !exits_exist {
        conn.send_line("There is nowhere to flee!");
        return;
    }

    let new_state = core::CombatState::Fleeing {
        target,
        attempts: 0,
    };
    core::systems::combat::transition_combat_state(world, entity, new_state);
    conn.send_line("You attempt to flee from combat!");
}

pub fn cmd_stance(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if core::is_void_isolated(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let stance_name = args.trim().to_lowercase();
    if stance_name.is_empty() {
        let current = world
            .query_one::<&core::ActiveStance>(entity)
            .ok()
            .and_then(|mut q| q.get().and_then(|s| s.0.clone()))
            .unwrap_or_else(|| "normal".to_string());
        conn.send_line(&format!("Your current stance is: {current}"));
        conn.send_line("Available: normal, defensive, aggressive, berserk");
        return;
    }

    let valid_builtins = ["normal", "defensive", "offensive", "aggressive", "berserk"];
    let template_stance = oxide_server::get_templates().and_then(|t| {
        t.stances.get(&stance_name).cloned().or_else(|| {
            t.stances
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&stance_name))
                .map(|(_, v)| v.clone())
        })
    });

    if !valid_builtins.contains(&stance_name.as_str()) && template_stance.is_none() {
        conn.send_line("Unknown stance. Available: normal, defensive, aggressive, berserk");
        return;
    }

    if let Some(ref stance_def) = template_stance {
        let level = world
            .query_one::<&core::Level>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|l| l.0))
            .unwrap_or(1);
        if level < stance_def.min_level {
            conn.send_line(&format!(
                "You must be at least level {} to use that stance.",
                stance_def.min_level
            ));
            return;
        }
    }

    let new_stance = if stance_name == "normal" {
        None
    } else {
        Some(stance_name.clone())
    };

    let _ = world.insert(entity, (core::ActiveStance(new_stance), core::Dirty));
    core::systems::combat::expire_effects_by_condition(
        world,
        entity,
        core::EffectExpireCondition::ChangeStance,
    );
    conn.send_line(&format!("You adopt a {stance_name} stance."));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_helpers::{test_player, test_world};

    #[test]
    fn test_cmd_kill_does_not_hijack_engaged_mob_and_stance_expires_effects() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (p1, mut conn1, conn_reg) = test_player(&mut world, room_a);
        let (p2, mut conn2, _conn_reg2) = test_player(&mut world, room_a);

        let mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Orc"),
            core::Health::new(100),
            core::Npc::new("orc"),
            core::CombatState::Engaged {
                target: p1,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        ));

        cmd_kill(&mut world, &mut conn2, "kill", "Orc", &conn_reg);
        let _ = conn2.take_lines();

        let mob_target = world
            .query_one::<&core::CombatState>(mob)
            .unwrap()
            .get()
            .unwrap()
            .target();
        assert_eq!(
            mob_target,
            Some(p1),
            "cmd_kill must not hijack engaged mob aggro"
        );

        // Flee must fail when only exit is closed
        let mut closed = core::Exit::new(core::Direction::North, room_b);
        closed.flags |= core::EXIT_IS_DOOR | core::EXIT_IS_CLOSED;
        world
            .insert(room_a, (core::RoomExits(vec![closed]),))
            .unwrap();
        world
            .insert(
                p1,
                (core::CombatState::Engaged {
                    target: mob,
                    round_started: std::time::Instant::now(),
                    stance: None,
                },),
            )
            .unwrap();
        cmd_flee(&mut world, &mut conn1, "flee", "", &conn_reg);
        let lines = conn1.take_lines();
        assert!(lines.iter().any(|l| l.contains("nowhere to flee")));

        // cmd_stance must expire ChangeStance script effects
        world
            .insert(
                p2,
                (core::ActiveScriptEffects {
                    effects: vec![core::ActiveScriptEffect {
                        id: "brace".into(),
                        display_name: "Brace".into(),
                        source: "brace".into(),
                        description: "".into(),
                        remaining_secs: 30,
                        expire_message: None,
                        affects_display: None,
                        show_remaining_time: true,
                        visible_in_affects: true,
                        name_prefix: None,
                        name_suffix: None,
                        short_desc_override: None,
                        visible_on_look: false,
                        look_aura: None,
                        expire_conditions: vec![core::EffectExpireCondition::ChangeStance],
                        params: Default::default(),
                    }],
                },),
            )
            .unwrap();
        cmd_stance(&mut world, &mut conn2, "stance", "defensive", &conn_reg);
        let remaining = world
            .query_one::<&core::ActiveScriptEffects>(p2)
            .unwrap()
            .get()
            .unwrap()
            .effects
            .len();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn test_cmd_attack_respects_pvp_enabled_rule() {
        use crate::commands::test_helpers::*;
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (p1, mut conn, conn_reg) = test_player(&mut world, room_a);
        let (p2, _, _) = test_player(&mut world, room_a);
        world
            .insert(
                p1,
                (
                    core::Name("Alice".into()),
                    core::Health::new(50),
                    core::CombatState::NotInCombat,
                ),
            )
            .unwrap();
        world
            .insert(
                p2,
                (
                    core::Name("Bob".into()),
                    core::Health::new(50),
                    core::CombatState::NotInCombat,
                ),
            )
            .unwrap();

        oxide_server::update_templates(|reg| {
            reg.rules.combat.pvp_enabled = false;
        })
        .unwrap();
        cmd_kill(&mut world, &mut conn, "kill", "Bob", &conn_reg);
        let blocked_lines = conn.take_lines();
        assert!(
            blocked_lines
                .iter()
                .any(|l| l.contains("cannot attack other players"))
        );

        oxide_server::update_templates(|reg| {
            reg.rules.combat.pvp_enabled = true;
        })
        .unwrap();
        cmd_kill(&mut world, &mut conn, "kill", "Bob", &conn_reg);
        let state = world
            .query_one::<&core::CombatState>(p1)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        oxide_server::update_templates(|reg| {
            reg.rules = core::GameRules::default();
        })
        .unwrap();
        assert!(matches!(state, core::CombatState::Engaged { target, .. } if target == p2));
    }
}
