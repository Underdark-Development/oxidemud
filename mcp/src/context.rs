use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::backend::{InProcessRpcBackend, McpRpcError};
use crate::content;
use crate::params::LoadedPlayer;
use crate::store::{CachedSnapshot, SnapshotCache};

const OFFLINE_ERR: &str = "Offline mode: this operation requires a live server. Connect to oxide-server's /mcp endpoint instead.";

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

#[derive(Debug)]
pub(crate) enum RpcCallError {
    Offline(String),
    Rpc(McpRpcError),
}

#[derive(Clone, Copy)]
pub(crate) struct HandlerContext<'a> {
    content_path: &'a Path,
    snapshot_cache: Option<&'a SnapshotCache>,
    in_process: Option<&'a Arc<dyn InProcessRpcBackend>>,
}

impl<'a> HandlerContext<'a> {
    pub(crate) fn new(content_path: &'a Path) -> Self {
        Self {
            content_path,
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

    /// Whether an in-process server backend is attached (online `/mcp` mode).
    pub(crate) fn has_creds(&self) -> bool {
        self.in_process.is_some()
    }

    /// Invoke a JSON-RPC method over the in-process backend (when embedded in
    /// `oxide-server`), or return an offline error when running standalone.
    pub(crate) async fn call_rpc_raw(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError> {
        let backend = self
            .in_process
            .ok_or_else(|| RpcCallError::Offline(OFFLINE_ERR.to_string()))?;
        let caller = crate::backend::current_caller().ok_or_else(|| {
            RpcCallError::Offline("Error: missing authenticated caller context".to_string())
        })?;
        backend
            .call(&caller, method, params)
            .await
            .map_err(RpcCallError::Rpc)
    }

    pub(crate) async fn fetch_player_state(&self, name: &str) -> Result<LoadedPlayer, String> {
        match self
            .call_rpc_raw("player.state", serde_json::json!({ "name": name }))
            .await
        {
            Ok(value) => serde_json::from_value::<LoadedPlayer>(value)
                .map_err(|e| format!("Failed to parse MUD Server response as JSON: {e}")),
            Err(RpcCallError::Offline(e)) => Err(e),
            Err(RpcCallError::Rpc(e)) => Err(rpc_typed_error(e)),
        }
    }

    /// Run an `imm.*` method and return its human `message` on success. On
    /// failure returns the offline error or the server's raw error message.
    pub(crate) async fn call_imm(&self, method: &str, params: serde_json::Value) -> String {
        self.run_imm(method, params, false).await
    }

    /// Like [`call_imm`](Self::call_imm), but server errors are prefixed with
    /// `Error from server: `.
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
            Err(RpcCallError::Offline(e)) => e,
            Err(RpcCallError::Rpc(e)) => {
                let msg = rpc_error_message(e);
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
        RpcCallError::Rpc(McpRpcError::MethodNotFound(_)) => format!(
            "Error: remote server does not support server-side simulation (simulate.{op} not found). Upgrade the server to run simulations in online mode."
        ),
        other => format!("Error simulating {op}: {}", rpc_call_error_string(other)),
    }
}

pub(crate) fn rpc_call_error_string(err: RpcCallError) -> String {
    match err {
        RpcCallError::Offline(e) => e,
        RpcCallError::Rpc(e) => rpc_error_message(e),
    }
}

/// Format an `imm.*` RPC failure into the raw server message.
pub(crate) fn rpc_error_message(e: McpRpcError) -> String {
    match e {
        McpRpcError::Server(m) | McpRpcError::MethodNotFound(m) => m,
    }
}

/// Format a typed-RPC (e.g. `player.state`) failure.
pub(crate) fn rpc_typed_error(e: McpRpcError) -> String {
    match e {
        McpRpcError::Server(m) | McpRpcError::MethodNotFound(m) => {
            format!("Error from server: {m}")
        }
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
        assert_eq!(
            rpc_error_message(McpRpcError::Server("boom".into())),
            "boom"
        );
        assert_eq!(
            rpc_error_message(McpRpcError::MethodNotFound("no_such_method".into())),
            "no_such_method"
        );
    }

    #[test]
    fn rpc_typed_error_passes_server_errors_through() {
        assert_eq!(
            rpc_typed_error(McpRpcError::Server("denied".into())),
            "Error from server: denied"
        );
        assert_eq!(
            rpc_typed_error(McpRpcError::MethodNotFound("player.state".into())),
            "Error from server: player.state"
        );
    }

    #[test]
    fn imm_message_extracts_message_or_defaults_to_success() {
        assert_eq!(imm_message(&serde_json::json!({"message": "done"})), "done");
        assert_eq!(
            imm_message(&serde_json::json!({"success": true})),
            "Success"
        );
        assert_eq!(imm_message(&serde_json::json!(42)), "Success");
        assert_eq!(imm_message(&serde_json::json!("x")), "Success");
        assert_eq!(imm_message(&serde_json::json!({"message": 42})), "Success");
    }

    #[tokio::test]
    async fn offline_rpc_returns_offline_err() {
        let ctx = HandlerContext::new(Path::new("content"));
        assert!(!ctx.has_creds());
        let err = ctx
            .call_rpc_raw("ping", serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(matches!(err, RpcCallError::Offline(m) if m == OFFLINE_ERR));
    }

    #[test]
    fn format_simulate_rpc_error_reports_upgrade_on_method_not_found() {
        let msg = format_simulate_rpc_error(
            "combat",
            RpcCallError::Rpc(McpRpcError::MethodNotFound("simulate.combat".into())),
        );
        assert!(msg.starts_with("Error:"));
        assert!(msg.contains("simulate.combat"));
        assert!(msg.contains("Upgrade the server"));

        let other = format_simulate_rpc_error(
            "loot",
            RpcCallError::Rpc(McpRpcError::Server(
                "forbidden: requires builder access".into(),
            )),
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
        let backend: Arc<dyn InProcessRpcBackend> = Arc::new(MockBackend);
        let ctx = HandlerContext::new(Path::new("content")).with_in_process(&backend);
        assert!(ctx.has_creds());

        // Missing caller must fail closed.
        let err = ctx
            .call_rpc_raw("ping", serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(
            matches!(err, RpcCallError::Offline(m) if m.contains("missing authenticated caller"))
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
