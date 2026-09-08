use crate::{CombatState, Entity, LastActivity, World};

/// Seconds elapsed since the player last issued a command or exited combat.
///
/// Reports `0` while the player is engaged in combat (including fleeing), so
/// fighters are never shown as idle. Missing components default to `0`.
pub fn player_idle_secs(world: &World, entity: Entity) -> u64 {
    let in_combat = world
        .query_one::<&CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .is_some_and(|state| state.is_in_combat());
    if in_combat {
        return 0;
    }
    world
        .query_one::<&LastActivity>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .map(|last| last.0.elapsed().as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn spawn_player(activity_secs_ago: Option<u64>, in_combat: bool) -> (World, Entity) {
        let mut world = World::new();
        let player = world.spawn(());
        if let Some(secs) = activity_secs_ago {
            let last = LastActivity(Instant::now() - Duration::from_secs(secs));
            let _ = world.insert(player, (last,));
        }
        if in_combat {
            let target = world.spawn(());
            let combat = CombatState::Engaged {
                target,
                round_started: Instant::now(),
                stance: None,
            };
            let _ = world.insert(player, (combat,));
        }
        (world, player)
    }

    fn spawn_player_simple() -> (World, Entity) {
        spawn_player(None, false)
    }

    #[test]
    fn missing_components_report_zero() {
        let (world, player) = spawn_player_simple();
        assert_eq!(player_idle_secs(&world, player), 0);
    }

    #[test]
    fn idle_counts_from_last_activity() {
        let (world, player) = spawn_player(Some(5), false);
        assert!(player_idle_secs(&world, player) >= 5);
    }

    #[test]
    fn idle_is_zero_while_engaged() {
        let (world, player) = spawn_player(Some(5), true);
        assert_eq!(player_idle_secs(&world, player), 0);
    }

    #[test]
    fn idle_is_zero_while_fleeing() {
        let (mut world, player) = spawn_player(Some(5), false);
        let target = world.spawn(());
        let fleeing = CombatState::Fleeing {
            target,
            attempts: 1,
        };
        let _ = world.insert(player, (fleeing,));
        assert_eq!(player_idle_secs(&world, player), 0);
    }

    #[test]
    fn fresh_activity_reports_zero() {
        let (world, player) = spawn_player(Some(0), false);
        assert_eq!(player_idle_secs(&world, player), 0);
    }
}
