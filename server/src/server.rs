use std::borrow::Cow;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify};

const LOGIN_READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_LOGIN_LINE_LENGTH: usize = 256;

use crate::cmd::{Command, CommandDispatch};
use crate::connection::{Connection, TelnetConnection};
use crate::game_loop::spawn_game_loop;
use crate::login::LoginFlow;
use crate::registry::ConnectionRegistry;
use crate::telnet::codec::TelnetReader;
use crate::telnet::INITIAL_NEGOTIATION;
use oxide_core::templates::TemplateRegistry;
use oxide_core::{
    Alignment, Attributes, DbId, Description, Entity, Equipment, Experience, Health, Inventory,
    LearnedSkills, Level, Name, Player, Position, PracticePoints, RoomKey, Wallet, World,
};

static SERVER_START: OnceLock<Instant> = OnceLock::new();
static LAST_PULSE_DRIFT_TENTHS_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
static PEAK_PULSE_DRIFT_TENTHS_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
static PEAK_MEMORY_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PEAK_CPU_TENTHS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PEAK_PLAYERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LOGINS_SINCE_BOOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static COMMANDS_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PENDING_RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MOTD: OnceLock<std::sync::RwLock<Option<String>>> = OnceLock::new();
static BANNER: OnceLock<std::sync::RwLock<Option<String>>> = OnceLock::new();
pub(crate) static DB: OnceLock<Arc<Mutex<oxide_data::Database>>> = OnceLock::new();
pub(crate) static TEMPLATES: OnceLock<std::sync::RwLock<Arc<TemplateRegistry>>> = OnceLock::new();
#[cfg(test)]
pub(crate) static TEMPLATE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub(crate) static WORLD: OnceLock<Arc<Mutex<World>>> = OnceLock::new();
pub(crate) static REGISTRY: OnceLock<Arc<Mutex<ConnectionRegistry>>> = OnceLock::new();
static COMMANDS: OnceLock<Arc<CommandDispatch>> = OnceLock::new();
static CONTENT_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();

pub type EntitySpawnedCb =
    dyn Fn(&mut World, &mut dyn Connection, &ConnectionRegistry) + Send + Sync;

const MAX_PLAYING_LINE_LENGTH: usize = 4096;

enum BoundedRead {
    Eof,
    Ok,
    TooLong { saw_newline: bool },
}

/// Read a single `\n`-terminated line up to `max_bytes` without unbounded allocation.
async fn read_line_bounded<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    raw_buf: &mut Vec<u8>,
    line: &mut String,
    max_bytes: usize,
) -> std::io::Result<BoundedRead> {
    raw_buf.clear();
    line.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if raw_buf.is_empty() {
                return Ok(BoundedRead::Eof);
            }
            *line = String::from_utf8_lossy(raw_buf).into_owned();
            return Ok(BoundedRead::Ok);
        }
        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            let take = newline_pos + 1;
            if raw_buf.len() + take > max_bytes {
                reader.consume(take);
                return Ok(BoundedRead::TooLong { saw_newline: true });
            }
            raw_buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            *line = String::from_utf8_lossy(raw_buf).into_owned();
            return Ok(BoundedRead::Ok);
        }
        let avail_len = available.len();
        if raw_buf.len() + avail_len > max_bytes {
            reader.consume(avail_len);
            return Ok(BoundedRead::TooLong { saw_newline: false });
        }
        raw_buf.extend_from_slice(available);
        reader.consume(avail_len);
    }
}

struct ConnectionContext {
    world: Arc<Mutex<World>>,
    registry: Arc<Mutex<ConnectionRegistry>>,
    commands: Arc<CommandDispatch>,
    db: Option<Arc<Mutex<oxide_data::Database>>>,
    templates: Option<Arc<TemplateRegistry>>,
    on_entity_spawned: Option<Arc<EntitySpawnedCb>>,
}

fn encode_connection_id(ip: std::net::IpAddr, index: u8) -> String {
    let ip_u32 = match ip {
        std::net::IpAddr::V4(v4) => u32::from(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                u32::from(v4)
            } else {
                let octets = v6.octets();
                let w0 = u32::from_be_bytes([octets[0], octets[1], octets[2], octets[3]]);
                let w1 = u32::from_be_bytes([octets[4], octets[5], octets[6], octets[7]]);
                let w2 = u32::from_be_bytes([octets[8], octets[9], octets[10], octets[11]]);
                let w3 = u32::from_be_bytes([octets[12], octets[13], octets[14], octets[15]]);
                w0 ^ w1 ^ w2 ^ w3
            }
        }
    };
    let val = ((index as u64) << 32) | (ip_u32 as u64);

    // Base62 encoding
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut s = String::with_capacity(7);
    let mut temp = val;
    for _ in 0..7 {
        let rem = (temp % 62) as usize;
        s.push(CHARS[rem] as char);
        temp /= 62;
    }
    s.chars().rev().collect()
}

#[cfg(test)]
fn decode_connection_id(s: &str) -> Option<(std::net::IpAddr, u8)> {
    if s.len() != 7 {
        return None;
    }
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut val = 0u64;
    for c in s.chars() {
        let digit = CHARS.iter().position(|&x| x == c as u8)? as u64;
        val = val.checked_mul(62)?.checked_add(digit)?;
    }
    let index = (val >> 32) as u8;
    let ip_u32 = (val & 0xFFFF_FFFF) as u32;
    Some((
        std::net::IpAddr::V4(std::net::Ipv4Addr::from(ip_u32)),
        index,
    ))
}

pub struct Server {
    bind_addr: String,
    world: Arc<Mutex<World>>,
    registry: Arc<Mutex<ConnectionRegistry>>,
    commands: CommandDispatch,
    db: Option<Arc<Mutex<oxide_data::Database>>>,
    templates: Option<Arc<TemplateRegistry>>,
    content_path: Option<std::path::PathBuf>,
    shutdown_complete: Arc<Notify>,
    on_entity_spawned: Option<Arc<EntitySpawnedCb>>,
}

pub fn spawn_hot_reload_processor(
    content_path: std::path::PathBuf,
) -> tokio::sync::mpsc::Sender<std::path::PathBuf> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<std::path::PathBuf>(100);
    let watcher_content_path = content_path;
    tokio::spawn(async move {
        loop {
            // Wait for an event
            let first_path = match rx.recv().await {
                Some(p) => p,
                None => break,
            };
            // Wait 100ms for more events to bundle/debounce
            tokio::time::sleep(Duration::from_millis(100)).await;
            // Drain the channel
            let mut has_scripts_change = false;
            let mut has_templates_change = false;
            let mut motd_changed_path: Option<std::path::PathBuf> = None;
            let mut banner_changed_path: Option<std::path::PathBuf> = None;
            let mut scripts_changed_files: std::collections::HashSet<String> =
                std::collections::HashSet::new();

            let mut process_path = |path: std::path::PathBuf| {
                // Staging overlay changes are never auto-reloaded into live TEMPLATES.
                if path
                    .components()
                    .any(|c| c.as_os_str() == std::ffi::OsStr::new(".staging"))
                {
                    return;
                }
                if let Some(path_str) = path.to_str() {
                    if path_str.contains("/scripts/") {
                        has_scripts_change = true;
                        if let Ok(rel) = path.strip_prefix(watcher_content_path.join("scripts")) {
                            if let Some(rel_str) = rel.to_str() {
                                scripts_changed_files.insert(rel_str.to_string());
                            }
                        }
                    } else if path.file_name().is_some_and(|name| name == "motd.txt") {
                        motd_changed_path = Some(path);
                    } else if path.file_name().is_some_and(|name| name == "banner.txt") {
                        banner_changed_path = Some(path);
                    } else {
                        has_templates_change = true;
                    }
                }
            };

            process_path(first_path);

            while let Ok(path) = rx.try_recv() {
                process_path(path);
            }

            if has_scripts_change {
                if let Some(bridge) = oxide_core::scripting::get_scripting_bridge() {
                    for rel_file in scripts_changed_files {
                        if let Err(e) = bridge.reload_script(&rel_file) {
                            tracing::error!("Failed to reload script {}: {}", rel_file, e);
                        } else {
                            tracing::info!("Script hot-reloaded successfully: {}", rel_file);
                        }
                    }
                }
            }

            if let Some(path) = motd_changed_path {
                crate::server::load_motd(Some(&path));
                tracing::info!("Hot-reloaded MOTD");
            }

            if let Some(path) = banner_changed_path {
                crate::server::load_banner(Some(&path));
                tracing::info!("Hot-reloaded welcome banner");
            }

            if has_templates_change {
                tracing::info!(
                    "Local content template modified on disk; restart the server to apply local template edits."
                );
            }
        }
    });
    tx
}

impl Server {
    pub fn new(bind_addr: impl Into<String>, world: World) -> Self {
        Server {
            bind_addr: bind_addr.into(),
            world: Arc::new(Mutex::new(world)),
            registry: Arc::new(Mutex::new(ConnectionRegistry::new())),
            commands: CommandDispatch::new(),
            db: None,
            templates: None,
            content_path: None,
            shutdown_complete: Arc::new(Notify::new()),
            on_entity_spawned: None,
        }
    }

    pub fn with_on_entity_spawned(
        mut self,
        cb: impl Fn(&mut World, &mut dyn Connection, &ConnectionRegistry) + Send + Sync + 'static,
    ) -> Self {
        self.on_entity_spawned = Some(Arc::new(cb));
        self
    }

    pub fn with_database(mut self, db: oxide_data::Database) -> Self {
        let db = Arc::new(Mutex::new(db));
        let _ = DB.set(db.clone());
        self.db = Some(db);
        self
    }

    pub fn with_content_path(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.content_path = Some(path.into());
        self
    }

    pub fn with_templates(mut self, templates: TemplateRegistry) -> Self {
        let templates = Arc::new(templates);
        if let Some(lock) = TEMPLATES.get() {
            let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
            *guard = templates.clone();
        } else {
            let _ = TEMPLATES.set(std::sync::RwLock::new(templates.clone()));
        }
        oxide_core::templates::register_global_templates(templates.clone());
        self.templates = Some(templates);
        self
    }

    pub fn register_command(&mut self, command: Command) {
        self.commands.register(command);
    }

    pub async fn run(
        self,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind(&self.bind_addr).await?;
        tracing::info!("Server listening on {}", self.bind_addr);

        let world = self.world;
        let registry = self.registry;
        let commands = Arc::new(self.commands);
        let _ = COMMANDS.set(commands.clone());
        let db = self.db;
        let templates = self.templates;
        let shutdown_complete = self.shutdown_complete;

        // Set statics for console access
        let _ = WORLD.set(world.clone());
        let _ = REGISTRY.set(registry.clone());

        // Initialize or load world time
        {
            let mut w = world.lock().await;
            let time_config = crate::config::get().time.clone();
            if let Some(ref db_mutex) = db {
                let db_guard = db_mutex.lock().await;
                crate::persistence::load_or_init_world_time(&mut w, Some(&db_guard), &time_config);
            } else {
                crate::persistence::load_or_init_world_time(&mut w, None, &time_config);
            }
        }

        // Spawn the game loop for combat/AI/corpse pulses
        let server_shutdown_rx = shutdown.clone();
        spawn_game_loop(
            world.clone(),
            db.clone(),
            registry.clone(),
            server_shutdown_rx,
        );

        // Start the hot-reload file watcher if content_path is set
        if let Some(content_path) = self.content_path {
            crate::set_content_path(content_path.clone());
            let tx = spawn_hot_reload_processor(content_path.clone());

            // Start the notify watcher
            let watcher_path = content_path;
            std::thread::spawn(move || {
                use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};

                let event_handler = move |res: Result<notify::Event, notify::Error>| {
                    if let Ok(event) = res {
                        for path in event.paths {
                            if path
                                .extension()
                                .is_some_and(|ext| ext == "toml" || ext == "rhai" || ext == "txt")
                            {
                                let _ = tx.blocking_send(path);
                            }
                        }
                    }
                };

                if let Ok(mut watcher) = RecommendedWatcher::new(event_handler, Config::default()) {
                    if let Err(e) = watcher.watch(&watcher_path, RecursiveMode::Recursive) {
                        tracing::error!(
                            "Failed to start RecommendedWatcher on {:?}: {}",
                            watcher_path,
                            e
                        );
                    } else {
                        loop {
                            std::thread::sleep(Duration::from_secs(3600));
                        }
                    }
                }
            });
        }

        // Spawn the REST API server if enabled
        let api_config = crate::config::get().api.clone();
        let api_shutdown_rx = shutdown.clone();
        tokio::spawn(async move {
            if api_config.enabled {
                if let Err(e) = crate::api::start_api_server(api_config, api_shutdown_rx).await {
                    tracing::error!("REST API server error: {e}");
                }
            }
        });

        let ip_counts: Arc<
            std::sync::Mutex<std::collections::HashMap<std::net::IpAddr, (u32, u8)>>,
        > = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));

        loop {
            tokio::select! {
                biased;
                _ = shutdown.changed() => {
                    tracing::info!("Shutdown signal received");
                    let final_msg = crate::shutdown::final_shutdown_message();
                    console_broadcast(final_msg).await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    break;
                }
                accept = listener.accept() => {
                    let (stream, addr) = accept?;
                    let ip = addr.ip();
                    let index = {
                        let mut counts = ip_counts.lock().unwrap_or_else(|e| e.into_inner());
                        let entry = counts.entry(ip).or_insert((0, 0));
                        entry.0 = entry.0.saturating_add(1);
                        let idx = entry.1;
                        entry.1 = entry.1.wrapping_add(1);
                        idx
                    };

                    let conn_id = encode_connection_id(ip, index);
                    tracing::info!("New connection ({conn_id}) from {addr}");

                    let world = world.clone();
                    let registry = registry.clone();
                    let commands = commands.clone();
                    let db = db.clone();

                    let templates = templates.clone();
                    let on_entity_spawned = self.on_entity_spawned.clone();
                    let ip_counts_task = Arc::clone(&ip_counts);
                    tokio::spawn(async move {
                        struct IpCountGuard {
                            ip: std::net::IpAddr,
                            counts: Arc<std::sync::Mutex<std::collections::HashMap<std::net::IpAddr, (u32, u8)>>>,
                        }
                        impl Drop for IpCountGuard {
                            fn drop(&mut self) {
                                let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
                                if let Some(entry) = counts.get_mut(&self.ip) {
                                    entry.0 = entry.0.saturating_sub(1);
                                    if entry.0 == 0 {
                                        counts.remove(&self.ip);
                                    }
                                }
                            }
                        }
                        let _ip_guard = IpCountGuard {
                            ip,
                            counts: ip_counts_task,
                        };
                        handle_connection(
                            conn_id,
                            stream,
                            ConnectionContext {
                                world,
                                registry,
                                commands,
                                db,
                                templates,
                                on_entity_spawned,
                            },
                        )
                        .await;
                    });
                }
            }
        }

        tracing::info!("All connections closed");

        if let Some(ref db) = db {
            let mut w = world.lock().await;
            let db_guard = db.lock().await;
            crate::persistence::save_online_players(&mut w, &db_guard, true);
            crate::persistence::save_world_time(&w, &db_guard);
            crate::persistence::save_weather_states(&w, &db_guard);
            tracing::info!("Online player state, world time, and weather states saved");
        }

        shutdown_complete.notify_one();

        Ok(())
    }

    pub async fn wait_shutdown(&self) {
        self.shutdown_complete.notified().await;
    }
}

fn handle_negotiation(conn: &mut TelnetConnection, neg: crate::telnet::codec::Negotiation) {
    use crate::telnet::codec::NegotiationAction;
    use crate::telnet::constants;

    match neg.action {
        NegotiationAction::Will(constants::TERMINAL_TYPE) => {
            conn.send_raw(&[
                constants::IAC,
                constants::SB,
                constants::TERMINAL_TYPE,
                constants::TELQUAL_SEND,
                constants::IAC,
                constants::SE,
            ]);
        }
        NegotiationAction::Subneg(constants::TERMINAL_TYPE, params)
            if !params.is_empty() && params[0] == constants::TELQUAL_IS =>
        {
            if let Ok(term) = std::str::from_utf8(&params[1..]) {
                let term = term.trim().to_lowercase();
                conn.set_terminal_type(term);
            }
        }
        _ => {}
    }
}

/// Rewrite prefix-based communication shortcuts into command invocations.
///
fn apply_channel_shortcuts(input: &str) -> Cow<'_, str> {
    crate::cmd::apply_command_shortcuts(input)
}

async fn handle_connection(conn_id: String, stream: tokio::net::TcpStream, ctx: ConnectionContext) {
    let ConnectionContext {
        world,
        registry,
        commands,
        db,
        templates,
        on_entity_spawned,
    } = ctx;
    let (reader_half, mut writer_half) = stream.into_split();

    let (tx, mut output_rx) = tokio::sync::mpsc::unbounded_channel();
    let output_tx = tx.clone();
    let mut conn = TelnetConnection::new_with_tx(conn_id.clone(), tx);
    let mut login_flow = LoginFlow::new();
    let kick_notify = std::sync::Arc::new(tokio::sync::Notify::new());
    let kick_notify_writer = kick_notify.clone();
    let close_notify = std::sync::Arc::new(tokio::sync::Notify::new());
    let close_notify_writer = close_notify.clone();
    let cleanup_done = std::sync::Arc::new(tokio::sync::Notify::new());
    struct CleanupDoneGuard(std::sync::Arc<tokio::sync::Notify>);
    impl Drop for CleanupDoneGuard {
        fn drop(&mut self) {
            self.0.notify_waiters();
        }
    }
    let _cleanup_guard = CleanupDoneGuard(cleanup_done.clone());
    let mut authenticated_account_id: Option<i64> = None;

    let conn_id_clone = conn_id.clone();
    let output_handle = tokio::spawn(async move {
        let conn_id = conn_id_clone;
        if let Err(e) = writer_half.write_all(&INITIAL_NEGOTIATION).await {
            tracing::debug!("Connection ({conn_id}) write error: {e}");
            return;
        }
        let mut last_was_prompt = false;
        while let Some(mut bytes) = output_rx.recv().await {
            if bytes.starts_with(b"\x00\xFFPROMPT\x00") {
                if last_was_prompt {
                    if let Err(e) = writer_half.write_all(b"\r\n").await {
                        tracing::debug!("Connection ({conn_id}) write error: {e}");
                        break;
                    }
                }
                let prompt = bytes.split_off(9);
                if let Err(e) = writer_half.write_all(&prompt).await {
                    tracing::debug!("Connection ({conn_id}) write error: {e}");
                    break;
                }
                last_was_prompt = true;
            } else if bytes == b"\x00\xFFRESET\x00" {
                last_was_prompt = false;
            } else if bytes == b"\x00\xFFKICK\x00" {
                let _ = writer_half
                    .write_all(b"\r\nYou have been kicked from the server by an administrator.\r\n")
                    .await;
                let _ = tokio::time::timeout(Duration::from_millis(50), writer_half.flush()).await;
                let _ = writer_half.shutdown().await;
                kick_notify_writer.notify_one();
                break;
            } else if let Some(msg) = bytes.strip_prefix(b"\x00\xFFKICK:") {
                if !msg.is_empty() {
                    let _ = writer_half.write_all(b"\r\n").await;
                    let _ = writer_half.write_all(msg).await;
                    let _ = writer_half.write_all(b"\r\n").await;
                    let _ =
                        tokio::time::timeout(Duration::from_millis(50), writer_half.flush()).await;
                }
                let _ = writer_half.shutdown().await;
                kick_notify_writer.notify_one();
                break;
            } else if let Some(msg) = bytes.strip_prefix(b"\x00\xFFCLOSE:") {
                if !msg.is_empty() {
                    let _ = writer_half.write_all(b"\r\n").await;
                    let _ = writer_half.write_all(msg).await;
                    let _ = writer_half.write_all(b"\r\n").await;
                    let _ =
                        tokio::time::timeout(Duration::from_millis(50), writer_half.flush()).await;
                }
                let _ = writer_half.shutdown().await;
                close_notify_writer.notify_one();
                break;
            } else {
                if last_was_prompt {
                    if let Err(e) = writer_half.write_all(b"\r\n").await {
                        tracing::debug!("Connection ({conn_id}) write error: {e}");
                        break;
                    }
                    last_was_prompt = false;
                }
                if let Err(e) = writer_half.write_all(&bytes).await {
                    tracing::debug!("Connection ({conn_id}) write error: {e}");
                    break;
                }
            }
        }
    });

    // Show server banner + MOTD + stats, then prompt for login — all before read loop
    {
        let w = world.lock().await;
        let reg = registry.lock().await;
        send_server_greeting(&mut conn, &reg, &w);
    }
    let prompt_msgs = login_flow
        .show_state_prompt(db.as_deref(), templates.as_deref(), conn.screen_width())
        .await;
    for msg in &prompt_msgs {
        conn.send_line(msg);
    }

    let telnet_reader = TelnetReader::new(reader_half);
    let mut buf_reader = BufReader::new(telnet_reader);
    let mut raw_line = Vec::with_capacity(MAX_LOGIN_LINE_LENGTH + 2);
    let mut line = String::new();

    loop {
        line.clear();
        let is_login_state = !login_flow.state().is_playing();
        let is_pre_auth = login_flow.state().is_pre_auth();
        let mut line_too_long: Option<bool> = None;
        let mut timed_out_in_login = false;
        let read_result = tokio::select! {
            biased;
            _ = kick_notify.notified() => {
                tracing::info!("Connection ({conn_id}) kicked by administrator");
                conn.disconnect();
                break;
            }
            _ = close_notify.notified() => {
                tracing::info!("Connection ({conn_id}) closed internally (session replaced)");
                conn.disconnect();
                break;
            }
            res = async {
                if is_login_state {
                    let bounded_future = read_line_bounded(
                        &mut buf_reader,
                        &mut raw_line,
                        &mut line,
                        MAX_LOGIN_LINE_LENGTH + 2,
                    );
                    let res = if is_pre_auth {
                        match tokio::time::timeout(LOGIN_READ_TIMEOUT, bounded_future).await {
                            Ok(result) => result,
                            Err(_elapsed) => {
                                conn.send_line("\r\nTimed out waiting for input.");
                                tracing::info!(
                                    "Connection ({conn_id}) dropped: timed out waiting for input"
                                );
                                conn.disconnect();
                                timed_out_in_login = true;
                                return Ok(0);
                            }
                        }
                    } else {
                        bounded_future.await
                    };
                    match res {
                        Ok(BoundedRead::Eof) => Ok(0),
                        Ok(BoundedRead::Ok) => Ok(line.len()),
                        Ok(BoundedRead::TooLong { saw_newline }) => {
                            line_too_long = Some(saw_newline);
                            Ok(MAX_LOGIN_LINE_LENGTH + 1)
                        }
                        Err(e) => Err(e),
                    }
                } else {
                    match read_line_bounded(
                        &mut buf_reader,
                        &mut raw_line,
                        &mut line,
                        MAX_PLAYING_LINE_LENGTH + 2,
                    )
                    .await
                    {
                        Ok(BoundedRead::Eof) => Ok(0),
                        Ok(BoundedRead::Ok) => Ok(line.len()),
                        Ok(BoundedRead::TooLong { saw_newline }) => {
                            line_too_long = Some(saw_newline);
                            Ok(MAX_PLAYING_LINE_LENGTH + 1)
                        }
                        Err(e) => Err(e),
                    }
                }
            } => res,
        };
        if timed_out_in_login {
            break;
        }
        match read_result {
            Ok(0) => {
                tracing::info!("Connection ({conn_id}) closed");
                break;
            }
            Ok(_) => {
                let negotiations = buf_reader.get_mut().take_negotiations();
                if !negotiations.is_empty() {
                    let mut world_lock = None;
                    for neg in negotiations {
                        if let crate::telnet::codec::NegotiationAction::Subneg(opt, ref params) =
                            neg.action
                        {
                            if opt == crate::telnet::constants::NAWS && params.len() >= 4 {
                                let width = ((params[0] as u16) << 8) | (params[1] as u16);
                                conn.set_screen_width(width);
                                if let Some(entity) = conn.entity() {
                                    if world_lock.is_none() {
                                        world_lock = Some(world.lock().await);
                                    }
                                    if let Some(ref mut w) = world_lock {
                                        if let Ok(mut q) = w.query_one::<&mut Player>(entity) {
                                            if let Some(player) = q.get() {
                                                player.screen_width = width;
                                            }
                                        }
                                        let _ = w.insert(entity, (oxide_core::Dirty,));
                                    }
                                }
                            } else {
                                handle_negotiation(&mut conn, neg);
                            }
                        } else {
                            handle_negotiation(&mut conn, neg);
                        }
                    }
                    drop(world_lock);
                }

                let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                if is_login_state
                    && (line_too_long.is_some() || trimmed.len() > MAX_LOGIN_LINE_LENGTH)
                {
                    conn.send_line("\r\nInput too long.");
                    login_flow.strikes += 1;
                    let saw_newline = line_too_long.unwrap_or(true);
                    if !saw_newline || login_flow.strikes >= 3 {
                        conn.send_line("Too many failed attempts. Disconnecting.");
                        tracing::info!("Connection ({conn_id}) dropped: too many failed attempts (input too long)");
                        conn.disconnect();
                        break;
                    }
                    continue;
                }

                if !is_login_state
                    && (line_too_long.is_some() || trimmed.len() > MAX_PLAYING_LINE_LENGTH)
                {
                    let saw_newline = line_too_long.unwrap_or(true);
                    if !saw_newline {
                        conn.send_line("\r\nInput too long. Disconnecting.");
                        tracing::info!(
                            "Connection ({conn_id}) dropped: unbounded playing line exceeded {MAX_PLAYING_LINE_LENGTH} bytes"
                        );
                        conn.disconnect();
                        break;
                    }
                    conn.send_line("\r\nInput too long.");
                    continue;
                }

                if login_flow.state().is_playing() {
                    if let Some(tx) = conn.output_sender() {
                        let _ = tx.send(b"\x00\xFFRESET\x00".to_vec());
                    }
                    let rewritten = apply_channel_shortcuts(trimmed);
                    if conn.is_in_preview() {
                        if let Err(e) = crate::preview::execute_preview_command(
                            &commands, &mut conn, &rewritten,
                        ) {
                            conn.send_line(&format!("Error: {e}"));
                        }
                        if conn.is_disconnected() {
                            tracing::info!(
                                "Connection ({conn_id}) closed: command requested disconnect"
                            );
                            break;
                        }
                    } else {
                        let mut world_lock = world.lock().await;
                        let reg = registry.lock().await;
                        commands.execute(&mut world_lock, &mut conn, &rewritten, &reg);
                        crate::flush_pending_messages(&world_lock, &reg);
                        drop(reg);
                        if conn.is_disconnected() {
                            tracing::info!(
                                "Connection ({conn_id}) closed: command requested disconnect"
                            );
                            drop(world_lock);
                            break;
                        }
                        drop(world_lock);
                    }

                    // Lock order invariant: preview transitions acquire world -> registry -> PREVIEW;
                    // preview execution/reload never lock world or registry.
                    if let Some(action) = conn.take_preview_action() {
                        match action {
                            crate::PreviewAction::Enter => {
                                if let Some(content_dir) = get_content_path() {
                                    let res = {
                                        let mut world_lock = world.lock().await;
                                        let mut reg = registry.lock().await;
                                        crate::preview::enter_preview(
                                            &mut world_lock,
                                            &mut reg,
                                            &mut conn,
                                            &content_dir,
                                        )
                                    };
                                    match res {
                                        Ok(msg) => {
                                            conn.send_line(&msg);
                                            let _ = crate::preview::execute_preview_command(
                                                &commands, &mut conn, "look",
                                            );
                                        }
                                        Err(e) => conn.send_line(&format!("Error: {e}")),
                                    }
                                } else {
                                    conn.send_line(
                                        "Error: content path is not configured on this server.",
                                    );
                                }
                            }
                            crate::PreviewAction::Exit => {
                                let mut world_lock = world.lock().await;
                                let mut reg = registry.lock().await;
                                match crate::preview::exit_preview(
                                    &mut world_lock,
                                    &mut reg,
                                    &mut conn,
                                    true,
                                ) {
                                    Ok(msg) => {
                                        conn.send_line(&msg);
                                        commands.execute(&mut world_lock, &mut conn, "look", &reg);
                                        crate::flush_pending_messages(&world_lock, &reg);
                                    }
                                    Err(e) => conn.send_line(&format!("Error: {e}")),
                                }
                            }
                            crate::PreviewAction::Reload => {
                                if let Some(content_dir) = get_content_path() {
                                    match crate::preview::reload_preview(&mut conn, &content_dir) {
                                        Ok(msg) => {
                                            conn.send_line(&msg);
                                            let _ = crate::preview::execute_preview_command(
                                                &commands, &mut conn, "look",
                                            );
                                        }
                                        Err(e) => conn.send_line(&format!("Error: {e}")),
                                    }
                                } else {
                                    conn.send_line(
                                        "Error: content path is not configured on this server.",
                                    );
                                }
                            }
                        }
                    }

                    if !conn.is_in_preview() && !conn.is_disconnected() {
                        if let Some(entity) = conn.entity() {
                            let world_lock = world.lock().await;
                            let reg = registry.lock().await;
                            crate::prompt::send_player_prompt(&world_lock, entity, &reg);
                        }
                    }
                } else {
                    let db_clone = db.clone();

                    let msgs = login_flow
                        .handle_input(
                            trimmed,
                            db_clone.as_deref(),
                            templates.as_deref(),
                            &world,
                            &registry,
                        )
                        .await;

                    let echo = login_flow.take_echo();
                    if echo {
                        conn.set_echo(true);
                    } else {
                        conn.set_echo(false);
                    }

                    for msg in &msgs {
                        conn.send_line(msg);
                    }

                    if login_flow.take_entity_just_spawned() {
                        let mut w = world.lock().await;
                        let mut reg = registry.lock().await;
                        if let Some(entity) = login_flow.entity() {
                            conn.set_entity(entity);

                            let player_db_id = w
                                .query_one::<&DbId>(entity)
                                .ok()
                                .and_then(|mut q| q.get().copied())
                                .map(|d| d.0)
                                .unwrap_or(0);
                            let player_name = w
                                .query_one::<&Name>(entity)
                                .ok()
                                .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
                                .unwrap_or_default();
                            oxide_core::handle_player_login_group(
                                &mut w,
                                entity,
                                player_db_id,
                                &player_name,
                            );

                            if let Ok(mut q) = w.query_one::<&Player>(entity) {
                                if let Some(player) = q.get() {
                                    conn.set_screen_width(player.screen_width);
                                }
                            }
                            if let Ok(mut q) = w.query_one::<&oxide_core::AccessLevel>(entity) {
                                if let Some(&level) = q.get() {
                                    conn.set_access_level(level);
                                }
                            }
                            if let Some(tx) = conn.output_sender() {
                                reg.register(entity, tx);
                                reg.set_protocol(entity, conn.protocol_name());
                                record_player_login();
                                record_online_players(reg.player_count());
                            }

                            // Load or initialize channel preferences
                            let channel_prefs = if let Some(ref db) = db {
                                let db_guard = db.lock().await;
                                let conn_db = db_guard.conn();
                                match oxide_data::load_channel_prefs(conn_db, player_db_id) {
                                    Ok(Some(json)) => {
                                        serde_json::from_str(&json).unwrap_or_default()
                                    }
                                    _ => oxide_core::ChannelPrefs::default(),
                                }
                            } else {
                                oxide_core::ChannelPrefs::default()
                            };
                            let _ = w.insert(entity, (channel_prefs, oxide_core::Dirty));

                            // Load or initialize player aliases
                            let aliases = if let Some(ref db) = db {
                                let db_guard = db.lock().await;
                                let conn_db = db_guard.conn();
                                match oxide_data::load_player_aliases(conn_db, player_db_id) {
                                    Ok(Some(json)) => {
                                        serde_json::from_str(&json).unwrap_or_default()
                                    }
                                    _ => oxide_core::Aliases::default(),
                                }
                            } else {
                                oxide_core::Aliases::default()
                            };
                            let _ = w.insert(entity, (aliases, oxide_core::Dirty));
                        }
                        if let Some(ref cb) = on_entity_spawned {
                            cb(&mut w, &mut conn, &reg);
                        }
                        if let Some(entity) = login_flow.entity() {
                            let player_name = oxide_core::get_name(&w, entity)
                                .map(|n| n.0.clone())
                                .unwrap_or_else(|| "Unknown".to_string());
                            tracing::info!("Player '{player_name}' ({conn_id}) connected");
                            crate::prompt::send_player_prompt(&w, entity, &reg);
                        }
                    }

                    if login_flow.take_disconnect() {
                        tracing::info!(
                            "Connection ({conn_id}) dropped: login flow requested disconnect"
                        );
                        conn.disconnect();
                        break;
                    }

                    // Enforce single active session per account (new login closes old session).
                    if authenticated_account_id != login_flow.account_id {
                        if let Some(old_aid) = authenticated_account_id.take() {
                            let mut reg = registry.lock().await;
                            reg.remove_account_session(old_aid, &conn_id);
                        }
                        if let Some(new_aid) = login_flow.account_id {
                            let replaced = {
                                let mut reg = registry.lock().await;
                                reg.replace_account_session(
                                    new_aid,
                                    crate::registry::ActiveAccountSession {
                                        conn_id: conn_id.clone(),
                                        tx: output_tx.clone(),
                                        cleanup_done: cleanup_done.clone(),
                                    },
                                )
                            };
                            authenticated_account_id = Some(new_aid);
                            if let Some(old) = replaced {
                                let _ = old.tx.send(
                                    b"\x00\xFFCLOSE:Your account has been logged in from another location."
                                        .to_vec(),
                                );
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(3),
                                    old.cleanup_done.notified(),
                                )
                                .await;
                                conn.send_line("Your previous session was disconnected.");
                            }
                        }
                    }

                    let prompt_msgs = login_flow
                        .show_state_prompt(
                            db_clone.as_deref(),
                            templates.as_deref(),
                            conn.screen_width(),
                        )
                        .await;
                    for msg in &prompt_msgs {
                        conn.send_line(msg);
                    }
                }
            }
            Err(e) => {
                tracing::debug!("Connection ({conn_id}) read error: {e}");
                break;
            }
        }
    }

    // If the player disconnects while inside Builder Preview World, return their
    // connection back to their parked live entity before saving and despawning.
    if conn.is_in_preview() {
        let mut w = world.lock().await;
        let mut reg = registry.lock().await;
        let _ = crate::preview::exit_preview(&mut w, &mut reg, &mut conn, false);
    }

    // Player cleanup: save progress, broadcast departure, unregister, despawn
    if let Some(entity) = conn.entity() {
        // 1. Extract player data for saving
        let player_save_data = {
            let w = world.lock().await;
            if let Some(db_id) = w
                .query_one::<&DbId>(entity)
                .ok()
                .and_then(|mut q| q.get().copied())
            {
                let level = w
                    .query_one::<&Level>(entity)
                    .ok()
                    .and_then(|mut q| q.get().copied());
                let xp = w
                    .query_one::<&Experience>(entity)
                    .ok()
                    .and_then(|mut q| q.get().copied());
                let health = w
                    .query_one::<&Health>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let mana = w
                    .query_one::<&oxide_core::Mana>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let stamina = w
                    .query_one::<&oxide_core::Stamina>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let position = w
                    .query_one::<&Position>(entity)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room));
                let wallet = w
                    .query_one::<&Wallet>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let bank_account = w
                    .query_one::<&oxide_core::BankAccount>(entity)
                    .ok()
                    .and_then(|mut q| q.get().copied());
                let skills = w
                    .query_one::<&LearnedSkills>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let practice_points = w
                    .query_one::<&PracticePoints>(entity)
                    .ok()
                    .and_then(|mut q| q.get().copied());
                let player_comp = w
                    .query_one::<&Player>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let attrs = w
                    .query_one::<&Attributes>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let alignment = w
                    .query_one::<&Alignment>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());
                let description = w
                    .query_one::<&Description>(entity)
                    .ok()
                    .and_then(|mut q| q.get().cloned());

                let room_key = position.and_then(|room_entity| {
                    w.query_one::<&RoomKey>(room_entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|sk| sk.0.clone()))
                });

                let mut inventory_items = Vec::new();
                if let Ok(mut q) = w.query_one::<&Inventory>(entity) {
                    if let Some(inv) = q.get() {
                        for &item_entity in &inv.0 {
                            if let Ok(mut item_q) =
                                w.query_one::<(&oxide_core::Item, Option<&DbId>)>(item_entity)
                            {
                                if let Some((item, opt_db_id)) = item_q.get() {
                                    inventory_items
                                        .push((item.template_id.clone(), opt_db_id.map(|d| d.0)));
                                }
                            }
                        }
                    }
                }

                let mut equipment_items = Vec::new();
                if let Ok(mut q) = w.query_one::<&Equipment>(entity) {
                    if let Some(eq) = q.get() {
                        for &(slot, item_entity) in &eq.slots {
                            if let Ok(mut item_q) =
                                w.query_one::<(&oxide_core::Item, Option<&DbId>)>(item_entity)
                            {
                                if let Some((item, opt_db_id)) = item_q.get() {
                                    equipment_items.push((
                                        slot,
                                        item.template_id.clone(),
                                        opt_db_id.map(|d| d.0),
                                    ));
                                }
                            }
                        }
                    }
                }

                Some((
                    db_id,
                    level,
                    xp,
                    health,
                    mana,
                    stamina,
                    position,
                    room_key,
                    wallet,
                    bank_account,
                    skills,
                    practice_points,
                    player_comp,
                    attrs,
                    alignment,
                    description,
                    inventory_items,
                    equipment_items,
                ))
            } else {
                None
            }
        };

        // 2a. Extract channel prefs separately
        let channel_prefs_json: Option<String> = world
            .lock()
            .await
            .query_one::<&oxide_core::ChannelPrefs>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .and_then(|prefs| serde_json::to_string(&prefs).ok());

        // 2a2. Extract player aliases separately
        let aliases_json: Option<String> = world
            .lock()
            .await
            .query_one::<&oxide_core::Aliases>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .and_then(|aliases| serde_json::to_string(&aliases).ok());

        // 2b. Save player progress to DB while not holding world lock
        if let Some((
            db_id,
            level,
            xp,
            health,
            mana,
            stamina,
            _room_entity,
            room_key,
            wallet,
            bank_account,
            skills,
            practice_points,
            player_comp,
            attrs,
            alignment,
            description,
            inventory_items,
            equipment_items,
        )) = player_save_data
        {
            if let Some(ref db) = db {
                let db_guard = db.lock().await;
                let conn_db = db_guard.conn();

                // Save Level & XP
                if let Some(level) = level {
                    let _ = oxide_data::save_level_component(conn_db, db_id.0, level.0 as i64);
                    let xp_val = xp.map(|x| x.0).unwrap_or(0);
                    let _ = oxide_data::update_character_level(
                        conn_db,
                        db_id.0,
                        level.0.into(),
                        xp_val as i64,
                    );
                }
                if let Some(xp) = xp {
                    let _ = oxide_data::save_experience_component(conn_db, db_id.0, xp.0 as i64);
                }
                // Save Health
                if let Some(health) = health {
                    let _ = oxide_data::save_health_component(
                        conn_db,
                        db_id.0,
                        health.current,
                        health.max,
                    );
                }
                // Save Mana
                if let Some(mana) = mana {
                    let _ = oxide_data::save_mana_component(conn_db, db_id.0, mana.current as i32);
                }
                // Save Stamina
                if let Some(stamina) = stamina {
                    let _ = oxide_data::save_stamina_component(
                        conn_db,
                        db_id.0,
                        stamina.current as i32,
                    );
                }
                // Save Wallet
                if let Some(wallet) = wallet {
                    let _ = oxide_data::save_golds_component(
                        conn_db,
                        db_id.0,
                        wallet.copper as i64,
                        wallet.silver as i64,
                        wallet.gold as i64,
                        wallet.platinum as i64,
                    );
                }
                // Save BankAccount
                if let Some(bank_account) = bank_account {
                    let _ = oxide_data::save_bank_account_component(
                        conn_db,
                        db_id.0,
                        bank_account.0 as i64,
                    );
                }
                // Save LearnedSkills
                if let Some(skills) = skills {
                    if let Err(e) = oxide_data::save_skills(conn_db, db_id.0, &skills.skills) {
                        tracing::error!(
                            "Connection ({conn_id}) disconnect: failed to save skills for entity {}: {}",
                            db_id.0,
                            e
                        );
                    }
                }

                // Save PracticePoints
                if let Some(pp) = practice_points {
                    let _ = oxide_data::save_practice_points(conn_db, db_id.0, pp.0 as i64);
                }

                // Save Player component
                if let Some(ref player_comp) = player_comp {
                    if let Err(e) = oxide_data::save_player_component(
                        conn_db,
                        db_id.0,
                        player_comp.account_id,
                        player_comp.prompt.as_deref(),
                        player_comp.screen_width,
                    ) {
                        tracing::error!(
                            "Connection ({conn_id}) disconnect: failed to save player component for entity {}: {}",
                            db_id.0,
                            e
                        );
                    } else {
                        // Readback verify
                        match oxide_data::load_player_component(conn_db, db_id.0) {
                            Ok(Some((_, _, _))) => {
                                tracing::debug!(
                                    "Connection ({conn_id}) disconnect: player component readback verified for entity {}",
                                    db_id.0
                                );
                            }
                            Ok(None) => {
                                tracing::error!(
                                    "Connection ({conn_id}) disconnect: player component not found after save for entity {}",
                                    db_id.0
                                );
                            }
                            Err(e) => {
                                tracing::error!(
                                    "Connection ({conn_id}) disconnect: readback failed for entity {}: {}",
                                    db_id.0,
                                    e
                                );
                            }
                        }
                    }
                }
                // Save Attributes
                if let Some(attrs) = attrs {
                    let _ = oxide_data::save_attributes_component(
                        conn_db,
                        db_id.0,
                        &oxide_data::AttributesRow {
                            strength: attrs.strength,
                            dexterity: attrs.dexterity,
                            intelligence: attrs.intelligence,
                            wisdom: attrs.wisdom,
                            constitution: attrs.constitution,
                            charisma: attrs.charisma,
                        },
                    );
                }
                // Save Alignment
                if let Some(alignment) = alignment {
                    let _ = oxide_data::save_alignment_component(conn_db, db_id.0, &alignment.0);
                }
                // Save Description
                if let Some(description) = description {
                    let _ =
                        oxide_data::save_description_component(conn_db, db_id.0, &description.0);
                }
                // Save Position (room key)
                if let Some(ref key) = room_key {
                    let _ = oxide_data::update_character_current_room_key(conn_db, db_id.0, key);
                    let _ = oxide_data::update_character_last_seen(conn_db, db_id.0);
                }

                // Save Inventory
                let _ = oxide_data::delete_all_inventory(conn_db, db_id.0);
                for (slot_idx, (template_id, opt_db_id)) in inventory_items.into_iter().enumerate()
                {
                    let item_db_id = match opt_db_id {
                        Some(id) => id,
                        None => {
                            if let Ok(new_id) = oxide_data::insert_entity(conn_db, "item") {
                                new_id
                            } else {
                                continue;
                            }
                        }
                    };
                    let _ = oxide_data::save_item_component(conn_db, item_db_id, &template_id);
                    let _ = oxide_data::add_inventory_item(
                        conn_db,
                        db_id.0,
                        item_db_id,
                        slot_idx as i32,
                    );
                }

                // Save Equipment
                let _ = oxide_data::delete_all_equipment(conn_db, db_id.0);
                for (slot, template_id, opt_db_id) in equipment_items {
                    let item_db_id = match opt_db_id {
                        Some(id) => id,
                        None => {
                            if let Ok(new_id) = oxide_data::insert_entity(conn_db, "item") {
                                new_id
                            } else {
                                continue;
                            }
                        }
                    };
                    let _ = oxide_data::save_item_component(conn_db, item_db_id, &template_id);
                    let slot_str = format!("{:?}", slot).to_lowercase();
                    let _ =
                        oxide_data::save_equipment_slot(conn_db, db_id.0, &slot_str, item_db_id);
                }

                // Save ChannelPrefs
                if let Some(ref json) = channel_prefs_json {
                    let _ = oxide_data::save_channel_prefs(conn_db, db_id.0, json);
                }

                // Save player aliases
                if let Some(ref json) = aliases_json {
                    let _ = oxide_data::save_player_aliases(conn_db, db_id.0, json);
                }
            }
        }

        // 3. Lock world and registry again to remove connection and despawn
        {
            let mut w = world.lock().await;
            let mut reg = registry.lock().await;

            // Despawn inventory and equipment items
            let mut items_to_despawn = Vec::new();
            if let Ok(mut q) = w.query_one::<&Inventory>(entity) {
                if let Some(inv) = q.get() {
                    items_to_despawn.extend(inv.0.iter().copied());
                }
            }
            if let Ok(mut q) = w.query_one::<&Equipment>(entity) {
                if let Some(eq) = q.get() {
                    for &(_, item) in &eq.slots {
                        items_to_despawn.push(item);
                    }
                }
            }
            for item in items_to_despawn {
                let _ = w.despawn(item);
            }

            let name = w
                .query_one::<&Name>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or(Name::new("Someone"));

            let room = w
                .query_one::<&Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room));

            if let Some(room) = room {
                use oxide_core::format::{conventions, RichText, Segment};
                let mut msg = RichText::new();
                msg.push(conventions::player_name_segment(name.as_str()));
                msg.push(Segment::new(" has disconnected."));
                reg.broadcast_to_room(&w, room, &msg.render(true, true), Some(entity));
            }

            tracing::info!("Player '{}' ({conn_id}) disconnected", name);
            reg.unregister(entity);
            oxide_core::handle_player_disconnect_group(&mut w, entity);
            let _ = w.despawn(entity).inspect_err(|e| {
                tracing::warn!("Connection ({conn_id}) failed to despawn entity {entity:?}: {e}");
            });
        }
    }

    if let Some(aid) = authenticated_account_id {
        let mut reg = registry.lock().await;
        reg.remove_account_session(aid, &conn_id);
    }

    conn.disconnect();
    drop(conn);
    drop(output_tx);
    let _ = output_handle.await;
    tracing::info!("Connection ({conn_id}) closed");
}

// ---------------------------------------------------------------------------
// Server greeting — banner, uptime, player count
// ---------------------------------------------------------------------------

pub fn get_uptime_secs() -> u64 {
    SERVER_START.get_or_init(Instant::now).elapsed().as_secs()
}

pub fn record_pulse_drift_ms(drift_ms: f64) {
    let tenths = (drift_ms.max(0.0) * 10.0).round() as u64;
    LAST_PULSE_DRIFT_TENTHS_MS.store(tenths, std::sync::atomic::Ordering::Relaxed);
    PEAK_PULSE_DRIFT_TENTHS_MS.fetch_max(tenths, std::sync::atomic::Ordering::Relaxed);
}

pub fn get_pulse_drift_ms() -> f64 {
    LAST_PULSE_DRIFT_TENTHS_MS.load(std::sync::atomic::Ordering::Relaxed) as f64 / 10.0
}

pub fn get_peak_pulse_drift_ms() -> f64 {
    PEAK_PULSE_DRIFT_TENTHS_MS.load(std::sync::atomic::Ordering::Relaxed) as f64 / 10.0
}

pub fn record_memory_bytes(bytes: u64) -> u64 {
    let prev = PEAK_MEMORY_BYTES.fetch_max(bytes, std::sync::atomic::Ordering::Relaxed);
    prev.max(bytes)
}

pub fn record_cpu_pct(pct: f32) -> f32 {
    let tenths = (pct.max(0.0) * 10.0).round() as u64;
    let prev = PEAK_CPU_TENTHS.fetch_max(tenths, std::sync::atomic::Ordering::Relaxed);
    prev.max(tenths) as f32 / 10.0
}

pub fn record_online_players(count: usize) -> usize {
    let prev = PEAK_PLAYERS.fetch_max(count, std::sync::atomic::Ordering::Relaxed);
    prev.max(count)
}

pub fn record_player_login() {
    LOGINS_SINCE_BOOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn get_logins_since_boot() -> u64 {
    LOGINS_SINCE_BOOT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn record_player_command() {
    COMMANDS_TOTAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn get_commands_total() -> u64 {
    COMMANDS_TOTAL.load(std::sync::atomic::Ordering::Relaxed)
}

fn format_uptime() -> String {
    let total_secs = get_uptime_secs();
    let days = total_secs / 86400;
    let hours = (total_secs % 86400) / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    format!("Uptime: {days}d {hours}h {minutes}m {seconds}s")
}

fn send_server_greeting(conn: &mut dyn Connection, registry: &ConnectionRegistry, world: &World) {
    let ansi = conn.flags().has(crate::connection::ConnectionFlag::Ansi);
    let allow_blink = conn.flags().has(crate::connection::ConnectionFlag::Blink);

    if let Some(banner) = get_banner() {
        conn.send_line("");
        let rich = oxide_core::format::parse_tags(&banner);
        for line in rich.render(ansi, allow_blink).lines() {
            conn.send_line(line);
        }
        conn.send_line("");
    }

    let config = crate::config::get();
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let mut realm_id = config.realm_name.clone();

    if let Some(ref ver) = config.realm_version {
        let clean_ver = if ver.starts_with('v') || ver.starts_with('V') {
            ver.clone()
        } else {
            format!("v{}", ver)
        };
        realm_id.push_str(&format!(" {}", clean_ver));
    }

    if let Some(ref url) = config.realm_url {
        realm_id.push_str(&format!(" ({})", url));
    }

    conn.send_line(&format!("{} - powered by OxideMUD {}", realm_id, version));

    let uptime = format_uptime();
    let current_conns = registry.player_count();
    let max_conns = config.max_clients;
    let room_count = world
        .query::<&oxide_core::RoomKey>()
        .without::<&oxide_core::VoidRoom>()
        .iter()
        .count();
    let mob_count = world.query::<&oxide_core::Npc>().iter().count();
    let item_count = world.query::<&oxide_core::Item>().iter().count();

    conn.send_line(&format!(
        "{} | Players Online: {}/{} | Rooms: {} | Mobs: {} | Items: {}",
        uptime, current_conns, max_conns, room_count, mob_count, item_count
    ));
    conn.send_line("");

    if let Some(motd) = get_motd() {
        let rich = oxide_core::format::parse_tags(&motd);
        conn.send_line(&rich.render(ansi, allow_blink));
        conn.send_line("");
    }
}

// ---------------------------------------------------------------------------
// XP and Level-up
// ---------------------------------------------------------------------------

/// Grant XP to a player entity, checking for level-ups.
/// Returns level-up messages to be sent to the player.
pub fn award_xp(world: &mut World, entity: Entity) -> Vec<String> {
    let level = get_level(world, entity);
    if level == u8::MAX {
        return Vec::new();
    }
    let xp = get_experience(world, entity);

    let threshold = oxide_core::Experience::for_next_level(level);
    if xp < threshold {
        return Vec::new();
    }

    if world
        .query_one::<&oxide_core::MultiClassInfo>(entity)
        .is_ok_and(|mut q| q.get().is_some())
    {
        return vec![format!(
            "\r\n*** You have enough experience to advance to level {}! Use '@advance <class>' to assign this level, or '@multi_class <class>' to adopt a new class.",
            level + 1
        )];
    }

    let db = DB.get().and_then(|d| d.try_lock().ok());
    let conn_db = db.as_ref().map(|g| g.conn());

    let mut messages: Vec<String> = Vec::new();

    loop {
        let current_level = get_level(world, entity);
        if current_level == u8::MAX {
            break;
        }
        let current_xp = get_experience(world, entity);
        let next_threshold = oxide_core::Experience::for_next_level(current_level);
        if current_xp < next_threshold {
            break;
        }

        let new_level = current_level + 1;
        let excess = current_xp - next_threshold;

        // HP gain: hit die + CON mod
        let attrs = get_attributes(world, entity);
        let con_mod = (attrs.constitution as i32 - 10) / 2;
        let hit_die = get_hit_die(world, entity);

        // Update components
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
            if let Some(health) = q.get() {
                let hp_gain = (hit_die + con_mod).max(1);
                health.max += hp_gain;
                health.current = health.max; // Full heal on level-up
            }
        }

        if let Ok(mut q) = world.query_one::<&mut oxide_core::Level>(entity) {
            if let Some(level) = q.get() {
                level.0 = new_level;
            }
        }

        if let Ok(mut q) = world.query_one::<&mut oxide_core::Experience>(entity) {
            if let Some(xp) = q.get() {
                xp.0 = excess;
            }
        }

        // Recalculate Mana pool: from_formula(level, int, wis), current clamped to new max
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity) {
            if let Some(mana) = q.get() {
                let formula_mana = oxide_core::Mana::from_formula(
                    new_level as u16,
                    attrs.intelligence as u16,
                    attrs.wisdom as u16,
                );
                mana.max = formula_mana.max;
                mana.current = mana.current.min(mana.max);
            }
        }

        // Recalculate Stamina pool: from_formula(level, str, dex), current clamped to new max
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity) {
            if let Some(stamina) = q.get() {
                let formula_stamina = oxide_core::Stamina::from_formula(
                    new_level as u16,
                    attrs.strength as u16,
                    attrs.dexterity as u16,
                );
                stamina.max = formula_stamina.max;
                stamina.current = stamina.current.min(stamina.max);
            }
        }

        // Recalculate CombatStats per class progression
        let class_id = world
            .query_one::<&oxide_core::Class>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.0.clone()));
        if let (Some(c_id), Some(t)) = (class_id, get_templates()) {
            if let Some(class_template) = t.get_class(&c_id) {
                let new_combat_stats = class_template.calculate_combat_stats(new_level);
                let _ = world.insert(entity, (new_combat_stats,));
            }
        }

        let _ = world.insert(entity, (oxide_core::Dirty,));

        // Persist to DB
        if let Some(conn_db) = conn_db {
            if let Ok(mut q) = world.query_one::<&oxide_core::DbId>(entity) {
                if let Some(db_id) = q.get() {
                    let _ = oxide_data::save_level_component(conn_db, db_id.0, new_level as i64);
                    let _ = oxide_data::save_experience_component(conn_db, db_id.0, excess as i64);
                }
            }
        }

        // Grant practice points on level-up: (2 + WIS_mod + INT_mod).max(1)
        let wis_mod = (attrs.wisdom as i32 - 10) / 2;
        let int_mod = (attrs.intelligence as i32 - 10) / 2;
        let practice_gain = (2 + wis_mod + int_mod).max(1) as u32;
        if let Ok(mut q) = world.query_one::<&mut oxide_core::PracticePoints>(entity) {
            if let Some(pp) = q.get() {
                pp.0 = pp.0.saturating_add(practice_gain);
            }
        }

        let pp_msg = format!(" {} practice point(s).", practice_gain);

        messages.push(format!(
            "You advance to level {new_level}! HP increased by {}.{}",
            (hit_die + con_mod).max(1),
            pp_msg,
        ));
    }

    if !messages.is_empty() {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
            if let Some(health) = q.get() {
                health.current = health.max; // Ensure full heal
            }
        }

        // Re-apply passives on level-up
        if let Some(templates) = get_templates() {
            oxide_core::systems::passive::apply_all_passives(world, entity, &templates);
        }
    }

    messages
}

fn get_level(world: &World, entity: Entity) -> u8 {
    world
        .query_one::<&oxide_core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1)
}

fn get_experience(world: &World, entity: Entity) -> u64 {
    world
        .query_one::<&oxide_core::Experience>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|x| x.0))
        .unwrap_or(0)
}

fn get_attributes(world: &World, entity: Entity) -> oxide_core::Attributes {
    world
        .query_one::<&oxide_core::Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default()
}

fn get_hit_die(world: &World, entity: Entity) -> i32 {
    let class_id = world
        .query_one::<&oxide_core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()));

    if let Some(c_id) = class_id {
        if let Some(t) = get_templates() {
            if let Some(class_template) = t.get_class(&c_id) {
                return class_template.hit_die as i32;
            }
        }
    }
    8
}

// ---------------------------------------------------------------------------
// MOTD loading
// ---------------------------------------------------------------------------

/// Load the message-of-the-day from a file.
pub fn load_motd(path: Option<&Path>) {
    let lock = MOTD.get_or_init(|| std::sync::RwLock::new(None));
    if let Ok(mut writer) = lock.write() {
        if let Some(path) = path {
            if let Ok(text) = fs::read_to_string(path) {
                let trimmed = text.trim().to_string();
                if !trimmed.is_empty() {
                    *writer = Some(trimmed);
                    return;
                }
            }
        }
        *writer = None;
    }
}

/// Returns the message of the day text.
pub fn get_motd() -> Option<String> {
    MOTD.get()
        .and_then(|lock| lock.read().ok())
        .and_then(|guard| guard.clone())
}

// ---------------------------------------------------------------------------
// Banner loading
// ---------------------------------------------------------------------------

/// Load the server banner from a file.
pub fn load_banner(path: Option<&Path>) {
    let lock = BANNER.get_or_init(|| std::sync::RwLock::new(None));
    if let Ok(mut writer) = lock.write() {
        if let Some(path) = path {
            if let Ok(text) = fs::read_to_string(path) {
                let trimmed = text.trim_end().to_string();
                if !trimmed.is_empty() {
                    *writer = Some(trimmed);
                    return;
                }
            }
        }
        *writer = None;
    }
}

/// Returns the server banner text.
pub fn get_banner() -> Option<String> {
    BANNER
        .get()
        .and_then(|lock| lock.read().ok())
        .and_then(|guard| guard.clone())
}

// ---------------------------------------------------------------------------
// Server console accessors
// ---------------------------------------------------------------------------

/// Returns a clone of the command dispatch, if initialized.
pub fn get_commands() -> Option<Arc<CommandDispatch>> {
    COMMANDS.get().cloned()
}

/// Sets the command dispatch, returning an error if already set.
pub fn set_commands(dispatch: CommandDispatch) -> Result<(), Arc<CommandDispatch>> {
    COMMANDS.set(Arc::new(dispatch))
}

/// Returns a clone of the DB handle, if initialized.
pub fn get_db() -> Option<Arc<Mutex<oxide_data::Database>>> {
    DB.get().cloned()
}

/// Returns a clone of the template registry, if initialized.
pub fn get_templates() -> Option<Arc<TemplateRegistry>> {
    TEMPLATES.get().map(|lock| {
        let guard = lock.read().unwrap_or_else(|e| e.into_inner());
        (*guard).clone()
    })
}

/// Mutates the active template registry in-memory.
pub fn update_templates<F, R>(f: F) -> Result<R, String>
where
    F: FnOnce(&mut TemplateRegistry) -> R,
{
    let lock = TEMPLATES
        .get()
        .ok_or_else(|| "Template registry not initialized".to_string())?;
    let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
    let mut registry_cloned = (**guard).clone();
    let result = f(&mut registry_cloned);
    let new_arc = Arc::new(registry_cloned);
    *guard = new_arc.clone();
    oxide_core::templates::register_global_templates(new_arc);
    Ok(result)
}

/// Initializes or replaces the active templates for tests.
pub fn init_templates_for_test(templates: TemplateRegistry) {
    let templates = Arc::new(templates);
    if let Some(lock) = TEMPLATES.get() {
        let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
        *guard = templates.clone();
    } else {
        let _ = TEMPLATES.set(std::sync::RwLock::new(templates.clone()));
    }
    oxide_core::templates::register_global_templates(templates);
}

/// Returns a clone of the world handle, if initialized.
pub fn get_world() -> Option<Arc<Mutex<World>>> {
    WORLD.get().cloned()
}

/// Returns a clone of the connection registry, if initialized.
pub fn get_registry() -> Option<Arc<Mutex<ConnectionRegistry>>> {
    REGISTRY.get().cloned()
}

/// Sets the root content directory (templates + scripts) for the API layer.
///
/// No-op if already set — the first non-empty value wins.
pub fn set_content_path(path: std::path::PathBuf) {
    let _ = CONTENT_PATH.set(path);
}

/// Returns a clone of the root content directory, if configured.
pub fn get_content_path() -> Option<std::path::PathBuf> {
    CONTENT_PATH.get().cloned()
}

/// Returns whether a committed structural content change requires a server restart.
pub fn is_pending_restart() -> bool {
    PENDING_RESTART.load(std::sync::atomic::Ordering::Relaxed)
}

/// Set or clear the `pending_restart` flag.
pub fn set_pending_restart(val: bool) {
    PENDING_RESTART.store(val, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ReconcileSummary {
    pub rooms_added: usize,
    pub rooms_updated: usize,
}

fn room_flag_bits(flags: &[String]) -> oxide_core::RoomFlagBits {
    let mut f_bits = 0;
    for f in flags {
        match f.as_str() {
            "portal_in" => f_bits |= oxide_core::ROOM_PORTAL_IN,
            "portal_out" => f_bits |= oxide_core::ROOM_PORTAL_OUT,
            "no_teleport" => {
                f_bits |= oxide_core::ROOM_NO_TELEPORT_IN | oxide_core::ROOM_NO_TELEPORT_OUT
            }
            "no_teleport_in" => f_bits |= oxide_core::ROOM_NO_TELEPORT_IN,
            "no_teleport_out" => f_bits |= oxide_core::ROOM_NO_TELEPORT_OUT,
            "safe" => f_bits |= oxide_core::ROOM_SAFE,
            "no_recall" => f_bits |= oxide_core::ROOM_NO_RECALL,
            _ => {}
        }
    }
    f_bits
}

/// Apply hot-safe committed template updates (new/updated rooms, descriptions,
/// flags, exits, portals) directly to the live ECS `World`.
pub fn reconcile_hot_safe_world(world: &mut World, new_reg: &TemplateRegistry) -> ReconcileSummary {
    let mut summary = ReconcileSummary::default();
    let mut live_room_map: std::collections::HashMap<String, Entity> = {
        let mut q = world.query::<&RoomKey>();
        q.iter().map(|(e, rk)| (rk.0.clone(), e)).collect()
    };

    for (area_id, area) in &new_reg.areas {
        for (room_id, room_tpl) in &area.rooms {
            let key = format!("{area_id}:{room_id}");
            let f_bits = room_flag_bits(&room_tpl.flags);
            if let Some(&ent) = live_room_map.get(&key) {
                let mut changed = false;
                if let Ok(mut q) = world.query_one::<&mut oxide_core::Room>(ent) {
                    if let Some(r) = q.get() {
                        if r.name != room_tpl.name
                            || r.description != room_tpl.description
                            || r.script != room_tpl.script
                        {
                            r.name = room_tpl.name.clone();
                            r.description = room_tpl.description.clone();
                            r.script = room_tpl.script.clone();
                            changed = true;
                        }
                    }
                }
                if let Ok(mut q) = world.query_one::<&mut oxide_core::RoomFlags>(ent) {
                    if let Some(rf) = q.get() {
                        if rf.0 != f_bits {
                            rf.0 = f_bits;
                            changed = true;
                        }
                    }
                }
                let _ = world.insert(
                    ent,
                    (
                        oxide_core::ScriptParams(room_tpl.params.clone()),
                        oxide_core::RoomTags::new(room_tpl.flags.clone()),
                    ),
                );
                if room_tpl.allow_revive {
                    let _ = world.insert(ent, (oxide_core::RoomAllowRevive,));
                } else {
                    let _ = world.remove_one::<oxide_core::RoomAllowRevive>(ent);
                }
                if changed {
                    summary.rooms_updated += 1;
                }
            } else {
                let ent = world.spawn((
                    oxide_core::Room::new(&room_tpl.name, &room_tpl.description)
                        .with_script(room_tpl.script.clone()),
                    oxide_core::RoomFlags(f_bits),
                    RoomKey(key.clone()),
                    oxide_core::ScriptParams(room_tpl.params.clone()),
                    oxide_core::RoomTags::new(room_tpl.flags.clone()),
                    oxide_core::WeatherState::default(),
                    oxide_core::FloorItems::default(),
                ));
                let _ = world.insert(ent, (Position::new(ent),));
                if room_tpl.allow_revive {
                    let _ = world.insert(ent, (oxide_core::RoomAllowRevive,));
                }
                live_room_map.insert(key, ent);
                summary.rooms_added += 1;
            }
        }
    }

    // Second pass: rebuild exits and portals on all rooms using the updated map.
    for (area_id, area) in &new_reg.areas {
        for (room_id, room_tpl) in &area.rooms {
            let Some(&room_ent) = live_room_map.get(&format!("{area_id}:{room_id}")) else {
                continue;
            };
            let mut exits = Vec::new();
            for (dir_str, exit_tpl) in &room_tpl.exits {
                let Some(direction) = oxide_core::Direction::try_from(dir_str) else {
                    continue;
                };
                let dest_str = exit_tpl.dest();
                let dest_key = if dest_str.contains(':') {
                    dest_str.to_string()
                } else {
                    format!("{area_id}:{dest_str}")
                };
                if let Some(&dest_ent) = live_room_map.get(&dest_key) {
                    let mut exit = oxide_core::Exit::new(direction, dest_ent);
                    if let oxide_core::ExitTemplate::Detailed {
                        door,
                        closed,
                        locked,
                        key_id,
                        ..
                    } = exit_tpl
                    {
                        if *door {
                            exit.flags |= oxide_core::EXIT_IS_DOOR;
                        }
                        if *closed {
                            exit.flags |= oxide_core::EXIT_IS_CLOSED;
                        }
                        if *locked {
                            exit.flags |= oxide_core::EXIT_IS_LOCKED;
                        }
                        exit.key_id = key_id.clone();
                    }
                    exits.push(exit);
                }
            }
            if exits.is_empty() {
                let _ = world.remove_one::<oxide_core::RoomExits>(room_ent);
            } else {
                exits.sort_by_key(|e| e.direction as u8);
                let _ = world.insert(room_ent, (oxide_core::RoomExits(exits),));
            }

            let mut portals = Vec::new();
            for portal_tpl in &room_tpl.portals {
                let dest_key = if portal_tpl.dest.contains(':') {
                    portal_tpl.dest.clone()
                } else {
                    format!("{area_id}:{}", portal_tpl.dest)
                };
                if let Some(&dest_ent) = live_room_map.get(&dest_key) {
                    let mut portal = oxide_core::PortalExit::new(
                        &portal_tpl.keyword,
                        dest_ent,
                        &portal_tpl.description,
                    );
                    for flag in &portal_tpl.flags {
                        if flag == "hidden" {
                            portal.flags |= oxide_core::PORTAL_HIDDEN;
                        }
                    }
                    portals.push(portal);
                }
            }
            if portals.is_empty() {
                let _ = world.remove_one::<oxide_core::RoomPortals>(room_ent);
            } else {
                let _ = world.insert(room_ent, (oxide_core::RoomPortals(portals),));
            }
        }
    }

    summary
}

/// Broadcast a message to all connected players from the server console.
pub async fn console_broadcast(message: &str) -> usize {
    let registry = match REGISTRY.get() {
        Some(r) => r,
        None => return 0,
    };

    let reg = registry.lock().await;

    let bytes = format!("[Server] {}\r\n", message).into_bytes();
    let entities: Vec<Entity> = reg.connected_entities();
    tracing::debug!(
        count = entities.len(),
        "Console broadcast: connected entities"
    );
    let mut sent = 0;
    for entity in entities {
        match reg.sender(entity) {
            Some(tx) => match tx.send(bytes.clone()) {
                Ok(()) => sent += 1,
                Err(e) => tracing::warn!(?entity, error = %e, "Console broadcast: send failed"),
            },
            None => tracing::warn!(?entity, "Console broadcast: entity has no sender"),
        }
    }
    sent
}

pub fn advance_player_class(
    world: &mut World,
    player: Entity,
    class_id: &str,
) -> Result<Vec<String>, String> {
    let mut mc_info = world
        .query_one::<&mut oxide_core::MultiClassInfo>(player)
        .map_err(|_| "You do not have class information.")?
        .get()
        .cloned()
        .ok_or("Failed to load class information.")?;

    if !mc_info.has_class(class_id) {
        return Err(format!(
            "You do not have the class '{}'. Use '@multi_class' to adopt a new class.",
            class_id
        ));
    }

    let current_level = get_level(world, player);
    if current_level == u8::MAX {
        return Err("You have reached the maximum level.".to_string());
    }
    let next_level = current_level + 1;
    let xp = get_experience(world, player);
    let threshold = oxide_core::Experience::for_next_level(current_level);

    if xp < threshold {
        return Err(format!(
            "You need {} XP to advance to level {}, but you only have {}.",
            threshold, next_level, xp
        ));
    }

    let templates = crate::get_templates().ok_or("Template registry not found.")?;
    let class_template = templates
        .get_class(class_id)
        .ok_or(format!("Class template for '{}' not found.", class_id))?;

    mc_info.advance_class(class_id);

    let attrs = get_attributes(world, player);
    let con_mod = (attrs.constitution as i32 - 10) / 2;
    let hit_die = class_template.hit_die;
    let hp_gain = (hit_die as i32 + con_mod).max(1);

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(player) {
        if let Some(health) = q.get() {
            health.max += hp_gain;
            health.current = health.max;
        }
    }

    if let Ok(mut q) = world.query_one::<&mut Level>(player) {
        if let Some(level) = q.get() {
            level.0 = next_level;
        }
    }

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(player) {
        if let Some(mana) = q.get() {
            let formula_mana = oxide_core::Mana::from_formula(
                next_level as u16,
                attrs.intelligence as u16,
                attrs.wisdom as u16,
            );
            mana.max = formula_mana.max;
            mana.current = mana.max;
        }
    }

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(player) {
        if let Some(stamina) = q.get() {
            let formula_stamina = oxide_core::Stamina::from_formula(
                next_level as u16,
                attrs.strength as u16,
                attrs.dexterity as u16,
            );
            stamina.max = formula_stamina.max;
            stamina.current = stamina.max;
        }
    }

    let new_combat_stats = oxide_core::calculate_multiclass_combat_stats(&mc_info, &templates);
    let _ = world.insert(player, (new_combat_stats,));

    let _ = world.insert(player, (mc_info,));

    let db = DB.get().and_then(|d| d.try_lock().ok());
    let conn_db = db.as_ref().map(|g| g.conn());
    if let Some(conn_db) = conn_db {
        if let Ok(mut q) = world.query_one::<&DbId>(player) {
            if let Some(db_id) = q.get() {
                let _ = oxide_data::save_level_component(conn_db, db_id.0, next_level as i64);
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&mut Experience>(player) {
        if let Some(xp_comp) = q.get() {
            xp_comp.0 = xp.saturating_sub(threshold);
            if let Some(conn_db) = conn_db {
                if let Ok(mut q_db) = world.query_one::<&DbId>(player) {
                    if let Some(db_id) = q_db.get() {
                        let _ = oxide_data::save_experience_component(
                            conn_db,
                            db_id.0,
                            xp_comp.0 as i64,
                        );
                    }
                }
            }
        }
    }

    let _ = world.insert(player, (oxide_core::Dirty,));

    let msgs = vec![
        format!(
            "You successfully advance your class: {}!",
            class_template.name
        ),
        format!("You are now level {}.", next_level),
        format!("You gained {} max HP.", hp_gain),
    ];
    Ok(msgs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::templates::{ClassAttributeMods, ClassTemplate, DeityPolicy, WalletAmount};
    use oxide_core::CombatStats;
    use std::collections::HashMap;

    fn make_player(world: &mut World, level: u8, xp: u64, attrs: Attributes) -> Entity {
        let e = world.spawn(());
        world
            .insert(
                e,
                (
                    Health::new(50),
                    Level(level),
                    Experience(xp),
                    attrs,
                    PracticePoints(0),
                ),
            )
            .unwrap();
        e
    }

    #[test]
    fn no_level_up_below_threshold() {
        let mut world = World::new();
        let e = make_player(&mut world, 1, 50, Attributes::default());
        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 1);
        assert_eq!(get_experience(&world, e), 50);
        let mut q = world.query_one::<&PracticePoints>(e).unwrap();
        let pp = q.get().unwrap();
        assert_eq!(pp.0, 0);
    }

    #[test]
    fn single_level_up_grants_practice_points() {
        let mut world = World::new();
        let e = make_player(&mut world, 1, 1000, Attributes::default());
        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 2);
        assert_eq!(get_experience(&world, e), 200);

        let mut q = world.query_one::<&Health>(e).unwrap();
        let health = q.get().unwrap();
        assert_eq!(health.max, 58);
        assert_eq!(health.current, 58);

        let mut q = world.query_one::<&PracticePoints>(e).unwrap();
        let pp = q.get().unwrap();
        assert_eq!(pp.0, 2);
    }

    #[test]
    fn multiple_level_ups_grant_practice_points_each() {
        let mut world = World::new();
        let e = make_player(&mut world, 1, 5000, Attributes::default());
        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 3);
        assert_eq!(get_experience(&world, e), 1500);

        let mut q = world.query_one::<&PracticePoints>(e).unwrap();
        let pp = q.get().unwrap();
        assert_eq!(pp.0, 4);
    }

    #[test]
    fn practice_points_scales_with_wisdom_and_intelligence() {
        let mut world = World::new();
        let attrs = Attributes::new(10, 10, 12, 14, 10, 10);
        let e = make_player(&mut world, 1, 1000, attrs);
        award_xp(&mut world, e);

        let mut q = world.query_one::<&PracticePoints>(e).unwrap();
        let pp = q.get().unwrap();
        assert_eq!(pp.0, 5);
    }

    #[test]
    fn practice_points_minimum_of_one() {
        let mut world = World::new();
        let attrs = Attributes::new(10, 10, 4, 4, 10, 10);
        let e = make_player(&mut world, 1, 1000, attrs);
        award_xp(&mut world, e);

        let mut q = world.query_one::<&PracticePoints>(e).unwrap();
        let pp = q.get().unwrap();
        assert_eq!(pp.0, 1);
    }

    #[test]
    fn hp_gain_at_least_one() {
        let mut world = World::new();
        let attrs = Attributes::new(10, 10, 10, 10, 3, 10);
        let e = make_player(&mut world, 1, 1000, attrs);
        award_xp(&mut world, e);

        let mut q = world.query_one::<&Health>(e).unwrap();
        let health = q.get().unwrap();
        let gain = health.max - 50;
        assert!(gain >= 1, "HP gain should be at least 1, got {gain}");
    }

    #[test]
    fn full_heal_on_level_up() {
        let mut world = World::new();
        let e = world.spawn(());
        world
            .insert(
                e,
                (
                    Health {
                        current: 10,
                        max: 50,
                    },
                    Level(1),
                    Experience(1000),
                    Attributes::default(),
                    PracticePoints(0),
                ),
            )
            .unwrap();

        award_xp(&mut world, e);

        let mut q = world.query_one::<&Health>(e).unwrap();
        let health = q.get().unwrap();
        assert_eq!(health.current, health.max);
    }

    fn init_test_templates() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEMPLATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut registry = TemplateRegistry::new();
        let warrior = ClassTemplate {
            id: "warrior".to_string(),
            name: "Warrior".to_string(),
            description: "A warrior".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods::default(),
            bab: "full".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            skill_pool: vec![],
            starting_skill_slots: 3,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
        };
        registry.classes.insert("warrior".to_string(), warrior);
        let registry = Arc::new(registry);
        if let Some(lock) = TEMPLATES.get() {
            let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
            *guard = registry;
        } else {
            let _ = TEMPLATES.set(std::sync::RwLock::new(registry));
        }
        guard
    }

    #[test]
    fn test_class_progression_calculations() {
        let warrior = ClassTemplate {
            id: "warrior".to_string(),
            name: "Warrior".to_string(),
            description: "A warrior".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods::default(),
            bab: "full".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            skill_pool: vec![],
            starting_skill_slots: 3,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
        };

        // Level 1
        let cs1 = warrior.calculate_combat_stats(1);
        assert_eq!(cs1.base_attack_bonus, 1);
        assert_eq!(cs1.fort_save, 2);
        assert_eq!(cs1.ref_save, 0);
        assert_eq!(cs1.will_save, 0);

        // Level 5
        let cs5 = warrior.calculate_combat_stats(5);
        assert_eq!(cs5.base_attack_bonus, 5);
        assert_eq!(cs5.fort_save, 4);
        assert_eq!(cs5.ref_save, 1);
        assert_eq!(cs5.will_save, 1);

        // Level 10
        let cs10 = warrior.calculate_combat_stats(10);
        assert_eq!(cs10.base_attack_bonus, 10);
        assert_eq!(cs10.fort_save, 7);
        assert_eq!(cs10.ref_save, 3);
        assert_eq!(cs10.will_save, 3);

        let mage = ClassTemplate {
            id: "mage".to_string(),
            name: "Mage".to_string(),
            description: "A mage".to_string(),
            hit_die: 6,
            attribute_mods: ClassAttributeMods::default(),
            bab: "poor".to_string(),
            fort_save: "poor".to_string(),
            ref_save: "poor".to_string(),
            will_save: "good".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            skill_pool: vec![],
            starting_skill_slots: 4,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
        };

        // Level 5
        let cs_m5 = mage.calculate_combat_stats(5);
        assert_eq!(cs_m5.base_attack_bonus, 2);
        assert_eq!(cs_m5.fort_save, 1);
        assert_eq!(cs_m5.will_save, 4);
    }

    #[test]
    fn test_level_up_recalculates_combat_stats() {
        let _lock_guard = init_test_templates();

        let mut world = World::new();
        let e = world.spawn(());
        world
            .insert(
                e,
                (
                    Health::new(50),
                    Level(1),
                    Experience(1000),
                    Attributes::default(),
                    PracticePoints(0),
                    oxide_core::Class("warrior".to_string()),
                    CombatStats::default(),
                ),
            )
            .unwrap();

        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 2);

        let mut q = world.query_one::<&CombatStats>(e).unwrap();
        let cs = q.get().unwrap();
        assert_eq!(cs.base_attack_bonus, 2);
        assert_eq!(cs.fort_save, 3);
        assert_eq!(cs.ref_save, 0);
    }

    #[test]
    fn test_get_hit_die_custom_class() {
        let _lock_guard = init_test_templates();

        let mut world = World::new();
        let e = world.spawn((oxide_core::Class("warrior".to_string()),));
        let hd = get_hit_die(&world, e);
        assert_eq!(hd, 10);

        let e_no_class = world.spawn(());
        let hd_fallback = get_hit_die(&world, e_no_class);
        assert_eq!(hd_fallback, 8);
    }

    #[test]
    fn test_level_up_recalculates_mana_and_stamina() {
        let _lock_guard = init_test_templates();

        let mut world = World::new();
        let e = world.spawn(());

        // Attributes: INT = 12, WIS = 14, STR = 10, DEX = 10
        let attrs = Attributes::new(10, 10, 12, 14, 10, 10);

        world
            .insert(
                e,
                (
                    Health::new(50),
                    Level(1),
                    Experience(1000),
                    attrs,
                    PracticePoints(0),
                    oxide_core::Mana {
                        current: 20,
                        max: 56,
                    },
                    oxide_core::Stamina {
                        current: 15,
                        max: 52,
                    },
                ),
            )
            .unwrap();

        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 2);

        // Level 2 Mana should be: 2 * 4 + 12 * 2 + 14 * 2 = 8 + 24 + 28 = 60.
        // Current mana should be preserved: 20/60.
        let mut q_mana = world.query_one::<&oxide_core::Mana>(e).unwrap();
        let mana = q_mana.get().unwrap();
        assert_eq!(mana.max, 60);
        assert_eq!(mana.current, 20);

        // Level 2 Stamina should be: 2 * 12 + 10 * 2 + 10 * 2 = 24 + 20 + 20 = 64.
        // Current stamina should be preserved: 15/64.
        let mut q_stamina = world.query_one::<&oxide_core::Stamina>(e).unwrap();
        let stamina = q_stamina.get().unwrap();
        assert_eq!(stamina.max, 64);
        assert_eq!(stamina.current, 15);

        // Now let's test clamping if current is somehow above max.
        drop(q_mana);
        drop(q_stamina);

        {
            let mut q_mana = world.query_one::<&mut oxide_core::Mana>(e).unwrap();
            let mana = q_mana.get().unwrap();
            mana.current = 100;
        }
        {
            let mut q_stamina = world.query_one::<&mut oxide_core::Stamina>(e).unwrap();
            let stamina = q_stamina.get().unwrap();
            stamina.current = 100;
        }
        {
            let mut q_xp = world.query_one::<&mut Experience>(e).unwrap();
            let xp = q_xp.get().unwrap();
            xp.0 = 3000; // Enough for next level (for_level(3) = 2700)
        }

        award_xp(&mut world, e);

        assert_eq!(get_level(&world, e), 3);

        let mut q_mana = world.query_one::<&oxide_core::Mana>(e).unwrap();
        let mana = q_mana.get().unwrap();
        assert_eq!(mana.max, 64);
        assert_eq!(mana.current, 64); // Clamped to max

        let mut q_stamina = world.query_one::<&oxide_core::Stamina>(e).unwrap();
        let stamina = q_stamina.get().unwrap();
        assert_eq!(stamina.max, 76);
        assert_eq!(stamina.current, 76); // Clamped to max
    }

    #[tokio::test]
    async fn test_template_hot_reload_disabled() {
        let _lock_guard = TEMPLATE_TEST_LOCK.lock().unwrap();
        crate::config::init(std::path::Path::new("nonexistent.toml"));
        let temp_dir =
            std::env::temp_dir().join(format!("temp_templates_test_{}", fastrand::u32(..)));
        std::fs::create_dir_all(temp_dir.join("areas/midgaard/rooms")).unwrap();

        // Drop guard: clean up temp directory even if the test panics.
        struct TempDirGuard(std::path::PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = TempDirGuard(temp_dir.clone());

        // 1. Write initial area.toml
        let area_toml = r#"
id = "midgaard"
name = "Midgaard"
description = "Midgaard City"

[[spawns]]
room = "1"
label = "Temple Square"
description = "Default spawn point"
"#;
        std::fs::write(temp_dir.join("areas/midgaard/area.toml"), area_toml).unwrap();

        // Write a basic room to satisfy validation
        let room_toml = r#"
id = "1"
area = "midgaard"
name = "Temple Square"
description = "Center of Midgaard"
"#;
        std::fs::write(temp_dir.join("areas/midgaard/rooms/1.toml"), room_toml).unwrap();

        let (initial_registry, _) = oxide_core::content::load_registry(&temp_dir);
        let _server = Server::new("127.0.0.1:0", World::new())
            .with_templates(initial_registry)
            .with_content_path(&temp_dir);

        // Verify loaded template
        {
            let templates = get_templates().unwrap();
            let area = templates.areas.get("midgaard").unwrap();
            assert_eq!(area.name, "Midgaard");
        }

        let tx = spawn_hot_reload_processor(temp_dir.clone());

        // 2. Modify area.toml on disk — must NOT hot-reload into live TEMPLATES
        let updated_area_toml = r#"
id = "midgaard"
name = "Midgaard Plaza"
description = "Midgaard City"

[[spawns]]
room = "1"
label = "Temple Square"
description = "Default spawn point"
"#;
        let updated_area_path = temp_dir.join("areas/midgaard/area.toml");
        std::fs::write(&updated_area_path, updated_area_toml).unwrap();

        tx.send(updated_area_path).await.unwrap();
        tokio::time::sleep(Duration::from_millis(250)).await;

        let templates = get_templates().unwrap();
        let area = templates.areas.get("midgaard").unwrap();
        assert_eq!(
            area.name, "Midgaard",
            "Local template edits must require a restart instead of hot-reloading"
        );
    }

    #[test]
    fn test_connection_id_reversibility() {
        use std::net::IpAddr;
        let ips = vec![
            IpAddr::V4("127.0.0.1".parse().unwrap()),
            IpAddr::V4("192.168.1.1".parse().unwrap()),
            IpAddr::V4("8.8.8.8".parse().unwrap()),
            IpAddr::V4("0.0.0.0".parse().unwrap()),
            IpAddr::V4("255.255.255.255".parse().unwrap()),
        ];

        for ip in ips {
            for index in [0, 1, 10, 127, 255] {
                let encoded = encode_connection_id(ip, index);
                assert_eq!(encoded.len(), 7, "Encoded ID length must be 7");

                let decoded = decode_connection_id(&encoded).expect("Should decode successfully");
                assert_eq!(decoded.0, ip, "IP must match after roundtrip");
                assert_eq!(decoded.1, index, "Index must match after roundtrip");
            }
        }
    }
}
