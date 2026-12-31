use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::OnceLock;

use serde::Deserialize;

/// Server log severity cutoff. Each level includes all more-severe levels above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl FromStr for LogLevel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "error" => Ok(Self::Error),
            "warn" | "warning" => Ok(Self::Warn),
            "info" => Ok(Self::Info),
            "debug" => Ok(Self::Debug),
            "trace" => Ok(Self::Trace),
            other => Err(format!(
                "invalid log level `{other}` (expected error, warn, info, debug, or trace)"
            )),
        }
    }
}

impl LogLevel {
    /// Canonical config spelling for this level.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    /// The corresponding `tracing` level filter for this severity cutoff.
    pub fn as_level_filter(&self) -> tracing::level_filters::LevelFilter {
        use tracing::level_filters::LevelFilter;
        match self {
            Self::Error => LevelFilter::ERROR,
            Self::Warn => LevelFilter::WARN,
            Self::Info => LevelFilter::INFO,
            Self::Debug => LevelFilter::DEBUG,
            Self::Trace => LevelFilter::TRACE,
        }
    }
}

/// Server log file rotation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogRotation {
    #[default]
    Daily,
    Hourly,
    Never,
}

impl FromStr for LogRotation {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "daily" => Ok(Self::Daily),
            "hourly" => Ok(Self::Hourly),
            "never" => Ok(Self::Never),
            other => Err(format!(
                "invalid log rotation `{other}` (expected daily, hourly, or never)"
            )),
        }
    }
}

impl LogRotation {
    /// Canonical config spelling for this rotation policy.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Hourly => "hourly",
            Self::Never => "never",
        }
    }
}

static CONFIG: OnceLock<ServerConfig> = OnceLock::new();
static INIT_WARNINGS: OnceLock<std::sync::Mutex<Vec<String>>> = OnceLock::new();
static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static BACKUP_DIR: OnceLock<PathBuf> = OnceLock::new();

fn record_init_warning(msg: String) {
    let lock = INIT_WARNINGS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut warnings = lock.lock().unwrap_or_else(|e| e.into_inner());
    warnings.push(msg);
}

/// Drain warnings buffered during [`init`] before the tracing subscriber is ready.
pub fn take_init_warnings() -> Vec<String> {
    let Some(lock) = INIT_WARNINGS.get() else {
        return Vec::new();
    };
    let mut warnings = lock.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *warnings)
}

/// Set the resolved log directory (called once from the server binary entrypoint).
pub fn set_log_dir(dir: PathBuf) {
    let _ = LOG_DIR.set(dir);
}

/// Resolved log directory, if set.
pub fn log_dir() -> Option<&'static Path> {
    LOG_DIR.get().map(|p| p.as_path())
}

/// Set the resolved database backup directory (called once from the server binary entrypoint).
pub fn set_backup_dir(dir: PathBuf) {
    let _ = BACKUP_DIR.set(dir);
}

/// Resolved database backup directory, defaulting to `data/backups` relative to CWD.
pub fn backup_dir() -> PathBuf {
    BACKUP_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("data/backups"))
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingConfig {
    #[serde(default = "default_log_retention_days")]
    pub retention_days: u32,
    #[serde(default)]
    pub rotation: LogRotation,
    #[serde(default = "default_log_level")]
    pub log_level: LogLevel,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            retention_days: 5,
            rotation: LogRotation::Daily,
            log_level: LogLevel::Info,
        }
    }
}

fn default_log_retention_days() -> u32 {
    5
}

fn default_log_level() -> LogLevel {
    LogLevel::Info
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TlsConfig {
    pub cert_path: Option<String>,
    pub key_path: Option<String>,
    pub acme_domain: Option<String>,
    pub acme_email: Option<String>,
    pub auto_dev_cert: Option<bool>,
    pub allow_insecure_http: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct McpApiConfig {
    #[serde(default = "default_mcp_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    #[serde(default = "default_mcp_max_body_bytes")]
    pub max_body_bytes: usize,
}

impl Default for McpApiConfig {
    fn default() -> Self {
        Self {
            enabled: default_mcp_enabled(),
            allowed_hosts: Vec::new(),
            max_body_bytes: default_mcp_max_body_bytes(),
        }
    }
}

fn default_mcp_enabled() -> bool {
    true
}

fn default_mcp_max_body_bytes() -> usize {
    2 * 1024 * 1024
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiConfig {
    #[serde(default = "default_api_enabled")]
    pub enabled: bool,
    #[serde(default = "default_api_bind_addr")]
    pub bind_addr: String,
    /// Trusted reverse-proxy peer IPs or CIDRs (e.g. `["127.0.0.1", "172.18.0.0/16"]`).
    /// Only when the TCP peer matches one of these entries will `CF-Connecting-IP` or
    /// `X-Forwarded-For` be trusted for per-client API rate limiting.
    #[serde(default)]
    pub trusted_proxies: Vec<String>,
    #[serde(default)]
    pub tls: TlsConfig,
    #[serde(default)]
    pub mcp: McpApiConfig,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind_addr: "127.0.0.1:8080".to_string(),
            trusted_proxies: Vec::new(),
            tls: TlsConfig::default(),
            mcp: McpApiConfig::default(),
        }
    }
}

fn default_api_enabled() -> bool {
    true
}

fn default_api_bind_addr() -> String {
    "127.0.0.1:8080".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct WebSocketConfig {
    #[serde(default = "default_ws_enabled")]
    pub enabled: bool,
    #[serde(default = "default_ws_ping_interval_secs")]
    pub ping_interval_secs: u64,
    #[serde(default = "default_ws_max_message_size")]
    pub max_message_size_bytes: usize,
}

impl Default for WebSocketConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ping_interval_secs: 30,
            max_message_size_bytes: 65536,
        }
    }
}

fn default_ws_enabled() -> bool {
    true
}

fn default_ws_ping_interval_secs() -> u64 {
    30
}

fn default_ws_max_message_size() -> usize {
    65536
}

/// Server shutdown behaviour configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct ShutdownConfig {
    /// Upper bound, in minutes, for accepted delayed shutdown requests.
    #[serde(default = "default_max_delay_mins")]
    pub max_delay_mins: u32,
    /// Minutes before a scheduled shutdown/restart during which non-Immortal
    /// logins are blocked (0 disables login lockout).
    #[serde(default = "default_login_lockout_mins")]
    pub login_lockout_mins: u32,
}

impl Default for ShutdownConfig {
    fn default() -> Self {
        Self {
            max_delay_mins: default_max_delay_mins(),
            login_lockout_mins: default_login_lockout_mins(),
        }
    }
}

fn default_max_delay_mins() -> u32 {
    300
}

fn default_login_lockout_mins() -> u32 {
    5
}

pub const CURRENT_CONFIG_VERSION: u32 = oxide_core::content_version::CURRENT_CONFIG_VERSION;

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub config_version: Option<u32>,
    #[serde(alias = "server_name")]
    pub realm_name: String,
    #[serde(default, alias = "server_url")]
    pub realm_url: Option<String>,
    #[serde(default, alias = "server_version")]
    pub realm_version: Option<String>,
    pub max_clients: u16,
    #[serde(default = "default_prompt")]
    pub default_prompt: String,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(default)]
    pub api: ApiConfig,
    #[serde(default)]
    pub websocket: WebSocketConfig,
    #[serde(default)]
    pub time: oxide_core::TimeConfig,
    #[serde(default)]
    pub shutdown: ShutdownConfig,
}

fn default_prompt() -> String {
    "<%hhp %hmhp> ".to_string()
}

fn sanitize_config(mut config: ServerConfig) -> ServerConfig {
    if config.max_clients == 0 {
        record_init_warning("max_clients cannot be 0; falling back to default (256)".to_string());
        config.max_clients = 256;
    }
    config
}

pub fn init(path: &Path) {
    let content = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            record_init_warning(format!(
                "Failed to read config at {}: {e}; using defaults",
                path.display()
            ));
            String::new()
        }
    };

    if !content.is_empty() {
        match check_config_table(&content) {
            Ok(warnings) => {
                for w in warnings {
                    record_init_warning(format!("{}: {w}", path.display()));
                }
            }
            Err(e) => {
                record_init_warning(format!(
                    "Config validation error in {}: {e}",
                    path.display()
                ));
            }
        }
    }

    let config: ServerConfig = if content.is_empty() {
        ServerConfig {
            config_version: Some(CURRENT_CONFIG_VERSION),
            realm_name: "Oxide MUD".to_string(),
            realm_url: None,
            realm_version: None,
            max_clients: 256,
            default_prompt: default_prompt(),
            logging: LoggingConfig::default(),
            api: ApiConfig::default(),
            websocket: WebSocketConfig::default(),
            time: oxide_core::TimeConfig::default(),
            shutdown: ShutdownConfig::default(),
        }
    } else {
        toml::from_str(&content).unwrap_or_else(|e| {
            record_init_warning(format!(
                "Failed to parse config at {}: {e}; using defaults",
                path.display()
            ));
            ServerConfig {
                config_version: Some(CURRENT_CONFIG_VERSION),
                realm_name: "Oxide MUD".to_string(),
                realm_url: None,
                realm_version: None,
                max_clients: 256,
                default_prompt: default_prompt(),
                logging: LoggingConfig::default(),
                api: ApiConfig::default(),
                websocket: WebSocketConfig::default(),
                time: oxide_core::TimeConfig::default(),
                shutdown: ShutdownConfig::default(),
            }
        })
    };

    let config = sanitize_config(config);

    CONFIG.set(config).unwrap_or_else(|_| {
        record_init_warning("Config already initialized".to_string());
    });
}

pub fn get() -> &'static ServerConfig {
    CONFIG.get().expect("ServerConfig not initialized")
}

/// Maximum allowed shutdown delay in minutes, falling back to the default
/// when the config has not been initialized (e.g. in unit tests).
pub fn shutdown_max_delay_mins() -> u32 {
    CONFIG
        .get()
        .map(|c| c.shutdown.max_delay_mins)
        .unwrap_or_else(|| ShutdownConfig::default().max_delay_mins)
}

/// Login lockout threshold in minutes before a scheduled shutdown/restart,
/// falling back to the default when config has not been initialized.
pub fn shutdown_login_lockout_mins() -> u32 {
    CONFIG
        .get()
        .map(|c| c.shutdown.login_lockout_mins)
        .unwrap_or_else(|| ShutdownConfig::default().login_lockout_mins)
}

impl ServerConfig {
    /// Compute the allowed `Host` header list for the embedded Streamable HTTP
    /// `/mcp` endpoint (DNS rebinding protection). Always includes loopback
    /// hosts, plus any host extracted from `realm_url`, `api.tls.acme_domain`,
    /// and explicit `api.mcp.allowed_hosts`.
    pub fn mcp_allowed_hosts(&self) -> Vec<String> {
        build_mcp_allowed_hosts(
            self.realm_url.as_deref(),
            self.api.tls.acme_domain.as_deref(),
            &self.api.mcp.allowed_hosts,
        )
    }
}

/// Extract a bare host (preserving bracketed IPv6) from a URL or hostname string.
fn extract_host(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let without_scheme = s.split_once("://").map(|(_, rest)| rest).unwrap_or(s);
    let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, rest)| rest)
        .unwrap_or(authority);
    if host_port.is_empty() {
        return None;
    }
    let host = if host_port.starts_with('[') {
        host_port
            .find(']')
            .map(|end| &host_port[..=end])
            .unwrap_or(host_port)
    } else {
        host_port
            .split_once(':')
            .map(|(h, _)| h)
            .unwrap_or(host_port)
    };
    let trimmed = host.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_ascii_lowercase())
    }
}

pub fn build_mcp_allowed_hosts(
    realm_url: Option<&str>,
    acme_domain: Option<&str>,
    configured: &[String],
) -> Vec<String> {
    let mut hosts = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    let mut push_unique = |candidate: &str| {
        let lower = candidate.trim().to_ascii_lowercase();
        if !lower.is_empty() && !hosts.iter().any(|h| h.eq_ignore_ascii_case(&lower)) {
            hosts.push(lower);
        }
    };
    if let Some(url) = realm_url
        && let Some(host) = extract_host(url)
    {
        push_unique(&host);
    }
    if let Some(domain) = acme_domain
        && let Some(host) = extract_host(domain)
    {
        push_unique(&host);
    }
    for entry in configured {
        let trimmed = entry.trim();
        if !trimmed.is_empty() {
            push_unique(trimmed);
        }
    }
    hosts
}

/// Configured WebSocket keepalive ping interval in seconds, falling back to the
/// default when config has not been initialized or was set to 0.
pub fn websocket_ping_interval_secs() -> u64 {
    CONFIG
        .get()
        .map(|c| c.websocket.ping_interval_secs)
        .filter(|&secs| secs > 0)
        .unwrap_or_else(default_ws_ping_interval_secs)
}

/// Non-fatal warnings emitted during strict config validation.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConfigValidation {
    pub warnings: Vec<String>,
}

const KNOWN_CONFIG_KEYS: &[&str] = &[
    "config_version",
    "realm_name",
    "realm_url",
    "realm_version",
    "max_clients",
    "default_prompt",
    "logging",
    "api",
    "websocket",
    "time",
    "shutdown",
];

const LEGACY_CONFIG_ALIASES: &[(&str, &str)] = &[
    ("server_name", "realm_name"),
    ("server_url", "realm_url"),
    ("server_version", "realm_version"),
];

fn check_config_table(raw: &str) -> Result<Vec<String>, String> {
    let table: toml::Table = toml::from_str(raw).map_err(|e| e.to_string())?;

    if let Some(ver_val) = table.get("config_version") {
        match ver_val {
            toml::Value::Integer(n) if *n >= 0 && *n <= u32::MAX as i64 => {
                let v = *n as u32;
                if v > CURRENT_CONFIG_VERSION {
                    return Err(format!(
                        "unsupported config_version {v} (engine supports up to {CURRENT_CONFIG_VERSION}); upgrade oxide-server"
                    ));
                }
            }
            toml::Value::Integer(n) => {
                return Err(format!(
                    "invalid config_version {n} (expected non-negative integer)"
                ));
            }
            other => {
                return Err(format!(
                    "invalid config_version (expected integer, found {})",
                    other.type_str()
                ));
            }
        }
    }

    let mut warnings = Vec::new();
    for key in table.keys() {
        if let Some((_, modern)) = LEGACY_CONFIG_ALIASES.iter().find(|(old, _)| *old == key) {
            warnings.push(format!(
                "deprecated key `{key}` — use `{modern}` (or run `oxide-server --migrate-content --write`)"
            ));
        } else if !KNOWN_CONFIG_KEYS.contains(&key.as_str()) {
            warnings.push(format!("unknown top-level key `{key}` will be ignored"));
        }
    }

    Ok(warnings)
}

/// Strictly parse a `server.toml` file for preflight validation.
///
/// Unlike `init`, this does not fall back to defaults on error and does not
/// touch the global config — it returns the parse/version error or non-fatal
/// deprecation/unknown-key warnings for reporting.
pub fn validate_file(path: &Path) -> Result<ConfigValidation, String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let warnings = check_config_table(&content)
        .map_err(|e| format!("failed to validate {}: {e}", path.display()))?;
    toml::from_str::<ServerConfig>(&content)
        .map(|_| ConfigValidation { warnings })
        .map_err(|e| format!("failed to parse {}: {e}", path.display()))
}

pub fn prune_old_logs(retention_days: u32, log_dir: &Path) {
    let entries = match std::fs::read_dir(log_dir) {
        Ok(e) => e,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(
                    dir = %log_dir.display(),
                    error = %e,
                    "Failed to read log directory for pruning"
                );
            }
            return;
        }
    };
    let now = std::time::SystemTime::now();
    let max_age = std::time::Duration::from_secs(retention_days as u64 * 24 * 60 * 60);

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && let Some(filename) = path.file_name().and_then(|f| f.to_str())
            && (filename.starts_with("oxide_server_log_") || filename.starts_with("oxidemud_"))
            && filename.ends_with(".log")
            && let Ok(metadata) = entry.metadata()
            && let Ok(modified) = metadata.modified()
            && let Ok(age) = now.duration_since(modified)
            && age >= max_age
        {
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    tracing::info!("Pruned expired server log: {}", path.display());
                }
                Err(e) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %e,
                        "Failed to prune expired server log"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn test_pruning_old_logs() {
        let temp_dir = std::env::temp_dir();
        let log_dir = temp_dir.join(format!("oxide_log_test_{}", fastrand::u64(..)));
        std::fs::create_dir_all(&log_dir).unwrap();
        let path = log_dir.join(format!(
            "oxide_server_log_test_unit_prune_{}.log",
            fastrand::u64(..)
        ));

        // Ensure clean state
        let _ = std::fs::remove_file(&path);

        // Create the file
        let _file = File::create(&path).unwrap();
        assert!(path.exists());

        // Prune with 0 days retention (deletes immediately)
        prune_old_logs(0, &log_dir);

        // Verify the file was pruned
        assert!(!path.exists());

        // Clean up the test dir
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn test_realm_config_keys_and_legacy_aliases() {
        let modern = r#"
realm_name = "Aethelgard"
realm_url = "https://aethelgard.example.com"
realm_version = "1.2.3"
max_clients = 128
"#;
        let parsed: ServerConfig =
            toml::from_str(modern).expect("modern realm_* keys should parse");
        assert_eq!(parsed.realm_name, "Aethelgard");
        assert_eq!(
            parsed.realm_url.as_deref(),
            Some("https://aethelgard.example.com")
        );
        assert_eq!(parsed.realm_version.as_deref(), Some("1.2.3"));

        let legacy = r#"
server_name = "Legacy Realm"
server_url = "https://legacy.example.com"
server_version = "0.9.0"
max_clients = 64
"#;
        let parsed_legacy: ServerConfig =
            toml::from_str(legacy).expect("legacy server_* aliases should parse");
        assert_eq!(parsed_legacy.realm_name, "Legacy Realm");
        assert_eq!(
            parsed_legacy.realm_url.as_deref(),
            Some("https://legacy.example.com")
        );
        assert_eq!(parsed_legacy.realm_version.as_deref(), Some("0.9.0"));
    }

    #[test]
    fn test_config_version_and_unknown_key_checks() {
        let dir = std::env::temp_dir().join(format!("oxide_cfg_val_{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.toml");

        std::fs::write(
            &path,
            "config_version = 1\nrealm_name = \"Test\"\nmax_clients = 32\nextra_bogus = true\n",
        )
        .unwrap();
        let validation = validate_file(&path).expect("unknown key should still validate");
        assert!(
            validation
                .warnings
                .iter()
                .any(|w| w.contains("extra_bogus"))
        );

        std::fs::write(&path, "server_name = \"Legacy\"\nmax_clients = 32\n").unwrap();
        let legacy_val = validate_file(&path).expect("legacy keys should warn, not fail");
        assert!(
            legacy_val
                .warnings
                .iter()
                .any(|w| w.contains("deprecated key `server_name`"))
        );

        std::fs::write(
            &path,
            "config_version = 99\nrealm_name = \"Future\"\nmax_clients = 32\n",
        )
        .unwrap();
        let err = validate_file(&path).unwrap_err();
        assert!(err.contains("99"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sanitize_config_guards_zero_max_clients() {
        let zeroed: ServerConfig =
            toml::from_str("realm_name = \"Test\"\nmax_clients = 0\n").unwrap();
        let sanitized = sanitize_config(zeroed);
        assert_eq!(sanitized.max_clients, 256);

        let nonzero: ServerConfig =
            toml::from_str("realm_name = \"Test\"\nmax_clients = 64\n").unwrap();
        let kept = sanitize_config(nonzero);
        assert_eq!(kept.max_clients, 64);
    }

    #[test]
    fn test_log_rotation_parsing() {
        let default_cfg: ServerConfig =
            toml::from_str("realm_name = \"Test\"\nmax_clients = 64\n").unwrap();
        assert_eq!(default_cfg.logging.rotation, LogRotation::Daily);

        for (raw, expected) in [
            ("daily", LogRotation::Daily),
            ("hourly", LogRotation::Hourly),
            ("never", LogRotation::Never),
        ] {
            let cfg: ServerConfig = toml::from_str(&format!(
                "realm_name = \"Test\"\nmax_clients = 64\n[logging]\nrotation = \"{raw}\"\n"
            ))
            .unwrap();
            assert_eq!(cfg.logging.rotation, expected);
            assert_eq!(cfg.logging.rotation.as_str(), raw);
            assert_eq!(LogRotation::from_str(raw).unwrap(), expected);
        }

        let err = toml::from_str::<ServerConfig>(
            "realm_name = \"Test\"\nmax_clients = 64\n[logging]\nrotation = \"weekly\"\n",
        );
        assert!(err.is_err());

        let dir = std::env::temp_dir().join(format!("oxide_rot_val_{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.toml");
        std::fs::write(
            &path,
            "realm_name = \"Test\"\nmax_clients = 64\n[logging]\nrotation = \"weekly\"\n",
        )
        .unwrap();
        assert!(validate_file(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_mcp_api_config_defaults_and_allowed_hosts() {
        let cfg: ServerConfig =
            toml::from_str("realm_name = \"Test\"\nmax_clients = 64\n").unwrap();
        assert!(cfg.api.mcp.enabled);
        assert_eq!(cfg.api.mcp.max_body_bytes, 2 * 1024 * 1024);
        assert!(cfg.api.mcp.allowed_hosts.is_empty());
        assert_eq!(
            cfg.mcp_allowed_hosts(),
            vec!["localhost", "127.0.0.1", "::1"]
        );

        let custom: ServerConfig = toml::from_str(
            r#"
            realm_name = "Test"
            realm_url = "https://MUD.Example.com:8443/play"
            max_clients = 64

            [api.tls]
            acme_domain = "acme.example.com"

            [api.mcp]
            enabled = false
            allowed_hosts = ["extra.example.com", "mud.example.com"]
            max_body_bytes = 524288
            "#,
        )
        .unwrap();
        assert!(!custom.api.mcp.enabled);
        assert_eq!(custom.api.mcp.max_body_bytes, 524288);
        assert_eq!(
            custom.mcp_allowed_hosts(),
            vec![
                "localhost",
                "127.0.0.1",
                "::1",
                "mud.example.com",
                "acme.example.com",
                "extra.example.com",
            ]
        );
    }
}
