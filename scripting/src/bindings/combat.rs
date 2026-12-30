use crate::context::with_current_world;
use oxide_core::{CombatState, DamageType, Entity, HitContext, PlayerState};
use rhai::{Dynamic, Engine};

pub fn register(engine: &mut Engine) {
    // HitContext bindings
    engine.register_get_set(
        "attacker",
        |ctx: &mut HitContext| ctx.attacker,
        |ctx: &mut HitContext, val: oxide_core::Entity| ctx.attacker = val,
    );
    engine.register_get_set(
        "target",
        |ctx: &mut HitContext| ctx.target,
        |ctx: &mut HitContext, val: oxide_core::Entity| ctx.target = val,
    );
    engine.register_get("is_offhand", |ctx: &mut HitContext| ctx.is_offhand);
    engine.register_get_set(
        "is_aborted",
        |ctx: &mut HitContext| ctx.is_aborted,
        |ctx: &mut HitContext, val: bool| ctx.is_aborted = val,
    );
    engine.register_get_set(
        "hit_modifier",
        |ctx: &mut HitContext| ctx.hit_modifier as i64,
        |ctx: &mut HitContext, val: i64| ctx.hit_modifier = val as i32,
    );
    engine.register_fn("abort", |ctx: &mut HitContext, reason: String| {
        ctx.is_aborted = true;
        ctx.abort_reason = Some(reason);
    });
    engine.register_fn("override_hit", |ctx: &mut HitContext, outcome: bool| {
        ctx.override_hit = Some(outcome);
    });

    // DamageType bindings
    engine.register_fn("to_string", |dt: DamageType| format!("{:?}", dt));

    // Generic combat / skill / ghost ECS script primitives
    engine.register_fn(
        "try_improve_skill",
        |entity: Entity, skill_id: String, succeeded: bool| -> bool {
            with_current_world(|w| {
                let templates = oxide_core::templates::get_global_templates();
                let Some(templates) = templates else {
                    return false;
                };
                let Some(skill_def) = templates.get_skill(&skill_id) else {
                    return false;
                };
                if oxide_core::try_improve_skill_on_use(w, entity, skill_def, succeeded).is_some() {
                    let _ = w.insert(entity, (oxide_core::Dirty,));
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
        },
    );

    engine.register_fn(
        "redirect_combat_target",
        |attacker: Entity, new_target: Entity| -> bool {
            with_current_world(|w| {
                let stance = w
                    .query_one::<&CombatState>(attacker)
                    .ok()
                    .and_then(|mut q| {
                        q.get().and_then(|cs| match cs {
                            CombatState::Engaged { stance, .. } => stance.clone(),
                            _ => None,
                        })
                    });
                let is_engaged = w
                    .query_one::<&CombatState>(attacker)
                    .ok()
                    .and_then(|mut q| q.get().map(|cs| matches!(cs, CombatState::Engaged { .. })))
                    .unwrap_or(false);
                if !is_engaged {
                    return false;
                }
                oxide_core::transition_combat_state(
                    w,
                    attacker,
                    CombatState::Engaged {
                        target: new_target,
                        round_started: std::time::Instant::now(),
                        stance,
                    },
                );
                true
            })
            .unwrap_or(false)
        },
    );

    engine.register_fn("interrupt_cast", |target: Entity| -> bool {
        with_current_world(|w| {
            let was_casting = w
                .query_one::<&PlayerState>(target)
                .ok()
                .and_then(|mut q| q.get().map(|ps| matches!(ps, PlayerState::Casting { .. })))
                .unwrap_or(false);
            let transitioned = was_casting
                && oxide_core::try_transition_player_state(
                    w,
                    target,
                    oxide_core::PlayerStateTrigger::Interrupt,
                )
                .is_ok();
            let had_pending = w.remove_one::<oxide_core::PendingCast>(target).is_ok();
            transitioned || had_pending
        })
        .unwrap_or(false)
    });

    engine.register_fn("is_player_ghost", |entity: Entity| -> bool {
        with_current_world(|w| {
            w.query_one::<&PlayerState>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|ps| matches!(ps, PlayerState::Dead)))
                .unwrap_or(false)
        })
        .unwrap_or(false)
    });

    engine.register_fn("is_in_combat", |entity: Entity| -> bool {
        with_current_world(|w| {
            w.query_one::<&CombatState>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
                .unwrap_or(false)
        })
        .unwrap_or(false)
    });

    engine.register_fn("get_combat_target", |entity: Entity| -> Dynamic {
        with_current_world(|w| {
            w.query_one::<&CombatState>(entity)
                .ok()
                .and_then(|mut q| q.get().and_then(|cs| cs.target()))
                .map(Dynamic::from)
                .unwrap_or(Dynamic::UNIT)
        })
        .unwrap_or(Dynamic::UNIT)
    });

    engine.register_fn(
        "revive_ghost",
        |ghost: Entity, room: Entity, xp_refund_pct: f64, hp_pct: f64| -> bool {
            let actor_opt = crate::context::current_script_context().and_then(|c| c.actor);
            with_current_world(|w| {
                let actor_access = actor_opt
                    .map(|a| oxide_core::effective_access_level(w, a))
                    .unwrap_or(oxide_core::AccessLevel::Player);
                let actor_holylight = actor_opt.is_some_and(|a| {
                    let orig = oxide_core::resolve_original_entity(w, a);
                    w.query_one::<&oxide_core::HolyLight>(orig)
                        .is_ok_and(|mut q| q.get().is_some())
                });
                if oxide_core::check_targetable(
                    w,
                    actor_opt,
                    actor_access,
                    actor_holylight,
                    ghost,
                    oxide_core::TargetAction::Resurrect,
                )
                .is_err()
                {
                    return false;
                }
                let corpse_opt = {
                    let ghost_db_id = w
                        .query_one::<&oxide_core::DbId>(ghost)
                        .ok()
                        .and_then(|mut q| q.get().map(|d| d.0));
                    let mut q = w.query::<(Entity, &oxide_core::Corpse)>();
                    q.iter()
                        .find(|(_, c)| {
                            c.owner == Some(ghost)
                                || (ghost_db_id.is_some() && c.owner_db_id == ghost_db_id)
                        })
                        .map(|(e, _)| e)
                };
                oxide_core::revive_player_ghost(
                    w,
                    ghost,
                    oxide_core::ReviveOptions {
                        corpse: corpse_opt,
                        dest_room: Some(room),
                        xp_refund_percent: xp_refund_pct,
                        hp_percent: hp_pct.clamp(0.01, 1.0) as f32,
                        apply_sickness: false,
                        extra_durability_pct: 0.0,
                    },
                )
                .is_ok()
            })
            .unwrap_or(false)
        },
    );
}
