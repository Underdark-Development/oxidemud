use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OnlinePlayerInfo {
    pub name: String,
    pub level: u8,
    pub class: String,
    pub race: String,
    pub room: String,
    pub idle_secs: u64,
    pub protocol: String,
    #[serde(default)]
    pub hp_current: i32,
    #[serde(default)]
    pub hp_max: i32,
    #[serde(default)]
    pub mana_current: i32,
    #[serde(default)]
    pub mana_max: i32,
    #[serde(default)]
    pub stamina_current: i32,
    #[serde(default)]
    pub stamina_max: i32,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub in_combat: bool,
    #[serde(default)]
    pub combat_target: Option<String>,
    #[serde(default)]
    pub wizin: u8,
    #[serde(default)]
    pub possessing: Option<String>,
    #[serde(default)]
    pub is_linkdead: bool,
    #[serde(default)]
    pub area: String,
    #[serde(default)]
    pub is_ghost: bool,
    #[serde(default)]
    pub access_level: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StagingTelemetry {
    #[serde(default)]
    pub dirty: bool,
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub modified: usize,
    #[serde(default)]
    pub deleted: usize,
    #[serde(default)]
    pub classification: Option<String>,
    #[serde(default)]
    pub pending_restart: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShutdownTelemetry {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub remaining_secs: u64,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveCombatInfo {
    #[serde(default)]
    pub attacker: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub room: String,
    #[serde(default)]
    pub attacker_hp_pct: i32,
    #[serde(default)]
    pub target_hp_pct: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AreaLiveStats {
    #[serde(default)]
    pub area: String,
    #[serde(default)]
    pub players: usize,
    #[serde(default)]
    pub mobs: usize,
    #[serde(default)]
    pub in_combat: usize,
    #[serde(default)]
    pub weather: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiveEntityCounts {
    #[serde(default)]
    pub rooms: usize,
    #[serde(default)]
    pub mobs: usize,
    #[serde(default)]
    pub items: usize,
    #[serde(default)]
    pub in_combat: usize,
    #[serde(default)]
    pub corpses: usize,
    #[serde(default)]
    pub groups: usize,
    #[serde(default)]
    pub total_entities: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContentEntityCounts {
    // World & Encounters
    #[serde(default)]
    pub areas: usize,
    #[serde(default)]
    pub rooms: usize,
    #[serde(default)]
    pub mobs: usize,
    #[serde(default)]
    pub items: usize,
    #[serde(default)]
    pub shops: usize,
    #[serde(default)]
    pub quests: usize,
    #[serde(default)]
    pub factions: usize,
    // Character & Combat
    #[serde(default)]
    pub races: usize,
    #[serde(default)]
    pub classes: usize,
    #[serde(default)]
    pub deities: usize,
    #[serde(default)]
    pub skills: usize,
    #[serde(default)]
    pub stances: usize,
    #[serde(default)]
    pub passives: usize,
    // Gear & Social
    #[serde(default)]
    pub sets: usize,
    #[serde(default)]
    pub affixes: usize,
    #[serde(default)]
    pub recipes: usize,
    #[serde(default)]
    pub socials: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpadeTelemetry {
    pub status: String,
    pub uptime_secs: u64,
    #[serde(default)]
    pub engine_version: String,
    pub memory_used_bytes: u64,
    #[serde(default)]
    pub peak_memory_bytes: u64,
    pub total_memory_bytes: u64,
    #[serde(default)]
    pub cpu_usage_pct: f32,
    #[serde(default)]
    pub peak_cpu_pct: f32,
    #[serde(default)]
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
    #[serde(default)]
    pub last_backup_age_secs: Option<u64>,
    pub dirty_entities: usize,
    pub pulse_drift_ms: f64,
    #[serde(default)]
    pub pulse_drift_peak_ms: f64,
    #[serde(default)]
    pub realm_name: String,
    #[serde(default)]
    pub realm_version: String,
    #[serde(default)]
    pub max_clients: usize,
    #[serde(default)]
    pub peak_players: usize,
    #[serde(default)]
    pub linkdead_count: usize,
    #[serde(default)]
    pub lobby_sessions: usize,
    #[serde(default)]
    pub total_accounts: usize,
    #[serde(default)]
    pub total_characters: usize,
    #[serde(default)]
    pub commands_per_min: u64,
    #[serde(default)]
    pub logins_since_boot: u64,
    #[serde(default)]
    pub live: LiveEntityCounts,
    #[serde(default)]
    pub content: ContentEntityCounts,
    #[serde(default)]
    pub staging: StagingTelemetry,
    #[serde(default)]
    pub shutdown: Option<ShutdownTelemetry>,
    #[serde(default)]
    pub active_combats: Vec<ActiveCombatInfo>,
    #[serde(default)]
    pub area_stats: Vec<AreaLiveStats>,
    pub game_time: String,
    pub players: Vec<OnlinePlayerInfo>,
    #[serde(default)]
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", content = "payload")]
pub enum SpadeControlCommand {
    Gecho { message: String },
    Shutdown { delay_mins: Option<u32> },
    Kick { player_name: String },
    Ping,
}

pub struct SpadeNetworkClient {
    status: Arc<std::sync::Mutex<ConnectionStatus>>,
    ping_ms: Arc<std::sync::Mutex<u64>>,
    last_reason: Arc<std::sync::Mutex<Option<String>>>,
    telemetry_rx: mpsc::UnboundedReceiver<SpadeTelemetry>,
    log_rx: mpsc::UnboundedReceiver<String>,
    client_log_rx: mpsc::UnboundedReceiver<String>,
    cmd_tx: mpsc::UnboundedSender<SpadeControlCommand>,
    shutdown_flag: Arc<AtomicBool>,
    task_abort: tokio::task::AbortHandle,
    rpc: Arc<std::sync::RwLock<Option<Arc<oxide_ws_rpc::RpcClient>>>>,
}

use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http;

/// Parse host, port, and TLS flag from a URL or host:port string.
pub fn parse_host_port_from_url(url: &str) -> Option<(String, u16, bool)> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (tls, rest) = if let Some(stripped) = trimmed.strip_prefix("https://") {
        (true, stripped)
    } else if let Some(stripped) = trimmed.strip_prefix("wss://") {
        (true, stripped)
    } else if let Some(stripped) = trimmed.strip_prefix("http://") {
        (false, stripped)
    } else if let Some(stripped) = trimmed.strip_prefix("ws://") {
        (false, stripped)
    } else {
        (false, trimmed)
    };

    let host_port = if let Some(idx) = rest.find('/') {
        &rest[..idx]
    } else {
        rest
    };

    let (host, port_str) = if host_port.starts_with('[') {
        let end_bracket = host_port.find(']')?;
        let h = &host_port[..=end_bracket];
        let tail = &host_port[end_bracket + 1..];
        (h, tail.strip_prefix(':'))
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        (h, Some(p))
    } else {
        (host_port, None)
    };

    let host = host.trim().to_string();
    if host.is_empty() {
        return None;
    }
    let port = if let Some(p_str) = port_str {
        p_str.trim().parse::<u16>().ok()?
    } else if tls {
        443
    } else {
        8080
    };

    Some((host, port, tls))
}

/// Resolve a WebSocket URL given an optional URL string, host, port, TLS setting, and default path.
pub fn resolve_ws_url(
    url: Option<&str>,
    host: &str,
    port: u16,
    tls: bool,
    default_path: &str,
) -> String {
    let target_path = if default_path.starts_with('/') {
        default_path.to_string()
    } else {
        format!("/{default_path}")
    };

    if let Some(u) = url {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            // Normalize http/https schemes to ws/wss
            let (scheme, rest) = if let Some(stripped) = trimmed.strip_prefix("http://") {
                ("ws://", stripped)
            } else if let Some(stripped) = trimmed.strip_prefix("https://") {
                ("wss://", stripped)
            } else if let Some(stripped) = trimmed.strip_prefix("ws://") {
                ("ws://", stripped)
            } else if let Some(stripped) = trimmed.strip_prefix("wss://") {
                ("wss://", stripped)
            } else {
                let default_scheme = if tls { "wss://" } else { "ws://" };
                (default_scheme, trimmed)
            };

            // Check if rest contains a path
            if let Some(idx) = rest.find('/') {
                let host_port = &rest[..idx];
                let path = rest[idx..].trim_end_matches('/');
                if path.is_empty() || path == "/ws/spade" || path == "/ws/rpc" || path == "/ws/play"
                {
                    return format!("{scheme}{host_port}{target_path}");
                }
                return format!("{scheme}{host_port}{path}");
            } else {
                return format!("{scheme}{rest}{target_path}");
            }
        }
    }

    let scheme = if tls { "wss" } else { "ws" };
    format!("{scheme}://{host}:{port}{target_path}")
}

impl SpadeNetworkClient {
    pub fn connect(
        url: Option<&str>,
        host: &str,
        port: u16,
        tls: bool,
        api_key: Option<String>,
    ) -> Self {
        let spade_url = resolve_ws_url(url, host, port, tls, "/ws/spade");
        let rpc_url = resolve_ws_url(url, host, port, tls, "/ws/rpc");
        Self::connect_urls(spade_url, rpc_url, api_key)
    }

    pub fn connect_url(url_str: String, api_key: Option<String>) -> Self {
        let rpc_url = resolve_ws_url(Some(&url_str), "", 0, false, "/ws/rpc");
        Self::connect_urls(url_str, rpc_url, api_key)
    }

    pub fn connect_urls(url_str: String, rpc_url_str: String, api_key: Option<String>) -> Self {
        let status = Arc::new(std::sync::Mutex::new(ConnectionStatus::Connecting));
        let ping_ms = Arc::new(std::sync::Mutex::new(0));
        let last_reason = Arc::new(std::sync::Mutex::new(None));
        let (telemetry_tx, telemetry_rx) = mpsc::unbounded_channel();
        let (log_tx, log_rx) = mpsc::unbounded_channel();
        let (client_log_tx, client_log_rx) = mpsc::unbounded_channel();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<SpadeControlCommand>();
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let rpc = Arc::new(std::sync::RwLock::new(None));

        let status_clone = status.clone();
        let ping_clone = ping_ms.clone();
        let reason_clone = last_reason.clone();
        let shutdown_clone = shutdown_flag.clone();
        let rpc_clone = rpc.clone();
        let client_log_tx_clone = client_log_tx.clone();

        let task_handle = tokio::spawn(async move {
            let mut attempt: u64 = 0;
            loop {
                if shutdown_clone.load(Ordering::Relaxed) {
                    break;
                }

                *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                    ConnectionStatus::Connecting;
                let _ = client_log_tx_clone.send(format!("[NETWORK] Connecting to {url_str}..."));
                *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) = None;

                let mut request = match url_str.clone().into_client_request() {
                    Ok(req) => req,
                    Err(e) => {
                        let reason = format!("invalid WebSocket URL: {e}");
                        *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(reason.clone());
                        let _ = client_log_tx_clone.send(format!(
                            "[NETWORK ERROR] Invalid WebSocket URL '{url_str}': {e}"
                        ));
                        *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                            ConnectionStatus::Disconnected;
                        *rpc_clone.write().unwrap_or_else(|e| e.into_inner()) = None;
                        attempt = attempt.saturating_add(1);
                        let backoff_secs = std::cmp::min(1u64 << attempt.min(5), 30);
                        tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                        continue;
                    }
                };

                if let Some(ref key) = api_key {
                    if let Ok(value) = http::HeaderValue::from_str(&format!("Bearer {key}")) {
                        request
                            .headers_mut()
                            .insert(http::header::AUTHORIZATION, value);
                    }
                }

                // Connect to JSON-RPC first; do not open /ws/spade telemetry if RPC failed.
                let rpc_res =
                    oxide_ws_rpc::RpcClient::connect(&rpc_url_str, api_key.as_deref()).await;
                let rpc_connected = match rpc_res {
                    Ok(rpc_client) => {
                        *rpc_clone.write().unwrap_or_else(|e| e.into_inner()) =
                            Some(Arc::new(rpc_client));
                        let _ = client_log_tx_clone
                            .send(format!("[NETWORK] JSON-RPC connected: {rpc_url_str}"));
                        true
                    }
                    Err(e) => {
                        *rpc_clone.write().unwrap_or_else(|e| e.into_inner()) = None;
                        let _ = client_log_tx_clone.send(format!(
                            "[NETWORK ERROR] JSON-RPC connection failed ({rpc_url_str}): {e}"
                        ));
                        false
                    }
                };

                if !rpc_connected {
                    let reason = "RPC connection failed".to_string();
                    *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                        ConnectionStatus::Disconnected;
                    *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason.clone());
                    let _ = client_log_tx_clone.send(format!(
                        "[NETWORK ERROR] Skipping telemetry connect for {url_str}: {reason}"
                    ));
                } else {
                    let ws_res: Result<_, String> =
                        match tokio::time::timeout(Duration::from_secs(10), connect_async(request))
                            .await
                        {
                            Ok(Ok(ok)) => Ok(ok),
                            Ok(Err(e)) => Err(format!("telemetry connection failed: {e}")),
                            Err(_) => Err("telemetry handshake timed out after 10s".to_string()),
                        };
                    match ws_res {
                        Ok((ws_stream, _)) => {
                            attempt = 0;
                            // Drop any stale commands queued while disconnected.
                            while cmd_rx.try_recv().is_ok() {}
                            *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                                ConnectionStatus::Connected;
                            *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) = None;
                            let _ = client_log_tx_clone.send(format!(
                                "[NETWORK] Telemetry stream connected: {url_str} (RPC and telemetry active)"
                            ));
                            let (mut write, mut read) = ws_stream.split();
                            let mut last_ping_sent: Option<Instant> = None;
                            let mut ping_interval = tokio::time::interval(Duration::from_secs(3));
                            let drop_reason: &str;

                            loop {
                                tokio::select! {
                                    _ = ping_interval.tick() => {
                                        let rpc_alive = rpc_clone
                                            .read()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .as_ref()
                                            .map(|c| c.is_connected())
                                            .unwrap_or(false);
                                        if !rpc_alive {
                                            drop_reason = "RPC connection lost";
                                            let _ = client_log_tx_clone.send(
                                                "[NETWORK ERROR] JSON-RPC connection lost. Auto-reconnecting...".into(),
                                            );
                                            break;
                                        }

                                        if let Some(sent) = last_ping_sent {
                                            if sent.elapsed() > Duration::from_secs(6) {
                                                drop_reason = "telemetry ping timeout";
                                                let _ = client_log_tx_clone.send(
                                                    "[NETWORK ERROR] Telemetry ping timed out (>6s). Auto-reconnecting...".into(),
                                                );
                                                break;
                                            }
                                        } else {
                                            let ping_cmd = serde_json::to_string(&SpadeControlCommand::Ping).unwrap_or_default();
                                            last_ping_sent = Some(Instant::now());
                                            if write.send(Message::Text(ping_cmd.into())).await.is_err() {
                                                drop_reason = "telemetry send failed";
                                                break;
                                            }
                                        }
                                    }
                                    Some(cmd) = cmd_rx.recv() => {
                                        if let Ok(json_str) = serde_json::to_string(&cmd) {
                                            if write.send(Message::Text(json_str.into())).await.is_err() {
                                                drop_reason = "telemetry send failed";
                                                break;
                                            }
                                        }
                                    }
                                    msg = read.next() => {
                                        match msg {
                                            Some(Ok(Message::Text(txt))) => {
                                                if txt.trim() == "pong" {
                                                    if let Some(sent) = last_ping_sent.take() {
                                                        let elapsed = sent.elapsed().as_millis() as u64;
                                                        *ping_clone.lock().unwrap_or_else(|e| e.into_inner()) = elapsed;
                                                    }
                                                    continue;
                                                }

                                                if let Ok(telemetry) = serde_json::from_str::<SpadeTelemetry>(&txt) {
                                                    for log_line in &telemetry.logs {
                                                        let _ = log_tx.send(log_line.clone());
                                                    }
                                                    let _ = telemetry_tx.send(telemetry);
                                                } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                                                    if let Some(log_msg) = val.get("log").and_then(|l| l.as_str()) {
                                                        let _ = log_tx.send(log_msg.to_string());
                                                    }
                                                }
                                            }
                                            Some(Ok(Message::Ping(data))) => {
                                                if write.send(Message::Pong(data)).await.is_err() {
                                                    drop_reason = "telemetry send failed";
                                                    break;
                                                }
                                            }
                                            Some(Ok(Message::Close(_))) => {
                                                drop_reason = "closed by server";
                                                break;
                                            }
                                            None => {
                                                drop_reason = "telemetry stream ended";
                                                break;
                                            }
                                            Some(Err(e)) => {
                                                drop_reason = "telemetry read error";
                                                let _ = client_log_tx_clone.send(format!(
                                                    "[NETWORK ERROR] Telemetry read error: {e}"
                                                ));
                                                break;
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }

                            *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                                ConnectionStatus::Disconnected;
                            *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(drop_reason.to_string());
                            if let Some(rpc) =
                                rpc_clone.write().unwrap_or_else(|e| e.into_inner()).take()
                            {
                                rpc.close();
                            }
                            let _ = client_log_tx_clone.send(format!(
                                "[NETWORK] Connection lost to {url_str}: {drop_reason}. Auto-reconnecting..."
                            ));
                        }
                        Err(reason) => {
                            *status_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                                ConnectionStatus::Disconnected;
                            *reason_clone.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(reason.clone());
                            if let Some(rpc) =
                                rpc_clone.write().unwrap_or_else(|e| e.into_inner()).take()
                            {
                                rpc.close();
                            }
                            let _ = client_log_tx_clone.send(format!(
                                "[NETWORK ERROR] Failed to establish connection to {url_str}: {reason}"
                            ));
                        }
                    }
                }

                attempt = attempt.saturating_add(1);
                let base_secs = std::cmp::min(1u64 << attempt.min(5), 30);
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos())
                    .unwrap_or(0);
                let jitter_ms = base_secs * 1000 * (nanos as u64 % 21) / 100;
                let backoff_ms = base_secs * 1000 + jitter_ms;
                let _ = client_log_tx_clone.send(format!(
                    "[NETWORK] Reconnecting in {:.1}s (attempt {})...",
                    backoff_ms as f64 / 1000.0,
                    attempt.max(1)
                ));
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
            }
        });

        Self {
            status,
            ping_ms,
            last_reason,
            telemetry_rx,
            log_rx,
            client_log_rx,
            cmd_tx,
            shutdown_flag,
            task_abort: task_handle.abort_handle(),
            rpc,
        }
    }

    #[doc(hidden)]
    pub fn mock_connected(ping_ms: u64) -> Self {
        let (_telemetry_tx, telemetry_rx) = mpsc::unbounded_channel();
        let (_log_tx, log_rx) = mpsc::unbounded_channel();
        let (_client_log_tx, client_log_rx) = mpsc::unbounded_channel();
        let (cmd_tx, _cmd_rx) = mpsc::unbounded_channel();
        let task_handle = tokio::spawn(std::future::pending::<()>());
        Self {
            status: Arc::new(std::sync::Mutex::new(ConnectionStatus::Connected)),
            ping_ms: Arc::new(std::sync::Mutex::new(ping_ms)),
            last_reason: Arc::new(std::sync::Mutex::new(None)),
            telemetry_rx,
            log_rx,
            client_log_rx,
            cmd_tx,
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            task_abort: task_handle.abort_handle(),
            rpc: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    pub fn status(&self) -> ConnectionStatus {
        *self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn ping_ms(&self) -> u64 {
        *self.ping_ms.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Most recent disconnect/failure reason, if any.
    pub fn drop_reason(&self) -> Option<String> {
        self.last_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn poll_telemetry(&mut self) -> Option<SpadeTelemetry> {
        self.telemetry_rx.try_recv().ok()
    }

    pub fn poll_log(&mut self) -> Option<String> {
        self.log_rx.try_recv().ok()
    }

    pub fn poll_client_log(&mut self) -> Option<String> {
        self.client_log_rx.try_recv().ok()
    }

    pub fn rpc(&self) -> Option<Arc<oxide_ws_rpc::RpcClient>> {
        self.rpc.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn send_command(&self, cmd: SpadeControlCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

impl Drop for SpadeNetworkClient {
    fn drop(&mut self) {
        self.shutdown_flag.store(true, Ordering::Relaxed);
        self.task_abort.abort();
        if let Some(rpc) = self.rpc.write().unwrap_or_else(|e| e.into_inner()).take() {
            rpc.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_ws_url_defaults() {
        let url = resolve_ws_url(None, "127.0.0.1", 8080, false, "/ws/spade");
        assert_eq!(url, "ws://127.0.0.1:8080/ws/spade");

        let tls_url = resolve_ws_url(None, "mud.example.com", 443, true, "/ws/spade");
        assert_eq!(tls_url, "wss://mud.example.com:443/ws/spade");
    }

    #[test]
    fn test_resolve_ws_url_custom_schemes() {
        let u1 = resolve_ws_url(
            Some("http://127.0.0.1:8080"),
            "localhost",
            4000,
            false,
            "/ws/spade",
        );
        assert_eq!(u1, "ws://127.0.0.1:8080/ws/spade");

        let u2 = resolve_ws_url(
            Some("https://game.io:8080/custom/ws"),
            "localhost",
            4000,
            false,
            "/ws/spade",
        );
        assert_eq!(u2, "wss://game.io:8080/custom/ws");

        let u3 = resolve_ws_url(
            Some("wss://secure.io:4000"),
            "localhost",
            4000,
            false,
            "/ws/spade",
        );
        assert_eq!(u3, "wss://secure.io:4000/ws/spade");

        let u4 = resolve_ws_url(
            Some("192.168.1.50:9000"),
            "localhost",
            4000,
            true,
            "/ws/spade",
        );
        assert_eq!(u4, "wss://192.168.1.50:9000/ws/spade");

        let u5 = resolve_ws_url(
            Some("ws://127.0.0.1:8080/ws/spade"),
            "localhost",
            4000,
            false,
            "/ws/rpc",
        );
        assert_eq!(u5, "ws://127.0.0.1:8080/ws/rpc");

        let u6 = resolve_ws_url(
            Some("wss://127.0.0.1:8080/ws/rpc"),
            "localhost",
            4000,
            false,
            "/ws/play",
        );
        assert_eq!(u6, "wss://127.0.0.1:8080/ws/play");
    }

    #[test]
    fn test_spade_control_command_serialization() {
        let cmd = SpadeControlCommand::Gecho {
            message: "Hello world".into(),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(
            json,
            r#"{"action":"Gecho","payload":{"message":"Hello world"}}"#
        );

        let ping = SpadeControlCommand::Ping;
        let ping_json = serde_json::to_string(&ping).unwrap();
        assert_eq!(ping_json, r#"{"action":"Ping"}"#);
    }

    #[test]
    fn test_parse_host_port_from_url() {
        assert_eq!(
            parse_host_port_from_url("ws://127.0.0.1:8080/ws/spade"),
            Some(("127.0.0.1".into(), 8080, false))
        );
        assert_eq!(
            parse_host_port_from_url("wss://mud.oxide.org:9000/ws/rpc"),
            Some(("mud.oxide.org".into(), 9000, true))
        );
        assert_eq!(
            parse_host_port_from_url("https://secure.example.com"),
            Some(("secure.example.com".into(), 443, true))
        );
        assert_eq!(
            parse_host_port_from_url("192.168.1.1:4000"),
            Some(("192.168.1.1".into(), 4000, false))
        );
        assert_eq!(
            parse_host_port_from_url("ws://[::1]:8080/ws/spade/"),
            Some(("[::1]".into(), 8080, false))
        );
        assert_eq!(
            resolve_ws_url(
                Some("ws://[::1]:8080/ws/spade/"),
                "localhost",
                4000,
                false,
                "/ws/rpc",
            ),
            "ws://[::1]:8080/ws/rpc"
        );
    }

    #[test]
    fn test_client_request_construction_with_auth() {
        let url = "ws://127.0.0.1:8080/ws/spade";
        let mut request = url.to_string().into_client_request().unwrap();
        let value = http::HeaderValue::from_str("Bearer secret-test-token").unwrap();
        request
            .headers_mut()
            .insert(http::header::AUTHORIZATION, value);

        assert_eq!(
            request
                .headers()
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer secret-test-token"
        );
        assert_eq!(
            request.headers().get("upgrade").unwrap().to_str().unwrap(),
            "websocket"
        );
    }
}
