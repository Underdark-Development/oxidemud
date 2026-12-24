//! Shared dropdown frame helpers and reusable interactive [`DropdownList`].

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::Style,
    widgets::{Block, BorderType, Borders, Widget},
};

use crate::screens::has_action_modifier;
use crate::theme;

/// Draw the rounded border block and fill the interior with the canvas style.
pub fn render_dropdown_box(buf: &mut Buffer, rect: Rect, border_style: Style) {
    if rect.width < 4 || rect.height < 3 {
        return;
    }
    ratatui::widgets::Clear.render(rect, buf);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .style(theme::canvas_style());
    let inner = block.inner(rect);
    block.render(rect, buf);
    for y in inner.y..inner.y + inner.height {
        for x in inner.x..inner.x + inner.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(' ');
                cell.set_style(theme::canvas_style());
            }
        }
    }
}

/// Apply full-row selected background for a dropdown item row.
pub fn highlight_dropdown_row(buf: &mut Buffer, rect: Rect, y: u16) {
    for x in rect.x + 1..rect.x + rect.width - 1 {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_bg(theme::PRIMARY);
        }
    }
}

/// Style for a dropdown item label (highlighted or normal).
pub fn dropdown_item_style(highlighted: bool) -> Style {
    if highlighted {
        theme::selected_row()
    } else {
        Style::default().fg(theme::FG_MUTED).bg(theme::BG)
    }
}

/// Result of handling input inside [`DropdownList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownAction {
    Handled,
    Selected(usize),
    Dismiss,
}

/// Reusable floating dropdown selection menu anchored below (or above) a field.
#[derive(Debug, Clone)]
pub struct DropdownList {
    pub options: Vec<String>,
    pub selected: usize,
    pub scroll: usize,
    pub anchor: Rect,
    pub popup_rect: Option<Rect>,
    pub row_rects: Vec<(usize, Rect)>,
    pub max_visible: usize,
}

impl DropdownList {
    pub fn new(options: Vec<String>, selected: usize, anchor: Rect) -> Self {
        let sel = if options.is_empty() {
            0
        } else {
            selected.min(options.len() - 1)
        };
        Self {
            options,
            selected: sel,
            scroll: 0,
            anchor,
            popup_rect: None,
            row_rects: Vec::new(),
            max_visible: 10,
        }
    }

    pub fn render(&mut self, viewport: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.row_rects.clear();
        self.popup_rect = None;
        if self.options.is_empty() || viewport.width < 8 || viewport.height < 4 {
            return;
        }

        let max_opt_w = self
            .options
            .iter()
            .map(|o| o.chars().count() as u16)
            .max()
            .unwrap_or(10);
        let desired_w = (max_opt_w + 4).max(self.anchor.width.min(36));
        let max_w = viewport.width.saturating_sub(2);
        let width = desired_w.min(max_w).max(14.min(max_w));
        let vis_count = self
            .options
            .len()
            .min(self.max_visible)
            .min(viewport.height.saturating_sub(4) as usize)
            .max(1);
        let height = (vis_count as u16) + 2;

        let x = self
            .anchor
            .x
            .min(viewport.x + viewport.width.saturating_sub(width));
        let below_y = self.anchor.y + self.anchor.height;
        let y = if below_y + height <= viewport.y + viewport.height {
            below_y
        } else {
            self.anchor.y.saturating_sub(height).max(viewport.y)
        };

        let rect = Rect::new(x, y, width, height);
        self.popup_rect = Some(rect);
        render_dropdown_box(buf, rect, theme::border_accent());

        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + vis_count {
            self.scroll = self.selected + 1 - vis_count;
        }

        let inner_w = width.saturating_sub(2);
        for (row_idx, (opt_idx, opt)) in self
            .options
            .iter()
            .enumerate()
            .skip(self.scroll)
            .take(vis_count)
            .enumerate()
        {
            let sy = rect.y + 1 + row_idx as u16;
            let row_rect = Rect::new(rect.x + 1, sy, inner_w, 1);
            self.row_rects.push((opt_idx, row_rect));

            let is_hovered = mouse_pos.is_some_and(|(c, r)| {
                c >= row_rect.x
                    && c < row_rect.x + row_rect.width
                    && r >= row_rect.y
                    && r < row_rect.y + row_rect.height
            });
            let is_sel = opt_idx == self.selected;
            if is_sel {
                highlight_dropdown_row(buf, rect, sy);
            } else if is_hovered {
                for cx in row_rect.x..row_rect.x + row_rect.width {
                    if let Some(cell) = buf.cell_mut((cx, sy)) {
                        cell.set_bg(theme::HOVER);
                    }
                }
            }
            let style = if is_sel {
                dropdown_item_style(true)
            } else if is_hovered {
                Style::default().fg(theme::FG).bg(theme::HOVER)
            } else {
                dropdown_item_style(false)
            };
            let display: String = opt.chars().take(inner_w as usize - 1).collect();
            buf.set_stringn(
                rect.x + 1,
                sy,
                format!(" {display}"),
                inner_w as usize,
                style,
            );
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> DropdownAction {
        if self.options.is_empty() {
            return DropdownAction::Dismiss;
        }
        let len = self.options.len();
        match key.code {
            KeyCode::Esc => DropdownAction::Dismiss,
            KeyCode::Enter | KeyCode::Char(' ') => DropdownAction::Selected(self.selected),
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.selected = if self.selected == 0 {
                    len - 1
                } else {
                    self.selected - 1
                };
                DropdownAction::Handled
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.selected = (self.selected + 1) % len;
                DropdownAction::Handled
            }
            KeyCode::Home => {
                self.selected = 0;
                DropdownAction::Handled
            }
            KeyCode::End => {
                self.selected = len - 1;
                DropdownAction::Handled
            }
            KeyCode::Char(c) if !has_action_modifier(&key) => {
                let lc = c.to_ascii_lowercase();
                for step in 1..=len {
                    let idx = (self.selected + step) % len;
                    if self.options[idx]
                        .trim_start()
                        .to_ascii_lowercase()
                        .starts_with(lc)
                    {
                        self.selected = idx;
                        break;
                    }
                }
                DropdownAction::Handled
            }
            _ => DropdownAction::Handled,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> DropdownAction {
        let len = self.options.len();
        match mouse.kind {
            MouseEventKind::ScrollUp if len > 0 => {
                self.selected = self.selected.saturating_sub(1);
                DropdownAction::Handled
            }
            MouseEventKind::ScrollDown if len > 0 => {
                self.selected = (self.selected + 1).min(len - 1);
                DropdownAction::Handled
            }
            MouseEventKind::Down(MouseButton::Left) => {
                for &(idx, rect) in &self.row_rects {
                    if mouse.column >= rect.x
                        && mouse.column < rect.x + rect.width
                        && mouse.row >= rect.y
                        && mouse.row < rect.y + rect.height
                    {
                        self.selected = idx;
                        return DropdownAction::Selected(idx);
                    }
                }
                DropdownAction::Dismiss
            }
            _ => DropdownAction::Handled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;

    #[test]
    fn dropdown_list_navigates_selects_and_dismisses() {
        let mut dd = DropdownList::new(
            vec!["north".into(), "south".into(), "northeast".into()],
            0,
            Rect::new(2, 2, 16, 1),
        );
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 20));
        dd.render(Rect::new(0, 0, 40, 20), &mut buf, None);
        assert!(dd.popup_rect.is_some());
        assert_eq!(dd.row_rects.len(), 3);

        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
            DropdownAction::Handled
        );
        assert_eq!(dd.selected, 1);
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            DropdownAction::Selected(1)
        );
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            DropdownAction::Dismiss
        );
    }
}
