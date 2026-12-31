use ratatui::{
    buffer::Buffer,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Cell, Gauge, List, ListItem, Paragraph, Row, Sparkline,
        StatefulWidget, Table, Widget, Wrap,
    },
};

use std::time::Instant;

use super::*;
use crate::components::{Button, HintBar, Tabs, TabsStyle};
use crate::network::{ConnectionStatus, OnlinePlayerInfo};
use crate::theme::{self, ButtonState, ButtonVariant};

pub(super) const PLAYER_TABLE_CONSTRAINTS: [Constraint; 5] = [
    Constraint::Percentage(22),
    Constraint::Percentage(27),
    Constraint::Length(11),
    Constraint::Fill(1),
    Constraint::Length(8),
];

pub fn role_badge(access_level: &str) -> Option<(&'static str, Color)> {
    match access_level.to_ascii_lowercase().as_str() {
        "admin" => Some(("Admin", theme::DANGER)),
        "god" => Some(("God", theme::PRIMARY)),
        "immortal" => Some(("Imm", theme::PRIMARY)),
        "builder" => Some(("Bldr", theme::WARNING)),
        _ => None,
    }
}

pub(super) fn role_chip_span(access_level: &str, selected_row: bool) -> Option<Span<'static>> {
    let (tag, color) = role_badge(access_level)?;
    let chip_bg = if selected_row {
        theme::BG_DARK
    } else {
        theme::SURFACE
    };
    Some(Span::styled(
        format!(" {tag} "),
        Style::default()
            .fg(color)
            .bg(chip_bg)
            .add_modifier(Modifier::BOLD),
    ))
}

pub fn format_character_summary(p: &OnlinePlayerInfo) -> String {
    format!("L{} {} {}", p.level, p.race, p.class)
}

pub fn format_hp_state(p: &OnlinePlayerInfo) -> (String, Style) {
    if p.is_ghost {
        return (
            "GHOST".to_string(),
            Style::default()
                .fg(theme::DANGER)
                .add_modifier(Modifier::BOLD),
        );
    }
    if p.hp_max > 0 {
        if p.hp_current <= -10 {
            return (
                format!("DEAD ({})", p.hp_current),
                Style::default()
                    .fg(theme::DANGER)
                    .add_modifier(Modifier::BOLD),
            );
        }
        if p.hp_current <= -4 {
            return (
                format!("DYING ({})", p.hp_current),
                Style::default()
                    .fg(theme::DANGER)
                    .add_modifier(Modifier::BOLD),
            );
        }
        if p.hp_current <= 0 {
            return (
                format!("INCAP ({})", p.hp_current),
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD),
            );
        }
        let txt = format!("{}/{}", p.hp_current, p.hp_max);
        let style = if p.hp_current * 2 <= p.hp_max {
            Style::default().fg(theme::WARNING)
        } else {
            Style::default().fg(theme::POSITIVE)
        };
        return (txt, style);
    }
    ("--".to_string(), theme::text_muted())
}

pub fn format_idle_secs(secs: u64) -> String {
    if secs < 5 {
        "active".to_string()
    } else if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn format_uptime_secs(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let rem_s = secs % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m {rem_s}s")
    } else {
        format!("{rem_s}s")
    }
}

pub fn format_bytes_compact(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", bytes / 1024)
    }
}

pub(super) fn format_entity_counts(entries: &[(usize, &str)]) -> Vec<Span<'static>> {
    let mut spans = Vec::with_capacity(entries.len() * 2);
    for (idx, &(count, label)) in entries.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(" · ", theme::text_muted()));
        }
        let style = if count > 0 {
            theme::text()
        } else {
            theme::text_muted()
        };
        spans.push(Span::styled(format!("{count} {label}"), style));
    }
    spans
}

pub(super) fn pane_block(title: &str, focused: bool) -> Block<'static> {
    let base = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "));
    if focused {
        base.title_style(
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        )
        .border_style(theme::border_accent())
    } else {
        base.title_style(Style::default().fg(theme::FG_MUTED))
            .border_style(theme::border_muted())
    }
}

pub fn split_highlight(
    text: &str,
    query: &str,
    base_style: Style,
    highlight_style: Style,
    spans: &mut Vec<Span<'static>>,
) {
    crate::components::split_highlight_utf8(text, query, base_style, highlight_style, spans);
}

pub fn format_log_line(line: &str, filter_query: &str) -> Line<'static> {
    let mut spans = Vec::new();
    let highlight_style = Style::default()
        .bg(theme::PRIMARY)
        .fg(theme::BG)
        .add_modifier(Modifier::BOLD);

    let upper = line.to_uppercase();
    let is_error = upper.contains("ERROR") || upper.contains("FATAL") || upper.contains("CRITICAL");
    let is_warn = !is_error && upper.contains("WARN");
    let is_info = !is_error && !is_warn && upper.contains("INFO");

    let trimmed = line.trim_start();
    let mut rest = trimmed;

    // 1. Check for bracketed or bare timestamp
    if rest.starts_with('[') {
        if let Some(close_bracket) = rest.find(']') {
            let inside = &rest[1..close_bracket];
            if inside.chars().any(|c| c.is_ascii_digit())
                && (inside.contains(':') || inside.contains('-'))
            {
                let tag = &rest[..=close_bracket];
                split_highlight(
                    tag,
                    filter_query,
                    Style::default().fg(theme::FG_MUTED),
                    highlight_style,
                    &mut spans,
                );
                spans.push(Span::raw(" "));
                rest = rest[close_bracket + 1..].trim_start();
            }
        }
    } else if rest.len() >= 19
        && (rest.chars().nth(4) == Some('-') || rest.chars().nth(2) == Some(':'))
        && let Some(space_idx) = rest.find(' ')
    {
        let ts = &rest[..space_idx];
        split_highlight(
            ts,
            filter_query,
            Style::default().fg(theme::FG_MUTED),
            highlight_style,
            &mut spans,
        );
        spans.push(Span::raw(" "));
        rest = rest[space_idx + 1..].trim_start();
    }

    // 2. Check for bracketed tag [TAG]
    if rest.starts_with('[')
        && let Some(close_bracket) = rest.find(']')
    {
        let tag = &rest[..=close_bracket];
        let tag_style = if is_error {
            Style::default()
                .fg(theme::DANGER)
                .add_modifier(Modifier::BOLD)
        } else if is_warn {
            Style::default()
                .fg(theme::WARNING)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        };
        split_highlight(tag, filter_query, tag_style, highlight_style, &mut spans);
        spans.push(Span::raw(" "));
        rest = rest[close_bracket + 1..].trim_start();
    }

    // 3. Body text styling
    let body_style = if is_error {
        Style::default()
            .fg(theme::DANGER)
            .add_modifier(Modifier::BOLD)
    } else if is_warn {
        Style::default().fg(theme::WARNING)
    } else if is_info {
        Style::default().fg(theme::POSITIVE)
    } else {
        Style::default().fg(theme::FG_BRIGHT)
    };

    split_highlight(rest, filter_query, body_style, highlight_style, &mut spans);

    Line::from(spans)
}

pub(super) fn render_log_tab_controls(
    area: Rect,
    buf: &mut Buffer,
    log_stream: &mut LogStreamState,
    total_lines: usize,
    raw_total: usize,
    _visible_height: usize,
    mouse_pos: Option<(u16, u16)>,
) {
    if area.width < 10 || area.height < 1 {
        return;
    }
    log_stream.tab_rects.clear();

    // 1. Render Tabs (Chips) on the left
    let all_tabs = LogFilterTab::all();
    let mut tabs = Tabs::new(
        all_tabs.iter().map(|t| t.label().to_string()).collect(),
        all_tabs.to_vec(),
    )
    .with_variant(TabsStyle::Chips);
    if let Some(active_idx) = all_tabs.iter().position(|&t| t == log_stream.filter_tab) {
        tabs.select(active_idx);
    }
    let tab_rects = tabs.tab_rects(area);
    (&tabs).render(area, buf);
    for (tab, rect) in all_tabs.iter().zip(tab_rects) {
        log_stream.tab_rects.push((*tab, rect));
    }

    // 2. Right-aligned status chips
    let is_chip_hovered = |rx: u16, rw: u16| {
        mouse_pos.is_some_and(|(col, row)| row == area.y && col >= rx && col < rx + rw)
    };

    let pause_btn = if log_stream.paused {
        Button::new("⏸ PAUSED", ButtonVariant::Warning)
    } else {
        Button::new("● LIVE", ButtonVariant::Default)
    };
    let pause_w = pause_btn.width();

    let scroll_text = if total_lines == 0 {
        "Empty".to_string()
    } else if log_stream.scroll_offset == 0 {
        format!("{total_lines}/{total_lines}")
    } else {
        let current = total_lines.saturating_sub(log_stream.scroll_offset);
        format!("{current}/{total_lines} ↑{}L", log_stream.scroll_offset)
    };
    let scroll_chip = Button::new(scroll_text, ButtonVariant::Neutral);
    let scroll_w = scroll_chip.width();

    let filter_label = if !log_stream.filter_text.query.trim().is_empty() {
        format!(
            "Filter (/): \"{}\" — {} / {} lines",
            log_stream.filter_text.query, total_lines, raw_total,
        )
    } else {
        "Filter (/)".to_string()
    };
    let filter_variant =
        if log_stream.filter_text.active || !log_stream.filter_text.query.trim().is_empty() {
            ButtonVariant::Default
        } else {
            ButtonVariant::Neutral
        };
    let filter_btn = Button::new(filter_label, filter_variant);
    let filter_w = filter_btn.width();

    let total_right_w = pause_w + 2 + scroll_w + 2 + filter_w;
    let tabs_right_edge = log_stream
        .tab_rects
        .last()
        .map(|(_, r)| r.x + r.width)
        .unwrap_or(area.x);
    let avail_right = (area.x + area.width).saturating_sub(tabs_right_edge + 2);
    log_stream.pause_chip_rect = Rect::default();
    log_stream.filter_chip_rect = Rect::default();
    if avail_right >= pause_w {
        let mut rx = area.x + area.width - pause_w;
        let p_hover = is_chip_hovered(rx, pause_w);
        let pause_state = if log_stream.paused || p_hover {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        log_stream.pause_chip_rect = pause_btn.render(buf, rx, area.y, pause_state);

        if avail_right >= total_right_w {
            rx = rx.saturating_sub(scroll_w + 2);
            let _ = scroll_chip.render(buf, rx, area.y, ButtonState::Inactive);

            rx = rx.saturating_sub(filter_w + 2);
            let f_hover = is_chip_hovered(rx, filter_w);
            let filter_state = if log_stream.filter_text.active || f_hover {
                ButtonState::Active
            } else {
                ButtonState::Inactive
            };
            log_stream.filter_chip_rect = filter_btn.render(buf, rx, area.y, filter_state);
        }
    }
}

pub(super) fn render_log_filter_prompt(
    area: Rect,
    buf: &mut Buffer,
    filter: &LogFilterState,
    toast: &Option<(String, Instant)>,
    toast_is_error: bool,
    filtered_count: usize,
    raw_total: usize,
) {
    if area.width < 10 || area.height < 1 {
        return;
    }
    for x in area.x..area.x + area.width {
        if let Some(cell) = buf.cell_mut((x, area.y)) {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(theme::BG_DARK));
        }
    }

    if let Some((msg, instant)) = toast
        && instant.elapsed().as_secs() < 4
    {
        let toast_bg = if toast_is_error {
            theme::DANGER
        } else {
            theme::POSITIVE
        };
        let toast_fg = if toast_is_error { theme::FG } else { theme::BG };
        let toast_text: String = format!(" {msg} ")
            .chars()
            .take(area.width as usize)
            .collect();
        let toast_style = Style::default()
            .bg(toast_bg)
            .fg(toast_fg)
            .add_modifier(Modifier::BOLD);
        for (i, ch) in toast_text.chars().enumerate() {
            if let Some(cell) = buf.cell_mut((area.x + i as u16, area.y)) {
                cell.set_char(ch);
                cell.set_style(toast_style);
            }
        }
        return;
    }

    let prompt_prefix = " > ";
    let prefix_style = Style::default()
        .fg(theme::PRIMARY)
        .add_modifier(Modifier::BOLD)
        .bg(theme::BG_DARK);
    for (i, ch) in prompt_prefix.chars().enumerate() {
        if let Some(cell) = buf.cell_mut((area.x + i as u16, area.y)) {
            cell.set_char(ch);
            cell.set_style(prefix_style);
        }
    }

    let input_x = area.x + prompt_prefix.len() as u16;
    let query = &filter.query;
    let cursor = filter.cursor;

    if query.is_empty() {
        let placeholder = "Filter logs... (Enter to apply, Esc to clear)";
        let ph_style = Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK);
        for (i, ch) in placeholder.chars().enumerate() {
            if input_x + i as u16 >= area.x + area.width {
                break;
            }
            if let Some(cell) = buf.cell_mut((input_x + i as u16, area.y)) {
                cell.set_char(ch);
                cell.set_style(ph_style);
            }
        }
        if let Some(cell) = buf.cell_mut((input_x, area.y)) {
            cell.set_char('█');
            cell.set_style(Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK));
        }
    } else {
        let mut draw_x = input_x;
        for (byte_idx, ch) in query.char_indices() {
            if draw_x >= area.x + area.width {
                break;
            }
            let is_cursor = byte_idx == cursor;
            let style = if is_cursor {
                Style::default()
                    .bg(theme::PRIMARY)
                    .fg(theme::BG)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG).bg(theme::BG_DARK)
            };
            if let Some(cell) = buf.cell_mut((draw_x, area.y)) {
                cell.set_char(ch);
                cell.set_style(style);
            }
            draw_x += 1;
        }
        if cursor >= query.len()
            && draw_x < area.x + area.width
            && let Some(cell) = buf.cell_mut((draw_x, area.y))
        {
            cell.set_char('█');
            cell.set_style(Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK));
        }

        let line_info = format!(" [{filtered_count} / {raw_total} lines] ");
        let info_w = line_info.chars().count() as u16;
        if area.width > info_w + 5 {
            let info_x = area.x + area.width - info_w;
            let info_style = Style::default()
                .fg(theme::PRIMARY)
                .bg(theme::BG_DARK)
                .add_modifier(Modifier::BOLD);
            for (i, ch) in line_info.chars().enumerate() {
                if let Some(cell) = buf.cell_mut((info_x + i as u16, area.y)) {
                    cell.set_char(ch);
                    cell.set_style(info_style);
                }
            }
        }
    }
}

impl LiveDashboardScreen {
    pub(super) fn render_inner(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        if area.width < 10 || area.height < 5 {
            return;
        }

        let has_context_menu = self.context_menu.is_some();
        let topmost_dialog: Option<u8> = if self.teleport_dialog_open {
            Some(9)
        } else if self.character_inspector.force_cmd_dialog_open {
            Some(8)
        } else if self.character_inspector.advance_dialog_open {
            Some(7)
        } else if self.connect_dialog.is_open {
            Some(6)
        } else if self.staging_state.discard_dialog_open {
            Some(5)
        } else if self.staging_state.commit_dialog_open {
            Some(4)
        } else if self.cancel_shutdown_dialog_open {
            Some(3)
        } else if self.shutdown_dialog_open {
            Some(2)
        } else if self.kick_dialog_open {
            Some(1)
        } else if self.gecho_dialog_open {
            Some(0)
        } else {
            None
        };
        let has_sub_dialog = topmost_dialog.is_some();
        let bg_mouse = if has_context_menu || has_sub_dialog || self.character_inspector.is_open {
            None
        } else {
            mouse_pos
        };
        let inspector_mouse = if has_context_menu || has_sub_dialog {
            None
        } else {
            mouse_pos
        };
        let dialog_mouse = |idx: u8| {
            if !has_context_menu && topmost_dialog == Some(idx) {
                mouse_pos
            } else {
                None
            }
        };

        match self.view_mode {
            DashboardView::Dashboard => self.render_dashboard(area, buf, bg_mouse),
            DashboardView::FullLog => self.render_full_log(area, buf, bg_mouse),
        }

        // Render Character Inspector first so sub-dialogs triggered from inside it
        // (Kick, Teleport, Advance, Force Command) always render on top.
        if self.character_inspector.is_open {
            self.render_character_inspector(area, buf, inspector_mouse);
        }

        if self.gecho_dialog_open {
            self.render_gecho_dialog(area, buf, dialog_mouse(0));
        }

        if self.kick_dialog_open {
            self.render_kick_dialog(area, buf, dialog_mouse(1));
        }

        if self.shutdown_dialog_open {
            self.render_shutdown_dialog(area, buf, dialog_mouse(2));
        }

        if self.cancel_shutdown_dialog_open {
            self.render_cancel_shutdown_dialog(area, buf, dialog_mouse(3));
        }

        if self.staging_state.commit_dialog_open {
            self.render_staging_commit_dialog(area, buf, dialog_mouse(4));
        }

        if self.staging_state.discard_dialog_open {
            self.render_staging_discard_dialog(area, buf, dialog_mouse(5));
        }

        if self.connect_dialog.is_open {
            self.render_connect_dialog(area, buf, dialog_mouse(6));
        }

        if self.character_inspector.advance_dialog_open {
            self.render_advance_dialog(area, buf, dialog_mouse(7));
        }

        if self.character_inspector.force_cmd_dialog_open {
            self.render_force_cmd_dialog(area, buf, dialog_mouse(8));
        }

        if self.teleport_dialog_open {
            self.render_teleport_dialog(area, buf, dialog_mouse(9));
        }

        if let Some(ref menu) = self.context_menu {
            menu.render(area, buf);
        }
    }

    pub(super) fn render_dashboard(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let is_small = area.width < 100 || area.height < 28;
        let has_shutdown_banner = self
            .telemetry
            .as_ref()
            .and_then(|t| t.shutdown.as_ref())
            .is_some();
        let has_staging_banner = self
            .telemetry
            .as_ref()
            .is_some_and(|t| t.staging.dirty || t.staging.pending_restart);
        let banner_rows = u16::from(has_shutdown_banner) + u16::from(has_staging_banner);
        let cmd_rows = u16::from(self.command_bar.active);

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),           // 0: Top Header Banner
                Constraint::Length(banner_rows), // 1: Conditional Shutdown/Staging banners
                Constraint::Min(10),             // 2: Middle (Metrics & Right Tabbed Pane)
                Constraint::Length(8),           // 3: Bottom Log Feed
                Constraint::Length(cmd_rows),    // 4: Optional ':' Immortal Command Bar
                Constraint::Length(1),           // 5: Quick Keybindings Bar
            ])
            .split(area);

        self.header_rect = chunks[0];
        self.logs_rect = chunks[3];
        self.command_bar.rect = chunks[4];
        self.shutdown_cancel_btn_rect = Rect::default();
        self.staging_review_btn_rect = Rect::default();

        // Render conditional live status banners
        if banner_rows > 0 {
            let mut by = chunks[1].y;
            if let Some(sd) = self.telemetry.as_ref().and_then(|t| t.shutdown.as_ref()) {
                let row = Rect::new(chunks[1].x, by, chunks[1].width, 1);
                for x in row.x..row.x + row.width {
                    if let Some(cell) = buf.cell_mut((x, row.y)) {
                        cell.set_char(' ');
                        cell.set_style(Style::default().bg(theme::DANGER_BG));
                    }
                }
                let mins = sd.remaining_secs / 60;
                let secs = sd.remaining_secs % 60;
                let kind_up = sd.kind.to_ascii_uppercase();
                let txt = format!(" ⚠ {kind_up} IN {mins:02}:{secs:02} — {} ", sd.reason);
                let btn = Button::new("Cancel (X)", ButtonVariant::Destructive);
                let btn_w = btn.width();
                let max_txt = row.width.saturating_sub(btn_w + 2) as usize;
                let disp: String = txt.chars().take(max_txt).collect();
                buf.set_string(
                    row.x,
                    row.y,
                    disp,
                    Style::default()
                        .fg(theme::DANGER)
                        .bg(theme::DANGER_BG)
                        .add_modifier(Modifier::BOLD),
                );
                if row.width > btn_w + 1 {
                    let bx = row.x + row.width - btn_w - 1;
                    self.shutdown_cancel_btn_rect =
                        btn.render(buf, bx, row.y, ButtonState::Inactive);
                }
                by += 1;
            }
            if has_staging_banner && let Some(st) = self.telemetry.as_ref().map(|t| &t.staging) {
                let row = Rect::new(chunks[1].x, by, chunks[1].width, 1);
                for x in row.x..row.x + row.width {
                    if let Some(cell) = buf.cell_mut((x, row.y)) {
                        cell.set_char(' ');
                        cell.set_style(Style::default().bg(theme::SURFACE));
                    }
                }
                let msg = if st.dirty {
                    let cls = match st.classification.as_deref() {
                        Some("restart_required") => "Restart Required",
                        _ => "Hot-Safe",
                    };
                    format!(
                        " ● Staged Content: +{} ~{} -{} ({cls}) ",
                        st.added, st.modified, st.deleted
                    )
                } else {
                    " ⚠ Restart pending for committed structural changes ".to_string()
                };
                let btn = Button::new("Review (P)", ButtonVariant::Warning);
                let btn_w = btn.width();
                let max_txt = row.width.saturating_sub(btn_w + 2) as usize;
                let disp: String = msg.chars().take(max_txt).collect();
                buf.set_string(
                    row.x,
                    row.y,
                    disp,
                    Style::default()
                        .fg(theme::WARNING)
                        .bg(theme::SURFACE)
                        .add_modifier(Modifier::BOLD),
                );
                if row.width > btn_w + 1 {
                    let bx = row.x + row.width - btn_w - 1;
                    self.staging_review_btn_rect =
                        btn.render(buf, bx, row.y, ButtonState::Inactive);
                }
            }
        }

        // 1. Header Box (Server Telemetry Summary)
        let uptime = self.telemetry.as_ref().map(|t| t.uptime_secs).unwrap_or(0);
        let uptime_str = format_uptime_secs(uptime);
        let ping_str = if self.status == ConnectionStatus::Connected {
            format!("{}ms", self.ping_ms)
        } else {
            "--".to_string()
        };

        let wal_kb = self
            .telemetry
            .as_ref()
            .map(|t| t.wal_size_bytes / 1024)
            .unwrap_or(0);

        let (status_badge, status_color) = match self.status {
            ConnectionStatus::Connected => ("● Online", theme::POSITIVE),
            ConnectionStatus::Connecting => ("◐ Connecting", theme::WARNING),
            ConnectionStatus::Disconnected => ("○ Disconnected", theme::DANGER),
        };

        let mut header_spans = vec![
            Span::raw(" "),
            Span::styled(
                status_badge,
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if let Some(ref t) = self.telemetry {
            if !t.realm_name.is_empty() {
                header_spans.push(Span::styled("  │  ", theme::text_muted()));
                header_spans.push(Span::styled(
                    t.realm_name.clone(),
                    Style::default()
                        .fg(theme::PRIMARY)
                        .add_modifier(Modifier::BOLD),
                ));
                if !t.realm_version.is_empty() {
                    header_spans.push(Span::styled(
                        format!(" v{}", t.realm_version),
                        theme::text_muted(),
                    ));
                }
            }
            if !t.engine_version.is_empty() {
                header_spans.push(Span::styled("  │  ", theme::text_muted()));
                header_spans.push(Span::styled(
                    format!("OxideMUD v{}", t.engine_version),
                    theme::text_muted(),
                ));
            }
        }
        header_spans.extend([
            Span::styled("  │  Host: ", theme::text_muted()),
            Span::styled(self.connect_input.clone(), theme::text()),
            Span::styled("  │  Ping: ", theme::text_muted()),
            Span::styled(ping_str, theme::text()),
            Span::styled("  │  Uptime: ", theme::text_muted()),
            Span::styled(uptime_str, theme::text()),
        ]);

        let header_block = pane_block("Server Telemetry", false);
        Paragraph::new(Line::from(header_spans))
            .block(header_block)
            .render(chunks[0], buf);

        // 2. Middle Row: Offline Connect card OR Adaptive System + Right Tabbed Pane
        if self.status == ConnectionStatus::Disconnected && self.telemetry.is_none() {
            self.metrics_rect = Rect::default();
            self.players_rect = Rect::default();
            self.render_offline_connect_card(chunks[2], buf, mouse_pos);
        } else {
            self.offline_connect_btn_rect = Rect::default();
            let (sys_area, player_area) = if is_small {
                let sys_h = chunks[2].height.saturating_sub(6).min(16);
                let small_chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(sys_h), Constraint::Min(6)])
                    .split(chunks[2]);
                (small_chunks[0], small_chunks[1])
            } else {
                let wide_chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
                    .split(chunks[2]);
                (wide_chunks[0], wide_chunks[1])
            };

            self.metrics_rect = sys_area;
            self.players_rect = player_area;

            // --- Left/Top: System & Database Health Pane (non-focusable) ---
            let sys_block = pane_block("System Health", false);
            sys_block.render(sys_area, buf);

            let inner_sys = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(2), // Memory Gauge
                    Constraint::Length(2), // CPU Gauge
                    Constraint::Length(2), // Players Gauge
                    Constraint::Length(2), // Sparkline Tick Drift
                    Constraint::Min(9),    // Stats Summary
                ])
                .split(sys_area);

            // Memory Gauge
            let mem_used = self
                .telemetry
                .as_ref()
                .map(|t| t.memory_used_bytes)
                .unwrap_or(0);
            let peak_mem = self
                .telemetry
                .as_ref()
                .map(|t| t.peak_memory_bytes)
                .unwrap_or(0);
            let mem_total = self
                .telemetry
                .as_ref()
                .map(|t| t.total_memory_bytes)
                .unwrap_or(0);
            let mem_ratio = if mem_total > 0 {
                (mem_used as f64 / mem_total as f64).min(1.0)
            } else {
                0.0
            };
            let mem_used_mb = mem_used as f64 / (1024.0 * 1024.0);
            let peak_mem_mb = peak_mem as f64 / (1024.0 * 1024.0);
            let mem_total_gb = mem_total as f64 / (1024.0 * 1024.0 * 1024.0);
            let mem_color = if mem_ratio > 0.85 {
                theme::DANGER
            } else if mem_ratio > 0.60 {
                theme::WARNING
            } else {
                theme::PRIMARY
            };
            let mem_label = if mem_total > 0 {
                if peak_mem > 0 {
                    format!(
                        "{:.1} MB / {:.1} GB · peak {:.1} MB",
                        mem_used_mb, mem_total_gb, peak_mem_mb
                    )
                } else {
                    format!(
                        "{:.1} MB / {:.1} GB ({:.1}%)",
                        mem_used_mb,
                        mem_total_gb,
                        mem_ratio * 100.0
                    )
                }
            } else {
                "-".to_string()
            };

            Gauge::default()
                .block(Block::default().title("Memory Usage"))
                .gauge_style(Style::default().fg(mem_color).bg(theme::BG_DARK))
                .ratio(mem_ratio)
                .label(mem_label)
                .render(inner_sys[0], buf);

            // CPU Gauge
            let cpu_pct = self
                .telemetry
                .as_ref()
                .map(|t| t.cpu_usage_pct)
                .unwrap_or(0.0);
            let peak_cpu_pct = self
                .telemetry
                .as_ref()
                .map(|t| t.peak_cpu_pct)
                .unwrap_or(0.0);
            let cpu_ratio = (cpu_pct as f64 / 100.0).clamp(0.0, 1.0);
            let cpu_color = if cpu_pct > 80.0 {
                theme::DANGER
            } else if cpu_pct > 50.0 {
                theme::WARNING
            } else {
                theme::POSITIVE
            };
            let cpu_label = if self.telemetry.is_some() {
                if peak_cpu_pct > 0.0 {
                    format!("{:.1}% · peak {:.1}%", cpu_pct, peak_cpu_pct)
                } else {
                    format!("{:.1}%", cpu_pct)
                }
            } else {
                "-".to_string()
            };
            Gauge::default()
                .block(Block::default().title("CPU Usage"))
                .gauge_style(Style::default().fg(cpu_color).bg(theme::BG_DARK))
                .ratio(cpu_ratio)
                .label(cpu_label)
                .render(inner_sys[1], buf);

            // Players Gauge
            let players_count = self
                .telemetry
                .as_ref()
                .map(|t| t.players.len())
                .unwrap_or(0);
            let linkdead_count = self
                .telemetry
                .as_ref()
                .map(|t| t.linkdead_count)
                .unwrap_or(0);
            let lobby_sessions = self
                .telemetry
                .as_ref()
                .map(|t| t.lobby_sessions)
                .unwrap_or(0);
            let max_cap = self.telemetry.as_ref().map(|t| t.max_clients).unwrap_or(0);
            let peak_players = self.telemetry.as_ref().map(|t| t.peak_players).unwrap_or(0);
            let mut extra_player_tags = String::new();
            if linkdead_count > 0 {
                extra_player_tags.push_str(&format!(" · {linkdead_count} LD"));
            }
            if lobby_sessions > 0 {
                extra_player_tags.push_str(&format!(" · {lobby_sessions} lobby"));
            }
            let (players_ratio, players_label) = if max_cap > 0 {
                let lbl = if peak_players > 0 {
                    format!(
                        "{players_count} / {max_cap} Active · peak {peak_players}{extra_player_tags}"
                    )
                } else {
                    format!("{players_count} / {max_cap} Active{extra_player_tags}")
                };
                ((players_count as f64 / max_cap as f64).min(1.0), lbl)
            } else {
                (0.0, "-".to_string())
            };
            Gauge::default()
                .block(Block::default().title("Active Players"))
                .gauge_style(Style::default().fg(theme::POSITIVE).bg(theme::BG_DARK))
                .ratio(players_ratio)
                .label(players_label)
                .render(inner_sys[2], buf);

            // Switchable Telemetry Sparkline (m or click to cycle)
            self.sparkline_rect = inner_sys[3];
            let (spark_data, spark_title, spark_color) = match self.sparkline_metric {
                SparklineMetric::TickDrift => {
                    let last_drift = self.drift_history.last().copied().unwrap_or(0) as f64 / 10.0;
                    let peak_drift = self
                        .telemetry
                        .as_ref()
                        .map(|t| t.pulse_drift_peak_ms)
                        .unwrap_or(0.0);
                    let color = if last_drift > 50.0 {
                        theme::DANGER
                    } else if last_drift > 15.0 {
                        theme::WARNING
                    } else {
                        theme::POSITIVE
                    };
                    let title = if peak_drift > 0.0 {
                        format!(
                            "Tick Drift: {:.1}ms (peak {:.1}ms) [m]",
                            last_drift, peak_drift
                        )
                    } else {
                        format!("Tick Drift: {:.1}ms [m]", last_drift)
                    };
                    (self.drift_history.as_slice(), title, color)
                }
                SparklineMetric::CommandsPerMin => {
                    let last_cpm = self.cmd_rate_history.last().copied().unwrap_or(0);
                    (
                        self.cmd_rate_history.as_slice(),
                        format!("Commands/min: {last_cpm} [m]"),
                        theme::PRIMARY,
                    )
                }
                SparklineMetric::CpuPct => {
                    let last_cpu = self.cpu_history.last().copied().unwrap_or(0) as f64 / 10.0;
                    let color = if last_cpu > 80.0 {
                        theme::DANGER
                    } else if last_cpu > 50.0 {
                        theme::WARNING
                    } else {
                        theme::POSITIVE
                    };
                    (
                        self.cpu_history.as_slice(),
                        format!("CPU History: {:.1}% [m]", last_cpu),
                        color,
                    )
                }
            };
            if inner_sys[3].height >= 2 {
                let bar_y = inner_sys[3].y + 1;
                for x in inner_sys[3].x..inner_sys[3].x + inner_sys[3].width {
                    if let Some(cell) = buf.cell_mut((x, bar_y)) {
                        cell.set_char(' ');
                        cell.set_style(Style::default().bg(theme::BG_DARK));
                    }
                }
            }
            let spark_w = inner_sys[3].width as usize;
            let start = spark_data.len().saturating_sub(spark_w);
            let spark_slice = &spark_data[start..];
            Sparkline::default()
                .block(Block::default().title(spark_title))
                .data(spark_slice)
                .style(Style::default().fg(spark_color).bg(theme::BG_DARK))
                .render(inner_sys[3], buf);

            // Stats summary (Clock + DB + Server + Live + Content)
            let live = self.telemetry.as_ref().map(|t| &t.live);
            let content = self.telemetry.as_ref().map(|t| &t.content);
            let db_size_bytes = self
                .telemetry
                .as_ref()
                .map(|t| t.db_size_bytes)
                .unwrap_or(0);
            let backup_str = match self.telemetry.as_ref().and_then(|t| t.last_backup_age_secs) {
                Some(secs) => format!("{} ago", format_uptime_secs(secs)),
                None => "none".to_string(),
            };
            let total_accounts = self
                .telemetry
                .as_ref()
                .map(|t| t.total_accounts)
                .unwrap_or(0);
            let total_characters = self
                .telemetry
                .as_ref()
                .map(|t| t.total_characters)
                .unwrap_or(0);
            let commands_per_min = self
                .telemetry
                .as_ref()
                .map(|t| t.commands_per_min)
                .unwrap_or(0) as usize;
            let logins_since_boot = self
                .telemetry
                .as_ref()
                .map(|t| t.logins_since_boot)
                .unwrap_or(0) as usize;
            let dirty = self
                .telemetry
                .as_ref()
                .map(|t| t.dirty_entities)
                .unwrap_or(0);
            let game_time = self
                .telemetry
                .as_ref()
                .map(|t| t.game_time.as_str())
                .unwrap_or("N/A");

            let (dirty_str, dirty_color) = if dirty == 0 {
                ("clean".to_string(), theme::POSITIVE)
            } else {
                (format!("{dirty} dirty"), theme::WARNING)
            };

            let server_spans = format_entity_counts(&[
                (total_accounts, "Accts"),
                (total_characters, "Chars"),
                (commands_per_min, "cmds/min"),
                (logins_since_boot, "logins"),
            ]);
            let live_spans = format_entity_counts(&[
                (live.map(|l| l.rooms).unwrap_or(0), "Rooms"),
                (live.map(|l| l.mobs).unwrap_or(0), "Mobs"),
                (live.map(|l| l.items).unwrap_or(0), "Items"),
                (live.map(|l| l.in_combat).unwrap_or(0), "Combat"),
                (live.map(|l| l.corpses).unwrap_or(0), "Corpses"),
                (live.map(|l| l.groups).unwrap_or(0), "Groups"),
                (live.map(|l| l.total_entities).unwrap_or(0), "ECS"),
            ]);
            let content_world_1 = format_entity_counts(&[
                (content.map(|c| c.areas).unwrap_or(0), "Areas"),
                (content.map(|c| c.rooms).unwrap_or(0), "Rooms"),
                (content.map(|c| c.mobs).unwrap_or(0), "Mobs"),
                (content.map(|c| c.items).unwrap_or(0), "Items"),
            ]);
            let content_world_2 = format_entity_counts(&[
                (content.map(|c| c.shops).unwrap_or(0), "Shops"),
                (content.map(|c| c.quests).unwrap_or(0), "Quests"),
                (content.map(|c| c.factions).unwrap_or(0), "Factions"),
            ]);
            let content_char_1 = format_entity_counts(&[
                (content.map(|c| c.races).unwrap_or(0), "Races"),
                (content.map(|c| c.classes).unwrap_or(0), "Classes"),
                (content.map(|c| c.deities).unwrap_or(0), "Deities"),
            ]);
            let content_char_2 = format_entity_counts(&[
                (content.map(|c| c.skills).unwrap_or(0), "Skills"),
                (content.map(|c| c.stances).unwrap_or(0), "Stances"),
                (content.map(|c| c.passives).unwrap_or(0), "Passives"),
            ]);
            let content_gear_spans = format_entity_counts(&[
                (content.map(|c| c.sets).unwrap_or(0), "Sets"),
                (content.map(|c| c.affixes).unwrap_or(0), "Affixes"),
                (content.map(|c| c.recipes).unwrap_or(0), "Recipes"),
                (content.map(|c| c.socials).unwrap_or(0), "Socials"),
            ]);

            let mut line_server = vec![Span::styled("Server : ", theme::text_muted())];
            line_server.extend(server_spans);

            let mut line_live = vec![Span::styled("Live   : ", theme::text_muted())];
            line_live.extend(live_spans);

            let mut line_content_1 = vec![Span::styled("Content: ", theme::text_muted())];
            line_content_1.extend(content_world_1);

            let mut line_content_2 = vec![Span::styled("         ", theme::text_muted())];
            line_content_2.extend(content_world_2);

            let mut line_content_3 = vec![Span::styled("         ", theme::text_muted())];
            line_content_3.extend(content_char_1);

            let mut line_content_4 = vec![Span::styled("         ", theme::text_muted())];
            line_content_4.extend(content_char_2);

            let mut line_content_5 = vec![Span::styled("         ", theme::text_muted())];
            line_content_5.extend(content_gear_spans);

            let stats_lines = vec![
                Line::from(vec![
                    Span::styled("Clock  : ", theme::text_muted()),
                    Span::styled(game_time.to_string(), theme::text_bright()),
                ]),
                Line::from(vec![
                    Span::styled("DB     : ", theme::text_muted()),
                    Span::styled(
                        format!(
                            "{} · WAL {wal_kb} KB (",
                            format_bytes_compact(db_size_bytes)
                        ),
                        theme::text(),
                    ),
                    Span::styled(dirty_str, Style::default().fg(dirty_color)),
                    Span::styled(format!(") · Backup {backup_str}"), theme::text()),
                ]),
                Line::from(line_server),
                Line::from(line_live),
                Line::from(line_content_1),
                Line::from(line_content_2),
                Line::from(line_content_3),
                Line::from(line_content_4),
                Line::from(line_content_5),
            ];
            Paragraph::new(stats_lines)
                .wrap(Wrap { trim: false })
                .render(inner_sys[4], buf);

            // --- Right/Bottom: Tabbed Pane (Players | World & Areas | Staging) ---
            let player_block = pane_block(
                match self.right_pane_tab {
                    RightPaneTab::Players => "Online Players",
                    RightPaneTab::WorldAreas => "World & Areas",
                    RightPaneTab::Staging => "Staged Content",
                },
                self.focused_pane == DashboardPane::Players,
            );
            let inner_right = player_block.inner(player_area);
            player_block.render(player_area, buf);

            self.right_tab_rects.clear();
            let (tabs_area, body_area) = if inner_right.height >= 2 {
                let split = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(1), Constraint::Min(1)])
                    .split(inner_right);
                (split[0], split[1])
            } else {
                (Rect::default(), inner_right)
            };

            if tabs_area.height == 1 {
                let all_tabs = RightPaneTab::all();
                let labels: Vec<String> = all_tabs
                    .iter()
                    .map(|tab| match tab {
                        RightPaneTab::Players => format!("Players ({players_count})"),
                        RightPaneTab::WorldAreas => {
                            let n = self
                                .telemetry
                                .as_ref()
                                .map(|t| t.area_stats.len())
                                .unwrap_or(0);
                            format!("World & Areas ({n})")
                        }
                        RightPaneTab::Staging => {
                            let cnt = self
                                .telemetry
                                .as_ref()
                                .map(|t| t.staging.added + t.staging.modified + t.staging.deleted)
                                .unwrap_or(0);
                            if cnt > 0 {
                                format!("Staging ({cnt})")
                            } else {
                                "Staging".to_string()
                            }
                        }
                    })
                    .collect();
                let mut tabs = Tabs::new(labels, all_tabs.to_vec()).with_variant(TabsStyle::Chips);
                if let Some(active_idx) = all_tabs.iter().position(|&t| t == self.right_pane_tab) {
                    tabs.select(active_idx);
                }
                let rects = tabs.tab_rects(tabs_area);
                (&tabs).render(tabs_area, buf);
                for (tab, rect) in all_tabs.iter().zip(rects) {
                    self.right_tab_rects.push((*tab, rect));
                }
            }

            match self.right_pane_tab {
                RightPaneTab::Players => {
                    self.render_players_tab(body_area, buf);
                }
                RightPaneTab::WorldAreas => {
                    self.render_world_areas_tab(body_area, buf);
                }
                RightPaneTab::Staging => {
                    self.render_staging_tab(body_area, buf, mouse_pos);
                }
            }
        }

        // --- 3. Bottom Panel: Event Log Feed ---
        let log_block = pane_block("Server Logs", self.focused_pane == DashboardPane::Logs);
        let inner_log = log_block.inner(chunks[3]);
        Widget::render(log_block, chunks[3], buf);

        if inner_log.height >= 2 {
            let show_filter_prompt = self.log_filter_prompt_active();

            let log_constraints = if show_filter_prompt && inner_log.height >= 3 {
                vec![
                    Constraint::Length(1), // Top control tabs
                    Constraint::Min(1),    // Log lines
                    Constraint::Length(1), // Search prompt or Toast
                ]
            } else {
                vec![
                    Constraint::Length(1), // Top control tabs
                    Constraint::Min(1),    // Log lines
                ]
            };

            let log_layout = Layout::default()
                .direction(Direction::Vertical)
                .constraints(log_constraints)
                .split(inner_log);

            let visible_h = log_layout[1].height as usize;
            let (slice, total, clamped) = self.log_window(visible_h);
            self.log_stream.scroll_offset = clamped;
            let raw_total = self.logs.len();

            render_log_tab_controls(
                log_layout[0],
                buf,
                &mut self.log_stream,
                total,
                raw_total,
                visible_h,
                mouse_pos,
            );

            let filter_q = &self.log_stream.filter_text.query;
            let items: Vec<ListItem> = slice
                .iter()
                .map(|line| ListItem::new(format_log_line(line, filter_q)))
                .collect();

            Widget::render(List::new(items), log_layout[1], buf);

            if show_filter_prompt && log_layout.len() > 2 {
                render_log_filter_prompt(
                    log_layout[2],
                    buf,
                    &self.log_stream.filter_text,
                    &self.log_stream.toast,
                    self.log_stream.toast_is_error,
                    total,
                    raw_total,
                );
            }
        }

        // --- 4. Optional ':' Immortal Command Bar ---
        if self.command_bar.active && chunks[4].height == 1 {
            let bar = chunks[4];
            for x in bar.x..bar.x + bar.width {
                if let Some(cell) = buf.cell_mut((x, bar.y)) {
                    cell.set_char(' ');
                    cell.set_style(Style::default().bg(theme::BG_DARK));
                }
            }
            buf.set_string(bar.x, bar.y, " : ", theme::prompt_style());
            let input_rect = Rect::new(bar.x + 3, bar.y, bar.width.saturating_sub(3), 1);
            self.command_bar.input.render(
                buf,
                input_rect,
                true,
                Style::default().fg(theme::FG).bg(theme::BG_DARK),
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
            );
        }

        // --- 5. Footer Action Bar ---
        let hints: &[(&str, &str)] = if self.command_bar.active {
            &[("Enter", "Run"), ("↑/↓", "History"), ("Esc", "Close")]
        } else {
            match self.focused_pane {
                DashboardPane::Logs => &[
                    ("Tab", "Pane"),
                    ("L", "Full Logs"),
                    ("/", "Filter"),
                    ("Space", "Pause"),
                    ("Shift+C", "Clear"),
                    ("Ctrl+E", "Export"),
                    (":", "Command"),
                    ("C", "Settings"),
                ],
                DashboardPane::Players => &[
                    ("Tab", "Pane"),
                    ("Enter/Click", "Actions"),
                    ("I", "Inspect"),
                    ("T", "Teleport"),
                    ("P", "Staging"),
                    (":", "Command"),
                    ("G", "Echo"),
                    ("S", "Shutdown"),
                    ("C", "Settings"),
                ],
            }
        };
        HintBar::new(hints).render(buf, chunks[5]);
    }

    fn render_players_tab(&mut self, area: Rect, buf: &mut Buffer) {
        let visible_players: Vec<OnlinePlayerInfo> =
            self.visible_players().into_iter().cloned().collect();
        let players_count = visible_players.len();
        let filter_h = u16::from(self.player_filter.active || !self.player_filter.query.is_empty());
        let (table_area, filter_area) = if filter_h == 1 && area.height >= 2 {
            let split = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(area);
            (split[0], Some(split[1]))
        } else {
            (area, None)
        };

        if players_count == 0 {
            if table_area.height > 0 && table_area.width > 0 {
                let msg = if self.player_filter.query.is_empty() {
                    "No players currently online"
                } else {
                    "No players match filter"
                };
                let msg_y = table_area.y + table_area.height / 2;
                Paragraph::new(msg)
                    .alignment(Alignment::Center)
                    .style(theme::text_muted())
                    .render(Rect::new(table_area.x, msg_y, table_area.width, 1), buf);
            }
        } else {
            let selected_idx = self.table_state.selected();
            let rows: Vec<Row> = visible_players
                .iter()
                .enumerate()
                .map(|(idx, p)| {
                    let is_selected = selected_idx == Some(idx);
                    let chip_bg = if is_selected {
                        theme::BG_DARK
                    } else {
                        theme::SURFACE
                    };
                    let mut name_spans = vec![Span::styled(
                        p.name.clone(),
                        Style::default()
                            .fg(theme::FG_BRIGHT)
                            .add_modifier(Modifier::BOLD),
                    )];
                    if let Some(chip) = role_chip_span(&p.access_level, is_selected) {
                        name_spans.push(Span::raw(" "));
                        name_spans.push(chip);
                    }
                    if p.is_linkdead {
                        name_spans.push(Span::raw(" "));
                        name_spans.push(Span::styled(
                            " LD ",
                            Style::default()
                                .fg(theme::WARNING)
                                .bg(chip_bg)
                                .add_modifier(Modifier::BOLD),
                        ));
                    }
                    if p.in_combat {
                        name_spans.push(Span::raw(" "));
                        name_spans.push(Span::styled(
                            " ⚔ ",
                            Style::default()
                                .fg(theme::DANGER)
                                .bg(chip_bg)
                                .add_modifier(Modifier::BOLD),
                        ));
                    }
                    if p.wizin > 0 {
                        name_spans.push(Span::raw(" "));
                        name_spans.push(Span::styled(
                            format!(" W{} ", p.wizin),
                            Style::default()
                                .fg(theme::PRIMARY)
                                .bg(chip_bg)
                                .add_modifier(Modifier::BOLD),
                        ));
                    }
                    if p.possessing.is_some() {
                        name_spans.push(Span::raw(" "));
                        name_spans.push(Span::styled(
                            " MOB ",
                            Style::default()
                                .fg(theme::WARNING)
                                .bg(chip_bg)
                                .add_modifier(Modifier::BOLD),
                        ));
                    }
                    let (hp_txt, hp_style) = format_hp_state(p);
                    let idle_txt = format_idle_secs(p.idle_secs);
                    let idle_style = if p.idle_secs < 5 {
                        Style::default().fg(theme::POSITIVE)
                    } else {
                        theme::text_muted()
                    };
                    let row = Row::new(vec![
                        Cell::from(Line::from(name_spans)),
                        Cell::from(Span::styled(format_character_summary(p), theme::text())),
                        Cell::from(Span::styled(hp_txt, hp_style)),
                        Cell::from(Span::styled(p.room.clone(), theme::text_muted())),
                        Cell::from(Span::styled(idle_txt, idle_style)),
                    ]);
                    if is_selected {
                        row.style(Style::default().bg(theme::SURFACE))
                    } else {
                        row
                    }
                })
                .collect();

            let mut headers = vec![
                "Player".to_string(),
                "Character".to_string(),
                "HP / State".to_string(),
                "Room".to_string(),
                "Idle".to_string(),
            ];
            if self.player_sort_column < headers.len() {
                headers[self.player_sort_column].push_str(if self.player_sort_ascending {
                    " ▲"
                } else {
                    " ▼"
                });
            }

            let table = Table::new(rows, PLAYER_TABLE_CONSTRAINTS)
                .header(
                    Row::new(headers).style(
                        theme::text()
                            .fg(theme::FG_BRIGHT)
                            .add_modifier(Modifier::BOLD),
                    ),
                )
                .row_highlight_style(Style::default());

            StatefulWidget::render(table, table_area, buf, &mut self.table_state);
        }

        if let Some(f_area) = filter_area {
            render_log_filter_prompt(
                f_area,
                buf,
                &self.player_filter,
                &None,
                false,
                players_count,
                self.telemetry
                    .as_ref()
                    .map(|t| t.players.len())
                    .unwrap_or(0),
            );
        }
    }

    fn render_world_areas_tab(&mut self, area: Rect, buf: &mut Buffer) {
        let Some(ref t) = self.telemetry else {
            Paragraph::new("No telemetry received yet")
                .alignment(Alignment::Center)
                .style(theme::text_muted())
                .render(area, buf);
            return;
        };

        let combats_h = if t.active_combats.is_empty() {
            0
        } else {
            (t.active_combats.len() as u16 + 1).min(5)
        };
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(combats_h)])
            .split(area);

        if t.area_stats.is_empty() {
            Paragraph::new("No active areas")
                .alignment(Alignment::Center)
                .style(theme::text_muted())
                .render(split[0], buf);
        } else {
            let sel = self.area_table_state.selected();
            let rows: Vec<Row> = t
                .area_stats
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let row = Row::new(vec![
                        Cell::from(Span::styled(a.area.clone(), theme::text_bright())),
                        Cell::from(Span::styled(a.players.to_string(), theme::text())),
                        Cell::from(Span::styled(a.mobs.to_string(), theme::text())),
                        Cell::from(Span::styled(
                            a.in_combat.to_string(),
                            if a.in_combat > 0 {
                                Style::default().fg(theme::DANGER)
                            } else {
                                theme::text_muted()
                            },
                        )),
                        Cell::from(Span::styled(a.weather.clone(), theme::text_muted())),
                    ]);
                    if sel == Some(i) {
                        row.style(Style::default().bg(theme::SURFACE))
                    } else {
                        row
                    }
                })
                .collect();
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(1),
                    Constraint::Length(8),
                    Constraint::Length(6),
                    Constraint::Length(7),
                    Constraint::Length(12),
                ],
            )
            .header(
                Row::new(vec!["Area", "Players", "Mobs", "Combat", "Weather"]).style(
                    theme::text()
                        .fg(theme::FG_BRIGHT)
                        .add_modifier(Modifier::BOLD),
                ),
            )
            .row_highlight_style(Style::default());
            StatefulWidget::render(table, split[0], buf, &mut self.area_table_state);
        }

        if combats_h > 0 && split[1].height > 0 {
            let mut items = Vec::new();
            items.push(ListItem::new(Line::from(Span::styled(
                "Active Combats:",
                Style::default()
                    .fg(theme::DANGER)
                    .add_modifier(Modifier::BOLD),
            ))));
            for c in t.active_combats.iter().take((combats_h - 1) as usize) {
                items.push(ListItem::new(Line::from(format!(
                    "  ⚔ {} ({}%) ↔ {} ({}%)  [{}]",
                    c.attacker, c.attacker_hp_pct, c.target, c.target_hp_pct, c.room
                ))));
            }
            Widget::render(List::new(items), split[1], buf);
        }
    }

    fn render_staging_tab(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.staging_state.btn_rects.clear();
        if area.height < 2 || area.width < 12 {
            return;
        }
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .split(area);

        // Header summary line
        let cls_span = match self.staging_state.classification.as_deref() {
            Some("restart_required") => Span::styled(
                " Restart Required ",
                Style::default()
                    .fg(theme::WARNING)
                    .bg(theme::SURFACE)
                    .add_modifier(Modifier::BOLD),
            ),
            Some("hot_safe") => Span::styled(
                " Hot-Safe ",
                Style::default()
                    .fg(theme::POSITIVE)
                    .bg(theme::SURFACE)
                    .add_modifier(Modifier::BOLD),
            ),
            _ => Span::styled(" Clean ", theme::text_muted()),
        };
        let header = Line::from(vec![
            Span::styled("Status: ", theme::text_muted()),
            cls_span,
            Span::styled(
                format!(
                    "  +{} ~{} -{}",
                    self.staging_state.added.len(),
                    self.staging_state.modified.len(),
                    self.staging_state.deleted.len()
                ),
                theme::text(),
            ),
        ]);
        Paragraph::new(header).render(split[0], buf);

        // Diff file list
        if self.staging_state.loading {
            Paragraph::new("Fetching staging status...")
                .style(theme::text_muted())
                .render(split[1], buf);
        } else if let Some(ref err) = self.staging_state.error {
            Paragraph::new(format!("Error: {err}"))
                .style(Style::default().fg(theme::DANGER))
                .render(split[1], buf);
        } else {
            let mut lines: Vec<ListItem> = Vec::new();
            for p in &self.staging_state.added {
                lines.push(ListItem::new(Span::styled(
                    format!(" + {p}"),
                    Style::default().fg(theme::POSITIVE),
                )));
            }
            for p in &self.staging_state.modified {
                lines.push(ListItem::new(Span::styled(
                    format!(" ~ {p}"),
                    Style::default().fg(theme::WARNING),
                )));
            }
            for p in &self.staging_state.deleted {
                lines.push(ListItem::new(Span::styled(
                    format!(" - {p}"),
                    Style::default().fg(theme::DANGER),
                )));
            }
            for r in &self.staging_state.reasons {
                lines.push(ListItem::new(Span::styled(
                    format!(" · {r}"),
                    theme::text_muted(),
                )));
            }
            if lines.is_empty() {
                lines.push(ListItem::new(Span::styled(
                    " No staged changes. Live content matches disk.",
                    theme::text_muted(),
                )));
            }
            let max_scroll = lines.len().saturating_sub(split[1].height as usize);
            if self.staging_state.scroll_offset > max_scroll {
                self.staging_state.scroll_offset = max_scroll;
            }
            let visible_lines: Vec<ListItem> = lines
                .into_iter()
                .skip(self.staging_state.scroll_offset)
                .collect();
            Widget::render(List::new(visible_lines), split[1], buf);
        }

        // Action buttons
        let buttons = [
            ("refresh", Button::new("Refresh", ButtonVariant::Neutral)),
            (
                "commit",
                Button::new("Commit / Publish", ButtonVariant::Default),
            ),
            (
                "discard",
                Button::new("Discard All", ButtonVariant::Destructive),
            ),
        ];
        let mut x = split[2].x;
        let y = split[2].y;
        for (id, btn) in buttons {
            if x + btn.width() > split[2].x + split[2].width {
                break;
            }
            let hovered = mouse_pos.is_some_and(|(c, r)| r == y && c >= x && c < x + btn.width());
            let rect = btn.render(
                buf,
                x,
                y,
                if hovered {
                    ButtonState::Active
                } else {
                    ButtonState::Inactive
                },
            );
            self.staging_state.btn_rects.push((id, rect));
            x += btn.width() + 2;
        }
    }

    fn render_offline_connect_card(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        self.offline_connect_btn_rect = Rect::default();
        if area.width < 20 || area.height < 6 {
            return;
        }
        let card_w = 54u16.min(area.width.saturating_sub(2));
        let card_h = 8u16.min(area.height);
        let card = Rect::new(
            area.x + (area.width.saturating_sub(card_w)) / 2,
            area.y + (area.height.saturating_sub(card_h)) / 2,
            card_w,
            card_h,
        );
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .title(" Live Dashboard — Offline ")
            .title_style(
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
            )
            .border_style(theme::border_accent())
            .style(theme::canvas_style());
        let inner = block.inner(card);
        Widget::render(block, card, buf);

        if inner.height < 4 || inner.width < 12 {
            return;
        }

        let target_msg = format!("Target server: {}", self.connect_input);
        let msg_w = target_msg.chars().count() as u16;
        let msg_x = inner.x + (inner.width.saturating_sub(msg_w)) / 2;
        buf.set_string(msg_x, inner.y + 1, &target_msg, theme::text_muted());

        let btn = Button::new("Connect to Server (C)", ButtonVariant::Default);
        let btn_x = inner.x + (inner.width.saturating_sub(btn.width())) / 2;
        let btn_y = inner.y + 3;
        let hovered =
            mouse_pos.is_some_and(|(c, r)| r == btn_y && c >= btn_x && c < btn_x + btn.width());
        let state = if hovered {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        self.offline_connect_btn_rect = btn.render(buf, btn_x, btn_y, state);

        if inner.height >= 6 {
            let hint = "Press [C] to configure or World → Connect Server";
            let hw = hint.chars().count() as u16;
            let hx = inner.x + (inner.width.saturating_sub(hw)) / 2;
            buf.set_string(hx, inner.y + 5, hint, theme::text_muted());
        }
    }

    pub(super) fn render_full_log(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let show_filter_prompt = self.log_filter_prompt_active();

        let constraints = if show_filter_prompt {
            vec![
                Constraint::Length(3), // Header & Tab controls
                Constraint::Min(5),    // Full log stream
                Constraint::Length(1), // Search prompt or Toast
                Constraint::Length(1), // Footer bar
            ]
        } else {
            vec![
                Constraint::Length(3), // Header & Tab controls
                Constraint::Min(5),    // Full log stream
                Constraint::Length(1), // Footer bar
            ]
        };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area);

        self.logs_rect = chunks[1];

        let total = self.filtered_log_lines().len();

        let header_block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .title(" SERVER LOG VIEW - DIAGNOSTIC STREAM ")
            .title_style(
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
            )
            .border_style(theme::border_accent());
        let header_inner = header_block.inner(chunks[0]);
        Widget::render(header_block, chunks[0], buf);

        render_log_tab_controls(
            header_inner,
            buf,
            &mut self.log_stream,
            total,
            self.logs.len(),
            chunks[1].height.saturating_sub(2) as usize,
            mouse_pos,
        );

        let log_block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .style(theme::border_accent());
        let log_inner = log_block.inner(chunks[1]);
        Widget::render(log_block, chunks[1], buf);

        let visible_h = log_inner.height as usize;
        let (slice, _, clamped) = self.log_window(visible_h);
        self.log_stream.scroll_offset = clamped;

        let filter_q = &self.log_stream.filter_text.query;
        let items: Vec<ListItem> = slice
            .iter()
            .map(|line| ListItem::new(format_log_line(line, filter_q)))
            .collect();

        Widget::render(List::new(items), log_inner, buf);

        let footer_area = if show_filter_prompt {
            render_log_filter_prompt(
                chunks[2],
                buf,
                &self.log_stream.filter_text,
                &self.log_stream.toast,
                self.log_stream.toast_is_error,
                total,
                self.logs.len(),
            );
            chunks[3]
        } else {
            chunks[2]
        };

        let full_log_hints: &[(&str, &str)] = if self.log_stream.filter_text.query.trim().is_empty()
        {
            &[
                ("Tab/Esc", "Dashboard"),
                ("Space", "Pause"),
                ("/", "Filter"),
                ("C", "Clear Logs"),
                ("Ctrl+E", "Export"),
                ("[/]", "Tab"),
            ]
        } else {
            &[
                ("Esc", "Clear Filter"),
                ("Tab", "Dashboard"),
                ("Space", "Pause"),
                ("/", "Filter"),
                ("C", "Clear Logs"),
                ("Ctrl+E", "Export"),
                ("[/]", "Tab"),
            ]
        };
        HintBar::new(full_log_hints).render(buf, footer_area);
    }
}
