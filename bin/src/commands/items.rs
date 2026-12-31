use std::collections::HashMap;
use std::str::FromStr;

use oxide_core as core;
use oxide_core::templates::SetDef;
use oxide_core::{AccessLevel, World, get_entity_name, get_pos_room};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

fn trigger_message(trigger: &core::TriggeredEffect, world: &World) -> String {
    let item_name = world
        .query_one::<&core::Name>(trigger.item)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .map(|n| n.0)
        .unwrap_or_else(|| "something".to_owned());
    format!("Your {item_name} {}.", trigger.cast)
}

/// Validate level, class, race, alignment, and skill restrictions for an item template
/// against a character entity. Returns `Err(reason)` if any requirement is not met.
pub(crate) fn check_item_restrictions(
    world: &World,
    entity: core::Entity,
    tmpl: &core::templates::ItemTemplate,
    item_entity: core::Entity,
) -> Result<(), String> {
    if tmpl.level_requirement > 0 {
        let player_level = world
            .query_one::<&core::Level>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|l| l.0))
            .unwrap_or(1);
        if player_level < tmpl.level_requirement {
            return Err(format!(
                "You must be at least level {} to use that.",
                tmpl.level_requirement
            ));
        }
    }

    if !tmpl.allowed_classes.is_empty() {
        let mut class_names: Vec<String> = Vec::new();
        if let Ok(mut q_mc) = world.query_one::<&core::MultiClassInfo>(entity)
            && let Some(mc) = q_mc.get()
        {
            for entry in &mc.classes {
                class_names.push(entry.id.to_lowercase());
            }
        }
        if class_names.is_empty()
            && let Ok(mut q_c) = world.query_one::<&core::Class>(entity)
            && let Some(c) = q_c.get()
        {
            class_names.push(c.0.to_lowercase());
        }
        let class_ok = tmpl
            .allowed_classes
            .iter()
            .any(|ac| class_names.iter().any(|cn| cn.eq_ignore_ascii_case(ac)));
        if !class_ok {
            return Err("Your class cannot use that.".to_string());
        }
    }

    if !tmpl.allowed_races.is_empty() {
        let race_ok = world
            .query_one::<&core::Race>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().map(|r| {
                    tmpl.allowed_races
                        .iter()
                        .any(|ar| ar.eq_ignore_ascii_case(&r.0))
                })
            })
            .unwrap_or(false);
        if !race_ok {
            return Err("Your race cannot use that.".to_string());
        }
    }

    if !tmpl.allowed_alignments.is_empty() {
        let align_ok = world
            .query_one::<&core::Alignment>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().map(|a| {
                    tmpl.allowed_alignments
                        .iter()
                        .any(|aa| aa.eq_ignore_ascii_case(&a.0))
                })
            })
            .unwrap_or(false);
        if !align_ok {
            return Err("Your alignment prevents you from using that.".to_string());
        }
    }

    let skill_req = world
        .query_one::<&core::ItemSkillRequirement>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|r| (r.id.clone(), r.level)))
        .or_else(|| {
            tmpl.requires_skill
                .as_ref()
                .map(|r| (r.id.clone(), r.level))
        });

    if let Some((req_id, req_level)) = skill_req {
        let has_skill = world
            .query_one::<&core::LearnedSkills>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|s| s.rank(&req_id) >= req_level))
            .unwrap_or(false);
        if !has_skill {
            return Err("You lack the skill to use that.".to_string());
        }
    }

    Ok(())
}

/// Check item restrictions for an arbitrary spawned item entity, falling back to
/// component-level `ItemSkillRequirement` when global templates or `&Item` are absent.
pub(crate) fn check_item_restrictions_for_item(
    world: &World,
    entity: core::Entity,
    item_entity: core::Entity,
) -> Result<(), String> {
    if let (Some(templates), Ok(mut q)) = (
        oxide_server::get_templates(),
        world.query_one::<&core::Item>(item_entity),
    ) && let Some(item_comp) = q.get()
        && let Some(tmpl) = templates.items.get(&item_comp.template_id)
    {
        return check_item_restrictions(world, entity, tmpl, item_entity);
    }

    if let Some(req) = world
        .query_one::<&core::ItemSkillRequirement>(item_entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let has_skill = world
            .query_one::<&core::LearnedSkills>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|s| s.rank(&req.id) >= req.level))
            .unwrap_or(false);
        if !has_skill {
            return Err("You lack the skill to use that.".to_string());
        }
    }

    Ok(())
}

fn effective_item_weight_inner(
    world: &World,
    item_entity: core::Entity,
    templates: Option<&core::templates::TemplateRegistry>,
    depth: usize,
) -> f32 {
    if depth > 16 {
        return 0.0;
    }

    let base_weight = templates
        .and_then(|reg| {
            world
                .query_one::<&core::Item>(item_entity)
                .ok()
                .and_then(|mut q| q.get().and_then(|i| reg.items.get(&i.template_id)))
                .map(|t| t.weight.max(0.0))
        })
        .unwrap_or(0.0);

    let contained_weight = world
        .query_one::<&core::components::ItemContainer>(item_entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|cont| {
                let raw: f32 = cont
                    .contents
                    .iter()
                    .map(|&child| effective_item_weight_inner(world, child, templates, depth + 1))
                    .sum();
                let pct = f32::from(cont.weight_reduction_pct.min(100));
                raw * (1.0 - pct / 100.0)
            })
        })
        .unwrap_or(0.0);

    base_weight + contained_weight
}

/// Compute the carried weight of an item entity, recursively including container
/// contents scaled by `weight_reduction_pct`.
pub(crate) fn effective_item_weight(
    world: &World,
    item_entity: core::Entity,
    templates: Option<&core::templates::TemplateRegistry>,
) -> f32 {
    effective_item_weight_inner(world, item_entity, templates, 0)
}

fn container_contents_weight(
    world: &World,
    contents: &[core::Entity],
    templates: Option<&core::templates::TemplateRegistry>,
) -> f32 {
    contents
        .iter()
        .map(|&child| effective_item_weight(world, child, templates))
        .sum()
}

const MAX_CONTAINER_NESTING_DEPTH: usize = 8;

fn container_subtree_depth(world: &World, root: core::Entity, depth: usize) -> usize {
    if depth > MAX_CONTAINER_NESTING_DEPTH {
        return depth;
    }
    let Some(contents) = world
        .query_one::<&core::components::ItemContainer>(root)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.contents.clone()))
    else {
        return depth;
    };
    let mut max_d = depth + 1;
    for child in contents {
        let cd = container_subtree_depth(world, child, depth + 1);
        if cd > max_d {
            max_d = cd;
        }
    }
    max_d
}

fn container_ancestry_depth(world: &World, owner: core::Entity, target: core::Entity) -> usize {
    let mut roots: Vec<core::Entity> = world
        .query_one::<&core::Inventory>(owner)
        .ok()
        .and_then(|mut q| q.get().map(|inv| inv.0.clone()))
        .unwrap_or_default();
    if let Some(room) = get_pos_room(world, owner)
        && let Ok(mut q) = world.query_one::<&core::FloorItems>(room)
        && let Some(floor) = q.get()
    {
        roots.extend(floor.0.iter().copied());
    }
    fn find_depth(
        world: &World,
        node: core::Entity,
        target: core::Entity,
        depth: usize,
    ) -> Option<usize> {
        if depth > MAX_CONTAINER_NESTING_DEPTH + 4 {
            return None;
        }
        if node == target {
            return Some(depth);
        }
        let contents = world
            .query_one::<&core::components::ItemContainer>(node)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.contents.clone()))?;
        for child in contents {
            if let Some(d) = find_depth(world, child, target, depth + 1) {
                return Some(d);
            }
        }
        None
    }
    for root in roots {
        if let Some(d) = find_depth(world, root, target, 1) {
            return d;
        }
    }
    1
}

fn container_contains_entity(
    world: &World,
    root: core::Entity,
    target: core::Entity,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    if root == target {
        return true;
    }
    world
        .query_one::<&core::components::ItemContainer>(root)
        .ok()
        .and_then(|mut q| {
            q.get().map(|cont| {
                cont.contents
                    .iter()
                    .any(|&child| container_contains_entity(world, child, target, depth + 1))
            })
        })
        .unwrap_or(false)
}

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "inventory",
        aliases: &["inv", "i"],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "List your carried items",
            body: Some("Usage:\n  inventory"),
        },
        handler: cmd_inventory,
    });
    server.register_command(Command {
        name: "equipment",
        aliases: &["eq"],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Show what you are wearing and wielding",
            body: Some("Usage:\n  equipment"),
        },
        handler: cmd_equipment,
    });
    server.register_command(Command {
        name: "wear",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Wear a piece of armor",
            body: Some("Usage:\n  wear <item>\n  wear leather vest"),
        },
        handler: cmd_wear,
    });
    server.register_command(Command {
        name: "wield",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Wield a weapon",
            body: Some("Usage:\n  wield <weapon>\n  wield iron sword"),
        },
        handler: cmd_wield,
    });
    server.register_command(Command {
        name: "remove",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Remove an equipped item",
            body: Some("Usage: remove <slot|item>\nRemoves the item equipped in a slot (head, neck, torso, arms, hands, finger, legs, feet, weapon, shield, back, waist, ammo) or matching an item name."),
        },
        handler: cmd_remove,
    });
    server.register_command(Command {
        name: "examine",
        aliases: &["exa"],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Inspect an item or target",
            body: Some("Usage:\n  examine <item_or_target>\n  exa backpack"),
        },
        handler: cmd_examine,
    });
    server.register_command(Command {
        name: "get",
        aliases: &["take"],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Pick up an item",
            body: Some("Usage:\n  get <item>\n  get all\n  get all.<item>\n  get <item> <container>\n  get all <container>\n  get all.sword bag"),
        },
        handler: cmd_get,
    });
    server.register_command(Command {
        name: "drop",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Drop an item",
            body: Some("Usage:\n  drop <item>\n  drop all\n  drop all.<item>\n  drop all.apple"),
        },
        handler: cmd_drop,
    });
    server.register_command(Command {
        name: "put",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Put an item into a container",
            body: Some("Usage:\n  put <item> <container>\n  put all <container>\n  put all.<item> <container>\n  put potion backpack"),
        },
        handler: cmd_put,
    });
    server.register_command(Command {
        name: "give",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Give an item to someone",
            body: Some("Usage:\n  give <item> <target>\n  give all <target>\n  give all.<item> <target>\n  give bread guard"),
        },
        handler: cmd_give,
    });
    server.register_command(Command {
        name: "loot",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Take all items from a corpse",
            body: Some("Usage:\n  loot\n  loot <corpse>"),
        },
        handler: cmd_loot,
    });
    server.register_command(Command {
        name: "repair",
        aliases: &["fix"],
        access: AccessLevel::Player,
        topic: "Items",
        help: CommandHelp {
            short: "Repair damaged equipment at a blacksmith",
            body: Some("Usage:\n  repair <item>\n  repair all"),
        },
        handler: cmd_repair,
    });
}

pub fn cmd_inventory(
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

    let inv = match world.query_one::<&core::Inventory>(entity) {
        Ok(mut q) => q.get().map(|inv| inv.0.clone()).unwrap_or_default(),
        Err(_) => {
            conn.send_line("You are carrying nothing.");
            return;
        }
    };

    if inv.is_empty() {
        conn.send_line("You are carrying nothing.");
        return;
    }

    conn.send_line("");
    conn.send_line("You are carrying:");

    for (i, item) in inv.iter().enumerate() {
        let name = world
            .query_one::<&core::Name>(*item)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.to_string()))
            .unwrap_or_else(|| format!("item_{}", item.id()));

        conn.send_line(&format!("  {}. {name}", i + 1));
    }
}

pub fn cmd_equipment(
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

    let eq = match world.query_one::<&core::Equipment>(entity) {
        Ok(mut q) => q.get().map(|eq| eq.slots.clone()).unwrap_or_default(),
        Err(_) => {
            conn.send_line("You have no equipment.");
            return;
        }
    };

    if eq.is_empty() {
        conn.send_line("You are not wearing anything.");
        return;
    }

    conn.send_line("");
    conn.send_line("Equipment:");

    for (slot, item) in &eq {
        let name = world
            .query_one::<&core::Name>(*item)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.to_string()))
            .unwrap_or_else(|| format!("item_{}", item.id()));

        conn.send_line(&format!("  {:?}: {name}", slot));
    }
}

fn find_items_in_inventory(world: &World, entity: core::Entity, query: &str) -> Vec<core::Entity> {
    let Some(inv) = world
        .query_one::<&core::Inventory>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|i| i.0.clone()))
    else {
        return Vec::new();
    };

    if let Ok(idx) = query.parse::<usize>() {
        if idx > 0 && idx <= inv.len() {
            return vec![inv[idx - 1]];
        }
        return Vec::new();
    }

    let candidates: Vec<(String, core::Entity)> = inv
        .iter()
        .filter_map(|&item| get_entity_name(world, item).map(|name| (name, item)))
        .collect();

    match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(e) => vec![e],
        core::trie::TrieMatch::Many(es) => es,
        core::trie::TrieMatch::None => Vec::new(),
    }
}

fn find_item_in_inventory(
    world: &World,
    entity: core::Entity,
    query: &str,
) -> Option<core::Entity> {
    find_items_in_inventory(world, entity, query)
        .into_iter()
        .next()
}

fn evaluate_equipment_sets(world: &mut World, entity: core::Entity) -> Option<String> {
    if let Some(templates) = oxide_server::get_templates() {
        let set_defs: HashMap<String, SetDef> = templates.sets.clone();
        let changes = core::systems::set_bonus::evaluate_set_bonuses(world, entity, &set_defs);
        if changes.is_empty() {
            return None;
        }
        let mut msgs: Vec<String> = Vec::new();
        for change in &changes {
            if change.new_count > change.old_count {
                let tier_str = change
                    .active_tiers
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                if tier_str.is_empty() {
                    msgs.push(format!(
                        "Your {} pieces now number {}.",
                        change.set_name, change.new_count
                    ));
                } else {
                    msgs.push(format!(
                        "Your {} set grants tier bonuses at {} piece(s)!",
                        change.set_name, tier_str
                    ));
                }
            } else if change.new_count < change.old_count {
                if change.new_count == 0 {
                    msgs.push(format!(
                        "You are no longer wearing any pieces of the {} set.",
                        change.set_name
                    ));
                } else {
                    msgs.push(format!(
                        "Your {} pieces drop to {}.",
                        change.set_name, change.new_count
                    ));
                }
            }
        }
        if msgs.is_empty() {
            None
        } else {
            Some(msgs.join(" "))
        }
    } else {
        None
    }
}

pub fn cmd_wear(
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
        conn.send_line("Wear what?");
        return;
    }

    let item = match find_item_in_inventory(world, entity, item_name) {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that item.");
            return;
        }
    };

    let (slot, item_tmpl) = if let Some(templates) = oxide_server::get_templates() {
        if let Ok(mut q) = world.query_one::<&core::Item>(item) {
            if let Some(item_comp) = q.get() {
                if let Some(item_tmpl) = templates.items.get(&item_comp.template_id) {
                    if let Some(eq_def) = &item_tmpl.equipment {
                        match core::EquipmentSlot::from_str(&eq_def.slot) {
                            Ok(parsed) => (parsed, item_tmpl.clone()),
                            Err(_) => {
                                conn.send_line("You can't wear that.");
                                return;
                            }
                        }
                    } else {
                        conn.send_line("You can't wear that.");
                        return;
                    }
                } else {
                    conn.send_line("You can't wear that.");
                    return;
                }
            } else {
                conn.send_line("You can't wear that.");
                return;
            }
        } else {
            conn.send_line("You can't wear that.");
            return;
        }
    } else {
        conn.send_line("Server error: templates unavailable.");
        return;
    };

    if let Err(msg) = check_item_restrictions(world, entity, &item_tmpl, item) {
        conn.send_line(&msg);
        return;
    }

    let has_equipment = world
        .query_one::<&core::Equipment>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_equipment {
        conn.send_line("You cannot wear equipment.");
        return;
    }

    if slot == core::EquipmentSlot::Shield {
        let wielding_two_handed = world
            .query_one::<&core::Equipment>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().and_then(|eq| {
                    eq.equipped(&core::EquipmentSlot::Weapon)
                        .and_then(|w_entity| world.query_one::<&core::Weapon>(*w_entity).ok())
                        .and_then(|mut w_query| w_query.get().map(|w| w.is_two_handed()))
                })
            })
            .unwrap_or(false);

        if wielding_two_handed {
            conn.send_line(
                "You are wielding a two-handed weapon and cannot use a shield/off-hand.",
            );
            return;
        }
    }

    let is_two_handed_weapon = slot == core::EquipmentSlot::Weapon
        && world
            .query_one::<&core::Weapon>(item)
            .ok()
            .and_then(|mut q| q.get().map(|w| w.is_two_handed()))
            .unwrap_or(false);

    if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
        && let Some(inv) = q.get()
    {
        inv.0.retain(|e| *e != item);
    }

    if let Ok(mut q) = world.query_one::<&mut core::Equipment>(entity)
        && let Some(eq) = q.get()
    {
        if let Some(old) = eq.unequip(&slot)
            && let Ok(mut iq) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = iq.get()
        {
            inv.0.push(old);
        }
        if is_two_handed_weapon && let Some(old_shield) = eq.unequip(&core::EquipmentSlot::Shield) {
            if let Ok(mut name_q) = world.query_one::<&core::Name>(old_shield)
                && let Some(sname) = name_q.get()
            {
                conn.send_line(&format!(
                    "You unequip {} to wield the two-handed weapon.",
                    sname.0
                ));
            }
            if let Ok(mut iq) = world.query_one::<&mut core::Inventory>(entity)
                && let Some(inv) = iq.get()
            {
                inv.0.push(old_shield);
            }
        }
        eq.equip(slot, item);
        conn.send_line("You wear it.");
    }

    if let Some(msg) = evaluate_equipment_sets(world, entity) {
        conn.send_line(&msg);
    }

    let triggers = core::systems::trigger::process_triggers(world, entity, "on_wear");
    for trigger in &triggers {
        conn.send_line(&trigger_message(trigger, world));
    }
    for msg in core::execute_triggered_effects(world, entity, None, &triggers) {
        conn.send_line(&msg);
    }
    notify_equip_commands(world, conn, item);
    let _ = world.insert(entity, (core::Dirty,));
}

fn notify_equip_commands(world: &World, conn: &mut dyn Connection, item: core::Entity) {
    if let Ok(mut q) = world.query_one::<&core::EntityCommands>(item)
        && let Some(cmds) = q.get()
    {
        for cmd in &cmds.commands {
            if cmd.restrictions.requires_equipped {
                if let Some(ref msg) = cmd.equip_message {
                    conn.send_line(msg);
                } else {
                    conn.send_line(&format!(
                        "Equipping this item bestows the ability to '{}'.",
                        cmd.command_name
                    ));
                }
            }
        }
    }
}

fn notify_unequip_commands(world: &World, conn: &mut dyn Connection, item: core::Entity) {
    if let Ok(mut q) = world.query_one::<&core::EntityCommands>(item)
        && let Some(cmds) = q.get()
    {
        for cmd in &cmds.commands {
            if cmd.restrictions.requires_equipped {
                if let Some(ref msg) = cmd.unequip_message {
                    conn.send_line(msg);
                } else {
                    conn.send_line(&format!(
                        "Unequipping this item removes the ability to '{}'.",
                        cmd.command_name
                    ));
                }
            }
        }
    }
}

pub fn cmd_wield(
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
        conn.send_line("Wield what?");
        return;
    }

    let item = match find_item_in_inventory(world, entity, item_name) {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that item.");
            return;
        }
    };

    if let Err(msg) = check_item_restrictions_for_item(world, entity, item) {
        conn.send_line(&msg);
        return;
    }

    let has_weapon = world
        .query_one::<&core::Weapon>(item)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_weapon {
        conn.send_line("You can't wield that.");
        return;
    }

    let has_equipment = world
        .query_one::<&core::Equipment>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_equipment {
        conn.send_line("You cannot wield equipment.");
        return;
    }

    if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
        && let Some(inv) = q.get()
    {
        inv.0.retain(|e| *e != item);
    }

    let is_two_handed = world
        .query_one::<&core::Weapon>(item)
        .ok()
        .and_then(|mut q| q.get().map(|w| w.is_two_handed()))
        .unwrap_or(false);

    if let Ok(mut q) = world.query_one::<&mut core::Equipment>(entity)
        && let Some(eq) = q.get()
    {
        if let Some(old) = eq.unequip(&core::EquipmentSlot::Weapon)
            && let Ok(mut iq) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = iq.get()
        {
            inv.0.push(old);
        }

        if is_two_handed && let Some(old_shield) = eq.unequip(&core::EquipmentSlot::Shield) {
            if let Ok(mut name_q) = world.query_one::<&core::Name>(old_shield)
                && let Some(sname) = name_q.get()
            {
                conn.send_line(&format!(
                    "You unequip {} to wield the two-handed weapon.",
                    sname.0
                ));
            }
            if let Ok(mut iq) = world.query_one::<&mut core::Inventory>(entity)
                && let Some(inv) = iq.get()
            {
                inv.0.push(old_shield);
            }
        }

        eq.equip(core::EquipmentSlot::Weapon, item);
        conn.send_line("You wield it.");
    }

    if let Some(msg) = evaluate_equipment_sets(world, entity) {
        conn.send_line(&msg);
    }

    let triggers = core::systems::trigger::process_triggers(world, entity, "on_wear");
    for trigger in &triggers {
        conn.send_line(&trigger_message(trigger, world));
    }
    for msg in core::execute_triggered_effects(world, entity, None, &triggers) {
        conn.send_line(&msg);
    }
    notify_equip_commands(world, conn, item);
    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_remove(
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

    let raw_query = args.trim();
    if raw_query.is_empty() {
        conn.send_line("Remove what?");
        return;
    }

    let slot_name = raw_query.to_lowercase();
    let slot = match core::EquipmentSlot::from_str(&slot_name).ok() {
        Some(s) => s,
        None => match super::common::find_item_in_equipment(world, entity, raw_query) {
            Some((s, _)) => s,
            None => {
                conn.send_line("Unknown slot or equipped item. Try: head, neck, torso, arms, hands, finger, legs, feet, weapon, shield, back, waist, ammo.");
                return;
            }
        },
    };

    let has_inventory = world
        .query_one::<&core::Inventory>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_inventory {
        conn.send_line("You cannot carry anything.");
        return;
    }

    if let Ok(mut q) = world.query_one::<&mut core::Equipment>(entity)
        && let Some(eq) = q.get()
    {
        if let Some(item) = eq.unequip(&slot) {
            if let Ok(mut iq) = world.query_one::<&mut core::Inventory>(entity)
                && let Some(inv) = iq.get()
            {
                inv.0.push(item);
            }
            conn.send_line("You remove it.");
            notify_unequip_commands(world, conn, item);
        } else {
            conn.send_line("You aren't wearing anything there.");
        }
    }

    if let Some(msg) = evaluate_equipment_sets(world, entity) {
        conn.send_line(&msg);
    }

    let triggers = core::systems::trigger::process_triggers(world, entity, "on_remove");
    for trigger in &triggers {
        conn.send_line(&trigger_message(trigger, world));
    }
    for msg in core::execute_triggered_effects(world, entity, None, &triggers) {
        conn.send_line(&msg);
    }
    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_examine(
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

    let item_name = args.trim();
    if item_name.is_empty() {
        conn.send_line("Examine what?");
        return;
    }

    let item = find_item_in_inventory(world, entity, item_name)
        .or_else(|| super::common::find_item_in_equipment(world, entity, item_name).map(|(_, e)| e))
        .or_else(|| {
            let room = get_pos_room(world, entity)?;
            let mut floor_q = world.query_one::<&core::FloorItems>(room).ok()?;
            let floor = floor_q.get()?;
            if let Ok(idx) = item_name.parse::<usize>()
                && idx > 0
                && idx <= floor.0.len()
            {
                return Some(floor.0[idx - 1]);
            }
            let candidates: Vec<(String, core::Entity)> = floor
                .0
                .iter()
                .filter_map(|&item| get_entity_name(world, item).map(|name| (name, item)))
                .collect();
            match core::trie::trie_match(item_name, candidates) {
                core::trie::TrieMatch::One(e) => Some(e),
                core::trie::TrieMatch::Many(items) => items.into_iter().next(),
                core::trie::TrieMatch::None => None,
            }
        });

    let item = match item {
        Some(i) => i,
        None => {
            conn.send_line("You don't see that here.");
            return;
        }
    };

    conn.send_line("");

    let name = world
        .query_one::<&core::Name>(item)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.to_string()))
        .unwrap_or_else(|| "Unknown item".to_string());

    let display_name = if let Ok(mut q) = world.query_one::<&core::AffixNames>(item) {
        if let Some(affixes) = q.get() {
            let quality = affixes.0.first().map(|s| s.as_str()).unwrap_or("");
            if !quality.is_empty() && quality != "Common" && affixes.0.len() <= 1 {
                format!("[{quality}] {name}")
            } else if !affixes.0.is_empty() {
                let rest: Vec<&str> = affixes.0.iter().map(|s| s.as_str()).collect();
                format!("[{}] {name}", rest.join(" "))
            } else {
                name.clone()
            }
        } else {
            name.clone()
        }
    } else {
        name.clone()
    };

    conn.send_line(&format!("--- {display_name} ---"));

    if let Ok(mut q) = world.query_one::<&core::AffixNames>(item)
        && let Some(affixes) = q.get()
    {
        for affix_name in &affixes.0 {
            conn.send_line(&format!("  ~ {affix_name}"));
        }
    }

    if let Ok(mut q) = world.query_one::<&core::AffixModifiers>(item)
        && let Some(mods) = q.get()
    {
        for m in &mods.0 {
            conn.send_line(&format!("  * +{} {}", m.amount, m.stat));
        }
    }

    if let Ok(mut q) = world.query_one::<&core::Item>(item)
        && let Some(item_comp) = q.get()
    {
        conn.send_line(&format!("Template: {}", item_comp.template_id));
    }

    if let Ok(mut q) = world.query_one::<&core::Weapon>(item)
        && let Some(wep) = q.get()
    {
        conn.send_line(&format!(
            "Weapon: {} {:?} damage, Range: {:?}",
            wep.damage_dice, wep.damage_type, wep.range
        ));
    }

    if let Ok(mut q) = world.query_one::<&core::Armor>(item)
        && let Some(armor) = q.get()
    {
        conn.send_line(&format!("Armor: base {} bonus {}", armor.base, armor.bonus));
    }

    if let Ok(mut q) = world.query_one::<&core::Durability>(item)
        && let Some(dur) = q.get()
    {
        conn.send_line(&format!("Durability: {}/{}", dur.current, dur.max));
    }

    if let Ok(mut q) = world.query_one::<&core::ActiveScriptEffects>(item)
        && let Some(active) = q.get()
    {
        for effect in &active.effects {
            if effect.visible_on_look {
                if let Some(ref aura) = effect.look_aura {
                    conn.send_line(&format!("Active Aura: {}", aura));
                } else {
                    conn.send_line(&format!(
                        "Active Effect: [{}] {}",
                        effect.display_name, effect.description
                    ));
                }
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&core::EntityCommands>(item)
        && let Some(cmds) = q.get()
    {
        for cmd in &cmds.commands {
            if let Some(ref hint) = cmd.examine_hint {
                conn.send_line(&format!("  Hint: {}", hint));
            }
        }
    }
}

pub fn cmd_get(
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
        conn.send_line("Get what?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    // Support both "get <item> from <container>" and two-arg "get <item> <container>" (e.g. "get all.sword bag").
    let container_parsed = if let Some(pos) = input
        .as_bytes()
        .windows(6)
        .position(|w| w.eq_ignore_ascii_case(b" from "))
    {
        Some((input[..pos].trim(), input[pos + 6..].trim(), true))
    } else if let Some((first, rest)) = input.split_once(char::is_whitespace) {
        let rest_trimmed = rest.trim();
        let is_container =
            super::common::find_item_in_inv_or_room(world, entity, room, rest_trimmed).is_some_and(
                |c| {
                    world
                        .query_one::<&core::components::ItemContainer>(c)
                        .is_ok_and(|mut q| q.get().is_some())
                },
            );
        if is_container {
            Some((first.trim(), rest_trimmed, false))
        } else {
            None
        }
    } else {
        None
    };

    if let Some((item_query, container_query, _explicit_from)) = container_parsed {
        if item_query.is_empty() || container_query.is_empty() {
            conn.send_line("Get what from what?");
            return;
        }

        let has_inventory = world
            .query_one::<&core::Inventory>(entity)
            .is_ok_and(|mut q| q.get().is_some());
        if !has_inventory {
            conn.send_line("You cannot carry anything.");
            return;
        }

        let container_ent =
            match super::common::find_item_in_inv_or_room(world, entity, room, container_query) {
                Some(c) => c,
                None => {
                    conn.send_line("You don't see that container.");
                    return;
                }
            };

        let container_name =
            get_entity_name(world, container_ent).unwrap_or_else(|| "container".to_string());

        let mut item_container =
            match world.query_one::<&mut core::components::ItemContainer>(container_ent) {
                Ok(mut q) => match q.get() {
                    Some(c) => c.clone(),
                    None => {
                        conn.send_line("That is not a container.");
                        return;
                    }
                },
                Err(_) => {
                    conn.send_line("That is not a container.");
                    return;
                }
            };

        if item_container.is_closed {
            conn.send_line(&format!("The {container_name} is closed."));
            return;
        }

        let items_to_get: Vec<core::Entity> = {
            let candidates: Vec<(String, core::Entity)> = item_container
                .contents
                .iter()
                .filter_map(|&e| get_entity_name(world, e).map(|n| (n, e)))
                .collect();
            match core::trie::trie_match(item_query, candidates) {
                core::trie::TrieMatch::One(e) => vec![e],
                core::trie::TrieMatch::Many(es) => es,
                core::trie::TrieMatch::None => Vec::new(),
            }
        };

        if items_to_get.is_empty() {
            if item_container.contents.is_empty() && item_query.eq_ignore_ascii_case("all") {
                conn.send_line(&format!("The {container_name} is empty."));
            } else {
                conn.send_line(&format!("You don't find that in the {container_name}."));
            }
            return;
        }

        let mut lines = Vec::new();
        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            for item_ent in &items_to_get {
                item_container.contents.retain(|e| e != item_ent);
                inv.0.push(*item_ent);
                let iname = get_entity_name(world, *item_ent).unwrap_or_else(|| "item".to_string());
                lines.push(format!("You get {iname} from the {container_name}."));
            }
        }
        for line in lines {
            conn.send_line(&line);
        }

        let _ = world.insert(container_ent, (item_container,));
        if let Some(templates) = oxide_server::get_templates() {
            super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
        }
        let _ = world.insert(entity, (core::Dirty,));
        return;
    }

    let has_inventory = world
        .query_one::<&core::Inventory>(entity)
        .is_ok_and(|mut q| q.get().is_some());

    let (matched_items, is_multi) = {
        let mut q = world.query_one::<&core::FloorItems>(room);
        match q.as_mut().ok().and_then(|q| q.get()) {
            Some(floor) => {
                let candidates: Vec<(String, core::Entity)> = floor
                    .0
                    .iter()
                    .filter_map(|&e| get_entity_name(world, e).map(|name| (name, e)))
                    .collect();
                match core::trie::trie_match(input, candidates) {
                    core::trie::TrieMatch::One(e) => (vec![e], false),
                    core::trie::TrieMatch::Many(items) => (items, true),
                    core::trie::TrieMatch::None => (Vec::new(), false),
                }
            }
            None => (Vec::new(), false),
        }
    };

    if matched_items.is_empty() {
        conn.send_line("You don't see that here.");
        return;
    }

    if !has_inventory {
        conn.send_line("You cannot carry anything.");
        return;
    }

    let mut picked_up = 0usize;
    for item in matched_items {
        let (is_gettable, is_unlisted) =
            if let Ok(mut q) = world.query_one::<&core::components::ItemFlags>(item) {
                q.get()
                    .map(|f| (f.is_gettable(), f.is_unlisted()))
                    .unwrap_or((true, false))
            } else {
                (true, false)
            };

        if is_multi && is_unlisted {
            continue;
        }

        if !is_gettable {
            if !is_multi {
                let iname = get_entity_name(world, item).unwrap_or_else(|| "item".to_string());
                conn.send_line(&format!(
                    "The {iname} is fixed in place and cannot be taken."
                ));
                return;
            }
            continue;
        }

        let removed = if let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room) {
            if let Some(floor) = q.get() {
                if let Some(idx) = floor.0.iter().position(|&e| e == item) {
                    floor.0.remove(idx);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };

        if !removed {
            if !is_multi {
                conn.send_line("You don't see that here.");
                return;
            }
            continue;
        }

        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            inv.0.push(item);
            let iname = get_entity_name(world, item).unwrap_or_else(|| "item".to_string());
            conn.send_line(&format!("You pick up {iname}."));
            picked_up += 1;
        }
    }

    if picked_up == 0 {
        if is_multi {
            conn.send_line("There is nothing here you can pick up.");
        }
        return;
    }

    if let Some(templates) = oxide_server::get_templates() {
        super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
    }
    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_drop(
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
        conn.send_line("Drop what?");
        return;
    }

    let items = find_items_in_inventory(world, entity, item_name);
    if items.is_empty() {
        conn.send_line("You don't have that item.");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let has_floor = world
        .query_one::<&core::FloorItems>(room)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_floor {
        conn.send_line("You cannot drop items here.");
        return;
    }

    let is_multi = items.len() > 1
        || item_name.eq_ignore_ascii_case("all")
        || item_name.to_ascii_lowercase().starts_with("all.");
    for item in items {
        core::systems::combat::strip_item_db_ids_recursive(world, item, 0);
        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            inv.0.retain(|e| *e != item);
        }

        if let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room)
            && let Some(floor) = q.get()
        {
            floor.0.push(item);
            if is_multi {
                let iname = get_entity_name(world, item).unwrap_or_else(|| "item".to_string());
                conn.send_line(&format!("You drop {iname}."));
            } else {
                conn.send_line("You drop it.");
            }
        }
    }

    if let Some(templates) = oxide_server::get_templates() {
        super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
    }
    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_put(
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
    let in_pos = input
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b" in "));
    let into_pos = input
        .as_bytes()
        .windows(6)
        .position(|w| w.eq_ignore_ascii_case(b" into "));
    let (item_query, container_query) = match (in_pos, into_pos) {
        (Some(p1), Some(p2)) if p2 < p1 => (input[..p2].trim(), input[p2 + 6..].trim()),
        (Some(p1), _) => (input[..p1].trim(), input[p1 + 4..].trim()),
        (None, Some(p2)) => (input[..p2].trim(), input[p2 + 6..].trim()),
        (None, None) => {
            let mut parts = input.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(item_q), Some(cont_q)) => (item_q, cont_q),
                _ => {
                    conn.send_line("Put what into what? (Syntax: put <item> [in] <container>)");
                    return;
                }
            }
        }
    };

    if item_query.is_empty() || container_query.is_empty() {
        conn.send_line("Put what into what?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let container_ent =
        match super::common::find_item_in_inv_or_room(world, entity, room, container_query) {
            Some(c) => c,
            None => {
                conn.send_line("You don't see that container.");
                return;
            }
        };

    let container_name =
        get_entity_name(world, container_ent).unwrap_or_else(|| "container".to_string());

    let mut item_container =
        match world.query_one::<&mut core::components::ItemContainer>(container_ent) {
            Ok(mut q) => match q.get() {
                Some(c) => c.clone(),
                None => {
                    conn.send_line("That is not a container.");
                    return;
                }
            },
            Err(_) => {
                conn.send_line("That is not a container.");
                return;
            }
        };

    if item_container.is_closed {
        conn.send_line(&format!("The {container_name} is closed."));
        return;
    }

    let player_inv = match world.query_one::<&core::Inventory>(entity) {
        Ok(mut q) => match q.get() {
            Some(inv) => inv.clone(),
            None => return,
        },
        Err(_) => return,
    };

    let candidates: Vec<(String, core::Entity)> = player_inv
        .0
        .iter()
        .filter(|&&e| e != container_ent)
        .filter_map(|&e| get_entity_name(world, e).map(|n| (n, e)))
        .collect();

    let items_to_put: Vec<core::Entity> = match core::trie::trie_match(item_query, candidates) {
        core::trie::TrieMatch::One(e) => vec![e],
        core::trie::TrieMatch::Many(es) => es,
        core::trie::TrieMatch::None => Vec::new(),
    };

    if items_to_put.is_empty() {
        conn.send_line("You don't have that item to put away.");
        return;
    }

    let templates = oxide_server::get_templates();
    for item_ent in items_to_put {
        if container_contains_entity(world, item_ent, container_ent, 0) {
            conn.send_line("You cannot put a container inside itself.");
            continue;
        }
        if world.has::<core::components::ItemContainer>(item_ent) {
            let parent_depth = container_ancestry_depth(world, entity, container_ent);
            let child_depth = container_subtree_depth(world, item_ent, 0);
            if parent_depth + child_depth > MAX_CONTAINER_NESTING_DEPTH {
                conn.send_line("You cannot nest containers that deeply.");
                continue;
            }
        }
        if item_container.max_items > 0
            && item_container.contents.len() as u16 >= item_container.max_items
        {
            conn.send_line(&format!("The {container_name} is full."));
            break;
        }
        if item_container.capacity_weight > 0.0 {
            let current_weight =
                container_contents_weight(world, &item_container.contents, templates.as_deref());
            let added_weight = effective_item_weight(world, item_ent, templates.as_deref());
            if current_weight + added_weight > item_container.capacity_weight + 1e-5 {
                conn.send_line(&format!(
                    "The {container_name} cannot hold that much weight."
                ));
                break;
            }
        }
        if let Ok(mut inv_q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = inv_q.get()
        {
            inv.0.retain(|&e| e != item_ent);
        }
        item_container.contents.push(item_ent);
        let iname = get_entity_name(world, item_ent).unwrap_or_else(|| "item".to_string());
        conn.send_line(&format!("You put {iname} into the {container_name}."));
    }

    let _ = world.insert(container_ent, (item_container,));
    if let Some(templates) = oxide_server::get_templates() {
        super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
    }
    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_give(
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

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::AllowSittingResting,
    ) {
        conn.send_line(msg);
        return;
    }

    let input = args.trim();
    let pos = input
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b" to "));
    let (item_query, target_query) = match pos {
        Some(p) => (input[..p].trim(), input[p + 4..].trim()),
        None => {
            let mut parts = input.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(item_q), Some(tgt_q)) => (item_q, tgt_q),
                _ => {
                    conn.send_line("Give what to whom? (Syntax: give <item> [to] <player>)");
                    return;
                }
            }
        }
    };

    if item_query.is_empty() || target_query.is_empty() {
        conn.send_line("Give what to whom?");
        return;
    }

    let giver_room = get_pos_room(world, entity);
    let target_ent = match super::common::find_visible_online_player(
        world,
        registry,
        entity,
        conn.access_level(),
        target_query,
        core::TargetAction::Interact,
    )
    .filter(|&p| giver_room.is_some() && get_pos_room(world, p) == giver_room)
    {
        Some(p) => p,
        None => {
            // Check NPCs in the current room for quest Deliver hand-in
            if let Some(room) = get_pos_room(world, entity) {
                let mut npc_candidates = Vec::new();
                for (npc_ent, (npc, pos)) in world
                    .query::<(core::Entity, (&core::Npc, &core::Position))>()
                    .iter()
                {
                    if pos.room == room {
                        let npc_name = core::get_name(world, npc_ent)
                            .map(|n| n.0)
                            .unwrap_or_else(|| npc.template_id.clone());
                        npc_candidates.push((
                            npc_name.clone(),
                            (npc_ent, npc.template_id.clone(), npc_name),
                        ));
                    }
                }
                let matched_npc = match core::trie::trie_match(target_query, npc_candidates) {
                    core::trie::TrieMatch::One(m) => Some(m),
                    core::trie::TrieMatch::Many(mut list) => list.drain(..).next(),
                    core::trie::TrieMatch::None => None,
                };
                if let Some((_npc_ent, npc_template_id, npc_name)) = matched_npc {
                    let Some(item_ent) =
                        super::common::find_item_in_inventory(world, entity, item_query)
                    else {
                        conn.send_line("You don't have that item.");
                        return;
                    };
                    let item_tpl_id = world
                        .query_one::<&core::Item>(item_ent)
                        .ok()
                        .and_then(|mut q| q.get().map(|i| i.template_id.clone()))
                        .unwrap_or_default();
                    let Some(templates) = oxide_server::get_templates() else {
                        conn.send_line("Server error: templates unavailable.");
                        return;
                    };
                    let has_deliver_obj = world
                        .query_one::<&core::QuestLog>(entity)
                        .ok()
                        .and_then(|mut q| {
                            q.get().map(|log| {
                                log.active.iter().any(|(qid, prog)| {
                                    templates.quests.get(qid).is_some_and(|qd| {
                                        qd.objectives.iter().zip(&prog.objectives).any(
                                            |(obj, obj_p)| {
                                                !obj_p.completed
                                                    && matches!(
                                                        obj,
                                                        core::templates::QuestObjective::Deliver { item, npc }
                                                            if item == &item_tpl_id && npc == &npc_template_id
                                                    )
                                            },
                                        )
                                    })
                                })
                            })
                        })
                        .unwrap_or(false);

                    if has_deliver_obj {
                        let msgs =
                            core::handle_talk_event(world, entity, &npc_template_id, &templates);
                        for msg in msgs {
                            conn.send_line(&msg);
                        }
                        let level_up_msgs = oxide_server::award_xp(world, entity);
                        for msg in level_up_msgs {
                            conn.send_line(&msg);
                        }
                        let _ = world.insert(entity, (core::Dirty,));
                    } else {
                        conn.send_line(&format!("{npc_name} has no use for that right now."));
                    }
                    return;
                }
            }
            conn.send_line("You don't see that person here.");
            return;
        }
    };

    if target_ent == entity {
        conn.send_line("You cannot give items to yourself.");
        return;
    }

    let items_to_give = find_items_in_inventory(world, entity, item_query);
    if items_to_give.is_empty() {
        conn.send_line("You don't have that item.");
        return;
    }

    let target_has_inv = world
        .query_one::<&core::Inventory>(target_ent)
        .is_ok_and(|mut q| q.get().is_some());
    if !target_has_inv {
        conn.send_line("They cannot carry anything.");
        return;
    }

    let giver_name = core::get_name(world, entity)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Someone".to_string());
    let recipient_name = core::get_name(world, target_ent)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Someone".to_string());

    for item_ent in items_to_give {
        core::systems::combat::strip_item_db_ids_recursive(world, item_ent, 0);
        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            inv.0.retain(|&e| e != item_ent);
        }
        if let Ok(mut q) = world.query_one::<&mut core::Inventory>(target_ent)
            && let Some(inv) = q.get()
        {
            inv.0.push(item_ent);
        }

        let item_name = get_entity_name(world, item_ent).unwrap_or_else(|| "item".to_string());
        conn.send_line(&format!("You give {item_name} to {recipient_name}."));
        super::common::send_to_online_player(
            registry,
            target_ent,
            &format!("{giver_name} gives you {item_name}."),
        );
    }

    if let Some(templates) = oxide_server::get_templates() {
        super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
        let target_msgs = core::reconcile_gather_objectives(world, target_ent, &templates);
        if !target_msgs.is_empty() {
            for msg in target_msgs {
                super::common::send_to_online_player(registry, target_ent, &msg);
            }
            for msg in oxide_server::award_xp(world, target_ent) {
                super::common::send_to_online_player(registry, target_ent, &msg);
            }
        }
    }
    let _ = world.insert(entity, (core::Dirty,));
    let _ = world.insert(target_ent, (core::Dirty,));
}

pub fn cmd_repair(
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

    let item_name = args.trim();
    if item_name.is_empty() {
        conn.send_line("Repair what item?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let has_blacksmith = {
        let in_smithy_room = world
            .query_one::<&core::RoomTags>(room)
            .ok()
            .and_then(|mut q| {
                q.get().map(|tags| {
                    tags.tags
                        .iter()
                        .any(|t| t == "forge" || t == "smithy" || t == "station:forge")
                })
            })
            .unwrap_or(false);
        let has_repair_npc = world
            .query::<(core::Entity, (&core::Npc, &core::Position))>()
            .iter()
            .any(|(npc_ent, (npc, pos))| {
                if pos.room != room {
                    return false;
                }
                let name_match =
                    npc.template_id.contains("blacksmith") || npc.template_id.contains("smith");
                let trainer_match = world
                    .query_one::<&core::Trainer>(npc_ent)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|tr| {
                            tr.trainer_types
                                .iter()
                                .any(|t| t == "blacksmith" || t == "repair")
                        })
                    })
                    .unwrap_or(false);
                name_match || trainer_match
            });
        in_smithy_room || has_repair_npc
    };

    if !has_blacksmith {
        conn.send_line("There is no blacksmith or forge here to repair your equipment.");
        return;
    }

    let item_ent = match super::common::find_item_in_inventory(world, entity, item_name)
        .or_else(|| super::common::find_item_in_equipment(world, entity, item_name).map(|(_, e)| e))
    {
        Some(i) => i,
        None => {
            conn.send_line("You don't have that item in your inventory or equipment.");
            return;
        }
    };

    let item_display_name = get_entity_name(world, item_ent).unwrap_or_else(|| "item".to_string());

    let missing_durability = {
        if let Ok(mut q) = world.query_one::<&core::components::Durability>(item_ent) {
            if let Some(dur) = q.get() {
                if dur.current >= dur.max {
                    conn.send_line(&format!(
                        "Your {item_display_name} is already in pristine condition."
                    ));
                    return;
                }
                dur.max - dur.current
            } else {
                conn.send_line("That item does not have durability.");
                return;
            }
        } else {
            conn.send_line("That item does not have durability.");
            return;
        }
    };

    let repair_cost_gold = (missing_durability as u64) * 2;
    let repair_cost_copper =
        repair_cost_gold * core::Wallet::COPPER_PER_SILVER * core::Wallet::SILVER_PER_GOLD;

    let mut wallet = match world.query_one::<&mut core::Wallet>(entity) {
        Ok(mut q) => match q.get() {
            Some(w) => w.clone(),
            None => return,
        },
        Err(_) => return,
    };

    if !wallet.deduct_copper(repair_cost_copper) {
        conn.send_line(&format!(
            "Repairing your {item_display_name} costs {repair_cost_gold} gold, which you cannot afford."
        ));
        return;
    }

    let _ = world.insert(entity, (wallet, core::Dirty));

    if let Ok(mut q) = world.query_one::<&mut core::components::Durability>(item_ent)
        && let Some(dur) = q.get()
    {
        dur.repair(dur.max);
    }

    conn.send_line(&format!(
        "The blacksmith repairs your {item_display_name} for {repair_cost_gold} gold. It is now good as new!"
    ));
}

pub fn cmd_loot(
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

    let corpse_name = args.trim();
    if corpse_name.is_empty() {
        conn.send_line("Loot what?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let corpse = {
        let mut q = world.query::<(core::Entity, (&core::Corpse, &core::Position, &core::Name))>();
        let candidates: Vec<(String, core::Entity)> = q
            .iter()
            .filter(|(_, (_, pos, _))| pos.room == room)
            .map(|(raw, (_, _, name))| (name.as_str().to_lowercase(), raw))
            .collect();
        match core::trie::trie_match(corpse_name, candidates) {
            core::trie::TrieMatch::One(e) => Some(e),
            core::trie::TrieMatch::Many(items) => items.into_iter().next(),
            core::trie::TrieMatch::None => None,
        }
    };

    let corpse = match corpse {
        Some(c) => c,
        None => {
            conn.send_line("You don't see a corpse here.");
            return;
        }
    };

    let player_db_id = world
        .query_one::<&core::DbId>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.0));

    if let Ok(mut q) = world.query_one::<&core::Corpse>(corpse)
        && let Some(c_comp) = q.get()
    {
        match c_comp.lootable_by {
            core::LootRule::Public => {}
            core::LootRule::OwnerOnly => {
                let is_owner = c_comp.owner == Some(entity)
                    || (player_db_id.is_some() && c_comp.owner_db_id == player_db_id);
                if !is_owner {
                    conn.send_line("This corpse does not belong to you.");
                    return;
                }
            }
            core::LootRule::Faction => {
                let is_owner = c_comp.owner == Some(entity)
                    || (player_db_id.is_some() && c_comp.owner_db_id == player_db_id);
                if !is_owner {
                    let faction_allowed = match c_comp.faction_id.as_deref() {
                        Some(fid) => world
                            .query_one::<&core::FactionStanding>(entity)
                            .ok()
                            .and_then(|mut q| q.get().map(|fs| fs.standing(fid) >= 0))
                            .unwrap_or(false),
                        None => false,
                    };
                    if !faction_allowed {
                        conn.send_line("This corpse belongs to another faction.");
                        return;
                    }
                }
            }
            core::LootRule::GroupOnly => {
                let is_owner = c_comp.owner == Some(entity)
                    || (player_db_id.is_some() && c_comp.owner_db_id == player_db_id);
                if !is_owner {
                    let mut in_same_group = false;
                    if let Ok(mut q_gm) = world.query_one::<&core::GroupMember>(entity)
                        && let Some(gm) = q_gm.get()
                    {
                        let group_entity = gm.group_id;
                        if let Ok(mut q_group) = world.query_one::<&core::Group>(group_entity)
                            && let Some(group) = q_group.get()
                        {
                            in_same_group = group.members.iter().any(|m| {
                                (c_comp.owner.is_some() && m.entity == c_comp.owner)
                                    || (c_comp.owner_db_id.is_some()
                                        && Some(m.db_id) == c_comp.owner_db_id)
                            });
                        }
                    }
                    if !in_same_group {
                        conn.send_line("This corpse does not belong to you or your group.");
                        return;
                    }
                }
            }
        }
    }

    let has_inventory = world
        .query_one::<&core::Inventory>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    if !has_inventory {
        conn.send_line("You cannot carry anything.");
        return;
    }

    let mut items = world
        .query_one::<&mut core::Inventory>(corpse)
        .ok()
        .and_then(|mut q| q.get().map(|inv| std::mem::take(&mut inv.0)))
        .unwrap_or_default();

    if let Ok(mut q) = world.query_one::<&mut core::Equipment>(corpse)
        && let Some(eq) = q.get()
    {
        items.extend(
            std::mem::take(&mut eq.slots)
                .into_iter()
                .map(|(_, item)| item),
        );
    }

    if items.is_empty() {
        conn.send_line("The corpse has nothing.");
        return;
    }

    if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity)
        && let Some(inv) = q.get()
    {
        let count = items.len();
        inv.0.extend(items);
        conn.send_line(&format!("You loot {count} item(s) from the corpse."));
    }
    if let Some(templates) = oxide_server::get_templates() {
        super::common::reconcile_quests_and_award_xp(world, conn, entity, &templates);
    }
    let _ = world.insert(entity, (core::Dirty,));
}

#[cfg(test)]
mod tests {
    use super::super::test_helpers::*;
    use super::*;
    use oxide_core::Position;

    #[test]
    fn test_loot_rules_checks() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        world
            .insert(player, (core::DbId(42), core::Inventory::new()))
            .unwrap();

        let item = world.spawn((core::Item::new("sword"),));

        let _corpse_other = world.spawn((
            core::Corpse {
                owner: None,
                owner_db_id: Some(99),
                created_at: std::time::Instant::now(),
                decay_secs: 1800,
                lootable_by: core::LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room_a),
            core::Name::new("corpse"),
            core::Inventory(vec![item]),
        ));

        cmd_loot(&mut world, &mut conn, "loot", "corpse", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("This corpse does not belong to you."))
        );

        let _corpse_mine = world.spawn((
            core::Corpse {
                owner: None,
                owner_db_id: Some(42),
                created_at: std::time::Instant::now(),
                decay_secs: 1800,
                lootable_by: core::LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room_a),
            core::Name::new("my_corpse"),
            core::Inventory(vec![item]),
        ));

        cmd_loot(&mut world, &mut conn, "loot", "my_corpse", &registry);
        let lines = conn.take_lines();
        assert!(
            !lines
                .iter()
                .any(|l| l.contains("This corpse does not belong to you."))
        );
    }

    #[test]
    fn test_two_handed_slot_restrictions() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let weapon_entity = world.spawn((
            core::Item::new("two_handed_sword"),
            core::Name::new("Greatsword"),
            core::Weapon {
                damage_dice: core::dice::DiceRoll::new(2, 6, 0),
                damage_type: core::DamageType::Slash,
                speed: 2.0,
                range: core::WeaponRange::Melee,
                hands: core::WeaponHands::TwoHand,
            },
        ));
        let shield_entity = world.spawn((
            core::Item::new("wooden_shield"),
            core::Name::new("Wooden Shield"),
            core::Armor { base: 2, bonus: 0 },
        ));

        world
            .insert(
                player,
                (
                    core::Inventory(vec![weapon_entity, shield_entity]),
                    core::Equipment::new(),
                ),
            )
            .unwrap();

        cmd_wield(&mut world, &mut conn, "wield", "greatsword", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You wield it.")));

        let has_weapon = world
            .query_one::<&core::Equipment>(player)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|eq| eq.equipped(&core::EquipmentSlot::Weapon).copied())
            })
            .flatten();
        assert_eq!(has_weapon, Some(weapon_entity));

        cmd_wear(&mut world, &mut conn, "wear", "wooden shield", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| {
            l.contains("You are wielding a two-handed weapon and cannot use a shield/off-hand.")
        }));

        let has_shield = world
            .query_one::<&core::Equipment>(player)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|eq| eq.equipped(&core::EquipmentSlot::Shield).copied())
            })
            .flatten();
        assert!(has_shield.is_none());

        cmd_remove(&mut world, &mut conn, "remove", "weapon", &conn_reg);
        let _ = conn.take_lines();

        cmd_wear(&mut world, &mut conn, "wear", "wooden shield", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You wear it.")));

        cmd_wield(&mut world, &mut conn, "wield", "greatsword", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You unequip Wooden Shield to wield the two-handed weapon."))
        );

        let has_shield = world
            .query_one::<&core::Equipment>(player)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|eq| eq.equipped(&core::EquipmentSlot::Shield).copied())
            })
            .flatten();
        assert!(has_shield.is_none());

        let has_weapon = world
            .query_one::<&core::Equipment>(player)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|eq| eq.equipped(&core::EquipmentSlot::Weapon).copied())
            })
            .flatten();
        assert_eq!(has_weapon, Some(weapon_entity));
    }

    #[test]
    fn test_cmd_loot_drains_corpse_no_duplication() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        world.insert(player, (core::Inventory::new(),)).unwrap();

        let loot_item = world.spawn((core::Name::new("Gold Ring"), core::Item::new("ring")));
        let _corpse = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Corpse of Goblin"),
            core::Corpse {
                owner: None,
                owner_db_id: None,
                created_at: std::time::Instant::now(),
                decay_secs: 300,
                lootable_by: core::LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            core::Inventory(vec![loot_item]),
        ));

        cmd_loot(&mut world, &mut conn, "loot", "corpse", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You loot 1 item(s)")));

        let inv_len = world
            .query_one::<&core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .len();
        assert_eq!(inv_len, 1);

        // Second loot must report empty and not duplicate
        cmd_loot(&mut world, &mut conn, "loot", "corpse", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("The corpse has nothing.")));
        let inv_len_after = world
            .query_one::<&core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .len();
        assert_eq!(inv_len_after, 1);
    }

    #[test]
    fn test_cmd_give_rejects_cross_room_player() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (giver, mut conn, mut conn_reg) = test_player(&mut world, room_a);
        world.insert(giver, (core::Inventory::new(),)).unwrap();

        let item = world.spawn((core::Name::new("Ruby"), core::Item::new("ruby")));
        world
            .query_one::<&mut core::Inventory>(giver)
            .unwrap()
            .get()
            .unwrap()
            .0
            .push(item);

        let target = world.spawn((
            core::Position::new(room_b),
            core::Name::new("FarPlayer"),
            core::Player::new(2),
            core::Inventory::default(),
        ));
        let (tx, _rx) = oxide_server::ClientSender::channel();
        conn_reg.register(target, tx);

        cmd_give(
            &mut world,
            &mut conn,
            "give",
            "ruby to FarPlayer",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You don't see that person here."))
        );

        assert_eq!(
            world
                .query_one::<&core::Inventory>(giver)
                .unwrap()
                .get()
                .unwrap()
                .0
                .len(),
            1
        );
        assert_eq!(
            world
                .query_one::<&core::Inventory>(target)
                .unwrap()
                .get()
                .unwrap()
                .0
                .len(),
            0
        );
    }

    #[test]
    fn test_wear_invalid_slot_restrictions_and_two_handed_conflict() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.items.insert(
                "phase4_bad_slot_hat".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_bad_slot_hat".to_string(),
                    name: "Mystery Hat".to_string(),
                    item_type: "armor".to_string(),
                    equipment: Some(core::templates::EquipmentDef {
                        slot: "bogus_slot".to_string(),
                    }),
                    ..Default::default()
                },
            );
            reg.items.insert(
                "phase4_mage_helm".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_mage_helm".to_string(),
                    name: "Arcane Crown".to_string(),
                    item_type: "armor".to_string(),
                    level_requirement: 10,
                    allowed_classes: vec!["mage".to_string()],
                    allowed_races: vec!["elf".to_string()],
                    allowed_alignments: vec!["lawful_good".to_string()],
                    equipment: Some(core::templates::EquipmentDef {
                        slot: "head".to_string(),
                    }),
                    ..Default::default()
                },
            );
            reg.items.insert(
                "phase4_wearable_greatsword".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_wearable_greatsword".to_string(),
                    name: "Heavy Claymore".to_string(),
                    item_type: "weapon".to_string(),
                    equipment: Some(core::templates::EquipmentDef {
                        slot: "weapon".to_string(),
                    }),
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
                    core::Level(5),
                    core::Class("warrior".to_string()),
                    core::Race("human".to_string()),
                    core::Alignment("true_neutral".to_string()),
                    core::Inventory::new(),
                    core::Equipment::new(),
                ),
            )
            .unwrap();

        let bad_hat = world.spawn((
            core::Name::new("Mystery Hat"),
            core::Item::new("phase4_bad_slot_hat"),
        ));
        let mage_helm = world.spawn((
            core::Name::new("Arcane Crown"),
            core::Item::new("phase4_mage_helm"),
        ));
        let claymore = world.spawn((
            core::Name::new("Heavy Claymore"),
            core::Item::new("phase4_wearable_greatsword"),
            core::Weapon {
                damage_dice: core::dice::DiceRoll::new(2, 6, 0),
                damage_type: core::DamageType::Slash,
                speed: 2.0,
                range: core::WeaponRange::Melee,
                hands: core::WeaponHands::TwoHand,
            },
        ));
        let shield = world.spawn((
            core::Name::new("Wooden Shield"),
            core::Item::new("wooden_shield"),
            core::Armor { base: 2, bonus: 0 },
        ));
        world
            .query_one::<&mut core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .extend([bad_hat, mage_helm, claymore, shield]);

        // Invalid slot is rejected rather than defaulting to Torso
        cmd_wear(&mut world, &mut conn, "wear", "mystery hat", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You can't wear that.")));
        assert!(
            world
                .query_one::<&core::Equipment>(player)
                .unwrap()
                .get()
                .unwrap()
                .equipped(&core::EquipmentSlot::Torso)
                .is_none()
        );

        // Level/class/race/alignment restriction blocks wearing
        cmd_wear(&mut world, &mut conn, "wear", "arcane crown", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("at least level 10")));

        // Equip shield, then wear 2H weapon via cmd_wear -> unequips shield
        cmd_wear(&mut world, &mut conn, "wear", "wooden shield", &conn_reg);
        let _ = conn.take_lines();
        cmd_wear(&mut world, &mut conn, "wear", "heavy claymore", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("unequip Wooden Shield")));
        let eq = world
            .query_one::<&core::Equipment>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(eq.equipped(&core::EquipmentSlot::Weapon), Some(&claymore));
        assert!(eq.equipped(&core::EquipmentSlot::Shield).is_none());
    }

    #[test]
    fn test_put_get_utf8_single_item_and_capacity_weight() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.items.insert(
                "phase4_gem".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_gem".to_string(),
                    name: "Ruby Gem".to_string(),
                    weight: 4.0,
                    ..Default::default()
                },
            );
            reg.items.insert(
                "phase4_holding_pouch".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_holding_pouch".to_string(),
                    name: "Holding Pouch".to_string(),
                    weight: 1.0,
                    ..Default::default()
                },
            );
            reg.items.insert(
                "phase4_outer_pack".to_string(),
                core::templates::ItemTemplate {
                    id: "phase4_outer_pack".to_string(),
                    name: "Outer Pack".to_string(),
                    weight: 2.0,
                    ..Default::default()
                },
            );
        })
        .unwrap();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        world
            .insert(room_a, (core::FloorItems::default(),))
            .unwrap();

        let gem1 = world.spawn((core::Name::new("Ruby Gem"), core::Item::new("phase4_gem")));
        let gem2 = world.spawn((
            core::Name::new("Sapphire Gem"),
            core::Item::new("phase4_gem"),
        ));
        let gem3 = world.spawn((
            core::Name::new("Emerald Gem"),
            core::Item::new("phase4_gem"),
        ));
        let pouch = world.spawn((
            core::Name::new("Holding Pouch"),
            core::Item::new("phase4_holding_pouch"),
            core::components::ItemContainer::new(10.0, 10, 50, false, false, None),
        ));
        let outer = world.spawn((
            core::Name::new("Outer Pack"),
            core::Item::new("phase4_outer_pack"),
            core::components::ItemContainer::new(6.0, 10, 0, false, false, None),
        ));
        world
            .insert(
                player,
                (core::Inventory(vec![gem1, gem2, gem3, pouch, outer]),),
            )
            .unwrap();

        // Multi-byte UTF-8 input does not panic
        cmd_put(
            &mut world,
            &mut conn,
            "put",
            "İgem in outer pack",
            &conn_reg,
        );
        let _ = conn.take_lines();
        cmd_get(
            &mut world,
            &mut conn,
            "get",
            "İgem from outer pack",
            &conn_reg,
        );
        let _ = conn.take_lines();

        // Put two gems (4.0 + 4.0 = 8.0 <= 10.0) into 50% weight-reduction Holding Pouch
        cmd_put(
            &mut world,
            &mut conn,
            "put",
            "ruby gem in holding pouch",
            &conn_reg,
        );
        let _ = conn.take_lines();
        cmd_put(
            &mut world,
            &mut conn,
            "put",
            "sapphire gem in holding pouch",
            &conn_reg,
        );
        let _ = conn.take_lines();
        // 3rd gem (8.0 + 4.0 = 12.0 > 10.0) fails capacity_weight
        cmd_put(
            &mut world,
            &mut conn,
            "put",
            "emerald gem in holding pouch",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("cannot hold that much weight"))
        );

        // Effective weight of Holding Pouch: 1.0 + 8.0 * 0.5 = 5.0 <= Outer Pack capacity 6.0 -> succeeds
        cmd_put(
            &mut world,
            &mut conn,
            "put",
            "holding pouch into outer pack",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You put holding pouch")));

        // Retrieve pouch from outer pack, then verify ambiguous prefix `gem` in get extracts only 1 item
        cmd_get(
            &mut world,
            &mut conn,
            "get",
            "holding pouch from outer pack",
            &conn_reg,
        );
        let _ = conn.take_lines();
        cmd_get(
            &mut world,
            &mut conn,
            "get",
            "gem from holding pouch",
            &conn_reg,
        );
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::components::ItemContainer>(pouch)
                .unwrap()
                .get()
                .unwrap()
                .contents
                .len(),
            1
        );
    }

    #[test]
    fn test_give_drop_remove_preserve_atomicity_without_target_components() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, mut conn_reg) = test_player(&mut world, room_a);
        let torch = world.spawn((core::Name::new("Torch"), core::Item::new("torch")));
        let target = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Bystander"),
            core::Player::new(2),
        ));
        let (tx, _rx) = oxide_server::ClientSender::channel();
        conn_reg.register(target, tx);
        world
            .insert(player, (core::Inventory(vec![torch]),))
            .unwrap();

        // Missing target Inventory keeps item in giver Inventory
        cmd_give(
            &mut world,
            &mut conn,
            "give",
            "torch to Bystander",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("cannot carry anything")));
        assert_eq!(
            world
                .query_one::<&core::Inventory>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            vec![torch]
        );

        // Missing FloorItems on room_a keeps item in Inventory
        cmd_drop(&mut world, &mut conn, "drop", "torch", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("cannot drop items")));
        assert_eq!(
            world
                .query_one::<&core::Inventory>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            vec![torch]
        );

        // cmd_remove without Inventory leaves item equipped
        let helm_ent = world.spawn((core::Name::new("Helm"), core::Item::new("helm")));
        let mut eq = core::Equipment::new();
        eq.equip(core::EquipmentSlot::Head, helm_ent);
        let _ = world.remove_one::<core::Inventory>(player);
        world.insert(player, (eq,)).unwrap();
        cmd_remove(&mut world, &mut conn, "remove", "head", &conn_reg);
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::Equipment>(player)
                .unwrap()
                .get()
                .unwrap()
                .equipped(&core::EquipmentSlot::Head),
            Some(&helm_ent)
        );
    }

    #[test]
    fn test_loot_drains_corpse_equipment_and_enforces_faction_rule() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        let mut standing = core::FactionStanding::new();
        standing.set_standing("city_guard", -50);
        world
            .insert(player, (core::Inventory::new(), standing))
            .unwrap();

        let worn_sword = world.spawn((core::Name::new("Guard Blade"), core::Item::new("sword")));
        let mut corpse_eq = core::Equipment::new();
        corpse_eq.equip(core::EquipmentSlot::Weapon, worn_sword);

        let _faction_corpse = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Corpse of Guard"),
            core::Corpse {
                owner: None,
                owner_db_id: None,
                created_at: std::time::Instant::now(),
                decay_secs: 300,
                lootable_by: core::LootRule::Faction,
                faction_id: Some("city_guard".to_string()),
                death_xp_lost: 0,
            },
            core::Inventory::new(),
            corpse_eq,
        ));

        // Negative standing cannot loot faction corpse
        cmd_loot(&mut world, &mut conn, "loot", "guard", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("another faction")));

        // Raise standing to >= 0 -> loots equipped item off corpse
        world
            .query_one::<&mut core::FactionStanding>(player)
            .unwrap()
            .get()
            .unwrap()
            .set_standing("city_guard", 0);
        cmd_loot(&mut world, &mut conn, "loot", "guard", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You loot 1 item(s)")));
        assert!(
            world
                .query_one::<&core::Inventory>(player)
                .unwrap()
                .get()
                .unwrap()
                .0
                .contains(&worn_sword)
        );
    }

    #[test]
    fn test_phase6_remove_by_name_examine_repair_equipped_and_gating() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                room_a,
                (
                    core::RoomTags {
                        tags: vec!["station:forge".to_string()],
                    },
                    core::FloorItems::default(),
                ),
            )
            .unwrap();

        let quiver = world.spawn((core::Name::new("iron quiver"), core::Durability::new(50)));
        world
            .query_one::<&mut core::Durability>(quiver)
            .unwrap()
            .get()
            .unwrap()
            .current = 40;

        let mut eq = core::Equipment::new();
        eq.equip(core::EquipmentSlot::Ammo, quiver);
        world
            .insert(
                player,
                (
                    eq,
                    core::Inventory::new(),
                    core::Wallet::new(0, 0, 100, 0),
                    core::PlayerState::Resting(core::RestState::Standing),
                ),
            )
            .unwrap();

        cmd_examine(&mut world, &mut conn, "examine", "quiver", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("iron quiver")));
        assert!(lines.iter().any(|l| l.contains("Durability: 40/50")));

        cmd_repair(&mut world, &mut conn, "repair", "quiver", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("good as new")));
        assert_eq!(
            world
                .query_one::<&core::Durability>(quiver)
                .unwrap()
                .get()
                .unwrap()
                .current,
            50
        );

        cmd_remove(&mut world, &mut conn, "remove", "quiver", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You remove it.")));
        assert!(
            world
                .query_one::<&core::Inventory>(player)
                .unwrap()
                .get()
                .unwrap()
                .0
                .contains(&quiver)
        );

        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Sleeping),),
            )
            .unwrap();
        cmd_drop(&mut world, &mut conn, "drop", "quiver", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("while sleeping")));
    }

    #[test]
    fn test_put_and_give_two_arg_syntax() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (alice, mut alice_conn, mut registry) = test_player(&mut world, room_a);
        let (bob, _bob_conn, _reg2) = test_player(&mut world, room_a);
        let (tx_bob, _rx_bob) = oxide_server::ClientSender::channel();
        world
            .insert(bob, (core::Name::new("Bob"), core::Inventory::new()))
            .unwrap();
        registry.register(bob, tx_bob);

        let apple = world.spawn((core::Item::new("apple"), core::Name::new("red apple")));
        let bag = world.spawn((
            core::Item::new("bag"),
            core::Name::new("leather bag"),
            core::components::ItemContainer {
                contents: Vec::new(),
                capacity_weight: 50.0,
                max_items: 10,
                weight_reduction_pct: 0,
                is_closed: false,
                is_locked: false,
                key_template_id: None,
            },
        ));
        world
            .insert(alice, (core::Inventory(vec![apple, bag]),))
            .unwrap();

        // Two-arg put (no "in")
        cmd_put(&mut world, &mut alice_conn, "put", "apple bag", &registry);
        let put_out = alice_conn.take_lines().join("\n");
        assert!(put_out.contains("You put red apple"), "put out: {put_out}");

        // Get it back out and test two-arg give (no "to")
        cmd_get(&mut world, &mut alice_conn, "get", "apple bag", &registry);
        let _ = alice_conn.take_lines();
        cmd_give(&mut world, &mut alice_conn, "give", "apple Bob", &registry);
        let give_out = alice_conn.take_lines().join("\n");
        assert!(
            give_out.contains("You give") && give_out.contains("Bob"),
            "give out: {give_out}"
        );
    }
}
