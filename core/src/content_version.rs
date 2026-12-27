//! Content and configuration format versioning and comment-preserving migration.
//!
//! Every TOML template file may declare an optional top-level `format_version`
//! integer (absent = legacy version `0`, treated as compatible with version `1`).
//! Files whose `format_version` exceeds the engine's supported version produce a
//! clear load error rather than silently failing to deserialize.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

/// Current content template format version supported by this engine.
pub const CURRENT_FORMAT_VERSION: u32 = 1;

/// Current `server.toml` configuration format version supported by this engine.
pub const CURRENT_CONFIG_VERSION: u32 = 1;

/// Standard subdirectory template categories under `content/`.
pub const SUBDIR_CATEGORIES: &[&str] = &[
    "races",
    "classes",
    "items",
    "mobs",
    "stances",
    "sets",
    "affixes",
    "passives",
    "skills",
    "skill_groups",
    "shops",
    "deities",
    "quests",
    "factions",
    "recipes",
];

/// Return the current format version for a content category.
pub fn current_format_version(_category: &str) -> u32 {
    CURRENT_FORMAT_VERSION
}

/// Inspect a parsed TOML table's `format_version`, validate it against the
/// engine's supported ceiling, run any needed in-memory upgrades, strip
/// `format_version`, and deserialize into `T`.
pub fn parse_versioned_toml<T: DeserializeOwned>(category: &str, raw: &str) -> Result<T, String> {
    let mut table: toml::Table = toml::from_str(raw).map_err(|e| e.to_string())?;
    let current = current_format_version(category);

    let file_version = match table.remove("format_version") {
        None => 0u32,
        Some(toml::Value::Integer(n)) => {
            if n < 0 || n > u32::MAX as i64 {
                return Err(format!(
                    "invalid format_version {n} for '{category}' (expected non-negative integer)"
                ));
            }
            n as u32
        }
        Some(other) => {
            return Err(format!(
                "invalid format_version for '{category}' (expected integer, found {})",
                other.type_str()
            ));
        }
    };

    if file_version > current {
        return Err(format!(
            "unsupported format_version {file_version} for '{category}' (engine supports up to {current}); upgrade oxide-server"
        ));
    }

    if file_version < current {
        upgrade_table_in_memory(category, file_version, current, &mut table)?;
    }

    T::deserialize(toml::Value::Table(table)).map_err(|e| e.to_string())
}

/// Upgrade an in-memory TOML table from `from_version` to `to_version`.
///
/// Legacy unversioned files (`0`) match schema version `1`, so `0 -> 1` is a
/// pass-through. Future breaking schema releases (`1 -> 2`, etc.) add
/// per-category field transforms here.
fn upgrade_table_in_memory(
    _category: &str,
    _from_version: u32,
    _to_version: u32,
    _table: &mut toml::Table,
) -> Result<(), String> {
    Ok(())
}

/// A single planned or applied TOML migration on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationChange {
    pub path: PathBuf,
    pub category: String,
    pub from_version: u32,
    pub to_version: u32,
    pub notes: Vec<String>,
}

/// Summary of running `migrate-content` across a content tree (and optional `server.toml`).
#[derive(Debug, Default, Clone)]
pub struct MigrationReport {
    pub changes: Vec<MigrationChange>,
    pub skipped_up_to_date: usize,
    pub errors: Vec<String>,
}

/// Walk a content directory, upgrading each TOML file to its category's
/// current `format_version` while preserving comments and formatting.
///
/// When `write` is `false` (dry-run), disk files are never modified. Files
/// with a `format_version` higher than the engine supports are rejected
/// cleanly in `report.errors` (downgrades are refused).
pub fn migrate_content_dir(content_path: &Path, write: bool) -> MigrationReport {
    let mut report = MigrationReport::default();

    if !content_path.exists() {
        report.errors.push(format!(
            "content directory '{}' does not exist",
            content_path.display()
        ));
        return report;
    }

    for &cat in SUBDIR_CATEGORIES {
        let dir = content_path.join(cat);
        if !dir.exists() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| !is_symlink(p) && p.extension().is_some_and(|ext| ext == "toml"))
                .collect();
            paths.sort();
            for path in paths {
                migrate_content_file(&path, cat, write, &mut report);
            }
        }
    }

    let areas_dir = content_path.join("areas");
    if areas_dir.exists() && !is_symlink(&areas_dir) {
        migrate_areas_recursive(&areas_dir, write, &mut report);
    }

    for &(filename, cat) in &[
        ("weather.toml", "weather"),
        ("socials.toml", "socials"),
        ("reserved_names.toml", "reserved_names"),
        ("rules.toml", "rules"),
    ] {
        let path = content_path.join(filename);
        if path.exists() && !is_symlink(&path) {
            migrate_content_file(&path, cat, write, &mut report);
        }
    }

    report
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn atomic_write_file(path: &Path, contents: &str) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "content.toml".to_string());
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let write_res = fs::write(&tmp_path, contents);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

fn migrate_areas_recursive(dir: &Path, write: bool, report: &mut MigrationReport) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        if is_symlink(&path) || !path.is_dir() {
            continue;
        }
        let area_file = path.join("area.toml");
        if area_file.exists() && !is_symlink(&area_file) {
            migrate_content_file(&area_file, "areas", write, report);
        }
        let rooms_dir = path.join("rooms");
        if rooms_dir.exists() && !is_symlink(&rooms_dir) {
            if let Ok(room_entries) = fs::read_dir(&rooms_dir) {
                let mut room_paths: Vec<PathBuf> = room_entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| !is_symlink(p) && p.extension().is_some_and(|ext| ext == "toml"))
                    .collect();
                room_paths.sort();
                for room_path in room_paths {
                    migrate_content_file(&room_path, "rooms", write, report);
                }
            }
        }
        let sub_areas_dir = path.join("areas");
        if sub_areas_dir.exists() && !is_symlink(&sub_areas_dir) {
            migrate_areas_recursive(&sub_areas_dir, write, report);
        }
    }
}

fn migrate_content_file(path: &Path, category: &str, write: bool, report: &mut MigrationReport) {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            report
                .errors
                .push(format!("{}: failed to read: {e}", path.display()));
            return;
        }
    };

    let mut doc = match raw.parse::<toml_edit::DocumentMut>() {
        Ok(d) => d,
        Err(e) => {
            report
                .errors
                .push(format!("{}: TOML parse error: {e}", path.display()));
            return;
        }
    };

    let target = current_format_version(category);
    let current_ver = match read_doc_version(&doc, "format_version") {
        Ok(v) => v,
        Err(e) => {
            report.errors.push(format!("{}: {e}", path.display()));
            return;
        }
    };

    if current_ver > target {
        report.errors.push(format!(
            "{}: format_version {} is newer than engine maximum {} (refusing to downgrade)",
            path.display(),
            current_ver,
            target
        ));
        return;
    }

    if current_ver == target {
        report.skipped_up_to_date += 1;
        return;
    }

    set_root_version_key(&mut doc, "format_version", target);
    let updated = doc.to_string();

    if write {
        if let Err(e) = atomic_write_file(path, &updated) {
            report
                .errors
                .push(format!("{}: failed to write: {e}", path.display()));
            return;
        }
    }

    report.changes.push(MigrationChange {
        path: path.to_path_buf(),
        category: category.to_string(),
        from_version: current_ver,
        to_version: target,
        notes: vec![format!("set format_version = {target}")],
    });
}

/// Inspect and optionally migrate `server.toml` (`config_version` and legacy
/// `server_*` → `realm_*` renames), preserving comments and formatting.
pub fn migrate_server_config(
    config_path: &Path,
    write: bool,
) -> Result<Option<MigrationChange>, String> {
    let raw = fs::read_to_string(config_path)
        .map_err(|e| format!("failed to read {}: {e}", config_path.display()))?;
    let mut doc = raw
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("failed to parse {}: {e}", config_path.display()))?;

    let current_ver = read_doc_version(&doc, "config_version")?;
    if current_ver > CURRENT_CONFIG_VERSION {
        return Err(format!(
            "{}: config_version {} is newer than engine maximum {} (refusing to downgrade)",
            config_path.display(),
            current_ver,
            CURRENT_CONFIG_VERSION
        ));
    }

    let mut notes = Vec::new();
    for &(legacy, modern) in &[
        ("server_name", "realm_name"),
        ("server_url", "realm_url"),
        ("server_version", "realm_version"),
    ] {
        if let Some((old_key, item)) = doc.as_table_mut().remove_entry(legacy) {
            if !doc.contains_key(modern) {
                let mut new_key = toml_edit::Key::new(modern);
                *new_key.leaf_decor_mut() = old_key.leaf_decor().clone();
                *new_key.dotted_decor_mut() = old_key.dotted_decor().clone();
                doc.as_table_mut().insert_formatted(&new_key, item);
                notes.push(format!("renamed `{legacy}` -> `{modern}`"));
            } else {
                notes.push(format!("removed duplicate `{legacy}` (kept `{modern}`)"));
            }
        }
    }

    if current_ver < CURRENT_CONFIG_VERSION {
        set_root_version_key(&mut doc, "config_version", CURRENT_CONFIG_VERSION);
        notes.push(format!("set config_version = {CURRENT_CONFIG_VERSION}"));
    }

    if notes.is_empty() {
        return Ok(None);
    }

    let updated = doc.to_string();
    if write {
        fs::write(config_path, updated)
            .map_err(|e| format!("failed to write {}: {e}", config_path.display()))?;
    }

    Ok(Some(MigrationChange {
        path: config_path.to_path_buf(),
        category: "server_config".to_string(),
        from_version: current_ver,
        to_version: CURRENT_CONFIG_VERSION,
        notes,
    }))
}

fn read_doc_version(doc: &toml_edit::DocumentMut, key: &str) -> Result<u32, String> {
    match doc.get(key) {
        None => Ok(0),
        Some(item) => match item.as_integer() {
            Some(n) if n >= 0 && n <= u32::MAX as i64 => Ok(n as u32),
            Some(n) => Err(format!("invalid {key} {n} (expected non-negative integer)")),
            None => Err(format!("invalid {key} (expected integer)")),
        },
    }
}

/// Insert or update a root integer version key, placing newly inserted keys at
/// the top of the root table so they always precede any `[section]` headers.
fn set_root_version_key(doc: &mut toml_edit::DocumentMut, key: &str, version: u32) {
    let had_key = doc.contains_key(key);
    doc[key] = toml_edit::value(version as i64);
    if !had_key {
        doc.as_table_mut().sort_values_by(|k1, _, k2, _| {
            if k1 == key && k2 != key {
                std::cmp::Ordering::Less
            } else if k1 != key && k2 == key {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{ItemTemplate, SocialDef};
    use std::collections::HashMap;

    #[test]
    fn parse_accepts_unversioned_and_v1_templates() {
        let raw_v0 = r#"
id = "potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#;
        let t0: ItemTemplate = parse_versioned_toml("items", raw_v0).expect("v0 should parse");
        assert_eq!(t0.id, "potion");

        let raw_v1 = format!("format_version = 1\n{raw_v0}");
        let t1: ItemTemplate = parse_versioned_toml("items", &raw_v1).expect("v1 should parse");
        assert_eq!(t1.id, "potion");
    }

    #[test]
    fn parse_strips_format_version_from_socials_map() {
        let raw = r#"
format_version = 1

[wave]
name = "wave"
char_no_arg = "You wave."
others_no_arg = "{actor} waves."
"#;
        let map: HashMap<String, SocialDef> =
            parse_versioned_toml("socials", raw).expect("socials should parse cleanly");
        assert!(map.contains_key("wave"));
        assert!(!map.contains_key("format_version"));
    }

    #[test]
    fn parse_rejects_future_and_non_integer_versions() {
        let future = r#"
format_version = 99
id = "potion"
name = "Potion"
description = "d"
item_type = "misc"
"#;
        let err = parse_versioned_toml::<ItemTemplate>("items", future).unwrap_err();
        assert!(err.contains("99"), "unexpected error: {err}");

        let bad_type = r#"
format_version = "1"
id = "potion"
name = "Potion"
description = "d"
item_type = "misc"
"#;
        let err = parse_versioned_toml::<ItemTemplate>("items", bad_type).unwrap_err();
        assert!(err.contains("expected integer"), "unexpected error: {err}");
    }

    #[test]
    fn migrate_content_dir_dry_run_write_comment_preserve_and_no_downgrade() {
        let dir = std::env::temp_dir().join(format!("oxide_mig_test_{}", fastrand::u64(..)));
        let items_dir = dir.join("items");
        let area_rooms_dir = dir.join("areas").join("vale").join("rooms");
        fs::create_dir_all(&items_dir).unwrap();
        fs::create_dir_all(&area_rooms_dir).unwrap();

        let item_path = items_dir.join("dagger.toml");
        let orig_item = "# Iron dagger header\nid = \"dagger\"\nname = \"Dagger\"\ndescription = \"Sharp.\"\nitem_type = \"weapon\"\n\n[weapon]\ndamage = \"1d4\"\ndamage_type = \"piercing\"\n";
        fs::write(&item_path, orig_item).unwrap();

        let future_path = items_dir.join("future.toml");
        fs::write(&future_path, "format_version = 99\nid = \"future\"\n").unwrap();

        let area_path = dir.join("areas").join("vale").join("area.toml");
        fs::write(
            &area_path,
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"d\"\n",
        )
        .unwrap();
        let room_path = area_rooms_dir.join("square.toml");
        fs::write(
            &room_path,
            "id = \"square\"\narea = \"vale\"\nname = \"Square\"\ndescription = \"d\"\n",
        )
        .unwrap();

        // Dry run should report changes + downgrade refusal without altering disk
        let dry = migrate_content_dir(&dir, false);
        assert_eq!(dry.changes.len(), 3);
        assert_eq!(dry.errors.len(), 1);
        assert!(dry.errors[0].contains("refusing to downgrade"));
        assert_eq!(fs::read_to_string(&item_path).unwrap(), orig_item);

        // Remove future file, run --write, verify comments preserved & valid TOML before [weapon]
        fs::remove_file(&future_path).unwrap();
        let applied = migrate_content_dir(&dir, true);
        assert_eq!(applied.changes.len(), 3);
        assert!(applied.errors.is_empty());

        let rewritten = fs::read_to_string(&item_path).unwrap();
        assert!(rewritten.contains("# Iron dagger header"));
        let parsed: ItemTemplate = parse_versioned_toml("items", &rewritten).unwrap();
        assert_eq!(parsed.id, "dagger");
        assert!(parsed.weapon.is_some());

        // Idempotent second run
        let second = migrate_content_dir(&dir, true);
        assert!(second.changes.is_empty());
        assert_eq!(second.skipped_up_to_date, 3);
        assert!(second.errors.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_server_config_renames_legacy_keys_and_stamps_version() {
        let dir = std::env::temp_dir().join(format!("oxide_cfg_mig_{}", fastrand::u64(..)));
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("server.toml");
        fs::write(
            &cfg_path,
            "# Realm config\nserver_name = \"Test\"\nserver_version = \"1.0\"\nmax_clients = 32\n\n[logging]\nretention_days = 5\n",
        )
        .unwrap();

        let dry = migrate_server_config(&cfg_path, false).unwrap().unwrap();
        assert_eq!(dry.from_version, 0);
        assert_eq!(dry.to_version, 1);
        assert!(dry.notes.iter().any(|n| n.contains("realm_name")));

        let applied = migrate_server_config(&cfg_path, true).unwrap().unwrap();
        assert_eq!(applied.to_version, 1);
        let text = fs::read_to_string(&cfg_path).unwrap();
        assert!(text.contains("# Realm config"));
        assert!(text.contains("config_version = 1"));
        assert!(text.contains("realm_name = \"Test\""));
        assert!(!text.contains("server_name"));

        // Re-running yields None
        assert!(migrate_server_config(&cfg_path, true).unwrap().is_none());

        // Refuses downgrade
        fs::write(&cfg_path, "config_version = 99\nrealm_name = \"Test\"\n").unwrap();
        let err = migrate_server_config(&cfg_path, true).unwrap_err();
        assert!(err.contains("refusing to downgrade"));

        let _ = fs::remove_dir_all(&dir);
    }
}
