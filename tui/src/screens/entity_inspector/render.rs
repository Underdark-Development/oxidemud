use ratatui::{buffer::Buffer, layout::Rect, widgets::Widget};
use unicode_width::UnicodeWidthStr;

use super::*;
use crate::components::dropdown::{
    dropdown_item_style, highlight_dropdown_row, render_dropdown_box,
};
use crate::components::ScrollState;
use crate::theme;

impl EntityInspectorScreen {
    pub fn render_body(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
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

        // Render Tabs (Chips) for Form and Raw TOML
        self.mode_tabs.select(match self.view_mode {
            ViewMode::Structured => 0,
            ViewMode::RawToml => 1,
        });
        let probe_rects = self
            .mode_tabs
            .tab_rects(Rect::new(area.x, area.y, area.width, 1));
        let tabs_w: u16 = probe_rects.iter().map(|r| r.width).sum::<u16>()
            + probe_rects.len().saturating_sub(1) as u16;
        let tabs_x = (area.x + area.width).saturating_sub(tabs_w + 1);
        if tabs_x > area.x + (info.chars().count() as u16) + 2 {
            let tabs_area = Rect::new(tabs_x, area.y, tabs_w, 1);
            (&self.mode_tabs).render(tabs_area, buf);
            self.mode_tabs_rect = Some(tabs_area);
        } else {
            self.mode_tabs_rect = None;
        }

        self.show_empty_chip_rect = None;
        if self.view_mode == ViewMode::Structured && !is_raw_content_category(&self.category) {
            let chip_label = if self.show_empty_fields {
                " Hide empty (o) "
            } else {
                " Show empty (o) "
            };
            let chip_w = UnicodeWidthStr::width(chip_label) as u16;
            let right_limit = self
                .mode_tabs_rect
                .map(|r| r.x.saturating_sub(1))
                .unwrap_or_else(|| (area.x + area.width).saturating_sub(1));
            let info_end = area.x + (info.chars().count() as u16) + 2;
            if right_limit >= info_end + chip_w {
                let chip_x = right_limit - chip_w;
                let chip_style =
                    theme::chip_style(theme::ButtonVariant::Default, self.show_empty_fields);
                buf.set_string(chip_x, area.y, chip_label, chip_style);
                self.show_empty_chip_rect = Some(Rect::new(chip_x, area.y, chip_w, 1));
            }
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

        self.table.row_errors.clear();

        // 1. TOML Syntax / Schema Errors
        if let Some(ref toml_err) = self.raw_editor.error {
            let msg = toml_err.message.clone();
            for row_idx in 0..self.table.rows.len() {
                if let Some(meta) = self.row_metadata.get(row_idx) {
                    if meta.is_decoration()
                        || matches!(meta, dynamic_form::RowMeta::SectionHeader { .. })
                    {
                        continue;
                    }
                    let f_name = meta.field_name();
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
        }

        // 2. Semantic Validation Errors (TOML errors take precedence)
        for err in &val_errors {
            if let Some(colon_pos) = err.find(':') {
                let err_field = &err[..colon_pos];
                for row_idx in 0..self.table.rows.len() {
                    let Some(meta) = self.row_metadata.get(row_idx) else {
                        continue;
                    };
                    if row_matches_error_field(meta, err_field) {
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

        let filter_rows = u16::from(self.filter_bar_visible());
        if filter_rows > 0 && area.height > 2 {
            let filter_y = area.y + 1;
            let bar_rect = Rect::new(area.x, filter_y, area.width, 1);
            for x in bar_rect.x..bar_rect.right() {
                if let Some(cell) = buf.cell_mut((x, filter_y)) {
                    cell.set_bg(theme::BG_DARK);
                }
            }
            buf.set_string(
                area.x,
                filter_y,
                " / ",
                ratatui::style::Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::BG_DARK)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            );
            let input_rect = Rect::new(area.x + 3, filter_y, area.width.saturating_sub(4), 1);
            self.filter_input.render(
                buf,
                input_rect,
                self.filter_active && !self.muted,
                theme::edit_cell(),
                ratatui::style::Style::default()
                    .fg(theme::FG_MUTED)
                    .bg(theme::BG_DARK),
            );
        }

        let content_lines = area.height.saturating_sub(2 + filter_rows) as usize;
        self.table.update_scroll(content_lines);

        self.table.hovered = match self.edit_mode {
            EditMode::Dropdown { .. } | EditMode::TagModal { .. } | EditMode::RecordModal(_) => {
                None
            }
            _ => mouse_pos.and_then(|(col, row)| {
                let table_top = area.y + 2 + filter_rows;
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
            area.y + 1 + filter_rows,
            area.width.saturating_sub(1),
            area.height.saturating_sub(2 + filter_rows),
        );
        self.last_table_width = table_area.width;
        self.rebuild_custom_lines();
        self.table.render_table(table_area, buf);

        let scrollbar_area = Rect::new(
            area.x + area.width - 1,
            area.y + 1 + filter_rows,
            1,
            area.height.saturating_sub(2 + filter_rows),
        );
        self.scrollbar.render(scrollbar_area, buf);

        let cursor_visible = self.cursor_is_visible() && !self.muted;
        let cell_x = self.table.col_x(1, table_area) + 1;
        let cell_w = self.table.col_width(1, table_area).saturating_sub(2);
        let scroll_offset = self.table.scroll.offset;
        let visible_lines = self.table.scroll.visible_lines;

        let dropdown_action = match &mut self.edit_mode {
            EditMode::Inline { row, input, .. } => {
                let visible_row = (*row).saturating_sub(scroll_offset);
                if visible_row < visible_lines && *row >= scroll_offset {
                    let y = table_area.y + 1 + visible_row as u16;
                    if y < table_area.bottom() && cell_w > 0 && cell_x < table_area.right() {
                        let cell_rect = Rect::new(
                            cell_x,
                            y,
                            cell_w.min(table_area.right().saturating_sub(cell_x)),
                            1,
                        );
                        input.render(
                            buf,
                            cell_rect,
                            cursor_visible,
                            theme::edit_cell(),
                            ratatui::style::Style::default()
                                .fg(theme::FG_MUTED)
                                .bg(theme::BG_DARK),
                        );
                    }
                }
                None
            }
            EditMode::Dropdown { row, selection, .. } => Some((true, *row, *selection)),
            EditMode::MultiSelect { row, selection, .. } => Some((false, *row, *selection)),
            EditMode::Idle
            | EditMode::Multiline { .. }
            | EditMode::TagModal { .. }
            | EditMode::RecordModal(_) => {
                self.dropdown_hovered = None;
                None
            }
        };
        if let Some((is_dropdown, row, selection)) = dropdown_action {
            if is_dropdown {
                self.render_dropdown(area, buf, row, selection, mouse_pos);
            } else {
                self.render_multiselect(area, buf, row, selection, mouse_pos);
            }
        }
    }

    pub fn render_overlay(
        &mut self,
        viewport: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        if let Some(ref mut dialog) = self.delete_dialog {
            dialog.render(viewport, buf, mouse_pos);
        } else if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(viewport, buf, mouse_pos);
        } else if let EditMode::TagModal { ref mut modal, .. } = self.edit_mode {
            modal.render(viewport, buf, mouse_pos);
        } else if let EditMode::Multiline { ref mut modal, .. } = self.edit_mode {
            modal.render(viewport, buf, mouse_pos);
        }
    }

    pub(super) fn render_dropdown(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        row: usize,
        selection: usize,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let options = match &self.edit_mode {
            EditMode::Dropdown { options, .. } => options.clone(),
            _ => return,
        };

        if options.is_empty() {
            return;
        }

        let visible_row = row.saturating_sub(self.table.scroll.offset);
        let filter_rows = u16::from(self.filter_bar_visible());
        let row_y = area.y + 1 + filter_rows + 1 + visible_row as u16;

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

        let cell_x = self.table.col_x(1, area) + 1;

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
        let inner_top = overlay.y + 1;
        let inner_bottom = overlay.y + overlay.height.saturating_sub(1);
        self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
            let inside_inner = col > overlay.x
                && col < overlay.x + overlay.width.saturating_sub(1)
                && row_pos >= inner_top
                && row_pos < inner_bottom;
            if inside_inner {
                let idx = scroll + (row_pos - inner_top) as usize;
                (idx < options.len()).then_some(idx)
            } else {
                None
            }
        });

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
        mouse_pos: Option<(u16, u16)>,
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
        let filter_rows = u16::from(self.filter_bar_visible());
        let row_y = area.y + 1 + filter_rows + 1 + visible_row as u16;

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

        let cell_x = self.table.col_x(1, area) + 1;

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
        let inner_top = overlay.y + 1;
        let inner_bottom = overlay.y + overlay.height.saturating_sub(1);
        self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
            let inside_inner = col > overlay.x
                && col < overlay.x + overlay.width.saturating_sub(1)
                && row_pos >= inner_top
                && row_pos < inner_bottom;
            if inside_inner {
                let idx = scroll + (row_pos - inner_top) as usize;
                (idx < options.len()).then_some(idx)
            } else {
                None
            }
        });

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

fn row_matches_error_field(meta: &dynamic_form::RowMeta, err_field: &str) -> bool {
    if matches!(meta, dynamic_form::RowMeta::SectionHeader { .. }) {
        return false;
    }
    match meta {
        dynamic_form::RowMeta::ObjectArrayItem {
            array_field, index, ..
        } => {
            let singular = crate::screens::entity_inspector::singularize(array_field);
            let exact_plural = format!("{array_field}[{index}]");
            let dot_plural = format!("{array_field}[{index}].");
            let exact_sing = format!("{singular}[{index}]");
            let dot_sing = format!("{singular}[{index}].");
            err_field == exact_plural
                || err_field.starts_with(&dot_plural)
                || err_field == exact_sing
                || err_field.starts_with(&dot_sing)
        }
        dynamic_form::RowMeta::PrimitiveArray { field, .. } => {
            err_field == field
                || err_field.starts_with(&format!("{field}["))
                || err_field.ends_with(&format!(".{field}"))
        }
        dynamic_form::RowMeta::ArrayHeader { field, .. } => err_field == field,
        dynamic_form::RowMeta::Scalar { field, .. } => {
            if field.is_empty() {
                return false;
            }
            let exit_alias = err_field
                .strip_prefix("exit.")
                .map(|d| format!("exits.{d}"));
            field == err_field
                || exit_alias.as_deref() == Some(field.as_str())
                || field.ends_with(&format!(".{err_field}"))
                || err_field.ends_with(&format!(".{field}"))
        }
        dynamic_form::RowMeta::SectionHeader { .. } => false,
    }
}
