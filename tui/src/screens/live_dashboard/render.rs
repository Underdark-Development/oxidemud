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
    {
        if let Some(space_idx) = rest.find(' ') {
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
    }

    // 2. Check for bracketed tag [TAG]
    if rest.starts_with('[') {
        if let Some(close_bracket) = rest.find(']') {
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
    if area.width > total_right_w + 2 {
        let mut rx = area.x + area.width - pause_w;
        let p_hover = is_chip_hovered(rx, pause_w);
        let pause_state = if log_stream.paused || p_hover {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        log_stream.pause_chip_rect = pause_btn.render(buf, rx, area.y, pause_state);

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

pub(super) fn render_log_filter_prompt(
    area: Rect,
    buf: &mut Buffer,
    filter: &LogFilterState,
    toast: &Option<(String, Instant)>,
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

    if let Some((ref msg, instant)) = toast {
        if instant.elapsed().as_secs() < 4 {
            let toast_text = format!(" {msg} ");
            let toast_style = Style::default()
                .bg(theme::POSITIVE)
                .fg(theme::BG)
                .add_modifier(Modifier::BOLD);
            for (i, ch) in toast_text.chars().enumerate() {
                if let Some(cell) = buf.cell_mut((area.x + i as u16, area.y)) {
                    cell.set_char(ch);
                    cell.set_style(toast_style);
                }
            }
            return;
        }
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
        if cursor >= query.len() && draw_x < area.x + area.width {
            if let Some(cell) = buf.cell_mut((draw_x, area.y)) {
                cell.set_char('█');
                cell.set_style(Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK));
            }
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

        match self.view_mode {
            DashboardView::Dashboard => self.render_dashboard(area, buf, mouse_pos),
            DashboardView::FullLog => self.render_full_log(area, buf, mouse_pos),
        }

        if self.gecho_dialog_open {
            self.render_gecho_dialog(area, buf, mouse_pos);
        }

        if self.kick_dialog_open {
            self.render_kick_dialog(area, buf, mouse_pos);
        }

        if self.shutdown_dialog_open {
            self.render_shutdown_dialog(area, buf, mouse_pos);
        }

        if self.connect_dialog.is_open {
            self.render_connect_dialog(area, buf, mouse_pos);
        }

        if self.character_inspector.is_open {
            self.render_character_inspector(area, buf, mouse_pos);
        }

        if self.character_inspector.advance_dialog_open {
            self.render_advance_dialog(area, buf, mouse_pos);
        }

        if self.character_inspector.force_cmd_dialog_open {
            self.render_force_cmd_dialog(area, buf, mouse_pos);
        }

        if self.teleport_dialog_open {
            self.render_teleport_dialog(area, buf, mouse_pos);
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

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // 0: Top Header Banner
                Constraint::Min(10),   // 1: Middle (Metrics & Players)
                Constraint::Length(8), // 2: Bottom Log Feed
                Constraint::Length(1), // 3: Quick Keybindings Bar
            ])
            .split(area);

        self.header_rect = chunks[0];
        self.logs_rect = chunks[2];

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

        // 2. Middle Row: Offline Connect card OR Adaptive System + Players panes
        if self.status == ConnectionStatus::Disconnected && self.telemetry.is_none() {
            self.metrics_rect = Rect::default();
            self.players_rect = Rect::default();
            self.render_offline_connect_card(chunks[1], buf, mouse_pos);
        } else {
            self.offline_connect_btn_rect = Rect::default();
            let (sys_area, player_area) = if is_small {
                let small_chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(16), Constraint::Min(6)])
                    .split(chunks[1]);
                (small_chunks[0], small_chunks[1])
            } else {
                let wide_chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
                    .split(chunks[1]);
                (wide_chunks[0], wide_chunks[1])
            };

            self.metrics_rect = sys_area;
            self.players_rect = player_area;

            // --- Left/Top: System & Database Health Pane ---
            let sys_block =
                pane_block("System Health", self.focused_pane == DashboardPane::Metrics);
            sys_block.render(sys_area, buf);

            let inner_sys = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(2), // Memory Gauge
                    Constraint::Length(2), // Players Gauge
                    Constraint::Length(2), // Sparkline Tick Drift
                    Constraint::Min(8),    // Stats Summary
                ])
                .split(sys_area);

            // Memory Gauge
            let mem_used = self
                .telemetry
                .as_ref()
                .map(|t| t.memory_used_bytes)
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
            let mem_total_gb = mem_total as f64 / (1024.0 * 1024.0 * 1024.0);
            let mem_color = if mem_ratio > 0.85 {
                theme::DANGER
            } else if mem_ratio > 0.60 {
                theme::WARNING
            } else {
                theme::PRIMARY
            };
            let mem_label = if mem_total > 0 {
                format!(
                    "{:.1} MB / {:.1} GB ({:.1}%)",
                    mem_used_mb,
                    mem_total_gb,
                    mem_ratio * 100.0
                )
            } else {
                "-".to_string()
            };

            Gauge::default()
                .block(Block::default().title("Memory Usage"))
                .gauge_style(Style::default().fg(mem_color).bg(theme::BG_DARK))
                .ratio(mem_ratio)
                .label(mem_label)
                .render(inner_sys[0], buf);

            // Players Gauge
            let players_count = self
                .telemetry
                .as_ref()
                .map(|t| t.players.len())
                .unwrap_or(0);
            let max_cap = self.telemetry.as_ref().map(|t| t.max_clients).unwrap_or(0);
            let (players_ratio, players_label) = if max_cap > 0 {
                (
                    (players_count as f64 / max_cap as f64).min(1.0),
                    format!("{players_count} / {max_cap} Active"),
                )
            } else {
                (0.0, "-".to_string())
            };
            Gauge::default()
                .block(Block::default().title("Active Players"))
                .gauge_style(Style::default().fg(theme::POSITIVE).bg(theme::BG_DARK))
                .ratio(players_ratio)
                .label(players_label)
                .render(inner_sys[1], buf);

            // Tick Drift Sparkline
            let last_drift = self.drift_history.last().copied().unwrap_or(0) as f64 / 10.0;
            let drift_color = if last_drift > 50.0 {
                theme::DANGER
            } else if last_drift > 15.0 {
                theme::WARNING
            } else {
                theme::POSITIVE
            };
            let drift_title = format!("Tick Drift: {:.1}ms", last_drift);
            if inner_sys[2].height >= 2 {
                let bar_y = inner_sys[2].y + 1;
                for x in inner_sys[2].x..inner_sys[2].x + inner_sys[2].width {
                    if let Some(cell) = buf.cell_mut((x, bar_y)) {
                        cell.set_char(' ');
                        cell.set_style(Style::default().bg(theme::BG_DARK));
                    }
                }
            }
            Sparkline::default()
                .block(Block::default().title(drift_title))
                .data(&self.drift_history)
                .style(Style::default().fg(drift_color).bg(theme::BG_DARK))
                .render(inner_sys[2], buf);

            // Stats summary (Clock + WAL + Live + Content)
            let live = self.telemetry.as_ref().map(|t| &t.live);
            let content = self.telemetry.as_ref().map(|t| &t.content);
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

            let live_spans = format_entity_counts(&[
                (live.map(|l| l.rooms).unwrap_or(0), "Rooms"),
                (live.map(|l| l.mobs).unwrap_or(0), "Mobs"),
                (live.map(|l| l.items).unwrap_or(0), "Items"),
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
                    Span::styled("WAL    : ", theme::text_muted()),
                    Span::styled(format!("{wal_kb} KB  ("), theme::text()),
                    Span::styled(dirty_str, Style::default().fg(dirty_color)),
                    Span::styled(")", theme::text()),
                ]),
                Line::from(line_live),
                Line::from(line_content_1),
                Line::from(line_content_2),
                Line::from(line_content_3),
                Line::from(line_content_4),
                Line::from(line_content_5),
            ];
            Paragraph::new(stats_lines)
                .wrap(Wrap { trim: false })
                .render(inner_sys[3], buf);

            // --- Right/Bottom: Online Players Table Pane ---
            let player_title = format!("Online Players ({})", players_count);
            let player_block =
                pane_block(&player_title, self.focused_pane == DashboardPane::Players);

            if players_count == 0 {
                let inner_p = player_block.inner(player_area);
                player_block.render(player_area, buf);
                if inner_p.height > 0 && inner_p.width > 0 {
                    let msg_y = inner_p.y + inner_p.height / 2;
                    Paragraph::new("No players currently online")
                        .alignment(Alignment::Center)
                        .style(theme::text_muted())
                        .render(Rect::new(inner_p.x, msg_y, inner_p.width, 1), buf);
                }
            } else {
                let rows: Vec<Row> = if let Some(ref t) = self.telemetry {
                    t.players
                        .iter()
                        .map(|p| {
                            let mut name_spans = vec![Span::raw(p.name.clone())];
                            if let Some((tag, color)) = role_badge(&p.access_level) {
                                name_spans.push(Span::raw(" "));
                                name_spans.push(Span::styled(
                                    tag,
                                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                                ));
                            }
                            let (hp_txt, hp_style) = format_hp_state(p);
                            Row::new(vec![
                                Cell::from(Line::from(name_spans)),
                                Cell::from(format_character_summary(p)),
                                Cell::from(Span::styled(hp_txt, hp_style)),
                                Cell::from(p.room.clone()),
                                Cell::from(format_idle_secs(p.idle_secs)),
                            ])
                        })
                        .collect()
                } else {
                    Vec::new()
                };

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
                    .block(player_block)
                    .row_highlight_style(
                        Style::default()
                            .bg(theme::SURFACE)
                            .fg(theme::PRIMARY)
                            .add_modifier(Modifier::BOLD),
                    );

                StatefulWidget::render(table, player_area, buf, &mut self.table_state);
            }
        }

        // --- 3. Bottom Panel: Event Log Feed ---
        let log_block = pane_block("Server Logs", self.focused_pane == DashboardPane::Logs);
        let inner_log = log_block.inner(chunks[2]);
        Widget::render(log_block, chunks[2], buf);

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
                    total,
                    raw_total,
                );
            }
        }

        // --- 4. Footer Action Bar ---
        let hints: &[(&str, &str)] = match self.focused_pane {
            DashboardPane::Logs => &[
                ("Tab", "Pane"),
                ("L", "Full Logs"),
                ("/", "Filter"),
                ("Space", "Pause"),
                ("Ctrl+E", "Export"),
                ("[/]", "Tab"),
                ("C", "Settings"),
            ],
            DashboardPane::Players => &[
                ("Tab", "Pane"),
                ("↑/↓", "Select"),
                ("Enter/Click", "Actions"),
                ("I", "Inspect"),
                ("T", "Teleport"),
                ("Shift+K", "Kick"),
                ("C", "Settings"),
            ],
            DashboardPane::Metrics => &[
                ("Tab", "Pane"),
                ("L", "Full Logs"),
                ("G", "Global Echo"),
                ("S", "Shutdown"),
                ("C", "Settings"),
            ],
        };
        HintBar::new(hints).render(buf, chunks[3]);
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
                total,
                self.logs.len(),
            );
            chunks[3]
        } else {
            chunks[2]
        };

        HintBar::new(&[
            ("Tab/Esc", "Dashboard"),
            ("Space", "Pause"),
            ("/", "Filter"),
            ("Ctrl+E", "Export"),
            ("[/]", "Filter Tab"),
            ("Esc", "Clear"),
        ])
        .render(buf, footer_area);
    }
}
