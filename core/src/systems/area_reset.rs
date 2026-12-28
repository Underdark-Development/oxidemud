use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::templates::{AreaTemplate, ExitTemplate, RoomTemplate, TemplateRegistry};
use crate::{
    Direction, Entity, FloorItems, Item, Npc, PatrolRoute, Position, RoomExits, RoomKey,
    WanderBounds, World,
};

/// Default area reset interval (15 minutes) when `[reset_interval]` is omitted.
pub const DEFAULT_RESET_INTERVAL_SECS: u64 = 900;

/// Tracks when each area was last reset.
#[derive(Debug, Clone)]
pub struct AreaResetTracker {
    last_reset: HashMap<String, Instant>,
    boot_time: Instant,
}

impl Default for AreaResetTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AreaResetTracker {
    pub fn new() -> Self {
        Self {
            last_reset: HashMap::new(),
            boot_time: Instant::now(),
        }
    }

    /// Seed or override an area's last-reset timestamp (primarily for testing).
    pub fn set_last_reset(&mut self, area_id: impl Into<String>, at: Instant) {
        self.last_reset.insert(area_id.into(), at);
    }
}

/// Resolve the effective reset interval for an area.
///
/// - Omitted `[reset_interval]` (`None`) defaults to 900 seconds (15 minutes).
/// - `secs == 0` explicitly disables resets (`None`).
pub fn effective_reset_interval(area: &AreaTemplate) -> Option<Duration> {
    match &area.reset_interval {
        None => Some(Duration::from_secs(
            crate::game_rules().world.default_area_reset_secs,
        )),
        Some(interval) if interval.secs == 0 => None,
        Some(interval) => Some(Duration::from_secs(interval.secs)),
    }
}

/// Resolve patrol routes and wander bounds and spawn a single mob instance in `room_entity`.
pub fn spawn_room_mob(
    world: &mut World,
    area: &AreaTemplate,
    room_entity: Entity,
    mob_tpl: &crate::templates::MobTemplate,
    area_room_map: &HashMap<&str, Entity>,
    registry: &TemplateRegistry,
) -> Entity {
    let npc = mob_tpl.spawn(world, room_entity, registry);

    if !mob_tpl.patrol_route.is_empty() {
        let wps: Vec<Entity> = mob_tpl
            .patrol_route
            .iter()
            .filter_map(|rid| area_room_map.get(rid.as_str()).copied())
            .collect();
        if !wps.is_empty() {
            let _ = world.insert(npc, (PatrolRoute(wps),));
        }
    }

    let wander_bounds = if !mob_tpl.wander_rooms.is_empty() {
        let rooms: Vec<Entity> = mob_tpl
            .wander_rooms
            .iter()
            .filter_map(|rid| area_room_map.get(rid.as_str()).copied())
            .collect();
        if rooms.is_empty() {
            None
        } else {
            Some(WanderBounds(rooms))
        }
    } else if mob_tpl.wander_area {
        let rooms: Vec<Entity> = area
            .rooms
            .keys()
            .filter_map(|rid| area_room_map.get(rid.as_str()).copied())
            .collect();
        if rooms.is_empty() {
            None
        } else {
            Some(WanderBounds(rooms))
        }
    } else {
        None
    };

    if let Some(bounds) = wander_bounds {
        let _ = world.insert(npc, (bounds,));
    }

    npc
}

/// Spawn missing mobs or items for a single room (or initial boot spawn when `existing == 0`).
fn respawn_room_deficit(
    world: &mut World,
    area: &AreaTemplate,
    room_id: &str,
    room_tpl: &RoomTemplate,
    room_entity: Entity,
    area_room_map: &HashMap<&str, Entity>,
    registry: &TemplateRegistry,
) -> usize {
    let mut spawned = 0;

    // Count existing mobs in the area (for wandering/patrolling mobs) or in this room.
    let area_room_entities: std::collections::HashSet<Entity> =
        area_room_map.values().copied().collect();

    for spawn in &room_tpl.content.mobs {
        let Some(mob_tpl) = registry.mobs.get(&spawn.template_id) else {
            continue;
        };

        let is_unbounded_wanderer =
            mob_tpl.ai_mode == "wander" && !mob_tpl.wander_area && mob_tpl.wander_rooms.is_empty();
        let is_area_mobile = mob_tpl.wander_area
            || !mob_tpl.wander_rooms.is_empty()
            || !mob_tpl.patrol_route.is_empty()
            || mob_tpl.ai_mode != "idle";

        let (expected_total, current_count) = if is_unbounded_wanderer {
            let expected: usize = registry
                .areas
                .values()
                .flat_map(|a| a.rooms.values())
                .flat_map(|r| r.content.mobs.iter())
                .filter(|m| m.template_id == spawn.template_id)
                .map(|m| m.count as usize)
                .sum();
            let alive = world
                .query::<&Npc>()
                .iter()
                .filter(|(_, npc)| npc.template_id == spawn.template_id)
                .count();
            (expected, alive)
        } else if is_area_mobile {
            let expected: usize = area
                .rooms
                .values()
                .flat_map(|r| r.content.mobs.iter())
                .filter(|m| m.template_id == spawn.template_id)
                .map(|m| m.count as usize)
                .sum();
            let alive = world
                .query::<(&Npc, &Position)>()
                .iter()
                .filter(|(_, (npc, pos))| {
                    npc.template_id == spawn.template_id && area_room_entities.contains(&pos.room)
                })
                .count();
            (expected, alive)
        } else {
            let alive = world
                .query::<(&Npc, &Position)>()
                .iter()
                .filter(|(_, (npc, pos))| {
                    npc.template_id == spawn.template_id && pos.room == room_entity
                })
                .count();
            (spawn.count as usize, alive)
        };

        let needed = expected_total.saturating_sub(current_count);
        let to_spawn = needed.min(spawn.count as usize);
        for _ in 0..to_spawn {
            spawn_room_mob(world, area, room_entity, mob_tpl, area_room_map, registry);
            spawned += 1;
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

        let existing_items: Vec<Entity> = world
            .query_one::<&FloorItems>(room_entity)
            .ok()
            .and_then(|mut q| q.get().map(|f| f.0.clone()))
            .unwrap_or_default();

        let present_count = existing_items
            .iter()
            .filter(|&&item_ent| {
                world
                    .query_one::<&Item>(item_ent)
                    .ok()
                    .and_then(|mut q| q.get().map(|i| i.template_id == item_spawn.template_id))
                    .unwrap_or(false)
            })
            .count();

        let needed = (item_spawn.count as usize).saturating_sub(present_count);
        if needed > 0 {
            let mut new_items = Vec::with_capacity(needed);
            for _ in 0..needed {
                new_items.push(item_tpl.spawn(world));
                spawned += 1;
            }
            if let Ok(mut q) = world.query_one::<&mut FloorItems>(room_entity) {
                if let Some(floor) = q.get() {
                    floor.0.extend(new_items);
                    continue;
                }
            }
            let _ = world.insert(room_entity, (FloorItems(new_items),));
        }
    }

    // Reset door closed/locked states back to their room template defaults
    for (dir_str, exit_tpl) in &room_tpl.exits {
        if let ExitTemplate::Detailed {
            door: true,
            closed,
            locked,
            ..
        } = exit_tpl
        {
            if let Some(dir) = Direction::try_from(dir_str) {
                if let Ok(mut q) = world.query_one::<&mut RoomExits>(room_entity) {
                    if let Some(exits) = q.get() {
                        if let Some(exit) = exits.0.iter_mut().find(|e| e.direction == dir) {
                            exit.set_closed(*closed || *locked);
                            exit.set_locked(*locked);
                        }
                    }
                }
            }
        }
    }

    spawned
}

/// Check all areas and respawn missing mobs/items for any area whose reset interval has elapsed.
/// Returns total entities spawned across all reset areas.
pub fn run_area_reset_pulse(
    world: &mut World,
    registry: &TemplateRegistry,
    tracker: &mut AreaResetTracker,
    now: Instant,
) -> usize {
    // Build RoomKey -> Entity lookup once
    let room_entities: HashMap<String, Entity> = world
        .query::<&RoomKey>()
        .iter()
        .map(|(ent, key)| (key.0.clone(), ent))
        .collect();

    let mut total_spawned = 0;

    for (area_id, area) in &registry.areas {
        let Some(interval) = effective_reset_interval(area) else {
            continue;
        };

        let last = *tracker
            .last_reset
            .entry(area_id.clone())
            .or_insert(tracker.boot_time);
        if now.duration_since(last) < interval {
            continue;
        }

        tracker.last_reset.insert(area_id.clone(), now);

        let mut area_room_map: HashMap<&str, Entity> = HashMap::new();
        for room_id in area.rooms.keys() {
            let key = format!("{area_id}:{room_id}");
            if let Some(&ent) = room_entities.get(&key) {
                area_room_map.insert(room_id.as_str(), ent);
            }
        }

        for (room_id, room_tpl) in &area.rooms {
            let Some(&room_entity) = area_room_map.get(room_id.as_str()) else {
                continue;
            };
            total_spawned += respawn_room_deficit(
                world,
                area,
                room_id,
                room_tpl,
                room_entity,
                &area_room_map,
                registry,
            );
        }
    }

    total_spawned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{
        AreaTemplate, ItemSpawnEntry, ItemTemplate, MobSpawnEntry, MobTemplate, ResetInterval,
        RoomContent, RoomTemplate,
    };
    use crate::Room;

    fn make_test_registry(reset_interval: Option<ResetInterval>) -> TemplateRegistry {
        let mut reg = TemplateRegistry::new();

        let mob: MobTemplate = toml::from_str(
            r#"
id = "goblin"
name = "Goblin"
short_desc = "a goblin"
description = "A sneaky goblin."
level = 1
health = { current = 20, max = 20 }
"#,
        )
        .unwrap();
        reg.mobs.insert("goblin".to_string(), mob);

        let item = ItemTemplate {
            id: "rock".to_string(),
            name: "A Smooth Rock".to_string(),
            description: "A smooth grey rock.".to_string(),
            item_type: "misc".to_string(),
            ..Default::default()
        };
        reg.items.insert("rock".to_string(), item);

        let room = RoomTemplate {
            id: "cave".to_string(),
            area: "vale".to_string(),
            name: "Cave".to_string(),
            description: "A damp cave.".to_string(),
            exits: HashMap::new(),
            portals: vec![],
            flags: vec![],
            content: RoomContent {
                mobs: vec![MobSpawnEntry {
                    template_id: "goblin".to_string(),
                    count: 2,
                    respawn_secs: None,
                }],
                items: vec![ItemSpawnEntry {
                    template_id: "rock".to_string(),
                    count: 1,
                }],
            },
            allow_revive: false,
            no_weather: false,
            exclude_weather: vec![],
            additional_weather: HashMap::new(),
            z: None,
            sector: None,
            script: None,
            params: HashMap::new(),
        };

        let mut rooms = HashMap::new();
        rooms.insert("cave".to_string(), room);

        reg.areas.insert(
            "vale".to_string(),
            AreaTemplate {
                id: "vale".to_string(),
                name: "Vale".to_string(),
                description: "Test vale".to_string(),
                level_range: None,
                flags: vec![],
                weather_zone: None,
                no_weather: false,
                weather_matrix: HashMap::new(),
                reset_interval,
                credits: None,
                spawns: vec![],
                rooms,
            },
        );

        reg
    }

    #[test]
    fn test_effective_reset_interval_defaults_and_zero_disables() {
        let reg_default = make_test_registry(None);
        assert_eq!(
            effective_reset_interval(&reg_default.areas["vale"]),
            Some(Duration::from_secs(DEFAULT_RESET_INTERVAL_SECS))
        );

        let reg_disabled = make_test_registry(Some(ResetInterval { secs: 0 }));
        assert_eq!(effective_reset_interval(&reg_disabled.areas["vale"]), None);

        let reg_custom = make_test_registry(Some(ResetInterval { secs: 120 }));
        assert_eq!(
            effective_reset_interval(&reg_custom.areas["vale"]),
            Some(Duration::from_secs(120))
        );
    }

    #[test]
    fn test_area_reset_respawns_missing_without_duplicating_living() {
        let reg = make_test_registry(Some(ResetInterval { secs: 60 }));
        let mut world = World::new();
        let room = world.spawn((
            Room::new("Cave", "A damp cave."),
            RoomKey("vale:cave".to_string()),
            FloorItems::default(),
        ));

        let boot = Instant::now();
        let mut tracker = AreaResetTracker {
            last_reset: HashMap::new(),
            boot_time: boot,
        };

        // Before interval elapses, nothing spawns
        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(30)
            ),
            0
        );

        // Once due, spawns 2 goblins + 1 rock = 3
        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(61)
            ),
            3
        );

        // Immediately afterwards, nothing extra spawns
        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(125)
            ),
            0
        );

        // Kill 1 goblin and verify next due reset spawns exactly 1
        let one_goblin = world
            .query::<(&Npc, &Position)>()
            .iter()
            .find(|(_, (_, pos))| pos.room == room)
            .map(|(e, _)| e)
            .unwrap();
        let _ = world.despawn(one_goblin);

        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(190)
            ),
            1
        );
    }

    #[test]
    fn test_area_reset_tracks_unbounded_wanderers_and_resets_doors() {
        let mut reg = make_test_registry(Some(ResetInterval { secs: 60 }));
        reg.mobs.get_mut("goblin").unwrap().ai_mode = "wander".to_string();
        if let Some(area) = reg.areas.get_mut("vale") {
            if let Some(cave) = area.rooms.get_mut("cave") {
                cave.exits.insert(
                    "north".to_string(),
                    ExitTemplate::Detailed {
                        dest: "other:hall".to_string(),
                        door: true,
                        closed: true,
                        locked: true,
                        key_id: Some("k".to_string()),
                        distance: None,
                        hidden: false,
                    },
                );
            }
        }

        let mut world = World::new();
        let other_room = world.spawn((
            Room::new("Hall", "Adjacent room outside vale"),
            RoomKey("other:hall".to_string()),
            FloorItems::default(),
        ));
        let mut door_exit = crate::Exit::new(Direction::North, other_room);
        door_exit.flags |= crate::EXIT_IS_DOOR; // currently open and unlocked
        let cave = world.spawn((
            Room::new("Cave", "A damp cave."),
            RoomKey("vale:cave".to_string()),
            FloorItems::default(),
            RoomExits(vec![door_exit]),
        ));

        let boot = Instant::now();
        let mut tracker = AreaResetTracker {
            last_reset: HashMap::new(),
            boot_time: boot,
        };

        // Initial reset spawns 2 goblins + 1 rock = 3, and closes/locks door
        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(61)
            ),
            3
        );
        let reset_exit = world
            .query_one::<&RoomExits>(cave)
            .unwrap()
            .get()
            .unwrap()
            .0[0]
            .clone();
        assert!(reset_exit.is_closed() && reset_exit.is_locked());

        // Move both unbounded wandering goblins outside `vale` -> next reset spawns 0 extra mobs
        let goblins: Vec<Entity> = world.query::<&Npc>().iter().map(|(e, _)| e).collect();
        for g in goblins {
            let _ = world.insert(g, (Position::new(other_room),));
        }
        assert_eq!(
            run_area_reset_pulse(
                &mut world,
                &reg,
                &mut tracker,
                boot + Duration::from_secs(125)
            ),
            0
        );
    }
}
