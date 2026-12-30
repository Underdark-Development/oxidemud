//! Generic record editor modal for modifying structured objects and arrays.
//!
//! Extends [`Modal`] to provide schema-driven input controls for any record
//! (e.g. Spawns, Loot Entries, Triggers, Portals, Equipment).

use std::collections::{HashMap, HashSet};

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::Widget,
};
use toml::Value;

use crate::components::modal::{Modal, ModalKeyAction};
use crate::components::{
    Button, Checkbox, Chip, DropdownAction, DropdownList, InputFilter, ScrollState, TextInput,
    humanize_key,
};
use crate::theme::{self, ButtonVariant};

/// Catalog options supplied to populate multi-select and dropdown fields.
#[derive(Debug, Clone, Default)]
pub struct CatalogContext {
    pub classes: Vec<String>,
    pub races: Vec<String>,
    pub alignments: Vec<String>,
    pub rooms: Vec<String>,
    pub items: Vec<String>,
    pub mobs: Vec<String>,
    pub skills: Vec<String>,
    pub factions: Vec<String>,
    /// Optional human-readable display names keyed by canonical ID.
    pub room_names: HashMap<String, String>,
    pub item_names: HashMap<String, String>,
    pub mob_names: HashMap<String, String>,
    pub skill_names: HashMap<String, String>,
    pub faction_names: HashMap<String, String>,
    /// Item IDs whose `item_type` is `"key"`, prioritized in `key_id` dropdowns.
    pub key_items: Vec<String>,
}

impl CatalogContext {
    /// Returns parallel display-name labels for a list of canonical IDs.
    pub fn labels_for_field(
        &self,
        field_key: &str,
        array_path: &str,
        options: &[String],
    ) -> Vec<Option<String>> {
        let clean = field_key.trim();
        let arr = array_path.trim();
        let map: Option<&HashMap<String, String>> = match clean {
            "room" | "dest" => Some(&self.room_names),
            "item" | "item_template_id" | "key_id" => Some(&self.item_names),
            "mob" | "npc" => Some(&self.mob_names),
            "faction_id" => Some(&self.faction_names),
            "cast" => Some(&self.skill_names),
            "id" if arr == "skills" => Some(&self.skill_names),
            "template_id" if arr == "content.mobs" => Some(&self.mob_names),
            "template_id" if matches!(arr, "content.items" | "equipment" | "materials") => {
                Some(&self.item_names)
            }
            _ => None,
        };
        let Some(names) = map else {
            return Vec::new();
        };
        if names.is_empty() {
            return Vec::new();
        }
        options
            .iter()
            .map(|id| {
                if id.is_empty() {
                    Some("(none)".to_string())
                } else {
                    names.get(id).cloned().or_else(|| {
                        id.split_once(':')
                            .and_then(|(_, bare)| names.get(bare).cloned())
                    })
                }
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecordFieldValue {
    Text(TextInput),
    Number(TextInput),
    Bool(bool),
    Select {
        options: Vec<String>,
        selected: usize,
    },
    MultiSelect {
        options: Vec<String>,
        selected: HashSet<String>,
        cursor: usize,
    },
    TagList {
        tags: Vec<String>,
        selected: usize,
        input: TextInput,
        allow_duplicates: bool,
    },
}

#[derive(Debug, Clone)]
pub struct RecordField {
    pub key: String,
    pub label: String,
    pub value: RecordFieldValue,
}

impl RecordField {
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: RecordFieldValue) -> Self {
        RecordField {
            key: key.into(),
            label: label.into(),
            value,
        }
    }

    pub fn text(
        key: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self::new(
            key,
            label,
            RecordFieldValue::Text(
                TextInput::new()
                    .with_text(value)
                    .with_placeholder("(empty)"),
            ),
        )
    }

    pub fn number(
        key: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self::new(
            key,
            label,
            RecordFieldValue::Number(
                TextInput::new()
                    .with_filter(InputFilter::Number)
                    .with_text(value)
                    .with_placeholder("0"),
            ),
        )
    }
}

/// Dynamic modal for editing any structured record.
#[derive(Debug, Clone)]
pub struct RecordModal {
    pub modal: Modal,
    pub fields: Vec<RecordField>,
    pub preserved_fields: Vec<(String, Value)>,
    pub focused_index: usize, // 0..fields.len() for fields, fields.len() for button bar
    pub scroll_offset: usize,
    follow_focus: bool,
    pub field_rects: Vec<(usize, Rect)>,
    pub chip_rects: Vec<(usize, usize, Rect)>, // (field_idx, option_or_tag_idx, rect)
    pub tag_input_rects: Vec<(usize, Rect)>,   // (field_idx, permanent tag input rect)
    pub select_rects: Vec<(usize, Rect)>,
    pub open_select: Option<(usize, DropdownList)>,
    content_height_cached: usize,
    pub array_path: String,
    pub select_labels: HashMap<String, Vec<Option<String>>>,
}

impl RecordModal {
    /// Construct a RecordModal directly from explicit fields.
    pub fn from_fields(
        title: impl Into<String>,
        fields: Vec<RecordField>,
        buttons: Vec<Button>,
    ) -> Self {
        let modal = Modal::new(title)
            .with_buttons(buttons)
            .with_size(56, 84, 12, 30);
        Self {
            modal,
            fields,
            preserved_fields: Vec::new(),
            focused_index: 0,
            scroll_offset: 0,
            follow_focus: true,
            field_rects: Vec::new(),
            chip_rects: Vec::new(),
            tag_input_rects: Vec::new(),
            select_rects: Vec::new(),
            open_select: None,
            content_height_cached: 0,
            array_path: String::new(),
            select_labels: HashMap::new(),
        }
    }

    /// Construct a RecordModal for adding or editing a Room Exit (`Simple` or `Detailed`).
    pub fn for_exit(
        title: impl Into<String>,
        direction: &str,
        exit: &oxide_core::templates::ExitTemplate,
        available_directions: Vec<String>,
        catalog: &CatalogContext,
    ) -> Self {
        use oxide_core::templates::ExitTemplate;

        let (dest, door, closed, locked, key_id, distance, hidden) = match exit {
            ExitTemplate::Simple(d) => (d.clone(), false, false, false, String::new(), 1u8, false),
            ExitTemplate::Detailed {
                dest,
                door,
                closed,
                locked,
                key_id,
                distance,
                hidden,
            } => (
                dest.clone(),
                *door,
                *closed,
                *locked,
                key_id.clone().unwrap_or_default(),
                distance.unwrap_or(1).clamp(1, 10),
                *hidden,
            ),
        };

        let mut dir_opts = available_directions;
        if !direction.is_empty() && !dir_opts.iter().any(|d| d == direction) {
            dir_opts.insert(0, direction.to_string());
        }
        if dir_opts.is_empty() {
            dir_opts = vec![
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
            ]
            .into_iter()
            .map(String::from)
            .collect();
        }
        let dir_sel = dir_opts.iter().position(|d| d == direction).unwrap_or(0);

        let mut dest_opts = catalog.rooms.clone();
        if !dest.is_empty() && !dest_opts.iter().any(|r| r == &dest) {
            dest_opts.insert(0, dest.clone());
        }
        let dest_sel = dest_opts.iter().position(|r| r == &dest).unwrap_or(0);
        let dest_labels = catalog.labels_for_field("dest", "exits", &dest_opts);

        let mut key_opts: Vec<String> = vec![String::new()];
        for k in &catalog.key_items {
            if !key_opts.contains(k) {
                key_opts.push(k.clone());
            }
        }
        for item in &catalog.items {
            if !key_opts.contains(item) {
                key_opts.push(item.clone());
            }
        }
        if !key_id.is_empty() && !key_opts.contains(&key_id) {
            key_opts.insert(1, key_id.clone());
        }
        let key_sel = key_opts.iter().position(|k| k == &key_id).unwrap_or(0);
        let key_labels = catalog.labels_for_field("key_id", "exits", &key_opts);

        let fields = vec![
            RecordField::new(
                "direction",
                "Direction",
                RecordFieldValue::Select {
                    options: dir_opts,
                    selected: dir_sel,
                },
            ),
            RecordField::new(
                "dest",
                "Destination",
                RecordFieldValue::Select {
                    options: dest_opts,
                    selected: dest_sel,
                },
            ),
            RecordField::number("distance", "Distance (1-10)", distance.to_string()),
            RecordField::new("door", "Has Door", RecordFieldValue::Bool(door)),
            RecordField::new("closed", "Starts Closed", RecordFieldValue::Bool(closed)),
            RecordField::new("locked", "Starts Locked", RecordFieldValue::Bool(locked)),
            RecordField::new(
                "key_id",
                "Key Item",
                RecordFieldValue::Select {
                    options: key_opts,
                    selected: key_sel,
                },
            ),
            RecordField::new("hidden", "Hidden Exit", RecordFieldValue::Bool(hidden)),
        ];

        let mut modal = Self::from_fields(
            title,
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save Exit", ButtonVariant::Default),
            ],
        );
        modal.array_path = "exits".to_string();
        if !dest_labels.is_empty() {
            modal.select_labels.insert("dest".to_string(), dest_labels);
        }
        if !key_labels.is_empty() {
            modal.select_labels.insert("key_id".to_string(), key_labels);
        }
        modal
    }

    /// Exports an exit modal back into `(direction, ExitTemplate)`.
    pub fn to_exit_template(&self) -> (String, oxide_core::templates::ExitTemplate) {
        use oxide_core::templates::ExitTemplate;

        let mut direction = String::new();
        let mut dest = String::new();
        let mut distance: Option<u8> = None;
        let mut door = false;
        let mut closed = false;
        let mut locked = false;
        let mut key_id: Option<String> = None;
        let mut hidden = false;

        for field in &self.fields {
            match field.key.as_str() {
                "direction" => {
                    if let RecordFieldValue::Select { options, selected } = &field.value {
                        direction = options.get(*selected).cloned().unwrap_or_default();
                    }
                }
                "dest" => {
                    if let RecordFieldValue::Select { options, selected } = &field.value {
                        dest = options.get(*selected).cloned().unwrap_or_default();
                    }
                }
                "distance" => {
                    if let RecordFieldValue::Number(input) = &field.value
                        && let Ok(n) = input.text.trim().parse::<u8>()
                    {
                        let clamped = n.clamp(1, 10);
                        if clamped > 1 {
                            distance = Some(clamped);
                        }
                    }
                }
                "door" => {
                    if let RecordFieldValue::Bool(b) = &field.value {
                        door = *b;
                    }
                }
                "closed" => {
                    if let RecordFieldValue::Bool(b) = &field.value {
                        closed = *b;
                    }
                }
                "locked" => {
                    if let RecordFieldValue::Bool(b) = &field.value {
                        locked = *b;
                    }
                }
                "key_id" => {
                    if let RecordFieldValue::Select { options, selected } = &field.value {
                        let val = options.get(*selected).cloned().unwrap_or_default();
                        if !val.trim().is_empty() {
                            key_id = Some(val.trim().to_string());
                        }
                    }
                }
                "hidden" => {
                    if let RecordFieldValue::Bool(b) = &field.value {
                        hidden = *b;
                    }
                }
                _ => {}
            }
        }

        // If a builder marks closed or locked, ensure it is also flagged as a door.
        if closed || locked || key_id.is_some() {
            door = true;
        }

        let tpl =
            if !door && !closed && !locked && key_id.is_none() && !hidden && distance.is_none() {
                ExitTemplate::Simple(dest)
            } else {
                ExitTemplate::Detailed {
                    dest,
                    door,
                    closed,
                    locked,
                    key_id,
                    distance,
                    hidden,
                }
            };
        (direction, tpl)
    }

    fn build_select_dropdown(&self, f_idx: usize, anchor: Rect) -> Option<DropdownList> {
        let field = self.fields.get(f_idx)?;
        let RecordFieldValue::Select { options, selected } = &field.value else {
            return None;
        };
        if options.is_empty() {
            return None;
        }
        let mut dd = DropdownList::new(options.clone(), *selected, anchor);
        if let Some(labels) = self.select_labels.get(&field.key) {
            dd = dd.with_labels(labels.clone());
        } else if matches!(
            field.key.as_str(),
            "room"
                | "dest"
                | "item"
                | "item_template_id"
                | "key_id"
                | "mob"
                | "npc"
                | "cast"
                | "faction_id"
                | "template_id"
                | "id"
        ) {
            dd = dd.with_searchable(true);
        }
        Some(dd)
    }

    /// Construct a RecordModal dedicated to editing a single freeform tag/string list.
    pub fn for_tag_list(
        title: impl Into<String>,
        key: impl Into<String>,
        label: impl Into<String>,
        tags: Vec<String>,
    ) -> Self {
        let field = RecordField::new(
            key,
            label,
            RecordFieldValue::TagList {
                tags,
                selected: 0,
                input: TextInput::new()
                    .with_placeholder("Add tags (comma-separated, Enter to add)..."),
                allow_duplicates: false,
            },
        );
        Self::from_fields(
            title,
            vec![field],
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ],
        )
    }

    /// Construct a RecordModal dedicated to editing an ordered string list where duplicates
    /// are preserved (e.g. circuit patrol routes).
    pub fn for_ordered_list(
        title: impl Into<String>,
        key: impl Into<String>,
        label: impl Into<String>,
        items: Vec<String>,
        placeholder: impl Into<String>,
    ) -> Self {
        let field = RecordField::new(
            key,
            label,
            RecordFieldValue::TagList {
                tags: items,
                selected: 0,
                input: TextInput::new().with_placeholder(placeholder),
                allow_duplicates: true,
            },
        );
        Self::from_fields(
            title,
            vec![field],
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ],
        )
    }

    /// Constructs a RecordModal by dynamically introspecting any TOML table.
    pub fn from_toml_table(
        title: impl Into<String>,
        table: &toml::map::Map<String, Value>,
        catalog: &CatalogContext,
    ) -> Self {
        Self::from_toml_table_for_array(title, "", table, catalog)
    }

    /// Constructs a RecordModal by introspecting a TOML record in the context of `array_path`,
    /// populating enum and catalog `Select` fields automatically where options are known.
    pub fn from_toml_table_for_array(
        title: impl Into<String>,
        array_path: &str,
        table: &toml::map::Map<String, Value>,
        catalog: &CatalogContext,
    ) -> Self {
        let mut fields = Vec::new();
        let mut preserved_fields = Vec::new();

        for (key, val) in table {
            let label = humanize_key(key);
            match val {
                Value::String(s) => {
                    if let Some(opts) = select_options_for_field(array_path, key, s, catalog) {
                        let sel = opts.iter().position(|o| o == s).unwrap_or(0);
                        fields.push(RecordField::new(
                            key,
                            label,
                            RecordFieldValue::Select {
                                options: opts,
                                selected: sel,
                            },
                        ));
                    } else {
                        fields.push(RecordField::text(key, label, s));
                    }
                }
                Value::Integer(i) => fields.push(RecordField::number(key, label, i.to_string())),
                Value::Float(f) => fields.push(RecordField::number(key, label, f.to_string())),
                Value::Boolean(b) => {
                    fields.push(RecordField::new(key, label, RecordFieldValue::Bool(*b)));
                }
                Value::Array(arr) => {
                    // Preserve arrays containing nested tables/non-strings (e.g. SetDef.bonuses
                    // conditions & effects) so saving a record never wipes them.
                    let has_non_string = arr.iter().any(|v| !v.is_str());
                    if !arr.is_empty() && has_non_string {
                        preserved_fields.push((key.clone(), val.clone()));
                        continue;
                    }
                    let clean = key.trim();
                    let string_items: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect();
                    let selected_set: HashSet<String> = string_items.iter().cloned().collect();

                    if clean == "allowed_classes" && !catalog.classes.is_empty() {
                        fields.push(RecordField::new(
                            key,
                            label,
                            RecordFieldValue::MultiSelect {
                                options: catalog.classes.clone(),
                                selected: selected_set,
                                cursor: 0,
                            },
                        ));
                    } else if clean == "allowed_races" && !catalog.races.is_empty() {
                        fields.push(RecordField::new(
                            key,
                            label,
                            RecordFieldValue::MultiSelect {
                                options: catalog.races.clone(),
                                selected: selected_set,
                                cursor: 0,
                            },
                        ));
                    } else if clean == "allowed_alignments" && !catalog.alignments.is_empty() {
                        fields.push(RecordField::new(
                            key,
                            label,
                            RecordFieldValue::MultiSelect {
                                options: catalog.alignments.clone(),
                                selected: selected_set,
                                cursor: 0,
                            },
                        ));
                    } else {
                        fields.push(RecordField::new(
                            key,
                            label,
                            RecordFieldValue::TagList {
                                tags: string_items,
                                selected: 0,
                                input: TextInput::new().with_placeholder(
                                    "Add tags (comma-separated, Enter to add)...",
                                ),
                                allow_duplicates: false,
                            },
                        ));
                    }
                }
                Value::Table(sub_table) => {
                    // Flatten sub-table scalars (e.g. min, max in count)
                    let mut had_complex = false;
                    for (sub_k, sub_v) in sub_table {
                        let composite_key = format!("{key}.{sub_k}");
                        let composite_label = format!("{label} {}", humanize_key(sub_k));
                        match sub_v {
                            Value::String(s) => {
                                fields.push(RecordField::text(composite_key, composite_label, s));
                            }
                            Value::Integer(i) => fields.push(RecordField::number(
                                composite_key,
                                composite_label,
                                i.to_string(),
                            )),
                            Value::Float(f) => fields.push(RecordField::number(
                                composite_key,
                                composite_label,
                                f.to_string(),
                            )),
                            Value::Boolean(b) => fields.push(RecordField::new(
                                composite_key,
                                composite_label,
                                RecordFieldValue::Bool(*b),
                            )),
                            _ => {
                                had_complex = true;
                            }
                        }
                    }
                    if had_complex {
                        preserved_fields.push((key.clone(), val.clone()));
                    }
                }
                _ => {
                    preserved_fields.push((key.clone(), val.clone()));
                }
            }
        }

        let mut modal = Self::from_fields(
            title,
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ],
        );
        modal.preserved_fields = preserved_fields;
        modal.array_path = array_path.to_string();
        for field in &modal.fields {
            if let RecordFieldValue::Select { options, .. } = &field.value {
                let labels = catalog.labels_for_field(&field.key, array_path, options);
                if !labels.is_empty() {
                    modal.select_labels.insert(field.key.clone(), labels);
                }
            }
        }
        modal
    }

    /// Exports modified values back into a TOML Table.
    pub fn to_toml_table(&self) -> toml::map::Map<String, Value> {
        let mut map = toml::map::Map::new();

        for (k, v) in &self.preserved_fields {
            map.insert(k.clone(), v.clone());
        }

        for field in &self.fields {
            if let Some((parent_k, child_k)) = field.key.split_once('.') {
                let parent = map
                    .entry(parent_k.to_string())
                    .or_insert_with(|| Value::Table(toml::map::Map::new()));
                if let Value::Table(sub_map) = parent {
                    sub_map.insert(child_k.to_string(), field_value_to_toml(&field.value));
                }
            } else {
                map.insert(field.key.clone(), field_value_to_toml(&field.value));
            }
        }

        map
    }

    fn field_height(&self, field: &RecordField, inner_w: u16) -> u16 {
        match &field.value {
            RecordFieldValue::Text(_)
            | RecordFieldValue::Number(_)
            | RecordFieldValue::Bool(_)
            | RecordFieldValue::Select { .. } => 2,
            RecordFieldValue::MultiSelect { options, .. } => {
                let mut rows = 1u16;
                let mut x = 2u16;
                for opt in options {
                    let chip_w = Chip::new(opt).checked(false).width();
                    if x + chip_w > inner_w {
                        rows += 1;
                        x = 2;
                    }
                    x += chip_w + 1;
                }
                rows + 2
            }
            RecordFieldValue::TagList { tags, .. } => {
                let mut rows = 1u16;
                let mut x = 2u16;
                for tag in tags {
                    let tag_w = Chip::new(tag).removable(true).width();
                    if x + tag_w > inner_w {
                        rows += 1;
                        x = 2;
                    }
                    x += tag_w + 1;
                }
                rows + 3
            }
        }
    }

    fn flush_all_tag_inputs(&mut self) {
        for field in &mut self.fields {
            if let RecordFieldValue::TagList {
                tags,
                selected,
                input,
                allow_duplicates,
            } = &mut field.value
            {
                commit_pending_tags(input, tags, selected, *allow_duplicates);
            }
        }
    }

    /// Renders the record modal shell and all field controls.
    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let desired_w = 76u16;
        let est_inner_w = desired_w
            .min(area.width.saturating_sub(4))
            .saturating_sub(5)
            .max(12);
        let total_fields_h: u16 = self
            .fields
            .iter()
            .map(|f| self.field_height(f, est_inner_w))
            .sum();
        let approx_h = (total_fields_h + 6).clamp(12, 30);
        self.modal.buttons_focused = self.focused_index >= self.fields.len();

        let underlying_mouse = if self.open_select.is_some() {
            None
        } else {
            mouse_pos
        };
        let layout = self
            .modal
            .render_shell(area, buf, underlying_mouse, desired_w, approx_h);
        self.field_rects.clear();
        self.chip_rects.clear();
        self.tag_input_rects.clear();
        self.select_rects.clear();

        let content_h = layout.content_area.height as usize;
        let inner_x = layout.content_area.x + 1;
        let inner_w = layout.content_area.width.saturating_sub(3); // reserve 1 col for scrollbar
        if inner_w < 8 || content_h == 0 {
            return;
        }

        // Compute virtual row offsets for each field and ensure focused field stays visible.
        let mut field_starts = Vec::with_capacity(self.fields.len());
        let mut total_vrows = 0usize;
        for f in &self.fields {
            field_starts.push(total_vrows);
            total_vrows += self.field_height(f, inner_w) as usize;
        }
        self.content_height_cached = total_vrows;

        if self.follow_focus && self.focused_index < self.fields.len() {
            let f_start = field_starts[self.focused_index];
            let f_end =
                f_start + self.field_height(&self.fields[self.focused_index], inner_w) as usize;
            if f_start < self.scroll_offset {
                self.scroll_offset = f_start;
            } else if f_end > self.scroll_offset + content_h {
                self.scroll_offset = f_end.saturating_sub(content_h);
            }
        }
        let max_scroll = total_vrows.saturating_sub(content_h);
        if self.scroll_offset > max_scroll {
            self.scroll_offset = max_scroll;
        }

        // Helper mapping virtual row `vy` to screen row `Some(sy)` if inside `layout.content_area`.
        let to_screen_y = |vy: usize| -> Option<u16> {
            if vy < self.scroll_offset {
                return None;
            }
            let rel = vy - self.scroll_offset;
            if rel >= content_h {
                None
            } else {
                Some(layout.content_area.y + rel as u16)
            }
        };

        for (f_idx, field) in self.fields.iter_mut().enumerate() {
            let mut vy = field_starts[f_idx];
            let is_focused = self.focused_index == f_idx;
            let is_bool = matches!(field.value, RecordFieldValue::Bool(_));

            if let Some(sy) = to_screen_y(vy) {
                self.field_rects
                    .push((f_idx, Rect::new(inner_x, sy, inner_w, 1)));

                let indicator = if is_focused { "▸ " } else { "  " };
                let ind_style = if is_focused {
                    Style::default()
                        .fg(theme::PRIMARY)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme::FG_MUTED)
                };
                buf.set_string(inner_x, sy, indicator, ind_style);

                if !is_bool {
                    let label_str: String = format!("{}:", field.label).chars().take(18).collect();
                    let label_style = if is_focused {
                        Style::default()
                            .fg(theme::PRIMARY)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::FG_BRIGHT)
                    };
                    buf.set_string(inner_x + 2, sy, &label_str, label_style);
                }
            }

            let input_x = inner_x + 20.min(inner_w.saturating_sub(6));
            let input_w = inner_w.saturating_sub(input_x - inner_x);

            match &mut field.value {
                RecordFieldValue::Text(input) | RecordFieldValue::Number(input) => {
                    if let Some(sy) = to_screen_y(vy) {
                        let box_w = input_w.min(46);
                        let style = if is_focused {
                            theme::edit_cell()
                        } else {
                            Style::default().fg(theme::FG).bg(theme::PANEL)
                        };
                        let ph_style = Style::default().fg(theme::FG_MUTED).bg(if is_focused {
                            theme::BG_DARK
                        } else {
                            theme::PANEL
                        });
                        if box_w >= 3 {
                            input.render(
                                buf,
                                Rect::new(input_x, sy, box_w, 1),
                                is_focused,
                                style,
                                ph_style,
                            );
                        }
                    }
                }
                RecordFieldValue::Bool(b) => {
                    if let Some(sy) = to_screen_y(vy) {
                        let hovered = underlying_mouse.is_some_and(|(c, r)| {
                            r == sy && c >= inner_x + 2 && c < inner_x + inner_w
                        });
                        Checkbox::new(&field.label, *b)
                            .focused(is_focused)
                            .hovered(hovered)
                            .render(buf, inner_x + 2, sy, inner_w.saturating_sub(2));
                    }
                }
                RecordFieldValue::Select { options, selected } => {
                    if let Some(sy) = to_screen_y(vy) {
                        let current = options
                            .get(*selected)
                            .map(|s| s.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or("(unset)");
                        let style = if is_focused {
                            theme::selected_row()
                        } else if current == "(unset)" {
                            Style::default().fg(theme::FG_MUTED).bg(theme::PANEL)
                        } else {
                            Style::default().fg(theme::FG).bg(theme::PANEL)
                        };
                        let label = format!(" {current}  ▾ ");
                        buf.set_stringn(input_x, sy, &label, input_w as usize, style);
                        let label_w = (label.chars().count() as u16).min(input_w);
                        self.select_rects
                            .push((f_idx, Rect::new(input_x, sy, label_w.max(6), 1)));
                        if is_focused && input_w > label_w + 18 {
                            buf.set_stringn(
                                input_x + label_w + 2,
                                sy,
                                "Space/Enter: list",
                                input_w.saturating_sub(label_w + 2) as usize,
                                Style::default().fg(theme::FG_MUTED),
                            );
                        }
                    }
                }
                RecordFieldValue::MultiSelect {
                    options,
                    selected,
                    cursor,
                } => {
                    vy += 1;
                    let mut chip_x = inner_x + 2;
                    for (opt_idx, opt) in options.iter().enumerate() {
                        let is_checked = selected.contains(opt);
                        let is_chip_active = is_focused && *cursor == opt_idx;
                        let chip = Chip::new(opt).checked(is_checked).active(is_chip_active);
                        let chip_w = chip.width();

                        if chip_x + chip_w > inner_x + inner_w {
                            vy += 1;
                            chip_x = inner_x + 2;
                        }

                        if let Some(sy) = to_screen_y(vy) {
                            let rect = chip.render(buf, chip_x, sy);
                            self.chip_rects.push((f_idx, opt_idx, rect));
                        }
                        chip_x += chip_w + 1;
                    }
                }
                RecordFieldValue::TagList {
                    tags,
                    selected,
                    input,
                    ..
                } => {
                    vy += 1;
                    if let Some(sy) = to_screen_y(vy) {
                        let box_w = inner_w.saturating_sub(4);
                        if box_w >= 4 {
                            let input_rect = Rect::new(inner_x + 2, sy, box_w, 1);
                            input.render(
                                buf,
                                input_rect,
                                is_focused,
                                theme::edit_cell(),
                                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
                            );
                            self.tag_input_rects.push((f_idx, input_rect));
                        }
                    }

                    vy += 1;
                    if tags.is_empty() {
                        if let Some(sy) = to_screen_y(vy) {
                            buf.set_string(
                                inner_x + 2,
                                sy,
                                "(no tags yet)",
                                Style::default().fg(theme::FG_MUTED),
                            );
                        }
                    } else {
                        let mut tag_x = inner_x + 2;
                        for (t_idx, tag) in tags.iter().enumerate() {
                            let is_tag_active =
                                is_focused && input.text.is_empty() && *selected == t_idx;
                            let chip = Chip::new(tag).removable(true).active(is_tag_active);
                            let tag_w = chip.width();
                            if tag_x + tag_w > inner_x + inner_w {
                                vy += 1;
                                tag_x = inner_x + 2;
                            }
                            if let Some(sy) = to_screen_y(vy) {
                                let rect = chip.render(buf, tag_x, sy);
                                self.chip_rects.push((f_idx, t_idx, rect));
                            }
                            tag_x += tag_w + 1;
                        }
                    }
                }
            }
        }

        if total_vrows > content_h {
            let mut scroll = ScrollState::new();
            scroll.total_lines = total_vrows;
            scroll.visible_lines = content_h;
            scroll.offset = self.scroll_offset;
            let sb_area = Rect::new(
                layout.content_area.x + layout.content_area.width.saturating_sub(1),
                layout.content_area.y,
                1,
                layout.content_area.height,
            );
            (&scroll).render(sb_area, buf);
        }

        if let Some((_, ref mut dd)) = self.open_select {
            dd.render(area, buf, mouse_pos);
        }
    }

    /// Dispatches key event. Returns `Some(true)` if Save was confirmed, `Some(false)` if Cancelled.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<bool> {
        if let Some((f_idx, mut dd)) = self.open_select.take() {
            match dd.handle_key(key) {
                DropdownAction::Selected(idx) => {
                    if let Some(field) = self.fields.get_mut(f_idx)
                        && let RecordFieldValue::Select { selected, .. } = &mut field.value
                    {
                        *selected = idx;
                    }
                }
                DropdownAction::Dismiss => {}
                DropdownAction::Handled => {
                    self.open_select = Some((f_idx, dd));
                }
            }
            return None;
        }

        let is_button_focused = self.focused_index >= self.fields.len();

        // Global Ctrl+S or Ctrl+Enter always commits the modal cleanly.
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter)
        {
            self.flush_all_tag_inputs();
            return Some(true);
        }

        if is_button_focused {
            let btn_len = self.modal.buttons.len();
            match key.code {
                KeyCode::Tab => {
                    if btn_len > 1 && self.modal.selected_button + 1 < btn_len {
                        self.modal.selected_button += 1;
                    } else if !self.fields.is_empty() {
                        self.focused_index = 0;
                    }
                    return None;
                }
                KeyCode::BackTab => {
                    if self.modal.selected_button > 0 {
                        self.modal.selected_button -= 1;
                    } else if !self.fields.is_empty() {
                        self.focused_index = self.fields.len() - 1;
                    }
                    return None;
                }
                KeyCode::Up if !self.fields.is_empty() => {
                    self.focused_index = self.fields.len() - 1;
                    return None;
                }
                KeyCode::Down if !self.fields.is_empty() => {
                    self.focused_index = 0;
                    return None;
                }
                _ => {}
            }

            return match self.modal.handle_button_key(key) {
                ModalKeyAction::ButtonClicked(idx) => {
                    let confirm_idx = self.modal.buttons.len().saturating_sub(1);
                    if idx == confirm_idx && idx != self.modal.safe_button_index() {
                        self.flush_all_tag_inputs();
                        Some(true)
                    } else {
                        Some(false)
                    }
                }
                ModalKeyAction::Dismiss => Some(false),
                ModalKeyAction::Handled | ModalKeyAction::Ignored => None,
            };
        }

        // Permanent TagList input captures typing directly while allowing Tab/Up/Down navigation.
        if let Some(field) = self.fields.get_mut(self.focused_index)
            && let RecordFieldValue::TagList {
                tags,
                selected,
                input,
                allow_duplicates,
            } = &mut field.value
        {
            match key.code {
                KeyCode::Esc => {
                    if !input.text.is_empty() {
                        input.clear();
                        return None;
                    }
                    return Some(false);
                }
                KeyCode::Enter => {
                    if commit_pending_tags(input, tags, selected, *allow_duplicates) {
                        return None;
                    }
                    self.flush_all_tag_inputs();
                    return Some(true);
                }
                KeyCode::Backspace if input.text.is_empty() && !tags.is_empty() => {
                    let idx = (*selected).min(tags.len() - 1);
                    tags.remove(idx);
                    if *selected >= tags.len() && !tags.is_empty() {
                        *selected = tags.len() - 1;
                    }
                    return None;
                }
                KeyCode::Tab
                | KeyCode::BackTab
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Left
                | KeyCode::Right => {}
                _ => {
                    input.handle_key(key);
                    return None;
                }
            }
        }

        match key.code {
            KeyCode::Esc => Some(false),
            KeyCode::Tab | KeyCode::Down => {
                self.follow_focus = true;
                if self.focused_index < self.fields.len() {
                    self.focused_index += 1;
                    if self.focused_index == self.fields.len() {
                        self.modal.selected_button = 0;
                    }
                }
                None
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.follow_focus = true;
                if self.focused_index > 0 {
                    self.focused_index -= 1;
                }
                None
            }
            KeyCode::Enter => {
                if matches!(
                    self.fields.get(self.focused_index).map(|f| &f.value),
                    Some(RecordFieldValue::Select { .. })
                ) {
                    let anchor = self
                        .select_rects
                        .iter()
                        .find(|(idx, _)| *idx == self.focused_index)
                        .map(|(_, r)| *r)
                        .unwrap_or_else(|| Rect::new(24, 8, 20, 1));
                    if let Some(dd) = self.build_select_dropdown(self.focused_index, anchor) {
                        self.open_select = Some((self.focused_index, dd));
                        return None;
                    }
                }
                self.flush_all_tag_inputs();
                Some(true)
            }
            KeyCode::Char(' ') => {
                if let Some(field_kind) =
                    self.fields.get(self.focused_index).map(|f| match &f.value {
                        RecordFieldValue::Bool(_) => 0,
                        RecordFieldValue::Select { .. } => 1,
                        RecordFieldValue::MultiSelect { .. } => 2,
                        _ => 3,
                    })
                {
                    match field_kind {
                        0 => {
                            if let Some(field) = self.fields.get_mut(self.focused_index)
                                && let RecordFieldValue::Bool(b) = &mut field.value
                            {
                                *b = !*b;
                            }
                        }
                        1 => {
                            let anchor = self
                                .select_rects
                                .iter()
                                .find(|(idx, _)| *idx == self.focused_index)
                                .map(|(_, r)| *r)
                                .unwrap_or_else(|| Rect::new(24, 8, 20, 1));
                            if let Some(dd) = self.build_select_dropdown(self.focused_index, anchor)
                            {
                                self.open_select = Some((self.focused_index, dd));
                            }
                        }
                        2 => {
                            if let Some(field) = self.fields.get_mut(self.focused_index)
                                && let RecordFieldValue::MultiSelect {
                                    options,
                                    selected,
                                    cursor,
                                } = &mut field.value
                                && let Some(opt) = options.get(*cursor)
                            {
                                if selected.contains(opt) {
                                    selected.remove(opt);
                                } else {
                                    selected.insert(opt.clone());
                                }
                            }
                        }
                        _ => {
                            if let Some(field) = self.fields.get_mut(self.focused_index)
                                && let RecordFieldValue::Text(input)
                                | RecordFieldValue::Number(input)
                                | RecordFieldValue::TagList { input, .. } = &mut field.value
                            {
                                input.handle_key(key);
                            }
                        }
                    }
                }
                None
            }
            KeyCode::Left
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(field) = self.fields.get_mut(self.focused_index) {
                    match &mut field.value {
                        RecordFieldValue::Text(input) | RecordFieldValue::Number(input) => {
                            input.handle_key(key);
                        }
                        RecordFieldValue::Select { options, selected } => {
                            if !options.is_empty() {
                                *selected = (*selected + options.len() - 1) % options.len();
                            }
                        }
                        RecordFieldValue::MultiSelect { cursor, .. } => {
                            *cursor = cursor.saturating_sub(1);
                        }
                        RecordFieldValue::TagList { selected, .. } => {
                            *selected = selected.saturating_sub(1);
                        }
                        RecordFieldValue::Bool(_) => {}
                    }
                }
                None
            }
            KeyCode::Right
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(field) = self.fields.get_mut(self.focused_index) {
                    match &mut field.value {
                        RecordFieldValue::Text(input) | RecordFieldValue::Number(input) => {
                            input.handle_key(key);
                        }
                        RecordFieldValue::Select { options, selected } if !options.is_empty() => {
                            *selected = (*selected + 1) % options.len();
                        }
                        RecordFieldValue::MultiSelect {
                            options, cursor, ..
                        } if *cursor + 1 < options.len() => {
                            *cursor += 1;
                        }
                        RecordFieldValue::TagList { tags, selected, .. }
                            if *selected + 1 < tags.len() =>
                        {
                            *selected += 1;
                        }
                        _ => {}
                    }
                }
                None
            }
            _ => {
                if let Some(field) = self.fields.get_mut(self.focused_index) {
                    match &mut field.value {
                        RecordFieldValue::Text(input) | RecordFieldValue::Number(input) => {
                            input.handle_key(key);
                        }
                        RecordFieldValue::Select { options, selected } => {
                            if let KeyCode::Char(c) = key.code
                                && !key
                                    .modifiers
                                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                                && !options.is_empty()
                            {
                                let lc = c.to_ascii_lowercase();
                                let n = options.len();
                                for step in 1..=n {
                                    let idx = (*selected + step) % n;
                                    if options[idx].to_ascii_lowercase().starts_with(lc) {
                                        *selected = idx;
                                        break;
                                    }
                                }
                            }
                        }
                        RecordFieldValue::TagList { .. }
                        | RecordFieldValue::Bool(_)
                        | RecordFieldValue::MultiSelect { .. } => {}
                    }
                }
                None
            }
        }
    }

    /// Handles mouse clicks inside the record modal.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<bool> {
        if let Some((f_idx, mut dd)) = self.open_select.take() {
            match dd.handle_mouse(mouse) {
                DropdownAction::Selected(idx) => {
                    if let Some(field) = self.fields.get_mut(f_idx)
                        && let RecordFieldValue::Select { selected, .. } = &mut field.value
                    {
                        *selected = idx;
                    }
                }
                DropdownAction::Dismiss => {}
                DropdownAction::Handled => {
                    self.open_select = Some((f_idx, dd));
                }
            }
            return None;
        }

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.follow_focus = false;
                self.scroll_offset = self.scroll_offset.saturating_sub(2);
                return None;
            }
            MouseEventKind::ScrollDown => {
                self.follow_focus = false;
                let max_scroll = self.content_height_cached.saturating_sub(4);
                self.scroll_offset = (self.scroll_offset + 2).min(max_scroll);
                return None;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return None,
        }

        let (col, row) = (mouse.column, mouse.row);

        // 1. Check button row click
        if let Some(btn_idx) = self.modal.handle_mouse_click(mouse) {
            let confirm_idx = self.modal.buttons.len().saturating_sub(1);
            return if btn_idx == confirm_idx && btn_idx != self.modal.safe_button_index() {
                self.flush_all_tag_inputs();
                Some(true)
            } else {
                Some(false)
            };
        }

        // 2. Check permanent TagList input box click
        for &(f_idx, rect) in &self.tag_input_rects {
            if col >= rect.x && col < rect.x + rect.width && row == rect.y {
                self.focused_index = f_idx;
                return None;
            }
        }

        // 3. Check MultiSelect / TagList chip clicks
        for &(f_idx, opt_idx, rect) in &self.chip_rects {
            if col >= rect.x && col < rect.x + rect.width && row == rect.y {
                self.focused_index = f_idx;
                if let Some(field) = self.fields.get_mut(f_idx) {
                    match &mut field.value {
                        RecordFieldValue::MultiSelect {
                            options,
                            selected,
                            cursor,
                        } => {
                            *cursor = opt_idx;
                            if let Some(opt) = options.get(opt_idx) {
                                if selected.contains(opt) {
                                    selected.remove(opt);
                                } else {
                                    selected.insert(opt.clone());
                                }
                            }
                        }
                        RecordFieldValue::TagList { tags, selected, .. } => {
                            // Clicking on the trailing `✕` region removes the tag; clicking body selects it.
                            if col + 3 >= rect.x + rect.width && opt_idx < tags.len() {
                                tags.remove(opt_idx);
                                if *selected >= tags.len() && !tags.is_empty() {
                                    *selected = tags.len() - 1;
                                }
                            } else {
                                *selected = opt_idx;
                            }
                        }
                        _ => {}
                    }
                }
                return None;
            }
        }

        // 4. Check field click
        for &(f_idx, rect) in &self.field_rects {
            if col >= rect.x && col < rect.x + rect.width && (row == rect.y || row == rect.y + 1) {
                self.focused_index = f_idx;
                let is_bool = matches!(
                    self.fields.get(f_idx).map(|f| &f.value),
                    Some(RecordFieldValue::Bool(_))
                );
                let is_select = matches!(
                    self.fields.get(f_idx).map(|f| &f.value),
                    Some(RecordFieldValue::Select { .. })
                );
                if is_bool {
                    if let Some(field) = self.fields.get_mut(f_idx)
                        && let RecordFieldValue::Bool(b) = &mut field.value
                    {
                        *b = !*b;
                    }
                } else if is_select {
                    let anchor = self
                        .select_rects
                        .iter()
                        .find(|(idx, _)| *idx == f_idx)
                        .map(|(_, r)| *r)
                        .unwrap_or(rect);
                    if let Some(dd) = self.build_select_dropdown(f_idx, anchor) {
                        self.open_select = Some((f_idx, dd));
                    }
                }
                return None;
            }
        }

        None
    }
}

fn commit_pending_tags(
    input: &mut TextInput,
    tags: &mut Vec<String>,
    selected: &mut usize,
    allow_duplicates: bool,
) -> bool {
    if input.text.trim().is_empty() {
        return false;
    }
    for raw in input.text.split(',') {
        let tag = raw.trim().to_string();
        if !tag.is_empty() && (allow_duplicates || !tags.contains(&tag)) {
            tags.push(tag);
            *selected = tags.len().saturating_sub(1);
        }
    }
    input.clear();
    true
}

fn select_options_for_field(
    array_path: &str,
    key: &str,
    current: &str,
    catalog: &CatalogContext,
) -> Option<Vec<String>> {
    let clean = key.trim();
    let arr = array_path.trim();
    let mut opts = match clean {
        "event" => vec![
            "ai",
            "say",
            "on_hit",
            "on_equip",
            "on_unequip",
            "on_use",
            "on_tick",
            "on_kill",
            "on_death",
            "on_damage",
            "on_spawn",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        "cast" => catalog.skills.clone(),
        "target" => vec!["target", "self", "room", "attacker"]
            .into_iter()
            .map(String::from)
            .collect(),
        "stat" => oxide_core::templates::VALID_STAT_NAMES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        "slot" => oxide_core::components::item::EquipmentSlot::all()
            .iter()
            .map(|s| s.as_str().to_string())
            .collect(),
        "type" if arr == "objectives" => vec!["Kill", "Gather", "Deliver", "Explore", "Talk"]
            .into_iter()
            .map(String::from)
            .collect(),
        "room" if arr == "spawns" && !catalog.rooms.is_empty() => {
            // Area spawns validate against bare room_id within the area.
            let mut bare: Vec<String> = catalog
                .rooms
                .iter()
                .map(|rk| {
                    rk.split_once(':')
                        .map(|(_, r)| r.to_string())
                        .unwrap_or_else(|| rk.clone())
                })
                .collect();
            bare.sort();
            bare.dedup();
            bare
        }
        "room" | "dest" if !catalog.rooms.is_empty() => catalog.rooms.clone(),
        "item" | "item_template_id" if !catalog.items.is_empty() => catalog.items.clone(),
        "mob" | "npc" if !catalog.mobs.is_empty() => catalog.mobs.clone(),
        "faction_id" if !catalog.factions.is_empty() => catalog.factions.clone(),
        "id" if arr == "skills" && !catalog.skills.is_empty() => catalog.skills.clone(),
        "template_id" if arr == "content.mobs" && !catalog.mobs.is_empty() => catalog.mobs.clone(),
        "template_id"
            if matches!(arr, "content.items" | "equipment" | "materials")
                && !catalog.items.is_empty() =>
        {
            catalog.items.clone()
        }
        _ => return None,
    };

    if opts.is_empty() {
        return None;
    }
    if !current.is_empty() && !opts.iter().any(|o| o == current) {
        opts.insert(0, current.to_string());
    }
    Some(opts)
}

fn field_value_to_toml(val: &RecordFieldValue) -> Value {
    match val {
        RecordFieldValue::Text(input) => Value::String(input.text.clone()),
        RecordFieldValue::Number(input) => {
            let s = &input.text;
            if let Ok(i) = s.parse::<i64>() {
                Value::Integer(i)
            } else if let Ok(f) = s.parse::<f64>() {
                Value::Float(f)
            } else {
                Value::String(s.clone())
            }
        }
        RecordFieldValue::Bool(b) => Value::Boolean(*b),
        RecordFieldValue::Select { options, selected } => {
            Value::String(options.get(*selected).cloned().unwrap_or_default())
        }
        RecordFieldValue::MultiSelect { selected, .. } => {
            let mut sorted: Vec<Value> =
                selected.iter().map(|s| Value::String(s.clone())).collect();
            sorted.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            Value::Array(sorted)
        }
        RecordFieldValue::TagList { tags, .. } => {
            Value::Array(tags.iter().map(|s| Value::String(s.clone())).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_modal_from_and_to_toml_table() {
        let mut map = toml::map::Map::new();
        map.insert("item".to_string(), Value::String("copper_coin".to_string()));
        map.insert("chance".to_string(), Value::Integer(80));

        let catalog = CatalogContext::default();
        let modal = RecordModal::from_toml_table("Edit Loot", &map, &catalog);

        assert_eq!(modal.fields.len(), 2);
        assert!(
            modal
                .fields
                .iter()
                .any(|f| f.key == "item" && f.label == "Item")
        );
        assert!(
            modal
                .fields
                .iter()
                .any(|f| f.key == "chance" && f.label == "Chance")
        );

        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("item"),
            Some(&Value::String("copper_coin".to_string()))
        );
        assert_eq!(exported.get("chance"), Some(&Value::Integer(80)));
    }

    #[test]
    fn tab_cycles_through_buttons_and_back_to_fields() {
        let mut map = toml::map::Map::new();
        map.insert("id".to_string(), Value::String("goblin".to_string()));
        let mut modal = RecordModal::from_toml_table("Edit", &map, &CatalogContext::default());
        assert_eq!(modal.focused_index, 0);

        modal.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(modal.focused_index, 1); // button bar
        assert_eq!(modal.modal.selected_button, 0);

        modal.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(modal.modal.selected_button, 1);

        modal.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(modal.focused_index, 0); // wrapped back to fields

        modal.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert_eq!(modal.focused_index, 0);
    }

    #[test]
    fn tag_list_supports_add_and_remove() {
        let mut map = toml::map::Map::new();
        map.insert(
            "tags".to_string(),
            Value::Array(vec![Value::String("aggressive".to_string())]),
        );
        let mut modal = RecordModal::from_toml_table("Mob", &map, &CatalogContext::default());
        for ch in "undead, boss".chars() {
            modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert_eq!(
            modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );

        let table = modal.to_toml_table();
        assert_eq!(
            table.get("tags"),
            Some(&Value::Array(vec![
                Value::String("aggressive".to_string()),
                Value::String("undead".to_string()),
                Value::String("boss".to_string()),
            ]))
        );

        // Backspace on empty input removes selected tag ("boss")
        modal.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        let table2 = modal.to_toml_table();
        assert_eq!(
            table2.get("tags"),
            Some(&Value::Array(vec![
                Value::String("aggressive".to_string()),
                Value::String("undead".to_string()),
            ]))
        );
    }

    #[test]
    fn tag_list_flushes_pending_input_on_save() {
        let mut modal =
            RecordModal::for_tag_list("Edit Flags", "flags", "Flags", vec!["indoors".to_string()]);
        for ch in "safe, lit".chars() {
            modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        let res = modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
        assert_eq!(res, Some(true));
        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("flags"),
            Some(&Value::Array(vec![
                Value::String("indoors".to_string()),
                Value::String("safe".to_string()),
                Value::String("lit".to_string()),
            ]))
        );
    }

    #[test]
    fn select_field_cycles_and_exports_string() {
        let mut map = toml::map::Map::new();
        map.insert("event".to_string(), Value::String("on_hit".to_string()));
        map.insert("slot".to_string(), Value::String("main_hand".to_string()));
        let catalog = CatalogContext {
            mobs: vec!["goblin".to_string()],
            skills: vec!["bash".to_string()],
            factions: vec!["town_guard".to_string()],
            ..Default::default()
        };
        let mut modal =
            RecordModal::from_toml_table_for_array("Edit Trigger", "triggers", &map, &catalog);
        assert!(matches!(
            modal.fields[0].value,
            RecordFieldValue::Select { .. }
        ));
        modal.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("event"),
            Some(&Value::String("on_equip".to_string()))
        );
    }

    #[test]
    fn select_field_opens_dropdown_and_selects_option() {
        let modal_fields = vec![
            RecordField::new(
                "dir",
                "Direction",
                RecordFieldValue::Select {
                    options: vec!["north".into(), "northeast".into(), "south".into()],
                    selected: 0,
                },
            ),
            RecordField::new("two_way", "Two-Way Exit", RecordFieldValue::Bool(true)),
        ];
        let mut modal = RecordModal::from_fields(
            "Test",
            modal_fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ],
        );

        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        modal.render(Rect::new(0, 0, 80, 24), &mut buf, None);

        // Space opens dropdown list
        assert_eq!(
            modal.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)),
            None
        );
        assert!(modal.open_select.is_some());

        // Down + Enter picks "northeast" without closing the modal
        modal.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );
        assert!(modal.open_select.is_none());
        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("dir"),
            Some(&Value::String("northeast".to_string()))
        );
    }

    #[test]
    fn for_ordered_list_preserves_order_and_duplicates() {
        let mut modal = RecordModal::for_ordered_list(
            "Edit Patrol Route",
            "patrol_route",
            "Patrol Route",
            Vec::new(),
            "Add room IDs in patrol order (comma-separated, Enter to add)...",
        );
        for ch in "guard_post, town_square, market_stall, town_square, guard_post".chars() {
            modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("patrol_route"),
            Some(&Value::Array(vec![
                Value::String("guard_post".to_string()),
                Value::String("town_square".to_string()),
                Value::String("market_stall".to_string()),
                Value::String("town_square".to_string()),
                Value::String("guard_post".to_string()),
            ]))
        );
    }

    #[test]
    fn for_tag_list_creates_single_tag_field() {
        let mut modal =
            RecordModal::for_tag_list("Edit Flags", "flags", "Flags", vec!["indoors".to_string()]);
        for ch in "safe".chars() {
            modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let exported = modal.to_toml_table();
        assert_eq!(
            exported.get("flags"),
            Some(&Value::Array(vec![
                Value::String("indoors".to_string()),
                Value::String("safe".to_string()),
            ]))
        );
    }

    #[test]
    fn nested_table_arrays_are_preserved_on_roundtrip() {
        let raw = r#"
            min_pieces = 2
            [[conditions]]
            type = "equipped"
            [[effects]]
            stat = "strength"
            amount = 2
        "#;
        let table: toml::map::Map<String, Value> = toml::from_str(raw).unwrap();
        let modal = RecordModal::from_toml_table_for_array(
            "Edit Set Bonus",
            "bonuses",
            &table,
            &CatalogContext::default(),
        );
        let exported = modal.to_toml_table();
        assert_eq!(exported.get("min_pieces"), Some(&Value::Integer(2)));
        assert_eq!(
            exported
                .get("conditions")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
        assert_eq!(
            exported
                .get("effects")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
    }
}
