use crate::{templates::TriggerDef, Durability, Entity, Equipment, World};

/// Evaluate item triggers for an entity when a specific event fires.
/// Scans only the entity's equipped, non-broken items for triggers matching `event`,
/// rolls chance, and returns the triggers that fired.
pub fn process_triggers(world: &World, entity: Entity, event: &str) -> Vec<TriggeredEffect> {
    let mut results = Vec::new();

    let equipment = world
        .query_one::<&Equipment>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());

    if let Some(ref eq) = equipment {
        for (_slot, item_entity) in &eq.slots {
            collect_item_triggers(world, *item_entity, event, &mut results);
        }
    }

    results
}

/// Collect triggers from a single non-broken item entity that match the given event.
fn collect_item_triggers(
    world: &World,
    item_entity: Entity,
    event: &str,
    results: &mut Vec<TriggeredEffect>,
) {
    let is_broken = world
        .query_one::<&Durability>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.is_broken()))
        .unwrap_or(false);
    if is_broken {
        return;
    }

    let item_triggers = world
        .query_one::<&ItemTriggers>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|t| t.0.clone()));

    let Some(triggers) = item_triggers else {
        return;
    };

    for trigger in &triggers {
        if trigger.event == event && fastrand::u8(0..100) < trigger.chance {
            results.push(TriggeredEffect {
                item: item_entity,
                cast: trigger.cast.clone(),
                target: trigger.target.clone(),
                script: trigger.script.clone(),
            });
        }
    }
}

/// Execute fired item triggers (skill `cast` effects and/or `script` hooks).
/// `actor` is the wearer/trigger owner; `opponent` is the other combatant if in combat.
pub fn execute_triggered_effects(
    world: &mut World,
    actor: Entity,
    opponent: Option<Entity>,
    triggers: &[TriggeredEffect],
) -> Vec<String> {
    let mut msgs = Vec::new();
    for tr in triggers {
        let resolved_target = match tr.target.to_lowercase().as_str() {
            "self" | "" => Some(actor),
            _ => opponent.or(Some(actor)),
        };

        if let Some(ref script) = tr.script {
            if !script.is_empty() {
                if let Some(bridge) = crate::scripting::get_scripting_bridge() {
                    let _ = bridge.execute_trigger(
                        script,
                        tr.item,
                        Some(actor),
                        resolved_target,
                        world,
                    );
                }
            }
        }

        if !tr.cast.is_empty() {
            if let Some(templates) = crate::templates::get_global_templates() {
                let skill_def = templates.skills.get(&tr.cast).or_else(|| {
                    templates
                        .resolve_skill(&tr.cast, None)
                        .ok()
                        .and_then(|id| templates.skills.get(&id))
                });
                if let Some(skill) = skill_def {
                    if let Some(ref effect) = skill.effect {
                        let effect_msgs = crate::systems::skill_use::apply_skill_effect_no_triggers(
                            world,
                            actor,
                            resolved_target,
                            effect,
                            &skill.name,
                            &templates,
                        );
                        msgs.extend(effect_msgs);
                    }
                    if let Some(ref script) = skill.script {
                        if !script.is_empty() {
                            if let Some(bridge) = crate::scripting::get_scripting_bridge() {
                                let _ =
                                    bridge.execute_use_skill(script, actor, resolved_target, world);
                            }
                        }
                    }
                }
            }
        }
    }
    msgs
}

/// A trigger that fired — callers execute via `execute_triggered_effects`.
#[derive(Debug, Clone)]
pub struct TriggeredEffect {
    pub item: Entity,
    pub cast: String,
    pub target: String,
    pub script: Option<String>,
}

/// Component storing trigger definitions on an item entity.
/// Populated from the item template when the item is spawned.
#[derive(Debug, Clone)]
pub struct ItemTriggers(pub Vec<TriggerDef>);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EquipmentSlot;

    #[test]
    fn test_no_triggers_on_empty() {
        let mut world = World::new();
        let e = world.spawn((Equipment::new(),));
        let results = process_triggers(&world, e, "on_hit");
        assert!(results.is_empty());
    }

    #[test]
    fn test_trigger_fires_with_100_chance() {
        let mut world = World::new();
        let e = world.spawn((Equipment::new(),));

        let item = world.spawn((ItemTriggers(vec![TriggerDef {
            event: "on_hit".into(),
            chance: 100,
            cast: "fire_bolt".into(),
            target: "target".into(),
            script: None,
            params: std::collections::HashMap::new(),
        }]),));

        let mut q_eq = world.query_one::<&mut Equipment>(e).unwrap();
        q_eq.get().unwrap().equip(EquipmentSlot::Weapon, item);
        drop(q_eq);

        let results = process_triggers(&world, e, "on_hit");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].cast, "fire_bolt");
    }

    #[test]
    fn test_trigger_does_not_fire_for_unmatched_event() {
        let mut world = World::new();
        let e = world.spawn((Equipment::new(),));

        let item = world.spawn((ItemTriggers(vec![TriggerDef {
            event: "on_hit".into(),
            chance: 100,
            cast: "fire_bolt".into(),
            target: "target".into(),
            script: None,
            params: std::collections::HashMap::new(),
        }]),));

        let mut q_eq = world.query_one::<&mut Equipment>(e).unwrap();
        q_eq.get().unwrap().equip(EquipmentSlot::Weapon, item);
        drop(q_eq);

        let results = process_triggers(&world, e, "on_wear");
        assert!(results.is_empty());
    }

    #[test]
    fn test_triggers_ignore_inventory_and_broken_items() {
        let mut world = World::new();
        let inv_item = world.spawn((ItemTriggers(vec![TriggerDef {
            event: "on_hit".into(),
            chance: 100,
            cast: "fire_bolt".into(),
            target: "target".into(),
            script: None,
            params: std::collections::HashMap::new(),
        }]),));
        let broken_eq = world.spawn((
            ItemTriggers(vec![TriggerDef {
                event: "on_hit".into(),
                chance: 100,
                cast: "ice_bolt".into(),
                target: "target".into(),
                script: Some("items/proc.rhai".into()),
                params: std::collections::HashMap::new(),
            }]),
            Durability {
                current: 0,
                max: 10,
                decay_rate: 1.0,
            },
        ));
        let mut eq = Equipment::new();
        eq.equip(EquipmentSlot::Weapon, broken_eq);
        let mut inv = crate::Inventory::new();
        inv.0.push(inv_item);
        let actor = world.spawn((eq, inv));

        let results = process_triggers(&world, actor, "on_hit");
        assert!(
            results.is_empty(),
            "carried inventory items and broken equipment must not fire triggers"
        );
    }
}
