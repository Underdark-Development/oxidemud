pub mod api;
mod cmd;
pub mod config;
mod connection;
pub mod dispatch;
pub mod editor;
pub mod game_loop;
pub mod logging;
pub mod login;
pub mod memory;
pub mod persistence;
pub mod preview;
pub mod prompt;
pub mod rate_limit;
pub mod registry;
mod server;
pub mod shutdown;
mod telnet;

pub use cmd::*;
pub use connection::*;
pub use editor::*;
pub use game_loop::*;
pub use logging::*;
pub use login::*;
pub use persistence::*;
pub use registry::*;
pub use server::*;
pub use shutdown::*;
pub use telnet::*;

use oxide_core::Entity;
use std::sync::Mutex as StdMutex;

enum PendingScriptMessage {
    Entity(Entity, String),
    Room(Entity, String),
    RoomExcept(Entity, String, Vec<Entity>),
}

static PENDING_SCRIPT_MESSAGES: StdMutex<Vec<PendingScriptMessage>> = StdMutex::new(Vec::new());

fn normalize_crlf(message: &str) -> String {
    if message.ends_with('\n') {
        message.to_string()
    } else {
        format!("{message}\r\n")
    }
}

fn push_pending_message(msg: PendingScriptMessage) {
    let mut queue = PENDING_SCRIPT_MESSAGES
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    queue.push(msg);
}

/// Flushes any script messages queued while `world` / `registry` locks were held.
pub fn flush_pending_messages(world: &oxide_core::World, registry: &ConnectionRegistry) {
    let messages = {
        let mut queue = PENDING_SCRIPT_MESSAGES
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if queue.is_empty() {
            return;
        }
        std::mem::take(&mut *queue)
    };

    for msg in messages {
        match msg {
            PendingScriptMessage::Entity(entity, text) => {
                if let Some(tx) = registry.sender(entity) {
                    let _ = tx.send(normalize_crlf(&text).into_bytes());
                }
            }
            PendingScriptMessage::Room(room, text) => {
                registry.broadcast_to_room(world, room, &normalize_crlf(&text), None);
            }
            PendingScriptMessage::RoomExcept(room, text, exclude) => {
                registry.broadcast_to_room_except(world, room, &normalize_crlf(&text), &exclude);
            }
        }
    }
}

/// Implementation of core's MessageOutputBridge using the server's ConnectionRegistry
pub struct ServerMessageBridge;

impl oxide_core::MessageOutputBridge for ServerMessageBridge {
    fn send_to_entity(&self, entity: Entity, message: &str) {
        if let Some(registry_lock) = get_registry() {
            if let Ok(reg) = registry_lock.try_lock() {
                if let Some(tx) = reg.sender(entity) {
                    let _ = tx.send(normalize_crlf(message).into_bytes());
                }
                return;
            }
        }
        push_pending_message(PendingScriptMessage::Entity(entity, message.to_string()));
    }

    fn echo_to_room(&self, room: Entity, message: &str) {
        if let Some(registry_lock) = get_registry() {
            if let Ok(reg) = registry_lock.try_lock() {
                if let Some(world_lock) = get_world() {
                    if let Ok(world) = world_lock.try_lock() {
                        reg.broadcast_to_room(&world, room, &normalize_crlf(message), None);
                        return;
                    }
                }
            }
        }
        push_pending_message(PendingScriptMessage::Room(room, message.to_string()));
    }

    fn echo_to_room_except(&self, room: Entity, message: &str, exclude: &[Entity]) {
        if let Some(registry_lock) = get_registry() {
            if let Ok(reg) = registry_lock.try_lock() {
                if let Some(world_lock) = get_world() {
                    if let Ok(world) = world_lock.try_lock() {
                        reg.broadcast_to_room_except(
                            &world,
                            room,
                            &normalize_crlf(message),
                            exclude,
                        );
                        return;
                    }
                }
            }
        }
        push_pending_message(PendingScriptMessage::RoomExcept(
            room,
            message.to_string(),
            exclude.to_vec(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::{MessageOutputBridge, Position};

    #[test]
    fn test_server_message_bridge_queues_and_flushes() {
        let mut world = oxide_core::World::new();
        let room = world.spawn(());
        let actor = world.spawn((Position::new(room),));
        let other = world.spawn((Position::new(room),));

        let mut reg = ConnectionRegistry::new();
        let (tx_actor, mut rx_actor) = crate::ClientSender::channel();
        let (tx_other, mut rx_other) = crate::ClientSender::channel();
        reg.register(actor, tx_actor);
        reg.register(other, tx_other);

        // Drain any leftovers from other tests first
        flush_pending_messages(&world, &reg);
        while rx_actor.try_recv().is_ok() {}
        while rx_other.try_recv().is_ok() {}

        // Directly test queue + flush behavior when locks aren't available via globals
        let bridge = ServerMessageBridge;
        bridge.send_to_entity(actor, "Script says hi");
        bridge.echo_to_room_except(room, "Actor glows", &[actor]);

        // If global locks weren't initialized (unit test), messages were queued
        flush_pending_messages(&world, &reg);

        let a_msg = String::from_utf8(rx_actor.try_recv().expect("actor msg")).unwrap();
        assert_eq!(a_msg, "Script says hi\r\n");

        let o_msg = String::from_utf8(rx_other.try_recv().expect("other msg")).unwrap();
        assert_eq!(o_msg, "Actor glows\r\n");
        assert!(rx_actor.try_recv().is_err());
    }
}
