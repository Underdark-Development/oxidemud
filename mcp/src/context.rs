use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use oxide_ws_rpc::{RpcClient, RpcError};

use crate::backend::InProcessRpcBackend;
use crate::content;
use crate::params::LoadedPlayer;
use crate::store::{CachedSnapshot, SnapshotCache};

const OFFLINE_ERR: &str = "Offline mode: cannot fetch real player data. Provide --url and --key to connect to the MUD server.";

/// Render a sorted `label:` block of id → name entries (used by list tools).
pub(crate) fn entity_list(items: &HashMap<String, impl AsRef<str>>, label: &str) -> String {
    if items.is_empty() {
        return format!("No {} found.", label);
    }
    let mut ids: Vec<&String> = items.keys().collect();
    ids.sort();
    let mut out = format!("{}:\n", label);
    for id in ids {
        out.push_str(&format!("  {id}: {}\n", items[id].as_ref()));
    }
    out.trim().to_string()
}

pub(crate) type RpcPool = Arc<tokio::sync::Mutex<Option<Arc<RpcClient>>>>;

#[derive(Debug)]
pub(crate) enum RpcCallError {
    Connect(String),
    Rpc(Box<RpcError>),
}

#[derive(Clone, Copy)]
pub(crate) struct HandlerContext<'a> {
    content_path: &'a Path,
    api_url: &'a Option<String>,
    api_key: &'a Option<String>,
    rpc_pool: &'a RpcPool,
    snapshot_cache: Option<&'a SnapshotCache>,
    in_process: Option<&'a Arc<dyn InProcessRpcBackend>>,
}

impl<'a> HandlerContext<'a> {
    pub(crate) fn new(
        content_path: &'a Path,
        api_url: &'a Option<String>,
        api_key: &'a Option<String>,
        rpc_pool: &'a RpcPool,
    ) -> Self {
        Self {
            content_path,
            api_url,
            api_key,
            rpc_pool,
            snapshot_cache: None,
            in_process: None,
        }
    }
    pub(crate) fn with_snapshot_cache(mut self, cache: &'a SnapshotCache) -> Self {
        self.snapshot_cache = Some(cache);
        self
    }
    pub(crate) fn with_in_process(mut self, backend: &'a Arc<dyn InProcessRpcBackend>) -> Self {
        self.in_process = Some(backend);
        self
    }
    pub(crate) fn snapshot_cache(&self) -> Option<&'a SnapshotCache> {
        self.snapshot_cache
    }
    pub(crate) async fn invalidate_snapshot(&self) {
        if let Some(cache) = self.snapshot_cache {
            *cache.lock().await = None;
        }
    }
    pub(crate) fn content_path(&self) -> &Path {
        self.content_path
    }
    pub(crate) async fn load_snapshot(&self) -> Result<CachedSnapshot, String> {
        crate::store::load_snapshot(self).await
    }
    pub(crate) async fn load(
        &self,
    ) -> Result<(oxide_core::templates::TemplateRegistry, content::FileMap), String> {
        let snap = self.load_snapshot().await?;
        Ok((snap.registry, snap.file_map))
    }
    pub(crate) fn validate_id(&self, id: &str) -> Result<(), String> {
        content::validate_content_id(id)
    }
    pub(crate) fn validate_and_contain(&self, id: &str, path: &Path) -> Result<(), String> {
        content::validate_content_id(id)?;
        content::assert_within_content_dir(self.content_path, path)
    }

    /// Resolve the configured API credentials, or return an offline-mode error.
    fn creds(&self) -> Result<(&str, &str), String> {
        match (self.api_url.as_deref(), self.api_key.as_deref()) {
            (Some(u), Some(k)) => Ok((u, k)),
            _ => Err(OFFLINE_ERR.to_string()),
        }
    }

    /// Whether an online backend is configured (in-process server or WS URL + key).
    pub(crate) fn has_creds(&self) -> bool {
        self.in_process.is_some() || (self.api_url.is_some() && self.api_key.is_some())
    }

    /// Return the pooled WS RPC client, lazily connecting on first use.
    pub(crate) async fn rpc(&self) -> Result<Arc<RpcClient>, String> {
        let mut guard = self.rpc_pool.lock().await;
        if let Some(ref existing) = *guard {
            return Ok(Arc::clone(existing));
        }
        let (url, key) = self.creds()?;
        let client = RpcClient::connect(url, Some(key))
            .await
            .map(Arc::new)
            .map_err(|e| format!("Failed to connect to MUD server: {e}"))?;
        *guard = Some(Arc::clone(&client));
        drop(guard);
        if let Some(cache) = self.snapshot_cache {
            *cache.lock().await = None;
        }
        Ok(client)
    }

    /// Evict `failed` from the cache only if it is still the active instance.
    pub(crate) async fn invalidate_rpc(&self, failed: &Arc<RpcClient>) {
        let mut guard = self.rpc_pool.lock().await;
        if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, failed)) {
            *guard = None;
        }
    }

    /// Invoke a JSON-RPC method over the in-process backend (when embedded in
    /// `oxide-server`) or the pooled WS client, transparently reconnecting once
    /// if the cached WS transport was closed or dropped — ONLY for idempotent
    /// read/status methods so mutating calls never run twice.
    pub(crate) async fn call_rpc_raw(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError> {
        if let Some(backend) = self.in_process {
            let caller = crate::backend::current_caller().ok_or_else(|| {
                RpcCallError::Connect("Error: missing authenticated caller context".to_string())
            })?;
            return backend
                .call(&caller, method, params)
                .await
                .map_err(|err| RpcCallError::Rpc(Box::new(err)));
        }
        let client = self.rpc().await.map_err(RpcCallError::Connect)?;
        match client.call(method, params.clone()).await {
            Ok(v) => Ok(v),
            Err(e @ (RpcError::Closed | RpcError::Io(_))) => {
                self.invalidate_rpc(&client).await;
                if is_idempotent_rpc(method) {
                    let fresh = self.rpc().await.map_err(RpcCallError::Connect)?;
                    fresh
                        .call(method, params)
                        .await
                        .map_err(|err| RpcCallError::Rpc(Box::new(err)))
                } else {
                    Err(RpcCallError::Rpc(Box::new(e)))
                }
            }
            Err(e) => Err(RpcCallError::Rpc(Box::new(e))),
        }
    }

    pub(crate) async fn fetch_player_state(&self, name: &str) -> Result<LoadedPlayer, String> {
        match self
            .call_rpc_raw("player.state", serde_json::json!({ "name": name }))
            .await
        {
            Ok(value) => serde_json::from_value::<LoadedPlayer>(value)
                .map_err(|e| format!("Failed to parse MUD Server response as JSON: {e}")),
            Err(RpcCallError::Connect(e)) => Err(e),
            Err(RpcCallError::Rpc(e)) => Err(rpc_typed_error(*e)),
        }
    }

    /// Run an `imm.*` method and return its human `message` on success. On
    /// failure returns the offline/connection error or the server's raw error
    /// message, matching the old REST error body.
    pub(crate) async fn call_imm(&self, method: &str, params: serde_json::Value) -> String {
        self.run_imm(method, params, false).await
    }

    /// Like [`call_imm`](Self::call_imm), but server errors are prefixed with
    /// `Error from server: ` to match the former REST handlers that did so.
    pub(crate) async fn call_imm_prefixed(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> String {
        self.run_imm(method, params, true).await
    }

    async fn run_imm(&self, method: &str, params: serde_json::Value, prefix: bool) -> String {
        match self.call_rpc_raw(method, params).await {
            Ok(value) => imm_message(&value).to_string(),
            Err(RpcCallError::Connect(e)) => e,
            Err(RpcCallError::Rpc(e)) => {
                let msg = rpc_error_message(*e);
                if prefix {
                    format!("Error from server: {msg}")
                } else if msg.starts_with("Error:")
                    || msg.starts_with("Error ")
                    || msg.starts_with("Offline mode:")
                {
                    msg
                } else {
                    format!("Error: {msg}")
                }
            }
        }
    }

    /// List server content files (relative paths) via `content.list`.
    pub(crate) async fn list_online_files(
        &self,
        category: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let mut params = serde_json::Map::new();
        if let Some(cat) = category {
            params.insert(
                "category".to_string(),
                serde_json::Value::String(cat.to_string()),
            );
        }
        let val = self
            .call_rpc_raw("content.list", serde_json::Value::Object(params))
            .await
            .map_err(rpc_call_error_string)?;
        let files = val
            .get("files")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "content.list response missing 'files' array".to_string())?;
        Ok(files
            .iter()
            .filter_map(|f| f.get("path").and_then(|p| p.as_str()).map(str::to_string))
            .collect())
    }

    /// Read a server content file via `content.read`.
    pub(crate) async fn read_online_file(&self, rel_path: &str) -> Result<String, String> {
        let val = self
            .call_rpc_raw("content.read", serde_json::json!({ "path": rel_path }))
            .await
            .map_err(rpc_call_error_string)?;
        val.get("content")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| format!("content.read response missing 'content' for '{rel_path}'"))
    }

    /// Write a server content file through `content.write`.
    pub(crate) async fn write_online_file(
        &self,
        rel_path: &str,
        content: &str,
    ) -> Result<(), String> {
        let res = self
            .call_rpc_raw(
                "content.write",
                serde_json::json!({ "path": rel_path, "content": content }),
            )
            .await
            .map(|_| ())
            .map_err(rpc_call_error_string);
        if res.is_ok() {
            self.invalidate_snapshot().await;
        }
        res
    }

    /// Delete a server content file through `content.delete`.
    pub(crate) async fn delete_online_file(&self, rel_path: &str) -> Result<(), String> {
        let res = self
            .call_rpc_raw(
                "content.delete",
                serde_json::json!({ "path": rel_path, "confirm": true }),
            )
            .await
            .map(|_| ())
            .map_err(rpc_call_error_string);
        if res.is_ok() {
            self.invalidate_snapshot().await;
        }
        res
    }

    /// Delete multiple server content files atomically through `content.delete_batch`.
    pub(crate) async fn delete_online_files_batch(
        &self,
        rel_paths: &[String],
    ) -> Result<(), String> {
        let res = self
            .call_rpc_raw(
                "content.delete_batch",
                serde_json::json!({ "paths": rel_paths, "confirm": true }),
            )
            .await
            .map(|_| ())
            .map_err(rpc_call_error_string);
        if res.is_ok() {
            self.invalidate_snapshot().await;
        }
        res
    }

    /// Execute a `simulate.<op>` RPC call on the connected server without falling
    /// back to local execution.
    pub(crate) async fn call_simulate<T: serde::Serialize>(&self, op: &str, params: &T) -> String {
        let value = match serde_json::to_value(params) {
            Ok(v) => v,
            Err(e) => return format!("Error: failed to serialize simulation params: {e}"),
        };
        let method = format!("simulate.{op}");
        match self.call_rpc_raw(&method, value).await {
            Ok(val) => val
                .get("output")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("Error: malformed {method} response from server")),
            Err(err) => format_simulate_rpc_error(op, err),
        }
    }
}

pub(crate) fn format_simulate_rpc_error(op: &str, err: RpcCallError) -> String {
    match err {
        RpcCallError::Rpc(e) if matches!(*e, RpcError::MethodNotFound(_)) => format!(
            "Error: remote server does not support server-side simulation (simulate.{op} not found). Upgrade the server to run simulations in online mode."
        ),
        other => format!("Error simulating {op}: {}", rpc_call_error_string(other)),
    }
}

pub(crate) fn is_idempotent_rpc(method: &str) -> bool {
    method.starts_with("simulate.")
        || matches!(
            method,
            "ping"
                | "players.list"
                | "player.state"
                | "imm.stat"
                | "content.list"
                | "content.read"
                | "content.snapshot"
                | "content.status"
                | "content.diff"
        )
}

pub(crate) fn rpc_call_error_string(err: RpcCallError) -> String {
    match err {
        RpcCallError::Connect(e) => e,
        RpcCallError::Rpc(e) => rpc_error_message(*e),
    }
}

/// Format an `imm.*` RPC failure into the raw server message (or a transport
/// fallback), mirroring the old REST error-body text.
pub(crate) fn rpc_error_message(e: RpcError) -> String {
    match e {
        RpcError::Server(m) | RpcError::MethodNotFound(m) => m,
        other => format!("Failed to connect to MUD server: {other}"),
    }
}

/// Format a typed-RPC (e.g. `player.state`) failure, matching the old REST
/// error wording used by `fetch_player_state`.
pub(crate) fn rpc_typed_error(e: RpcError) -> String {
    match e {
        RpcError::Malformed(m) => format!("Failed to parse MUD Server response as JSON: {m}"),
        RpcError::Server(m) | RpcError::MethodNotFound(m) => {
            format!("Error from server: {m}")
        }
        other => format!("Failed to connect to MUD server: {other}"),
    }
}

/// Extract the human-readable `message` from an `imm.*` RPC response, falling
/// back to `"Success"` when the server omits or malforms it.
fn imm_message(value: &serde_json::Value) -> &str {
    value
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("Success")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_error_message_returns_raw_msg_for_server_errors() {
        assert_eq!(rpc_error_message(RpcError::Server("boom".into())), "boom");
        assert_eq!(
            rpc_error_message(RpcError::MethodNotFound("no_such_method".into())),
            "no_such_method"
        );
    }

    #[test]
    fn rpc_error_message_falls_back_on_transport_errors() {
        assert_eq!(
            rpc_error_message(RpcError::Malformed("bad frame".into())),
            "Failed to connect to MUD server: malformed message: bad frame"
        );
        assert_eq!(
            rpc_error_message(RpcError::Timeout),
            "Failed to connect to MUD server: request timed out"
        );
        assert_eq!(
            rpc_error_message(RpcError::Closed),
            "Failed to connect to MUD server: connection closed"
        );
        assert_eq!(
            rpc_error_message(RpcError::Io(std::io::Error::other("disk"))),
            "Failed to connect to MUD server: io error: disk"
        );
    }

    #[test]
    fn rpc_typed_error_maps_malformed_to_parse_failure() {
        assert_eq!(
            rpc_typed_error(RpcError::Malformed("garbage".into())),
            "Failed to parse MUD Server response as JSON: garbage"
        );
    }

    #[test]
    fn rpc_typed_error_passes_server_errors_through() {
        assert_eq!(
            rpc_typed_error(RpcError::Server("denied".into())),
            "Error from server: denied"
        );
        assert_eq!(
            rpc_typed_error(RpcError::MethodNotFound("player.state".into())),
            "Error from server: player.state"
        );
    }

    #[test]
    fn rpc_typed_error_falls_back_on_transport_errors() {
        assert_eq!(
            rpc_typed_error(RpcError::Timeout),
            "Failed to connect to MUD server: request timed out"
        );
        assert_eq!(
            rpc_typed_error(RpcError::Closed),
            "Failed to connect to MUD server: connection closed"
        );
    }

    #[test]
    fn imm_message_extracts_message_or_defaults_to_success() {
        assert_eq!(imm_message(&serde_json::json!({"message": "done"})), "done");
        assert_eq!(
            imm_message(&serde_json::json!({"success": true})),
            "Success"
        );
        // Non-object and non-string message -> default, no panic.
        assert_eq!(imm_message(&serde_json::json!(42)), "Success");
        assert_eq!(imm_message(&serde_json::json!("x")), "Success");
        assert_eq!(imm_message(&serde_json::json!({"message": 42})), "Success");
    }

    #[tokio::test]
    async fn offline_rpc_returns_offline_err_without_populating_pool() {
        let pool: RpcPool = Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(Path::new("content"), &url, &key, &pool);
        let err = match ctx.rpc().await {
            Ok(_) => panic!("expected offline error"),
            Err(e) => e,
        };
        assert_eq!(err, OFFLINE_ERR);
        assert!(pool.lock().await.is_none());
    }

    #[test]
    fn is_idempotent_rpc_classifies_reads_and_mutations() {
        assert!(is_idempotent_rpc("ping"));
        assert!(is_idempotent_rpc("players.list"));
        assert!(is_idempotent_rpc("player.state"));
        assert!(is_idempotent_rpc("imm.stat"));
        assert!(is_idempotent_rpc("content.list"));
        assert!(is_idempotent_rpc("content.read"));
        assert!(is_idempotent_rpc("content.snapshot"));
        assert!(is_idempotent_rpc("simulate.combat"));
        assert!(is_idempotent_rpc("simulate.loot"));
        assert!(!is_idempotent_rpc("content.write"));
        assert!(!is_idempotent_rpc("content.delete"));
        assert!(!is_idempotent_rpc("imm.damage"));
        assert!(!is_idempotent_rpc("imm.put_item"));
        assert!(!is_idempotent_rpc("imm.shutdown"));
    }

    #[test]
    fn format_simulate_rpc_error_reports_upgrade_on_method_not_found() {
        let msg = format_simulate_rpc_error(
            "combat",
            RpcCallError::Rpc(Box::new(RpcError::MethodNotFound("simulate.combat".into()))),
        );
        assert!(msg.starts_with("Error:"));
        assert!(msg.contains("simulate.combat"));
        assert!(msg.contains("Upgrade the server"));

        let other = format_simulate_rpc_error(
            "loot",
            RpcCallError::Rpc(Box::new(RpcError::Server(
                "forbidden: requires builder access".into(),
            ))),
        );
        assert_eq!(
            other,
            "Error simulating loot: forbidden: requires builder access"
        );
    }

    struct MockBackend;

    impl InProcessRpcBackend for MockBackend {
        fn call<'a>(
            &'a self,
            caller: &'a crate::backend::McpCaller,
            method: &'a str,
            _params: serde_json::Value,
        ) -> crate::backend::RpcFuture<'a> {
            let username = caller.username.clone();
            let access = caller.access_level.clone();
            let method = method.to_string();
            Box::pin(async move {
                Ok(serde_json::json!({
                    "caller": username,
                    "access": access,
                    "method": method,
                }))
            })
        }
    }

    #[tokio::test]
    async fn in_process_backend_dispatches_scoped_caller_and_fails_closed_without_caller() {
        let pool: RpcPool = Arc::new(tokio::sync::Mutex::new(None));
        let backend: Arc<dyn InProcessRpcBackend> = Arc::new(MockBackend);
        let url = None;
        let key = None;
        let ctx =
            HandlerContext::new(Path::new("content"), &url, &key, &pool).with_in_process(&backend);
        assert!(ctx.has_creds());

        // Missing caller must fail closed.
        let err = ctx
            .call_rpc_raw("ping", serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(
            matches!(err, RpcCallError::Connect(m) if m.contains("missing authenticated caller"))
        );

        // Scoped caller reaches the backend with its identity preserved across await.
        let caller = crate::backend::McpCaller {
            username: "wizard".into(),
            access_level: "immortal".into(),
        };
        let res = crate::backend::CURRENT_MCP_CALLER
            .scope(
                Some(caller),
                ctx.call_rpc_raw("ping", serde_json::json!({})),
            )
            .await
            .unwrap();
        assert_eq!(res["caller"], "wizard");
        assert_eq!(res["access"], "immortal");
        assert_eq!(res["method"], "ping");
    }
}
