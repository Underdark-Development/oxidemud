pub mod combat;
pub mod effects;
pub mod entity_commands;
pub mod equipment;
pub mod messaging;
pub mod quests;
pub mod simulation;
pub mod world;

use oxide_core::{DamageType, Entity, HitContext};
use rhai::Engine;

/// Register only production-safe runtime bindings.
pub fn register_runtime(engine: &mut Engine) {
    // Security limits
    engine.disable_symbol("eval");
    engine.set_max_operations(50_000);
    engine.set_max_call_levels(32);
    engine.set_max_string_size(10_000);
    engine.set_max_array_size(1_024);
    engine.set_max_map_size(512);
    engine.set_max_expr_depths(128, 64);

    // Redirect print/debug in production to tracing instead of raw stdout spam.
    engine.on_print(|s| {
        tracing::debug!(target: "oxide_scripting", "{s}");
    });
    engine.on_debug(|s, source, pos| {
        let src = source.unwrap_or("script");
        tracing::debug!(target: "oxide_scripting", "[DEBUG {src}:{pos}] {s}");
    });

    // Register custom types
    engine.register_type_with_name::<Entity>("Entity");
    engine.register_type_with_name::<HitContext>("HitContext");
    engine.register_type_with_name::<DamageType>("DamageType");

    // Entity bindings
    engine.register_fn("id", |entity: Entity| entity.id() as i64);
    engine.register_fn("==", |a: Entity, b: Entity| a == b);
    engine.register_fn("!=", |a: Entity, b: Entity| a != b);
    engine.register_fn("to_string", |entity: Entity| {
        format!("Entity({})", entity.id())
    });

    combat::register(engine);
    world::register(engine);
    messaging::register(engine);
    quests::register(engine);
    effects::register(engine);
    equipment::register(engine);
    entity_commands::register(engine);

    // Variable resolver for implicit script context variables
    #[allow(deprecated)]
    engine.on_var(|name, _index, _context| {
        if let Some(val) = crate::context::CURRENT_TEST_VARS.with(|v| v.borrow().get(name).cloned())
        {
            return Ok(Some(val));
        }
        if let Some(ctx) = crate::context::current_script_context() {
            match name {
                "self" => Ok(Some(rhai::Dynamic::from(ctx.entity))),
                "actor" => Ok(Some(rhai::Dynamic::from(ctx.actor.unwrap_or(ctx.entity)))),
                "target" => Ok(ctx.target.map(rhai::Dynamic::from)),
                "room" => Ok(ctx.room.map(rhai::Dynamic::from)),
                _ => Ok(None),
            }
        } else {
            Ok(None)
        }
    });
}

/// Register test/simulation-only bindings (never exposed on the live server engine).
pub fn register_test_helpers(engine: &mut Engine) {
    world::register_test_helpers(engine);
    messaging::register_test_helpers(engine);
    simulation::register(engine);

    // Context modifier helpers for unit tests
    engine.register_fn("set_self", |entity: rhai::Dynamic| {
        crate::context::set_test_var("self", entity);
    });
    engine.register_fn("set_target", |target: rhai::Dynamic| {
        crate::context::set_test_var("target", target);
    });
    engine.register_fn("set_item", |item: rhai::Dynamic| {
        crate::context::set_test_var("item", item);
    });
    engine.register_fn("set_hit_ctx", |ctx: rhai::Dynamic| {
        crate::context::set_test_var("hit_ctx", ctx);
    });
    engine.register_fn("set_message", |msg: rhai::Dynamic| {
        crate::context::set_test_var("message", msg);
    });
}

/// Register both runtime and test/simulation bindings (for script test runners).
pub fn register_all(engine: &mut Engine) {
    register_runtime(engine);
    register_test_helpers(engine);
}
