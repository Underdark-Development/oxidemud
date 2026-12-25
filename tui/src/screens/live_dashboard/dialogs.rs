use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Gauge, Widget},
};

use super::*;
use crate::components::{Button, Checkbox};
use crate::theme::{self};

pub(super) fn clear_and_fill_dialog(
    area: Rect,
    title: &str,
    border_color: Color,
    buf: &mut Buffer,
) {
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

pub(super) struct TextField<'a> {
    label: &'a str,
    value: &'a str,
    cursor: usize,
    field_width: usize,
    placeholder: Option<&'a str>,
    is_focused: bool,
    is_masked: bool,
}

pub(super) fn render_text_field(buf: &mut Buffer, x: u16, y: u16, field: TextField<'_>) {
    let is_focused = field.is_focused;
    let label = field.label;
    let value = field.value;
    let cursor = field.cursor.min(value.len());
    let field_width = field.field_width;
    let placeholder = field.placeholder;
    let is_masked = field.is_masked;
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

    // Draw label (padded to 13 chars)
    let label_str = format!("{:<13}", label);
    buf.set_string(x, y, &label_str, label_style);

    let input_x = x + 13;

    // Draw opening bracket
    buf.set_string(input_x, y, "[", bracket_style);

    // Draw interior background
    let interior_x = input_x + 1;
    for i in 0..field_width {
        if let Some(cell) = buf.cell_mut((interior_x + i as u16, y)) {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(bg_color));
        }
    }

    let max_chars = field_width.saturating_sub(2);
    let total_chars = value.chars().count();
    let char_cursor = value[..cursor].chars().count();

    // Horizontal scroll calculation if text exceeds box width
    let scroll_offset = if char_cursor >= max_chars {
        char_cursor + 1 - max_chars
    } else {
        0
    };

    // Draw text value or placeholder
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
        let text_to_show = if is_masked {
            "•".repeat(total_chars)
        } else {
            value.to_string()
        };
        let val_disp: String = text_to_show
            .chars()
            .skip(scroll_offset)
            .take(max_chars)
            .collect();
        buf.set_string(interior_x + 1, y, &val_disp, text_style);
    }

    // Draw active cursor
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

    // Draw closing bracket
    buf.set_string(interior_x + field_width as u16, y, "]", bracket_style);
}

pub(super) fn render_checkbox(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    checked: bool,
    is_focused: bool,
) {
    Checkbox::new(label, checked)
        .focused(is_focused)
        .bg(theme::BG_DARK)
        .render(buf, x, y, 40);
}

pub(super) const CONNECT_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Connect (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const KICK_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Confirm Kick (Enter)", theme::ButtonVariant::Destructive),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const GECHO_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Send (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const SHUTDOWN_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Confirm (y)", theme::ButtonVariant::Destructive),
    ("Cancel (n)", theme::ButtonVariant::Neutral),
];

pub(super) const ADVANCE_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Advance (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const FORCE_CMD_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Execute (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const CANCEL_SHUTDOWN_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Confirm Cancel (Enter)", theme::ButtonVariant::Default),
    ("Keep Running (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const STAGING_COMMIT_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Commit (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const STAGING_DISCARD_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Discard All (Enter)", theme::ButtonVariant::Destructive),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) const TELEPORT_BUTTONS: [(&str, theme::ButtonVariant); 2] = [
    ("Teleport (Enter)", theme::ButtonVariant::Default),
    ("Cancel (Esc)", theme::ButtonVariant::Neutral),
];

pub(super) fn dialog_button_rects(
    dialog_area: Rect,
    row_y: u16,
    buttons: &[(&str, theme::ButtonVariant)],
) -> Vec<Rect> {
    let btn_gap = 2u16;
    let row_w: u16 = buttons
        .iter()
        .map(|(label, _)| label.chars().count() as u16 + 2)
        .sum::<u16>()
        + btn_gap * (buttons.len().saturating_sub(1)) as u16;
    let mut x =
        (dialog_area.x + dialog_area.width.saturating_sub(row_w + 2)).max(dialog_area.x + 2);
    let mut rects = Vec::with_capacity(buttons.len());
    for (label, _) in buttons {
        let width = label.chars().count() as u16 + 2;
        rects.push(Rect::new(x, row_y, width, 1));
        x += width + btn_gap;
    }
    rects
}

pub(super) fn render_dialog_buttons(
    buf: &mut Buffer,
    dialog_area: Rect,
    row_y: u16,
    buttons: &[(&str, theme::ButtonVariant)],
    default_active_idx: usize,
    mouse_pos: Option<(u16, u16)>,
) -> Vec<Rect> {
    let rects = dialog_button_rects(dialog_area, row_y, buttons);
    let any_hovered = mouse_pos.is_some_and(|(col, row)| {
        rects
            .iter()
            .any(|r| row == r.y && col >= r.x && col < r.x + r.width)
    });
    for (i, ((label, variant), rect)) in buttons.iter().zip(&rects).enumerate() {
        let is_hovered = mouse_pos
            .is_some_and(|(col, row)| row == rect.y && col >= rect.x && col < rect.x + rect.width);
        let state = if is_hovered || (!any_hovered && i == default_active_idx) {
            theme::ButtonState::Active
        } else {
            theme::ButtonState::Inactive
        };
        Button::new(*label, *variant).render(buf, rect.x, rect.y, state);
    }
    rects
}

/// Standard 7-row confirm/input dialog geometry: centered horizontally at
/// width/4..3/4, dropped to the lower third of the area (clamped to fit).
pub(super) fn standard_dialog_area(area: Rect) -> Rect {
    let height = 7.min(area.height.saturating_sub(2)).max(1);
    let y = area.y + (area.height.saturating_sub(height) / 2).min(area.height / 3);
    Rect {
        x: area.x + area.width / 4,
        y,
        width: area.width / 2,
        height,
    }
}

/// Content area inset inside a dialog border (1 column/row each side).
pub(super) fn dialog_inner(dialog_area: Rect) -> Rect {
    Rect {
        x: dialog_area.x + 2,
        y: dialog_area.y + 1,
        width: dialog_area.width.saturating_sub(4),
        height: dialog_area.height.saturating_sub(2),
    }
}

/// Renders a `" > "` prompt line with `value` and a block cursor at `row`,
/// matching the style used by all dashboard prompt-input dialogs.
pub(super) fn render_prompt_input(
    buf: &mut Buffer,
    inner: Rect,
    value: &str,
    cursor: usize,
    row: u16,
) {
    let value_x = inner.x + 3;
    let avail = inner.width.saturating_sub(4) as usize;
    if avail == 0 {
        return;
    }
    buf.set_string(inner.x, row, " > ", theme::prompt_style());
    if value.is_empty() {
        buf.set_string(value_x, row, "█", theme::prompt_style());
        return;
    }
    let mut cursor = cursor.min(value.len());
    while cursor > 0 && !value.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let chars: Vec<(usize, char)> = value.char_indices().collect();
    let total_chars = chars.len();
    let char_cursor = value[..cursor].chars().count();
    let scroll = if char_cursor >= avail {
        char_cursor + 1 - avail
    } else {
        0
    };
    let value_style = Style::default().fg(theme::FG).bg(theme::BG_DARK);
    for col in 0..avail {
        let idx = scroll + col;
        let x = value_x + col as u16;
        if let Some(cell) = buf.cell_mut((x, row)) {
            if idx == char_cursor && idx < total_chars {
                cell.set_char(chars[idx].1);
                cell.set_style(theme::prompt_style());
            } else if idx == char_cursor {
                cell.set_char('█');
                cell.set_style(theme::prompt_style());
            } else if idx < total_chars {
                cell.set_char(chars[idx].1);
                cell.set_style(value_style);
            } else {
                cell.set_char(' ');
                cell.set_style(value_style);
            }
        }
    }
}

impl LiveDashboardScreen {
    pub(super) fn render_kick_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);

        self.kick_dialog_rect = dialog_area;
        clear_and_fill_dialog(dialog_area, "Confirm Kick Player", theme::DANGER, buf);

        let target_name = self.kick_target.as_deref().unwrap_or("Unknown");
        let inner = dialog_inner(dialog_area);
        let msg = format!("Disconnect '{target_name}'? (optional message):");
        buf.set_string(
            inner.x,
            inner.y,
            &msg,
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.kick_message_input,
            self.kick_message_cursor,
            inner.y + 1,
        );

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(
            buf,
            dialog_area,
            row_y,
            &KICK_BUTTONS,
            self.kick_focus_idx,
            mouse_pos,
        );
    }

    pub(super) fn render_shutdown_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);

        self.shutdown_dialog_rect = dialog_area;
        clear_and_fill_dialog(dialog_area, "Server Shutdown (Admin)", theme::DANGER, buf);

        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y,
            "Shutdown delay (minutes):",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.shutdown_delay_input,
            self.shutdown_cursor,
            inner.y + 1,
        );

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(
            buf,
            dialog_area,
            row_y,
            &SHUTDOWN_BUTTONS,
            self.shutdown_focus_idx,
            mouse_pos,
        );
    }

    pub(super) fn render_gecho_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);

        self.gecho_dialog_rect = dialog_area;
        clear_and_fill_dialog(
            dialog_area,
            "Broadcast Global Echo (gecho)",
            theme::WARNING,
            buf,
        );

        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y,
            "Enter announcement to broadcast:",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.gecho_input,
            self.gecho_cursor,
            inner.y + 1,
        );

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(buf, dialog_area, row_y, &GECHO_BUTTONS, 0, mouse_pos);
    }

    pub(super) fn render_connect_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let width = 66.min(area.width.saturating_sub(2));
        let height = 17.min(area.height.saturating_sub(2));
        let dialog_area = Rect {
            x: area.x + (area.width.saturating_sub(width)) / 2,
            y: area.y + (area.height.saturating_sub(height)) / 2,
            width,
            height,
        };

        self.connect_dialog_rect = dialog_area;
        clear_and_fill_dialog(dialog_area, "Connection Settings", theme::PRIMARY, buf);

        let inner_y = dialog_area.y + 1;
        let inner_x = dialog_area.x + 2;
        let field_box_width = 44.min(dialog_area.width.saturating_sub(20) as usize);

        // Row 0: Host / URL
        render_text_field(
            buf,
            inner_x,
            inner_y + 1,
            TextField {
                label: "Host / URL",
                value: &self.connect_dialog.host,
                cursor: self.connect_dialog.host_cursor,
                field_width: field_box_width,
                placeholder: Some("e.g. 127.0.0.1 or mud.oxide.org"),
                is_focused: self.connect_dialog.active_field == ConnectField::Host,
                is_masked: false,
            },
        );

        // Row 1: Port
        render_text_field(
            buf,
            inner_x,
            inner_y + 3,
            TextField {
                label: "Port",
                value: &self.connect_dialog.port,
                cursor: self.connect_dialog.port_cursor,
                field_width: field_box_width,
                placeholder: Some("e.g. 8080"),
                is_focused: self.connect_dialog.active_field == ConnectField::Port,
                is_masked: false,
            },
        );

        // Row 2: Use TLS (WSS/HTTPS)
        render_checkbox(
            buf,
            inner_x,
            inner_y + 5,
            "Use TLS (WSS/HTTPS)",
            self.connect_dialog.tls,
            self.connect_dialog.active_field == ConnectField::Tls,
        );

        // Row 3: API Key
        render_text_field(
            buf,
            inner_x,
            inner_y + 7,
            TextField {
                label: "API Key",
                value: &self.connect_dialog.api_key,
                cursor: self.connect_dialog.api_key_cursor,
                field_width: field_box_width,
                placeholder: Some("(none - optional)"),
                is_focused: self.connect_dialog.active_field == ConnectField::ApiKey,
                is_masked: true,
            },
        );

        // Row 4: Save as Default
        render_checkbox(
            buf,
            inner_x,
            inner_y + 9,
            "Save as default",
            self.connect_dialog.save_default,
            self.connect_dialog.active_field == ConnectField::SaveDefault,
        );

        // Footer buttons: Connect and Cancel (right-aligned)
        let inner_h = dialog_area.height.saturating_sub(2);
        let btn_y = inner_y + inner_h.saturating_sub(2).min(12);
        if btn_y < dialog_area.y + dialog_area.height - 1 {
            render_dialog_buttons(buf, dialog_area, btn_y, &CONNECT_BUTTONS, 0, mouse_pos);
        }

        // Clean keyboard hints (centered, no bracket fatigue)
        if inner_h >= 15 {
            let hint_line = "Tab/↑↓ Field  •  Space Toggle  •  Enter Connect  •  Esc Cancel";
            let hint_len = hint_line.chars().count() as u16;
            let hint_x = dialog_area.x + (dialog_area.width.saturating_sub(hint_len)) / 2;
            buf.set_string(
                hint_x,
                inner_y + 14,
                hint_line,
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
            );
        }
    }

    pub(super) fn render_advance_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);

        self.character_inspector.advance_dialog_rect = dialog_area;
        let target_name = self
            .character_inspector
            .player
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("Player");
        clear_and_fill_dialog(
            dialog_area,
            &format!("Advance {target_name} Level"),
            theme::PRIMARY,
            buf,
        );

        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y,
            "Target level (1 - 50):",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.character_inspector.advance_input,
            self.character_inspector.advance_cursor,
            inner.y + 1,
        );

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(buf, dialog_area, row_y, &ADVANCE_BUTTONS, 0, mouse_pos);
    }

    pub(super) fn render_force_cmd_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);

        self.character_inspector.force_cmd_dialog_rect = dialog_area;
        let target_name = self
            .character_inspector
            .player
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("Player");
        clear_and_fill_dialog(
            dialog_area,
            &format!("Force Command on {target_name}"),
            theme::WARNING,
            buf,
        );

        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y,
            "Enter command to execute as target:",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.character_inspector.force_cmd_input,
            self.character_inspector.force_cmd_cursor,
            inner.y + 1,
        );

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(buf, dialog_area, row_y, &FORCE_CMD_BUTTONS, 0, mouse_pos);
    }

    pub(super) fn render_teleport_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let suggestions = self.teleport_suggestions();
        let extra_h = if suggestions.is_empty() {
            0
        } else {
            suggestions.len() as u16 + 1
        };
        let dialog_area = Rect {
            x: area.x + area.width / 4,
            y: area.y + area.height / 3,
            width: area.width / 2,
            height: (7 + extra_h).min(area.height.saturating_sub(2)),
        };
        self.teleport_dialog_rect = dialog_area;

        let target_name = self.teleport_target.as_deref().unwrap_or("Player");
        clear_and_fill_dialog(
            dialog_area,
            &format!("Teleport {target_name}"),
            theme::PRIMARY,
            buf,
        );

        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y,
            "Target room (e.g. area:room, Tab to complete):",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );

        render_prompt_input(
            buf,
            inner,
            &self.teleport_input,
            self.teleport_cursor,
            inner.y + 1,
        );

        let max_sugg_rows = inner.height.saturating_sub(4) as usize;
        for (i, room_key) in suggestions.iter().take(max_sugg_rows).enumerate() {
            let sy = inner.y + 3 + i as u16;
            let disp: String = format!("  {room_key}")
                .chars()
                .take(inner.width as usize)
                .collect();
            let style = if i == 0 {
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::SURFACE)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK)
            };
            buf.set_string(inner.x, sy, disp, style);
        }

        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(buf, dialog_area, row_y, &TELEPORT_BUTTONS, 0, mouse_pos);
    }

    pub(super) fn render_cancel_shutdown_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);
        self.cancel_shutdown_dialog_rect = dialog_area;
        clear_and_fill_dialog(
            dialog_area,
            "Cancel Scheduled Shutdown",
            theme::WARNING,
            buf,
        );
        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y + 1,
            "Abort the pending server shutdown/restart countdown?",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );
        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(
            buf,
            dialog_area,
            row_y,
            &CANCEL_SHUTDOWN_BUTTONS,
            0,
            mouse_pos,
        );
    }

    pub(super) fn render_staging_commit_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let is_restart = self.staging_state.classification.as_deref() == Some("restart_required");
        let h = if is_restart { 11u16 } else { 7u16 };
        let dialog_area = Rect {
            x: area.x + area.width / 4,
            y: area.y + area.height / 3,
            width: area.width / 2,
            height: h.min(area.height.saturating_sub(2)),
        };
        self.staging_state.commit_dialog_rect = dialog_area;
        clear_and_fill_dialog(dialog_area, "Commit Staged Content", theme::PRIMARY, buf);
        let inner = dialog_inner(dialog_area);
        let summary = format!(
            "Publish +{} ~{} -{} staged change(s) ({})",
            self.staging_state.added.len(),
            self.staging_state.modified.len(),
            self.staging_state.deleted.len(),
            if is_restart {
                "Restart Required"
            } else {
                "Hot-Safe"
            }
        );
        let disp: String = summary.chars().take(inner.width as usize).collect();
        buf.set_string(
            inner.x,
            inner.y,
            disp,
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );
        if is_restart && inner.height >= 7 {
            render_checkbox(
                buf,
                inner.x,
                inner.y + 2,
                "Schedule restart countdown (Space)",
                self.staging_state.commit_auto_restart,
                true,
            );
            if self.staging_state.commit_auto_restart {
                buf.set_string(
                    inner.x,
                    inner.y + 4,
                    "Delay minutes:",
                    Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
                );
                render_prompt_input(
                    buf,
                    inner,
                    &self.staging_state.commit_delay_input,
                    self.staging_state.commit_delay_cursor,
                    inner.y + 5,
                );
            }
        }
        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(
            buf,
            dialog_area,
            row_y,
            &STAGING_COMMIT_BUTTONS,
            0,
            mouse_pos,
        );
    }

    pub(super) fn render_staging_discard_dialog(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let dialog_area = standard_dialog_area(area);
        self.staging_state.discard_dialog_rect = dialog_area;
        clear_and_fill_dialog(
            dialog_area,
            "Discard All Staged Changes",
            theme::DANGER,
            buf,
        );
        let inner = dialog_inner(dialog_area);
        buf.set_string(
            inner.x,
            inner.y + 1,
            "Delete all staged edits in .staging/? This cannot be undone.",
            Style::default().fg(theme::FG).bg(theme::BG_DARK),
        );
        let row_y = inner.y + inner.height.saturating_sub(1);
        render_dialog_buttons(
            buf,
            dialog_area,
            row_y,
            &STAGING_DISCARD_BUTTONS,
            1,
            mouse_pos,
        );
    }

    pub(super) fn render_character_inspector(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let Some(ref p) = self.character_inspector.player else {
            return;
        };

        // Centered modal dialog per Spade UI/UX Design Guide
        let dialog_width = 62.min(area.width);
        let dialog_height = 26.min(area.height);
        let dialog_rect = Rect {
            x: area.x + (area.width.saturating_sub(dialog_width)) / 2,
            y: area.y + (area.height.saturating_sub(dialog_height)) / 2,
            width: dialog_width,
            height: dialog_height,
        };
        self.character_inspector.drawer_rect = dialog_rect;

        let title_str = format!("CHARACTER: {}", p.name);
        clear_and_fill_dialog(dialog_rect, &title_str, theme::PRIMARY, buf);

        if dialog_rect.width < 25 || dialog_rect.height < 15 {
            return;
        }

        let inner_x = dialog_rect.x + 2;
        let mut curr_y = dialog_rect.y + 1;
        let avail_w = dialog_rect.width.saturating_sub(4);
        let footer_y = dialog_rect.y + dialog_rect.height.saturating_sub(2);
        let compact = dialog_rect.height < 26;
        let gap: u16 = if compact { 1 } else { 2 };
        let max_body_y = footer_y.min(buf.area.bottom());

        // 1. Identity section
        buf.set_string(
            inner_x,
            curr_y,
            "Identity",
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        curr_y += 1;

        let id_style_label = Style::default().fg(theme::FG_MUTED);
        let id_style_val = Style::default().fg(theme::FG_BRIGHT);

        if avail_w >= 36 {
            buf.set_string(inner_x, curr_y, "Level: ", id_style_label);
            buf.set_string(inner_x + 7, curr_y, format!("{}", p.level), id_style_val);
            buf.set_string(inner_x + 14, curr_y, "Class: ", id_style_label);
            buf.set_string(inner_x + 21, curr_y, &p.class, id_style_val);
            curr_y += 1;

            buf.set_string(inner_x, curr_y, "Race:  ", id_style_label);
            buf.set_string(inner_x + 7, curr_y, &p.race, id_style_val);
            buf.set_string(inner_x + 14, curr_y, "Proto: ", id_style_label);
            buf.set_string(inner_x + 21, curr_y, &p.protocol, id_style_val);
            curr_y += 1;
        } else {
            let col2_x = inner_x + avail_w / 2;
            buf.set_string(inner_x, curr_y, "Lvl: ", id_style_label);
            buf.set_string(inner_x + 5, curr_y, format!("{}", p.level), id_style_val);
            buf.set_string(col2_x, curr_y, "Cls: ", id_style_label);
            let cls_max = (avail_w.saturating_sub(avail_w / 2 + 5) as usize).max(1);
            let cls_disp: String = p.class.chars().take(cls_max).collect();
            buf.set_string(col2_x + 5, curr_y, &cls_disp, id_style_val);
            curr_y += 1;

            buf.set_string(inner_x, curr_y, "Race: ", id_style_label);
            let race_max = ((avail_w / 2).saturating_sub(6) as usize).max(1);
            let race_disp: String = p.race.chars().take(race_max).collect();
            buf.set_string(inner_x + 6, curr_y, &race_disp, id_style_val);
            buf.set_string(col2_x, curr_y, "Proto: ", id_style_label);
            let proto_max = (avail_w.saturating_sub(avail_w / 2 + 7) as usize).max(1);
            let proto_disp: String = p.protocol.chars().take(proto_max).collect();
            buf.set_string(col2_x + 7, curr_y, &proto_disp, id_style_val);
            curr_y += 1;
        }

        buf.set_string(inner_x, curr_y, "Room:  ", id_style_label);
        let max_room_chars = (avail_w.saturating_sub(7) as usize).max(1);
        let room_disp = if p.room.chars().count() > max_room_chars {
            let truncated: String = p
                .room
                .chars()
                .take(max_room_chars.saturating_sub(1))
                .collect();
            format!("{truncated}…")
        } else {
            p.room.clone()
        };
        buf.set_string(inner_x + 7, curr_y, &room_disp, id_style_val);
        curr_y += 1;

        buf.set_string(inner_x, curr_y, "Idle:  ", id_style_label);
        buf.set_string(
            inner_x + 7,
            curr_y,
            super::render::format_idle_secs(p.idle_secs),
            id_style_val,
        );
        if let Some((tag, color)) = super::render::role_badge(&p.access_level) {
            let role_x = if avail_w >= 36 {
                inner_x + 14
            } else {
                inner_x + avail_w / 2
            };
            buf.set_string(role_x, curr_y, "Role:  ", id_style_label);
            buf.set_string(
                role_x + 7,
                curr_y,
                format!(" {tag} "),
                Style::default()
                    .fg(color)
                    .bg(theme::SURFACE)
                    .add_modifier(Modifier::BOLD),
            );
        }
        curr_y += 2;

        // 2. Vitals gauges
        buf.set_string(
            inner_x,
            curr_y,
            "Vitals",
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        curr_y += 1;

        if let Some(ref err) = self.character_inspector.error {
            let max_chars = (avail_w as usize).max(1);
            let err_disp: String = format!("Error: {err}").chars().take(max_chars).collect();
            buf.set_string(
                inner_x,
                curr_y,
                &err_disp,
                Style::default().fg(theme::DANGER),
            );
            curr_y += 4;
        } else if self.character_inspector.loading && self.character_inspector.health.is_none() {
            buf.set_string(
                inner_x,
                curr_y,
                "Loading character stats...",
                Style::default().fg(theme::FG_MUTED),
            );
            curr_y += 4;
        } else {
            // HP Gauge
            if let Some(v) = self.character_inspector.health {
                let hp_ratio = if v.max > 0 {
                    (v.current as f64 / v.max as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let hp_color = if hp_ratio > 0.5 {
                    theme::POSITIVE
                } else if hp_ratio > 0.25 {
                    theme::WARNING
                } else {
                    theme::DANGER
                };
                Gauge::default()
                    .block(Block::default())
                    .gauge_style(Style::default().fg(hp_color).bg(theme::BG_DARK))
                    .ratio(hp_ratio)
                    .label(format!(
                        "HP: {}/{} ({}%)",
                        v.current,
                        v.max,
                        (hp_ratio * 100.0) as u32
                    ))
                    .render(Rect::new(inner_x, curr_y, avail_w, 1), buf);
            } else {
                buf.set_string(
                    inner_x,
                    curr_y,
                    "HP: —",
                    Style::default().fg(theme::FG_MUTED),
                );
            }
            curr_y += 1;

            // Mana Gauge
            if let Some(v) = self.character_inspector.mana {
                let mp_ratio = if v.max > 0 {
                    (v.current as f64 / v.max as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Gauge::default()
                    .block(Block::default())
                    .gauge_style(Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK))
                    .ratio(mp_ratio)
                    .label(format!(
                        "MP: {}/{} ({}%)",
                        v.current,
                        v.max,
                        (mp_ratio * 100.0) as u32
                    ))
                    .render(Rect::new(inner_x, curr_y, avail_w, 1), buf);
            } else {
                buf.set_string(
                    inner_x,
                    curr_y,
                    "MP: —",
                    Style::default().fg(theme::FG_MUTED),
                );
            }
            curr_y += 1;

            // Stamina Gauge
            if let Some(v) = self.character_inspector.stamina {
                let sp_ratio = if v.max > 0 {
                    (v.current as f64 / v.max as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Gauge::default()
                    .block(Block::default())
                    .gauge_style(Style::default().fg(theme::WARNING).bg(theme::BG_DARK))
                    .ratio(sp_ratio)
                    .label(format!(
                        "SP: {}/{} ({}%)",
                        v.current,
                        v.max,
                        (sp_ratio * 100.0) as u32
                    ))
                    .render(Rect::new(inner_x, curr_y, avail_w, 1), buf);
            } else {
                buf.set_string(
                    inner_x,
                    curr_y,
                    "SP: —",
                    Style::default().fg(theme::FG_MUTED),
                );
            }
            curr_y += gap;
        }

        // 3. Attributes Section
        if curr_y < max_body_y {
            buf.set_string(
                inner_x,
                curr_y,
                "Attributes",
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
            );
            curr_y += 1;

            let attr_lbl = Style::default().fg(theme::FG_MUTED);
            let attr_val = Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD);

            let col1_x = inner_x;
            let col2_x = inner_x + avail_w / 2;

            if let Some(attrs) = self.character_inspector.attributes {
                if curr_y < max_body_y {
                    buf.set_string(col1_x, curr_y, "STR: ", attr_lbl);
                    buf.set_string(
                        col1_x + 5,
                        curr_y,
                        format!("{:<3}", attrs.strength),
                        attr_val,
                    );
                    buf.set_string(col2_x, curr_y, "INT: ", attr_lbl);
                    buf.set_string(
                        col2_x + 5,
                        curr_y,
                        format!("{:<3}", attrs.intelligence),
                        attr_val,
                    );
                    curr_y += 1;
                }
                if curr_y < max_body_y {
                    buf.set_string(col1_x, curr_y, "DEX: ", attr_lbl);
                    buf.set_string(
                        col1_x + 5,
                        curr_y,
                        format!("{:<3}", attrs.dexterity),
                        attr_val,
                    );
                    buf.set_string(col2_x, curr_y, "WIS: ", attr_lbl);
                    buf.set_string(col2_x + 5, curr_y, format!("{:<3}", attrs.wisdom), attr_val);
                    curr_y += 1;
                }
                if curr_y < max_body_y {
                    buf.set_string(col1_x, curr_y, "CON: ", attr_lbl);
                    buf.set_string(
                        col1_x + 5,
                        curr_y,
                        format!("{:<3}", attrs.constitution),
                        attr_val,
                    );
                    buf.set_string(col2_x, curr_y, "CHA: ", attr_lbl);
                    buf.set_string(
                        col2_x + 5,
                        curr_y,
                        format!("{:<3}", attrs.charisma),
                        attr_val,
                    );
                    curr_y += gap;
                }
            } else {
                if curr_y < max_body_y {
                    buf.set_string(
                        inner_x,
                        curr_y,
                        "STR: —   INT: —   DEX: —   WIS: —   CON: —   CHA: —",
                        attr_lbl,
                    );
                }
                curr_y += if compact { 1 } else { 4 };
            }
        }

        // 4. Progression & Economy summary (populated by player.state RPC)
        let mut sheet_parts = Vec::new();
        if let Some(ref g) = self.character_inspector.gold_summary {
            sheet_parts.push(format!("Gold: {g}"));
        }
        if let Some(xp) = self.character_inspector.xp {
            sheet_parts.push(format!("XP: {xp}"));
        }
        if let Some(ref al) = self.character_inspector.alignment {
            sheet_parts.push(format!("Align: {al}"));
        }
        if let Some(q) = self.character_inspector.active_quests_count {
            sheet_parts.push(format!("Quests: {q}"));
        }
        if let (Some(inv), Some(eq)) = (
            self.character_inspector.inventory_count,
            self.character_inspector.equipment_count,
        ) {
            sheet_parts.push(format!("Inv: {inv} Eq: {eq}"));
        }
        if !sheet_parts.is_empty() && curr_y + 2 < max_body_y {
            let line: String = sheet_parts
                .join("  ·  ")
                .chars()
                .take(avail_w as usize)
                .collect();
            buf.set_string(inner_x, curr_y, line, Style::default().fg(theme::FG_MUTED));
            curr_y += gap;
        }

        // 5. Immortal Actions Chips
        self.character_inspector.button_rects.clear();
        let mut last_row_y = curr_y;

        if curr_y + 1 < max_body_y {
            buf.set_string(
                inner_x,
                curr_y,
                "Immortal Actions",
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
            );
            curr_y += 1;

            let action_buttons = [
                (
                    "heal",
                    Button::new("Heal (h)", theme::ButtonVariant::Default),
                ),
                (
                    "revive",
                    Button::new("Revive (r)", theme::ButtonVariant::Default),
                ),
                (
                    "advance",
                    Button::new("Advance (a)", theme::ButtonVariant::Neutral),
                ),
                (
                    "teleport",
                    Button::new("Teleport (t)", theme::ButtonVariant::Neutral),
                ),
                (
                    "force_cmd",
                    Button::new("Force Cmd (m)", theme::ButtonVariant::Neutral),
                ),
                (
                    "kick",
                    Button::new("Kick (k)", theme::ButtonVariant::Destructive),
                ),
            ];

            let btn_row_step: u16 = if compact { 1 } else { 2 };
            if avail_w >= 48 {
                let col_w = avail_w / 3;
                for (idx, (action, btn)) in action_buttons.into_iter().enumerate() {
                    let x = inner_x + (idx % 3) as u16 * col_w;
                    let row_y = curr_y + (idx / 3) as u16 * btn_row_step;
                    if row_y >= max_body_y {
                        continue;
                    }
                    last_row_y = row_y;
                    let is_hovered = mouse_pos.is_some_and(|(col, row)| {
                        row == row_y && col >= x && col < x + btn.width()
                    });
                    let state = if is_hovered {
                        theme::ButtonState::Active
                    } else {
                        theme::ButtonState::Inactive
                    };
                    let rect = btn.render(buf, x, row_y, state);
                    self.character_inspector.button_rects.push((action, rect));
                }
            } else {
                let mut x = inner_x;
                let mut row_y = curr_y;
                for (action, btn) in action_buttons {
                    if x > inner_x && x + btn.width() > inner_x + avail_w {
                        x = inner_x;
                        row_y += btn_row_step;
                    }
                    if row_y >= max_body_y {
                        continue;
                    }
                    last_row_y = row_y;
                    let is_hovered = mouse_pos.is_some_and(|(col, row)| {
                        row == row_y && col >= x && col < x + btn.width()
                    });
                    let state = if is_hovered {
                        theme::ButtonState::Active
                    } else {
                        theme::ButtonState::Inactive
                    };
                    let rect = btn.render(buf, x, row_y, state);
                    self.character_inspector.button_rects.push((action, rect));
                    x += btn.width() + 2;
                }
            }
        }

        // 5. Standard dialog button footer: subtle divider + right-aligned Close button
        if footer_y > last_row_y + 1 && footer_y > dialog_rect.y + 1 {
            let divider_y = footer_y.saturating_sub(1);
            if divider_y < buf.area.bottom() {
                buf.set_string(
                    inner_x,
                    divider_y,
                    "─".repeat(avail_w as usize),
                    theme::border_muted(),
                );
            }
        }
        if footer_y < buf.area.bottom() {
            let close_rects = render_dialog_buttons(
                buf,
                dialog_rect,
                footer_y,
                &[("Close (Esc)", theme::ButtonVariant::Neutral)],
                0,
                mouse_pos,
            );
            if let Some(&r) = close_rects.first() {
                self.character_inspector.button_rects.push(("close", r));
            }
        }
    }
}
