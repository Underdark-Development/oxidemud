use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};

use crate::components::button::is_safe_button_label;
use crate::components::modal::dim_backdrop;
use crate::components::Button;
use crate::screens::has_action_modifier;
use crate::theme::{self, ButtonState, ButtonVariant, DialogTone};

/// Modal confirmation/informational dialog.
///
/// Rendered per the Spade UI/UX Design Guide: a rounded border tinted by tone,
/// an inline bold `PRIMARY` title line, a word-wrapped message, and a
/// right-aligned row of chip buttons. Keyboard focus defaults to the safe
/// option (Cancel/No/Dismiss) and `Esc` activates it; `Enter`/`Space` activate
/// the focused button; `Tab`/arrows cycle focus; single-letter accelerator
/// hints (e.g. `Allow (a)`) activate their button.
pub struct Dialog {
    tone: DialogTone,
    title: String,
    message: String,
    buttons: Vec<Button>,
    selected: usize,
    button_rects: Vec<Rect>,
    wrapped_lines: Vec<String>,
}

impl Dialog {
    pub fn new(tone: DialogTone, title: &str, message: &str, buttons: &[String]) -> Self {
        let buttons: Vec<Button> = buttons
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let variant = dialog_button_variant(tone, i, buttons.len());
                Button::new(label.clone(), variant)
            })
            .collect();
        let selected = buttons
            .iter()
            .position(|b| is_safe_label(b.label()))
            .unwrap_or(0);
        Dialog {
            tone,
            title: title.to_string(),
            message: message.to_string(),
            buttons,
            selected,
            button_rects: Vec::new(),
            wrapped_lines: Vec::new(),
        }
    }

    /// Buttons currently shown by this dialog, in order.
    pub fn buttons(&self) -> &[Button] {
        &self.buttons
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        if self.buttons.is_empty() {
            return;
        }

        // Button row width: chip widths joined by two-space gaps.
        let btn_gap = 2u16;
        let btn_row_w = self.buttons.iter().map(Button::width).sum::<u16>()
            + btn_gap * (self.buttons.len().saturating_sub(1)) as u16;

        // Start with a content width that fits the button row and title with horizontal padding.
        let title_width = self.title.chars().count() as u16;
        let mut inner_w = (btn_row_w + 2).max(title_width + 2).max(40);

        // Word-wrap the message to the available width, then widen if needed.
        self.wrapped_lines = word_wrap(&self.message, (inner_w.saturating_sub(4)).max(1) as usize);
        let max_line_w = self
            .wrapped_lines
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0) as u16;
        if max_line_w + 4 > inner_w {
            inner_w = max_line_w + 4;
            let wrap = (inner_w.saturating_sub(4)).max(1) as usize;
            self.wrapped_lines = word_wrap(&self.message, wrap);
        }

        if area.width < 14 || area.height < 8 {
            return;
        }
        let msg_lines = self.wrapped_lines.len() as u16;
        // Inner rows: pad, title, gap, message, gap, buttons, pad.
        let max_w = area.width.saturating_sub(2);
        let max_h = area.height.saturating_sub(2);
        let width = (inner_w + 2).min(max_w);
        let height = (msg_lines + 8).min(max_h);
        if width < 10 || height < 6 {
            return;
        }
        // Re-wrap if clamped narrower than desired inner width.
        let clamped_inner_w = width.saturating_sub(2);
        let wrap_cols = clamped_inner_w.saturating_sub(4).max(1) as usize;
        self.wrapped_lines = word_wrap(&self.message, wrap_cols);

        let x = area.x + area.width.saturating_sub(width) / 2;
        let y = area.y + area.height.saturating_sub(height) / 2;
        let overlay = Rect::new(x, y, width, height);

        dim_backdrop(buf, area);
        Clear.render(overlay, buf);
        for fill_y in overlay.y..overlay.y + overlay.height {
            for fill_x in overlay.x..overlay.x + overlay.width {
                if let Some(cell) = buf.cell_mut((fill_x, fill_y)) {
                    cell.set_char(' ');
                    cell.set_style(Style::default().bg(theme::BG_DARK));
                }
            }
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme::dialog_border_color(self.tone)))
            .style(Style::default().bg(theme::BG_DARK));
        let inner = block.inner(overlay);
        block.render(overlay, buf);
        if inner.width < 4 || inner.height < 4 {
            return;
        }

        let title_style = Style::default()
            .fg(theme::PRIMARY)
            .bg(theme::BG_DARK)
            .add_modifier(Modifier::BOLD);
        let title_max = inner.width.saturating_sub(2) as usize;
        let title_disp: String = self.title.chars().take(title_max).collect();
        buf.set_string(inner.x + 1, inner.y + 1, title_disp, title_style);

        let max_msg_lines = inner.height.saturating_sub(5) as usize;
        let msg_style = Style::default().fg(theme::FG).bg(theme::BG_DARK);
        for (i, line) in self.wrapped_lines.iter().take(max_msg_lines).enumerate() {
            let max_chars = inner.width.saturating_sub(2) as usize;
            let trimmed: String = line.chars().take(max_chars).collect();
            buf.set_string(inner.x + 1, inner.y + 3 + i as u16, trimmed, msg_style);
        }

        // Right-aligned button row with 1-cell horizontal padding inside the inner box.
        let btn_row_y = inner.y + inner.height.saturating_sub(2);
        let usable_w = inner.width.saturating_sub(2);
        let mut btn_x = inner.x + 1 + usable_w.saturating_sub(btn_row_w);
        self.button_rects.clear();
        let max_btn_right = inner.x + inner.width.saturating_sub(1);
        for (i, button) in self.buttons.iter().enumerate() {
            if btn_x + button.width() > max_btn_right {
                break;
            }
            let is_hovered = mouse_pos.is_some_and(|(col, row)| {
                row == btn_row_y && col >= btn_x && col < btn_x + button.width()
            });
            let state = if self.selected == i || is_hovered {
                ButtonState::Active
            } else {
                ButtonState::Inactive
            };
            let rect = button.render(buf, btn_x, btn_row_y, state);
            self.button_rects.push(rect);
            btn_x += button.width() + btn_gap;
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<usize> {
        if self.buttons.is_empty() {
            return None;
        }
        let len = self.buttons.len();
        match key.code {
            KeyCode::Tab | KeyCode::Right => {
                self.selected = (self.selected + 1) % len;
                None
            }
            KeyCode::BackTab | KeyCode::Left => {
                self.selected = (self.selected + len - 1) % len;
                None
            }
            KeyCode::Enter | KeyCode::Char(' ') => Some(self.selected),
            KeyCode::Esc => Some(self.safe_index()),
            KeyCode::Char(c) if !has_action_modifier(&key) => self.accelerator_index(c),
            _ => None,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<usize> {
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            for (i, rect) in self.button_rects.iter().enumerate() {
                if mouse.column >= rect.x
                    && mouse.column < rect.x + rect.width
                    && mouse.row >= rect.y
                    && mouse.row < rect.y + rect.height
                {
                    self.selected = i;
                    return Some(i);
                }
            }
        }
        None
    }

    /// Index of the safe (non-destructive) option: Cancel/No/Dismiss/Close.
    fn safe_index(&self) -> usize {
        self.buttons
            .iter()
            .position(|b| is_safe_label(b.label()))
            .unwrap_or(0)
    }

    /// Index of the button whose accelerator hint matches `ch` (e.g. `(d)`).
    fn accelerator_index(&self, ch: char) -> Option<usize> {
        let needle = ch.to_ascii_lowercase();
        self.buttons.iter().position(|b| {
            b.label()
                .split('(')
                .nth(1)
                .and_then(|tail| tail.chars().next())
                .is_some_and(|c| c.to_ascii_lowercase() == needle)
        })
    }
}

fn is_safe_label(label: &str) -> bool {
    is_safe_button_label(label)
}

/// Assign a visual role to a dialog button by position: the first button is a
/// neutral escape hatch (Cancel), the final button is the confirm action
/// (destructive when the dialog is destructive), and middle buttons are
/// primary actions.
fn dialog_button_variant(tone: DialogTone, index: usize, len: usize) -> ButtonVariant {
    if index == 0 {
        ButtonVariant::Neutral
    } else if index == len - 1 && tone == DialogTone::Destructive {
        ButtonVariant::Destructive
    } else {
        ButtonVariant::Default
    }
}

fn word_wrap(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut result = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split(' ') {
            if word.is_empty() {
                continue;
            }
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_width
            {
                result.push(current.clone());
                current.clear();
            }
            if current.is_empty() {
                current.push_str(word);
            } else {
                current.push(' ');
                current.push_str(word);
            }
        }
        if !current.is_empty() {
            result.push(current);
        } else if text.contains('\n') {
            // Preserve empty lines from explicit newlines
            result.push(String::new());
        }
    }
    if result.is_empty() && !text.is_empty() {
        // Single word that didn't get split
        result.push(text.to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(tone: DialogTone) -> Dialog {
        Dialog::new(
            tone,
            "Are you sure?",
            "This will delete the record.",
            &["Cancel".into(), "Delete".into()],
        )
    }

    #[test]
    fn test_word_wrap_no_wrap() {
        assert_eq!(word_wrap("hello world", 80), vec!["hello world"]);
    }

    #[test]
    fn test_word_wrap_forces_break() {
        let lines = word_wrap("hello world", 5);
        assert_eq!(lines, vec!["hello", "world"]);
    }

    #[test]
    fn test_word_wrap_exact_fit() {
        let lines = word_wrap("hello world", 11);
        assert_eq!(lines, vec!["hello world"]);
    }

    #[test]
    fn test_word_wrap_newlines() {
        let lines = word_wrap("line1\nline2", 80);
        assert_eq!(lines, vec!["line1", "line2"]);
    }

    #[test]
    fn test_word_wrap_email_like() {
        let lines = word_wrap("Hello player,\n\nWelcome to the game!", 30);
        assert_eq!(lines, vec!["Hello player,", "", "Welcome to the game!"]);
    }

    #[test]
    fn destructive_dialog_variants() {
        let d = dialog(DialogTone::Destructive);
        assert_eq!(d.buttons[0].variant(), ButtonVariant::Neutral);
        assert_eq!(d.buttons[1].variant(), ButtonVariant::Destructive);
    }

    #[test]
    fn default_focus_is_safe_option() {
        let d = dialog(DialogTone::Destructive);
        assert_eq!(d.selected, 0); // Cancel
    }

    #[test]
    fn escape_activates_safe_option() {
        let mut d = dialog(DialogTone::Destructive);
        d.selected = 1;
        let key = KeyEvent::new(KeyCode::Esc, ratatui::crossterm::event::KeyModifiers::NONE);
        assert_eq!(d.handle_key(key), Some(0));
    }

    #[test]
    fn tab_cycles_focus() {
        let mut d = dialog(DialogTone::Destructive);
        d.selected = 1;
        let tab = KeyEvent::new(KeyCode::Tab, ratatui::crossterm::event::KeyModifiers::NONE);
        assert_eq!(d.handle_key(tab), None);
        assert_eq!(d.selected, 0);
    }

    #[test]
    fn accelerator_activates_matching_button() {
        let mut d = Dialog::new(
            DialogTone::Confirm,
            "Allow?",
            "Grant access?",
            &["Deny (n)".into(), "Allow (y)".into()],
        );
        let key = KeyEvent::new(
            KeyCode::Char('y'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        );
        assert_eq!(d.handle_key(key), Some(1));
    }

    #[test]
    fn inactive_button_uses_primary_text() {
        let style = crate::theme::button_style(ButtonVariant::Default, ButtonState::Inactive);
        assert_eq!(style.fg, Some(crate::theme::PRIMARY));
    }

    #[test]
    fn dialog_buttons_keep_horizontal_padding_from_borders() {
        let mut d = Dialog::new(
            DialogTone::Confirm,
            "Unsaved",
            "Save changes?",
            &[
                "Cancel".into(),
                "Save & Quit".into(),
                "Quit Without Saving".into(),
            ],
        );
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        d.render(area, &mut buf, None);
        let first = d.button_rects.first().expect("first button");
        let last = d.button_rects.last().expect("last button");
        assert_eq!(
            buf[(first.x - 1, first.y)].symbol(),
            " ",
            "leftmost button must have space before border"
        );
        assert_eq!(
            buf[(last.right(), last.y)].symbol(),
            " ",
            "rightmost button must have space before right border"
        );
    }
}
