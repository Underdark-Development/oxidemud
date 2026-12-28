use std::path::Path;

use oxide_core::content::load_registry_report;

/// Run content preflight validation against a content directory.
///
/// Parses `server.toml` (if present), loads the full template tree, runs the
/// registry cross-reference validation rules, and prints a human-readable
/// report to stdout. Returns the process exit code: `0` when clean, `1` when
/// any parse or validation error was found.
///
/// This mode is side-effect free: it never opens the database, binds ports,
/// writes logs, or starts the game loop. Intended for deployment pipelines
/// and operator preflight checks before a version cutover.
pub fn run_preflight(content_path: &Path, config_path: &Path) -> i32 {
    let mut errors = 0usize;

    // Preflight runs before the runtime logging stack is built, so install a
    // minimal stdout subscriber for diagnostics emitted via tracing (e.g.
    // zero-spawn warnings). Levels below WARN are suppressed.
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stdout)
        .with_max_level(tracing::level_filters::LevelFilter::WARN)
        .try_init();

    println!("OxideMUD content preflight — {}", content_path.display());

    // 1. server.toml (strict: parse errors are failures, unlike runtime
    //    init which falls back to defaults)
    if config_path.exists() {
        match oxide_server::config::validate_file(config_path) {
            Ok(validation) => {
                println!("  [ok]   {}", config_path.display());
                for w in &validation.warnings {
                    println!("  [warn] {}: {w}", config_path.display());
                }
            }
            Err(e) => {
                errors += 1;
                println!("  [fail] {e}");
            }
        }
    } else {
        println!(
            "  [skip] {} (not found; runtime will use built-in defaults)",
            config_path.display()
        );
    }

    // 2. Content tree parse
    let report = load_registry_report(content_path);
    for err in &report.errors {
        errors += 1;
        println!(
            "  [fail] {} ({}): {}",
            err.path.display(),
            err.category,
            err.message
        );
    }

    // 3. Cross-reference validation rules
    let validation_errors = report.registry.validate();
    for err in &validation_errors {
        errors += 1;
        println!(
            "  [fail] {} '{}': {} ({})",
            err.template_type, err.template_id, err.message, err.field
        );
    }

    let validation_warnings = report.registry.validate_warnings();
    for warn in &validation_warnings {
        println!(
            "  [warn] {} '{}': {} ({})",
            warn.template_type, warn.template_id, warn.message, warn.field
        );
    }

    // A world with no spawn points is not an error: new characters fall back
    // to the Void room. Surface it through the logging layer so operators see
    // a real WARN record.
    let total_spawns: usize = report.registry.areas.values().map(|a| a.spawns.len()).sum();
    if total_spawns == 0 {
        tracing::warn!(
            "no spawn points defined across all areas — new characters will appear in The Void"
        );
    }

    // Summary
    let r = &report.registry;
    println!(
        "Loaded: {} races, {} classes, {} items, {} mobs, {} areas, {} skills, {} quests",
        r.races.len(),
        r.classes.len(),
        r.items.len(),
        r.mobs.len(),
        r.areas.len(),
        r.skills.len(),
        r.quests.len()
    );

    if errors == 0 {
        println!("Result: OK — no content errors found.");
        0
    } else {
        println!("Result: FAILED — {errors} error(s) found.");
        1
    }
}

/// Migrate TOML templates under `content_path` (and `config_path` if present)
/// to the current `format_version` / `config_version`, preserving comments and
/// refusing downgrades. Defaults to dry-run unless `write` is true.
///
/// Side-effect free with respect to DB, logging, and network startup.
pub fn run_migrate_content(content_path: &Path, config_path: &Path, write: bool) -> i32 {
    let mode_label = if write { "WRITE" } else { "DRY-RUN" };
    println!(
        "OxideMUD migrate-content [{mode_label}] — {}",
        content_path.display()
    );

    let mut report = oxide_core::content_version::migrate_content_dir(content_path, write);
    if config_path.exists() {
        match oxide_core::content_version::migrate_server_config(config_path, write) {
            Ok(Some(change)) => report.changes.push(change),
            Ok(None) => report.skipped_up_to_date += 1,
            Err(e) => report.errors.push(e),
        }
    }

    for ch in &report.changes {
        let notes = ch.notes.join(", ");
        println!(
            "  [{}] {} ({}) v{} -> v{}: {}",
            if write { "updated" } else { "plan" },
            ch.path.display(),
            ch.category,
            ch.from_version,
            ch.to_version,
            notes
        );
    }

    for err in &report.errors {
        eprintln!("  [error] {err}");
    }

    println!(
        "Summary: {} {}, {} already up-to-date, {} error(s).",
        report.changes.len(),
        if write { "updated" } else { "pending" },
        report.skipped_up_to_date,
        report.errors.len()
    );

    if report.errors.is_empty() { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn run_migrate_content_dry_run_then_write_upgrades_content_and_server_toml() {
        let dir = std::env::temp_dir().join(format!(
            "oxide_bin_migrate_test_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let content_dir = dir.join("content");
        let items_dir = content_dir.join("items");
        fs::create_dir_all(&items_dir).unwrap();

        let item_path = items_dir.join("blade.toml");
        fs::write(
            &item_path,
            "# keep comment\nid = \"blade\"\nname = \"Blade\"\n",
        )
        .unwrap();

        let config_path = dir.join("server.toml");
        fs::write(&config_path, "server_name = \"Legacy\"\nmax_clients = 32\n").unwrap();

        // Dry-run reports pending changes without modifying files.
        let dry_code = run_migrate_content(&content_dir, &config_path, false);
        assert_eq!(dry_code, 0);
        let item_after_dry = fs::read_to_string(&item_path).unwrap();
        assert!(!item_after_dry.contains("format_version"));
        let cfg_after_dry = fs::read_to_string(&config_path).unwrap();
        assert!(cfg_after_dry.contains("server_name"));

        // Write applies both upgrades and preserves comments.
        let write_code = run_migrate_content(&content_dir, &config_path, true);
        assert_eq!(write_code, 0);
        let item_after_write = fs::read_to_string(&item_path).unwrap();
        assert!(item_after_write.contains("format_version = 1"));
        assert!(item_after_write.contains("# keep comment"));
        let cfg_after_write = fs::read_to_string(&config_path).unwrap();
        assert!(cfg_after_write.contains("realm_name"));
        assert!(cfg_after_write.contains("config_version = 1"));

        let _ = fs::remove_dir_all(&dir);
    }
}
