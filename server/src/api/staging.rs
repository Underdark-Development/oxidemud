use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use oxide_data::DeletedTemplateRefs;
use serde::Serialize;

use super::AuthedUser;
use super::content_rpc::{
    redacted_rel_path, reject_final_symlink, resolve_content_path, validate_content_write_bounds,
};
use super::ws_rpc::{
    ERR_CONTENT_VALIDATION, ERR_INTERNAL, ERR_INVALID_PARAMS, MAX_CONTENT_BYTES, require_admin,
    require_immortal, rpc_error,
};
use oxide_ws_rpc::RpcErrorBody;

pub(super) const STAGING_DIR_NAME: &str = ".staging";
const TOMBSTONES_FILE: &str = "tombstones.json";

static STAGING_LOCK: Mutex<()> = Mutex::new(());
static STAGING_REVISION: AtomicU64 = AtomicU64::new(1);

fn ensure_not_world_wipe() -> Result<(), RpcErrorBody> {
    if crate::shutdown::is_world_wipe_shutdown() {
        return Err(rpc_error(
            ERR_INTERNAL,
            "world wipe in progress; content mutations are disabled",
            None,
        ));
    }
    Ok(())
}

/// Acquire the global staging lock for the duration of `f`.
///
/// Used by the console `wipe world` runner after shutdown drain so content
/// deletion is mutually exclusive with any in-flight blocking staging task.
pub fn with_staging_lock<R>(f: impl FnOnce() -> R) -> R {
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

pub(super) fn current_revision() -> u64 {
    STAGING_REVISION.load(Ordering::Relaxed)
}

fn bump_revision() -> u64 {
    STAGING_REVISION.fetch_add(1, Ordering::Relaxed) + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CommitClass {
    HotSafe,
    RestartRequired,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct ContentDiff {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
    pub classification: Option<CommitClass>,
    pub reasons: Vec<String>,
}

impl ContentDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.modified.is_empty() && self.deleted.is_empty()
    }
}

fn normalize_rel(rel: &str) -> String {
    rel.replace('\\', "/").trim_start_matches("./").to_string()
}

fn is_staging_internal(rel: &str) -> bool {
    let norm = normalize_rel(rel);
    norm == TOMBSTONES_FILE
        || norm.starts_with(".staging")
        || FsPath::new(&norm)
            .components()
            .any(|c| c.as_os_str() == std::ffi::OsStr::new(STAGING_DIR_NAME))
}

fn is_content_asset(name: &str) -> bool {
    name.ends_with(".toml") || name.ends_with(".rhai") || name == "motd.txt" || name == "banner.txt"
}

fn validate_content_asset_path(norm: &str) -> Result<(), RpcErrorBody> {
    let mut has_dot_segment = false;
    let mut last_seg = "";
    for seg in norm.split('/') {
        if seg.starts_with('.') {
            has_dot_segment = true;
            break;
        }
        last_seg = seg;
    }
    if has_dot_segment {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "dotfile or hidden path segments are not allowed",
            None,
        ));
    }
    if !is_content_asset(last_seg) {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("unsupported content asset path: {norm}"),
            None,
        ));
    }
    if let Some((cat, _)) = norm.split_once('/') {
        let lower = cat.to_ascii_lowercase();
        let is_canonical_structural = matches!(
            lower.as_str(),
            "races"
                | "classes"
                | "skills"
                | "skill_groups"
                | "passives"
                | "sets"
                | "affixes"
                | "stances"
        );
        if is_canonical_structural && cat != lower {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                format!("non-canonical uppercase category directory '{cat}'; use '{lower}'"),
                None,
            ));
        }
    }
    Ok(())
}

fn staging_dir(content_dir: &FsPath) -> PathBuf {
    content_dir.join(STAGING_DIR_NAME)
}

fn tombstones_path(content_dir: &FsPath) -> PathBuf {
    staging_dir(content_dir).join(TOMBSTONES_FILE)
}

fn load_tombstones(content_dir: &FsPath) -> BTreeSet<String> {
    let path = tombstones_path(content_dir);
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    serde_json::from_str::<BTreeSet<String>>(&raw).unwrap_or_default()
}

fn save_tombstones(content_dir: &FsPath, tombstones: &BTreeSet<String>) -> Result<(), String> {
    let path = tombstones_path(content_dir);
    if tombstones.is_empty() {
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("failed to clear tombstones: {e}"))?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create staging dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(tombstones)
        .map_err(|e| format!("failed to serialize tombstones: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("failed to write tombstones: {e}"))
}

fn collect_tree_files(
    dir: &FsPath,
    base: &FsPath,
    depth: usize,
    out: &mut BTreeMap<String, PathBuf>,
) {
    if depth > 12 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_tree_files(&path, base, depth + 1, out);
        } else if ft.is_file()
            && is_content_asset(&name_str)
            && let Ok(rel) = path.strip_prefix(base)
        {
            out.insert(normalize_rel(&rel.to_string_lossy()), path);
        }
    }
}

/// Build the merged map of `rel_path -> disk_path` (`committed + .staging - tombstones`).
fn merged_file_map(content_dir: &FsPath) -> BTreeMap<String, (PathBuf, bool)> {
    let mut committed = BTreeMap::new();
    collect_tree_files(content_dir, content_dir, 0, &mut committed);

    let stage_root = staging_dir(content_dir);
    let mut staged = BTreeMap::new();
    collect_tree_files(&stage_root, &stage_root, 0, &mut staged);

    let tombstones = load_tombstones(content_dir);

    let mut merged = BTreeMap::new();
    for (rel, path) in committed {
        if !tombstones.contains(&rel) {
            merged.insert(rel, (path, false));
        }
    }
    for (rel, path) in staged {
        if !tombstones.contains(&rel) {
            merged.insert(rel, (path, true));
        }
    }
    merged
}

fn write_file_nested(path: &FsPath, display_name: &str, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create parent dirs for {display_name}: {e}"))?;
    }
    fs::write(path, content).map_err(|e| format!("failed to write {display_name}: {e}"))
}

fn materialize_merged_temp(
    content_dir: &FsPath,
    override_write: Option<(&str, &str)>,
    exclude_rels: &[String],
) -> Result<PathBuf, String> {
    let temp = std::env::temp_dir().join(format!("oxide_stage_val_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp)
        .map_err(|e| format!("failed to create staging validation dir: {e}"))?;

    let merged = merged_file_map(content_dir);
    for (rel, (src_path, _)) in merged {
        if exclude_rels.iter().any(|ex| ex == &rel) {
            continue;
        }
        let dst = temp.join(&rel);
        if let Some(parent) = dst.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            let _ = fs::remove_dir_all(&temp);
            return Err(format!("failed to create parent dir for {rel}: {e}"));
        }
        if let Err(e) = fs::copy(&src_path, &dst) {
            let _ = fs::remove_dir_all(&temp);
            return Err(format!("failed to copy {rel}: {e}"));
        }
    }

    if let Some((rel, content)) = override_write
        && let Err(e) = write_file_nested(&temp.join(rel), rel, content)
    {
        let _ = fs::remove_dir_all(&temp);
        return Err(e);
    }

    Ok(temp)
}

fn validate_dir_or_err(staging: &FsPath) -> Result<(), RpcErrorBody> {
    let report = oxide_core::content::load_registry_report(staging);
    let validation_errors = report.registry.validate();
    if !report.errors.is_empty() || !validation_errors.is_empty() {
        let mut errors = Vec::new();
        for e in &report.errors {
            errors.push(serde_json::json!({
                "category": e.category,
                "path": redacted_rel_path(e.path.as_path(), staging),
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
    Ok(())
}

pub(super) fn list_merged_sync(
    content_dir: &FsPath,
    filter_category: Option<&str>,
    include_content: bool,
) -> Result<serde_json::Value, RpcErrorBody> {
    if let Some(cat) = filter_category
        && (cat.is_empty()
            || cat.contains("..")
            || cat.contains('/')
            || cat.contains('\\')
            || cat.contains('\0'))
    {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("invalid category filter: {cat}"),
            None,
        ));
    }
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let merged = merged_file_map(content_dir);
    let mut files = Vec::new();

    for (rel, (disk_path, is_staged)) in merged {
        let category = rel.split('/').next().unwrap_or("").to_string();
        if let Some(cat) = filter_category
            && category != cat
        {
            continue;
        }
        let (size_bytes, modified_ts) = match fs::metadata(&disk_path) {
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
            "staged": is_staged,
        });

        if include_content
            && (size_bytes as usize) <= MAX_CONTENT_BYTES
            && let Ok(content_str) = fs::read_to_string(&disk_path)
        {
            file_obj["content"] = serde_json::Value::String(content_str);
        }
        files.push(file_obj);
    }

    let total = files.len();
    let diff = compute_diff_inner(content_dir);
    Ok(serde_json::json!({
        "files": files,
        "total": total,
        "revision": current_revision(),
        "dirty": !diff.is_empty(),
    }))
}

pub(super) fn read_merged_sync(
    content_dir: &FsPath,
    rel: &str,
) -> Result<serde_json::Value, RpcErrorBody> {
    let norm = normalize_rel(rel);
    if is_staging_internal(&norm) {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "cannot access staging metadata directly",
            None,
        ));
    }
    validate_content_asset_path(&norm)?;
    let _ = resolve_content_path(content_dir, &norm)?;

    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tombstones = load_tombstones(content_dir);
    if tombstones.contains(&norm) {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file not found: {rel}"),
            None,
        ));
    }

    let staged_path = staging_dir(content_dir).join(&norm);
    let committed_path = content_dir.join(&norm);
    let (target, is_staged) = if staged_path.exists() {
        reject_final_symlink(&staged_path, rel)?;
        (staged_path, true)
    } else {
        reject_final_symlink(&committed_path, rel)?;
        (committed_path, false)
    };

    if !target.is_file() {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file not found: {rel}"),
            None,
        ));
    }

    let meta = fs::metadata(&target).map_err(|e| {
        rpc_error(
            ERR_INTERNAL,
            format!("failed to stat content file: {e}"),
            None,
        )
    })?;
    let size = meta.len();
    if size as usize > MAX_CONTENT_BYTES {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file too large: {size} bytes exceeds limit of {MAX_CONTENT_BYTES}"),
            None,
        ));
    }
    let content = fs::read_to_string(&target).map_err(|e| {
        rpc_error(
            ERR_INTERNAL,
            format!("failed to read content file: {e}"),
            None,
        )
    })?;
    let modified_ts = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Ok(serde_json::json!({
        "path": norm,
        "content": content,
        "size_bytes": size,
        "modified": modified_ts,
        "staged": is_staged,
    }))
}

pub(super) fn snapshot_merged_sync(
    content_dir: &FsPath,
) -> Result<serde_json::Value, RpcErrorBody> {
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let merged = merged_file_map(content_dir);
    let diff = compute_diff_inner(content_dir);
    let mut files = Vec::new();
    for (rel, (disk_path, _)) in merged {
        let Ok(meta) = fs::metadata(&disk_path) else {
            continue;
        };
        if meta.len() as usize > MAX_CONTENT_BYTES {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&disk_path) {
            files.push(serde_json::json!({
                "path": rel,
                "content": content,
            }));
        }
    }
    Ok(serde_json::json!({
        "revision": current_revision(),
        "dirty": !diff.is_empty(),
        "pending_restart": crate::is_pending_restart(),
        "files": files,
    }))
}

pub(super) fn stage_write_sync(
    content_dir: &FsPath,
    rel: &str,
    content: &str,
) -> Result<String, RpcErrorBody> {
    let norm = normalize_rel(rel);
    if is_staging_internal(&norm) {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "cannot write inside staging metadata directory",
            None,
        ));
    }
    validate_content_asset_path(&norm)?;
    validate_content_write_bounds(&norm, content)?;
    let committed_resolved = resolve_content_path(content_dir, &norm)?;
    reject_final_symlink(&committed_resolved, rel)?;

    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_not_world_wipe()?;
    let stage_root = staging_dir(content_dir);
    fs::create_dir_all(&stage_root).map_err(|e| {
        rpc_error(
            ERR_INTERNAL,
            format!("failed to create staging dir: {e}"),
            None,
        )
    })?;
    let staged_resolved = resolve_content_path(&stage_root, &norm)?;
    reject_final_symlink(&staged_resolved, rel)?;

    if !norm.ends_with(".rhai") {
        let temp = materialize_merged_temp(content_dir, Some((&norm, content)), &[])
            .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        let val_res = validate_dir_or_err(&temp);
        let _ = fs::remove_dir_all(&temp);
        val_res?;
    }

    write_file_nested(&staged_resolved, &norm, content)
        .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
    let mut tombstones = load_tombstones(content_dir);
    if tombstones.remove(&norm) {
        save_tombstones(content_dir, &tombstones).map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
    }
    bump_revision();
    tracing::info!("Staged content write via /ws/rpc: {norm}");
    Ok(format!("staged {norm}"))
}

/// Atomically stages an area rename and the rewrite of all references to it,
/// validating only the final merged tree.
pub(super) fn stage_rename_area_sync(
    content_dir: &FsPath,
    from: &str,
    to: &str,
    area_toml: Option<&str>,
) -> Result<u64, RpcErrorBody> {
    let internal = |e: String| rpc_error(ERR_INTERNAL, e, None);

    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_not_world_wipe()?;

    let mut files = BTreeMap::new();
    for (rel, (path, _)) in merged_file_map(content_dir) {
        if rel.ends_with(".toml") || rel.ends_with(".rhai") {
            let text = fs::read_to_string(&path)
                .map_err(|e| internal(format!("failed to read {rel}: {e}")))?;
            files.insert(rel, text);
        }
    }
    let plan = oxide_core::area_rename::plan_area_rename(&files, from, to, area_toml)
        .map_err(|e| rpc_error(ERR_INVALID_PARAMS, e, None))?;

    let stage_root = staging_dir(content_dir);
    fs::create_dir_all(&stage_root)
        .map_err(|e| internal(format!("failed to create staging dir: {e}")))?;
    for rel in plan.writes.iter().map(|(rel, _)| rel).chain(&plan.deletes) {
        validate_content_asset_path(rel)?;
        let committed = resolve_content_path(content_dir, rel)?;
        reject_final_symlink(&committed, rel)?;
        let staged = resolve_content_path(&stage_root, rel)?;
        reject_final_symlink(&staged, rel)?;
    }

    let temp = materialize_merged_temp(content_dir, None, &plan.deletes).map_err(internal)?;
    let validation = plan
        .writes
        .iter()
        .try_for_each(|(rel, content)| {
            write_file_nested(&temp.join(rel), rel, content).map_err(internal)
        })
        .and_then(|()| validate_dir_or_err(&temp));
    let _ = fs::remove_dir_all(&temp);
    validation?;

    let mut tombstones = load_tombstones(content_dir);
    for (rel, content) in &plan.writes {
        write_file_nested(&stage_root.join(rel), rel, content).map_err(internal)?;
        tombstones.remove(rel);
    }
    for rel in &plan.deletes {
        let staged = stage_root.join(rel);
        if staged.is_file() {
            fs::remove_file(&staged)
                .map_err(|e| internal(format!("failed to delete staged {rel}: {e}")))?;
        }
        if content_dir.join(rel).is_file() {
            tombstones.insert(rel.clone());
        }
    }
    save_tombstones(content_dir, &tombstones).map_err(internal)?;

    let rev = bump_revision();
    tracing::info!(from, to, rev, "Staged area rename");
    Ok(rev)
}

pub(super) fn stage_delete_sync(content_dir: &FsPath, rel: &str) -> Result<String, RpcErrorBody> {
    let norm = normalize_rel(rel);
    if is_staging_internal(&norm) {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "cannot delete staging metadata",
            None,
        ));
    }
    validate_content_asset_path(&norm)?;
    let committed_resolved = resolve_content_path(content_dir, &norm)?;
    reject_final_symlink(&committed_resolved, rel)?;

    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_not_world_wipe()?;
    let stage_root = staging_dir(content_dir);
    let staged_resolved = resolve_content_path(&stage_root, &norm)?;
    reject_final_symlink(&staged_resolved, rel)?;

    if let Ok(md) = fs::symlink_metadata(&committed_resolved)
        && !md.is_file()
    {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            "refusing to delete a directory",
            None,
        ));
    }

    let tombstones = load_tombstones(content_dir);
    let exists_in_merged =
        staged_resolved.is_file() || (committed_resolved.is_file() && !tombstones.contains(&norm));
    if !exists_in_merged {
        return Err(rpc_error(
            ERR_INVALID_PARAMS,
            format!("file not found: {rel}"),
            None,
        ));
    }

    if !norm.ends_with(".rhai") {
        let temp = materialize_merged_temp(content_dir, None, std::slice::from_ref(&norm))
            .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        let val_res = validate_dir_or_err(&temp);
        let _ = fs::remove_dir_all(&temp);
        val_res?;
    }

    if staged_resolved.is_file() {
        fs::remove_file(&staged_resolved).map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                format!("failed to delete staged {norm}: {e}"),
                None,
            )
        })?;
    }
    if committed_resolved.is_file() {
        let mut next_tombstones = tombstones;
        next_tombstones.insert(norm.clone());
        save_tombstones(content_dir, &next_tombstones)
            .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
    }

    bump_revision();
    tracing::info!("Staged content delete via /ws/rpc: {norm}");
    Ok(format!("deleted {norm} (staged)"))
}

fn is_structural_category(rel: &str) -> bool {
    if rel.eq_ignore_ascii_case("rules.toml") {
        return true;
    }
    let cat = rel.split('/').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        cat.as_str(),
        "races"
            | "classes"
            | "skills"
            | "skill_groups"
            | "passives"
            | "sets"
            | "affixes"
            | "stances"
    )
}

fn compute_diff_inner(content_dir: &FsPath) -> ContentDiff {
    let mut committed = BTreeMap::new();
    collect_tree_files(content_dir, content_dir, 0, &mut committed);

    let stage_root = staging_dir(content_dir);
    let mut staged = BTreeMap::new();
    collect_tree_files(&stage_root, &stage_root, 0, &mut staged);

    let tombstones = load_tombstones(content_dir);

    let mut diff = ContentDiff::default();
    let mut reasons = Vec::new();
    let mut restart_required = false;

    for rel in &tombstones {
        if committed.contains_key(rel) {
            diff.deleted.push(rel.clone());
            restart_required = true;
            reasons.push(format!("deleted {rel}"));
        }
    }

    for (rel, staged_path) in &staged {
        if tombstones.contains(rel) {
            continue;
        }
        if let Some(committed_path) = committed.get(rel) {
            let same = match (fs::read(committed_path), fs::read(staged_path)) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if !same {
                diff.modified.push(rel.clone());
                if is_structural_category(rel) {
                    restart_required = true;
                    reasons.push(format!("structural template change: {rel}"));
                }
            }
        } else {
            diff.added.push(rel.clone());
            if is_structural_category(rel) {
                restart_required = true;
                reasons.push(format!("structural template addition: {rel}"));
            }
        }
    }

    if !diff.is_empty() {
        diff.classification = Some(if restart_required {
            CommitClass::RestartRequired
        } else {
            CommitClass::HotSafe
        });
        diff.reasons = reasons;
    }

    diff
}

pub(super) fn status_sync(content_dir: &FsPath) -> serde_json::Value {
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let diff = compute_diff_inner(content_dir);
    serde_json::json!({
        "revision": current_revision(),
        "dirty": !diff.is_empty(),
        "pending_restart": crate::is_pending_restart(),
        "classification": diff.classification,
        "added": diff.added,
        "modified": diff.modified,
        "deleted": diff.deleted,
        "reasons": diff.reasons,
    })
}

fn collect_deleted_refs(deleted: &[String]) -> DeletedTemplateRefs {
    let mut refs = DeletedTemplateRefs::default();
    for rel in deleted {
        let norm = normalize_rel(rel);
        let parts: Vec<&str> = norm.split('/').collect();
        if parts.is_empty() {
            continue;
        }
        if parts[0] == "areas" {
            if parts.len() >= 4
                && parts[parts.len() - 2] == "rooms"
                && let Some((area_sub, file_part)) = norm
                    .strip_prefix("areas/")
                    .and_then(|s| s.rsplit_once("/rooms/"))
                && let Some(room_id) = file_part.strip_suffix(".toml")
            {
                let area_id = area_sub.split("/areas/").collect::<Vec<_>>().join(".");
                refs.rooms.push(format!("{area_id}:{room_id}"));
            }
            continue;
        }
        let Some(stem) = parts.last().and_then(|f| f.strip_suffix(".toml")) else {
            continue;
        };
        let id = stem.to_string();
        match parts[0] {
            "items" => refs.items.push(id),
            "races" => refs.races.push(id),
            "classes" => refs.classes.push(id),
            "skills" => refs.skills.push(id),
            "skill_groups" => refs.skill_groups.push(id),
            "deities" => refs.deities.push(id),
            "quests" => refs.quests.push(id),
            "factions" => refs.factions.push(id),
            _ => {}
        }
    }
    refs
}

pub(super) fn discard_staged_sync(content_dir: &FsPath) -> Result<serde_json::Value, RpcErrorBody> {
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_not_world_wipe()?;
    let stage_root = staging_dir(content_dir);
    if stage_root.exists() {
        fs::remove_dir_all(&stage_root).map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                format!("failed to clear staging directory: {e}"),
                None,
            )
        })?;
    }
    let rev = bump_revision();
    tracing::info!(rev, "Discarded all staged content changes");
    Ok(serde_json::json!({
        "success": true,
        "revision": rev,
        "message": "Discarded all staged content changes.",
    }))
}

pub(super) async fn commit_staged_async(
    content_dir: &FsPath,
    user: &AuthedUser,
    auto_restart: bool,
    delay_mins: Option<u32>,
) -> Result<serde_json::Value, RpcErrorBody> {
    let dir_for_preflight = content_dir.to_path_buf();
    let (diff, deleted_refs, preflight_rev) = tokio::task::spawn_blocking(move || {
        let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ensure_not_world_wipe()?;
        let preflight_rev = current_revision();
        let diff = compute_diff_inner(&dir_for_preflight);
        if diff.is_empty() {
            return Ok::<_, RpcErrorBody>((diff, DeletedTemplateRefs::default(), preflight_rev));
        }
        let temp = materialize_merged_temp(&dir_for_preflight, None, &[])
            .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        let val_res = validate_dir_or_err(&temp);
        let _ = fs::remove_dir_all(&temp);
        val_res?;
        let refs = collect_deleted_refs(&diff.deleted);
        Ok((diff, refs, preflight_rev))
    })
    .await
    .map_err(|e| {
        tracing::error!(user = %user.username, error = %e, "content.commit preflight task failed");
        rpc_error(ERR_INTERNAL, format!("commit preflight failed: {e}"), None)
    })?
    .inspect_err(|e| {
        if e.code == ERR_CONTENT_VALIDATION {
            tracing::warn!(
                user = %user.username,
                error = %e.message,
                "Rejected content.commit: validation failed"
            );
        }
    })?;

    if diff.is_empty() {
        return Ok(serde_json::json!({
            "status": "nothing_to_commit",
            "revision": current_revision(),
            "message": "No staged content changes to commit.",
        }));
    }

    let classification = diff.classification.unwrap_or(CommitClass::HotSafe);
    if classification == CommitClass::RestartRequired || auto_restart {
        require_admin(user)?;
    } else {
        require_immortal(user)?;
    }

    let shutdown_delay = if classification == CommitClass::RestartRequired && auto_restart {
        if crate::shutdown::scheduled_shutdown_pending() {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                "a scheduled shutdown is already active (cancel it before committing with auto_restart)",
                None,
            ));
        }
        Some(
            crate::shutdown::validate_delay_minutes(delay_mins.unwrap_or(0)).map_err(|e| {
                rpc_error(ERR_INVALID_PARAMS, format!("invalid delay_mins: {e}"), None)
            })?,
        )
    } else {
        None
    };

    if !diff.deleted.is_empty()
        && let Some(db_lock) = crate::get_db()
    {
        let db = db_lock.lock().await;
        let issues = oxide_data::check_deleted_template_references(db.conn(), &deleted_refs)
            .map_err(|e| {
                rpc_error(
                    ERR_INTERNAL,
                    format!("referential integrity check failed: {e}"),
                    None,
                )
            })?;
        if !issues.is_empty() {
            tracing::warn!(
                user = %user.username,
                count = issues.len(),
                "Rejected content.commit: deleted templates still referenced in SQLite"
            );
            return Err(rpc_error(
                ERR_CONTENT_VALIDATION,
                "refusing commit: deleted templates are still referenced in SQLite",
                Some(serde_json::json!({ "integrity_errors": issues })),
            ));
        }
    }

    let dir_for_promote = content_dir.to_path_buf();
    let expected_diff_added = diff.added.clone();
    let expected_diff_modified = diff.modified.clone();
    let expected_diff_deleted = diff.deleted.clone();
    let expected_class = diff.classification;
    let (promoted_diff, new_registry, rev) = tokio::task::spawn_blocking(move || {
        let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ensure_not_world_wipe()?;
        if current_revision() != preflight_rev {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                "staged content changed during commit preflight; please re-check content.status and retry",
                None,
            ));
        }
        let diff = compute_diff_inner(&dir_for_promote);
        if diff.added != expected_diff_added
            || diff.modified != expected_diff_modified
            || diff.deleted != expected_diff_deleted
            || diff.classification != expected_class
        {
            return Err(rpc_error(
                ERR_INVALID_PARAMS,
                "staged content changed during commit preflight; please re-check content.status and retry",
                None,
            ));
        }
        let stage_root = staging_dir(&dir_for_promote);

        for rel in &diff.added {
            let src = stage_root.join(rel);
            let dst = resolve_content_path(&dir_for_promote, rel)?;
            reject_final_symlink(&dst, rel)?;
            let data = fs::read_to_string(&src).map_err(|e| {
                rpc_error(
                    ERR_INTERNAL,
                    format!("failed to read staged {rel}: {e}"),
                    None,
                )
            })?;
            write_file_nested(&dst, rel, &data).map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        }
        for rel in &diff.modified {
            let src = stage_root.join(rel);
            let dst = resolve_content_path(&dir_for_promote, rel)?;
            reject_final_symlink(&dst, rel)?;
            let data = fs::read_to_string(&src).map_err(|e| {
                rpc_error(
                    ERR_INTERNAL,
                    format!("failed to read staged {rel}: {e}"),
                    None,
                )
            })?;
            write_file_nested(&dst, rel, &data).map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
        }
        for rel in &diff.deleted {
            let dst = resolve_content_path(&dir_for_promote, rel)?;
            reject_final_symlink(&dst, rel)?;
            if dst.is_file() {
                fs::remove_file(&dst).map_err(|e| {
                    rpc_error(ERR_INTERNAL, format!("failed to delete {rel}: {e}"), None)
                })?;
            }
        }

        if stage_root.exists() {
            fs::remove_dir_all(&stage_root).map_err(|e| {
                rpc_error(
                    ERR_INTERNAL,
                    format!("failed to clean staging dir: {e}"),
                    None,
                )
            })?;
        }

        let (new_reg, _) = oxide_core::content::load_registry(&dir_for_promote);
        let rev = bump_revision();
        Ok::<_, RpcErrorBody>((diff, new_reg, rev))
    })
    .await
    .map_err(|e| {
        tracing::error!(user = %user.username, error = %e, "content.commit apply task failed");
        rpc_error(ERR_INTERNAL, format!("commit apply failed: {e}"), None)
    })??;

    let final_class = promoted_diff.classification.unwrap_or(classification);
    if final_class == CommitClass::HotSafe {
        let _ = crate::update_templates(|reg| *reg = new_registry.clone());
        let reconciled = if let Some(world_lock) = crate::get_world() {
            let mut world = world_lock.lock().await;
            Some(crate::reconcile_hot_safe_world(&mut world, &new_registry))
        } else {
            None
        };
        tracing::info!(
            "Committed hot-safe content changes (user: {}, rev: {})",
            user.username,
            rev
        );
        return Ok(serde_json::json!({
            "status": "applied_live",
            "revision": rev,
            "diff": promoted_diff,
            "reconciled": reconciled,
            "message": "Committed hot-safe content changes and applied live.",
        }));
    }

    crate::set_pending_restart(true);
    let mut restart_scheduled = false;
    if let Some(delay) = shutdown_delay {
        let reason = format!("content commit by {}", user.username);
        crate::shutdown::request_shutdown(delay, &reason).map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                format!("failed to schedule shutdown: {e}"),
                None,
            )
        })?;
        restart_scheduled = true;
    }
    tracing::info!(
        "Committed structural content changes requiring restart (user: {}, rev: {}, scheduled: {})",
        user.username,
        rev,
        restart_scheduled
    );

    Ok(serde_json::json!({
        "status": "committed_restart_required",
        "revision": rev,
        "diff": promoted_diff,
        "pending_restart": true,
        "restart_scheduled": restart_scheduled,
        "message": if restart_scheduled {
            "Committed structural content changes and scheduled graceful shutdown/restart."
        } else {
            "Committed structural content changes to disk; server restart required to activate."
        },
    }))
}

fn format_rpc_error(err: RpcErrorBody) -> String {
    let Some(data) = err.data else {
        return err.message;
    };
    let Some(errs) = data
        .get("errors")
        .or_else(|| data.get("integrity_errors"))
        .and_then(|v| v.as_array())
    else {
        return err.message;
    };
    if errs.is_empty() {
        return err.message;
    }
    let summary: Vec<String> = errs
        .iter()
        .take(3)
        .map(|entry| {
            let msg = entry
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("error");
            let loc = entry
                .get("path")
                .or_else(|| entry.get("template_id"))
                .and_then(|v| v.as_str());
            match loc {
                Some(l) => format!("{l}: {msg}"),
                None => msg.to_string(),
            }
        })
        .collect();
    if errs.len() > 3 {
        format!(
            "{}: {} (+{} more)",
            err.message,
            summary.join("; "),
            errs.len() - 3
        )
    } else {
        format!("{}: {}", err.message, summary.join("; "))
    }
}

/// Returns the current monotonic staging revision counter.
pub fn current_revision_public() -> u64 {
    current_revision()
}

/// Returns the current staging status summary JSON for `content_dir`.
pub fn staging_status_public(content_dir: &FsPath) -> serde_json::Value {
    status_sync(content_dir)
}

/// Loads the merged `committed + .staging` content tree into a [`TemplateRegistry`]
/// alongside the current staging revision.
pub fn load_merged_registry_sync(
    content_dir: &FsPath,
) -> Result<(oxide_core::templates::TemplateRegistry, u64), String> {
    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let temp = materialize_merged_temp(content_dir, None, &[])?;
    let report = oxide_core::content::load_registry_report(&temp);
    let errs: Vec<String> = report
        .errors
        .iter()
        .map(|e| format!("{}: {}", redacted_rel_path(&e.path, &temp), e.message))
        .collect();
    let _ = fs::remove_dir_all(&temp);
    if !errs.is_empty() {
        return Err(format!(
            "failed to load merged content: {}",
            errs.join("; ")
        ));
    }
    Ok((report.registry, current_revision()))
}

/// Stages a single content file write through the staging validation gate and returns the new revision.
pub fn stage_write_public(content_dir: &FsPath, rel: &str, content: &str) -> Result<u64, String> {
    stage_write_sync(content_dir, rel, content)
        .map(|_| current_revision())
        .map_err(format_rpc_error)
}

/// Stages a single content file deletion (or tombstone) and returns the new revision.
pub fn stage_delete_public(content_dir: &FsPath, rel: &str) -> Result<u64, String> {
    stage_delete_sync(content_dir, rel)
        .map(|_| current_revision())
        .map_err(format_rpc_error)
}

/// Atomically validates and stages the deletion of multiple content paths (e.g. an entire area)
/// without writing outside `.staging/`.
pub fn stage_delete_batch_public(content_dir: &FsPath, rels: &[String]) -> Result<u64, String> {
    if rels.is_empty() {
        return Ok(current_revision());
    }

    let mut norms = Vec::with_capacity(rels.len());
    for rel in rels {
        let norm = normalize_rel(rel);
        if is_staging_internal(&norm) {
            return Err("cannot delete staging metadata".to_string());
        }
        validate_content_asset_path(&norm).map_err(format_rpc_error)?;
        let committed_resolved =
            resolve_content_path(content_dir, &norm).map_err(format_rpc_error)?;
        reject_final_symlink(&committed_resolved, rel).map_err(format_rpc_error)?;
        if let Ok(md) = fs::symlink_metadata(&committed_resolved)
            && !md.is_file()
        {
            return Err(format!("refusing to delete directory path: {rel}"));
        }
        norms.push(norm);
    }

    let _guard = STAGING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if crate::shutdown::is_world_wipe_shutdown() {
        return Err("world wipe in progress; content mutations are disabled".to_string());
    }
    let stage_root = staging_dir(content_dir);
    let mut tombstones = load_tombstones(content_dir);
    let mut needs_validation = false;

    for norm in &norms {
        let staged_resolved = stage_root.join(norm);
        reject_final_symlink(&staged_resolved, norm).map_err(format_rpc_error)?;
        let committed_resolved = content_dir.join(norm);
        let exists_in_merged = staged_resolved.is_file()
            || (committed_resolved.is_file() && !tombstones.contains(norm));
        if !exists_in_merged {
            return Err(format!("file not found: {norm}"));
        }
        if !norm.ends_with(".rhai") {
            needs_validation = true;
        }
    }

    if needs_validation {
        let temp = materialize_merged_temp(content_dir, None, &norms)?;
        let val_res = validate_dir_or_err(&temp);
        let _ = fs::remove_dir_all(&temp);
        val_res.map_err(format_rpc_error)?;
    }

    let mut tombstones_changed = false;
    for norm in &norms {
        let staged_resolved = stage_root.join(norm);
        if staged_resolved.is_file() {
            fs::remove_file(&staged_resolved)
                .map_err(|e| format!("failed to delete staged {norm}: {e}"))?;
        }
        if content_dir.join(norm).is_file() && tombstones.insert(norm.clone()) {
            tombstones_changed = true;
        }
    }
    if tombstones_changed {
        save_tombstones(content_dir, &tombstones)?;
    }

    let rev = bump_revision();
    tracing::info!(count = norms.len(), rev, "Staged batch content deletion");
    Ok(rev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::World;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_staging_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(dir.join("areas/vale/rooms")).unwrap();
        fs::create_dir_all(dir.join("items")).unwrap();
        fs::write(
            dir.join("areas/vale/area.toml"),
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("areas/vale/rooms/square.toml"),
            "id = \"square\"\narea = \"vale\"\nname = \"Town Square\"\ndescription = \"Old desc\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("items/sword.toml"),
            "id = \"sword\"\nname = \"Sword\"\ndescription = \"\"\nitem_type = \"weapon\"\nweight = 1.0\nvalue = 10\n",
        )
        .unwrap();
        dir
    }

    fn admin_user() -> AuthedUser {
        AuthedUser {
            username: "admin".into(),
            access_level: "admin".into(),
        }
    }

    fn imm_user() -> AuthedUser {
        AuthedUser {
            username: "builder".into(),
            access_level: "immortal".into(),
        }
    }

    #[tokio::test]
    async fn area_rename_stages_move_without_touching_committed_tree() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let dir = temp_dir("rename_area");

        stage_rename_area_sync(&dir, "vale", "glen", None).unwrap();

        assert!(dir.join("areas/vale/rooms/square.toml").is_file());
        let merged = merged_file_map(&dir);
        assert!(!merged.keys().any(|rel| rel.starts_with("areas/vale/")));
        let room = read_merged_sync(&dir, "areas/glen/rooms/square.toml").unwrap();
        assert!(
            room["content"]
                .as_str()
                .unwrap()
                .contains("area = \"glen\"")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn staged_write_and_delete_stay_isolated_from_committed_tree() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let dir = temp_dir("isolated");
        stage_write_sync(
            &dir,
            "areas/vale/rooms/square.toml",
            "id = \"square\"\narea = \"vale\"\nname = \"New Square\"\ndescription = \"Staged desc\"\n",
        )
        .unwrap();

        // Committed disk file is untouched; merged view sees staged content.
        assert!(
            fs::read_to_string(dir.join("areas/vale/rooms/square.toml"))
                .unwrap()
                .contains("Old desc")
        );
        let read = read_merged_sync(&dir, "areas/vale/rooms/square.toml").unwrap();
        assert_eq!(read["staged"], true);
        assert!(read["content"].as_str().unwrap().contains("Staged desc"));

        let snap = snapshot_merged_sync(&dir).unwrap();
        assert_eq!(snap["dirty"], true);

        // Staged delete hides committed file in merged view without removing disk file.
        stage_delete_sync(&dir, "items/sword.toml").unwrap();
        assert!(dir.join("items/sword.toml").exists());
        assert!(read_merged_sync(&dir, "items/sword.toml").is_err());

        let status = status_sync(&dir);
        assert_eq!(status["classification"], "restart_required");
        assert_eq!(status["deleted"], serde_json::json!(["items/sword.toml"]));
        assert_eq!(
            status["modified"],
            serde_json::json!(["areas/vale/rooms/square.toml"])
        );

        discard_staged_sync(&dir).unwrap();
        assert_eq!(status_sync(&dir)["dirty"], false);
        assert!(read_merged_sync(&dir, "items/sword.toml").is_ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn hot_safe_commit_promotes_and_reconciles_live_world() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let _template_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
        let dir = temp_dir("hotsafe_commit");
        stage_write_sync(
            &dir,
            "areas/vale/rooms/alley.toml",
            "id = \"alley\"\narea = \"vale\"\nname = \"Alley\"\ndescription = \"New room\"\n[exits]\nsouth = \"vale:square\"\n",
        )
        .unwrap();
        stage_write_sync(
            &dir,
            "areas/vale/rooms/square.toml",
            "id = \"square\"\narea = \"vale\"\nname = \"Bright Square\"\ndescription = \"Updated live\"\n[exits]\nnorth = \"vale:alley\"\n",
        )
        .unwrap();

        let status = status_sync(&dir);
        assert_eq!(status["classification"], "hot_safe");

        // Immortal can commit hot-safe changes.
        let res = commit_staged_async(&dir, &imm_user(), false, None)
            .await
            .unwrap();
        assert_eq!(res["status"], "applied_live");
        assert!(!dir.join(".staging").exists());
        assert!(
            fs::read_to_string(dir.join("areas/vale/rooms/square.toml"))
                .unwrap()
                .contains("Bright Square")
        );
        assert!(dir.join("areas/vale/rooms/alley.toml").exists());

        // Verify live reconciler spawns new rooms and updates existing rooms.
        let mut world = World::new();
        let existing = world.spawn((
            oxide_core::Room::new("Town Square", "Old desc"),
            oxide_core::RoomFlags(0),
            oxide_core::RoomKey("vale:square".into()),
            oxide_core::ScriptParams(Default::default()),
            oxide_core::RoomTags::new(vec![]),
            oxide_core::WeatherState::default(),
            oxide_core::FloorItems::default(),
        ));
        let (reg, _) = oxide_core::content::load_registry(&dir);
        let summary = crate::reconcile_hot_safe_world(&mut world, &reg);
        assert_eq!(summary.rooms_added, 1);
        assert_eq!(summary.rooms_updated, 1);
        let room_comp = world
            .query_one::<&oxide_core::Room>(existing)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(room_comp.name, "Bright Square");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn structural_commit_requires_admin_and_marks_pending_restart() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let dir = temp_dir("structural_commit");
        stage_write_sync(
            &dir,
            "classes/mage.toml",
            "id = \"mage\"\nname = \"Mage\"\ndescription = \"\"\n",
        )
        .unwrap();

        let err = commit_staged_async(&dir, &imm_user(), false, None)
            .await
            .unwrap_err();
        assert_eq!(err.code, super::super::ws_rpc::ERR_FORBIDDEN);

        let ok = commit_staged_async(&dir, &admin_user(), false, None)
            .await
            .unwrap();
        assert_eq!(ok["status"], "committed_restart_required");
        assert_eq!(ok["pending_restart"], true);
        assert!(crate::is_pending_restart());
        crate::set_pending_restart(false);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rules_toml_is_classified_as_structural_restart_required() {
        assert!(is_structural_category("rules.toml"));
    }

    #[tokio::test]
    async fn staging_mutations_are_rejected_during_world_wipe() {
        struct WorldWipeResetGuard;
        impl Drop for WorldWipeResetGuard {
            fn drop(&mut self) {
                crate::shutdown::set_world_wipe_for_test(false);
            }
        }

        let _guard = crate::shutdown::shutdown_test_lock().lock().await;
        let dir = temp_dir("world_wipe_guard");
        crate::shutdown::set_world_wipe_for_test(true);
        let _reset = WorldWipeResetGuard;

        let write_err = stage_write_sync(
            &dir,
            "mobs/goblin.toml",
            "id = \"goblin\"\nname = \"Goblin\"\ndescription = \"\"\n",
        )
        .unwrap_err();
        assert!(write_err.message.contains("world wipe in progress"));

        let discard_err = discard_staged_sync(&dir).unwrap_err();
        assert!(discard_err.message.contains("world wipe in progress"));

        let _ = fs::remove_dir_all(&dir);
    }
}
