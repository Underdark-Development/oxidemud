use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};

use super::*;
use crate::components::{Button, CatalogContext, RecordModal};
use crate::theme::{self, ButtonState, ButtonVariant};

impl EntityInspectorScreen {
    pub(super) fn save_spawn_modal(&mut self) {
        if let EditMode::SpawnDetail(ref state) = self.edit_mode {
            let state_clone = (**state).clone();
            self.edit_mode = EditMode::Idle;
            if let Err(e) = self.update_spawn_entry(&state_clone) {
                tracing::error!("Failed to update spawn entry: {e}");
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn open_record_modal(
        &mut self,
        array_path: &str,
        record_index: usize,
        initial_field: Option<&str>,
    ) {
        let current_toml = match self.serialize_registry_data() {
            Ok(s) => s,
            Err(_) => return,
        };
        let root: toml::Value = match toml::from_str(&current_toml) {
            Ok(v) => v,
            Err(_) => return,
        };
        let parts = dynamic_form::parse_path_segments(array_path);
        let mut curr = &root;
        for part in parts {
            curr = match part {
                dynamic_form::Segment::Key(k) => match curr.get(&k) {
                    Some(v) => v,
                    None => return,
                },
                dynamic_form::Segment::Index(i) => match curr.get(i) {
                    Some(v) => v,
                    None => return,
                },
            };
        }
        let arr = match curr.as_array() {
            Some(a) => a,
            None => return,
        };
        let record = match arr.get(record_index).and_then(|v| v.as_table()) {
            Some(t) => t,
            None => return,
        };

        let mut classes: Vec<String> = self.registry.classes.keys().cloned().collect();
        classes.sort();
        let mut races: Vec<String> = self.registry.races.keys().cloned().collect();
        races.sort();
        let alignments: Vec<String> = oxide_core::components::Alignment::ALL
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut rooms = Vec::new();
        for area in self.registry.areas.values() {
            for room_id in area.rooms.keys() {
                rooms.push(format!("{}:{}", area.id, room_id));
            }
        }
        rooms.sort();
        let mut items: Vec<String> = self.registry.items.keys().cloned().collect();
        items.sort();

        let catalog = CatalogContext {
            classes,
            races,
            alignments,
            rooms,
            items,
        };

        let title = format!(
            "Edit {}: #{}",
            dynamic_form::humanize_key(array_path),
            record_index
        );
        let mut modal = RecordModal::from_toml_table(title, record, &catalog);
        if let Some(target) = initial_field {
            if let Some(pos) = modal.fields.iter().position(|f| f.key == target) {
                modal.focused_index = pos;
            }
        }

        self.edit_mode = EditMode::RecordModal(Box::new(RecordModalState {
            array_path: array_path.to_string(),
            record_index,
            modal,
        }));
    }

    pub(super) fn handle_key_spawn_modal(&mut self, key: KeyEvent) -> bool {
        self.reset_cursor_blink();
        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return false,
        };

        match key.code {
            KeyCode::Esc => {
                self.edit_mode = EditMode::Idle;
                true
            }
            KeyCode::Tab => {
                state.focused_field = match state.focused_field {
                    SpawnModalField::Label => SpawnModalField::Room,
                    SpawnModalField::Room => SpawnModalField::Description,
                    SpawnModalField::Description => SpawnModalField::AllowedClasses,
                    SpawnModalField::AllowedClasses => SpawnModalField::AllowedRaces,
                    SpawnModalField::AllowedRaces => SpawnModalField::AllowedAlignments,
                    SpawnModalField::AllowedAlignments => SpawnModalField::CancelBtn,
                    SpawnModalField::CancelBtn => SpawnModalField::SaveBtn,
                    SpawnModalField::SaveBtn => SpawnModalField::Label,
                };
                true
            }
            KeyCode::BackTab => {
                state.focused_field = match state.focused_field {
                    SpawnModalField::Label => SpawnModalField::SaveBtn,
                    SpawnModalField::Room => SpawnModalField::Label,
                    SpawnModalField::Description => SpawnModalField::Room,
                    SpawnModalField::AllowedClasses => SpawnModalField::Description,
                    SpawnModalField::AllowedRaces => SpawnModalField::AllowedClasses,
                    SpawnModalField::AllowedAlignments => SpawnModalField::AllowedRaces,
                    SpawnModalField::CancelBtn => SpawnModalField::AllowedAlignments,
                    SpawnModalField::SaveBtn => SpawnModalField::CancelBtn,
                };
                true
            }
            KeyCode::Enter => {
                match state.focused_field {
                    SpawnModalField::CancelBtn => {
                        self.edit_mode = EditMode::Idle;
                    }
                    SpawnModalField::SaveBtn
                    | SpawnModalField::Label
                    | SpawnModalField::Room
                    | SpawnModalField::Description => {
                        self.save_spawn_modal();
                    }
                    SpawnModalField::AllowedClasses
                    | SpawnModalField::AllowedRaces
                    | SpawnModalField::AllowedAlignments => {
                        self.save_spawn_modal();
                    }
                }
                true
            }
            KeyCode::Left => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        state.label_cursor = state.label_cursor.saturating_sub(1);
                    }
                    SpawnModalField::Room => {
                        state.room_cursor = state.room_cursor.saturating_sub(1);
                    }
                    SpawnModalField::Description => {
                        state.desc_cursor = state.desc_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedClasses => {
                        state.class_cursor = state.class_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedRaces => {
                        state.race_cursor = state.race_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.alignment_cursor = state.alignment_cursor.saturating_sub(1);
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::CancelBtn;
                    }
                }
                true
            }
            KeyCode::Right => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor < state.label.len() {
                            state.label_cursor += 1;
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor < state.room.len() {
                            state.room_cursor += 1;
                        }
                    }
                    SpawnModalField::Description => {
                        if state.desc_cursor < state.description.len() {
                            state.desc_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedClasses => {
                        if state.class_cursor + 1 < state.class_options.len() {
                            state.class_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedRaces => {
                        if state.race_cursor + 1 < state.race_options.len() {
                            state.race_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedAlignments => {
                        if state.alignment_cursor + 1 < state.alignment_options.len() {
                            state.alignment_cursor += 1;
                        }
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::SaveBtn;
                    }
                }
                true
            }
            KeyCode::Up => {
                match state.focused_field {
                    SpawnModalField::Label => {}
                    SpawnModalField::Room => state.focused_field = SpawnModalField::Label,
                    SpawnModalField::Description => state.focused_field = SpawnModalField::Room,
                    SpawnModalField::AllowedClasses => {
                        state.focused_field = SpawnModalField::Description
                    }
                    SpawnModalField::AllowedRaces => {
                        state.focused_field = SpawnModalField::AllowedClasses
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.focused_field = SpawnModalField::AllowedRaces
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::AllowedAlignments;
                    }
                }
                true
            }
            KeyCode::Down => {
                match state.focused_field {
                    SpawnModalField::Label => state.focused_field = SpawnModalField::Room,
                    SpawnModalField::Room => state.focused_field = SpawnModalField::Description,
                    SpawnModalField::Description => {
                        state.focused_field = SpawnModalField::AllowedClasses
                    }
                    SpawnModalField::AllowedClasses => {
                        state.focused_field = SpawnModalField::AllowedRaces
                    }
                    SpawnModalField::AllowedRaces => {
                        state.focused_field = SpawnModalField::AllowedAlignments
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.focused_field = SpawnModalField::CancelBtn
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {}
                }
                true
            }
            KeyCode::Char(' ') => {
                match state.focused_field {
                    SpawnModalField::AllowedClasses => {
                        if let Some(c) = state.class_options.get(state.class_cursor) {
                            if state.allowed_classes.contains(c) {
                                state.allowed_classes.remove(c);
                            } else {
                                state.allowed_classes.insert(c.clone());
                            }
                        }
                    }
                    SpawnModalField::AllowedRaces => {
                        if let Some(r) = state.race_options.get(state.race_cursor) {
                            if state.allowed_races.contains(r) {
                                state.allowed_races.remove(r);
                            } else {
                                state.allowed_races.insert(r.clone());
                            }
                        }
                    }
                    SpawnModalField::AllowedAlignments => {
                        if let Some(a) = state.alignment_options.get(state.alignment_cursor) {
                            if state.allowed_alignments.contains(a) {
                                state.allowed_alignments.remove(a);
                            } else {
                                state.allowed_alignments.insert(a.clone());
                            }
                        }
                    }
                    SpawnModalField::CancelBtn => {
                        self.edit_mode = EditMode::Idle;
                    }
                    SpawnModalField::SaveBtn => {
                        self.save_spawn_modal();
                    }
                    SpawnModalField::Label => {
                        let idx = state.label_cursor.min(state.label.len());
                        state.label.insert(idx, ' ');
                        state.label_cursor += 1;
                    }
                    SpawnModalField::Room => {
                        let idx = state.room_cursor.min(state.room.len());
                        state.room.insert(idx, ' ');
                        state.room_cursor += 1;
                    }
                    SpawnModalField::Description => {
                        let idx = state.desc_cursor.min(state.description.len());
                        state.description.insert(idx, ' ');
                        state.desc_cursor += 1;
                    }
                }
                true
            }
            KeyCode::Char(c) => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        let mut idx = state.label_cursor.min(state.label.len());
                        while idx > 0 && !state.label.is_char_boundary(idx) {
                            idx -= 1;
                        }
                        state.label.insert(idx, c);
                        state.label_cursor = idx + c.len_utf8();
                    }
                    SpawnModalField::Room => {
                        let mut idx = state.room_cursor.min(state.room.len());
                        while idx > 0 && !state.room.is_char_boundary(idx) {
                            idx -= 1;
                        }
                        state.room.insert(idx, c);
                        state.room_cursor = idx + c.len_utf8();
                    }
                    SpawnModalField::Description => {
                        let mut idx = state.desc_cursor.min(state.description.len());
                        while idx > 0 && !state.description.is_char_boundary(idx) {
                            idx -= 1;
                        }
                        state.description.insert(idx, c);
                        state.desc_cursor = idx + c.len_utf8();
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Backspace => {
                fn prev_cb(s: &str, cur: usize) -> usize {
                    let mut c = cur.min(s.len());
                    while c > 0 && !s.is_char_boundary(c) {
                        c -= 1;
                    }
                    if c == 0 {
                        return 0;
                    }
                    c -= 1;
                    while c > 0 && !s.is_char_boundary(c) {
                        c -= 1;
                    }
                    c
                }
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor > 0 && !state.label.is_empty() {
                            let prev = prev_cb(&state.label, state.label_cursor);
                            state.label.remove(prev);
                            state.label_cursor = prev;
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor > 0 && !state.room.is_empty() {
                            let prev = prev_cb(&state.room, state.room_cursor);
                            state.room.remove(prev);
                            state.room_cursor = prev;
                        }
                    }
                    SpawnModalField::Description
                        if state.desc_cursor > 0 && !state.description.is_empty() =>
                    {
                        let prev = prev_cb(&state.description, state.desc_cursor);
                        state.description.remove(prev);
                        state.desc_cursor = prev;
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Delete => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor < state.label.len() {
                            state.label.remove(state.label_cursor);
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor < state.room.len() {
                            state.room.remove(state.room_cursor);
                        }
                    }
                    SpawnModalField::Description if state.desc_cursor < state.description.len() => {
                        state.description.remove(state.desc_cursor);
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Home => {
                match state.focused_field {
                    SpawnModalField::Label => state.label_cursor = 0,
                    SpawnModalField::Room => state.room_cursor = 0,
                    SpawnModalField::Description => state.desc_cursor = 0,
                    _ => {}
                }
                true
            }
            KeyCode::End => {
                match state.focused_field {
                    SpawnModalField::Label => state.label_cursor = state.label.len(),
                    SpawnModalField::Room => state.room_cursor = state.room.len(),
                    SpawnModalField::Description => state.desc_cursor = state.description.len(),
                    _ => {}
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn handle_mouse_spawn_modal(&mut self, mouse: MouseEvent, _area: Rect) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let col = mouse.column;
        let row = mouse.row;

        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return,
        };

        if let Some(r) = state.cancel_btn_rect {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                self.edit_mode = EditMode::Idle;
                return;
            }
        }

        if let Some(r) = state.save_btn_rect {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                self.save_spawn_modal();
                return;
            }
        }

        for (i, r) in state.class_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedClasses;
                state.class_cursor = i;
                if let Some(c) = state.class_options.get(i) {
                    if state.allowed_classes.contains(c) {
                        state.allowed_classes.remove(c);
                    } else {
                        state.allowed_classes.insert(c.clone());
                    }
                }
                return;
            }
        }

        for (i, r) in state.race_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedRaces;
                state.race_cursor = i;
                if let Some(race) = state.race_options.get(i) {
                    if state.allowed_races.contains(race) {
                        state.allowed_races.remove(race);
                    } else {
                        state.allowed_races.insert(race.clone());
                    }
                }
                return;
            }
        }

        for (i, r) in state.alignment_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedAlignments;
                state.alignment_cursor = i;
                if let Some(a) = state.alignment_options.get(i) {
                    if state.allowed_alignments.contains(a) {
                        state.allowed_alignments.remove(a);
                    } else {
                        state.allowed_alignments.insert(a.clone());
                    }
                }
                return;
            }
        }

        for (field, r) in &state.field_rects {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = *field;
                return;
            }
        }
    }

    pub(super) fn render_spawn_modal(&mut self, area: Rect, buf: &mut Buffer) {
        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return,
        };

        state.field_rects.clear();
        state.class_chip_rects.clear();
        state.race_chip_rects.clear();
        state.alignment_chip_rects.clear();
        state.cancel_btn_rect = None;
        state.save_btn_rect = None;

        let width = 72.min(area.width.saturating_sub(2)).max(50);
        let height = 23.min(area.height.saturating_sub(2)).max(18);
        let x = area.x + (area.width.saturating_sub(width)) / 2;
        let y = area.y + (area.height.saturating_sub(height)) / 2;
        let modal_area = Rect::new(x, y, width, height);

        let title = format!("Edit Spawn: #{}", state.spawn_index);
        clear_and_fill_modal(modal_area, &title, theme::PRIMARY, buf);

        let inner_x = modal_area.x + 3;
        let inner_w = modal_area.width.saturating_sub(6);
        let field_box_w = (inner_w.saturating_sub(16)).min(48) as usize;
        let mut curr_y = modal_area.y + 2;

        // 1. Text Fields (label, room, description)
        let is_label_focused = state.focused_field == SpawnModalField::Label;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "label",
            &state.label,
            state.label_cursor,
            field_box_w,
            Some("e.g. default_spawn"),
            is_label_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Label,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        let is_room_focused = state.focused_field == SpawnModalField::Room;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "room",
            &state.room,
            state.room_cursor,
            field_box_w,
            Some("room template id"),
            is_room_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Room,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        let is_desc_focused = state.focused_field == SpawnModalField::Description;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "description",
            &state.description,
            state.desc_cursor,
            field_box_w,
            Some("optional spawn description"),
            is_desc_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Description,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        // BLANK LINE separating text fields from restrictions
        curr_y += 1;

        // 2. Allowed Classes
        let is_classes_focused = state.focused_field == SpawnModalField::AllowedClasses;
        let class_ind = if is_classes_focused { "▸ " } else { "  " };
        let class_hdr_style = if is_classes_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            class_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(inner_x + 2, curr_y, "allowed_classes:", 16, class_hdr_style);
        curr_y += 1;

        let mut chip_x = inner_x + 2;
        for (i, class_name) in state.class_options.iter().enumerate() {
            let is_checked = state.allowed_classes.contains(class_name);
            let is_active = is_classes_focused && state.class_cursor == i;
            let chip_w = 4 + class_name.chars().count() as u16;
            if chip_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                chip_x = inner_x + 2;
            }
            render_checkbox_chip(buf, chip_x, curr_y, class_name, is_checked, is_active);
            state
                .class_chip_rects
                .push(Rect::new(chip_x, curr_y, chip_w, 1));
            chip_x += chip_w + 2;
        }
        curr_y += 1;

        // BLANK LINE separating classes from races
        curr_y += 1;

        // 3. Allowed Races
        let is_races_focused = state.focused_field == SpawnModalField::AllowedRaces;
        let race_ind = if is_races_focused { "▸ " } else { "  " };
        let race_hdr_style = if is_races_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            race_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(inner_x + 2, curr_y, "allowed_races:", 14, race_hdr_style);
        curr_y += 1;

        let mut race_x = inner_x + 2;
        for (i, race_name) in state.race_options.iter().enumerate() {
            let is_checked = state.allowed_races.contains(race_name);
            let is_active = is_races_focused && state.race_cursor == i;
            let chip_w = 4 + race_name.chars().count() as u16;
            if race_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                race_x = inner_x + 2;
            }
            render_checkbox_chip(buf, race_x, curr_y, race_name, is_checked, is_active);
            state
                .race_chip_rects
                .push(Rect::new(race_x, curr_y, chip_w, 1));
            race_x += chip_w + 2;
        }
        curr_y += 1;

        // BLANK LINE separating races from alignments
        curr_y += 1;

        // 4. Allowed Alignments
        let is_align_focused = state.focused_field == SpawnModalField::AllowedAlignments;
        let align_ind = if is_align_focused { "▸ " } else { "  " };
        let align_hdr_style = if is_align_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            align_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(
            inner_x + 2,
            curr_y,
            "allowed_alignments:",
            19,
            align_hdr_style,
        );
        curr_y += 1;

        let mut align_x = inner_x + 2;
        for (i, align_name) in state.alignment_options.iter().enumerate() {
            let is_checked = state.allowed_alignments.contains(align_name);
            let is_active = is_align_focused && state.alignment_cursor == i;
            let chip_w = 4 + align_name.chars().count() as u16;
            if align_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                align_x = inner_x + 2;
            }
            render_checkbox_chip(buf, align_x, curr_y, align_name, is_checked, is_active);
            state
                .alignment_chip_rects
                .push(Rect::new(align_x, curr_y, chip_w, 1));
            align_x += chip_w + 2;
        }

        // 5. Footer buttons (right-aligned)
        let footer_y = modal_area.y + modal_area.height - 3;
        let cancel_btn = Button::new("Cancel (Esc)", ButtonVariant::Neutral);
        let save_btn = Button::new("Save (Enter)", ButtonVariant::Default);
        let gap = 2u16;

        let buttons_total_w = cancel_btn.width() + gap + save_btn.width();
        let buttons_x = inner_x + inner_w.saturating_sub(buttons_total_w);

        let cancel_state = if state.focused_field == SpawnModalField::CancelBtn {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        let save_state = if state.focused_field == SpawnModalField::SaveBtn {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };

        let cancel_rect = cancel_btn.render(buf, buttons_x, footer_y, cancel_state);
        state.cancel_btn_rect = Some(cancel_rect);

        let save_x = buttons_x + cancel_btn.width() + gap;
        let save_rect = save_btn.render(buf, save_x, footer_y, save_state);
        state.save_btn_rect = Some(save_rect);

        // 6. Centered keyboard navigation hints
        let hint_line = "Tab/Shift+Tab Navigate  •  Space Toggle  •  Enter Save  •  Esc Cancel";
        let hint_len = hint_line.chars().count() as u16;
        let hint_x = modal_area.x + (modal_area.width.saturating_sub(hint_len)) / 2;
        buf.set_string(
            hint_x,
            modal_area.y + modal_area.height - 2,
            hint_line,
            Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
        );
    }
}

pub(super) fn clear_and_fill_modal(area: Rect, title: &str, border_color: Color, buf: &mut Buffer) {
    Clear.render(area, buf);
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(' ');
                cell.set_style(Style::default().bg(theme::BG_DARK));
            }
        }
    }
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().fg(border_color).bg(theme::BG_DARK))
        .render(area, buf);

    let title_w = title.chars().count() as u16;
    if area.width >= title_w + 2 {
        for cx in (area.x + 1)..(area.x + area.width - 1) {
            if let Some(cell) = buf.cell_mut((cx, area.y)) {
                cell.set_char(' ');
                cell.set_style(Style::default().bg(theme::BG_DARK));
            }
        }
        let title_x = area.x + (area.width - title_w) / 2;
        buf.set_string(
            title_x,
            area.y,
            title,
            Style::default()
                .fg(border_color)
                .bg(theme::BG_DARK)
                .add_modifier(Modifier::BOLD),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modal_text_field(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    value: &str,
    cursor: usize,
    field_width: usize,
    placeholder: Option<&str>,
    is_focused: bool,
) {
    let label_style = if is_focused {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    let bracket_style = if is_focused {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::HOVER)
    };

    let bg_color = if is_focused {
        theme::BG
    } else {
        theme::BG_DARK
    };

    let text_style = if is_focused {
        Style::default().fg(theme::FG).bg(bg_color)
    } else {
        Style::default().fg(theme::FG_BRIGHT).bg(bg_color)
    };

    let label_str = format!("{:<13}", label);
    buf.set_string(x, y, &label_str, label_style);

    let input_x = x + 13;
    buf.set_string(input_x, y, "[", bracket_style);

    let interior_x = input_x + 1;
    for i in 0..field_width {
        if let Some(cell) = buf.cell_mut((interior_x + i as u16, y)) {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(bg_color));
        }
    }

    let mut cursor = cursor.min(value.len());
    while cursor > 0 && !value.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let max_chars = field_width.saturating_sub(2);
    let total_chars = value.chars().count();
    let char_cursor = value[..cursor].chars().count();
    let scroll_offset = if char_cursor >= max_chars {
        char_cursor + 1 - max_chars
    } else {
        0
    };

    if value.is_empty() {
        if let Some(ph) = placeholder {
            let ph_disp: String = ph.chars().take(max_chars).collect();
            buf.set_string(
                interior_x + 1,
                y,
                &ph_disp,
                Style::default().fg(theme::FG_FAINT).bg(bg_color),
            );
        }
    } else {
        let val_disp: String = value.chars().skip(scroll_offset).take(max_chars).collect();
        buf.set_string(interior_x + 1, y, &val_disp, text_style);
    }

    if is_focused {
        let cursor_col = char_cursor.saturating_sub(scroll_offset);
        let cursor_offset = interior_x + 1 + (cursor_col.min(max_chars) as u16);
        if let Some(cell) = buf.cell_mut((cursor_offset, y)) {
            if cursor_col < max_chars && char_cursor < total_chars && !value.is_empty() {
                cell.set_style(
                    Style::default()
                        .fg(theme::BG)
                        .bg(theme::PRIMARY)
                        .add_modifier(Modifier::BOLD),
                );
            } else {
                cell.set_char('█');
                cell.set_style(Style::default().fg(theme::PRIMARY).bg(bg_color));
            }
        }
    }

    buf.set_string(interior_x + field_width as u16, y, "]", bracket_style);
}

pub(super) fn render_checkbox_chip(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    is_checked: bool,
    is_cursor_active: bool,
) -> u16 {
    let bracket_style = if is_cursor_active {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::HOVER)
    };

    let text_style = if is_cursor_active {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else if is_checked {
        Style::default().fg(theme::FG_BRIGHT)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    buf.set_string(x, y, "[", bracket_style);

    if let Some(cell) = buf.cell_mut((x + 1, y)) {
        if is_checked {
            cell.set_char('X');
            cell.set_style(
                Style::default()
                    .fg(theme::POSITIVE)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
        } else {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(theme::BG_DARK));
        }
    }

    buf.set_string(x + 2, y, "]", bracket_style);
    buf.set_string(x + 4, y, label, text_style);

    4 + label.chars().count() as u16
}
