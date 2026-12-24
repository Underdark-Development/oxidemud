use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, List, ListItem, Widget},
};

use crate::components::{split_highlight_utf8, Chip, HintBar, LogStream};
use crate::screens::{has_action_modifier, Screen, ScreenAction};
use crate::theme::{self, ButtonVariant};

pub struct SpadeLogsScreen {
    pub stream: LogStream,
    pub pause_chip_rect: Rect,
    pub clear_chip_rect: Rect,
    pub export_chip_rect: Rect,
    pub logs_rect: Rect,
    action: ScreenAction,
}

impl Default for SpadeLogsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SpadeLogsScreen {
    pub fn new() -> Self {
        SpadeLogsScreen {
            stream: LogStream::new(5000),
            pause_chip_rect: Rect::default(),
            clear_chip_rect: Rect::default(),
            export_chip_rect: Rect::default(),
            logs_rect: Rect::default(),
            action: ScreenAction::None,
        }
    }

    pub fn add_log(&mut self, log: String) {
        let total_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let secs = total_secs % 60;
        let mins = (total_secs / 60) % 60;
        let hours = (total_secs / 3600) % 24;
        let timestamp = format!("{hours:02}:{mins:02}:{secs:02}");
        let formatted = if log.starts_with('[') {
            format!("[{timestamp}] {log}")
        } else {
            format!("[{timestamp}] [INFO] {log}")
        };

        self.stream.push(formatted);
    }

    pub fn clear(&mut self) {
        self.stream.clear();
    }

    pub fn export_logs(&mut self) {
        self.stream.export_to_file("spade-client-logs");
    }

    fn filtered_logs(&self) -> Vec<&String> {
        let q = self.stream.filter_query();
        if q.is_empty() {
            self.stream.logs.iter().collect()
        } else {
            let lower_q = q.to_lowercase();
            self.stream
                .logs
                .iter()
                .filter(|line| line.to_lowercase().contains(&lower_q))
                .collect()
        }
    }

    fn scroll_up(&mut self, amount: usize) {
        let max_scroll = self.filtered_logs().len().saturating_sub(1);
        self.stream.scroll_up(amount, max_scroll);
    }

    fn scroll_down(&mut self, amount: usize) {
        self.stream.scroll_down(amount);
    }
}

fn format_client_log_line(line: &str, filter_query: &str) -> Line<'static> {
    let mut spans = Vec::new();
    let highlight_style = Style::default()
        .bg(theme::PRIMARY)
        .fg(theme::BG)
        .add_modifier(Modifier::BOLD);

    let mut rest = line;
    // 1. Extract first bracket [HH:MM:SS]
    if rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            let ts = &rest[..=end];
            split_highlight_utf8(
                ts,
                filter_query,
                Style::default().fg(theme::FG_MUTED),
                highlight_style,
                &mut spans,
            );
            spans.push(Span::raw(" "));
            rest = rest[end + 1..].trim_start();
        }
    }

    // 2. Extract tag e.g. [NETWORK], [RPC], [ERROR], [WARN], etc.
    if rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            let tag = &rest[..=end];
            let upper = tag.to_uppercase();
            let style = if upper.contains("ERROR") || upper.contains("FAIL") {
                Style::default()
                    .fg(theme::DANGER)
                    .add_modifier(Modifier::BOLD)
            } else if upper.contains("WARN") {
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD)
            } else if upper.contains("RPC") {
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD)
            } else if upper.contains("NETWORK") {
                Style::default()
                    .fg(theme::POSITIVE)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(theme::FG_BRIGHT)
                    .add_modifier(Modifier::BOLD)
            };

            split_highlight_utf8(tag, filter_query, style, highlight_style, &mut spans);
            spans.push(Span::raw(" "));
            rest = rest[end + 1..].trim_start();
        }
    }

    split_highlight_utf8(
        rest,
        filter_query,
        Style::default().fg(theme::FG),
        highlight_style,
        &mut spans,
    );

    Line::from(spans)
}

impl Screen for SpadeLogsScreen {
    fn name(&self) -> &str {
        "Spade Logs"
    }

    fn reload(&mut self) {}

    fn is_editing(&self) -> bool {
        self.stream.filter_active
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if self.stream.filter_active {
            match key.code {
                KeyCode::Esc => {
                    self.stream.filter_input.clear();
                    self.stream.filter_active = false;
                    self.stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Enter => {
                    self.stream.filter_active = false;
                    self.stream.scroll_offset = 0;
                    return true;
                }
                _ => {
                    self.stream.filter_input.handle_key(key);
                    self.stream.scroll_offset = 0;
                    return true;
                }
            }
        }

        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('e') {
            self.export_logs();
            return true;
        }

        match key.code {
            KeyCode::Char('/') if !has_action_modifier(&key) => {
                self.stream.filter_active = true;
                true
            }
            KeyCode::Esc if !self.stream.filter_query().is_empty() => {
                self.stream.filter_input.clear();
                self.stream.scroll_offset = 0;
                true
            }
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.scroll_up(1);
                true
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.scroll_down(1);
                true
            }
            KeyCode::PageUp => {
                self.scroll_up(10);
                true
            }
            KeyCode::PageDown => {
                self.scroll_down(10);
                true
            }
            KeyCode::Home => {
                let total = self.filtered_logs().len();
                self.scroll_up(total);
                true
            }
            KeyCode::End => {
                self.stream.scroll_offset = 0;
                self.stream.paused = false;
                true
            }
            KeyCode::Char(' ') if !has_action_modifier(&key) => {
                self.stream.toggle_pause();
                true
            }
            KeyCode::Char('c') | KeyCode::Char('C') if !has_action_modifier(&key) => {
                self.clear();
                true
            }
            _ => false,
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, _area: Rect) {
        let (col, row) = (mouse.column, mouse.row);

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.scroll_up(3);
            }
            MouseEventKind::ScrollDown => {
                self.scroll_down(3);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let p = self.pause_chip_rect;
                if p.width > 0
                    && col >= p.x
                    && col < p.x + p.width
                    && row >= p.y
                    && row < p.y + p.height
                {
                    self.stream.toggle_pause();
                    return;
                }

                let c = self.clear_chip_rect;
                if c.width > 0
                    && col >= c.x
                    && col < c.x + c.width
                    && row >= c.y
                    && row < c.y + c.height
                {
                    self.clear();
                }

                let e = self.export_chip_rect;
                if e.width > 0
                    && col >= e.x
                    && col < e.x + e.width
                    && row >= e.y
                    && row < e.y + e.height
                {
                    self.export_logs();
                }
            }
            _ => {}
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        if area.width < 10 || area.height < 6 {
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Top title & status bar
                Constraint::Min(4),    // Log stream
                Constraint::Length(1), // Footer bar
            ])
            .split(area);

        self.logs_rect = chunks[1];

        // 1. Header block
        let total = self.filtered_logs().len();
        let raw_total = self.stream.logs.len();
        let header_title = if total == raw_total {
            format!(" SPADE CLIENT LOGS ({total}) ")
        } else {
            format!(" SPADE CLIENT LOGS ({total}/{raw_total}) ")
        };
        let header_block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .title(header_title)
            .title_style(
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
            )
            .border_style(theme::border_accent());
        let header_inner = header_block.inner(chunks[0]);
        Widget::render(header_block, chunks[0], buf);

        // Header controls (Pause chip, Clear chip, Export chip)
        let mut curr_x = header_inner.x;
        let chip_y = header_inner.y;

        // Status indicator
        let status_text = if self.stream.paused {
            " ● PAUSED "
        } else {
            " ● LIVE STREAM "
        };
        let status_color = if self.stream.paused {
            theme::WARNING
        } else {
            theme::POSITIVE
        };
        buf.set_string(
            curr_x,
            chip_y,
            status_text,
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        );
        curr_x += status_text.chars().count() as u16 + 2;

        // Pause / Resume Chip
        let pause_label = if self.stream.paused {
            "Resume"
        } else {
            "Pause"
        };
        let mut pause_chip = Chip::new(pause_label).variant(if self.stream.paused {
            ButtonVariant::Warning
        } else {
            ButtonVariant::Neutral
        });
        let pause_w = pause_chip.width();
        let is_pause_hover =
            mouse_pos.is_some_and(|(c, r)| r == chip_y && c >= curr_x && c < curr_x + pause_w);
        pause_chip = pause_chip.active(is_pause_hover);
        self.pause_chip_rect = pause_chip.render(buf, curr_x, chip_y);
        curr_x += pause_w + 1;

        // Clear Chip
        let mut clear_chip = Chip::new("Clear").variant(ButtonVariant::Destructive);
        let clear_w = clear_chip.width();
        let is_clear_hover =
            mouse_pos.is_some_and(|(c, r)| r == chip_y && c >= curr_x && c < curr_x + clear_w);
        clear_chip = clear_chip.active(is_clear_hover);
        self.clear_chip_rect = clear_chip.render(buf, curr_x, chip_y);
        curr_x += clear_w + 1;

        // Export Chip
        let mut export_chip = Chip::new("Export").variant(ButtonVariant::Neutral);
        let export_w = export_chip.width();
        let is_export_hover =
            mouse_pos.is_some_and(|(c, r)| r == chip_y && c >= curr_x && c < curr_x + export_w);
        export_chip = export_chip.active(is_export_hover);
        self.export_chip_rect = export_chip.render(buf, curr_x, chip_y);
        curr_x += export_w + 1;

        // Toast message or filter prompt on the right of header
        if self.stream.filter_active || !self.stream.filter_query().is_empty() {
            let avail_w = (header_inner.x + header_inner.width).saturating_sub(curr_x + 2);
            if avail_w >= 10 {
                let box_w = avail_w.min(34);
                let qx = header_inner.x + header_inner.width - box_w;
                let filter_rect = Rect::new(qx, chip_y, box_w, 1);
                if self.stream.filter_active {
                    self.stream.filter_input.render(
                        buf,
                        filter_rect,
                        true,
                        Style::default().fg(theme::FG).bg(theme::SURFACE),
                        Style::default().fg(theme::FG_MUTED).bg(theme::SURFACE),
                    );
                } else {
                    let q_preview: String = format!(" Filter: {} ", self.stream.filter_input.text)
                        .chars()
                        .take(box_w as usize)
                        .collect();
                    buf.set_string(
                        qx,
                        chip_y,
                        &q_preview,
                        Style::default()
                            .fg(theme::PRIMARY)
                            .bg(theme::SURFACE)
                            .add_modifier(Modifier::BOLD),
                    );
                }
            }
        } else if let Some((ref msg, t)) = self.stream.toast {
            if t.elapsed().as_secs() < 4 {
                let avail_w = (header_inner.x + header_inner.width).saturating_sub(curr_x + 1);
                let msg_disp: String = msg.chars().take(avail_w as usize).collect();
                let msg_w = msg_disp.chars().count() as u16;
                let toast_x = header_inner.x + header_inner.width.saturating_sub(msg_w);
                buf.set_string(
                    toast_x,
                    chip_y,
                    msg_disp,
                    Style::default()
                        .fg(theme::PRIMARY)
                        .add_modifier(Modifier::BOLD),
                );
            }
        }

        // 2. Log viewport
        let log_block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::border_accent());
        let log_inner = log_block.inner(chunks[1]);
        Widget::render(log_block, chunks[1], buf);

        let visible_h = log_inner.height as usize;
        let max_scroll = total.saturating_sub(visible_h);
        self.stream.scroll_offset = self.stream.scroll_offset.min(max_scroll);

        let start;
        let end;
        if total == 0 {
            start = 0;
            end = 0;
        } else if self.stream.scroll_offset == 0 {
            end = total;
            start = total.saturating_sub(visible_h);
        } else {
            end = total - self.stream.scroll_offset;
            start = end.saturating_sub(visible_h);
        }

        let filter_q = self.stream.filter_query().to_string();
        let filtered = self.filtered_logs();
        let items: Vec<ListItem> = filtered[start..end]
            .iter()
            .map(|l| ListItem::new(format_client_log_line(l, &filter_q)))
            .collect();
        Widget::render(List::new(items), log_inner, buf);

        // 3. Footer Bar
        HintBar::new(&[
            ("F1-F5", "Screens"),
            ("F6", "Back"),
            ("↑↓/PgUp/PgDn", "Scroll"),
            ("/", "Filter"),
            ("Space", "Pause"),
            ("C", "Clear"),
            ("Ctrl+E", "Export"),
        ])
        .render(buf, chunks[2]);
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.action, ScreenAction::None)
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn modal_overlay_active(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_does_not_clear_logs_but_bare_c_still_does() {
        let mut screen = SpadeLogsScreen::new();
        screen.add_log("one".to_string());
        screen.add_log("two".to_string());
        assert_eq!(screen.stream.logs.len(), 2);

        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(!screen.handle_key(ctrl_c));
        assert_eq!(screen.stream.logs.len(), 2, "Ctrl+C must not clear logs");

        let bare_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        assert!(screen.handle_key(bare_c));
        assert_eq!(
            screen.stream.logs.len(),
            0,
            "bare 'c' must still clear logs"
        );
    }
}
