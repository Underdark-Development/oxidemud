use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};

use super::super::{ScreenAction, has_action_modifier};
use super::document_model::{FocusTarget, move_horizontal, move_vertical, next_inline_editable};
use super::*;
use crate::components::fuzzy::fuzzy_match_item;
use crate::components::{CommandAction, Dialog, DropdownAction, TextEditorAction, TextInput};

impl EntityInspectorScreen {
    pub(super) fn start_edit_focused(&mut self) {
        self.follow_focus = true;
        self.reset_cursor_blink();
        let Some(target) = self.current_focus_target().cloned() else {
            return;
        };

        match target {
            FocusTarget::SectionHeader {
                section_id,
                is_empty,
            } => {
                self.toggle_section(&section_id, is_empty);
            }
            FocusTarget::Bool { field, checked } => {
                let new_val = if checked { "false" } else { "true" };
                let _ = self.update_registry(&field, new_val);
                self.recompute_dirty();
                self.load_table();
            }
            FocusTarget::Scalar {
                field,
                value,
                is_select,
                ..
            } => {
                if is_select {
                    let anchor = self
                        .placed_targets
                        .get(self.focus_idx)
                        .map(|pt| pt.value_rect)
                        .unwrap_or_default();
                    let dropdown = self.build_dropdown(&field, &value, anchor);
                    self.edit_mode = EditMode::Dropdown {
                        field,
                        dropdown,
                        original: value,
                    };
                } else if Self::is_multiline_field(&field, &value) {
                    let title = format!("Edit {}", dynamic_form::humanize_key(&field));
                    self.edit_mode = EditMode::Multiline {
                        field,
                        modal: Box::new(TextEditorModal::new(title, value.clone())),
                        original: value,
                    };
                } else {
                    let filter = Self::detect_number_filter(&field, &value);
                    self.edit_mode = EditMode::Inline {
                        field,
                        input: TextInput::new()
                            .with_filter(filter)
                            .with_text(value.clone()),
                        original: value,
                    };
                }
            }
            FocusTarget::Prose { field, value } => {
                let title = format!("Edit {}", dynamic_form::humanize_key(&field));
                self.edit_mode = EditMode::Multiline {
                    field,
                    modal: Box::new(TextEditorModal::new(title, value.clone())),
                    original: value,
                };
            }
            FocusTarget::ChipField { field, values } => {
                if let Some(items) = self.get_dropdown_items(&field) {
                    let mut options = Vec::with_capacity(items.len());
                    let mut labels = Vec::with_capacity(items.len());
                    for (id, name) in items {
                        options.push(id);
                        labels.push(name);
                    }
                    let selected: HashSet<String> = values.iter().cloned().collect();
                    for s in &selected {
                        if !options.contains(s) {
                            options.push(s.clone());
                            labels.push(None);
                        }
                    }
                    self.edit_mode = EditMode::MultiSelect {
                        field,
                        selection: 0,
                        options,
                        labels,
                        selected,
                        filter_input: TextInput::new().with_placeholder("type to filter..."),
                    };
                } else {
                    let title = format!("Edit {}", dynamic_form::humanize_key(&field));
                    let label = dynamic_form::humanize_key(&field);
                    let modal = if field == "patrol_route" {
                        RecordModal::for_ordered_list(
                            title,
                            &field,
                            label,
                            values,
                            "Add room IDs in patrol order (comma-separated, Enter to add)...",
                        )
                    } else {
                        RecordModal::for_tag_list(title, &field, label, values)
                    };
                    self.edit_mode = EditMode::TagModal {
                        field,
                        modal: Box::new(modal),
                    };
                }
            }
            FocusTarget::ExitsHeader => {
                self.open_exit_modal(None);
            }
            FocusTarget::ExitItem { direction } => {
                self.open_exit_modal(Some(&direction));
            }
            FocusTarget::ArrayHeader { field, count } => {
                if count > 0 {
                    if self.collapsed_arrays.contains(&field) {
                        self.collapsed_arrays.remove(&field);
                    } else {
                        self.collapsed_arrays.insert(field);
                    }
                    self.load_table();
                } else {
                    self.add_and_open_record_modal(&field);
                }
            }
            FocusTarget::ArrayItem {
                array_field, index, ..
            } => {
                self.open_record_modal(&array_field, index, None);
            }
        }
    }

    pub(super) fn add_and_open_record_modal(&mut self, prefix: &str) {
        let prev_dirty = self.dirty;
        let idx = self.get_array_len(prefix);
        match self.add_array_entry(prefix, idx) {
            Ok(_) => {
                self.collapsed_arrays.remove(prefix);
                self.recompute_dirty();
                self.load_table();
                let initial = if prefix == "spawns" {
                    Some("label")
                } else {
                    None
                };
                self.open_record_modal_with_rollback(prefix, idx, initial, true, prev_dirty);
            }
            Err(e) => {
                tracing::error!("failed to add array entry: {e}");
            }
        }
    }

    pub(super) fn cancel_edit(&mut self) {
        self.edit_mode = EditMode::Idle;
    }

    pub(super) fn handle_key_idle(&mut self, key: KeyEvent) {
        if (key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::SUPER))
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Char('d') | KeyCode::Char('D'))
        {
            self.duplicate_entity();
            return;
        }

        match key.code {
            KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(FocusTarget::ArrayItem {
                    array_field, index, ..
                }) = self.current_focus_target().cloned()
                    && index > 0
                    && self
                        .swap_array_entries(&array_field, index, index - 1)
                        .is_ok()
                {
                    self.recompute_dirty();
                    self.load_table();
                    self.focus_idx = self.focus_idx.saturating_sub(1);
                }
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(FocusTarget::ArrayItem {
                    array_field, index, ..
                }) = self.current_focus_target().cloned()
                {
                    let total = self.get_array_len(&array_field);
                    if index + 1 < total
                        && self
                            .swap_array_entries(&array_field, index, index + 1)
                            .is_ok()
                    {
                        self.recompute_dirty();
                        self.load_table();
                        if self.focus_idx + 1 < self.placed_targets.len() {
                            self.focus_idx += 1;
                        }
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.follow_focus = true;
                if let Some(pt) = self.placed_targets.get(self.focus_idx) {
                    self.preferred_x =
                        Some(self.preferred_x.unwrap_or(pt.rect.x + pt.rect.width / 2));
                }
                self.focus_idx =
                    move_vertical(&self.placed_targets, self.focus_idx, -1, self.preferred_x);
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.follow_focus = true;
                if let Some(pt) = self.placed_targets.get(self.focus_idx) {
                    self.preferred_x =
                        Some(self.preferred_x.unwrap_or(pt.rect.x + pt.rect.width / 2));
                }
                self.focus_idx =
                    move_vertical(&self.placed_targets, self.focus_idx, 1, self.preferred_x);
            }
            KeyCode::Left | KeyCode::Char('h') if !has_action_modifier(&key) => {
                if let Some(FocusTarget::SectionHeader {
                    section_id,
                    is_empty,
                }) = self.current_focus_target().cloned()
                {
                    if !self.collapsed_sections.contains(&section_id) {
                        self.toggle_section(&section_id, is_empty);
                    }
                } else if let Some(FocusTarget::ArrayHeader { field, count }) =
                    self.current_focus_target().cloned()
                    && count > 0
                    && !self.collapsed_arrays.contains(&field)
                {
                    self.collapsed_arrays.insert(field);
                    self.load_table();
                } else if let Some(next) = move_horizontal(&self.placed_targets, self.focus_idx, -1)
                {
                    self.focus_idx = next;
                    self.preferred_x = None;
                }
            }
            KeyCode::Right | KeyCode::Char('l') if !has_action_modifier(&key) => {
                if let Some(FocusTarget::SectionHeader {
                    section_id,
                    is_empty,
                }) = self.current_focus_target().cloned()
                {
                    if self.collapsed_sections.contains(&section_id) || is_empty {
                        self.toggle_section(&section_id, is_empty);
                    }
                } else if let Some(FocusTarget::ArrayHeader { field, count }) =
                    self.current_focus_target().cloned()
                    && count > 0
                    && self.collapsed_arrays.contains(&field)
                {
                    self.collapsed_arrays.remove(&field);
                    self.load_table();
                } else if let Some(next) = move_horizontal(&self.placed_targets, self.focus_idx, 1)
                {
                    self.focus_idx = next;
                    self.preferred_x = None;
                }
            }
            KeyCode::Char('[') if !has_action_modifier(&key) => {
                let len = self.section_tabs.titles.len();
                if len > 1 {
                    let prev = if self.active_section_tab == 0 {
                        len - 1
                    } else {
                        self.active_section_tab - 1
                    };
                    self.select_section_tab(prev);
                }
            }
            KeyCode::Char(']') if !has_action_modifier(&key) => {
                let len = self.section_tabs.titles.len();
                if len > 1 {
                    self.select_section_tab((self.active_section_tab + 1) % len);
                }
            }
            KeyCode::Char(c) if ('1'..='9').contains(&c) && !has_action_modifier(&key) => {
                let idx = (c as usize) - ('1' as usize);
                if idx < self.section_tabs.titles.len() {
                    self.select_section_tab(idx);
                }
            }
            KeyCode::Home => {
                self.follow_focus = true;
                self.focus_idx = 0;
                self.doc_scroll.offset = 0;
                self.preferred_x = None;
            }
            KeyCode::End => {
                if !self.placed_targets.is_empty() {
                    self.follow_focus = true;
                    self.focus_idx = self.placed_targets.len() - 1;
                    self.preferred_x = None;
                }
            }
            KeyCode::PageUp => {
                self.follow_focus = true;
                self.focus_idx =
                    move_vertical(&self.placed_targets, self.focus_idx, -6, self.preferred_x);
            }
            KeyCode::PageDown => {
                self.follow_focus = true;
                self.focus_idx =
                    move_vertical(&self.placed_targets, self.focus_idx, 6, self.preferred_x);
            }
            KeyCode::Enter => self.start_edit_focused(),
            KeyCode::Char('e') if !has_action_modifier(&key) => {
                if matches!(
                    self.current_focus_target(),
                    Some(FocusTarget::ExitItem { .. } | FocusTarget::ArrayItem { .. })
                ) {
                    self.start_edit_focused();
                }
            }
            KeyCode::Char(' ') if !has_action_modifier(&key) => {
                self.start_edit_focused();
            }
            KeyCode::Char('s') if !has_action_modifier(&key) => {
                self.open_script_for_focused();
            }
            KeyCode::Char('v') if !has_action_modifier(&key) => {
                if matches!(self.category.as_str(), "rooms" | "mobs" | "items") {
                    self.preview_requested = true;
                }
            }
            KeyCode::Char('o') if !has_action_modifier(&key) => {
                self.show_empty_fields = !self.show_empty_fields;
                self.load_table();
            }
            KeyCode::Char('/') if !has_action_modifier(&key) => {
                self.filter_active = true;
            }
            KeyCode::Esc if !self.filter_input.text.is_empty() => {
                self.filter_input = TextInput::new().with_placeholder("filter fields...");
                self.load_table();
            }
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char('a')
                if !has_action_modifier(&key) =>
            {
                match self.current_focus_target().cloned() {
                    Some(FocusTarget::ExitsHeader | FocusTarget::ExitItem { .. }) => {
                        self.open_exit_modal(None);
                    }
                    Some(FocusTarget::ArrayHeader { field, .. }) => {
                        self.add_and_open_record_modal(&field);
                    }
                    Some(FocusTarget::ArrayItem { array_field, .. }) => {
                        self.add_and_open_record_modal(&array_field);
                    }
                    _ => {}
                }
            }
            KeyCode::Char('-') | KeyCode::Delete | KeyCode::Backspace
                if !has_action_modifier(&key) =>
            {
                match self.current_focus_target().cloned() {
                    Some(FocusTarget::ExitItem { direction }) => {
                        if self.remove_exit(&direction).is_ok()
                            && self.focus_idx >= self.placed_targets.len()
                            && !self.placed_targets.is_empty()
                        {
                            self.focus_idx = self.placed_targets.len() - 1;
                        }
                    }
                    Some(FocusTarget::ArrayItem {
                        array_field, index, ..
                    }) => {
                        if self.remove_array_entry(&array_field, index).is_ok() {
                            self.recompute_dirty();
                            self.load_table();
                            if self.focus_idx >= self.placed_targets.len()
                                && !self.placed_targets.is_empty()
                            {
                                self.focus_idx = self.placed_targets.len() - 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
            KeyCode::Char('D') if !has_action_modifier(&key) => {
                if is_raw_content_category(&self.category) {
                    return;
                }
                self.delete_dialog = Some(Dialog::new(
                    crate::theme::DialogTone::Destructive,
                    "Confirm Delete",
                    &format!(
                        "Delete {} \"{}\"?",
                        singularize(&self.category),
                        self.template_id
                    ),
                    &["Cancel".to_string(), "Delete".to_string()],
                ));
            }
            _ => {}
        }
    }

    fn open_script_for_focused(&mut self) {
        let Some(target) = self.current_focus_target().cloned() else {
            return;
        };
        match target {
            FocusTarget::Scalar {
                field,
                value,
                is_script: true,
                ..
            } => {
                let script_path = if value.trim().is_empty() {
                    let rel = format!("{}/{}.rhai", self.category, self.template_id);
                    let _ = self.update_registry(&field, &rel);
                    self.recompute_dirty();
                    self.load_table();
                    self.resolve_script_path(&rel)
                } else {
                    self.resolve_script_path(&value)
                };
                self.pending_action = ScreenAction::LoadScript(script_path);
            }
            FocusTarget::ArrayItem {
                array_field,
                index,
                has_script: true,
                script_val,
            } => {
                let val = script_val.unwrap_or_default();
                let script_path = if val.trim().is_empty() {
                    let rel = format!("{}/{}.rhai", self.category, self.template_id);
                    let field = format!("{array_field}[{index}].script");
                    let _ = self.update_registry(&field, &rel);
                    self.recompute_dirty();
                    self.load_table();
                    self.resolve_script_path(&rel)
                } else {
                    self.resolve_script_path(&val)
                };
                self.pending_action = ScreenAction::LoadScript(script_path);
            }
            _ => {}
        }
    }

    pub(super) fn add_array_entry(&mut self, prefix: &str, _index: usize) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_add(&current_toml, prefix)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    pub(super) fn remove_array_entry(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_remove(&current_toml, prefix, index)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    pub(super) fn clear_array(&mut self, prefix: &str) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_field_update(&current_toml, prefix, "[]")?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    pub(super) fn swap_array_entries(
        &mut self,
        prefix: &str,
        i1: usize,
        i2: usize,
    ) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_move(&current_toml, prefix, i1, i2)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    pub(super) fn handle_mouse_idle(&mut self, mouse: MouseEvent, area: Rect) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.follow_focus = false;
                self.doc_scroll.offset = self.doc_scroll.offset.saturating_sub(2);
            }
            MouseEventKind::ScrollDown => {
                self.follow_focus = false;
                let max_scroll = self
                    .doc_scroll
                    .total_lines
                    .saturating_sub(self.doc_scroll.visible_lines);
                self.doc_scroll.offset = (self.doc_scroll.offset + 2).min(max_scroll);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let canvas = self.last_canvas_area;
                if mouse.row < canvas.y
                    || mouse.row >= canvas.y + canvas.height
                    || mouse.column < canvas.x
                    || mouse.column >= canvas.x + canvas.width
                {
                    return;
                }
                let pad_x = 2u16.min(canvas.width / 8);
                let vx = mouse.column.saturating_sub(canvas.x + pad_x);
                let vy = mouse.row.saturating_sub(canvas.y) + self.doc_scroll.offset as u16;

                // 1. Check action chips on placed targets first.
                let clicked_action = self.placed_targets.iter().enumerate().find_map(|(i, pt)| {
                    pt.action_rects.iter().find_map(|&(id, r)| {
                        (vx >= r.x && vx < r.x + r.width && vy >= r.y && vy < r.y + r.height)
                            .then_some((i, id))
                    })
                });
                if let Some((idx, action_id)) = clicked_action {
                    self.follow_focus = true;
                    self.focus_idx = idx;
                    self.dispatch_target_action(action_id);
                    return;
                }

                // 2. Hit-test target body.
                if let Some(idx) = self.placed_targets.iter().position(|pt| {
                    vx >= pt.rect.x
                        && vx < pt.rect.x + pt.rect.width
                        && vy >= pt.rect.y
                        && vy < pt.rect.y + pt.rect.height
                }) {
                    self.follow_focus = true;
                    self.focus_idx = idx;
                    self.preferred_x = None;
                    let on_value = {
                        let pt = &self.placed_targets[idx];
                        vx >= pt.value_rect.x
                            && vx < pt.value_rect.x + pt.value_rect.width
                            && vy >= pt.value_rect.y
                            && vy < pt.value_rect.y + pt.value_rect.height
                    };
                    if on_value {
                        self.start_edit_focused();
                    }
                }
                let _ = area;
            }
            _ => {}
        }
    }

    fn dispatch_target_action(&mut self, action_id: &str) {
        let Some(target) = self.current_focus_target().cloned() else {
            return;
        };
        match action_id {
            "open_script" => self.open_script_for_focused(),
            "edit_prose" | "edit_chips" => self.start_edit_focused(),
            "add" => match target {
                FocusTarget::ExitsHeader | FocusTarget::ExitItem { .. } => {
                    self.open_exit_modal(None);
                }
                FocusTarget::ArrayHeader { field, .. } => {
                    self.add_and_open_record_modal(&field);
                }
                FocusTarget::ArrayItem { array_field, .. } => {
                    self.add_and_open_record_modal(&array_field);
                }
                _ => {}
            },
            "clear" => {
                if let FocusTarget::ArrayHeader { field, .. } = target
                    && self.clear_array(&field).is_ok()
                {
                    self.recompute_dirty();
                    self.load_table();
                }
            }
            "edit" => match target {
                FocusTarget::ExitItem { direction } => self.open_exit_modal(Some(&direction)),
                FocusTarget::ArrayItem {
                    array_field, index, ..
                } => self.open_record_modal(&array_field, index, None),
                _ => {}
            },
            "remove" => match target {
                FocusTarget::ExitItem { direction } => {
                    let _ = self.remove_exit(&direction);
                }
                FocusTarget::ArrayItem {
                    array_field, index, ..
                } => {
                    if self.remove_array_entry(&array_field, index).is_ok() {
                        self.recompute_dirty();
                        self.load_table();
                    }
                }
                _ => {}
            },
            "move_up" => {
                if let FocusTarget::ArrayItem {
                    array_field, index, ..
                } = target
                    && index > 0
                    && self
                        .swap_array_entries(&array_field, index, index - 1)
                        .is_ok()
                {
                    self.recompute_dirty();
                    self.load_table();
                    self.focus_idx = self.focus_idx.saturating_sub(1);
                }
            }
            "move_down" => {
                if let FocusTarget::ArrayItem {
                    array_field, index, ..
                } = target
                {
                    let total = self.get_array_len(&array_field);
                    if index + 1 < total
                        && self
                            .swap_array_entries(&array_field, index, index + 1)
                            .is_ok()
                    {
                        self.recompute_dirty();
                        self.load_table();
                        if self.focus_idx + 1 < self.placed_targets.len() {
                            self.focus_idx += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_inline(&mut self, key: KeyEvent) {
        self.reset_cursor_blink();
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Tab | KeyCode::BackTab => {
                let forward = !matches!(key.code, KeyCode::BackTab)
                    && !key.modifiers.contains(KeyModifiers::SHIFT);
                let cur_idx = self.focus_idx;
                self.commit_edit();
                if let Some(next_idx) = next_inline_editable(&self.placed_targets, cur_idx, forward)
                {
                    self.focus_idx = next_idx;
                    self.start_edit_focused();
                }
            }
            KeyCode::Char('c')
                if key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) => {}
            _ => {
                if let EditMode::Inline { input, .. } = &mut self.edit_mode {
                    input.handle_key(key);
                }
            }
        }
    }

    pub(super) fn handle_key_dropdown(&mut self, key: KeyEvent) {
        let action = if let EditMode::Dropdown { dropdown, .. } = &mut self.edit_mode {
            dropdown.handle_key(key)
        } else {
            return;
        };
        match action {
            DropdownAction::Selected(_) => self.commit_edit(),
            DropdownAction::Dismiss => self.cancel_edit(),
            DropdownAction::Handled => {}
        }
    }

    pub(super) fn handle_mouse_dropdown(&mut self, mouse: MouseEvent, area: Rect) {
        let action = if let EditMode::Dropdown { dropdown, .. } = &mut self.edit_mode {
            dropdown.handle_mouse(mouse)
        } else {
            return;
        };
        match action {
            DropdownAction::Selected(_) => self.commit_edit(),
            DropdownAction::Dismiss => {
                self.cancel_edit();
                if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
                    && mouse.row > area.y
                {
                    self.handle_mouse_idle(mouse, area);
                }
            }
            DropdownAction::Handled => {}
        }
    }

    fn multiselect_filtered_indices(
        options: &[String],
        labels: &[Option<String>],
        query: &str,
    ) -> Vec<usize> {
        let q = query.trim();
        let searchable = options.len() > 8 || labels.iter().any(|l| l.is_some());
        if searchable && !q.is_empty() {
            let mut scored: Vec<(i32, usize)> = options
                .iter()
                .enumerate()
                .filter_map(|(i, opt)| {
                    let lbl = labels.get(i).and_then(|l| l.as_deref());
                    fuzzy_match_item(q, opt, lbl).map(|s| (s, i))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, i)| i).collect()
        } else {
            (0..options.len()).collect()
        }
    }

    pub(super) fn handle_key_multiselect(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                if let EditMode::MultiSelect { filter_input, .. } = &mut self.edit_mode
                    && !filter_input.text.is_empty()
                {
                    filter_input.clear();
                    return;
                }
                self.cancel_edit();
            }
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Char(' ') => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    labels,
                    selected,
                    filter_input,
                    ..
                } = &mut self.edit_mode
                {
                    let filtered =
                        Self::multiselect_filtered_indices(options, labels, &filter_input.text);
                    if let Some(&canon) = filtered.get(*selection)
                        && let Some(opt) = options.get(canon)
                    {
                        if selected.contains(opt) {
                            selected.remove(opt);
                        } else {
                            selected.insert(opt.clone());
                        }
                    }
                }
            }
            KeyCode::Up => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            KeyCode::Down => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    labels,
                    filter_input,
                    ..
                } = &mut self.edit_mode
                {
                    let flen =
                        Self::multiselect_filtered_indices(options, labels, &filter_input.text)
                            .len();
                    if flen > 0 {
                        *selection = (*selection + 1).min(flen - 1);
                    }
                }
            }
            _ => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    labels,
                    filter_input,
                    ..
                } = &mut self.edit_mode
                {
                    let searchable = options.len() > 8 || labels.iter().any(|l| l.is_some());
                    if searchable {
                        let prev = filter_input.text.clone();
                        filter_input.handle_key(key);
                        if filter_input.text != prev {
                            *selection = 0;
                        }
                    } else if let KeyCode::Char('k') = key.code {
                        *selection = selection.saturating_sub(1);
                    } else if let KeyCode::Char('j') = key.code {
                        let max = options.len().saturating_sub(1);
                        *selection = (*selection + 1).min(max);
                    }
                }
            }
        }
    }

    pub(super) fn handle_mouse_multiselect(&mut self, mouse: MouseEvent, area: Rect) {
        let Some(rect) = self.dropdown_rect else {
            return;
        };
        let (col, row) = (mouse.column, mouse.row);
        let search_extra = match &self.edit_mode {
            EditMode::MultiSelect {
                options, labels, ..
            } => u16::from(options.len() > 8 || labels.iter().any(|l| l.is_some())),
            _ => 0,
        };
        let inside_popup = col >= rect.x
            && col < rect.x + rect.width
            && row >= rect.y
            && row < rect.y + rect.height;
        let inside_inner = col > rect.x
            && col < rect.x + rect.width.saturating_sub(1)
            && row >= rect.y + 1 + search_extra
            && row < rect.y + rect.height.saturating_sub(1);

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if inside_inner {
                    if let EditMode::MultiSelect {
                        selection,
                        options,
                        labels,
                        selected,
                        filter_input,
                        ..
                    } = &mut self.edit_mode
                    {
                        let filtered =
                            Self::multiselect_filtered_indices(options, labels, &filter_input.text);
                        let clicked_pos =
                            self.dropdown_scroll + (row - (rect.y + 1 + search_extra)) as usize;
                        if let Some(&canon_idx) = filtered.get(clicked_pos) {
                            *selection = clicked_pos;
                            let opt = options[canon_idx].clone();
                            if selected.contains(&opt) {
                                selected.remove(&opt);
                            } else {
                                selected.insert(opt);
                            }
                        }
                    }
                } else if inside_popup {
                    // Clicking the search bar or popup frame keeps the picker open.
                } else {
                    self.commit_edit();
                    if mouse.row > area.y {
                        self.handle_mouse_idle(mouse, area);
                    }
                }
            }
            MouseEventKind::ScrollUp => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    labels,
                    filter_input,
                    ..
                } = &mut self.edit_mode
                {
                    let flen =
                        Self::multiselect_filtered_indices(options, labels, &filter_input.text)
                            .len();
                    if flen > 0 {
                        *selection = (*selection + 1).min(flen - 1);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_inner(&mut self, key: KeyEvent) -> bool {
        if let Some(ref mut dialog) = self.delete_dialog {
            if let Some(btn) = dialog.handle_key(key) {
                if btn == 0 {
                    self.delete_dialog = None;
                } else if btn == 1 {
                    self.delete_dialog = None;
                    if let Err(e) = self.delete_from_disk() {
                        tracing::error!(
                            "failed to delete {}/{}: {e}",
                            self.category,
                            self.template_id
                        );
                    }
                    self.deleted = true;
                }
            }
            return true;
        }

        if let EditMode::Multiline { ref mut modal, .. } = self.edit_mode {
            match modal.handle_key(key) {
                TextEditorAction::Save(new_text) => {
                    if let EditMode::Multiline { modal, .. } = &mut self.edit_mode {
                        modal.text = new_text;
                    }
                    self.commit_edit();
                }
                TextEditorAction::Cancel => self.cancel_edit(),
                TextEditorAction::Handled => {}
            }
            return true;
        }

        if let EditMode::ExitModal { ref mut modal, .. } = self.edit_mode {
            let res = modal.handle_key(key);
            self.finish_exit_modal(res);
            return true;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_key(key);
            self.finish_record_modal(res);
            return true;
        }

        if let EditMode::TagModal { ref mut modal, .. } = self.edit_mode {
            match modal.handle_key(key) {
                Some(true) => self.commit_edit(),
                Some(false) => self.edit_mode = EditMode::Idle,
                None => {}
            }
            return true;
        }

        if (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('e'))
            || key.code == KeyCode::F(12)
        {
            self.toggle_view_mode();
            return true;
        }

        if self.view_mode == ViewMode::RawToml {
            let handled = self.raw_editor.handle_key(key);
            self.validate_raw_editor();
            self.recompute_dirty();
            return handled;
        }

        if self.filter_active {
            match key.code {
                KeyCode::Esc => {
                    self.filter_active = false;
                    self.filter_input = TextInput::new().with_placeholder("filter fields...");
                    self.load_table();
                }
                KeyCode::Enter => {
                    self.filter_active = false;
                }
                KeyCode::Char('c')
                    if key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) => {}
                _ => {
                    let prev = self.filter_input.text.clone();
                    self.filter_input.handle_key(key);
                    if self.filter_input.text != prev {
                        self.load_table();
                    }
                }
            }
            return true;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_key_idle(key),
            EditMode::Inline { .. } => self.handle_key_inline(key),
            EditMode::Dropdown { .. } => self.handle_key_dropdown(key),
            EditMode::MultiSelect { .. } => self.handle_key_multiselect(key),
            EditMode::Multiline { .. }
            | EditMode::TagModal { .. }
            | EditMode::ExitModal { .. }
            | EditMode::RecordModal(_) => {}
        }
        true
    }

    fn finish_exit_modal(&mut self, res: Option<bool>) {
        match res {
            Some(true) => {
                if let EditMode::ExitModal {
                    old_direction,
                    modal,
                    ..
                } = std::mem::replace(&mut self.edit_mode, EditMode::Idle)
                {
                    let (new_dir, exit_tpl) = modal.to_exit_template();
                    if !new_dir.is_empty() && !exit_tpl.dest().is_empty() {
                        let _ = self.upsert_exit(old_direction.as_deref(), &new_dir, &exit_tpl);
                    }
                }
            }
            Some(false) => {
                if let EditMode::ExitModal { prev_dirty, .. } =
                    std::mem::replace(&mut self.edit_mode, EditMode::Idle)
                {
                    self.dirty = prev_dirty;
                }
            }
            None => {}
        }
    }

    fn finish_record_modal(&mut self, res: Option<bool>) {
        match res {
            Some(true) => {
                if let EditMode::RecordModal(state) =
                    std::mem::replace(&mut self.edit_mode, EditMode::Idle)
                {
                    let table = state.modal.to_toml_table();
                    let _ = self.update_record_entry(&state.array_path, state.record_index, &table);
                }
            }
            Some(false) => {
                if let EditMode::RecordModal(state) =
                    std::mem::replace(&mut self.edit_mode, EditMode::Idle)
                    && state.is_new_entry
                {
                    let _ = self.remove_array_entry(&state.array_path, state.record_index);
                    self.dirty = state.prev_dirty;
                    if !self.dirty {
                        self.recompute_dirty();
                    }
                    self.load_table();
                }
            }
            None => {}
        }
    }

    pub fn handle_mouse_overlay(&mut self, mouse: MouseEvent, viewport: Rect) {
        if let Some(ref mut dialog) = self.delete_dialog {
            if let Some(btn) = dialog.handle_mouse(mouse) {
                if btn == 0 {
                    self.delete_dialog = None;
                } else if btn == 1 {
                    self.delete_dialog = None;
                    if let Err(e) = self.delete_from_disk() {
                        tracing::error!(
                            "failed to delete {}/{}: {e}",
                            self.category,
                            self.template_id
                        );
                    }
                    self.deleted = true;
                }
            }
            return;
        }

        if let EditMode::ExitModal { ref mut modal, .. } = self.edit_mode {
            let res = modal.handle_mouse(mouse);
            self.finish_exit_modal(res);
            return;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_mouse(mouse);
            self.finish_record_modal(res);
            return;
        }

        if let EditMode::TagModal { ref mut modal, .. } = self.edit_mode {
            match modal.handle_mouse(mouse) {
                Some(true) => self.commit_edit(),
                Some(false) => self.edit_mode = EditMode::Idle,
                None => {}
            }
            return;
        }

        if let EditMode::Multiline { ref mut modal, .. } = self.edit_mode {
            match modal.handle_mouse(mouse) {
                TextEditorAction::Save(new_text) => {
                    if let EditMode::Multiline { modal, .. } = &mut self.edit_mode {
                        modal.text = new_text;
                    }
                    self.commit_edit();
                }
                TextEditorAction::Cancel => self.cancel_edit(),
                TextEditorAction::Handled => {}
            }
            return;
        }

        match self.edit_mode {
            EditMode::Dropdown { .. } => self.handle_mouse_dropdown(mouse, viewport),
            EditMode::MultiSelect { .. } => self.handle_mouse_multiselect(mouse, viewport),
            _ => {}
        }
    }

    pub(super) fn handle_mouse_inner(&mut self, mouse: MouseEvent, area: Rect) {
        if self.delete_dialog.is_some()
            || matches!(
                self.edit_mode,
                EditMode::ExitModal { .. }
                    | EditMode::RecordModal(_)
                    | EditMode::TagModal { .. }
                    | EditMode::Multiline { .. }
            )
        {
            self.handle_mouse_overlay(mouse, area);
            return;
        }

        let hit = |r_opt: Option<Rect>| -> bool {
            r_opt.is_some_and(|r| {
                mouse.column >= r.x
                    && mouse.column < r.x + r.width
                    && mouse.row >= r.y
                    && mouse.row < r.y + r.height
            })
        };

        let mut blur_filter = false;
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            if hit(self.header_rects.filter_rect) {
                self.commit_inline_and_blur_filter();
                self.filter_active = true;
                return;
            }
            blur_filter = self.filter_active;

            if hit(self.header_rects.save_rect) {
                self.commit_inline_and_blur_filter();
                self.save_requested = true;
                return;
            }
            if hit(self.header_rects.preview_rect) {
                self.commit_inline_and_blur_filter();
                self.preview_requested = true;
                return;
            }
            if hit(self.header_rects.empty_rect) {
                self.commit_inline_and_blur_filter();
                self.show_empty_fields = !self.show_empty_fields;
                self.load_table();
                return;
            }
            if let Some(rect) = self.header_rects.mode_tabs_rect
                && let Some(tab_idx) = self.mode_tabs.hit_test(rect, mouse.column, mouse.row)
                && let Some(&target_mode) = self.mode_tabs.data.get(tab_idx)
            {
                self.commit_inline_and_blur_filter();
                if self.view_mode != target_mode {
                    self.toggle_view_mode();
                }
                return;
            }
            if let Some(rect) = self.header_rects.section_tabs_rect
                && let Some(tab_idx) = self.section_tabs.hit_test(rect, mouse.column, mouse.row)
            {
                self.commit_inline_and_blur_filter();
                self.select_section_tab(tab_idx);
                return;
            }
        }

        if self.view_mode == ViewMode::RawToml {
            if blur_filter {
                self.filter_active = false;
            }
            let raw_area = Rect::new(
                area.x,
                area.y + 2,
                area.width,
                area.height.saturating_sub(2),
            );
            self.raw_editor.handle_mouse(mouse, raw_area);
            return;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_mouse_idle(mouse, area),
            EditMode::Inline { .. } => match mouse.kind {
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    self.commit_edit();
                    self.handle_mouse_idle(mouse, area);
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    let canvas = self.last_canvas_area;
                    let pad_x = 2u16.min(canvas.width / 8);
                    let vx = mouse.column.saturating_sub(canvas.x + pad_x);
                    let vy = mouse.row.saturating_sub(canvas.y) + self.doc_scroll.offset as u16;
                    let same_field = self.placed_targets.get(self.focus_idx).is_some_and(|pt| {
                        mouse.row >= canvas.y
                            && vx >= pt.value_rect.x
                            && vx < pt.value_rect.x + pt.value_rect.width
                            && vy >= pt.value_rect.y
                            && vy < pt.value_rect.y + pt.value_rect.height
                    });
                    if same_field {
                        if let Some(pt) = self.placed_targets.get(self.focus_idx)
                            && let EditMode::Inline { input, .. } = &mut self.edit_mode
                        {
                            let rel = vx.saturating_sub(pt.value_rect.x + 2) as usize;
                            input.cursor = input
                                .text
                                .char_indices()
                                .nth(rel)
                                .map(|(i, _)| i)
                                .unwrap_or(input.text.len());
                            self.reset_cursor_blink();
                        }
                    } else {
                        self.commit_edit();
                        self.handle_mouse_idle(mouse, area);
                    }
                }
                _ => {}
            },
            EditMode::Dropdown { .. } => self.handle_mouse_dropdown(mouse, area),
            EditMode::MultiSelect { .. } => self.handle_mouse_multiselect(mouse, area),
            _ => {}
        }

        if blur_filter {
            self.filter_active = false;
        }
    }

    pub(super) fn handle_command_action_inner(
        &mut self,
        action: &CommandAction,
    ) -> Result<bool, String> {
        if matches!(action, CommandAction::SaveEntity) {
            self.save_to_disk()?;
            return Ok(true);
        }
        if matches!(action, CommandAction::ToggleViewMode) {
            self.toggle_view_mode();
            return Ok(true);
        }
        Ok(false)
    }
}
