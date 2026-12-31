use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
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
/// Plain text mode is used by text-file editing surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// TOML with schema validation and TOML syntax highlighting.
    Toml,
    /// Plain text with no validation and neutral highlighting.
    Text,
}

#[derive(Debug, Clone)]
pub struct RawEditorError {
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub is_syntax: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VisualLine {
    logical_line: usize,
    start_char: usize,
    end_char: usize,
    is_continuation: bool,
}

pub struct RawTomlEditor {
    pub lines: Vec<String>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll: usize,
    pub scroll_x: usize,
    pub soft_wrap: bool,
    follow_cursor: bool,
    last_editor_width: usize,
    last_visible_lines: usize,
    wrap_toggle_rect: Option<Rect>,
    pub error: Option<RawEditorError>,
    pub dirty: bool,
    pub clean_content: String,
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
            scroll_x: 0,
            soft_wrap: true,
            follow_cursor: true,
            last_editor_width: 80,
            last_visible_lines: 20,
            wrap_toggle_rect: None,
            error: None,
            dirty: false,
            clean_content: String::new(),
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
        self.clean_content = self.to_string_content();
        self.dirty = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
    }

    pub fn mark_clean(&mut self) {
        self.clean_content = self.to_string_content();
        self.dirty = false;
    }

    /// Normalize line endings and strip a trailing newline to match `set_content`
    /// / `to_string_content` representation.
    pub fn normalize_content(content: &str) -> String {
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() {
            String::new()
        } else {
            lines.join("\n")
        }
    }

    pub fn set_clean_content(&mut self, clean: String) {
        self.clean_content = Self::normalize_content(&clean);
        self.recompute_dirty();
    }

    pub fn recompute_dirty(&mut self) {
        self.dirty = self.to_string_content() != self.clean_content;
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

    fn gutter_width(&self) -> usize {
        GUTTER_WIDTH.max(self.lines.len().to_string().len() + 1)
    }

    fn compute_visual_lines(&self, editor_width: usize) -> Vec<VisualLine> {
        let mut out = Vec::new();
        if !self.soft_wrap || editor_width < 4 {
            for (i, line) in self.lines.iter().enumerate() {
                out.push(VisualLine {
                    logical_line: i,
                    start_char: 0,
                    end_char: line.chars().count(),
                    is_continuation: false,
                });
            }
            return out;
        }

        for (line_idx, line) in self.lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                out.push(VisualLine {
                    logical_line: line_idx,
                    start_char: 0,
                    end_char: 0,
                    is_continuation: false,
                });
                continue;
            }

            let mut start = 0usize;
            let mut is_cont = false;
            while start < chars.len() {
                let mut width = 0usize;
                let mut last_space: Option<usize> = None;
                let mut idx = start;
                while idx < chars.len() {
                    let cw = chars[idx].width().unwrap_or(0);
                    if width > 0 && width + cw > editor_width {
                        break;
                    }
                    if chars[idx].is_whitespace() {
                        last_space = Some(idx);
                    }
                    width += cw;
                    idx += 1;
                }

                let end = if idx >= chars.len() {
                    chars.len()
                } else if let Some(sp) = last_space.filter(|&s| s > start) {
                    sp + 1
                } else {
                    idx.max(start + 1)
                };

                out.push(VisualLine {
                    logical_line: line_idx,
                    start_char: start,
                    end_char: end,
                    is_continuation: is_cont,
                });
                start = end;
                is_cont = true;
            }
        }
        out
    }

    fn cursor_visual_pos(&self, visual_lines: &[VisualLine]) -> (usize, usize) {
        let mut fallback = (0usize, 0usize);
        for (vi, vl) in visual_lines.iter().enumerate() {
            if vl.logical_line != self.cursor_line {
                continue;
            }
            let is_last_chunk = visual_lines
                .get(vi + 1)
                .is_none_or(|next| next.logical_line != self.cursor_line);
            if self.cursor_col >= vl.start_char && (self.cursor_col < vl.end_char || is_last_chunk)
            {
                let rel_col =
                    self.display_col_range(vl.logical_line, vl.start_char, self.cursor_col);
                return (vi, rel_col);
            }
            fallback = (
                vi,
                self.display_col_range(
                    vl.logical_line,
                    vl.start_char,
                    self.cursor_col.min(vl.end_char),
                ),
            );
        }
        fallback
    }

    fn display_col_range(&self, line: usize, start_char: usize, end_char: usize) -> usize {
        if end_char <= start_char {
            return 0;
        }
        self.lines[line]
            .chars()
            .skip(start_char)
            .take(end_char - start_char)
            .map(|c| c.width().unwrap_or(0))
            .sum()
    }

    fn char_index_in_slice(
        &self,
        line: usize,
        start_char: usize,
        end_char: usize,
        rel_col: usize,
    ) -> usize {
        let mut width = 0usize;
        for (offset, c) in self.lines[line]
            .chars()
            .skip(start_char)
            .take(end_char.saturating_sub(start_char))
            .enumerate()
        {
            let w = c.width().unwrap_or(0);
            if rel_col < width + w {
                return start_char + offset;
            }
            width += w;
        }
        end_char
    }

    pub fn toggle_soft_wrap(&mut self) {
        self.soft_wrap = !self.soft_wrap;
        self.scroll_x = 0;
        self.scroll = 0;
        self.follow_cursor = true;
        self.ensure_cursor_visible();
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
            self.selection_start = None;
            self.selection_end = None;
            self.is_selecting = false;
            self.recompute_dirty();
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
            self.selection_start = None;
            self.selection_end = None;
            self.is_selecting = false;
            self.recompute_dirty();
            self.ensure_cursor_visible();
        }
    }

    pub fn get_selection_range(&self) -> Option<((usize, usize), (usize, usize))> {
        let start = self.selection_start?;
        let end = self.selection_end?;
        if self.lines.is_empty() {
            return None;
        }
        let max_line = self.lines.len() - 1;
        let clamp_pt = |(l, c): (usize, usize)| -> (usize, usize) {
            let line = l.min(max_line);
            let col = c.min(self.char_len(line));
            (line, col)
        };
        let a = clamp_pt(start);
        let b = clamp_pt(end);
        if a == b {
            return None;
        }
        if a <= b { Some((a, b)) } else { Some((b, a)) }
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
            self.recompute_dirty();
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
        self.recompute_dirty();
        self.ensure_cursor_visible();
    }

    pub fn handle_key(&mut self, key: ratatui::crossterm::event::KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};

        let mods = key.modifiers;

        if mods.contains(KeyModifiers::ALT)
            && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z'))
        {
            self.toggle_soft_wrap();
            return true;
        }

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
                if self.soft_wrap && self.last_editor_width >= 4 {
                    let vlines = self.compute_visual_lines(self.last_editor_width);
                    let (vrow, vcol) = self.cursor_visual_pos(&vlines);
                    if vrow > 0 {
                        let target_vrow = vrow - 1;
                        let target = vlines[target_vrow];
                        let is_last_chunk = vlines
                            .get(target_vrow + 1)
                            .is_none_or(|n| n.logical_line != target.logical_line);
                        let mut col = self.char_index_in_slice(
                            target.logical_line,
                            target.start_char,
                            target.end_char,
                            vcol,
                        );
                        if !is_last_chunk
                            && col >= target.end_char
                            && target.end_char > target.start_char
                        {
                            col = target.end_char - 1;
                        }
                        self.cursor_line = target.logical_line;
                        self.cursor_col = col;
                        self.ensure_cursor_visible();
                    }
                } else if self.cursor_line > 0 {
                    self.cursor_line -= 1;
                    self.clamp_cursor_col();
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Down => {
                if self.soft_wrap && self.last_editor_width >= 4 {
                    let vlines = self.compute_visual_lines(self.last_editor_width);
                    let (vrow, vcol) = self.cursor_visual_pos(&vlines);
                    if vrow + 1 < vlines.len() {
                        let target_vrow = vrow + 1;
                        let target = vlines[target_vrow];
                        let is_last_chunk = vlines
                            .get(target_vrow + 1)
                            .is_none_or(|n| n.logical_line != target.logical_line);
                        let mut col = self.char_index_in_slice(
                            target.logical_line,
                            target.start_char,
                            target.end_char,
                            vcol,
                        );
                        if !is_last_chunk
                            && col >= target.end_char
                            && target.end_char > target.start_char
                        {
                            col = target.end_char - 1;
                        }
                        self.cursor_line = target.logical_line;
                        self.cursor_col = col;
                        self.ensure_cursor_visible();
                    }
                } else if self.cursor_line + 1 < self.lines.len() {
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
                self.selection_start = None;
                self.selection_end = None;
                let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                self.lines[self.cursor_line].insert(byte, c);
                self.cursor_col += 1;
                self.recompute_dirty();
                true
            }
            KeyCode::Backspace => {
                self.selection_start = None;
                self.selection_end = None;
                if self.cursor_col > 0 {
                    self.push_undo();
                    let byte = self.byte_offset(self.cursor_line, self.cursor_col - 1);
                    self.lines[self.cursor_line].remove(byte);
                    self.cursor_col -= 1;
                    self.recompute_dirty();
                } else if self.cursor_line > 0 {
                    self.push_undo();
                    let cur_line = self.lines.remove(self.cursor_line);
                    self.cursor_line -= 1;
                    self.cursor_col = self.char_len(self.cursor_line);
                    self.lines[self.cursor_line].push_str(&cur_line);
                    self.recompute_dirty();
                    self.ensure_cursor_visible();
                }
                true
            }
            KeyCode::Delete => {
                self.selection_start = None;
                self.selection_end = None;
                let line_len = self.char_len(self.cursor_line);
                if self.cursor_col < line_len {
                    self.push_undo();
                    let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                    self.lines[self.cursor_line].remove(byte);
                    self.recompute_dirty();
                } else if self.cursor_line + 1 < self.lines.len() {
                    self.push_undo();
                    let next_line = self.lines.remove(self.cursor_line + 1);
                    self.lines[self.cursor_line].push_str(&next_line);
                    self.recompute_dirty();
                }
                true
            }
            KeyCode::Enter => {
                self.push_undo();
                self.selection_start = None;
                self.selection_end = None;
                let byte = self.byte_offset(self.cursor_line, self.cursor_col);
                let remainder = self.lines[self.cursor_line].split_off(byte);
                self.cursor_line += 1;
                self.lines.insert(self.cursor_line, remainder);
                self.cursor_col = 0;
                self.recompute_dirty();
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
        self.follow_cursor = true;
        let ew = self.last_editor_width.max(4);
        let vis = self.last_visible_lines.max(1);
        let vlines = self.compute_visual_lines(ew);
        let (vrow, vcol) = self.cursor_visual_pos(&vlines);
        if vrow < self.scroll {
            self.scroll = vrow;
        } else if vrow >= self.scroll + vis {
            self.scroll = vrow.saturating_sub(vis - 1);
        }
        if !self.soft_wrap {
            if vcol < self.scroll_x {
                self.scroll_x = vcol;
            } else if vcol >= self.scroll_x + ew {
                self.scroll_x = vcol.saturating_sub(ew - 1);
            }
        } else {
            self.scroll_x = 0;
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

        let gw = self.gutter_width();
        let editor_width = (area.width as usize).saturating_sub(gw + 1).max(1);
        self.last_editor_width = editor_width;
        let vlines = self.compute_visual_lines(editor_width);

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(wr) = self.wrap_toggle_rect
                    && mouse.column >= wr.x
                    && mouse.column < wr.x + wr.width
                    && mouse.row == wr.y
                {
                    self.toggle_soft_wrap();
                    return true;
                }
                let rel_row = (mouse.row as usize).saturating_sub(area.y as usize);
                let vrow = self.scroll + rel_row;
                if let Some(vl) = vlines.get(vrow).copied() {
                    self.cursor_line = vl.logical_line;
                    let text_start_x = area.x as usize + gw + 1;
                    let rel_col = (mouse.column as usize)
                        .saturating_sub(text_start_x)
                        .saturating_add(if self.soft_wrap { 0 } else { self.scroll_x });
                    self.cursor_col = self.char_index_in_slice(
                        vl.logical_line,
                        vl.start_char,
                        vl.end_char,
                        rel_col,
                    );
                    self.selection_start = Some((self.cursor_line, self.cursor_col));
                    self.selection_end = Some((self.cursor_line, self.cursor_col));
                    self.is_selecting = true;
                    self.ensure_cursor_visible();
                }
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.is_selecting && !vlines.is_empty() {
                    let rel_row = (mouse.row as usize).saturating_sub(area.y as usize);
                    let vrow = (self.scroll + rel_row).min(vlines.len().saturating_sub(1));
                    let vl = vlines[vrow];
                    let text_start_x = area.x as usize + gw + 1;
                    let rel_col = (mouse.column as usize)
                        .saturating_sub(text_start_x)
                        .saturating_add(if self.soft_wrap { 0 } else { self.scroll_x });
                    let target_col = self.char_index_in_slice(
                        vl.logical_line,
                        vl.start_char,
                        vl.end_char,
                        rel_col,
                    );
                    self.selection_end = Some((vl.logical_line, target_col));
                    self.cursor_line = vl.logical_line;
                    self.cursor_col = target_col;
                }
                true
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.is_selecting = false;
                true
            }
            MouseEventKind::ScrollUp => {
                self.follow_cursor = false;
                self.scroll = self.scroll.saturating_sub(3);
                true
            }
            MouseEventKind::ScrollDown => {
                self.follow_cursor = false;
                let max_scroll = vlines.len().saturating_sub(self.last_visible_lines.max(1));
                self.scroll = (self.scroll + 3).min(max_scroll);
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
        self.wrap_toggle_rect = None;
        if area.width < 5 || area.height < 2 {
            return;
        }

        let gw = self.gutter_width();
        let num_width: u16 = gw as u16;
        let editor_width = (area.width.saturating_sub(num_width + 1) as usize).max(1);
        let visible_lines = (area.height as usize).saturating_sub(1); // reserve 1 row for status line
        self.last_editor_width = editor_width;
        self.last_visible_lines = visible_lines;

        let visual_lines = self.compute_visual_lines(editor_width);
        let (cursor_vrow, cursor_vcol) = self.cursor_visual_pos(&visual_lines);
        if self.follow_cursor {
            if cursor_vrow < self.scroll {
                self.scroll = cursor_vrow;
            } else if visible_lines > 0 && cursor_vrow >= self.scroll + visible_lines {
                self.scroll = cursor_vrow.saturating_sub(visible_lines - 1);
            }
            if !self.soft_wrap {
                if cursor_vcol < self.scroll_x {
                    self.scroll_x = cursor_vcol;
                } else if cursor_vcol >= self.scroll_x + editor_width {
                    self.scroll_x = cursor_vcol.saturating_sub(editor_width - 1);
                }
            } else {
                self.scroll_x = 0;
            }
        }
        let max_scroll = visual_lines.len().saturating_sub(visible_lines.max(1));
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }

        // Precompute multi-line string highlighting per logical line.
        let mut line_styles: Vec<Vec<Style>> = Vec::with_capacity(self.lines.len());
        let mut in_multiline: Option<&'static str> = None;
        for line_text in &self.lines {
            let styles = match self.mode {
                Mode::Toml => {
                    let (s, next_state) = highlight_toml_line_styles(line_text, in_multiline);
                    in_multiline = next_state;
                    s
                }
                Mode::Text => vec![Style::default().fg(Color::White); line_text.chars().count()],
            };
            line_styles.push(styles);
        }

        let sel_range = self.get_selection_range();
        let x_start = area.x + num_width + 1;
        let digit_w = gw.saturating_sub(1);

        for r in 0..visible_lines {
            let v_idx = self.scroll + r;
            let y = area.y + r as u16;
            let Some(vl) = visual_lines.get(v_idx).copied() else {
                break;
            };
            let line_idx = vl.logical_line;
            let is_cur_line = line_idx == self.cursor_line;
            let line_text = &self.lines[line_idx];

            // Render line number gutter (continuation rows show a subtle `·`)
            let num_str = if vl.is_continuation {
                format!("{:>digit_w$} │", "·")
            } else {
                format!("{:>digit_w$} │", line_idx + 1)
            };
            let num_style = if is_cur_line {
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD)
            } else if vl.is_continuation {
                Style::default().fg(theme::BORDER)
            } else {
                Style::default().fg(theme::FG_FAINT)
            };
            buf.set_string(area.x, y, &num_str, num_style);

            let line_err = self.error.as_ref().filter(|e| e.line == line_idx);
            let char_styles = line_styles.get(line_idx);
            let slice_chars: Vec<char> = line_text
                .chars()
                .skip(vl.start_char)
                .take(vl.end_char.saturating_sub(vl.start_char))
                .collect();

            let mut disp_x = 0usize;
            for (offset, ch) in slice_chars.iter().enumerate() {
                let cw = ch.width().unwrap_or(1).max(1);
                let char_idx = vl.start_char + offset;
                let draw_col = if self.soft_wrap {
                    disp_x
                } else if disp_x >= self.scroll_x {
                    disp_x - self.scroll_x
                } else {
                    disp_x += cw;
                    continue;
                };
                if draw_col >= editor_width {
                    break;
                }
                let sx = x_start + draw_col as u16;
                if sx >= area.x + area.width {
                    break;
                }
                let mut style = char_styles
                    .and_then(|v| v.get(char_idx).copied())
                    .unwrap_or_else(|| Style::default().fg(Color::White));
                if let Some(err) = line_err {
                    let err_style = if err.is_syntax {
                        Style::default()
                            .fg(theme::DANGER)
                            .add_modifier(Modifier::UNDERLINED | Modifier::BOLD)
                    } else {
                        Style::default()
                            .fg(theme::WARNING)
                            .add_modifier(Modifier::UNDERLINED | Modifier::BOLD)
                    };
                    style = style.patch(err_style);
                }
                if let Some((s_pos, e_pos)) = sel_range
                    && line_idx >= s_pos.0
                    && line_idx <= e_pos.0
                {
                    let s_col = if line_idx == s_pos.0 { s_pos.1 } else { 0 };
                    let e_col = if line_idx == e_pos.0 {
                        e_pos.1
                    } else {
                        self.char_len(line_idx)
                    };
                    if char_idx >= s_col && char_idx < e_col {
                        style = style.bg(theme::FG_FAINT).fg(theme::FG);
                    }
                }
                if let Some(cell) = buf.cell_mut((sx, y)) {
                    cell.set_char(*ch);
                    cell.set_style(style);
                }
                disp_x += cw;
            }

            // Render inline error badge at the end of the last visual chunk of an error line.
            let is_last_chunk = visual_lines
                .get(v_idx + 1)
                .is_none_or(|next| next.logical_line != line_idx);
            if let Some(err) = line_err
                && is_last_chunk
            {
                let badge_x = x_start
                    + (disp_x.saturating_sub(if self.soft_wrap { 0 } else { self.scroll_x }))
                        as u16
                    + 2;
                if badge_x + 4 < area.x + area.width {
                    let badge_style = if err.is_syntax {
                        Style::default().fg(theme::FG).bg(theme::DANGER)
                    } else {
                        Style::default().fg(theme::BG).bg(theme::WARNING)
                    };
                    buf.set_stringn(
                        badge_x,
                        y,
                        format!(" {} ", err.message),
                        (area.x + area.width).saturating_sub(badge_x) as usize,
                        badge_style,
                    );
                }
            }

            // Render text cursor if focused on this visual row
            if is_focused && v_idx == cursor_vrow {
                let draw_col = if self.soft_wrap {
                    cursor_vcol
                } else {
                    cursor_vcol.saturating_sub(self.scroll_x)
                };
                let cursor_x = x_start + draw_col as u16;
                if cursor_x < area.x + area.width
                    && let Some(cell) = buf.cell_mut((cursor_x, y))
                {
                    cell.set_bg(Color::White);
                    cell.set_fg(Color::Black);
                }
            }
        }

        // Render editor footer line with clickable Wrap toggle
        let footer_y = area.y + area.height - 1;
        for cx in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((cx, footer_y)) {
                cell.set_char(' ');
                cell.set_bg(if self.error.is_some() {
                    theme::DANGER
                } else {
                    theme::PANEL
                });
            }
        }
        let wrap_label = if self.soft_wrap {
            " Wrap: On (Alt+Z) "
        } else {
            " Wrap: Off (Alt+Z) "
        };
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
        let wrap_w = wrap_label.len() as u16;
        buf.set_stringn(
            area.x,
            footer_y,
            &status_msg,
            area.width.saturating_sub(wrap_w + 1) as usize,
            status_style,
        );
        if area.width > wrap_w + 6 {
            let wx = area.x + area.width.saturating_sub(wrap_w);
            let wrap_style = if self.error.is_some() {
                Style::default()
                    .fg(theme::FG)
                    .bg(theme::DANGER)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::SURFACE)
                    .add_modifier(Modifier::BOLD)
            };
            buf.set_string(wx, footer_y, wrap_label, wrap_style);
            self.wrap_toggle_rect = Some(Rect::new(wx, footer_y, wrap_w, 1));
        }

        // Render TooltipPopup overlay if cursor is on error line
        if let Some(ref err) = self.error
            && self.cursor_line == err.line
            && let Some(err_vrow) = visual_lines
                .iter()
                .position(|vl| vl.logical_line == err.line)
            && err_vrow >= self.scroll
            && err_vrow < self.scroll + visible_lines
        {
            let err_y = area.y + (err_vrow - self.scroll) as u16;
            crate::components::TooltipPopup::render(
                buf,
                area,
                area.x + num_width,
                err_y,
                &err.message,
                err.is_syntax,
            );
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

fn highlight_toml_line_styles(
    line: &str,
    in_multiline: Option<&'static str>,
) -> (Vec<Style>, Option<&'static str>) {
    let char_len = line.chars().count();
    let str_style = Style::default().fg(Color::Green);
    if let Some(delim) = in_multiline {
        let next = if line.contains(delim) {
            None
        } else {
            Some(delim)
        };
        return (vec![str_style; char_len], next);
    }

    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return (
            vec![Style::default().fg(Color::Indexed(242)); char_len],
            None,
        );
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return (
            vec![
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD);
                char_len
            ],
            None,
        );
    }

    if let Some((key, val)) = line.split_once('=') {
        let mut styles = Vec::with_capacity(char_len);
        let key_style = Style::default().fg(Color::Yellow);
        let eq_style = Style::default().fg(Color::Indexed(245));
        styles.extend(std::iter::repeat_n(key_style, key.chars().count()));
        styles.push(eq_style);
        let val_span = highlight_toml_value(val);
        styles.extend(std::iter::repeat_n(val_span.style, val.chars().count()));
        let v_trim = val.trim();
        let next_multi = if let Some(rest) = v_trim.strip_prefix("\"\"\"") {
            if rest.contains("\"\"\"") {
                None
            } else {
                Some("\"\"\"")
            }
        } else if let Some(rest) = v_trim.strip_prefix("'''") {
            if rest.contains("'''") {
                None
            } else {
                Some("'''")
            }
        } else {
            None
        };
        (styles, next_multi)
    } else {
        (vec![Style::default().fg(Color::White); char_len], None)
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

    #[test]
    fn soft_wrap_splits_long_description_and_alt_z_toggles() {
        let long =
            "description = \"The cobblestone square of Riverside Village opens around you.\"";
        let mut ed = editor_with(long);
        assert!(ed.soft_wrap);
        let vlines = ed.compute_visual_lines(28);
        assert!(vlines.len() >= 3);
        assert!(!vlines[0].is_continuation);
        assert!(vlines[1].is_continuation);

        // Rendering shows continuation rows and does not truncate off-screen.
        let area = Rect::new(0, 0, 34, 6);
        let mut buf = Buffer::empty(area);
        ed.render(area, &mut buf, true);
        let row0: String = (0..34).map(|x| buf[(x, 0)].symbol()).collect();
        let row1: String = (0..34).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(row0.contains('1'));
        assert!(row1.contains('·'));

        // Clicking on wrapped continuation row lands on the right logical line & char.
        let click = MouseEvent {
            kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
            column: 7,
            row: 1,
            modifiers: KeyModifiers::empty(),
        };
        assert!(ed.handle_mouse(click, area));
        assert_eq!(ed.cursor_line, 0);
        assert!(ed.cursor_col >= vlines[1].start_char);

        // Alt+Z toggles wrap off.
        assert!(ed.handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::ALT)));
        assert!(!ed.soft_wrap);
        assert_eq!(ed.compute_visual_lines(28).len(), 1);
    }

    #[test]
    fn soft_wrap_up_key_moves_off_end_of_wrapped_chunk_and_wheel_persists() {
        let long = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda";
        let mut ed = editor_with(long);
        let area = Rect::new(0, 0, 26, 4);
        let mut buf = Buffer::empty(area);
        ed.render(area, &mut buf, true);
        let vlines = ed.compute_visual_lines(ed.last_editor_width);
        assert!(vlines.len() >= 3);

        // Place cursor on wrapped visual row 2 near right edge and press Up -> must land on row 1.
        ed.cursor_col = vlines[2].end_char.saturating_sub(1);
        ed.handle_key(key(KeyCode::Up));
        let (vrow_after_up, _) = ed.cursor_visual_pos(&vlines);
        assert_eq!(vrow_after_up, 1);

        // Scroll down with mouse wheel and re-render -> scroll offset must NOT snap back to cursor.
        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 1,
            modifiers: KeyModifiers::empty(),
        };
        ed.handle_mouse(wheel, area);
        let scrolled = ed.scroll;
        ed.render(area, &mut buf, true);
        assert_eq!(ed.scroll, scrolled);
    }

    #[test]
    fn set_clean_content_normalizes_line_endings_and_trailing_newline() {
        let mut ed = RawTomlEditor::new();
        ed.set_content("a = 1\nb = 2\n");
        ed.set_clean_content("a = 1\r\nb = 2\r\n".to_string());
        assert!(!ed.dirty);

        ed.set_clean_content("a = 1\nb = 3\n".to_string());
        assert!(ed.dirty);
    }
}
