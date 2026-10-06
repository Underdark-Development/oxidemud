use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use toml::Table as TomlTable;
use toml::Value;

use crate::components::table::{Badge, BadgeKind, RowBadges};
use crate::components::Table;
use crate::theme;

pub const TABLE_INDENT: usize = 2;
pub const INDEX_COL_WIDTH: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMeta {
    Scalar {
        field: String,
        value: String,
    },
    ArrayHeader {
        field: String,
        count: usize,
    },
    TableTopBorder {
        array_field: String,
        col_widths: Vec<usize>,
        actions_width: usize,
    },
    SubTableHeader {
        array_field: String,
        columns: Vec<String>,
        col_widths: Vec<usize>,
        actions_width: usize,
    },
    TableHeaderSep {
        array_field: String,
        col_widths: Vec<usize>,
        actions_width: usize,
    },
    SubTableRow {
        array_field: String,
        index: usize,
        columns: Vec<String>,
        col_widths: Vec<usize>,
        values: Vec<String>,
        actions_width: usize,
    },
    TableBottomBorder {
        array_field: String,
        col_widths: Vec<usize>,
        actions_width: usize,
    },
    ArrayPrimitiveRow {
        array_field: String,
        index: usize,
        value: String,
    },
}

impl RowMeta {
    pub fn field_name(&self) -> &str {
        match self {
            RowMeta::Scalar { field, .. } => field,
            RowMeta::ArrayHeader { field, .. } => field,
            RowMeta::TableTopBorder { array_field, .. } => array_field,
            RowMeta::SubTableHeader { array_field, .. } => array_field,
            RowMeta::TableHeaderSep { array_field, .. } => array_field,
            RowMeta::SubTableRow { array_field, .. } => array_field,
            RowMeta::TableBottomBorder { array_field, .. } => array_field,
            RowMeta::ArrayPrimitiveRow { array_field, .. } => array_field,
        }
    }

    pub fn is_decoration(&self) -> bool {
        matches!(
            self,
            RowMeta::TableTopBorder { .. }
                | RowMeta::SubTableHeader { .. }
                | RowMeta::TableHeaderSep { .. }
                | RowMeta::TableBottomBorder { .. }
        )
    }
}

/// Flattens an entity's TOML value into Table rows with badges and returns row metadata.
pub fn populate_dynamic_table(
    table: &mut Table,
    category: &str,
    toml_val: &Value,
    all_known_fields: bool,
) -> Vec<RowMeta> {
    let mut rows: Vec<FlattenedRow> = Vec::new();

    if let Value::Table(map) = toml_val {
        flatten_table_recursive(&mut rows, "", map);
    }

    if all_known_fields {
        inject_missing_fields(&mut rows, category);
    }

    // Sort rows intuitively
    rows.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));

    let mut row_metas = Vec::with_capacity(rows.len());

    // Convert flattened rows to Table rows and badges
    for row in rows {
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

pub fn known_table_array_columns(array_field: &str) -> Option<&'static [&'static str]> {
    let clean = array_field.trim();
    match clean {
        "spawns" => Some(&["label", "room", "restrictions"]),
        "triggers" => Some(&["event", "chance", "script", "cast", "target"]),
        "portals" => Some(&["keyword", "dest", "description"]),
        "skills" => Some(&["id", "level", "chance"]),
        "scripts" => Some(&["trigger", "script"]),
        "equipment" => Some(&["slot", "template_id"]),
        "materials" => Some(&["item", "count"]),
        "loot.entries" => Some(&["item", "chance", "count"]),
        "inventory" => Some(&["item", "price", "unlimited"]),
        "price_mods" => Some(&["tag", "multiplier"]),
        "objectives" => Some(&["kind", "target", "count", "description"]),
        "rewards.items" => Some(&["item", "count"]),
        "rewards.faction" => Some(&["faction", "amount"]),
        "ranks" => Some(&["name", "rep_required"]),
        "bonuses" => Some(&["pieces_required", "stat", "amount"]),
        "permanent_affects" => Some(&["name", "stat", "amount", "condition"]),
        _ => None,
    }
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

pub fn column_width_clamp(col: &str, content_w: usize) -> usize {
    let clean = col.trim();
    match clean {
        "chance" | "count" | "level" | "amount" | "pieces_required" | "price" | "min" | "max"
        | "quality_scaling" | "success_chance" | "rep_required" | "multiplier" => {
            content_w.clamp(6, 12)
        }
        "event" | "kind" | "slot" | "target" | "tag" | "keyword" | "stat" | "condition"
        | "trigger" | "cast" => content_w.clamp(8, 18),
        "item" | "template_id" | "dest" | "id" | "name" | "room" | "label" | "faction" => {
            content_w.clamp(8, 22)
        }
        "script" | "description" | "restrictions" | "affects_display" | "effect_script" => {
            content_w.clamp(16, 34)
        }
        _ => content_w.clamp(6, 22),
    }
}

pub fn sort_table_columns_for_field(columns: &mut [String], array_field: &str) {
    if let Some(known) = known_table_array_columns(array_field) {
        columns.sort_by_key(|c| {
            known
                .iter()
                .position(|&k| k == c.as_str())
                .unwrap_or(usize::MAX)
        });
    } else {
        sort_table_columns(columns);
    }
}

pub fn sort_table_columns(columns: &mut [String]) {
    fn col_priority(col: &str) -> usize {
        match col {
            "id" | "name" | "mob" | "item" | "template_id" | "room" | "destination" => 0,
            "label" => 1,
            "kind" | "type" | "tag" | "trigger" | "event" | "hook" | "slot" => 2,
            "count" | "min_count" | "max_count" | "chance" | "level" | "price" | "amount"
            | "quantity" | "multiplier" | "reset_secs" | "rep_required" | "pieces_required" => 3,
            "description" | "script" | "keyword" | "unlimited" | "cast" => 4,
            "target" => 5,
            "allowed_classes" | "allowed_races" | "allowed_alignments" => 6,
            _ => 7,
        }
    }
    columns.sort_by(|a, b| col_priority(a).cmp(&col_priority(b)).then_with(|| a.cmp(b)));
}

pub fn format_sub_table_header(columns: &[String], col_widths: &[usize]) -> String {
    let mut parts = Vec::new();
    for (col, &w) in columns.iter().zip(col_widths.iter()) {
        parts.push(format!("{:<width$}", col, width = w));
    }
    parts.join(" │ ")
}

pub fn format_sub_table_row(values: &[String], col_widths: &[usize]) -> String {
    let mut parts = Vec::new();
    for (val, &w) in values.iter().zip(col_widths.iter()) {
        let char_count = val.chars().count();
        let display = if char_count > w {
            let truncated: String = val.chars().take(w.saturating_sub(1)).collect();
            format!("{truncated}…")
        } else {
            val.clone()
        };
        parts.push(format!("{:<width$}", display, width = w));
    }
    parts.join(" │ ")
}

pub fn build_array_header_line(field: &str, count: usize, is_selected: bool) -> Line<'static> {
    let arrow = if count > 0 { "▼ " } else { "▶ " };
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

pub fn build_sub_table_top_border(
    col_widths: &[usize],
    actions_w: usize,
    indent: usize,
) -> Line<'static> {
    let border_style = Style::default().fg(theme::BORDER);
    let mut s = String::with_capacity(64);
    s.push_str(&" ".repeat(indent));
    s.push('┌');
    s.push_str(&"─".repeat(INDEX_COL_WIDTH + 2));
    for &w in col_widths {
        s.push('┬');
        s.push_str(&"─".repeat(w + 2));
    }
    s.push('┬');
    s.push_str(&"─".repeat(actions_w + 2));
    s.push('┐');
    Line::from(vec![Span::styled(s, border_style)])
}

pub fn build_sub_table_header_line(
    columns: &[String],
    col_widths: &[usize],
    actions_w: usize,
    indent: usize,
) -> Line<'static> {
    let border_style = Style::default().fg(theme::BORDER).bg(theme::SURFACE);
    let header_style = Style::default()
        .fg(theme::PRIMARY)
        .bg(theme::SURFACE)
        .add_modifier(Modifier::BOLD);

    let mut spans = Vec::new();
    spans.push(Span::raw(" ".repeat(indent)));
    spans.push(Span::styled("│", border_style));
    spans.push(Span::styled(
        format!(" {:^width$} ", "#", width = INDEX_COL_WIDTH),
        header_style,
    ));
    for (col, &w) in columns.iter().zip(col_widths.iter()) {
        spans.push(Span::styled("│", border_style));
        spans.push(Span::styled(
            format!(" {:<width$} ", col, width = w),
            header_style,
        ));
    }
    spans.push(Span::styled("│", border_style));
    spans.push(Span::styled(
        format!(" {:<width$} ", "actions", width = actions_w),
        header_style,
    ));
    spans.push(Span::styled("│", border_style));
    Line::from(spans)
}

pub fn build_sub_table_header_sep(
    col_widths: &[usize],
    actions_w: usize,
    indent: usize,
) -> Line<'static> {
    let border_style = Style::default().fg(theme::BORDER);
    let mut s = String::with_capacity(64);
    s.push_str(&" ".repeat(indent));
    s.push('├');
    s.push_str(&"─".repeat(INDEX_COL_WIDTH + 2));
    for &w in col_widths {
        s.push('┼');
        s.push_str(&"─".repeat(w + 2));
    }
    s.push('┼');
    s.push_str(&"─".repeat(actions_w + 2));
    s.push('┤');
    Line::from(vec![Span::styled(s, border_style)])
}

#[allow(clippy::too_many_arguments)]
pub fn build_sub_table_row_line(
    index: usize,
    values: &[String],
    col_widths: &[usize],
    actions_w: usize,
    active_col: Option<usize>,
    indent: usize,
    is_editing: bool,
    is_hovered: bool,
) -> Line<'static> {
    let border_style = Style::default().fg(theme::BORDER);
    let mut spans = Vec::new();
    let is_selected = active_col.is_some();
    if is_selected {
        spans.push(Span::styled(
            "▸ ",
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::raw(" ".repeat(indent)));
    }
    spans.push(Span::styled("│", border_style));

    let idx_style = if is_selected || is_hovered {
        Style::default().fg(theme::FG_MUTED).bg(theme::HOVER)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };
    spans.push(Span::styled(
        format!(" {:>width$} ", index, width = INDEX_COL_WIDTH),
        idx_style,
    ));

    for (c_idx, (val, &w)) in values.iter().zip(col_widths.iter()).enumerate() {
        spans.push(Span::styled("│", border_style));
        let char_count = val.chars().count();
        let display = if char_count > w {
            let truncated: String = val.chars().take(w.saturating_sub(1)).collect();
            format!("{truncated}…")
        } else {
            val.clone()
        };
        let text = format!(" {:<width$} ", display, width = w);
        let cell_style = if active_col == Some(c_idx) {
            if is_editing {
                theme::edit_cell()
            } else {
                theme::selected_row()
            }
        } else if is_selected || is_hovered {
            Style::default().fg(theme::FG).bg(theme::HOVER)
        } else {
            Style::default().fg(theme::FG)
        };
        spans.push(Span::styled(text, cell_style));
    }

    spans.push(Span::styled("│", border_style));
    let actions_style = if is_selected || is_hovered {
        Style::default().bg(theme::HOVER)
    } else {
        Style::default()
    };
    spans.push(Span::styled(" ".repeat(actions_w + 2), actions_style));
    spans.push(Span::styled("│", border_style));
    Line::from(spans)
}

pub fn build_sub_table_bottom_border(
    col_widths: &[usize],
    actions_w: usize,
    indent: usize,
) -> Line<'static> {
    let border_style = Style::default().fg(theme::BORDER);
    let mut s = String::with_capacity(64);
    s.push_str(&" ".repeat(indent));
    s.push('└');
    s.push_str(&"─".repeat(INDEX_COL_WIDTH + 2));
    for &w in col_widths {
        s.push('┴');
        s.push_str(&"─".repeat(w + 2));
    }
    s.push('┴');
    s.push_str(&"─".repeat(actions_w + 2));
    s.push('┘');
    Line::from(vec![Span::styled(s, border_style)])
}

pub fn sub_table_cell_x(col_widths: &[usize], target_col: usize, indent: usize) -> usize {
    let mut x = indent + 1 + (INDEX_COL_WIDTH + 2) + 1 + 1;
    for &w in &col_widths[..target_col.min(col_widths.len())] {
        x += w + 2 + 1;
    }
    x
}

pub fn sub_table_actions_x(col_widths: &[usize], indent: usize) -> usize {
    let mut x = indent + 1 + (INDEX_COL_WIDTH + 2) + 1;
    for &w in col_widths {
        x += w + 2 + 1;
    }
    x + 1
}

pub fn sub_table_find_col_at_x(col_widths: &[usize], rel_x: usize, indent: usize) -> usize {
    let col0_start = indent + 1 + (INDEX_COL_WIDTH + 2) + 1;
    if rel_x < col0_start {
        return 0;
    }
    let mut curr = col0_start;
    for (i, &w) in col_widths.iter().enumerate() {
        let next = curr + w + 2 + 1;
        if rel_x < next {
            return i;
        }
        curr = next;
    }
    col_widths.len().saturating_sub(1)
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
                    },
                    sort_key: (prio, field_path.clone(), 0),
                });

                if total > 0 {
                    let is_spawns = field_path == "spawns";
                    let is_table_array = arr.iter().any(|elem| elem.is_table());
                    let (columns, col_widths) = if is_spawns {
                        let cols = vec![
                            "label".to_string(),
                            "room".to_string(),
                            "restrictions".to_string(),
                        ];
                        let mut max_label = "Label".len();
                        let mut max_room = "Room".len();
                        let mut max_restr = "Restrictions".len();
                        for elem in arr {
                            if let Value::Table(sub) = elem {
                                let l = sub.get("label").and_then(|v| v.as_str()).unwrap_or("");
                                let r = sub.get("room").and_then(|v| v.as_str()).unwrap_or("");
                                let re = format_spawn_restrictions(sub);
                                max_label = max_label.max(l.chars().count());
                                max_room = max_room.max(r.chars().count());
                                max_restr = max_restr.max(re.chars().count());
                            }
                        }
                        let widths = vec![
                            max_label.clamp(8, 22),
                            max_room.clamp(8, 20),
                            max_restr.clamp(14, 32),
                        ];
                        (cols, widths)
                    } else if is_table_array {
                        let mut cols: Vec<String> = Vec::new();
                        for elem in arr {
                            if let Value::Table(sub) = elem {
                                for k in sub.keys() {
                                    if !cols.contains(k) {
                                        cols.push(k.clone());
                                    }
                                }
                            }
                        }
                        if let Some(known) = known_table_array_columns(&field_path) {
                            for &k in known {
                                if !cols.iter().any(|c| c == k) {
                                    cols.push(k.to_string());
                                }
                            }
                        }
                        sort_table_columns_for_field(&mut cols, &field_path);

                        let mut widths: Vec<usize> = Vec::new();
                        for col in &cols {
                            let mut max_w = col.len();
                            for elem in arr {
                                if let Value::Table(sub) = elem {
                                    if let Some(v) = sub.get(col) {
                                        let s = format_val_compact(v);
                                        max_w = max_w.max(s.chars().count());
                                    }
                                }
                            }
                            widths.push(column_width_clamp(col, max_w));
                        }
                        (cols, widths)
                    } else {
                        let mut max_w = "value".len();
                        for elem in arr {
                            let s = format_val_compact(elem);
                            max_w = max_w.max(s.chars().count());
                        }
                        (vec!["value".to_string()], vec![max_w.clamp(16, 40)])
                    };

                    let has_script_col = arr.iter().enumerate().any(|(i, elem)| {
                        if let Value::Table(sub) = elem {
                            sub.iter().any(|(k, v)| {
                                is_script_field(
                                    &format!("{field_path}[{i}].{k}"),
                                    &format_val_compact(v),
                                )
                            })
                        } else {
                            is_script_field(
                                &format!("{field_path}[{i}]"),
                                &format_val_compact(elem),
                            )
                        }
                    });
                    let actions_width = if is_spawns || has_script_col { 16 } else { 12 };

                    // Add top border
                    rows.push(FlattenedRow {
                        display_field: String::new(),
                        display_value: String::new(),
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::TableTopBorder {
                            array_field: field_path.clone(),
                            col_widths: col_widths.clone(),
                            actions_width,
                        },
                        sort_key: (prio, field_path.clone(), 1),
                    });

                    // Add sub-table header
                    let header_display = format_sub_table_header(&columns, &col_widths);
                    rows.push(FlattenedRow {
                        display_field: String::new(),
                        display_value: header_display,
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::SubTableHeader {
                            array_field: field_path.clone(),
                            columns: columns.clone(),
                            col_widths: col_widths.clone(),
                            actions_width,
                        },
                        sort_key: (prio, field_path.clone(), 2),
                    });

                    // Add header separator
                    rows.push(FlattenedRow {
                        display_field: String::new(),
                        display_value: String::new(),
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::TableHeaderSep {
                            array_field: field_path.clone(),
                            col_widths: col_widths.clone(),
                            actions_width,
                        },
                        sort_key: (prio, field_path.clone(), 3),
                    });

                    // Add sub-table data rows
                    let actions_badge_x = sub_table_actions_x(&col_widths, TABLE_INDENT) as u16;
                    for (i, elem) in arr.iter().enumerate() {
                        let values = if is_spawns {
                            if let Value::Table(sub) = elem {
                                vec![
                                    sub.get("label")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    sub.get("room")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    format_spawn_restrictions(sub),
                                ]
                            } else {
                                vec![String::new(), String::new(), String::new()]
                            }
                        } else if is_table_array {
                            let mut row_vals = Vec::new();
                            for col in &columns {
                                let val_str = if let Value::Table(sub) = elem {
                                    sub.get(col).map(format_val_compact).unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                row_vals.push(val_str);
                            }
                            row_vals
                        } else {
                            vec![format_val_compact(elem)]
                        };

                        let mut item_badges = Vec::new();
                        if is_spawns {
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
                                text: "✕",
                                kind: BadgeKind::Remove,
                            });
                            item_badges.push(Badge {
                                text: "✎",
                                kind: BadgeKind::Edit,
                            });
                        } else if is_table_array {
                            for (c_idx, col) in columns.iter().enumerate() {
                                if is_script_field(
                                    &format!("{field_path}[{i}].{col}"),
                                    &values[c_idx],
                                ) {
                                    item_badges.push(Badge {
                                        text: "Script",
                                        kind: BadgeKind::OpenScript,
                                    });
                                    break;
                                }
                            }
                        } else if is_script_field(&format!("{field_path}[{i}]"), &values[0]) {
                            item_badges.push(Badge {
                                text: "Script",
                                kind: BadgeKind::OpenScript,
                            });
                        }

                        if !is_spawns {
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
                                text: "✕",
                                kind: BadgeKind::Remove,
                            });
                        }

                        let row_display = format_sub_table_row(&values, &col_widths);
                        rows.push(FlattenedRow {
                            display_field: format!("  [{i}]"),
                            display_value: row_display,
                            badges: item_badges,
                            custom_badge_x: Some(actions_badge_x),
                            meta: RowMeta::SubTableRow {
                                array_field: field_path.clone(),
                                index: i,
                                columns: columns.clone(),
                                col_widths: col_widths.clone(),
                                values,
                                actions_width,
                            },
                            sort_key: (prio, field_path.clone(), 4 + i),
                        });
                    }

                    // Add bottom border
                    rows.push(FlattenedRow {
                        display_field: String::new(),
                        display_value: String::new(),
                        badges: Vec::new(),
                        custom_badge_x: None,
                        meta: RowMeta::TableBottomBorder {
                            array_field: field_path.clone(),
                            col_widths: col_widths.clone(),
                            actions_width,
                        },
                        sort_key: (prio, field_path.clone(), 4 + total),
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
            "targeting.type",
            "cost.mana",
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
            "race",
            "faction",
            "shop",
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
            "exits.north",
            "exits.south",
            "exits.east",
            "exits.west",
            "exits.up",
            "exits.down",
            "no_weather",
            "exclude_weather",
            "script",
            "flags",
            "allow_revive",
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
            "consumable.effect_script",
            "consumable.charges",
            "consumable.restore_health",
            "consumable.restore_mana",
            "consumable.restore_stamina",
            "durability.max_durability",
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
            "age_default",
            "age_max",
        ],
        "areas" => &[
            "level_range",
            "flags",
            "weather_zone",
            "no_weather",
            "reset_interval.secs",
            "credits",
            "script",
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
        "shops" => &["buy_multiplier", "sell_multiplier", "currency"],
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
            let is_arr = field == "allowed_classes"
                || field == "allowed_races"
                || field == "allowed_alignments"
                || field == "trainer_types"
                || field == "patrol_route"
                || field == "wander_rooms"
                || field == "aggro_race"
                || field == "languages"
                || field == "skills"
                || field == "scripts"
                || field == "triggers"
                || field == "prerequisites"
                || field == "auto_skills"
                || field == "skill_pool"
                || field == "starting_items"
                || field == "racial_abilities"
                || field == "exclude_weather"
                || field == "flags"
                || field == "spawns"
                || field == "materials"
                || field == "inventory"
                || field == "price_mods"
                || field == "objectives"
                || field == "ranks"
                || field == "portals";

            if is_arr {
                badges.push(Badge {
                    text: "+",
                    kind: BadgeKind::AddEntry,
                });
            }

            let prio = sort_priority(field);
            let display_val = if is_arr {
                "(array, 0 items)".to_string()
            } else {
                String::new()
            };
            let meta = if is_arr {
                RowMeta::ArrayHeader {
                    field: field.to_string(),
                    count: 0,
                }
            } else {
                RowMeta::Scalar {
                    field: field.to_string(),
                    value: String::new(),
                }
            };
            let custom_badge_x = if is_arr {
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
    } else if !clean.contains('.') && !clean.contains('[') {
        10
    } else if clean.starts_with("exits.") {
        20
    } else if clean.contains('.') {
        30
    } else if clean.starts_with("params") {
        90
    } else {
        40
    }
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
            m.insert("trigger".to_string(), Value::String("on_spawn".to_string()));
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
            m.insert("chance".to_string(), Value::Float(1.0));
            Value::Table(m)
        }
        "materials" => {
            let mut m = TomlTable::new();
            m.insert("item".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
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
            m.insert("price".to_string(), Value::Integer(0));
            m.insert("unlimited".to_string(), Value::Boolean(false));
            Value::Table(m)
        }
        "price_mods" => {
            let mut m = TomlTable::new();
            m.insert("tag".to_string(), Value::String(String::new()));
            m.insert("multiplier".to_string(), Value::Float(1.0));
            Value::Table(m)
        }
        "objectives" => {
            let mut m = TomlTable::new();
            m.insert("kind".to_string(), Value::String("kill".to_string()));
            m.insert("target".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            m.insert("description".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "rewards.items" => {
            let mut m = TomlTable::new();
            m.insert("item".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "rewards.faction" => {
            let mut m = TomlTable::new();
            m.insert("faction".to_string(), Value::String(String::new()));
            m.insert("amount".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "ranks" => {
            let mut m = TomlTable::new();
            m.insert("name".to_string(), Value::String(String::new()));
            m.insert("rep_required".to_string(), Value::Integer(0));
            Value::Table(m)
        }
        "portals" => {
            let mut m = TomlTable::new();
            m.insert("keyword".to_string(), Value::String("enter".to_string()));
            m.insert("dest".to_string(), Value::String(String::new()));
            m.insert("description".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "content.mobs" => {
            let mut m = TomlTable::new();
            m.insert("mob".to_string(), Value::String(String::new()));
            m.insert("count".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "content.items" => {
            let mut m = TomlTable::new();
            m.insert("item".to_string(), Value::String(String::new()));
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
            m.insert("pieces_required".to_string(), Value::Integer(2));
            m.insert("stat".to_string(), Value::String("strength".to_string()));
            m.insert("amount".to_string(), Value::Integer(1));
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

/// Updates all fields of a spawn entry in an area template.
#[allow(clippy::too_many_arguments)]
pub fn apply_spawn_update(
    toml_str: &str,
    spawn_index: usize,
    label: &str,
    room: &str,
    description: &str,
    allowed_classes: &[String],
    allowed_races: &[String],
    allowed_alignments: &[String],
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Failed to parse TOML: {e}"))?;

    let spawns = root
        .get_mut("spawns")
        .and_then(|v| v.as_array_mut())
        .ok_or_else(|| "No 'spawns' array found".to_string())?;

    if spawn_index >= spawns.len() {
        return Err(format!(
            "Spawn index {spawn_index} out of bounds (len: {})",
            spawns.len()
        ));
    }

    let spawn_table = spawns[spawn_index]
        .as_table_mut()
        .ok_or_else(|| format!("Spawn entry at index {spawn_index} is not a table"))?;

    spawn_table.insert("label".to_string(), Value::String(label.to_string()));
    spawn_table.insert("room".to_string(), Value::String(room.to_string()));
    spawn_table.insert(
        "description".to_string(),
        Value::String(description.to_string()),
    );

    let classes_vec: Vec<Value> = allowed_classes
        .iter()
        .map(|s| Value::String(s.clone()))
        .collect();
    spawn_table.insert("allowed_classes".to_string(), Value::Array(classes_vec));

    let races_vec: Vec<Value> = allowed_races
        .iter()
        .map(|s| Value::String(s.clone()))
        .collect();
    spawn_table.insert("allowed_races".to_string(), Value::Array(races_vec));

    let aligns_vec: Vec<Value> = allowed_alignments
        .iter()
        .map(|s| Value::String(s.clone()))
        .collect();
    spawn_table.insert("allowed_alignments".to_string(), Value::Array(aligns_vec));

    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

pub fn humanize_key(key: &str) -> String {
    let parts: Vec<String> = key
        .split(['_', '.'])
        .map(|p| {
            let mut chars = p.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    parts.join(" ")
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

            if new_val.is_empty() {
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

pub fn is_array_field_name(field_name: &str) -> bool {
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
            | "exclude_weather"
            | "patrol_route"
            | "wander_rooms"
            | "aggro_race"
            | "languages"
            | "trainer_types"
            | "tenets"
            | "domains"
            | "prerequisites"
            | "buy_types"
            | "slot"
            | "spawns"
    )
}

pub fn parse_string_to_array(val_str: &str) -> Value {
    let trimmed = val_str.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        return Value::Array(Vec::new());
    }

    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        if let Ok(parsed) = toml::from_str::<TomlTable>(&format!("val = {trimmed}")) {
            if let Some(Value::Array(arr)) = parsed.get("val") {
                return Value::Array(arr.clone());
            }
        }
    }

    let items: Vec<Value> = trimmed
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect();

    Value::Array(items)
}

fn coerce_value_by_existing_or_name(
    existing: Option<&Value>,
    field_name: &str,
    val_str: &str,
) -> Value {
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
            Value::Array(_) => {
                return parse_string_to_array(val_str);
            }
            _ => {}
        }
    }

    if is_array_field_name(field_name) {
        return parse_string_to_array(val_str);
    }

    // Name-based heuristic if existing value is absent
    let leaf = field_name.rsplit('.').next().unwrap_or(field_name);
    if leaf == "level"
        || leaf == "level_requirement"
        || leaf == "max_rank"
        || leaf == "cooldown_secs"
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
        || leaf == "price"
        || leaf == "rep_required"
        || leaf == "pieces_required"
        || leaf == "min_count"
        || leaf == "max_count"
    {
        if let Ok(n) = val_str.parse::<i64>() {
            return Value::Integer(n);
        }
    }

    if leaf == "weight" || leaf == "speed" || leaf == "capacity_weight" || leaf == "multiplier" {
        if let Ok(f) = val_str.parse::<f64>() {
            return Value::Float(f);
        }
    }

    if leaf == "must_train"
        || leaf == "use_while_fighting"
        || leaf == "use_while_sitting"
        || leaf == "wander_area"
        || leaf == "aggro_players"
        || leaf == "aggro_mobs"
        || leaf == "friendly"
        || leaf == "banker"
        || leaf == "allow_revive"
        || leaf == "no_weather"
        || leaf == "repeatable"
        || leaf == "auto_complete"
        || leaf == "prestige"
        || leaf == "quality_scaling"
        || leaf == "unlimited"
    {
        if let Ok(b) = val_str.parse::<bool>() {
            return Value::Boolean(b);
        }
    }

    // Try parsing as JSON/TOML array or table literal if formatted as such
    if (val_str.starts_with('[') && val_str.ends_with(']'))
        || (val_str.starts_with('{') && val_str.ends_with('}'))
    {
        if let Ok(parsed) = toml::from_str::<Value>(val_str) {
            return parsed;
        }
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
    fn test_build_sub_table_row_line_interior_only_highlight() {
        let values = vec!["Village Square".to_string(), "town_square".to_string()];
        let col_widths = vec![14, 12];
        let actions_w = 16;

        // 1. Hovered row
        let line_hover = build_sub_table_row_line(
            0,
            &values,
            &col_widths,
            actions_w,
            None,
            TABLE_INDENT,
            false,
            true,
        );

        // First span: outer indent
        assert_eq!(line_hover.spans[0].style.bg, None);
        // Second span: left border │
        assert_eq!(line_hover.spans[1].content, "│");
        assert_eq!(line_hover.spans[1].style.bg, None);
        // Third span: index # cell -> interior, so MUST be highlighted!
        assert_eq!(line_hover.spans[2].style.bg, Some(theme::HOVER));
        // Fourth span: column separator │
        assert_eq!(line_hover.spans[3].content, "│");
        assert_eq!(line_hover.spans[3].style.bg, None);
        // Fifth span: data cell 0 -> interior, so MUST be highlighted!
        assert_eq!(line_hover.spans[4].style.bg, Some(theme::HOVER));
        // Sixth span: column separator │
        assert_eq!(line_hover.spans[5].content, "│");
        assert_eq!(line_hover.spans[5].style.bg, None);
        // Seventh span: data cell 1 -> interior, so MUST be highlighted!
        assert_eq!(line_hover.spans[6].style.bg, Some(theme::HOVER));
        // Eighth span: actions separator │
        assert_eq!(line_hover.spans[7].content, "│");
        assert_eq!(line_hover.spans[7].style.bg, None);
        // Ninth span: actions padding -> interior, so MUST be highlighted!
        assert_eq!(line_hover.spans[8].style.bg, Some(theme::HOVER));
        // Tenth span: right border │
        assert_eq!(line_hover.spans[9].content, "│");
        assert_eq!(line_hover.spans[9].style.bg, None);

        // 2. Idle (unhovered, unselected) row
        let line_idle = build_sub_table_row_line(
            0,
            &values,
            &col_widths,
            actions_w,
            None,
            TABLE_INDENT,
            false,
            false,
        );
        // Interior spans must not have highlight when idle
        assert_eq!(line_idle.spans[2].style.bg, None);
        assert_eq!(line_idle.spans[4].style.bg, None);
        assert_eq!(line_idle.spans[6].style.bg, None);
        assert_eq!(line_idle.spans[8].style.bg, None);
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
    fn test_apply_spawn_update() {
        let toml_str = r#"
id = "starting_vale"
name = "The Starting Vale"
description = "A peaceful valley."

[[spawns]]
room = "town_square"
label = "Village Square"
description = "Initial description."
allowed_classes = []
allowed_races = []
allowed_alignments = []
"#;
        let updated = apply_spawn_update(
            toml_str,
            0,
            "Temple of Light",
            "temple_of_light",
            "A serene temple.",
            &["mage".to_string(), "cleric".to_string()],
            &["elf".to_string()],
            &["lawful_good".to_string()],
        )
        .unwrap();

        let area: AreaTemplate = toml::from_str(&updated).expect("must parse AreaTemplate");
        assert_eq!(area.spawns.len(), 1);
        assert_eq!(area.spawns[0].label, "Temple of Light");
        assert_eq!(area.spawns[0].room, "temple_of_light");
        assert_eq!(area.spawns[0].description, "A serene temple.");
        assert_eq!(
            area.spawns[0].allowed_classes,
            vec!["mage".to_string(), "cleric".to_string()]
        );
        assert_eq!(area.spawns[0].allowed_races, vec!["elf".to_string()]);
        assert_eq!(
            area.spawns[0].allowed_alignments,
            vec!["lawful_good".to_string()]
        );
    }

    #[test]
    fn test_triggers_table_canonical_columns_and_exact_keys() {
        let mut cols = vec![
            "target".to_string(),
            "chance".to_string(),
            "event".to_string(),
            "script".to_string(),
        ];
        sort_table_columns_for_field(&mut cols, "triggers");
        assert_eq!(
            cols,
            vec![
                "event".to_string(),
                "chance".to_string(),
                "script".to_string(),
                "target".to_string(),
            ]
        );

        let widths = vec![8, 6, 25, 8];
        let header = format_sub_table_header(&cols, &widths);
        // Must use exact lowercase TOML keys, not title case!
        assert!(header.contains("event"));
        assert!(header.contains("chance"));
        assert!(header.contains("script"));
        assert!(header.contains("target"));
        assert!(!header.contains("Event"));
        assert!(!header.contains("Chance"));
    }

    #[test]
    fn test_column_width_clamp_semantics() {
        // Numeric/percentages clamp between 6 and 12
        assert_eq!(column_width_clamp("chance", 2), 6);
        assert_eq!(column_width_clamp("chance", 20), 12);

        // Scripts / paths clamp between 16 and 34 to fit real paths without early truncation
        let long_script = "scripts/items/poison_proc.rhai".len();
        assert_eq!(column_width_clamp("script", long_script), long_script);
        assert_eq!(column_width_clamp("script", 5), 16);
        assert_eq!(column_width_clamp("script", 50), 34);

        // Event identifiers clamp between 8 and 18
        assert_eq!(column_width_clamp("event", 6), 8);
        assert_eq!(column_width_clamp("event", 12), 12);
        assert_eq!(column_width_clamp("event", 30), 18);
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
