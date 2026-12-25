use crate::context::{
    clear_captured_messages, current_script_context, get_captured_messages,
    get_last_captured_message, record_captured_message, try_consume_message_quota,
};
use oxide_core::Entity;
use rhai::Engine;

pub fn register(engine: &mut Engine) {
    // Messaging
    engine.register_fn("send_to", |entity: Entity, msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(Some(entity), &msg);
        if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
            bridge.send_to_entity(entity, &msg);
        }
    });
    engine.register_fn("send", |entity: Entity, msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(Some(entity), &msg);
        if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
            bridge.send_to_entity(entity, &msg);
        }
    });
    engine.register_fn("send", |msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        let target_ent = current_script_context().and_then(|ctx| ctx.actor.or(Some(ctx.entity)));
        record_captured_message(target_ent, &msg);
        if let Some(ent) = target_ent {
            if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
                bridge.send_to_entity(ent, &msg);
            }
        }
    });

    // Scoped current room messaging (0 arguments needed)
    engine.register_fn("echo", |msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(None, &msg);
        if let Some(room) = current_script_context().and_then(|ctx| ctx.room) {
            if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
                bridge.echo_to_room(room, &msg);
            }
        }
    });
    engine.register_fn("echo_except", |msg: String, exclude: rhai::Array| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(None, &msg);
        if let Some(room) = current_script_context().and_then(|ctx| ctx.room) {
            if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
                let excluded_entities: Vec<Entity> = exclude
                    .into_iter()
                    .filter_map(|v| v.try_cast::<Entity>())
                    .collect();
                bridge.echo_to_room_except(room, &msg, &excluded_entities);
            }
        }
    });

    // Direct room messaging on Room Entity handle
    engine.register_fn("echo", |room: Entity, msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(None, &msg);
        if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
            bridge.echo_to_room(room, &msg);
        }
    });
    engine.register_fn(
        "echo_except",
        |room: Entity, msg: String, exclude: rhai::Array| {
            if !try_consume_message_quota() {
                return;
            }
            record_captured_message(None, &msg);
            if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
                let excluded_entities: Vec<Entity> = exclude
                    .into_iter()
                    .filter_map(|v| v.try_cast::<Entity>())
                    .collect();
                bridge.echo_to_room_except(room, &msg, &excluded_entities);
            }
        },
    );

    // Remote room messaging by room entity handle
    engine.register_fn("echo_to", |room: Entity, msg: String| {
        if !try_consume_message_quota() {
            return;
        }
        record_captured_message(None, &msg);
        if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
            bridge.echo_to_room(room, &msg);
        }
    });
    engine.register_fn(
        "echo_to_except",
        |room: Entity, msg: String, exclude: rhai::Array| {
            if !try_consume_message_quota() {
                return;
            }
            record_captured_message(None, &msg);
            if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
                let excluded_entities: Vec<Entity> = exclude
                    .into_iter()
                    .filter_map(|v| v.try_cast::<Entity>())
                    .collect();
                bridge.echo_to_room_except(room, &msg, &excluded_entities);
            }
        },
    );
}

pub fn register_test_helpers(engine: &mut Engine) {
    // Message inspection and assertion helpers for tests
    engine.register_fn("get_last_message", || -> String {
        get_last_captured_message(None).unwrap_or_default()
    });
    engine.register_fn("get_last_message", |entity: Entity| -> String {
        get_last_captured_message(Some(entity)).unwrap_or_default()
    });
    engine.register_fn("get_messages", || -> rhai::Array {
        get_captured_messages(None)
            .into_iter()
            .map(rhai::Dynamic::from)
            .collect()
    });
    engine.register_fn("get_messages", |entity: Entity| -> rhai::Array {
        get_captured_messages(Some(entity))
            .into_iter()
            .map(rhai::Dynamic::from)
            .collect()
    });
    engine.register_fn("clear_messages", clear_captured_messages);
}
