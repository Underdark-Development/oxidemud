use std::collections::HashMap;
use std::fs;
use std::sync::Arc;

use oxide_core::content::{ContentLoadError, FileMap};
use oxide_core::templates::TemplateRegistry;

use crate::content;
use crate::context::{HandlerContext, rpc_call_error_string};

#[derive(Clone)]
pub(crate) struct CachedSnapshot {
    pub(crate) boot_id: Option<String>,
    pub(crate) revision: u64,
    pub(crate) registry: TemplateRegistry,
    pub(crate) file_map: FileMap,
    pub(crate) errors: Vec<ContentLoadError>,
    pub(crate) raw_files: HashMap<String, String>,
}

pub(crate) type SnapshotCache = Arc<tokio::sync::Mutex<Option<CachedSnapshot>>>;

pub(crate) async fn load_snapshot(ctx: &HandlerContext<'_>) -> Result<CachedSnapshot, String> {
    if !ctx.has_creds() {
        let report = oxide_core::content::load_registry_report(ctx.content_path());
        return Ok(CachedSnapshot {
            boot_id: None,
            revision: 0,
            registry: report.registry,
            file_map: report.file_map,
            errors: report.errors,
            raw_files: HashMap::new(),
        });
    }

    if let Some(cache_lock) = ctx.snapshot_cache() {
        let cached_opt = cache_lock.lock().await.clone();
        if let Some(cached) = cached_opt
            && let Ok(status) = ctx
                .call_rpc_raw("content.status", serde_json::json!({}))
                .await
        {
            let status_boot = status
                .get("boot_id")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            if status_boot == cached.boot_id
                && status.get("revision").and_then(|v| v.as_u64()) == Some(cached.revision)
            {
                return Ok(cached);
            }
        }
    }

    let val = ctx
        .call_rpc_raw("content.snapshot", serde_json::json!({}))
        .await
        .map_err(rpc_call_error_string)?;

    let boot_id = val
        .get("boot_id")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let revision = val.get("revision").and_then(|v| v.as_u64()).unwrap_or(0);
    let files = val
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "content.snapshot response missing 'files' array".to_string())?;

    let mut pairs = Vec::with_capacity(files.len());
    let mut raw_files = HashMap::with_capacity(files.len());
    for entry in files {
        let Some(path) = entry.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(content) = entry.get("content").and_then(|v| v.as_str()) else {
            continue;
        };
        let norm = path.replace('\\', "/");
        raw_files.insert(norm.clone(), content.to_string());
        pairs.push((norm, content.to_string()));
    }

    let load = oxide_core::content::load_registry_from_memory(&pairs);
    let snap = CachedSnapshot {
        boot_id,
        revision,
        registry: load.registry,
        file_map: load.file_map,
        errors: load.errors,
        raw_files,
    };

    if let Some(cache_lock) = ctx.snapshot_cache() {
        *cache_lock.lock().await = Some(snap.clone());
    }
    Ok(snap)
}

pub(crate) async fn read_raw(
    ctx: &HandlerContext<'_>,
    category: &str,
    id: &str,
) -> Result<String, String> {
    let snap = load_snapshot(ctx).await?;
    let path = content::find_file(&snap.file_map, category, id)?;
    if ctx.has_creds() {
        let rel = path.to_string_lossy().replace('\\', "/");
        if let Some(raw) = snap.raw_files.get(&rel) {
            return Ok(raw.clone());
        }
        return ctx.read_online_file(&rel).await;
    }
    fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{CURRENT_MCP_CALLER, InProcessRpcBackend, McpCaller, RpcFuture};
    use crate::context::RpcPool;
    use oxide_ws_rpc::RpcError;
    use std::path::Path;

    struct RbacSnapshotBackend;

    impl InProcessRpcBackend for RbacSnapshotBackend {
        fn call<'a>(
            &'a self,
            caller: &'a McpCaller,
            method: &'a str,
            _params: serde_json::Value,
        ) -> RpcFuture<'a> {
            let is_imm = matches!(
                caller.access_level.to_ascii_lowercase().as_str(),
                "immortal" | "god" | "admin"
            );
            let method = method.to_string();
            Box::pin(async move {
                if !is_imm {
                    return Err(RpcError::Server(
                        "forbidden: requires immortal access".into(),
                    ));
                }
                match method.as_str() {
                    "content.status" => Ok(serde_json::json!({
                        "boot_id": "boot-1",
                        "revision": 7,
                    })),
                    "content.snapshot" => Ok(serde_json::json!({
                        "boot_id": "boot-1",
                        "revision": 7,
                        "files": [
                            {
                                "path": "areas/vale/area.toml",
                                "content": "id = \"vale\"\nname = \"Vale\"\ndescription = \"Valley\"\n"
                            }
                        ],
                    })),
                    _ => Err(RpcError::MethodNotFound(method)),
                }
            })
        }
    }

    #[tokio::test]
    async fn snapshot_cache_does_not_leak_to_non_immortal_caller() {
        let pool: RpcPool = Arc::new(tokio::sync::Mutex::new(None));
        let cache: SnapshotCache = Arc::new(tokio::sync::Mutex::new(None));
        let backend: Arc<dyn InProcessRpcBackend> = Arc::new(RbacSnapshotBackend);
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(Path::new("content"), &url, &key, &pool)
            .with_snapshot_cache(&cache)
            .with_in_process(&backend);

        // Immortal populates the snapshot cache.
        let imm = McpCaller {
            username: "imm".into(),
            access_level: "immortal".into(),
        };
        let snap = CURRENT_MCP_CALLER
            .scope(Some(imm), load_snapshot(&ctx))
            .await
            .expect("immortal should load snapshot");
        assert!(snap.registry.areas.contains_key("vale"));
        assert!(cache.lock().await.is_some());

        // Subsequent mortal caller must NOT receive the cached snapshot.
        let mortal = McpCaller {
            username: "mortal".into(),
            access_level: "player".into(),
        };
        let err = CURRENT_MCP_CALLER
            .scope(Some(mortal), load_snapshot(&ctx))
            .await
            .err()
            .expect("mortal must be rejected");
        assert!(err.contains("forbidden"), "unexpected error: {err}");
    }
}
