//! Unified contextual bottom key-hint bar widget.
//!
//! Renders a full-width strip of `key label` pairs separated by muted `·`
//! delimiters on `theme::PANEL`, clipped cleanly to fit narrow viewports.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

use crate::theme;

/// Shared footer hint bar rendered consistently across all screens.
pub struct HintBar<'a> {
    items: &'a [(&'a str, &'a str)],
}

impl<'a> HintBar<'a> {
    pub fn new(items: &'a [(&'a str, &'a str)]) -> Self {
        Self { items }
    }

    pub fn render(&self, buf: &mut Buffer, area: Rect) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        let bg = Style::default().bg(theme::PANEL);
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_char(' ');
                cell.set_style(bg);
            }
        }

        let key_style = Style::default()
            .fg(theme::PRIMARY)
            .bg(theme::PANEL)
            .add_modifier(Modifier::BOLD);
        let desc_style = Style::default().fg(theme::FG_MUTED).bg(theme::PANEL);
        let sep_style = Style::default().fg(theme::FG_FAINT).bg(theme::PANEL);

        let mut x = area.x.saturating_add(1);
        let max_x = area.x.saturating_add(area.width);

        for (i, &(key, desc)) in self.items.iter().enumerate() {
            let sep_w = if i > 0 { 3u16 } else { 0u16 };
            let key_w = key.chars().count() as u16;
            let gap_w = if desc.is_empty() { 0 } else { 1u16 };
            let desc_w = desc.chars().count() as u16;
            let needed = sep_w + key_w + gap_w + desc_w;

            if x.saturating_add(needed) > max_x {
                break;
            }

            if i > 0 {
                buf.set_string(x, area.y, " · ", sep_style);
                x += 3;
            }
            if key == "/" {
                buf.set_string(x, area.y, key, key_style);
                x += key_w;
            } else {
                for (part_idx, part) in key.split('/').enumerate() {
                    if part_idx > 0 {
                        buf.set_string(x, area.y, "/", desc_style);
                        x += 1;
                    }
                    let pw = part.chars().count() as u16;
                    buf.set_string(x, area.y, part, key_style);
                    x += pw;
                }
            }
            if !desc.is_empty() {
                buf.set_string(x, area.y, " ", desc_style);
                x += 1;
                buf.set_string(x, area.y, desc, desc_style);
                x += desc_w;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_hints_without_overflow() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 28, 1));
        let hints = &[
            ("Enter", "Edit"),
            ("Ctrl+S", "Save"),
            ("?", "This Help Would Clip"),
        ];
        HintBar::new(hints).render(&mut buf, Rect::new(0, 0, 28, 1));
        let row: String = (0..28).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert!(row.contains("Enter Edit"));
        assert!(row.contains("Ctrl+S Save"));
        assert!(!row.contains("Would Clip"));
    }

    #[test]
    fn slash_separators_inside_multi_key_hints_render_muted_gray() {
        let area = Rect::new(0, 0, 40, 1);
        let mut buf = Buffer::empty(area);
        let hints = &[("[/]/\\", "Floor"), ("/", "Jump")];
        HintBar::new(hints).render(&mut buf, area);

        // Layout: " [/]/\\ Floor · / Jump"
        assert_eq!(buf[(1, 0)].symbol(), "[");
        assert_eq!(buf[(1, 0)].fg, theme::PRIMARY);
        assert_eq!(buf[(2, 0)].symbol(), "/");
        assert_eq!(buf[(2, 0)].fg, theme::FG_MUTED);
        assert_eq!(buf[(3, 0)].symbol(), "]");
        assert_eq!(buf[(3, 0)].fg, theme::PRIMARY);
        assert_eq!(buf[(4, 0)].symbol(), "/");
        assert_eq!(buf[(4, 0)].fg, theme::FG_MUTED);
        assert_eq!(buf[(5, 0)].symbol(), "\\");
        assert_eq!(buf[(5, 0)].fg, theme::PRIMARY);

        // Standalone "/" key stays bold primary
        let jump_slash_x = (0..40)
            .find(|&x| buf[(x, 0)].symbol() == "/" && buf[(x + 2, 0)].symbol() == "J")
            .expect("standalone / before Jump");
        assert_eq!(buf[(jump_slash_x, 0)].fg, theme::PRIMARY);
    }
}
