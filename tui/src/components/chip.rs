//! Reusable pill/chip component for inline badges, tags, and multi-select options.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use unicode_width::UnicodeWidthStr;

use crate::theme::{self, ButtonVariant};

/// Styled pill chip rendered with a solid background instead of literal brackets.
#[derive(Debug, Clone, Copy)]
pub struct Chip<'a> {
    pub label: &'a str,
    pub variant: ButtonVariant,
    pub active: bool,
    pub emphasized: bool,
    pub removable: bool,
    pub checked: Option<bool>,
    pub on_selected_row: bool,
}

impl<'a> Chip<'a> {
    /// Creates a plain default chip for `label`.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            variant: ButtonVariant::Default,
            active: false,
            emphasized: false,
            removable: false,
            checked: None,
            on_selected_row: false,
        }
    }

    /// Sets the semantic color variant.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Highlights the chip as currently focused or hovered.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Emphasizes the chip label (bold).
    pub fn emphasized(mut self, emphasized: bool) -> Self {
        self.emphasized = emphasized;
        self
    }

    /// Displays a trailing `✕` removal indicator.
    pub fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }

    /// Displays a leading `✓` check indicator for multi-select options.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Adjusts background/foreground contrast when rendered inside a `PRIMARY`-selected row.
    pub fn on_selected_row(mut self, on_selected_row: bool) -> Self {
        self.on_selected_row = on_selected_row;
        self
    }

    /// Returns the formatted pill text (space-padded, never literal `[...]` brackets).
    pub fn text(&self) -> String {
        match (self.checked, self.removable) {
            (Some(true), _) => format!(" ✓ {} ", self.label),
            (Some(false), _) => format!("   {} ", self.label),
            (None, true) => format!(" {} ✕ ", self.label),
            (None, false) => format!(" {} ", self.label),
        }
    }

    /// Returns the terminal cell width of this chip.
    pub fn width(&self) -> u16 {
        UnicodeWidthStr::width(self.text().as_str()) as u16
    }

    /// Computes the chip style using consistent precedence across screens and modals.
    pub fn style(&self) -> Style {
        if self.active {
            Style::default()
                .fg(theme::FG_ON_ACCENT)
                .bg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else if self.on_selected_row {
            Style::default().fg(theme::FG_BRIGHT).bg(theme::BG_DARK)
        } else if let Some(checked) = self.checked {
            if checked {
                Style::default().fg(theme::POSITIVE).bg(theme::BG_DARK)
            } else {
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK)
            }
        } else {
            theme::chip_style(self.variant, self.emphasized)
        }
    }

    /// Converts this chip into an owned `Span<'static>` for embedding in a `Line`.
    pub fn to_span(&self) -> Span<'static> {
        Span::styled(self.text(), self.style())
    }

    /// Renders this chip directly into `buf` at `(x, y)` and returns its bounding `Rect`.
    pub fn render(&self, buf: &mut Buffer, x: u16, y: u16) -> Rect {
        let text = self.text();
        let w = UnicodeWidthStr::width(text.as_str()) as u16;
        buf.set_string(x, y, &text, self.style());
        Rect::new(x, y, w, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_formats_without_literal_brackets() {
        assert_eq!(Chip::new("indoors").text(), " indoors ");
        assert_eq!(Chip::new("safe").removable(true).text(), " safe ✕ ");
        assert_eq!(Chip::new("warrior").checked(true).text(), " ✓ warrior ");
        assert_eq!(Chip::new("mage").checked(false).text(), "   mage ");
    }

    #[test]
    fn chip_styles_use_background_fills() {
        let plain = Chip::new("tag");
        assert_eq!(plain.style().bg, Some(theme::SURFACE));
        assert_eq!(plain.style().fg, Some(theme::PRIMARY));

        let selected_row = Chip::new("tag").on_selected_row(true);
        assert_eq!(selected_row.style().bg, Some(theme::BG_DARK));
        assert_eq!(selected_row.style().fg, Some(theme::FG_BRIGHT));

        let active = Chip::new("tag").active(true);
        assert_eq!(active.style().bg, Some(theme::PRIMARY));
        assert_eq!(active.style().fg, Some(theme::FG_ON_ACCENT));

        let checked = Chip::new("opt").checked(true);
        assert_eq!(checked.style().fg, Some(theme::POSITIVE));
        assert_eq!(checked.style().bg, Some(theme::BG_DARK));
    }
}
