//! Generic record editor modal for modifying structured objects and arrays.
//!
//! Extends [`Modal`] to provide schema-driven input controls for any record
//! (e.g. Spawns, Loot Entries, Triggers, Portals, Equipment).

use std::collections::HashSet;

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::Widget,
};
use toml::Value;

use crate::components::modal::{Modal, ModalKeyAction};
use crate::components::{Button, InputFilter, ScrollState, TextInput};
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
        adding: bool,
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
    pub focused_index: usize, // 0..fields.len() for fields, fields.len() for button bar
    pub scroll_offset: usize,
    pub field_rects: Vec<(usize, Rect)>,
    pub chip_rects: Vec<(usize, usize, Rect)>, // (field_idx, option_or_tag_idx, rect)
    pub tag_add_rects: Vec<(usize, Rect)>,     // (field_idx, [+ Add] rect)
    content_height_cached: usize,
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
            .with_size(56, 84, 14, 30);
        Self {
            modal,
            fields,
            focused_index: 0,
            scroll_offset: 0,
            field_rects: Vec::new(),
            chip_rects: Vec::new(),
            tag_add_rects: Vec::new(),
            content_height_cached: 0,
        }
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
                input: TextInput::new().with_placeholder("new entry..."),
                adding: false,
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
                                input: TextInput::new().with_placeholder("new tag..."),
                                adding: false,
                            },
                        ));
                    }
                }
                Value::Table(sub_table) => {
                    // Flatten sub-table scalars (e.g. min, max in count)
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
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }

        Self::from_fields(
            title,
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ],
        )
    }

    /// Exports modified values back into a TOML Table.
    pub fn to_toml_table(&self) -> toml::map::Map<String, Value> {
        let mut map = toml::map::Map::new();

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
                    let chip_w = opt.chars().count() as u16 + 4;
                    if x + chip_w > inner_w {
                        rows += 1;
                        x = 2;
                    }
                    x += chip_w + 2;
                }
                rows + 2
            }
            RecordFieldValue::TagList { tags, adding, .. } => {
                let mut rows = 1u16;
                let mut x = 2u16;
                for tag in tags {
                    let tag_w = tag.chars().count() as u16 + 4;
                    if x + tag_w > inner_w {
                        rows += 1;
                        x = 2;
                    }
                    x += tag_w + 2;
                }
                if *adding {
                    rows += 1;
                }
                rows + 2
            }
        }
    }

    /// Renders the record modal shell and all field controls.
    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let approx_h = (self.fields.len() as u16 * 2 + 8).clamp(14, 30);
        let desired_w = 76u16;
        self.modal.buttons_focused = self.focused_index >= self.fields.len();

        let layout = self
            .modal
            .render_shell(area, buf, mouse_pos, desired_w, approx_h);
        self.field_rects.clear();
        self.chip_rects.clear();
        self.tag_add_rects.clear();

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

        if self.focused_index < self.fields.len() {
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
                        let (symbol, text) = if *b {
                            ("●", "True")
                        } else {
                            ("○", "False")
                        };
                        let chip_style = if is_focused {
                            theme::selected_row()
                        } else if *b {
                            Style::default().fg(theme::POSITIVE).bg(theme::PANEL)
                        } else {
                            Style::default().fg(theme::FG_MUTED).bg(theme::PANEL)
                        };
                        let label = format!(" [{symbol}] {text} ");
                        buf.set_string(input_x, sy, &label, chip_style);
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
                        let label_w = label.chars().count() as u16;
                        if is_focused && input_w > label_w + 14 {
                            buf.set_stringn(
                                input_x + label_w + 2,
                                sy,
                                "←/→/Space: cycle",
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
                        let check_mark = if is_checked { "✓ " } else { "  " };
                        let chip_text = format!(" {check_mark}{opt} ");
                        let chip_w = chip_text.chars().count() as u16;

                        if chip_x + chip_w > inner_x + inner_w {
                            vy += 1;
                            chip_x = inner_x + 2;
                        }

                        if let Some(sy) = to_screen_y(vy) {
                            let is_chip_active = is_focused && *cursor == opt_idx;
                            let chip_style = if is_chip_active {
                                Style::default()
                                    .fg(theme::BG)
                                    .bg(theme::PRIMARY)
                                    .add_modifier(Modifier::BOLD)
                            } else if is_checked {
                                Style::default().fg(theme::POSITIVE).bg(theme::BG_DARK)
                            } else {
                                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK)
                            };

                            buf.set_string(chip_x, sy, &chip_text, chip_style);
                            self.chip_rects.push((
                                f_idx,
                                opt_idx,
                                Rect::new(chip_x, sy, chip_w, 1),
                            ));
                        }
                        chip_x += chip_w + 2;
                    }
                }
                RecordFieldValue::TagList {
                    tags,
                    selected,
                    input,
                    adding,
                } => {
                    if let Some(sy) = to_screen_y(vy) {
                        let add_label = if *adding {
                            " [Enter: add, Esc: cancel] "
                        } else {
                            " [+ Add] "
                        };
                        let add_w = add_label.chars().count() as u16;
                        if input_w >= add_w {
                            let add_x = inner_x + inner_w - add_w;
                            let add_style = Style::default()
                                .fg(theme::PRIMARY)
                                .bg(theme::PANEL)
                                .add_modifier(Modifier::BOLD);
                            buf.set_string(add_x, sy, add_label, add_style);
                            self.tag_add_rects
                                .push((f_idx, Rect::new(add_x, sy, add_w, 1)));
                        }
                    }

                    vy += 1;
                    let mut tag_x = inner_x + 2;
                    for (t_idx, tag) in tags.iter().enumerate() {
                        let tag_str = format!(" {tag} ✕ ");
                        let tag_w = tag_str.chars().count() as u16;
                        if tag_x + tag_w > inner_x + inner_w {
                            vy += 1;
                            tag_x = inner_x + 2;
                        }
                        if let Some(sy) = to_screen_y(vy) {
                            let is_tag_active = is_focused && !*adding && *selected == t_idx;
                            let tag_style = if is_tag_active {
                                Style::default()
                                    .fg(theme::BG)
                                    .bg(theme::PRIMARY)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(theme::PRIMARY).bg(theme::SURFACE)
                            };
                            buf.set_string(tag_x, sy, &tag_str, tag_style);
                            self.chip_rects
                                .push((f_idx, t_idx, Rect::new(tag_x, sy, tag_w, 1)));
                        }
                        tag_x += tag_w + 2;
                    }

                    if *adding {
                        vy += 1;
                        if let Some(sy) = to_screen_y(vy) {
                            let box_w = inner_w.saturating_sub(4);
                            if box_w >= 4 {
                                input.render(
                                    buf,
                                    Rect::new(inner_x + 2, sy, box_w, 1),
                                    is_focused,
                                    theme::edit_cell(),
                                    Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
                                );
                            }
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
    }

    /// Dispatches key event. Returns `Some(true)` if Save was confirmed, `Some(false)` if Cancelled.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<bool> {
        let is_button_focused = self.focused_index >= self.fields.len();

        // Global Ctrl+S or Ctrl+Enter always commits the modal cleanly.
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter)
        {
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
                        Some(true)
                    } else {
                        Some(false)
                    }
                }
                ModalKeyAction::Dismiss => Some(false),
                ModalKeyAction::Handled | ModalKeyAction::Ignored => None,
            };
        }

        // Check active TagList adding mode first so Enter/Esc/typing apply to the new tag input.
        if let Some(field) = self.fields.get_mut(self.focused_index) {
            if let RecordFieldValue::TagList {
                tags,
                selected,
                input,
                adding,
            } = &mut field.value
            {
                if *adding {
                    match key.code {
                        KeyCode::Esc => {
                            *adding = false;
                            input.clear();
                            return None;
                        }
                        KeyCode::Enter => {
                            let new_tag = input.text.trim().to_string();
                            if !new_tag.is_empty() && !tags.contains(&new_tag) {
                                tags.push(new_tag);
                                *selected = tags.len() - 1;
                            }
                            input.clear();
                            *adding = false;
                            return None;
                        }
                        _ => {
                            if input.handle_key(key) {
                                return None;
                            }
                        }
                    }
                }
            }
        }

        match key.code {
            KeyCode::Esc => Some(false),
            KeyCode::Tab | KeyCode::Down => {
                if self.focused_index < self.fields.len() {
                    self.focused_index += 1;
                    if self.focused_index == self.fields.len() {
                        self.modal.selected_button = 0;
                    }
                }
                None
            }
            KeyCode::BackTab | KeyCode::Up => {
                if self.focused_index > 0 {
                    self.focused_index -= 1;
                }
                None
            }
            KeyCode::Enter => Some(true),
            KeyCode::Char(' ') => {
                if let Some(field) = self.fields.get_mut(self.focused_index) {
                    match &mut field.value {
                        RecordFieldValue::Bool(b) => *b = !*b,
                        RecordFieldValue::Select { options, selected } => {
                            if !options.is_empty() {
                                *selected = (*selected + 1) % options.len();
                            }
                        }
                        RecordFieldValue::MultiSelect {
                            options,
                            selected,
                            cursor,
                        } => {
                            if let Some(opt) = options.get(*cursor) {
                                if selected.contains(opt) {
                                    selected.remove(opt);
                                } else {
                                    selected.insert(opt.clone());
                                }
                            }
                        }
                        RecordFieldValue::Text(input) | RecordFieldValue::Number(input) => {
                            input.handle_key(key);
                        }
                        RecordFieldValue::TagList { adding, .. } => {
                            *adding = true;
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
                            if let KeyCode::Char(c) = key.code {
                                if !key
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
                        }
                        RecordFieldValue::TagList {
                            tags,
                            selected,
                            adding,
                            ..
                        } => match key.code {
                            KeyCode::Char('+') | KeyCode::Char('a') | KeyCode::Char('n') => {
                                *adding = true;
                            }
                            KeyCode::Backspace | KeyCode::Delete | KeyCode::Char('x')
                                if !tags.is_empty() =>
                            {
                                let idx = (*selected).min(tags.len() - 1);
                                tags.remove(idx);
                                if *selected >= tags.len() && !tags.is_empty() {
                                    *selected = tags.len() - 1;
                                }
                            }
                            _ => {}
                        },
                        RecordFieldValue::Bool(_) | RecordFieldValue::MultiSelect { .. } => {}
                    }
                }
                None
            }
        }
    }

    /// Handles mouse clicks inside the record modal.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<bool> {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.scroll_offset = self.scroll_offset.saturating_sub(2);
                return None;
            }
            MouseEventKind::ScrollDown => {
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
                Some(true)
            } else {
                Some(false)
            };
        }

        // 2. Check TagList [+ Add] button click
        for &(f_idx, rect) in &self.tag_add_rects {
            if col >= rect.x && col < rect.x + rect.width && row == rect.y {
                self.focused_index = f_idx;
                if let Some(field) = self.fields.get_mut(f_idx) {
                    if let RecordFieldValue::TagList { adding, .. } = &mut field.value {
                        *adding = !*adding;
                    }
                }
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
                if let Some(field) = self.fields.get_mut(f_idx) {
                    match &mut field.value {
                        RecordFieldValue::Bool(b) => *b = !*b,
                        RecordFieldValue::Select { options, selected } if !options.is_empty() => {
                            *selected = (*selected + 1) % options.len();
                        }
                        _ => {}
                    }
                }
                return None;
            }
        }

        None
    }
}

fn humanize_key(key: &str) -> String {
    let parts: Vec<String> = key
        .split('_')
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
        "target" => vec!["target", "self", "room", "attacker"]
            .into_iter()
            .map(String::from)
            .collect(),
        "slot" => oxide_core::components::item::EquipmentSlot::all()
            .iter()
            .map(|s| s.as_str().to_string())
            .collect(),
        "type" if arr == "objectives" => vec!["Kill", "Gather", "Deliver", "Explore", "Talk"]
            .into_iter()
            .map(String::from)
            .collect(),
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
        assert!(modal
            .fields
            .iter()
            .any(|f| f.key == "item" && f.label == "Item"));
        assert!(modal
            .fields
            .iter()
            .any(|f| f.key == "chance" && f.label == "Chance"));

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
        modal.handle_key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE));
        for ch in "undead".chars() {
            modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        let table = modal.to_toml_table();
        assert_eq!(
            table.get("tags"),
            Some(&Value::Array(vec![
                Value::String("aggressive".to_string()),
                Value::String("undead".to_string()),
            ]))
        );

        modal.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        let table2 = modal.to_toml_table();
        assert_eq!(
            table2.get("tags"),
            Some(&Value::Array(vec![Value::String("aggressive".to_string())]))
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
    fn for_tag_list_creates_single_tag_field() {
        let mut modal =
            RecordModal::for_tag_list("Edit Flags", "flags", "Flags", vec!["indoors".to_string()]);
        modal.handle_key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE));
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
}
