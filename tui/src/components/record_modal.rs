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
};
use toml::Value;

use crate::components::modal::{Modal, ModalKeyAction};
use crate::components::Button;
use crate::theme::{self, ButtonVariant};

/// Catalog options supplied to populate multi-select fields (e.g. classes, races).
#[derive(Debug, Clone, Default)]
pub struct CatalogContext {
    pub classes: Vec<String>,
    pub races: Vec<String>,
    pub alignments: Vec<String>,
    pub rooms: Vec<String>,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecordFieldValue {
    Text(String),
    Number(String),
    Bool(bool),
    MultiSelect {
        options: Vec<String>,
        selected: HashSet<String>,
        cursor: usize,
    },
    TagList {
        tags: Vec<String>,
        input_buffer: String,
        input_active: bool,
    },
}

#[derive(Debug, Clone)]
pub struct RecordField {
    pub key: String,
    pub label: String,
    pub value: RecordFieldValue,
    pub text_cursor: usize,
}

impl RecordField {
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: RecordFieldValue) -> Self {
        let cursor = match &value {
            RecordFieldValue::Text(s) | RecordFieldValue::Number(s) => s.len(),
            _ => 0,
        };
        RecordField {
            key: key.into(),
            label: label.into(),
            value,
            text_cursor: cursor,
        }
    }
}

/// Dynamic modal for editing any structured record.
#[derive(Debug, Clone)]
pub struct RecordModal {
    pub modal: Modal,
    pub fields: Vec<RecordField>,
    pub focused_index: usize, // 0..fields.len() for fields, fields.len() for button bar
    pub field_rects: Vec<Rect>,
    pub chip_rects: Vec<(usize, usize, Rect)>, // (field_idx, option_idx, rect)
}

impl RecordModal {
    /// Constructs a RecordModal by dynamically introspecting any TOML table.
    pub fn from_toml_table(
        title: impl Into<String>,
        table: &toml::map::Map<String, Value>,
        catalog: &CatalogContext,
    ) -> Self {
        let mut fields = Vec::new();

        for (key, val) in table {
            let label = humanize_key(key);
            match val {
                Value::String(s) => {
                    fields.push(RecordField::new(
                        key,
                        label,
                        RecordFieldValue::Text(s.clone()),
                    ));
                }
                Value::Integer(i) => {
                    fields.push(RecordField::new(
                        key,
                        label,
                        RecordFieldValue::Number(i.to_string()),
                    ));
                }
                Value::Float(f) => {
                    fields.push(RecordField::new(
                        key,
                        label,
                        RecordFieldValue::Number(f.to_string()),
                    ));
                }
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
                                input_buffer: String::new(),
                                input_active: false,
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
                            Value::String(s) => fields.push(RecordField::new(
                                composite_key,
                                composite_label,
                                RecordFieldValue::Text(s.clone()),
                            )),
                            Value::Integer(i) => fields.push(RecordField::new(
                                composite_key,
                                composite_label,
                                RecordFieldValue::Number(i.to_string()),
                            )),
                            Value::Float(f) => fields.push(RecordField::new(
                                composite_key,
                                composite_label,
                                RecordFieldValue::Number(f.to_string()),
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

        let modal = Modal::new(title)
            .with_buttons(vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ])
            .with_size(56, 84, 16, 28);

        RecordModal {
            modal,
            fields,
            focused_index: 0,
            field_rects: Vec::new(),
            chip_rects: Vec::new(),
        }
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

    /// Renders the record modal shell and all field controls.
    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let desired_h = (self.fields.len() as u16 * 2 + 8).clamp(16, 30);
        let desired_w = 76u16;

        let layout = self
            .modal
            .render_shell(area, buf, mouse_pos, desired_w, desired_h);
        self.field_rects.clear();
        self.chip_rects.clear();

        let inner_x = layout.content_area.x + 1;
        let inner_w = layout.content_area.width.saturating_sub(2);
        let mut curr_y = layout.content_area.y;

        for (f_idx, field) in self.fields.iter_mut().enumerate() {
            if curr_y >= layout.content_area.y + layout.content_area.height {
                break;
            }

            let is_focused = self.focused_index == f_idx;
            let field_rect = Rect::new(inner_x, curr_y, inner_w, 1);
            self.field_rects.push(field_rect);

            let indicator = if is_focused { "▸ " } else { "  " };
            let ind_style = if is_focused {
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG_MUTED)
            };
            buf.set_string(inner_x, curr_y, indicator, ind_style);

            let label_str = format!("{}:", field.label);
            let label_style = if is_focused {
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG_BRIGHT)
            };
            buf.set_string(inner_x + 2, curr_y, &label_str, label_style);

            let input_x = inner_x + 20;
            let input_w = inner_w.saturating_sub(22);

            match &mut field.value {
                RecordFieldValue::Text(val) | RecordFieldValue::Number(val) => {
                    let box_w = input_w.min(46) as usize;
                    let display_val = if val.is_empty() {
                        " (empty)".to_string()
                    } else {
                        val.clone()
                    };
                    let val_style = if is_focused {
                        theme::edit_cell()
                    } else if val.is_empty() {
                        Style::default().fg(theme::FG_MUTED).bg(theme::PANEL)
                    } else {
                        Style::default().fg(theme::FG).bg(theme::PANEL)
                    };
                    let text =
                        format!(" {:<width$} ", display_val, width = box_w.saturating_sub(2));
                    buf.set_string(input_x, curr_y, &text, val_style);

                    if is_focused && !val.is_empty() {
                        let cursor_pos =
                            input_x + 1 + (field.text_cursor as u16).min(box_w as u16 - 2);
                        if let Some(cell) = buf.cell_mut((cursor_pos, curr_y)) {
                            cell.set_bg(theme::PRIMARY);
                            cell.set_fg(theme::BG);
                        }
                    }
                    curr_y += 2;
                }
                RecordFieldValue::Bool(b) => {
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
                    buf.set_string(input_x, curr_y, &label, chip_style);
                    curr_y += 2;
                }
                RecordFieldValue::MultiSelect {
                    options,
                    selected,
                    cursor,
                } => {
                    curr_y += 1; // Put chips on next line
                    let mut chip_x = inner_x + 2;
                    for (opt_idx, opt) in options.iter().enumerate() {
                        let is_checked = selected.contains(opt);
                        let check_mark = if is_checked { "✓ " } else { "  " };
                        let chip_text = format!(" {check_mark}{opt} ");
                        let chip_w = chip_text.chars().count() as u16;

                        if chip_x + chip_w > inner_x + inner_w {
                            curr_y += 1;
                            chip_x = inner_x + 2;
                        }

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

                        buf.set_string(chip_x, curr_y, &chip_text, chip_style);
                        self.chip_rects.push((
                            f_idx,
                            opt_idx,
                            Rect::new(chip_x, curr_y, chip_w, 1),
                        ));
                        chip_x += chip_w + 2;
                    }
                    curr_y += 2;
                }
                RecordFieldValue::TagList { tags, .. } => {
                    curr_y += 1;
                    let mut tag_x = inner_x + 2;
                    for (t_idx, tag) in tags.iter().enumerate() {
                        let tag_str = format!(" {tag} ✕ ");
                        let tag_w = tag_str.chars().count() as u16;
                        if tag_x + tag_w > inner_x + inner_w {
                            curr_y += 1;
                            tag_x = inner_x + 2;
                        }
                        let is_tag_active = is_focused && t_idx == 0;
                        let tag_style = if is_tag_active {
                            Style::default()
                                .fg(theme::BG)
                                .bg(theme::PRIMARY)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme::PRIMARY).bg(theme::SURFACE)
                        };
                        buf.set_string(tag_x, curr_y, &tag_str, tag_style);
                        tag_x += tag_w + 2;
                    }
                    curr_y += 2;
                }
            }
        }
    }

    /// Dispatches key event. Returns `Some(true)` if Save was confirmed, `Some(false)` if Cancelled.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<bool> {
        let is_button_focused = self.focused_index >= self.fields.len();

        if is_button_focused {
            match self.modal.handle_button_key(key) {
                ModalKeyAction::ButtonClicked(idx) => {
                    if idx == 1 {
                        Some(true) // Save
                    } else {
                        Some(false) // Cancel
                    }
                }
                ModalKeyAction::Dismiss => Some(false),
                ModalKeyAction::Handled => None,
                ModalKeyAction::Ignored => {
                    if matches!(key.code, KeyCode::Up | KeyCode::BackTab) && !self.fields.is_empty()
                    {
                        self.focused_index = self.fields.len() - 1;
                    }
                    None
                }
            }
        } else {
            // Processing keys inside fields
            match key.code {
                KeyCode::Esc => Some(false),
                KeyCode::Tab | KeyCode::Down => {
                    self.focused_index += 1;
                    None
                }
                KeyCode::BackTab | KeyCode::Up => {
                    if self.focused_index > 0 {
                        self.focused_index -= 1;
                    }
                    None
                }
                KeyCode::Enter => {
                    // Direct Enter triggers save if no text modification is active
                    Some(true)
                }
                KeyCode::Char(' ') => {
                    if let Some(field) = self.fields.get_mut(self.focused_index) {
                        match &mut field.value {
                            RecordFieldValue::Bool(b) => {
                                *b = !*b;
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
                            RecordFieldValue::Text(val) | RecordFieldValue::Number(val) => {
                                val.insert(field.text_cursor, ' ');
                                field.text_cursor += 1;
                            }
                            _ => {}
                        }
                    }
                    None
                }
                KeyCode::Left => {
                    if let Some(field) = self.fields.get_mut(self.focused_index) {
                        match &mut field.value {
                            RecordFieldValue::Text(_) | RecordFieldValue::Number(_) => {
                                field.text_cursor = field.text_cursor.saturating_sub(1);
                            }
                            RecordFieldValue::MultiSelect { cursor, .. } => {
                                *cursor = cursor.saturating_sub(1);
                            }
                            _ => {}
                        }
                    }
                    None
                }
                KeyCode::Right => {
                    if let Some(field) = self.fields.get_mut(self.focused_index) {
                        match &mut field.value {
                            RecordFieldValue::Text(val) | RecordFieldValue::Number(val) => {
                                if field.text_cursor < val.len() {
                                    field.text_cursor += 1;
                                }
                            }
                            RecordFieldValue::MultiSelect {
                                options, cursor, ..
                            } if *cursor + 1 < options.len() => {
                                *cursor += 1;
                            }
                            _ => {}
                        }
                    }
                    None
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    if let Some(field) = self.fields.get_mut(self.focused_index) {
                        match &mut field.value {
                            RecordFieldValue::Text(val) => {
                                val.insert(field.text_cursor, c);
                                field.text_cursor += 1;
                            }
                            RecordFieldValue::Number(val)
                                if c.is_ascii_digit() || c == '.' || c == '-' =>
                            {
                                val.insert(field.text_cursor, c);
                                field.text_cursor += 1;
                            }
                            _ => {}
                        }
                    }
                    None
                }
                KeyCode::Backspace => {
                    if let Some(field) = self.fields.get_mut(self.focused_index) {
                        match &mut field.value {
                            RecordFieldValue::Text(val) | RecordFieldValue::Number(val)
                                if field.text_cursor > 0 =>
                            {
                                field.text_cursor -= 1;
                                val.remove(field.text_cursor);
                            }
                            _ => {}
                        }
                    }
                    None
                }
                _ => None,
            }
        }
    }

    /// Handles mouse clicks inside the record modal.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<bool> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return None;
        }
        let (col, row) = (mouse.column, mouse.row);

        // 1. Check button row click
        if let Some(btn_idx) = self.modal.handle_mouse_click(mouse) {
            return if btn_idx == 1 {
                Some(true)
            } else {
                Some(false)
            };
        }

        // 2. Check chip clicks
        for &(f_idx, opt_idx, rect) in &self.chip_rects {
            if col >= rect.x && col < rect.x + rect.width && row == rect.y {
                self.focused_index = f_idx;
                if let Some(field) = self.fields.get_mut(f_idx) {
                    if let RecordFieldValue::MultiSelect {
                        options,
                        selected,
                        cursor,
                    } = &mut field.value
                    {
                        *cursor = opt_idx;
                        if let Some(opt) = options.get(opt_idx) {
                            if selected.contains(opt) {
                                selected.remove(opt);
                            } else {
                                selected.insert(opt.clone());
                            }
                        }
                    }
                }
                return None;
            }
        }

        // 3. Check field click
        for (f_idx, rect) in self.field_rects.iter().enumerate() {
            if col >= rect.x && col < rect.x + rect.width && (row == rect.y || row == rect.y + 1) {
                self.focused_index = f_idx;
                if let Some(field) = self.fields.get_mut(f_idx) {
                    if let RecordFieldValue::Bool(b) = &mut field.value {
                        *b = !*b;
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

fn field_value_to_toml(val: &RecordFieldValue) -> Value {
    match val {
        RecordFieldValue::Text(s) => Value::String(s.clone()),
        RecordFieldValue::Number(s) => {
            if let Ok(i) = s.parse::<i64>() {
                Value::Integer(i)
            } else if let Ok(f) = s.parse::<f64>() {
                Value::Float(f)
            } else {
                Value::String(s.clone())
            }
        }
        RecordFieldValue::Bool(b) => Value::Boolean(*b),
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
}
