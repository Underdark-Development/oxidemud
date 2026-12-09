use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap},
};

use crate::theme;

pub struct TooltipPopup;

impl TooltipPopup {
    pub fn render(
        buf: &mut Buffer,
        screen_area: Rect,
        anchor_x: u16,
        anchor_y: u16,
        message: &str,
        is_toml_error: bool,
    ) {
        if message.is_empty() || screen_area.width < 10 || screen_area.height < 4 {
            return;
        }

        let title = if is_toml_error {
            " ⚠ TOML Error "
        } else {
            " ⚠ Validation Error "
        };
        let border_color = if is_toml_error {
            theme::DANGER
        } else {
            theme::WARNING
        };

        // Determine box width (max 60, min 25)
        let max_line_chars = message
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0);
        let width = ((max_line_chars + 6) as u16)
            .clamp(25, 60)
            .min(screen_area.width.saturating_sub(4));

        // Estimate height based on explicit newlines + wrapped line lengths
        let inner_width = (width.saturating_sub(4) as usize).max(1);
        let lines_needed: usize = message
            .split('\n')
            .map(|l| (l.chars().count().max(1)).div_ceil(inner_width))
            .sum::<usize>()
            .max(1);
        let height = ((lines_needed + 2) as u16)
            .clamp(3, 12)
            .min(screen_area.height.saturating_sub(2));

        // Determine X position (aligned near anchor_x)
        let mut x = anchor_x.saturating_add(2).max(screen_area.x);
        if x + width > screen_area.x + screen_area.width {
            x = screen_area.x + screen_area.width.saturating_sub(width);
        }

        // Determine Y position (default below anchor_y, flip above if near bottom, clamped to top)
        let mut y = anchor_y.saturating_add(1).max(screen_area.y);
        if y + height > screen_area.y + screen_area.height {
            y = anchor_y.saturating_sub(height).max(screen_area.y);
        }
        if y + height > screen_area.y + screen_area.height {
            y = screen_area.y + screen_area.height.saturating_sub(height);
        }

        let popup_area = Rect::new(x, y, width, height);

        // 1. Clear background behind popup
        Widget::render(Clear, popup_area, buf);

        // 2. Render bordered box with title and message text
        let block = Block::default()
            .title(title)
            .title_style(
                Style::default()
                    .fg(border_color)
                    .add_modifier(Modifier::BOLD),
            )
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(border_color))
            .style(theme::canvas_style());

        let paragraph = Paragraph::new(message)
            .style(theme::text())
            .wrap(Wrap { trim: true })
            .block(block);

        Widget::render(paragraph, popup_area, buf);
    }
}
