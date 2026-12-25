//! CRUD handlers for standalone world configuration files (`socials.toml`, `weather.toml`, & `reserved_names.toml`).

use std::collections::HashMap;
use std::fs;

use oxide_core::content_version::parse_versioned_toml;
use oxide_core::templates::{ReservedNamesConfig, SocialDef, WeatherConfig};
use rmcp::handler::server::wrapper::Parameters;
use toml_edit::{DocumentMut, Item, Table, Value};

use crate::content;
use crate::context::HandlerContext;
use crate::params::*;

/// Read a world config TOML file. Returns `Ok(None)` ONLY when the file is
/// genuinely absent (offline `NotFound` or absent from a successfully loaded
/// online snapshot); all other I/O or RPC errors return `Err`.
async fn read_config_toml(ctx: &HandlerContext<'_>, rel: &str) -> Result<Option<String>, String> {
    if ctx.has_creds() {
        let snap = ctx.load_snapshot().await?;
        return Ok(snap.raw_files.get(rel).cloned());
    }
    let path = ctx.content_path().join(rel);
    content::assert_within_content_dir(ctx.content_path(), &path)?;
    match fs::read_to_string(&path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Failed to read {rel}: {e}")),
    }
}

async fn write_config_toml(
    ctx: &HandlerContext<'_>,
    rel: &str,
    rendered: &str,
) -> Result<(), String> {
    if ctx.has_creds() {
        return ctx.write_online_file(rel, rendered).await;
    }
    let path = ctx.content_path().join(rel);
    content::assert_within_content_dir(ctx.content_path(), &path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, rendered).map_err(|e| format!("Failed to write temp {rel}: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to persist {rel}: {e}")
    })?;
    ctx.invalidate_snapshot().await;
    Ok(())
}

fn json_to_toml_item(val: &serde_json::Value) -> Result<Item, String> {
    match val {
        serde_json::Value::String(s) => Ok(Item::Value(Value::from(s.as_str()))),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Item::Value(Value::from(i)))
            } else if let Some(f) = n.as_f64() {
                Ok(Item::Value(Value::from(f)))
            } else {
                Err(format!("Unsupported numeric value: {n}"))
            }
        }
        serde_json::Value::Bool(b) => Ok(Item::Value(Value::from(*b))),
        _ => Err(format!("Unsupported weather effect value: {val}")),
    }
}

fn set_opt_str(table: &mut Table, key: &str, value: Option<String>) {
    if let Some(v) = value {
        table.insert(key, Item::Value(Value::from(v)));
    }
}

pub async fn list_socials(ctx: &HandlerContext<'_>) -> String {
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    if registry.socials.is_empty() {
        return "No socials found.".to_string();
    }
    let mut ids: Vec<&String> = registry.socials.keys().collect();
    ids.sort();
    let mut out = format!("Socials ({}):\n", ids.len());
    for id in ids {
        let s = &registry.socials[id];
        out.push_str(&format!("  {id}: {}\n", s.name));
    }
    out.trim().to_string()
}

pub async fn get_social(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let id = params.0.id;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let Some(s) = registry.socials.get(&id) else {
        return format!("Error: Social '{id}' not found.");
    };
    let mut out = format!("Social '{id}' (name: {}):", s.name);
    for (label, val) in [
        ("char_no_target", s.char_no_target.as_deref()),
        ("room_no_target", s.room_no_target.as_deref()),
        ("char_self", s.char_self.as_deref()),
        ("room_self", s.room_self.as_deref()),
        ("char_target", s.char_target.as_deref()),
        ("room_target", s.room_target.as_deref()),
        ("target_char", s.target_char.as_deref()),
    ] {
        if let Some(msg) = val {
            out.push_str(&format!("\n  {label}: {msg}"));
        }
    }
    out
}

pub async fn create_social(
    ctx: &HandlerContext<'_>,
    params: Parameters<SocialUpsertParams>,
) -> String {
    let p = params.0;
    if p.id == "format_version" {
        return "Error: 'format_version' is a reserved metadata key.".to_string();
    }
    if let Err(e) = ctx.validate_id(&p.id) {
        return format!("Error: {e}");
    }
    let raw = match read_config_toml(ctx, "socials.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => String::from("format_version = 1\n"),
        Err(e) => return format!("Error: {e}"),
    };
    let mut doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => return format!("Error: Failed to parse socials.toml: {e}"),
    };
    if doc.contains_key(&p.id) {
        return format!(
            "Error: Social '{}' already exists. Use update_social to modify it.",
            p.id
        );
    }

    let mut table = Table::new();
    table.insert(
        "name",
        Item::Value(Value::from(p.name.unwrap_or_else(|| p.id.clone()))),
    );
    set_opt_str(&mut table, "char_no_target", p.char_no_target);
    set_opt_str(&mut table, "room_no_target", p.room_no_target);
    set_opt_str(&mut table, "char_self", p.char_self);
    set_opt_str(&mut table, "room_self", p.room_self);
    set_opt_str(&mut table, "char_target", p.char_target);
    set_opt_str(&mut table, "room_target", p.room_target);
    set_opt_str(&mut table, "target_char", p.target_char);
    doc.insert(&p.id, Item::Table(table));

    let rendered = doc.to_string();
    if let Err(e) = parse_versioned_toml::<HashMap<String, SocialDef>>("socials", &rendered) {
        return format!("Error: Invalid socials.toml after create: {e}");
    }
    match write_config_toml(ctx, "socials.toml", &rendered).await {
        Ok(()) => format!("Created social '{}'.", p.id),
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn update_social(
    ctx: &HandlerContext<'_>,
    params: Parameters<SocialUpsertParams>,
) -> String {
    let p = params.0;
    if p.id == "format_version" {
        return "Error: 'format_version' is a reserved metadata key.".to_string();
    }
    if let Err(e) = ctx.validate_id(&p.id) {
        return format!("Error: {e}");
    }
    let raw = match read_config_toml(ctx, "socials.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => return "Error: socials.toml does not exist.".to_string(),
        Err(e) => return format!("Error: {e}"),
    };
    let mut doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => return format!("Error: Failed to parse socials.toml: {e}"),
    };
    let Some(table) = doc.get_mut(&p.id).and_then(Item::as_table_mut) else {
        return format!("Error: Social '{}' not found.", p.id);
    };

    set_opt_str(table, "name", p.name);
    set_opt_str(table, "char_no_target", p.char_no_target);
    set_opt_str(table, "room_no_target", p.room_no_target);
    set_opt_str(table, "char_self", p.char_self);
    set_opt_str(table, "room_self", p.room_self);
    set_opt_str(table, "char_target", p.char_target);
    set_opt_str(table, "room_target", p.room_target);
    set_opt_str(table, "target_char", p.target_char);

    let rendered = doc.to_string();
    if let Err(e) = parse_versioned_toml::<HashMap<String, SocialDef>>("socials", &rendered) {
        return format!("Error: Invalid socials.toml after update: {e}");
    }
    match write_config_toml(ctx, "socials.toml", &rendered).await {
        Ok(()) => format!("Updated social '{}'.", p.id),
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn delete_social(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    if !params.0.confirm {
        return "Error: This is a destructive operation. Set `confirm` to true to proceed."
            .to_string();
    }
    let id = params.0.id;
    if let Err(e) = ctx.validate_id(&id) {
        return format!("Error: {e}");
    }
    let raw = match read_config_toml(ctx, "socials.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => return "Error: socials.toml does not exist.".to_string(),
        Err(e) => return format!("Error: {e}"),
    };
    let mut doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => return format!("Error: Failed to parse socials.toml: {e}"),
    };
    if doc.remove(&id).is_none() {
        return format!("Error: Social '{id}' not found.");
    }

    let rendered = doc.to_string();
    if let Err(e) = parse_versioned_toml::<HashMap<String, SocialDef>>("socials", &rendered) {
        return format!("Error: Invalid socials.toml after delete: {e}");
    }
    match write_config_toml(ctx, "socials.toml", &rendered).await {
        Ok(()) => format!("Deleted social '{id}'."),
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn get_weather(ctx: &HandlerContext<'_>) -> String {
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let Some(weather) = registry.weather else {
        return "No weather configuration loaded (weather.toml absent).".to_string();
    };
    let mut out = String::new();
    out.push_str(&format!("Conditions ({}):\n", weather.conditions.len()));
    let mut cond_ids: Vec<&String> = weather.conditions.keys().collect();
    cond_ids.sort();
    for id in cond_ids {
        let c = &weather.conditions[id];
        out.push_str(&format!(
            "  {id}: {} ({:?}, {:?}) — {}\n",
            c.name, c.severity, c.condition_type, c.description
        ));
    }
    out.push_str(&format!("Seasons: {}\n", weather.seasons.len()));
    let mut zone_ids: Vec<&String> = weather.zones.keys().collect();
    zone_ids.sort();
    let zone_names: Vec<&str> = zone_ids.iter().map(|s| s.as_str()).collect();
    out.push_str(&format!(
        "Zones ({}): {}",
        zone_names.len(),
        if zone_names.is_empty() {
            "none".to_string()
        } else {
            zone_names.join(", ")
        }
    ));
    out.trim().to_string()
}

pub async fn update_weather_condition(
    ctx: &HandlerContext<'_>,
    params: Parameters<UpdateWeatherConditionParams>,
) -> String {
    let p = params.0;
    if p.id == "format_version" {
        return "Error: 'format_version' is a reserved metadata key.".to_string();
    }
    if let Err(e) = ctx.validate_id(&p.id) {
        return format!("Error: {e}");
    }
    let raw = match read_config_toml(ctx, "weather.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => String::from("format_version = 1\n"),
        Err(e) => return format!("Error: {e}"),
    };
    let mut doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => return format!("Error: Failed to parse weather.toml: {e}"),
    };

    if !doc.contains_key("conditions") {
        let mut t = Table::new();
        t.set_implicit(true);
        doc.insert("conditions", Item::Table(t));
    }
    let Some(conds) = doc.get_mut("conditions").and_then(Item::as_table_mut) else {
        return "Error: 'conditions' in weather.toml is not a table.".to_string();
    };

    let created = !conds.contains_key(&p.id);
    if created && (p.name.is_none() || p.description.is_none()) {
        return format!(
            "Error: Creating new weather condition '{}' requires both 'name' and 'description'.",
            p.id
        );
    }

    if created {
        conds.insert(&p.id, Item::Table(Table::new()));
    }
    let Some(cond_table) = conds.get_mut(&p.id).and_then(Item::as_table_mut) else {
        return format!("Error: conditions.{} is not a table.", p.id);
    };

    set_opt_str(cond_table, "name", p.name);
    set_opt_str(cond_table, "description", p.description);
    set_opt_str(cond_table, "severity", p.severity);
    set_opt_str(cond_table, "condition_type", p.condition_type);

    if let Some(effects_map) = p.effects {
        let mut eff_table = Table::new();
        for (k, v) in &effects_map {
            match json_to_toml_item(v) {
                Ok(item) => {
                    eff_table.insert(k, item);
                }
                Err(e) => return format!("Error in effects['{k}']: {e}"),
            }
        }
        cond_table.insert("effects", Item::Table(eff_table));
    }

    let rendered = doc.to_string();
    if let Err(e) = parse_versioned_toml::<WeatherConfig>("weather", &rendered) {
        return format!("Error: Invalid weather.toml: {e}");
    }
    match write_config_toml(ctx, "weather.toml", &rendered).await {
        Ok(()) => {
            if created {
                format!("Created weather condition '{}'.", p.id)
            } else {
                format!("Updated weather condition '{}'.", p.id)
            }
        }
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn delete_weather_condition(
    ctx: &HandlerContext<'_>,
    params: Parameters<DeleteIdParam>,
) -> String {
    if !params.0.confirm {
        return "Error: This is a destructive operation. Set `confirm` to true to proceed."
            .to_string();
    }
    let id = params.0.id;
    if let Err(e) = ctx.validate_id(&id) {
        return format!("Error: {e}");
    }
    let raw = match read_config_toml(ctx, "weather.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => return "Error: weather.toml does not exist.".to_string(),
        Err(e) => return format!("Error: {e}"),
    };
    let mut doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => return format!("Error: Failed to parse weather.toml: {e}"),
    };
    let Some(conds) = doc.get_mut("conditions").and_then(Item::as_table_mut) else {
        return "Error: No [conditions] table in weather.toml.".to_string();
    };
    if conds.remove(&id).is_none() {
        return format!("Error: Weather condition '{id}' not found.");
    }

    let rendered = doc.to_string();
    if let Err(e) = parse_versioned_toml::<WeatherConfig>("weather", &rendered) {
        return format!("Error: Invalid weather.toml after delete: {e}");
    }
    match write_config_toml(ctx, "weather.toml", &rendered).await {
        Ok(()) => format!("Deleted weather condition '{id}'."),
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn get_reserved_names(ctx: &HandlerContext<'_>) -> String {
    let raw = match read_config_toml(ctx, "reserved_names.toml").await {
        Ok(Some(s)) => s,
        Ok(None) => {
            return "No reserved_names.toml file found (using built-in defaults only).".to_string()
        }
        Err(e) => return format!("Error: {e}"),
    };
    let cfg = match parse_versioned_toml::<ReservedNamesConfig>("reserved_names", &raw) {
        Ok(c) => c,
        Err(e) => return format!("Error: Failed to parse reserved_names.toml: {e}"),
    };
    format!(
        "system ({}): {:?}\nimm_only ({}): {:?}\nblocked_prefixes ({}): {:?}\ncreatures ({}): {:?}\ncustom ({}): {:?}",
        cfg.system.len(),
        cfg.system,
        cfg.imm_only.len(),
        cfg.imm_only,
        cfg.blocked_prefixes.len(),
        cfg.blocked_prefixes,
        cfg.creatures.len(),
        cfg.creatures,
        cfg.custom.len(),
        cfg.custom
    )
}

pub async fn update_reserved_names(
    ctx: &HandlerContext<'_>,
    params: Parameters<UpdateReservedNamesParams>,
) -> String {
    let p = params.0;
    let mut cfg = match read_config_toml(ctx, "reserved_names.toml").await {
        Ok(Some(s)) => match parse_versioned_toml::<ReservedNamesConfig>("reserved_names", &s) {
            Ok(c) => c,
            Err(e) => return format!("Error: Failed to parse reserved_names.toml: {e}"),
        },
        Ok(None) => ReservedNamesConfig::default(),
        Err(e) => return format!("Error: {e}"),
    };

    let normalize = |mut list: Vec<String>| -> Vec<String> {
        list.iter_mut()
            .for_each(|s| *s = s.trim().to_ascii_lowercase());
        list.retain(|s| !s.is_empty());
        list.sort();
        list.dedup();
        list
    };

    if let Some(v) = p.system {
        cfg.system = normalize(v);
    }
    if let Some(v) = p.imm_only {
        cfg.imm_only = normalize(v);
    }
    if let Some(v) = p.blocked_prefixes {
        cfg.blocked_prefixes = normalize(v);
    }
    if let Some(v) = p.creatures {
        cfg.creatures = normalize(v);
    }
    if let Some(v) = p.custom {
        cfg.custom = normalize(v);
    }

    let rendered = match toml::to_string_pretty(&cfg) {
        Ok(s) => format!("format_version = 1\n\n{s}"),
        Err(e) => return format!("Error: Failed to serialize reserved_names.toml: {e}"),
    };
    if let Err(e) = parse_versioned_toml::<ReservedNamesConfig>("reserved_names", &rendered) {
        return format!("Error: Invalid reserved_names.toml after update: {e}");
    }
    match write_config_toml(ctx, "reserved_names.toml", &rendered).await {
        Ok(()) => format!(
            "Updated reserved_names.toml (system: {}, imm_only: {}, blocked_prefixes: {}, creatures: {}, custom: {}).",
            cfg.system.len(),
            cfg.imm_only.len(),
            cfg.blocked_prefixes.len(),
            cfg.creatures.len(),
            cfg.custom.len()
        ),
        Err(e) => format!("Error: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_world_cfg_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn socials_crud_preserves_comments_and_refuses_overwrite() {
        let dir = temp_dir("socials");
        fs::write(
            dir.join("socials.toml"),
            "# Header comment\nformat_version = 1\n\n[wave]\nname = \"wave\"\nchar_no_target = \"You wave.\"\n",
        )
        .unwrap();

        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let (url, key) = (None, None);
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let list = list_socials(&ctx).await;
        assert!(list.contains("wave: wave"));

        let dup = create_social(
            &ctx,
            Parameters(SocialUpsertParams {
                id: "wave".into(),
                name: None,
                char_no_target: Some("Dup".into()),
                room_no_target: None,
                char_self: None,
                room_self: None,
                char_target: None,
                room_target: None,
                target_char: None,
            }),
        )
        .await;
        assert!(dup.starts_with("Error:"), "got: {dup}");

        let created = create_social(
            &ctx,
            Parameters(SocialUpsertParams {
                id: "wink".into(),
                name: Some("wink".into()),
                char_no_target: Some("You wink.".into()),
                room_no_target: Some("$n winks.".into()),
                char_self: None,
                room_self: None,
                char_target: Some("You wink at $N.".into()),
                room_target: None,
                target_char: None,
            }),
        )
        .await;
        assert_eq!(created, "Created social 'wink'.");

        let updated = update_social(
            &ctx,
            Parameters(SocialUpsertParams {
                id: "wink".into(),
                name: None,
                char_no_target: Some("You wink knowingly.".into()),
                room_no_target: None,
                char_self: None,
                room_self: None,
                char_target: None,
                room_target: None,
                target_char: None,
            }),
        )
        .await;
        assert_eq!(updated, "Updated social 'wink'.");

        let disk = fs::read_to_string(dir.join("socials.toml")).unwrap();
        assert!(disk.contains("# Header comment"));
        assert!(disk.contains("You wink knowingly."));

        let got = get_social(&ctx, Parameters(IdParam { id: "wink".into() })).await;
        assert!(got.contains("You wink knowingly."));

        let denied = delete_social(
            &ctx,
            Parameters(DeleteIdParam {
                id: "wink".into(),
                confirm: false,
            }),
        )
        .await;
        assert!(denied.starts_with("Error:"));
        let deleted = delete_social(
            &ctx,
            Parameters(DeleteIdParam {
                id: "wink".into(),
                confirm: true,
            }),
        )
        .await;
        assert_eq!(deleted, "Deleted social 'wink'.");
        let after = fs::read_to_string(dir.join("socials.toml")).unwrap();
        assert!(!after.contains("[wink]"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn weather_crud_updates_and_deletes_conditions() {
        let dir = temp_dir("weather");
        fs::write(
            dir.join("weather.toml"),
            "format_version = 1\n\n[conditions.clear]\nname = \"Clear\"\ndescription = \"Clear sky.\"\nseverity = \"minor\"\n",
        )
        .unwrap();

        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let (url, key) = (None, None);
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let initial = get_weather(&ctx).await;
        assert!(initial.contains("clear: Clear"));

        let mut effects = serde_json::Map::new();
        effects.insert("ranged_accuracy".into(), serde_json::json!(-2));
        let up = update_weather_condition(
            &ctx,
            Parameters(UpdateWeatherConditionParams {
                id: "gale".into(),
                name: Some("Gale".into()),
                description: Some("Howling winds whip across the land.".into()),
                severity: Some("severe".into()),
                condition_type: Some("base".into()),
                effects: Some(effects),
            }),
        )
        .await;
        assert_eq!(up, "Created weather condition 'gale'.");

        let after_create = get_weather(&ctx).await;
        assert!(after_create.contains("gale: Gale"));

        let denied = delete_weather_condition(
            &ctx,
            Parameters(DeleteIdParam {
                id: "gale".into(),
                confirm: false,
            }),
        )
        .await;
        assert!(denied.starts_with("Error:"));
        let del = delete_weather_condition(
            &ctx,
            Parameters(DeleteIdParam {
                id: "gale".into(),
                confirm: true,
            }),
        )
        .await;
        assert_eq!(del, "Deleted weather condition 'gale'.");
        let after_del = get_weather(&ctx).await;
        assert!(!after_del.contains("gale: Gale"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_reserved_names_offline_get_and_update() {
        let dir = temp_dir("reserved_names");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let (url, key) = (None, None);
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let initial = get_reserved_names(&ctx).await;
        assert!(initial.contains("No reserved_names.toml"));

        let updated = update_reserved_names(
            &ctx,
            Parameters(UpdateReservedNamesParams {
                system: Some(vec![" Void ".into(), "self".into(), "void".into()]),
                imm_only: Some(vec!["God".into(), "imm".into()]),
                blocked_prefixes: Some(vec!["Admin".into(), "imm".into()]),
                creatures: Some(vec!["Kobold".into(), "snake".into()]),
                custom: Some(vec!["MyBoss".into()]),
            }),
        )
        .await;
        assert!(updated.contains("Updated reserved_names.toml"));
        assert!(updated.contains("system: 2"));
        assert!(updated.contains("custom: 1"));

        let fetched = get_reserved_names(&ctx).await;
        assert!(fetched.contains("kobold"));
        assert!(fetched.contains("myboss"));
        assert!(fetched.contains("imm"));

        let _ = fs::remove_dir_all(&dir);
    }
}
