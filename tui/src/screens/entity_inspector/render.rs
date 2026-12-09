use ratatui::{
    buffer::Buffer,
    layout::Rect,
    widgets::{Block, BorderType, Borders, Widget},
};

use super::*;
use crate::components::dropdown::{
    dropdown_item_style, highlight_dropdown_row, render_dropdown_box,
};
use crate::components::{Button, ScrollState};
use crate::theme::{self, ButtonState, ButtonVariant};

impl EntityInspectorScreen {
    pub(super) fn render_inner(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        if area.width < 3 || area.height < 2 {
            return;
        }

        self.dropdown_rect = None;

        let val_errors = self.validate_entity();
        let err_suffix = if let Some(err) = val_errors.first() {
            format!("  │  ⚠ {}", err)
        } else {
            String::new()
        };
        let dirty_suffix = if self.dirty || self.raw_editor.dirty {
            " *"
        } else {
            ""
        };
        let info = format!(
            " {} > {}{}{}",
            self.category, self.template_id, dirty_suffix, err_suffix
        );
        let header_style = if val_errors.is_empty() {
            theme::text()
                .fg(theme::PRIMARY)
                .add_modifier(ratatui::style::Modifier::BOLD)
        } else {
            theme::text()
                .fg(theme::WARNING)
                .add_modifier(ratatui::style::Modifier::BOLD)
        };
        buf.set_string(area.x, area.y, &info, header_style);

        // Render Button components for Form and Raw TOML
        let raw_btn = Button::new("Raw TOML (Ctrl+E)", ButtonVariant::Default);
        let form_btn = Button::new("Form", ButtonVariant::Default);
        let right_x = area.x + area.width;
        let raw_x = right_x.saturating_sub(raw_btn.width() + 1);
        let form_x = raw_x.saturating_sub(form_btn.width() + 1);

        let form_state = if self.view_mode == ViewMode::Structured {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        let raw_state = if self.view_mode == ViewMode::RawToml {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };

        if form_x > area.x + (info.len() as u16) + 2 {
            self.form_btn_rect = Some(form_btn.render(buf, form_x, area.y, form_state));
            self.raw_btn_rect = Some(raw_btn.render(buf, raw_x, area.y, raw_state));
        } else {
            self.form_btn_rect = None;
            self.raw_btn_rect = None;
        }

        let inner_area = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );

        if self.view_mode == ViewMode::RawToml {
            self.raw_editor.render(inner_area, buf, !self.muted);
            return;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(area, buf, mouse_pos);
            return;
        }

        self.table.row_errors.clear();

        // 1. TOML Syntax / Schema Errors
        if let Some(ref toml_err) = self.raw_editor.error {
            let msg = toml_err.message.clone();
            for (row_idx, row) in self.table.rows.iter().enumerate() {
                if let Some(meta) = self.row_metadata.get(row_idx) {
                    if meta.is_decoration() {
                        continue;
                    }
                }
                let f_name = row[0].trim();
                if f_name.len() > 1 && msg.contains(f_name) {
                    self.table.row_errors.insert(
                        row_idx,
                        crate::components::table::RowErrorInfo {
                            message: msg.clone(),
                            is_toml: true,
                        },
                    );
                }
            }
        }

        // 2. Semantic Validation Errors (TOML errors take precedence)
        for err in &val_errors {
            if let Some(colon_pos) = err.find(':') {
                let err_field = &err[..colon_pos];
                for (row_idx, row) in self.table.rows.iter().enumerate() {
                    if let Some(meta) = self.row_metadata.get(row_idx) {
                        if meta.is_decoration() {
                            continue;
                        }
                    }
                    let field_name = row[0].trim();
                    if field_name.is_empty() {
                        continue;
                    }
                    let is_match = field_name == err_field
                        || field_name.ends_with(err_field)
                        || err_field.ends_with(field_name)
                        || err_field.split('.').next_back() == Some(field_name);
                    if is_match {
                        self.table.row_errors.entry(row_idx).or_insert_with(|| {
                            crate::components::table::RowErrorInfo {
                                message: err.clone(),
                                is_toml: false,
                            }
                        });
                    }
                }
            }
        }

        let content_lines = area.height.saturating_sub(2) as usize;
        self.table.update_scroll(content_lines);

        self.table.hovered = match self.edit_mode {
            EditMode::Dropdown { .. } | EditMode::SpawnDetail(_) => None,
            _ => mouse_pos.and_then(|(col, row)| {
                let table_top = area.y + 2;
                if row >= table_top
                    && row < table_top + content_lines as u16
                    && col >= area.x
                    && col < area.x + area.width
                {
                    let line = (row - table_top) as usize;
                    let idx = line + self.table.scroll.offset;
                    (idx < self.table.rows.len()).then_some(idx)
                } else {
                    None
                }
            }),
        };
        self.scrollbar = ScrollState {
            offset: self.table.scroll.offset,
            visible_lines: self.table.scroll.visible_lines,
            total_lines: self.table.scroll.total_lines,
        };

        self.table.muted = self.muted;
        let table_area = Rect::new(
            area.x,
            area.y + 1,
            area.width.saturating_sub(1),
            area.height.saturating_sub(2),
        );
        self.rebuild_custom_lines();
        self.table.render_table(table_area, buf);

        let scrollbar_area = Rect::new(
            area.x + area.width - 1,
            area.y + 1,
            1,
            area.height.saturating_sub(2),
        );
        self.scrollbar.render(scrollbar_area, buf);

        match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                self.render_cursor(area, buf, *row, *cursor);
            }
            EditMode::Multiline {
                row,
                cursor,
                scroll,
                ..
            } => {
                self.render_multiline(area, buf, *row, *cursor, *scroll);
            }
            EditMode::Dropdown { row, selection, .. } => {
                // Recompute hover from current mouse_pos so it's render-cycle
                // accurate, not dependent on handle_mouse_dropdown timing.
                if let Some(rect) = self.dropdown_rect {
                    let inner_top = rect.y + 1;
                    let inner_bottom = rect.y + rect.height - 1;
                    self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
                        let inside_inner = col > rect.x
                            && col < rect.x + rect.width - 1
                            && row_pos >= inner_top
                            && row_pos < inner_bottom;
                        if inside_inner {
                            let idx = self.dropdown_scroll + (row_pos - inner_top) as usize;
                            if let EditMode::Dropdown { options, .. } = &self.edit_mode {
                                (idx < options.len()).then_some(idx)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    });
                }
                self.render_dropdown(area, buf, *row, *selection);
            }
            EditMode::MultiSelect { row, selection, .. } => {
                if let Some(rect) = self.dropdown_rect {
                    let inner_top = rect.y + 1;
                    let inner_bottom = rect.y + rect.height - 1;
                    self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
                        let inside_inner = col > rect.x
                            && col < rect.x + rect.width - 1
                            && row_pos >= inner_top
                            && row_pos < inner_bottom;
                        if inside_inner {
                            let idx = self.dropdown_scroll + (row_pos - inner_top) as usize;
                            if let EditMode::MultiSelect { options, .. } = &self.edit_mode {
                                (idx < options.len()).then_some(idx)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    });
                }
                self.render_multiselect(area, buf, *row, *selection);
            }
            EditMode::Idle | EditMode::SpawnDetail(_) | EditMode::RecordModal(_) => {
                self.dropdown_hovered = None;
            }
        }

        if let Some(ref mut dialog) = self.delete_dialog {
            dialog.render(area, buf, mouse_pos);
        } else if matches!(self.edit_mode, EditMode::SpawnDetail(_)) {
            self.render_spawn_modal(area, buf);
        } else if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(area, buf, mouse_pos);
        }
    }

    pub(super) fn render_cursor(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        row: usize,
        cursor: usize,
    ) {
        let visible_row = row.saturating_sub(self.table.scroll.offset);
        if visible_row >= self.table.scroll.visible_lines {
            return;
        }

        let y = area.y + 1 + 1 + visible_row as u16;
        if y >= area.y + area.height {
            return;
        }

        let (cell_x, c_cursor, max_x) =
            if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
                self.row_metadata.get(row)
            {
                let offset = dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16;
                let w = col_widths.get(self.active_sub_col).copied().unwrap_or(16) as u16;
                let value = self
                    .table
                    .rows
                    .get(row)
                    .and_then(|r| r.get(1))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                (
                    area.x + offset,
                    cursor.min(value.len()),
                    area.x + offset + w,
                )
            } else {
                let base_x = self.table.col_x(1, area) + 1;
                let w = self.table.col_width(1, area);
                let value = self
                    .table
                    .rows
                    .get(row)
                    .and_then(|r| r.get(1))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                (
                    base_x,
                    cursor.min(value.len()),
                    base_x + w.saturating_sub(1),
                )
            };

        let x = cell_x + c_cursor as u16;

        if x >= max_x || x >= area.x + area.width {
            return;
        }

        let show = self.cursor_is_visible();
        if show {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(theme::PRIMARY);
                cell.set_fg(theme::BG);
            }
        }
    }

    pub(super) fn render_multiline(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        _row: usize,
        cursor: usize,
        scroll: usize,
    ) {
        let value = match &self.edit_mode {
            EditMode::Multiline { row, .. } => &self.table.rows[*row][1],
            _ => return,
        };

        let box_width = area.width.clamp(20, 60);
        let box_height = area.height.clamp(6, 18);
        let x = area.x + (area.width.saturating_sub(box_width)) / 2;
        let y = area.y + (area.height.saturating_sub(box_height)) / 2;

        let overlay = Rect::new(x, y, box_width, box_height);
        let block = Block::default()
            .title(" Edit (Esc=cancel, F2=save) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::border_accent())
            .style(theme::canvas_style());
        let inner = block.inner(overlay);
        block.render(overlay, buf);

        let inner_width = inner.width.saturating_sub(1) as usize;
        if inner_width == 0 || inner.height < 2 {
            return;
        }

        let lines = wrap_text(value, inner_width);
        let total_lines = lines.len();
        let max_scroll = total_lines.saturating_sub(inner.height as usize);
        let effective_scroll = scroll.min(max_scroll);

        let visible_lines = lines
            .iter()
            .skip(effective_scroll)
            .take(inner.height as usize);

        let cursor_vpos = cursor_visual_pos(value, cursor, inner_width);
        let cursor_visual_row = cursor_vpos.0;
        let cursor_visual_col = cursor_vpos.1;

        let cursor_visible = cursor_visual_row >= effective_scroll
            && cursor_visual_row < effective_scroll + inner.height as usize;

        for (i, line) in visible_lines.enumerate() {
            let y = inner.y + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            buf.set_string(inner.x, y, line, theme::text());
        }

        if cursor_visible {
            let render_row = cursor_visual_row.saturating_sub(effective_scroll);
            let y = inner.y + render_row as u16;
            let x = inner.x + cursor_visual_col as u16;
            if x < inner.x + inner.width && y < inner.y + inner.height {
                let show = self.cursor_is_visible();
                if show {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_bg(theme::PRIMARY);
                        cell.set_fg(theme::BG);
                    }
                }
            }
        }
    }

    pub(super) fn render_dropdown(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        row: usize,
        selection: usize,
    ) {
        let options = match &self.edit_mode {
            EditMode::Dropdown { options, .. } => options.clone(),
            _ => return,
        };

        if options.is_empty() {
            return;
        }

        let visible_row = row.saturating_sub(self.table.scroll.offset);
        let row_y = area.y + 1 + 1 + visible_row as u16;

        let max_option_len = options.iter().map(|o| o.len()).max().unwrap_or(10);
        let col_width = self.table.col_width(1, area);
        let max_width = ((max_option_len + 7) as u16)
            .max(col_width)
            .max(25)
            .min(area.width.saturating_sub(4));

        let box_height = (options.len() as u16).min(10).saturating_add(2);
        let mut box_y = row_y + 1;
        if box_y + box_height > area.y + area.height {
            box_y = row_y.saturating_sub(box_height);
        }

        let cell_x = if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
            self.row_metadata.get(row)
        {
            area.x
                + dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16
        } else {
            self.table.col_x(1, area) + 1
        };

        let mut box_x = cell_x;
        if box_x + max_width > area.x + area.width {
            box_x = (area.x + area.width).saturating_sub(max_width);
        }
        let overlay = Rect::new(box_x, box_y, max_width, box_height);
        self.dropdown_rect = Some(overlay);

        render_dropdown_box(buf, overlay, theme::border_accent());

        let visible_count = (overlay.height.saturating_sub(2)) as usize;
        let scroll = selection.saturating_sub(visible_count.saturating_sub(1));
        self.dropdown_scroll = scroll;

        for i in 0..visible_count {
            let idx = scroll + i;
            if idx >= options.len() {
                break;
            }
            let y = overlay.y + 1 + i as u16;
            let is_selected = idx == selection;
            let is_hovered = self.dropdown_hovered == Some(idx);
            let highlighted = is_selected || is_hovered;

            if highlighted {
                highlight_dropdown_row(buf, overlay, y);
            }

            let item_style = dropdown_item_style(highlighted);
            let prefix = if is_selected { "▸ " } else { "  " };
            let text = format!("{prefix}{}", options[idx]);
            buf.set_string(overlay.x + 2, y, &text, item_style);
        }
    }

    pub(super) fn render_multiselect(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        row: usize,
        selection: usize,
    ) {
        let (options, selected) = match &self.edit_mode {
            EditMode::MultiSelect {
                options, selected, ..
            } => (options.clone(), selected.clone()),
            _ => return,
        };

        if options.is_empty() {
            return;
        }

        let visible_row = row.saturating_sub(self.table.scroll.offset);
        let row_y = area.y + 1 + 1 + visible_row as u16;

        let max_option_len = options.iter().map(|o| o.len()).max().unwrap_or(10);
        let col_width = self.table.col_width(1, area);
        let max_width = ((max_option_len + 12) as u16)
            .max(col_width)
            .max(30)
            .min(area.width.saturating_sub(4));

        let box_height = (options.len() as u16).min(10).saturating_add(2);
        let mut box_y = row_y + 1;
        if box_y + box_height > area.y + area.height {
            box_y = row_y.saturating_sub(box_height);
        }

        let cell_x = if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
            self.row_metadata.get(row)
        {
            area.x
                + dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16
        } else {
            self.table.col_x(1, area) + 1
        };

        let mut box_x = cell_x;
        if box_x + max_width > area.x + area.width {
            box_x = (area.x + area.width).saturating_sub(max_width);
        }
        let overlay = Rect::new(box_x, box_y, max_width, box_height);
        self.dropdown_rect = Some(overlay);

        render_dropdown_box(buf, overlay, theme::border_accent());

        let hint = " Space: toggle ";
        if overlay.width as usize > hint.len() + 4 {
            buf.set_string(overlay.x + 2, overlay.y, hint, theme::border_accent());
        }

        let visible_count = (overlay.height.saturating_sub(2)) as usize;
        let scroll = selection.saturating_sub(visible_count.saturating_sub(1));
        self.dropdown_scroll = scroll;

        for i in 0..visible_count {
            let idx = scroll + i;
            if idx >= options.len() {
                break;
            }
            let y = overlay.y + 1 + i as u16;
            let is_selected = idx == selection;
            let is_hovered = self.dropdown_hovered == Some(idx);
            let highlighted = is_selected || is_hovered;

            if highlighted {
                highlight_dropdown_row(buf, overlay, y);
            }

            let item_style = dropdown_item_style(highlighted);
            let is_checked = selected.contains(&options[idx]);
            let check_mark = if is_checked { "[x] " } else { "[ ] " };
            let prefix = if is_selected { "▸ " } else { "  " };
            let text = format!("{prefix}{check_mark}{}", options[idx]);
            buf.set_string(overlay.x + 2, y, &text, item_style);
        }
    }
}
