use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthChar;

use crate::theme;

/// Width of the line-number gutter (right-aligned number + separator).
const GUTTER_WIDTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Structured,
    RawToml,
}

/// Syntax/validation flavor for the raw editor.
///
/// Defaults to [`Mode::Toml`] to preserve the existing entity-editor behavior.
/// Plain text and Rhai are used by text-file and script editing surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// TOML with schema validation and TOML syntax highlighting.
    Toml,
    /// Plain text with no validation and neutral highlighting.
    Text,
    /// Rhai with keyword highlighting and no TOML validation.
    Rhai,
}

#[derive(Debug, Clone)]
pub struct RawEditorError {
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub is_syntax: bool,
}

pub struct RawTomlEditor {
    pub lines: Vec<String>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll: usize,
    pub error: Option<RawEditorError>,
    pub dirty: bool,
    pub undo_stack: Vec<(Vec<String>, usize, usize)>,
    pub redo_stack: Vec<(Vec<String>, usize, usize)>,
    pub selection_start: Option<(usize, usize)>,
    pub selection_end: Option<(usize, usize)>,
    pub is_selecting: bool,
    pub clipboard: String,
    /// Format flavor controlling validation and highlighting.
    pub mode: Mode,
}

impl Default for RawTomlEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl RawTomlEditor {
    pub fn new() -> Self {
        RawTomlEditor {
            lines: vec![String::new()],
            cursor_line: 0,
            cursor_col: 0,
            scroll: 0,
            error: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            selection_start: None,
            selection_end: None,
            is_selecting: false,
            clipboard: String::new(),
            mode: Mode::Toml,
        }
    }

    /// Construct an editor configured for the given format mode.
    pub fn for_mode(mode: Mode) -> Self {
        let mut editor = RawTomlEditor::new();
        editor.mode = mode;
        editor
    }

    /// Whether this editor validates its content (TOML mode only).
    pub fn validates(&self) -> bool {
        self.mode == Mode::Toml
    }

    pub fn set_content(&mut self, content: &str) {
        let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
        self.lines = if lines.is_empty() {
            vec![String::new()]
        } else {
            lines
        };
        self.cursor_line = 0;
        self.cursor_col = 0;
        self.scroll = 0;
        self.error = None;
        self.dirty = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
    }

    pub fn to_string_content(&self) -> String {
        self.lines.join("\n")
    }

    /// Number of characters (not bytes) in the given line.
    fn char_len(&self, line: usize) -> usize {
        self.lines[line].chars().count()
    }

    /// Byte offset of a char index in a line, clamped to the end of the line.
    fn byte_offset(&self, line: usize, char_idx: usize) -> usize {
        self.lines[line]
            .char_indices()
            .nth(char_idx)
            .map(|(byte, _)| byte)
            .unwrap_or(self.lines[line].len())
    }

    /// Terminal display cells consumed by the first `char_idx` chars of a line.
    fn display_col(&self, line: usize, char_idx: usize) -> usize {
        self.lines[line]
            .chars()
            .take(char_idx)
            .map(|c| c.width().unwrap_or(0))
            .sum()
    }

    /// Nearest char-index boundary for a terminal column click position.
    ///
    /// Clicks never land mid-char; the column maps to the char that starts at
    /// or just after that display cell.
    fn char_index_at_display_col(&self, line: usize, col: usize) -> usize {
        let mut width = 0usize;
        for (i, c) in self.lines[line].chars().enumerate() {
            let w = c.width().unwrap_or(0);
            if col < width + w {
                return i;
            }
            width += w;
        }
        self.char_len(line)
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 50 {
            self.undo_stack.remove(0);
        }
        self.undo_stack
            .push((self.lines.clone(), self.cursor_line, self.cursor_col));
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) {
        if let Some((lines, cl, cc)) = self.undo_stack.pop() {
            self.redo_stack
                .push((self.lines.clone(), self.cursor_line, self.cursor_col));
            self.lines = lines;
            self.cursor_line = cl;
            self.cursor_col = cc;
            self.dirty = true;
            self.ensure_cursor_visible();
        }
    }

    pub fn redo(&mut self) {
        if let Some((lines, cl, cc)) = self.redo_stack.pop() {
            self.undo_stack
                .push((self.lines.clone(), self.cursor_line, self.cursor_col));
            self.lines = lines;
            self.cursor_line = cl;
            self.cursor_col = cc;
            self.dirty = true;
            self.ensure_cursor_visible();
        }
    }

    pub fn get_selection_range(&self) -> Option<((usize, usize), (usize, usize))> {
        let start = self.selection_start?;
        let end = self.selection_end?;
        if start == end {
            return None;
        }
        if start <= end {
            Some((start, end))
        } else {
            Some((end, start))
        }
    }

    pub fn copy_selection(&mut self) {
        if let Some((start, end)) = self.get_selection_range() {
            let mut extracted = Vec::new();
            for l in start.0..=end.0 {
                if l >= self.lines.len() {
                    break;
                }
                let line_str = &self.lines[l];
                let c_start_byte = if l == start.0 {
                    self.byte_offset(l, start.1)
                } else {
                    0
                };
                let c_end_byte = if l == end.0 {
                    self.byte_offset(l, end.1)
                } else {
                    line_str.len()
                };
                if c_start_byte < c_end_byte {
                    extracted.push(line_str[c_start_byte..c_end_byte].to_string());
                }
            }
            self.clipboard = extracted.join("\n");
        } else if self.cursor_line < self.lines.len() {
            self.clipboard = self.lines[self.cursor_line].clone();
        }
    }

    pub fn cut_selection(&mut self) {
        self.copy_selection();
        if let Some((start, end)) = self.get_selection_range() {
            self.push_undo();
            if start.0 == end.0 {
                let s = self.byte_offset(start.0, start.1);
                let e = self.byte_offset(start.0, end.1);
                self.lines[start.0].drain(s..e);
                self.cursor_col = start.1;
            } else {
                let last_idx = end.0.min(self.lines.len() - 1);
                let remaining =
                    self.lines[start.0][..self.byte_offset(start.0, start.1)].to_string();
                let end_rem = self.lines[last_idx][self.byte_offset(last_idx, end.1)..].to_string();
                let mut joined = remaining;
                joined.push_str(&end_rem);
                for _ in start.0..end.0 {
                    if start.0 + 1 < self.lines.len() {
                        self.lines.remove(start.0 + 1);
                    }
                }
                self.lines[start.0] = joined;
                self.cursor_line = start.0;
                self.cursor_col = start.1;
            }
            self.selection_start = None;
            self.selection_end = None;
            self.dirty = true;
        }
    }

    pub fn paste_clipboard(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        self.push_undo();
        let clip_lines: Vec<&str> = self.clipboard.lines().collect();
        if clip_lines.len() == 1 {
            let byte = self.byte_offset(self.cursor_line, self.cursor_col);
            self.lines[self.cursor_line].insert_str(byte, clip_lines[0]);
            self.cursor_col += clip_lines[0].chars().count();
        } else if !clip_lines.is_empty() {
            let byte = self.byte_offset(self.cursor_line, self.cursor_col);
            let remainder = self.lines[self.cursor_line].split_off(byte);
            self.lines[self.cursor_line].push_str(clip_lines[0]);
            for cl in clip_lines.iter().skip(1) {
                self.cursor_line += 1;
                self.lines.insert(self.cursor_line, cl.to_string());
            }
            self.cursor_col = self.char_len(self.cursor_line);
            self.lines[self.cursor_line].push_str(&remainder);
        }
        self.dirty = true;
        self.ensure_cursor_visible();
    }

    pub fn handle_key(&mut self, key: ratatui::crossterm::event::KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};

        let mods = key.modifiers;

        if mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::SUPER) {
            match key.code {
                KeyCode::Char('z') | KeyCode::Char('Z') | KeyCode::Char('\u{1a}') => {
                    if mods.contains(KeyModifiers::SHIFT) || key.code == KeyCode::Char('Z') {
                        self.redo();
                    } else {
                        self.undo();
                    }
                    return true;
                }
                KeyCode::Char('y')
                | KeyCode::Char('Y')
                | KeyCode::Char('\u{19}')
                | KeyCode::Char('r')
                | KeyCode::Char('R')
                | KeyCode::Char('\u{12}') => {
                    self.redo();
                    return true;
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    self.copy_selection();
                    return true;
                }
                KeyCode::Char('x') | KeyCode::Char('X') => {
                    self.cut_selection();
                    return true;
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    self.paste_clipboard();
                    return true;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Up => {
                if self.cursor_line > 0 {
                    self.cursor_line -= 1;
                    self.clamp_cursor_col();
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Down => {
                if self.cursor_line + 1 < self.lines.len() {
                    self.cursor_line += 1;
                    self.clamp_cursor_col();
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Left => {
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                } else if self.cursor_line > 0 {
                    self.cursor_line -= 1;
                    self.cursor_col = self.char_len(self.cursor_line);
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Right => {
                let line_len = self.char_len(self.cursor_line);
                if self.cursor_col < line_len {
                    self.cursor_col += 1;
                } else if self.cursor_line + 1 < self.lines.len() {
                    self.cursor_line += 1;
                    self.cursor_col = 0;
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Home => {
                self.cursor_col = 0;
                true
            }
            KeyCode::End => {
                self.cursor_col = self.char_len(self.cursor_line);
                true
            }
            KeyCode::PageUp => {
                self.cursor_line = self.cursor_line.saturating_sub(10);
                self.clamp_cursor_col();
                self.ensure_cursor_visible();
                true
            }
            KeyCode::PageDown => {
                self.cursor_line = (self.cursor_line + 10).min(self.lines.len().saturating_sub(1));
                self.clamp_cursor_col();
                self.ensure_cursor_visible();
                true
            }
            KeyCode::Char(c) if !crate::screens::has_action_modifier(&key) => {
                self.push_undo();
                let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                self.lines[self.cursor_line].insert(byte, c);
                self.cursor_col += 1;
                self.dirty = true;
                true
            }
            KeyCode::Backspace => {
                if self.cursor_col > 0 {
                    self.push_undo();
                    let byte = self.byte_offset(self.cursor_line, self.cursor_col - 1);
                    self.lines[self.cursor_line].remove(byte);
                    self.cursor_col -= 1;
                    self.dirty = true;
                } else if self.cursor_line > 0 {
                    self.push_undo();
                    let cur_line = self.lines.remove(self.cursor_line);
                    self.cursor_line -= 1;
                    self.cursor_col = self.char_len(self.cursor_line);
                    self.lines[self.cursor_line].push_str(&cur_line);
                    self.dirty = true;
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Delete => {
                let line_len = self.char_len(self.cursor_line);
                if self.cursor_col < line_len {
                    self.push_undo();
                    let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                    self.lines[self.cursor_line].remove(byte);
                    self.dirty = true;
                } else if self.cursor_line + 1 < self.lines.len() {
                    self.push_undo();
                    let next_line = self.lines.remove(self.cursor_line + 1);
                    self.lines[self.cursor_line].push_str(&next_line);
                    self.dirty = true;
                }
                true
            }
            KeyCode::Enter => {
                self.push_undo();
                let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                let remainder = self.lines[self.cursor_line].split_off(byte);
                self.cursor_line += 1;
                self.lines.insert(self.cursor_line, remainder);
                self.cursor_col = 0;
                self.dirty = true;
                self.ensure_cursor_visible();
                true
            }
            _ => false,
        }
    }

    fn clamp_cursor_col(&mut self) {
        let line_len = self.char_len(self.cursor_line);
        if self.cursor_col > line_len {
            self.cursor_col = line_len;
        }
    }

    fn ensure_cursor_visible(&mut self) {
        if self.cursor_line < self.scroll {
            self.scroll = self.cursor_line;
        }
    }

    pub fn handle_mouse(
        &mut self,
        mouse: ratatui::crossterm::event::MouseEvent,
        area: Rect,
    ) -> bool {
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};

        if mouse.column < area.x
            || mouse.column >= area.x + area.width
            || mouse.row < area.y
            || mouse.row >= area.y + area.height
        {
            return false;
        }

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let rel_row = (mouse.row as usize).saturating_sub(area.y as usize);
                let target_line = self.scroll + rel_row;
                if target_line < self.lines.len() {
                    self.cursor_line = target_line;
                    let text_start_x = area.x as usize + GUTTER_WIDTH + 1;
                    let rel_col = (mouse.column as usize).saturating_sub(text_start_x);
                    self.cursor_col = self.char_index_at_display_col(self.cursor_line, rel_col);
                    self.selection_start = Some((self.cursor_line, self.cursor_col));
                    self.selection_end = Some((self.cursor_line, self.cursor_col));
                    self.is_selecting = true;
                    self.ensure_cursor_visible();
                }
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.is_selecting {
                    let rel_row = (mouse.row as usize).saturating_sub(area.y as usize);
                    let target_line =
                        (self.scroll + rel_row).min(self.lines.len().saturating_sub(1));
                    let text_start_x = area.x as usize + GUTTER_WIDTH + 1;
                    let rel_col = (mouse.column as usize).saturating_sub(text_start_x);
                    let target_col = self.char_index_at_display_col(target_line, rel_col);
                    self.selection_end = Some((target_line, target_col));
                    self.cursor_line = target_line;
                    self.cursor_col = target_col;
                }
                true
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.is_selecting = false;
                true
            }
            MouseEventKind::ScrollUp => {
                self.scroll = self.scroll.saturating_sub(3);
                true
            }
            MouseEventKind::ScrollDown => {
                if self.scroll + 3 < self.lines.len() {
                    self.scroll += 3;
                }
                true
            }
            _ => false,
        }
    }

    /// Validate TOML syntax/schema and update the stored error. No-op in
    /// non-TOML modes where no validation is expected.
    pub fn validate_with_schema<F>(&mut self, schema_validator: F)
    where
        F: FnOnce(&str) -> Result<(), toml::de::Error>,
    {
        if !self.validates() {
            self.error = None;
            return;
        }
        let content = self.to_string_content();
        match toml::from_str::<toml::Value>(&content) {
            Ok(_) => {
                if let Err(e) = schema_validator(&content) {
                    let (line, col) = if let Some(span) = e.span() {
                        byte_offset_to_line_col(&content, span.start)
                    } else {
                        (0, 0)
                    };
                    self.error = Some(RawEditorError {
                        line,
                        col,
                        message: e.to_string(),
                        is_syntax: false,
                    });
                } else {
                    self.error = None;
                }
            }
            Err(e) => {
                let (line, col) = if let Some(span) = e.span() {
                    byte_offset_to_line_col(&content, span.start)
                } else {
                    (0, 0)
                };
                self.error = Some(RawEditorError {
                    line,
                    col,
                    message: e.to_string(),
                    is_syntax: true,
                });
            }
        }
    }

    pub fn validate_and_update_error(&mut self) {
        self.validate_with_schema(|_| Ok(()));
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, is_focused: bool) {
        if area.width < 5 || area.height < 2 {
            return;
        }

        let num_width: u16 = GUTTER_WIDTH as u16;
        let editor_width = area.width.saturating_sub(num_width + 1);

        let visible_lines = (area.height as usize).saturating_sub(1); // reserve 1 row for status line
        if self.cursor_line >= self.scroll + visible_lines {
            self.scroll = self.cursor_line.saturating_sub(visible_lines - 1);
        }

        for r in 0..visible_lines {
            let line_idx = self.scroll + r;
            let y = area.y + r as u16;

            if line_idx >= self.lines.len() {
                break;
            }

            let is_cur_line = line_idx == self.cursor_line;
            let line_text = &self.lines[line_idx];

            // Render line number gutter
            let num_str = format!("{:>3} │", line_idx + 1);
            let num_style = if is_cur_line {
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::FG_FAINT)
            };
            buf.set_string(area.x, y, &num_str, num_style);

            // Render syntax highlighted content
            let x_start = area.x + num_width + 1;
            let mut spans = match self.mode {
                Mode::Toml => highlight_toml_line(line_text),
                Mode::Rhai => highlight_rhai_line(line_text),
                Mode::Text => vec![Span::raw(line_text.clone())],
            };

            // Check if error is on this line
            let mut line_error = None;
            if let Some(ref err) = self.error {
                if err.line == line_idx {
                    line_error = Some(err.clone());
                }
            }

            if let Some(err) = line_error {
                let err_style = if err.is_syntax {
                    Style::default()
                        .fg(theme::DANGER)
                        .add_modifier(Modifier::UNDERLINED | Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(theme::WARNING)
                        .add_modifier(Modifier::UNDERLINED | Modifier::BOLD)
                };

                // Underline the offending column / word or entire line if column is 0
                for span in spans.iter_mut() {
                    span.style = span.style.patch(err_style);
                }

                let badge_style = if err.is_syntax {
                    Style::default().fg(theme::FG).bg(theme::DANGER)
                } else {
                    Style::default().fg(theme::BG).bg(theme::WARNING)
                };

                spans.push(Span::styled(format!("  [ {} ]", err.message), badge_style));
            }

            let line = Line::from(spans);
            buf.set_line(x_start, y, &line, editor_width);

            // Render selection highlight overlay
            if let Some((s_pos, e_pos)) = self.get_selection_range() {
                if line_idx >= s_pos.0 && line_idx <= e_pos.0 {
                    let s_col = if line_idx == s_pos.0 { s_pos.1 } else { 0 };
                    let e_col = if line_idx == e_pos.0 {
                        e_pos.1
                    } else {
                        self.char_len(line_idx)
                    };
                    for col in s_col..e_col {
                        let sel_x = x_start + self.display_col(line_idx, col) as u16;
                        if sel_x < area.x + area.width {
                            if let Some(cell) = buf.cell_mut((sel_x, y)) {
                                cell.set_bg(theme::FG_FAINT);
                                cell.set_fg(theme::FG);
                            }
                        }
                    }
                }
            }

            // Render text cursor if focused
            if is_focused && is_cur_line {
                let cursor_x = x_start + self.display_col(self.cursor_line, self.cursor_col) as u16;
                if cursor_x < area.x + area.width {
                    if let Some(cell) = buf.cell_mut((cursor_x, y)) {
                        cell.set_bg(Color::White);
                        cell.set_fg(Color::Black);
                    }
                }
            }
        }

        // Render editor footer line
        let footer_y = area.y + area.height - 1;
        let status_msg = if let Some(ref err) = self.error {
            format!(
                " Line {}, Col {} | ERR: {} ",
                self.cursor_line + 1,
                self.cursor_col + 1,
                err.message
            )
        } else if self.validates() {
            format!(
                " Line {}, Col {} | TOML Valid ",
                self.cursor_line + 1,
                self.cursor_col + 1
            )
        } else {
            format!(
                " Line {}, Col {} ",
                self.cursor_line + 1,
                self.cursor_col + 1
            )
        };
        let status_style = if self.error.is_some() {
            Style::default().fg(theme::FG).bg(theme::DANGER)
        } else {
            Style::default().fg(theme::FG_MUTED).bg(theme::PANEL)
        };
        buf.set_string(area.x, footer_y, &status_msg, status_style);

        // Render TooltipPopup overlay if cursor is on error line
        if let Some(ref err) = self.error {
            let vis_line = err.line.saturating_sub(self.scroll);
            if err.line >= self.scroll && vis_line < visible_lines {
                let err_y = area.y + vis_line as u16;
                if self.cursor_line == err.line {
                    crate::components::TooltipPopup::render(
                        buf,
                        area,
                        area.x + GUTTER_WIDTH as u16,
                        err_y,
                        &err.message,
                        err.is_syntax,
                    );
                }
            }
        }
    }
}

fn byte_offset_to_line_col(text: &str, target_offset: usize) -> (usize, usize) {
    let mut current_offset = 0;
    for (line_idx, line) in text.lines().enumerate() {
        let line_len = line.len() + 1; // +1 for newline
        if current_offset + line_len > target_offset {
            let col = target_offset.saturating_sub(current_offset);
            return (line_idx, col);
        }
        current_offset += line_len;
    }
    (0, 0)
}

fn highlight_toml_line(line: &str) -> Vec<Span<'static>> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return vec![Span::styled(
            line.to_string(),
            Style::default().fg(Color::Indexed(242)),
        )];
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return vec![Span::styled(
            line.to_string(),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )];
    }

    if let Some((key, val)) = line.split_once('=') {
        vec![
            Span::styled(key.to_string(), Style::default().fg(Color::Yellow)),
            Span::styled("=", Style::default().fg(Color::Indexed(245))),
            highlight_toml_value(val),
        ]
    } else {
        vec![Span::styled(
            line.to_string(),
            Style::default().fg(Color::White),
        )]
    }
}

fn highlight_toml_value(val: &str) -> Span<'static> {
    let trimmed = val.trim();
    if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        Span::styled(val.to_string(), Style::default().fg(Color::Green))
    } else if trimmed == "true" || trimmed == "false" {
        Span::styled(val.to_string(), Style::default().fg(Color::LightBlue))
    } else if trimmed.parse::<f64>().is_ok() || trimmed.parse::<i64>().is_ok() {
        Span::styled(val.to_string(), Style::default().fg(Color::Magenta))
    } else {
        Span::styled(val.to_string(), Style::default().fg(Color::White))
    }
}

/// Shallow Rhai keyword highlighter used by the text editor mode.
fn highlight_rhai_line(line: &str) -> Vec<Span<'static>> {
    if line.trim().is_empty() {
        return vec![Span::raw(line.to_string())];
    }
    // Comments
    if line.trim_start().starts_with("//") {
        return vec![Span::styled(
            line.to_string(),
            Style::default().fg(Color::Indexed(242)),
        )];
    }

    let mut spans = Vec::new();
    let mut rest = line.to_string();
    // Highlight string literals first by splitting on quotes.
    while !rest.is_empty() {
        match rest.find(['"', '\'']) {
            Some(pos) => {
                if pos > 0 {
                    spans.extend(highlight_rhai_plain(&rest[..pos]));
                }
                let Some(quote) = rest[pos..].chars().next() else {
                    spans.extend(highlight_rhai_plain(&rest[pos..]));
                    break;
                };
                let close = rest[pos + 1..].find(quote).map(|i| pos + 1 + i);
                match close {
                    Some(close) => {
                        spans.push(Span::styled(
                            rest[pos..=close].to_string(),
                            Style::default().fg(Color::Yellow),
                        ));
                        rest = rest[close + 1..].to_string();
                    }
                    None => {
                        spans.push(Span::styled(
                            rest[pos..].to_string(),
                            Style::default().fg(Color::Yellow),
                        ));
                        rest = String::new();
                    }
                }
            }
            None => {
                spans.extend(highlight_rhai_plain(&rest));
                rest = String::new();
            }
        }
    }
    spans
}

fn highlight_rhai_plain(text: &str) -> Vec<Span<'static>> {
    const KEYWORDS: &[&str] = &[
        "let", "const", "fn", "if", "else", "while", "for", "in", "return", "import", "as",
        "throw", "try", "catch", "switch",
    ];
    if text.is_empty() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
        } else {
            if !cur.is_empty() {
                let style = if KEYWORDS.contains(&cur.as_str()) {
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD)
                } else if cur == "true" || cur == "false" || cur.chars().all(|c| c.is_ascii_digit())
                {
                    Style::default().fg(Color::Green)
                } else {
                    Style::default().fg(Color::White)
                };
                spans.push(Span::styled(cur.clone(), style));
                cur.clear();
            }
            spans.push(Span::raw(c.to_string()));
        }
    }
    if !cur.is_empty() {
        let style = if KEYWORDS.contains(&cur.as_str()) {
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD)
        } else if cur == "true" || cur == "false" || cur.chars().all(|c| c.is_ascii_digit()) {
            Style::default().fg(Color::Green)
        } else {
            Style::default().fg(Color::White)
        };
        spans.push(Span::styled(cur, style));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::empty())
    }

    fn editor_with(content: &str) -> RawTomlEditor {
        let mut ed = RawTomlEditor::new();
        ed.set_content(content);
        ed
    }

    #[test]
    fn cursor_steps_by_char_not_byte() {
        let mut ed = editor_with("café");
        ed.cursor_col = 0;
        // Right steps once over the 2-byte 'é'.
        ed.handle_key(key(KeyCode::Right));
        ed.handle_key(key(KeyCode::Right));
        assert_eq!(ed.cursor_col, 2);
        ed.handle_key(key(KeyCode::Right));
        ed.handle_key(key(KeyCode::Right));
        assert_eq!(ed.cursor_col, 4);
        assert_eq!(ed.to_string_content(), "café");
    }

    #[test]
    fn typing_mid_multibyte_line_does_not_panic() {
        let mut ed = editor_with("café");
        ed.cursor_col = 0;
        ed.handle_key(key(KeyCode::Right));
        ed.handle_key(key(KeyCode::Right));
        ed.handle_key(key(KeyCode::Right));
        ed.handle_key(key(KeyCode::Char('x')));
        assert_eq!(ed.to_string_content(), "cafxé");
        assert_eq!(ed.cursor_col, 4);
    }

    #[test]
    fn backspace_removes_whole_multibyte_char() {
        let mut ed = editor_with("café");
        ed.cursor_col = 4;
        ed.handle_key(key(KeyCode::Backspace));
        assert_eq!(ed.to_string_content(), "caf");
        assert_eq!(ed.cursor_col, 3);
    }

    #[test]
    fn enter_split_after_multibyte_keeps_content() {
        let mut ed = editor_with("naïve");
        ed.cursor_col = 2;
        ed.handle_key(key(KeyCode::Enter));
        assert_eq!(ed.lines[0], "na");
        assert_eq!(ed.lines[1], "ïve");
    }

    #[test]
    fn copy_selection_spans_multibyte() {
        let mut ed = editor_with("déjà vu");
        ed.cursor_col = 0;
        for _ in 0..5 {
            ed.handle_key(key(KeyCode::Right));
        }
        ed.cursor_line = 0;
        ed.selection_start = Some((0, 0));
        ed.selection_end = Some((0, 5));
        ed.copy_selection();
        assert_eq!(ed.clipboard, "déjà ");
    }

    #[test]
    fn cut_selection_across_multibyte_chars() {
        let mut ed = editor_with("déjà vu");
        ed.selection_start = Some((0, 0));
        ed.selection_end = Some((0, 4));
        ed.cut_selection();
        assert_eq!(ed.to_string_content(), " vu");
        assert_eq!(ed.cursor_col, 0);
    }

    #[test]
    fn paste_clipboard_at_multibyte_boundary() {
        let mut ed = editor_with("café");
        ed.clipboard = "é".to_string();
        ed.cursor_col = 2;
        ed.paste_clipboard();
        assert_eq!(ed.to_string_content(), "caéfé");
        assert_eq!(ed.cursor_col, 3);
    }

    #[test]
    fn mouse_click_lands_on_char_boundary() {
        let mut ed = editor_with("caféx");
        let area = Rect::new(0, 0, 40, 10);
        // text_start_x = GUTTER_WIDTH + 1 = 5. 'caf' are 1 cell each, 'é' is 1 cell.
        // Clicking one cell past 'é' (col 5 + 4 = 9) maps to char index 4.
        let down = MouseEvent {
            kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
            column: 9,
            row: 0,
            modifiers: KeyModifiers::empty(),
        };
        assert!(ed.handle_mouse(down, area));
        assert_eq!(ed.cursor_col, 4);
        // Typing at a char-boundary cursor must not panic.
        ed.handle_key(key(KeyCode::Char('Z')));
        assert_eq!(ed.to_string_content(), "caféZx");
    }

    #[test]
    fn selection_drag_does_not_panic_on_multibyte() {
        let mut ed = editor_with("ümläüt");
        let area = Rect::new(0, 0, 40, 10);
        let down = MouseEvent {
            kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
            column: 6,
            row: 0,
            modifiers: KeyModifiers::empty(),
        };
        assert!(ed.handle_mouse(down, area));
        let drag = MouseEvent {
            kind: MouseEventKind::Drag(ratatui::crossterm::event::MouseButton::Left),
            column: 11,
            row: 0,
            modifiers: KeyModifiers::empty(),
        };
        assert!(ed.handle_mouse(drag, area));
        ed.copy_selection();
        assert_eq!(ed.clipboard, "mläüt");
    }

    #[test]
    fn gutter_width_const_matches_render_offset() {
        assert_eq!(GUTTER_WIDTH, 4);
        let mut ed = editor_with("héllo");
        ed.cursor_col = 3;
        ed.handle_key(key(KeyCode::Right));
        assert_eq!(ed.cursor_col, 4);
    }
}
