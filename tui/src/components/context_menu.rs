use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};

use crate::theme::{self};

/// Actions emitted by [`ContextMenu`] input handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextMenuAction {
    Handled,
    Triggered(String),
    Dismiss,
}

pub struct ContextMenu {
    pub items: Vec<(String, String)>,
    pub selected: usize,
    pub x: u16,
    pub y: u16,
}

impl ContextMenu {
    pub fn new(items: Vec<(String, String)>, x: u16, y: u16) -> Self {
        ContextMenu {
            items,
            selected: 0,
            x,
            y,
        }
    }

    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
    }

    pub fn select_prev(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.items.len() - 1
        } else {
            self.selected - 1
        };
    }

    pub fn selected_action(&self) -> &str {
        self.items
            .get(self.selected)
            .map(|(_, action)| action.as_str())
            .unwrap_or("")
    }

    pub fn compute_rect(&self, area: Rect) -> Rect {
        let max_label_w = self
            .items
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(15) as u16;
        let width = (max_label_w + 4).min(area.width.max(4));
        let height = (self.items.len() as u16 + 2).min(area.height.max(3));

        let rel_x = self
            .x
            .saturating_sub(area.x)
            .min(area.width.saturating_sub(width));
        let rel_y = self
            .y
            .saturating_sub(area.y)
            .min(area.height.saturating_sub(height));
        Rect::new(area.x + rel_x, area.y + rel_y, width, height)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> ContextMenuAction {
        match key.code {
            KeyCode::Esc => ContextMenuAction::Dismiss,
            KeyCode::Up | KeyCode::Char('k') => {
                self.select_prev();
                ContextMenuAction::Handled
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.select_next();
                ContextMenuAction::Handled
            }
            KeyCode::Enter => {
                let act = self.selected_action().to_string();
                if act.is_empty() {
                    ContextMenuAction::Dismiss
                } else {
                    ContextMenuAction::Triggered(act)
                }
            }
            _ => ContextMenuAction::Handled,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) -> ContextMenuAction {
        let rect = self.compute_rect(area);
        let col = mouse.column;
        let row = mouse.row;
        let in_box = col >= rect.x
            && col < rect.x + rect.width
            && row >= rect.y
            && row < rect.y + rect.height;
        let in_interior = in_box
            && col > rect.x
            && col + 1 < rect.x + rect.width
            && row > rect.y
            && row + 1 < rect.y + rect.height;

        match mouse.kind {
            MouseEventKind::Moved => {
                if in_interior {
                    let idx = (row - rect.y - 1) as usize;
                    if idx < self.items.len() {
                        self.selected = idx;
                    }
                }
                ContextMenuAction::Handled
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if in_interior {
                    let idx = (row - rect.y - 1) as usize;
                    if let Some((_, act)) = self.items.get(idx) {
                        self.selected = idx;
                        return ContextMenuAction::Triggered(act.clone());
                    }
                }
                if in_box {
                    ContextMenuAction::Handled
                } else {
                    ContextMenuAction::Dismiss
                }
            }
            MouseEventKind::Down(_) => ContextMenuAction::Dismiss,
            _ => ContextMenuAction::Handled,
        }
    }
}

impl Widget for &ContextMenu {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 6 || area.height < 3 || self.items.is_empty() {
            return;
        }
        let menu_area = self.compute_rect(area);
        Clear.render(menu_area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::border_accent())
            .style(theme::canvas_style());

        let inner = block.inner(menu_area);
        block.render(menu_area, buf);

        for (i, (label, _)) in self.items.iter().enumerate() {
            let iy = inner.y + i as u16;
            if iy >= inner.y + inner.height {
                break;
            }
            let is_selected = i == self.selected;
            let style = if is_selected {
                theme::selected_row()
            } else {
                theme::text()
            };
            for x in inner.x..inner.x + inner.width {
                if let Some(cell) = buf.cell_mut((x, iy)) {
                    cell.set_char(' ');
                    cell.set_style(style);
                }
            }
            let marker = if is_selected { "▸ " } else { "  " };
            let line = Line::from(Span::styled(format!("{}{}", marker, label), style));
            buf.set_line(inner.x, iy, &line, inner.width);
        }
    }
}
