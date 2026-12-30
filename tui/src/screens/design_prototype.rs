//! Design-system gallery (prototype build).
//!
//! Reached via the undocumented `--prototype` flag. Renders every shared spade
//! widget through the real `components/*` types at the current style so a
//! change to `Button`, `Dialog`, `Table`, etc. is visible across all of its
//! use cases and states after a rebuild. Throwaway code: it is not part of the
//! normal app flow and must not gain production responsibilities.

use crate::components::{
    Badge, BadgeKind, Button, ButtonRow, CatalogContext, Chip, CollectionAction, CollectionList,
    CollectionRow, ContextMenu, Dialog, DropdownList, FormField, HintBar, InputFilter, LogStream,
    MetricStrip, MetricTile, RecordModal, RowBadges, ScrollState, Table, Tabs, TabsStyle,
    TextEditorModal, TextInput, TooltipPopup, Tree, TreeNode,
};
use crate::screens::{Screen, has_action_modifier};
use crate::theme::{self, ButtonState, ButtonVariant, DialogTone};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind},
    layout::{Constraint, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Gauge, Sparkline, Widget},
};

const SECTION_PAD: u16 = 2;
const ROW_GAP: u16 = 1;
const ROW_HEIGHTS: [u16; 10] = [12u16, 12, 16, 12, 14, 14, 33, 24, 16, 16];

pub struct DesignPrototypeScreen {
    scroll: ScrollState,
    menu_bar: crate::components::menu_bar::MenuBar,
}

impl DesignPrototypeScreen {
    pub fn new() -> Self {
        let mut menu_bar = crate::components::menu_bar::MenuBar::new();
        menu_bar.open_menu = Some(1);
        DesignPrototypeScreen {
            scroll: ScrollState::new(),
            menu_bar,
        }
    }

    fn section(buf: &mut Buffer, area: Rect, title: &str) {
        let w = area.width.saturating_sub(2);
        let dashes = "─".repeat(w.saturating_sub((title.len() + 6) as u16) as usize);
        let line = format!("─── {title} {dashes}");
        buf.set_string(
            area.x + 1,
            area.y,
            &line,
            Style::default()
                .fg(theme::FG_MUTED)
                .add_modifier(Modifier::BOLD),
        );
    }

    fn cell_area(area: Rect, col: u16, row_origin: u16, col_w: u16, row_h: u16) -> Rect {
        let cell_w = col_w.saturating_sub(SECTION_PAD) / 2;
        let x = area.x + SECTION_PAD / 2 + col * cell_w.max(1);
        Rect::new(x, row_origin, cell_w, row_h)
    }

    fn row_origin(area: Rect, row: u16, offset: u16) -> u16 {
        let mut y = area.y.saturating_sub(offset);
        for h in &ROW_HEIGHTS[..row as usize] {
            y += h + ROW_GAP;
        }
        y
    }

    fn row_height(row: usize) -> u16 {
        ROW_HEIGHTS[row]
    }

    fn content_height() -> u16 {
        ROW_HEIGHTS.iter().sum::<u16>() + (ROW_HEIGHTS.len() as u16 - 1) * ROW_GAP
    }
}

impl Default for DesignPrototypeScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for DesignPrototypeScreen {
    fn name(&self) -> &str {
        "Design System Gallery"
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => false,
            KeyCode::Char('q') | KeyCode::Char('Q') if !has_action_modifier(&key) => false,
            KeyCode::Up => {
                self.scroll.scroll_up(1);
                true
            }
            KeyCode::Down => {
                self.scroll.scroll_down(1);
                true
            }
            KeyCode::PageUp => {
                self.scroll.page_up();
                true
            }
            KeyCode::PageDown => {
                self.scroll.page_down();
                true
            }
            _ => true,
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, _area: Rect) {
        match mouse.kind {
            MouseEventKind::ScrollDown => self.scroll.scroll_down(3),
            MouseEventKind::ScrollUp => self.scroll.scroll_up(3),
            _ => {}
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(theme::BG);
                }
            }
        }

        self.scroll.total_lines = Self::content_height() as usize;
        self.scroll.visible_lines = area.height.saturating_sub(2) as usize;
        let offset = self.scroll.offset as u16;
        let col_w = area.width.saturating_sub(SECTION_PAD);

        let full_cell = |row: u16| {
            Rect::new(
                area.x + 1,
                Self::row_origin(area, row, offset),
                col_w,
                Self::row_height(row as usize),
            )
        };
        let cell = |col: u16, row: u16| {
            let origin = Self::row_origin(area, row, offset);
            let h = Self::row_height(row as usize);
            Self::cell_area(area, col, origin, col_w, h)
        };

        let c00 = cell(0, 0);
        let c10 = cell(1, 0);
        let c01 = cell(0, 1);
        let c11 = cell(1, 1);
        let c02 = cell(0, 2);
        let c12 = cell(1, 2);
        let c03 = cell(0, 3);
        let c13 = cell(1, 3);
        let c04 = cell(0, 4);
        let c14 = cell(1, 4);
        let c05 = cell(0, 5);
        let c15 = cell(1, 5);
        let c06 = full_cell(6);
        let c07 = full_cell(7);
        let c08 = full_cell(8);
        let c09 = full_cell(9);

        Self::draw_cell(area, buf, c00, |b, r| self.render_buttons(b, r));
        Self::draw_cell(area, buf, c10, |b, r| self.render_status(b, r));
        Self::draw_cell(area, buf, c01, |b, r| self.render_tabs(b, r));
        Self::draw_cell(area, buf, c11, |b, r| self.render_form(b, r));
        Self::draw_cell(area, buf, c02, |b, r| self.render_table(b, r, mouse_pos));
        Self::draw_cell(area, buf, c12, |b, r| self.render_tree(b, r, mouse_pos));
        Self::draw_cell(area, buf, c03, |b, r| self.render_gauges(b, r));
        Self::draw_cell(area, buf, c13, |b, r| self.render_menus(b, r));
        Self::draw_cell(area, buf, c04, |b, r| self.render_button_row(b, r));
        Self::draw_cell(area, buf, c14, |b, r| self.render_context_menu(b, r));
        Self::draw_cell(area, buf, c05, |b, r| self.render_tooltips(b, r));
        Self::draw_cell(area, buf, c15, |b, r| {
            self.render_logs(b, r, mouse_pos);
        });
        Self::draw_cell(area, buf, c06, |b, r| self.render_dialogs(b, r));
        Self::draw_cell(area, buf, c07, |b, r| self.render_record_modal(b, r));
        Self::draw_cell(area, buf, c08, |b, r| self.render_text_editor_modal(b, r));
        Self::draw_cell(area, buf, c09, |b, r| self.render_cms_components(b, r));

        self.render_help_bar(buf, area);
    }
}

impl DesignPrototypeScreen {
    fn draw_cell<F>(frame: Rect, buf: &mut Buffer, cell: Rect, mut draw: F)
    where
        F: FnMut(&mut Buffer, Rect),
    {
        if cell.width < 1 || cell.height < 1 {
            return;
        }
        let x0 = cell.x.max(frame.x);
        let y0 = cell.y.max(frame.y);
        let x1 = cell.right().min(frame.right());
        let y1 = cell.bottom().min(frame.bottom());
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut off = Buffer::empty(cell);
        for y in cell.y..cell.bottom() {
            for x in cell.x..cell.right() {
                off[(x, y)].set_bg(theme::BG);
            }
        }
        draw(&mut off, cell);
        for y in y0..y1 {
            for x in x0..x1 {
                let src = &off[(x, y)];
                buf[(x, y)] = src.clone();
            }
        }
    }

    fn render_help_bar(&self, buf: &mut Buffer, area: Rect) {
        let hint_area = Rect::new(
            area.x,
            area.y + area.height.saturating_sub(1),
            area.width,
            1,
        );
        HintBar::new(&[
            ("↑/↓", "Scroll"),
            ("PgUp/PgDn", "Page"),
            ("Wheel", "Scroll"),
            ("q/Esc", "Quit"),
        ])
        .render(buf, hint_area);
    }

    // -----------------------------------------------------------------------
    // Row 0 — Buttons | Status Badges
    // -----------------------------------------------------------------------

    fn render_buttons(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Buttons");
        let variants = [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Neutral,
            ButtonVariant::Warning,
        ];
        let mut x = area.x + 1;
        for variant in variants {
            let label = format!("{variant:?}");
            let btn = Button::new(label, variant);
            btn.render(buf, x, area.y + 2, ButtonState::Active);
            btn.render(buf, x, area.y + 3, ButtonState::Inactive);
            x += btn.width() + 2;
        }
        Button::new("Disabled", ButtonVariant::Disabled).render(
            buf,
            x,
            area.y + 2,
            ButtonState::Inactive,
        );
    }

    fn render_dialogs(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Dialogs");
        let tones = [
            (DialogTone::Info, "Info"),
            (DialogTone::Confirm, "Confirm"),
            (DialogTone::Destructive, "Destructive"),
        ];
        for (i, (tone, label)) in tones.iter().enumerate() {
            let sub = Rect::new(
                area.x + 2,
                area.y + 2 + i as u16 * 10,
                area.width.saturating_sub(4).max(1),
                10,
            );
            let mut d = Dialog::new(
                *tone,
                label,
                "A short confirmation message.",
                &["Cancel".to_string(), "OK".to_string()],
            );
            d.render(sub, buf, None);
        }
    }

    fn render_button_row(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "ButtonRow (Modal Action Strips)");
        let mut row_default = ButtonRow::new(vec![
            Button::new("Cancel", ButtonVariant::Neutral),
            Button::new("Save Changes", ButtonVariant::Default),
        ])
        .with_selected(1);
        let row1 = Rect::new(area.x + 1, area.y + 3, area.width.saturating_sub(2), 1);
        let _ = row_default.render(buf, row1, true, None);

        let mut row_danger = ButtonRow::new(vec![
            Button::new("Cancel", ButtonVariant::Neutral),
            Button::new("Delete", ButtonVariant::Destructive),
        ])
        .with_selected(0);
        let row2 = Rect::new(area.x + 1, area.y + 6, area.width.saturating_sub(2), 1);
        let _ = row_danger.render(buf, row2, true, None);
    }

    fn render_record_modal(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "RecordModal (Structured Sub-Table Editor)");
        let mut record = toml::map::Map::new();
        record.insert("label".into(), toml::Value::String("Village Square".into()));
        record.insert("room".into(), toml::Value::String("town_square".into()));
        record.insert(
            "allowed_classes".into(),
            toml::Value::Array(vec![toml::Value::String("mage".into())]),
        );
        let catalog = CatalogContext {
            classes: vec!["warrior".into(), "mage".into(), "cleric".into()],
            ..Default::default()
        };
        let mut modal = RecordModal::from_toml_table("Edit Spawns: #0", &record, &catalog);
        let sub = Rect::new(
            area.x + 2,
            area.y + 2,
            area.width.saturating_sub(4).max(1),
            area.height.saturating_sub(3).max(1),
        );
        modal.render(sub, buf, None);
    }

    fn render_text_editor_modal(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "TextEditorModal (Multiline Word-Wrapped Editor)");
        let sample = "A moss-covered stone archway opens onto an ancient courtyard. \
                      Lantern light flickers across weathered flagstones while distant bells echo through the fog.\n\n\
                      Lines wrap on word boundaries cleanly across any modal width.";
        let mut modal = TextEditorModal::new("Edit Description", sample);
        let sub = Rect::new(
            area.x + 2,
            area.y + 2,
            area.width.saturating_sub(4).max(1),
            area.height.saturating_sub(3).max(1),
        );
        modal.render(sub, buf, None);
    }

    // -----------------------------------------------------------------------
    // Row 1 — Tabs (Underline + Chips) | Text Inputs
    // -----------------------------------------------------------------------

    fn render_tabs(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Tabs (Underline & Chips)");
        let mut tabs = Tabs::new(
            vec![
                "Overview".into(),
                "Details".into(),
                "History".into(),
                "Settings".into(),
            ],
            vec![(), (), (), ()],
        );
        tabs.select(1);
        let sub = Rect::new(area.x + 1, area.y + 2, area.width.saturating_sub(2), 2);
        (&tabs).render(sub, buf);

        let mut chips = Tabs::new(
            vec![
                "All".into(),
                "Errors".into(),
                "Warnings".into(),
                "RPC".into(),
            ],
            vec![(), (), (), ()],
        )
        .with_variant(TabsStyle::Chips);
        chips.select(1);
        let chip_sub = Rect::new(area.x + 1, area.y + 6, area.width.saturating_sub(2), 1);
        (&chips).render(chip_sub, buf);
    }

    fn render_form(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Text Inputs");
        let label_style = Style::default().fg(theme::FG_BRIGHT);
        let ph_style = Style::default().fg(theme::FG_MUTED).bg(theme::PANEL);

        let mut name_input = TextInput::new().with_text("Goblin");
        let mut level_input = TextInput::new()
            .with_filter(InputFilter::Number)
            .with_text("12");
        let mut empty_input = TextInput::new().with_placeholder("search filter...");

        let y0 = area.y + 2;
        let box_x = area.x + 12;
        let box_w = area.width.saturating_sub(14).max(4);
        buf.set_string(area.x + 2, y0, "Name:", label_style);
        name_input.render(
            buf,
            Rect::new(box_x, y0, box_w, 1),
            true,
            theme::edit_cell(),
            ph_style,
        );

        buf.set_string(area.x + 2, y0 + 2, "Level:", label_style);
        level_input.render(
            buf,
            Rect::new(box_x, y0 + 2, box_w, 1),
            false,
            Style::default().fg(theme::FG).bg(theme::PANEL),
            ph_style,
        );

        buf.set_string(area.x + 2, y0 + 4, "Search:", label_style);
        empty_input.render(
            buf,
            Rect::new(box_x, y0 + 4, box_w, 1),
            false,
            theme::edit_cell(),
            ph_style,
        );
    }

    // -----------------------------------------------------------------------
    // Row 2 — Table + Row Chips | Tree
    // -----------------------------------------------------------------------

    fn render_table(&self, buf: &mut Buffer, area: Rect, mouse_pos: Option<(u16, u16)>) {
        Self::section(buf, area, "Table + Form Section/Widgets + Row Chips");
        let mut table = Table::new(vec!["Field".into(), "Value".into(), "Kind".into()]);
        table.column_widths = vec![
            Constraint::Length(14),
            Constraint::Length(18),
            Constraint::Length(5),
        ];
        for (name, kind, lvl) in [
            ("Identity", "", ""),
            ("Hostile", "true", "bool"),
            ("Terrain", "forest", "enum"),
            ("Flags", "outdoor, safe", "tags"),
            ("Description", "Ancient stone...", "text"),
            ("Spawns", "3 items", "list"),
        ] {
            table.add_row(vec![name.into(), kind.into(), lvl.into()]);
        }
        table.custom_full_row.insert(
            0,
            Line::from(vec![
                Span::styled("▾ ", Style::default().fg(theme::PRIMARY)),
                Span::styled(
                    "IDENTITY",
                    Style::default()
                        .fg(theme::FG_BRIGHT)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("  (4/4) ────", Style::default().fg(theme::FG_MUTED)),
            ]),
        );
        table.custom_col1.insert(
            1,
            Line::from(vec![Span::styled(
                "☑",
                Style::default().fg(theme::POSITIVE),
            )]),
        );
        table.custom_col1.insert(
            2,
            Line::from(vec![
                Span::styled("forest", Style::default().fg(theme::FG)),
                Span::styled(" ▾", Style::default().fg(theme::PRIMARY)),
            ]),
        );
        table.custom_col1.insert(
            3,
            Line::from(vec![
                Chip::new("outdoor").to_span(),
                Span::raw(" "),
                Chip::new("safe").to_span(),
                Span::styled(" ✎", Style::default().fg(theme::PRIMARY)),
            ]),
        );
        table.custom_col1.insert(
            4,
            Line::from(vec![
                Span::styled("Ancient stone...", Style::default().fg(theme::FG)),
                Span::styled(" ✎", Style::default().fg(theme::PRIMARY)),
            ]),
        );
        table.set_row_badges(
            3,
            RowBadges::new(
                0,
                3,
                vec![
                    Badge {
                        text: "+ Add Entry",
                        kind: BadgeKind::AddEntry,
                    },
                    Badge {
                        text: "▲",
                        kind: BadgeKind::MoveUp,
                    },
                    Badge {
                        text: "▼",
                        kind: BadgeKind::MoveDown,
                    },
                    Badge {
                        text: "Clear",
                        kind: BadgeKind::Clear,
                    },
                    Badge {
                        text: "✕",
                        kind: BadgeKind::Remove,
                    },
                ],
            ),
        );
        table.selected = Some(2);
        table.hovered = mouse_pos.map(|_| 1);
        table.scroll.visible_lines = area.height.saturating_sub(3) as usize;
        let sub = Rect::new(
            area.x + 1,
            area.y + 2,
            area.width.saturating_sub(2),
            area.height.saturating_sub(3),
        );
        table.render_table(sub, buf);
    }

    fn render_tree(&self, buf: &mut Buffer, area: Rect, mouse_pos: Option<(u16, u16)>) {
        Self::section(buf, area, "Tree");
        let mut r1 = TreeNode::new("Forest".into(), ());
        r1.add_child(TreeNode::new("Forest Gate".into(), ()));
        r1.add_child(TreeNode::new("Clearing".into(), ()));
        r1.collapsed = true;
        let mut r2 = TreeNode::new("Caves".into(), ());
        r2.add_child(TreeNode::new("Warlord Lair".into(), ()));
        r2.dirty = true;
        let mut root = TreeNode::new("Wildlands".into(), ());
        root.add_child(r1);
        root.add_child(r2);
        let mut tree: Tree<()> = Tree::new(vec![root]);
        tree.indent = 2;
        tree.selected = Some(1);
        tree.hovered = mouse_pos.map(|_| 2);
        tree.search_filter = Some("lair".into());
        tree.scroll.visible_lines = area.height.saturating_sub(3) as usize;
        let sub = Rect::new(
            area.x + 1,
            area.y + 2,
            area.width.saturating_sub(2),
            area.height.saturating_sub(3),
        );
        (&tree).render(sub, buf);
    }

    // -----------------------------------------------------------------------
    // Row 3 — Gauges + Sparkline | Menu Bar + Dropdown
    // -----------------------------------------------------------------------

    fn render_gauges(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Gauges + Sparkline");
        for (i, (pct, color)) in [
            (35u16, theme::DANGER),
            (65, theme::WARNING),
            (90, theme::PRIMARY),
        ]
        .into_iter()
        .enumerate()
        {
            let g = Gauge::default()
                .gauge_style(Style::default().fg(color).bg(theme::BG_DARK))
                .ratio(f64::from(pct) / 100.0)
                .label(format!("{pct}%"));
            let rect = Rect::new(
                area.x + 1,
                area.y + 2 + i as u16 * 2,
                area.width.saturating_sub(4) / 2,
                1,
            );
            g.render(rect, buf);
        }
        let data = vec![1u64, 3, 2, 5, 4, 7, 6, 9, 8, 12, 11, 14, 13, 16, 15, 18];
        let sp = Sparkline::default()
            .data(&data)
            .style(Style::default().fg(theme::PRIMARY).bg(theme::BG_DARK))
            .max(20);
        let rect = Rect::new(
            area.x + area.width / 2,
            area.y + 2,
            area.width.saturating_sub(2) / 2,
            6,
        );
        sp.render(rect, buf);
    }

    fn render_status(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Status Badges");
        let badges = [
            (" offline ", theme::FG_MUTED),
            (" online ● ", theme::POSITIVE),
            (" connecting ◐ ", theme::WARNING),
            (" disconnected ○ ", theme::DANGER),
        ];
        for (i, (label, color)) in badges.iter().enumerate() {
            buf.set_string(
                area.x + 1,
                area.y + 2 + i as u16 * 2,
                label,
                Style::default()
                    .fg(theme::BG)
                    .bg(*color)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }

    // -----------------------------------------------------------------------
    // Row 4 — Command Sidebar | Context Menu
    // -----------------------------------------------------------------------

    fn render_menus(&mut self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Menu Bar + Dropdown");
        let top = Rect::new(area.x + 1, area.y + 2, area.width.saturating_sub(2), 1);
        self.menu_bar.render_top_bar(buf, top, "Entities Editor");
        let drop = Rect::new(
            area.x + 1,
            area.y + 3,
            area.width.saturating_sub(2),
            area.height.saturating_sub(4),
        );
        self.menu_bar.render_dropdowns(buf, drop);
    }

    // -----------------------------------------------------------------------
    // Row 5 — Tooltips | Logs + Scrollbar
    // -----------------------------------------------------------------------

    fn render_context_menu(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Context Menu");
        let items = vec![
            ("Inspect".to_string(), "inspect".to_string()),
            ("Edit".to_string(), "edit".to_string()),
            ("Delete".to_string(), "delete".to_string()),
        ];
        let mut menu = ContextMenu::new(items, area.x + 2, area.y + 3);
        menu.selected = 1;
        (&menu).render(area, buf);
    }

    fn render_tooltips(&self, buf: &mut Buffer, area: Rect) {
        Self::section(buf, area, "Tooltips");
        TooltipPopup::render(
            buf,
            area,
            area.x + 4,
            area.y + 4,
            "toml: expected `key = value`",
            true,
        );
        TooltipPopup::render(
            buf,
            area,
            area.x + 4,
            area.y + 10,
            "validation: health out of range",
            false,
        );
    }

    // -----------------------------------------------------------------------
    // Row 6 — Dialogs (full width)
    // -----------------------------------------------------------------------

    fn render_cms_components(&self, buf: &mut Buffer, area: Rect) {
        Self::section(
            buf,
            area,
            "CMS Components (FormField, MetricStrip, CollectionList, Searchable Dropdown)",
        );
        if area.width < 40 || area.height < 12 {
            return;
        }
        let tiles = vec![
            MetricTile::new("Total", "24", None),
            MetricTile::new("Modified", "2", Some(theme::WARNING)),
            MetricTile::new("Valid", "24", Some(theme::POSITIVE)),
        ];
        MetricStrip::new(&tiles).render(Rect::new(area.x + 1, area.y + 2, 46, 2), buf);

        FormField::new("Display Name").focused(true).render_scalar(
            Rect::new(area.x + 1, area.y + 5, 24, 2),
            buf,
            "Village Square",
            "(unset)",
            false,
        );
        FormField::new("Description")
            .action_chip("✎ Edit", ButtonVariant::Default)
            .render_prose_preview(
                Rect::new(area.x + 1, area.y + 8, 46, 5),
                buf,
                "The {yellow bold}cobblestone square{/} opens around an ancient marble fountain.",
                3,
                true,
            );

        let header_actions = [CollectionAction {
            id: "add",
            label: "+ Add Exit",
            variant: ButtonVariant::Default,
        }];
        let rows = vec![CollectionRow {
            primary: "north".into(),
            secondary: Some("→ market_stall".into()),
            chips: vec![
                ("door".into(), ButtonVariant::Neutral),
                ("locked".into(), ButtonVariant::Destructive),
            ],
            actions: vec![CollectionAction {
                id: "edit",
                label: "✎",
                variant: ButtonVariant::Default,
            }],
            error: None,
        }];
        CollectionList::new("Exits", 1, &rows)
            .header_actions(&header_actions)
            .selected(Some(0))
            .render(
                Rect::new(area.x + 50, area.y + 2, area.width.saturating_sub(52), 5),
                buf,
            );

        let mut dd = DropdownList::new(
            vec![
                "copper_coin".into(),
                "iron_key".into(),
                "healing_potion".into(),
            ],
            1,
            Rect::new(area.x + 50, area.y + 8, 28, 1),
        )
        .with_labels(vec![
            Some("Copper Coin".into()),
            Some("Heavy Iron Key".into()),
            Some("Healing Potion".into()),
        ]);
        dd.render(area, buf, None);
    }

    fn render_logs(&self, buf: &mut Buffer, area: Rect, _mouse_pos: Option<(u16, u16)>) {
        Self::section(buf, area, "LogStream + Scrollbar");
        let mut stream = LogStream::new(100);
        for line in [
            "[INFO] Server started on :8080",
            "[RPC SUCCESS] imm.gecho: ok",
            "[RPC ERROR] imm.shutdown failed: timeout",
            "[NETWORK] Telemetry stream connected",
            "[WARN] high memory usage",
            "[INFO] world saved",
        ] {
            stream.push(line.to_string());
        }
        let list_h = 6.min(area.height.saturating_sub(3) as usize);
        for (i, line) in stream.logs.iter().enumerate().take(list_h) {
            let y = area.y + 2 + i as u16;
            let fg = if line.contains("ERROR") {
                theme::DANGER
            } else if line.contains("WARN") {
                theme::WARNING
            } else if line.contains("SUCCESS") {
                theme::POSITIVE
            } else {
                theme::FG
            };
            buf.set_string(area.x + 1, y, line, Style::default().fg(fg));
        }
        let ss = ScrollState {
            offset: stream.scroll_offset,
            visible_lines: list_h,
            total_lines: stream.logs.len(),
        };
        let sb = Rect::new(area.x + area.width - 1, area.y + 2, 1, list_h as u16);
        (&ss).render(sb, buf);
    }
}

/// Launch the design-system prototype gallery. Returns when the user quits.
pub async fn run_prototype() -> color_eyre::Result<()> {
    let mut terminal = crate::app::init_terminal(true)?;
    let _guard = PrototypeGuard;
    let mut event_loop = crate::event::EventLoop::new()?;
    let mut screen = DesignPrototypeScreen::new();

    loop {
        terminal.draw(|f| screen.render(f.area(), f.buffer_mut(), None))?;
        match event_loop.next().await? {
            crate::event::Event::Key(key) => {
                if !screen.handle_key(key) {
                    break;
                }
            }
            crate::event::Event::Mouse(mouse) => {
                let size = terminal.size()?;
                let area = Rect::new(0, 0, size.width, size.height);
                screen.handle_mouse(mouse, area);
            }
            crate::event::Event::Resize(_, _) | crate::event::Event::Tick => {}
        }
    }
    terminal.show_cursor()?;
    Ok(())
}

struct PrototypeGuard;

impl Drop for PrototypeGuard {
    fn drop(&mut self) {
        let _ = crate::app::restore_terminal();
    }
}
