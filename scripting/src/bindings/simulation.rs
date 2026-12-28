use crate::context::{
    CURRENT_TEST_VARS, current_script_context, get_test_var, set_test_var,
    update_current_script_context,
};
use oxide_core::{Entity, HitContext};
use rhai::{Engine, NativeCallContext};

fn get_entity_var(name: &str) -> Option<Entity> {
    CURRENT_TEST_VARS
        .with(|v| {
            v.borrow()
                .get(name)
                .and_then(|d| d.clone().try_cast::<Entity>())
        })
        .or_else(|| {
            current_script_context().and_then(|ctx| match name {
                "actor" => ctx.actor.or(Some(ctx.entity)),
                "target" => ctx.target,
                "self" => Some(ctx.entity),
                "room" => ctx.room,
                _ => None,
            })
        })
}

fn get_hit_ctx_var() -> Option<HitContext> {
    get_test_var("hit_ctx").and_then(|d| d.try_cast::<HitContext>())
}

fn set_context_actor_target(actor: Entity, target: Option<Entity>) {
    update_current_script_context(|exec| {
        exec.actor = Some(actor);
        exec.target = target;
    });
}

pub fn register(engine: &mut Engine) {
    // -------------------------------------------------------------------------
    // simulate_skill_use
    // -------------------------------------------------------------------------
    engine.register_fn("simulate_skill_use", |ctx: NativeCallContext| {
        let actor = get_entity_var("actor").unwrap_or(Entity::DANGLING);
        let target = get_entity_var("target");
        set_context_actor_target(actor, target);
        let _ = ctx
            .call_fn::<()>("on_use", ())
            .or_else(|_| ctx.call_fn::<()>("on_cast", ()))
            .or_else(|_| ctx.call_fn::<()>("main", ()));
    });

    engine.register_fn(
        "simulate_skill_use",
        |ctx: NativeCallContext, target: Entity| {
            let actor = get_entity_var("actor").unwrap_or(Entity::DANGLING);
            set_context_actor_target(actor, Some(target));
            set_test_var("target", rhai::Dynamic::from(target));
            let _ = ctx
                .call_fn::<()>("on_use", ())
                .or_else(|_| ctx.call_fn::<()>("on_cast", ()))
                .or_else(|_| ctx.call_fn::<()>("main", ()));
        },
    );

    engine.register_fn(
        "simulate_skill_use",
        |ctx: NativeCallContext, _unit_target: ()| {
            let actor = get_entity_var("actor").unwrap_or(Entity::DANGLING);
            set_context_actor_target(actor, None);
            set_test_var("target", rhai::Dynamic::UNIT);
            let _ = ctx
                .call_fn::<()>("on_use", ())
                .or_else(|_| ctx.call_fn::<()>("on_cast", ()))
                .or_else(|_| ctx.call_fn::<()>("main", ()));
        },
    );

    // -------------------------------------------------------------------------
    // simulate_combat_hit
    // -------------------------------------------------------------------------
    engine.register_fn(
        "simulate_combat_hit",
        |ctx: NativeCallContext| -> HitContext {
            let attacker = get_entity_var("actor").unwrap_or(Entity::DANGLING);
            let target = get_entity_var("target").unwrap_or(Entity::DANGLING);
            let hit_ctx = HitContext {
                attacker,
                target,
                is_offhand: false,
                is_aborted: false,
                abort_reason: None,
                hit_modifier: 0,
                override_hit: None,
            };
            set_test_var("hit_ctx", rhai::Dynamic::from(hit_ctx.clone()));
            set_context_actor_target(attacker, Some(target));

            match ctx.call_fn::<HitContext>("on_combat_hit", ()) {
                Ok(returned) => returned,
                Err(_) => get_hit_ctx_var().unwrap_or(hit_ctx),
            }
        },
    );

    engine.register_fn(
        "simulate_combat_hit",
        |ctx: NativeCallContext, attacker: Entity, target: Entity| -> HitContext {
            let hit_ctx = HitContext {
                attacker,
                target,
                is_offhand: false,
                is_aborted: false,
                abort_reason: None,
                hit_modifier: 0,
                override_hit: None,
            };
            set_test_var("hit_ctx", rhai::Dynamic::from(hit_ctx.clone()));
            set_context_actor_target(attacker, Some(target));

            match ctx.call_fn::<HitContext>("on_combat_hit", ()) {
                Ok(returned) => returned,
                Err(_) => get_hit_ctx_var().unwrap_or(hit_ctx),
            }
        },
    );

    // -------------------------------------------------------------------------
    // simulate_combat_damage
    // -------------------------------------------------------------------------
    engine.register_fn(
        "simulate_combat_damage",
        |ctx: NativeCallContext, damage: i64, dtype_str: String| -> i64 {
            let actor = get_entity_var("actor").unwrap_or(Entity::DANGLING);
            let target = get_entity_var("target");
            set_context_actor_target(actor, target);

            ctx.call_fn::<i64>("on_combat_damage", (damage, dtype_str))
                .unwrap_or(damage)
        },
    );

    engine.register_fn(
        "simulate_combat_damage",
        |ctx: NativeCallContext,
         attacker: Entity,
         target: Entity,
         damage: i64,
         dtype_str: String|
         -> i64 {
            set_context_actor_target(attacker, Some(target));
            set_test_var("actor", rhai::Dynamic::from(attacker));
            set_test_var("target", rhai::Dynamic::from(target));

            ctx.call_fn::<i64>("on_combat_damage", (damage, dtype_str))
                .unwrap_or(damage)
        },
    );

    // -------------------------------------------------------------------------
    // simulate_say
    // -------------------------------------------------------------------------
    engine.register_fn("simulate_say", |ctx: NativeCallContext, message: String| {
        set_test_var("message", rhai::Dynamic::from(message));
        let room = get_entity_var("room").unwrap_or_else(|| {
            current_script_context()
                .and_then(|ctx| ctx.room)
                .unwrap_or(Entity::DANGLING)
        });
        set_test_var("self", rhai::Dynamic::from(room));
        let _ = ctx.call_fn::<()>("on_say", ());
    });

    engine.register_fn(
        "simulate_say",
        |ctx: NativeCallContext, speaker: Entity, message: String| {
            set_test_var("speaker", rhai::Dynamic::from(speaker));
            set_test_var("actor", rhai::Dynamic::from(speaker));
            set_test_var("message", rhai::Dynamic::from(message));
            let room = get_entity_var("room").unwrap_or_else(|| {
                current_script_context()
                    .and_then(|ctx| ctx.room)
                    .unwrap_or(Entity::DANGLING)
            });
            set_test_var("self", rhai::Dynamic::from(room));
            let _ = ctx.call_fn::<()>("on_say", ());
        },
    );

    // -------------------------------------------------------------------------
    // simulate_command
    // -------------------------------------------------------------------------
    engine.register_fn("simulate_command", |ctx: NativeCallContext| {
        let _ = ctx
            .call_fn::<()>("on_command", ())
            .or_else(|_| ctx.call_fn::<()>("main", ()));
    });

    engine.register_fn(
        "simulate_command",
        |ctx: NativeCallContext, args: String| {
            set_test_var("args", rhai::Dynamic::from(args));
            let _ = ctx
                .call_fn::<()>("on_command", ())
                .or_else(|_| ctx.call_fn::<()>("main", ()));
        },
    );

    engine.register_fn(
        "simulate_command",
        |ctx: NativeCallContext, actor: Entity, args: String| {
            set_test_var("actor", rhai::Dynamic::from(actor));
            set_test_var("args", rhai::Dynamic::from(args));
            let _ = ctx
                .call_fn::<()>("on_command", ())
                .or_else(|_| ctx.call_fn::<()>("main", ()));
        },
    );

    // -------------------------------------------------------------------------
    // simulate_trigger
    // -------------------------------------------------------------------------
    engine.register_fn("simulate_trigger", |ctx: NativeCallContext| {
        let _ = ctx
            .call_fn::<()>("on_trigger", ())
            .or_else(|_| ctx.call_fn::<bool>("on_trigger", ()).map(|_| ()));
    });

    engine.register_fn(
        "simulate_trigger",
        |ctx: NativeCallContext, actor: Entity, target: Entity| {
            set_context_actor_target(actor, Some(target));
            set_test_var("actor", rhai::Dynamic::from(actor));
            set_test_var("target", rhai::Dynamic::from(target));
            let _ = ctx
                .call_fn::<()>("on_trigger", ())
                .or_else(|_| ctx.call_fn::<bool>("on_trigger", ()).map(|_| ()));
        },
    );

    // -------------------------------------------------------------------------
    // simulate_ai_pulse
    // -------------------------------------------------------------------------
    engine.register_fn(
        "simulate_ai_pulse",
        |ctx: NativeCallContext| -> rhai::Dynamic {
            ctx.call_fn::<rhai::Dynamic>("on_ai_pulse", ())
                .unwrap_or(rhai::Dynamic::UNIT)
        },
    );

    engine.register_fn(
        "simulate_ai_pulse",
        |ctx: NativeCallContext, mob: Entity| -> rhai::Dynamic {
            set_test_var("self", rhai::Dynamic::from(mob));
            update_current_script_context(|exec| {
                exec.entity = mob;
            });
            ctx.call_fn::<rhai::Dynamic>("on_ai_pulse", ())
                .unwrap_or(rhai::Dynamic::UNIT)
        },
    );

    // -------------------------------------------------------------------------
    // simulate_room_pulse
    // -------------------------------------------------------------------------
    engine.register_fn("simulate_room_pulse", |ctx: NativeCallContext| {
        let room = get_entity_var("room").unwrap_or_else(|| {
            current_script_context()
                .and_then(|c| c.room)
                .unwrap_or(Entity::DANGLING)
        });
        set_test_var("self", rhai::Dynamic::from(room));
        set_test_var("room", rhai::Dynamic::from(room));
        update_current_script_context(|exec| {
            exec.entity = room;
            exec.room = Some(room);
        });
        let _ = ctx.call_fn::<()>("on_room_pulse", ());
    });

    engine.register_fn(
        "simulate_room_pulse",
        |ctx: NativeCallContext, room: Entity| {
            set_test_var("self", rhai::Dynamic::from(room));
            set_test_var("room", rhai::Dynamic::from(room));
            update_current_script_context(|exec| {
                exec.entity = room;
                exec.room = Some(room);
            });
            let _ = ctx.call_fn::<()>("on_room_pulse", ());
        },
    );
}
