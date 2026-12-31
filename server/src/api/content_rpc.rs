use std::fs;
use std::path::{Path as FsPath, PathBuf};

use super::*;
use oxide_ws_rpc::{Request as RpcRequest, RpcErrorBody};

/// Render a path relative to `base` for client-facing messages, so absolute
/// content-root or temp staging paths never leak back to a remote RPC caller.
/// Falls back to just the file name (never a full server path).
pub(super) fn redacted_rel_path(path: &FsPath, base: &FsPath) -> String {
    path.strip_prefix(base)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "<path>".to_string())
        })
}

/// Defense-in-depth against a symlinked *final* path component. The
/// containment check canonicalizes an existing trailing directory, but a FILE
/// symlink as the last component is not canonicalized, so `fs::write`/unlink
/// through it could escape the content root. Reject it here (a *missing*
/// target is fine — it just gets created).
pub(super) fn reject_final_symlink(resolved: &FsPath, rel: &str) -> Result<(), RpcErrorBody> {
    if fs::symlink_metadata(resolved)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        tracing::warn!(
            target: "security",
            path = %rel,
            "Blocked symlink escape in content path"
        );
        return Err(rpc_error(
            ERR_CONTENT_VALIDATION,
            format!("refusing to operate through a symlink: {rel}"),
            None,
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn read_content_sync(
    content_dir: &FsPath,
    rel: &str,
) -> Result<serde_json::Value, RpcErrorBody> {
    super::staging::read_merged_sync(content_dir, rel)
}

#[cfg(test)]
pub(super) fn list_content_sync(
    content_dir: &FsPath,
    filter_category: Option<&str>,
    include_content: bool,
) -> Result<serde_json::Value, RpcErrorBody> {
    super::staging::list_merged_sync(content_dir, filter_category, include_content)
}

#[cfg(test)]
pub(super) fn write_content_sync(
    content_dir: &FsPath,
    rel: &str,
    content: &str,
) -> Result<String, RpcErrorBody> {
    super::staging::stage_write_sync(content_dir, rel, content)
}

#[cfg(test)]
pub(super) fn delete_content_sync(content_dir: &FsPath, rel: &str) -> Result<String, RpcErrorBody> {
    super::staging::stage_delete_sync(content_dir, rel)
}

/// `content.snapshot` — returns all merged `committed + staging` files, the
/// monotonic staging `revision`, `dirty` flag, and `pending_restart`.
pub(super) async fn content_snapshot_method(
    _user: &AuthedUser,
    _req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;
    let content_dir = content_dir.clone();
    let mut val =
        tokio::task::spawn_blocking(move || super::staging::snapshot_merged_sync(&content_dir))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "content.snapshot task failed");
                rpc_error(
                    ERR_INTERNAL,
                    format!("content snapshot task failed: {e}"),
                    None,
                )
            })??;
    if let Some(obj) = val.as_object_mut() {
        obj.insert(
            "boot_id".to_string(),
            serde_json::Value::String(crate::memory::boot_id().to_string()),
        );
    }
    Ok(val)
}

/// `content.status` / `content.diff` — summarizes staged additions, modifications,
/// deletions, and whether committing requires a restart.
pub(super) async fn content_status_method(
    _user: &AuthedUser,
    _req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;
    let content_dir = content_dir.clone();
    let mut val = tokio::task::spawn_blocking(move || super::staging::status_sync(&content_dir))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "content.status task failed");
            rpc_error(
                ERR_INTERNAL,
                format!("content status task failed: {e}"),
                None,
            )
        })?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert(
            "boot_id".to_string(),
            serde_json::Value::String(crate::memory::boot_id().to_string()),
        );
    }
    Ok(val)
}

/// `content.commit` — params `{ confirm: true, auto_restart?: bool, delay_mins?: u32 }`.
pub(super) async fn content_commit_method(
    user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;
    let auto_restart = req
        .params
        .as_ref()
        .and_then(|p| p.get("auto_restart"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let delay_mins = match req.params.as_ref().and_then(|p| p.get("delay_mins")) {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(n) if n <= u32::MAX as u64 => Some(n as u32),
            _ => {
                return Err(rpc_error(
                    ERR_INVALID_PARAMS,
                    "invalid params: 'delay_mins' must be a non-negative integer",
                    None,
                ));
            }
        },
    };
    super::staging::commit_staged_async(&content_dir, user, auto_restart, delay_mins).await
}

/// `content.discard` — params `{ confirm: true }`. Discards all staged edits.
pub(super) async fn content_discard_method(
    _user: &AuthedUser,
    _req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;
    let content_dir = content_dir.clone();
    tokio::task::spawn_blocking(move || super::staging::discard_staged_sync(&content_dir))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "content.discard task failed");
            rpc_error(
                ERR_INTERNAL,
                format!("content discard task failed: {e}"),
                None,
            )
        })?
}

/// Resolve a user-supplied content-relative path against the content root,
/// rejecting absolute paths and `..` traversal, and verifying the resolved
/// path stays inside the content directory.
pub(super) fn resolve_content_path(
    content_dir: &FsPath,
    rel: &str,
) -> Result<PathBuf, RpcErrorBody> {
    if rel.is_empty() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path must not be empty",
            None,
        ));
    }
    if rel.contains("//") || rel.ends_with('/') || rel.ends_with('\\') {
        tracing::warn!(
            target: "security",
            path = %rel,
            "Blocked invalid or non-canonical content path"
        );
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path must not contain empty segments or trailing slashes",
            None,
        ));
    }
    let p = FsPath::new(rel);
    if p.is_absolute() {
        tracing::warn!(
            target: "security",
            path = %rel,
            "Blocked invalid or traversing content path"
        );
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path must be relative to the content directory",
            None,
        ));
    }
    if p.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::CurDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        tracing::warn!(
            target: "security",
            path = %rel,
            "Blocked invalid or traversing content path"
        );
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path traversal is not allowed",
            None,
        ));
    }
    let resolved = content_dir.join(p);
    // Map the containment check's error (which embeds the absolute content
    // path) to a caller-relative message, so no server path leaks to the RPC
    // client. The server-side absolute path is still logged below.
    if let Err(e) = oxide_core::content::assert_within_content_dir(content_dir, &resolved) {
        tracing::error!(
            "Content path containment check failed for {rel}: {e} (resolved {:?})",
            resolved
        );
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("path escapes the content directory: {rel}"),
            None,
        ));
    }
    Ok(resolved)
}

/// Cheap pre-write bounds for `content.write`: reject an oversized `content`
/// payload and an overdeep/overlong `path` before any heavy FS work. Pure and
/// unit-testable (no content path needed). Real templates, scripts, and their
/// paths are far smaller than these caps.
pub(super) fn validate_content_write_bounds(rel: &str, content: &str) -> Result<(), RpcErrorBody> {
    if content.len() > MAX_CONTENT_BYTES {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!(
                "content too large: {} bytes exceeds limit of {MAX_CONTENT_BYTES}",
                content.len()
            ),
            None,
        ));
    }
    if rel.chars().count() > MAX_PATH_LEN {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("path too long: exceeds limit of {MAX_PATH_LEN} chars"),
            None,
        ));
    }
    if FsPath::new(rel).components().count() > MAX_PATH_DEPTH {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path has too many components",
            None,
        ));
    }
    Ok(())
}

/// `content.read` — params `{ path }`. Reads a template or script file from
/// the content directory. Enforces path traversal defenses, symlink rejection,
/// and maximum file size bounds.
pub(super) async fn content_read_method(
    _user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let rel = req
        .params
        .as_ref()
        .and_then(|p| p.get("path"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing string 'path'",
                None,
            )
        })?;

    if rel.chars().count() > MAX_PATH_LEN {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("path too long: exceeds limit of {MAX_PATH_LEN} chars"),
            None,
        ));
    }
    if FsPath::new(rel).components().count() > MAX_PATH_DEPTH {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path has too many components",
            None,
        ));
    }

    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    let content_dir = content_dir.clone();
    let rel_owned = rel.to_string();
    tokio::task::spawn_blocking(move || super::staging::read_merged_sync(&content_dir, &rel_owned))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "content.read task failed");
            rpc_error(ERR_INTERNAL, format!("content read task failed: {e}"), None)
        })?
}

/// `content.list` — params `{ category?, include_content? }`. Recursively lists template and script files
/// in the merged content tree (`committed + .staging - tombstones`), optionally filtered by category.
pub(super) async fn content_list_method(
    _user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let category = req
        .params
        .as_ref()
        .and_then(|p| p.get("category"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let include_content = req
        .params
        .as_ref()
        .and_then(|p| p.get("include_content"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if let Some(ref cat) = category
        && (cat.chars().count() > 64
            || cat.contains('/')
            || cat.contains('\\')
            || cat.contains(".."))
    {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "category must be an alphanumeric identifier without slashes or traversal",
            None,
        ));
    }

    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    let content_dir = content_dir.clone();
    tokio::task::spawn_blocking(move || {
        super::staging::list_merged_sync(&content_dir, category.as_deref(), include_content)
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "content.list task failed");
        rpc_error(ERR_INTERNAL, format!("content list task failed: {e}"), None)
    })?
}

/// `content.write` — params `{ path, content }`. Validates against the merged
/// `committed + .staging` tree and writes to the staging overlay.
pub(super) async fn content_write_method(
    user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    if crate::memory::is_under_memory_pressure() {
        tracing::warn!(
            user = %user.username,
            "Rejected content.write: memory pressure active"
        );
        return Err(rpc_error(
            ERR_SIM_BUSY,
            "server temporarily low on memory; staging writes paused",
            None,
        ));
    }
    let rel = req
        .params
        .as_ref()
        .and_then(|p| p.get("path"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing string 'path'",
                None,
            )
        })?;
    let content = req
        .params
        .as_ref()
        .and_then(|p| p.get("content"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing string 'content'",
                None,
            )
        })?;

    validate_content_write_bounds(rel, content)?;

    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    let content_dir = content_dir.clone();
    let rel = rel.to_string();
    let content = content.to_string();
    tokio::task::spawn_blocking(move || {
        super::staging::stage_write_sync(&content_dir, &rel, &content)
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "content.write task failed");
        rpc_error(
            ERR_INTERNAL,
            format!("content write task failed: {e}"),
            None,
        )
    })?
    .map(|message| serde_json::json!({ "success": true, "message": message }))
}

/// `content.delete` — params `{ path, confirm: true }`. Validates removal against
/// the merged tree and records a staged deletion/tombstone.
pub(super) async fn content_delete_method(
    _user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let rel = req
        .params
        .as_ref()
        .and_then(|p| p.get("path"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing string 'path'",
                None,
            )
        })?;
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    let content_dir = content_dir.clone();
    let rel = rel.to_string();
    tokio::task::spawn_blocking(move || super::staging::stage_delete_sync(&content_dir, &rel))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "content.delete task failed");
            rpc_error(
                ERR_INTERNAL,
                format!("content delete task failed: {e}"),
                None,
            )
        })?
        .map(|message| serde_json::json!({ "success": true, "message": message }))
}

/// `content.rename_area` — params `{ from, to, content?, confirm: true }`.
/// Stages the area move and all reference rewrites as one validated change;
/// `content` optionally replaces the area's `area.toml`.
pub(super) async fn content_rename_area_method(
    user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    if crate::memory::is_under_memory_pressure() {
        tracing::warn!(
            user = %user.username,
            "Rejected content.rename_area: memory pressure active"
        );
        return Err(rpc_error(
            ERR_SIM_BUSY,
            "server temporarily low on memory; staging writes paused",
            None,
        ));
    }
    let param = |name: &str| {
        req.params
            .as_ref()
            .and_then(|p| p.get(name))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let (Some(from), Some(to)) = (param("from"), param("to")) else {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "invalid params: missing string 'from' or 'to'",
            None,
        ));
    };
    for id in [&from, &to] {
        oxide_core::content::validate_content_id(id)
            .map_err(|e| rpc_error(ERR_INVALID_PARAMS, e, None))?;
    }
    let area_toml = param("content");
    if let Some(content) = &area_toml {
        validate_content_write_bounds("area.toml", content)?;
    }
    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    tracing::info!(
        target: "audit",
        user = %user.username,
        method = "content.rename_area",
        %from,
        %to,
        "RPC content.rename_area invoked"
    );
    let content_dir = content_dir.clone();
    let (old_id, new_id) = (from.clone(), to.clone());
    let revision = tokio::task::spawn_blocking(move || {
        super::staging::stage_rename_area_sync(&content_dir, &old_id, &new_id, area_toml.as_deref())
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "content.rename_area task failed");
        rpc_error(
            ERR_INTERNAL,
            format!("content rename_area task failed: {e}"),
            None,
        )
    })??;
    Ok(serde_json::json!({
        "success": true,
        "renamed_from": from,
        "renamed_to": to,
        "revision": revision,
    }))
}

/// `content.delete_batch` — params `{ paths: [String], confirm: true }`.
/// Atomically validates removal of all paths together against the merged tree
/// (so mutually-linked multi-room areas delete cleanly).
pub(super) async fn content_delete_batch_method(
    _user: &AuthedUser,
    req: &RpcRequest,
) -> Result<serde_json::Value, RpcErrorBody> {
    let paths: Vec<String> = req
        .params
        .as_ref()
        .and_then(|p| p.get("paths"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing array 'paths'",
                None,
            )
        })?
        .iter()
        .map(|v| {
            v.as_str().map(str::to_string).ok_or_else(|| {
                rpc_error(
                    ERR_INVALID_PARAMS,
                    "invalid params: 'paths' entries must be strings",
                    None,
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if paths.is_empty() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "invalid params: 'paths' must not be empty",
            None,
        ));
    }
    for rel in &paths {
        if rel.chars().count() > MAX_PATH_LEN {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                format!("path too long: exceeds limit of {MAX_PATH_LEN} chars"),
                None,
            ));
        }
        if FsPath::new(rel).components().count() > MAX_PATH_DEPTH {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                "path has too many components",
                None,
            ));
        }
    }

    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    let content_dir = content_dir.clone();
    tokio::task::spawn_blocking(move || {
        super::staging::stage_delete_batch_public(&content_dir, &paths)
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "content.delete_batch task failed");
        rpc_error(
            ERR_INTERNAL,
            format!("content delete_batch task failed: {e}"),
            None,
        )
    })?
    .map_err(|e| rpc_error(ERR_CONTENT_VALIDATION, e, None))
    .map(|revision| {
        serde_json::json!({
            "success": true,
            "revision": revision,
            "message": "Staged batch deletion."
        })
    })
}
