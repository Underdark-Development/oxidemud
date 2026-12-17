use crate::{ActiveStance, Entity, World};

/// Combat formula modifiers derived from an active combat stance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StanceModifiers {
    pub ac_delta: i32,
    pub attack_delta: i32,
    pub damage_delta: i32,
}

/// Apply stance modifiers to all entities with ActiveStance.
/// Modifiers are resolved inline during AC/hit/damage calculations via `get_stance_modifiers`.
pub fn run_stance_pulse(world: &mut World) {
    let _ = world;
}

/// Get the stance ID for an entity, if any.
pub fn get_active_stance(world: &World, entity: Entity) -> Option<String> {
    world
        .query_one::<&ActiveStance>(entity)
        .ok()
        .and_then(|mut q| q.get().and_then(|s| s.0.clone()))
}

/// Compute stance AC, attack, and damage modifiers for an entity.
/// Prefers registered `StanceDef` templates, falling back to built-in stances.
pub fn get_stance_modifiers(world: &World, entity: Entity) -> StanceModifiers {
    let Some(stance_id) = get_active_stance(world, entity) else {
        return StanceModifiers::default();
    };
    let lower = stance_id.to_lowercase();

    if let Some(templates) = crate::templates::get_global_templates() {
        if let Some(def) = templates.stances.get(&lower).or_else(|| {
            templates
                .stances
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&stance_id))
                .map(|(_, v)| v)
        }) {
            return StanceModifiers {
                ac_delta: def.ac_bonus as i32 - def.ac_penalty.abs() as i32,
                attack_delta: -(def.attack_penalty.abs() as i32),
                damage_delta: def.damage_bonus as i32,
            };
        }
    }

    match lower.as_str() {
        "defensive" => StanceModifiers {
            ac_delta: 2,
            attack_delta: -2,
            damage_delta: -1,
        },
        "offensive" | "aggressive" => StanceModifiers {
            ac_delta: -2,
            attack_delta: 1,
            damage_delta: 2,
        },
        "berserk" => StanceModifiers {
            ac_delta: -4,
            attack_delta: 2,
            damage_delta: 4,
        },
        _ => StanceModifiers::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_active_stance_none() {
        let mut world = World::new();
        let e = world.spawn((ActiveStance(None),));
        assert_eq!(get_active_stance(&world, e), None);
    }

    #[test]
    fn test_get_active_stance_some() {
        let mut world = World::new();
        let e = world.spawn((ActiveStance(Some("defensive".to_string())),));
        assert_eq!(get_active_stance(&world, e), Some("defensive".to_string()));
        assert_eq!(
            get_stance_modifiers(&world, e),
            StanceModifiers {
                ac_delta: 2,
                attack_delta: -2,
                damage_delta: -1
            }
        );

        world
            .insert(e, (ActiveStance(Some("berserk".to_string())),))
            .unwrap();
        assert_eq!(
            get_stance_modifiers(&world, e),
            StanceModifiers {
                ac_delta: -4,
                attack_delta: 2,
                damage_delta: 4
            }
        );
    }
}
