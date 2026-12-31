use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::Widget,
};
use unicode_width::UnicodeWidthStr;

use super::document_model::{FocusTarget, FormBlock, PlacedTarget};
use super::*;
use crate::components::dropdown::{
    dropdown_item_style, highlight_dropdown_row, render_dropdown_box,
};
use crate::components::fuzzy::fuzzy_match_item;
use crate::components::{
    Checkbox, Chip, CollectionAction, CollectionList, CollectionRow, FieldStatus, FormField,
};
use crate::theme::{self, ButtonVariant};

const SUB_INDENT: u16 = 2;

const EXIT_HEADER_ACTIONS: &[CollectionAction] = &[CollectionAction {
    id: "add",
    label: "+ Add Exit",
    variant: ButtonVariant::Default,
}];

fn array_header_actions(count: usize) -> Vec<CollectionAction> {
    let mut actions = vec![CollectionAction {
        id: "add",
        label: "+ Add",
        variant: ButtonVariant::Default,
    }];
    if count > 0 {
        actions.push(CollectionAction {
            id: "clear",
            label: "Clear",
            variant: ButtonVariant::Warning,
        });
    }
    actions
}

fn fill_row(buf: &mut Buffer, x: u16, y: u16, width: u16, bg: Color) {
    for col in x..x + width {
        if let Some(cell) = buf.cell_mut((col, y)) {
            cell.set_char(' ');
            cell.set_bg(bg);
        }
    }
}

fn category_badge_label(cat: &str) -> &'static str {
    match cat {
        "rooms" => "ROOM",
        "areas" => "AREA",
        "items" => "ITEM",
        "mobs" => "MOB",
        "quests" => "QUEST",
        "factions" => "FACTION",
        "recipes" => "RECIPE",
        "shops" => "SHOP",
        "deities" => "DEITY",
        "races" => "RACE",
        "classes" => "CLASS",
        "skills" => "SKILL",
        "stances" => "STANCE",
        "sets" => "SET",
        "affixes" => "AFFIX",
        "passives" => "PASSIVE",
        "rules" => "RULES",
        "socials" => "SOCIALS",
        "weather" => "WEATHER",
        "reserved_names" => "NAMES",
        "motd" => "MOTD",
        "banner" => "BANNER",
        _ => "ENTITY",
    }
}

fn category_badge_variant(cat: &str) -> ButtonVariant {
    match cat {
        "mobs" | "quests" => ButtonVariant::Warning,
        "items" | "recipes" | "shops" => ButtonVariant::Default,
        _ => ButtonVariant::Default,
    }
}

impl EntityInspectorScreen {
    pub fn render_body(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.last_body_area = area;
        self.header_rects = HeaderHitRects::default();
        self.dropdown_rect = None;
        if area.width < 6 || area.height < 3 {
            return;
        }

        let val_errors = self.validate_entity();
        self.recompute_field_errors(&val_errors);

        // 1. Sticky Document Header (Row 0 on BG_DARK + Row 1 hairline)
        self.render_document_header(area, buf, &val_errors);

        let mut content_y = area.y + 2;
        if self.view_mode == ViewMode::RawToml {
            let raw_area = Rect::new(
                area.x,
                content_y,
                area.width,
                area.height.saturating_sub(content_y - area.y),
            );
            self.raw_editor.render(raw_area, buf, !self.muted);
            return;
        }

        // 2. Hybrid Section Tabs (`All` | section tabs, Underline style)
        let show_tabs = !is_raw_content_category(&self.category) && self.doc.sections.len() > 1;
        if show_tabs && content_y + 2 < area.y + area.height {
            let tab_w = area.width.saturating_sub(2);
            let tabs_area = Rect::new(area.x + 1, content_y, tab_w, 2);
            (&self.section_tabs).render(tabs_area, buf);
            self.header_rects.section_tabs_rect = Some(tabs_area);
            content_y += 2;
        }

        // 3. Optional live field filter bar
        let show_filter = self.filter_bar_visible();
        if show_filter && content_y + 1 < area.y + area.height {
            let filter_rect = Rect::new(area.x, content_y, area.width, 1);
            fill_row(
                buf,
                filter_rect.x,
                filter_rect.y,
                filter_rect.width,
                theme::BG_DARK,
            );
            buf.set_string(
                filter_rect.x + 1,
                filter_rect.y,
                "/ ",
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
            let input_rect = Rect::new(
                filter_rect.x + 3,
                filter_rect.y,
                filter_rect.width.saturating_sub(5),
                1,
            );
            self.filter_input.render(
                buf,
                input_rect,
                self.filter_active && !self.muted,
                theme::edit_cell(),
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
            );
            self.header_rects.filter_rect = Some(filter_rect);
            content_y += 1;
        }

        // 4. Borderless CMS Canvas
        let canvas_area = Rect::new(
            area.x,
            content_y,
            area.width.saturating_sub(1),
            area.height.saturating_sub(content_y - area.y),
        );
        self.last_canvas_area = canvas_area;
        let sb_area = Rect::new(
            area.x + area.width.saturating_sub(1),
            content_y,
            1,
            canvas_area.height,
        );

        if let Some(ref err) = self.load_error {
            buf.set_stringn(
                canvas_area.x + 2,
                canvas_area.y + 1,
                err,
                canvas_area.width.saturating_sub(4) as usize,
                Style::default().fg(theme::DANGER),
            );
            return;
        }

        // Layout visible sections into virtual coordinates.
        let pad_x = 2u16.min(canvas_area.width / 8);
        let inner_w = canvas_area.width.saturating_sub(pad_x * 2).max(12);
        let active_sec_id: Option<String> = self
            .section_tabs
            .data
            .get(self.active_section_tab)
            .and_then(|o| o.clone());
        let active_sec_ref = active_sec_id.as_deref();
        let is_all_tab = active_sec_ref.is_none();

        let (targets, total_h) = self.layout_document(inner_w, active_sec_ref, is_all_tab);
        self.placed_targets = targets;
        if !self.placed_targets.is_empty() {
            self.focus_idx = self.focus_idx.min(self.placed_targets.len() - 1);
        } else {
            self.focus_idx = 0;
        }

        // Update scroll bounds and keep focused target visible only when following focus
        // (so mouse-wheel scrolling stays put until the next keyboard/click navigation).
        let vis_h = canvas_area.height as usize;
        self.doc_scroll.visible_lines = vis_h;
        self.doc_scroll.total_lines = total_h as usize;
        if self.follow_focus
            && let Some(pt) = self.placed_targets.get(self.focus_idx)
        {
            let top = pt.rect.y as usize;
            let bot = (pt.rect.y + pt.rect.height) as usize;
            if top < self.doc_scroll.offset {
                self.doc_scroll.offset = top;
            } else if vis_h > 0 && bot > self.doc_scroll.offset + vis_h {
                self.doc_scroll.offset = bot.saturating_sub(vis_h);
            }
        }
        let max_scroll = self.doc_scroll.total_lines.saturating_sub(vis_h);
        if self.doc_scroll.offset > max_scroll {
            self.doc_scroll.offset = max_scroll;
        }

        // Update hover state from mouse_pos
        self.hovered_idx = if self.has_modal_dialog() || self.has_floating_popup() {
            None
        } else {
            mouse_pos.and_then(|(col, row)| {
                if col < canvas_area.x
                    || col >= canvas_area.x + canvas_area.width
                    || row < canvas_area.y
                    || row >= canvas_area.y + canvas_area.height
                {
                    return None;
                }
                let vx = col.saturating_sub(canvas_area.x + pad_x);
                let vy = row.saturating_sub(canvas_area.y) + self.doc_scroll.offset as u16;
                self.placed_targets.iter().position(|pt| {
                    vx >= pt.rect.x
                        && vx < pt.rect.x + pt.rect.width
                        && vy >= pt.rect.y
                        && vy < pt.rect.y + pt.rect.height
                })
            })
        };

        // Render visible document items into `buf`.
        let scroll_y = self.doc_scroll.offset as u16;
        let ox = canvas_area.x + pad_x;
        let oy = canvas_area.y;
        let vis_h = canvas_area.height;

        self.render_document_items(
            buf,
            ox,
            oy,
            inner_w,
            scroll_y,
            vis_h,
            total_h,
            active_sec_ref,
            is_all_tab,
        );

        if self.placed_targets.is_empty() && !self.filter_input.text.trim().is_empty() {
            buf.set_stringn(
                ox,
                oy + 1,
                format!("No fields matching \"{}\"", self.filter_input.text.trim()),
                inner_w as usize,
                Style::default().fg(theme::FG_MUTED),
            );
        }

        (&self.doc_scroll).render(sb_area, buf);

        // Floating Dropdown / MultiSelect overlays anchored to focused field
        let mut multiselect_info = None;
        if let EditMode::Dropdown {
            ref mut dropdown, ..
        } = self.edit_mode
        {
            if let Some(pt) = self.placed_targets.get(self.focus_idx) {
                let screen_y = oy + pt.value_rect.y.saturating_sub(scroll_y);
                let anchor = Rect::new(
                    ox + pt.value_rect.x,
                    screen_y,
                    pt.value_rect.width.max(18),
                    pt.value_rect.height.max(1),
                );
                dropdown.anchor = anchor;
                dropdown.render(area, buf, mouse_pos);
                self.dropdown_rect = dropdown.popup_rect;
            }
        } else if let EditMode::MultiSelect { selection, .. } = &self.edit_mode {
            multiselect_info = Some(*selection);
        } else {
            self.dropdown_hovered = None;
        }

        if let Some(selection) = multiselect_info {
            self.render_multiselect(area, buf, ox, oy, scroll_y, selection, mouse_pos);
        }
    }

    fn render_document_header(&mut self, area: Rect, buf: &mut Buffer, val_errors: &[String]) {
        fill_row(buf, area.x, area.y, area.width, theme::BG_DARK);

        let mut left_x = area.x + 1;
        let max_x = area.x + area.width.saturating_sub(1);

        // Entity type pill
        let badge_txt = category_badge_label(&self.category);
        let badge_chip = Chip::new(badge_txt)
            .variant(category_badge_variant(&self.category))
            .emphasized(true);
        let badge_rect = badge_chip.render(buf, left_x, area.y);
        left_x = badge_rect.x + badge_rect.width + 1;

        // Right-aligned action controls rendered first to reserve exact width.
        let mut right_x = max_x;

        // Save chip
        let save_chip = Chip::new("Save")
            .variant(if self.dirty || self.raw_editor.dirty {
                ButtonVariant::Default
            } else {
                ButtonVariant::Neutral
            })
            .emphasized(self.dirty || self.raw_editor.dirty);
        let sw = save_chip.width();
        if right_x.saturating_sub(left_x) > sw + 10 {
            right_x -= sw;
            self.header_rects.save_rect = Some(save_chip.render(buf, right_x, area.y));
            right_x = right_x.saturating_sub(1);
        }

        // Editor | Raw TOML (Ctrl+E) Tabs
        self.mode_tabs.select(match self.view_mode {
            ViewMode::Structured => 0,
            ViewMode::RawToml => 1,
        });
        let probe = self
            .mode_tabs
            .tab_rects(Rect::new(area.x, area.y, area.width, 1));
        let tabs_w: u16 =
            probe.iter().map(|r| r.width).sum::<u16>() + probe.len().saturating_sub(1) as u16;
        if right_x.saturating_sub(left_x) > tabs_w + 10 {
            right_x -= tabs_w;
            let tabs_area = Rect::new(right_x, area.y, tabs_w, 1);
            (&self.mode_tabs).render(tabs_area, buf);
            self.header_rects.mode_tabs_rect = Some(tabs_area);
            right_x = right_x.saturating_sub(1);
        }

        // Show empty (o) chip
        if self.view_mode == ViewMode::Structured && !is_raw_content_category(&self.category) {
            let lbl = if self.show_empty_fields {
                "Hide empty (o)"
            } else {
                "Empty (o)"
            };
            let chip = Chip::new(lbl)
                .variant(ButtonVariant::Default)
                .active(self.show_empty_fields);
            let cw = chip.width();
            if right_x.saturating_sub(left_x) > cw + 14 {
                right_x -= cw;
                self.header_rects.empty_rect = Some(chip.render(buf, right_x, area.y));
                right_x = right_x.saturating_sub(1);
            }
        }

        // Preview chip for rooms, mobs, items
        if matches!(self.category.as_str(), "rooms" | "mobs" | "items") {
            let chip = Chip::new("Preview (v)").variant(ButtonVariant::Neutral);
            let cw = chip.width();
            if right_x.saturating_sub(left_x) > cw + 16 {
                right_x -= cw;
                self.header_rects.preview_rect = Some(chip.render(buf, right_x, area.y));
                right_x = right_x.saturating_sub(1);
            }
        }

        // Entity title, ID slug, status & validation pills within remaining left budget.
        let avail = right_x.saturating_sub(left_x) as usize;
        let title_style = Style::default()
            .fg(theme::FG)
            .bg(theme::BG_DARK)
            .add_modifier(Modifier::BOLD);
        buf.set_stringn(left_x, area.y, &self.display_name, avail, title_style);
        left_x = left_x.saturating_add(
            (UnicodeWidthStr::width(self.display_name.as_str()).min(avail)) as u16 + 1,
        );

        if self.display_name != self.template_id && left_x + 4 < right_x {
            let id_txt = format!("({})", self.template_id);
            let id_avail = right_x.saturating_sub(left_x) as usize;
            buf.set_stringn(
                left_x,
                area.y,
                &id_txt,
                id_avail,
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
            );
            left_x = left_x
                .saturating_add((UnicodeWidthStr::width(id_txt.as_str()).min(id_avail)) as u16 + 1);
        }

        if self.is_draft && left_x + 8 < right_x {
            let chip = Chip::new("Draft").variant(ButtonVariant::Warning);
            if left_x + chip.width() <= right_x {
                let r = chip.render(buf, left_x, area.y);
                left_x = r.x + r.width + 1;
            }
        } else if (self.dirty || self.raw_editor.dirty) && left_x + 7 < right_x {
            let chip = Chip::new("● Mod").variant(ButtonVariant::Warning);
            if left_x + chip.width() <= right_x {
                let r = chip.render(buf, left_x, area.y);
                left_x = r.x + r.width + 1;
            }
        }

        if !val_errors.is_empty() && left_x + 5 < right_x {
            let label = format!("⚠ {}", val_errors.len());
            let chip = Chip::new(&label).variant(ButtonVariant::Destructive);
            if left_x + chip.width() <= right_x {
                let r = chip.render(buf, left_x, area.y);
                self.header_rects.validation_rect = Some(r);
            }
        }

        // Row 1: hairline divider
        let rule = "─".repeat(area.width as usize);
        buf.set_string(
            area.x,
            area.y + 1,
            &rule,
            Style::default().fg(theme::FG_FAINT),
        );
    }

    pub(super) fn layout_document(
        &self,
        width: u16,
        active_sec_id: Option<&str>,
        is_all_tab: bool,
    ) -> (Vec<PlacedTarget>, u16) {
        let mut placed = Vec::new();
        let mut vy = 0u16;
        let mut row_group = 0usize;

        for sec in &self.doc.sections {
            if let Some(target_id) = active_sec_id
                && sec.id != target_id
            {
                continue;
            }

            if is_all_tab {
                // Section header row + hairline (both clickable to toggle)
                let rect = Rect::new(0, vy, width, 2);
                placed.push(PlacedTarget {
                    target: FocusTarget::SectionHeader {
                        section_id: sec.id.clone(),
                        is_empty: sec.filled == 0,
                    },
                    row_group,
                    col_idx: 0,
                    rect,
                    value_rect: rect,
                    action_rects: Vec::new(),
                });
                row_group += 1;
                vy += 2;
                if sec.collapsed {
                    continue;
                }
            } else {
                // Single section tab: small top breathing room
                vy += 1;
            }

            for block in &sec.blocks {
                match block {
                    FormBlock::FieldGrid { heading, fields } => {
                        let indent = if heading.is_some() {
                            SUB_INDENT.min(width / 6)
                        } else {
                            0
                        };
                        let grid_w = width.saturating_sub(indent);
                        if heading.is_some() {
                            vy += 2; // sub-section title + hairline
                        }
                        let cols = if grid_w >= 96 {
                            3
                        } else if grid_w >= 54 {
                            2
                        } else {
                            1
                        };
                        let col_gap = 2u16;
                        for chunk in fields.chunks(cols) {
                            let c_count = chunk.len() as u16;
                            let cell_w = grid_w.saturating_sub(col_gap * c_count.saturating_sub(1))
                                / c_count;
                            let mut has_err_line = false;
                            for (ci, f) in chunk.iter().enumerate() {
                                let rel_x = (ci as u16) * (cell_w + col_gap);
                                let fx = indent + rel_x;
                                let fw = cell_w.min(grid_w.saturating_sub(rel_x));
                                if self.field_errors.contains_key(&f.field) {
                                    has_err_line = true;
                                }
                                let rect = Rect::new(fx, vy, fw, 2);
                                let value_rect = Rect::new(fx, vy + 1, fw, 1);
                                placed.push(PlacedTarget {
                                    target: FocusTarget::Scalar {
                                        field: f.field.clone(),
                                        value: f.value.clone(),
                                        is_select: f.is_select,
                                        is_script: f.is_script,
                                    },
                                    row_group,
                                    col_idx: ci,
                                    rect,
                                    value_rect,
                                    action_rects: Vec::new(),
                                });
                            }
                            row_group += 1;
                            vy += if has_err_line { 3 } else { 2 } + 1;
                        }
                    }
                    FormBlock::Prose(p) => {
                        let preview_h = if is_all_tab { 3u16 } else { 6u16 };
                        let total_h = 1 + preview_h;
                        let rect = Rect::new(0, vy, width, total_h);
                        let value_rect = Rect::new(0, vy + 1, width, preview_h);
                        placed.push(PlacedTarget {
                            target: FocusTarget::Prose {
                                field: p.field.clone(),
                                value: p.value.clone(),
                            },
                            row_group,
                            col_idx: 0,
                            rect,
                            value_rect,
                            action_rects: Vec::new(),
                        });
                        row_group += 1;
                        vy += total_h + 1;
                    }
                    FormBlock::ToggleGroup(bools) => {
                        let mut x = 0u16;
                        let mut col_idx = 0usize;
                        for b in bools {
                            let item_w =
                                (UnicodeWidthStr::width(b.label.as_str()) as u16 + 5).min(width);
                            if x > 0 && x + item_w > width {
                                row_group += 1;
                                vy += 1;
                                x = 0;
                                col_idx = 0;
                            }
                            let rect = Rect::new(x, vy, item_w, 1);
                            placed.push(PlacedTarget {
                                target: FocusTarget::Bool {
                                    field: b.field.clone(),
                                    checked: b.checked,
                                },
                                row_group,
                                col_idx,
                                rect,
                                value_rect: rect,
                                action_rects: Vec::new(),
                            });
                            x += item_w + 3;
                            col_idx += 1;
                        }
                        row_group += 1;
                        vy += 2;
                    }
                    FormBlock::ChipField(cf) => {
                        let rect = Rect::new(0, vy, width, 2);
                        let value_rect = Rect::new(0, vy + 1, width, 1);
                        placed.push(PlacedTarget {
                            target: FocusTarget::ChipField {
                                field: cf.field.clone(),
                                values: cf.values.clone(),
                            },
                            row_group,
                            col_idx: 0,
                            rect,
                            value_rect,
                            action_rects: Vec::new(),
                        });
                        row_group += 1;
                        vy += 3;
                    }
                    FormBlock::ExitsCollection(exits) => {
                        let indent = SUB_INDENT.min(width / 6);
                        let sub_w = width.saturating_sub(indent);
                        let hdr_rect = Rect::new(indent, vy, sub_w, 1);
                        placed.push(PlacedTarget {
                            target: FocusTarget::ExitsHeader,
                            row_group,
                            col_idx: 0,
                            rect: hdr_rect,
                            value_rect: hdr_rect,
                            action_rects: Vec::new(),
                        });
                        row_group += 1;
                        vy += 2; // header + hairline
                        if exits.is_empty() {
                            vy += 1; // empty hint line
                        } else {
                            for ex in exits {
                                let r = Rect::new(indent, vy, sub_w, 1);
                                placed.push(PlacedTarget {
                                    target: FocusTarget::ExitItem {
                                        direction: ex.direction.clone(),
                                    },
                                    row_group,
                                    col_idx: 0,
                                    rect: r,
                                    value_rect: r,
                                    action_rects: Vec::new(),
                                });
                                row_group += 1;
                                vy += 1;
                            }
                        }
                        vy += 1;
                    }
                    FormBlock::ObjectCollection(coll) => {
                        let indent = SUB_INDENT.min(width / 6);
                        let sub_w = width.saturating_sub(indent);
                        let hdr_rect = Rect::new(indent, vy, sub_w, 1);
                        placed.push(PlacedTarget {
                            target: FocusTarget::ArrayHeader {
                                field: coll.field.clone(),
                                count: coll.count,
                            },
                            row_group,
                            col_idx: 0,
                            rect: hdr_rect,
                            value_rect: hdr_rect,
                            action_rects: Vec::new(),
                        });
                        row_group += 1;
                        vy += 2; // header + hairline
                        if coll.collapsed {
                            // collapsed shows no rows
                        } else if coll.items.is_empty() {
                            vy += 1;
                        } else {
                            for item in &coll.items {
                                let r = Rect::new(indent, vy, sub_w, 1);
                                placed.push(PlacedTarget {
                                    target: FocusTarget::ArrayItem {
                                        array_field: coll.field.clone(),
                                        index: item.index,
                                        has_script: item.has_script,
                                        script_val: item.script_val.clone(),
                                    },
                                    row_group,
                                    col_idx: 0,
                                    rect: r,
                                    value_rect: r,
                                    action_rects: Vec::new(),
                                });
                                row_group += 1;
                                vy += 1;
                            }
                        }
                        vy += 1;
                    }
                }
            }
        }

        (placed, vy)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_document_items(
        &mut self,
        buf: &mut Buffer,
        ox: u16,
        oy: u16,
        inner_w: u16,
        scroll_y: u16,
        vis_h: u16,
        total_h: u16,
        active_sec_id: Option<&str>,
        is_all_tab: bool,
    ) {
        if total_h == 0 || inner_w == 0 || vis_h == 0 {
            return;
        }
        let vis_end = scroll_y.saturating_add(vis_h);
        let mut virt_buf = Buffer::empty(Rect::new(0, 0, inner_w, total_h));
        for y in 0..total_h {
            fill_row(&mut virt_buf, 0, y, inner_w, theme::BG);
        }

        let mut t_idx = 0usize;
        let cursor_vis = self.cursor_is_visible() && !self.muted;
        let inline_edit = match &self.edit_mode {
            EditMode::Inline { field, input, .. } => Some((field.clone(), input.clone())),
            _ => None,
        };

        for sec in &self.doc.sections {
            if let Some(target_id) = active_sec_id
                && sec.id != target_id
            {
                continue;
            }

            if is_all_tab {
                if let Some(pt) = self.placed_targets.get(t_idx).cloned()
                    && pt.rect.y + 2 > scroll_y
                    && pt.rect.y < vis_end
                {
                    let is_focused = !self.muted && self.focus_idx == t_idx;
                    let is_hovered = self.hovered_idx == Some(t_idx);
                    let sy = pt.rect.y;
                    let bg = if is_focused {
                        theme::SURFACE
                    } else if is_hovered {
                        theme::PANEL
                    } else {
                        theme::BG
                    };
                    fill_row(&mut virt_buf, 0, sy, inner_w, bg);
                    if is_focused {
                        virt_buf.set_string(
                            0,
                            sy,
                            "▎",
                            Style::default()
                                .fg(theme::PRIMARY)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        );
                    }
                    let arrow = if sec.collapsed { "▸" } else { "▾" };
                    let title = format!("{arrow} {}", sec.title.to_uppercase());
                    virt_buf.set_stringn(
                        u16::from(is_focused),
                        sy,
                        &title,
                        inner_w.saturating_sub(14) as usize,
                        Style::default()
                            .fg(theme::PRIMARY)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    );
                    let count_str = if sec.filled == 0 {
                        format!("empty ({})", sec.total)
                    } else {
                        format!("{}/{}", sec.filled, sec.total)
                    };
                    let cw = count_str.len() as u16;
                    if inner_w > cw + 6 {
                        virt_buf.set_string(
                            inner_w - cw,
                            sy,
                            &count_str,
                            Style::default().fg(theme::FG_MUTED).bg(bg),
                        );
                    }
                    let rule = "─".repeat(inner_w as usize);
                    virt_buf.set_string(0, sy + 1, &rule, Style::default().fg(theme::FG_FAINT));
                }
                t_idx += 1;
                if sec.collapsed {
                    continue;
                }
            }

            for block in &sec.blocks {
                match block {
                    FormBlock::FieldGrid { heading, fields } => {
                        if let Some(title) = heading
                            && let Some(first_pt) = self.placed_targets.get(t_idx)
                        {
                            let hdr_y = first_pt.rect.y.saturating_sub(2);
                            if hdr_y + 2 > scroll_y && hdr_y < vis_end {
                                let indent = SUB_INDENT.min(inner_w / 6);
                                let sub_w = inner_w.saturating_sub(indent);
                                virt_buf.set_stringn(
                                    indent,
                                    hdr_y,
                                    title,
                                    sub_w as usize,
                                    Style::default()
                                        .fg(theme::FG_BRIGHT)
                                        .bg(theme::BG)
                                        .add_modifier(Modifier::BOLD),
                                );
                                let rule = "─".repeat(sub_w as usize);
                                virt_buf.set_string(
                                    indent,
                                    hdr_y + 1,
                                    &rule,
                                    Style::default().fg(theme::FG_FAINT),
                                );
                            }
                        }
                        for f in fields {
                            let Some(pt) = self.placed_targets.get(t_idx).cloned() else {
                                t_idx += 1;
                                continue;
                            };
                            let h = total_h.saturating_sub(pt.rect.y).min(3);
                            if pt.rect.y + h > scroll_y && pt.rect.y < vis_end {
                                let is_focused = !self.muted && self.focus_idx == t_idx;
                                let is_hovered = self.hovered_idx == Some(t_idx);
                                let status = self
                                    .field_errors
                                    .get(&f.field)
                                    .map(|e| {
                                        if e.is_toml {
                                            FieldStatus::Error(e.message.clone())
                                        } else {
                                            FieldStatus::Warning(e.message.clone())
                                        }
                                    })
                                    .unwrap_or_default();
                                let field_area = Rect::new(pt.rect.x, pt.rect.y, pt.rect.width, h);
                                let mut widget = FormField::new(&f.label)
                                    .focused(is_focused)
                                    .hovered(is_hovered)
                                    .status(status)
                                    .unit(f.unit);
                                if f.is_script {
                                    widget =
                                        widget.action_chip("Open Script", ButtonVariant::Default);
                                }

                                let hit = if let Some((ref ef, ref inp)) = inline_edit
                                    && ef == &f.field
                                    && is_focused
                                {
                                    widget.editing(true).render_inline_input(
                                        field_area,
                                        &mut virt_buf,
                                        inp,
                                        cursor_vis,
                                    )
                                } else {
                                    let placeholder = if f.is_script {
                                        "(no script)"
                                    } else {
                                        "(unset)"
                                    };
                                    widget.render_scalar(
                                        field_area,
                                        &mut virt_buf,
                                        &f.value,
                                        placeholder,
                                        f.is_select,
                                    )
                                };
                                if let Some(ar) = hit.action_rect
                                    && let Some(target_mut) = self.placed_targets.get_mut(t_idx)
                                {
                                    target_mut.action_rects.push(("open_script", ar));
                                }
                            }
                            t_idx += 1;
                        }
                    }
                    FormBlock::Prose(p) => {
                        let Some(pt) = self.placed_targets.get(t_idx).cloned() else {
                            t_idx += 1;
                            continue;
                        };
                        let h = pt.rect.height;
                        if pt.rect.y + h > scroll_y && pt.rect.y < vis_end {
                            let is_focused = !self.muted && self.focus_idx == t_idx;
                            let is_hovered = self.hovered_idx == Some(t_idx);
                            let preview_lines = pt.value_rect.height as usize;
                            let widget = FormField::new(&p.label)
                                .focused(is_focused)
                                .hovered(is_hovered)
                                .action_chip("✎ Edit", ButtonVariant::Default);
                            let hit = widget.render_prose_preview(
                                Rect::new(pt.rect.x, pt.rect.y, pt.rect.width, h),
                                &mut virt_buf,
                                &p.value,
                                preview_lines,
                                p.rich_text,
                            );
                            if let Some(ar) = hit.action_rect
                                && let Some(target_mut) = self.placed_targets.get_mut(t_idx)
                            {
                                target_mut.action_rects.push(("edit_prose", ar));
                            }
                        }
                        t_idx += 1;
                    }
                    FormBlock::ToggleGroup(bools) => {
                        for b in bools {
                            let Some(pt) = self.placed_targets.get(t_idx).cloned() else {
                                t_idx += 1;
                                continue;
                            };
                            if pt.rect.y >= scroll_y && pt.rect.y < vis_end {
                                let is_focused = !self.muted && self.focus_idx == t_idx;
                                let is_hovered = self.hovered_idx == Some(t_idx);
                                let bg = if is_focused {
                                    theme::SURFACE
                                } else {
                                    theme::BG
                                };
                                if is_focused {
                                    fill_row(
                                        &mut virt_buf,
                                        pt.rect.x,
                                        pt.rect.y,
                                        pt.rect.width,
                                        bg,
                                    );
                                }
                                Checkbox::new(&b.label, b.checked)
                                    .focused(is_focused)
                                    .hovered(is_hovered)
                                    .bg(bg)
                                    .render(&mut virt_buf, pt.rect.x, pt.rect.y, pt.rect.width);
                            }
                            t_idx += 1;
                        }
                    }
                    FormBlock::ChipField(cf) => {
                        let Some(pt) = self.placed_targets.get(t_idx).cloned() else {
                            t_idx += 1;
                            continue;
                        };
                        if pt.rect.y + 2 > scroll_y && pt.rect.y < vis_end {
                            let is_focused = !self.muted && self.focus_idx == t_idx;
                            let is_hovered = self.hovered_idx == Some(t_idx);
                            let action_lbl = if cf.has_picker {
                                "+ Pick ▾"
                            } else {
                                "✎ Edit"
                            };
                            let hit = FormField::new(&cf.label)
                                .focused(is_focused)
                                .hovered(is_hovered)
                                .render_chip_well(
                                    Rect::new(pt.rect.x, pt.rect.y, pt.rect.width, 2),
                                    &mut virt_buf,
                                    &cf.values,
                                    action_lbl,
                                );
                            if let Some(ar) = hit.action_rect
                                && let Some(target_mut) = self.placed_targets.get_mut(t_idx)
                            {
                                target_mut.action_rects.push(("edit_chips", ar));
                            }
                        }
                        t_idx += 1;
                    }
                    FormBlock::ExitsCollection(exits) => {
                        let hdr_idx = t_idx;
                        let hdr_pt = self.placed_targets.get(hdr_idx).cloned();
                        let hdr_focused = !self.muted && self.focus_idx == hdr_idx;
                        t_idx += 1;

                        let h = 2 + exits.len().max(1) as u16;
                        if let Some(hpt) = hdr_pt
                            && hpt.rect.y + h > scroll_y
                            && hpt.rect.y < vis_end
                        {
                            let selected_row = if !self.muted
                                && self.focus_idx >= t_idx
                                && self.focus_idx < t_idx + exits.len()
                            {
                                Some(self.focus_idx - t_idx)
                            } else {
                                None
                            };
                            let hovered_row = self.hovered_idx.and_then(|hi| {
                                (hi >= t_idx && hi < t_idx + exits.len()).then(|| hi - t_idx)
                            });

                            let rows: Vec<CollectionRow> = exits
                                .iter()
                                .map(|ex| {
                                    let chips = dynamic_form::exit_status_chips(&ex.exit);
                                    let err_key = format!("exits.{}", ex.direction);
                                    let error = self
                                        .field_errors
                                        .get(&err_key)
                                        .map(|e| (e.message.clone(), e.is_toml));
                                    CollectionRow {
                                        primary: ex.direction.clone(),
                                        secondary: Some(format!("→ {}", ex.exit.dest())),
                                        chips,
                                        actions: vec![
                                            CollectionAction {
                                                id: "edit",
                                                label: "✎",
                                                variant: ButtonVariant::Default,
                                            },
                                            CollectionAction {
                                                id: "remove",
                                                label: "✕",
                                                variant: ButtonVariant::Destructive,
                                            },
                                        ],
                                        error,
                                    }
                                })
                                .collect();

                            let list = CollectionList::new("Exits", exits.len(), &rows)
                                .header_actions(EXIT_HEADER_ACTIONS)
                                .header_focused(hdr_focused)
                                .sub_section(true)
                                .selected(selected_row)
                                .hovered(hovered_row)
                                .empty_message("No exits yet — press 'a' or click + Add Exit");
                            let out = list.render(
                                Rect::new(hpt.rect.x, hpt.rect.y, hpt.rect.width, h),
                                &mut virt_buf,
                            );
                            if let Some(target_mut) = self.placed_targets.get_mut(hdr_idx) {
                                for (id, r) in out.header_action_rects {
                                    target_mut.action_rects.push((id, r));
                                }
                            }
                            for (ri, id, r) in out.row_action_rects {
                                if let Some(target_mut) = self.placed_targets.get_mut(t_idx + ri) {
                                    target_mut.action_rects.push((id, r));
                                }
                            }
                        }
                        t_idx += exits.len();
                    }
                    FormBlock::ObjectCollection(coll) => {
                        let hdr_idx = t_idx;
                        let hdr_pt = self.placed_targets.get(hdr_idx).cloned();
                        let hdr_focused = !self.muted && self.focus_idx == hdr_idx;
                        t_idx += 1;

                        let visible_len = if coll.collapsed { 0 } else { coll.items.len() };
                        let h = 2 + if coll.collapsed {
                            0
                        } else {
                            coll.items.len().max(1) as u16
                        };
                        if let Some(hpt) = hdr_pt
                            && hpt.rect.y + h > scroll_y
                            && hpt.rect.y < vis_end
                        {
                            let selected_row = if !self.muted
                                && self.focus_idx >= t_idx
                                && self.focus_idx < t_idx + visible_len
                            {
                                Some(self.focus_idx - t_idx)
                            } else {
                                None
                            };
                            let hovered_row = self.hovered_idx.and_then(|hi| {
                                (hi >= t_idx && hi < t_idx + visible_len).then(|| hi - t_idx)
                            });

                            let rows: Vec<CollectionRow> = if coll.collapsed {
                                Vec::new()
                            } else {
                                coll.items
                                    .iter()
                                    .map(|item| {
                                        let mut actions = Vec::new();
                                        if item.has_script {
                                            actions.push(CollectionAction {
                                                id: "open_script",
                                                label: "Script",
                                                variant: ButtonVariant::Default,
                                            });
                                        }
                                        if item.index > 0 {
                                            actions.push(CollectionAction {
                                                id: "move_up",
                                                label: "▲",
                                                variant: ButtonVariant::Default,
                                            });
                                        }
                                        if item.index + 1 < coll.count {
                                            actions.push(CollectionAction {
                                                id: "move_down",
                                                label: "▼",
                                                variant: ButtonVariant::Default,
                                            });
                                        }
                                        actions.push(CollectionAction {
                                            id: "edit",
                                            label: "✎",
                                            variant: ButtonVariant::Default,
                                        });
                                        actions.push(CollectionAction {
                                            id: "remove",
                                            label: "✕",
                                            variant: ButtonVariant::Destructive,
                                        });
                                        let err_key = format!("{}[{}]", coll.field, item.index);
                                        let error = self
                                            .field_errors
                                            .get(&err_key)
                                            .map(|e| (e.message.clone(), e.is_toml));
                                        CollectionRow {
                                            primary: format!("#{}", item.index + 1),
                                            secondary: Some(item.summary.clone()),
                                            chips: Vec::new(),
                                            actions,
                                            error,
                                        }
                                    })
                                    .collect()
                            };

                            let hdr_actions = array_header_actions(coll.count);
                            let arrow = if coll.collapsed { "▸ " } else { "▾ " };
                            let title = format!("{arrow}{}", coll.label);
                            let list = CollectionList::new(&title, coll.count, &rows)
                                .header_actions(&hdr_actions)
                                .header_focused(hdr_focused)
                                .sub_section(true)
                                .selected(selected_row)
                                .hovered(hovered_row)
                                .empty_message("No items yet — press 'a' or click + Add");
                            let out = list.render(
                                Rect::new(hpt.rect.x, hpt.rect.y, hpt.rect.width, h),
                                &mut virt_buf,
                            );
                            if let Some(target_mut) = self.placed_targets.get_mut(hdr_idx) {
                                for (id, r) in out.header_action_rects {
                                    target_mut.action_rects.push((id, r));
                                }
                            }
                            for (ri, id, r) in out.row_action_rects {
                                if let Some(target_mut) = self.placed_targets.get_mut(t_idx + ri) {
                                    target_mut.action_rects.push((id, r));
                                }
                            }
                        }
                        t_idx += visible_len;
                    }
                }
            }
        }

        // Blit the visible horizontal band from virtual coordinates into `buf`.
        let visible_rows = vis_h.min(total_h.saturating_sub(scroll_y));
        for row in 0..visible_rows {
            let vy = scroll_y + row;
            let sy = oy + row;
            for dx in 0..inner_w {
                if let (Some(src), Some(dst)) =
                    (virt_buf.cell((dx, vy)), buf.cell_mut((ox + dx, sy)))
                {
                    *dst = src.clone();
                }
            }
        }
    }

    pub fn render_overlay(
        &mut self,
        viewport: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        if let Some(ref mut dialog) = self.delete_dialog {
            dialog.render(viewport, buf, mouse_pos);
        } else if let EditMode::ExitModal { ref mut modal, .. } = self.edit_mode {
            modal.render(viewport, buf, mouse_pos);
        } else if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(viewport, buf, mouse_pos);
        } else if let EditMode::TagModal { ref mut modal, .. } = self.edit_mode {
            modal.render(viewport, buf, mouse_pos);
        } else if let EditMode::Multiline { ref mut modal, .. } = self.edit_mode {
            modal.render(viewport, buf, mouse_pos);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_multiselect(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        ox: u16,
        oy: u16,
        scroll_y: u16,
        selection: usize,
        mouse_pos: Option<(u16, u16)>,
    ) {
        let (options, labels, selected, filter_text, mut filter_input) = match &self.edit_mode {
            EditMode::MultiSelect {
                options,
                labels,
                selected,
                filter_input,
                ..
            } => (
                options.clone(),
                labels.clone(),
                selected.clone(),
                filter_input.text.clone(),
                filter_input.clone(),
            ),
            _ => return,
        };
        if options.is_empty() {
            return;
        }

        let searchable = options.len() > 8 || labels.iter().any(|l| l.is_some());
        let q = filter_text.trim();
        let filtered_indices: Vec<usize> = if searchable && !q.is_empty() {
            let mut scored: Vec<(i32, usize)> = options
                .iter()
                .enumerate()
                .filter_map(|(i, opt)| {
                    let lbl = labels.get(i).and_then(|l| l.as_deref());
                    fuzzy_match_item(q, opt, lbl).map(|s| (s, i))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, i)| i).collect()
        } else {
            (0..options.len()).collect()
        };

        let anchor = self
            .placed_targets
            .get(self.focus_idx)
            .map(|pt| {
                Rect::new(
                    ox + pt.value_rect.x,
                    oy + pt.value_rect.y.saturating_sub(scroll_y),
                    pt.value_rect.width,
                    pt.value_rect.height,
                )
            })
            .unwrap_or(Rect::new(area.x + 2, area.y + 4, 24, 1));

        let max_opt_len = options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let lbl_extra = labels
                    .get(i)
                    .and_then(|l| l.as_deref())
                    .filter(|l| *l != o.as_str())
                    .map(|l| l.chars().count() + 2)
                    .unwrap_or(0);
                o.chars().count() + lbl_extra
            })
            .max()
            .unwrap_or(10);
        let max_width = ((max_opt_len + 10) as u16)
            .clamp(32, 60)
            .min(area.width.saturating_sub(4));
        let search_extra = u16::from(searchable);
        let box_height = (filtered_indices.len().max(1) as u16)
            .min(10)
            .saturating_add(2 + search_extra);
        let mut box_y = anchor.y + anchor.height;
        if box_y + box_height > area.y + area.height {
            box_y = anchor.y.saturating_sub(box_height).max(area.y);
        }
        let mut box_x = anchor.x;
        if box_x + max_width > area.x + area.width {
            box_x = (area.x + area.width).saturating_sub(max_width);
        }
        let overlay = Rect::new(box_x, box_y, max_width, box_height);
        self.dropdown_rect = Some(overlay);

        render_dropdown_box(buf, overlay, theme::border_accent());
        let hint = " Space: toggle · Enter: save ";
        if overlay.width as usize > hint.len() + 4 {
            buf.set_string(overlay.x + 2, overlay.y, hint, theme::border_accent());
        }

        let inner_top = overlay.y + 1 + search_extra;
        if searchable {
            let sy = overlay.y + 1;
            fill_row(
                buf,
                overlay.x + 1,
                sy,
                overlay.width.saturating_sub(2),
                theme::BG_DARK,
            );
            buf.set_string(
                overlay.x + 1,
                sy,
                " / ",
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
            filter_input.render(
                buf,
                Rect::new(overlay.x + 4, sy, overlay.width.saturating_sub(6), 1),
                true,
                Style::default().fg(theme::FG).bg(theme::BG_DARK),
                Style::default().fg(theme::FG_FAINT).bg(theme::BG_DARK),
            );
        }

        if filtered_indices.is_empty() {
            self.dropdown_scroll = 0;
            self.dropdown_hovered = None;
            buf.set_stringn(
                overlay.x + 2,
                inner_top,
                "No matches",
                overlay.width.saturating_sub(3) as usize,
                Style::default().fg(theme::FG_MUTED).bg(theme::BG),
            );
            return;
        }

        let visible_count = (overlay.height.saturating_sub(2 + search_extra)) as usize;
        let sel_pos = selection.min(filtered_indices.len().saturating_sub(1));
        let scroll = sel_pos.saturating_sub(visible_count.saturating_sub(1));
        self.dropdown_scroll = scroll;
        let inner_bottom = overlay.y + overlay.height.saturating_sub(1);
        self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
            let inside_inner = col > overlay.x
                && col < overlay.x + overlay.width.saturating_sub(1)
                && row_pos >= inner_top
                && row_pos < inner_bottom;
            if inside_inner {
                let idx = scroll + (row_pos - inner_top) as usize;
                (idx < filtered_indices.len()).then_some(idx)
            } else {
                None
            }
        });

        for i in 0..visible_count {
            let f_pos = scroll + i;
            let Some(&canon_idx) = filtered_indices.get(f_pos) else {
                break;
            };
            let y = inner_top + i as u16;
            let is_selected = f_pos == sel_pos;
            let is_hovered = self.dropdown_hovered == Some(f_pos);
            let highlighted = is_selected || is_hovered;
            if highlighted {
                highlight_dropdown_row(buf, overlay, y);
            }
            let item_style = dropdown_item_style(highlighted);
            let opt = &options[canon_idx];
            let is_checked = selected.contains(opt);
            let prefix = if is_selected { "▸ " } else { "  " };
            let text = format!("{prefix}{} {}", Checkbox::glyph(is_checked), opt);
            let inner_w = overlay.width.saturating_sub(3) as usize;
            buf.set_stringn(overlay.x + 2, y, &text, inner_w, item_style);
            if let Some(lbl) = labels
                .get(canon_idx)
                .and_then(|l| l.as_deref())
                .filter(|l| *l != opt.as_str())
            {
                let used = UnicodeWidthStr::width(text.as_str());
                if used + 3 < inner_w {
                    let lbl_style = if highlighted {
                        item_style
                    } else {
                        Style::default().fg(theme::FG_FAINT).bg(theme::BG)
                    };
                    buf.set_stringn(
                        overlay.x + 2 + used as u16 + 2,
                        y,
                        lbl,
                        inner_w - used - 2,
                        lbl_style,
                    );
                }
            }
        }
    }
}
