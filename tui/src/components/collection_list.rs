//! Borderless structured collection list component.
//!
//! Renders a title row with count + right-aligned action `Chip`s, a thin
//! hairline divider, and airy rows with left accent focus rail, inline status
//! chips, and right-aligned per-row action chips with exact hit-test rects.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

use crate::components::Chip;
use crate::theme::{self, ButtonVariant};

/// Action chip displayed on a collection header or row.
#[derive(Debug, Clone, Copy)]
pub struct CollectionAction {
    pub id: &'static str,
    pub label: &'static str,
    pub variant: ButtonVariant,
}

/// One visual row inside a [`CollectionList`].
#[derive(Debug, Clone)]
pub struct CollectionRow {
    pub primary: String,
    pub secondary: Option<String>,
    pub chips: Vec<(String, ButtonVariant)>,
    pub actions: Vec<CollectionAction>,
    pub error: Option<(String, bool)>,
}

/// Bounding rectangles emitted by [`CollectionList::render`] for mouse routing.
#[derive(Debug, Clone, Default)]
pub struct CollectionListRenderOut {
    pub header_rect: Option<Rect>,
    pub header_action_rects: Vec<(&'static str, Rect)>,
    pub row_rects: Vec<(usize, Rect)>,
    pub row_action_rects: Vec<(usize, &'static str, Rect)>,
}

/// Borderless CMS collection list widget.
pub struct CollectionList<'a> {
    pub title: &'a str,
    pub count: usize,
    pub header_actions: &'a [CollectionAction],
    pub rows: &'a [CollectionRow],
    pub selected: Option<usize>,
    pub header_focused: bool,
    pub sub_section: bool,
    pub hovered: Option<usize>,
    pub empty_message: &'a str,
}

impl<'a> CollectionList<'a> {
    pub fn new(title: &'a str, count: usize, rows: &'a [CollectionRow]) -> Self {
        Self {
            title,
            count,
            header_actions: &[],
            rows,
            selected: None,
            header_focused: false,
            sub_section: false,
            hovered: None,
            empty_message: "No entries yet",
        }
    }

    pub fn sub_section(mut self, sub: bool) -> Self {
        self.sub_section = sub;
        self
    }

    pub fn header_actions(mut self, actions: &'a [CollectionAction]) -> Self {
        self.header_actions = actions;
        self
    }

    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    pub fn header_focused(mut self, focused: bool) -> Self {
        self.header_focused = focused;
        self
    }

    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn empty_message(mut self, msg: &'a str) -> Self {
        self.empty_message = msg;
        self
    }

    /// Expected row height for layout planning.
    pub fn desired_height(&self) -> u16 {
        let body = if self.rows.is_empty() {
            1
        } else {
            self.rows.len() as u16
        };
        2 + body
    }

    /// Renders the list into `area` and returns hit-test rects.
    pub fn render(&self, area: Rect, buf: &mut Buffer) -> CollectionListRenderOut {
        let mut out = CollectionListRenderOut::default();
        if area.width < 8 || area.height < 2 {
            return out;
        }

        // Row 0: Header
        let header_bg = if self.header_focused {
            theme::SURFACE
        } else {
            theme::BG
        };
        fill_rect_row(buf, area.x, area.y, area.width, header_bg);
        if self.header_focused {
            buf.set_string(
                area.x,
                area.y,
                "▎",
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(header_bg)
                    .add_modifier(Modifier::BOLD),
            );
        }
        let title_x = area.x + if self.header_focused { 1 } else { 0 };
        let title_fg = if self.sub_section && !self.header_focused {
            theme::FG_BRIGHT
        } else {
            theme::PRIMARY
        };
        let title_style = Style::default()
            .fg(title_fg)
            .bg(header_bg)
            .add_modifier(Modifier::BOLD);
        buf.set_stringn(
            title_x,
            area.y,
            self.title,
            area.width.saturating_sub(4) as usize,
            title_style,
        );
        let count_x = title_x + UnicodeWidthStr::width(self.title) as u16 + 2;
        if count_x + 3 < area.x + area.width {
            let count_str = format!("{}", self.count);
            buf.set_string(
                count_x,
                area.y,
                &count_str,
                Style::default().fg(theme::FG_MUTED).bg(header_bg),
            );
        }

        let mut right_x = area.x + area.width;
        for action in self.header_actions.iter().rev() {
            let chip = Chip::new(action.label)
                .variant(action.variant)
                .emphasized(action.id == "add");
            let cw = chip.width();
            if right_x.saturating_sub(area.x) <= cw + 2 {
                break;
            }
            let cx = right_x - cw;
            let rect = chip.render(buf, cx, area.y);
            out.header_action_rects.push((action.id, rect));
            right_x = cx.saturating_sub(1);
        }
        out.header_rect = Some(Rect::new(area.x, area.y, area.width, 1));

        // Row 1: Hairline divider
        let rule = "─".repeat(area.width as usize);
        buf.set_string(
            area.x,
            area.y + 1,
            &rule,
            Style::default().fg(theme::FG_FAINT),
        );

        let body_h = area.height.saturating_sub(2) as usize;
        if body_h == 0 {
            return out;
        }

        if self.rows.is_empty() {
            buf.set_stringn(
                area.x + 2,
                area.y + 2,
                self.empty_message,
                area.width.saturating_sub(3) as usize,
                Style::default().fg(theme::FG_FAINT),
            );
            return out;
        }

        for (i, row) in self.rows.iter().take(body_h).enumerate() {
            let y = area.y + 2 + i as u16;
            let is_selected = self.selected == Some(i);
            let is_hovered = self.hovered == Some(i);
            let has_err = row.error.is_some();
            let err_is_toml = row.error.as_ref().is_some_and(|(_, is_t)| *is_t);

            let bg = if has_err && !is_selected {
                theme::DANGER_BG
            } else if is_selected {
                theme::SURFACE
            } else if is_hovered {
                theme::PANEL
            } else if i % 2 == 1 {
                theme::BG_DARK
            } else {
                theme::BG
            };
            fill_rect_row(buf, area.x, y, area.width, bg);

            if has_err {
                let rail_fg = if err_is_toml {
                    theme::DANGER
                } else {
                    theme::WARNING
                };
                buf.set_string(area.x, y, "▎", Style::default().fg(rail_fg).bg(bg));
            } else if is_selected {
                buf.set_string(
                    area.x,
                    y,
                    "▎",
                    Style::default()
                        .fg(theme::PRIMARY)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                );
            }

            // Right-aligned row action chips first so text truncates cleanly.
            let mut row_right = area.x + area.width;
            for action in row.actions.iter().rev() {
                let chip = Chip::new(action.label)
                    .variant(action.variant)
                    .on_selected_row(is_selected);
                let cw = chip.width();
                if row_right.saturating_sub(area.x) <= cw + 6 {
                    break;
                }
                let cx = row_right - cw;
                let rect = chip.render(buf, cx, y);
                out.row_action_rects.push((i, action.id, rect));
                row_right = cx.saturating_sub(1);
            }

            let mut cx = area.x + 2;
            let primary_style = if is_selected {
                Style::default()
                    .fg(theme::FG)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD)
            } else if has_err {
                Style::default()
                    .fg(if err_is_toml {
                        theme::DANGER
                    } else {
                        theme::WARNING
                    })
                    .bg(bg)
            } else {
                Style::default().fg(theme::FG).bg(bg)
            };
            let max_primary = row_right.saturating_sub(cx) as usize;
            buf.set_stringn(cx, y, &row.primary, max_primary, primary_style);
            cx = cx.saturating_add(
                (UnicodeWidthStr::width(row.primary.as_str()).min(max_primary)) as u16 + 2,
            );

            if let Some(ref sec) = row.secondary
                && cx + 4 < row_right
            {
                let max_sec = row_right.saturating_sub(cx) as usize;
                buf.set_stringn(
                    cx,
                    y,
                    sec,
                    max_sec,
                    Style::default().fg(theme::FG_MUTED).bg(bg),
                );
                cx = cx
                    .saturating_add((UnicodeWidthStr::width(sec.as_str()).min(max_sec)) as u16 + 2);
            }

            for (label, variant) in &row.chips {
                let chip = Chip::new(label)
                    .variant(*variant)
                    .on_selected_row(is_selected);
                let cw = chip.width();
                if cx + cw > row_right {
                    break;
                }
                chip.render(buf, cx, y);
                cx += cw + 1;
            }

            out.row_rects.push((i, Rect::new(area.x, y, area.width, 1)));
        }

        out
    }
}

fn fill_rect_row(buf: &mut Buffer, x: u16, y: u16, width: u16, bg: ratatui::style::Color) {
    for col in x..x + width {
        if let Some(cell) = buf.cell_mut((col, y)) {
            cell.set_char(' ');
            cell.set_bg(bg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_header_divider_rows_and_hit_rects() {
        let header_actions = [CollectionAction {
            id: "add",
            label: "+ Add",
            variant: ButtonVariant::Default,
        }];
        let rows = vec![CollectionRow {
            primary: "north".to_string(),
            secondary: Some("market_stall".to_string()),
            chips: vec![("door".to_string(), ButtonVariant::Warning)],
            actions: vec![CollectionAction {
                id: "edit",
                label: "✎",
                variant: ButtonVariant::Default,
            }],
            error: None,
        }];
        let list = CollectionList::new("Exits", 1, &rows)
            .header_actions(&header_actions)
            .selected(Some(0));
        let mut buf = Buffer::empty(Rect::new(0, 0, 50, 5));
        let out = list.render(Rect::new(0, 0, 50, 5), &mut buf);
        assert_eq!(out.header_action_rects.len(), 1);
        assert_eq!(out.row_rects.len(), 1);
        assert_eq!(out.row_action_rects.len(), 1);
        let row2: String = (0..50).map(|x| buf[(x, 2)].symbol()).collect();
        assert!(row2.starts_with('▎'));
        assert!(row2.contains("north"));
        assert!(row2.contains("market_stall"));
        assert!(row2.contains("door"));
    }
}
