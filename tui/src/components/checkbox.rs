//! Reusable checkbox widget (`☑ Label` / `☐ Label`).
//!
//! Renders the checkbox glyph to the left of its label without redundant
//! `"True"` / `"False"` text.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

use crate::theme;

/// Single-row checkbox control (`☑ <label>` / `☐ <label>`).
#[derive(Debug, Clone, Copy)]
pub struct Checkbox<'a> {
    pub label: &'a str,
    pub checked: bool,
    pub focused: bool,
    pub hovered: bool,
    pub bg: ratatui::style::Color,
}

impl<'a> Checkbox<'a> {
    /// Returns the checkbox glyph for inline table cells or list items.
    pub fn glyph(checked: bool) -> &'static str {
        if checked {
            "☑"
        } else {
            "☐"
        }
    }

    /// Creates a checkbox with the given label and state.
    pub fn new(label: &'a str, checked: bool) -> Self {
        Self {
            label,
            checked,
            focused: false,
            hovered: false,
            bg: theme::BG,
        }
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn bg(mut self, bg: ratatui::style::Color) -> Self {
        self.bg = bg;
        self
    }

    /// Renders `☑ <label>` or `☐ <label>` within `max_w` and returns the bounding rect.
    pub fn render(&self, buf: &mut Buffer, x: u16, y: u16, max_w: u16) -> Rect {
        if max_w == 0 {
            return Rect::new(x, y, 0, 0);
        }
        let glyph = Self::glyph(self.checked);
        let text = format!("{glyph} {}", self.label);
        let width = (text.chars().count() as u16).min(max_w);

        let glyph_style = if self.focused {
            Style::default()
                .fg(if self.checked {
                    theme::POSITIVE
                } else {
                    theme::PRIMARY
                })
                .bg(self.bg)
                .add_modifier(Modifier::BOLD)
        } else if self.hovered {
            Style::default()
                .fg(theme::PRIMARY)
                .bg(self.bg)
                .add_modifier(Modifier::BOLD)
        } else if self.checked {
            Style::default()
                .fg(theme::POSITIVE)
                .bg(self.bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_MUTED).bg(self.bg)
        };

        let label_style = if self.focused {
            Style::default()
                .fg(theme::PRIMARY)
                .bg(self.bg)
                .add_modifier(Modifier::BOLD)
        } else if self.hovered || self.checked {
            Style::default().fg(theme::FG).bg(self.bg)
        } else {
            Style::default().fg(theme::FG_BRIGHT).bg(self.bg)
        };

        buf.set_stringn(x, y, glyph, max_w as usize, glyph_style);
        if max_w > 1 {
            let tail = format!(" {}", self.label);
            buf.set_stringn(
                x + 1,
                y,
                &tail,
                max_w.saturating_sub(1) as usize,
                label_style,
            );
        }

        Rect::new(x, y, width, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_checkbox_left_of_label_without_true_false() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 2));
        Checkbox::new("Two-Way Exit", true).render(&mut buf, 0, 0, 30);
        Checkbox::new("Open in Entities Editor", false).render(&mut buf, 0, 1, 30);

        let row0: String = (0..30).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        let row1: String = (0..30).map(|x| buf[(x, 1)].symbol().to_string()).collect();
        assert!(row0.starts_with("☑ Two-Way Exit"));
        assert!(row1.starts_with("☐ Open in Entities Editor"));
        assert!(!row0.contains("True"));
        assert!(!row1.contains("False"));
    }

    #[test]
    fn focused_and_hovered_checkbox_do_not_highlight_label_background() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 2));
        Checkbox::new("Two-Way", true)
            .focused(true)
            .render(&mut buf, 0, 0, 20);
        Checkbox::new("Two-Way", false)
            .hovered(true)
            .render(&mut buf, 0, 1, 20);

        for x in 0..9 {
            assert_eq!(buf[(x, 0)].bg, theme::BG);
            assert_eq!(buf[(x, 1)].bg, theme::BG);
        }
    }
}
