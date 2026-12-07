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

    let (content_path, url, key) = resolve_connect_config(&args);

    eprintln!(
        "MCP server starting, content path: {}, url: {:?}, key: {}",
        content_path.display(),
        url,
        if key.is_some() { "[PRESENT]" } else { "[NONE]" }
    );

    let server = oxide_mcp::OxideMcpServer::new(content_path, url, key);
    server.run().await
}

fn resolve_connect_config(args: &[String]) -> (PathBuf, Option<String>, Option<String>) {
    let mut content_path = None;
    let mut url = None;
    let mut key = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--online" => {
                if url.is_none() {
                    url = Some("ws://127.0.0.1:8080/ws/rpc".to_string());
                }
                i += 1;
            }
            "--ws" => {
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    url = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    url = Some("ws://127.0.0.1:8080/ws/rpc".to_string());
                    i += 1;
                }
            }
            "--url" => {
                if i + 1 < args.len() {
                    url = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--key" => {
                if i + 1 < args.len() {
                    key = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            other => {
                content_path = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }

    let resolved_path = content_path.unwrap_or_else(|| PathBuf::from("content"));

    // CLI Flags > Environment Variables > Config File (mcp_config.toml)
    let resolved_url = url
        .or_else(|| std::env::var("OXIDE_WS_URL").ok())
        .or_else(|| std::env::var("OXIDE_API_URL").ok())
        .or_else(|| {
            read_mcp_config_toml("mcp_config.toml")
                .or_else(|| read_mcp_config_toml("content/mcp_config.toml"))
                .map(|c| c.url)
        });

    let resolved_key = key
        .or_else(|| std::env::var("OXIDE_API_KEY").ok())
        .or_else(|| {
            read_mcp_config_toml("mcp_config.toml")
                .or_else(|| read_mcp_config_toml("content/mcp_config.toml"))
                .map(|c| c.key)
        });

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

    (resolved_path, resolved_url, resolved_key)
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
