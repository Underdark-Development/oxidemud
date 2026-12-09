//! Single-line UTF-8-safe text input widget and editing model.
//!
//! Used by forms, dialogs, search bars, command palette, and [`RecordModal`] so
//! cursor motion, horizontal scrolling, OS-level editing shortcuts, and cursor
//! styling behave identically everywhere.

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::Style,
};

use crate::screens::has_action_modifier;
use crate::theme;

/// Character-filtering mode for [`TextInput`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputFilter {
    /// Any printable character except control characters.
    #[default]
    Any,
    /// Unsigned integer ASCII digits only (`0-9`).
    DigitsOnly,
    /// Signed integer or decimal number (`-` at start, single `.`, ASCII digits).
    Number,
}

/// Shared single-line UTF-8 text input state & renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInput {
    pub text: String,
    /// Byte offset inside `text`, always kept on a valid UTF-8 char boundary.
    pub cursor: usize,
    pub filter: InputFilter,
    pub masked: bool,
    pub placeholder: String,
    /// Horizontal viewport scroll offset measured in characters.
    scroll_chars: usize,
}

impl Default for TextInput {
    fn default() -> Self {
        Self::new()
    }
}

impl TextInput {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            filter: InputFilter::Any,
            masked: false,
            placeholder: String::new(),
            scroll_chars: 0,
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        let s = text.into();
        self.cursor = s.len();
        self.text = s;
        self
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn with_filter(mut self, filter: InputFilter) -> Self {
        self.filter = filter;
        self
    }

    pub fn with_digits_only(mut self, digits_only: bool) -> Self {
        self.filter = if digits_only {
            InputFilter::DigitsOnly
        } else {
            InputFilter::Any
        };
        self
    }

    pub fn with_masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
        self.scroll_chars = 0;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.scroll_chars = 0;
    }

    pub fn cursor_end(&mut self) {
        self.cursor = self.text.len();
    }

    /// Guarantee `self.cursor` lies on a valid UTF-8 char boundary inside `0..=self.text.len()`.
    pub fn clamp_cursor(&mut self) {
        let mut c = self.cursor.min(self.text.len());
        while c > 0 && !self.text.is_char_boundary(c) {
            c -= 1;
        }
        self.cursor = c;
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        let mut c = idx.min(self.text.len());
        if c == 0 {
            return 0;
        }
        c -= 1;
        while c > 0 && !self.text.is_char_boundary(c) {
            c -= 1;
        }
        c
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        let len = self.text.len();
        let mut c = idx.min(len);
        if c >= len {
            return len;
        }
        c += 1;
        while c < len && !self.text.is_char_boundary(c) {
            c += 1;
        }
        c
    }

    fn accepts_char(&self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        match self.filter {
            InputFilter::Any => true,
            InputFilter::DigitsOnly => ch.is_ascii_digit(),
            InputFilter::Number => {
                if ch.is_ascii_digit() {
                    true
                } else if ch == '-' {
                    self.cursor == 0 && !self.text.starts_with('-')
                } else if ch == '.' {
                    !self.text.contains('.')
                } else {
                    false
                }
            }
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if !self.accepts_char(ch) {
            return false;
        }
        self.clamp_cursor();
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
        true
    }

    pub fn backspace(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor == 0 {
            return false;
        }
        let prev = self.prev_char_boundary(self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }

    pub fn delete(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = self.next_char_boundary(self.cursor);
        self.text.drain(self.cursor..next);
        true
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        self.cursor = self.prev_char_boundary(self.cursor);
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        self.cursor = self.next_char_boundary(self.cursor);
    }

    pub fn move_word_left(&mut self) {
        self.clamp_cursor();
        self.cursor = prev_word_boundary(&self.text, self.cursor);
    }

    pub fn move_word_right(&mut self) {
        self.clamp_cursor();
        self.cursor = next_word_boundary(&self.text, self.cursor);
    }

    pub fn delete_word_backward(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor == 0 {
            return false;
        }
        let prev = prev_word_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }

    pub fn delete_word_forward(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = next_word_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
        true
    }

    pub fn delete_to_start(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor == 0 {
            return false;
        }
        self.text.drain(..self.cursor);
        self.cursor = 0;
        true
    }

    pub fn delete_to_end(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor >= self.text.len() {
            return false;
        }
        self.text.truncate(self.cursor);
        true
    }

    /// Place cursor by visual character offset within the current visible window.
    pub fn set_cursor_at_column(&mut self, rel_col: usize) {
        let target_char = self.scroll_chars.saturating_add(rel_col);
        let byte_idx = self
            .text
            .char_indices()
            .nth(target_char)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len());
        self.cursor = byte_idx;
    }

    /// Handle a key event. Returns `true` if handled/consumed.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.clamp_cursor();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        match key.code {
            KeyCode::Left if alt || ctrl => {
                self.move_word_left();
                true
            }
            KeyCode::Right if alt || ctrl => {
                self.move_word_right();
                true
            }
            KeyCode::Left => {
                self.move_left();
                true
            }
            KeyCode::Right => {
                self.move_right();
                true
            }
            KeyCode::Home => {
                self.cursor = 0;
                true
            }
            KeyCode::End => {
                self.cursor = self.text.len();
                true
            }
            KeyCode::Backspace if alt => {
                self.delete_word_backward();
                true
            }
            KeyCode::Backspace => {
                self.backspace();
                true
            }
            KeyCode::Delete => {
                self.delete();
                true
            }
            KeyCode::Char('a') if ctrl && !alt => {
                self.cursor = 0;
                true
            }
            KeyCode::Char('e') if ctrl && !alt => {
                self.cursor = self.text.len();
                true
            }
            KeyCode::Char('b') if ctrl => {
                self.move_left();
                true
            }
            KeyCode::Char('f') if ctrl => {
                self.move_right();
                true
            }
            KeyCode::Char('b') if alt => {
                self.move_word_left();
                true
            }
            KeyCode::Char('f') if alt => {
                self.move_word_right();
                true
            }
            KeyCode::Char('h') if ctrl => {
                self.backspace();
                true
            }
            KeyCode::Char('d') if ctrl => {
                self.delete();
                true
            }
            KeyCode::Char('d') if alt => {
                self.delete_word_forward();
                true
            }
            KeyCode::Char('u') if ctrl => {
                self.delete_to_start();
                true
            }
            KeyCode::Char('k') if ctrl => {
                self.delete_to_end();
                true
            }
            KeyCode::Char('w') if ctrl => {
                self.delete_word_backward();
                true
            }
            KeyCode::Char(c) if !has_action_modifier(&key) => {
                self.insert_char(c);
                true
            }
            _ => false,
        }
    }

    /// Character index of the cursor within `text`.
    pub fn cursor_char_index(&self) -> usize {
        let mut c = self.cursor.min(self.text.len());
        while c > 0 && !self.text.is_char_boundary(c) {
            c -= 1;
        }
        self.text[..c].chars().count()
    }

    /// Compute visible substring window and cursor column for a given width.
    pub fn visible_slice(&mut self, max_chars: usize) -> (String, usize) {
        if max_chars == 0 {
            return (String::new(), 0);
        }
        let cursor_char = self.cursor_char_index();
        if cursor_char < self.scroll_chars {
            self.scroll_chars = cursor_char;
        } else if cursor_char >= self.scroll_chars + max_chars {
            self.scroll_chars = cursor_char + 1 - max_chars;
        }
        let total_chars = self.text.chars().count();
        if self.scroll_chars > total_chars {
            self.scroll_chars = total_chars;
        }

        let visible: String = if self.masked {
            std::iter::repeat_n('*', total_chars)
                .skip(self.scroll_chars)
                .take(max_chars)
                .collect()
        } else {
            self.text
                .chars()
                .skip(self.scroll_chars)
                .take(max_chars)
                .collect()
        };
        let cursor_col = cursor_char.saturating_sub(self.scroll_chars);
        (visible, cursor_col)
    }

    /// Render the text input across `area`, with `PRIMARY`/`BG` cursor cell when `focused`.
    pub fn render(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        focused: bool,
        style: Style,
        placeholder_style: Style,
    ) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_char(' ');
                cell.set_style(style);
            }
        }

        let max_chars = area.width as usize;
        if self.text.is_empty() && !self.placeholder.is_empty() {
            let ph: String = self.placeholder.chars().take(max_chars).collect();
            buf.set_string(area.x, area.y, &ph, placeholder_style);
            if focused {
                if let Some(cell) = buf.cell_mut((area.x, area.y)) {
                    cell.set_bg(theme::PRIMARY);
                    cell.set_fg(theme::BG);
                }
            }
            return;
        }

        let (visible, cursor_col) = self.visible_slice(max_chars);
        buf.set_string(area.x, area.y, &visible, style);

        if focused {
            let cx = area.x + (cursor_col as u16).min(area.width.saturating_sub(1));
            if let Some(cell) = buf.cell_mut((cx, area.y)) {
                cell.set_bg(theme::PRIMARY);
                cell.set_fg(theme::BG);
            }
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn prev_word_boundary(s: &str, cursor: usize) -> usize {
    let mut pos = cursor.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    if pos == 0 {
        return 0;
    }
    let before = &s[..pos];
    let mut chars: Vec<(usize, char)> = before.char_indices().collect();
    while let Some(&(idx, c)) = chars.last() {
        if is_word_char(c) {
            break;
        }
        pos = idx;
        chars.pop();
    }
    while let Some(&(idx, c)) = chars.last() {
        if !is_word_char(c) {
            break;
        }
        pos = idx;
        chars.pop();
    }
    pos
}

pub fn next_word_boundary(s: &str, cursor: usize) -> usize {
    let mut pos = cursor.min(s.len());
    while pos < s.len() && !s.is_char_boundary(pos) {
        pos += 1;
    }
    if pos >= s.len() {
        return s.len();
    }
    let after = &s[pos..];
    let mut iter = after.char_indices().peekable();
    let mut offset = 0usize;
    while let Some(&(idx, c)) = iter.peek() {
        if is_word_char(c) {
            break;
        }
        offset = idx + c.len_utf8();
        iter.next();
    }
    while let Some(&(idx, c)) = iter.peek() {
        if !is_word_char(c) {
            break;
        }
        offset = idx + c.len_utf8();
        iter.next();
    }
    pos + offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_cursor_and_editing_never_panic() {
        let mut input = TextInput::new().with_text("héllo 🌍 world");
        input.move_left();
        input.move_word_left();
        input.insert_char('✨');
        input.backspace();
        input.move_word_left();
        input.delete_word_backward();
        input.delete_to_end();
        assert!(input.text.is_char_boundary(input.cursor));
    }

    #[test]
    fn number_filter_blocks_spaces_and_letters() {
        let mut num = TextInput::new().with_filter(InputFilter::Number);
        assert!(!num.insert_char(' '));
        assert!(!num.insert_char('a'));
        assert!(num.insert_char('-'));
        assert!(!num.insert_char('-'));
        assert!(num.insert_char('4'));
        assert!(num.insert_char('.'));
        assert!(!num.insert_char('.'));
        assert!(num.insert_char('5'));
        assert_eq!(num.text, "-4.5");
    }

    #[test]
    fn visible_slice_scrolls_horizontally_with_cursor() {
        let mut input = TextInput::new().with_text("abcdefghijkl");
        let (vis, col) = input.visible_slice(5);
        assert_eq!(vis, "ijkl");
        assert_eq!(col, 4);

        input.cursor = 0;
        let (vis, col) = input.visible_slice(5);
        assert_eq!(vis, "abcde");
        assert_eq!(col, 0);
    }
}
