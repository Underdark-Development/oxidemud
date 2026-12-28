use std::path::PathBuf;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("OxideMUD MCP Server v{}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!(
            "Usage: oxide-mcp [content_path]\n\n\
             Runs the offline OxideMUD MCP server over stdio against a local content/ directory.\n\
             For live servers, connect your MCP client directly to oxide-server's /mcp endpoint."
        );
        std::process::exit(0);
    }

    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();

    let content_path = match resolve_content_path(&args) {
        Ok(path) => path,
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(2);
        }
    };

    eprintln!(
        "MCP server starting (offline stdio mode), content path: {}",
        content_path.display()
    );

    let server = oxide_mcp::OxideMcpServer::new(content_path);
    server.run().await
}

fn is_legacy_online_flag(arg: &str) -> bool {
    matches!(arg, "--online" | "--ws" | "--url" | "--key")
        || arg.starts_with("--ws=")
        || arg.starts_with("--url=")
        || arg.starts_with("--key=")
}

fn resolve_content_path(args: &[String]) -> Result<PathBuf, String> {
    let mut content_path = None;

    for arg in &args[1..] {
        if is_legacy_online_flag(arg) {
            return Err(format!(
                "'{arg}' has been removed; connect your MCP client directly to oxide-server's Streamable HTTP /mcp endpoint instead"
            ));
        }
        if arg.starts_with('-') {
            return Err(format!("Unknown flag: {arg} (try --help)"));
        }
        if content_path.is_some() {
            return Err(format!("Unexpected extra argument: {arg} (try --help)"));
        }
        content_path = Some(PathBuf::from(arg));
    }

    Ok(content_path.unwrap_or_else(|| PathBuf::from("content")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(val: &str) -> String {
        val.to_string()
    }

    #[test]
    fn resolve_content_path_defaults_to_content() {
        let args = vec![s("oxide-mcp")];
        assert_eq!(
            resolve_content_path(&args).unwrap(),
            PathBuf::from("content")
        );
    }

    #[test]
    fn resolve_content_path_accepts_custom_directory() {
        let args = vec![s("oxide-mcp"), s("custom_content")];
        assert_eq!(
            resolve_content_path(&args).unwrap(),
            PathBuf::from("custom_content")
        );
    }

    #[test]
    fn resolve_content_path_rejects_legacy_online_flags() {
        for flag in [
            "--online",
            "--ws",
            "--ws=ws://127.0.0.1:8080/ws/rpc",
            "--url",
            "--url=https://mud.example.com",
            "--key",
            "--key=secret",
        ] {
            let args = vec![s("oxide-mcp"), s(flag)];
            let err = resolve_content_path(&args).unwrap_err();
            assert!(
                err.contains("/mcp"),
                "expected /mcp guidance for '{flag}', got: {err}"
            );
        }
    }

    #[test]
    fn resolve_content_path_rejects_unknown_flags_and_extra_args() {
        let unknown = vec![s("oxide-mcp"), s("--bogus")];
        assert!(
            resolve_content_path(&unknown)
                .unwrap_err()
                .contains("Unknown flag")
        );

        let extra = vec![s("oxide-mcp"), s("dir_a"), s("dir_b")];
        assert!(
            resolve_content_path(&extra)
                .unwrap_err()
                .contains("Unexpected extra argument")
        );
    }
}
