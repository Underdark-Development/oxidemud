use std::time::Instant;

use crate::{Corpse, Entity, Equipment, FloorItems, Inventory, Name, Position, World};

/// Details about a corpse that expired and decayed into dust.
#[derive(Debug, Clone)]
pub struct CorpseDecayEvent {
    pub room: Entity,
    pub corpse_name: String,
    pub spilled_items: bool,
}

/// Sweep expired corpses, transfer items to room floor, and report decay events.
pub fn run_corpse_pulse(world: &mut World) -> Vec<CorpseDecayEvent> {
    let now = Instant::now();
    let expired: Vec<(Entity, Entity)> = {
        let mut q = world.query::<(Entity, (&Corpse, &Position))>();
        q.iter()
            .filter_map(|(raw, (corpse, pos))| {
                let elapsed = now.duration_since(corpse.created_at).as_secs();
                if elapsed >= corpse.decay_secs {
                    Some((raw, pos.room))
                } else {
                    None
                }
            })
            .collect()
    };

    let mut events = Vec::new();

    for (corpse, room) in expired {
        let corpse_name = world
            .query_one::<&Name>(corpse)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.0.clone()))
            .unwrap_or_else(|| "A corpse".to_string());

        // Transfer inventory items to room floor
        let items = world
            .query_one::<&Inventory>(corpse)
            .ok()
            .and_then(|mut q| q.get().map(|inv| inv.0.clone()))
            .unwrap_or_default();

        // Transfer equipment items to room floor
        let eq_items = world
            .query_one::<&Equipment>(corpse)
            .ok()
            .and_then(|mut q| {
                q.get().map(|eq| {
                    eq.slots
                        .iter()
                        .map(|(_, item)| *item)
                        .collect::<Vec<Entity>>()
                })
            })
            .unwrap_or_default();

        let mut all_items = items;
        all_items.extend(eq_items);
        let spilled_items = !all_items.is_empty();

        // Add items to room's FloorItems
        if spilled_items {
            let appended = {
                if let Ok(mut q) = world.query_one::<&mut FloorItems>(room) {
                    if let Some(floor) = q.get() {
                        floor.0.extend(all_items.iter().copied());
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if !appended {
                let _ = world.insert(room, (FloorItems(all_items),));
            }
        }

        // Despawn corpse
        if world.despawn(corpse).is_ok() {
            events.push(CorpseDecayEvent {
                room,
                corpse_name,
                spilled_items,
            });
        }
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LootRule;

    #[test]
    fn test_no_expired_corpses() {
        let mut world = World::new();
        let room = world.spawn((FloorItems::default(),));
        let corpse = world.spawn((
            Corpse {
                owner: None,
                owner_db_id: None,
                created_at: Instant::now(),
                decay_secs: 3600,
                lootable_by: LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room),
            Inventory::new(),
        ));
        run_corpse_pulse(&mut world);
        // Corpse should still exist
        assert!(world.query_one::<&Corpse>(corpse).is_ok());
    }

    #[test]
    fn test_expired_corpse_inserts_floor_items_when_missing() {
        let mut world = World::new();
        let room = world.spawn((crate::Room::new("Bare Room", "No floor items yet"),));
        let sword = world.spawn((crate::Name::new("iron sword"),));
        let corpse = world.spawn((
            Corpse {
                owner: None,
                owner_db_id: None,
                created_at: Instant::now() - std::time::Duration::from_secs(400),
                decay_secs: 300,
                lootable_by: LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room),
            Inventory(vec![sword]),
        ));

        let events = run_corpse_pulse(&mut world);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].room, room);
        assert_eq!(events[0].corpse_name, "A corpse");
        assert!(events[0].spilled_items);

        assert!(world.query_one::<&Corpse>(corpse).is_err());
        let floor = world
            .query_one::<&FloorItems>(room)
            .unwrap()
            .get()
            .unwrap()
            .0
            .clone();
        assert_eq!(floor, vec![sword]);

        // Empty expired corpse emits spilled_items = false and preserves corpse Name
        let empty_corpse = world.spawn((
            Name::new("corpse of goblin"),
            Corpse {
                owner: None,
                owner_db_id: None,
                created_at: Instant::now() - std::time::Duration::from_secs(400),
                decay_secs: 300,
                lootable_by: LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room),
            Inventory::new(),
        ));
        let empty_events = run_corpse_pulse(&mut world);
        assert_eq!(empty_events.len(), 1);
        assert_eq!(empty_events[0].corpse_name, "corpse of goblin");
        assert!(!empty_events[0].spilled_items);
        assert!(world.query_one::<&Corpse>(empty_corpse).is_err());
    }
}
