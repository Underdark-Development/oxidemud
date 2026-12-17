use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{mpsc, Notify};

use oxide_core::{DbId, Entity, World};

/// Metadata for an active authenticated account session.
#[derive(Clone)]
pub struct ActiveAccountSession {
    pub conn_id: String,
    pub tx: mpsc::UnboundedSender<Vec<u8>>,
    pub cleanup_done: Arc<Notify>,
}

/// Maps player entities to their output channel senders for room broadcasts.
pub struct ConnectionRegistry {
    map: HashMap<Entity, mpsc::UnboundedSender<Vec<u8>>>,
    protocols: HashMap<Entity, &'static str>,
    active_accounts: HashMap<i64, ActiveAccountSession>,
}

impl ConnectionRegistry {
    pub fn new() -> Self {
        ConnectionRegistry {
            map: HashMap::new(),
            protocols: HashMap::new(),
            active_accounts: HashMap::new(),
        }
    }

    /// Register or replace the active session for `account_id`, returning any previous session.
    pub fn replace_account_session(
        &mut self,
        account_id: i64,
        session: ActiveAccountSession,
    ) -> Option<ActiveAccountSession> {
        self.active_accounts.insert(account_id, session)
    }

    /// Remove the active account session only if it still belongs to `conn_id`.
    pub fn remove_account_session(&mut self, account_id: i64, conn_id: &str) {
        if let Some(existing) = self.active_accounts.get(&account_id) {
            if existing.conn_id == conn_id {
                self.active_accounts.remove(&account_id);
            }
        }
    }

    pub fn is_account_online(&self, account_id: i64) -> bool {
        self.active_accounts.contains_key(&account_id)
    }

    pub fn is_character_online(&self, world: &World, entity_db_id: i64) -> bool {
        world
            .query::<(&oxide_core::Player, &DbId)>()
            .iter()
            .any(|(_, (_, db_id))| db_id.0 == entity_db_id)
    }

    /// Close all active connections (authenticated accounts and spawned entities)
    /// using the internal `\x00\xFFCLOSE:` frame (distinct from `imm.kick`).
    pub fn close_all_sessions(&self, message: &str) {
        let mut frame = b"\x00\xFFCLOSE:".to_vec();
        frame.extend_from_slice(message.as_bytes());
        for session in self.active_accounts.values() {
            let _ = session.tx.send(frame.clone());
        }
        for tx in self.map.values() {
            let _ = tx.send(frame.clone());
        }
    }

    pub fn register(&mut self, entity: Entity, tx: mpsc::UnboundedSender<Vec<u8>>) {
        self.map.insert(entity, tx);
    }

    pub fn set_protocol(&mut self, entity: Entity, protocol: &'static str) {
        self.protocols.insert(entity, protocol);
    }

    pub fn protocol(&self, entity: Entity) -> &'static str {
        self.protocols.get(&entity).copied().unwrap_or("Telnet")
    }

    pub fn unregister(&mut self, entity: Entity) {
        self.map.remove(&entity);
        self.protocols.remove(&entity);
    }

    pub fn is_connected(&self, entity: Entity) -> bool {
        self.map.contains_key(&entity)
    }

    /// Get the sender for a specific entity, if registered.
    pub fn sender(&self, entity: Entity) -> Option<&mpsc::UnboundedSender<Vec<u8>>> {
        self.map.get(&entity)
    }

    /// Broadcast a message to all connected player entities across all rooms.
    pub fn broadcast_all(&self, message: &str) {
        let bytes = message.as_bytes().to_vec();
        for tx in self.map.values() {
            let _ = tx.send(bytes.clone());
        }
    }

    /// Broadcast a message to all players in the given room, optionally excluding one entity.
    pub fn broadcast_to_room(
        &self,
        world: &World,
        room: Entity,
        message: &str,
        exclude: Option<Entity>,
    ) {
        let mut q = world.query::<(&oxide_core::Position,)>();
        let bytes = message.as_bytes().to_vec();
        for (raw, (pos,)) in q.iter() {
            let entity = raw;
            if pos.room != room {
                continue;
            }
            if exclude == Some(entity) {
                continue;
            }
            if let Some(tx) = self.map.get(&entity) {
                let _ = tx.send(bytes.clone());
            }
        }
    }

    pub fn broadcast_to_room_except(
        &self,
        world: &World,
        room: Entity,
        message: &str,
        exclude: &[Entity],
    ) {
        let mut q = world.query::<(&oxide_core::Position,)>();
        let bytes = message.as_bytes().to_vec();
        for (raw, (pos,)) in q.iter() {
            let entity = raw;
            if pos.room != room {
                continue;
            }
            if exclude.contains(&entity) {
                continue;
            }
            if let Some(tx) = self.map.get(&entity) {
                let _ = tx.send(bytes.clone());
            }
        }
    }
    pub fn connected_entities(&self) -> Vec<Entity> {
        self.map.keys().copied().collect()
    }

    /// Number of currently connected players.
    pub fn player_count(&self) -> usize {
        self.map.len()
    }

    /// Return all connected player entities in the given room.
    pub fn occupants(&self, world: &World, room: Entity) -> Vec<Entity> {
        let mut q = world.query::<(&oxide_core::Position,)>();
        q.iter()
            .map(|(raw, (pos,))| (raw, pos))
            .filter(|(entity, pos)| pos.room == room && self.map.contains_key(entity))
            .map(|(entity, _)| entity)
            .collect()
    }
}

impl Default for ConnectionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::{Name, Position, Room, VoidRoom};

    fn setup_world() -> (World, Entity, Entity, Entity) {
        let mut world = World::new();

        let void_room = world.spawn((Room::new("The Void", "Empty"), VoidRoom));
        let room_a = world.spawn(());
        let room_b = world.spawn(());

        (world, void_room, room_a, room_b)
    }

    #[test]
    fn test_register_and_unregister() {
        let mut registry = ConnectionRegistry::new();
        let mut world = World::new();
        let dummy_room = world.spawn(());
        let player = world.spawn((Position::new(dummy_room), Name::new("Test")));
        let (tx, _rx) = mpsc::unbounded_channel();

        registry.register(player, tx);
        assert!(registry.is_connected(player));

        registry.unregister(player);
        assert!(!registry.is_connected(player));
    }

    #[test]
    fn test_occupants_in_room() {
        let (mut world, _void, room_a, room_b) = setup_world();
        let mut registry = ConnectionRegistry::new();

        let player_a = world.spawn((Position::new(room_a), Name::new("A")));
        let player_b = world.spawn((Position::new(room_b), Name::new("B")));

        let (tx_a, _) = mpsc::unbounded_channel();
        let (tx_b, _) = mpsc::unbounded_channel();
        registry.register(player_a, tx_a);
        registry.register(player_b, tx_b);

        let occ = registry.occupants(&world, room_a);
        assert_eq!(occ.len(), 1);
        assert_eq!(occ[0], player_a);

        let occ_b = registry.occupants(&world, room_b);
        assert_eq!(occ_b.len(), 1);
        assert_eq!(occ_b[0], player_b);
    }

    #[test]
    fn test_broadcast_to_room() {
        let (mut world, _void, room_a, _room_b) = setup_world();
        let mut registry = ConnectionRegistry::new();

        let player = world.spawn((Position::new(room_a), Name::new("P")));
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(player, tx);

        registry.broadcast_to_room(&world, room_a, "hello", None);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes).to_string();
            assert_eq!(msg, "hello");
        } else {
            panic!("expected message");
        }
    }

    #[test]
    fn test_broadcast_excludes_sender() {
        let (mut world, _void, room_a, _room_b) = setup_world();
        let mut registry = ConnectionRegistry::new();

        let sender = world.spawn((Position::new(room_a), Name::new("Sender")));
        let (tx_s, mut rx_s) = mpsc::unbounded_channel();
        registry.register(sender, tx_s);

        world.spawn((Position::new(room_a), Name::new("Other")));

        registry.broadcast_to_room(&world, room_a, "hello", Some(sender));

        assert!(rx_s.try_recv().is_err());
    }

    #[test]
    fn test_account_session_replace_and_remove_by_conn_id() {
        let mut registry = ConnectionRegistry::new();
        let (tx1, _rx1) = mpsc::unbounded_channel();
        let (tx2, _rx2) = mpsc::unbounded_channel();
        let n1 = Arc::new(Notify::new());
        let n2 = Arc::new(Notify::new());

        let old = registry.replace_account_session(
            42,
            ActiveAccountSession {
                conn_id: "c1".to_string(),
                tx: tx1,
                cleanup_done: n1,
            },
        );
        assert!(old.is_none());
        assert!(registry.is_account_online(42));

        let prev = registry.replace_account_session(
            42,
            ActiveAccountSession {
                conn_id: "c2".to_string(),
                tx: tx2,
                cleanup_done: n2,
            },
        );
        assert_eq!(prev.map(|s| s.conn_id), Some("c1".to_string()));

        // Stale conn_id must not remove the new session
        registry.remove_account_session(42, "c1");
        assert!(registry.is_account_online(42));

        registry.remove_account_session(42, "c2");
        assert!(!registry.is_account_online(42));
    }
}
