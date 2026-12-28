use std::time::Duration;

use crate::{
    regen::{rest_multiplier, PoolRegen},
    Attributes, Energy, Health, Mana, PlayerState, Position, Psi, Stamina, World,
};

fn effective_rest_mult(world: &World, entity: crate::Entity, skip_unconscious: bool) -> f32 {
    if skip_unconscious
        && world
            .query_one::<&Health>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.is_unconscious()))
            .unwrap_or(false)
    {
        return 0.0;
    }

    let in_combat = world
        .query_one::<&crate::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
        .unwrap_or(false);

    if let Ok(mut q) = world.query_one::<&PlayerState>(entity) {
        if let Some(ps) = q.get() {
            let rest = ps.rest();
            if matches!(rest, crate::RestState::Dead) {
                return 0.0;
            }
            if skip_unconscious && matches!(rest, crate::RestState::Unconscious) {
                return 0.0;
            }
            if in_combat {
                return crate::game_rules().regen.rest_mult_in_combat;
            }
            return rest_multiplier(&rest);
        }
    }

    if in_combat {
        crate::game_rules().regen.rest_mult_in_combat
    } else {
        crate::game_rules().regen.rest_mult_standing
    }
}

/// Run one regen pulse for all entities with Health and/or resource pools.
/// Regen rate is modified by the entity's rest state and tick duration.
pub fn run_regen_pulse(
    world: &mut World,
    tick_duration: Duration,
) -> Vec<(crate::Entity, crate::Entity)> {
    // HP regen & bleeding out
    let hp_updates: Vec<(crate::Entity, i32, bool)> = {
        let mut q = world.query::<(&Health, &Attributes)>();
        q.iter()
            .map(|(raw, (hp, attr))| {
                let entity = raw;
                let is_dead = world
                    .query_one::<&PlayerState>(entity)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|ps| {
                            matches!(
                                ps,
                                PlayerState::Dead | PlayerState::Resting(crate::RestState::Dead)
                            )
                        })
                    })
                    .unwrap_or(false);
                if is_dead {
                    (entity, 0, false)
                } else if hp.is_unconscious() {
                    // Bleeding out
                    let bleed = crate::game_rules().death.bleedout_damage_per_tick.max(0);
                    (entity, -bleed, true)
                } else {
                    let rest_mult = effective_rest_mult(world, entity, false);
                    let amount = hp.regen_amount(attr.constitution, rest_mult, tick_duration);
                    (entity, amount, false)
                }
            })
            .collect()
    };

    let mut dead_entities = Vec::new();

    let mut hp_amounts: std::collections::HashMap<crate::Entity, i32> =
        std::collections::HashMap::new();
    for (entity, amount, is_bleeding) in hp_updates {
        if is_bleeding {
            let mut truly_dead = false;
            if let Ok(mut q) = world.query_one::<&mut Health>(entity) {
                if let Some(hp) = q.get() {
                    if amount < 0 {
                        hp.damage(-amount);
                    }
                    let is_player = world
                        .query_one::<&crate::Player>(entity)
                        .is_ok_and(|mut q| q.get().is_some());
                    let dead = if is_player {
                        hp.is_truly_dead()
                    } else {
                        hp.is_dead()
                    };
                    if dead {
                        truly_dead = true;
                    }
                }
            }
            if truly_dead {
                dead_entities.push(entity);
            } else {
                let _ = world.insert(entity, (crate::Dirty,));
            }
        } else if amount > 0 {
            hp_amounts.insert(entity, amount);
        }
    }

    let mut returned_dead = Vec::new();
    for entity in &dead_entities {
        if let Ok(mut q) = world.query_one::<&Position>(*entity) {
            if let Some(pos) = q.get() {
                returned_dead.push((*entity, pos.room));
            }
        }
    }

    for entity in dead_entities {
        crate::systems::combat::handle_death(world, entity);
    }

    let mut stamina_amounts: std::collections::HashMap<crate::Entity, u16> = {
        let mut q = world.query::<&Stamina>();
        q.iter()
            .map(|(e, pool)| {
                (
                    e,
                    pool.regen_amount(effective_rest_mult(world, e, true), tick_duration),
                )
            })
            .collect()
    };
    let mut mana_amounts: std::collections::HashMap<crate::Entity, u16> = {
        let mut q = world.query::<&Mana>();
        q.iter()
            .map(|(e, pool)| {
                (
                    e,
                    pool.regen_amount(effective_rest_mult(world, e, true), tick_duration),
                )
            })
            .collect()
    };

    if let Some(bridge) = crate::scripting::get_scripting_bridge() {
        let mut all_entities: std::collections::HashSet<crate::Entity> =
            hp_amounts.keys().copied().collect();
        all_entities.extend(mana_amounts.keys().copied());
        all_entities.extend(stamina_amounts.keys().copied());
        for entity in all_entities {
            let has_skills = world
                .query_one::<&crate::LearnedSkills>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|ls| !ls.skills.is_empty()))
                .unwrap_or(false);
            if !has_skills {
                continue;
            }
            let hp_g = hp_amounts.get(&entity).copied().unwrap_or(0);
            let mana_g = mana_amounts.get(&entity).copied().unwrap_or(0) as i32;
            let stam_g = stamina_amounts.get(&entity).copied().unwrap_or(0) as i32;
            if let Ok((new_hp, new_mana, new_stam)) =
                bridge.execute_regen_tick_hook(entity, hp_g, mana_g, stam_g, world)
            {
                if new_hp > 0 {
                    hp_amounts.insert(entity, new_hp);
                } else {
                    hp_amounts.remove(&entity);
                }
                mana_amounts.insert(entity, new_mana.max(0) as u16);
                stamina_amounts.insert(entity, new_stam.max(0) as u16);
            }
        }
    }

    for (entity, amount) in hp_amounts {
        if amount > 0 {
            let mut healed = false;
            if let Ok(mut q) = world.query_one::<&mut Health>(entity) {
                if let Some(hp) = q.get() {
                    hp.heal(amount);
                    healed = true;
                }
            }
            if healed
                && world
                    .query_one::<&crate::Player>(entity)
                    .is_ok_and(|mut q| q.get().is_some())
            {
                let _ = world.insert(entity, (crate::Dirty,));
            }
        }
    }

    apply_pool_regen::<Stamina>(world, stamina_amounts);
    apply_pool_regen::<Mana>(world, mana_amounts);
    regen_pool::<Energy>(world, tick_duration);
    regen_pool::<Psi>(world, tick_duration);

    returned_dead
}

fn apply_pool_regen<T: PoolRegen + Send + Sync + 'static>(
    world: &mut World,
    amounts: std::collections::HashMap<crate::Entity, u16>,
) {
    for (entity, amount) in amounts {
        if amount > 0 {
            let mut increased = false;
            if let Ok(mut q) = world.query_one::<&mut T>(entity) {
                if let Some(pool) = q.get() {
                    let old = pool.current();
                    let new = old.saturating_add(amount).min(pool.max());
                    if new > old {
                        pool.set_current(new);
                        increased = true;
                    }
                }
            }
            if increased
                && world
                    .query_one::<&crate::Player>(entity)
                    .is_ok_and(|mut q| q.get().is_some())
            {
                let _ = world.insert(entity, (crate::Dirty,));
            }
        }
    }
}

fn regen_pool<T: PoolRegen + Send + Sync + 'static>(world: &mut World, tick_duration: Duration) {
    let targets: Vec<(crate::Entity, u16)> = {
        let mut q = world.query::<&T>();
        q.iter()
            .map(|(raw, pool)| {
                let entity = raw;
                let rest_mult = effective_rest_mult(world, entity, true);
                let amount = pool.regen_amount(rest_mult, tick_duration);
                (entity, amount)
            })
            .collect()
    };

    for (entity, amount) in targets {
        if amount > 0 {
            let mut increased = false;
            if let Ok(mut q) = world.query_one::<&mut T>(entity) {
                if let Some(pool) = q.get() {
                    let old = pool.current();
                    let new = old.saturating_add(amount).min(pool.max());
                    if new > old {
                        pool.set_current(new);
                        increased = true;
                    }
                }
            }
            if increased
                && world
                    .query_one::<&crate::Player>(entity)
                    .is_ok_and(|mut q| q.get().is_some())
            {
                let _ = world.insert(entity, (crate::Dirty,));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Equipment, Health, Inventory, Name, Position, RecallRoom, RestState};

    fn setup_world() -> (World, crate::Entity) {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((
            Position::new(room),
            Health {
                current: 10,
                max: 100,
            },
            Attributes::default(),
            PlayerState::default(),
            Name::new("Test"),
            Stamina::new(100),
            Mana::new(100),
        ));
        // Set stamina/mana to non-full values
        world
            .insert(
                player,
                (
                    Stamina {
                        current: 30,
                        max: 100,
                    },
                    Mana {
                        current: 20,
                        max: 100,
                    },
                ),
            )
            .unwrap();
        (world, player)
    }

    #[test]
    fn test_regen_pulse_heals_hp() {
        let (mut world, player) = setup_world();
        run_regen_pulse(&mut world, Duration::from_secs(6));
        let hp = world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert!(hp.current > 10, "HP should regen: {}", hp.current);
    }

    #[test]
    fn test_regen_pulse_regen_pools() {
        let (mut world, player) = setup_world();
        run_regen_pulse(&mut world, Duration::from_secs(6));
        let stam = world
            .query_one::<&Stamina>(player)
            .unwrap()
            .get()
            .copied()
            .unwrap();
        let mana = world
            .query_one::<&Mana>(player)
            .unwrap()
            .get()
            .copied()
            .unwrap();
        assert!(stam.current > 30, "Stamina should regen: {}", stam.current);
        assert!(mana.current > 20, "Mana should regen: {}", mana.current);
    }

    #[test]
    fn test_regen_no_overflow() {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((
            Position::new(room),
            Health {
                current: 99,
                max: 100,
            },
            Attributes::default(),
            PlayerState::default(),
            Name::new("Test"),
        ));
        run_regen_pulse(&mut world, Duration::from_secs(6));
        let hp = world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(hp.current, 100, "Should cap at max");
    }

    #[test]
    fn test_regen_bleeding_out() {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((
            Position::new(room),
            Health {
                current: -2,
                max: 100,
            },
            Attributes::default(),
            PlayerState::Resting(RestState::Unconscious),
            Name::new("Bleeder"),
            crate::Player {
                account_id: 1,
                prompt: None,
                screen_width: 80,
                no_resurrect: false,
                no_follow: false,
                no_portal: false,
            },
            RecallRoom(room),
        ));

        run_regen_pulse(&mut world, Duration::from_secs(6));
        let hp = world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(hp.current, -3, "Should lose 1 HP (bleed out)");
    }

    #[test]
    fn test_regen_bleed_to_death() {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((
            Position::new(room),
            Health {
                current: -9,
                max: 100,
            },
            Attributes::default(),
            PlayerState::Resting(RestState::Unconscious),
            Name::new("Bleeder"),
            crate::Player {
                account_id: 1,
                prompt: None,
                screen_width: 80,
                no_resurrect: false,
                no_follow: false,
                no_portal: false,
            },
            RecallRoom(room),
            Inventory(vec![]),
            Equipment::default(),
        ));

        run_regen_pulse(&mut world, Duration::from_secs(6));
        let hp = world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(hp.current, 1, "Should recall and reset health to 1");

        let state = world
            .query_one::<&PlayerState>(player)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert!(matches!(state, PlayerState::Dead));
    }

    #[test]
    fn test_regen_skips_dead_unconscious_pools_and_scales_combat() {
        let mut world = World::new();
        let room = world.spawn(());

        // Dead entity: rest_mult == 0.0 must not heal HP or Mana/Stamina
        let dead = world.spawn((
            Position::new(room),
            Health {
                current: 1,
                max: 100,
            },
            Attributes::default(),
            PlayerState::Dead,
            Mana {
                current: 10,
                max: 100,
            },
            Stamina {
                current: 10,
                max: 100,
            },
        ));

        // Unconscious player: bleeds -1 HP and does not regen pools
        let unconc = world.spawn((
            Position::new(room),
            Health {
                current: -2,
                max: 100,
            },
            Attributes::default(),
            PlayerState::Resting(RestState::Unconscious),
            crate::Player::new(2),
            Mana {
                current: 10,
                max: 100,
            },
            Stamina {
                current: 10,
                max: 100,
            },
        ));

        // Standing entity vs in-combat entity (0.25x DIKU combat rate)
        let idle = world.spawn((
            Position::new(room),
            Health {
                current: 10,
                max: 200,
            },
            Attributes {
                constitution: 18,
                ..Attributes::default()
            },
            PlayerState::default(),
            Mana {
                current: 10,
                max: 200,
            },
        ));
        let target = world.spawn((Position::new(room),));
        let fighting = world.spawn((
            Position::new(room),
            Health {
                current: 10,
                max: 200,
            },
            Attributes {
                constitution: 18,
                ..Attributes::default()
            },
            PlayerState::default(),
            crate::CombatState::Engaged {
                target,
                round_started: std::time::Instant::now(),
                stance: None,
            },
            Mana {
                current: 10,
                max: 200,
            },
        ));

        run_regen_pulse(&mut world, Duration::from_secs(6));

        assert_eq!(
            world
                .query_one::<&Health>(dead)
                .unwrap()
                .get()
                .unwrap()
                .current,
            1
        );
        assert_eq!(
            world
                .query_one::<&Mana>(dead)
                .unwrap()
                .get()
                .unwrap()
                .current,
            10
        );
        assert_eq!(
            world
                .query_one::<&Stamina>(dead)
                .unwrap()
                .get()
                .unwrap()
                .current,
            10
        );

        assert_eq!(
            world
                .query_one::<&Health>(unconc)
                .unwrap()
                .get()
                .unwrap()
                .current,
            -3
        );
        assert_eq!(
            world
                .query_one::<&Mana>(unconc)
                .unwrap()
                .get()
                .unwrap()
                .current,
            10
        );

        let idle_hp = world
            .query_one::<&Health>(idle)
            .unwrap()
            .get()
            .unwrap()
            .current;
        let fight_hp = world
            .query_one::<&Health>(fighting)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert!(
            fight_hp > 10 && fight_hp < idle_hp,
            "fight={fight_hp}, idle={idle_hp}"
        );

        let idle_mana = world
            .query_one::<&Mana>(idle)
            .unwrap()
            .get()
            .unwrap()
            .current;
        let fight_mana = world
            .query_one::<&Mana>(fighting)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert!(
            fight_mana > 10 && fight_mana < idle_mana,
            "fight={fight_mana}, idle={idle_mana}"
        );
    }
}
