use crate::{
    CombatState, Direction, Entity, Friendly, Health, Level, Npc, PatrolRoute, PlayerState,
    Position, RoomExits, WanderBounds, World,
};

#[cfg(test)]
const WANDER_PULSE_THRESHOLD: u8 = 15;

/// Per-NPC AI behavioral state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiState {
    Idle,
    Wander {
        counter: u8,
    },
    Patrol {
        counter: u8,
        index: usize,
        forward: bool,
    },
    Aggro {
        hunt_target: Option<Entity>,
    },
    Combat,
    Flee {
        attempts: u8,
    },
    Return {
        home: Entity,
    },
}

/// Run one AI pulse for all NPCs with AiState.
pub fn run_ai_pulse(world: &mut World) {
    let entities: Vec<Entity> = {
        let mut q = world.query::<(Entity, &Npc)>();
        q.iter().map(|(raw, _)| raw).collect()
    };

    for entity in entities {
        // Possessed NPCs are controlled directly by a staff player; suppress AI.
        if world
            .query_one::<&crate::Switched>(entity)
            .is_ok_and(|mut q| q.get().is_some())
        {
            continue;
        }

        // Gating NPC actions based on active PlayerState (resting, sleeping, stunned, casting)
        let mut should_stand = false;
        let mut skip_pulse = false;
        if let Ok(mut q_state) = world.query_one::<&PlayerState>(entity)
            && let Some(state) = q_state.get()
        {
            match state {
                PlayerState::Dead
                | PlayerState::Stunned { .. }
                | PlayerState::Resting(crate::RestState::Sleeping)
                | PlayerState::Resting(crate::RestState::Unconscious)
                | PlayerState::Resting(crate::RestState::Dead) => {
                    skip_pulse = true;
                }
                PlayerState::Casting { .. } => {
                    skip_pulse = true;
                }
                PlayerState::Resting(crate::RestState::Sitting)
                | PlayerState::Resting(crate::RestState::Resting) => {
                    let in_combat = world
                        .query_one::<&crate::CombatState>(entity)
                        .ok()
                        .and_then(|mut q| q.get().cloned())
                        .is_some_and(|cs| cs.is_in_combat());
                    if in_combat {
                        should_stand = true;
                    } else {
                        skip_pulse = true;
                    }
                }
                PlayerState::Resting(crate::RestState::Standing) => {}
            }
        }

        if skip_pulse {
            continue;
        }

        if should_stand {
            let _ = crate::systems::player_state::try_transition_player_state(
                world,
                entity,
                crate::systems::player_state::PlayerStateTrigger::Stand,
            );
        }

        // Run custom AI script if the NPC template specifies one
        if let Some(npc) = world
            .query_one::<&Npc>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            && let Some(ref script_path) = npc.script
            && let Some(bridge) = crate::scripting::get_scripting_bridge()
            && matches!(
                bridge.execute_mob_ai(script_path, entity, world),
                Ok(Some(_))
            )
        {
            // If the script successfully executed, it takes over this pulse.
            continue;
        }

        let state = match world
            .query_one::<&AiState>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
        {
            Some(s) => s,
            None => continue,
        };

        let combat_state = world
            .query_one::<&CombatState>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or(CombatState::NotInCombat);

        let mut npc = match world
            .query_one::<&Npc>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
        {
            Some(n) => n,
            None => continue,
        };

        let old_state = state.clone();
        let old_attempts = npc.flee_attempts;
        let new_state = tick_ai(state, &combat_state, &mut npc, world, entity);

        if new_state != old_state {
            let _ = world.insert(entity, (new_state,));
        }
        if npc.flee_attempts != old_attempts {
            let _ = world.insert(entity, (npc,));
        }
    }
}

/// Formal transition function for the AI state machine.
/// Handles combat edge cases, aggro checks, movement, and state transitions.
fn tick_ai(
    state: AiState,
    combat_state: &CombatState,
    npc: &mut Npc,
    world: &mut World,
    entity: Entity,
) -> AiState {
    // Combat ended — reset flee counter and transition out of combat AI states
    if !combat_state.is_in_combat() {
        npc.flee_attempts = 0;
    }
    if matches!(state, AiState::Combat) && !combat_state.is_in_combat() {
        let current_room = world
            .query_one::<&Position>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));
        return npc
            .spawn_room
            .or(current_room)
            .map_or(AiState::Idle, |room| AiState::Return { home: room });
    }

    if matches!(state, AiState::Flee { .. }) && !combat_state.is_in_combat() {
        return AiState::Idle;
    }

    // In combat — handle combat-specific logic
    if combat_state.is_in_combat() {
        // Check flee threshold when engaged (capped at 3 attempts per engagement)
        if matches!(combat_state, CombatState::Engaged { .. })
            && npc.flee_attempts < 3
            && let Some(health) = world
                .query_one::<&Health>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
            && health.max > 0
            && (health.current as f32 / health.max as f32) < 0.25
        {
            npc.flee_attempts = npc.flee_attempts.saturating_add(1);
            try_flee(world, entity);
            return AiState::Flee {
                attempts: npc.flee_attempts,
            };
        }
        return state;
    }

    // Return: check if home is reached
    if let AiState::Return { home } = &state {
        let current_room = world
            .query_one::<&Position>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));
        if current_room == Some(*home) {
            return AiState::Idle;
        }
        return tick_return_home(world, entity, *home);
    }

    // Normal behavior states
    match state {
        AiState::Idle => tick_idle(world, entity, npc),
        AiState::Wander { counter } => tick_wander(world, entity, npc, counter),
        AiState::Patrol {
            counter,
            index,
            forward,
        } => tick_patrol(world, entity, npc, counter, index, forward),
        AiState::Aggro { hunt_target } => tick_aggro(world, entity, npc, hunt_target),
        AiState::Combat | AiState::Flee { .. } | AiState::Return { .. } => {
            unreachable!("handled above")
        }
    }
}

/// Idle: check for aggro targets, occasionally transition to Wander.
fn tick_idle(world: &mut World, entity: Entity, npc: &Npc) -> AiState {
    if check_aggro(world, entity, npc) {
        return AiState::Combat;
    }
    match npc.ai_mode.as_str() {
        "wander" => {
            // Small chance to start wandering
            if fastrand::u8(..100) < 10 {
                AiState::Wander { counter: 0 }
            } else {
                AiState::Idle
            }
        }
        "patrol" => AiState::Patrol {
            counter: 0,
            index: 0,
            forward: true,
        },
        "aggro" | "aggressive" => AiState::Aggro { hunt_target: None },
        _ => AiState::Idle,
    }
}

/// Wander: move every `rules.world.ai_wander_pulse_threshold` pulses, check aggro.
fn tick_wander(world: &mut World, entity: Entity, npc: &Npc, counter: u8) -> AiState {
    let threshold = crate::game_rules().world.ai_wander_pulse_threshold;
    let new_counter = counter.wrapping_add(1);
    if new_counter >= threshold {
        let bounds = world
            .query_one::<&WanderBounds>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned());
        do_wander_move(world, entity, bounds.as_ref());
    }
    if check_aggro(world, entity, npc) {
        return AiState::Combat;
    }
    // Occasional timer back to Idle
    if new_counter >= threshold && fastrand::u8(..100) < 15 {
        AiState::Idle
    } else {
        AiState::Wander {
            counter: if new_counter >= threshold {
                0
            } else {
                new_counter
            },
        }
    }
}

/// Emit departure and arrival room messages for NPC movement via MessageOutputBridge.
fn emit_ai_move_messages(
    world: &World,
    entity: Entity,
    from_room: Entity,
    to_room: Entity,
    dir: Option<Direction>,
) {
    let Some(bridge) = crate::get_message_bridge() else {
        return;
    };
    let mob_name = crate::get_name(world, entity)
        .map(|n| n.0)
        .unwrap_or_else(|| "Something".to_string());
    let leave_msg = match dir {
        Some(d) => format!("{} leaves {}.\r\n", mob_name, d.long_name()),
        None => format!("{} leaves.\r\n", mob_name),
    };
    let arrive_msg = format!("{} arrives.\r\n", mob_name);
    bridge.echo_to_room_except(from_room, &leave_msg, &[entity]);
    bridge.echo_to_room_except(to_room, &arrive_msg, &[entity]);
}

/// Emit target and room bystander messages when an aggressive NPC engages a target.
fn emit_aggro_messages(world: &World, attacker: Entity, target: Entity, room: Entity) {
    let Some(bridge) = crate::get_message_bridge() else {
        return;
    };
    let attacker_name = crate::get_name(world, attacker)
        .map(|n| n.0)
        .unwrap_or_else(|| "Something".to_string());
    let target_name = crate::get_name(world, target)
        .map(|n| n.0)
        .unwrap_or_else(|| "someone".to_string());
    if world
        .query_one::<&crate::Player>(target)
        .is_ok_and(|mut q| q.get().is_some())
    {
        bridge.send_to_entity(target, &format!("{attacker_name} attacks you!\r\n"));
    }
    bridge.echo_to_room_except(
        room,
        &format!("{attacker_name} attacks {target_name}!\r\n"),
        &[attacker, target],
    );
}

/// Patrol: follow a defined route every 6 pulses.
/// Loops if start and end waypoints are the same, ping-pongs otherwise.
/// Falls back to random wander if no PatrolRoute component is attached.
fn tick_patrol(
    world: &mut World,
    entity: Entity,
    npc: &Npc,
    counter: u8,
    index: usize,
    forward: bool,
) -> AiState {
    let new_counter = counter.wrapping_add(1);
    if new_counter >= 6 {
        // Read the patrol route if present
        let route = world
            .query_one::<&PatrolRoute>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()))
            .filter(|wps| !wps.is_empty());

        if let Some(route) = route {
            let len = route.len();
            if index < len {
                let dest = route[index];
                let old_room = world
                    .query_one::<&Position>(entity)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room));
                if let Some(from_room) = old_room {
                    if from_room != dest {
                        let dir =
                            world
                                .query_one::<&RoomExits>(from_room)
                                .ok()
                                .and_then(|mut q| {
                                    q.get().and_then(|ex| {
                                        ex.0.iter().find(|e| e.dest == dest).map(|e| e.direction)
                                    })
                                });
                        let _ = world.insert(entity, (Position::new(dest),));
                        emit_ai_move_messages(world, entity, from_room, dest, dir);
                    }
                } else {
                    let _ = world.insert(entity, (Position::new(dest),));
                }
            }
            if len <= 1 {
                if check_aggro(world, entity, npc) {
                    return AiState::Combat;
                }
                return AiState::Patrol {
                    counter: 0,
                    index: 0,
                    forward: true,
                };
            }

            let is_loop = route[0] == route[len - 1];
            let (next_index, next_forward) = if is_loop {
                ((index + 1) % len, true)
            } else if forward {
                if index + 1 >= len {
                    (index.saturating_sub(1), false)
                } else {
                    (index + 1, true)
                }
            } else if index == 0 {
                (1, true)
            } else {
                (index - 1, false)
            };

            if check_aggro(world, entity, npc) {
                return AiState::Combat;
            }
            return AiState::Patrol {
                counter: 0,
                index: next_index,
                forward: next_forward,
            };
        }
        // No route — fall back to random wander (respect bounds if set)
        let bounds = world
            .query_one::<&WanderBounds>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned());
        do_wander_move(world, entity, bounds.as_ref());
    }
    if check_aggro(world, entity, npc) {
        return AiState::Combat;
    }
    AiState::Patrol {
        counter: if new_counter >= 6 { 0 } else { new_counter },
        index,
        forward,
    }
}

/// Aggro: actively hunt for targets.
fn tick_aggro(
    world: &mut World,
    entity: Entity,
    npc: &Npc,
    _hunt_target: Option<Entity>,
) -> AiState {
    if check_aggro(world, entity, npc) {
        return AiState::Combat;
    }
    AiState::Aggro { hunt_target: None }
}

/// Return home: move randomly toward home (no pathfinding yet).
fn tick_return_home(world: &mut World, entity: Entity, home: Entity) -> AiState {
    let bounds = world
        .query_one::<&WanderBounds>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    do_wander_move(world, entity, bounds.as_ref());
    AiState::Return { home }
}

/// Move to a random visible room exit, optionally filtered by wander bounds.
fn do_wander_move(world: &mut World, entity: Entity, bounds: Option<&WanderBounds>) {
    let room = match world
        .query_one::<&Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    let exits = match world
        .query_one::<&RoomExits>(room)
        .ok()
        .and_then(|mut q| q.get().map(|e| e.0.clone()))
    {
        Some(e) => e,
        None => return,
    };

    let visible: Vec<_> = exits
        .iter()
        .filter(|e| {
            if e.is_hidden() || e.is_closed() || e.is_locked() {
                return false;
            }
            if let Some(b) = bounds {
                b.0.contains(&e.dest)
            } else {
                true
            }
        })
        .collect();
    if !visible.is_empty() {
        let idx = fastrand::usize(..visible.len());
        let dest = visible[idx].dest;
        let dir = visible[idx].direction;
        let _ = world.insert(entity, (Position::new(dest),));
        emit_ai_move_messages(world, entity, room, dest, Some(dir));
    }
}

/// Check for aggro targets in the same room.
/// Returns true and transitions CombatState if a target is found.
fn check_aggro(world: &mut World, entity: Entity, npc: &Npc) -> bool {
    let room = match world
        .query_one::<&Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return false,
    };

    // Never initiate aggro inside a safe room.
    if world
        .query_one::<&crate::RoomFlags>(room)
        .ok()
        .and_then(|mut q| q.get().map(|f| f.is_safe()))
        .unwrap_or(false)
    {
        return false;
    }

    let targets: Vec<Entity> = {
        let mut q = world.query::<(Entity, (&Position, &Health))>();
        q.iter()
            .map(|(raw, (pos, _))| (raw, pos))
            .filter(|(e, pos)| pos.room == room && *e != entity)
            .map(|(e, _)| e)
            .collect()
    };

    let attacker_friendly = world
        .query_one::<&Friendly>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    let attacker_member = world
        .query_one::<&crate::components::FactionMember>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());

    for target in targets {
        let is_conscious = world
            .query_one::<&Health>(target)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.is_conscious()))
            .unwrap_or(false);
        if !is_conscious {
            continue;
        }
        let is_untargetable_state = world
            .query_one::<&PlayerState>(target)
            .ok()
            .and_then(|mut q| {
                q.get().map(|s| {
                    matches!(
                        s,
                        PlayerState::Dead | PlayerState::Resting(crate::RestState::Dead)
                    )
                })
            })
            .unwrap_or(false);
        let is_immortal = world
            .query_one::<&crate::components::Immortal>(target)
            .is_ok_and(|mut q| q.get().is_some());
        let vis = crate::targeting::evaluate_visibility(
            world,
            Some(entity),
            crate::components::AccessLevel::Player,
            false,
            target,
        );
        if is_untargetable_state
            || is_immortal
            || crate::systems::combat::has_reclaim_grace(world, target)
            || !vis.can_see
            || vis.undetectable
        {
            continue;
        }

        let is_player = world
            .query_one::<&crate::Player>(target)
            .is_ok_and(|mut q| q.get().is_some());
        let is_npc = world
            .query_one::<&Npc>(target)
            .is_ok_and(|mut q| q.get().is_some());
        let target_friendly = world
            .query_one::<&Friendly>(target)
            .is_ok_and(|mut q| q.get().is_some());

        let target_fs = world
            .query_one::<&crate::components::FactionStanding>(target)
            .ok()
            .and_then(|mut q| q.get().cloned());
        let target_member = world
            .query_one::<&crate::components::FactionMember>(target)
            .ok()
            .and_then(|mut q| q.get().cloned());

        let engage = |world: &mut World, entity: Entity, target: Entity, room: Entity| {
            let stance = crate::systems::stance::get_active_stance(world, entity);
            crate::systems::combat::transition_combat_state(
                world,
                entity,
                CombatState::Engaged {
                    target,
                    round_started: std::time::Instant::now(),
                    stance,
                },
            );
            emit_aggro_messages(world, entity, target, room);
        };

        // 1. Overt faction hostility (FactionDef.aggro_below) against any of
        //    this mob's aligned factions.
        if let Some(ref fac) = attacker_member
            && ((is_player && !attacker_friendly) || (is_npc && npc.aggro_mobs && !target_friendly))
            && fac.memberships.iter().any(|(fac_id, aggro_below)| {
                let standing = target_fs
                    .as_ref()
                    .map(|fs| fs.standing(fac_id))
                    .unwrap_or(0);
                standing < *aggro_below
            })
        {
            engage(world, entity, target, room);
            return true;
        }

        // 2. Explicit `aggro_factions` (gated by `aggro_players` / `aggro_mobs`).
        //    When non-empty, it narrows targeting instead of falling through to
        //    indiscriminate weak-player / all-mob aggro.
        if !npc.aggro_factions.is_empty() {
            let allowed = (is_player && npc.aggro_players && !attacker_friendly)
                || (is_npc && npc.aggro_mobs && !target_friendly);
            if allowed {
                let matches_faction = npc.aggro_factions.iter().any(|fid| {
                    if is_player {
                        target_fs
                            .as_ref()
                            .and_then(|fs| fs.standings.get(fid))
                            .is_some_and(|&s| s > 0)
                    } else {
                        target_member.as_ref().is_some_and(|m| m.is_member_of(fid))
                    }
                });
                if matches_faction {
                    let threshold_ok = match npc.faction_aggro_threshold {
                        None => true,
                        Some(threshold) => {
                            if let Some(ref fac) = attacker_member
                                && !fac.memberships.is_empty()
                            {
                                fac.memberships.iter().any(|(own_fac, _)| {
                                    let standing = target_fs
                                        .as_ref()
                                        .map(|fs| fs.standing(own_fac))
                                        .unwrap_or(0);
                                    standing < threshold
                                })
                            } else {
                                0 < threshold
                            }
                        }
                    };
                    if threshold_ok {
                        engage(world, entity, target, room);
                        return true;
                    }
                }
            }
            continue;
        }

        // 3. Indiscriminate fallback (only when `aggro_factions` is empty).
        if npc.aggro_mobs && is_npc && !target_friendly {
            engage(world, entity, target, room);
            return true;
        }

        if npc.aggro_players && !attacker_friendly && is_player {
            let target_level = world
                .query_one::<&Level>(target)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(Level(1));

            let npc_level = world
                .query_one::<&Level>(entity)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(Level(1));

            if target_level.0 <= npc_level.0.saturating_add(3) {
                engage(world, entity, target, room);
                return true;
            }
        }
    }

    false
}

/// Attempt to flee from current combat target.
fn try_flee(world: &mut World, entity: Entity) {
    let combat_state = world
        .query_one::<&CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(CombatState::NotInCombat);

    if let CombatState::Engaged { target, .. } = combat_state {
        crate::systems::combat::transition_combat_state(
            world,
            entity,
            CombatState::Fleeing {
                target,
                attempts: 0,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Name;
    use crate::PlayerState;

    fn npc_world() -> (World, Entity, Entity) {
        let mut world = World::new();
        let room_a = world.spawn(());
        let _room_b = world.spawn(());
        let npc = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("test_npc"),
            Level(1),
            Name::new("Test NPC"),
            AiState::Idle,
        ));
        (world, npc, room_a)
    }

    #[test]
    fn test_ai_pulse_no_crash() {
        let (mut world, _npc, _) = npc_world();
        run_ai_pulse(&mut world);
    }

    #[test]
    fn test_ai_idle_does_not_move() {
        let (mut world, npc, room) = npc_world();
        run_ai_pulse(&mut world);
        let pos = world
            .query_one::<&Position>(npc)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room);
    }

    #[test]
    fn test_ai_wander_may_move() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        // Link room_a -> room_b
        world
            .insert(
                room_a,
                (RoomExits(vec![crate::Exit::new(
                    crate::Direction::North,
                    room_b,
                )]),),
            )
            .unwrap();
        let npc = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("test_wanderer").with_ai_mode("wander"),
            Level(1),
            Name::new("Wanderer"),
            AiState::Wander {
                counter: WANDER_PULSE_THRESHOLD - 1,
            },
        ));
        // Run multiple pulses to increase chance of movement
        for _ in 0..10 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(npc)
            .unwrap()
            .get()
            .unwrap()
            .room;
        // May have moved to room_b or stayed — just verify no crash
        assert!(pos == room_a || pos == room_b);
    }

    #[test]
    fn test_ai_aggro_transitions_to_combat() {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((
            Position::new(room),
            Health::new(100),
            Level(1),
            crate::Player::new(1),
            Name::new("Player"),
        ));
        let mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new_with_aggro("aggro_mob", 5, true, true, vec![]),
            Level(1),
            Name::new("Aggro Mob"),
            AiState::Aggro { hunt_target: None },
        ));

        run_ai_pulse(&mut world);

        // Mob should now be in Combat AI state
        let ai_state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(ai_state, AiState::Combat));

        // CombatState should be Engaged against player
        let combat_state = world
            .query_one::<&CombatState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(combat_state, CombatState::Engaged { target, .. } if target == player));
    }

    #[test]
    fn test_ai_aggro_ignores_ghost_player() {
        let mut world = World::new();
        let room = world.spawn(());
        let _player = world.spawn((
            Position::new(room),
            Health::new(100),
            Level(1),
            crate::Player::new(1),
            Name::new("Player"),
            PlayerState::Dead,
        ));
        let mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new_with_aggro("aggro_mob", 5, true, true, vec![]),
            Level(1),
            Name::new("Aggro Mob"),
            AiState::Aggro { hunt_target: None },
        ));

        run_ai_pulse(&mut world);

        let ai_state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(ai_state, AiState::Aggro { .. }));

        let combat_state = world
            .query_one::<&CombatState>(mob)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or(CombatState::NotInCombat);
        assert!(matches!(combat_state, CombatState::NotInCombat));
    }

    #[test]
    fn test_ai_combat_ends_returns_home() {
        let mut world = World::new();
        let room = world.spawn(());
        let mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new("test_mob"),
            Level(1),
            Name::new("Mob"),
            AiState::Combat,
        ));
        // CombatState is NotInCombat — combat already ended

        run_ai_pulse(&mut world);

        let ai_state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(ai_state, AiState::Return { .. }));
    }

    #[test]
    fn test_ai_flee_ends_idle() {
        let mut world = World::new();
        let room = world.spawn(());
        let mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new("test_mob"),
            Level(1),
            Name::new("Mob"),
            AiState::Flee { attempts: 1 },
        ));

        run_ai_pulse(&mut world);

        let ai_state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(ai_state, AiState::Idle));
    }

    #[test]
    fn test_ai_patrol_loop() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        let room_c = world.spawn(());
        let mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("patrol_mob").with_ai_mode("patrol"),
            Level(1),
            Name::new("Patrol"),
            PatrolRoute(vec![room_a, room_b, room_c, room_a]),
            AiState::Patrol {
                counter: 5,
                index: 0,
                forward: true,
            },
        ));

        // Moves every 6 pulses (counter wraps at 6). Run 6 pulses per move.
        // Pulse 1: counter wraps, moves to room_a (index 0), index → 1
        // Pulses 2-6: counter builds, no move
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, AiState::Patrol { index: 1, .. }));

        // Next 6 pulses: move to room_b (index 1), index → 2
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_b);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, AiState::Patrol { index: 2, .. }));

        // Next 6 pulses: move to room_c (index 2), index → 3
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_c);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, AiState::Patrol { index: 3, .. }));

        // Next 6 pulses: move to room_a (index 3, wraps to 0 — loop)
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, AiState::Patrol { index: 0, .. }));
    }

    #[test]
    fn test_ai_patrol_ping_pong() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        let room_c = world.spawn(());
        let mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("patrol_mob").with_ai_mode("patrol"),
            Level(1),
            Name::new("Patrol"),
            PatrolRoute(vec![room_a, room_b, room_c]),
            AiState::Patrol {
                counter: 5,
                index: 0,
                forward: true,
            },
        ));

        // 6 pulses: move to room_a (index 0), index → 1, forward=true
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);

        // 6 pulses: move to room_b (index 1), index → 2, forward=true
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_b);

        // 6 pulses: move to room_c (index 2), reverses: index → 1, forward=false
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_c);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(
            state,
            AiState::Patrol {
                index: 1,
                forward: false,
                ..
            }
        ));

        // 6 pulses: move to room_b (index 1, forward=false), index → 0
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_b);

        // 6 pulses: move to room_a (index 0, forward=false), reverses: index → 1, forward=true
        for _ in 0..6 {
            run_ai_pulse(&mut world);
        }
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(
            state,
            AiState::Patrol {
                index: 1,
                forward: true,
                ..
            }
        ));
    }

    #[test]
    fn test_ai_patrol_no_route_fallback() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        world
            .insert(
                room_a,
                (RoomExits(vec![crate::Exit::new(
                    crate::Direction::North,
                    room_b,
                )]),),
            )
            .unwrap();
        let mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("patrol_mob").with_ai_mode("patrol"),
            Level(1),
            Name::new("Patrol"),
            // No PatrolRoute component attached
            AiState::Patrol {
                counter: 5,
                index: 0,
                forward: true,
            },
        ));

        // Should fall back to random wander (no crash, may move)
        for _ in 0..5 {
            run_ai_pulse(&mut world);
        }
        // Just verify no crash and AiState is still Patrol
        let state = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, AiState::Patrol { .. }));
    }

    #[test]
    fn test_ai_wander_bounds() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        let room_c = world.spawn(());
        // Link room_a → room_b and room_a → room_c
        world
            .insert(
                room_a,
                (RoomExits(vec![
                    crate::Exit::new(crate::Direction::North, room_b),
                    crate::Exit::new(crate::Direction::South, room_c),
                ]),),
            )
            .unwrap();
        // Bounds only allow room_b
        let mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("wander_mob").with_ai_mode("wander"),
            Level(1),
            Name::new("Wanderer"),
            WanderBounds(vec![room_b]),
            AiState::Wander {
                counter: WANDER_PULSE_THRESHOLD - 1,
            },
        ));

        for _ in 0..20 {
            run_ai_pulse(&mut world);
            let pos = world
                .query_one::<&Position>(mob)
                .unwrap()
                .get()
                .unwrap()
                .room;
            // Must always be in room_a or room_b (never room_c)
            assert!(
                pos == room_a || pos == room_b,
                "Mob left bounds: was in room that is not room_a or room_b"
            );
        }
    }

    #[test]
    fn test_ai_gated_by_player_state() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        world
            .insert(
                room_a,
                (RoomExits(vec![crate::Exit::new(
                    crate::Direction::North,
                    room_b,
                )]),),
            )
            .unwrap();

        // 1. Sleeping/Stunned mob should not wander
        let mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("wander_mob").with_ai_mode("wander"),
            Level(1),
            Name::new("Wanderer"),
            AiState::Wander {
                counter: WANDER_PULSE_THRESHOLD - 1,
            },
            PlayerState::Resting(crate::RestState::Sleeping),
        ));

        run_ai_pulse(&mut world);

        // Verify it did not move (remains in room_a)
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);

        // Change state to Stunned
        world
            .insert(mob, (PlayerState::Stunned { remaining_ms: 1000 },))
            .unwrap();
        run_ai_pulse(&mut world);
        let pos = world
            .query_one::<&Position>(mob)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(pos, room_a);
    }

    #[test]
    fn test_ai_return_uses_spawn_room_and_patrol_single_waypoint_safe() {
        let mut world = World::new();
        let spawn_room = world.spawn(());
        let away_room = world.spawn(());

        let mob = world.spawn((
            Position::new(away_room),
            Health::new(50),
            Npc::new("guard").with_spawn_room(spawn_room),
            Level(1),
            Name::new("Guard"),
            AiState::Combat,
            CombatState::NotInCombat,
            PlayerState::Resting(crate::RestState::Standing),
        ));

        run_ai_pulse(&mut world);
        let ai = world
            .query_one::<&AiState>(mob)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(ai, AiState::Return { home: spawn_room });

        // Single-waypoint patrol must not go OOB to index 1
        let patrol_mob = world.spawn((
            Position::new(spawn_room),
            Health::new(50),
            Npc::new("sentry").with_ai_mode("patrol"),
            Level(1),
            Name::new("Sentry"),
            PatrolRoute(vec![spawn_room]),
            AiState::Patrol {
                counter: 5,
                index: 0,
                forward: false,
            },
            PlayerState::Resting(crate::RestState::Standing),
        ));
        run_ai_pulse(&mut world);
        let patrol_ai = world
            .query_one::<&AiState>(patrol_mob)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(
            patrol_ai,
            AiState::Patrol {
                counter: 0,
                index: 0,
                forward: true,
            }
        );
    }

    #[test]
    fn test_ai_wander_skips_closed_locked_and_aggro_skips_untargetable() {
        let mut world = World::new();
        let room_a = world.spawn(());
        let room_b = world.spawn(());
        let mut closed_exit = crate::Exit::new(crate::Direction::North, room_b);
        closed_exit.flags |= crate::EXIT_IS_DOOR | crate::EXIT_IS_CLOSED;
        world
            .insert(room_a, (RoomExits(vec![closed_exit]),))
            .unwrap();

        let wanderer = world.spawn((
            Position::new(room_a),
            Health::new(50),
            Npc::new("wanderer").with_ai_mode("wander"),
            Level(1),
            Name::new("Wanderer"),
            AiState::Wander {
                counter: WANDER_PULSE_THRESHOLD - 1,
            },
            PlayerState::Resting(crate::RestState::Standing),
        ));
        run_ai_pulse(&mut world);
        assert_eq!(
            world
                .query_one::<&Position>(wanderer)
                .unwrap()
                .get()
                .unwrap()
                .room,
            room_a
        );

        let npc = Npc::new_with_aggro("orc", 0, true, false, vec![]);
        let aggro_mob = world.spawn((
            Position::new(room_a),
            Health::new(50),
            npc.clone(),
            Level(10),
            Name::new("Orc"),
            AiState::Aggro { hunt_target: None },
            PlayerState::Resting(crate::RestState::Standing),
        ));
        // Unconscious, Immortal, and Wizin players must be ignored
        let _unconscious_p = world.spawn((
            crate::Player::new(1),
            Position::new(room_a),
            Health {
                current: -2,
                max: 50,
            },
            Level(1),
            Name::new("Downed"),
            PlayerState::Resting(crate::RestState::Unconscious),
        ));
        let _immortal_p = world.spawn((
            crate::Player::new(2),
            Position::new(room_a),
            Health::new(50),
            Level(1),
            Name::new("Imm"),
            crate::components::Immortal,
            PlayerState::Resting(crate::RestState::Standing),
        ));
        let _wizin_p = world.spawn((
            crate::Player::new(3),
            Position::new(room_a),
            Health::new(50),
            Level(1),
            Name::new("Wiz"),
            crate::components::Wizin(1),
            PlayerState::Resting(crate::RestState::Standing),
        ));

        assert!(!check_aggro(&mut world, aggro_mob, &npc));
    }

    #[test]
    fn test_ai_flee_attempts_capped() {
        let mut world = World::new();
        let room = world.spawn(());
        let player = world.spawn((Position::new(room), Health::new(100)));
        let mob = world.spawn((
            Position::new(room),
            Health {
                current: 10,
                max: 100,
            },
            Npc::new("coward"),
            Level(1),
            Name::new("Coward"),
            AiState::Combat,
            CombatState::Engaged {
                target: player,
                round_started: std::time::Instant::now(),
                stance: None,
            },
            PlayerState::Resting(crate::RestState::Standing),
        ));

        for _ in 0..3 {
            run_ai_pulse(&mut world);
            // Simulate flee failure resetting combat state to Engaged
            let _ = world.insert(
                mob,
                (CombatState::Engaged {
                    target: player,
                    round_started: std::time::Instant::now(),
                    stance: None,
                },),
            );
        }

        // 4th pulse: flee_attempts == 3, so mob must stay Engaged rather than trying to flee again
        run_ai_pulse(&mut world);
        assert!(matches!(
            world.query_one::<&CombatState>(mob).unwrap().get().unwrap(),
            CombatState::Engaged { .. }
        ));
    }

    #[test]
    fn test_aggro_factions_narrowing_and_threshold() {
        use crate::components::{FactionMember, FactionStanding};

        let mut world = World::new();
        let room = world.spawn(());

        let guard_npc = Npc::new_with_aggro("guard", 0, true, true, vec![])
            .with_aggro_factions(vec!["syndicate".into()])
            .with_faction_aggro_threshold(Some(0));
        let guard = world.spawn((
            Position::new(room),
            Health::new(100),
            guard_npc.clone(),
            Level(10),
            Name::new("Guard"),
            FactionMember::new("town_guard", -500),
            PlayerState::Resting(crate::RestState::Standing),
        ));

        // Neutral mob (not in syndicate) must NOT be aggroed when aggro_factions narrows targeting.
        let _neutral_mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new("deer"),
            Level(1),
            Name::new("Deer"),
            PlayerState::Resting(crate::RestState::Standing),
        ));
        assert!(!check_aggro(&mut world, guard, &guard_npc));

        // Syndicate player with positive town_guard standing (>= threshold 0) is spared.
        let mut spared_fs = FactionStanding::new();
        spared_fs.set_standing("syndicate", 200);
        spared_fs.set_standing("town_guard", 50);
        let spared = world.spawn((
            crate::Player::new(1),
            Position::new(room),
            Health::new(50),
            Level(1),
            Name::new("DoubleAgent"),
            spared_fs,
            PlayerState::Resting(crate::RestState::Standing),
        ));
        assert!(!check_aggro(&mut world, guard, &guard_npc));
        let _ = world.despawn(spared);

        // Syndicate mob with negative standing against guard's faction IS aggroed.
        let mut enemy_fs = FactionStanding::new();
        enemy_fs.set_standing("syndicate", 100);
        enemy_fs.set_standing("town_guard", -100);
        let _enemy_mob = world.spawn((
            Position::new(room),
            Health::new(50),
            Npc::new("cutthroat"),
            Level(5),
            Name::new("Cutthroat"),
            FactionMember::new("syndicate", -500),
            enemy_fs,
            PlayerState::Resting(crate::RestState::Standing),
        ));
        assert!(check_aggro(&mut world, guard, &guard_npc));
    }

    #[test]
    fn test_friendly_suppresses_player_faction_aggro() {
        use crate::components::{FactionMember, FactionStanding};

        let mut world = World::new();
        let room = world.spawn(());
        let npc = Npc::new_with_aggro("friendly_guard", 0, true, false, vec![])
            .with_aggro_factions(vec!["syndicate".into()]);
        let guard = world.spawn((
            Position::new(room),
            Health::new(100),
            npc.clone(),
            Level(10),
            Name::new("Friendly Guard"),
            Friendly,
            FactionMember::new("town_guard", -500),
            PlayerState::Resting(crate::RestState::Standing),
        ));
        let mut fs = FactionStanding::new();
        fs.set_standing("syndicate", 500);
        fs.set_standing("town_guard", -1000);
        let _player = world.spawn((
            crate::Player::new(2),
            Position::new(room),
            Health::new(50),
            Level(1),
            Name::new("Rogue"),
            fs,
            PlayerState::Resting(crate::RestState::Standing),
        ));
        assert!(!check_aggro(&mut world, guard, &npc));
    }

    #[test]
    fn test_aggro_factions_without_threshold_always_aggros_members() {
        use crate::components::{FactionMember, FactionStanding};

        let mut world = World::new();
        let room = world.spawn(());
        let npc = Npc::new_with_aggro("zealot", 0, true, false, vec![])
            .with_aggro_factions(vec!["syndicate".into()]);
        let zealot = world.spawn((
            Position::new(room),
            Health::new(100),
            npc.clone(),
            Level(5),
            Name::new("Zealot"),
            FactionMember::new("town_guard", -500),
            PlayerState::Resting(crate::RestState::Standing),
        ));
        let mut fs = FactionStanding::new();
        fs.set_standing("syndicate", 10);
        fs.set_standing("town_guard", 500);
        let _player = world.spawn((
            crate::Player::new(3),
            Position::new(room),
            Health::new(50),
            Level(50),
            Name::new("HighLvl"),
            fs,
            PlayerState::Resting(crate::RestState::Standing),
        ));
        assert!(check_aggro(&mut world, zealot, &npc));
    }
}
