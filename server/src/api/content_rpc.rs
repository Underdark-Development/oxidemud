use std::fs;
use std::path::{Path as FsPath, PathBuf};
use tracing;

use super::*;
use oxide_ws_rpc::{Request as RpcRequest, RpcErrorBody};

/// Render a path relative to `base` for client-facing messages, so absolute
/// content-root or temp staging paths never leak back to a remote RPC caller.
/// Falls back to just the file name (never a full server path).
fn redacted_rel_path(path: &FsPath, base: &FsPath) -> String {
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
fn reject_final_symlink(resolved: &FsPath, rel: &str) -> Result<(), RpcErrorBody> {
    if fs::symlink_metadata(resolved)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(rpc_error(
            ERR_CONTENT_VALIDATION,
            format!("refusing to operate through a symlink: {rel}"),
            None,
        ));
    }
    Ok(())
}

/// Copy a directory tree (used to build a throwaway staging area for the
/// content-validation gate). Error messages reference paths relative to `base`
/// (the content root) so no absolute server path is surfaced.
fn copy_dir_recursive(src: &FsPath, dst: &FsPath, base: &FsPath) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("failed to create staging dir: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("failed to read dir: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read dir entry: {e}"))?;
        let ft = entry.file_type().map_err(|e| {
            format!(
                "failed to stat {}: {e}",
                redacted_rel_path(&entry.path(), base)
            )
        })?;
        let to = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_recursive(&entry.path(), &to, base)?;
        } else if ft.is_file() {
            fs::copy(entry.path(), &to).map_err(|e| {
                format!(
                    "failed to copy {}: {e}",
                    redacted_rel_path(&entry.path(), base)
                )
            })?;
        }
    }
    Ok(())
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
    let p = FsPath::new(rel);
    if p.is_absolute() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "path must be relative to the content directory",
            None,
        ));
    }
    if p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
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
    tokio::task::spawn_blocking(move || read_content_sync(&content_dir, &rel_owned))
        .await
        .map_err(|e| rpc_error(ERR_INTERNAL, format!("content read task failed: {e}"), None))?
}

pub(super) fn read_content_sync(
    content_dir: &FsPath,
    rel: &str,
) -> Result<serde_json::Value, RpcErrorBody> {
    let target = resolve_content_path(content_dir, rel)?;
    reject_final_symlink(&target, rel)?;

    if !target.is_file() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file not found: {rel}"),
            None,
        ));
    }

    let meta = match std::fs::metadata(&target) {
        Ok(m) => m,
        Err(e) => {
            return Err(rpc_error(
                ERR_INTERNAL,
                format!("failed to stat content file: {e}"),
                None,
            ));
        }
    };

    let size = meta.len();
    if size as usize > MAX_CONTENT_BYTES {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file too large: {size} bytes exceeds limit of {MAX_CONTENT_BYTES}"),
            None,
        ));
    }

    let content = match std::fs::read_to_string(&target) {
        Ok(c) => c,
        Err(e) => {
            return Err(rpc_error(
                ERR_INTERNAL,
                format!("failed to read content file: {e}"),
                None,
            ));
        }
    };

    let modified_ts = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Ok(serde_json::json!({
        "path": rel,
        "content": content,
        "size_bytes": size,
        "modified": modified_ts,
    }))
}

/// `content.list` — params `{ category?, include_content? }`. Recursively lists template and script files
/// in the content directory, optionally filtered by category. When `include_content` is true,
/// the file content string is included in each item.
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

    if let Some(ref cat) = category {
        if cat.chars().count() > 64 || cat.contains('/') || cat.contains('\\') || cat.contains("..")
        {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                "category must be an alphanumeric identifier without slashes or traversal",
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
        list_content_sync(&content_dir, category.as_deref(), include_content)
    })
    .await
    .map_err(|e| rpc_error(ERR_INTERNAL, format!("content list task failed: {e}"), None))?
}

pub(super) fn list_content_sync(
    content_dir: &FsPath,
    filter_category: Option<&str>,
    include_content: bool,
) -> Result<serde_json::Value, RpcErrorBody> {
    if !content_dir.is_dir() {
        return Ok(serde_json::json!({
            "files": [],
            "total": 0,
        }));
    }

    let target_dir = if let Some(cat) = filter_category {
        content_dir.join(cat)
    } else {
        content_dir.to_path_buf()
    };

    if !target_dir.exists() {
        return Ok(serde_json::json!({
            "files": [],
            "total": 0,
        }));
    }

    let mut files = Vec::new();
    collect_content_files(&target_dir, content_dir, 0, include_content, &mut files)?;
    files.sort_by(|a, b| {
        a["path"]
            .as_str()
            .unwrap_or("")
            .cmp(b["path"].as_str().unwrap_or(""))
    });

    let total = files.len();
    Ok(serde_json::json!({
        "files": files,
        "total": total,
    }))
}

fn collect_content_files(
    dir: &FsPath,
    base: &FsPath,
    depth: usize,
    include_content: bool,
    results: &mut Vec<serde_json::Value>,
) -> Result<(), RpcErrorBody> {
    if depth > 12 {
        return Ok(());
    }

    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            tracing::warn!("Failed to read content dir {:?}: {err}", dir);
            return Ok(());
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };

        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();

        if name_str.starts_with('.') {
            continue;
        }

        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        if ft.is_symlink() {
            continue;
        }

        if ft.is_dir() {
            collect_content_files(&path, base, depth + 1, include_content, results)?;
        } else if ft.is_file()
            && (name_str.ends_with(".toml")
                || name_str.ends_with(".rhai")
                || name_str == "motd.txt"
                || name_str == "banner.txt")
        {
            let rel = path
                .strip_prefix(base)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| name_str.to_string());

            let category = rel.split('/').next().unwrap_or("").to_string();

            let (size_bytes, modified_ts) = match entry.metadata() {
                Ok(m) => {
                    let size = m.len();
                    let ts = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    (size, ts)
                }
                Err(_) => (0, 0),
            };

            let mut file_obj = serde_json::json!({
                "path": rel,
                "category": category,
                "size_bytes": size_bytes,
                "modified": modified_ts,
            });

            if include_content && (size_bytes as usize) <= MAX_CONTENT_BYTES {
                if let Ok(content_str) = std::fs::read_to_string(&path) {
                    file_obj["content"] = serde_json::Value::String(content_str);
                }
            }

            results.push(file_obj);
        }
    }

    Ok(())
}

/// `content.write` — params `{ path, content }`. Enforces a hard validation
/// gate: the proposed write is applied to a staged copy of the content tree,
/// which is parsed and validated (templates only; `.rhai` scripts are written
/// directly since they are not part of the template registry). On validation
/// failure the real tree is untouched.
pub(super) async fn content_write_method(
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

    // Cheap bounds before any heavy work: cap per-message payload size and
    // path depth/length so one hostile or buggy message cannot drive
    // unbounded memory/disk use (see `validate_content_write_bounds`).
    validate_content_write_bounds(rel, content)?;

    let content_dir = crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })?;

    // All file-system work (resolve, symlink check, staging copy, registry
    // parse/validate, and the final write) is blocking and off the tokio
    // worker: the closure is `Send + 'static`, owns its inputs, and returns a
    // client-safe result. Errors already carry caller-relative paths only.
    let content_dir = content_dir.clone();
    let rel = rel.to_string();
    let content = content.to_string();
    tokio::task::spawn_blocking(move || write_content_sync(&content_dir, &rel, &content))
        .await
        .map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                format!("content write task failed: {e}"),
                None,
            )
        })?
        .map(|message| serde_json::json!({ "success": true, "message": message }))
}

/// Blocking half of `content.write` (run inside `spawn_blocking`): resolve the
/// path, reject a symlinked final component, then apply the write behind the
/// validation gate.
pub(super) fn write_content_sync(
    content_dir: &FsPath,
    rel: &str,
    content: &str,
) -> Result<String, RpcErrorBody> {
    let resolved = resolve_content_path(content_dir, rel)?;
    reject_final_symlink(&resolved, rel)?;

    // Rhai scripts are not part of the template registry, so the template gate
    // does not apply; still write so the hot-reloader can compile it.
    if rel.ends_with(".rhai") {
        write_file_nested(&resolved, rel, content).map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        return Ok(format!("written {rel}"));
    }

    // Build a staged copy of the content tree, apply the write, validate.
    // The contaminated (copy + validate) tree is never trusted.
    let staging = std::env::temp_dir().join(format!("oxide_ws_rpc_stage_{}", uuid::Uuid::new_v4()));
    if let Err(e) = copy_dir_recursive(content_dir, &staging, content_dir)
        .and_then(|_| write_file_nested(&staging.join(rel), rel, content))
    {
        let _ = fs::remove_dir_all(&staging);
        return Err(rpc_error(ERR_INTERNAL, e, None));
    }

    let report = oxide_core::content::load_registry_report(&staging);
    let validation_errors = report.registry.validate();
    let _ = fs::remove_dir_all(&staging);

    if !report.errors.is_empty() || !validation_errors.is_empty() {
        let mut errors = Vec::new();
        // Report paths are under the UUID-temp staging dir; surface them
        // relative to the caller, never the staging location.
        for e in &report.errors {
            errors.push(serde_json::json!({
                "category": e.category,
                "path": redacted_rel_path(e.path.as_path(), &staging),
                "message": e.message,
            }));
        }
        for e in &validation_errors {
            errors.push(serde_json::json!({
                "template_type": e.template_type,
                "template_id": e.template_id,
                "field": e.field,
                "message": e.message,
            }));
        }
        return Err(rpc_error(
            ERR_CONTENT_VALIDATION,
            "content validation failed",
            Some(serde_json::json!({ "errors": errors })),
        ));
    }

    // Validated: apply the write to the real content tree.
    write_file_nested(&resolved, rel, content).map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
    tracing::info!("Content write via /ws/rpc: {rel}");
    Ok(format!("written {rel}"))
}

/// Create parent directories and write a file atomically enough for the
/// hot-reloader (bytes then flush). Only ever called with an already
/// containment-checked path; error messages use the caller-relative
/// `display_name` so no absolute server/staging path leaks to the RPC client.
fn write_file_nested(path: &FsPath, display_name: &str, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create parent dirs for {display_name}: {e}"))?;
    }
    fs::write(path, content).map_err(|e| format!("failed to write {display_name}: {e}"))
}

/// `content.delete` — params `{ path }`. Removes a template/script file inside
/// the content dir. No validation gate needed: deletion just unlinks the file
/// and the hot-reloader drops it.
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

    // The symlink check and unlink are blocking; run off the tokio worker.
    let content_dir = content_dir.clone();
    let rel = rel.to_string();
    tokio::task::spawn_blocking(move || delete_content_sync(&content_dir, &rel))
        .await
        .map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                format!("content delete task failed: {e}"),
                None,
            )
        })?
        .map(|message| serde_json::json!({ "success": true, "message": message }))
}

/// Blocking half of `content.delete` (run inside `spawn_blocking`): refuse to
/// unlink through a symlinked final component, then unlink.
pub(super) fn delete_content_sync(content_dir: &FsPath, rel: &str) -> Result<String, RpcErrorBody> {
    let resolved = resolve_content_path(content_dir, rel)?;
    reject_final_symlink(&resolved, rel)?;

    // `symlink_metadata` (not `metadata`): a trailing symlink was already
    // rejected above, so this never resolves through one; a missing file maps
    // to "not found".
    let md = fs::symlink_metadata(&resolved)
        .map_err(|_| rpc_error(ERR_INVALID_PARAMS, format!("file not found: {rel}"), None))?;
    if !md.is_file() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "refusing to delete a directory",
            None,
        ));
    }
    fs::remove_file(&resolved)
        .map_err(|e| rpc_error(ERR_INTERNAL, format!("failed to delete {rel}: {e}"), None))?;
    tracing::info!("Content delete via /ws/rpc: {rel}");
    Ok(format!("deleted {rel}"))
}
