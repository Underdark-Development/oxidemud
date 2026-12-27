//! Meta/inspection tool handlers (`validate`, `get_stats`, `search`, `get_template_raw`).
//!
//! These operate on the content registry across all template categories and are
//! not simulation or single-entity-category behavior, so they live in their own
//! module rather than `simulation.rs` / `entities.rs`.

use rmcp::handler::server::wrapper::Parameters;

use crate::context::{rpc_call_error_string, HandlerContext};
use crate::params::*;

pub async fn validate(ctx: &HandlerContext<'_>) -> String {
    let snap = match ctx.load_snapshot().await {
        Ok(s) => s,
        Err(e) => return format!("Error: {e}"),
    };
    let validation_errors = snap.registry.validate();
    let validation_warnings = snap.registry.validate_warnings();
    if snap.errors.is_empty() && validation_errors.is_empty() && validation_warnings.is_empty() {
        return "All templates valid.".to_string();
    }
    let error_count = snap.errors.len() + validation_errors.len();
    let warning_count = validation_warnings.len();
    let mut out = if warning_count == 0 {
        format!("{error_count} validation issue(s):\n")
    } else {
        format!("{error_count} validation error(s), {warning_count} warning(s):\n")
    };
    for err in &snap.errors {
        let display_path = err
            .path
            .strip_prefix(ctx.content_path())
            .unwrap_or(&err.path);
        out.push_str(&format!(
            "  [parse/{}] {}: {}\n",
            err.category,
            display_path.display(),
            err.message
        ));
    }
    for err in &validation_errors {
        out.push_str(&format!(
            "  [{}/{}] {}: {}\n",
            err.template_type, err.template_id, err.field, err.message
        ));
    }
    for warn in &validation_warnings {
        out.push_str(&format!(
            "  [warn/{}/{}] {}: {}\n",
            warn.template_type, warn.template_id, warn.field, warn.message
        ));
    }
    out.trim().to_string()
}

pub async fn get_stats(ctx: &HandlerContext<'_>) -> String {
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let r = &registry;
    let room_count: usize = r.areas.values().map(|a| a.rooms.len()).sum();
    format!(
            "Areas: {}\nRooms: {}\nItems: {}\nMobs: {}\nRaces: {}\nClasses: {}\nSkills: {}\nSkill Groups: {}\nQuests: {}\nFactions: {}\nRecipes: {}\nShops: {}\nDeities: {}\nStances: {}\nSets: {}\nAffixes: {}\nPassives: {}",
            r.areas.len(),
            room_count,
            r.items.len(),
            r.mobs.len(),
            r.races.len(),
            r.classes.len(),
            r.skills.len(),
            r.skill_groups.len(),
            r.quests.len(),
            r.factions.len(),
            r.recipes.len(),
            r.shops.len(),
            r.deities.len(),
            r.stances.len(),
            r.sets.len(),
            r.affixes.len(),
            r.passives.len(),
        )
}

pub async fn search(ctx: &HandlerContext<'_>, params: Parameters<SearchParams>) -> String {
    let q = params.0.query.to_lowercase();
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let r = &registry;
    let mut results: Vec<String> = Vec::new();

    for (id, area) in &r.areas {
        if id.to_lowercase().contains(&q)
            || area.name.to_lowercase().contains(&q)
            || area.description.to_lowercase().contains(&q)
        {
            results.push(format!("area:{id} - {name}", name = area.name));
        }
        for (rid, room) in &area.rooms {
            if rid.to_lowercase().contains(&q)
                || room.name.to_lowercase().contains(&q)
                || room.description.to_lowercase().contains(&q)
            {
                results.push(format!("area:{id}/room:{rid} - {name}", name = room.name));
            }
        }
    }

    for (id, item) in &r.items {
        if id.to_lowercase().contains(&q)
            || item.name.to_lowercase().contains(&q)
            || item.description.to_lowercase().contains(&q)
        {
            results.push(format!("item:{id} - {name}", name = item.name));
        }
    }
    for (id, mob) in &r.mobs {
        if id.to_lowercase().contains(&q)
            || mob.name.to_lowercase().contains(&q)
            || mob.description.to_lowercase().contains(&q)
        {
            results.push(format!("mob:{id} - {name}", name = mob.name));
        }
    }
    for (id, race) in &r.races {
        if id.to_lowercase().contains(&q)
            || race.name.to_lowercase().contains(&q)
            || race.description.to_lowercase().contains(&q)
        {
            results.push(format!("race:{id} - {name}", name = race.name));
        }
    }
    for (id, cls) in &r.classes {
        if id.to_lowercase().contains(&q)
            || cls.name.to_lowercase().contains(&q)
            || cls.description.to_lowercase().contains(&q)
        {
            results.push(format!("class:{id} - {name}", name = cls.name));
        }
    }
    for (id, skill) in &r.skills {
        if id.to_lowercase().contains(&q)
            || skill.name.to_lowercase().contains(&q)
            || skill.description.to_lowercase().contains(&q)
        {
            results.push(format!("skill:{id} - {name}", name = skill.name));
        }
    }
    for (id, group) in &r.skill_groups {
        if id.to_lowercase().contains(&q)
            || group.name.to_lowercase().contains(&q)
            || group.description.to_lowercase().contains(&q)
        {
            results.push(format!("skill_group:{id} - {name}", name = group.name));
        }
    }
    for (id, quest) in &r.quests {
        if id.to_lowercase().contains(&q)
            || quest.name.to_lowercase().contains(&q)
            || quest.description.to_lowercase().contains(&q)
        {
            results.push(format!("quest:{id} - {name}", name = quest.name));
        }
    }
    for (id, faction) in &r.factions {
        if id.to_lowercase().contains(&q)
            || faction.name.to_lowercase().contains(&q)
            || faction.description.to_lowercase().contains(&q)
        {
            results.push(format!("faction:{id} - {name}", name = faction.name));
        }
    }
    for (id, recipe) in &r.recipes {
        if id.to_lowercase().contains(&q)
            || recipe.name.to_lowercase().contains(&q)
            || recipe.description.to_lowercase().contains(&q)
        {
            results.push(format!("recipe:{id} - {name}", name = recipe.name));
        }
    }
    for (id, shop) in &r.shops {
        if id.to_lowercase().contains(&q) || shop.name.to_lowercase().contains(&q) {
            results.push(format!("shop:{id} - {name}", name = shop.name));
        }
    }
    for (id, deity) in &r.deities {
        if id.to_lowercase().contains(&q)
            || deity.name.to_lowercase().contains(&q)
            || deity.description.to_lowercase().contains(&q)
        {
            results.push(format!("deity:{id} - {name}", name = deity.name));
        }
    }
    for (id, stance) in &r.stances {
        if id.to_lowercase().contains(&q) || stance.name.to_lowercase().contains(&q) {
            results.push(format!("stance:{id} - {name}", name = stance.name));
        }
    }
    for (id, set) in &r.sets {
        if id.to_lowercase().contains(&q) || set.name.to_lowercase().contains(&q) {
            results.push(format!("set:{id} - {name}", name = set.name));
        }
    }
    for (id, affix) in &r.affixes {
        if id.to_lowercase().contains(&q)
            || affix.name.to_lowercase().contains(&q)
            || affix.description.to_lowercase().contains(&q)
        {
            results.push(format!("affix:{id} - {name}", name = affix.name));
        }
    }
    for (id, passive) in &r.passives {
        if id.to_lowercase().contains(&q)
            || passive.name.to_lowercase().contains(&q)
            || passive.description.to_lowercase().contains(&q)
        {
            results.push(format!("passive:{id} - {name}", name = passive.name));
        }
    }

    if results.is_empty() {
        return format!("No results for '{q}'.");
    }
    results.sort();
    results.insert(0, format!("{} result(s):", results.len()));
    results.join("\n")
}

pub async fn get_template_raw(
    ctx: &HandlerContext<'_>,
    params: Parameters<GetTemplateRawParams>,
) -> String {
    let p = params.0;
    match crate::store::read_raw(ctx, &p.category, &p.id).await {
        Ok(c) => c,
        Err(e) => format!("Error: {e}"),
    }
}

pub async fn content_status(ctx: &HandlerContext<'_>) -> String {
    match ctx
        .call_rpc_raw("content.status", serde_json::json!({}))
        .await
    {
        Ok(val) => serde_json::to_string_pretty(&val).unwrap_or_else(|e| format!("Error: {e}")),
        Err(e) => format!("Error: {}", rpc_call_error_string(e)),
    }
}

pub async fn content_commit(
    ctx: &HandlerContext<'_>,
    params: Parameters<ContentCommitParams>,
) -> String {
    let p = params.0;
    if !p.confirm {
        return "Error: This operation promotes staged content to live. Set `confirm` to true to proceed.".to_string();
    }
    let payload = serde_json::json!({
        "confirm": p.confirm,
        "auto_restart": p.auto_restart.unwrap_or(false),
        "delay_mins": p.delay_mins,
    });
    match ctx.call_rpc_raw("content.commit", payload).await {
        Ok(val) => {
            ctx.invalidate_snapshot().await;
            serde_json::to_string_pretty(&val).unwrap_or_else(|e| format!("Error: {e}"))
        }
        Err(e) => format!("Error: {}", rpc_call_error_string(e)),
    }
}

pub async fn content_discard(
    ctx: &HandlerContext<'_>,
    params: Parameters<ContentDiscardParams>,
) -> String {
    let p = params.0;
    if !p.confirm {
        return "Error: This operation discards all staged edits. Set `confirm` to true to proceed.".to_string();
    }
    match ctx
        .call_rpc_raw("content.discard", serde_json::json!({ "confirm": true }))
        .await
    {
        Ok(val) => {
            ctx.invalidate_snapshot().await;
            serde_json::to_string_pretty(&val).unwrap_or_else(|e| format!("Error: {e}"))
        }
        Err(e) => format!("Error: {}", rpc_call_error_string(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_tools_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn validate_reports_malformed_toml_parse_errors() {
        let dir = temp_dir("validate_parse_err");
        let mobs_dir = dir.join("mobs");
        fs::create_dir_all(&mobs_dir).unwrap();
        fs::write(mobs_dir.join("broken.toml"), "this is = [not valid toml").unwrap();

        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let report = validate(&ctx).await;
        assert_ne!(report, "All templates valid.");
        assert!(report.contains("[parse/mobs]"), "got: {report}");
        assert!(report.contains("broken.toml"), "got: {report}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn get_template_raw_reads_template_by_category_and_id() {
        let dir = temp_dir("get_raw");
        let mobs_dir = dir.join("mobs");
        fs::create_dir_all(&mobs_dir).unwrap();
        let raw_content = "format_version = 1\nid = \"rat\"\nname = \"Rat\"\ndescription = \"\"\nhealth = { current = 5, max = 5 }\n";
        fs::write(mobs_dir.join("rat.toml"), raw_content).unwrap();

        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let got = get_template_raw(
            &ctx,
            Parameters(GetTemplateRawParams {
                category: "mobs".to_string(),
                id: "rat".to_string(),
            }),
        )
        .await;
        assert_eq!(got, raw_content);

        let _ = fs::remove_dir_all(&dir);
    }
}
