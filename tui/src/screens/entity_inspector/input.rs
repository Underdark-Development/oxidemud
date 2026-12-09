use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};

use super::super::{has_action_modifier, ScreenAction};
use super::*;
use crate::components::{BadgeKind, CommandAction, Dialog};

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut c = idx.min(s.len());
    while c > 0 && !s.is_char_boundary(c) {
        c -= 1;
    }
    c
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut c = clamp_char_boundary(s, idx);
    if c == 0 {
        return 0;
    }
    c -= 1;
    while c > 0 && !s.is_char_boundary(c) {
        c -= 1;
    }
    c
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut c = clamp_char_boundary(s, idx);
    if c >= s.len() {
        return s.len();
    }
    c += 1;
    while c < s.len() && !s.is_char_boundary(c) {
        c += 1;
    }
    c
}

impl EntityInspectorScreen {
    pub(super) fn start_edit(&mut self, row: usize) {
        self.reset_cursor_blink();
        if row >= self.table.rows.len() {
            return;
        }

        let meta = match self.row_metadata.get(row).cloned() {
            Some(m) => m,
            None => return,
        };

        if meta.is_decoration() || matches!(meta, dynamic_form::RowMeta::ArrayHeader { .. }) {
            return;
        }
        if let dynamic_form::RowMeta::SectionHeader {
            id, filled_fields, ..
        } = &meta
        {
            self.toggle_section(id, *filled_fields == 0);
            self.table.selected = Some(row.min(self.table.rows.len().saturating_sub(1)));
            return;
        }
        if let dynamic_form::RowMeta::Scalar { field, value } = &meta {
            let lower = value.trim().to_lowercase();
            if lower == "true" || lower == "false" {
                let new_val = if lower == "true" { "false" } else { "true" };
                let _ = self.update_registry(field, new_val);
                self.dirty = true;
                self.load_table();
                self.table.selected = Some(row);
                return;
            }
        }
        match &meta {
            dynamic_form::RowMeta::SubTableRow {
                array_field,
                index,
                columns,
                values,
                ..
            } => {
                if array_field == "spawns" {
                    self.open_record_modal(array_field, *index, None);
                    return;
                }
                if columns.is_empty() {
                    return;
                }
                if self.active_sub_col >= columns.len() {
                    self.active_sub_col = columns.len().saturating_sub(1);
                }
                let col = &columns[self.active_sub_col];
                let val = values.get(self.active_sub_col).cloned().unwrap_or_default();
                let is_primitive = columns.len() == 1 && col == "value";
                let is_nested_array = !is_primitive && dynamic_form::is_array_field_name(col);
                let full_field = if is_primitive {
                    format!("{array_field}[{index}]")
                } else {
                    format!("{array_field}[{index}].{col}")
                };

                self.table.rows[row][1] = val.clone();

                let dropdown_opts = if is_primitive {
                    self.get_dropdown_options(array_field)
                        .or_else(|| self.get_dropdown_options(&full_field))
                } else {
                    self.get_dropdown_options(col)
                        .or_else(|| self.get_dropdown_options(&full_field))
                };

                if is_nested_array {
                    let mut selected = std::collections::HashSet::new();
                    for item in val.split(',') {
                        let trimmed = item.trim();
                        if !trimmed.is_empty() {
                            selected.insert(trimmed.to_string());
                        }
                    }

                    if let Some(mut options) = dropdown_opts {
                        for s in &selected {
                            if !options.contains(s) {
                                options.push(s.clone());
                            }
                        }
                        self.edit_mode = EditMode::MultiSelect {
                            row,
                            selection: 0,
                            options,
                            selected,
                            original: val,
                        };
                    } else {
                        self.edit_mode = EditMode::Text {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    }
                    return;
                }

                if let Some(options) = dropdown_opts {
                    let sel = options.iter().position(|o| o == &val).unwrap_or(0);
                    self.edit_mode = EditMode::Dropdown {
                        row,
                        selection: sel,
                        options,
                        original: val,
                    };
                } else {
                    let target_name = if is_primitive {
                        array_field.as_str()
                    } else {
                        col.as_str()
                    };
                    let is_number = matches!(
                        target_name.rsplit('.').next().unwrap_or(target_name),
                        "level"
                            | "weight"
                            | "value"
                            | "speed"
                            | "chance"
                            | "min"
                            | "max"
                            | "count"
                            | "armor"
                            | "xp_value"
                            | "aggro_range"
                            | "current"
                            | "hp"
                            | "mp"
                            | "reset_secs"
                            | "respawn_secs"
                            | "price"
                            | "amount"
                            | "pieces_required"
                            | "min_count"
                            | "max_count"
                            | "multiplier"
                            | "secs"
                    ) || val.parse::<f64>().is_ok();

                    if is_number {
                        self.edit_mode = EditMode::Number {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    } else {
                        self.edit_mode = EditMode::Text {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    }
                }
                return;
            }
            dynamic_form::RowMeta::ArrayPrimitiveRow {
                array_field, index, ..
            } => {
                let full_field = format!("{array_field}[{index}]");
                let val = self.table.rows[row][1].clone();
                if let Some(options) = self
                    .get_dropdown_options(array_field)
                    .or_else(|| self.get_dropdown_options(&full_field))
                {
                    let sel = options.iter().position(|o| o == &val).unwrap_or(0);
                    self.edit_mode = EditMode::Dropdown {
                        row,
                        selection: sel,
                        options,
                        original: val,
                    };
                } else if val.parse::<f64>().is_ok() {
                    self.edit_mode = EditMode::Number {
                        row,
                        cursor: val.len(),
                        original: val,
                    };
                } else {
                    self.edit_mode = EditMode::Text {
                        row,
                        cursor: val.len(),
                        original: val,
                    };
                }
                return;
            }
            _ => {}
        }

        self.edit_mode = self.detect_field_kind(row);
    }

    pub(super) fn cancel_edit(&mut self) {
        if matches!(self.edit_mode, EditMode::RecordModal(_)) {
            self.edit_mode = EditMode::Idle;
            return;
        }
        let (row, original) = match &self.edit_mode {
            EditMode::Idle | EditMode::RecordModal(_) => return,
            EditMode::Text { row, original, .. }
            | EditMode::Number { row, original, .. }
            | EditMode::Multiline { row, original, .. }
            | EditMode::Dropdown { row, original, .. }
            | EditMode::MultiSelect { row, original, .. } => (*row, original.clone()),
        };
        self.edit_mode = EditMode::Idle;

        if let Some(dynamic_form::RowMeta::SubTableRow {
            col_widths, values, ..
        }) = self.row_metadata.get(row)
        {
            self.table.rows[row][1] = dynamic_form::format_sub_table_row(values, col_widths);
        } else {
            self.table.rows[row][1] = original;
        }
    }

    pub(super) fn insert_char(&mut self, c: char) {
        if matches!(self.edit_mode, EditMode::Number { .. })
            && !c.is_ascii_digit()
            && c != '.'
            && c != '-'
        {
            return;
        }
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c2, ..
            }
            | EditMode::Number {
                row: r, cursor: c2, ..
            } => (*r, *c2),
            _ => return,
        };
        let s = &mut self.table.rows[row][1];
        let cur = clamp_char_boundary(s, cursor);
        s.insert(cur, c);
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. } | EditMode::Number { cursor: c2, .. } => {
                *c2 = cur + c.len_utf8()
            }
            _ => {}
        }
    }

    pub(super) fn delete_char(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        let s = &mut self.table.rows[row][1];
        let cur = clamp_char_boundary(s, cursor);
        if cur < s.len() {
            s.remove(cur);
        }
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. } | EditMode::Number { cursor: c2, .. } => *c2 = cur,
            _ => {}
        }
    }

    pub(super) fn backspace_char(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        if cursor == 0 {
            return;
        }
        let prev = prev_char_boundary(&self.table.rows[row][1], cursor);
        if prev < cursor {
            self.table.rows[row][1].remove(prev);
        }
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. } | EditMode::Number { cursor: c2, .. } => *c2 = prev,
            _ => {}
        }
    }

    pub(super) fn cursor_left(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let prev = prev_char_boundary(&self.table.rows[row][1], cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. } | EditMode::Number { cursor: c2, .. } => *c2 = prev,
            _ => {}
        }
    }

    pub(super) fn cursor_right(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        let next = next_char_boundary(&self.table.rows[row][1], cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. } | EditMode::Number { cursor: c2, .. } => *c2 = next,
            _ => {}
        }
    }

    pub(super) fn cursor_home(&mut self) {
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => {
                *cursor = 0;
            }
            _ => {}
        }
    }

    pub(super) fn cursor_end(&mut self) {
        let row = match &self.edit_mode {
            EditMode::Text { row: r, .. } | EditMode::Number { row: r, .. } => *r,
            _ => return,
        };
        let len = self.table.rows[row][1].len();
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = len,
            _ => {}
        }
    }

    pub(super) fn cursor_word_left(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let pos =
            crate::components::text_input::prev_word_boundary(&self.table.rows[row][1], cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    pub(super) fn cursor_word_right(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let pos =
            crate::components::text_input::next_word_boundary(&self.table.rows[row][1], cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    pub(super) fn delete_to_home(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let cur = clamp_char_boundary(&self.table.rows[row][1], cursor);
        if cur == 0 {
            return;
        }
        self.table.rows[row][1].drain(..cur);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = 0,
            _ => {}
        }
    }

    pub(super) fn delete_to_end(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let s = &mut self.table.rows[row][1];
        let cur = clamp_char_boundary(s, cursor);
        if cur >= s.len() {
            return;
        }
        s.truncate(cur);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = cur,
            _ => {}
        }
    }

    pub(super) fn delete_word_backward(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let cur = clamp_char_boundary(&self.table.rows[row][1], cursor);
        if cur == 0 {
            return;
        }
        let pos = crate::components::text_input::prev_word_boundary(&self.table.rows[row][1], cur);
        self.table.rows[row][1].drain(pos..cur);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    pub(super) fn delete_word_forward(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                (*row, *cursor)
            }
            _ => return,
        };
        let cur = clamp_char_boundary(&self.table.rows[row][1], cursor);
        let s = &self.table.rows[row][1];
        if cur >= s.len() {
            return;
        }
        let pos = crate::components::text_input::next_word_boundary(s, cur);
        self.table.rows[row][1].drain(cur..pos);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. } | EditMode::Number { cursor, .. } => *cursor = cur,
            _ => {}
        }
    }

    pub(super) fn handle_key_idle(&mut self, key: KeyEvent) {
        if (key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::SUPER))
            && key.modifiers.contains(KeyModifiers::SHIFT)
        {
            match key.code {
                KeyCode::Char('d') | KeyCode::Char('D') => {
                    self.duplicate_entity();
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        if idx > 0 && self.swap_array_entries(&prefix, idx, idx - 1).is_ok() {
                            self.dirty = true;
                            self.load_table();
                            self.table.selected = Some(row.saturating_sub(1));
                        }
                    }
                }
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        let total = self.get_array_len(&prefix);
                        if idx + 1 < total && self.swap_array_entries(&prefix, idx, idx + 1).is_ok()
                        {
                            self.dirty = true;
                            self.load_table();
                            self.table.selected = Some(row + 1);
                        }
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.table.select_prev();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.table.select_next();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::Left | KeyCode::Char('h') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    match self.row_metadata.get(row).cloned() {
                        Some(dynamic_form::RowMeta::SectionHeader {
                            id,
                            collapsed,
                            filled_fields,
                            ..
                        }) => {
                            if !collapsed {
                                self.toggle_section(&id, filled_fields == 0);
                                self.table.selected =
                                    Some(row.min(self.table.rows.len().saturating_sub(1)));
                            }
                        }
                        Some(dynamic_form::RowMeta::SubTableRow { .. }) => {
                            self.active_sub_col = self.active_sub_col.saturating_sub(1);
                        }
                        _ => {}
                    }
                }
            }
            KeyCode::Right | KeyCode::Char('l') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    match self.row_metadata.get(row).cloned() {
                        Some(dynamic_form::RowMeta::SectionHeader {
                            id,
                            collapsed,
                            filled_fields,
                            ..
                        }) => {
                            if collapsed {
                                self.toggle_section(&id, filled_fields == 0);
                                self.table.selected =
                                    Some(row.min(self.table.rows.len().saturating_sub(1)));
                            }
                        }
                        Some(dynamic_form::RowMeta::SubTableRow { columns, .. })
                            if self.active_sub_col + 1 < columns.len() =>
                        {
                            self.active_sub_col += 1;
                        }
                        _ => {}
                    }
                }
            }
            KeyCode::Home => {
                self.table.select_first();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::End => {
                self.table.select_last();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::PageUp => {
                self.table.page_up();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::PageDown => {
                self.table.page_down();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::Enter => {
                if let Some(row) = self.table.selected {
                    self.start_edit(row);
                }
            }
            KeyCode::Tab => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col + 1 < columns.len() {
                            self.active_sub_col += 1;
                        } else {
                            self.table.select_next();
                            self.skip_decoration_rows_forward();
                            self.active_sub_col = 0;
                        }
                    } else {
                        self.start_edit(row);
                    }
                }
            }
            KeyCode::BackTab => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col > 0 {
                            self.active_sub_col -= 1;
                        } else {
                            self.table.select_prev();
                            self.skip_decoration_rows_backward();
                            if let Some(sel) = self.table.selected {
                                if let Some(dynamic_form::RowMeta::SubTableRow {
                                    columns: prev_cols,
                                    ..
                                }) = self.row_metadata.get(sel)
                                {
                                    self.active_sub_col = prev_cols.len().saturating_sub(1);
                                }
                            }
                        }
                    }
                }
            }
            KeyCode::Char(' ') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    match self.row_metadata.get(row).cloned() {
                        Some(dynamic_form::RowMeta::SectionHeader {
                            id, filled_fields, ..
                        }) => {
                            self.toggle_section(&id, filled_fields == 0);
                            self.table.selected =
                                Some(row.min(self.table.rows.len().saturating_sub(1)));
                        }
                        Some(dynamic_form::RowMeta::Scalar { field, value }) => {
                            let lower = value.trim().to_lowercase();
                            if lower == "true" || lower == "false" {
                                let new_val = if lower == "true" { "false" } else { "true" };
                                let _ = self.update_registry(&field, new_val);
                                self.dirty = true;
                                self.load_table();
                                self.table.selected = Some(row);
                            }
                        }
                        _ => {}
                    }
                }
            }
            KeyCode::Char('o') if !has_action_modifier(&key) => {
                self.show_empty_fields = !self.show_empty_fields;
                self.load_table();
            }
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char('a')
                if !has_action_modifier(&key) =>
            {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        match self.add_array_entry(&prefix, idx) {
                            Ok(_) => {
                                self.dirty = true;
                                self.load_table();
                                self.table.selected = Some(row);
                            }
                            Err(e) => {
                                tracing::error!("failed to add array entry: {e}");
                            }
                        }
                    }
                }
            }
            KeyCode::Char('-') | KeyCode::Delete if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        if matches!(
                            self.row_metadata.get(row),
                            Some(
                                dynamic_form::RowMeta::SubTableRow { .. }
                                    | dynamic_form::RowMeta::ArrayPrimitiveRow { .. }
                            )
                        ) {
                            match self.remove_array_entry(&prefix, idx) {
                                Ok(_) => {
                                    self.dirty = true;
                                    self.load_table();
                                    if let Some(ref mut sel) = self.table.selected {
                                        if *sel >= self.table.rows.len() {
                                            self.table.selected =
                                                self.table.rows.len().checked_sub(1).or(Some(0));
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("failed to remove array entry: {e}");
                                }
                            }
                        }
                    }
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
            MouseEventKind::ScrollUp => self.table.scroll_up(),
            MouseEventKind::ScrollDown => self.table.scroll_down(),
            MouseEventKind::Down(MouseButton::Left) => {
                let row = (mouse.row as usize)
                    .saturating_sub(area.y as usize)
                    .saturating_sub(2)
                    .saturating_add(self.table.scroll.offset);
                if row < self.table.rows.len() {
                    let field = self.table.rows[row][0].clone();

                    // Route clicks on action badges trailing a cell's text.
                    // Mirror the table render rect so a clipped badge is not clickable.
                    let render_rect = Rect::new(
                        area.x,
                        area.y + 1,
                        area.width.saturating_sub(1),
                        area.height.saturating_sub(2),
                    );
                    let x = mouse.column;
                    for span in self.table.badge_spans(row, render_rect) {
                        if x < span.x0 || x >= span.x1 {
                            continue;
                        }
                        match span.kind {
                            BadgeKind::OpenScript => {
                                let (field, val) =
                                    if let Some(dynamic_form::RowMeta::SubTableRow {
                                        array_field,
                                        index,
                                        columns,
                                        values,
                                        ..
                                    }) = self.row_metadata.get(row)
                                    {
                                        let is_primitive = columns.len() == 1
                                            && columns.first().map(|c| c.as_str()) == Some("value");
                                        if is_primitive {
                                            (
                                                format!("{array_field}[{index}]"),
                                                values.first().cloned().unwrap_or_default(),
                                            )
                                        } else {
                                            let mut found = None;
                                            for (c_idx, col) in columns.iter().enumerate() {
                                                let fp = format!("{array_field}[{index}].{col}");
                                                let v =
                                                    values.get(c_idx).cloned().unwrap_or_default();
                                                if dynamic_form::is_script_field(&fp, &v) {
                                                    found = Some((fp, v));
                                                    break;
                                                }
                                            }
                                            found.unwrap_or_else(|| {
                                                (
                                                    format!("{array_field}[{index}].script"),
                                                    String::new(),
                                                )
                                            })
                                        }
                                    } else if let Some(dynamic_form::RowMeta::ArrayPrimitiveRow {
                                        array_field,
                                        index,
                                        value,
                                    }) = self.row_metadata.get(row)
                                    {
                                        (format!("{array_field}[{index}]"), value.clone())
                                    } else {
                                        let canonical = self
                                            .row_metadata
                                            .get(row)
                                            .map(|m| m.field_name().to_string())
                                            .unwrap_or_else(|| {
                                                self.table
                                                    .rows
                                                    .get(row)
                                                    .map(|r| r[0].trim().to_string())
                                                    .unwrap_or_default()
                                            });
                                        (
                                            canonical,
                                            self.table
                                                .rows
                                                .get(row)
                                                .map(|r| r[1].trim().to_string())
                                                .unwrap_or_default(),
                                        )
                                    };

                                let script_path = if val.is_empty() {
                                    let rel =
                                        format!("{}/{}.rhai", self.category, self.template_id);
                                    let _ = self.update_registry(&field, &rel);
                                    self.load_table();
                                    self.dirty = true;
                                    self.resolve_script_path(&rel)
                                } else {
                                    self.resolve_script_path(&val)
                                };
                                self.pending_action = ScreenAction::LoadScript(script_path);
                                return;
                            }
                            BadgeKind::Edit => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    let col = if let Some(dynamic_form::RowMeta::SubTableRow {
                                        columns,
                                        ..
                                    }) = self.row_metadata.get(row)
                                    {
                                        columns.get(self.active_sub_col).cloned()
                                    } else {
                                        None
                                    };
                                    self.open_record_modal(&prefix, idx, col.as_deref());
                                    return;
                                }
                            }
                            BadgeKind::AddEntry => {
                                let prefix = if let Some(dynamic_form::RowMeta::ArrayHeader {
                                    field,
                                    ..
                                }) = self.row_metadata.get(row)
                                {
                                    field.clone()
                                } else {
                                    field.trim().trim_end_matches("[]").to_string()
                                };
                                let idx = self.get_array_len(&prefix);
                                if let Err(e) = self.add_array_entry(&prefix, idx) {
                                    tracing::error!("add array entry error: {e}");
                                } else {
                                    self.dirty = true;
                                    self.load_table();
                                    if prefix == "spawns" {
                                        self.open_record_modal(&prefix, idx, Some("label"));
                                        return;
                                    }
                                }
                                self.table.selected = Some(row);
                                return;
                            }
                            BadgeKind::Clear => {
                                let prefix = if let Some(dynamic_form::RowMeta::ArrayHeader {
                                    field,
                                    ..
                                }) = self.row_metadata.get(row)
                                {
                                    field.clone()
                                } else {
                                    field.trim().trim_end_matches("[]").to_string()
                                };
                                if let Err(e) = self.clear_array(&prefix) {
                                    tracing::error!("clear array error: {e}");
                                } else {
                                    self.dirty = true;
                                    self.load_table();
                                }
                                self.table.selected = Some(row);
                                return;
                            }
                            BadgeKind::MoveUp => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if idx > 0
                                        && self.swap_array_entries(&prefix, idx, idx - 1).is_ok()
                                    {
                                        self.dirty = true;
                                        self.load_table();
                                        self.table.selected = Some(row.saturating_sub(1));
                                    }
                                    return;
                                }
                            }
                            BadgeKind::MoveDown => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if self.swap_array_entries(&prefix, idx, idx + 1).is_ok() {
                                        self.dirty = true;
                                        self.load_table();
                                        self.table.selected = Some(row + 1);
                                    }
                                    return;
                                }
                            }
                            BadgeKind::Remove => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if let Err(e) = self.remove_array_entry(&prefix, idx) {
                                        tracing::error!("remove array entry error: {e}");
                                    } else {
                                        self.dirty = true;
                                        self.load_table();
                                    }
                                    self.table.selected = Some(row.saturating_sub(1));
                                    return;
                                }
                            }
                        }
                        return;
                    }

                    if let Some(meta) = self.row_metadata.get(row).cloned() {
                        if meta.is_decoration() {
                            return;
                        }
                        if let dynamic_form::RowMeta::SectionHeader {
                            id, filled_fields, ..
                        } = meta
                        {
                            self.toggle_section(&id, filled_fields == 0);
                            self.table.selected =
                                Some(row.min(self.table.rows.len().saturating_sub(1)));
                            return;
                        }
                    }

                    let was_already_selected = self.table.selected == Some(row);
                    self.table.selected = Some(row);

                    if let Some(dynamic_form::RowMeta::SubTableRow {
                        col_widths,
                        columns,
                        ..
                    }) = self.row_metadata.get(row)
                    {
                        let rel_x = (x as usize).saturating_sub(area.x as usize);
                        let clicked_col = dynamic_form::sub_table_find_col_at_x(
                            col_widths,
                            rel_x,
                            dynamic_form::TABLE_INDENT,
                        );
                        if clicked_col < columns.len() {
                            self.active_sub_col = clicked_col;
                        }
                    }

                    if was_already_selected {
                        self.start_edit(row);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_inline(&mut self, key: KeyEvent) {
        self.reset_cursor_blink();
        let m = key.modifiers;
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Tab => {
                let current_row = self.table.selected;
                self.commit_edit();
                if let Some(row) = current_row {
                    if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col + 1 < columns.len() {
                            self.active_sub_col += 1;
                            self.start_edit(row);
                        }
                    }
                }
            }

            // Line navigation
            KeyCode::Home => self.cursor_home(),
            KeyCode::End => self.cursor_end(),
            KeyCode::Char('a') if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER => {
                self.cursor_home()
            }
            KeyCode::Char('e') if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER => {
                self.cursor_end()
            }

            // Word navigation
            KeyCode::Left if m.contains(KeyModifiers::CONTROL) => self.cursor_word_left(),
            KeyCode::Right if m.contains(KeyModifiers::CONTROL) => self.cursor_word_right(),
            KeyCode::Char('b') if m.contains(KeyModifiers::ALT) => self.cursor_word_left(),
            KeyCode::Char('f') if m.contains(KeyModifiers::ALT) => self.cursor_word_right(),

            // Plain arrows
            KeyCode::Left => self.cursor_left(),
            KeyCode::Right => self.cursor_right(),

            // Line deletion
            KeyCode::Backspace if m.contains(KeyModifiers::SUPER) => self.delete_to_home(),
            KeyCode::Delete if m.contains(KeyModifiers::SUPER) => self.delete_to_end(),
            KeyCode::Char('u') if m.contains(KeyModifiers::CONTROL) => self.delete_to_home(),
            KeyCode::Char('k') if m.contains(KeyModifiers::CONTROL) => self.delete_to_end(),

            // Word deletion
            KeyCode::Char('w') if m.contains(KeyModifiers::CONTROL) => self.delete_word_backward(),
            KeyCode::Backspace if m.contains(KeyModifiers::ALT) => self.delete_word_backward(),
            KeyCode::Char('d') if m.contains(KeyModifiers::ALT) => self.delete_word_forward(),

            // Single char deletion
            KeyCode::Backspace => self.backspace_char(),
            KeyCode::Delete => self.delete_char(),

            KeyCode::Char(c) if !has_action_modifier(&key) => self.insert_char(c),
            _ => {}
        }
    }

    pub(super) fn handle_key_dropdown(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Up | KeyCode::Char('k') => {
                if let EditMode::Dropdown { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            KeyCode::Char(c) if c.is_ascii_alphanumeric() => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    if let Some(pos) = options
                        .iter()
                        .position(|o| o.starts_with(c))
                        .filter(|&p| p != *selection)
                    {
                        *selection = pos;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_mouse_dropdown(&mut self, mouse: MouseEvent, _area: Rect) {
        let rect = match self.dropdown_rect {
            Some(r) => r,
            None => return,
        };

        let col = mouse.column;
        let row = mouse.row;
        let inside_inner = col > rect.x
            && col < rect.x + rect.width - 1
            && row > rect.y
            && row < rect.y + rect.height - 1;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if inside_inner {
                    if let EditMode::Dropdown {
                        selection, options, ..
                    } = &mut self.edit_mode
                    {
                        let clicked_idx = self.dropdown_scroll + (row - (rect.y + 1)) as usize;
                        if clicked_idx < options.len() {
                            *selection = clicked_idx;
                            self.commit_edit();
                        }
                    }
                } else {
                    self.cancel_edit();
                }
            }
            MouseEventKind::ScrollUp => {
                if let EditMode::Dropdown { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_multiselect(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Char(' ') => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    selected,
                    ..
                } = &mut self.edit_mode
                {
                    if let Some(opt) = options.get(*selection) {
                        if selected.contains(opt) {
                            selected.remove(opt);
                        } else {
                            selected.insert(opt.clone());
                        }
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            KeyCode::Char(c) if c.is_ascii_alphanumeric() => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    if let Some(pos) = options
                        .iter()
                        .position(|o| o.starts_with(c))
                        .filter(|&p| p != *selection)
                    {
                        *selection = pos;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_mouse_multiselect(&mut self, mouse: MouseEvent, _area: Rect) {
        let rect = match self.dropdown_rect {
            Some(r) => r,
            None => return,
        };

        let col = mouse.column;
        let row = mouse.row;
        let inside_inner = col > rect.x
            && col < rect.x + rect.width - 1
            && row > rect.y
            && row < rect.y + rect.height - 1;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if inside_inner {
                    if let EditMode::MultiSelect {
                        selection,
                        options,
                        selected,
                        ..
                    } = &mut self.edit_mode
                    {
                        let clicked_idx = self.dropdown_scroll + (row - (rect.y + 1)) as usize;
                        if clicked_idx < options.len() {
                            *selection = clicked_idx;
                            let opt = options[clicked_idx].clone();
                            if selected.contains(&opt) {
                                selected.remove(&opt);
                            } else {
                                selected.insert(opt);
                            }
                        }
                    }
                } else {
                    self.commit_edit();
                }
            }
            MouseEventKind::ScrollUp => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_inner(&mut self, key: KeyEvent) -> bool {
        if let Some(ref mut dialog) = self.delete_dialog {
            if let Some(btn) = dialog.handle_key(key) {
                if btn == 0 {
                    // Cancel
                    self.delete_dialog = None;
                } else if btn == 1 {
                    // Confirm delete (convention: button[1] = destructive action)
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

        if let EditMode::Multiline {
            row, ref mut modal, ..
        } = self.edit_mode
        {
            match modal.handle_key(key) {
                TextEditorAction::Save(new_text) => {
                    if row < self.table.rows.len() {
                        self.table.rows[row][1] = new_text;
                    }
                    self.commit_edit();
                }
                TextEditorAction::Cancel => {
                    self.cancel_edit();
                }
                TextEditorAction::Handled => {}
            }
            return true;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_key(key);
            match res {
                Some(true) => {
                    let path = state.array_path.clone();
                    let idx = state.record_index;
                    let table = state.modal.to_toml_table();
                    self.edit_mode = EditMode::Idle;
                    let _ = self.update_record_entry(&path, idx, &table);
                }
                Some(false) => {
                    self.edit_mode = EditMode::Idle;
                }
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
            if self.raw_editor.dirty {
                self.dirty = true;
            }
            return handled;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_key_idle(key),
            EditMode::Text { .. } | EditMode::Number { .. } => self.handle_key_inline(key),
            EditMode::Multiline { .. } | EditMode::RecordModal(_) => {}
            EditMode::Dropdown { .. } => self.handle_key_dropdown(key),
            EditMode::MultiSelect { .. } => self.handle_key_multiselect(key),
        }
        true
    }

    pub fn handle_mouse_overlay(&mut self, mouse: MouseEvent, _viewport: Rect) {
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

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_mouse(mouse);
            match res {
                Some(true) => {
                    let path = state.array_path.clone();
                    let idx = state.record_index;
                    let table = state.modal.to_toml_table();
                    self.edit_mode = EditMode::Idle;
                    let _ = self.update_record_entry(&path, idx, &table);
                }
                Some(false) => {
                    self.edit_mode = EditMode::Idle;
                }
                None => {}
            }
            return;
        }

        if let EditMode::Multiline {
            row, ref mut modal, ..
        } = self.edit_mode
        {
            match modal.handle_mouse(mouse) {
                TextEditorAction::Save(new_text) => {
                    if row < self.table.rows.len() {
                        self.table.rows[row][1] = new_text;
                    }
                    self.commit_edit();
                }
                TextEditorAction::Cancel => {
                    self.cancel_edit();
                }
                TextEditorAction::Handled => {}
            }
            return;
        }

        match self.edit_mode {
            EditMode::Dropdown { .. } => self.handle_mouse_dropdown(mouse, _viewport),
            EditMode::MultiSelect { .. } => self.handle_mouse_multiselect(mouse, _viewport),
            _ => {}
        }
    }

    pub(super) fn handle_mouse_inner(&mut self, mouse: MouseEvent, area: Rect) {
        if self.delete_dialog.is_some()
            || matches!(
                self.edit_mode,
                EditMode::RecordModal(_) | EditMode::Multiline { .. }
            )
        {
            self.handle_mouse_overlay(mouse, area);
            return;
        }

        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            if let Some(rect) = self.show_empty_chip_rect {
                if mouse.column >= rect.x
                    && mouse.column < rect.x + rect.width
                    && mouse.row == rect.y
                {
                    self.show_empty_fields = !self.show_empty_fields;
                    self.load_table();
                    return;
                }
            }
            if let Some(rect) = self.mode_tabs_rect {
                if let Some(tab_idx) = self.mode_tabs.hit_test(rect, mouse.column, mouse.row) {
                    if let Some(&target_mode) = self.mode_tabs.data.get(tab_idx) {
                        if self.view_mode != target_mode {
                            self.toggle_view_mode();
                        }
                        return;
                    }
                }
            }
        }

        if self.view_mode == ViewMode::RawToml {
            let inner_area = Rect::new(
                area.x,
                area.y + 1,
                area.width,
                area.height.saturating_sub(1),
            );
            self.raw_editor.handle_mouse(mouse, inner_area);
            return;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_mouse_idle(mouse, area),
            EditMode::Dropdown { .. } => self.handle_mouse_dropdown(mouse, area),
            EditMode::MultiSelect { .. } => self.handle_mouse_multiselect(mouse, area),
            _ => {}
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
