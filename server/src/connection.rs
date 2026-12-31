use std::sync::Arc;
use tokio::sync::{Notify, mpsc};

pub const CLIENT_OUTBOUND_CAPACITY: usize = 256;

/// Bounded outbound sender for client sessions. Uses non-blocking `try_send` so
/// stalled/slowloris consumers never block the global `WORLD` lock or grow RAM
/// unboundedly; on overflow, `slow_disconnect` is notified to drop the client.
#[derive(Clone)]
pub struct ClientSender {
    tx: mpsc::Sender<Vec<u8>>,
    slow_disconnect: Arc<Notify>,
}

impl ClientSender {
    /// Create a bounded `(ClientSender, Receiver)` pair.
    pub fn channel() -> (Self, mpsc::Receiver<Vec<u8>>) {
        let (tx, rx) = mpsc::channel(CLIENT_OUTBOUND_CAPACITY);
        (
            Self {
                tx,
                slow_disconnect: Arc::new(Notify::new()),
            },
            rx,
        )
    }

    /// Create a bounded pair with an externally shared `slow_disconnect` notify.
    pub fn channel_with_notify(slow_disconnect: Arc<Notify>) -> (Self, mpsc::Receiver<Vec<u8>>) {
        let (tx, rx) = mpsc::channel(CLIENT_OUTBOUND_CAPACITY);
        (
            Self {
                tx,
                slow_disconnect,
            },
            rx,
        )
    }

    /// Non-blocking send matching the previous `UnboundedSender::send` signature
    /// so callers never block while holding locks.
    pub fn send(&self, bytes: Vec<u8>) -> Result<(), mpsc::error::TrySendError<Vec<u8>>> {
        match self.tx.try_send(bytes) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Full(b)) => {
                self.slow_disconnect.notify_one();
                Err(mpsc::error::TrySendError::Full(b))
            }
            Err(e) => Err(e),
        }
    }

    /// Check whether the receiving half has been dropped.
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Return whether `self` and `other` send to the same underlying client channel.
    pub fn same_channel(&self, other: &Self) -> bool {
        self.tx.same_channel(&other.tx)
    }

    /// Return a handle notified if this client's outbound queue overflows.
    pub fn slow_disconnect_notify(&self) -> Arc<Notify> {
        Arc::clone(&self.slow_disconnect)
    }
}

pub type ClientReceiver = mpsc::Receiver<Vec<u8>>;

use oxide_core::{AccessLevel, Entity};

use crate::telnet::{negotiate_echo, negotiate_no_echo};

// ---------------------------------------------------------------------------
// Connection Flags
// ---------------------------------------------------------------------------

/// Feature flags a connection may support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionFlag {
    Ansi,
    ExtendedColor,
    Blink,
}

/// Bitmask of [`ConnectionFlag`] values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionFlags(u8);

impl ConnectionFlags {
    pub const ANSI: u8 = 0x01;
    pub const EXTENDED_COLOR: u8 = 0x02;
    pub const BLINK: u8 = 0x04;

    pub fn new() -> Self {
        ConnectionFlags(Self::ANSI)
    }

    pub fn set(&mut self, flag: ConnectionFlag, value: bool) {
        let bit = match flag {
            ConnectionFlag::Ansi => Self::ANSI,
            ConnectionFlag::ExtendedColor => Self::EXTENDED_COLOR,
            ConnectionFlag::Blink => Self::BLINK,
        };
        if value {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    pub fn has(&self, flag: ConnectionFlag) -> bool {
        let bit = match flag {
            ConnectionFlag::Ansi => Self::ANSI,
            ConnectionFlag::ExtendedColor => Self::EXTENDED_COLOR,
            ConnectionFlag::Blink => Self::BLINK,
        };
        self.0 & bit != 0
    }
}

impl Default for ConnectionFlags {
    fn default() -> Self {
        Self::new()
    }
}

/// Requested preview transition triggered by a command (executed cleanly after
/// world/registry locks are released in the connection loop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewAction {
    Enter,
    Exit,
    Reload,
}

/// Requested mob-possession registry transfer triggered by `switch`/`return`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAction {
    TransferRegistry { from: Entity, to: Entity },
}

// ---------------------------------------------------------------------------
// Connection Trait — pure transport
// ---------------------------------------------------------------------------

pub trait Connection: Send {
    fn send(&mut self, text: &str);
    fn send_line(&mut self, text: &str);
    fn send_raw(&mut self, bytes: &[u8]);
    fn id(&self) -> &str;
    fn entity(&self) -> Option<Entity>;
    fn set_entity(&mut self, entity: Entity);
    fn clear_entity(&mut self) {}
    fn disconnect(&mut self);
    fn is_disconnected(&self) -> bool;
    fn request_logout(&mut self) {}
    fn take_logout_requested(&mut self) -> bool {
        false
    }
    fn flags(&self) -> ConnectionFlags;
    fn set_flags(&mut self, flags: ConnectionFlags);
    fn access_level(&self) -> AccessLevel {
        AccessLevel::Player
    }
    fn set_access_level(&mut self, _level: AccessLevel) {}

    /// Player's preferred screen width in columns (0 = no wrap).
    fn screen_width(&self) -> u16 {
        0
    }

    fn set_screen_width(&mut self, _width: u16) {}

    /// Player's terminal type if negotiated (e.g. "xterm-256color").
    fn terminal_type(&self) -> Option<String> {
        None
    }

    fn set_terminal_type(&mut self, _term_type: String) {}

    /// Enable or disable server-side echo via telnet IAC WILL/WONT ECHO.
    /// WILL ECHO = server echoes (client hides input) — used for passwords.
    /// WONT ECHO = client does local echo — used for normal gameplay.
    fn set_echo(&mut self, echo_on: bool) {
        let bytes = if echo_on {
            negotiate_echo()
        } else {
            negotiate_no_echo()
        };
        self.send_raw(&bytes);
    }

    /// Transport protocol name reported in admin telemetry.
    fn protocol_name(&self) -> &'static str {
        "Telnet"
    }

    /// Returns a clone of the output sender, if available.
    fn output_sender(&self) -> Option<ClientSender>;

    /// Whether this connection is currently inside the isolated Builder Preview world.
    fn is_in_preview(&self) -> bool {
        false
    }

    fn set_in_preview(&mut self, _in_preview: bool) {}

    fn request_preview_action(&mut self, _action: PreviewAction) {}

    fn take_preview_action(&mut self) -> Option<PreviewAction> {
        None
    }

    fn has_pending_preview_action(&self) -> bool {
        false
    }

    fn request_switch_action(&mut self, _action: SwitchAction) {}

    fn take_switch_action(&mut self) -> Option<SwitchAction> {
        None
    }

    fn request_editor(&mut self, _session: crate::LineEditorSession) {}

    fn take_pending_editor(&mut self) -> Option<crate::LineEditorSession> {
        None
    }
}

// ---------------------------------------------------------------------------
// TelnetConnection
// ---------------------------------------------------------------------------

// Output = Vec<u8> is carried by ClientSender / ClientReceiver.

pub struct TelnetConnection {
    id: String,
    entity: Option<Entity>,
    tx: Option<ClientSender>,
    flags: ConnectionFlags,
    screen_width: u16,
    access_level: AccessLevel,
    terminal_type: Option<String>,
    in_preview: bool,
    pending_preview_action: Option<PreviewAction>,
    pending_switch_action: Option<SwitchAction>,
    logout_requested: bool,
    pending_editor: Option<crate::LineEditorSession>,
}

impl TelnetConnection {
    pub fn new(id: String) -> (Self, ClientReceiver) {
        let (tx, rx) = ClientSender::channel();
        let conn = TelnetConnection {
            id,
            entity: None,
            tx: Some(tx),
            flags: ConnectionFlags::new(),
            screen_width: 80,
            access_level: AccessLevel::Player,
            terminal_type: None,
            in_preview: false,
            pending_preview_action: None,
            pending_switch_action: None,
            logout_requested: false,
            pending_editor: None,
        };
        (conn, rx)
    }

    pub fn new_with_tx(id: String, tx: ClientSender) -> Self {
        TelnetConnection {
            id,
            entity: None,
            tx: Some(tx),
            flags: ConnectionFlags::new(),
            screen_width: 80,
            access_level: AccessLevel::Player,
            terminal_type: None,
            in_preview: false,
            pending_preview_action: None,
            pending_switch_action: None,
            logout_requested: false,
            pending_editor: None,
        }
    }
}

impl Connection for TelnetConnection {
    fn send(&mut self, text: &str) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(text.as_bytes().to_vec());
        }
    }

    fn send_line(&mut self, text: &str) {
        if let Some(tx) = &self.tx {
            let mut bytes = text.as_bytes().to_vec();
            bytes.extend_from_slice(b"\r\n");
            let _ = tx.send(bytes);
        }
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(bytes.to_vec());
        }
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn entity(&self) -> Option<Entity> {
        self.entity
    }

    fn set_entity(&mut self, entity: Entity) {
        self.entity = Some(entity);
    }

    fn clear_entity(&mut self) {
        self.entity = None;
    }

    fn disconnect(&mut self) {
        self.tx.take();
    }

    fn is_disconnected(&self) -> bool {
        self.tx.is_none()
    }

    fn request_logout(&mut self) {
        self.logout_requested = true;
    }

    fn take_logout_requested(&mut self) -> bool {
        std::mem::take(&mut self.logout_requested)
    }

    fn flags(&self) -> ConnectionFlags {
        self.flags
    }

    fn set_flags(&mut self, flags: ConnectionFlags) {
        self.flags = flags;
    }

    fn screen_width(&self) -> u16 {
        self.screen_width
    }

    fn set_screen_width(&mut self, width: u16) {
        self.screen_width = width;
    }

    fn terminal_type(&self) -> Option<String> {
        self.terminal_type.clone()
    }

    fn set_terminal_type(&mut self, term_type: String) {
        self.terminal_type = Some(term_type);
    }

    fn access_level(&self) -> AccessLevel {
        self.access_level
    }

    fn set_access_level(&mut self, level: AccessLevel) {
        self.access_level = level;
    }

    fn protocol_name(&self) -> &'static str {
        "Telnet"
    }

    fn output_sender(&self) -> Option<ClientSender> {
        self.tx.clone()
    }

    fn is_in_preview(&self) -> bool {
        self.in_preview
    }

    fn set_in_preview(&mut self, in_preview: bool) {
        self.in_preview = in_preview;
    }

    fn request_preview_action(&mut self, action: PreviewAction) {
        self.pending_preview_action = Some(action);
    }

    fn take_preview_action(&mut self) -> Option<PreviewAction> {
        self.pending_preview_action.take()
    }

    fn has_pending_preview_action(&self) -> bool {
        self.pending_preview_action.is_some()
    }

    fn request_switch_action(&mut self, action: SwitchAction) {
        self.pending_switch_action = Some(action);
    }

    fn take_switch_action(&mut self) -> Option<SwitchAction> {
        self.pending_switch_action.take()
    }

    fn request_editor(&mut self, session: crate::LineEditorSession) {
        self.pending_editor = Some(session);
    }

    fn take_pending_editor(&mut self) -> Option<crate::LineEditorSession> {
        self.pending_editor.take()
    }
}

// ---------------------------------------------------------------------------
// WsConnection
// ---------------------------------------------------------------------------

pub struct WsConnection {
    id: String,
    entity: Option<Entity>,
    tx: Option<ClientSender>,
    flags: ConnectionFlags,
    screen_width: u16,
    access_level: AccessLevel,
    terminal_type: Option<String>,
    in_preview: bool,
    pending_preview_action: Option<PreviewAction>,
    pending_switch_action: Option<SwitchAction>,
    logout_requested: bool,
    pending_editor: Option<crate::LineEditorSession>,
}

impl WsConnection {
    pub fn new(id: String) -> (Self, ClientReceiver) {
        let (tx, rx) = ClientSender::channel();
        let conn = WsConnection {
            id,
            entity: None,
            tx: Some(tx),
            flags: ConnectionFlags::new(),
            screen_width: 80,
            access_level: AccessLevel::Player,
            terminal_type: Some("websocket".to_string()),
            in_preview: false,
            pending_preview_action: None,
            pending_switch_action: None,
            logout_requested: false,
            pending_editor: None,
        };
        (conn, rx)
    }

    pub fn new_with_tx(id: String, tx: ClientSender) -> Self {
        WsConnection {
            id,
            entity: None,
            tx: Some(tx),
            flags: ConnectionFlags::new(),
            screen_width: 80,
            access_level: AccessLevel::Player,
            terminal_type: Some("websocket".to_string()),
            in_preview: false,
            pending_preview_action: None,
            pending_switch_action: None,
            logout_requested: false,
            pending_editor: None,
        }
    }
}

impl Connection for WsConnection {
    fn send(&mut self, text: &str) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(text.as_bytes().to_vec());
        }
    }

    fn send_line(&mut self, text: &str) {
        if let Some(tx) = &self.tx {
            let mut bytes = text.as_bytes().to_vec();
            bytes.extend_from_slice(b"\n");
            let _ = tx.send(bytes);
        }
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(bytes.to_vec());
        }
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn entity(&self) -> Option<Entity> {
        self.entity
    }

    fn set_entity(&mut self, entity: Entity) {
        self.entity = Some(entity);
    }

    fn clear_entity(&mut self) {
        self.entity = None;
    }

    fn disconnect(&mut self) {
        self.tx.take();
    }

    fn is_disconnected(&self) -> bool {
        self.tx.is_none()
    }

    fn request_logout(&mut self) {
        self.logout_requested = true;
    }

    fn take_logout_requested(&mut self) -> bool {
        std::mem::take(&mut self.logout_requested)
    }

    fn flags(&self) -> ConnectionFlags {
        self.flags
    }

    fn set_flags(&mut self, flags: ConnectionFlags) {
        self.flags = flags;
    }

    fn screen_width(&self) -> u16 {
        self.screen_width
    }

    fn set_screen_width(&mut self, width: u16) {
        self.screen_width = width;
    }

    fn terminal_type(&self) -> Option<String> {
        self.terminal_type.clone()
    }

    fn set_terminal_type(&mut self, term_type: String) {
        self.terminal_type = Some(term_type);
    }

    fn access_level(&self) -> AccessLevel {
        self.access_level
    }

    fn set_access_level(&mut self, level: AccessLevel) {
        self.access_level = level;
    }

    fn protocol_name(&self) -> &'static str {
        "Telnet"
    }

    fn output_sender(&self) -> Option<ClientSender> {
        self.tx.clone()
    }

    fn is_in_preview(&self) -> bool {
        self.in_preview
    }

    fn set_in_preview(&mut self, in_preview: bool) {
        self.in_preview = in_preview;
    }

    fn request_preview_action(&mut self, action: PreviewAction) {
        self.pending_preview_action = Some(action);
    }

    fn take_preview_action(&mut self) -> Option<PreviewAction> {
        self.pending_preview_action.take()
    }

    fn has_pending_preview_action(&self) -> bool {
        self.pending_preview_action.is_some()
    }

    fn request_switch_action(&mut self, action: SwitchAction) {
        self.pending_switch_action = Some(action);
    }

    fn take_switch_action(&mut self) -> Option<SwitchAction> {
        self.pending_switch_action.take()
    }

    fn request_editor(&mut self, session: crate::LineEditorSession) {
        self.pending_editor = Some(session);
    }

    fn take_pending_editor(&mut self) -> Option<crate::LineEditorSession> {
        self.pending_editor.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_connection_entity_default() {
        let (conn, _) = TelnetConnection::new("1".to_string());
        assert!(conn.entity().is_none());
    }

    #[test]
    fn test_connection_flags_default() {
        let f = ConnectionFlags::new();
        assert!(f.has(ConnectionFlag::Ansi));
        assert!(!f.has(ConnectionFlag::ExtendedColor));
        assert!(!f.has(ConnectionFlag::Blink));
    }

    #[test]
    fn test_connection_flags_set() {
        let mut f = ConnectionFlags::new();
        f.set(ConnectionFlag::Ansi, false);
        assert!(!f.has(ConnectionFlag::Ansi));
        f.set(ConnectionFlag::Blink, true);
        assert!(f.has(ConnectionFlag::Blink));
    }

    #[test]
    fn test_telnet_connection_flags() {
        let (mut conn, _) = TelnetConnection::new("1".to_string());
        assert!(conn.flags().has(ConnectionFlag::Ansi));
        let mut flags = conn.flags();
        flags.set(ConnectionFlag::ExtendedColor, true);
        conn.set_flags(flags);
        assert!(conn.flags().has(ConnectionFlag::ExtendedColor));
    }

    #[test]
    fn test_ws_connection_send() {
        let (mut conn, mut rx) = WsConnection::new("ws-1".to_string());
        assert_eq!(conn.id(), "ws-1");
        assert_eq!(conn.terminal_type(), Some("websocket".to_string()));

        conn.send_line("hello ws");
        let msg = rx.try_recv().unwrap();
        assert_eq!(String::from_utf8(msg).unwrap(), "hello ws\n");
    }
}
