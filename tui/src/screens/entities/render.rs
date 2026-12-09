use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier as RatModifier, Style},
    widgets::{Block, Borders, Widget},
};

use super::super::Screen;
use super::*;
use crate::components::ScrollState;
use crate::theme;
use oxide_core::format::RichText;

impl EntitiesScreen {
    pub(super) fn render_help(&self, area: Rect, buf: &mut Buffer) {
        let help_text = vec![
            " Keyboard shortcuts ",
            "",
            "  ?          Toggle help",
            "  Esc        Close detail / help",
            "  Tab        Focus: tree \u{2194} detail",
            "  Shift+Tab  Reverse focus",
            "  \u{2191}/\u{2193}        Navigate current pane",
            "  \u{2192}/\u{2190}        Expand / collapse node",
            "  Enter      Open entity detail",
            "  /          Search/filter tree",
            "",
            "  Ctrl+S       Save entity",
            "  Ctrl+Shift+S Save all entities",
            "  Ctrl+N       Create new entity",
            "  Ctrl+Shift+D Duplicate entity",
            "  Ctrl+E       Toggle Form / Raw TOML",
            "  Ctrl+R       Reload / sync (online)",
            "  Ctrl+P       Command palette",
            "  F1-F5        Switch screens",
            "  Ctrl+D       Quit",
            "",
            " Mouse ",
            "",
            "  Scroll     Scroll tree or table",
            "  Click      Select tree node",
            "  Double-clk Open detail / toggle",
        ];

        let help_width = 40u16;
        let help_height = help_text.len() as u16 + 2;
        let help_x = area.x + (area.width.saturating_sub(help_width)) / 2;
        let help_y = area.y + (area.height.saturating_sub(help_height)) / 2;

        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_style(Style::default().fg(theme::FG_MUTED));
                }
            }
        }

        let help_area = Rect::new(help_x, help_y, help_width, help_height);
        let help_block = Block::default()
            .title(" Help ")
            .borders(Borders::ALL)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(theme::border_muted())
            .style(theme::canvas_style());
        help_block.render(help_area, buf);

        for (i, line) in help_text.iter().enumerate() {
            let ly = help_y + 1 + i as u16;
            if ly < help_y + help_height - 1 {
                buf.set_string(help_x + 2, ly, line, theme::text());
            }
        }
    }

    pub(super) fn rich_text_to_ratatui_style(seg: &oxide_core::format::Segment) -> Style {
        use oxide_core::format::Color as CoreColor;
        let fg = match seg.fg {
            CoreColor::Default => ratatui::style::Color::Reset,
            CoreColor::Black => ratatui::style::Color::Black,
            CoreColor::Red => ratatui::style::Color::Red,
            CoreColor::Green => ratatui::style::Color::Green,
            CoreColor::Yellow => ratatui::style::Color::Yellow,
            CoreColor::Blue => ratatui::style::Color::Blue,
            CoreColor::Magenta => ratatui::style::Color::Magenta,
            CoreColor::Cyan => ratatui::style::Color::Cyan,
            CoreColor::White => ratatui::style::Color::White,
            CoreColor::BrightBlack => ratatui::style::Color::Indexed(245),
            CoreColor::BrightRed => ratatui::style::Color::LightRed,
            CoreColor::BrightGreen => ratatui::style::Color::LightGreen,
            CoreColor::BrightYellow => ratatui::style::Color::LightYellow,
            CoreColor::BrightBlue => ratatui::style::Color::LightBlue,
            CoreColor::BrightMagenta => ratatui::style::Color::LightMagenta,
            CoreColor::BrightCyan => ratatui::style::Color::LightCyan,
            CoreColor::BrightWhite => ratatui::style::Color::White,
            CoreColor::Indexed(i) => ratatui::style::Color::Indexed(i),
        };
        let mut style = Style::default().fg(fg);
        let mut mods = RatModifier::default();
        if seg.modifiers.has(oxide_core::format::Modifier::BOLD) {
            mods |= RatModifier::BOLD;
        }
        if seg.modifiers.has(oxide_core::format::Modifier::ITALIC) {
            mods |= RatModifier::ITALIC;
        }
        if seg.modifiers.has(oxide_core::format::Modifier::DIM) {
            mods |= RatModifier::DIM;
        }
        if seg.modifiers.has(oxide_core::format::Modifier::UNDERLINE) {
            mods |= RatModifier::UNDERLINED;
        }
        if seg.modifiers.has(oxide_core::format::Modifier::BLINK) {
            mods |= RatModifier::SLOW_BLINK;
        }
        style = style.add_modifier(mods);
        style
    }

    pub(super) fn rich_text_to_buf(
        rt: &RichText,
        buf: &mut Buffer,
        x: u16,
        y: u16,
        max_w: u16,
        max_h: u16,
    ) {
        let mut cx = x;
        let mut cy = y;
        for seg in rt.segments() {
            let style = Self::rich_text_to_ratatui_style(seg);
            for ch in seg.text.chars() {
                if ch == '\n' {
                    cy += 1;
                    cx = x;
                    if cy >= y + max_h {
                        return;
                    }
                    continue;
                }
                if cx >= x + max_w {
                    cy += 1;
                    cx = x;
                    if cy >= y + max_h {
                        return;
                    }
                }
                if let Some(cell) = buf.cell_mut((cx, cy)) {
                    cell.set_char(ch);
                    cell.set_style(style);
                }
                cx += 1;
            }
        }
    }

    pub(super) fn show_preview(&mut self, title: String, content: RichText) {
        self.preview = Some(PreviewState { title, content });
    }

    pub(super) fn render_preview(&self, area: Rect, buf: &mut Buffer) {
        let preview = match self.preview {
            Some(ref p) => p,
            None => return,
        };

        let plain_text = preview.content.as_plain();
        let line_count = plain_text.lines().count().max(1);
        let max_content_w = plain_text
            .lines()
            .map(|l| l.len())
            .max()
            .unwrap_or(40)
            .min(60) as u16;
        let content_h = (line_count as u16).min(area.height.saturating_sub(6));
        let modal_w = (max_content_w + 4)
            .min(area.width.saturating_sub(4))
            .max(20);
        let modal_h = (content_h + 4).min(area.height.saturating_sub(4)).max(5);
        let modal_x = area.x + (area.width.saturating_sub(modal_w)) / 2;
        let modal_y = area.y + (area.height.saturating_sub(modal_h)) / 2;

        // Dim background
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_style(Style::default().fg(theme::FG_MUTED));
                }
            }
        }

        let modal_area = Rect::new(modal_x, modal_y, modal_w, modal_h);
        let title_str = format!(" {} ", preview.title);
        let block = ratatui::widgets::Block::default()
            .title(title_str)
            .borders(ratatui::widgets::Borders::ALL)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(theme::border_muted())
            .style(theme::canvas_style());
        block.render(modal_area, buf);

        let inner_x = modal_x + 2;
        let inner_y = modal_y + 1;
        let inner_w = modal_w.saturating_sub(4).max(1);
        let inner_h = modal_h.saturating_sub(2).max(1);

        Self::rich_text_to_buf(&preview.content, buf, inner_x, inner_y, inner_w, inner_h);

        // Dismiss hint
        if inner_y + content_h + 1 < modal_y + modal_h - 1 {
            let hint_y = modal_y + modal_h - 2;
            buf.set_string(
                modal_x + 2,
                hint_y,
                "Esc/Enter to dismiss",
                theme::text_muted(),
            );
        }
    }

    pub(super) fn render_inner(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        if area.width < 2 || area.height < 2 {
            return;
        }

        self.sync_detail_changes();

        let tree_muted = self.focus == Focus::Detail;
        let detail_muted = self.focus == Focus::Tree;

        // Fill full area with DarkGray (Entities panel background)
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(theme::PANEL);
                }
            }
        }

        let content_y = area.y + 1;
        let content_h = area.height.saturating_sub(1);

        let tree_width = self.tree_width_pct(area.width);

        if self.preview.is_some() {
            self.render_preview(area, buf);
            return;
        }

        if self.show_help {
            self.render_help(area, buf);
            return;
        }

        self.tree.hovered = mouse_pos.and_then(|(col, row)| {
            if row >= content_y
                && row < content_y + content_h
                && col >= area.x
                && col < area.x + tree_width
            {
                let line = (row - content_y) as usize;
                let idx = line + self.tree.scroll.offset;
                (idx < self.tree.flatten().len()).then_some(idx)
            } else {
                None
            }
        });

        if self.search_focus {
            let search_text = format!(" / {}", self.search.as_deref().unwrap_or(""));
            buf.set_string(
                area.x,
                area.y,
                &search_text,
                Style::default().fg(theme::PRIMARY).bg(theme::PANEL),
            );
            let s_len = self
                .search
                .as_deref()
                .map(|s| s.chars().count())
                .unwrap_or(0);
            let cursor_x = area.x + 3 + s_len as u16;
            if cursor_x < area.x + area.width {
                buf.set_string(
                    cursor_x,
                    area.y,
                    "\u{2588}",
                    Style::default().fg(theme::PRIMARY).bg(theme::PANEL),
                );
            }
        } else {
            let title_fg = if tree_muted {
                theme::FG_MUTED
            } else {
                theme::FG
            };
            buf.set_string(
                area.x,
                area.y,
                " Entities ",
                Style::default().fg(title_fg).bg(theme::PANEL),
            );
            // Sync badge + Sync (Ctrl+R) chip, right-aligned in the header row
            if area.width >= 32 {
                const CHIP_TXT: &str = " Sync (Ctrl+R) ";
                let chip_w = CHIP_TXT.chars().count() as u16;
                let right = area.x + area.width;
                buf.set_string(
                    right.saturating_sub(chip_w),
                    area.y,
                    CHIP_TXT,
                    theme::chip_style(theme::ButtonVariant::Default, false),
                );
                let (badge_txt, badge_color) = self.sync_badge_text();
                if !badge_txt.is_empty() {
                    let badge_w = badge_txt.chars().count() as u16;
                    let badge_x = right.saturating_sub(chip_w).saturating_sub(badge_w);
                    buf.set_string(
                        badge_x,
                        area.y,
                        &badge_txt,
                        Style::default().fg(badge_color).bg(theme::PANEL),
                    );
                }
            }
        }

        let tree_width = self.tree_width_pct(area.width);

        let detail_x = area.x + tree_width + 1;

        self.tree.muted = tree_muted;
        let tree_area = Rect::new(area.x, content_y, tree_width, content_h);
        let content_lines = tree_area.height as usize;
        self.tree.update_scroll(content_lines);
        self.scrollbar = ScrollState {
            offset: self.tree.scroll.offset,
            visible_lines: self.tree.scroll.visible_lines,
            total_lines: self.tree.scroll.total_lines,
        };
        self.tree.render(tree_area, buf);

        let tree_scroll_area = Rect::new(
            tree_area.x + tree_area.width.saturating_sub(1),
            content_y,
            1,
            content_h,
        );
        self.scrollbar.render(tree_scroll_area, buf);

        // Detail side: fill with Black, render " Detail " title
        let detail_area = Rect::new(
            detail_x,
            content_y,
            area.width.saturating_sub(tree_width).saturating_sub(1),
            content_h,
        );
        for y in detail_area.y..detail_area.y + detail_area.height {
            for x in detail_area.x..detail_area.x + detail_area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(theme::BG);
                }
            }
        }
        let detail_title_fg = if detail_muted {
            theme::FG_MUTED
        } else {
            theme::FG
        };
        buf.set_string(
            detail_area.x,
            detail_area.y - 1,
            " Detail ",
            Style::default().fg(detail_title_fg).bg(theme::BG),
        );

        if let Some(ref mut detail) = self.detail {
            detail.muted = detail_muted;
            if detail_area.width >= 4 && detail_area.height >= 4 {
                let inner_h = detail_area.height.saturating_sub(1);
                let render_area =
                    Rect::new(detail_area.x, detail_area.y, detail_area.width, inner_h);
                detail.render(render_area, buf, mouse_pos);

                let hint_line =
                    " ↑↓ Navigate  •  Space Toggle  •  Enter Edit  •  Tab Tree  •  Ctrl+E Raw ";
                let hint_w = hint_line.chars().count() as u16;
                if hint_w < detail_area.width {
                    buf.set_string(
                        detail_area.x + 2,
                        detail_area.y + detail_area.height - 1,
                        hint_line,
                        Style::default().fg(theme::FG_FAINT).bg(theme::BG),
                    );
                }
            } else if detail_area.width >= 4 && detail_area.height >= 2 {
                detail.render(detail_area, buf, mouse_pos);
            }
        }

        if let Some(ref menu) = self.context_menu {
            ratatui::widgets::Widget::render(menu, area, buf);
        }
    }
}
