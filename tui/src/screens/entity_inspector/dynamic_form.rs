use std::collections::{BTreeMap, HashSet};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use toml::Table as TomlTable;
use toml::Value;
use unicode_width::UnicodeWidthStr;

use crate::components::Table;
use crate::components::table::{Badge, BadgeKind, RowBadges};
use crate::theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMeta {
    SectionHeader {
        id: String,
        title: String,
        total_fields: usize,
        filled_fields: usize,
        collapsed: bool,
    },
    Scalar {
        field: String,
        value: String,
    },
    PrimitiveArray {
        field: String,
        values: Vec<String>,
    },
    ArrayHeader {
        field: String,
        count: usize,
        collapsed: bool,
    },
    ObjectArrayItem {
        array_field: String,
        index: usize,
        summary: String,
        has_script: bool,
        script_val: Option<String>,
        badges: Vec<Badge>,
    },
}

impl RowMeta {
    pub fn field_name(&self) -> &str {
        match self {
            RowMeta::SectionHeader { id, .. } => id,
            RowMeta::Scalar { field, .. } => field,
            RowMeta::PrimitiveArray { field, .. } => field,
            RowMeta::ArrayHeader { field, .. } => field,
            RowMeta::ObjectArrayItem { array_field, .. } => array_field,
        }
    }

    pub fn is_decoration(&self) -> bool {
        false
    }
}

/// View options controlling section collapsing, array collapsing, empty optional field visibility, and filtering.
#[derive(Debug, Clone)]
pub struct FormViewOptions<'a> {
    pub show_empty_fields: bool,
    pub collapsed_sections: &'a HashSet<String>,
    pub expanded_empty_sections: &'a HashSet<String>,
    pub collapsed_arrays: &'a HashSet<String>,
    pub filter: &'a str,
}

impl<'a> FormViewOptions<'a> {
    pub fn show_all() -> FormViewOptions<'static> {
        static EMPTY_SET: std::sync::LazyLock<HashSet<String>> =
            std::sync::LazyLock::new(HashSet::new);
        FormViewOptions {
            show_empty_fields: true,
            collapsed_sections: &EMPTY_SET,
            expanded_empty_sections: &EMPTY_SET,
            collapsed_arrays: &EMPTY_SET,
            filter: "",
        }
    }
}

/// Maps any entity field path to `(section_id, section_title, section_order)`.
pub fn section_for_field(category: &str, field_path: &str) -> (&'static str, &'static str, usize) {
    let f = field_path.trim();
    if matches!(f, "id" | "name" | "short_desc" | "description" | "area") {
        return ("identity", "Identity", 0);
    }
    if f == "params" || f.starts_with("params.") {
        return ("params", "Custom Params", 8);
    }

    match category {
        "mobs" => {
            if matches!(
                f,
                "level" | "armor" | "damage" | "damage_type" | "xp_value" | "size"
            ) || f.starts_with("health.")
                || f.starts_with("attributes.")
                || f.starts_with("unarmed_attack.")
            {
                ("combat", "Combat & Stats", 1)
            } else if matches!(
                f,
                "race"
                    | "factions"
                    | "aggro_factions"
                    | "faction_aggro_threshold"
                    | "kill_impacts_faction"
                    | "kill_faction_propagate"
                    | "kill_faction_impacts"
                    | "friendly"
                    | "banker"
                    | "shop"
                    | "ai_mode"
                    | "aggro_players"
                    | "aggro_mobs"
                    | "aggro_range"
                    | "aggro_race"
                    | "wander_area"
                    | "wander_rooms"
                    | "patrol_route"
                    | "languages"
                    | "trainer_types"
            ) {
                ("behavior", "Behavior & AI", 2)
            } else if f == "skills" || f == "equipment" || f.starts_with("allowed_") {
                ("abilities", "Abilities & Equipment", 3)
            } else if f == "loot"
                || f.starts_with("loot.")
                || f == "scripts"
                || f == "triggers"
                || is_script_field_name(f)
            {
                ("loot_scripts", "Loot & Scripts", 4)
            } else {
                ("general", "Other Properties", 5)
            }
        }
        "items" => {
            if f == "consumable" || f.starts_with("consumable.") {
                ("consumable", "Consumable", 2)
            } else if f.starts_with("allowed_") {
                ("restrictions", "Restrictions", 3)
            } else if f == "triggers" || f == "scripts" || is_script_field_name(f) {
                ("scripts", "Triggers & Scripts", 4)
            } else if matches!(
                f,
                "item_type"
                    | "subtype"
                    | "rarity"
                    | "quality"
                    | "level_requirement"
                    | "weight"
                    | "value"
                    | "flags"
                    | "equipment.slot"
            ) || f.starts_with("weapon.")
                || f.starts_with("armor.")
                || f.starts_with("set.")
                || f.starts_with("container.")
                || f.starts_with("durability.")
                || f.starts_with("requires_skill")
            {
                ("stats", "Stats & Value", 1)
            } else {
                ("general", "Other Properties", 5)
            }
        }
        "rooms" => {
            if f == "exits" || f.starts_with("exits.") || f == "portals" {
                ("exits", "Exits & Portals", 1)
            } else if matches!(
                f,
                "flags" | "allow_revive" | "no_weather" | "exclude_weather"
            ) || f.starts_with("additional_weather")
            {
                ("environment", "Environment & Flags", 2)
            } else if f == "content" || f.starts_with("content.") || is_script_field_name(f) {
                ("content", "Content & Scripts", 3)
            } else {
                ("general", "Other Properties", 5)
            }
        }
        "quests" => {
            if matches!(
                f,
                "level_requirement"
                    | "repeatable"
                    | "auto_complete"
                    | "giver_npc"
                    | "turn_in_npc"
                    | "prerequisites"
            ) {
                ("setup", "Setup & Prerequisites", 1)
            } else if f == "objectives" {
                ("objectives", "Objectives", 2)
            } else if f == "rewards" || f.starts_with("rewards.") {
                ("rewards", "Rewards", 3)
            } else if f == "scripts" || f.starts_with("scripts.") || is_script_field_name(f) {
                ("scripts", "Scripts", 4)
            } else {
                ("general", "Other Properties", 5)
            }
        }
        "areas" => {
            if f == "spawns" {
                ("spawns", "Spawns", 2)
            } else {
                ("environment", "Environment & Reset", 1)
            }
        }
        "classes" | "races" => {
            if f.starts_with("allowed_")
                || matches!(
                    f,
                    "racial_abilities" | "auto_skills" | "skill_pool" | "starting_items"
                )
            {
                ("abilities", "Capabilities & Lists", 2)
            } else {
                ("attributes", "Attributes & Progression", 1)
            }
        }
        "skills" => {
            if f == "script" || is_script_field_name(f) {
                ("scripts", "Scripts", 3)
            } else if matches!(
                f,
                "must_train" | "use_while_fighting" | "use_while_sitting" | "trainer_types"
            ) || f.starts_with("allowed_")
            {
                ("availability", "Availability", 2)
            } else {
                ("mechanics", "Mechanics & Cost", 1)
            }
        }
        "shops" => {
            if f == "inventory" {
                ("inventory", "Inventory", 2)
            } else {
                ("pricing", "Pricing & Policy", 1)
            }
        }
        "recipes" => {
            if f == "script" || is_script_field_name(f) {
                ("scripts", "Scripts", 3)
            } else if f == "materials" || f == "result" || f.starts_with("result.") {
                ("materials", "Materials & Output", 2)
            } else {
                ("crafting", "Crafting Requirements", 1)
            }
        }
        _ => ("properties", "Properties", 1),
    }
}

/// Returns whether a field should stay visible (even when empty and `show_empty_fields == false`)
/// because it belongs to the currently selected mode (e.g. `ai_mode = "patrol"` -> `patrol_route`).
pub fn is_contextually_relevant(category: &str, toml_val: &Value, field_path: &str) -> bool {
    let f = field_path.trim();
    if category == "mobs" {
        let is_bool = |key: &str| toml_val.get(key).and_then(Value::as_bool).unwrap_or(false);
        let mode = toml_val
            .get("ai_mode")
            .and_then(Value::as_str)
            .unwrap_or("idle")
            .trim();
        let aggro_factions_non_empty = toml_val
            .get("aggro_factions")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());

        if f == "aggro_factions" {
            return is_bool("aggro_players")
                || is_bool("aggro_mobs")
                || matches!(mode, "aggro" | "aggressive");
        }
        if f == "faction_aggro_threshold" {
            return aggro_factions_non_empty;
        }
        if matches!(f, "kill_faction_propagate" | "kill_faction_impacts") {
            return is_bool("kill_impacts_faction");
        }
        return match mode {
            "patrol" => f == "patrol_route",
            "wander" => matches!(f, "wander_area" | "wander_rooms"),
            "aggro" | "aggressive" => matches!(
                f,
                "aggro_range" | "aggro_players" | "aggro_mobs" | "aggro_race" | "aggro_factions"
            ),
            _ => false,
        };
    }
    if category == "items" {
        let item_type = toml_val
            .get("item_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        return match item_type.as_str() {
            "weapon" => f.starts_with("weapon.") || f == "equipment.slot",
            "armor" => f.starts_with("armor.") || f == "equipment.slot",
            "consumable" => f.starts_with("consumable."),
            "container" => f.starts_with("container."),
            _ => false,
        };
    }
    false
}

/// Core fields always shown in Form view even when unset.
pub fn is_core_field(category: &str, field_path: &str) -> bool {
    let f = field_path.trim();
    if matches!(f, "id" | "name" | "description") {
        return true;
    }
    match category {
        "rooms" => f == "area",
        "items" => f == "item_type",
        "skills" => f == "skill_type",
        "classes" => f == "hit_die",
        "mobs" => matches!(f, "level" | "ai_mode" | "factions" | "kill_impacts_faction"),
        "areas" => f == "spawns",
        "quests" => f == "objectives",
        "shops" => f == "inventory",
        "recipes" => f == "materials",
        _ => false,
    }
}

/// Returns `(group_id, group_title)` when a dotted field path should be rendered
/// as a visually indented sub-section beneath the enclosing section.
pub fn subgroup_for_field(
    section_id: &str,
    field_path: &str,
) -> Option<(&'static str, &'static str)> {
    let trimmed = field_path.trim();
    let (prefix, _) = trimmed.split_once('.')?;
    // Skip prefixes that already match the enclosing section title.
    let redundant = matches!(
        (section_id, prefix),
        ("consumable", "consumable")
            | ("exits", "exits")
            | ("scripts", "scripts")
            | ("rewards", "rewards")
            | ("content", "content")
            | ("loot_scripts", "loot")
            | ("params", "params")
    );
    if redundant {
        return None;
    }
    match prefix {
        "health" => Some(("health", "Health")),
        "attributes" => Some(("attributes", "Attributes")),
        "unarmed_attack" => Some(("unarmed_attack", "Unarmed Attack")),
        "weapon" => Some(("weapon", "Weapon")),
        "armor" => Some(("armor", "Armor")),
        "container" => Some(("container", "Container")),
        "durability" => Some(("durability", "Durability")),
        "set" => Some(("set", "Item Set")),
        "equipment" => Some(("equipment", "Equipment")),
        "requires_skill" | "skill_requirement" => Some(("skill_req", "Skill Requirement")),
        "targeting" => Some(("targeting", "Targeting")),
        "cost" => Some(("cost", "Resource Cost")),
        "result" => Some(("result", "Crafting Output")),
        _ => None,
    }
}

/// Formats a canonical TOML field path into a clean display label,
/// stripping redundant section or sub-section prefixes where obvious.
pub fn humanize_field_label(field_path: &str, section_id: &str) -> String {
    let trimmed = field_path.trim();
    let stripped = if subgroup_for_field(section_id, trimmed).is_some() {
        trimmed
            .split_once('.')
            .map(|(_, rest)| rest)
            .unwrap_or(trimmed)
    } else {
        match section_id {
            "consumable" => trimmed.strip_prefix("consumable.").unwrap_or(trimmed),
            "exits" => trimmed.strip_prefix("exits.").unwrap_or(trimmed),
            "scripts" => trimmed.strip_prefix("scripts.").unwrap_or(trimmed),
            "rewards" => trimmed.strip_prefix("rewards.").unwrap_or(trimmed),
            "content" => trimmed.strip_prefix("content.").unwrap_or(trimmed),
            "loot_scripts" => trimmed.strip_prefix("loot.").unwrap_or(trimmed),
            _ => trimmed,
        }
    };

    match stripped {
        "short_desc" => "Short Desc".to_string(),
        "reset_interval.secs" => "Reset Interval (s)".to_string(),
        "cooldown_secs" => "Cooldown (s)".to_string(),
        "cast_time_ms" => "Cast Time (ms)".to_string(),
        "respawn_secs" => "Respawn (s)".to_string(),
        "restock_secs" => "Restock (s)".to_string(),
        "bab" => "Base Attack Bonus".to_string(),
        "ac_bonus" => "AC Bonus".to_string(),
        "ac_penalty" => "AC Penalty".to_string(),
        "hp" => "HP".to_string(),
        "mp" => "MP".to_string(),
        "xp_value" => "XP Value".to_string(),
        "id" => "ID".to_string(),
        "giver_npc" => "Giver NPC".to_string(),
        "turn_in_npc" => "Turn-In NPC".to_string(),
        other => humanize_key(other),
    }
}

pub fn build_section_header_line(
    title: &str,
    filled: usize,
    total: usize,
    collapsed: bool,
    is_selected: bool,
    width: usize,
) -> Line<'static> {
    let arrow = if collapsed { "▸" } else { "▾" };
    let count_str = if filled == 0 {
        if total == 1 {
            "empty (1 field)".to_string()
        } else {
            format!("empty ({total} fields)")
        }
    } else {
        format!("{filled}/{total}")
    };

    let prefix = format!(" {arrow} {title} ");
    let suffix = format!(" {count_str} ");
    let prefix_w = UnicodeWidthStr::width(prefix.as_str());
    let suffix_w = UnicodeWidthStr::width(suffix.as_str());
    let target_w = width.max(prefix_w + suffix_w + 4);
    let dash_count = target_w.saturating_sub(prefix_w + suffix_w);
    let rule = "─".repeat(dash_count);

    let (title_style, rule_style, count_style) = if is_selected {
        (
            theme::selected_row(),
            theme::selected_row(),
            theme::selected_row(),
        )
    } else {
        (
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
            Style::default().fg(theme::BORDER),
            Style::default().fg(theme::FG_MUTED),
        )
    };

    Line::from(vec![
        Span::styled(prefix, title_style),
        Span::styled(rule, rule_style),
        Span::styled(suffix, count_style),
    ])
}

/// Flattens an entity's TOML value into Table rows with badges and returns row metadata.
pub fn populate_dynamic_table(
    table: &mut Table,
    category: &str,
    toml_val: &Value,
    all_known_fields: bool,
) -> Vec<RowMeta> {
    let opts = FormViewOptions::show_all();
    populate_dynamic_table_with_options(table, category, toml_val, all_known_fields, &opts)
}

/// Flattens an entity's TOML value into sectioned Table rows using view/filter options.
pub fn populate_dynamic_table_with_options(
    table: &mut Table,
    category: &str,
    toml_val: &Value,
    all_known_fields: bool,
    options: &FormViewOptions<'_>,
) -> Vec<RowMeta> {
    let mut rows: Vec<FlattenedRow> = Vec::new();

    if let Value::Table(map) = toml_val {
        flatten_table_recursive(&mut rows, "", map);
    }

    if all_known_fields {
        inject_missing_fields(&mut rows, category);
    }

    // Sort rows intuitively before grouping array sub-rows under their headers
    rows.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));

    struct FormItem {
        field_path: String,
        is_filled: bool,
        rows: Vec<FlattenedRow>,
    }

    let mut items: Vec<FormItem> = Vec::new();
    let mut iter = rows.into_iter().peekable();
    while let Some(first) = iter.next() {
        let field_path = first.meta.field_name().to_string();
        let is_filled = match &first.meta {
            RowMeta::Scalar { field, value } => {
                if category == "mobs" && field == "wander_area" {
                    value.trim().eq_ignore_ascii_case("true")
                } else if category == "mobs" && field == "kill_faction_propagate" {
                    toml_val
                        .get("kill_impacts_faction")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                } else {
                    !value.trim().is_empty()
                }
            }
            RowMeta::PrimitiveArray { values, .. } => !values.is_empty(),
            RowMeta::ArrayHeader { count, .. } => *count > 0,
            _ => true,
        };
        let mut group = vec![first];
        while let Some(next) = iter.peek() {
            let belongs = matches!(next.meta, RowMeta::ObjectArrayItem { .. })
                && next.meta.field_name() == field_path;
            if belongs {
                if let Some(item_row) = iter.next() {
                    group.push(item_row);
                }
            } else {
                break;
            }
        }
        items.push(FormItem {
            field_path,
            is_filled,
            rows: group,
        });
    }

    // Group items into ordered sections
    type SectionKey = (usize, &'static str, &'static str);
    let mut sections: BTreeMap<SectionKey, Vec<FormItem>> = BTreeMap::new();
    for item in items {
        let (sec_id, sec_title, sec_order) = section_for_field(category, &item.field_path);
        sections
            .entry((sec_order, sec_id, sec_title))
            .or_default()
            .push(item);
    }

    let filter_tokens: Vec<&str> = options.filter.split_whitespace().collect();
    let mut row_metas = Vec::new();

    for ((_, sec_id, sec_title), sec_items) in sections {
        let total_fields = sec_items.len();
        let filled_fields = sec_items.iter().filter(|it| it.is_filled).count();

        let visible_items: Vec<FormItem> = sec_items
            .into_iter()
            .filter(|item| {
                if !filter_tokens.is_empty() {
                    let label = humanize_field_label(&item.field_path, sec_id);
                    filter_tokens.iter().all(|tok| {
                        crate::components::fuzzy::fuzzy_match_score(tok, &label).is_some()
                            || crate::components::fuzzy::fuzzy_match_score(tok, &item.field_path)
                                .is_some()
                            || item.rows.iter().any(|r| {
                                crate::components::fuzzy::fuzzy_match_score(tok, &r.display_value)
                                    .is_some()
                            })
                    })
                } else {
                    options.show_empty_fields
                        || options.expanded_empty_sections.contains(sec_id)
                        || item.is_filled
                        || is_core_field(category, &item.field_path)
                        || is_contextually_relevant(category, toml_val, &item.field_path)
                }
            })
            .collect();

        if !filter_tokens.is_empty() && visible_items.is_empty() {
            continue;
        }

        let has_contextual = visible_items
            .iter()
            .any(|it| is_contextually_relevant(category, toml_val, &it.field_path));
        let collapsed = if !filter_tokens.is_empty() {
            false
        } else if options.collapsed_sections.contains(sec_id) {
            true
        } else {
            !options.show_empty_fields
                && filled_fields == 0
                && !options.expanded_empty_sections.contains(sec_id)
                && !has_contextual
        };

        table.add_row(vec![
            sec_title.to_string(),
            format!("{filled_fields}/{total_fields}"),
        ]);
        row_metas.push(RowMeta::SectionHeader {
            id: sec_id.to_string(),
            title: sec_title.to_string(),
            total_fields,
            filled_fields,
            collapsed,
        });

        if collapsed {
            continue;
        }

        for mut item in visible_items {
            let array_collapsed =
                filter_tokens.is_empty() && options.collapsed_arrays.contains(&item.field_path);

            if let Some(first) = item.rows.first_mut() {
                let label = humanize_field_label(&item.field_path, sec_id);
                if let RowMeta::ArrayHeader {
                    count, collapsed, ..
                } = &mut first.meta
                {
                    *collapsed = array_collapsed || *count == 0;
                    let count_str = if *count == 1 {
                        " (1 item)".to_string()
                    } else {
                        format!(" ({count} items)")
                    };
                    let header_text_len = 2 + 2 + label.chars().count() + count_str.chars().count();
                    first.custom_badge_x = Some(header_text_len as u16 + 2);
                }
                first.display_field = label;
            }

            for (pos_in_item, row) in item.rows.into_iter().enumerate() {
                if array_collapsed && pos_in_item > 0 {
                    continue;
                }
                let row_idx = table.rows.len();
                table.add_row(vec![row.display_field, row.display_value]);

                if !row.badges.is_empty() {
                    let row_badges = if let Some(cx) = row.custom_badge_x {
                        RowBadges::at_x(cx, 1, row.badges)
                    } else {
                        RowBadges::new(1, 2, row.badges)
                    };
                    table.set_row_badges(row_idx, row_badges);
                }

                row_metas.push(row.meta);
            }
        }
    }

    row_metas
}

#[derive(Debug, Clone)]
pub struct FlattenedRow {
    pub display_field: String,
    pub display_value: String,
    pub badges: Vec<Badge>,
    pub custom_badge_x: Option<u16>,
    pub meta: RowMeta,
    pub sort_key: (usize, String, usize),
}

pub fn is_script_field_name(field: &str) -> bool {
    let clean = field.trim();
    clean == "script"
        || clean.ends_with(".script")
        || clean.ends_with(".effect_script")
        || clean.ends_with("_script")
        || clean.ends_with(".on_accept")
        || clean.ends_with(".on_update")
        || clean.ends_with(".on_complete")
        || clean.ends_with(".script_predicate")
}

pub fn is_script_field(field: &str, value: &str) -> bool {
    is_script_field_name(field) || value.ends_with(".rhai")
}

pub fn format_val_compact(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => {
            if f.fract() == 0.0 {
                format!("{:.1}", f)
            } else {
                f.to_string()
            }
        }
        Value::Boolean(b) => b.to_string(),
        Value::Datetime(d) => d.to_string(),
        Value::Array(a) => {
            if a.is_empty() {
                String::new()
            } else if a.iter().all(|v| matches!(v, Value::String(_))) {
                let items: Vec<&str> = a.iter().filter_map(|v| v.as_str()).collect();
                items.join(", ")
            } else if a
                .iter()
                .all(|v| matches!(v, Value::Integer(_) | Value::Float(_) | Value::Boolean(_)))
            {
                let items: Vec<String> = a.iter().map(format_val_compact).collect();
                items.join(", ")
            } else {
                format!("[{} items]", a.len())
            }
        }
        Value::Table(t) => {
            if let (Some(min), Some(max)) = (t.get("min"), t.get("max")) {
                format!("{}-{}", format_val_compact(min), format_val_compact(max))
            } else {
                let parts: Vec<String> = t
                    .iter()
                    .map(|(k, v)| format!("{k}:{}", format_val_compact(v)))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
    }
}

pub fn is_known_object_array(field_path: &str) -> bool {
    matches!(
        field_path.trim(),
        "skills"
            | "scripts"
            | "triggers"
            | "spawns"
            | "materials"
            | "inventory"
            | "objectives"
            | "rewards.items"
            | "rewards.faction"
            | "ranks"
            | "bonuses"
            | "content.mobs"
            | "content.items"
            | "portals"
            | "equipment"
            | "loot.entries"
            | "factions"
            | "kill_faction_impacts"
    )
}

pub fn format_spawn_restrictions(sub: &toml::map::Map<String, Value>) -> String {
    let mut parts = Vec::new();
    if let Some(Value::Array(classes)) = sub.get("allowed_classes") {
        let class_names: Vec<&str> = classes
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        if !class_names.is_empty() {
            parts.push(format!("class: {}", class_names.join(", ")));
        }
    }
    if let Some(Value::Array(races)) = sub.get("allowed_races") {
        let race_names: Vec<&str> = races
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        if !race_names.is_empty() {
            parts.push(format!("race: {}", race_names.join(", ")));
        }
    }
    if let Some(Value::Array(aligns)) = sub.get("allowed_alignments") {
        let align_names: Vec<&str> = aligns
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        if !align_names.is_empty() {
            parts.push(format!("align: {}", align_names.join(", ")));
        }
    }
    if parts.is_empty() {
        "(all classes/races)".to_string()
    } else {
        parts.join(" | ")
    }
}

/// Formats an object-array element into a concise, scannable one-line summary.
pub fn format_object_array_summary(array_field: &str, elem: &Value) -> String {
    let Value::Table(sub) = elem else {
        let s = format_val_compact(elem);
        return if s.is_empty() {
            "(empty)".to_string()
        } else {
            s
        };
    };

    let get_str = |k: &str| {
        sub.get(k)
            .map(format_val_compact)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let non_empty = |s: String, fallback: &str| {
        if s.is_empty() {
            fallback.to_string()
        } else {
            s
        }
    };

    match array_field.trim() {
        "spawns" => {
            let label = non_empty(get_str("label"), "(unlabeled)");
            let room = non_empty(get_str("room"), "(no room)");
            let restr = format_spawn_restrictions(sub);
            format!("{label} · {room} · {restr}")
        }
        "triggers" => {
            let ev = non_empty(get_str("event"), "event?");
            let chance = get_str("chance");
            let script = get_str("script");
            let cast = get_str("cast");
            let action = if !script.is_empty() {
                script
            } else if !cast.is_empty() {
                format!("cast:{cast}")
            } else {
                "(no action)".to_string()
            };
            if chance.is_empty() {
                format!("{ev} · {action}")
            } else {
                format!("{ev} · {chance}% · {action}")
            }
        }
        "portals" => {
            let kw = non_empty(get_str("keyword"), "(keyword?)");
            let dest = non_empty(get_str("dest"), "(no dest)");
            format!("{kw} → {dest}")
        }
        "loot.entries" => {
            let item = non_empty(get_str("item"), "(item?)");
            let count = non_empty(get_str("count"), "1");
            let chance = non_empty(get_str("chance"), "100");
            format!("{item} × {count} · {chance}%")
        }
        "inventory" => {
            let item = non_empty(get_str("item"), "(item?)");
            let count = non_empty(get_str("count"), "1");
            let price = get_str("price");
            if price.is_empty() {
                format!("{item} × {count}")
            } else {
                format!("{item} × {count} · {price}g")
            }
        }
        "objectives" => {
            let kind = non_empty(get_str("type"), "Kill");
            let target = ["mob", "item", "npc", "room"]
                .iter()
                .map(|k| get_str(k))
                .find(|v| !v.is_empty())
                .unwrap_or_else(|| "(target?)".to_string());
            let count = get_str("count");
            if count.is_empty() {
                format!("{kind} · {target}")
            } else {
                format!("{kind} · {target} × {count}")
            }
        }
        "equipment" => {
            let slot = non_empty(get_str("slot"), "(slot?)");
            let tpl = non_empty(get_str("template_id"), "(item?)");
            format!("{slot} → {tpl}")
        }
        "skills" => {
            let id = non_empty(get_str("id"), "(skill?)");
            let lvl = non_empty(get_str("level"), "1");
            format!("{id} (Lv {lvl})")
        }
        "scripts" => {
            let ev = non_empty(get_str("event"), "(event?)");
            let scr = non_empty(get_str("script"), "(no script)");
            format!("{ev} → {scr}")
        }
        "materials" => {
            let tpl = non_empty(get_str("template_id"), "(item?)");
            let qty = non_empty(get_str("quantity"), "1");
            format!("{tpl} × {qty}")
        }
        "rewards.items" => {
            let tpl = non_empty(get_str("item_template_id"), "(item?)");
            let cnt = non_empty(get_str("count"), "1");
            format!("{tpl} × {cnt}")
        }
        "content.items" => {
            let tpl = non_empty(get_str("template_id"), "(item?)");
            let cnt = non_empty(get_str("count"), "1");
            format!("{tpl} × {cnt}")
        }
        "content.mobs" => {
            let tpl = non_empty(get_str("template_id"), "(mob?)");
            let cnt = non_empty(get_str("count"), "1");
            let resp = get_str("respawn_secs");
            if resp.is_empty() {
                format!("{tpl} × {cnt}")
            } else {
                format!("{tpl} × {cnt} ({resp}s)")
            }
        }
        "rewards.faction" => {
            let fac = non_empty(get_str("faction_id"), "(faction?)");
            let amt = non_empty(get_str("amount"), "0");
            format!("{fac} ({amt})")
        }
        "factions" => {
            let fac = non_empty(get_str("faction_id"), "(faction?)");
            let standing = get_str("standing").parse::<i32>().unwrap_or(0);
            format!("{fac} ({standing:+})")
        }
        "kill_faction_impacts" => {
            let fac = non_empty(get_str("faction_id"), "(faction?)");
            let amt = get_str("amount").parse::<i32>().unwrap_or(0);
            format!("{fac} ({amt:+})")
        }
        "ranks" => {
            let name = non_empty(get_str("name"), "(rank?)");
            let thr = non_empty(get_str("threshold"), "0");
            format!("{name} ({thr})")
        }
        _ => {
            let parts: Vec<String> = sub
                .iter()
                .take(3)
                .map(|(k, v)| format!("{k}: {}", format_val_compact(v)))
                .collect();
            if parts.is_empty() {
                "(empty entry)".to_string()
            } else {
                parts.join(" · ")
            }
        }
    }
}

pub fn build_array_header_line(
    field: &str,
    count: usize,
    collapsed: bool,
    is_selected: bool,
) -> Line<'static> {
    let arrow = if collapsed || count == 0 {
        "▶ "
    } else {
        "▼ "
    };
    let indicator = if is_selected { "▸ " } else { "  " };
    let ind_style = if is_selected {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let field_style = if is_selected {
        theme::selected_row()
    } else {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    };
    let count_style = if is_selected {
        theme::selected_row()
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    let count_str = if count == 1 {
        " (1 item)".to_string()
    } else {
        format!(" ({count} items)")
    };

    Line::from(vec![
        Span::styled(indicator, ind_style),
        Span::styled(format!("{arrow}{field}"), field_style),
        Span::styled(count_str, count_style),
    ])
}

pub fn build_object_array_item_line(
    index: usize,
    summary: &str,
    total_width: usize,
    actions_reserved_w: usize,
    is_selected: bool,
    is_hovered: bool,
) -> Line<'static> {
    let prefix = format!("  #{:<2} ", index + 1);
    let prefix_w = UnicodeWidthStr::width(prefix.as_str());
    let avail_summary = total_width
        .saturating_sub(prefix_w)
        .saturating_sub(actions_reserved_w + 2);
    let truncated: String = if UnicodeWidthStr::width(summary) > avail_summary {
        let take_n = avail_summary.saturating_sub(1);
        let head: String = summary.chars().take(take_n).collect();
        format!("{head}…")
    } else {
        summary.to_string()
    };

    let pad_w = total_width
        .saturating_sub(prefix_w + UnicodeWidthStr::width(truncated.as_str()))
        .saturating_sub(actions_reserved_w + 1);

    let (idx_style, text_style) = if is_selected {
        (theme::selected_row(), theme::selected_row())
    } else if is_hovered {
        (
            Style::default().fg(theme::PRIMARY).bg(theme::HOVER),
            Style::default().fg(theme::FG).bg(theme::HOVER),
        )
    } else {
        (
            Style::default().fg(theme::FG_MUTED),
            Style::default().fg(theme::FG),
        )
    };

    let pad = " ".repeat(pad_w + actions_reserved_w + 1);
    Line::from(vec![
        Span::styled(prefix, idx_style),
        Span::styled(truncated, text_style),
        Span::styled(pad, text_style),
    ])
}

fn flatten_table_recursive(rows: &mut Vec<FlattenedRow>, prefix: &str, map: &TomlTable) {
    for (key, val) in map {
        let field_path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };

        match val {
            Value::String(s) => {
                let mut badges = Vec::new();
                if is_script_field(&field_path, s) {
                    badges.push(Badge {
                        text: "Open Script",
                        kind: BadgeKind::OpenScript,
                    });
                }
                let prio = sort_priority(&field_path);
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: s.clone(),
                    badges,
                    custom_badge_x: None,
                    meta: RowMeta::Scalar {
                        field: field_path.clone(),
                        value: s.clone(),
                    },
                    sort_key: (prio, field_path, 0),
                });
            }
            Value::Integer(i) => {
                let prio = sort_priority(&field_path);
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: i.to_string(),
                    badges: Vec::new(),
                    custom_badge_x: None,
                    meta: RowMeta::Scalar {
                        field: field_path.clone(),
                        value: i.to_string(),
                    },
                    sort_key: (prio, field_path, 0),
                });
            }
            Value::Float(f) => {
                let prio = sort_priority(&field_path);
                let val_str = if f.fract() == 0.0 {
                    format!("{:.1}", f)
                } else {
                    f.to_string()
                };
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: val_str.clone(),
                    badges: Vec::new(),
                    custom_badge_x: None,
                    meta: RowMeta::Scalar {
                        field: field_path.clone(),
                        value: val_str,
                    },
                    sort_key: (prio, field_path, 0),
                });
            }
            Value::Boolean(b) => {
                let prio = sort_priority(&field_path);
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: b.to_string(),
                    badges: Vec::new(),
                    custom_badge_x: None,
                    meta: RowMeta::Scalar {
                        field: field_path.clone(),
                        value: b.to_string(),
                    },
                    sort_key: (prio, field_path, 0),
                });
            }
            Value::Datetime(d) => {
                let prio = sort_priority(&field_path);
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: d.to_string(),
                    badges: Vec::new(),
                    custom_badge_x: None,
                    meta: RowMeta::Scalar {
                        field: field_path.clone(),
                        value: d.to_string(),
                    },
                    sort_key: (prio, field_path, 0),
                });
            }
            Value::Array(arr) => {
                let total = arr.len();
                let prio = sort_priority(&field_path);
                let is_object_array =
                    arr.iter().any(|elem| elem.is_table()) || is_known_object_array(&field_path);

                if !is_object_array {
                    let values: Vec<String> = arr.iter().map(format_val_compact).collect();
                    let display_val = values.join(", ");
                    rows.push(FlattenedRow {
                        display_field: field_path.clone(),
                        display_value: display_val,
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::PrimitiveArray {
                            field: field_path.clone(),
                            values,
                        },
                        sort_key: (prio, field_path, 0),
                    });
                    continue;
                }

                let mut header_badges = vec![Badge {
                    text: "+",
                    kind: BadgeKind::AddEntry,
                }];
                if total > 0 {
                    header_badges.push(Badge {
                        text: "Clear",
                        kind: BadgeKind::Clear,
                    });
                }
                let count_str = if total == 1 {
                    " (1 item)".to_string()
                } else {
                    format!(" ({total} items)")
                };
                let header_text_len =
                    2 + 2 + field_path.chars().count() + count_str.chars().count();
                rows.push(FlattenedRow {
                    display_field: field_path.clone(),
                    display_value: if total == 0 {
                        "(array, 0 items)".to_string()
                    } else {
                        format!("(array, {total} items)")
                    },
                    badges: header_badges,
                    custom_badge_x: Some(header_text_len as u16 + 2),
                    meta: RowMeta::ArrayHeader {
                        field: field_path.clone(),
                        count: total,
                        collapsed: total == 0,
                    },
                    sort_key: (prio, field_path.clone(), 0),
                });

                for (i, elem) in arr.iter().enumerate() {
                    let summary = format_object_array_summary(&field_path, elem);
                    let mut script_val: Option<String> = None;
                    let has_script = if let Value::Table(sub) = elem {
                        sub.iter().any(|(k, v)| {
                            let fp = format!("{field_path}[{i}].{k}");
                            let val_s = format_val_compact(v);
                            if is_script_field(&fp, &val_s) {
                                script_val = Some(val_s);
                                true
                            } else {
                                false
                            }
                        })
                    } else {
                        false
                    };

                    let mut item_badges = Vec::new();
                    if has_script {
                        item_badges.push(Badge {
                            text: "Script",
                            kind: BadgeKind::OpenScript,
                        });
                    }
                    if i > 0 {
                        item_badges.push(Badge {
                            text: "▲",
                            kind: BadgeKind::MoveUp,
                        });
                    }
                    if i + 1 < total {
                        item_badges.push(Badge {
                            text: "▼",
                            kind: BadgeKind::MoveDown,
                        });
                    }
                    item_badges.push(Badge {
                        text: "✎",
                        kind: BadgeKind::Edit,
                    });
                    item_badges.push(Badge {
                        text: "✕",
                        kind: BadgeKind::Remove,
                    });

                    rows.push(FlattenedRow {
                        display_field: format!("  #{i}"),
                        display_value: summary.clone(),
                        badges: item_badges.clone(),
                        custom_badge_x: None,
                        meta: RowMeta::ObjectArrayItem {
                            array_field: field_path.clone(),
                            index: i,
                            summary,
                            has_script,
                            script_val,
                            badges: item_badges,
                        },
                        sort_key: (prio, field_path.clone(), 1 + i),
                    });
                }
            }
            Value::Table(sub_table) => {
                if sub_table.is_empty() {
                    let prio = sort_priority(&field_path);
                    rows.push(FlattenedRow {
                        display_field: field_path.clone(),
                        display_value: String::new(),
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::Scalar {
                            field: field_path.clone(),
                            value: String::new(),
                        },
                        sort_key: (prio, field_path, 0),
                    });
                } else {
                    flatten_table_recursive(rows, &field_path, sub_table);
                }
            }
        }
    }
}

/// Known standard optional fields for each entity category.
/// Injects any field that is missing from the serialized TOML with an empty value.
fn inject_missing_fields(rows: &mut Vec<FlattenedRow>, category: &str) {
    let known: &[&str] = match category {
        "skills" => &[
            "level_requirement",
            "cooldown_secs",
            "cast_time_ms",
            "targeting.type",
            "cost.type",
            "cost.value",
            "script",
            "requires_skill",
            "must_train",
            "use_while_fighting",
            "use_while_sitting",
            "allowed_classes",
            "allowed_races",
            "trainer_types",
        ],
        "mobs" => &[
            "short_desc",
            "damage",
            "damage_type",
            "unarmed_attack.damage",
            "unarmed_attack.damage_type",
            "race",
            "factions",
            "aggro_factions",
            "faction_aggro_threshold",
            "kill_impacts_faction",
            "kill_faction_propagate",
            "kill_faction_impacts",
            "shop",
            "ai_mode",
            "aggro_range",
            "wander_area",
            "aggro_players",
            "aggro_mobs",
            "friendly",
            "banker",
            "patrol_route",
            "wander_rooms",
            "aggro_race",
            "languages",
            "skills",
            "trainer_types",
            "scripts",
        ],
        "rooms" => &[
            "z",
            "sector",
            "no_weather",
            "exclude_weather",
            "script",
            "flags",
            "allow_revive",
            "portals",
            "content.items",
            "content.mobs",
        ],
        "items" => &[
            "subtype",
            "level_requirement",
            "weight",
            "value",
            "flags",
            "allowed_classes",
            "allowed_races",
            "allowed_alignments",
            "requires_skill.id",
            "equipment.slot",
            "weapon.damage",
            "weapon.damage_type",
            "weapon.speed",
            "weapon.range",
            "weapon.hands",
            "armor.base",
            "armor.bonus",
            "consumable.effect_script",
            "consumable.charges",
            "consumable.restore_health",
            "consumable.restore_mana",
            "consumable.restore_stamina",
            "container.capacity_weight",
            "container.max_items",
            "container.is_closed",
            "container.is_locked",
            "container.key_template_id",
            "durability.max",
            "triggers",
        ],
        "quests" => &[
            "level_requirement",
            "repeatable",
            "auto_complete",
            "giver_npc",
            "turn_in_npc",
            "prerequisites",
            "scripts.on_accept",
            "scripts.on_update",
            "scripts.on_complete",
        ],
        "classes" => &[
            "prestige",
            "bab",
            "fort_save",
            "ref_save",
            "will_save",
            "allowed_races",
            "allowed_alignments",
            "auto_skills",
            "skill_pool",
            "starting_items",
        ],
        "races" => &[
            "allowed_classes",
            "allowed_alignments",
            "racial_abilities",
            "age_min",
            "age_default",
            "age_max",
            "appearance_bounds.height_min",
            "appearance_bounds.height_max",
            "appearance_bounds.height_default",
            "appearance_bounds.weight_min",
            "appearance_bounds.weight_max",
            "appearance_bounds.weight_default",
            "appearance_bounds.allowed_builds",
            "appearance_bounds.build_default",
            "appearance_bounds.allowed_hair_styles",
            "appearance_bounds.hair_style_default",
            "appearance_bounds.allowed_hair_colors",
            "appearance_bounds.hair_color_default",
            "appearance_bounds.allowed_eye_colors",
            "appearance_bounds.eye_color_default",
            "appearance_bounds.allowed_skin_tones",
            "appearance_bounds.skin_tone_default",
            "unarmed_attack.damage",
            "unarmed_attack.damage_type",
        ],
        "areas" => &[
            "level_range",
            "flags",
            "weather_zone",
            "no_weather",
            "reset_interval.secs",
            "credits",
            "spawns",
        ],
        "recipes" => &[
            "station",
            "difficulty",
            "success_chance",
            "quality_scaling",
            "script",
            "skill_requirement.id",
            "skill_requirement.rank",
        ],
        "stances" => &[
            "ac_bonus",
            "attack_penalty",
            "damage_bonus",
            "ac_penalty",
            "min_level",
        ],
        "affixes" => &["element", "amount", "stat"],
        "deities" => &["favored_weapon"],
        "shops" => &["buy_rate", "sell_rate", "restock_secs", "buy_types"],
        _ => &[],
    };

    for &field in known {
        let exists = rows.iter().any(|r| {
            let f = r.meta.field_name();
            f == field || f.starts_with(&format!("{field}.")) || f.starts_with(&format!("{field}["))
        });
        if !exists {
            let mut badges = Vec::new();
            if is_script_field(field, "") {
                badges.push(Badge {
                    text: "Open Script",
                    kind: BadgeKind::OpenScript,
                });
            }
            let is_obj_arr = is_known_object_array(field);
            let is_prim_arr = !is_obj_arr && is_array_field_name(field);

            if is_obj_arr {
                badges.push(Badge {
                    text: "+",
                    kind: BadgeKind::AddEntry,
                });
            }

            let prio = sort_priority(field);
            let display_val = if is_obj_arr {
                "(array, 0 items)".to_string()
            } else {
                String::new()
            };
            let meta = if is_obj_arr {
                RowMeta::ArrayHeader {
                    field: field.to_string(),
                    count: 0,
                    collapsed: true,
                }
            } else if is_prim_arr {
                RowMeta::PrimitiveArray {
                    field: field.to_string(),
                    values: Vec::new(),
                }
            } else {
                RowMeta::Scalar {
                    field: field.to_string(),
                    value: String::new(),
                }
            };
            let custom_badge_x = if is_obj_arr {
                let count_str = " (0 items)";
                let header_text_len = 2 + 2 + field.chars().count() + count_str.chars().count();
                Some(header_text_len as u16 + 2)
            } else {
                None
            };
            rows.push(FlattenedRow {
                display_field: field.to_string(),
                display_value: display_val,
                badges,
                custom_badge_x,
                meta,
                sort_key: (prio, field.to_string(), 0),
            });
        }
    }
}

fn sort_priority(field: &str) -> usize {
    let clean = field.trim();
    if clean == "id" {
        0
    } else if clean == "name" {
        1
    } else if clean == "description" {
        2
    } else if clean == "short_desc" {
        3
    } else if clean == "skill_type"
        || clean == "item_type"
        || clean == "hit_die"
        || clean == "level"
    {
        4
    } else if clean == "ai_mode" {
        5
    } else if matches!(
        clean,
        "patrol_route"
            | "wander_area"
            | "wander_rooms"
            | "aggro_range"
            | "aggro_players"
            | "aggro_mobs"
            | "aggro_race"
            | "aggro_factions"
            | "faction_aggro_threshold"
    ) {
        6
    } else if clean == "factions" {
        7
    } else if matches!(
        clean,
        "kill_impacts_faction" | "kill_faction_propagate" | "kill_faction_impacts"
    ) {
        8
    } else if !clean.contains('.') && !clean.contains('[') {
        10
    } else if clean.starts_with("exits.") {
        20
    } else if clean == "health.current" {
        21
    } else if clean == "health.max" {
        22
    } else if clean == "attributes.strength" {
        23
    } else if clean == "attributes.dexterity" {
        24
    } else if clean == "attributes.constitution" {
        25
    } else if clean == "attributes.intelligence" {
        26
    } else if clean == "attributes.wisdom" {
        27
    } else if clean == "attributes.charisma" {
        28
    } else if clean == "unarmed_attack.damage" {
        31
    } else if clean == "unarmed_attack.damage_type" {
        32
    } else if clean == "unarmed_attack.speed" {
        33
    } else if clean == "unarmed_attack.instrument" {
        34
    } else if clean == "unarmed_attack.verb_first" {
        35
    } else if clean == "unarmed_attack.verb_third" {
        36
    } else if clean.contains('.') {
        40
    } else if clean.starts_with("params") {
        90
    } else {
        45
    }
}

/// Replaces a primitive array at `field_path` with explicit string values.
pub fn apply_primitive_array_update(
    toml_str: &str,
    field_path: &str,
    values: &[String],
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(field_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;
    *arr = values.iter().map(|s| Value::String(s.clone())).collect();
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Sets a string value at a dotted/indexed path in a `toml::Value`.
pub fn apply_field_update(
    toml_str: &str,
    field_path: &str,
    new_val: &str,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;

    let parts = parse_path_segments(field_path);
    if parts.is_empty() {
        return Err("Empty field path".to_string());
    }

    set_value_at_path(&mut root, &parts, new_val)?;
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Appends a new default entry to an array at `array_path`.
pub fn apply_array_add(toml_str: &str, array_path: &str) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;

    let clean = array_path.trim();
    let default_val = match clean {
        "scripts" => {
            let mut m = TomlTable::new();
            m.insert("event".to_string(), Value::String("on_spawn".to_string()));
            m.insert("script".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "triggers" => {
            let mut m = TomlTable::new();
            m.insert("event".to_string(), Value::String("on_hit".to_string()));
            m.insert("chance".to_string(), Value::Integer(100));
            m.insert("script".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "skills" => {
            let mut m = TomlTable::new();
            m.insert("id".to_string(), Value::String(String::new()));
            m.insert("level".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "materials" => {
            let mut m = TomlTable::new();
            m.insert("template_id".to_string(), Value::String(String::new()));
            m.insert("quantity".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "spawns" => {
            let mut m = TomlTable::new();
            m.insert("room".to_string(), Value::String(String::new()));
            m.insert("label".to_string(), Value::String(String::new()));
            m.insert("description".to_string(), Value::String(String::new()));
            m.insert("allowed_classes".to_string(), Value::Array(Vec::new()));
            m.insert("allowed_races".to_string(), Value::Array(Vec::new()));
            m.insert("allowed_alignments".to_string(), Value::Array(Vec::new()));
            Value::Table(m)
        }
        "loot.entries" => {
            let mut m = TomlTable::new();
            m.insert("item".to_string(), Value::String(String::new()));
            m.insert("chance".to_string(), Value::Integer(100));
            let mut c = TomlTable::new();
            c.insert("min".to_string(), Value::Integer(1));
            c.insert("max".to_string(), Value::Integer(1));
            m.insert("count".to_string(), Value::Table(c));
            Value::Table(m)
        }
        "inventory" => {
            let mut m = TomlTable::new();
            m.insert("item".to_string(), Value::String(String::new()));
            let mut c = TomlTable::new();
            c.insert("min".to_string(), Value::Integer(1));
            c.insert("max".to_string(), Value::Integer(1));
            m.insert("count".to_string(), Value::Table(c));
            m.insert("price".to_string(), Value::Integer(0));
            Value::Table(m)
        }
        "objectives" => {
            let mut m = TomlTable::new();
            m.insert("type".to_string(), Value::String("Kill".to_string()));
            m.insert("mob".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "rewards.items" => {
            let mut m = TomlTable::new();
            m.insert("item_template_id".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "rewards.faction" => {
            let mut m = TomlTable::new();
            m.insert("faction_id".to_string(), Value::String(String::new()));
            m.insert("amount".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "factions" => {
            let mut m = TomlTable::new();
            m.insert("faction_id".to_string(), Value::String(String::new()));
            m.insert("standing".to_string(), Value::Integer(0));
            Value::Table(m)
        }
        "kill_faction_impacts" => {
            let mut m = TomlTable::new();
            m.insert("faction_id".to_string(), Value::String(String::new()));
            m.insert("amount".to_string(), Value::Integer(-10));
            Value::Table(m)
        }
        "ranks" => {
            let mut m = TomlTable::new();
            m.insert("name".to_string(), Value::String(String::new()));
            m.insert("threshold".to_string(), Value::Integer(0));
            Value::Table(m)
        }
        "portals" => {
            let mut m = TomlTable::new();
            m.insert("keyword".to_string(), Value::String("enter".to_string()));
            m.insert("dest".to_string(), Value::String(String::new()));
            m.insert("description".to_string(), Value::String(String::new()));
            m.insert("room_desc".to_string(), Value::String(String::new()));
            m.insert("flags".to_string(), Value::Array(Vec::new()));
            Value::Table(m)
        }
        "content.mobs" => {
            let mut m = TomlTable::new();
            m.insert("template_id".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            m.insert("respawn_secs".to_string(), Value::Integer(300));
            Value::Table(m)
        }
        "content.items" => {
            let mut m = TomlTable::new();
            m.insert("template_id".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "equipment" => {
            let mut m = TomlTable::new();
            m.insert("template_id".to_string(), Value::String(String::new()));
            m.insert("slot".to_string(), Value::String("weapon".to_string()));
            Value::Table(m)
        }
        "bonuses" => {
            let mut m = TomlTable::new();
            m.insert("min_pieces".to_string(), Value::Integer(2));
            m.insert("conditions".to_string(), Value::Array(Vec::new()));
            m.insert("effects".to_string(), Value::Array(Vec::new()));
            Value::Table(m)
        }
        _ => {
            if let Some(Value::Table(existing)) = arr.first() {
                let mut m = TomlTable::new();
                for (k, v) in existing {
                    let blank_v = match v {
                        Value::Integer(_) => Value::Integer(0),
                        Value::Float(_) => Value::Float(0.0),
                        Value::Boolean(_) => Value::Boolean(false),
                        Value::Table(sub) => {
                            let mut sub_m = TomlTable::new();
                            for (sk, sv) in sub {
                                sub_m.insert(
                                    sk.clone(),
                                    match sv {
                                        Value::Integer(_) => Value::Integer(0),
                                        Value::Float(_) => Value::Float(0.0),
                                        Value::Boolean(_) => Value::Boolean(false),
                                        _ => Value::String(String::new()),
                                    },
                                );
                            }
                            Value::Table(sub_m)
                        }
                        _ => Value::String(String::new()),
                    };
                    m.insert(k.clone(), blank_v);
                }
                Value::Table(m)
            } else {
                Value::String(String::new())
            }
        }
    };

    arr.push(default_val);
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Removes an entry at `index` from an array at `array_path`.
pub fn apply_array_remove(
    toml_str: &str,
    array_path: &str,
    index: usize,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;
    if index < arr.len() {
        arr.remove(index);
    }
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Moves an entry in an array by swapping i1 and i2.
pub fn apply_array_move(
    toml_str: &str,
    array_path: &str,
    i1: usize,
    i2: usize,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;
    if i1 < arr.len() && i2 < arr.len() {
        arr.swap(i1, i2);
    }
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Canonical ordering of compass directions for Room Exits.
pub const COMPASS_DIRECTIONS: &[&str] = &[
    "north",
    "south",
    "east",
    "west",
    "northeast",
    "northwest",
    "southeast",
    "southwest",
    "up",
    "down",
];

/// Structured room exit parsed from a room template's `[exits]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomExitItem {
    pub direction: String,
    pub exit: oxide_core::templates::ExitTemplate,
}

/// Extracts all exits from a room TOML value sorted in canonical compass order.
pub fn extract_room_exits(toml_val: &Value) -> Vec<RoomExitItem> {
    use oxide_core::templates::ExitTemplate;

    let Some(exits_tbl) = toml_val.get("exits").and_then(|v| v.as_table()) else {
        return Vec::new();
    };
    let mut items: Vec<RoomExitItem> = exits_tbl
        .iter()
        .map(|(dir, val)| {
            let exit = val
                .clone()
                .try_into::<ExitTemplate>()
                .unwrap_or_else(|_| ExitTemplate::Simple(format_val_compact(val)));
            RoomExitItem {
                direction: dir.clone(),
                exit,
            }
        })
        .collect();
    items.sort_by(|a, b| {
        let rank = |d: &str| {
            COMPASS_DIRECTIONS
                .iter()
                .position(|&c| c == d)
                .unwrap_or(COMPASS_DIRECTIONS.len())
        };
        rank(&a.direction)
            .cmp(&rank(&b.direction))
            .then_with(|| a.direction.cmp(&b.direction))
    });
    items
}

/// Returns compact pill chips describing an exit's properties.
pub fn exit_status_chips(
    exit: &oxide_core::templates::ExitTemplate,
) -> Vec<(String, crate::theme::ButtonVariant)> {
    use crate::theme::ButtonVariant;
    use oxide_core::templates::ExitTemplate;

    let mut chips = Vec::new();
    if let ExitTemplate::Detailed {
        door,
        closed,
        locked,
        key_id,
        distance,
        hidden,
        ..
    } = exit
    {
        if *door {
            chips.push(("door".to_string(), ButtonVariant::Neutral));
        }
        if *closed {
            chips.push(("closed".to_string(), ButtonVariant::Warning));
        }
        if *locked {
            chips.push(("locked".to_string(), ButtonVariant::Destructive));
        }
        if let Some(key) = key_id.as_deref().filter(|k| !k.is_empty()) {
            chips.push((format!("key:{key}"), ButtonVariant::Default));
        }
        if let Some(d) = distance
            && *d > 1
        {
            chips.push((format!("dist:{d}"), ButtonVariant::Neutral));
        }
        if *hidden {
            chips.push(("hidden".to_string(), ButtonVariant::Warning));
        }
    }
    chips
}

/// Inserts or updates a room exit inside `toml_str`, handling direction renames cleanly.
pub fn apply_exit_upsert(
    toml_str: &str,
    old_dir: Option<&str>,
    new_dir: &str,
    exit: &oxide_core::templates::ExitTemplate,
) -> Result<String, String> {
    use oxide_core::templates::ExitTemplate;

    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let root_tbl = root
        .as_table_mut()
        .ok_or_else(|| "Root TOML value is not a table".to_string())?;
    let exits_val = root_tbl
        .entry("exits".to_string())
        .or_insert_with(|| Value::Table(TomlTable::new()));
    if !exits_val.is_table() {
        *exits_val = Value::Table(TomlTable::new());
    }
    let exits_tbl = exits_val
        .as_table_mut()
        .ok_or_else(|| "Exits is not a table".to_string())?;

    if let Some(old) = old_dir
        && old != new_dir
    {
        exits_tbl.remove(old);
    }

    let encoded = match exit {
        ExitTemplate::Simple(dest) => Value::String(dest.clone()),
        ExitTemplate::Detailed {
            dest,
            door,
            closed,
            locked,
            key_id,
            distance,
            hidden,
        } => {
            let mut m = TomlTable::new();
            m.insert("dest".to_string(), Value::String(dest.clone()));
            if *door {
                m.insert("door".to_string(), Value::Boolean(true));
            }
            if *closed {
                m.insert("closed".to_string(), Value::Boolean(true));
            }
            if *locked {
                m.insert("locked".to_string(), Value::Boolean(true));
            }
            if let Some(key) = key_id.as_deref().filter(|k| !k.is_empty()) {
                m.insert("key_id".to_string(), Value::String(key.to_string()));
            }
            if let Some(d) = distance
                && *d > 1
            {
                m.insert("distance".to_string(), Value::Integer(*d as i64));
            }
            if *hidden {
                m.insert("hidden".to_string(), Value::Boolean(true));
            }
            Value::Table(m)
        }
    };

    exits_tbl.insert(new_dir.to_string(), encoded);
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Removes a room exit by direction from `toml_str`.
pub fn apply_exit_remove(toml_str: &str, dir: &str) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    if let Some(exits_tbl) = root.get_mut("exits").and_then(|v| v.as_table_mut()) {
        exits_tbl.remove(dir);
    }
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

pub fn humanize_key(key: &str) -> String {
    crate::components::humanize_key(key)
}

pub fn apply_record_update(
    toml_str: &str,
    array_path: &str,
    record_index: usize,
    updated_fields: &toml::map::Map<String, Value>,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Failed to parse TOML: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;

    if record_index >= arr.len() {
        return Err(format!(
            "Record index {record_index} out of bounds (len: {})",
            arr.len()
        ));
    }

    let record_table = arr[record_index]
        .as_table_mut()
        .ok_or_else(|| format!("Entry at index {record_index} is not a table"))?;

    for (k, v) in updated_fields {
        record_table.insert(k.clone(), v.clone());
    }

    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Key(String),
    Index(usize),
}

pub fn parse_path_segments(path: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let parts = path.split('.');
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if let Some(open) = p.find('[') {
            let key = &p[..open];
            if !key.is_empty() {
                segments.push(Segment::Key(key.to_string()));
            }
            let mut rest = &p[open..];
            while let Some(start) = rest.find('[') {
                if let Some(end) = rest.find(']') {
                    let idx_str = &rest[start + 1..end];
                    if let Ok(idx) = idx_str.parse::<usize>() {
                        segments.push(Segment::Index(idx));
                    }
                    rest = &rest[end + 1..];
                } else {
                    break;
                }
            }
        } else {
            segments.push(Segment::Key(p.to_string()));
        }
    }
    segments
}

fn set_value_at_path(root: &mut Value, segments: &[Segment], new_val: &str) -> Result<(), String> {
    if segments.is_empty() {
        return Ok(());
    }

    let mut current = root;
    for seg in &segments[..segments.len() - 1] {
        match seg {
            Segment::Key(k) => {
                if !current.is_table() {
                    *current = Value::Table(TomlTable::new());
                }
                let table = current.as_table_mut().unwrap();
                current = table
                    .entry(k.clone())
                    .or_insert_with(|| Value::Table(TomlTable::new()));
            }
            Segment::Index(idx) => {
                let arr = current
                    .as_array_mut()
                    .ok_or_else(|| format!("Expected array at segment index {idx}"))?;
                if *idx >= arr.len() {
                    return Err(format!("Array index out of bounds: {idx}"));
                }
                current = &mut arr[*idx];
            }
        }
    }

    let last = segments.last().unwrap();
    match last {
        Segment::Key(k) => {
            if !current.is_table() {
                *current = Value::Table(TomlTable::new());
            }
            let table = current.as_table_mut().unwrap();

            if new_val.trim().is_empty() {
                // Remove optional key if cleared, except for id/name
                if k != "id" && k != "name" {
                    table.remove(k);
                    return Ok(());
                }
            }

            let coerced = coerce_value_by_existing_or_name(table.get(k), k, new_val);
            table.insert(k.clone(), coerced);
        }
        Segment::Index(idx) => {
            let arr = current
                .as_array_mut()
                .ok_or_else(|| format!("Expected array at final segment {idx}"))?;
            if *idx >= arr.len() {
                return Err(format!("Array index out of bounds: {idx}"));
            }
            let existing = &arr[*idx];
            let coerced = coerce_value_by_existing_or_name(Some(existing), "", new_val);
            arr[*idx] = coerced;
        }
    }

    Ok(())
}

fn get_or_create_array_mut<'a>(
    root: &'a mut Value,
    segments: &[Segment],
) -> Result<&'a mut Vec<Value>, String> {
    let mut current = root;
    for seg in segments {
        match seg {
            Segment::Key(k) => {
                if !current.is_table() {
                    *current = Value::Table(TomlTable::new());
                }
                let table = current.as_table_mut().unwrap();
                current = table
                    .entry(k.clone())
                    .or_insert_with(|| Value::Array(Vec::new()));
            }
            Segment::Index(idx) => {
                let arr = current
                    .as_array_mut()
                    .ok_or_else(|| format!("Expected array at segment {idx}"))?;
                if *idx >= arr.len() {
                    return Err(format!("Array index {idx} out of bounds"));
                }
                current = &mut arr[*idx];
            }
        }
    }
    current
        .as_array_mut()
        .ok_or_else(|| "Target is not an array".to_string())
}

pub fn is_bool_field_name(field_name: &str) -> bool {
    let leaf = field_name.rsplit('.').next().unwrap_or(field_name);
    let base = leaf.split('[').next().unwrap_or(leaf);
    matches!(
        base,
        "must_train"
            | "use_while_fighting"
            | "use_while_sitting"
            | "wander_area"
            | "aggro_players"
            | "aggro_mobs"
            | "kill_impacts_faction"
            | "kill_faction_propagate"
            | "friendly"
            | "banker"
            | "allow_revive"
            | "no_weather"
            | "repeatable"
            | "auto_complete"
            | "prestige"
            | "quality_scaling"
            | "unlimited"
            | "replenishable"
            | "is_drink_container"
            | "is_closed"
            | "is_locked"
            | "door"
            | "closed"
            | "locked"
            | "hidden"
    )
}

pub fn is_array_field_name(field_name: &str) -> bool {
    if field_name.trim() == "slot" {
        return true;
    }
    let leaf = field_name.rsplit('.').next().unwrap_or(field_name);
    let base = leaf.split('[').next().unwrap_or(leaf);
    matches!(
        base,
        "allowed_classes"
            | "allowed_races"
            | "allowed_alignments"
            | "flags"
            | "tags"
            | "auto_skills"
            | "skill_pool"
            | "starting_items"
            | "racial_abilities"
            | "allowed_builds"
            | "allowed_hair_styles"
            | "allowed_hair_colors"
            | "allowed_eye_colors"
            | "allowed_skin_tones"
            | "exclude_weather"
            | "patrol_route"
            | "wander_rooms"
            | "aggro_race"
            | "aggro_factions"
            | "languages"
            | "trainer_types"
            | "tenets"
            | "domains"
            | "prerequisites"
            | "buy_types"
            | "spawns"
            | "level_range"
    )
}

pub fn parse_string_to_array(val_str: &str) -> Value {
    let trimmed = val_str.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        return Value::Array(Vec::new());
    }

    if trimmed.starts_with('[')
        && trimmed.ends_with(']')
        && let Ok(parsed) = toml::from_str::<TomlTable>(&format!("val = {trimmed}"))
        && let Some(Value::Array(arr)) = parsed.get("val")
    {
        return Value::Array(arr.clone());
    }

    let items: Vec<Value> = trimmed
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect();

    Value::Array(items)
}

fn parse_string_to_int_array(val_str: &str) -> Value {
    let trimmed = val_str.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.is_empty() {
        return Value::Array(Vec::new());
    }
    let items: Vec<Value> = trimmed
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<i64>()
                .map(Value::Integer)
                .unwrap_or_else(|_| Value::String(s.to_string()))
        })
        .collect();
    Value::Array(items)
}

fn coerce_value_by_existing_or_name(
    existing: Option<&Value>,
    field_name: &str,
    val_str: &str,
) -> Value {
    let leaf = field_name.rsplit('.').next().unwrap_or(field_name);
    if let Some(ex) = existing {
        match ex {
            Value::Integer(_) => {
                if let Ok(n) = val_str.parse::<i64>() {
                    return Value::Integer(n);
                }
            }
            Value::Float(_) => {
                if let Ok(f) = val_str.parse::<f64>() {
                    return Value::Float(f);
                }
            }
            Value::Boolean(_) => {
                if let Ok(b) = val_str.parse::<bool>() {
                    return Value::Boolean(b);
                }
            }
            Value::Array(arr) => {
                if leaf == "level_range" || (!arr.is_empty() && arr.iter().all(|v| v.is_integer()))
                {
                    return parse_string_to_int_array(val_str);
                }
                return parse_string_to_array(val_str);
            }
            _ => {}
        }
    }

    if leaf == "level_range" {
        return parse_string_to_int_array(val_str);
    }

    if is_array_field_name(field_name) {
        return parse_string_to_array(val_str);
    }

    // Name-based heuristic if existing value is absent
    if (leaf == "level"
        || leaf == "base"
        || leaf == "bonus"
        || leaf == "z"
        || leaf == "secs"
        || leaf == "restock_secs"
        || leaf == "age_min"
        || leaf == "age_default"
        || leaf == "age_max"
        || leaf == "ac_bonus"
        || leaf == "attack_penalty"
        || leaf == "damage_bonus"
        || leaf == "ac_penalty"
        || leaf == "min_level"
        || leaf == "starting_skill_slots"
        || leaf == "copper"
        || leaf == "silver"
        || leaf == "gold"
        || leaf == "platinum"
        || leaf == "xp"
        || leaf == "count"
        || leaf == "starting_standing"
        || leaf == "min_standing"
        || leaf == "max_standing"
        || leaf == "aggro_below"
        || leaf == "duration_secs"
        || leaf == "height_min"
        || leaf == "height_max"
        || leaf == "height_default"
        || leaf == "weight_min"
        || leaf == "weight_max"
        || leaf == "weight_default"
        || leaf == "weight_reduction_pct"
        || leaf == "max_items"
        || leaf == "liquid_charges"
        || leaf == "max_liquid_charges"
        || leaf == "requires_level"
        || leaf == "distance"
        || leaf == "range"
        || leaf == "radius"
        || leaf == "amount"
        || leaf == "duration"
        || leaf == "level_requirement"
        || leaf == "max_rank"
        || leaf == "cooldown_secs"
        || leaf == "cast_time_ms"
        || leaf == "hit_die"
        || leaf == "armor"
        || leaf == "xp_value"
        || leaf == "aggro_range"
        || leaf == "faction_standing"
        || leaf == "difficulty"
        || leaf == "success_chance"
        || leaf == "charges"
        || leaf == "max_charges"
        || leaf == "restore_health"
        || leaf == "restore_mana"
        || leaf == "restore_stamina"
        || leaf == "value"
        || leaf == "chance"
        || leaf == "quantity"
        || leaf == "rank"
        || leaf == "min"
        || leaf == "max"
        || leaf == "current"
        || leaf == "strength"
        || leaf == "dexterity"
        || leaf == "constitution"
        || leaf == "intelligence"
        || leaf == "wisdom"
        || leaf == "charisma"
        || leaf == "str"
        || leaf == "dex"
        || leaf == "con"
        || leaf == "int"
        || leaf == "wis"
        || leaf == "cha"
        || leaf == "reset_secs"
        || leaf == "faction_aggro_threshold"
        || leaf == "standing"
        || leaf == "amount"
        || leaf == "price"
        || leaf == "rep_required"
        || leaf == "threshold"
        || leaf == "pieces_required"
        || leaf == "min_pieces"
        || leaf == "respawn_secs"
        || leaf == "min_count"
        || leaf == "max_count")
        && let Ok(n) = val_str.parse::<i64>()
    {
        return Value::Integer(n);
    }

    if leaf == "weight" {
        if !val_str.contains('.')
            && let Ok(n) = val_str.parse::<i64>()
        {
            return Value::Integer(n);
        }
        if let Ok(f) = val_str.parse::<f64>() {
            return Value::Float(f);
        }
    }

    if (leaf == "speed"
        || leaf == "capacity_weight"
        || leaf == "multiplier"
        || leaf == "buy_rate"
        || leaf == "sell_rate"
        || leaf == "decay_rate")
        && let Ok(f) = val_str.parse::<f64>()
    {
        return Value::Float(f);
    }

    if is_bool_field_name(leaf)
        && let Ok(b) = val_str.parse::<bool>()
    {
        return Value::Boolean(b);
    }

    // Try parsing as JSON/TOML array or table literal if formatted as such
    let trimmed = val_str.trim();
    if ((trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('{') && trimmed.ends_with('}')))
        && let Ok(mut table) = toml::from_str::<toml::Table>(&format!("val = {trimmed}"))
        && let Some(parsed) = table.remove("val")
    {
        return parsed;
    }

    Value::String(val_str.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::templates::AreaTemplate;

    #[test]
    fn test_format_val_compact_array() {
        let empty = Value::Array(Vec::new());
        assert_eq!(format_val_compact(&empty), "");

        let strings = Value::Array(vec![
            Value::String("mage".to_string()),
            Value::String("warrior".to_string()),
        ]);
        assert_eq!(format_val_compact(&strings), "mage, warrior");

        let ints = Value::Array(vec![Value::Integer(1), Value::Integer(2)]);
        assert_eq!(format_val_compact(&ints), "1, 2");

        let mut sub = TomlTable::new();
        sub.insert("k".to_string(), Value::String("v".to_string()));
        let tables = Value::Array(vec![Value::Table(sub)]);
        assert_eq!(format_val_compact(&tables), "[1 items]");
    }

    #[test]
    fn test_parse_string_to_array() {
        let arr = parse_string_to_array("mage, warrior");
        assert_eq!(
            arr,
            Value::Array(vec![
                Value::String("mage".to_string()),
                Value::String("warrior".to_string()),
            ])
        );

        let empty = parse_string_to_array("");
        assert_eq!(empty, Value::Array(Vec::new()));

        let empty_brackets = parse_string_to_array("[]");
        assert_eq!(empty_brackets, Value::Array(Vec::new()));

        let bracketed = parse_string_to_array("[\"mage\", \"rogue\"]");
        assert_eq!(
            bracketed,
            Value::Array(vec![
                Value::String("mage".to_string()),
                Value::String("rogue".to_string()),
            ])
        );
    }

    #[test]
    fn test_apply_field_update_nested_array() {
        let toml_str = r#"
id = "starting_vale"
name = "The Starting Vale"
description = "A peaceful valley."

[[spawns]]
room = "town_square"
label = "Village Square"
description = "Starting location."
allowed_classes = ["mage"]
"#;
        let updated =
            apply_field_update(toml_str, "spawns[0].allowed_classes", "mage, warrior").unwrap();
        let area: AreaTemplate = toml::from_str(&updated).expect("must parse AreaTemplate");
        assert_eq!(area.spawns.len(), 1);
        assert_eq!(
            area.spawns[0].allowed_classes,
            vec!["mage".to_string(), "warrior".to_string()]
        );
    }

    #[test]
    fn test_apply_array_add_spawns() {
        let toml_str = r#"
id = "starting_vale"
name = "The Starting Vale"
description = "A peaceful valley."
"#;
        let updated = apply_array_add(toml_str, "spawns").unwrap();
        let area: AreaTemplate = toml::from_str(&updated).expect("must parse AreaTemplate");
        assert_eq!(area.spawns.len(), 1);
        assert_eq!(area.spawns[0].room, "");
        assert_eq!(area.spawns[0].label, "");
        assert_eq!(area.spawns[0].description, "");
        assert!(area.spawns[0].allowed_classes.is_empty());
        assert!(area.spawns[0].allowed_races.is_empty());
        assert!(area.spawns[0].allowed_alignments.is_empty());
    }

    #[test]
    fn test_format_spawn_restrictions() {
        let mut sub = toml::map::Map::new();
        assert_eq!(format_spawn_restrictions(&sub), "(all classes/races)");

        sub.insert(
            "allowed_classes".to_string(),
            Value::Array(vec![Value::String("mage".to_string())]),
        );
        assert_eq!(format_spawn_restrictions(&sub), "class: mage");

        sub.insert(
            "allowed_races".to_string(),
            Value::Array(vec![Value::String("elf".to_string())]),
        );
        assert_eq!(format_spawn_restrictions(&sub), "class: mage | race: elf");

        sub.insert(
            "allowed_alignments".to_string(),
            Value::Array(vec![Value::String("lawful_good".to_string())]),
        );
        assert_eq!(
            format_spawn_restrictions(&sub),
            "class: mage | race: elf | align: lawful_good"
        );
    }

    #[test]
    fn test_object_array_summaries() {
        let spawn: Value = toml::from_str(
            r#"
label = "Town Gate"
room = "gate"
allowed_classes = ["warrior"]
"#,
        )
        .unwrap();
        assert_eq!(
            format_object_array_summary("spawns", &spawn),
            "Town Gate · gate · class: warrior"
        );

        let portal: Value = toml::from_str("keyword = 'mirror'\ndest = 'vale:sanctum'").unwrap();
        assert_eq!(
            format_object_array_summary("portals", &portal),
            "mirror → vale:sanctum"
        );

        let loot: Value =
            toml::from_str("item = 'potion'\nchance = 40\n[count]\nmin = 1\nmax = 3").unwrap();
        assert_eq!(
            format_object_array_summary("loot.entries", &loot),
            "potion × 1-3 · 40%"
        );
    }

    #[test]
    fn test_apply_record_update() {
        let toml_str = r#"
id = "dagger"
name = "Bronze Dagger"

[[loot.entries]]
item = "copper_coin"
chance = 50
"#;
        let mut updated_fields = TomlTable::new();
        updated_fields.insert("item".to_string(), Value::String("silver_coin".to_string()));
        updated_fields.insert("chance".to_string(), Value::Integer(90));

        let updated = apply_record_update(toml_str, "loot.entries", 0, &updated_fields).unwrap();
        assert!(updated.contains("silver_coin"));
        assert!(updated.contains("90"));
    }
}
