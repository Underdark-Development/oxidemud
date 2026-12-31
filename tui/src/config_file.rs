use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SpadeConfig {
    #[serde(default)]
    pub connection: ConnectionConfig,
    #[serde(default)]
    pub prefs: PrefsConfig,
    #[serde(default = "default_content_path")]
    pub content_path: String,
}

impl Default for SpadeConfig {
    fn default() -> Self {
        SpadeConfig {
            connection: ConnectionConfig::default(),
            prefs: PrefsConfig::default(),
            content_path: default_content_path(),
        }
    }
}

fn default_content_path() -> String {
    "content".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConnectionConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub tls: bool,
    #[serde(default)]
    pub api_key: Option<String>,
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        ConnectionConfig {
            host: default_host(),
            port: default_port(),
            tls: false,
            api_key: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PrefsConfig {
    #[serde(default = "default_true")]
    pub mouse: bool,
    #[serde(default = "default_scrollback")]
    pub scrollback_size: usize,
}

impl Default for PrefsConfig {
    fn default() -> Self {
        PrefsConfig {
            mouse: true,
            scrollback_size: 5000,
        }
    }
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

const fn default_port() -> u16 {
    8080
}

const fn default_true() -> bool {
    true
}

const fn default_scrollback() -> usize {
    5000
}

pub fn load_config() -> SpadeConfig {
    let config_path = dirs::config_dir().map(|p| p.join("spade").join("config.toml"));

    if let Some(path) = config_path
        && path.exists()
        && let Ok(content) = std::fs::read_to_string(&path)
        && let Ok(config) = toml::from_str(&content)
    {
        return config;
    }

    SpadeConfig::default()
}

pub fn save_config(config: &SpadeConfig) -> Result<(), std::io::Error> {
    if let Some(config_dir) = dirs::config_dir() {
        let spade_dir = config_dir.join("spade");
        std::fs::create_dir_all(&spade_dir)?;
        let config_file = spade_dir.join("config.toml");
        let tmp_file = spade_dir.join("config.toml.tmp");
        let toml_str = toml::to_string_pretty(config)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp_file, toml_str)?;
        #[cfg(unix)]
        if config.connection.api_key.is_some() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_file, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp_file, &config_file)?;
    }
    Ok(())
}

/// Persistent sidecar for in-memory builder drafts (unsaved new entities).
///
/// Drafts are keyed `"{category}/{id}"` and stored as JSON next to
/// `config.toml` so they survive an app restart. All I/O is best-effort:
/// failures are logged and never crash the builder.
pub mod drafts {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    fn drafts_path() -> Option<PathBuf> {
        dirs::config_dir().map(|p| p.join("spade").join("drafts.json"))
    }

    pub fn load() -> BTreeMap<String, String> {
        // Tests must never read or overwrite the user's own drafts.
        if cfg!(test) {
            return BTreeMap::new();
        }
        match drafts_path() {
            Some(path) => load_path(&path),
            None => BTreeMap::new(),
        }
    }

    pub fn save(drafts: &BTreeMap<String, String>) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        let Some(path) = drafts_path() else {
            return Err("cannot resolve config directory".to_string());
        };
        save_path(&path, drafts)
    }

    pub fn load_path(path: &Path) -> BTreeMap<String, String> {
        match std::fs::read_to_string(path) {
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => BTreeMap::new(),
        }
    }

    pub fn save_path(path: &Path, drafts: &BTreeMap<String, String>) -> Result<(), String> {
        let json = serde_json::to_string_pretty(drafts).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn save_and_load_roundtrip_on_temp_file() {
            let path =
                std::env::temp_dir().join(format!("spade_drafts_test_{}.json", std::process::id()));
            let map = BTreeMap::from([(
                "items/test_draft".to_string(),
                "name = \"Test\"\n".to_string(),
            )]);
            save_path(&path, &map).unwrap();
            assert_eq!(load_path(&path), map);
            let _ = std::fs::remove_file(&path);
        }

        #[test]
        fn load_missing_file_returns_empty() {
            let path = std::env::temp_dir().join("spade_drafts_does_not_exist.json");
            assert!(load_path(&path).is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_serialization_roundtrip() {
        let mut config = SpadeConfig::default();
        config.connection.host = "mud.example.com".into();
        config.connection.port = 8443;
        config.connection.tls = true;
        config.connection.api_key = Some("test_secret_key_123".into());

        let toml_str = toml::to_string_pretty(&config).unwrap();
        assert!(toml_str.contains("mud.example.com"));
        assert!(toml_str.contains("8443"));
        assert!(toml_str.contains("test_secret_key_123"));

        let loaded: SpadeConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(loaded.connection.host, "mud.example.com");
        assert_eq!(loaded.connection.port, 8443);
        assert!(loaded.connection.tls);
        assert_eq!(
            loaded.connection.api_key.as_deref(),
            Some("test_secret_key_123")
        );
    }
}
