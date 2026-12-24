//! Generic modal shell component.
//!
//! Provides backdrop dimming, centered responsive geometry, rounded tone-aware
//! borders, an inline bold title, an interior content area, and a right-aligned
//! button row using standard [`Button`] chips.
//!
//! Specialized modals (such as [`RecordModal`] or dialogs) build on or wrap
//! this component so all overlays throughout Spade share a single consistent
//! aesthetic, keyboard navigation contract, and mouse hit-testing behavior.

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};

use crate::components::button::is_safe_button_label;
use crate::components::Button;
use crate::theme::{self, ButtonState, DialogTone};

/// Apply consistent dimming across the full backdrop behind an overlay/modal.
pub fn dim_backdrop(buf: &mut Buffer, area: Rect) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_style(cell.style().add_modifier(Modifier::DIM));
                if cell.fg == theme::FG {
                    cell.set_fg(theme::FG_FAINT);
                }
            }
        }
    }
}

/// Geometry produced by rendering the modal shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModalLayout {
    /// The full bounding rect of the modal dialog (including borders).
    pub modal_area: Rect,
    /// The content viewport inside the modal, strictly between the title and button row.
    pub content_area: Rect,
    /// The bounding rect of the button bar at the bottom.
    pub button_bar_area: Rect,
}

/// Action resulting from a keyboard event dispatched to the modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKeyAction {
    /// Key event was consumed by button navigation (e.g. Tab or Left/Right arrows).
    Handled,
    /// A button was triggered (by Enter, Space, or shortcut). Returns button index.
    ButtonClicked(usize),
    /// The modal was dismissed (Esc pressed or safe/cancel button activated).
    Dismiss,
    /// Key was not consumed by the modal shell and may be processed by content inputs.
    Ignored,
}

/// Generic base modal shell.
#[derive(Debug, Clone)]
pub struct Modal {
    pub title: String,
    pub tone: DialogTone,
    pub buttons: Vec<Button>,
    pub selected_button: usize,
    pub button_rects: Vec<Rect>,
    pub min_width: u16,
    pub max_width: u16,
    pub min_height: u16,
    pub max_height: u16,
    pub modal_area: Option<Rect>,
    pub buttons_focused: bool,
}

impl Modal {
    /// Create a new modal with a title and default dimensions.
    pub fn new(title: impl Into<String>) -> Self {
        Modal {
            title: title.into(),
            tone: DialogTone::Confirm,
            buttons: Vec::new(),
            selected_button: 0,
            button_rects: Vec::new(),
            min_width: 50,
            max_width: 86,
            min_height: 12,
            max_height: 32,
            modal_area: None,
            buttons_focused: true,
        }
    }

    /// Set the emotional/visual tone of the modal (affecting its border color).
    pub fn with_tone(mut self, tone: DialogTone) -> Self {
        self.tone = tone;
        self
    }

    /// Set the list of action buttons displayed in the right-aligned bottom row.
    pub fn with_buttons(mut self, buttons: Vec<Button>) -> Self {
        self.buttons = buttons;
        self.selected_button = self
            .buttons
            .iter()
            .position(|b| is_safe_label(b.label()))
            .unwrap_or(0);
        self
    }

    /// Set dimension boundaries (min/max width and height).
    pub fn with_size(mut self, min_w: u16, max_w: u16, min_h: u16, max_h: u16) -> Self {
        self.min_width = min_w;
        self.max_width = max_w;
        self.min_height = min_h;
        self.max_height = max_h;
        self
    }

    /// Total width required for the bottom button row.
    pub fn button_row_width(&self) -> u16 {
        if self.buttons.is_empty() {
            return 0;
        }
        let btn_gap = 2u16;
        let sum: u16 = self.buttons.iter().map(Button::width).sum();
        sum + btn_gap * (self.buttons.len().saturating_sub(1) as u16)
    }

    /// Check whether a screen coordinate falls within the modal area.
    pub fn contains(&self, x: u16, y: u16) -> bool {
        self.modal_area
            .is_some_and(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
    }

    /// Computes the centered modal rect given available parent viewport area.
    pub fn compute_rect(&self, area: Rect, desired_w: u16, desired_h: u16) -> Rect {
        let title_w = self.title.chars().count() as u16 + 6;
        let btn_w = self.button_row_width() + 6;
        let w = desired_w
            .max(title_w)
            .max(btn_w)
            .clamp(self.min_width, self.max_width)
            .min(area.width.saturating_sub(2));
        let h = desired_h
            .clamp(self.min_height, self.max_height)
            .min(area.height.saturating_sub(2));

        let x = area.x + (area.width.saturating_sub(w)) / 2;
        let y = area.y + (area.height.saturating_sub(h)) / 2;
        Rect::new(x, y, w, h)
    }

    /// Renders the modal backdrop, rounded frame, title, and button bar.
    /// Returns the layout geometry indicating where child content should render.
    pub fn render_shell(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
        desired_w: u16,
        desired_h: u16,
    ) -> ModalLayout {
        if area.width < 10 || area.height < 4 {
            self.modal_area = None;
            self.button_rects.clear();
            return ModalLayout {
                modal_area: Rect::default(),
                content_area: Rect::default(),
                button_bar_area: Rect::default(),
            };
        }
        let modal_area = self.compute_rect(area, desired_w, desired_h);
        self.modal_area = Some(modal_area);

        // 1. Dim surrounding backdrop and clear modal region
        dim_backdrop(buf, area);
        Clear.render(modal_area, buf);
        for y in modal_area.y..modal_area.y + modal_area.height {
            for x in modal_area.x..modal_area.x + modal_area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::BG_DARK);
                }
            }
        }

        // 2. Render rounded outer border
        let border_color = theme::dialog_border_color(self.tone);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(border_color))
            .style(Style::default().bg(theme::BG_DARK));
        let inner = block.inner(modal_area);
        block.render(modal_area, buf);
        if inner.width < 4 || inner.height < 2 {
            self.button_rects.clear();
            return ModalLayout {
                modal_area,
                content_area: Rect::default(),
                button_bar_area: Rect::default(),
            };
        }

        // 3. Render inline bold title at top
        let title_style = Style::default()
            .fg(theme::PRIMARY)
            .bg(theme::BG_DARK)
            .add_modifier(Modifier::BOLD);
        let title_max = inner.width.saturating_sub(2) as usize;
        let title_disp: String = self.title.chars().take(title_max).collect();
        buf.set_string(inner.x + 1, inner.y, title_disp, title_style);

        // 4. Button bar geometry & rendering (at bottom of inner rect, 1-cell inset)
        let btn_row_h = if self.buttons.is_empty() { 0 } else { 1 };
        let btn_row_y = inner.y + inner.height.saturating_sub(1);
        let btn_row_w = self.button_row_width();
        let usable_w = inner.width.saturating_sub(2);
        let btn_bar_area = Rect::new(inner.x + 1, btn_row_y, usable_w, btn_row_h);

        self.button_rects.clear();
        if !self.buttons.is_empty() {
            let mut btn_x = inner.x + 1 + usable_w.saturating_sub(btn_row_w);
            let btn_gap = 2u16;
            let max_btn_right = inner.x + inner.width.saturating_sub(1);

            for (i, button) in self.buttons.iter().enumerate() {
                if btn_x + button.width() > max_btn_right {
                    break;
                }
                let is_hovered = mouse_pos.is_some_and(|(col, row)| {
                    row == btn_row_y && col >= btn_x && col < btn_x + button.width()
                });
                let state = if (self.buttons_focused && self.selected_button == i) || is_hovered {
                    ButtonState::Active
                } else {
                    ButtonState::Inactive
                };
                let rect = button.render(buf, btn_x, btn_row_y, state);
                self.button_rects.push(rect);
                btn_x += button.width() + btn_gap;
            }
        }

        // 5. Content area between title and buttons
        let content_y = inner.y + 2;
        let content_h = inner
            .height
            .saturating_sub(2) // after title + gap
            .saturating_sub(btn_row_h + 1); // before buttons + gap
        let content_area = Rect::new(
            inner.x + 1,
            content_y,
            inner.width.saturating_sub(2),
            content_h,
        );

        ModalLayout {
            modal_area,
            content_area,
            button_bar_area: btn_bar_area,
        }
    }

    /// Process a keyboard event specifically targeting the modal shell / buttons.
    pub fn handle_button_key(&mut self, key: KeyEvent) -> ModalKeyAction {
        if key.code == KeyCode::Esc {
            return ModalKeyAction::Dismiss;
        }
        if self.buttons.is_empty() {
            return ModalKeyAction::Ignored;
        }

        let len = self.buttons.len();
        match key.code {
            KeyCode::Tab | KeyCode::Right => {
                self.selected_button = (self.selected_button + 1) % len;
                ModalKeyAction::Handled
            }
            KeyCode::BackTab | KeyCode::Left => {
                self.selected_button = (self.selected_button + len - 1) % len;
                ModalKeyAction::Handled
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                ModalKeyAction::ButtonClicked(self.selected_button)
            }
            _ => ModalKeyAction::Ignored,
        }
    }

    /// Process mouse clicks on modal buttons. Returns button index if clicked.
    pub fn handle_mouse_click(&self, mouse: MouseEvent) -> Option<usize> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return None;
        }
        let (col, row) = (mouse.column, mouse.row);
        for (i, rect) in self.button_rects.iter().enumerate() {
            if col >= rect.x && col < rect.x + rect.width && row == rect.y {
                return Some(i);
            }
        }
        None
    }

    /// Index of the "safe" (cancel/close/dismiss) button if present.
    pub fn safe_button_index(&self) -> usize {
        self.buttons
            .iter()
            .position(|b| is_safe_label(b.label()))
            .unwrap_or(0)
    }
}

fn is_safe_label(label: &str) -> bool {
    is_safe_button_label(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ButtonVariant;
    use ratatui::crossterm::event::KeyModifiers;

    #[test]
    fn test_modal_compute_rect_centered() {
        let modal = Modal::new("Test Modal").with_size(40, 60, 10, 20);
        let area = Rect::new(0, 0, 100, 50);
        let rect = modal.compute_rect(area, 50, 15);
        assert_eq!(rect.width, 50);
        assert_eq!(rect.height, 15);
        assert_eq!(rect.x, 25);
        assert_eq!(rect.y, 17);
    }

    #[test]
    fn test_modal_button_navigation() {
        let mut modal = Modal::new("Confirm").with_buttons(vec![
            Button::new("Cancel", ButtonVariant::Neutral),
            Button::new("Save", ButtonVariant::Default),
        ]);
        assert_eq!(modal.selected_button, 0); // Default to Cancel (safe)

        let action = modal.handle_button_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(action, ModalKeyAction::Handled);
        assert_eq!(modal.selected_button, 1);

        let action_enter =
            modal.handle_button_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(action_enter, ModalKeyAction::ButtonClicked(1));

        let action_esc = modal.handle_button_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(action_esc, ModalKeyAction::Dismiss);
    }

    #[test]
    fn modal_buttons_keep_horizontal_padding_from_borders() {
        let mut modal = Modal::new("Tight").with_buttons(vec![
            Button::new("Cancel", ButtonVariant::Neutral),
            Button::new("Confirm Changes", ButtonVariant::Default),
        ]);
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        let _ = modal.render_shell(area, &mut buf, None, 30, 12);
        let modal_area = modal.modal_area.expect("modal area");
        let first = modal.button_rects.first().expect("first button");
        let last = modal.button_rects.last().expect("last button");
        assert!(
            first.x >= modal_area.x + 2,
            "first button ({}) must leave border + space inside modal ({})",
            first.x,
            modal_area.x
        );
        assert!(
            last.right() <= modal_area.right() - 2,
            "last button right ({}) must leave space + border inside modal ({})",
            last.right(),
            modal_area.right()
        );
    }
}
