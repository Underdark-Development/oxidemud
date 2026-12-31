//! Typed CMS document model and spatial 2D focus navigation for Entity Inspector.
//!
//! Replaces rigid 2-column table rows with borderless sections containing
//! responsive multi-column scalar grids, wrapped rich-text prose previews,
//! inline checkbox groups, wrapping pill-chip wells, and structured collection
//! lists (including first-class Room Exits with doors/locks/keys).

use std::collections::{BTreeMap, HashSet};

use ratatui::layout::Rect;
use toml::Value;

use crate::components::table::Badge;
use crate::screens::entity_inspector::dynamic_form::{
    self, FormViewOptions, RoomExitItem, RowMeta,
};

/// Entire structured CMS document for one entity.
#[derive(Debug, Clone, Default)]
pub struct CmsDocument {
    pub sections: Vec<CmsSection>,
}

/// One ordered section of an entity document (e.g. Identity, Exits & Portals).
#[derive(Debug, Clone)]
pub struct CmsSection {
    pub id: String,
    pub title: String,
    pub filled: usize,
    pub total: usize,
    pub collapsed: bool,
    pub blocks: Vec<FormBlock>,
}

/// Single semantic scalar field in a responsive multi-column grid.
#[derive(Debug, Clone)]
pub struct ScalarField {
    pub field: String,
    pub label: String,
    pub value: String,
    pub is_select: bool,
    pub is_script: bool,
    pub unit: Option<&'static str>,
}

/// Full-width multi-line prose field (e.g. `description`, `short_desc`).
#[derive(Debug, Clone)]
pub struct ProseField {
    pub field: String,
    pub label: String,
    pub value: String,
    pub rich_text: bool,
}

/// Inline boolean checkbox toggle.
#[derive(Debug, Clone)]
pub struct BoolField {
    pub field: String,
    pub label: String,
    pub checked: bool,
}

/// Wrapping pill-chip well for primitive string arrays (`flags`, `tags`, etc.).
#[derive(Debug, Clone)]
pub struct ChipFieldData {
    pub field: String,
    pub label: String,
    pub values: Vec<String>,
    pub has_picker: bool,
}

/// One row of a structured object-array collection.
#[derive(Debug, Clone)]
pub struct ObjectCollectionItem {
    pub index: usize,
    pub summary: String,
    pub has_script: bool,
    pub script_val: Option<String>,
}

/// Structured object-array collection (e.g. `portals`, `content.mobs`, `loot.entries`).
#[derive(Debug, Clone)]
pub struct ObjectCollectionData {
    pub field: String,
    pub label: String,
    pub count: usize,
    pub collapsed: bool,
    pub items: Vec<ObjectCollectionItem>,
}

/// Typed content block inside a [`CmsSection`].
#[derive(Debug, Clone)]
pub enum FormBlock {
    FieldGrid {
        heading: Option<String>,
        fields: Vec<ScalarField>,
    },
    Prose(ProseField),
    ToggleGroup(Vec<BoolField>),
    ChipField(ChipFieldData),
    ExitsCollection(Vec<RoomExitItem>),
    ObjectCollection(ObjectCollectionData),
}

/// Focusable target placed on the virtual CMS document canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusTarget {
    SectionHeader {
        section_id: String,
        is_empty: bool,
    },
    Scalar {
        field: String,
        value: String,
        is_select: bool,
        is_script: bool,
    },
    Prose {
        field: String,
        value: String,
    },
    Bool {
        field: String,
        checked: bool,
    },
    ChipField {
        field: String,
        values: Vec<String>,
    },
    ExitsHeader,
    ExitItem {
        direction: String,
    },
    ArrayHeader {
        field: String,
        count: usize,
    },
    ArrayItem {
        array_field: String,
        index: usize,
        has_script: bool,
        script_val: Option<String>,
    },
}

impl FocusTarget {
    /// Returns the canonical TOML field path for validation matching and scripting.
    pub fn field_key(&self) -> Option<&str> {
        match self {
            FocusTarget::Scalar { field, .. }
            | FocusTarget::Prose { field, .. }
            | FocusTarget::Bool { field, .. }
            | FocusTarget::ChipField { field, .. }
            | FocusTarget::ArrayHeader { field, .. } => Some(field.as_str()),
            FocusTarget::ArrayItem { array_field, .. } => Some(array_field.as_str()),
            FocusTarget::ExitItem { direction } => Some(direction.as_str()),
            FocusTarget::SectionHeader { .. } | FocusTarget::ExitsHeader => None,
        }
    }

    pub fn is_inline_editable(&self) -> bool {
        matches!(self, FocusTarget::Scalar { .. } | FocusTarget::Prose { .. })
    }
}

/// A [`FocusTarget`] paired with its virtual layout coordinates for 2D navigation and mouse hit-testing.
#[derive(Debug, Clone)]
pub struct PlacedTarget {
    pub target: FocusTarget,
    pub row_group: usize,
    pub col_idx: usize,
    /// Bounding rect in **virtual document coordinates** (y starts at 0).
    pub rect: Rect,
    /// Interactive value area rect in **virtual document coordinates**.
    pub value_rect: Rect,
    /// Optional action chip rects in **virtual document coordinates**.
    pub action_rects: Vec<(&'static str, Rect)>,
}

/// Builds a [`CmsDocument`] from a serialized entity TOML value.
pub fn build_cms_document<F>(
    category: &str,
    toml_val: &Value,
    options: &FormViewOptions<'_>,
    has_dropdown: F,
) -> CmsDocument
where
    F: Fn(&str) -> bool,
{
    let mut scratch_table = crate::components::Table::new(vec!["Field".into(), "Value".into()]);
    let metas = dynamic_form::populate_dynamic_table_with_options(
        &mut scratch_table,
        category,
        toml_val,
        true,
        options,
    );

    // Build sections from the flattened metadata while skipping raw `exits.*`
    // scalars for rooms (handled by the dedicated ExitsCollection block).
    let mut sections: Vec<CmsSection> = Vec::new();
    let mut section_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut exits_items: Vec<RoomExitItem> = if category == "rooms" {
        dynamic_form::extract_room_exits(toml_val)
    } else {
        Vec::new()
    };

    let mut pending_scalars: Vec<ScalarField> = Vec::new();
    let mut pending_scalar_heading: Option<String> = None;
    let mut pending_bools: Vec<BoolField> = Vec::new();
    let mut current_sec_idx: Option<usize> = None;

    let flush_pending = |sections: &mut Vec<CmsSection>,
                         sec_idx: Option<usize>,
                         scalars: &mut Vec<ScalarField>,
                         scalar_heading: &mut Option<String>,
                         bools: &mut Vec<BoolField>| {
        if let Some(idx) = sec_idx {
            if !scalars.is_empty() {
                sections[idx].blocks.push(FormBlock::FieldGrid {
                    heading: scalar_heading.take(),
                    fields: std::mem::take(scalars),
                });
            } else {
                scalar_heading.take();
            }
            if !bools.is_empty() {
                sections[idx]
                    .blocks
                    .push(FormBlock::ToggleGroup(std::mem::take(bools)));
            }
        } else {
            scalars.clear();
            scalar_heading.take();
            bools.clear();
        }
    };

    let mut pending_array_items: Vec<ObjectCollectionItem> = Vec::new();
    let mut active_array: Option<(String, String, usize, bool)> = None;

    let flush_array = |sections: &mut Vec<CmsSection>,
                       sec_idx: Option<usize>,
                       active: &mut Option<(String, String, usize, bool)>,
                       items: &mut Vec<ObjectCollectionItem>| {
        if let (Some(idx), Some((field, label, count, collapsed))) = (sec_idx, active.take()) {
            sections[idx]
                .blocks
                .push(FormBlock::ObjectCollection(ObjectCollectionData {
                    field,
                    label,
                    count,
                    collapsed,
                    items: std::mem::take(items),
                }));
        } else {
            active.take();
            items.clear();
        }
    };

    for (row_idx, meta) in metas.iter().enumerate() {
        let display_label = scratch_table
            .rows
            .get(row_idx)
            .map(|r| r[0].clone())
            .unwrap_or_default();

        match meta {
            RowMeta::SectionHeader {
                id,
                title,
                total_fields,
                filled_fields,
                collapsed,
            } => {
                flush_array(
                    &mut sections,
                    current_sec_idx,
                    &mut active_array,
                    &mut pending_array_items,
                );
                flush_pending(
                    &mut sections,
                    current_sec_idx,
                    &mut pending_scalars,
                    &mut pending_scalar_heading,
                    &mut pending_bools,
                );
                let idx = sections.len();
                let is_room_exits = category == "rooms" && id == "exits";
                let effective_collapsed = if is_room_exits {
                    options.collapsed_sections.contains("exits")
                } else {
                    *collapsed
                };
                sections.push(CmsSection {
                    id: id.clone(),
                    title: title.clone(),
                    filled: *filled_fields,
                    total: *total_fields,
                    collapsed: effective_collapsed,
                    blocks: Vec::new(),
                });
                section_map.insert(id.clone(), idx);
                current_sec_idx = Some(idx);

                if is_room_exits {
                    let filter_lc = options.filter.trim().to_lowercase();
                    let filtered_exits: Vec<RoomExitItem> = if filter_lc.is_empty() {
                        std::mem::take(&mut exits_items)
                    } else {
                        std::mem::take(&mut exits_items)
                            .into_iter()
                            .filter(|e| {
                                e.direction.to_lowercase().contains(&filter_lc)
                                    || e.exit.dest().to_lowercase().contains(&filter_lc)
                            })
                            .collect()
                    };
                    sections[idx]
                        .blocks
                        .push(FormBlock::ExitsCollection(filtered_exits));
                }
            }
            RowMeta::Scalar { field, value } => {
                if category == "rooms" && field.starts_with("exits.") {
                    continue;
                }
                flush_array(
                    &mut sections,
                    current_sec_idx,
                    &mut active_array,
                    &mut pending_array_items,
                );
                let lower = value.trim().to_lowercase();
                if lower == "true"
                    || lower == "false"
                    || (lower.is_empty() && dynamic_form::is_bool_field_name(field))
                {
                    if !pending_scalars.is_empty()
                        && let Some(idx) = current_sec_idx
                    {
                        sections[idx].blocks.push(FormBlock::FieldGrid {
                            heading: pending_scalar_heading.take(),
                            fields: std::mem::take(&mut pending_scalars),
                        });
                    } else {
                        pending_scalar_heading.take();
                    }
                    pending_bools.push(BoolField {
                        field: field.clone(),
                        label: display_label,
                        checked: lower == "true",
                    });
                } else if is_prose_field(field, value) {
                    flush_pending(
                        &mut sections,
                        current_sec_idx,
                        &mut pending_scalars,
                        &mut pending_scalar_heading,
                        &mut pending_bools,
                    );
                    if let Some(idx) = current_sec_idx {
                        sections[idx].blocks.push(FormBlock::Prose(ProseField {
                            field: field.clone(),
                            label: display_label,
                            value: value.clone(),
                            rich_text: matches!(field.as_str(), "description" | "short_desc")
                                || field.ends_with(".description"),
                        }));
                    }
                } else {
                    if !pending_bools.is_empty()
                        && let Some(idx) = current_sec_idx
                    {
                        sections[idx]
                            .blocks
                            .push(FormBlock::ToggleGroup(std::mem::take(&mut pending_bools)));
                    }
                    let heading = current_sec_idx.and_then(|idx| {
                        dynamic_form::subgroup_for_field(&sections[idx].id, field)
                            .map(|(_, title)| title.to_string())
                    });
                    if !pending_scalars.is_empty()
                        && pending_scalar_heading != heading
                        && let Some(idx) = current_sec_idx
                    {
                        sections[idx].blocks.push(FormBlock::FieldGrid {
                            heading: pending_scalar_heading.take(),
                            fields: std::mem::take(&mut pending_scalars),
                        });
                    }
                    pending_scalar_heading = heading;
                    let is_script = dynamic_form::is_script_field(field, value);
                    let is_select = !is_script && has_dropdown(field);
                    pending_scalars.push(ScalarField {
                        field: field.clone(),
                        label: display_label,
                        value: value.clone(),
                        is_select,
                        is_script,
                        unit: field_unit_hint(field),
                    });
                }
            }
            RowMeta::PrimitiveArray { field, values } => {
                flush_array(
                    &mut sections,
                    current_sec_idx,
                    &mut active_array,
                    &mut pending_array_items,
                );
                flush_pending(
                    &mut sections,
                    current_sec_idx,
                    &mut pending_scalars,
                    &mut pending_scalar_heading,
                    &mut pending_bools,
                );
                if let Some(idx) = current_sec_idx {
                    sections[idx]
                        .blocks
                        .push(FormBlock::ChipField(ChipFieldData {
                            field: field.clone(),
                            label: display_label,
                            values: values.clone(),
                            has_picker: has_dropdown(field),
                        }));
                }
            }
            RowMeta::ArrayHeader {
                field,
                count,
                collapsed,
            } => {
                flush_array(
                    &mut sections,
                    current_sec_idx,
                    &mut active_array,
                    &mut pending_array_items,
                );
                flush_pending(
                    &mut sections,
                    current_sec_idx,
                    &mut pending_scalars,
                    &mut pending_scalar_heading,
                    &mut pending_bools,
                );
                active_array = Some((field.clone(), display_label, *count, *collapsed));
            }
            RowMeta::ObjectArrayItem {
                index,
                summary,
                has_script,
                script_val,
                ..
            } => {
                pending_array_items.push(ObjectCollectionItem {
                    index: *index,
                    summary: summary.clone(),
                    has_script: *has_script,
                    script_val: script_val.clone(),
                });
            }
        }
    }

    flush_array(
        &mut sections,
        current_sec_idx,
        &mut active_array,
        &mut pending_array_items,
    );
    flush_pending(
        &mut sections,
        current_sec_idx,
        &mut pending_scalars,
        &mut pending_scalar_heading,
        &mut pending_bools,
    );

    // Ensure rooms always have an Exits & Portals section even when empty.
    if category == "rooms" && !section_map.contains_key("exits") {
        let count = exits_items.len();
        let insert_at = usize::from(!sections.is_empty());
        sections.insert(
            insert_at,
            CmsSection {
                id: "exits".to_string(),
                title: "Exits & Portals".to_string(),
                filled: count,
                total: count.max(1),
                collapsed: false,
                blocks: vec![FormBlock::ExitsCollection(exits_items)],
            },
        );
    }

    // Recompute accurate exit + portal counts on room's "exits" section header
    // (avoiding inflated counts from flattened `exits.<dir>.<prop>` TOML subkeys).
    if category == "rooms"
        && let Some(sec) = sections.iter_mut().find(|s| s.id == "exits")
    {
        let exit_count = sec
            .blocks
            .iter()
            .find_map(|b| match b {
                FormBlock::ExitsCollection(v) => Some(v.len()),
                _ => None,
            })
            .unwrap_or(0);
        let portal_count = sec
            .blocks
            .iter()
            .find_map(|b| match b {
                FormBlock::ObjectCollection(c) if c.field == "portals" => Some(c.count),
                _ => None,
            })
            .unwrap_or(0);
        let total = exit_count + portal_count;
        sec.filled = total;
        sec.total = total.max(1);
    }

    CmsDocument { sections }
}

/// Returns whether a scalar field should render as a full-width prose preview block.
pub fn is_prose_field(field: &str, value: &str) -> bool {
    let f = field.trim();
    f == "description"
        || f.ends_with(".description")
        || value.contains('\n')
        || value.chars().count() > 54
}

/// Optional subtle right-aligned unit indicator for numeric fields.
fn field_unit_hint(field: &str) -> Option<&'static str> {
    let last = field.rsplit('.').next().unwrap_or(field);
    match last {
        "secs" | "respawn_secs" | "reset_secs" | "cooldown_secs" | "restock_secs" => Some("s"),
        "cast_time_ms" => Some("ms"),
        "weight" | "capacity_weight" => Some("lb"),
        "value" | "price" => Some("gp"),
        "chance" => Some("%"),
        _ => None,
    }
}

/// Computes the vertical movement target index preserving horizontal alignment.
pub fn move_vertical(
    targets: &[PlacedTarget],
    current_idx: usize,
    delta_row: isize,
    preferred_x: Option<u16>,
) -> usize {
    if targets.is_empty() {
        return 0;
    }
    let cur_idx = current_idx.min(targets.len() - 1);
    let cur = &targets[cur_idx];
    let cur_center_x = preferred_x.unwrap_or(cur.rect.x + cur.rect.width / 2);

    let mut row_groups: Vec<usize> = targets.iter().map(|t| t.row_group).collect();
    row_groups.dedup();
    let Some(pos) = row_groups.iter().position(|&rg| rg == cur.row_group) else {
        return cur_idx;
    };
    let next_pos = if delta_row < 0 {
        pos.saturating_sub(delta_row.unsigned_abs())
    } else {
        (pos + delta_row as usize).min(row_groups.len().saturating_sub(1))
    };
    let target_rg = row_groups[next_pos];

    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.row_group == target_rg)
        .min_by_key(|(_, t)| {
            let cx = t.rect.x + t.rect.width / 2;
            (cx as i32 - cur_center_x as i32).abs()
        })
        .map(|(i, _)| i)
        .unwrap_or(cur_idx)
}

/// Computes horizontal movement within the same visual row group.
pub fn move_horizontal(
    targets: &[PlacedTarget],
    current_idx: usize,
    delta_col: isize,
) -> Option<usize> {
    let cur = targets.get(current_idx)?;
    let same_row: Vec<usize> = targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.row_group == cur.row_group)
        .map(|(i, _)| i)
        .collect();
    if same_row.len() <= 1 {
        return None;
    }
    let pos = same_row.iter().position(|&i| i == current_idx)?;
    let next_pos = if delta_col < 0 {
        pos.saturating_sub(delta_col.unsigned_abs())
    } else {
        (pos + delta_col as usize).min(same_row.len() - 1)
    };
    Some(same_row[next_pos])
}

/// Finds the next/previous inline-editable field for rapid `Tab` form entry.
pub fn next_inline_editable(
    targets: &[PlacedTarget],
    current_idx: usize,
    forward: bool,
) -> Option<usize> {
    if targets.is_empty() {
        return None;
    }
    let len = targets.len();
    for step in 1..=len {
        let idx = if forward {
            (current_idx + step) % len
        } else {
            (current_idx + len - step) % len
        };
        if targets[idx].target.is_inline_editable() {
            return Some(idx);
        }
    }
    None
}

/// Unused-safe badge export check helper (re-exported for callers).
#[allow(dead_code)]
pub fn unused_badge_marker(_: &Badge, _: &HashSet<String>) {}
