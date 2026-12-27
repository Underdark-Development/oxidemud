use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::scripting::ScriptingBridge;
use crate::{Entity, Player, Position, Room, ScriptParams, VoidRoom, World};

pub const DEFAULT_ROOM_PULSE_INTERVAL_SECS: u64 = 10;
pub const MIN_ROOM_PULSE_INTERVAL_SECS: u64 = 2;
pub const MAX_ROOM_PULSE_INTERVAL_SECS: u64 = 3600;

/// Tracks the last execution timestamp for each scripted room entity.
#[derive(Debug, Default)]
pub struct RoomPulseTracker {
    last_pulses: HashMap<Entity, Instant>,
}

impl RoomPulseTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_due(&self, room: Entity, interval: Duration, now: Instant) -> bool {
        match self.last_pulses.get(&room) {
            None => true,
            Some(&prev) => now.saturating_duration_since(prev) >= interval,
        }
    }

    pub fn record_pulse(&mut self, room: Entity, now: Instant) {
        self.last_pulses.insert(room, now);
    }

    /// Prune despawned or unscripted rooms so memory stays bounded across hot-reloads.
    pub fn retain(&mut self, active: &HashSet<Entity>) {
        self.last_pulses.retain(|room, _| active.contains(room));
    }

    pub fn len(&self) -> usize {
        self.last_pulses.len()
    }

    pub fn is_empty(&self) -> bool {
        self.last_pulses.is_empty()
    }
}

/// Resolve a room's effective pulse interval from `params.pulse_interval_secs`,
/// defaulting to [`DEFAULT_ROOM_PULSE_INTERVAL_SECS`] and clamping to
/// `MIN_ROOM_PULSE_INTERVAL_SECS..=MAX_ROOM_PULSE_INTERVAL_SECS`.
pub fn effective_room_pulse_interval(params: Option<&ScriptParams>) -> Duration {
    let w = &crate::game_rules().world;
    let secs = params
        .and_then(|p| p.0.get("pulse_interval_secs"))
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(w.default_room_pulse_secs)
        .clamp(w.min_room_pulse_secs, w.max_room_pulse_secs);
    Duration::from_secs(secs)
}

/// Whether a room opts into pulsing even when no player is present.
pub fn room_pulses_when_empty(params: Option<&ScriptParams>) -> bool {
    params
        .and_then(|p| p.0.get("pulse_when_empty"))
        .is_some_and(|raw| raw.trim().eq_ignore_ascii_case("true"))
}

/// Run periodic `on_room_pulse` hooks for scripted rooms using the global scripting bridge.
pub fn run_room_pulse(world: &mut World, tracker: &mut RoomPulseTracker, now: Instant) -> usize {
    let Some(bridge) = crate::scripting::get_scripting_bridge() else {
        return 0;
    };
    run_room_pulse_with_bridge(world, tracker, now, bridge.as_ref())
}

/// Run periodic `on_room_pulse` hooks for scripted rooms using an explicit [`ScriptingBridge`].
pub fn run_room_pulse_with_bridge(
    world: &mut World,
    tracker: &mut RoomPulseTracker,
    now: Instant,
    bridge: &dyn ScriptingBridge,
) -> usize {
    let occupied_rooms: HashSet<Entity> = world
        .query::<(&Player, &Position)>()
        .iter()
        .map(|(_, (_, pos))| pos.room)
        .collect();

    let scripted_rooms: Vec<(Entity, String, Duration, bool)> = world
        .query::<(&Room, Option<&ScriptParams>, Option<&VoidRoom>)>()
        .iter()
        .filter_map(|(entity, (room, params, void))| {
            if void.is_some() {
                return None;
            }
            let script = room.script.as_deref()?.trim();
            if script.is_empty() {
                return None;
            }
            Some((
                entity,
                script.to_string(),
                effective_room_pulse_interval(params),
                room_pulses_when_empty(params),
            ))
        })
        .collect();

    let active_scripted: HashSet<Entity> = scripted_rooms.iter().map(|(e, ..)| *e).collect();
    tracker.retain(&active_scripted);

    let mut pulsed = 0usize;
    for (room_entity, script_path, interval, pulse_when_empty) in scripted_rooms {
        if !pulse_when_empty && !occupied_rooms.contains(&room_entity) {
            continue;
        }
        if !tracker.is_due(room_entity, interval, now) {
            continue;
        }
        tracker.record_pulse(room_entity, now);
        let _ = bridge.execute_room_pulse(&script_path, room_entity, world);
        pulsed += 1;
    }
    pulsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DamageType, HitContext};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct RecordingBridge {
        calls: Arc<Mutex<Vec<(String, Entity)>>>,
    }

    impl ScriptingBridge for RecordingBridge {
        fn execute_trigger(
            &self,
            _script: &str,
            _entity: Entity,
            _actor: Option<Entity>,
            _target: Option<Entity>,
            _world: &mut World,
        ) -> Result<bool, String> {
            Ok(true)
        }

        fn execute_combat_hit_hook(
            &self,
            attacker: Entity,
            target: Entity,
            is_offhand: bool,
            _world: &mut World,
        ) -> Result<HitContext, String> {
            Ok(HitContext {
                attacker,
                target,
                is_offhand,
                is_aborted: false,
                abort_reason: None,
                hit_modifier: 0,
                override_hit: None,
            })
        }

        fn execute_combat_damage_hook(
            &self,
            _attacker: Entity,
            _target: Entity,
            damage: i32,
            damage_type: DamageType,
            _world: &mut World,
        ) -> Result<(i32, DamageType), String> {
            Ok((damage, damage_type))
        }

        fn execute_mob_ai(
            &self,
            _script: &str,
            _entity: Entity,
            _world: &mut World,
        ) -> Result<Option<String>, String> {
            Ok(None)
        }

        fn execute_say_hook(
            &self,
            _script_entity: Entity,
            _speaker: Entity,
            _message: &str,
            _world: &mut World,
        ) -> Result<(), String> {
            Ok(())
        }

        fn execute_use_skill(
            &self,
            _script: &str,
            _actor: Entity,
            _target: Option<Entity>,
            _world: &mut World,
        ) -> Result<(), String> {
            Ok(())
        }

        fn execute_room_pulse(
            &self,
            script: &str,
            room: Entity,
            _world: &mut World,
        ) -> Result<(), String> {
            self.calls.lock().unwrap().push((script.to_string(), room));
            Ok(())
        }
    }

    fn params(pairs: &[(&str, &str)]) -> ScriptParams {
        let mut map = HashMap::new();
        for (k, v) in pairs {
            map.insert((*k).to_string(), (*v).to_string());
        }
        ScriptParams(map)
    }

    #[test]
    fn test_effective_room_pulse_interval_defaults_and_clamps() {
        assert_eq!(
            effective_room_pulse_interval(None),
            Duration::from_secs(DEFAULT_ROOM_PULSE_INTERVAL_SECS)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "2")]))),
            Duration::from_secs(2)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "60")]))),
            Duration::from_secs(60)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "0")]))),
            Duration::from_secs(MIN_ROOM_PULSE_INTERVAL_SECS)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "1")]))),
            Duration::from_secs(MIN_ROOM_PULSE_INTERVAL_SECS)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "99999")]))),
            Duration::from_secs(MAX_ROOM_PULSE_INTERVAL_SECS)
        );
        assert_eq!(
            effective_room_pulse_interval(Some(&params(&[("pulse_interval_secs", "invalid")]))),
            Duration::from_secs(DEFAULT_ROOM_PULSE_INTERVAL_SECS)
        );
    }

    #[test]
    fn test_room_pulses_when_empty_parsing() {
        assert!(!room_pulses_when_empty(None));
        assert!(!room_pulses_when_empty(Some(&params(&[(
            "pulse_when_empty",
            "false"
        )]))));
        assert!(room_pulses_when_empty(Some(&params(&[(
            "pulse_when_empty",
            "true"
        )]))));
        assert!(room_pulses_when_empty(Some(&params(&[(
            "pulse_when_empty",
            "TRUE"
        )]))));
    }

    #[test]
    fn test_run_room_pulse_respects_occupancy_interval_void_and_retain() {
        let mut world = World::new();
        let mut tracker = RoomPulseTracker::new();
        let bridge = RecordingBridge::default();

        let occupied_room = world
            .spawn((Room::new("Market", "Busy").with_script(Some("rooms/market.rhai".into())),));
        let empty_room = world
            .spawn((Room::new("Alley", "Quiet").with_script(Some("rooms/alley.rhai".into())),));
        let empty_opt_in_room = world.spawn((
            Room::new("Bell Tower", "Ticks alone").with_script(Some("rooms/bell.rhai".into())),
            params(&[("pulse_when_empty", "true"), ("pulse_interval_secs", "4")]),
        ));
        let _unscripted_room = world.spawn((Room::new("Plain", "No script"),));
        let _void_room = world.spawn((
            Room::new("Void", "Nowhere").with_script(Some("rooms/void.rhai".into())),
            VoidRoom,
        ));

        world.spawn((Player::new(1), Position::new(occupied_room)));

        let t0 = Instant::now();
        let pulsed_t0 = run_room_pulse_with_bridge(&mut world, &mut tracker, t0, &bridge);
        assert_eq!(pulsed_t0, 2);

        let calls = bridge.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 2);
        assert!(calls.contains(&("rooms/market.rhai".into(), occupied_room)));
        assert!(calls.contains(&("rooms/bell.rhai".into(), empty_opt_in_room)));
        assert!(!calls.iter().any(|(_, e)| *e == empty_room));

        // 2s later: neither room is due (default 10s, bell 4s).
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(
            run_room_pulse_with_bridge(&mut world, &mut tracker, t1, &bridge),
            0
        );

        // 4s later: only the 4s bell tower room is due.
        let t2 = t0 + Duration::from_secs(4);
        assert_eq!(
            run_room_pulse_with_bridge(&mut world, &mut tracker, t2, &bridge),
            1
        );

        // 10s later: both occupied market and bell tower are due again.
        let t3 = t0 + Duration::from_secs(10);
        assert_eq!(
            run_room_pulse_with_bridge(&mut world, &mut tracker, t3, &bridge),
            2
        );

        // Removing the script prunes the room from the tracker.
        if let Ok(mut q) = world.query_one::<&mut Room>(occupied_room) {
            if let Some(r) = q.get() {
                r.script = None;
            }
        }
        assert_eq!(tracker.len(), 2);
        run_room_pulse_with_bridge(
            &mut world,
            &mut tracker,
            t3 + Duration::from_secs(1),
            &bridge,
        );
        assert_eq!(tracker.len(), 1);
    }
}
