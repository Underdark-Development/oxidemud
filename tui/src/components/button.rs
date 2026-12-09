//! Chip-style button widget.
//!
//! Follows the "Spade UI/UX Design Guide": a ` Label ` chip with one space of
//! padding on each side, styled through `theme::button_style`. Buttons are the
//! shared building block for dialog action rows and inline table action chips.

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};

use crate::theme::{self, ButtonState, ButtonVariant};

/// Alignment options for a [`ButtonRow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonRowAlign {
    #[default]
    Right,
    Left,
    Center,
}

/// Shared horizontal row of [`Button`] chips with consistent 2-space spacing,
/// safe default selection, keyboard cycling, and mouse hit-testing.
#[derive(Debug, Clone)]
pub struct ButtonRow {
    pub buttons: Vec<Button>,
    pub selected: usize,
    pub gap: u16,
    pub align: ButtonRowAlign,
    pub rects: Vec<Rect>,
}

impl ButtonRow {
    pub fn new(buttons: Vec<Button>) -> Self {
        let selected = buttons
            .iter()
            .position(|b| is_safe_button_label(b.label()))
            .unwrap_or(0);
        Self {
            buttons,
            selected,
            gap: 2,
            align: ButtonRowAlign::Right,
            rects: Vec::new(),
        }
    }

    pub fn with_align(mut self, align: ButtonRowAlign) -> Self {
        self.align = align;
        self
    }

    pub fn with_selected(mut self, selected: usize) -> Self {
        if !self.buttons.is_empty() {
            self.selected = selected.min(self.buttons.len() - 1);
        }
        self
    }

    pub fn total_width(&self) -> u16 {
        if self.buttons.is_empty() {
            return 0;
        }
        let sum: u16 = self.buttons.iter().map(Button::width).sum();
        sum + self.gap * (self.buttons.len().saturating_sub(1)) as u16
    }

    pub fn render(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        focused: bool,
        mouse_pos: Option<(u16, u16)>,
    ) -> &[Rect] {
        self.rects.clear();
        if self.buttons.is_empty() || area.width == 0 || area.height == 0 {
            return &self.rects;
        }

        let row_w = self.total_width();
        let start_x = match self.align {
            ButtonRowAlign::Left => area.x,
            ButtonRowAlign::Right => area.x + area.width.saturating_sub(row_w),
            ButtonRowAlign::Center => area.x + area.width.saturating_sub(row_w) / 2,
        };

        let mut x = start_x;
        let y = area.y;
        for (i, button) in self.buttons.iter().enumerate() {
            let w = button.width();
            if x >= area.x + area.width {
                break;
            }
            let hovered = mouse_pos.is_some_and(|(col, row)| row == y && col >= x && col < x + w);
            let state = if (focused && self.selected == i) || hovered {
                ButtonState::Active
            } else {
                ButtonState::Inactive
            };
            let rect = button.render(buf, x, y, state);
            self.rects.push(rect);
            x = x.saturating_add(w + self.gap);
        }
        &self.rects
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<usize> {
        if self.buttons.is_empty() {
            return None;
        }
        let len = self.buttons.len();
        match key.code {
            KeyCode::Right | KeyCode::Tab => {
                self.selected = (self.selected + 1) % len;
                None
            }
            KeyCode::Left | KeyCode::BackTab => {
                self.selected = (self.selected + len - 1) % len;
                None
            }
            KeyCode::Enter | KeyCode::Char(' ') => Some(self.selected),
            _ => None,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<usize> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return None;
        }
        for (i, rect) in self.rects.iter().enumerate() {
            if mouse.column >= rect.x
                && mouse.column < rect.x + rect.width
                && mouse.row >= rect.y
                && mouse.row < rect.y + rect.height
            {
                self.selected = i;
                return Some(i);
            }
        }
        None
    }
}

pub(crate) fn is_safe_button_label(label: &str) -> bool {
    let first_word = label
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase());
    matches!(
        first_word.as_deref(),
        Some("cancel" | "no" | "dismiss" | "close")
    )
}

/// A chip-style button rendered from the semantic button tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    label: String,
    variant: ButtonVariant,
}

impl Button {
    /// Create a button with the given label and visual role.
    pub fn new(label: impl Into<String>, variant: ButtonVariant) -> Self {
        Button {
            label: label.into(),
            variant,
        }
    }

    /// The button's label text.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The button's visual role.
    pub fn variant(&self) -> ButtonVariant {
        self.variant
    }

    /// Number of columns the rendered chip occupies (label plus one space of
    /// padding on each side).
    pub fn width(&self) -> u16 {
        self.label.chars().count() as u16 + 2
    }

    /// Render the chip at `(x, y)` in the given state, returning the occupied
    /// rect (used for hit-testing and layout).
    pub fn render(&self, buf: &mut Buffer, x: u16, y: u16, state: ButtonState) -> Rect {
        let style = theme::button_style(self.variant, state);
        let label = format!(" {} ", self.label);
        let width = label.chars().count() as u16;
        buf.set_string(x, y, &label, style);
        Rect::new(x, y, width, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;

    #[test]
    fn width_includes_padding() {
        let btn = Button::new("Allow", ButtonVariant::Default);
        assert_eq!(btn.width(), 7); // 5 chars + 2 padding
    }

    #[test]
    fn render_draws_label_with_padding() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 1));
        let btn = Button::new("OK", ButtonVariant::Default);
        let rect = btn.render(&mut buf, 0, 0, ButtonState::Inactive);
        assert_eq!(rect.width, 4);
        assert_eq!(buf[(2, 0)].symbol(), "K");
        assert_eq!(buf[(0, 0)].symbol(), " ");
        assert_eq!(buf[(1, 0)].symbol(), "O");
        assert_eq!(buf[(3, 0)].symbol(), " ");
    }
}
