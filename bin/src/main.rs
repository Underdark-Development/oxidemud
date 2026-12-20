mod commands;
mod config;
mod console;
mod init;
mod signals;
mod templates;
mod validate;

use config::Config;
use init::init_world;
use oxide_server::Server;
use std::fs;

fn pluralize(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{} {count}", singular)
    } else {
        format!("{} {count}", plural)
    }
}

fn notify_report_replies(world: &oxide_core::World, conn: &mut dyn oxide_server::Connection) {
    let name = match conn.entity().and_then(|e| oxide_core::get_name(world, e)) {
        Some(n) => n.0.clone(),
        None => return,
    };
    let db = match oxide_server::get_db() {
        Some(d) => d,
        None => return,
    };
    let guard = match db.try_lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let count = match oxide_data::count_unread_replies(guard.conn(), &name) {
        Ok(c) if c > 0 => c,
        _ => return,
    };
    let plural = if count == 1 { "reply" } else { "replies" };
    commands::common::send_to_conn(
        conn,
        &format!("{{yellow}}You have {count} unread {plural} on your reports.{{/}}"),
    );
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::parse();

    // All paths derive from base_dir as fixed conventions.
    let config_path = config.config_path();
    let content_path = config.content_path();

    // Preflight mode: validate server.toml + content tree, print report, exit.
    // Runs before any logging/DB/network setup — zero side effects.
    if config.validate_content {
        std::process::exit(validate::run_preflight(&content_path, &config_path));
    }

    oxide_server::config::init(&config_path);
    oxide_server::load_motd(Some(&config.motd_path()));
    oxide_server::load_banner(Some(&config.banner_path()));

    // Initialize custom rolling file logging + stdout.
    // The log level comes from RUST_LOG when set (e.g. RUST_LOG=trace to debug
    // dependency internals), otherwise from `log_level` in server.toml.
    let log_dir = config.log_dir();
    fs::create_dir_all(&log_dir)
        .unwrap_or_else(|e| panic!("Failed to create log dir {}: {e}", log_dir.display()));
    oxide_server::config::set_log_dir(log_dir.clone());
    oxide_server::config::set_backup_dir(config.backup_dir());
    let rolling_writer =
        std::sync::Arc::new(std::sync::Mutex::new(RollingFileWriter::new(&log_dir)?));
    let file_writer = TracingWriter {
        writer: rolling_writer.clone(),
    };

    use tracing_subscriber::prelude::*;

    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(oxide_server::config::get().logging.log_level.as_str())
    });

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(move || file_writer.clone())
        .with_ansi(false)
        .with_filter(filter.clone());

    let broadcast_writer = LogBroadcastWriter {
        buffer: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
    };
    let broadcast_layer = tracing_subscriber::fmt::layer()
        .with_writer(move || broadcast_writer.clone())
        .with_ansi(false)
        .with_filter(filter.clone());

    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stdout)
        .with_filter(filter.clone());

    tracing_subscriber::Registry::default()
        .with(stdout_layer)
        .with(file_layer)
        .with(broadcast_layer)
        .init();

    // Initial prune of old logs
    let retention_days = oxide_server::config::get().logging.retention_days;
    oxide_server::config::prune_old_logs(retention_days, &log_dir);

    let log_path = rolling_writer.lock().unwrap().current_path.clone();
    tracing::info!(
        "Server logging initialized. Writing logs to: {}",
        log_path.display()
    );

    let db_path = config.db_path();
    // Ensure the database directory exists before opening (SQLite won't create parents).
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("Failed to create db dir {}: {e}", parent.display()));
    }
    let db = oxide_data::Database::open(db_path).unwrap_or_else(|e| {
        panic!(
            "Failed to open database at {}: {e}",
            config.db_path().display()
        )
    });

    let mut world = init_world();

    // Content path is a fixed convention under base_dir (computed early).
    let templates = templates::load_templates(&content_path);
    tracing::info!(
        "Loaded {}",
        pluralize(templates.races.len(), "race", "races")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.classes.len(), "class", "classes")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.items.len(), "item", "items")
    );
    tracing::info!("Loaded {}", pluralize(templates.mobs.len(), "mob", "mobs"));
    tracing::info!(
        "Loaded {}",
        pluralize(templates.areas.len(), "area", "areas")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(
            templates
                .areas
                .values()
                .map(|a| a.rooms.len())
                .sum::<usize>(),
            "room",
            "rooms"
        )
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.shops.len(), "shop", "shops")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.skills.len(), "skill", "skills")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.stances.len(), "stance", "stances")
    );
    tracing::info!("Loaded {}", pluralize(templates.sets.len(), "set", "sets"));
    tracing::info!(
        "Loaded {}",
        pluralize(templates.affixes.len(), "affix", "affixes")
    );
    tracing::info!(
        "Loaded {}",
        pluralize(templates.passives.len(), "passive", "passives")
    );

    let total_spawns: usize = templates.areas.values().map(|a| a.spawns.len()).sum();
    if total_spawns == 0 {
        tracing::warn!(
            "No spawn points defined in content — new characters will appear in The Void until content adds a [[spawns]] entry"
        );
    }

    // Validate templates before spawning
    let errors = templates.validate();
    if !errors.is_empty() {
        for err in &errors {
            tracing::error!(
                "Validation error in {} '{}': {}",
                err.template_type,
                err.template_id,
                err.message
            );
        }
        panic!("Template validation failed — refusing to start");
    }

    // Spawn all areas into the ECS world in global passes (so cross-area exits/portals resolve)
    init::spawn_all_areas(&mut world, &templates);
    oxide_server::preview::set_preview_world_builder(|reg| {
        let mut w = init::init_world();
        init::spawn_all_areas(&mut w, reg);
        w
    });
    oxide_server::persistence::load_weather_states_with_templates(
        &mut world,
        &db,
        templates.weather.as_ref(),
        Some(&templates),
    );
    for area in templates.areas.values() {
        let sub_count = templates
            .areas
            .keys()
            .filter(|id| id.starts_with(&format!("{}.", area.id)))
            .count();
        let room_plural = if area.rooms.len() == 1 {
            "room"
        } else {
            "rooms"
        };
        if sub_count > 0 {
            let sub_plural = if sub_count == 1 {
                "sub-area"
            } else {
                "sub-areas"
            };
            tracing::info!(
                "Spawned area '{}' with {} {}, {} {}",
                area.name,
                area.rooms.len(),
                room_plural,
                sub_count,
                sub_plural,
            );
        } else {
            tracing::info!(
                "Spawned area '{}' with {} {}",
                area.name,
                area.rooms.len(),
                room_plural,
            );
        }
    }

    let commands_cmd_look = commands::cmd_look;

    // Instantiate and register ScriptEngine and MessageOutputBridge
    let script_engine = Box::new(oxide_scripting::ScriptEngine::new(config.scripts_path()));
    oxide_scripting::register_award_xp_callback(oxide_server::award_xp);
    oxide_core::scripting::register_scripting_bridge(script_engine);
    oxide_core::scripting::register_message_bridge(Box::new(oxide_server::ServerMessageBridge));

    let mut server = Server::new(config.bind_addr(), world)
        .with_database(db)
        .with_content_path(content_path)
        .with_templates(templates)
        .with_on_entity_spawned(move |world, conn, registry| {
            commands_cmd_look(world, conn, "", "", registry);
            notify_report_replies(world, conn);
        });

    commands::register_all_commands(&mut server);

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    if let Err(e) = oxide_server::install_shutdown_sender(shutdown_tx.clone()) {
        tracing::error!(error = %e, "Failed to install shutdown control");
    }

    // Spawn OS signal handler
    tokio::spawn(async move {
        loop {
            match signals::next_signal_request().await {
                signals::SignalRequest::ImmediateShutdown => {
                    if let Err(e) = oxide_server::request_immediate_shutdown("OS signal") {
                        tracing::error!(error = %e, "Failed to request shutdown from OS signal");
                    }
                    break;
                }
                signals::SignalRequest::RestartCountdown => {
                    match oxide_server::schedule_restart_countdown() {
                        Ok(()) => tracing::info!("Restart countdown requested by SIGUSR1"),
                        Err(oxide_server::ShutdownControlError::AlreadyScheduled) => {
                            tracing::warn!("Restart countdown already active; ignoring SIGUSR1")
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "Failed to schedule restart countdown")
                        }
                    }
                }
            }
        }
    });

    // Spawn server console (stdin reader)
    let console_shutdown_rx = shutdown_tx.subscribe();
    tokio::spawn(async move {
        console::run_console(console_shutdown_rx).await;
    });

    let _ = server.run(shutdown_rx).await;
    tracing::info!("Shutdown complete");

    // Exit explicitly to kill residual blocking threads (e.g. stdin reader in
    // the console task). All graceful cleanup (connections, DB flush) already
    // happened inside Server::run().
    std::process::exit(0);
}

struct RollingFileWriter {
    current_day: u32,
    file: std::fs::File,
    temp_dir: std::path::PathBuf,
    pub current_path: std::path::PathBuf,
}

impl RollingFileWriter {
    pub fn new(log_dir: &std::path::Path) -> std::io::Result<Self> {
        use chrono::Datelike;
        let temp_dir = log_dir.to_path_buf();
        let now = chrono::Local::now();
        let timestamp = now.format("%Y%m%d_%H%M%S").to_string();
        let filename = format!("oxide_server_log_{}.log", timestamp);
        let path = temp_dir.join(filename);
        let file = std::fs::File::create(&path)?;
        Ok(Self {
            current_day: now.day(),
            file,
            temp_dir,
            current_path: path,
        })
    }

    pub fn write_log(&mut self, buf: &[u8]) -> std::io::Result<()> {
        use chrono::Datelike;
        use std::io::Write;
        let now = chrono::Local::now();
        let day = now.day();
        if day != self.current_day {
            let timestamp = now.format("%Y%m%d_%H%M%S").to_string();
            let filename = format!("oxide_server_log_{}.log", timestamp);
            let path = self.temp_dir.join(filename);
            self.file = std::fs::File::create(&path)?;
            self.current_path = path;
            self.current_day = day;
        }
        self.file.write_all(buf)?;
        self.file.flush()?;
        Ok(())
    }
}

#[derive(Clone)]
struct TracingWriter {
    writer: std::sync::Arc<std::sync::Mutex<RollingFileWriter>>,
}

impl std::io::Write for TracingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        guard.write_log(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
struct LogBroadcastWriter {
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl std::io::Write for LogBroadcastWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut b = self.buffer.lock().unwrap_or_else(|e| e.into_inner());
        b.extend_from_slice(buf);
        while let Some(pos) = b.iter().position(|&c| c == b'\n') {
            let line_bytes: Vec<u8> = b.drain(..=pos).collect();
            if let Ok(line) = std::str::from_utf8(&line_bytes) {
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                if !trimmed.is_empty() {
                    oxide_server::broadcast_server_log(trimmed.to_string());
                }
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut b = self.buffer.lock().unwrap_or_else(|e| e.into_inner());
        if !b.is_empty() {
            if let Ok(line) = std::str::from_utf8(&b) {
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                if !trimmed.is_empty() {
                    oxide_server::broadcast_server_log(trimmed.to_string());
                }
            }
            b.clear();
        }
        Ok(())
    }
}
