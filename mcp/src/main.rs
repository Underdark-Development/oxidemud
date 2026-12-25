use std::path::PathBuf;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("OxideMUD MCP Server v{}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    if args.get(1).map(String::as_str) == Some("migrate-content") {
        std::process::exit(run_migrate_content(&args[2..]));
    }

    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!(
            "Usage: oxide-mcp [content_path] [--online] [--ws <url>] [--url <url>] [--key <key>]\n\
             Subcommands: migrate-content [path] [--config server.toml]"
        );
        std::process::exit(0);
    }

    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();

    let (content_path, url, key) = match resolve_connect_config(&args) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(2);
        }
    };

    eprintln!(
        "MCP server starting, content path: {}, url: {:?}, key: {}",
        content_path.display(),
        url,
        if key.is_some() { "[PRESENT]" } else { "[NONE]" }
    );

    let server = oxide_mcp::OxideMcpServer::new(content_path, url, key);
    server.run().await
}

const PLACEHOLDER_API_KEY: &str = "REPLACE_WITH_YOUR_API_KEY";

fn is_placeholder_or_empty_key(key: &str) -> bool {
    let trimmed = key.trim();
    trimmed.is_empty() || trimmed == PLACEHOLDER_API_KEY
}

fn resolve_connect_config(
    args: &[String],
) -> Result<(PathBuf, Option<String>, Option<String>), String> {
    let env_ws_url = std::env::var("OXIDE_WS_URL").ok();
    let env_api_url = std::env::var("OXIDE_API_URL").ok();
    let env_api_key = std::env::var("OXIDE_API_KEY").ok();
    let file_cfg = read_mcp_config_toml("mcp_config.toml")
        .or_else(|| read_mcp_config_toml("content/mcp_config.toml"));
    resolve_connect_config_with(args, env_ws_url, env_api_url, env_api_key, file_cfg)
}

fn resolve_connect_config_with(
    args: &[String],
    env_ws_url: Option<String>,
    env_api_url: Option<String>,
    env_api_key: Option<String>,
    file_cfg: Option<McpConfigToml>,
) -> Result<(PathBuf, Option<String>, Option<String>), String> {
    let mut content_path = None;
    let mut cli_url = None;
    let mut cli_key = None;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-h" || arg == "--help" {
            return Err(
                "Usage: oxide-mcp [content_path] [--online] [--ws <url>] [--url <url>] [--key <key>]\n\
                 Subcommands: migrate-content [path] [--config server.toml]"
                    .to_string(),
            );
        }
        if let Some(val) = arg.strip_prefix("--url=") {
            cli_url = Some(val.to_string());
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--ws=") {
            cli_url = Some(val.to_string());
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--key=") {
            cli_key = Some(val.to_string());
            i += 1;
            continue;
        }
        match arg {
            "--online" => {
                if cli_url.is_none() {
                    cli_url = Some("ws://127.0.0.1:8080/ws/rpc".to_string());
                }
                i += 1;
            }
            "--ws" => {
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    cli_url = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    cli_url = Some("ws://127.0.0.1:8080/ws/rpc".to_string());
                    i += 1;
                }
            }
            "--url" => {
                if i + 1 < args.len()
                    && !args[i + 1].trim().is_empty()
                    && !args[i + 1].starts_with('-')
                {
                    cli_url = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("--url requires a non-empty URL argument".to_string());
                }
            }
            "--key" => {
                if i + 1 < args.len() {
                    cli_key = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err("--key requires an API key argument".to_string());
                }
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag: {other} (try --help)"));
            }
            other => {
                content_path = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }

    let resolved_path = content_path.unwrap_or_else(|| PathBuf::from("content"));

    if let Some(ref k) = cli_key {
        if is_placeholder_or_empty_key(k) {
            return Err("explicit --key is empty or uses the placeholder value".to_string());
        }
    }
    if let Some(ref k) = env_api_key {
        if is_placeholder_or_empty_key(k) {
            return Err("OXIDE_API_KEY is empty or uses the placeholder value".to_string());
        }
    }

    let valid_file_cfg = file_cfg.and_then(|cfg| {
        if is_placeholder_or_empty_key(&cfg.key) || cfg.url.trim().is_empty() {
            eprintln!(
                "Warning: ignoring mcp_config.toml because its key is empty or placeholder ({PLACEHOLDER_API_KEY}); running in offline mode unless CLI/env credentials are provided."
            );
            None
        } else {
            Some(cfg)
        }
    });

    let explicit_url = cli_url.or(env_ws_url).or(env_api_url);
    let explicit_url_present = explicit_url.is_some();

    // CLI Flags > Environment Variables > Valid Config File (mcp_config.toml)
    let resolved_url = explicit_url.or_else(|| valid_file_cfg.as_ref().map(|c| c.url.clone()));
    let resolved_key = cli_key
        .or(env_api_key)
        .or_else(|| valid_file_cfg.map(|c| c.key));

    if explicit_url_present && resolved_key.is_none() {
        return Err(
            "online URL configured without a valid API key (pass --key or set OXIDE_API_KEY)"
                .to_string(),
        );
    }

    // Normalize any legacy http(s) API base URL to a WebSocket scheme so it can
    // be handed to `RpcClient::connect` (which requires ws:// or wss://). A base
    // URL with no path (scheme + host[:port] only) is assumed to be a legacy
    // REST base and gets the JSON-RPC bridge path appended; a URL that already
    // carries a path is left as-is (the caller supplied a full endpoint).
    let resolved_url = resolved_url.map(|u| {
        let (scheme, rest) = if let Some(r) = u.strip_prefix("http://") {
            ("ws://", r)
        } else if let Some(r) = u.strip_prefix("https://") {
            ("wss://", r)
        } else {
            return u;
        };
        if rest.contains('/') {
            format!("{scheme}{rest}")
        } else {
            format!("{scheme}{rest}/ws/rpc")
        }
    });

    Ok((resolved_path, resolved_url, resolved_key))
}

#[derive(serde::Deserialize)]
struct McpConfigToml {
    url: String,
    key: String,
}

fn read_mcp_config_toml(path: &str) -> Option<McpConfigToml> {
    let content = std::fs::read_to_string(path).ok()?;
    toml::from_str(&content).ok()
}

fn run_migrate_content(args: &[String]) -> i32 {
    let mut write = false;
    let mut config_path: Option<PathBuf> = None;
    let mut content_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: oxide-mcp migrate-content [--write] [--config <server.toml>] [content_dir]\n\n\
                     Migrates TOML templates (and optionally server.toml) to the current format_version\n\
                     while preserving comments and refusing downgrades. Defaults to dry-run."
                );
                return 0;
            }
            "--write" => {
                write = true;
                i += 1;
            }
            "--config" => {
                if i + 1 >= args.len() {
                    eprintln!("Error: --config requires a path argument");
                    return 2;
                }
                config_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            arg if arg.starts_with("--config=") => {
                config_path = Some(PathBuf::from(&arg["--config=".len()..]));
                i += 1;
            }
            other if !other.starts_with('-') => {
                content_path = Some(PathBuf::from(other));
                i += 1;
            }
            unknown => {
                eprintln!("Error: unknown flag `{unknown}`");
                return 2;
            }
        }
    }

    let content_dir = content_path.unwrap_or_else(|| PathBuf::from("content"));
    let mode_label = if write { "WRITE" } else { "DRY-RUN" };
    println!(
        "OxideMUD migrate-content [{mode_label}] — {}",
        content_dir.display()
    );

    let mut report = oxide_core::content_version::migrate_content_dir(&content_dir, write);
    if let Some(ref cfg) = config_path {
        match oxide_core::content_version::migrate_server_config(cfg, write) {
            Ok(Some(change)) => report.changes.push(change),
            Ok(None) => report.skipped_up_to_date += 1,
            Err(e) => report.errors.push(e),
        }
    }

    for ch in &report.changes {
        let notes = ch.notes.join(", ");
        println!(
            "  [{}] {} ({}) v{} -> v{}: {}",
            if write { "updated" } else { "plan" },
            ch.path.display(),
            ch.category,
            ch.from_version,
            ch.to_version,
            notes
        );
    }

    for err in &report.errors {
        eprintln!("  [error] {err}");
    }

    println!(
        "Summary: {} {}, {} already up-to-date, {} error(s).",
        report.changes.len(),
        if write { "updated" } else { "pending" },
        report.skipped_up_to_date,
        report.errors.len()
    );

    if report.errors.is_empty() {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(val: &str) -> String {
        val.to_string()
    }

    #[test]
    fn resolve_connect_config_defaults_to_offline() {
        let args = vec![s("oxide-mcp")];
        let (path, url, key) = resolve_connect_config_with(&args, None, None, None, None).unwrap();
        assert_eq!(path, PathBuf::from("content"));
        assert!(url.is_none());
        assert!(key.is_none());
    }

    #[test]
    fn resolve_connect_config_ignores_placeholder_key_in_config_toml() {
        let args = vec![s("oxide-mcp")];
        let cfg = Some(McpConfigToml {
            url: s("ws://127.0.0.1:8080/ws/rpc"),
            key: s("REPLACE_WITH_YOUR_API_KEY"),
        });
        let (_path, url, key) = resolve_connect_config_with(&args, None, None, None, cfg).unwrap();
        assert!(url.is_none());
        assert!(key.is_none());
    }

    #[test]
    fn resolve_connect_config_rejects_explicit_url_without_valid_key() {
        let args = vec![s("oxide-mcp"), s("--url"), s("ws://127.0.0.1:8080/ws/rpc")];
        let cfg = Some(McpConfigToml {
            url: s("ws://127.0.0.1:8080/ws/rpc"),
            key: s("REPLACE_WITH_YOUR_API_KEY"),
        });
        let err = resolve_connect_config_with(&args, None, None, None, cfg).unwrap_err();
        assert!(err.contains("API key"));
    }

    #[test]
    fn resolve_connect_config_rejects_explicit_placeholder_key() {
        let args = vec![
            s("oxide-mcp"),
            s("--online"),
            s("--key"),
            s("REPLACE_WITH_YOUR_API_KEY"),
        ];
        let err = resolve_connect_config_with(&args, None, None, None, None).unwrap_err();
        assert!(err.contains("placeholder"));
    }

    #[test]
    fn resolve_connect_config_normalizes_http_and_uses_valid_credentials() {
        let args = vec![
            s("oxide-mcp"),
            s("custom_content"),
            s("--url"),
            s("https://mud.example.com"),
            s("--key"),
            s("real-secret-key"),
        ];
        let (path, url, key) = resolve_connect_config_with(&args, None, None, None, None).unwrap();
        assert_eq!(path, PathBuf::from("custom_content"));
        assert_eq!(url.as_deref(), Some("wss://mud.example.com/ws/rpc"));
        assert_eq!(key.as_deref(), Some("real-secret-key"));
    }
}
