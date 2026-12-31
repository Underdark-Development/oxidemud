use crate::{
    EffectTemplate, Energy, Entity, Health, LearnedSkills, Mana, PlayerState, Position, Psi,
    ResourceCost, RestState, SkillCooldowns, SkillDef, Stamina, Targeting, TemporaryEffect, World,
};

/// Determine whether a skill is offensive (should trigger safe-room, PvP, and
/// switched-body checks).
pub fn is_skill_offensive(skill: &SkillDef) -> bool {
    match skill.effect {
        Some(EffectTemplate::Damage { .. } | EffectTemplate::Debuff { .. }) => true,
        Some(_) => false,
        None => {
            let has_script = skill.script.as_deref().is_some_and(|s| !s.is_empty());
            if !has_script {
                return false;
            }
            if let Some(flag) = skill.params.get("offensive") {
                return matches!(flag.to_lowercase().as_str(), "true" | "1" | "yes");
            }
            !matches!(skill.targeting, Targeting::SelfTarget)
                && matches!(
                    skill.skill_type,
                    crate::SkillType::Combat | crate::SkillType::Magic
                )
        }
    }
}

/// Verify if the actor is allowed and able to use the skill.
pub fn can_use_skill(
    world: &World,
    entity: Entity,
    skill: &SkillDef,
    target: Option<Entity>,
) -> Result<(), String> {
    // 1. Level check (respecting per-class level overrides when present)
    if let Ok(mut q_lvl) = world.query_one::<&crate::components::Level>(entity)
        && let Some(level) = q_lvl.get()
    {
        let mut required_level = skill.level_requirement;
        if !skill.class_levels.is_empty() {
            let mut class_ids: Vec<String> = Vec::new();
            if let Ok(mut q_mc) = world.query_one::<&crate::components::MultiClassInfo>(entity)
                && let Some(mc) = q_mc.get()
            {
                for entry in &mc.classes {
                    class_ids.push(entry.id.to_lowercase());
                }
            }
            if class_ids.is_empty()
                && let Ok(mut q_c) = world.query_one::<&crate::components::Class>(entity)
                && let Some(c) = q_c.get()
            {
                class_ids.push(c.0.to_lowercase());
            }
            if let Some(min_class_lvl) = class_ids
                .iter()
                .filter_map(|cid| {
                    skill
                        .class_levels
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(cid))
                        .map(|(_, &lvl)| lvl)
                })
                .min()
            {
                required_level = min_class_lvl;
            }
        }
        if level.0 < required_level {
            return Err(format!(
                "You must be at least level {} to use this skill.",
                required_level
            ));
        }
    }

    // 2. Class/Race restrictions (supports MultiClassInfo)
    if !skill.allowed_classes.is_empty() {
        let mut class_names: Vec<String> = Vec::new();
        if let Ok(mut q_mc) = world.query_one::<&crate::components::MultiClassInfo>(entity)
            && let Some(mc) = q_mc.get()
        {
            for entry in &mc.classes {
                class_names.push(entry.id.to_lowercase());
            }
        }
        if class_names.is_empty()
            && let Ok(mut q_c) = world.query_one::<&crate::components::Class>(entity)
            && let Some(c) = q_c.get()
        {
            class_names.push(c.0.to_lowercase());
        }
        let is_allowed = skill
            .allowed_classes
            .iter()
            .any(|ac| class_names.iter().any(|cn| cn == &ac.to_lowercase()));
        if !is_allowed {
            return Err("Your class cannot use this skill.".to_string());
        }
    }
    if !skill.allowed_races.is_empty() {
        let is_allowed = world
            .query_one::<&crate::components::Race>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().map(|r| {
                    skill
                        .allowed_races
                        .iter()
                        .any(|ar| ar.to_lowercase() == r.0.to_lowercase())
                })
            })
            .unwrap_or(false);
        if !is_allowed {
            return Err("Your race cannot use this skill.".to_string());
        }
    }

    // 3. Check learned rank & prerequisite skill
    let learned = world
        .query_one::<&LearnedSkills>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let rank = learned.as_ref().map(|ls| ls.rank(&skill.id)).unwrap_or(0);
    if rank == 0 {
        return Err("You have not learned this skill.".to_string());
    }
    if let Some(ref req_skill) = skill.requires_skill {
        let has_req = learned.as_ref().is_some_and(|ls| ls.rank(req_skill) > 0);
        if !has_req {
            return Err(format!("Requires '{req_skill}' first."));
        }
    }

    // 4. Cooldown check
    if let Ok(mut q_cd) = world.query_one::<&SkillCooldowns>(entity)
        && let Some(sc) = q_cd.get()
        && let Some(&rem) = sc.cooldowns.get(&skill.id)
        && rem > 0
    {
        return Err(format!("That skill is on cooldown ({}s remaining).", rem));
    }

    // 5. Combat / rest state constraints
    let in_combat = world
        .query_one::<&crate::components::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
        .unwrap_or(false);
    if in_combat && !skill.use_while_fighting {
        return Err("You cannot use that skill while fighting!".to_string());
    }

    if let Ok(mut q_state) = world.query_one::<&PlayerState>(entity)
        && let Some(ps) = q_state.get()
    {
        match ps {
            PlayerState::Dead | PlayerState::Resting(RestState::Dead) => {
                return Err("You cannot do that while dead.".to_string());
            }
            PlayerState::Stunned { .. } => {
                return Err("You are stunned!".to_string());
            }
            PlayerState::Casting { .. } => {
                return Err("You are already casting a spell.".to_string());
            }
            PlayerState::Resting(RestState::Sleeping | RestState::Unconscious) => {
                return Err("You cannot do that while sleeping or unconscious.".to_string());
            }
            PlayerState::Resting(RestState::Sitting | RestState::Resting) => {
                if !skill.use_while_sitting {
                    return Err("You must stand up first.".to_string());
                }
            }
            PlayerState::Resting(RestState::Standing) => {}
        }
    }

    // 6. Target validation
    let is_pure_heal = matches!(skill.effect, Some(EffectTemplate::Heal { .. }));
    match skill.targeting {
        Targeting::SelfTarget => {
            if target.is_some() && target != Some(entity) {
                return Err("This skill can only target yourself.".to_string());
            }
        }
        Targeting::Single { .. } => {
            let optional_target = skill
                .params
                .get("optional_target")
                .is_some_and(|v| matches!(v.to_lowercase().as_str(), "true" | "1" | "yes"));
            if let Some(t) = target {
                let actor_room = world
                    .query_one::<&Position>(entity)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room))
                    .ok_or_else(|| "You are nowhere.".to_string())?;
                let target_room = world
                    .query_one::<&Position>(t)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room))
                    .ok_or_else(|| "Your target is nowhere.".to_string())?;
                if actor_room != target_room {
                    return Err("Your target is not in the same room.".to_string());
                }
                let target_state_dead = world
                    .query_one::<&PlayerState>(t)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|ps| {
                            matches!(
                                ps,
                                PlayerState::Dead | PlayerState::Resting(RestState::Dead)
                            )
                        })
                    })
                    .unwrap_or(false);
                if target_state_dead {
                    return Err("Your target is already dead.".to_string());
                }
                let target_is_player = world
                    .query_one::<&crate::components::Player>(t)
                    .is_ok_and(|mut q| q.get().is_some());
                if let Ok(mut q_hp) = world.query_one::<&Health>(t)
                    && let Some(hp) = q_hp.get()
                {
                    let truly_dead = if target_is_player {
                        hp.is_truly_dead()
                    } else {
                        hp.is_dead()
                    };
                    if truly_dead {
                        return Err("Your target is already dead.".to_string());
                    }
                    if !is_pure_heal && !hp.is_conscious() {
                        return Err("Your target is unconscious.".to_string());
                    }
                }
            } else if !optional_target {
                return Err("You must specify a target.".to_string());
            }
        }
        Targeting::Room | Targeting::Area { .. } => {
            world
                .query_one::<&Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
                .ok_or_else(|| "You are nowhere.".to_string())?;
        }
    }

    // 7. Resource check
    match skill.cost {
        ResourceCost::None => {}
        ResourceCost::Stamina(cost) => {
            let pool = world
                .query_one::<&Stamina>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.current))
                .unwrap_or(0);
            if pool < cost {
                return Err("You are too exhausted.".to_string());
            }
        }
        ResourceCost::Mana(cost) => {
            let pool = world
                .query_one::<&Mana>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.current))
                .unwrap_or(0);
            if pool < cost {
                return Err("You do not have enough mana.".to_string());
            }
        }
        ResourceCost::Energy(cost) => {
            let pool = world
                .query_one::<&Energy>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.current))
                .unwrap_or(0);
            if pool < cost {
                return Err("You do not have enough energy.".to_string());
            }
        }
        ResourceCost::Psi(cost) => {
            let pool = world
                .query_one::<&Psi>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.current))
                .unwrap_or(0);
            if pool < cost {
                return Err("You do not have enough focus/psi.".to_string());
            }
        }
        ResourceCost::Gold(cost) => {
            let pool = world
                .query_one::<&crate::components::Wallet>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|w| w.total_copper()))
                .unwrap_or(0);
            let copper_cost = cost
                * crate::components::Wallet::COPPER_PER_SILVER
                * crate::components::Wallet::SILVER_PER_GOLD;
            if pool < copper_cost {
                return Err("You do not have enough gold.".to_string());
            }
        }
        ResourceCost::Xp(cost) => {
            let pool = world
                .query_one::<&crate::components::Experience>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|xp| xp.0))
                .unwrap_or(0);
            if pool < cost {
                return Err("You do not have enough experience.".to_string());
            }
        }
    }

    Ok(())
}

/// Deduct resource cost from the player entity.
pub fn deduct_resource_cost(
    world: &mut World,
    entity: Entity,
    cost: &ResourceCost,
) -> Result<(), String> {
    match cost {
        ResourceCost::None => {}
        ResourceCost::Stamina(amount) => {
            if let Ok(mut q) = world.query_one::<&mut Stamina>(entity)
                && let Some(pool) = q.get()
            {
                pool.current = pool.current.saturating_sub(*amount);
            }
        }
        ResourceCost::Mana(amount) => {
            if let Ok(mut q) = world.query_one::<&mut Mana>(entity)
                && let Some(pool) = q.get()
            {
                pool.current = pool.current.saturating_sub(*amount);
            }
        }
        ResourceCost::Energy(amount) => {
            if let Ok(mut q) = world.query_one::<&mut Energy>(entity)
                && let Some(pool) = q.get()
            {
                pool.current = pool.current.saturating_sub(*amount);
            }
        }
        ResourceCost::Psi(amount) => {
            if let Ok(mut q) = world.query_one::<&mut Psi>(entity)
                && let Some(pool) = q.get()
            {
                pool.current = pool.current.saturating_sub(*amount);
            }
        }
        ResourceCost::Gold(amount) => {
            if let Ok(mut q) = world.query_one::<&mut crate::components::Wallet>(entity)
                && let Some(wallet) = q.get()
            {
                let copper_cost = *amount
                    * crate::components::Wallet::COPPER_PER_SILVER
                    * crate::components::Wallet::SILVER_PER_GOLD;
                let _ = wallet.deduct_copper(copper_cost);
            }
        }
        ResourceCost::Xp(amount) => {
            if let Ok(mut q) = world.query_one::<&mut crate::components::Experience>(entity)
                && let Some(xp) = q.get()
            {
                xp.0 = xp.0.saturating_sub(*amount);
            }
        }
    }
    let _ = world.insert(entity, (crate::Dirty,));
    Ok(())
}

/// Resolve concrete target entities for a skill (supports Self, Single, Room, and Area).
pub fn resolve_skill_targets(
    world: &World,
    actor: Entity,
    skill: &SkillDef,
    explicit_target: Option<Entity>,
) -> Vec<Entity> {
    match skill.targeting {
        Targeting::SelfTarget => vec![actor],
        Targeting::Single { .. } => explicit_target.into_iter().collect(),
        Targeting::Room | Targeting::Area { .. } => {
            let Some(actor_room) = world
                .query_one::<&Position>(actor)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
            else {
                return Vec::new();
            };

            let rooms: Vec<Entity> = if matches!(skill.targeting, Targeting::Area { .. }) {
                let area_rooms = crate::util::collect_rooms_by_scope(
                    world,
                    actor_room,
                    &crate::templates::ChannelScope::Area,
                );
                if area_rooms.is_empty() {
                    vec![actor_room]
                } else {
                    area_rooms
                }
            } else {
                vec![actor_room]
            };

            let is_beneficial = matches!(
                skill.effect,
                Some(EffectTemplate::Heal { .. } | EffectTemplate::Buff { .. })
            );
            let is_pure_heal = matches!(skill.effect, Some(EffectTemplate::Heal { .. }));

            if is_beneficial {
                if let Ok(mut q_gm) = world.query_one::<&crate::components::GroupMember>(actor)
                    && let Some(gm) = q_gm.get()
                    && let Ok(mut q_group) =
                        world.query_one::<&crate::components::Group>(gm.group_id)
                    && let Some(group) = q_group.get()
                {
                    let mut allies = Vec::new();
                    for m in &group.members {
                        if let Some(m_ent) = m.entity {
                            let in_scope = world
                                .query_one::<&Position>(m_ent)
                                .ok()
                                .and_then(|mut q| q.get().map(|p| p.room))
                                .is_some_and(|r| rooms.contains(&r));
                            let dead_state = world
                                .query_one::<&PlayerState>(m_ent)
                                .ok()
                                .and_then(|mut q| {
                                    q.get().map(|ps| {
                                        matches!(
                                            ps,
                                            PlayerState::Dead
                                                | PlayerState::Resting(RestState::Dead)
                                        )
                                    })
                                })
                                .unwrap_or(false);
                            let alive = !dead_state
                                && world
                                    .query_one::<&Health>(m_ent)
                                    .ok()
                                    .and_then(|mut q| {
                                        q.get().map(|hp| {
                                            if is_pure_heal {
                                                !hp.is_truly_dead()
                                            } else {
                                                hp.is_conscious()
                                            }
                                        })
                                    })
                                    .unwrap_or(false);
                            if in_scope && alive {
                                allies.push(m_ent);
                            }
                        }
                    }
                    if !allies.is_empty() {
                        return allies;
                    }
                }
                return vec![actor];
            }

            let actor_is_player = world
                .query_one::<&crate::components::Player>(actor)
                .is_ok_and(|mut q| q.get().is_some());
            let actor_access = crate::util::effective_access_level(world, actor);
            let actor_orig = crate::util::resolve_original_entity(world, actor);
            let actor_has_holylight = world
                .query_one::<&crate::components::HolyLight>(actor_orig)
                .is_ok_and(|mut q| q.get().is_some());

            let mut targets = Vec::new();
            for room in rooms {
                if actor_access < crate::AccessLevel::Immortal
                    && world
                        .query_one::<&crate::RoomFlags>(room)
                        .ok()
                        .and_then(|mut q| q.get().map(|f| f.is_safe()))
                        .unwrap_or(false)
                {
                    continue;
                }
                for ent in crate::util::entities_in_room(world, room) {
                    if ent == actor || ent == actor_orig {
                        continue;
                    }
                    if world.has::<crate::Shopkeeper>(ent)
                        || world.has::<crate::Banker>(ent)
                        || world.has::<crate::Trainer>(ent)
                    {
                        continue;
                    }
                    let vis = crate::targeting::evaluate_visibility(
                        world,
                        Some(actor),
                        actor_access,
                        actor_has_holylight,
                        ent,
                    );
                    if vis.undetectable {
                        continue;
                    }
                    let is_immortal = world
                        .query_one::<&crate::components::Immortal>(ent)
                        .is_ok_and(|mut q| q.get().is_some());
                    if is_immortal {
                        continue;
                    }
                    let is_friendly_npc = world
                        .query_one::<&crate::components::Friendly>(ent)
                        .is_ok_and(|mut q| q.get().is_some());
                    if is_friendly_npc {
                        continue;
                    }
                    if actor_is_player
                        && world
                            .query_one::<&crate::components::Player>(ent)
                            .is_ok_and(|mut q| q.get().is_some())
                    {
                        continue;
                    }
                    let is_conscious = world
                        .query_one::<&Health>(ent)
                        .ok()
                        .and_then(|mut q| q.get().map(|hp| hp.is_conscious()))
                        .unwrap_or(false);
                    let dead_state = world
                        .query_one::<&PlayerState>(ent)
                        .ok()
                        .and_then(|mut q| {
                            q.get().map(|ps| {
                                matches!(
                                    ps,
                                    PlayerState::Dead | PlayerState::Resting(RestState::Dead)
                                )
                            })
                        })
                        .unwrap_or(false);
                    if is_conscious && !dead_state {
                        targets.push(ent);
                    }
                }
            }
            targets
        }
    }
}

/// Apply the skill's specific effects onto target.
pub fn apply_skill_effect(
    world: &mut World,
    actor: Entity,
    target: Option<Entity>,
    effect: &EffectTemplate,
    source_name: &str,
    templates: &crate::templates::TemplateRegistry,
) -> Vec<String> {
    apply_skill_effect_inner(
        world,
        actor,
        target,
        effect,
        source_name,
        None,
        templates,
        true,
    )
}

/// Apply a `SkillDef`'s effect, honoring `params["save_type"]` and `params["save_dc"]`.
pub fn apply_skill_def_effect(
    world: &mut World,
    actor: Entity,
    target: Option<Entity>,
    skill: &SkillDef,
    templates: &crate::templates::TemplateRegistry,
) -> Vec<String> {
    let Some(ref effect) = skill.effect else {
        return Vec::new();
    };
    let save_spec = skill
        .params
        .get("save_type")
        .and_then(|s| crate::systems::combat::SaveType::from_str_lossy(s))
        .map(|st| {
            let actor_level = world
                .query_one::<&crate::components::Level>(actor)
                .ok()
                .and_then(|mut q| q.get().map(|l| l.0))
                .unwrap_or(1);
            let dc = skill
                .params
                .get("save_dc")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(10 + (actor_level / 2) as i32);
            (st, dc)
        });
    apply_skill_effect_inner(
        world,
        actor,
        target,
        effect,
        &skill.name,
        save_spec,
        templates,
        true,
    )
}

/// Apply skill effects without re-firing `on_hit` item triggers (used by item trigger procs).
pub(crate) fn apply_skill_effect_no_triggers(
    world: &mut World,
    actor: Entity,
    target: Option<Entity>,
    effect: &EffectTemplate,
    source_name: &str,
    templates: &crate::templates::TemplateRegistry,
) -> Vec<String> {
    apply_skill_effect_inner(
        world,
        actor,
        target,
        effect,
        source_name,
        None,
        templates,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_skill_effect_inner(
    world: &mut World,
    actor: Entity,
    target: Option<Entity>,
    effect: &EffectTemplate,
    source_name: &str,
    save_spec: Option<(crate::systems::combat::SaveType, i32)>,
    templates: &crate::templates::TemplateRegistry,
    fire_triggers: bool,
) -> Vec<String> {
    let mut msgs = Vec::new();
    let resolved_target = target.unwrap_or(actor);

    match effect {
        EffectTemplate::Damage { dice } => {
            if let Ok(roll) = dice.parse::<crate::dice::DiceRoll>() {
                let mut damage = roll.roll();
                let target_name = world
                    .query_one::<&crate::components::Name>(resolved_target)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.0.clone()))
                    .unwrap_or_else(|| "target".to_string());

                if let Some((save_type, dc)) = save_spec
                    && crate::systems::combat::roll_saving_throw(
                        world,
                        resolved_target,
                        save_type,
                        dc,
                    )
                {
                    damage = (damage / 2).max(1);
                    msgs.push(format!(
                        "{} partially resists {}!",
                        target_name, source_name
                    ));
                }

                let (mob_template_id, mob_level) = world
                    .query_one::<(&crate::Npc, Option<&crate::Level>)>(resolved_target)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|(npc, lvl)| {
                            (Some(npc.template_id.clone()), lvl.map_or(1, |l| l.0))
                        })
                    })
                    .unwrap_or((None, 1));

                let (final_damage, killed, unconscious, xp_gained, corpse) =
                    crate::systems::combat::apply_damage_with_triggers(
                        world,
                        actor,
                        resolved_target,
                        damage,
                        crate::components::DamageType::Magic,
                        fire_triggers,
                    );

                if final_damage > 0 {
                    msgs.push(format!(
                        "You hit {} with {} for {} damage!",
                        target_name, source_name, final_damage
                    ));
                    if killed {
                        msgs.push(format!("{} has been defeated!", target_name));
                        if let Some(ref mob_id) = mob_template_id {
                            if let Some(corpse_ent) = corpse {
                                crate::systems::combat::spawn_corpse_loot(
                                    world, corpse_ent, mob_id, mob_level, templates,
                                );
                            }
                            let is_player_attacker = world
                                .query_one::<&crate::Player>(actor)
                                .is_ok_and(|mut q| q.get().is_some());
                            if is_player_attacker {
                                for (recipient, msg) in
                                    crate::systems::combat::resolve_npc_kill_hooks(
                                        world, actor, mob_id, templates,
                                    )
                                {
                                    if recipient == actor {
                                        msgs.push(msg);
                                    } else if let Some(bridge) =
                                        crate::scripting::get_message_bridge()
                                    {
                                        bridge.send_to_entity(recipient, &msg);
                                    }
                                }
                            }
                        }
                        if xp_gained > 0 {
                            msgs.push(format!("You gain {} experience.", xp_gained));
                        }
                    } else if unconscious {
                        msgs.push(format!("{} falls unconscious!", target_name));
                    }
                } else {
                    msgs.push(format!(
                        "{} seems unaffected by {}.",
                        target_name, source_name
                    ));
                }
            }
        }
        EffectTemplate::Heal { dice } => {
            if let Ok(roll) = dice.parse::<crate::dice::DiceRoll>() {
                let heal = roll.roll();
                let mut target_name = "target".to_string();
                if let Ok(mut q_name) = world.query_one::<&crate::components::Name>(resolved_target)
                    && let Some(name) = q_name.get()
                {
                    target_name = name.0.clone();
                }

                let became_conscious = if let Ok(mut q_hp) =
                    world.query_one::<&mut Health>(resolved_target)
                    && let Some(hp) = q_hp.get()
                {
                    let was_unconscious = hp.current <= 0;
                    hp.heal(heal);
                    msgs.push(format!(
                        "You heal {} with {} for {} points!",
                        target_name, source_name, heal
                    ));
                    was_unconscious && hp.current > 0
                } else {
                    false
                };
                if became_conscious {
                    let is_unconscious = world
                        .query_one::<&crate::PlayerState>(resolved_target)
                        .is_ok_and(|mut q| {
                            q.get().is_some_and(|s| {
                                matches!(
                                    s,
                                    crate::PlayerState::Resting(crate::RestState::Unconscious)
                                )
                            })
                        });
                    if is_unconscious {
                        let _ = crate::try_transition_player_state(
                            world,
                            resolved_target,
                            crate::systems::player_state::PlayerStateTrigger::Revive,
                        );
                    }
                }
                let _ = world.insert(resolved_target, (crate::Dirty,));
            }
        }
        EffectTemplate::Buff {
            stat,
            amount: _,
            duration,
        } => {
            let temp_effect = TemporaryEffect {
                effect: effect.clone(),
                remaining_secs: *duration,
                source: source_name.to_string(),
            };

            let mut effects_list: Vec<TemporaryEffect> = world
                .query_one::<&Vec<TemporaryEffect>>(resolved_target)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();

            effects_list.retain(|e| e.source != *source_name);
            effects_list.push(temp_effect);

            let _ = world.insert(resolved_target, (effects_list, crate::Dirty));
            msgs.push(format!(
                "You feel a surge of {} from {}!",
                stat, source_name
            ));
        }
        EffectTemplate::Debuff {
            stat,
            amount: _,
            duration,
        } => {
            if let Some((save_type, dc)) = save_spec
                && crate::systems::combat::roll_saving_throw(world, resolved_target, save_type, dc)
            {
                let target_name = world
                    .query_one::<&crate::components::Name>(resolved_target)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.0.clone()))
                    .unwrap_or_else(|| "target".to_string());
                msgs.push(format!("{} resists {}!", target_name, source_name));
                return msgs;
            }
            let temp_effect = TemporaryEffect {
                effect: effect.clone(),
                remaining_secs: *duration,
                source: source_name.to_string(),
            };

            let mut effects_list: Vec<TemporaryEffect> = world
                .query_one::<&Vec<TemporaryEffect>>(resolved_target)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();

            effects_list.retain(|e| e.source != *source_name);
            effects_list.push(temp_effect);

            let _ = world.insert(resolved_target, (effects_list, crate::Dirty));
            msgs.push(format!("You feel weakened in {} by {}!", stat, source_name));
        }
        EffectTemplate::Teleport { room } => {
            // The Void is disconnected: a skill cannot fling someone into it or
            // whisk an isolated occupant out of it.
            let target_in_void = world
                .query_one::<&Position>(resolved_target)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
                .is_some_and(|r| crate::is_void_room(world, r));
            if target_in_void && !crate::is_staff(world, resolved_target) {
                msgs.push("You cannot do that right now".to_string());
                return msgs;
            }

            let mut resolved_room = None;
            for (raw_entity, r_key) in world
                .query::<(Entity, &crate::components::RoomKey)>()
                .iter()
            {
                if r_key.0 == *room {
                    resolved_room = Some(raw_entity);
                    break;
                }
            }

            if let Some(r) = resolved_room {
                if crate::is_void_room(world, r) {
                    msgs.push("You cannot do that right now".to_string());
                    return msgs;
                }
                let _ = world.insert(resolved_target, (Position::new(r), crate::Dirty));
                msgs.push(format!("You are instantly teleported to {}!", room));
            } else {
                msgs.push(format!("Teleport failed: room '{}' not found.", room));
            }
        }
        EffectTemplate::Script { id } => {
            if let Some(bridge) = crate::scripting::get_scripting_bridge() {
                if let Err(e) = bridge.execute_use_skill(id, actor, target, world) {
                    msgs.push(format!("Script error: {}", e));
                }
            } else {
                msgs.push("Scripting bridge not available.".to_string());
            }
        }
        EffectTemplate::Spawn { mob_id, count } => {
            if let Some(actor_room) = world
                .query_one::<&Position>(actor)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
            {
                if let Some(mob_tmpl) = templates.mobs.get(mob_id) {
                    for _ in 0..*count {
                        let spawned_mob = mob_tmpl.spawn(world, actor_room, templates);
                        let _ = world.insert(spawned_mob, (crate::Dirty,));
                    }
                    let mob_name = &mob_tmpl.name;
                    msgs.push(format!("Spawned {} x{}.", mob_name, count));
                } else {
                    msgs.push(format!(
                        "Spawn failed: mob template '{}' not found.",
                        mob_id
                    ));
                }
            }
        }
    }

    msgs
}

/// Decay cooldowns for all entities.
pub fn run_cooldown_decay(world: &mut World, elapsed_secs: u32) {
    let mut updates = Vec::new();

    for (raw_entity, cd) in world.query::<(Entity, &SkillCooldowns)>().iter() {
        let entity = raw_entity;
        let mut new_cds = cd.cooldowns.clone();
        let mut changed = false;

        for rem in new_cds.values_mut() {
            if *rem > 0 {
                *rem = rem.saturating_sub(elapsed_secs);
                changed = true;
            }
        }

        new_cds.retain(|_, &mut rem| rem > 0);

        if changed {
            updates.push((entity, SkillCooldowns { cooldowns: new_cds }));
        }
    }

    for (entity, new_cd) in updates {
        let _ = world.insert(entity, (new_cd, crate::Dirty));
    }
}

/// Decay active/temporary effects on all entities.
pub fn run_temporary_effect_decay(
    world: &mut World,
    elapsed_secs: u32,
) -> Vec<(Entity, String, String)> {
    let mut updates = Vec::new();
    let mut expired = Vec::new();

    for (raw_entity, effects) in world.query::<(Entity, &Vec<TemporaryEffect>)>().iter() {
        let entity = raw_entity;
        let mut new_effects = effects.clone();
        let mut changed = false;

        for idx in (0..new_effects.len()).rev() {
            let effect = &mut new_effects[idx];
            if effect.remaining_secs > 0 {
                effect.remaining_secs = effect.remaining_secs.saturating_sub(elapsed_secs);
                changed = true;
            }

            if effect.remaining_secs == 0 {
                let exp = new_effects.remove(idx);
                let stat_name = match &exp.effect {
                    EffectTemplate::Buff { stat, .. } => stat.clone(),
                    EffectTemplate::Debuff { stat, .. } => stat.clone(),
                    _ => String::new(),
                };
                expired.push((entity, exp.source, stat_name));
                changed = true;
            }
        }

        if changed {
            updates.push((entity, new_effects));
        }
    }

    for (entity, new_effects) in updates {
        if new_effects.is_empty() {
            let _ = world.remove_one::<Vec<TemporaryEffect>>(entity);
        } else {
            let _ = world.insert(entity, (new_effects,));
        }
        let _ = world.insert(entity, (crate::Dirty,));
    }

    // Decay ActiveScriptEffects
    let mut script_updates = Vec::new();
    for (raw_entity, active_effects) in world
        .query::<(Entity, &crate::ActiveScriptEffects)>()
        .iter()
    {
        let entity = raw_entity;
        let mut new_effects = active_effects.effects.clone();
        let mut changed = false;

        for idx in (0..new_effects.len()).rev() {
            let effect = &mut new_effects[idx];
            let has_timer = effect
                .expire_conditions
                .contains(&crate::components::EffectExpireCondition::Timer)
                || (effect.expire_conditions.is_empty() && effect.remaining_secs > 0);
            if !has_timer {
                continue;
            }
            if effect.remaining_secs > 0 {
                effect.remaining_secs = effect.remaining_secs.saturating_sub(elapsed_secs);
                changed = true;
            }

            if effect.remaining_secs == 0 {
                let exp = new_effects.remove(idx);
                if let Some(msg) = exp.expire_message {
                    if let Some(msg_bridge) = crate::get_message_bridge() {
                        msg_bridge.send_to_entity(entity, &msg);
                    }
                } else {
                    expired.push((entity, exp.source, exp.display_name));
                }
                changed = true;
            }
        }

        if changed {
            script_updates.push((entity, new_effects));
        }
    }

    for (entity, new_effects) in script_updates {
        if new_effects.is_empty() {
            let _ = world.remove_one::<crate::ActiveScriptEffects>(entity);
        } else {
            let _ = world.insert(
                entity,
                (crate::ActiveScriptEffects {
                    effects: new_effects,
                },),
            );
        }
        if world
            .query_one::<&crate::components::Player>(entity)
            .is_ok_and(|mut q| q.get().is_some())
        {
            let _ = world.insert(entity, (crate::Dirty,));
        }
    }

    expired
}

fn resolve_attr_idx(stat: &str) -> Option<usize> {
    match stat.to_lowercase().as_str() {
        "strength" => Some(0),
        "dexterity" => Some(1),
        "intelligence" => Some(2),
        "wisdom" => Some(3),
        "constitution" => Some(4),
        "charisma" => Some(5),
        _ => None,
    }
}

fn matches_passive_condition(
    world: &World,
    entity: Entity,
    cond: &crate::components::skills::PassiveCondition,
) -> bool {
    use crate::components::skills::PassiveCondition;
    match cond {
        PassiveCondition::None => true,
        PassiveCondition::RequiresSet { set_id, count } => {
            world
                .query_one::<&crate::components::SetTracker>(entity)
                .ok()
                .and_then(|mut q| q.get().and_then(|t| t.0.get(set_id).copied()))
                .unwrap_or(0)
                >= *count
        }
        PassiveCondition::RequiresClass { classes } => world
            .query_one::<&crate::components::Class>(entity)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|c| classes.iter().any(|req| req.eq_ignore_ascii_case(&c.0)))
            })
            .unwrap_or(false),
        PassiveCondition::RequiresRace { races } => world
            .query_one::<&crate::components::Race>(entity)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|r| races.iter().any(|req| req.eq_ignore_ascii_case(&r.0)))
            })
            .unwrap_or(false),
        PassiveCondition::ScriptCondition { .. } => false,
    }
}

fn collect_item_stat_deltas(world: &World, entity: Entity, mut on_stat: impl FnMut(&str, i32)) {
    if let Ok(mut q_pa) = world.query_one::<&crate::components::PermanentItemAffects>(entity)
        && let Some(affects) = q_pa.get()
    {
        for aff in &affects.affects {
            if matches_passive_condition(world, entity, &aff.condition) {
                on_stat(&aff.stat, aff.amount);
            }
        }
    }

    if let Ok(mut eq_q) = world.query_one::<&crate::components::Equipment>(entity)
        && let Some(eq) = eq_q.get()
    {
        for (_slot, item_ent) in &eq.slots {
            let broken = world
                .query_one::<&crate::components::Durability>(*item_ent)
                .ok()
                .and_then(|mut q| q.get().map(|d| d.is_broken()))
                .unwrap_or(false);
            if broken {
                continue;
            }
            if let Ok(mut aq) = world.query_one::<&crate::components::AffixModifiers>(*item_ent)
                && let Some(mods) = aq.get()
            {
                for m in &mods.0 {
                    if m.element.is_none() && m.amount != 0 {
                        on_stat(&m.stat, m.amount);
                    }
                }
            }
            if let Ok(mut pq) =
                world.query_one::<&crate::components::PermanentItemAffects>(*item_ent)
                && let Some(affects) = pq.get()
            {
                for aff in &affects.affects {
                    if matches_passive_condition(world, entity, &aff.condition) {
                        on_stat(&aff.stat, aff.amount);
                    }
                }
            }
        }
    }
}

/// Sum non-attribute stat bonuses from ActiveEffect, TemporaryEffect, equipped AffixModifiers,
/// and matching PermanentItemAffects.
pub fn get_stat_bonus(world: &World, entity: Entity, target_stats: &[&str]) -> i32 {
    let matches = |stat: &str| target_stats.iter().any(|t| stat.eq_ignore_ascii_case(t));
    let mut total = 0i32;

    if let Ok(mut q) = world.query_one::<&Vec<crate::components::ActiveEffect>>(entity)
        && let Some(effects) = q.get()
    {
        for effect in effects {
            if let (Some(stat), Some(amount)) = (&effect.stat, effect.amount)
                && matches(stat)
            {
                total += amount;
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&Vec<TemporaryEffect>>(entity)
        && let Some(temps) = q.get()
    {
        for temp in temps {
            match &temp.effect {
                EffectTemplate::Buff { stat, amount, .. } if matches(stat) => {
                    total += *amount;
                }
                EffectTemplate::Debuff { stat, amount, .. } if matches(stat) => {
                    total -= *amount;
                }
                _ => {}
            }
        }
    }

    collect_item_stat_deltas(world, entity, |stat, amount| {
        if matches(stat) {
            total += amount;
        }
    });

    total
}

/// Calculate the entity's attributes modified by active, temporary, weather, and equipped item effects.
/// Accumulates all deltas in `i32` before clamping once to `Attributes::MIN..=Attributes::MAX`.
pub fn get_modified_attributes(world: &World, entity: Entity) -> crate::components::Attributes {
    let base = world
        .query_one::<&crate::components::Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let mut deltas = [0i32; 6];

    // 1. ActiveEffects (passives, set bonuses)
    if let Ok(mut q_effs) = world.query_one::<&Vec<crate::components::ActiveEffect>>(entity)
        && let Some(effects) = q_effs.get()
    {
        for effect in effects {
            if let (Some(stat), Some(amount)) = (&effect.stat, effect.amount)
                && let Some(idx) = resolve_attr_idx(stat)
            {
                deltas[idx] += amount;
            }
        }
    }

    // 2. TemporaryEffects (buffs, debuffs)
    if let Ok(mut q_temps) = world.query_one::<&Vec<TemporaryEffect>>(entity)
        && let Some(temps) = q_temps.get()
    {
        for temp in temps {
            match &temp.effect {
                EffectTemplate::Buff { stat, amount, .. } => {
                    if let Some(idx) = resolve_attr_idx(stat) {
                        deltas[idx] += *amount;
                    }
                }
                EffectTemplate::Debuff { stat, amount, .. } => {
                    if let Some(idx) = resolve_attr_idx(stat) {
                        deltas[idx] -= *amount;
                    }
                }
                _ => {}
            }
        }
    }

    // 3. WeatherState dexterity modifier from room
    if let Ok(mut q_pos) = world.query_one::<&crate::Position>(entity)
        && let Some(pos) = q_pos.get()
        && let Ok(mut q_ws) = world.query_one::<&crate::WeatherState>(pos.room)
        && let Some(ws) = q_ws.get()
        && let Some(dex_mod) = ws.effects.dexterity
    {
        deltas[1] += dex_mod;
    }

    // 4. Equipped non-broken AffixModifiers & PermanentItemAffects
    collect_item_stat_deltas(world, entity, |stat, amount| {
        if let Some(idx) = resolve_attr_idx(stat) {
            deltas[idx] += amount;
        }
    });

    let min = crate::components::Attributes::MIN as i32;
    let max = crate::components::Attributes::MAX as i32;
    crate::components::Attributes {
        strength: (base.strength as i32 + deltas[0]).clamp(min, max) as u8,
        dexterity: (base.dexterity as i32 + deltas[1]).clamp(min, max) as u8,
        intelligence: (base.intelligence as i32 + deltas[2]).clamp(min, max) as u8,
        wisdom: (base.wisdom as i32 + deltas[3]).clamp(min, max) as u8,
        constitution: (base.constitution as i32 + deltas[4]).clamp(min, max) as u8,
        charisma: (base.charisma as i32 + deltas[5]).clamp(min, max) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::*;
    use crate::templates::TemplateRegistry;

    fn setup_test_world() -> (World, Entity, TemplateRegistry) {
        let mut world = World::new();
        let templates = TemplateRegistry::new();

        let actor = world.spawn((
            Name("TestActor".to_string()),
            Level(10),
            Attributes::new(12, 12, 12, 12, 12, 12),
            Health::new(100),
            Mana::new(100),
            Stamina::new(100),
            Energy::new(100),
            Psi::new(100),
            Wallet::new(0, 0, 10, 0), // 10 gold
            Experience(1000),
            LearnedSkills::new(),
            PlayerState::Resting(RestState::Standing),
            Position::new(hecs::Entity::DANGLING),
        ));

        (world, actor, templates)
    }

    #[test]
    fn test_can_use_skill_level_gate() {
        let (world, actor, _templates) = setup_test_world();
        let mut skill = SkillDef::new("fireball", "Fireball", "A fire spell", SkillType::Magic);
        skill.level_requirement = 15;

        if let Ok(mut q) = world.query_one::<&mut LearnedSkills>(actor)
            && let Some(ls) = q.get()
        {
            ls.skills.insert("fireball".to_string(), 1);
        }

        let res = can_use_skill(&world, actor, &skill, None);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("You must be at least level 15"));
    }

    #[test]
    fn test_can_use_skill_cost_mana() {
        let (mut world, actor, _templates) = setup_test_world();
        let mut skill = SkillDef::new("fireball", "Fireball", "A fire spell", SkillType::Magic);
        skill.cost = ResourceCost::Mana(40);

        if let Ok(mut q) = world.query_one::<&mut LearnedSkills>(actor)
            && let Some(ls) = q.get()
        {
            ls.skills.insert("fireball".to_string(), 1);
        }

        assert!(can_use_skill(&world, actor, &skill, None).is_ok());

        assert!(deduct_resource_cost(&mut world, actor, &skill.cost).is_ok());
        let mana_left = world
            .query_one::<&Mana>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|m| m.current))
            .unwrap();
        assert_eq!(mana_left, 60);

        assert!(deduct_resource_cost(&mut world, actor, &ResourceCost::Mana(70)).is_ok());
        let res = can_use_skill(&world, actor, &skill, None);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("mana"));
    }

    #[test]
    fn test_cooldown_decay() {
        let (mut world, actor, _templates) = setup_test_world();
        let mut cds = SkillCooldowns::default();
        cds.cooldowns.insert("power_strike".to_string(), 5);
        let _ = world.insert(actor, (cds,));

        run_cooldown_decay(&mut world, 2);

        let rem = world
            .query_one::<&SkillCooldowns>(actor)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .and_then(|c| c.cooldowns.get("power_strike").copied())
            })
            .unwrap_or(0);
        assert_eq!(rem, 3);

        run_cooldown_decay(&mut world, 4);

        let rem = world
            .query_one::<&SkillCooldowns>(actor)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .and_then(|c| c.cooldowns.get("power_strike").copied())
            })
            .unwrap_or(0);
        assert_eq!(rem, 0);
    }

    #[test]
    fn test_apply_effects_damage_heal_buff() {
        let (mut world, actor, templates) = setup_test_world();

        let damage_effect = EffectTemplate::Damage {
            dice: "2d6+4".to_string(),
        };
        let msgs = apply_skill_effect(
            &mut world,
            actor,
            Some(actor),
            &damage_effect,
            "Backstab",
            &templates,
        );
        assert!(!msgs.is_empty());
        assert!(msgs[0].contains("Backstab"));

        let hp_left = world
            .query_one::<&Health>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.current))
            .unwrap();
        assert!(hp_left < 100);

        let heal_effect = EffectTemplate::Heal {
            dice: "20d1".to_string(),
        };
        let _ = apply_skill_effect(
            &mut world,
            actor,
            Some(actor),
            &heal_effect,
            "Heal Spell",
            &templates,
        );
        let hp_healed = world
            .query_one::<&Health>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.current))
            .unwrap();
        assert_eq!(hp_healed, 100);

        let buff_effect = EffectTemplate::Buff {
            stat: "strength".to_string(),
            amount: 5,
            duration: 10,
        };
        let _ = apply_skill_effect(
            &mut world,
            actor,
            Some(actor),
            &buff_effect,
            "Giant Strength",
            &templates,
        );

        let modified_strength = get_modified_attributes(&world, actor).strength;
        assert_eq!(modified_strength, 17);

        let expired = run_temporary_effect_decay(&mut world, 10);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].1, "Giant Strength");

        let strength_after = get_modified_attributes(&world, actor).strength;
        assert_eq!(strength_after, 12);
    }

    #[test]
    fn test_can_use_skill_gating_healing_unconscious_and_room_targeting() {
        let (mut world, actor, _templates) = setup_test_world();
        let room = world.spawn(());
        world.insert(actor, (Position::new(room),)).unwrap();

        let mut skill = SkillDef::new("smite", "Smite", "Holy hit", SkillType::Magic);
        skill.requires_skill = Some("faith".to_string());
        world
            .query_one::<&mut LearnedSkills>(actor)
            .unwrap()
            .get()
            .unwrap()
            .skills
            .insert("smite".to_string(), 1);
        assert!(can_use_skill(&world, actor, &skill, None).is_err());

        world
            .query_one::<&mut LearnedSkills>(actor)
            .unwrap()
            .get()
            .unwrap()
            .skills
            .insert("faith".to_string(), 1);

        // Stunned / Casting must fail
        world
            .insert(actor, (PlayerState::Stunned { remaining_ms: 500 },))
            .unwrap();
        assert!(can_use_skill(&world, actor, &skill, None).is_err());
        world
            .insert(actor, (PlayerState::Casting { remaining_ms: 500 },))
            .unwrap();
        assert!(can_use_skill(&world, actor, &skill, None).is_err());
        world
            .insert(actor, (PlayerState::Resting(RestState::Standing),))
            .unwrap();

        // Unconscious player can be targeted by Heal skill, rejected by Damage skill
        let ally = world.spawn((
            crate::components::Player::new(9),
            Position::new(room),
            Health {
                current: -3,
                max: 50,
            },
            PlayerState::Resting(RestState::Unconscious),
        ));
        let mut heal_skill = SkillDef::new("mend", "Mend", "Heal", SkillType::Magic);
        heal_skill.targeting = Targeting::Single { range: 1 };
        heal_skill.effect = Some(EffectTemplate::Heal { dice: "1d8".into() });
        world
            .query_one::<&mut LearnedSkills>(actor)
            .unwrap()
            .get()
            .unwrap()
            .skills
            .insert("mend".to_string(), 1);
        assert!(can_use_skill(&world, actor, &heal_skill, Some(ally)).is_ok());

        let mut atk_skill = SkillDef::new("bolt", "Bolt", "Zap", SkillType::Magic);
        atk_skill.targeting = Targeting::Single { range: 1 };
        atk_skill.effect = Some(EffectTemplate::Damage { dice: "1d8".into() });
        world
            .query_one::<&mut LearnedSkills>(actor)
            .unwrap()
            .get()
            .unwrap()
            .skills
            .insert("bolt".to_string(), 1);
        assert!(can_use_skill(&world, actor, &atk_skill, Some(ally)).is_err());

        // Room targeting collects living enemies
        let enemy = world.spawn((
            Position::new(room),
            Health::new(30),
            crate::components::Npc::new("rat"),
        ));
        let mut aoe_skill = SkillDef::new("nova", "Nova", "Boom", SkillType::Magic);
        aoe_skill.targeting = Targeting::Room;
        aoe_skill.effect = Some(EffectTemplate::Damage { dice: "1d6".into() });
        let targets = resolve_skill_targets(&world, actor, &aoe_skill, None);
        assert_eq!(targets, vec![enemy]);
    }

    #[test]
    fn test_attr_clamp_once_and_script_effect_decay_non_timer() {
        let (mut world, actor, _templates) = setup_test_world();
        world
            .insert(actor, (Attributes::new(45, 12, 12, 12, 12, 12),))
            .unwrap();
        let temps = vec![
            TemporaryEffect {
                effect: EffectTemplate::Buff {
                    stat: "strength".into(),
                    amount: 10,
                    duration: 10,
                },
                remaining_secs: 10,
                source: "a".into(),
            },
            TemporaryEffect {
                effect: EffectTemplate::Debuff {
                    stat: "strength".into(),
                    amount: 10,
                    duration: 10,
                },
                remaining_secs: 10,
                source: "b".into(),
            },
        ];
        world.insert(actor, (temps,)).unwrap();
        assert_eq!(get_modified_attributes(&world, actor).strength, 45);

        // Event-only script effect without Timer condition must not decay on timer tick
        let script_effects = crate::ActiveScriptEffects {
            effects: vec![crate::components::skills::ActiveScriptEffect {
                id: "parry".into(),
                display_name: "Parry".into(),
                source: "parry".into(),
                description: "".into(),
                remaining_secs: 0,
                expire_message: Some("Your parry ends.".into()),
                affects_display: None,
                show_remaining_time: false,
                visible_in_affects: true,
                name_prefix: None,
                name_suffix: None,
                short_desc_override: None,
                visible_on_look: false,
                look_aura: None,
                expire_conditions: vec![
                    crate::components::skills::EffectExpireCondition::ExitCombat,
                ],
                params: Default::default(),
            }],
        };
        world.insert(actor, (script_effects,)).unwrap();
        let expired = run_temporary_effect_decay(&mut world, 5);
        assert!(expired.is_empty());
        assert!(
            world
                .query_one::<&crate::ActiveScriptEffects>(actor)
                .unwrap()
                .get()
                .is_some()
        );
    }

    #[test]
    fn test_skill_saving_throw_resists_debuff() {
        let (mut world, actor, templates) = setup_test_world();
        let target = world.spawn((
            Name("IronWill".into()),
            Health::new(100),
            Level(10),
            crate::CombatStats {
                base_attack_bonus: 5,
                fort_save: 0,
                ref_save: 0,
                will_save: 30,
            },
        ));
        let mut curse = SkillDef::new("curse", "Curse", "Debuff", SkillType::Magic);
        curse.effect = Some(EffectTemplate::Debuff {
            stat: "strength".into(),
            amount: 4,
            duration: 10,
        });
        curse.params.insert("save_type".into(), "will".into());
        curse.params.insert("save_dc".into(), "15".into());

        let msgs = apply_skill_def_effect(&mut world, actor, Some(target), &curse, &templates);
        assert!(msgs.iter().any(|m| m.contains("resists")));
        assert!(
            world
                .query_one::<&Vec<TemporaryEffect>>(target)
                .unwrap()
                .get()
                .is_none()
        );
    }

    #[test]
    fn test_heal_revives_unconscious_target() {
        let (mut world, actor, templates) = setup_test_world();
        let target = world.spawn((
            Name("Dying".into()),
            Health {
                current: 0,
                max: 50,
            },
            PlayerState::Resting(RestState::Unconscious),
        ));
        let mut heal = SkillDef::new("cure", "Cure", "Heal", SkillType::Magic);
        heal.effect = Some(EffectTemplate::Heal {
            dice: "1d1+9".into(),
        });

        let _ = apply_skill_def_effect(&mut world, actor, Some(target), &heal, &templates);
        let hp = world
            .query_one::<&Health>(target)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert!(hp > 0);
        let state = world
            .query_one::<&PlayerState>(target)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_ne!(state, PlayerState::Resting(RestState::Unconscious));
    }

    #[test]
    fn test_resolve_skill_targets_skips_safe_room_and_shopkeepers() {
        let (mut world, actor, _templates) = setup_test_world();
        let safe_room = world.spawn((crate::RoomFlags(crate::ROOM_SAFE),));
        let normal_room = world.spawn((crate::RoomFlags(0),));
        let _ = world.insert(actor, (Position::new(safe_room),));
        let _mob_in_safe = world.spawn((
            Name("SafeMob".into()),
            Position::new(safe_room),
            Health::new(50),
            crate::Npc::new("safe_mob"),
        ));
        let mut aoe = SkillDef::new("nova", "Nova", "AoE", SkillType::Magic);
        aoe.targeting = Targeting::Room;
        aoe.effect = Some(EffectTemplate::Damage { dice: "1d6".into() });
        assert!(resolve_skill_targets(&world, actor, &aoe, None).is_empty());

        let _ = world.insert(actor, (Position::new(normal_room),));
        let _shopkeeper = world.spawn((
            Name("Keeper".into()),
            Position::new(normal_room),
            Health::new(50),
            crate::Npc::new("keeper"),
            crate::Shopkeeper {
                shop_id: "shop".into(),
            },
        ));
        let bandit = world.spawn((
            Name("Bandit".into()),
            Position::new(normal_room),
            Health::new(50),
            crate::Npc::new("bandit"),
        ));
        let targets = resolve_skill_targets(&world, actor, &aoe, None);
        assert_eq!(targets, vec![bandit]);
    }
}
