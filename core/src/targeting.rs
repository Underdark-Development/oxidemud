//! Composable Diku/Merc-faithful visibility, stealth, and targetability policy.
//!
//! Evaluation priority:
//! 1. `observer == target` is always visible.
//! 2. `Wizin` is evaluated next via [`can_see_wizin`]. Observers who fail it see
//!    the target as [`PerceivedVisibility::undetectable`] (`Silent` for all
//!    broadcasts, immune to room/area AoE, invisible to mobs/skills/commands).
//! 3. Only after `Wizin` passes do mortal stealth/perception flags apply
//!    (`invisible`, `hidden`, `sneaking`, `ghost`, `blind`, `detect_invis`,
//!    `detect_hidden`, `detect_ghost`, and `HolyLight`).

use crate::components::room::Teleportable;
use crate::components::{
    AccessLevel, ActiveEffect, ActiveScriptEffects, CombatState, EffectTemplate, Immortal, Player,
    PlayerState, RestState, RoomFlags, TemporaryEffect, Wizin,
};
use crate::util::{
    can_see_wizin, effective_access_level, get_pos_room, is_void_isolated, resolve_original_entity,
};
use crate::{Entity, World};

/// Intrinsic stealth/visibility flags on an entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StealthState {
    pub wizin_level: u8,
    pub invisible: bool,
    pub hidden: bool,
    pub sneaking: bool,
    pub ghost: bool,
}

/// How a room broadcast should render for a specific observer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadcastVisibility {
    /// Show the actor's real name.
    Named,
    /// Replace the actor's name with `"Someone"`.
    AsSomeone,
    /// Emit nothing at all to this observer.
    Silent,
}

/// What a specific observer perceives about a target entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerceivedVisibility {
    /// Whether the observer can see the target in `look`, `who`, and target lookups.
    pub can_see: bool,
    /// True only when blocked by `Wizin` for this observer — completely undetectable
    /// to players, mobs, skills, and AoE spells, and silent for all broadcasts.
    pub undetectable: bool,
    /// Broadcast visibility for room transitions (`move`, `enter` portal).
    pub movement_broadcast: BroadcastVisibility,
    /// Broadcast visibility for non-movement room actions (`say`, `recall`, posture, etc.).
    pub action_broadcast: BroadcastVisibility,
}

/// Action category evaluated by [`check_targetable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetAction {
    Observe,
    Communicate,
    Interact,
    Follow,
    Teleport,
    BeneficialSkill,
    Resurrect,
    Hostile,
    StaffAction,
}

/// Reason a targeting check was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetDenyReason {
    NotVisible,
    VoidIsolated,
    ImmortalProtected,
    NoFollow,
    NoPortal,
    NoResurrect,
    RoomSafe,
    InvalidState(&'static str),
}

fn matches_flag(value: &str, flag: &str) -> bool {
    value.eq_ignore_ascii_case(flag)
}

/// Returns true if `entity` carries an active, temporary, or script effect matching `flag`.
pub fn entity_has_effect_flag(world: &World, entity: Entity, flag: &str) -> bool {
    if let Ok(mut q) = world.query_one::<&Vec<ActiveEffect>>(entity)
        && let Some(effects) = q.get()
    {
        for eff in effects {
            if matches_flag(&eff.source, flag)
                || eff.stat.as_deref().is_some_and(|s| matches_flag(s, flag))
                || eff
                    .aura_id
                    .as_deref()
                    .is_some_and(|a| matches_flag(a, flag))
            {
                return true;
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&Vec<TemporaryEffect>>(entity)
        && let Some(effects) = q.get()
    {
        for eff in effects {
            if matches_flag(&eff.source, flag) {
                return true;
            }
            match &eff.effect {
                EffectTemplate::Buff { stat, .. } | EffectTemplate::Debuff { stat, .. }
                    if matches_flag(stat, flag) =>
                {
                    return true;
                }
                _ => {}
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&ActiveScriptEffects>(entity)
        && let Some(active) = q.get()
    {
        for eff in &active.effects {
            if matches_flag(&eff.id, flag) || matches_flag(&eff.display_name, flag) {
                return true;
            }
        }
    }

    false
}

/// Inspect an entity's stealth and visibility state.
pub fn stealth_state(world: &World, entity: Entity) -> StealthState {
    let orig = resolve_original_entity(world, entity);
    let wizin_level = world
        .query_one::<&Wizin>(orig)
        .ok()
        .and_then(|mut q| q.get().map(|w| w.0))
        .unwrap_or(0);
    let ghost = world
        .query_one::<&PlayerState>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|s| matches!(s, PlayerState::Dead | PlayerState::Resting(RestState::Dead)))
        })
        .unwrap_or(false);

    StealthState {
        wizin_level,
        invisible: entity_has_effect_flag(world, entity, "invisible"),
        hidden: entity_has_effect_flag(world, entity, "hidden"),
        sneaking: entity_has_effect_flag(world, entity, "sneaking"),
        ghost,
    }
}

fn is_fighting_pair(world: &World, a: Entity, b: Entity) -> bool {
    let a_fights_b = world
        .query_one::<&CombatState>(a)
        .ok()
        .and_then(|mut q| match q.get() {
            Some(CombatState::Engaged { target, .. }) => Some(*target == b),
            _ => None,
        })
        .unwrap_or(false);
    if a_fights_b {
        return true;
    }
    world
        .query_one::<&CombatState>(b)
        .ok()
        .and_then(|mut q| match q.get() {
            Some(CombatState::Engaged { target, .. }) => Some(*target == a),
            _ => None,
        })
        .unwrap_or(false)
}

/// Evaluate how `observer` perceives `target` under Diku/Merc visibility rules.
pub fn evaluate_visibility(
    world: &World,
    observer: Option<Entity>,
    observer_access: AccessLevel,
    observer_has_holylight: bool,
    target: Entity,
) -> PerceivedVisibility {
    if let Some(obs) = observer {
        let obs_orig = resolve_original_entity(world, obs);
        let tgt_orig = resolve_original_entity(world, target);
        if obs == target || obs_orig == tgt_orig {
            return PerceivedVisibility {
                can_see: true,
                undetectable: false,
                movement_broadcast: BroadcastVisibility::Named,
                action_broadcast: BroadcastVisibility::Named,
            };
        }
    }

    // Wizin is always evaluated FIRST and beats HolyLight for under-ranked observers.
    if !can_see_wizin(world, observer_access, observer_has_holylight, target) {
        return PerceivedVisibility {
            can_see: false,
            undetectable: true,
            movement_broadcast: BroadcastVisibility::Silent,
            action_broadcast: BroadcastVisibility::Silent,
        };
    }

    let state = stealth_state(world, target);

    let (observer_blind, observer_is_ghost, detect_invis, detect_hidden, detect_ghost) =
        match observer {
            Some(obs) => {
                let blind = !observer_has_holylight && entity_has_effect_flag(world, obs, "blind");
                let is_ghost = world
                    .query_one::<&PlayerState>(obs)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|s| {
                            matches!(s, PlayerState::Dead | PlayerState::Resting(RestState::Dead))
                        })
                    })
                    .unwrap_or(false);
                (
                    blind,
                    is_ghost,
                    entity_has_effect_flag(world, obs, "detect_invis"),
                    entity_has_effect_flag(world, obs, "detect_hidden"),
                    entity_has_effect_flag(world, obs, "detect_ghost"),
                )
            }
            None => (false, false, false, false, false),
        };

    // Classic Merc/ROM fighting exception: active combat reveals mortal invis/hide to the opponent.
    let fighting = observer.is_some_and(|obs| is_fighting_pair(world, obs, target));

    let sees_invis = observer_has_holylight || detect_invis || fighting;
    let sees_hidden = observer_has_holylight || detect_hidden || fighting;
    let sees_sneak = observer_has_holylight || detect_hidden;
    let sees_ghost = observer_access >= AccessLevel::Immortal
        || observer_has_holylight
        || observer_is_ghost
        || detect_ghost;

    let can_see = !observer_blind
        && (!state.invisible || sees_invis)
        && (!state.hidden || sees_hidden)
        && (!state.ghost || sees_ghost);

    let movement_broadcast = if state.sneaking && !sees_sneak {
        BroadcastVisibility::Silent
    } else if !can_see {
        BroadcastVisibility::AsSomeone
    } else {
        BroadcastVisibility::Named
    };

    let action_broadcast = if !can_see {
        BroadcastVisibility::AsSomeone
    } else {
        BroadcastVisibility::Named
    };

    PerceivedVisibility {
        can_see,
        undetectable: false,
        movement_broadcast,
        action_broadcast,
    }
}

/// Unified targetability check for commands, AI, skills, and staff actions.
pub fn check_targetable(
    world: &World,
    actor: Option<Entity>,
    actor_access: AccessLevel,
    actor_has_holylight: bool,
    target: Entity,
    action: TargetAction,
) -> Result<(), TargetDenyReason> {
    let vis = evaluate_visibility(world, actor, actor_access, actor_has_holylight, target);
    if vis.undetectable {
        return Err(TargetDenyReason::NotVisible);
    }

    match action {
        TargetAction::Communicate => {
            // Blindness does not block non-visual communication (tell/reply).
            let state = stealth_state(world, target);
            let detect_invis =
                actor.is_some_and(|a| entity_has_effect_flag(world, a, "detect_invis"));
            let detect_hidden =
                actor.is_some_and(|a| entity_has_effect_flag(world, a, "detect_hidden"));
            let detect_ghost = actor.is_some_and(|a| {
                entity_has_effect_flag(world, a, "detect_ghost")
                    || world
                        .query_one::<&PlayerState>(a)
                        .ok()
                        .and_then(|mut q| {
                            q.get().map(|s| {
                                matches!(
                                    s,
                                    PlayerState::Dead | PlayerState::Resting(RestState::Dead)
                                )
                            })
                        })
                        .unwrap_or(false)
            });
            let can_reach = (!state.invisible || actor_has_holylight || detect_invis)
                && (!state.hidden || actor_has_holylight || detect_hidden)
                && (!state.ghost
                    || actor_access >= AccessLevel::Immortal
                    || actor_has_holylight
                    || detect_ghost);
            if !can_reach {
                return Err(TargetDenyReason::NotVisible);
            }
        }
        TargetAction::Resurrect => {
            // Living healers may resurrect ghosts without `detect_ghost`, while
            // still respecting blindness, invisibility, and hidden stealth.
            let state = stealth_state(world, target);
            let (blind, detect_invis, detect_hidden) = match actor {
                Some(obs) => (
                    !actor_has_holylight && entity_has_effect_flag(world, obs, "blind"),
                    entity_has_effect_flag(world, obs, "detect_invis"),
                    entity_has_effect_flag(world, obs, "detect_hidden"),
                ),
                None => (false, false, false),
            };
            let fighting = actor.is_some_and(|obs| is_fighting_pair(world, obs, target));
            let can_see = !blind
                && (!state.invisible || actor_has_holylight || detect_invis || fighting)
                && (!state.hidden || actor_has_holylight || detect_hidden || fighting);
            if !can_see {
                return Err(TargetDenyReason::NotVisible);
            }
        }
        TargetAction::StaffAction => {
            let target_access = effective_access_level(world, target);
            if target_access >= actor_access {
                return Err(TargetDenyReason::ImmortalProtected);
            }
            return Ok(());
        }
        _ => {
            if !vis.can_see {
                return Err(TargetDenyReason::NotVisible);
            }
        }
    }

    let is_imm_plus = actor_access >= AccessLevel::Immortal;
    if !is_imm_plus && is_void_isolated(world, target) {
        return Err(TargetDenyReason::VoidIsolated);
    }

    match action {
        TargetAction::Follow => {
            if !is_imm_plus
                && world
                    .query_one::<&Player>(target)
                    .is_ok_and(|mut q| q.get().is_some_and(|p| p.no_follow))
            {
                return Err(TargetDenyReason::NoFollow);
            }
        }
        TargetAction::Teleport => {
            if !is_imm_plus {
                let no_portal = world
                    .query_one::<&Player>(target)
                    .is_ok_and(|mut q| q.get().is_some_and(|p| p.no_portal));
                let not_teleportable = world
                    .query_one::<&Teleportable>(target)
                    .is_ok_and(|mut q| q.get().is_some_and(|t| !t.0));
                if no_portal || not_teleportable {
                    return Err(TargetDenyReason::NoPortal);
                }
            }
        }
        TargetAction::Resurrect => {
            let is_self = actor.is_some_and(|a| {
                a == target
                    || resolve_original_entity(world, a) == resolve_original_entity(world, target)
            });
            if !is_self
                && !is_imm_plus
                && world
                    .query_one::<&Player>(target)
                    .is_ok_and(|mut q| q.get().is_some_and(|p| p.no_resurrect))
            {
                return Err(TargetDenyReason::NoResurrect);
            }
        }
        TargetAction::Hostile => {
            if world
                .query_one::<&Immortal>(target)
                .is_ok_and(|mut q| q.get().is_some())
            {
                return Err(TargetDenyReason::ImmortalProtected);
            }
            if !is_imm_plus
                && let Some(room) = get_pos_room(world, target)
                && world
                    .query_one::<&RoomFlags>(room)
                    .is_ok_and(|mut q| q.get().is_some_and(|f| f.is_safe()))
            {
                return Err(TargetDenyReason::RoomSafe);
            }
        }
        TargetAction::Observe
        | TargetAction::Communicate
        | TargetAction::Interact
        | TargetAction::BeneficialSkill
        | TargetAction::StaffAction => {}
    }

    Ok(())
}

fn strip_effect_flag(world: &mut World, entity: Entity, flag: &str) -> bool {
    let mut removed = false;
    if let Ok(mut q) = world.query_one::<&mut Vec<ActiveEffect>>(entity)
        && let Some(effects) = q.get()
    {
        let before = effects.len();
        effects.retain(|eff| {
            !(matches_flag(&eff.source, flag)
                || eff.stat.as_deref().is_some_and(|s| matches_flag(s, flag))
                || eff
                    .aura_id
                    .as_deref()
                    .is_some_and(|a| matches_flag(a, flag)))
        });
        removed |= effects.len() != before;
    }
    if let Ok(mut q) = world.query_one::<&mut Vec<TemporaryEffect>>(entity)
        && let Some(effects) = q.get()
    {
        let before = effects.len();
        effects.retain(|eff| {
            let matches_stat = match &eff.effect {
                EffectTemplate::Buff { stat, .. } | EffectTemplate::Debuff { stat, .. } => {
                    matches_flag(stat, flag)
                }
                _ => false,
            };
            !(matches_flag(&eff.source, flag) || matches_stat)
        });
        removed |= effects.len() != before;
    }
    if let Ok(mut q) = world.query_one::<&mut ActiveScriptEffects>(entity)
        && let Some(active) = q.get()
    {
        let before = active.effects.len();
        active
            .effects
            .retain(|eff| !(matches_flag(&eff.id, flag) || matches_flag(&eff.display_name, flag)));
        removed |= active.effects.len() != before;
    }
    removed
}

/// Remove `hidden` stealth on movement (matching stock Diku/Merc `move_char`).
pub fn break_stealth_on_move(world: &mut World, entity: Entity) -> bool {
    strip_effect_flag(world, entity, "hidden")
}

/// Remove mortal `hidden` and `invisible` stealth when entering combat.
pub fn break_stealth_on_combat(world: &mut World, entity: Entity) -> bool {
    let hid = strip_effect_flag(world, entity, "hidden");
    let inv = strip_effect_flag(world, entity, "invisible");
    hid || inv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Name, Position, ROOM_SAFE, Room, RoomFlags, Switched};
    use std::time::Instant;

    fn effect(flag: &str) -> Vec<TemporaryEffect> {
        vec![TemporaryEffect {
            effect: EffectTemplate::Buff {
                stat: flag.to_string(),
                amount: 1,
                duration: 60,
            },
            remaining_secs: 60,
            source: flag.to_string(),
        }]
    }

    #[test]
    fn test_wizin_beats_holylight_for_lower_rank_and_admin_rule() {
        let mut world = World::new();
        let imm = world.spawn((Name::new("Imm"), AccessLevel::Immortal, Wizin(3)));
        let admin_wizin = world.spawn((Name::new("AdminW"), AccessLevel::Admin, Wizin(4)));
        let player = world.spawn((Name::new("Player"), AccessLevel::Player));
        let admin_obs = world.spawn((Name::new("AdminO"), AccessLevel::Admin));

        // Player (even with holylight flag) cannot see wizin 3.
        let v = evaluate_visibility(&world, Some(player), AccessLevel::Player, true, imm);
        assert!(v.undetectable);
        assert!(!v.can_see);
        assert_eq!(v.movement_broadcast, BroadcastVisibility::Silent);
        assert_eq!(v.action_broadcast, BroadcastVisibility::Silent);

        // Admin without holylight cannot see wizin 4.
        let v = evaluate_visibility(
            &world,
            Some(admin_obs),
            AccessLevel::Admin,
            false,
            admin_wizin,
        );
        assert!(v.undetectable);

        // Admin with holylight sees wizin 4 normally.
        let v = evaluate_visibility(
            &world,
            Some(admin_obs),
            AccessLevel::Admin,
            true,
            admin_wizin,
        );
        assert!(!v.undetectable);
        assert!(v.can_see);
        assert_eq!(v.movement_broadcast, BroadcastVisibility::Named);
    }

    #[test]
    fn test_composable_invis_hidden_sneak_and_fighting() {
        let mut world = World::new();
        let rogue = world.spawn((Name::new("Rogue"), AccessLevel::Player));
        let obs = world.spawn((Name::new("Obs"), AccessLevel::Player));

        // Invisible alone: AsSomeone for movement and action.
        world.insert(rogue, (effect("invisible"),)).unwrap();
        let v = evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue);
        assert!(!v.can_see);
        assert!(!v.undetectable);
        assert_eq!(v.movement_broadcast, BroadcastVisibility::AsSomeone);
        assert_eq!(v.action_broadcast, BroadcastVisibility::AsSomeone);

        // Sneaking alone: visible, Silent movement, Named action.
        world.insert(rogue, (effect("sneaking"),)).unwrap();
        let v = evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue);
        assert!(v.can_see);
        assert_eq!(v.movement_broadcast, BroadcastVisibility::Silent);
        assert_eq!(v.action_broadcast, BroadcastVisibility::Named);

        // Invisible + Sneaking: unseen and Silent movement.
        let mut both = effect("invisible");
        both.extend(effect("sneaking"));
        world.insert(rogue, (both,)).unwrap();
        let v = evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue);
        assert!(!v.can_see);
        assert_eq!(v.movement_broadcast, BroadcastVisibility::Silent);
        assert_eq!(v.action_broadcast, BroadcastVisibility::AsSomeone);

        // Invisible + Hidden requires BOTH detect_invis and detect_hidden.
        let mut inv_hid = effect("invisible");
        inv_hid.extend(effect("hidden"));
        world.insert(rogue, (inv_hid,)).unwrap();
        world.insert(obs, (effect("detect_invis"),)).unwrap();
        assert!(!evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue).can_see);

        let mut det_both = effect("detect_invis");
        det_both.extend(effect("detect_hidden"));
        world.insert(obs, (det_both,)).unwrap();
        assert!(evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue).can_see);

        // Fighting exception reveals mortal stealth to opponent.
        let _ = world.remove_one::<Vec<TemporaryEffect>>(obs);
        world
            .insert(
                obs,
                (CombatState::Engaged {
                    target: rogue,
                    round_started: Instant::now(),
                    stance: None,
                },),
            )
            .unwrap();
        assert!(evaluate_visibility(&world, Some(obs), AccessLevel::Player, false, rogue).can_see);
    }

    #[test]
    fn test_blind_toggle_staff_action_and_stealth_breakers() {
        let mut world = World::new();
        let safe_room = world.spawn((Room::new("Safe", ""), RoomFlags(ROOM_SAFE)));
        let actor = world.spawn((
            Name::new("Actor"),
            AccessLevel::Player,
            Position::new(safe_room),
            effect("blind"),
        ));
        let mut tgt_player = Player::new(1);
        tgt_player.no_follow = true;
        tgt_player.no_portal = true;
        let target = world.spawn((
            Name::new("Target"),
            tgt_player,
            AccessLevel::Player,
            Position::new(safe_room),
        ));

        // Blind actor cannot visually Observe, but can still Communicate.
        assert_eq!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Player,
                false,
                target,
                TargetAction::Observe
            ),
            Err(TargetDenyReason::NotVisible)
        );
        assert!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Player,
                false,
                target,
                TargetAction::Communicate
            )
            .is_ok()
        );

        // Clear blind; toggles and ROOM_SAFE block mortals, bypassed by Immortal+.
        let _ = world.remove_one::<Vec<TemporaryEffect>>(actor);
        assert_eq!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Player,
                false,
                target,
                TargetAction::Follow
            ),
            Err(TargetDenyReason::NoFollow)
        );
        assert_eq!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Player,
                false,
                target,
                TargetAction::Teleport
            ),
            Err(TargetDenyReason::NoPortal)
        );
        assert_eq!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Player,
                false,
                target,
                TargetAction::Hostile
            ),
            Err(TargetDenyReason::RoomSafe)
        );
        assert!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Immortal,
                false,
                target,
                TargetAction::Hostile
            )
            .is_ok()
        );

        // StaffAction resolves through Switched original entity to prevent privilege escalation.
        let admin = world.spawn((Name::new("Admin"), AccessLevel::Admin));
        let mob = world.spawn((
            Name::new("Guard"),
            Switched {
                original_entity: admin,
            },
        ));
        assert_eq!(
            check_targetable(
                &world,
                Some(actor),
                AccessLevel::Immortal,
                false,
                mob,
                TargetAction::StaffAction
            ),
            Err(TargetDenyReason::ImmortalProtected)
        );

        // break_stealth_on_move strips hidden; break_stealth_on_combat strips hidden & invisible.
        let mut stealthed = effect("hidden");
        stealthed.extend(effect("invisible"));
        world.insert(target, (stealthed,)).unwrap();
        assert!(break_stealth_on_move(&mut world, target));
        assert!(!entity_has_effect_flag(&world, target, "hidden"));
        assert!(entity_has_effect_flag(&world, target, "invisible"));
        assert!(break_stealth_on_combat(&mut world, target));
        assert!(!entity_has_effect_flag(&world, target, "invisible"));
    }

    #[test]
    fn test_resurrect_targetability_enforces_no_resurrect_wizin_and_void() {
        let mut world = World::new();
        let safe_room = world.spawn((Room::new("Temple", ""), RoomFlags(ROOM_SAFE)));
        let void_room = world.spawn((Room::new("Void", ""), crate::VoidRoom));

        let healer = world.spawn((
            Name::new("Healer"),
            AccessLevel::Player,
            Position::new(safe_room),
        ));
        let mut ghost_player = Player::new(1);
        ghost_player.no_resurrect = true;
        let ghost = world.spawn((
            Name::new("Ghost"),
            ghost_player,
            AccessLevel::Player,
            PlayerState::Dead,
            Position::new(safe_room),
        ));

        // Mortal blocked by no_resurrect
        assert_eq!(
            check_targetable(
                &world,
                Some(healer),
                AccessLevel::Player,
                false,
                ghost,
                TargetAction::Resurrect
            ),
            Err(TargetDenyReason::NoResurrect)
        );
        // Self-resurrect bypasses no_resurrect
        assert!(
            check_targetable(
                &world,
                Some(ghost),
                AccessLevel::Player,
                false,
                ghost,
                TargetAction::Resurrect
            )
            .is_ok()
        );
        // Immortal+ bypasses no_resurrect
        assert!(
            check_targetable(
                &world,
                Some(healer),
                AccessLevel::Immortal,
                false,
                ghost,
                TargetAction::Resurrect
            )
            .is_ok()
        );
        // Living healer without detect_ghost can resurrect a consenting ghost
        let mut ok_ghost_player = Player::new(2);
        ok_ghost_player.no_resurrect = false;
        let ok_ghost = world.spawn((
            Name::new("Consenting"),
            ok_ghost_player,
            AccessLevel::Player,
            PlayerState::Dead,
            Position::new(safe_room),
        ));
        assert!(
            check_targetable(
                &world,
                Some(healer),
                AccessLevel::Player,
                false,
                ok_ghost,
                TargetAction::Resurrect
            )
            .is_ok()
        );
        // Void isolation blocks mortals
        world.insert(ok_ghost, (Position::new(void_room),)).unwrap();
        assert_eq!(
            check_targetable(
                &world,
                Some(healer),
                AccessLevel::Player,
                false,
                ok_ghost,
                TargetAction::Resurrect
            ),
            Err(TargetDenyReason::VoidIsolated)
        );
        // Wizin beats HolyLight for under-ranked actors
        world
            .insert(ok_ghost, (Position::new(safe_room), Wizin(3)))
            .unwrap();
        assert_eq!(
            check_targetable(
                &world,
                Some(healer),
                AccessLevel::Player,
                true,
                ok_ghost,
                TargetAction::Resurrect
            ),
            Err(TargetDenyReason::NotVisible)
        );
    }
}
