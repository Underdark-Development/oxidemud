//! Renaming an area: moving its directory and rewriting every reference to it.
//!
//! Rewrites are lexical so that comments, formatting and Rhai scripts survive.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::content::validate_content_id;

const MAX_SCAN_DEPTH: usize = 16;

/// File changes required to rename an area, as content-relative paths.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AreaRenamePlan {
    /// Files to create or overwrite, with their new contents.
    pub writes: Vec<(String, String)>,
    /// Files that no longer exist after the rename.
    pub deletes: Vec<String>,
}

/// Content-relative directory of an area (`a.b` is `areas/a/areas/b`).
pub fn area_rel_dir(area_id: &str) -> String {
    area_id
        .split('.')
        .map(|seg| format!("areas/{seg}"))
        .collect::<Vec<_>>()
        .join("/")
}

/// Rewrites the top-level `id` of `area.toml` text to its last dotted segment,
/// which is the form the loader expects on disk.
pub fn localize_area_id(area_toml: &str) -> String {
    let mut out = String::with_capacity(area_toml.len());
    let mut in_table = false;
    let mut done = false;
    for line in area_toml.split_inclusive('\n') {
        in_table |= line.trim_start().starts_with('[');
        let is_id = !done
            && !in_table
            && line
                .trim_start()
                .strip_prefix("id")
                .is_some_and(|rest| rest.trim_start().starts_with('='));
        let value = is_id
            .then(|| line.split_once(['"', '\'']))
            .flatten()
            .and_then(|(_, rest)| rest.split_once(['"', '\'']))
            .map(|(value, _)| value);
        match value.and_then(|v| v.rsplit_once('.').map(|(_, local)| (v, local))) {
            Some((full, local)) => out.push_str(&line.replacen(full, local, 1)),
            None => out.push_str(line),
        }
        done |= is_id;
    }
    out
}

/// Plans the rename of area `from` to `to` over `files` (content-relative path to text).
///
/// `area_toml` optionally replaces the renamed area's own `area.toml`.
pub fn plan_area_rename(
    files: &BTreeMap<String, String>,
    from: &str,
    to: &str,
    area_toml: Option<&str>,
) -> Result<AreaRenamePlan, String> {
    for id in [from, to] {
        validate_content_id(id)?;
        if id.split('.').any(str::is_empty) {
            return Err(format!("invalid area ID '{id}'"));
        }
    }
    let parent = |id: &str| id.rsplit_once('.').map(|(p, _)| p.to_string());
    if parent(from) != parent(to) {
        return Err("renaming cannot move an area to a different parent".to_string());
    }
    let old_dir = format!("{}/", area_rel_dir(from));
    let new_dir = format!("{}/", area_rel_dir(to));
    let old_area_file = format!("{old_dir}area.toml");
    if !files.contains_key(&old_area_file) {
        return Err(format!("area '{from}' not found"));
    }
    if from == to || files.keys().any(|p| p.starts_with(&new_dir)) {
        return Err(format!("area '{to}' already exists"));
    }

    let sub_areas: BTreeSet<String> = files
        .keys()
        .filter_map(|p| p.strip_prefix(&old_dir)?.strip_suffix("/area.toml"))
        .map(|rel| {
            let segs: Vec<&str> = rel.split('/').skip(1).step_by(2).collect();
            format!("{from}.{}", segs.join("."))
        })
        .collect();

    let mut plan = AreaRenamePlan::default();
    for (path, content) in files {
        let moved = path
            .strip_prefix(&old_dir)
            .map(|rest| format!("{new_dir}{rest}"));
        let is_area_file = path == &old_area_file;
        let source = match area_toml {
            Some(replacement) if is_area_file => replacement,
            _ => content,
        };
        let mut updated = rewrite_refs(source, from, to, false);
        for sub in &sub_areas {
            let renamed = format!("{to}{}", &sub[from.len()..]);
            updated = rewrite_refs(&updated, sub, &renamed, true);
        }
        if is_area_file {
            let local = to.rsplit('.').next().unwrap_or(to);
            updated = set_area_id(&updated, local)?;
        }
        if let Some(new_path) = moved {
            plan.deletes.push(path.clone());
            plan.writes.push((new_path, updated));
        } else if updated != *content {
            plan.writes.push((path.clone(), updated));
        }
    }
    Ok(plan)
}

/// Replaces quoted `from:room` references and `area = "from"` values. With
/// `any_exact`, every quoted string equal to `from` is replaced.
fn rewrite_refs(text: &str, from: &str, to: &str, any_exact: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (start, _) in text.match_indices(from) {
        let end = start + from.len();
        let Some(quote @ ('"' | '\'')) = text[..start].chars().next_back() else {
            continue;
        };
        let next = text[end..].chars().next();
        let is_area_value = || {
            text[..start - 1]
                .trim_end()
                .strip_suffix('=')
                .map(str::trim_end)
                .and_then(|lhs| lhs.strip_suffix("area"))
                .is_some_and(|before| !before.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        };
        if next == Some(':') || (next == Some(quote) && (any_exact || is_area_value())) {
            out.push_str(&text[copied..start]);
            out.push_str(to);
            copied = end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn set_area_id(area_toml: &str, local_id: &str) -> Result<String, String> {
    let mut out = String::with_capacity(area_toml.len());
    let mut done = false;
    for line in area_toml.split_inclusive('\n') {
        let is_id = !done
            && line
                .trim_start()
                .strip_prefix("id")
                .is_some_and(|rest| rest.trim_start().starts_with('='));
        if is_id {
            let ending = if line.ends_with('\n') { "\n" } else { "" };
            out.push_str(&format!("id = \"{local_id}\"{ending}"));
            done = true;
        } else {
            out.push_str(line);
        }
    }
    if done {
        Ok(out)
    } else {
        Err("area.toml has no id field".to_string())
    }
}

fn collect_text_files(
    base: &Path,
    dir: &Path,
    depth: usize,
    out: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if depth > MAX_SCAN_DEPTH {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if file_type.is_dir() {
            collect_text_files(base, &path, depth + 1, out)?;
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext == "toml" || ext == "rhai")
            && let Ok(rel) = path.strip_prefix(base)
        {
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            out.insert(rel.to_string_lossy().replace('\\', "/"), text);
        }
    }
    Ok(())
}

/// Whether renaming area `id` affects anything besides the area itself: it has
/// rooms or sub-areas, or another file refers to it. Errs on the side of `true`.
pub fn area_has_dependents(files: &BTreeMap<String, String>, id: &str) -> bool {
    let dir = area_rel_dir(id);
    let children = [format!("{dir}/rooms/"), format!("{dir}/areas/")];
    if files
        .keys()
        .any(|p| children.iter().any(|c| p.starts_with(c)))
    {
        return true;
    }
    let probe = match id.rsplit_once('.') {
        Some((parent, _)) => format!("{parent}.__rename_probe"),
        None => "__rename_probe".to_string(),
    };
    let probe_dir = format!("{}/", area_rel_dir(&probe));
    plan_area_rename(files, id, &probe, None).map_or(true, |plan| {
        plan.writes.iter().any(|(p, _)| !p.starts_with(&probe_dir))
    })
}

/// Reads every content file an area rename can touch.
pub fn read_content_files(content_dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    collect_text_files(content_dir, content_dir, 0, &mut files)?;
    Ok(files)
}

/// Renames an area directly in a content directory on disk.
pub fn rename_area_on_disk(
    content_dir: &Path,
    from: &str,
    to: &str,
    area_toml: Option<&str>,
) -> Result<(), String> {
    let files = read_content_files(content_dir)?;
    let plan = plan_area_rename(&files, from, to, area_toml)?;

    let new_dir = content_dir.join(area_rel_dir(to));
    if new_dir.exists() {
        return Err(format!("directory {} already exists", new_dir.display()));
    }
    fs::rename(content_dir.join(area_rel_dir(from)), &new_dir)
        .map_err(|e| format!("failed to rename area dir: {e}"))?;
    for (rel, content) in &plan.writes {
        fs::write(content_dir.join(rel), content)
            .map_err(|e| format!("failed to write {rel}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_moves_area_and_rewrites_references() {
        let files: BTreeMap<String, String> = [
            (
                "areas/vale/area.toml",
                "# keep\nid = \"vale\"\nweather_zone = \"vale\"\n",
            ),
            (
                "areas/vale/areas/sewers/area.toml",
                "id = \"sewers\"\nname = \"S\"\n",
            ),
            (
                "areas/vale/areas/sewers/rooms/den.toml",
                "area = \"vale.sewers\"\ndest = \"vale:square\"\n",
            ),
            (
                "quests/q.toml",
                "room = \"vale.sewers:den\"\nname = \"vale\"\nother = \"vale_two:x\"\n",
            ),
            ("scripts/s.rhai", "teleport('vale:square');"),
        ]
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();

        let plan = plan_area_rename(&files, "vale", "glen", None).unwrap();
        let writes: BTreeMap<_, _> = plan.writes.into_iter().collect();

        assert_eq!(
            writes["areas/glen/area.toml"],
            "# keep\nid = \"glen\"\nweather_zone = \"vale\"\n"
        );
        assert_eq!(
            writes["areas/glen/areas/sewers/area.toml"],
            "id = \"sewers\"\nname = \"S\"\n"
        );
        assert_eq!(
            writes["areas/glen/areas/sewers/rooms/den.toml"],
            "area = \"glen.sewers\"\ndest = \"glen:square\"\n"
        );
        assert_eq!(
            writes["quests/q.toml"],
            "room = \"glen.sewers:den\"\nname = \"vale\"\nother = \"vale_two:x\"\n"
        );
        assert_eq!(writes["scripts/s.rhai"], "teleport('glen:square');");
        assert_eq!(plan.deletes.len(), 3);

        assert!(plan_area_rename(&files, "vale.sewers", "drains", None).is_err());
        assert!(plan_area_rename(&files, "vale", "vale", None).is_err());
    }

    #[test]
    fn test_area_has_dependents() {
        let mut files = BTreeMap::from([
            (
                "areas/vale/area.toml".to_string(),
                "id = \"vale\"\n".to_string(),
            ),
            ("quests/q.toml".to_string(), "name = \"vale\"\n".to_string()),
        ]);
        assert!(!area_has_dependents(&files, "vale"));

        files.insert(
            "quests/q.toml".to_string(),
            "room = \"vale:a\"\n".to_string(),
        );
        assert!(area_has_dependents(&files, "vale"));

        files.remove("quests/q.toml");
        files.insert("areas/vale/rooms/a.toml".to_string(), String::new());
        assert!(area_has_dependents(&files, "vale"));
    }

    #[test]
    fn test_localize_area_id() {
        assert_eq!(
            localize_area_id("id = \"vale.sewers\"\nname = \"a.b\"\n"),
            "id = \"sewers\"\nname = \"a.b\"\n"
        );
    }
}
