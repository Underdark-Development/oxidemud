use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Notify;

use crate::connection::ClientSender;
use oxide_core::{DbId, Entity, World};

/// Metadata for an active authenticated account session.
#[derive(Clone)]
pub struct ActiveAccountSession {
    pub conn_id: String,
    pub tx: ClientSender,
    pub cleanup_done: Arc<Notify>,
}

/// Maps player entities to their output channel senders for room broadcasts.
pub struct ConnectionRegistry {
    map: HashMap<Entity, ClientSender>,
    protocols: HashMap<Entity, &'static str>,
    /// Active authenticated sessions per account (players: 1, Imm+: multiple allowed).
    active_accounts: HashMap<i64, Vec<ActiveAccountSession>>,
    /// Active in-world character sessions keyed by character `entity_db_id`.
    active_characters: HashMap<i64, ActiveAccountSession>,
    /// Active possessed mob entity -> parked original player entity.
    switched_originals: HashMap<Entity, Entity>,
    /// Dead/despawned possessed mob entity -> original player entity for async rebind.
    pending_rebinds: HashMap<Entity, Entity>,
}

impl ConnectionRegistry {
    pub fn new() -> Self {
        ConnectionRegistry {
            map: HashMap::new(),
            protocols: HashMap::new(),
            active_accounts: HashMap::new(),
            active_characters: HashMap::new(),
            switched_originals: HashMap::new(),
            pending_rebinds: HashMap::new(),
        }
    }

    /// Replace all active sessions for `account_id`, returning any previous sessions to close.
    pub fn replace_account_session(
        &mut self,
        account_id: i64,
        session: ActiveAccountSession,
    ) -> Vec<ActiveAccountSession> {
        self.active_accounts
            .insert(account_id, vec![session])
            .unwrap_or_default()
    }

    /// Add an additional concurrent session for an Imm+ account (deduped by `conn_id`).
    pub fn add_account_session(&mut self, account_id: i64, session: ActiveAccountSession) {
        let sessions = self.active_accounts.entry(account_id).or_default();
        sessions.retain(|s| s.conn_id != session.conn_id);
        sessions.push(session);
    }

    /// Remove the active account session matching `conn_id`.
    pub fn remove_account_session(&mut self, account_id: i64, conn_id: &str) {
        if let Some(sessions) = self.active_accounts.get_mut(&account_id) {
            sessions.retain(|s| s.conn_id != conn_id);
            if sessions.is_empty() {
                self.active_accounts.remove(&account_id);
            }
        }
    }

    pub fn is_account_online(&self, account_id: i64) -> bool {
        self.active_accounts
            .get(&account_id)
            .is_some_and(|v| !v.is_empty())
    }

    /// Register or replace the active in-world session for `char_entity_id`.
    pub fn replace_character_session(
        &mut self,
        char_entity_id: i64,
        session: ActiveAccountSession,
    ) -> Option<ActiveAccountSession> {
        self.active_characters.insert(char_entity_id, session)
    }

    /// Take the active in-world session for `char_entity_id` (used for character takeover).
    pub fn take_character_session(&mut self, char_entity_id: i64) -> Option<ActiveAccountSession> {
        self.active_characters.remove(&char_entity_id)
    }

    /// Remove the active in-world session for `char_entity_id` only if it matches `conn_id`.
    pub fn remove_character_session(&mut self, char_entity_id: i64, conn_id: &str) {
        if let Some(existing) = self.active_characters.get(&char_entity_id)
            && existing.conn_id == conn_id
        {
            self.active_characters.remove(&char_entity_id);
        }
    }

    pub fn is_character_online(&self, world: &World, entity_db_id: i64) -> bool {
        world
            .query::<(&oxide_core::Player, &DbId)>()
            .iter()
            .any(|(_, db_id)| db_id.0 == entity_db_id)
    }

    /// Close all active connections (authenticated accounts and spawned entities)
    /// using the internal `\x00\xFFCLOSE:` frame (distinct from `imm.kick`),
    /// deduplicating channels so each connection receives the frame at most once.
    pub fn close_all_sessions(&self, message: &str) {
        let mut frame = b"\x00\xFFCLOSE:".to_vec();
        frame.extend_from_slice(message.as_bytes());
        let all_senders = self
            .active_accounts
            .values()
            .flat_map(|sessions| sessions.iter().map(|s| &s.tx))
            .chain(self.active_characters.values().map(|s| &s.tx))
            .chain(self.map.values());
        let mut sent: Vec<&ClientSender> = Vec::new();
        for tx in all_senders {
            if !sent.iter().any(|existing| existing.same_channel(tx)) {
                sent.push(tx);
                let _ = tx.send(frame.clone());
            }
        }
    }

    pub fn register(&mut self, entity: Entity, tx: ClientSender) {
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
        self.switched_originals.remove(&entity);
        self.pending_rebinds.remove(&entity);
    }

    /// Atomically move a connection's sender and protocol from `from` to `to`.
    /// Tracks `switched_originals` when possessing and clears it when returning.
    pub fn transfer_entity(&mut self, from: Entity, to: Entity) {
        if let Some(tx) = self.map.remove(&from) {
            self.map.insert(to, tx);
        }
        if let Some(proto) = self.protocols.remove(&from) {
            self.protocols.insert(to, proto);
        }
        if self.switched_originals.remove(&from).is_none() {
            self.switched_originals.insert(to, from);
        }
    }

    /// Returns the parked original player entity for a possessed mob entity.
    pub fn original_entity(&self, active: Entity) -> Option<Entity> {
        self.switched_originals.get(&active).copied()
    }

    /// Record that `from_dead` (a possessed mob) was slain and its connection
    /// should rebind its `conn.entity()` back to `to_original`.
    pub fn record_rebind(&mut self, from_dead: Entity, to_original: Entity) {
        self.pending_rebinds.insert(from_dead, to_original);
    }

    /// Consume any pending rebind for `entity`.
    pub fn take_rebind(&mut self, entity: Entity) -> Option<Entity> {
        self.pending_rebinds.remove(&entity)
    }

    /// Resolve a parked original staff entity to its active possessed mob if switched.
    pub fn active_entity(&self, entity: Entity) -> Entity {
        if self.map.contains_key(&entity) {
            return entity;
        }
        self.switched_originals
            .iter()
            .find_map(|(&mob, &orig)| if orig == entity { Some(mob) } else { None })
            .unwrap_or(entity)
    }

    pub fn is_connected(&self, entity: Entity) -> bool {
        let active = self.active_entity(entity);
        self.map.contains_key(&active)
    }

    /// Get the sender for a specific entity (or its active possessed mob if parked).
    pub fn sender(&self, entity: Entity) -> Option<&ClientSender> {
        let active = self.active_entity(entity);
        self.map.get(&active)
    }

    /// Broadcast a message to all connected player entities across all rooms.
    pub fn broadcast_all(&self, message: &str) {
        let bytes = message.as_bytes().to_vec();
        for tx in self.map.values() {
            let _ = tx.send(bytes.clone());
        }
    }

    /// Broadcast a room event respecting Diku/Merc visibility (`Wizin` silent,
    /// `Sneaking` silent on movement, `Invisible`/`Hidden` rendered as `someone_msg`).
    pub fn broadcast_to_room_perceived(
        &self,
        world: &World,
        room: Entity,
        actor: Entity,
        is_movement: bool,
        named_msg: &str,
        someone_msg: Option<&str>,
    ) {
        let actor_orig = oxide_core::resolve_original_entity(world, actor);
        let named_bytes = named_msg.as_bytes().to_vec();
        let someone_bytes = someone_msg.map(|m| m.as_bytes().to_vec());

        for occupant in self.occupants(world, room) {
            let occ_orig = oxide_core::resolve_original_entity(world, occupant);
            if occupant == actor || occ_orig == actor_orig {
                continue;
            }
            let obs_access = oxide_core::effective_access_level(world, occupant);
            let obs_holylight = world
                .query_one::<&oxide_core::HolyLight>(occ_orig)
                .is_ok_and(|mut q| q.get().is_some());
            let vis = oxide_core::evaluate_visibility(
                world,
                Some(occupant),
                obs_access,
                obs_holylight,
                actor,
            );
            let bcast = if is_movement {
                vis.movement_broadcast
            } else {
                vis.action_broadcast
            };
            match bcast {
                oxide_core::BroadcastVisibility::Named => {
                    if let Some(tx) = self.map.get(&occupant) {
                        let _ = tx.send(named_bytes.clone());
                    }
                }
                oxide_core::BroadcastVisibility::AsSomeone => {
                    if let (Some(bytes), Some(tx)) = (&someone_bytes, self.map.get(&occupant)) {
                        let _ = tx.send(bytes.clone());
                    }
                }
                oxide_core::BroadcastVisibility::Silent => {}
            }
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
        let mut q = world.query::<(oxide_core::Entity, (&oxide_core::Position,))>();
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
        let mut q = world.query::<(oxide_core::Entity, (&oxide_core::Position,))>();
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
    pub fn active_account_count(&self) -> usize {
        self.active_accounts.len()
    }

    pub fn connected_entities(&self) -> Vec<Entity> {
        self.map.keys().copied().collect()
    }

    /// Number of currently connected players.
    pub fn player_count(&self) -> usize {
        self.map.len()
    }

    /// Number of currently connected players visible to an observer of
    /// `observer_access` (honoring `Wizin` and Admin `HolyLight`).
    pub fn visible_player_count(
        &self,
        world: &World,
        observer_access: oxide_core::AccessLevel,
        observer_has_holylight: bool,
    ) -> usize {
        self.map
            .keys()
            .filter(|&&entity| {
                let orig = oxide_core::resolve_original_entity(world, entity);
                oxide_core::can_see_wizin(world, observer_access, observer_has_holylight, orig)
            })
            .count()
    }

    /// Return all connected player entities in the given room.
    pub fn occupants(&self, world: &World, room: Entity) -> Vec<Entity> {
        let mut q = world.query::<(oxide_core::Entity, (&oxide_core::Position,))>();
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
        let (tx, _rx) = crate::ClientSender::channel();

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

        let (tx_a, _) = crate::ClientSender::channel();
        let (tx_b, _) = crate::ClientSender::channel();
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
        let (tx, mut rx) = crate::ClientSender::channel();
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
        let (tx_s, mut rx_s) = crate::ClientSender::channel();
        registry.register(sender, tx_s);

        world.spawn((Position::new(room_a), Name::new("Other")));

        registry.broadcast_to_room(&world, room_a, "hello", Some(sender));

        assert!(rx_s.try_recv().is_err());
    }

    #[test]
    fn test_account_session_replace_and_remove_by_conn_id() {
        let mut registry = ConnectionRegistry::new();
        let (tx1, _rx1) = crate::ClientSender::channel();
        let (tx2, _rx2) = crate::ClientSender::channel();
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
        assert!(old.is_empty());
        assert!(registry.is_account_online(42));

        let prev = registry.replace_account_session(
            42,
            ActiveAccountSession {
                conn_id: "c2".to_string(),
                tx: tx2,
                cleanup_done: n2,
            },
        );
        assert_eq!(
            prev.into_iter().map(|s| s.conn_id).collect::<Vec<_>>(),
            vec!["c1".to_string()]
        );

        // Stale conn_id must not remove the new session
        registry.remove_account_session(42, "c1");
        assert!(registry.is_account_online(42));

        registry.remove_account_session(42, "c2");
        assert!(!registry.is_account_online(42));
    }

    #[test]
    fn test_imm_multi_account_and_character_takeover() {
        let mut registry = ConnectionRegistry::new();
        let (tx1, _rx1) = crate::ClientSender::channel();
        let (tx2, _rx2) = crate::ClientSender::channel();
        let n1 = Arc::new(Notify::new());
        let n2 = Arc::new(Notify::new());

        registry.add_account_session(
            7,
            ActiveAccountSession {
                conn_id: "a1".to_string(),
                tx: tx1.clone(),
                cleanup_done: n1.clone(),
            },
        );
        registry.add_account_session(
            7,
            ActiveAccountSession {
                conn_id: "a2".to_string(),
                tx: tx2.clone(),
                cleanup_done: n2.clone(),
            },
        );
        assert!(registry.is_account_online(7));
        registry.remove_account_session(7, "a1");
        assert!(registry.is_account_online(7));
        registry.remove_account_session(7, "a2");
        assert!(!registry.is_account_online(7));

        assert!(
            registry
                .replace_character_session(
                    99,
                    ActiveAccountSession {
                        conn_id: "a1".to_string(),
                        tx: tx1,
                        cleanup_done: n1,
                    },
                )
                .is_none()
        );
        let taken = registry.take_character_session(99);
        assert_eq!(taken.map(|s| s.conn_id), Some("a1".to_string()));
        assert!(registry.take_character_session(99).is_none());
    }

    #[test]
    fn test_transfer_entity_and_rebind() {
        let mut world = World::new();
        let player = world.spawn(());
        let mob = world.spawn(());
        let mut registry = ConnectionRegistry::new();
        let (tx, mut rx) = crate::ClientSender::channel();

        registry.register(player, tx);
        registry.set_protocol(player, "WebSocket");

        registry.transfer_entity(player, mob);
        // Parked original entity resolves seamlessly to the possessed mob for DMs/alerts.
        assert!(registry.is_connected(player));
        assert!(registry.is_connected(mob));
        assert_eq!(registry.active_entity(player), mob);
        assert_eq!(registry.protocol(mob), "WebSocket");
        assert_eq!(registry.original_entity(mob), Some(player));
        assert!(registry.sender(player).is_some());

        let _ = registry.sender(mob).unwrap().send(b"hi".to_vec());
        assert_eq!(rx.try_recv().unwrap(), b"hi".to_vec());
        let _ = registry.sender(player).unwrap().send(b"dm".to_vec());
        assert_eq!(rx.try_recv().unwrap(), b"dm".to_vec());

        // Return back to player clears switched_originals
        registry.transfer_entity(mob, player);
        assert!(registry.is_connected(player));
        assert!(!registry.is_connected(mob));
        assert_eq!(registry.protocol(player), "WebSocket");
        assert_eq!(registry.original_entity(mob), None);

        // Async rebind tracking on possessed mob death
        registry.record_rebind(mob, player);
        assert_eq!(registry.take_rebind(mob), Some(player));
        assert_eq!(registry.take_rebind(mob), None);
    }

    #[test]
    fn test_close_all_sessions_deduplicates_channels() {
        let mut world = World::new();
        let player = world.spawn(());
        let mut registry = ConnectionRegistry::new();
        let (tx, mut rx) = crate::ClientSender::channel();
        let session = ActiveAccountSession {
            conn_id: "c1".to_string(),
            tx: tx.clone(),
            cleanup_done: Arc::new(Notify::new()),
        };

        registry.replace_account_session(1, session.clone());
        registry.replace_character_session(10, session);
        registry.register(player, tx);

        registry.close_all_sessions("[Server] Restarting now!");

        let first = rx.try_recv().expect("expected single close frame");
        assert_eq!(first, b"\x00\xFFCLOSE:[Server] Restarting now!".to_vec());
        assert!(
            rx.try_recv().is_err(),
            "close_all_sessions must not enqueue duplicate frames for the same channel"
        );
    }
}
