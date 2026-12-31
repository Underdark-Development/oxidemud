use oxide_core as core;
use oxide_core::{AccessLevel, World, get_pos_room};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "craft",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Craft an item using a known recipe",
            body: Some("Usage:\n  craft <recipe>\n  craft iron_dagger"),
        },
        handler: cmd_craft,
    });
    server.register_command(Command {
        name: "use",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Use a skill, potion, or item",
            body: Some(
                "Usage:\n  use <skill_or_item> [target]\n  use bash goblin\n  use healing_potion",
            ),
        },
        handler: cmd_use,
    });
    server.register_command(Command {
        name: "cast",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Cast a spell",
            body: Some("Usage:\n  cast <spell> [target]\n  cast fireball goblin\n  cast heal self"),
        },
        handler: cmd_cast,
    });
    server.register_command(Command {
        name: "quaff",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Drink a potion",
            body: Some("Usage:\n  quaff <potion>\n  quaff healing potion"),
        },
        handler: cmd_quaff,
    });
    server.register_command(Command {
        name: "recite",
        aliases: &["read"],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Recite a magical scroll",
            body: Some("Usage:\n  recite <scroll> [target]\n  recite scroll of recall"),
        },
        handler: cmd_recite,
    });
    server.register_command(Command {
        name: "zap",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Zap a magic wand",
            body: Some("Usage:\n  zap <wand> [target]\n  zap wand goblin"),
        },
        handler: cmd_zap,
    });
    server.register_command(Command {
        name: "eat",
        aliases: &["consume"],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Eat a food item",
            body: Some("Usage:\n  eat <food>\n  eat bread"),
        },
        handler: cmd_eat,
    });
    server.register_command(Command {
        name: "drink",
        aliases: &["sip"],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Drink from a waterskin or fluid source",
            body: Some(
                "Usage:\n  drink <container_or_source>\n  drink waterskin\n  drink fountain",
            ),
        },
        handler: cmd_drink,
    });
    server.register_command(Command {
        name: "fill",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Abilities",
        help: CommandHelp {
            short: "Fill a waterskin or drink container",
            body: Some("Usage:\n  fill <container> [source]\n  fill waterskin fountain"),
        },
        handler: cmd_fill,
    });
}

pub fn cmd_craft(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let recipe_input = args.trim();
    if recipe_input.is_empty() {
        conn.send_line("Craft what recipe?");
        return;
    }

    let recipe_input_lower = recipe_input.to_lowercase();
    let lr = match world.query_one::<&core::LearnedRecipes>(entity) {
        Ok(mut q) => q.get().cloned().unwrap_or_default(),
        Err(_) => core::LearnedRecipes::new(),
    };

    let mut candidates = Vec::new();
    for recipe_id in &lr.recipes {
        if let Some(recipe) = templates.recipes.get(recipe_id)
            && (recipe.name.to_lowercase().starts_with(&recipe_input_lower)
                || recipe_id.to_lowercase().starts_with(&recipe_input_lower))
        {
            candidates.push((recipe_id.clone(), recipe.name.clone()));
        }
    }

    if candidates.is_empty() {
        conn.send_line(&format!(
            "You don't know any recipe matching '{}'.",
            recipe_input
        ));
        return;
    }

    if candidates.len() > 1 {
        let names: Vec<String> = candidates.iter().map(|(_, name)| name.clone()).collect();
        conn.send_line(&format!("Which recipe did you mean? {}", names.join(", ")));
        return;
    }

    let (recipe_id, _) = &candidates[0];
    match core::craft_recipe(world, entity, recipe_id, &templates) {
        Ok(msg) => {
            conn.send_line(&msg);
            super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
        }
        Err(err) => conn.send_line(&format!("Error: {}", err)),
    }
}

fn parse_quoted_or_first_token(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(quote) = trimmed.chars().next().filter(|&c| c == '\'' || c == '"') {
        let rest = &trimmed[quote.len_utf8()..];
        if let Some(end_idx) = rest.find(quote) {
            let token = &rest[..end_idx];
            let after = rest[end_idx + quote.len_utf8()..].trim_start();
            return Some((token, after));
        }
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((tok, rest)) => Some((tok, rest.trim())),
        None => Some((trimmed, "")),
    }
}

pub fn cmd_use(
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

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let (skill_input, remaining_args) = match parse_quoted_or_first_token(args) {
        Some(pair) => pair,
        None => {
            conn.send_line("Use what skill?");
            return;
        }
    };

    let target_arg = remaining_args.split_whitespace().next();

    let skill_id = match templates.resolve_skill(skill_input, None) {
        Ok(id) => id,
        Err(core::templates::SkillResolveError::NotFound) => {
            conn.send_line(&format!(
                "You don't know any skill named '{}'.",
                skill_input
            ));
            return;
        }
        Err(core::templates::SkillResolveError::Multiple(candidates)) => {
            let names: Vec<&str> = candidates.iter().map(|(id, _)| id.as_str()).collect();
            conn.send_line(&format!("Which skill did you mean? {}", names.join(", ")));
            return;
        }
    };

    let skill_def = match templates.skills.get(&skill_id) {
        Some(def) => def,
        None => {
            conn.send_line("Error: Skill definition not found in registry.");
            return;
        }
    };

    if skill_def.is_spell {
        conn.send_line("That is a spell! Use 'cast' instead.");
        return;
    }

    if skill_def.is_passive() {
        conn.send_line("That is a passive skill and triggers automatically.");
        return;
    }

    execute_skill_or_spell(
        world, conn, entity, &templates, skill_def, target_arg, args, registry, false,
    );
}

#[allow(clippy::too_many_arguments)]
fn execute_skill_or_spell(
    world: &mut World,
    conn: &mut dyn Connection,
    entity: core::Entity,
    templates: &core::templates::TemplateRegistry,
    skill_def: &core::SkillDef,
    target_arg: Option<&str>,
    args: &str,
    registry: &ConnectionRegistry,
    is_cast: bool,
) {
    let target_entity = if let Some(target_name) = target_arg {
        if target_name.eq_ignore_ascii_case("self") || target_name.eq_ignore_ascii_case("me") {
            Some(entity)
        } else {
            let room = match get_pos_room(world, entity) {
                Some(r) => r,
                None => {
                    conn.send_line("You are nowhere.");
                    return;
                }
            };

            let occupants = core::util::entities_in_room(world, room);
            let observer_access = conn.access_level();
            let mut matched = None;
            for occupant in occupants {
                if occupant == entity {
                    continue;
                }
                if !super::common::can_observer_see_entity(world, entity, observer_access, occupant)
                {
                    continue;
                }
                let has_health = world
                    .query_one::<&core::Health>(occupant)
                    .is_ok_and(|mut q| q.get().is_some());
                if !has_health {
                    continue;
                }
                if let Ok(mut q_name) = world.query_one::<&core::Name>(occupant)
                    && let Some(name) = q_name.get()
                    && name
                        .0
                        .to_lowercase()
                        .starts_with(&target_name.to_lowercase())
                {
                    matched = Some(occupant);
                    break;
                }
            }
            if matched.is_none() {
                conn.send_line(&format!("You don't see '{}' here.", target_name));
                return;
            }
            matched
        }
    } else {
        None
    };

    // The Void is disconnected: occupants other than staff are gagged from
    // invoking any skill or skill-triggering cast/use.
    if core::is_void_isolated(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if let Err(err) = core::can_use_skill(world, entity, skill_def, target_entity) {
        conn.send_line(&err);
        return;
    }

    let is_offensive = core::is_skill_offensive(skill_def);
    if is_offensive {
        let is_imm_plus = conn.access_level() >= AccessLevel::Immortal
            || core::effective_access_level(world, entity) >= AccessLevel::Immortal;
        if !is_imm_plus
            && let Some(room) = get_pos_room(world, entity)
            && world
                .query_one::<&core::RoomFlags>(room)
                .ok()
                .and_then(|mut q| q.get().map(|f| f.is_safe()))
                .unwrap_or(false)
        {
            conn.send_line("Violence is not permitted here.");
            return;
        }
        if let Some(t) = target_entity {
            if world
                .query_one::<&core::Switched>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|s| s.original_entity))
                == Some(t)
            {
                conn.send_line("You cannot attack your own body.");
                return;
            }
            if !is_imm_plus
                && !core::game_rules().combat.pvp_enabled
                && world
                    .query_one::<&core::Player>(t)
                    .is_ok_and(|mut q| q.get().is_some())
            {
                conn.send_line("You cannot attack other players yet.");
                return;
            }
            core::clear_reclaim_grace(world, entity);
        }
    }

    let cast_ms = if skill_def.cast_time_ms > 0 {
        skill_def.cast_time_ms
    } else {
        skill_def
            .params
            .get("cast_time_ms")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
    };

    if cast_ms > 0 {
        if let Err(err) = core::try_transition_player_state(
            world,
            entity,
            core::PlayerStateTrigger::Cast {
                duration_ms: cast_ms,
            },
        ) {
            conn.send_line(err);
            return;
        }
        let _ = world.insert(
            entity,
            (core::PendingCast {
                skill_id: skill_def.id.clone(),
                target: target_entity,
                args: args.to_string(),
                is_dynamic_spell: false,
            },),
        );
        conn.send_line(&format!("You begin casting {}...", skill_def.name));
        if let Ok(mut q_name) = world.query_one::<&core::Name>(entity)
            && let Some(name) = q_name.get()
            && let Some(room) = get_pos_room(world, entity)
        {
            let msg = format!("{} begins casting {}...", name.0, skill_def.name);
            let someone_msg = format!("Someone begins casting {}...", skill_def.name);
            registry.broadcast_to_room_perceived(
                world,
                room,
                entity,
                false,
                &format!("{msg}\r\n"),
                Some(&format!("{someone_msg}\r\n")),
            );
        }
        return;
    }

    let is_aoe = matches!(
        skill_def.targeting,
        core::Targeting::Room | core::Targeting::Area { .. }
    );
    let resolved_targets = if is_aoe {
        let list = core::resolve_skill_targets(world, entity, skill_def, target_entity);
        if list.is_empty() && is_offensive {
            conn.send_line("There are no valid targets here.");
            return;
        }
        list
    } else {
        vec![target_entity.unwrap_or(entity)]
    };

    let _ = core::deduct_resource_cost(world, entity, &skill_def.cost);

    let verb = if is_cast { "cast" } else { "use" };
    let verb_third = if is_cast { "casts" } else { "uses" };
    conn.send_line(&format!("You {verb} {}!", skill_def.name));

    if let Ok(mut q_name) = world.query_one::<&core::Name>(entity)
        && let Some(name) = q_name.get()
        && let Some(room) = get_pos_room(world, entity)
    {
        let msg = format!("{} {verb_third} {}!", name.0, skill_def.name);
        let someone_msg = format!("Someone {verb_third} {}!", skill_def.name);
        registry.broadcast_to_room_perceived(
            world,
            room,
            entity,
            false,
            &format!("{msg}\r\n"),
            Some(&format!("{someone_msg}\r\n")),
        );
    }

    if skill_def.effect.is_some() {
        for &target_ent in &resolved_targets {
            let eff_target = if matches!(skill_def.targeting, core::Targeting::SelfTarget) {
                target_entity
            } else {
                Some(target_ent)
            };
            let msgs =
                core::apply_skill_def_effect(world, entity, eff_target, skill_def, templates);
            for msg in msgs {
                conn.send_line(&msg);
            }
        }
        let is_player_attacker = world
            .query_one::<&core::Player>(entity)
            .is_ok_and(|mut q| q.get().is_some());
        if is_player_attacker {
            for recipient in core::eligible_group_members_in_room(world, entity) {
                if world
                    .query_one::<&core::Player>(recipient)
                    .is_ok_and(|mut q| q.get().is_some())
                {
                    for msg in oxide_server::award_xp(world, recipient) {
                        if recipient == entity {
                            conn.send_line(&msg);
                        } else if let Some(tx) = registry.sender(recipient) {
                            let _ = tx.send(format!("{msg}\r\n").into_bytes());
                        }
                    }
                }
            }
        }
    }

    // Invoke AoE scripts once (they iterate targets themselves) and set fallback
    // cooldown AFTER script execution so scripts checking `is_on_cooldown` don't
    // immediately abort on their own cooldown.
    if let Some(ref script) = skill_def.script
        && !script.is_empty()
        && let Some(bridge) = core::get_scripting_bridge()
    {
        if is_aoe {
            if bridge
                .execute_use_skill(script, entity, target_entity, world)
                .is_err()
            {
                conn.send_line(&format!("{} failed to take effect.", skill_def.name));
            }
        } else {
            for &target_ent in &resolved_targets {
                let eff_target = if matches!(skill_def.targeting, core::Targeting::SelfTarget) {
                    target_entity
                } else {
                    Some(target_ent)
                };
                if bridge
                    .execute_use_skill(script, entity, eff_target, world)
                    .is_err()
                {
                    conn.send_line(&format!("{} failed to take effect.", skill_def.name));
                }
            }
        }
    }

    if skill_def.cooldown_secs > 0 {
        let mut cd_comp = world
            .query_one::<&core::SkillCooldowns>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();
        if cd_comp.cooldowns.get(&skill_def.id).copied().unwrap_or(0) == 0 {
            cd_comp
                .cooldowns
                .insert(skill_def.id.clone(), skill_def.cooldown_secs);
            let _ = world.insert(entity, (cd_comp, core::Dirty));
        }
    }

    if let Some(new_rank) = core::try_improve_skill_on_use(world, entity, skill_def, true) {
        conn.send_line(&format!(
            "You have become better at {}! ({}%)",
            skill_def.name, new_rank
        ));
    }
}

pub fn cmd_cast(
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

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let (skill_input, remaining_args) = match parse_quoted_or_first_token(args) {
        Some(pair) => pair,
        None => {
            conn.send_line("Cast what spell?");
            return;
        }
    };

    let dynamic_spell = core::with_dynamic_skills(|reg| reg.find_spell(skill_input).cloned());
    if let Some(spell) = dynamic_spell {
        if core::is_void_isolated(world, entity) {
            conn.send_line("You cannot do that right now");
            return;
        }
        if let Ok(mut q_state) = world.query_one::<&core::PlayerState>(entity)
            && let Some(ps) = q_state.get()
        {
            match ps {
                core::PlayerState::Dead | core::PlayerState::Resting(core::RestState::Dead) => {
                    conn.send_line("You cannot do that while dead.");
                    return;
                }
                core::PlayerState::Stunned { .. } => {
                    conn.send_line("You are stunned!");
                    return;
                }
                core::PlayerState::Casting { .. } => {
                    conn.send_line("You are already casting a spell.");
                    return;
                }
                core::PlayerState::Resting(
                    core::RestState::Sleeping | core::RestState::Unconscious,
                ) => {
                    conn.send_line("You cannot do that while sleeping or unconscious.");
                    return;
                }
                _ => {}
            }
        }
        if let Err(msg) = oxide_server::check_command_restrictions(
            world,
            entity,
            None,
            false,
            &spell.restrictions,
        ) {
            conn.send_line(&msg);
            return;
        }
        if let Some(bridge) = core::get_scripting_bridge() {
            let _ = bridge.execute_script_skill(&spell.script, entity, remaining_args, world);
            return;
        }
    }

    let skill_id = match templates.resolve_skill(skill_input, None) {
        Ok(id) => id,
        Err(core::templates::SkillResolveError::NotFound) => {
            conn.send_line(&format!(
                "You don't know any spell named '{}'.",
                skill_input
            ));
            return;
        }
        Err(core::templates::SkillResolveError::Multiple(candidates)) => {
            let names: Vec<&str> = candidates.iter().map(|(id, _)| id.as_str()).collect();
            conn.send_line(&format!("Which spell did you mean? {}", names.join(", ")));
            return;
        }
    };

    let skill_def = match templates.skills.get(&skill_id) {
        Some(def) => def,
        None => {
            conn.send_line("Error: Spell definition not found in registry.");
            return;
        }
    };

    if !skill_def.is_spell {
        conn.send_line("That is not a spell! Use the skill directly instead.");
        return;
    }

    let target_arg = remaining_args.split_whitespace().next();
    execute_skill_or_spell(
        world, conn, entity, &templates, skill_def, target_arg, args, registry, true,
    );
}

struct ConsumeRequest {
    item: core::Entity,
    consumable: core::components::Consumable,
    room: Option<core::Entity>,
    target_entity: Option<core::Entity>,
    action_line: String,
}

fn consume_item_effects(
    world: &mut World,
    conn: &mut dyn Connection,
    entity: core::Entity,
    req: ConsumeRequest,
) {
    let ConsumeRequest {
        item,
        mut consumable,
        room,
        target_entity,
        action_line,
    } = req;
    if let Err(msg) = super::items::check_item_restrictions_for_item(world, entity, item) {
        conn.send_line(&msg);
        return;
    }

    let has_script = consumable
        .effect_script
        .as_deref()
        .is_some_and(|s| !s.is_empty());

    if (has_script
        || matches!(
            consumable.kind,
            core::components::ConsumableKind::Scroll | core::components::ConsumableKind::Wand
        ))
        && core::is_void_isolated(world, entity)
    {
        conn.send_line("You cannot do that right now");
        return;
    }

    if let Some(target) = target_entity
        && target != entity
        && matches!(
            consumable.kind,
            core::components::ConsumableKind::Scroll | core::components::ConsumableKind::Wand
        )
    {
        let actor_room = get_pos_room(world, entity);
        let target_room = get_pos_room(world, target);
        if !world.contains(target) || actor_room.is_none() || target_room != actor_room {
            conn.send_line("Your target is no longer here.");
            return;
        }
        let target_dead = world
            .query_one::<&core::PlayerState>(target)
            .ok()
            .and_then(|mut q| {
                q.get().map(|ps| {
                    matches!(
                        ps,
                        core::PlayerState::Dead | core::PlayerState::Resting(core::RestState::Dead)
                    )
                })
            })
            .unwrap_or(false);
        if target_dead {
            conn.send_line("You cannot target the dead.");
            return;
        }
        let is_offensive = consumable.kind == core::components::ConsumableKind::Wand
            || (has_script
                && consumable.restore_health == 0
                && consumable.restore_mana == 0
                && consumable.restore_stamina == 0);
        if is_offensive {
            let actor_access = conn.access_level();
            if actor_access < core::AccessLevel::Immortal
                && let Some(r) = actor_room
                && world
                    .query_one::<&core::RoomFlags>(r)
                    .ok()
                    .and_then(|mut q| q.get().map(|f| f.is_safe()))
                    .unwrap_or(false)
            {
                conn.send_line("Violence is not permitted here.");
                return;
            }
            if !core::game_rules().combat.pvp_enabled
                && world.has::<core::Player>(entity)
                && world.has::<core::Player>(target)
            {
                conn.send_line("Player vs player combat is disabled.");
                return;
            }
        }
    }

    if !consumable.replenishable {
        consumable.charges = consumable.charges.saturating_sub(1);
    }

    conn.send_line(&action_line);

    if consumable.restore_health > 0
        && let Ok(mut q) = world.query_one::<&mut core::Health>(entity)
        && let Some(hp) = q.get()
    {
        hp.current = (hp.current + consumable.restore_health).min(hp.max);
        conn.send_line(&format!(
            "You feel a wave of healing energy (+{} HP).",
            consumable.restore_health
        ));
    }
    if consumable.restore_mana > 0
        && let Ok(mut q) = world.query_one::<&mut core::Mana>(entity)
        && let Some(mp) = q.get()
    {
        let restore = u16::try_from(consumable.restore_mana).unwrap_or(u16::MAX);
        mp.current = mp.current.saturating_add(restore).min(mp.max);
        conn.send_line(&format!(
            "Your mind clears and mana restores (+{} MP).",
            consumable.restore_mana
        ));
    }
    if consumable.restore_stamina > 0 {
        if let Ok(mut q) = world.query_one::<&mut core::Stamina>(entity)
            && let Some(st) = q.get()
        {
            let restore = u16::try_from(consumable.restore_stamina).unwrap_or(u16::MAX);
            st.current = st.current.saturating_add(restore).min(st.max);
            conn.send_line(&format!(
                "Vigor returns to your limbs (+{} Stamina).",
                consumable.restore_stamina
            ));
        }
    } else if consumable.kind == core::components::ConsumableKind::Food
        && consumable.restore_health <= 0
        && consumable.restore_mana <= 0
        && !has_script
        && let Ok(mut q) = world.query_one::<&mut core::Stamina>(entity)
        && let Some(st) = q.get()
    {
        st.current = st.current.saturating_add(15).min(st.max);
        conn.send_line("You feel nourished (+15 Stamina).");
    }

    if let Some(ref script) = consumable.effect_script
        && !script.is_empty()
        && let Some(bridge) = core::get_scripting_bridge()
    {
        let _ = bridge.execute_use_skill(script, entity, target_entity, world);
    }

    if !consumable.replenishable && consumable.is_empty() {
        let mut removed_from_inv = false;
        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            let before = inv.0.len();
            inv.0.retain(|&e| e != item);
            removed_from_inv = inv.0.len() < before;
        }
        let mut removed_from_room = false;
        if !removed_from_inv
            && let Some(room_ent) = room
            && let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room_ent)
            && let Some(floor) = q.get()
        {
            let before = floor.0.len();
            floor.0.retain(|&e| e != item);
            removed_from_room = floor.0.len() < before;
        }
        let _ = world.despawn(item);
        if let Some(ref dep_tmpl_id) = consumable.depleted_template
            && let Some(templates) = oxide_server::get_templates()
            && let Some(tmpl) = templates.items.get(dep_tmpl_id)
        {
            let depleted = tmpl.spawn(world);
            if removed_from_room {
                if let Some(room_ent) = room
                    && let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room_ent)
                    && let Some(floor) = q.get()
                {
                    floor.0.push(depleted);
                    conn.send_line(&format!("{} is left behind.", tmpl.name));
                }
            } else if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
                && let Some(inv) = q.get()
            {
                inv.0.push(depleted);
                conn.send_line(&format!("You are left holding {}.", tmpl.name));
            }
        }
    } else {
        let _ = world.insert(item, (consumable,));
    }
    let _ = world.insert(entity, (core::Dirty,));
}

enum ItemTargetParse {
    Matched {
        item: core::Entity,
        target: Option<core::Entity>,
    },
    NoItem,
    TargetNotFound(String),
}

fn find_visible_target_in_room(
    world: &World,
    observer: core::Entity,
    observer_access: AccessLevel,
    room: core::Entity,
    query: &str,
) -> Option<core::Entity> {
    let mut candidates: Vec<(String, core::Entity)> = Vec::new();
    for occ in core::util::entities_in_room(world, room) {
        if occ == observer {
            continue;
        }
        let is_npc = world
            .query_one::<&core::Npc>(occ)
            .ok()
            .is_some_and(|mut q| q.get().is_some());
        let is_player = world
            .query_one::<&core::Player>(occ)
            .ok()
            .is_some_and(|mut q| q.get().is_some());
        if !is_npc && !is_player {
            continue;
        }
        if !super::common::can_observer_see_entity(world, observer, observer_access, occ) {
            continue;
        }
        if let Some(name) = core::get_entity_name(world, occ) {
            candidates.push((name, occ));
        }
    }
    match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(e) => Some(e),
        core::trie::TrieMatch::Many(items) => items.into_iter().next(),
        core::trie::TrieMatch::None => None,
    }
}

fn resolve_item_and_room_target(
    world: &World,
    entity: core::Entity,
    observer_access: AccessLevel,
    input: &str,
) -> ItemTargetParse {
    if let Some(item) = super::common::find_item_in_inventory(world, entity, input) {
        return ItemTargetParse::Matched { item, target: None };
    }

    let room = get_pos_room(world, entity);
    let mut missing_target: Option<String> = None;

    for (idx, ch) in input.char_indices().rev() {
        if !ch.is_whitespace() {
            continue;
        }
        let left = input[..idx].trim();
        let right = input[idx..].trim();
        if left.is_empty() || right.is_empty() {
            continue;
        }
        if let Some(item) = super::common::find_item_in_inventory(world, entity, left) {
            if let Some(r) = room
                && let Some(target) =
                    find_visible_target_in_room(world, entity, observer_access, r, right)
            {
                return ItemTargetParse::Matched {
                    item,
                    target: Some(target),
                };
            }
            if missing_target.is_none() {
                missing_target = Some(right.to_string());
            }
        }
    }

    match missing_target {
        Some(t) => ItemTargetParse::TargetNotFound(t),
        None => ItemTargetParse::NoItem,
    }
}

pub fn cmd_quaff(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let item_name = args.trim();
    if item_name.is_empty() {
        conn.send_line("Quaff what potion?");
        return;
    }

    let item = match super::common::find_item_in_inventory(world, entity, item_name) {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that potion.");
            return;
        }
    };

    let item_display_name =
        core::get_entity_name(world, item).unwrap_or_else(|| "potion".to_string());

    let consumable = match world.query_one::<&core::components::Consumable>(item) {
        Ok(mut q) => match q.get() {
            Some(c) => c.clone(),
            None => {
                conn.send_line(&format!("You cannot quaff the {item_display_name}."));
                return;
            }
        },
        Err(_) => {
            conn.send_line(&format!("You cannot quaff the {item_display_name}."));
            return;
        }
    };

    if consumable.kind != core::components::ConsumableKind::Potion
        && !matches!(consumable.kind, core::components::ConsumableKind::Other(_))
    {
        conn.send_line(&format!("The {item_display_name} is not a potion."));
        return;
    }

    if !consumable.replenishable && consumable.is_empty() {
        conn.send_line(&format!("The {item_display_name} is empty."));
        return;
    }

    consume_item_effects(
        world,
        conn,
        entity,
        ConsumeRequest {
            item,
            consumable,
            room: None,
            target_entity: None,
            action_line: format!("You quaff the {item_display_name}."),
        },
    );
}

pub fn cmd_recite(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    if input.is_empty() {
        conn.send_line("Recite what scroll?");
        return;
    }

    let (item, target_entity) =
        match resolve_item_and_room_target(world, entity, conn.access_level(), input) {
            ItemTargetParse::Matched { item, target } => (item, target),
            ItemTargetParse::TargetNotFound(target_name) => {
                conn.send_line(&format!("You don't see '{}' here.", target_name));
                return;
            }
            ItemTargetParse::NoItem => {
                conn.send_line("You don't have that scroll.");
                return;
            }
        };

    let item_display_name =
        core::get_entity_name(world, item).unwrap_or_else(|| "scroll".to_string());

    let consumable = match world.query_one::<&core::components::Consumable>(item) {
        Ok(mut q) => match q.get() {
            Some(c) => c.clone(),
            None => {
                conn.send_line(&format!("You cannot recite the {item_display_name}."));
                return;
            }
        },
        Err(_) => {
            conn.send_line(&format!("You cannot recite the {item_display_name}."));
            return;
        }
    };

    if consumable.kind != core::components::ConsumableKind::Scroll {
        conn.send_line(&format!("The {item_display_name} is not a scroll."));
        return;
    }

    if !consumable.replenishable && consumable.is_empty() {
        conn.send_line(&format!("The {item_display_name} has no magic left."));
        return;
    }

    let remaining = if consumable.replenishable {
        consumable.charges
    } else {
        consumable.charges.saturating_sub(1)
    };
    let action_line = if !consumable.replenishable && remaining == 0 {
        format!(
            "You recite the mystic words upon the {item_display_name}. As you finish, the parchment bursts into glowing ash!"
        )
    } else {
        format!("You recite the mystic words upon the {item_display_name}.")
    };

    consume_item_effects(
        world,
        conn,
        entity,
        ConsumeRequest {
            item,
            consumable,
            room: None,
            target_entity,
            action_line,
        },
    );
}

pub fn cmd_zap(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    if input.is_empty() {
        conn.send_line("Zap what wand?");
        return;
    }

    let (item, explicit_target) =
        match resolve_item_and_room_target(world, entity, conn.access_level(), input) {
            ItemTargetParse::Matched { item, target } => (item, target),
            ItemTargetParse::TargetNotFound(target_name) => {
                conn.send_line(&format!("You don't see '{}' here.", target_name));
                return;
            }
            ItemTargetParse::NoItem => {
                conn.send_line("You don't have that wand.");
                return;
            }
        };

    let item_display_name =
        core::get_entity_name(world, item).unwrap_or_else(|| "wand".to_string());

    let consumable = match world.query_one::<&core::components::Consumable>(item) {
        Ok(mut q) => match q.get() {
            Some(c) => c.clone(),
            None => {
                conn.send_line(&format!("You cannot zap the {item_display_name}."));
                return;
            }
        },
        Err(_) => {
            conn.send_line(&format!("You cannot zap the {item_display_name}."));
            return;
        }
    };

    if consumable.kind != core::components::ConsumableKind::Wand {
        conn.send_line(&format!("The {item_display_name} is not a wand."));
        return;
    }

    if !consumable.replenishable && consumable.is_empty() {
        conn.send_line("The wand sputters with a faint whisper of smoke and does nothing.");
        return;
    }

    let target_entity = if explicit_target.is_some() {
        explicit_target
    } else {
        world
            .query_one::<&core::CombatState>(entity)
            .ok()
            .and_then(|mut q| match q.get() {
                Some(core::CombatState::Engaged { target, .. }) => Some(*target),
                _ => None,
            })
    };

    let remaining = if consumable.replenishable {
        consumable.charges
    } else {
        consumable.charges.saturating_sub(1)
    };
    let max_charges = consumable.max_charges;

    consume_item_effects(
        world,
        conn,
        entity,
        ConsumeRequest {
            item,
            consumable,
            room: None,
            target_entity,
            action_line: format!(
                "You point the {item_display_name} and zap it! A streak of arcane energy shoots forth! ({remaining}/{max_charges} charges remaining)"
            ),
        },
    );
}

pub fn cmd_eat(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    if input.is_empty() {
        conn.send_line("Eat what?");
        return;
    }

    let item = match super::common::find_item_in_inventory(world, entity, input) {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that food.");
            return;
        }
    };

    let item_display_name =
        core::get_entity_name(world, item).unwrap_or_else(|| "food".to_string());

    let consumable = match world.query_one::<&core::components::Consumable>(item) {
        Ok(mut q) => match q.get() {
            Some(c) => c.clone(),
            None => {
                conn.send_line(&format!("You cannot eat the {item_display_name}."));
                return;
            }
        },
        Err(_) => {
            conn.send_line(&format!("You cannot eat the {item_display_name}."));
            return;
        }
    };

    if consumable.kind != core::components::ConsumableKind::Food {
        conn.send_line(&format!("The {item_display_name} is not edible."));
        return;
    }

    if !consumable.replenishable && consumable.is_empty() {
        conn.send_line(&format!("The {item_display_name} is completely consumed."));
        return;
    }

    consume_item_effects(
        world,
        conn,
        entity,
        ConsumeRequest {
            item,
            consumable,
            room: None,
            target_entity: None,
            action_line: format!("You eat the {item_display_name}."),
        },
    );
}

pub fn cmd_drink(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let target_item = if input.is_empty() {
        super::common::find_item_in_inventory(world, entity, "waterskin")
            .or_else(|| super::common::find_item_in_room(world, room, "fountain"))
    } else {
        super::common::find_item_in_inv_or_room(world, entity, room, input)
    };

    let item = match target_item {
        Some(i) => i,
        None => {
            conn.send_line("Drink from what?");
            return;
        }
    };

    let item_name = core::get_entity_name(world, item).unwrap_or_else(|| "source".to_string());

    if world
        .query_one::<&core::components::DrinkContainer>(item)
        .is_ok_and(|mut q| q.get().is_some())
    {
        if let Err(msg) = super::items::check_item_restrictions_for_item(world, entity, item) {
            conn.send_line(&msg);
            return;
        }
        if let Ok(mut q) = world.query_one::<&mut core::components::DrinkContainer>(item)
            && let Some(dc) = q.get()
        {
            if !dc.replenishable && dc.charges == 0 {
                conn.send_line(&format!("The {item_name} is empty."));
                return;
            }
            let liquid = dc.liquid_type.clone();
            if dc.replenishable {
                conn.send_line(&format!(
                    "You drink a refreshing draught of {liquid} from the {item_name}."
                ));
            } else {
                dc.charges = dc.charges.saturating_sub(1);
                conn.send_line(&format!(
                        "You drink a refreshing draught of {liquid} from the {item_name}. ({}/{} charges remaining)",
                        dc.charges, dc.max_charges
                    ));
            }
        }
        let _ = world.insert(entity, (core::Dirty,));
        return;
    }

    let consumable = world
        .query_one::<&core::components::Consumable>(item)
        .ok()
        .and_then(|mut q| q.get().cloned());
    if let Some(c) = consumable
        && c.kind == core::components::ConsumableKind::Drink
    {
        if !c.replenishable && c.is_empty() {
            conn.send_line(&format!("The {item_name} is empty."));
            return;
        }
        let liquid = c.liquid_type.as_deref().unwrap_or("beverage").to_string();
        consume_item_effects(
            world,
            conn,
            entity,
            ConsumeRequest {
                item,
                consumable: c,
                room: Some(room),
                target_entity: None,
                action_line: format!("You drink the {liquid} from the {item_name}."),
            },
        );
        return;
    }

    conn.send_line(&format!("You cannot drink from the {item_name}."));
}

pub fn cmd_fill(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    if input.is_empty() {
        conn.send_line("Fill what container?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let pos = input
        .as_bytes()
        .windows(6)
        .position(|w| w.eq_ignore_ascii_case(b" from "));
    let (cont_query, source_query) = match pos {
        Some(p) => (input[..p].trim(), Some(input[p + 6..].trim())),
        None => match input.split_once(char::is_whitespace) {
            Some((c, s)) => (c.trim(), Some(s.trim())),
            None => (input, None),
        },
    };

    let container_item = match super::common::find_item_in_inventory(world, entity, cont_query) {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that container in your inventory.");
            return;
        }
    };

    let container_name =
        core::get_entity_name(world, container_item).unwrap_or_else(|| "container".to_string());

    let source_item = if let Some(sq) = source_query {
        super::common::find_item_in_room(world, room, sq)
    } else {
        super::common::find_item_in_room(world, room, "fountain")
            .or_else(|| super::common::find_item_in_room(world, room, "well"))
            .or_else(|| super::common::find_item_in_room(world, room, "water"))
    };

    let source_item = match source_item {
        Some(s) => s,
        None => {
            conn.send_line("There is no fluid source here to fill from.");
            return;
        }
    };

    if source_item == container_item {
        conn.send_line("You cannot fill a container from itself.");
        return;
    }

    let source_name =
        core::get_entity_name(world, source_item).unwrap_or_else(|| "fluid source".to_string());

    let source_info = if let Some(dc) = world
        .query_one::<&core::components::DrinkContainer>(source_item)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if !dc.replenishable && dc.charges == 0 {
            conn.send_line(&format!("The {source_name} is empty."));
            return;
        }
        (dc.liquid_type, dc.charges, dc.replenishable, true)
    } else if let Some(c) = world
        .query_one::<&core::components::Consumable>(source_item)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if c.kind != core::components::ConsumableKind::Drink {
            conn.send_line(&format!("You cannot fill anything from the {source_name}."));
            return;
        }
        if !c.replenishable && c.is_empty() {
            conn.send_line(&format!("The {source_name} is empty."));
            return;
        }
        (
            c.liquid_type.unwrap_or_else(|| "water".to_string()),
            c.charges,
            c.replenishable,
            false,
        )
    } else {
        conn.send_line(&format!("You cannot fill anything from the {source_name}."));
        return;
    };

    let (source_liquid, source_charges, source_replenishable, source_is_dc) = source_info;

    let transfer = match world.query_one::<&mut core::components::DrinkContainer>(container_item) {
        Ok(mut q) => match q.get() {
            Some(dc) => {
                if dc.charges >= dc.max_charges {
                    conn.send_line(&format!("The {container_name} is already completely full."));
                    return;
                }
                if dc.charges > 0 && !dc.liquid_type.eq_ignore_ascii_case(&source_liquid) {
                    conn.send_line(&format!(
                        "You cannot mix {source_liquid} with the {} in the {container_name}.",
                        dc.liquid_type
                    ));
                    return;
                }
                let needed = dc.max_charges.saturating_sub(dc.charges);
                let amount = if source_replenishable {
                    needed
                } else {
                    needed.min(source_charges)
                };
                dc.charges = dc.charges.saturating_add(amount);
                dc.liquid_type = source_liquid.clone();
                amount
            }
            None => {
                conn.send_line(&format!("The {container_name} cannot be refilled."));
                return;
            }
        },
        Err(_) => {
            conn.send_line(&format!("The {container_name} cannot be refilled."));
            return;
        }
    };

    if !source_replenishable && transfer > 0 {
        if source_is_dc {
            if let Ok(mut q) = world.query_one::<&mut core::components::DrinkContainer>(source_item)
                && let Some(src_dc) = q.get()
            {
                src_dc.charges = src_dc.charges.saturating_sub(transfer);
            }
        } else {
            let mut empty_after = false;
            if let Ok(mut q) = world.query_one::<&mut core::components::Consumable>(source_item)
                && let Some(src_c) = q.get()
            {
                src_c.charges = src_c.charges.saturating_sub(transfer);
                empty_after = src_c.is_empty();
            }
            if empty_after {
                if let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room)
                    && let Some(floor) = q.get()
                {
                    floor.0.retain(|&e| e != source_item);
                }
                let _ = world.despawn(source_item);
            }
        }
    }

    conn.send_line(&format!(
        "You fill the {container_name} with {source_liquid} from the {source_name}."
    ));
    let _ = world.insert(entity, (core::Dirty,));
}

#[cfg(test)]
mod tests {
    use super::super::test_helpers::*;
    use super::*;

    #[test]
    fn test_use_potion_success() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Health {
                        current: 10,
                        max: 100,
                    },
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("potion_minor_heal".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        cmd_use(&mut world, &mut conn, "use", "potion_minor_heal", &conn_reg);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You use Minor Healing Potion!"))
        );
        assert!(lines.iter().any(|l| l.contains("heal")));

        let mut hp = world.query_one::<&core::Health>(player).unwrap();
        assert!(hp.get().unwrap().current > 10);
    }

    #[test]
    fn test_use_scroll_success() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("scroll_fireball".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        let mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Goblin"),
            core::Health::new(50),
            core::Npc::new("goblin"),
        ));

        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "scroll_fireball Goblin",
            &conn_reg,
        );

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cast Scroll of Fireball!"))
        );

        let mut mob_hp = world.query_one::<&core::Health>(mob).unwrap();
        assert!(mob_hp.get().unwrap().current < 50);
    }

    #[test]
    fn test_cast_offensive_spell_valid_target() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("spell_fireball".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        let mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Orc"),
            core::Health::new(100),
            core::Npc::new("orc"),
        ));

        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "spell_fireball Orc",
            &conn_reg,
        );

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You cast Fireball!")));

        let mut mob_hp = world.query_one::<&core::Health>(mob).unwrap();
        assert!(mob_hp.get().unwrap().current < 100);
    }

    #[test]
    fn test_cast_offensive_spell_dead_target() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("spell_fireball".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        let _dead_mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Orc"),
            core::Health {
                current: 0,
                max: 100,
            },
            core::Npc::new("orc"),
        ));

        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "spell_fireball Orc",
            &conn_reg,
        );

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Your target is already dead."))
        );
    }

    #[test]
    fn test_cmd_cast_leading_whitespace_and_cmd_fill_unicode_safe() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("spell_fireball".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        let mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Orc"),
            core::Health::new(100),
            core::Npc::new("orc"),
        ));

        // Leading whitespace before skill name must not corrupt slice or panic
        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "   spell_fireball Orc",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You cast Fireball!")));
        assert!(
            world
                .query_one::<&core::Health>(mob)
                .unwrap()
                .get()
                .unwrap()
                .current
                < 100
        );

        // Multi-byte UTF-8 character (`İ`) before " from " must not panic
        cmd_fill(
            &mut world,
            &mut conn,
            "fill",
            "İwaterskin from fountain",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You don't have that container"))
        );
    }

    #[test]
    fn test_cmd_use_blocks_safe_room_and_pvp() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        world
            .insert(
                player,
                (
                    core::Mana::new(50),
                    core::LearnedSkills {
                        skills: [("spell_fireball".to_string(), 1)].into_iter().collect(),
                    },
                ),
            )
            .unwrap();

        let other_player = world.spawn((
            core::Player::new(99),
            core::Position::new(room_a),
            core::Name::new("Bob"),
            core::Health::new(100),
            core::PlayerState::Resting(core::RestState::Standing),
        ));
        let _ = other_player;

        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "spell_fireball Bob",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("cannot attack other players"))
        );

        // Mark room_a safe and try casting offensive spell at an NPC
        let _mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Goblin"),
            core::Health::new(100),
            core::Npc::new("goblin"),
        ));
        world
            .insert(room_a, (core::RoomFlags(core::ROOM_SAFE),))
            .unwrap();
        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "spell_fireball Goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Violence is not permitted"))
        );
    }

    #[test]
    fn test_cmd_use_cast_time_enters_casting_and_sets_pending_cast() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        world
            .insert(
                player,
                (core::LearnedSkills {
                    skills: [("slow_heal".to_string(), 1)].into_iter().collect(),
                },),
            )
            .unwrap();

        cmd_cast(&mut world, &mut conn, "cast", "slow_heal", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You begin casting")));

        let ps = world
            .query_one::<&core::PlayerState>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(ps, core::PlayerState::Casting { remaining_ms: 2000 });
        assert!(
            world
                .query_one::<&core::PendingCast>(player)
                .unwrap()
                .get()
                .is_some()
        );
    }

    #[test]
    fn test_consumables_restrictions_food_restore_drink_replenishable_and_fill() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.items.insert(
                "phase4_lvl5_potion".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_lvl5_potion".to_string(),
                    name: "High Elixir".to_string(),
                    item_type: "potion".to_string(),
                    level_requirement: 5,
                    ..Default::default()
                },
            );
            reg.items.insert(
                "phase4_empty_cup".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_empty_cup".to_string(),
                    name: "Empty Cup".to_string(),
                    item_type: "misc".to_string(),
                    ..Default::default()
                },
            );
        })
        .unwrap();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        world
            .insert(
                player,
                (
                    core::Level(1),
                    core::Health {
                        current: 50,
                        max: 100,
                    },
                    core::Mana {
                        current: 20,
                        max: 100,
                    },
                    core::Stamina {
                        current: 30,
                        max: 100,
                    },
                    core::Inventory::new(),
                ),
            )
            .unwrap();
        world
            .insert(room_a, (core::FloorItems::default(),))
            .unwrap();

        // 1. Restricted potion fails for level 1 player
        let high_pot = world.spawn((
            core::Name::new("High Elixir"),
            core::Item::new("phase4_lvl5_potion"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Potion,
                charges: 1,
                max_charges: 1,
                effect_script: None,
                restore_health: 25,
                restore_mana: 0,
                restore_stamina: 0,
                depleted_template: None,
                replenishable: false,
                liquid_type: None,
            },
        ));
        world
            .query_one::<&mut core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .push(high_pot);

        cmd_quaff(&mut world, &mut conn, "quaff", "elixir", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("at least level 5")));
        assert_eq!(
            world
                .query_one::<&core::components::Consumable>(high_pot)
                .unwrap()
                .get()
                .unwrap()
                .charges,
            1
        );

        // 2. Eat with HP+MP restores both; plain food restores +15 stamina fallback
        let feast = world.spawn((
            core::Name::new("Magic Pie"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Food,
                charges: 1,
                max_charges: 1,
                effect_script: None,
                restore_health: 15,
                restore_mana: 10,
                restore_stamina: 0,
                depleted_template: Some("phase4_empty_cup".to_string()),
                replenishable: false,
                liquid_type: None,
            },
        ));
        let bread = world.spawn((
            core::Name::new("Hard Bread"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Food,
                charges: 1,
                max_charges: 1,
                effect_script: None,
                restore_health: 0,
                restore_mana: 0,
                restore_stamina: 0,
                depleted_template: None,
                replenishable: false,
                liquid_type: None,
            },
        ));
        {
            let mut inv_q = world.query_one::<&mut core::Inventory>(player).unwrap();
            let inv = inv_q.get().unwrap();
            inv.0.push(feast);
            inv.0.push(bread);
        }

        cmd_eat(&mut world, &mut conn, "eat", "pie", &conn_reg);
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::Health>(player)
                .unwrap()
                .get()
                .unwrap()
                .current,
            65
        );
        assert_eq!(
            world
                .query_one::<&core::Mana>(player)
                .unwrap()
                .get()
                .unwrap()
                .current,
            30
        );
        assert!(
            world
                .query_one::<&core::Inventory>(player)
                .unwrap()
                .get()
                .unwrap()
                .0
                .iter()
                .any(|&e| core::get_entity_name(&world, e).as_deref() == Some("empty cup"))
        );

        cmd_eat(&mut world, &mut conn, "eat", "bread", &conn_reg);
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::Stamina>(player)
                .unwrap()
                .get()
                .unwrap()
                .current,
            45
        );

        // 3. Replenishable DrinkContainer does not decrement charges
        let fountain = world.spawn((
            core::Name::new("Marble Fountain"),
            core::components::DrinkContainer {
                liquid_type: "spring water".to_string(),
                charges: 1,
                max_charges: 1,
                replenishable: true,
            },
        ));
        // 4. Non-liquid floor item cannot be filled from
        let floor_sword = world.spawn((core::Name::new("Rusty Sword"),));
        // 5. Finite floor ale keg + floor ConsumableKind::Drink bottle
        let keg = world.spawn((
            core::Name::new("Ale Keg"),
            core::components::DrinkContainer {
                liquid_type: "ale".to_string(),
                charges: 3,
                max_charges: 10,
                replenishable: false,
            },
        ));
        let floor_brew = world.spawn((
            core::Name::new("Cider Flask"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Drink,
                charges: 1,
                max_charges: 1,
                effect_script: None,
                restore_health: 5,
                restore_mana: 0,
                restore_stamina: 0,
                depleted_template: None,
                replenishable: false,
                liquid_type: Some("apple cider".to_string()),
            },
        ));
        let skin = world.spawn((
            core::Name::new("Waterskin"),
            core::components::DrinkContainer {
                liquid_type: "water".to_string(),
                charges: 0,
                max_charges: 5,
                replenishable: false,
            },
        ));
        world
            .query_one::<&mut core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .push(skin);
        world
            .query_one::<&mut core::FloorItems>(room_a)
            .unwrap()
            .get()
            .unwrap()
            .0
            .extend([fountain, floor_sword, keg, floor_brew]);

        cmd_drink(&mut world, &mut conn, "drink", "fountain", &conn_reg);
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::components::DrinkContainer>(fountain)
                .unwrap()
                .get()
                .unwrap()
                .charges,
            1
        );

        cmd_drink(&mut world, &mut conn, "drink", "cider", &conn_reg);
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::Health>(player)
                .unwrap()
                .get()
                .unwrap()
                .current,
            70
        );
        assert!(!world.contains(floor_brew));

        cmd_fill(
            &mut world,
            &mut conn,
            "fill",
            "waterskin from sword",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("cannot fill anything")));

        cmd_fill(
            &mut world,
            &mut conn,
            "fill",
            "waterskin from keg",
            &conn_reg,
        );
        let _ = conn.take_lines();
        let skin_dc = world
            .query_one::<&core::components::DrinkContainer>(skin)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(skin_dc.charges, 3);
        assert_eq!(skin_dc.liquid_type, "ale");
        assert_eq!(
            world
                .query_one::<&core::components::DrinkContainer>(keg)
                .unwrap()
                .get()
                .unwrap()
                .charges,
            0
        );
    }

    #[test]
    fn test_phase6_recite_zap_multiword_and_quaff_gating() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let _goblin = world.spawn((
            core::Position::new(room_a),
            core::Name::new("dark goblin"),
            core::Npc::new("goblin"),
            core::Health::new(30),
        ));

        let scroll = world.spawn((
            core::Name::new("scroll of spark"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Scroll,
                charges: 2,
                max_charges: 2,
                replenishable: false,
                restore_health: 0,
                restore_mana: 0,
                restore_stamina: 0,
                effect_script: None,
                liquid_type: None,
                depleted_template: None,
            },
        ));
        let wand = world.spawn((
            core::Name::new("fire wand"),
            core::components::Consumable {
                kind: core::components::ConsumableKind::Wand,
                charges: 3,
                max_charges: 3,
                replenishable: false,
                restore_health: 0,
                restore_mana: 0,
                restore_stamina: 0,
                effect_script: None,
                liquid_type: None,
                depleted_template: None,
            },
        ));
        world
            .insert(
                player,
                (
                    core::Inventory(vec![scroll, wand]),
                    core::PlayerState::Resting(core::RestState::Standing),
                ),
            )
            .unwrap();

        cmd_recite(
            &mut world,
            &mut conn,
            "recite",
            "scroll of spark dark goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("mystic words")));
        assert!(!lines.iter().any(|l| l.contains("glowing ash")));

        cmd_recite(
            &mut world,
            &mut conn,
            "recite",
            "scroll of spark dark goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("glowing ash")));

        cmd_zap(
            &mut world,
            &mut conn,
            "zap",
            "fire wand dark goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("2/3 charges remaining")));

        world
            .insert(player, (core::PlayerState::Stunned { remaining_ms: 3000 },))
            .unwrap();
        cmd_quaff(&mut world, &mut conn, "quaff", "potion", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("stunned")));
    }

    #[test]
    fn test_cmd_cast_quoted_and_strict_skill_spell_separation() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            let mut mm = core::SkillDef::new(
                "magic_missile",
                "Magic Missile",
                "Arcane bolt.",
                core::SkillType::Magic,
            );
            mm.is_spell = true;
            mm.cost = core::ResourceCost::Mana(5);
            mm.targeting = core::Targeting::Single { range: 1 };
            mm.effect = Some(core::EffectTemplate::Damage { dice: "1d4".into() });
            reg.skills.insert("magic_missile".into(), mm);

            let mut bash =
                core::SkillDef::new("bash", "Bash", "Heavy slam.", core::SkillType::Combat);
            bash.is_spell = false;
            bash.cost = core::ResourceCost::Stamina(5);
            bash.targeting = core::Targeting::Single { range: 1 };
            bash.effect = Some(core::EffectTemplate::Damage { dice: "1d4".into() });
            reg.skills.insert("bash".into(), bash);

            let passive =
                core::SkillDef::new("parry", "Parry", "Auto parry.", core::SkillType::Combat);
            reg.skills.insert("parry".into(), passive);
        })
        .unwrap();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        let mut ls = core::LearnedSkills::new();
        ls.set_rank("magic_missile", 50);
        ls.set_rank("bash", 50);
        ls.set_rank("parry", 50);
        world
            .insert(player, (ls, core::Mana::new(50), core::Stamina::new(50)))
            .unwrap();
        let _mob = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Goblin"),
            core::Health::new(50),
            core::Npc::new("goblin"),
        ));

        // Quoted multi-word spell works with cmd_cast
        cmd_cast(
            &mut world,
            &mut conn,
            "cast",
            "'magic missile' goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You cast Magic Missile!")));

        // cmd_cast rejects non-spell skill
        cmd_cast(&mut world, &mut conn, "cast", "bash goblin", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("not a spell")));

        // cmd_use rejects spell
        cmd_use(
            &mut world,
            &mut conn,
            "use",
            "magic_missile goblin",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("That is a spell")));

        // cmd_use rejects passive skill
        cmd_use(&mut world, &mut conn, "use", "parry", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("passive skill")));
    }
}
