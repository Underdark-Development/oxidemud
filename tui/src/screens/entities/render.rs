use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::Widget,
};

use super::*;
use crate::components::{Chip, HintBar, ScrollState};
use crate::theme::{self, ButtonVariant};
use oxide_core::format::RichText;

impl EntitiesScreen {
    pub(super) fn render_help(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let help_text = vec![
            "Keyboard shortcuts",
            "",
            "  ?            Toggle help",
            "  Esc          Clear filter / focus sidebar",
            "  Tab          Sidebar \u{2194} Detail / Next field (typing)",
            "  Shift+Tab    Reverse focus / Prev field",
            "  \u{2191}/\u{2193}/\u{2190}/\u{2192}      2D field & tree navigation",
            "  [/] or 1-9   Switch section tabs (All / sections)",
            "  Enter        Open / edit field or entry",
            "  Space        Toggle checkbox / open picker",
            "  a / +        Add exit or array entry",
            "  - / Del      Remove exit or array entry",
            "  Alt+\u{2191}/\u{2193}      Reorder array entries",
            "  v            In-game preview (rooms/mobs/items)",
            "  o            Toggle empty optional fields",
            "  /            Filter sidebar, collection, or fields",
            "",
            "  Ctrl+S       Save entity",
            "  Ctrl+Shift+S Save all entities",
            "  Ctrl+N       Create new entity",
            "  Ctrl+Shift+D Duplicate entity",
            "  Ctrl+E       Toggle Editor / Raw TOML",
            "  Ctrl+O / W   Expand all / Collapse all (sidebar)",
            "  Alt+Z        Toggle soft wrap (Raw TOML)",
            "  Ctrl+R       Reload / sync (online)",
            "  Ctrl+P       Command palette",
            "  F1-F6        Switch screens",
            "  Ctrl+D       Quit",
        ];

        let desired_w = 56u16;
        let desired_h = help_text.len() as u16 + 6;
        self.overlay_modal.title = "Help".to_string();
        self.overlay_modal.min_width = 40;
        self.overlay_modal.max_width = 64;
        self.overlay_modal.min_height = 14;
        self.overlay_modal.max_height = 36;
        self.overlay_modal.buttons_focused = true;
        let layout = self
            .overlay_modal
            .render_shell(area, buf, mouse_pos, desired_w, desired_h);
        let content = layout.content_area;

        for (i, line) in help_text.iter().enumerate() {
            let ly = content.y + i as u16;
            if ly >= content.y + content.height {
                break;
            }
            buf.set_stringn(content.x, ly, line, content.width as usize, theme::text());
        }
    }

    pub(super) fn rich_text_to_ratatui_style(seg: &oxide_core::format::Segment) -> Style {
        crate::components::rich_text_to_ratatui_style(seg)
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

    pub(super) fn render_preview(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let (title, content) = match self.preview {
            Some(ref p) => (p.title.clone(), p.content.clone()),
            None => return,
        };

        let plain_text = content.as_plain();
        let line_count = plain_text.lines().count().max(1);
        let max_content_w = plain_text
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(40)
            .clamp(30, 72) as u16;
        let desired_w = max_content_w + 6;
        let desired_h = (line_count as u16 + 6).clamp(10, 28);

        self.overlay_modal.title = title;
        self.overlay_modal.min_width = 30;
        self.overlay_modal.max_width = 80;
        self.overlay_modal.min_height = 8;
        self.overlay_modal.max_height = 30;
        self.overlay_modal.buttons_focused = true;
        let layout = self
            .overlay_modal
            .render_shell(area, buf, mouse_pos, desired_w, desired_h);
        let c = layout.content_area;
        if c.width > 0 && c.height > 0 {
            Self::rich_text_to_buf(&content, buf, c.x, c.y, c.width, c.height);
        }
    }

    pub(super) fn render_inner(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        self.sidebar_new_rect = None;
        self.sidebar_search_rect = None;
        self.sidebar_sync_rect = None;
        if area.width < 4 || area.height < 4 {
            return;
        }

        self.sync_detail_changes();

        let detail_has_modal = self.detail.as_ref().is_some_and(|d| d.has_modal_dialog());
        let detail_has_popup = self.detail.as_ref().is_some_and(|d| d.has_floating_popup());
        let full_overlay_active = detail_has_modal
            || self.rename_prompt.is_some()
            || self.preview.is_some()
            || self.show_help
            || self.context_menu.is_some();
        let sidebar_mouse = if full_overlay_active || detail_has_popup {
            None
        } else {
            mouse_pos
        };
        let detail_body_mouse = if full_overlay_active { None } else { mouse_pos };

        let tree_muted = self.focus == Focus::Detail;
        let detail_muted = self.focus == Focus::Tree;
        let tree_width = self.tree_width_pct(area.width);

        // Fill left sidebar with borderless PANEL surface, right canvas with BG.
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + tree_width.min(area.width) {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::PANEL);
                }
            }
            for x in (area.x + tree_width).min(area.x + area.width)..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::BG);
                }
            }
        }

        // Subtle vertical separator between PANEL sidebar and BG canvas.
        let sep_x = area.x + tree_width;
        if sep_x < area.x + area.width {
            for y in area.y..area.y + area.height {
                buf.set_string(
                    sep_x,
                    y,
                    "│",
                    Style::default().fg(theme::BG_DARK).bg(theme::BG),
                );
            }
        }

        // --- Sidebar Header (Row 0: "Content" + "+ New" chip) ---
        let title_fg = if tree_muted {
            theme::FG_MUTED
        } else {
            theme::FG
        };
        buf.set_string(
            area.x + 1,
            area.y,
            "Content",
            Style::default()
                .fg(title_fg)
                .bg(theme::PANEL)
                .add_modifier(Modifier::BOLD),
        );
        let new_chip = Chip::new("+ New").variant(ButtonVariant::Default);
        let nw = new_chip.width();
        if tree_width > nw + 10 {
            let nx = area.x + tree_width.saturating_sub(nw + 1);
            let hovered = sidebar_mouse.is_some_and(|(c, r)| r == area.y && c >= nx && c < nx + nw);
            self.sidebar_new_rect = Some(new_chip.active(hovered).render(buf, nx, area.y));
        }

        // --- Sidebar Persistent Search Bar (Row 1) ---
        let search_y = area.y + 1;
        let search_rect = Rect::new(area.x + 1, search_y, tree_width.saturating_sub(2), 1);
        for x in search_rect.x..search_rect.x + search_rect.width {
            if let Some(cell) = buf.cell_mut((x, search_y)) {
                cell.set_char(' ');
                cell.set_bg(theme::BG_DARK);
            }
        }
        let s_text = self.search.as_deref().unwrap_or("");
        let s_prefix_style = Style::default()
            .fg(if self.search_focus {
                theme::PRIMARY
            } else {
                theme::FG_MUTED
            })
            .bg(theme::BG_DARK)
            .add_modifier(Modifier::BOLD);
        buf.set_string(search_rect.x, search_y, " / ", s_prefix_style);
        let count_txt = format!("{} ", self.total_entity_count());
        let count_w = count_txt.len() as u16;
        let max_query_w = search_rect.width.saturating_sub(count_w + 4) as usize;
        if s_text.is_empty() && !self.search_focus {
            buf.set_stringn(
                search_rect.x + 3,
                search_y,
                "Filter...",
                max_query_w,
                Style::default().fg(theme::FG_FAINT).bg(theme::BG_DARK),
            );
        } else {
            buf.set_stringn(
                search_rect.x + 3,
                search_y,
                s_text,
                max_query_w,
                Style::default().fg(theme::FG).bg(theme::BG_DARK),
            );
            if self.search_focus {
                let s_len = s_text.chars().count().min(max_query_w);
                let cx = search_rect.x + 3 + s_len as u16;
                if cx < search_rect.x + search_rect.width {
                    buf.set_string(
                        cx,
                        search_y,
                        "█",
                        Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK),
                    );
                }
            }
        }
        if search_rect.width > count_w + 5 {
            buf.set_string(
                search_rect.x + search_rect.width.saturating_sub(count_w),
                search_y,
                &count_txt,
                Style::default().fg(theme::FG_FAINT).bg(theme::BG_DARK),
            );
        }
        self.sidebar_search_rect = Some(search_rect);

        // Subtle divider under search bar
        let tree_rule_y = area.y + 2;
        buf.set_string(
            area.x,
            tree_rule_y,
            "─".repeat(tree_width as usize),
            Style::default().fg(theme::BG_DARK).bg(theme::PANEL),
        );

        // Reserve bottom footer strip in sidebar when height allows
        let show_footer = area.height >= 9;
        let footer_h = if show_footer { 2u16 } else { 0u16 };
        let tree_y = area.y + 3;
        let tree_h = area.height.saturating_sub(3 + footer_h);

        self.tree.hovered = sidebar_mouse.and_then(|(col, row)| {
            if row >= tree_y && row < tree_y + tree_h && col >= area.x && col < area.x + tree_width
            {
                let line = (row - tree_y) as usize;
                let idx = line + self.tree.scroll.offset;
                (idx < self.tree.flatten().len()).then_some(idx)
            } else {
                None
            }
        });

        self.tree.muted = tree_muted;
        let tree_area = Rect::new(area.x, tree_y, tree_width.saturating_sub(1), tree_h);
        self.tree.update_scroll(tree_h as usize);
        self.scrollbar = ScrollState {
            offset: self.tree.scroll.offset,
            visible_lines: self.tree.scroll.visible_lines,
            total_lines: self.tree.scroll.total_lines,
        };
        self.tree.render(tree_area, buf);

        let tree_scroll_area = Rect::new(area.x + tree_width.saturating_sub(1), tree_y, 1, tree_h);
        self.scrollbar.render(tree_scroll_area, buf);

        // Sidebar footer strip: unsaved count + Sync (Ctrl+R) in online mode
        if show_footer {
            let fy = area.y + area.height - 1;
            buf.set_string(
                area.x,
                fy - 1,
                "─".repeat(tree_width as usize),
                Style::default().fg(theme::BG_DARK).bg(theme::PANEL),
            );
            let unsaved_n = self.unsaved.len();
            let unsaved_txt = if unsaved_n > 0 {
                format!("● {unsaved_n} unsaved")
            } else {
                "✓ clean".to_string()
            };
            let unsaved_fg = if unsaved_n > 0 {
                theme::WARNING
            } else {
                theme::FG_MUTED
            };
            buf.set_stringn(
                area.x + 1,
                fy,
                &unsaved_txt,
                tree_width.saturating_sub(2) as usize,
                Style::default().fg(unsaved_fg).bg(theme::PANEL),
            );
            if self.is_online() && tree_width >= 20 {
                let chip = Chip::new("Sync").variant(ButtonVariant::Default);
                let cw = chip.width();
                let cx = area.x + tree_width.saturating_sub(cw + 1);
                let hovered = sidebar_mouse.is_some_and(|(c, r)| r == fy && c >= cx && c < cx + cw);
                self.sidebar_sync_rect = Some(chip.active(hovered).render(buf, cx, fy));
                let (badge_txt, badge_color) = self.sync_badge_text();
                if !badge_txt.is_empty() && cx > area.x + 12 {
                    let bw = badge_txt.chars().count() as u16;
                    if cx >= area.x + bw + 2 {
                        buf.set_stringn(
                            cx - bw,
                            fy,
                            &badge_txt,
                            bw as usize,
                            Style::default().fg(badge_color).bg(theme::PANEL),
                        );
                    }
                }
            }
        }

        // --- Right Pane: Entity Editor OR Collection Dashboard ---
        let detail_x = area.x + tree_width + 1;
        let detail_w = area.width.saturating_sub(tree_width + 1);
        let detail_area = Rect::new(detail_x, area.y, detail_w, area.height);
        if detail_w < 6 || area.height < 3 {
            return;
        }

        let body_h = detail_area.height.saturating_sub(1);
        let body_area = Rect::new(detail_area.x, detail_area.y, detail_area.width, body_h);
        let hint_rect = Rect::new(
            detail_area.x,
            detail_area.y + detail_area.height - 1,
            detail_area.width,
            1,
        );

        let collection_target = self.selected_collection_target();
        let showing_collection =
            (self.show_collection || self.detail.is_none()) && collection_target.is_some();

        if showing_collection && let Some(ref target) = collection_target {
            self.render_collection_dashboard(body_area, buf, target, sidebar_mouse, !detail_muted);
            HintBar::new(&[
                ("Ctrl+N", "New"),
                ("m", "Map"),
                ("Ctrl+O/W", "Expand/Collapse"),
                ("Enter", "Open Unsaved"),
                ("/", "Search"),
            ])
            .render(buf, hint_rect);
        } else if let Some(ref mut detail) = self.detail {
            detail.muted = detail_muted;
            detail.render_body(body_area, buf, detail_body_mouse);

            // Context-aware HintBar reflecting exact active mode
            let hints: &[(&str, &str)] = if detail.view_mode
                == crate::screens::entity_inspector::raw_editor::ViewMode::RawToml
            {
                &[
                    ("Alt+Z", "Wrap"),
                    ("Ctrl+Z/Y", "Undo/Redo"),
                    ("Ctrl+S", "Save"),
                    ("Ctrl+E", "Editor"),
                ]
            } else if detail.is_inline_typing() {
                &[
                    ("Tab", "Next Field"),
                    ("Shift+Tab", "Prev"),
                    ("Enter", "Commit"),
                    ("Esc", "Cancel"),
                ]
            } else if detail.is_collection_focused() {
                &[
                    ("a/+", "Add"),
                    ("Enter", "Edit"),
                    ("-/Del", "Remove"),
                    ("Alt+↑/↓", "Move"),
                    ("[/]", "Tab"),
                    ("Tab", "Sidebar"),
                ]
            } else {
                &[
                    ("↑↓←→", "Move"),
                    ("Enter", "Edit"),
                    ("Space", "Toggle"),
                    ("[/]", "Section"),
                    ("v", "Preview"),
                    ("o", "Empty"),
                    ("Ctrl+E", "Raw"),
                    ("Tab", "Sidebar"),
                ]
            };
            HintBar::new(hints).render(buf, hint_rect);
        } else {
            buf.set_stringn(
                body_area.x + 2,
                body_area.y + 2,
                "Select an entity or category in the Content sidebar to begin.",
                body_area.width.saturating_sub(4) as usize,
                Style::default().fg(theme::FG_MUTED),
            );
            HintBar::new(&[
                ("↑/↓", "Navigate"),
                ("Enter", "Open"),
                ("Ctrl+O/W", "Expand/Collapse"),
                ("/", "Filter"),
                ("Ctrl+N", "New"),
            ])
            .render(buf, hint_rect);
        }

        if let Some(ref menu) = self.context_menu {
            ratatui::widgets::Widget::render(menu, area, buf);
        }

        // Full-viewport overlays render LAST over the dimmed live canvas
        if let Some(ref mut dialog) = self.rename_prompt {
            dialog.render(area, buf, mouse_pos);
            return;
        }
        if let Some(ref mut detail) = self.detail
            && detail.has_modal_dialog()
        {
            detail.render_overlay(area, buf, mouse_pos);
            return;
        }
        if self.preview.is_some() {
            self.render_preview(area, buf, mouse_pos);
        } else if self.show_help {
            self.render_help(area, buf, mouse_pos);
        }
    }
}
