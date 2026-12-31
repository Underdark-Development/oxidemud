use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use oxide_core::content::load_registry_report;
use oxide_core::templates::ValidationError;
use oxide_data::WorldWipeDbCounts;

/// Exact case-sensitive phrase required to confirm a console `wipe world` command.
pub const CONFIRMATION_PHRASE: &str = "WIPE WORLD";

/// Staging directory inside `content/` that is always removed during a world wipe.
const STAGING_DIR_NAME: &str = ".staging";

/// Maximum number of simulated post-wipe validation errors displayed inline.
const MAX_VALIDATION_ERRORS_SHOWN: usize = 8;

/// All 17 content category subdirectories eligible for wiping or `--keep`.
pub const CONTENT_SUBDIRS: &[&str] = &[
    "affixes",
    "areas",
    "classes",
    "deities",
    "factions",
    "items",
    "mobs",
    "passives",
    "quests",
    "races",
    "recipes",
    "scripts",
    "sets",
    "shops",
    "skills",
    "skill_groups",
    "stances",
];

/// Validated options for a confirmed `wipe world` operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldWipePlan {
    /// Content categories (lowercase names from [`CONTENT_SUBDIRS`]) to preserve.
    pub keep: BTreeSet<String>,
}

static PENDING_WIPE_PLAN: Mutex<Option<WorldWipePlan>> = Mutex::new(None);

/// Store the confirmed wipe plan for `main` to execute after graceful drain.
pub fn set_pending_world_wipe(plan: WorldWipePlan) {
    let mut guard = PENDING_WIPE_PLAN.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(plan);
}

/// Clear any stored wipe plan (e.g., if shutdown signaling fails).
pub fn clear_pending_world_wipe() {
    let mut guard = PENDING_WIPE_PLAN.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

/// Retrieve and clear the confirmed wipe plan after server drain.
pub fn take_pending_world_wipe() -> WorldWipePlan {
    let mut guard = PENDING_WIPE_PLAN.lock().unwrap_or_else(|e| e.into_inner());
    guard.take().unwrap_or_default()
}

/// Argument parsing errors for the console `wipe` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WipeArgsError {
    /// Missing or non-`world` subcommand.
    Usage,
    /// `--keep` was passed with no value (or empty `--keep=`).
    MissingKeepValue,
    /// One or more values supplied to `--keep` are not valid content categories.
    UnrecognizedKeepValues(Vec<String>),
    /// An unrecognized flag or extra positional argument was supplied.
    UnknownArg(String),
}

impl fmt::Display for WipeArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => {
                writeln!(f, "Usage: wipe world [--keep <categories>]")?;
                write!(f, "Valid --keep categories: {}", CONTENT_SUBDIRS.join(", "))
            }
            Self::MissingKeepValue => {
                writeln!(
                    f,
                    "Error: '--keep' requires a comma-separated list of categories."
                )?;
                write!(f, "Valid categories: {}", CONTENT_SUBDIRS.join(", "))
            }
            Self::UnrecognizedKeepValues(invalid) => {
                writeln!(
                    f,
                    "Error: Unrecognized --keep value(s): {}",
                    invalid.join(", ")
                )?;
                write!(f, "Valid categories: {}", CONTENT_SUBDIRS.join(", "))
            }
            Self::UnknownArg(arg) => {
                writeln!(f, "Error: Unknown argument '{arg}'.")?;
                write!(
                    f,
                    "Usage: wipe world [--keep <cat1,cat2,...>] (comma-separated, no spaces)"
                )
            }
        }
    }
}

/// Parse arguments passed after the `wipe` console command keyword.
///
/// Accepts `world` followed only by zero or more `--keep <csv>` / `--keep=<csv>`
/// flags. Refuses unknown flags (such as `--force`) and reports all unrecognized
/// `--keep` values before confirmation can proceed.
pub fn parse_wipe_world_args(args: &str) -> Result<WorldWipePlan, WipeArgsError> {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    if tokens.first().copied() != Some("world") {
        return Err(WipeArgsError::Usage);
    }

    let mut keep = BTreeSet::new();
    let mut unrecognized = Vec::new();
    let mut i = 1;

    while i < tokens.len() {
        let token = tokens[i];
        let raw_csv = if let Some(val) = token.strip_prefix("--keep=") {
            if val.is_empty() {
                return Err(WipeArgsError::MissingKeepValue);
            }
            i += 1;
            val
        } else if token == "--keep" {
            let Some(next) = tokens.get(i + 1) else {
                return Err(WipeArgsError::MissingKeepValue);
            };
            if next.starts_with('-') {
                return Err(WipeArgsError::MissingKeepValue);
            }
            i += 2;
            next
        } else {
            return Err(WipeArgsError::UnknownArg(token.to_string()));
        };

        for segment in raw_csv.split(',') {
            let trimmed = segment.trim();
            let normalized = trimmed.to_ascii_lowercase();
            if normalized.is_empty() {
                let entry = "<empty>".to_string();
                if !unrecognized.contains(&entry) {
                    unrecognized.push(entry);
                }
            } else if CONTENT_SUBDIRS.contains(&normalized.as_str()) {
                keep.insert(normalized);
            } else {
                let entry = trimmed.to_string();
                if !unrecognized.contains(&entry) {
                    unrecognized.push(entry);
                }
            }
        }
    }

    if !unrecognized.is_empty() {
        return Err(WipeArgsError::UnrecognizedKeepValues(unrecognized));
    }

    Ok(WorldWipePlan { keep })
}

/// Pre-flight inventory of content templates, files, and simulated post-wipe
/// validation errors for the confirmation screen.
#[derive(Debug, Clone, Default)]
pub struct ContentWipeInspection {
    pub areas: usize,
    pub rooms: usize,
    pub mobs: usize,
    pub items: usize,
    pub races: usize,
    pub classes: usize,
    pub deities: usize,
    pub skills: usize,
    pub skill_groups: usize,
    pub passives: usize,
    pub stances: usize,
    pub sets: usize,
    pub affixes: usize,
    pub shops: usize,
    pub quests: usize,
    pub factions: usize,
    pub recipes: usize,
    pub scripts: usize,
    pub staged_files: usize,
    pub files_to_delete: usize,
    pub wiped_parse_errors: usize,
    pub kept_parse_errors: Vec<String>,
    pub missing_script_warnings: Vec<String>,
    pub post_wipe_validation_errors: Vec<ValidationError>,
}

impl ContentWipeInspection {
    fn category_count_label(&self, category: &str) -> String {
        match category {
            "areas" => format!("{} ({} room(s))", self.areas, self.rooms),
            "mobs" => self.mobs.to_string(),
            "items" => self.items.to_string(),
            "races" => self.races.to_string(),
            "classes" => self.classes.to_string(),
            "deities" => self.deities.to_string(),
            "skills" => self.skills.to_string(),
            "skill_groups" => self.skill_groups.to_string(),
            "passives" => self.passives.to_string(),
            "stances" => self.stances.to_string(),
            "sets" => self.sets.to_string(),
            "affixes" => self.affixes.to_string(),
            "shops" => self.shops.to_string(),
            "quests" => self.quests.to_string(),
            "factions" => self.factions.to_string(),
            "recipes" => self.recipes.to_string(),
            "scripts" => self.scripts.to_string(),
            _ => "0".to_string(),
        }
    }
}

/// Summary of filesystem deletions performed by [`execute_content_wipe_with_progress`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentWipeOutcome {
    pub files_deleted: usize,
    pub dirs_deleted: usize,
    pub staging_removed: bool,
}

fn count_files_no_follow(path: &Path) -> usize {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() || meta.is_file() {
        return 1;
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        total += count_files_no_follow(&entry.path());
    }
    total
}

/// Verify that no non-kept top-level content subdirectory is a symlink or
/// non-directory before wiping either the database or the filesystem.
pub fn validate_content_paths_for_wipe(
    content_path: &Path,
    keep: &BTreeSet<String>,
) -> Result<(), String> {
    for &subdir in CONTENT_SUBDIRS {
        if keep.contains(subdir) {
            continue;
        }
        let dir_path = content_path.join(subdir);
        let meta = match fs::symlink_metadata(&dir_path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(format!(
                    "Failed to inspect content directory '{}': {e}",
                    dir_path.display()
                ));
            }
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to wipe: '{}' is a symlink (resolve or remove symlink before wiping).",
                dir_path.display()
            ));
        }
        if !meta.is_dir() {
            return Err(format!(
                "Refusing to wipe: '{}' is not a directory.",
                dir_path.display()
            ));
        }
    }
    Ok(())
}

fn collect_kept_script_warnings(
    registry: &oxide_core::templates::TemplateRegistry,
    keep: &BTreeSet<String>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let push_if_non_empty = |warnings: &mut Vec<String>, label: &str, script: Option<&str>| {
        if let Some(s) = script.map(str::trim).filter(|s| !s.is_empty()) {
            warnings.push(format!("{label} references '{s}'"));
        }
    };

    if keep.contains("skills") {
        for (id, skill) in &registry.skills {
            push_if_non_empty(
                &mut warnings,
                &format!("skill '{id}'"),
                skill.script.as_deref(),
            );
        }
    }
    if keep.contains("mobs") {
        for (id, mob) in &registry.mobs {
            for hook in &mob.scripts {
                push_if_non_empty(
                    &mut warnings,
                    &format!("mob '{id}' ({})", hook.event),
                    Some(&hook.script),
                );
            }
        }
    }
    if keep.contains("items") {
        for (id, item) in &registry.items {
            for tr in &item.triggers {
                push_if_non_empty(
                    &mut warnings,
                    &format!("item '{id}' ({})", tr.event),
                    tr.script.as_deref(),
                );
            }
            if let Some(cons) = &item.consumable {
                push_if_non_empty(
                    &mut warnings,
                    &format!("item '{id}' (consumable)"),
                    cons.effect_script.as_deref(),
                );
            }
        }
    }
    if keep.contains("areas") {
        for (area_id, area) in &registry.areas {
            for (room_id, room) in &area.rooms {
                push_if_non_empty(
                    &mut warnings,
                    &format!("room '{area_id}:{room_id}'"),
                    room.script.as_deref(),
                );
            }
        }
    }
    if keep.contains("quests") {
        for (id, quest) in &registry.quests {
            if let Some(qs) = &quest.scripts {
                push_if_non_empty(
                    &mut warnings,
                    &format!("quest '{id}' (on_accept)"),
                    qs.on_accept.as_deref(),
                );
                push_if_non_empty(
                    &mut warnings,
                    &format!("quest '{id}' (on_update)"),
                    qs.on_update.as_deref(),
                );
                push_if_non_empty(
                    &mut warnings,
                    &format!("quest '{id}' (on_complete)"),
                    qs.on_complete.as_deref(),
                );
            }
        }
    }
    if keep.contains("recipes") {
        for (id, recipe) in &registry.recipes {
            push_if_non_empty(
                &mut warnings,
                &format!("recipe '{id}'"),
                recipe.script.as_deref(),
            );
        }
    }

    warnings.sort();
    warnings
}

/// Inspect `content_path` without modifying disk and simulate post-wipe
/// validation when `--keep` preserves a subset of categories.
pub fn inspect_content_for_wipe(
    content_path: &Path,
    keep: &BTreeSet<String>,
) -> ContentWipeInspection {
    let report = load_registry_report(content_path);
    let r = &report.registry;

    let scripts = count_files_no_follow(&content_path.join("scripts"));
    let staged_files = count_files_no_follow(&content_path.join(STAGING_DIR_NAME));

    let mut files_to_delete = staged_files;
    for &subdir in CONTENT_SUBDIRS {
        if !keep.contains(subdir) {
            files_to_delete += count_files_no_follow(&content_path.join(subdir));
        }
    }

    let post_wipe_validation_errors = if keep.is_empty() {
        Vec::new()
    } else {
        let mut simulated = r.clone();
        if !keep.contains("affixes") {
            simulated.affixes.clear();
        }
        if !keep.contains("areas") {
            simulated.areas.clear();
        }
        if !keep.contains("classes") {
            simulated.classes.clear();
        }
        if !keep.contains("deities") {
            simulated.deities.clear();
        }
        if !keep.contains("factions") {
            simulated.factions.clear();
        }
        if !keep.contains("items") {
            simulated.items.clear();
        }
        if !keep.contains("mobs") {
            simulated.mobs.clear();
        }
        if !keep.contains("passives") {
            simulated.passives.clear();
        }
        if !keep.contains("quests") {
            simulated.quests.clear();
        }
        if !keep.contains("races") {
            simulated.races.clear();
        }
        if !keep.contains("recipes") {
            simulated.recipes.clear();
        }
        if !keep.contains("sets") {
            simulated.sets.clear();
        }
        if !keep.contains("shops") {
            simulated.shops.clear();
        }
        if !keep.contains("skills") {
            simulated.skills.clear();
        }
        if !keep.contains("skill_groups") {
            simulated.skill_groups.clear();
        }
        if !keep.contains("stances") {
            simulated.stances.clear();
        }
        simulated.build_indices();
        simulated.validate()
    };

    let mut wiped_parse_errors = 0usize;
    let mut kept_parse_errors = Vec::new();
    for err in &report.errors {
        let is_wiped_cat =
            CONTENT_SUBDIRS.contains(&err.category.as_str()) && !keep.contains(&err.category);
        if is_wiped_cat {
            wiped_parse_errors += 1;
        } else {
            kept_parse_errors.push(format!(
                "{} ({}): {}",
                err.path.display(),
                err.category,
                err.message
            ));
        }
    }

    let missing_script_warnings = if !keep.is_empty() && !keep.contains("scripts") {
        collect_kept_script_warnings(r, keep)
    } else {
        Vec::new()
    };

    ContentWipeInspection {
        areas: r.areas.len(),
        rooms: r.areas.values().map(|a| a.rooms.len()).sum(),
        mobs: r.mobs.len(),
        items: r.items.len(),
        races: r.races.len(),
        classes: r.classes.len(),
        deities: r.deities.len(),
        skills: r.skills.len(),
        skill_groups: r.skill_groups.len(),
        passives: r.passives.len(),
        stances: r.stances.len(),
        sets: r.sets.len(),
        affixes: r.affixes.len(),
        shops: r.shops.len(),
        quests: r.quests.len(),
        factions: r.factions.len(),
        recipes: r.recipes.len(),
        scripts,
        staged_files,
        files_to_delete,
        wiped_parse_errors,
        kept_parse_errors,
        missing_script_warnings,
        post_wipe_validation_errors,
    }
}

fn clear_dir_contents_no_follow(dir: &Path) -> io::Result<(usize, usize)> {
    let mut files = 0usize;
    let mut dirs = 0usize;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() || meta.is_file() {
            fs::remove_file(&path)?;
            files += 1;
        } else if meta.is_dir() {
            let (sub_files, sub_dirs) = clear_dir_contents_no_follow(&path)?;
            files += sub_files;
            dirs += sub_dirs;
            fs::remove_dir(&path)?;
            dirs += 1;
        } else {
            fs::remove_file(&path)?;
            files += 1;
        }
    }

    Ok((files, dirs))
}

/// Wipe all non-kept content subdirectories (leaving empty top-level directories
/// intact to preserve Docker bind-mount ownership/permissions) and remove `.staging/`,
/// reporting progress via `on_progress` after each step.
pub fn execute_content_wipe_with_progress<F>(
    content_path: &Path,
    keep: &BTreeSet<String>,
    mut on_progress: F,
) -> Result<ContentWipeOutcome, io::Error>
where
    F: FnMut(&str),
{
    let mut outcome = ContentWipeOutcome::default();

    for &subdir in CONTENT_SUBDIRS {
        if keep.contains(subdir) {
            on_progress(&format!("Keeping {subdir}/ (via --keep)"));
            continue;
        }

        let dir_path = content_path.join(subdir);
        let meta = match fs::symlink_metadata(&dir_path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };

        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Refusing to follow symlinked content directory: {}",
                    dir_path.display()
                ),
            ));
        }

        if meta.is_dir() {
            let (files, dirs) = clear_dir_contents_no_follow(&dir_path)?;
            outcome.files_deleted += files;
            outcome.dirs_deleted += dirs;
            if files > 0 || dirs > 0 {
                on_progress(&format!("Wiped {subdir}/ ({files} file(s) deleted)"));
            } else {
                on_progress(&format!("Cleared {subdir}/ (already empty)"));
            }
        }
    }

    let staging_path = content_path.join(STAGING_DIR_NAME);
    match fs::symlink_metadata(&staging_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                fs::remove_file(&staging_path)?;
                outcome.files_deleted += 1;
                outcome.staging_removed = true;
                on_progress("Removed .staging/ symlink");
            } else if meta.is_dir() {
                let (files, dirs) = clear_dir_contents_no_follow(&staging_path)?;
                fs::remove_dir(&staging_path)?;
                outcome.files_deleted += files;
                outcome.dirs_deleted += dirs + 1;
                outcome.staging_removed = true;
                on_progress(&format!("Removed .staging/ ({files} file(s) deleted)"));
            } else {
                fs::remove_file(&staging_path)?;
                outcome.files_deleted += 1;
                outcome.staging_removed = true;
                on_progress("Removed .staging/");
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    Ok(outcome)
}

/// Format the pre-confirmation warning banner detailing deleted vs. preserved
/// data and any simulated post-wipe validation errors.
pub fn format_wipe_warning(
    content_path: &Path,
    db_path: &Path,
    keep: &BTreeSet<String>,
    content: &ContentWipeInspection,
    db: &WorldWipeDbCounts,
    online_players: usize,
    linkdead_players: usize,
) -> String {
    let mut out = String::new();
    let rule = "========================================================================\n";

    out.push('\n');
    out.push_str(rule);
    out.push_str("  [DANGER] PERMANENT WORLD WIPE — THIS ACTION CANNOT BE UNDONE\n");
    out.push_str(rule);
    out.push('\n');

    out.push_str(&format!(
        "  World Content to DELETE (under {}):\n",
        content_path.display()
    ));
    for &cat in CONTENT_SUBDIRS {
        if !keep.contains(cat) {
            let label = content.category_count_label(cat);
            out.push_str(&format!("    - {cat:<14} {label}\n"));
        }
    }
    out.push_str(&format!(
        "    - {:<14} {}\n",
        ".staging/", content.staged_files
    ));
    if content.wiped_parse_errors > 0 {
        out.push_str(&format!(
            "    (Note: {} unparseable file(s) in wiped dirs will also be deleted.)\n",
            content.wiped_parse_errors
        ));
    }
    out.push_str(&format!(
        "    Total files to delete: {}\n\n",
        content.files_to_delete
    ));

    out.push_str(&format!(
        "  Database Records to DELETE ({}):\n",
        db_path.display()
    ));
    out.push_str(&format!("    - Characters:         {}\n", db.characters));
    out.push_str(&format!("    - Persisted entities: {}\n", db.entities));
    out.push_str(&format!(
        "    - Reports:            {} ({} repl{})\n",
        db.reports,
        db.report_replies,
        if db.report_replies == 1 { "y" } else { "ies" }
    ));
    out.push_str(&format!(
        "    - Weather states:     {}\n",
        db.weather_states
    ));
    out.push_str("    - World clock:        reset to server.toml defaults\n\n");

    out.push_str("  Active Sessions:\n");
    if linkdead_players > 0 {
        out.push_str(&format!(
            "    - Online players:     {online_players} (+ {linkdead_players} linkdead) (will be disconnected without saving)\n\n"
        ));
    } else {
        out.push_str(&format!(
            "    - Online players:     {online_players} (will be disconnected without saving)\n\n"
        ));
    }

    out.push_str("  PRESERVED (will NOT be deleted):\n");
    if !keep.is_empty() {
        let kept_list: Vec<String> = keep
            .iter()
            .map(|cat| format!("{cat} ({})", content.category_count_label(cat)))
            .collect();
        out.push_str(&format!(
            "    - Kept content (--keep): {}\n",
            kept_list.join(", ")
        ));
    }
    out.push_str(&format!(
        "    - Accounts ({}) and API keys ({})\n",
        db.accounts, db.api_keys
    ));
    out.push_str(
        "    - server.toml, content/rules.toml, socials.toml, weather.toml,\n      reserved_names.toml, motd.txt, banner.txt, README.md\n",
    );
    out.push_str(
        "    - Existing scheduled backups in data/backups/ (no new backup will be created)\n",
    );

    if !content.post_wipe_validation_errors.is_empty() {
        let total = content.post_wipe_validation_errors.len();
        out.push('\n');
        out.push_str(&format!(
            "  [WARNING] Post-wipe validation found {total} broken reference(s) in kept content:\n"
        ));
        for err in content
            .post_wipe_validation_errors
            .iter()
            .take(MAX_VALIDATION_ERRORS_SHOWN)
        {
            out.push_str(&format!(
                "    - {} '{}' ({}): {}\n",
                err.template_type, err.template_id, err.field, err.message
            ));
        }
        if total > MAX_VALIDATION_ERRORS_SHOWN {
            out.push_str(&format!(
                "    ... and {} more.\n",
                total - MAX_VALIDATION_ERRORS_SHOWN
            ));
        }
        out.push_str(
            "    oxide-server will refuse to start until these references are repaired offline\n    (e.g., via Spade offline mode or editing TOML files) or dependent categories are kept.\n",
        );
    }

    if !content.missing_script_warnings.is_empty() {
        let total = content.missing_script_warnings.len();
        out.push('\n');
        out.push_str(&format!(
            "  [WARNING] Deleting scripts/ will break {total} script reference(s) in kept content:\n"
        ));
        for entry in content
            .missing_script_warnings
            .iter()
            .take(MAX_VALIDATION_ERRORS_SHOWN)
        {
            out.push_str(&format!("    - {entry}\n"));
        }
        if total > MAX_VALIDATION_ERRORS_SHOWN {
            out.push_str(&format!(
                "    ... and {} more.\n",
                total - MAX_VALIDATION_ERRORS_SHOWN
            ));
        }
        out.push_str("    Add 'scripts' to --keep to preserve these script files.\n");
    }

    if !content.kept_parse_errors.is_empty() {
        let total = content.kept_parse_errors.len();
        out.push('\n');
        out.push_str(&format!(
            "  [WARNING] Found {total} parse error(s) in preserved root/kept files:\n"
        ));
        for entry in content
            .kept_parse_errors
            .iter()
            .take(MAX_VALIDATION_ERRORS_SHOWN)
        {
            out.push_str(&format!("    - {entry}\n"));
        }
        if total > MAX_VALIDATION_ERRORS_SHOWN {
            out.push_str(&format!(
                "    ... and {} more.\n",
                total - MAX_VALIDATION_ERRORS_SHOWN
            ));
        }
        out.push_str("    These files will NOT be deleted and may still prevent startup.\n");
    }

    out.push('\n');
    out.push_str(
        "  After wiping, the server will exit cleanly (Docker/systemd will auto-restart).\n",
    );
    out.push_str(rule);
    out.push_str(&format!(
        "To confirm, type {CONFIRMATION_PHRASE} (exact, case-sensitive) and press Enter.\nType anything else (or press Enter) to cancel:\n"
    ));

    out
}

/// Return `true` only when `input` matches [`CONFIRMATION_PHRASE`] exactly.
pub fn is_valid_confirmation(input: &str) -> bool {
    input.trim() == CONFIRMATION_PHRASE
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "oxide_world_wipe_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn populate_minimal_content(dir: &Path) {
        write_file(&dir.join("rules.toml"), "format_version = 1\n");
        write_file(&dir.join("socials.toml"), "format_version = 1\n");
        write_file(&dir.join("weather.toml"), "format_version = 1\n");
        write_file(&dir.join("reserved_names.toml"), "format_version = 1\n");
        write_file(&dir.join("motd.txt"), "Welcome!\n");
        write_file(&dir.join("banner.txt"), "OxideMUD\n");
        write_file(&dir.join("README.md"), "# Content\n");

        write_file(
            &dir.join("races/human.toml"),
            "format_version = 1\nid = \"human\"\nname = \"Human\"\ndescription = \"Adaptable folk.\"\n",
        );
        write_file(
            &dir.join("skills/slash.toml"),
            "format_version = 1\nid = \"slash\"\nname = \"Slash\"\ndescription = \"A quick slash.\"\nskill_type = \"combat\"\nmax_rank = 100\n",
        );
        write_file(
            &dir.join("classes/warrior.toml"),
            "format_version = 1\nid = \"warrior\"\nname = \"Warrior\"\ndescription = \"A stalwart fighter.\"\nhit_die = 10\nallowed_races = [\"human\"]\nauto_skills = [\"slash\"]\n",
        );
        write_file(
            &dir.join("mobs/goblin.toml"),
            "format_version = 1\nid = \"goblin\"\nname = \"Goblin\"\ndescription = \"A small goblin.\"\nlevel = 1\n\n[health]\ncurrent = 20\nmax = 20\n",
        );
        write_file(
            &dir.join("areas/vale/area.toml"),
            "format_version = 1\nid = \"vale\"\nname = \"Vale\"\ndescription = \"A quiet vale.\"\nlevel_range = [1, 5]\n",
        );
        write_file(
            &dir.join("areas/vale/rooms/sq.toml"),
            "format_version = 1\nid = \"sq\"\narea = \"vale\"\nname = \"Square\"\ndescription = \"A village square.\"\n",
        );
        write_file(
            &dir.join("areas/vale/areas/crypt/area.toml"),
            "format_version = 1\nid = \"crypt\"\nname = \"Crypt\"\ndescription = \"A dark crypt.\"\nlevel_range = [2, 6]\n",
        );
        write_file(
            &dir.join("areas/vale/areas/crypt/rooms/entry.toml"),
            "format_version = 1\nid = \"entry\"\narea = \"vale.crypt\"\nname = \"Crypt Entry\"\ndescription = \"Damp stone steps.\"\n",
        );
        write_file(&dir.join("scripts/mobs/goblin.rhai"), "fn on_tick() {}\n");
        write_file(&dir.join(".staging/mobs/draft.toml"), "draft = true\n");
    }

    #[test]
    fn parse_wipe_world_args_handles_valid_and_invalid_inputs() {
        assert_eq!(parse_wipe_world_args("world"), Ok(WorldWipePlan::default()));

        let plan = parse_wipe_world_args("world --keep mobs,classes").unwrap();
        assert_eq!(
            plan.keep,
            BTreeSet::from(["classes".to_string(), "mobs".to_string()])
        );

        let plan_eq = parse_wipe_world_args("world --keep=MOBS,Classes --keep mobs,items").unwrap();
        assert_eq!(
            plan_eq.keep,
            BTreeSet::from([
                "classes".to_string(),
                "items".to_string(),
                "mobs".to_string(),
            ])
        );

        let err = parse_wipe_world_args("world --keep mobs,bogus,classs").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("bogus"));
        assert!(msg.contains("classs"));
        for cat in CONTENT_SUBDIRS {
            assert!(msg.contains(cat), "missing valid category {cat} in {msg}");
        }

        let err_empty_seg = parse_wipe_world_args("world --keep mobs,,classes").unwrap_err();
        assert!(matches!(
            err_empty_seg,
            WipeArgsError::UnrecognizedKeepValues(ref v) if v == &vec!["<empty>".to_string()]
        ));

        assert_eq!(
            parse_wipe_world_args("world --keep"),
            Err(WipeArgsError::MissingKeepValue)
        );
        assert_eq!(
            parse_wipe_world_args("world --keep="),
            Err(WipeArgsError::MissingKeepValue)
        );
        let err_dedup = parse_wipe_world_args("world --keep foo,foo,bar,foo").unwrap_err();
        assert!(matches!(
            err_dedup,
            WipeArgsError::UnrecognizedKeepValues(ref v)
                if v == &vec!["foo".to_string(), "bar".to_string()]
        ));

        let err_unknown = parse_wipe_world_args("world --force").unwrap_err();
        assert_eq!(
            err_unknown,
            WipeArgsError::UnknownArg("--force".to_string())
        );
        assert!(err_unknown.to_string().contains("no spaces"));
        assert_eq!(parse_wipe_world_args(""), Err(WipeArgsError::Usage));
        assert_eq!(parse_wipe_world_args("all"), Err(WipeArgsError::Usage));
    }

    #[test]
    fn inspect_detects_post_wipe_broken_references_for_partial_keep() {
        let dir = make_temp_dir("inspect");
        populate_minimal_content(&dir);

        // Full wipe has no broken references.
        let full = inspect_content_for_wipe(&dir, &BTreeSet::new());
        assert_eq!(full.wiped_parse_errors, 0);
        assert!(full.kept_parse_errors.is_empty());
        assert!(full.missing_script_warnings.is_empty());
        assert_eq!(full.areas, 2);
        assert_eq!(full.rooms, 2);
        assert_eq!(full.mobs, 1);
        assert_eq!(full.classes, 1);
        assert_eq!(full.races, 1);
        assert_eq!(full.skills, 1);
        assert_eq!(full.scripts, 1);
        assert_eq!(full.staged_files, 1);
        assert_eq!(full.files_to_delete, 10);
        assert!(full.post_wipe_validation_errors.is_empty());

        // Keeping only classes breaks references to race `human` and skill `slash`.
        let partial = inspect_content_for_wipe(&dir, &BTreeSet::from(["classes".to_string()]));
        assert_eq!(partial.files_to_delete, 9);
        assert!(
            !partial.post_wipe_validation_errors.is_empty(),
            "expected broken reference warnings when keeping only classes"
        );
        let warning = format_wipe_warning(
            &dir,
            Path::new("data/mud.db"),
            &BTreeSet::from(["classes".to_string()]),
            &partial,
            &WorldWipeDbCounts::default(),
            0,
            1,
        );
        assert!(warning.contains("[WARNING] Post-wipe validation found"));
        assert!(warning.contains("Kept content (--keep): classes (1)"));
        assert!(warning.contains("(+ 1 linkdead)"));

        // Keeping classes + races + skills passes validation cleanly.
        let valid_keep = BTreeSet::from([
            "classes".to_string(),
            "races".to_string(),
            "skills".to_string(),
        ]);
        let clean = inspect_content_for_wipe(&dir, &valid_keep);
        assert!(clean.post_wipe_validation_errors.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn execute_content_wipe_respects_keep_root_files_and_progress() {
        let dir = make_temp_dir("exec");
        populate_minimal_content(&dir);

        let keep = BTreeSet::from(["mobs".to_string()]);
        let mut progress = Vec::new();
        let outcome = execute_content_wipe_with_progress(&dir, &keep, |msg| {
            progress.push(msg.to_string());
        })
        .unwrap();

        assert!(outcome.staging_removed);
        assert!(outcome.files_deleted >= 9);
        assert!(progress.iter().any(|m| m.contains("Keeping mobs/")));
        assert!(progress.iter().any(|m| m.contains("Wiped areas/")));
        assert!(progress.iter().any(|m| m.contains("Removed .staging/")));

        // Kept mob file remains; wiped subdirs exist but are empty; .staging gone.
        assert!(dir.join("mobs/goblin.toml").exists());
        assert!(dir.join("areas").is_dir());
        assert_eq!(fs::read_dir(dir.join("areas")).unwrap().count(), 0);
        assert!(dir.join("classes").is_dir());
        assert_eq!(fs::read_dir(dir.join("classes")).unwrap().count(), 0);
        assert!(!dir.join(".staging").exists());

        // Root files preserved.
        for file in [
            "rules.toml",
            "socials.toml",
            "weather.toml",
            "reserved_names.toml",
            "motd.txt",
            "banner.txt",
            "README.md",
        ] {
            assert!(dir.join(file).exists(), "root file {file} should remain");
        }

        // Now wipe everything and verify load_registry_report + validate() pass cleanly.
        execute_content_wipe_with_progress(&dir, &BTreeSet::new(), |_| {}).unwrap();
        let report = load_registry_report(&dir);
        assert!(report.errors.is_empty());
        assert!(report.registry.validate().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn execute_content_wipe_handles_symlinks_safely() {
        use std::os::unix::fs::symlink;

        let dir = make_temp_dir("symlink");
        let outside = make_temp_dir("outside");
        let outside_file = outside.join("precious.txt");
        fs::write(&outside_file, "do not delete").unwrap();

        // Child symlink inside a wiped subdir: symlink removed, target untouched.
        fs::create_dir_all(dir.join("items")).unwrap();
        symlink(&outside_file, dir.join("items/link.toml")).unwrap();
        execute_content_wipe_with_progress(&dir, &BTreeSet::new(), |_| {}).unwrap();
        assert!(!dir.join("items/link.toml").exists());
        assert!(outside_file.exists());

        // Top-level symlinked category dir: refused with error.
        symlink(&outside, dir.join("mobs")).unwrap();
        let err = execute_content_wipe_with_progress(&dir, &BTreeSet::new(), |_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(outside_file.exists());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn inspect_warns_about_kept_script_refs_and_splits_parse_errors() {
        let dir = make_temp_dir("scripts_and_parse");
        populate_minimal_content(&dir);

        // Add script refs on kept skill, mob, item, room, quest, and recipe.
        write_file(
            &dir.join("skills/slash.toml"),
            "format_version = 1\nid = \"slash\"\nname = \"Slash\"\ndescription = \"A quick slash.\"\nskill_type = \"combat\"\nmax_rank = 100\nscript = \"skills/slash.rhai\"\n",
        );
        write_file(
            &dir.join("mobs/goblin.toml"),
            "format_version = 1\nid = \"goblin\"\nname = \"Goblin\"\ndescription = \"A small goblin.\"\nlevel = 1\n\n[health]\ncurrent = 20\nmax = 20\n\n[[scripts]]\nevent = \"on_ai\"\nscript = \"mobs/goblin.rhai\"\n",
        );
        write_file(
            &dir.join("items/wand.toml"),
            "format_version = 1\nid = \"wand\"\nname = \"Wand\"\ndescription = \"Zap.\"\nitem_type = \"consumable\"\n\n[consumable]\neffect_script = \"items/wand.rhai\"\n\n[[triggers]]\nevent = \"on_hit\"\nscript = \"items/hit.rhai\"\n",
        );
        write_file(
            &dir.join("areas/vale/rooms/sq.toml"),
            "format_version = 1\nid = \"sq\"\narea = \"vale\"\nname = \"Square\"\ndescription = \"A village square.\"\nscript = \"rooms/sq.rhai\"\n",
        );
        write_file(
            &dir.join("quests/q1.toml"),
            "format_version = 1\nid = \"q1\"\nname = \"Q1\"\ndescription = \"Quest.\"\nobjectives = []\n\n[rewards]\n\n[scripts]\non_accept = \"quests/accept.rhai\"\n",
        );
        write_file(
            &dir.join("recipes/brew.toml"),
            "format_version = 1\nid = \"brew\"\nname = \"Brew\"\ndescription = \"Brew.\"\ndifficulty = 1\nmaterials = []\nsuccess_chance = 100\nscript = \"recipes/brew.rhai\"\n\n[result]\ntemplate_id = \"wand\"\nquantity = 1\n",
        );

        // Add broken TOML in root rules.toml (preserved), kept mobs/, and wiped factions/.
        write_file(&dir.join("rules.toml"), "not = [valid\n");
        write_file(&dir.join("mobs/broken.toml"), "not = [valid\n");
        write_file(&dir.join("factions/broken.toml"), "not = [valid\n");

        let keep_no_scripts = BTreeSet::from([
            "skills".to_string(),
            "mobs".to_string(),
            "items".to_string(),
            "areas".to_string(),
            "quests".to_string(),
            "recipes".to_string(),
        ]);
        let info = inspect_content_for_wipe(&dir, &keep_no_scripts);
        assert_eq!(info.missing_script_warnings.len(), 7);
        assert_eq!(info.wiped_parse_errors, 1);
        assert_eq!(info.kept_parse_errors.len(), 2);

        let warning = format_wipe_warning(
            &dir,
            Path::new("data/mud.db"),
            &keep_no_scripts,
            &info,
            &WorldWipeDbCounts::default(),
            2,
            0,
        );
        assert!(warning.contains("Deleting scripts/ will break 7 script reference(s)"));
        assert!(warning.contains("Found 2 parse error(s) in preserved root/kept files"));
        assert!(warning.contains("1 unparseable file(s) in wiped dirs will also be deleted"));

        // Keeping `scripts` eliminates the missing-script warning.
        let mut keep_with_scripts = keep_no_scripts;
        keep_with_scripts.insert("scripts".to_string());
        let info_ok = inspect_content_for_wipe(&dir, &keep_with_scripts);
        assert!(info_ok.missing_script_warnings.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn validate_content_paths_rejects_symlinks_and_files_when_not_kept() {
        use std::os::unix::fs::symlink;

        let dir = make_temp_dir("validate_paths");
        let outside = make_temp_dir("validate_outside");

        symlink(&outside, dir.join("mobs")).unwrap();
        let err = validate_content_paths_for_wipe(&dir, &BTreeSet::new()).unwrap_err();
        assert!(err.contains("symlink"));

        // Allowed when kept.
        assert!(
            validate_content_paths_for_wipe(&dir, &BTreeSet::from(["mobs".to_string()])).is_ok()
        );

        // Non-directory file in place of category dir is rejected.
        write_file(&dir.join("items"), "not a dir");
        let err_file = validate_content_paths_for_wipe(&dir, &BTreeSet::from(["mobs".to_string()]))
            .unwrap_err();
        assert!(err_file.contains("not a directory"));

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn confirmation_phrase_is_exact_and_case_sensitive() {
        assert!(is_valid_confirmation("WIPE WORLD"));
        assert!(is_valid_confirmation("WIPE WORLD\n"));
        assert!(is_valid_confirmation("  WIPE WORLD\r\n"));
        assert!(!is_valid_confirmation("wipe world"));
        assert!(!is_valid_confirmation("Wipe World"));
        assert!(!is_valid_confirmation("y"));
        assert!(!is_valid_confirmation("yes"));
        assert!(!is_valid_confirmation(""));
        assert!(!is_valid_confirmation("WIPE WORLD!"));
    }
}
