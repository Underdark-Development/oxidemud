use crate::context::with_current_world;
use oxide_core::{Entity, EquipmentSlot};
use rhai::{Array, Dynamic, Engine};

fn parse_slot(slot_name: &str) -> Option<EquipmentSlot> {
    slot_name.trim().parse::<EquipmentSlot>().ok()
}

pub fn register(engine: &mut Engine) {
    engine.register_fn("is_equipped", |item: Entity| -> bool {
        with_current_world(|w| {
            for (_, eq) in w.query::<&oxide_core::Equipment>().iter() {
                if eq.slots.iter().any(|(_, e)| *e == item) {
                    return true;
                }
            }
            false
        })
        .unwrap_or(false)
    });

    engine.register_fn(
        "get_equipped_in_slot",
        |entity: Entity, slot_name: String| -> Dynamic {
            let Some(slot) = parse_slot(&slot_name) else {
                return Dynamic::UNIT;
            };
            with_current_world(|w| {
                w.query_one::<&oxide_core::Equipment>(entity)
                    .ok()
                    .and_then(|mut q| q.get().and_then(|eq| eq.equipped(&slot).copied()))
                    .map(Dynamic::from)
                    .unwrap_or(Dynamic::UNIT)
            })
            .unwrap_or(Dynamic::UNIT)
        },
    );

    engine.register_fn(
        "unequip_slot",
        |target: Entity, slot_name: String| -> Dynamic {
            let Some(slot) = parse_slot(&slot_name) else {
                return Dynamic::UNIT;
            };
            with_current_world(|w| {
                let removed = w
                    .query_one::<&mut oxide_core::Equipment>(target)
                    .ok()
                    .and_then(|mut q| q.get().and_then(|eq| eq.unequip(&slot)));
                let Some(item) = removed else {
                    return Dynamic::UNIT;
                };
                let added_inv = if let Ok(mut q) = w.query_one::<&mut oxide_core::Inventory>(target)
                {
                    if let Some(inv) = q.get() {
                        inv.0.push(item);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !added_inv {
                    if let Some(room) = w
                        .query_one::<&oxide_core::Position>(target)
                        .ok()
                        .and_then(|mut q| q.get().map(|p| p.room))
                    {
                        if let Ok(mut q) = w.query_one::<&mut oxide_core::FloorItems>(room) {
                            if let Some(floor) = q.get() {
                                floor.0.push(item);
                            }
                        }
                    }
                }
                let _ = w.insert(target, (oxide_core::Dirty,));
                Dynamic::from(item)
            })
            .unwrap_or(Dynamic::UNIT)
        },
    );

    engine.register_fn("get_item_template_id", |item: Entity| -> String {
        with_current_world(|w| {
            w.query_one::<&oxide_core::Item>(item)
                .ok()
                .and_then(|mut q| q.get().map(|it| it.template_id.clone()))
                .unwrap_or_default()
        })
        .unwrap_or_default()
    });

    engine.register_fn("get_item_tags", |item: Entity| -> Array {
        with_current_world(|w| {
            let Some(tmpl_id) = w
                .query_one::<&oxide_core::Item>(item)
                .ok()
                .and_then(|mut q| q.get().map(|it| it.template_id.clone()))
            else {
                return Array::new();
            };
            let Some(templates) = oxide_core::templates::get_global_templates() else {
                return Array::new();
            };
            let Some(tmpl) = templates.get_item(&tmpl_id) else {
                return Array::new();
            };
            let mut tags: Vec<Dynamic> = vec![Dynamic::from(tmpl.item_type.clone())];
            if !tmpl.subtype.is_empty() {
                tags.push(Dynamic::from(tmpl.subtype.clone()));
            }
            if let Some(wt) = tmpl.params.get("weapon_type") {
                tags.push(Dynamic::from(wt.clone()));
            }
            if let Some(raw_tags) = tmpl.params.get("tags") {
                for t in raw_tags.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                    tags.push(Dynamic::from(t.to_string()));
                }
            }
            tags
        })
        .unwrap_or_default()
    });

    engine.register_fn("item_has_tag", |item: Entity, tag: String| -> bool {
        let needle = tag.trim().to_ascii_lowercase();
        with_current_world(|w| {
            let Some(tmpl_id) = w
                .query_one::<&oxide_core::Item>(item)
                .ok()
                .and_then(|mut q| q.get().map(|it| it.template_id.clone()))
            else {
                return false;
            };
            let Some(templates) = oxide_core::templates::get_global_templates() else {
                return false;
            };
            let Some(tmpl) = templates.get_item(&tmpl_id) else {
                return false;
            };
            if tmpl.item_type.eq_ignore_ascii_case(&needle) {
                return true;
            }
            if !tmpl.subtype.is_empty() && tmpl.subtype.eq_ignore_ascii_case(&needle) {
                return true;
            }
            if tmpl
                .params
                .get("weapon_type")
                .is_some_and(|wt| wt.eq_ignore_ascii_case(&needle))
            {
                return true;
            }
            if tmpl.params.get("tags").is_some_and(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .any(|t| t.eq_ignore_ascii_case(&needle))
            }) {
                return true;
            }
            false
        })
        .unwrap_or(false)
    });

    engine.register_fn("get_weapon_damage_type", |item: Entity| -> String {
        with_current_world(|w| {
            w.query_one::<&oxide_core::Weapon>(item)
                .ok()
                .and_then(|mut q| q.get().map(|wep| wep.damage_type.as_str().to_string()))
                .unwrap_or_default()
        })
        .unwrap_or_default()
    });
}
