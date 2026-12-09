//! Word-wrapping multiline text editor modal built on the shared [`Modal`] shell.
//!
//! Provides a spacious, full-viewport overlay with backdrop dimming, opaque
//! clearing (preventing background bleed-through), word-boundary wrapping,
//! visual-line Up/Down cursor navigation, OS editing shortcuts, mouse click and
//! scroll support, and consistent `[ Cancel ]` / `[ Save ]` action buttons.

use std::time::Instant;

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::Style,
    widgets::{Block, BorderType, Borders, Widget},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::components::modal::{Modal, ModalKeyAction};
use crate::components::text_input::{next_word_boundary, prev_word_boundary};
use crate::components::{Button, ScrollState};
use crate::screens::has_action_modifier;
use crate::theme::{self, ButtonVariant, DialogTone};

/// A single visual wrapped slice referencing UTF-8 byte offsets in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrappedLine {
    pub start: usize,
    pub end: usize,
}

/// Focus state inside [`TextEditorModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEditorFocus {
    Editor,
    Buttons,
}

/// Action returned from [`TextEditorModal`] key or mouse handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextEditorAction {
    Handled,
    Save(String),
    Cancel,
}

/// Reusable word-wrapping multiline text editor modal.
#[derive(Debug, Clone)]
pub struct TextEditorModal {
    pub modal: Modal,
    pub text: String,
    pub cursor: usize,
    pub scroll: usize,
    pub desired_col: Option<usize>,
    pub focus: TextEditorFocus,
    pub editor_rect: Option<Rect>,
    pub scrollbar: ScrollState,
    last_text_width: usize,
    last_visible_height: usize,
    cursor_blink_start: Instant,
}

impl TextEditorModal {
    pub fn new(title: impl Into<String>, initial_text: impl Into<String>) -> Self {
        let text = initial_text.into();
        let cursor = text.len();
        let mut modal = Modal::new(title)
            .with_tone(DialogTone::Confirm)
            .with_buttons(vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Save", ButtonVariant::Default),
            ])
            .with_size(40, 104, 12, 36);
        modal.selected_button = 1; // Default button when Tabbing to buttons is Save
        modal.buttons_focused = false;
        Self {
            modal,
            text,
            cursor,
            scroll: 0,
            desired_col: None,
            focus: TextEditorFocus::Editor,
            editor_rect: None,
            scrollbar: ScrollState::new(),
            last_text_width: 60,
            last_visible_height: 12,
            cursor_blink_start: Instant::now(),
        }
    }

    fn clamp_cursor(&mut self) {
        self.cursor = clamp_char_boundary(&self.text, self.cursor);
    }

    fn reset_blink(&mut self) {
        self.cursor_blink_start = Instant::now();
    }

    fn cursor_is_visible(&self) -> bool {
        (self.cursor_blink_start.elapsed().as_millis() / 530).is_multiple_of(2)
    }

    fn ensure_cursor_visible(&mut self) {
        let width = self.last_text_width.max(1);
        let vis_h = self.last_visible_height.max(1);
        let lines = wrap_lines(&self.text, width);
        let (vrow, _) = cursor_to_visual_with_lines(&self.text, self.cursor, &lines);
        if vrow < self.scroll {
            self.scroll = vrow;
        } else if vrow >= self.scroll + vis_h {
            self.scroll = vrow + 1 - vis_h;
        }
        let max_scroll = lines.len().saturating_sub(vis_h);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        if area.width < 12 || area.height < 8 {
            return;
        }

        let desired_w = ((area.width as u32 * 85) / 100).clamp(56, 104) as u16;
        let desired_h = ((area.height as u32 * 75) / 100).clamp(16, 36) as u16;
        self.modal.buttons_focused = self.focus == TextEditorFocus::Buttons;

        let layout = self
            .modal
            .render_shell(area, buf, mouse_pos, desired_w, desired_h);
        let content = layout.content_area;
        if content.width < 6 || content.height < 4 {
            self.editor_rect = None;
            return;
        }

        // Reserve 1 bottom row inside content_area for the status/help bar
        let box_rect = Rect::new(
            content.x,
            content.y,
            content.width,
            content.height.saturating_sub(1),
        );
        let status_rect = Rect::new(
            content.x,
            content.y + content.height.saturating_sub(1),
            content.width,
            1,
        );

        let editor_border = if self.focus == TextEditorFocus::Editor {
            theme::border_accent()
        } else {
            theme::border_muted()
        };
        let editor_block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(editor_border)
            .style(Style::default().bg(theme::BG_DARK).fg(theme::FG));
        let inner = editor_block.inner(box_rect);
        editor_block.render(box_rect, buf);

        if inner.width < 3 || inner.height == 0 {
            self.editor_rect = None;
            return;
        }

        // Reserve 1 column on right for scrollbar and 1 char headroom for end-of-line cursor
        let text_area = Rect::new(
            inner.x + 1,
            inner.y,
            inner.width.saturating_sub(2),
            inner.height,
        );
        let scrollbar_area = Rect::new(
            inner.x + inner.width.saturating_sub(1),
            inner.y,
            1,
            inner.height,
        );
        self.editor_rect = Some(text_area);

        // Leave 1 column of headroom on the right so a trailing cursor never clips
        let text_width = (text_area.width.saturating_sub(1) as usize).max(1);
        let vis_h = text_area.height as usize;
        self.last_text_width = text_width;
        self.last_visible_height = vis_h;

        let lines = wrap_lines(&self.text, text_width);
        let total_lines = lines.len();
        let max_scroll = total_lines.saturating_sub(vis_h);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }

        self.scrollbar = ScrollState {
            offset: self.scroll,
            visible_lines: vis_h,
            total_lines,
        };
        self.scrollbar.render(scrollbar_area, buf);

        for (i, wl) in lines.iter().skip(self.scroll).take(vis_h).enumerate() {
            let y = text_area.y + i as u16;
            let slice = &self.text[wl.start..wl.end];
            buf.set_stringn(text_area.x, y, slice, text_width, theme::text());
        }

        self.clamp_cursor();
        let (cursor_vrow, cursor_vcol) =
            cursor_to_visual_with_lines(&self.text, self.cursor, &lines);

        if self.focus == TextEditorFocus::Editor
            && cursor_vrow >= self.scroll
            && cursor_vrow < self.scroll + vis_h
        {
            let y = text_area.y + (cursor_vrow - self.scroll) as u16;
            let x = text_area.x + (cursor_vcol as u16).min(text_area.width.saturating_sub(1));
            if self.cursor_is_visible() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(theme::PRIMARY);
                    cell.set_fg(theme::BG);
                }
            }
        }

        // Status / shortcut line
        let char_count = self.text.chars().count();
        let left_info = format!(
            "Ln {}, Col {} · {} chars",
            cursor_vrow + 1,
            cursor_vcol + 1,
            char_count
        );
        let right_hint = if self.focus == TextEditorFocus::Editor {
            "Tab: buttons · Ctrl+Enter: save · Esc: cancel"
        } else {
            "←/→: switch · Enter: confirm · Shift+Tab: editor"
        };
        buf.set_stringn(
            status_rect.x,
            status_rect.y,
            &left_info,
            status_rect.width as usize,
            theme::text_muted(),
        );
        let right_w = right_hint.chars().count() as u16;
        let left_w = left_info.chars().count() as u16;
        if status_rect.width > left_w + right_w + 2 {
            let rx = status_rect.x + status_rect.width.saturating_sub(right_w);
            buf.set_string(rx, status_rect.y, right_hint, theme::text_muted());
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> TextEditorAction {
        self.reset_blink();
        let m = key.modifiers;

        if key.code == KeyCode::Esc {
            return TextEditorAction::Cancel;
        }

        if (key.code == KeyCode::Enter && m.contains(KeyModifiers::CONTROL))
            || (matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S'))
                && (m.contains(KeyModifiers::CONTROL) || m.contains(KeyModifiers::SUPER)))
        {
            return TextEditorAction::Save(self.text.clone());
        }

        match self.focus {
            TextEditorFocus::Buttons => match key.code {
                KeyCode::BackTab => {
                    if self.modal.selected_button > 0 {
                        self.modal.selected_button -= 1;
                    } else {
                        self.focus = TextEditorFocus::Editor;
                    }
                    TextEditorAction::Handled
                }
                KeyCode::Tab => {
                    if self.modal.selected_button + 1 < self.modal.buttons.len() {
                        self.modal.selected_button += 1;
                    } else {
                        self.focus = TextEditorFocus::Editor;
                    }
                    TextEditorAction::Handled
                }
                _ => match self.modal.handle_button_key(key) {
                    ModalKeyAction::Dismiss | ModalKeyAction::ButtonClicked(0) => {
                        TextEditorAction::Cancel
                    }
                    ModalKeyAction::ButtonClicked(1) => TextEditorAction::Save(self.text.clone()),
                    _ => TextEditorAction::Handled,
                },
            },
            TextEditorFocus::Editor => {
                match key.code {
                    KeyCode::Tab => {
                        self.focus = TextEditorFocus::Buttons;
                        self.modal.selected_button = 1; // Save
                        return TextEditorAction::Handled;
                    }
                    KeyCode::BackTab => {
                        self.focus = TextEditorFocus::Buttons;
                        self.modal.selected_button = 0; // Cancel
                        return TextEditorAction::Handled;
                    }
                    KeyCode::Up => {
                        self.move_vertical(-1);
                        return TextEditorAction::Handled;
                    }
                    KeyCode::Down => {
                        self.move_vertical(1);
                        return TextEditorAction::Handled;
                    }
                    KeyCode::PageUp => {
                        let step = self.last_visible_height.saturating_sub(1).max(1) as isize;
                        self.move_vertical(-step);
                        return TextEditorAction::Handled;
                    }
                    KeyCode::PageDown => {
                        let step = self.last_visible_height.saturating_sub(1).max(1) as isize;
                        self.move_vertical(step);
                        return TextEditorAction::Handled;
                    }
                    _ => {}
                }

                // Horizontal / line / word editing resets desired vertical column.
                self.desired_col = None;
                self.clamp_cursor();

                match key.code {
                    KeyCode::Enter => {
                        self.text.insert(self.cursor, '\n');
                        self.cursor += 1;
                    }
                    KeyCode::Home => self.move_visual_line_home(),
                    KeyCode::End => self.move_visual_line_end(),
                    KeyCode::Char('a')
                        if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER =>
                    {
                        self.move_logical_line_start();
                    }
                    KeyCode::Char('e')
                        if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER =>
                    {
                        self.move_logical_line_end();
                    }
                    KeyCode::Left if m.contains(KeyModifiers::CONTROL) => {
                        self.cursor = prev_word_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Right if m.contains(KeyModifiers::CONTROL) => {
                        self.cursor = next_word_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Char('b') if m.contains(KeyModifiers::ALT) => {
                        self.cursor = prev_word_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Char('f') if m.contains(KeyModifiers::ALT) => {
                        self.cursor = next_word_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Left => {
                        self.cursor = prev_char_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Right => {
                        self.cursor = next_char_boundary(&self.text, self.cursor);
                    }
                    KeyCode::Backspace if m.contains(KeyModifiers::SUPER) => {
                        self.delete_to_logical_line_start();
                    }
                    KeyCode::Delete if m.contains(KeyModifiers::SUPER) => {
                        self.delete_to_logical_line_end();
                    }
                    KeyCode::Char('u') if m.contains(KeyModifiers::CONTROL) => {
                        self.delete_to_logical_line_start();
                    }
                    KeyCode::Char('k') if m.contains(KeyModifiers::CONTROL) => {
                        self.delete_to_logical_line_end();
                    }
                    KeyCode::Char('w') if m.contains(KeyModifiers::CONTROL) => {
                        self.delete_word_backward();
                    }
                    KeyCode::Backspace if m.contains(KeyModifiers::ALT) => {
                        self.delete_word_backward();
                    }
                    KeyCode::Char('d') if m.contains(KeyModifiers::ALT) => {
                        self.delete_word_forward();
                    }
                    KeyCode::Backspace => {
                        if self.cursor > 0 {
                            let prev = prev_char_boundary(&self.text, self.cursor);
                            self.text.drain(prev..self.cursor);
                            self.cursor = prev;
                        }
                    }
                    KeyCode::Delete => {
                        if self.cursor < self.text.len() {
                            let next = next_char_boundary(&self.text, self.cursor);
                            self.text.drain(self.cursor..next);
                        }
                    }
                    KeyCode::Char(c) if !c.is_control() && !has_action_modifier(&key) => {
                        self.text.insert(self.cursor, c);
                        self.cursor += c.len_utf8();
                    }
                    _ => {}
                }

                self.ensure_cursor_visible();
                TextEditorAction::Handled
            }
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> TextEditorAction {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(btn_idx) = self.modal.handle_mouse_click(mouse) {
                    return match btn_idx {
                        0 => TextEditorAction::Cancel,
                        1 => TextEditorAction::Save(self.text.clone()),
                        _ => TextEditorAction::Handled,
                    };
                }
                if let Some(rect) = self.editor_rect {
                    if mouse.column >= rect.x
                        && mouse.column < rect.x + rect.width
                        && mouse.row >= rect.y
                        && mouse.row < rect.y + rect.height
                    {
                        self.focus = TextEditorFocus::Editor;
                        self.reset_blink();
                        let rel_row = (mouse.row - rect.y) as usize;
                        let rel_col = (mouse.column - rect.x) as usize;
                        let target_row = self.scroll + rel_row;
                        let width = self.last_text_width.max(1);
                        self.cursor = visual_to_cursor(&self.text, target_row, rel_col, width);
                        self.desired_col = None;
                        return TextEditorAction::Handled;
                    }
                }
                TextEditorAction::Handled
            }
            MouseEventKind::ScrollUp => {
                self.scroll = self.scroll.saturating_sub(2);
                TextEditorAction::Handled
            }
            MouseEventKind::ScrollDown => {
                let width = self.last_text_width.max(1);
                let total = wrap_lines(&self.text, width).len();
                let max_scroll = total.saturating_sub(self.last_visible_height.max(1));
                self.scroll = (self.scroll + 2).min(max_scroll);
                TextEditorAction::Handled
            }
            _ => TextEditorAction::Handled,
        }
    }

    fn move_vertical(&mut self, delta: isize) {
        self.clamp_cursor();
        let width = self.last_text_width.max(1);
        let lines = wrap_lines(&self.text, width);
        if lines.is_empty() {
            return;
        }
        let (cur_row, cur_col) = cursor_to_visual_with_lines(&self.text, self.cursor, &lines);
        let target_col = self.desired_col.unwrap_or(cur_col);
        self.desired_col = Some(target_col);

        let target_row =
            (cur_row as isize + delta).clamp(0, lines.len().saturating_sub(1) as isize) as usize;
        self.cursor = visual_to_cursor_with_lines(&self.text, target_row, target_col, &lines);
        self.ensure_cursor_visible();
    }

    fn move_visual_line_home(&mut self) {
        let width = self.last_text_width.max(1);
        let lines = wrap_lines(&self.text, width);
        let (vrow, _) = cursor_to_visual_with_lines(&self.text, self.cursor, &lines);
        if let Some(wl) = lines.get(vrow) {
            self.cursor = wl.start;
        }
    }

    fn move_visual_line_end(&mut self) {
        let width = self.last_text_width.max(1);
        let lines = wrap_lines(&self.text, width);
        let (vrow, _) = cursor_to_visual_with_lines(&self.text, self.cursor, &lines);
        if let Some(wl) = lines.get(vrow) {
            let is_soft_wrap =
                vrow + 1 < lines.len() && lines[vrow + 1].start == wl.end && wl.end > wl.start;
            if is_soft_wrap {
                self.cursor = prev_char_boundary(&self.text, wl.end);
            } else {
                self.cursor = wl.end;
            }
        }
    }

    fn move_logical_line_start(&mut self) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        self.cursor = start;
    }

    fn move_logical_line_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map(|i| self.cursor + i)
            .unwrap_or(self.text.len());
        self.cursor = end;
    }

    fn delete_to_logical_line_start(&mut self) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        if self.cursor > start {
            self.text.drain(start..self.cursor);
            self.cursor = start;
        }
    }

    fn delete_to_logical_line_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map(|i| self.cursor + i)
            .unwrap_or(self.text.len());
        if end > self.cursor {
            self.text.drain(self.cursor..end);
        }
    }

    fn delete_word_backward(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = prev_word_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
    }

    fn delete_word_forward(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = next_word_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
    }
}

/// Wraps `text` cleanly at word/whitespace boundaries without breaking words mid-word
/// unless a single token exceeds `max_width`. Preserves every UTF-8 byte contiguously
/// within each logical line separated by `\n`.
pub fn wrap_lines(text: &str, max_width: usize) -> Vec<WrappedLine> {
    let width = max_width.max(1);
    let mut result = Vec::new();
    let mut offset = 0usize;

    for logical_line in text.split('\n') {
        let line_start = offset;
        let line_len = logical_line.len();
        if line_len == 0 {
            result.push(WrappedLine {
                start: line_start,
                end: line_start,
            });
        } else {
            let mut pos = 0usize;
            while pos < line_len {
                let mut col = 0usize;
                let mut last_ws_end: Option<usize> = None;
                let mut fit_end = pos;
                let mut overflowed = false;

                for (rel_idx, ch) in logical_line[pos..].char_indices() {
                    let ch_w = ch.width().unwrap_or(0);
                    if col + ch_w > width && rel_idx > 0 {
                        overflowed = true;
                        break;
                    }
                    col += ch_w;
                    let after_ch = pos + rel_idx + ch.len_utf8();
                    fit_end = after_ch;
                    if ch.is_whitespace() {
                        last_ws_end = Some(after_ch);
                    }
                }

                let split_at = if overflowed {
                    match last_ws_end {
                        Some(ws_end) if ws_end > pos => ws_end,
                        _ => fit_end.max(next_char_boundary(logical_line, pos)),
                    }
                } else {
                    line_len
                };

                result.push(WrappedLine {
                    start: line_start + pos,
                    end: line_start + split_at,
                });
                pos = split_at;
            }
        }
        offset += line_len + 1;
    }

    result
}

/// Maps a byte `cursor` in `text` to `(visual_row, visual_col)`.
pub fn cursor_to_visual(text: &str, cursor: usize, max_width: usize) -> (usize, usize) {
    let lines = wrap_lines(text, max_width);
    let cur = clamp_char_boundary(text, cursor);
    cursor_to_visual_with_lines(text, cur, &lines)
}

fn cursor_to_visual_with_lines(text: &str, cursor: usize, lines: &[WrappedLine]) -> (usize, usize) {
    if lines.is_empty() {
        return (0, 0);
    }
    for (row_idx, wl) in lines.iter().enumerate() {
        if cursor >= wl.start && cursor <= wl.end {
            let is_soft_wrap_boundary =
                cursor == wl.end && row_idx + 1 < lines.len() && lines[row_idx + 1].start == wl.end;
            if is_soft_wrap_boundary {
                return (row_idx + 1, 0);
            }
            let col = UnicodeWidthStr::width(&text[wl.start..cursor]);
            return (row_idx, col);
        }
    }
    let last_idx = lines.len() - 1;
    let last = lines[last_idx];
    (
        last_idx,
        UnicodeWidthStr::width(&text[last.start..last.end]),
    )
}

/// Maps a visual `(target_row, target_col)` back to the nearest UTF-8 byte boundary in `text`.
pub fn visual_to_cursor(
    text: &str,
    target_row: usize,
    target_col: usize,
    max_width: usize,
) -> usize {
    let lines = wrap_lines(text, max_width);
    visual_to_cursor_with_lines(text, target_row, target_col, &lines)
}

fn visual_to_cursor_with_lines(
    text: &str,
    target_row: usize,
    target_col: usize,
    lines: &[WrappedLine],
) -> usize {
    if lines.is_empty() {
        return 0;
    }
    let row = target_row.min(lines.len() - 1);
    let wl = lines[row];
    let slice = &text[wl.start..wl.end];
    let is_soft_wrap = row + 1 < lines.len() && lines[row + 1].start == wl.end && wl.end > wl.start;

    let mut col = 0usize;
    let mut last_char_start = wl.start;
    for (rel_idx, ch) in slice.char_indices() {
        if col >= target_col {
            return wl.start + rel_idx;
        }
        last_char_start = wl.start + rel_idx;
        col += ch.width().unwrap_or(0);
    }

    if is_soft_wrap {
        last_char_start
    } else {
        wl.end
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn word_wrap_preserves_whole_words_and_splits_oversized_tokens() {
        let text = "The quick brown fox jumps over the lazy dog.";
        let lines = wrap_lines(text, 16);
        let rendered: Vec<&str> = lines.iter().map(|w| &text[w.start..w.end]).collect();
        assert_eq!(
            rendered,
            vec!["The quick brown ", "fox jumps over ", "the lazy dog."]
        );

        let long_word = "supercalifragilistic";
        let hard = wrap_lines(long_word, 6);
        let parts: Vec<&str> = hard.iter().map(|w| &long_word[w.start..w.end]).collect();
        assert_eq!(parts, vec!["superc", "alifra", "gilist", "ic"]);
    }

    #[test]
    fn utf8_wrapping_and_cursor_mapping_never_panic() {
        let text = "Héllo ✨ world\nSecond 🌍 line here";
        let lines = wrap_lines(text, 8);
        assert!(lines.len() >= 3);
        for offset in 0..=text.len() {
            let (r, _c) = cursor_to_visual(text, offset, 8);
            let mapped = visual_to_cursor(text, r, 3, 8);
            assert!(text.is_char_boundary(mapped));
        }
    }

    #[test]
    fn up_down_moves_cursor_between_visual_lines() {
        let text = "first line here\nsecond line";
        let mut modal = TextEditorModal::new("Edit Description", text);
        modal.last_text_width = 20;
        modal.last_visible_height = 10;
        // Cursor starts at end of "second line" (col 11)
        assert_eq!(modal.cursor, text.len());

        assert_eq!(
            modal.handle_key(key(KeyCode::Up)),
            TextEditorAction::Handled
        );
        // Should move to col 11 on "first line here"
        assert_eq!(modal.cursor, 11);

        assert_eq!(
            modal.handle_key(key(KeyCode::Down)),
            TextEditorAction::Handled
        );
        assert_eq!(modal.cursor, text.len());
    }

    #[test]
    fn tab_switches_to_buttons_and_enter_saves_ctrl_enter_saves() {
        let mut modal = TextEditorModal::new("Edit Description", "abc");

        // Ctrl+Enter saves immediately from Editor
        assert_eq!(
            modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)),
            TextEditorAction::Save("abc".to_string())
        );

        // Plain Enter inserts a newline in Editor
        assert_eq!(
            modal.handle_key(key(KeyCode::Enter)),
            TextEditorAction::Handled
        );
        assert_eq!(modal.text, "abc\n");

        // Tab focuses Buttons (Save selected by default) -> Enter confirms Save
        assert_eq!(
            modal.handle_key(key(KeyCode::Tab)),
            TextEditorAction::Handled
        );
        assert_eq!(modal.focus, TextEditorFocus::Buttons);
        assert_eq!(
            modal.handle_key(key(KeyCode::Enter)),
            TextEditorAction::Save("abc\n".to_string())
        );

        // Esc always cancels
        assert_eq!(
            modal.handle_key(key(KeyCode::Esc)),
            TextEditorAction::Cancel
        );
    }

    #[test]
    fn render_clears_background_without_bleed_through() {
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        for y in 0..area.height {
            buf.set_string(0, y, "BLEED".repeat(16), theme::text());
        }

        let mut modal = TextEditorModal::new("Edit Description", "Clean text");
        modal.render(area, &mut buf, None);

        let modal_rect = modal.modal.modal_area.expect("modal area computed");
        for y in modal_rect.y + 1..modal_rect.y + modal_rect.height - 1 {
            let row_str: String = (modal_rect.x + 1..modal_rect.x + modal_rect.width - 1)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect();
            assert!(
                !row_str.contains("BLEED"),
                "background bled through modal row {y}: {row_str:?}"
            );
        }
    }
}
