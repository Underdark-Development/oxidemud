use std::collections::HashMap;

use oxide_core::{
    Direction, Entity, Exit, FloorItems, PortalExit, Position, Room, RoomExits, RoomPortals, World,
    PORTAL_HIDDEN,
};

pub fn init_world() -> World {
    use oxide_core::{RoomFlags, RoomKey, VOID_ROOM_KEY};

    let mut world = World::new();

    let void_room = world.spawn((
        Room::new("The Void", "You are floating in a void"),
        oxide_core::VoidRoom,
        RoomKey(VOID_ROOM_KEY.to_string()),
        RoomFlags(
            oxide_core::ROOM_NO_TELEPORT_IN
                | oxide_core::ROOM_NO_TELEPORT_OUT
                | oxide_core::ROOM_SILENT,
        ),
    ));

    world
        .insert(void_room, (Position::new(void_room),))
        .expect("void room should exist");

    world
}

use oxide_core::templates::TemplateRegistry;

/// Spawn all areas from `registry` into the ECS world in three global passes so
/// cross-area exits and portals resolve cleanly.
pub fn spawn_all_areas(world: &mut World, registry: &TemplateRegistry) {
    let mut global_room_map: HashMap<String, Entity> = HashMap::new();

    for area in registry.areas.values() {
        spawn_area_rooms(world, area, &mut global_room_map);
    }
    for area in registry.areas.values() {
        resolve_area_links(world, area, &global_room_map);
    }
    for area in registry.areas.values() {
        spawn_area_contents(world, area, &global_room_map, registry);
    }
}

/// Spawn all rooms and their mobs/items from a single area template into the ECS world.
#[cfg(test)]
pub fn spawn_area(
    world: &mut World,
    area: &oxide_core::templates::AreaTemplate,
    registry: &TemplateRegistry,
) {
    let mut room_map: HashMap<String, Entity> = HashMap::new();
    spawn_area_rooms(world, area, &mut room_map);
    resolve_area_links(world, area, &room_map);
    spawn_area_contents(world, area, &room_map, registry);
}

fn resolve_dest_entity(
    area_id: &str,
    dest_str: &str,
    room_map: &HashMap<String, Entity>,
) -> Option<Entity> {
    if dest_str.contains(':') {
        room_map.get(dest_str).copied()
    } else {
        room_map.get(&format!("{area_id}:{dest_str}")).copied()
    }
}

fn spawn_area_rooms(
    world: &mut World,
    area: &oxide_core::templates::AreaTemplate,
    room_map: &mut HashMap<String, Entity>,
) {
    for (room_id, room_tpl) in &area.rooms {
        let key = format!("{}:{room_id}", area.id);
        let mut f_bits = 0;
        for f in &room_tpl.flags {
            match f.as_str() {
                "portal_in" => f_bits |= oxide_core::ROOM_PORTAL_IN,
                "portal_out" => f_bits |= oxide_core::ROOM_PORTAL_OUT,
                "no_teleport" => {
                    f_bits |= oxide_core::ROOM_NO_TELEPORT_IN | oxide_core::ROOM_NO_TELEPORT_OUT
                }
                "no_teleport_in" => f_bits |= oxide_core::ROOM_NO_TELEPORT_IN,
                "no_teleport_out" => f_bits |= oxide_core::ROOM_NO_TELEPORT_OUT,
                "safe" => f_bits |= oxide_core::ROOM_SAFE,
                "no_recall" => f_bits |= oxide_core::ROOM_NO_RECALL,
                "silent" => f_bits |= oxide_core::ROOM_SILENT,
                _ => {}
            }
        }
        let entity = world.spawn((
            Room::new(&room_tpl.name, &room_tpl.description)
                .with_script(room_tpl.script.clone())
                .with_sector(room_tpl.sector.clone()),
            oxide_core::RoomFlags(f_bits),
            oxide_core::RoomKey(key.clone()),
            oxide_core::ScriptParams(room_tpl.params.clone()),
            oxide_core::RoomTags::new(room_tpl.flags.clone()),
            oxide_core::WeatherState::default(),
            FloorItems::default(),
        ));
        world.insert(entity, (Position::new(entity),)).unwrap();
        if room_tpl.allow_revive {
            world
                .insert(entity, (oxide_core::RoomAllowRevive,))
                .unwrap();
        }
        room_map.insert(key, entity);
    }
}

fn resolve_area_links(
    world: &mut World,
    area: &oxide_core::templates::AreaTemplate,
    room_map: &HashMap<String, Entity>,
) {
    for (room_id, room_tpl) in &area.rooms {
        let Some(&room_entity) = room_map.get(&format!("{}:{room_id}", area.id)) else {
            continue;
        };
        let mut exits = Vec::new();

        for (dir_str, exit_tpl) in &room_tpl.exits {
            if let Some(direction) = Direction::try_from(dir_str) {
                if let Some(dest_entity) = resolve_dest_entity(&area.id, exit_tpl.dest(), room_map)
                {
                    let mut exit = Exit::new(direction, dest_entity);
                    if let oxide_core::ExitTemplate::Detailed {
                        door,
                        closed,
                        locked,
                        key_id,
                        hidden,
                        ..
                    } = exit_tpl
                    {
                        if *door {
                            exit.flags |= oxide_core::EXIT_IS_DOOR;
                        }
                        if *closed {
                            exit.flags |= oxide_core::EXIT_IS_CLOSED;
                        }
                        if *locked {
                            exit.flags |= oxide_core::EXIT_IS_LOCKED;
                        }
                        if *hidden {
                            exit.flags |= oxide_core::EXIT_HIDDEN;
                        }
                        exit.key_id = key_id.clone();
                    }
                    exits.push(exit);
                }
            }
        }

        if !exits.is_empty() {
            exits.sort_by_key(|e| e.direction as u8);
            world.insert(room_entity, (RoomExits(exits),)).unwrap();
        }

        let mut portals = Vec::new();
        for portal_tpl in &room_tpl.portals {
            let Some(dest_entity) = resolve_dest_entity(&area.id, &portal_tpl.dest, room_map)
            else {
                tracing::warn!(
                    "Portal '{}' destination '{}' not found in {}/{}",
                    portal_tpl.keyword,
                    portal_tpl.dest,
                    area.id,
                    room_id
                );
                continue;
            };
            let mut portal =
                PortalExit::new(&portal_tpl.keyword, dest_entity, &portal_tpl.description)
                    .with_room_desc(portal_tpl.room_desc.clone());
            for flag in &portal_tpl.flags {
                if flag == "hidden" {
                    portal.flags |= PORTAL_HIDDEN;
                }
            }
            portals.push(portal);
        }

        if !portals.is_empty() {
            world.insert(room_entity, (RoomPortals(portals),)).unwrap();
        }
    }
}

fn spawn_area_contents(
    world: &mut World,
    area: &oxide_core::templates::AreaTemplate,
    global_room_map: &HashMap<String, Entity>,
    registry: &TemplateRegistry,
) {
    let area_room_map: HashMap<&str, Entity> = area
        .rooms
        .keys()
        .filter_map(|rid| {
            global_room_map
                .get(&format!("{}:{rid}", area.id))
                .map(|&ent| (rid.as_str(), ent))
        })
        .collect();

    for (room_id, room_tpl) in &area.rooms {
        let Some(&room_entity) = area_room_map.get(room_id.as_str()) else {
            continue;
        };

        for spawn in &room_tpl.content.mobs {
            let Some(mob_tpl) = registry.mobs.get(&spawn.template_id) else {
                tracing::warn!(
                    "Mob template '{}' not found, skipped spawn in {}/{}",
                    spawn.template_id,
                    area.id,
                    room_id
                );
                continue;
            };

            for _ in 0..spawn.count {
                oxide_core::spawn_room_mob(
                    world,
                    area,
                    room_entity,
                    mob_tpl,
                    &area_room_map,
                    registry,
                );
            }
        }

        for item_spawn in &room_tpl.content.items {
            let Some(item_tpl) = registry.items.get(&item_spawn.template_id) else {
                tracing::warn!(
                    "Item template '{}' not found, skipped spawn in {}/{}",
                    item_spawn.template_id,
                    area.id,
                    room_id
                );
                continue;
            };

            let mut spawned_items = Vec::with_capacity(item_spawn.count as usize);
            for _ in 0..item_spawn.count {
                spawned_items.push(item_tpl.spawn(world));
            }
            if !spawned_items.is_empty() {
                if let Ok(mut q) = world.query_one::<&mut FloorItems>(room_entity) {
                    if let Some(floor) = q.get() {
                        floor.0.extend(spawned_items);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::{Armor, Attributes, Equipment, EquipmentSlot, Npc, Weapon};
    use std::path::{Path, PathBuf};

    fn content_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../content")
    }

    #[test]
    fn spawn_area_applies_mob_combat_template_fields() {
        let mut world = init_world();
        let (registry, _) = oxide_core::content::load_registry(&content_path());
        let area = registry
            .get_area("starting_vale")
            .expect("starting_vale should load");

        spawn_area(&mut world, area, &registry);

        let goblin = {
            let mut q = world.query::<(&Npc, &Attributes, &Armor, &Equipment)>();
            q.iter()
                .find(|(_, (npc, _, _, _))| npc.template_id == "goblin_scavenger")
                .map(|(entity, _)| entity)
                .expect("goblin should spawn")
        };

        let mut attrs = world
            .query_one::<&Attributes>(goblin)
            .expect("goblin should exist");
        assert_eq!(
            attrs.get().expect("goblin should have attributes").strength,
            9
        );

        let mut armor = world
            .query_one::<&Armor>(goblin)
            .expect("goblin should exist");
        assert_eq!(armor.get().expect("goblin should have armor").base, 0);

        let (weapon, torso) = {
            let mut equipment = world
                .query_one::<&Equipment>(goblin)
                .expect("goblin should exist");
            let eq = equipment.get().expect("goblin should have equipment");
            (
                *eq.equipped(&EquipmentSlot::Weapon)
                    .expect("goblin should have a weapon"),
                *eq.equipped(&EquipmentSlot::Torso)
                    .expect("goblin should have torso armor"),
            )
        };

        assert!(world.query_one::<&Weapon>(weapon).is_ok());
        assert!(world.query_one::<&Armor>(torso).is_ok());
    }

    #[test]
    fn actual_content_loads_all_mobs() {
        let (registry, _) = oxide_core::content::load_registry(&content_path());

        assert!(registry.get_mob("temple_acolyte").is_some());
        assert!(registry.get_mob("trainer").is_some());
        assert!(registry.get_mob("banker").is_some());
        assert_eq!(registry.mobs.len(), 33);
        assert_eq!(registry.areas.len(), 3);
        assert_eq!(registry.races.len(), 5);
        assert_eq!(registry.classes.len(), 6);
        assert_eq!(registry.quests.len(), 9);
        let errs = registry.validate();
        if !errs.is_empty() {
            println!("VALIDATION ERRORS: {:#?}", errs);
        }
        assert!(errs.is_empty());
        let warnings = registry.validate_warnings();
        if !warnings.is_empty() {
            println!("VALIDATION WARNINGS: {:#?}", warnings);
        }
        assert!(warnings.is_empty());
    }

    #[test]
    fn spawn_trainer_npc_attaches_trainer_component() {
        let mut world = init_world();
        let (registry, _) = oxide_core::content::load_registry(&content_path());
        let area = registry
            .get_area("starting_vale")
            .expect("starting_vale should load");

        spawn_area(&mut world, area, &registry);

        let trainer = {
            let mut q = world.query::<(&Npc, &oxide_core::Trainer)>();
            q.iter()
                .find(|(_, (npc, _))| npc.template_id == "trainer")
                .map(|(entity, _)| entity)
                .expect("trainer should spawn and have Trainer component")
        };

        let mut q_trainer = world
            .query_one::<&oxide_core::Trainer>(trainer)
            .expect("trainer should exist in world");
        let t = q_trainer.get().expect("should have Trainer component");
        assert_eq!(t.trainer_types, vec!["attributes".to_string()]);
    }
}
