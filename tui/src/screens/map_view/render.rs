//! Rendering for `Map View` (toolbar, 4-level % zoom 3D canvas, Room Inspector, overlays).

use std::collections::HashSet;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Widget},
};

use crate::components::{Button, ButtonRow, ButtonRowAlign, Chip, DiffView, HintBar};
use crate::screens::Screen;
use crate::theme::{self, ButtonVariant};

use super::layout::{
    AreaLayout, EdgeKind, PLANAR_DIRS, PlacedRoom, dir_delta, normalize_dir, short_dir,
};
use super::{
    InspectorAction, InspectorEntry, MapPane, MapViewScreen, ZoomLevel,
    serialize_room_canonical_toml,
};

impl MapViewScreen {
    pub(super) fn render_impl(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
    ) {
        self.hit_rects = Default::default();
        if area.width < 12 || area.height < 6 {
            return;
        }

        let toolbar_area = Rect::new(area.x, area.y, area.width, 1);
        let body_area = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(2),
        );
        let hint_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);

        let effective_mouse = if self.modal_overlay_active() {
            None
        } else {
            mouse_pos
        };

        self.render_toolbar(toolbar_area, buf, effective_mouse);

        let show_inspector = self.show_inspector && body_area.width >= 80;
        let (canvas_area, inspector_area) = if show_inspector {
            let insp_w = (body_area.width / 3).clamp(28, 34);
            let canvas_w = body_area.width.saturating_sub(insp_w);
            (
                Rect::new(body_area.x, body_area.y, canvas_w, body_area.height),
                Some(Rect::new(
                    body_area.x + canvas_w,
                    body_area.y,
                    insp_w,
                    body_area.height,
                )),
            )
        } else {
            if self.focus_pane == MapPane::Inspector {
                self.focus_pane = MapPane::Canvas;
            }
            (body_area, None)
        };

        self.hit_rects.canvas_area = Some(canvas_area);
        self.render_canvas(canvas_area, buf, effective_mouse);

        if let Some(insp_rect) = inspector_area {
            self.hit_rects.inspector_area = Some(insp_rect);
            self.render_inspector(insp_rect, buf, effective_mouse);
        }

        self.render_hint_bar(hint_area, buf);

        // Overlays (strictly captured on top; only topmost overlay receives mouse_pos)
        let topmost_overlay: Option<u8> = if self.help_modal.is_some() {
            Some(6)
        } else if self.unlink_dialog.is_some() {
            Some(5)
        } else if self.portal_modal.is_some() {
            Some(4)
        } else if self.link_modal.is_some() {
            Some(3)
        } else if self.dig_modal.is_some() {
            Some(2)
        } else if self.quick_jump.is_some() {
            Some(1)
        } else if self.area_picker.is_some() {
            Some(0)
        } else {
            None
        };
        let overlay_mouse = |idx: u8| {
            if topmost_overlay == Some(idx) {
                mouse_pos
            } else {
                None
            }
        };

        if let Some(ref mut picker) = self.area_picker {
            picker.dropdown.render(area, buf, overlay_mouse(0));
        }
        if let Some(ref mut qj) = self.quick_jump {
            render_quick_jump(
                qj,
                area,
                buf,
                overlay_mouse(1),
                &mut self.hit_rects.quick_jump_rows,
            );
        }
        if let Some(ref mut dig) = self.dig_modal {
            dig.modal.render(area, buf, overlay_mouse(2));
            if let Some(ref err) = dig.error {
                render_modal_error(dig.modal.modal.modal_area, buf, err);
            }
        }
        if let Some(ref mut link) = self.link_modal {
            link.modal.render(area, buf, overlay_mouse(3));
            if let Some(ref err) = link.error {
                render_modal_error(link.modal.modal.modal_area, buf, err);
            }
        }
        if let Some(ref mut portal) = self.portal_modal {
            portal.modal.render(area, buf, overlay_mouse(4));
            if let Some(ref err) = portal.error {
                render_modal_error(portal.modal.modal.modal_area, buf, err);
            }
        }
        if let Some(ref mut dialog) = self.unlink_dialog {
            dialog.dialog.render(area, buf, overlay_mouse(5));
        }
        if let Some(ref mut help) = self.help_modal {
            render_help_modal(help, area, buf, overlay_mouse(6));
        }
    }

    fn render_toolbar(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_char(' ');
                cell.set_style(theme::panel_style());
            }
        }

        let mut x = area.x.saturating_add(1);
        let max_x = area.x.saturating_add(area.width);

        // 1. Area dropdown chip (separated from room count)
        let area_name = self
            .registry
            .areas
            .get(&self.active_area)
            .map(|a| {
                if a.name.trim().is_empty() {
                    self.active_area.as_str()
                } else {
                    a.name.as_str()
                }
            })
            .unwrap_or("No Area");
        let room_count = self
            .registry
            .areas
            .get(&self.active_area)
            .map(|a| a.rooms.len())
            .unwrap_or(0);
        let area_label = format!("Area: {} ▾", truncate_chars(area_name, 18));
        let area_chip_w = area_label.chars().count() as u16 + 2;
        if x + area_chip_w <= max_x {
            let rect = Rect::new(x, area.y, area_chip_w, 1);
            let hovered = is_hovered(rect, mouse_pos);
            Chip::new(&area_label)
                .variant(ButtonVariant::Default)
                .active(self.area_picker.is_some() || hovered)
                .render(buf, x, area.y);
            self.hit_rects.area_chip = Some(rect);
            x += area_chip_w + 1;
        }

        // Separate muted room count
        let count_label = if room_count == 1 {
            "1 room".to_string()
        } else {
            format!("{room_count} rooms")
        };
        let count_w = count_label.chars().count() as u16;
        if x + count_w + 2 < max_x {
            buf.set_string(
                x,
                area.y,
                &count_label,
                Style::default().fg(theme::FG_MUTED).bg(theme::PANEL),
            );
            x += count_w + 2;
        }

        // Right-aligned controls: [/ Jump] [i Info]
        let jump_chip = Chip::new("/ Jump").variant(ButtonVariant::Neutral);
        let info_chip = Chip::new("i Info")
            .variant(if self.show_inspector {
                ButtonVariant::Default
            } else {
                ButtonVariant::Neutral
            })
            .active(self.show_inspector);
        let right_total = jump_chip.width() + 1 + info_chip.width() + 1;
        let right_start = max_x.saturating_sub(right_total);

        // 2 & 3. Centered Z-index + Zoom percentage steppers
        let z_str = format!("Z: {}", self.active_z);
        let z_str_w = z_str.chars().count() as u16;
        let z_group_w = 3 + 1 + z_str_w + 1 + 3;

        let zoom_label = self.zoom.label();
        let zoom_str_w = zoom_label.chars().count() as u16;
        let zoom_group_w = 3 + 1 + zoom_str_w + 1 + 3;

        let gap_between = 3u16;
        let center_group_w = z_group_w + gap_between + zoom_group_w;
        let left_end = x;
        let ideal_center = area.x + area.width.saturating_sub(center_group_w) / 2;
        let center_x = ideal_center
            .min(right_start.saturating_sub(center_group_w + 2))
            .max(left_end);

        if center_x + center_group_w < right_start {
            let mut cx = center_x;

            // Z-index stepper: [-] Z: 0 [+]
            let z_dec_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("-")
                .variant(ButtonVariant::Neutral)
                .active(is_hovered(z_dec_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.z_dec = Some(z_dec_rect);
            cx += 4;

            let z_reset_rect = Rect::new(cx, area.y, z_str_w, 1);
            buf.set_string(
                cx,
                area.y,
                &z_str,
                Style::default()
                    .fg(if is_hovered(z_reset_rect, mouse_pos) {
                        theme::PRIMARY
                    } else {
                        theme::FG_BRIGHT
                    })
                    .bg(theme::PANEL)
                    .add_modifier(Modifier::BOLD),
            );
            self.hit_rects.z_reset = Some(z_reset_rect);
            cx += z_str_w + 1;

            let z_inc_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("+")
                .variant(ButtonVariant::Neutral)
                .active(is_hovered(z_inc_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.z_inc = Some(z_inc_rect);
            cx += 3 + gap_between;

            // Zoom percentage stepper: [-] 100% [+]
            let zoom_out_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("-")
                .variant(if self.zoom == ZoomLevel::Pct25 {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Default
                })
                .active(is_hovered(zoom_out_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.zoom_out = Some(zoom_out_rect);
            cx += 4;

            let zoom_reset_rect = Rect::new(cx, area.y, zoom_str_w, 1);
            buf.set_string(
                cx,
                area.y,
                zoom_label,
                Style::default()
                    .fg(if is_hovered(zoom_reset_rect, mouse_pos) {
                        theme::PRIMARY
                    } else {
                        theme::FG_BRIGHT
                    })
                    .bg(theme::PANEL)
                    .add_modifier(Modifier::BOLD),
            );
            self.hit_rects.zoom_reset = Some(zoom_reset_rect);
            cx += zoom_str_w + 1;

            let zoom_in_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("+")
                .variant(if self.zoom == ZoomLevel::Pct150 {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Default
                })
                .active(is_hovered(zoom_in_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.zoom_in = Some(zoom_in_rect);
        } else if left_end + z_group_w < right_start {
            // Narrow terminal fallback: show Z stepper only
            let mut cx = left_end;
            let z_dec_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("-")
                .variant(ButtonVariant::Neutral)
                .active(is_hovered(z_dec_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.z_dec = Some(z_dec_rect);
            cx += 4;

            let z_reset_rect = Rect::new(cx, area.y, z_str_w, 1);
            buf.set_string(
                cx,
                area.y,
                &z_str,
                Style::default()
                    .fg(theme::FG_BRIGHT)
                    .bg(theme::PANEL)
                    .add_modifier(Modifier::BOLD),
            );
            self.hit_rects.z_reset = Some(z_reset_rect);
            cx += z_str_w + 1;

            let z_inc_rect = Rect::new(cx, area.y, 3, 1);
            Chip::new("+")
                .variant(ButtonVariant::Neutral)
                .active(is_hovered(z_inc_rect, mouse_pos))
                .render(buf, cx, area.y);
            self.hit_rects.z_inc = Some(z_inc_rect);
        }

        if right_start >= area.x + 2 {
            let j_rect = jump_chip
                .active(is_hovered(
                    Rect::new(right_start, area.y, jump_chip.width(), 1),
                    mouse_pos,
                ))
                .render(buf, right_start, area.y);
            self.hit_rects.jump_chip = Some(j_rect);

            let info_x = right_start + jump_chip.width() + 1;
            let i_rect = info_chip.render(buf, info_x, area.y);
            self.hit_rects.info_chip = Some(i_rect);
        }
    }

    fn render_canvas(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let is_focused = self.focus_pane == MapPane::Canvas || !self.show_inspector;
        let border_style = if is_focused {
            theme::border_accent()
        } else {
            theme::border_muted()
        };

        let title = if self.quick_dig_active {
            " Quick-Dig: pick direction (Esc cancel) "
        } else if self.camera_detached {
            " Map (panned — c to center) "
        } else {
            " Map "
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title(title)
            .title_style(if self.quick_dig_active {
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD)
            } else if is_focused {
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD)
            } else {
                theme::text_muted()
            })
            .style(theme::canvas_style());
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width < 6 || inner.height < 4 {
            return;
        }

        let Some(layout) = self.layout.clone() else {
            let msg = if self.is_online {
                "Connecting and syncing remote world..."
            } else {
                "No areas or rooms loaded. Create an area in Entities Editor."
            };
            buf.set_string(inner.x + 2, inner.y + 1, msg, theme::text_muted());
            return;
        };

        let floor_rooms: Vec<&PlacedRoom> = layout.rooms_on_floor(self.active_z);
        if floor_rooms.is_empty() {
            let msg = format!(
                "No rooms on Z: {}  (press \\ for Z: 0 or [ / ] to switch floors)",
                self.active_z
            );
            buf.set_stringn(
                inner.x + 2,
                inner.y + 1,
                &msg,
                inner.width.saturating_sub(4) as usize,
                theme::text_muted(),
            );
            return;
        }

        let (node_w, node_h, step_x, step_y) = self.zoom.geometry();
        let (ax, ay, _) = self.camera_anchor();
        let cx = inner.x as i32 + inner.width as i32 / 2 - self.camera_pan.0;
        let cy = inner.y as i32 + inner.height as i32 / 2 - self.camera_pan.1;

        let world_to_screen = |wx: i32, wy: i32| -> (i32, i32) {
            let rx = cx + (wx - ax) * step_x - node_w / 2;
            let ry = cy + (wy - ay) * step_y - node_h / 2;
            (rx, ry)
        };

        // 1. Draw directional exit connectors on active Z-level (supports distance >= 1)
        self.render_connectors(
            &layout,
            inner,
            buf,
            &world_to_screen,
            (node_w, node_h, step_x, step_y),
        );

        // 2. Draw room nodes on the active Z-level
        let selected_room_id = self
            .selected_room
            .as_ref()
            .filter(|(a, _)| a == &self.active_area)
            .map(|(_, r)| r.as_str());

        for placed in &floor_rooms {
            let (rx, ry) = world_to_screen(placed.coord.0, placed.coord.1);
            let rect = visible_node_rect(inner, rx, ry, node_w, node_h);
            if let Some(r) = rect {
                self.hit_rects.room_rects.push((placed.room_id.clone(), r));
            }

            let is_selected = selected_room_id == Some(placed.room_id.as_str());
            let is_hovered = rect.is_some_and(|r| is_hovered(r, mouse_pos));
            let is_unsaved = self.unsaved_rooms.contains(&placed.room_id);

            let room_tmpl = self
                .registry
                .areas
                .get(&self.active_area)
                .and_then(|a| a.rooms.get(&placed.room_id));
            let room_name = room_tmpl
                .map(|r| r.name.as_str())
                .unwrap_or(&placed.room_id);

            draw_room_node(
                buf,
                inner,
                (rx, ry),
                (node_w, node_h),
                self.zoom,
                placed,
                room_tmpl,
                room_name,
                (is_selected, is_hovered, is_unsaved),
            );
        }

        // 3. Draw tightly attached 8-way + Up/Down dig stubs and portal/cross-area pill tags
        if let Some(sel_id) = selected_room_id
            && let Some(sel_placed) = layout.rooms.get(sel_id)
            && sel_placed.coord.2 == self.active_z
        {
            self.render_selected_stubs(
                &layout,
                sel_placed,
                inner,
                buf,
                mouse_pos,
                &world_to_screen,
                (node_w, node_h),
            );
        }
    }

    fn render_connectors(
        &self,
        layout: &AreaLayout,
        inner: Rect,
        buf: &mut Buffer,
        world_to_screen: &dyn Fn(i32, i32) -> (i32, i32),
        geom: (i32, i32, i32, i32),
    ) {
        let (node_w, node_h, step_x, step_y) = geom;
        let gap_x = step_x - node_w;
        let gap_y = step_y - node_h;

        let mut diag_cells: std::collections::HashMap<(i32, i32), (char, Style)> =
            std::collections::HashMap::new();

        for edge in &layout.edges {
            // Single-area canvas: only draw same-area directional exit lines here
            if edge.to_area != layout.area_id || matches!(edge.kind, EdgeKind::Portal { .. }) {
                continue;
            }
            let (Some(from_r), Some(to_r)) = (
                layout.rooms.get(&edge.from_room),
                layout.rooms.get(&edge.to_room),
            ) else {
                continue;
            };
            if from_r.coord.2 != self.active_z || to_r.coord.2 != self.active_z {
                continue;
            }

            let dx = to_r.coord.0 - from_r.coord.0;
            let dy = to_r.coord.1 - from_r.coord.1;
            if dx == 0 && dy == 0 {
                continue;
            }

            if matches!(edge.kind, EdgeKind::Bidirectional) && edge.from_room > edge.to_room {
                continue;
            }

            let dist = edge.distance.max(1) as i32;
            let Some(delta) = dir_delta(&edge.dir) else {
                continue;
            };
            if delta.2 != 0 || (delta.0 * dist, delta.1 * dist) != (dx, dy) {
                continue;
            }

            let (fx, fy) = world_to_screen(from_r.coord.0, from_r.coord.1);
            let (tx, ty) = world_to_screen(to_r.coord.0, to_r.coord.1);

            let style = match &edge.kind {
                EdgeKind::Broken => Style::default().fg(theme::DANGER),
                EdgeKind::Door { locked: true, .. } => Style::default().fg(theme::DANGER),
                EdgeKind::Door { .. } => Style::default().fg(theme::WARNING),
                EdgeKind::OneWay => Style::default().fg(theme::FG_BRIGHT),
                _ => Style::default().fg(theme::BORDER),
            };

            let is_one_way = matches!(
                edge.kind,
                EdgeKind::OneWay | EdgeKind::Door { two_way: false, .. }
            );
            let is_door = matches!(edge.kind, EdgeKind::Door { .. });

            match (delta.0, delta.1) {
                (1, 0) => {
                    let y = fy + node_h / 2;
                    let start_x = fx + node_w;
                    let end_x = tx - 1;
                    let mid_x = (start_x + end_x) / 2;
                    for px in start_x..=end_x {
                        let ch = if is_door && px == mid_x {
                            '╪'
                        } else if is_one_way && px == end_x {
                            '▸'
                        } else {
                            '─'
                        };
                        set_char_safe(buf, inner, px, y, ch, style);
                    }
                }
                (-1, 0) => {
                    let y = fy + node_h / 2;
                    let start_x = tx + node_w;
                    let end_x = fx - 1;
                    let mid_x = (start_x + end_x) / 2;
                    for px in start_x..=end_x {
                        let ch = if is_door && px == mid_x {
                            '╪'
                        } else if is_one_way && px == start_x {
                            '◂'
                        } else {
                            '─'
                        };
                        set_char_safe(buf, inner, px, y, ch, style);
                    }
                }
                (0, 1) => {
                    let x = fx + node_w / 2;
                    let start_y = fy + node_h;
                    let end_y = ty - 1;
                    let mid_y = (start_y + end_y) / 2;
                    for py in start_y..=end_y {
                        let ch = if is_door && py == mid_y {
                            '┼'
                        } else if is_one_way && py == end_y {
                            '▾'
                        } else {
                            '│'
                        };
                        set_char_safe(buf, inner, x, py, ch, style);
                    }
                }
                (0, -1) => {
                    let x = fx + node_w / 2;
                    let start_y = ty + node_h;
                    let end_y = fy - 1;
                    let mid_y = (start_y + end_y) / 2;
                    for py in start_y..=end_y {
                        let ch = if is_door && py == mid_y {
                            '┼'
                        } else if is_one_way && py == start_y {
                            '▴'
                        } else {
                            '│'
                        };
                        set_char_safe(buf, inner, x, py, ch, style);
                    }
                }
                (ux, uy) if ux != 0 && uy != 0 => {
                    // Continuous diagonal line across 1 or more grid steps
                    let ch = if (ux > 0 && uy < 0) || (ux < 0 && uy > 0) {
                        '╱'
                    } else {
                        '╲'
                    };
                    let arrow = match (ux, uy) {
                        (1, -1) => '↗',
                        (-1, -1) => '↖',
                        (1, 1) => '↘',
                        (-1, 1) => '↙',
                        _ => ch,
                    };
                    // Anchor points just outside source & target corners
                    let x0 = if ux > 0 { fx + node_w } else { fx - 1 };
                    let y0 = if uy > 0 { fy + node_h } else { fy - 1 };
                    let x1 = if ux > 0 { tx - 1 } else { tx + node_w };
                    let y1 = if uy > 0 { ty - 1 } else { ty + node_h };

                    if self.zoom == ZoomLevel::Pct25 && dist == 1 {
                        // Single crisp diagonal character in the 1-cell gap
                        let mx = if ux > 0 { fx + node_w } else { fx - gap_x };
                        let my = if uy > 0 { fy + node_h } else { fy - gap_y };
                        record_diag(
                            &mut diag_cells,
                            (mx, my),
                            if is_one_way { arrow } else { ch },
                            style,
                        );
                    } else {
                        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
                        for s in 0..=steps {
                            let px = x0 + (x1 - x0) * s / steps;
                            let py = y0 + (y1 - y0) * s / steps;
                            let c = if is_one_way && s == steps { arrow } else { ch };
                            record_diag(&mut diag_cells, (px, py), c, style);
                        }
                    }
                }
                _ => {}
            }
        }

        for ((x, y), (ch, style)) in diag_cells {
            set_char_safe(buf, inner, x, y, ch, style);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_selected_stubs(
        &mut self,
        layout: &AreaLayout,
        sel: &PlacedRoom,
        inner: Rect,
        buf: &mut Buffer,
        mouse_pos: Option<(u16, u16)>,
        world_to_screen: &dyn Fn(i32, i32) -> (i32, i32),
        size: (i32, i32),
    ) {
        let Some(room_tmpl) = self
            .registry
            .areas
            .get(&self.active_area)
            .and_then(|a| a.rooms.get(&sel.room_id))
        else {
            return;
        };

        let (node_w, node_h) = size;
        let (rx, ry) = world_to_screen(sel.coord.0, sel.coord.1);

        let used_dirs: HashSet<String> = room_tmpl.exits.keys().map(|k| normalize_dir(k)).collect();

        // 1. Tightly attached 8-way planar dig stubs right against the selected room's edges/corners
        // (hidden at 25% zoom to keep overview clean)
        if self.zoom != ZoomLevel::Pct25 {
            for &(dir, (dx, dy), key_hint) in &PLANAR_DIRS {
                if used_dirs.contains(dir) {
                    continue;
                }
                let neighbor_coord = (sel.coord.0 + dx, sel.coord.1 + dy, sel.coord.2);
                if layout.grid_index.contains_key(&neighbor_coord) {
                    continue;
                }

                let label = if self.quick_dig_active {
                    format!("+{key_hint}")
                } else {
                    "+".to_string()
                };
                let w = label.chars().count() as i32;

                let sx = match dx {
                    1 => rx + node_w,
                    -1 => rx - w,
                    _ => rx + node_w / 2 - (w / 2),
                };
                let sy = match dy {
                    -1 => ry - 1,
                    1 => ry + node_h,
                    _ => ry + node_h / 2,
                };

                if let Some(rect) = visible_node_rect(inner, sx, sy, w, 1) {
                    let hovered = is_hovered(rect, mouse_pos);
                    let style = if self.quick_dig_active || hovered {
                        Style::default()
                            .fg(theme::BG)
                            .bg(theme::WARNING)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::FG_FAINT)
                    };
                    set_str_safe(buf, inner, sx, sy, &label, style);
                    self.hit_rects.dig_stubs.push((dir.to_string(), rect));
                }
            }

            // 2. Vertical Up / Down dig stubs:
            // Up sits above the box, right of the north exit path; Down sits below the box, left of the south exit path.
            for (dir, label, is_up) in [
                (
                    "up",
                    if self.quick_dig_active {
                        "+▲]"
                    } else {
                        "+▲"
                    },
                    true,
                ),
                (
                    "down",
                    if self.quick_dig_active {
                        "+▼["
                    } else {
                        "+▼"
                    },
                    false,
                ),
            ] {
                if !used_dirs.contains(dir) {
                    let w = label.chars().count() as i32;
                    let (sx, sy) = if is_up {
                        (rx + node_w / 2 + 2, ry - 1)
                    } else {
                        (rx + node_w / 2 - 1 - w, ry + node_h)
                    };
                    if let Some(rect) = visible_node_rect(inner, sx, sy, w, 1) {
                        let hovered = is_hovered(rect, mouse_pos);
                        let style = if self.quick_dig_active || hovered {
                            Style::default()
                                .fg(theme::BG)
                                .bg(theme::WARNING)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme::FG_FAINT)
                        };
                        set_str_safe(buf, inner, sx, sy, label, style);
                        self.hit_rects.dig_stubs.push((dir.to_string(), rect));
                    }
                }
            }
        }

        // 3. Colored pill tags for ALL portals & cross-area exits on the selected room
        let mut jump_pills: Vec<(String, String, String, bool)> = Vec::new();
        for edge in &layout.edges {
            if edge.from_room != sel.room_id {
                continue;
            }
            match &edge.kind {
                EdgeKind::CrossArea => {
                    let dest_area_name = self
                        .registry
                        .areas
                        .get(&edge.to_area)
                        .map(|a| a.name.as_str())
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or(edge.to_area.as_str());
                    let lbl = format!("{} → {}", short_dir(&edge.dir), dest_area_name);
                    jump_pills.push((lbl, edge.to_area.clone(), edge.to_room.clone(), false));
                }
                EdgeKind::Portal { keyword, .. } => {
                    let lbl = if edge.to_area == self.active_area {
                        let dest_name = self
                            .registry
                            .areas
                            .get(&edge.to_area)
                            .and_then(|a| a.rooms.get(&edge.to_room))
                            .map(|r| r.name.as_str())
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or(edge.to_room.as_str());
                        format!("◇ {keyword} → {dest_name}")
                    } else {
                        format!("◇ {keyword} → {}:{}", edge.to_area, edge.to_room)
                    };
                    jump_pills.push((lbl, edge.to_area.clone(), edge.to_room.clone(), true));
                }
                _ => {}
            }
        }

        if !jump_pills.is_empty() && inner.height >= 2 {
            let mut px = inner.x + 1;
            let py = inner.y + inner.height - 1;
            let max_px = inner.x + inner.width.saturating_sub(1);
            for (lbl, ta, tr, is_portal) in jump_pills {
                let chip = Chip::new(&lbl).variant(if is_portal {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Warning
                });
                let cw = chip.width();
                if px + cw > max_px {
                    break;
                }
                let rect = Rect::new(px, py, cw, 1);
                let hovered = is_hovered(rect, mouse_pos);
                chip.active(hovered).render(buf, px, py);
                self.hit_rects.jump_stubs.push(((ta, tr), rect));
                px += cw + 1;
            }
        }
    }

    fn render_inspector(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let is_focused = self.focus_pane == MapPane::Inspector;
        let border_style = if is_focused {
            theme::border_accent()
        } else {
            theme::border_muted()
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title(" Inspector ")
            .title_style(if is_focused {
                Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD)
            } else {
                theme::text_muted()
            })
            .style(theme::canvas_style());
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width < 12 || inner.height < 6 {
            return;
        }

        let Some((ref area_id, ref room_id)) = self.selected_room.clone() else {
            let empty_title = format!("No rooms on Z: {}", self.active_z);
            buf.set_stringn(
                inner.x + 1,
                inner.y,
                &empty_title,
                inner.width.saturating_sub(2) as usize,
                theme::text_muted(),
            );
            if inner.height >= 3 {
                buf.set_stringn(
                    inner.x + 1,
                    inner.y + 2,
                    "Press [ / ] to switch floors or \\ for Z: 0",
                    inner.width.saturating_sub(2) as usize,
                    theme::text_faint(),
                );
            }
            return;
        };
        let Some(room) = self
            .registry
            .areas
            .get(area_id)
            .and_then(|a| a.rooms.get(room_id))
            .cloned()
        else {
            buf.set_string(inner.x + 1, inner.y, "Room missing", theme::border_danger());
            return;
        };

        let mut y = inner.y;
        let max_y = inner.y + inner.height;
        let w = inner.width.saturating_sub(2);
        let x = inner.x + 1;

        // 1. Room Title & ID
        let is_unsaved = self.unsaved_rooms.contains(room_id);
        let title = if room.name.trim().is_empty() {
            room_id.as_str()
        } else {
            room.name.as_str()
        };
        let title_style = Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD);
        if is_unsaved && w >= 3 {
            let max_title = (w as usize).saturating_sub(2);
            let clipped = truncate_chars(title, max_title);
            let clipped_w = clipped.chars().count() as u16;
            buf.set_stringn(x, y, &clipped, max_title, title_style);
            buf.set_string(
                x + clipped_w,
                y,
                " *",
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD),
            );
        } else {
            buf.set_stringn(x, y, title, w as usize, title_style);
        }
        y += 1;

        if y < max_y {
            let full_id = format!("{area_id}:{room_id}");
            buf.set_stringn(x, y, &full_id, w as usize, theme::text_muted());
            y += 1;
        }

        // 2. Room Z-index row with [-] [+] controls
        if y < max_y {
            let placed_z = self
                .layout
                .as_ref()
                .and_then(|l| l.rooms.get(room_id))
                .map(|p| p.coord.2)
                .unwrap_or(self.active_z);
            let z_lbl = if room.z.is_some() {
                format!("Floor Z: {placed_z} (pinned)")
            } else {
                format!("Floor Z: {placed_z}")
            };
            buf.set_stringn(
                x,
                y,
                &z_lbl,
                w.saturating_sub(8) as usize,
                theme::text_muted(),
            );
            if w >= 18 {
                let dec_x = x + w.saturating_sub(7);
                let inc_x = x + w.saturating_sub(3);
                let dec_r = Rect::new(dec_x, y, 3, 1);
                let inc_r = Rect::new(inc_x, y, 3, 1);
                Chip::new("-")
                    .variant(ButtonVariant::Neutral)
                    .active(is_hovered(dec_r, mouse_pos))
                    .render(buf, dec_x, y);
                Chip::new("+")
                    .variant(ButtonVariant::Neutral)
                    .active(is_hovered(inc_r, mouse_pos))
                    .render(buf, inc_x, y);
                self.hit_rects.inspector_z_dec = Some(dec_r);
                self.hit_rects.inspector_z_inc = Some(inc_r);
            }
            y += 1;
        }

        // 3. Flags as pill Chips
        if !room.flags.is_empty() && y < max_y {
            let mut cx = x;
            for flag in &room.flags {
                let chip = Chip::new(flag).variant(ButtonVariant::Neutral);
                if cx + chip.width() > x + w {
                    break;
                }
                chip.render(buf, cx, y);
                cx += chip.width() + 1;
            }
            y += 1;
        }

        // 4. Plain-text description excerpt (up to 3 lines)
        if y + 1 < max_y {
            y += 1;
            let clean_desc = strip_color_tags(&room.description);
            let wrapped = wrap_text(&clean_desc, w as usize);
            for line in wrapped.into_iter().take(3) {
                if y >= max_y {
                    break;
                }
                buf.set_stringn(x, y, &line, w as usize, theme::text_bright());
                y += 1;
            }
        }

        // 5. Contents summary
        if y + 1 < max_y {
            y += 1;
            let mob_total: usize = room.content.mobs.iter().map(|m| m.count as usize).sum();
            let item_total: usize = room.content.items.iter().map(|i| i.count as usize).sum();
            let script_part = if room.script.is_some() {
                " · Script"
            } else {
                ""
            };
            let summary = format!("{mob_total} Mobs · {item_total} Items{script_part}");
            buf.set_stringn(x, y, &summary, w as usize, theme::text_muted());
            y += 1;
        }

        // 6. Action Buttons near bottom + Unsaved Diff block above them
        let btn_y = if max_y >= y + 4 {
            Some(max_y - 1)
        } else {
            None
        };
        let mut list_limit_y = btn_y.map(|by| by.saturating_sub(1)).unwrap_or(max_y);

        let diff_view = if is_unsaved {
            let old_toml = self
                .baseline_registry
                .areas
                .get(area_id)
                .and_then(|a| a.rooms.get(room_id))
                .map(serialize_room_canonical_toml)
                .unwrap_or_default();
            let new_toml = serialize_room_canonical_toml(&room);
            let dv = DiffView::from_texts(&old_toml, &new_toml, 0);
            (!dv.is_empty()).then_some(dv)
        } else {
            None
        };

        let entries = self.inspector_entries();
        let min_exit_rows = if entries.is_empty() { 0 } else { 3u16 };
        let max_diff_area = list_limit_y.saturating_sub(y + 1 + min_exit_rows);
        let diff_block = diff_view.and_then(|dv| {
            if max_diff_area < 2 {
                return None;
            }
            let max_rows = ((max_diff_area - 1) as usize).min(10);
            let shown_rows = dv.len().min(max_rows);
            let block_h = 1 + shown_rows as u16;
            let diff_start_y = list_limit_y.saturating_sub(block_h);
            list_limit_y = diff_start_y.saturating_sub(1);
            Some((diff_start_y, shown_rows as u16, dv))
        });

        // 7. Interactive Exits, Portals & Unconnected Rooms
        if y + 1 < list_limit_y {
            y += 1;
            let hdr = if is_focused {
                "Exits / Portals (+/-: Dist)"
            } else {
                "Exits / Portals / Other"
            };
            buf.set_stringn(
                x,
                y,
                hdr,
                w as usize,
                Style::default()
                    .fg(theme::FG_BRIGHT)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;

            let clamped_idx = self.inspector_index.min(entries.len().saturating_sub(1));
            self.inspector_index = clamped_idx;

            let avail_rows = list_limit_y.saturating_sub(y) as usize;
            let scroll = if clamped_idx >= avail_rows && avail_rows > 0 {
                clamped_idx + 1 - avail_rows
            } else {
                0
            };

            for (idx, entry) in entries.iter().enumerate().skip(scroll) {
                if y >= list_limit_y {
                    break;
                }
                let row_rect = Rect::new(x, y, w, 1);
                self.hit_rects.inspector_rows.push((idx, row_rect));

                let is_sel = is_focused && idx == clamped_idx;
                let is_hov = is_hovered(row_rect, mouse_pos);

                let (label, is_broken, is_orphan, is_portal) = match entry {
                    InspectorEntry::Exit {
                        dir,
                        target_area,
                        target_room,
                        distance,
                        is_broken,
                    } => {
                        let dest_name = self
                            .registry
                            .areas
                            .get(target_area)
                            .and_then(|a| a.rooms.get(target_room))
                            .map(|r| r.name.as_str())
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or(target_room.as_str());
                        let dist_suffix = if *distance > 1 || is_sel {
                            format!(" d:{distance}")
                        } else {
                            String::new()
                        };
                        let prefix = if target_area != area_id {
                            format!(
                                "{} → {}:{}{}",
                                short_dir(dir),
                                target_area,
                                dest_name,
                                dist_suffix
                            )
                        } else {
                            format!("{} → {}{}", short_dir(dir), dest_name, dist_suffix)
                        };
                        (prefix, *is_broken, false, false)
                    }
                    InspectorEntry::Portal {
                        keyword,
                        target_area,
                        target_room,
                        is_broken,
                        ..
                    } => {
                        let dest_str = if target_area != area_id {
                            format!("{target_area}:{target_room}")
                        } else {
                            target_room.clone()
                        };
                        (format!("◇ {keyword} → {dest_str}"), *is_broken, false, true)
                    }
                    InspectorEntry::Orphan { room_id: oid } => {
                        let oname = self
                            .registry
                            .areas
                            .get(area_id)
                            .and_then(|a| a.rooms.get(oid))
                            .map(|r| r.name.as_str())
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or(oid.as_str());
                        (format!("◌ {oname}"), false, true, false)
                    }
                };

                let row_style = if is_sel {
                    theme::selected_row()
                } else if is_hov {
                    Style::default().fg(theme::FG).bg(theme::HOVER)
                } else if is_broken {
                    Style::default().fg(theme::DANGER)
                } else if is_orphan {
                    Style::default().fg(theme::WARNING)
                } else if is_portal {
                    Style::default().fg(theme::PRIMARY)
                } else {
                    theme::text()
                };

                for cx in row_rect.x..row_rect.x + row_rect.width {
                    if let Some(cell) = buf.cell_mut((cx, y)) {
                        cell.set_char(' ');
                        cell.set_style(row_style);
                    }
                }
                buf.set_stringn(x, y, &label, w as usize, row_style);
                y += 1;
            }
        }

        if let Some((diff_y, body_h, diff_view)) = diff_block {
            let (added, removed) = diff_view.stats();
            let mut hx = x;
            let hdr_prefix = "Diff (";
            buf.set_stringn(
                hx,
                diff_y,
                hdr_prefix,
                w as usize,
                Style::default()
                    .fg(theme::WARNING)
                    .add_modifier(Modifier::BOLD),
            );
            hx += hdr_prefix.chars().count() as u16;
            let add_str = format!("+{added}");
            if hx < x + w {
                buf.set_stringn(
                    hx,
                    diff_y,
                    &add_str,
                    (x + w).saturating_sub(hx) as usize,
                    Style::default()
                        .fg(theme::POSITIVE)
                        .add_modifier(Modifier::BOLD),
                );
                hx += add_str.chars().count() as u16;
            }
            let sp = " ";
            if hx < x + w {
                buf.set_stringn(hx, diff_y, sp, (x + w - hx) as usize, theme::text_muted());
                hx += 1;
            }
            let rem_str = format!("-{removed}");
            if hx < x + w {
                buf.set_stringn(
                    hx,
                    diff_y,
                    &rem_str,
                    (x + w - hx) as usize,
                    Style::default()
                        .fg(theme::DANGER)
                        .add_modifier(Modifier::BOLD),
                );
                hx += rem_str.chars().count() as u16;
            }
            if hx < x + w {
                buf.set_stringn(
                    hx,
                    diff_y,
                    ") · Ctrl+S",
                    (x + w - hx) as usize,
                    Style::default()
                        .fg(theme::WARNING)
                        .add_modifier(Modifier::BOLD),
                );
            }
            diff_view.render(Rect::new(x, diff_y + 1, w, body_h), buf);
        }

        if let Some(by) = btn_y {
            let btns = vec![
                Button::new("Edit", ButtonVariant::Default),
                Button::new("+Dig", ButtonVariant::Neutral),
                Button::new("Link", ButtonVariant::Neutral),
                Button::new("Prtl", ButtonVariant::Neutral),
            ];
            let actions = [
                InspectorAction::Edit,
                InspectorAction::Dig,
                InspectorAction::Link,
                InspectorAction::Portal,
            ];
            let mut row = ButtonRow::new(btns).with_align(ButtonRowAlign::Left);
            row.gap = 1;
            let rects = row.render(buf, Rect::new(x, by, w, 1), false, mouse_pos);
            for (act, r) in actions.into_iter().zip(rects.iter().copied()) {
                self.hit_rects.inspector_buttons.push((act, r));
            }
        }
    }

    fn render_hint_bar(&self, area: Rect, buf: &mut Buffer) {
        if self.quick_dig_active {
            HintBar::new(&[
                ("Arrows/hjkl/yubn", "Dig 2D"),
                ("[ / ]", "Down/Up"),
                ("Click", "+ Stub"),
                ("Esc", "Cancel"),
            ])
            .render(buf, area);
        } else if self.focus_pane == MapPane::Inspector && self.show_inspector {
            HintBar::new(&[
                ("Arrows", "Select"),
                ("Enter", "Follow"),
                ("+/-", "Dist"),
                ("Del", "Unlink"),
                ("Tab", "Canvas"),
                ("d/L/P", "Dig/Link/Portal"),
                ("?", "Help"),
            ])
            .render(buf, area);
        } else {
            HintBar::new(&[
                ("Arrows/hjkl/yubn", "Move"),
                ("+/-/0", "Zoom"),
                ("[/]/\\", "Floor"),
                ("Enter", "Entities Editor"),
                ("d/D", "Dig"),
                ("L", "Link"),
                ("p/P", "Portal"),
                ("/", "Jump"),
                ("?", "Help"),
            ])
            .render(buf, area);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_room_node(
    buf: &mut Buffer,
    clip: Rect,
    pos: (i32, i32),
    size: (i32, i32),
    zoom: ZoomLevel,
    placed: &PlacedRoom,
    room_tmpl: Option<&oxide_core::templates::RoomTemplate>,
    room_name: &str,
    state: (bool, bool, bool), // (is_selected, is_hovered, is_unsaved)
) {
    let (x, y) = pos;
    let (w, h) = size;
    let (is_selected, is_hovered, is_unsaved) = state;

    let label = if room_name.trim().is_empty() {
        placed.room_id.as_str()
    } else {
        room_name
    };

    // 25% Zoom: Expressive 3x1 Unicode tiles with full background highlight on select/hover
    if zoom == ZoomLevel::Pct25 {
        let ch = if placed.has_broken_exit {
            '!'
        } else if placed.is_spawn {
            '★'
        } else if placed.has_up && placed.has_down {
            '◆'
        } else if placed.has_up {
            '▲'
        } else if placed.has_down {
            '▼'
        } else if placed.has_portal {
            '◇'
        } else if placed.is_orphan {
            '◌'
        } else {
            '▣'
        };
        let style = if is_selected && is_unsaved {
            Style::default()
                .fg(theme::FG_ON_ACCENT)
                .bg(theme::WARNING)
                .add_modifier(Modifier::BOLD)
        } else if is_selected {
            Style::default()
                .fg(theme::FG_ON_ACCENT)
                .bg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else if is_unsaved {
            let s = Style::default()
                .fg(theme::WARNING)
                .add_modifier(Modifier::BOLD);
            if is_hovered { s.bg(theme::BG_DARK) } else { s }
        } else if is_hovered {
            Style::default()
                .fg(theme::FG)
                .bg(theme::BG_DARK)
                .add_modifier(Modifier::BOLD)
        } else if placed.has_broken_exit {
            Style::default().fg(theme::DANGER)
        } else if placed.is_spawn {
            Style::default()
                .fg(theme::POSITIVE)
                .add_modifier(Modifier::BOLD)
        } else if placed.is_orphan {
            Style::default().fg(theme::WARNING)
        } else if placed.has_up || placed.has_down || placed.has_portal {
            Style::default().fg(theme::PRIMARY)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        set_str_safe(buf, clip, x, y, &format!(" {ch} "), style);
        return;
    }

    // Full-tile backgrounds ONLY on selected or hovered rooms; transparent when idle.
    let tile_bg = if is_selected {
        Some(theme::SURFACE)
    } else if is_hovered {
        Some(theme::BG_DARK)
    } else {
        None
    };

    let mut border_style = if is_selected && is_unsaved {
        Style::default()
            .fg(theme::WARNING)
            .add_modifier(Modifier::BOLD)
    } else if is_selected {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else if is_unsaved {
        Style::default().fg(theme::WARNING)
    } else if placed.has_broken_exit {
        Style::default().fg(theme::DANGER)
    } else if placed.is_orphan {
        Style::default().fg(theme::WARNING)
    } else if is_hovered {
        Style::default().fg(theme::FG_BRIGHT)
    } else {
        Style::default().fg(theme::BORDER)
    };
    if let Some(bg) = tile_bg {
        border_style = border_style.bg(bg);
    }

    let mut inner_style = if is_selected {
        Style::default().fg(theme::FG).add_modifier(Modifier::BOLD)
    } else if placed.has_broken_exit {
        Style::default().fg(theme::DANGER)
    } else {
        Style::default().fg(theme::FG_BRIGHT)
    };
    if let Some(bg) = tile_bg {
        inner_style = inner_style.bg(bg);
    }

    let (tl, tr, bl, br, h_ch, v_ch) = if is_selected {
        ('┏', '┓', '┗', '┛', '━', '┃')
    } else {
        ('╭', '╮', '╰', '╯', '─', '│')
    };

    set_char_safe(buf, clip, x, y, tl, border_style);
    set_char_safe(buf, clip, x + w - 1, y, tr, border_style);
    set_char_safe(buf, clip, x, y + h - 1, bl, border_style);
    set_char_safe(buf, clip, x + w - 1, y + h - 1, br, border_style);

    for dx in 1..w - 1 {
        set_char_safe(buf, clip, x + dx, y, h_ch, border_style);
        set_char_safe(buf, clip, x + dx, y + h - 1, h_ch, border_style);
    }
    for dy in 1..h - 1 {
        set_char_safe(buf, clip, x, y + dy, v_ch, border_style);
        set_char_safe(buf, clip, x + w - 1, y + dy, v_ch, border_style);
        for dx in 1..w - 1 {
            set_char_safe(buf, clip, x + dx, y + dy, ' ', inner_style);
        }
    }

    match zoom {
        ZoomLevel::Pct25 => {}
        ZoomLevel::Pct100 => {
            let glyphs = status_glyphs(placed);
            let glyph_len = glyphs.chars().count() as i32;
            let text_max = (w - 2 - if glyph_len > 0 { glyph_len + 1 } else { 0 }).max(1) as usize;
            let clipped = truncate_chars(label, text_max);
            set_str_safe(buf, clip, x + 1, y + 1, &clipped, inner_style);
            if glyph_len > 0 {
                let gx = x + w - 1 - glyph_len;
                let mut g_style = Style::default().fg(if placed.has_broken_exit {
                    theme::DANGER
                } else {
                    theme::PRIMARY
                });
                if let Some(bg) = tile_bg {
                    g_style = g_style.bg(bg);
                }
                set_str_safe(buf, clip, gx, y + 1, &glyphs, g_style);
            }
        }
        ZoomLevel::Pct150 => {
            let text_max = (w - 2).max(1) as usize;

            // Line 1: Room Name (bold) + right-aligned spawn/broken badges
            let mut top_badges = String::new();
            if placed.is_spawn {
                top_badges.push('★');
            }
            if placed.has_broken_exit {
                top_badges.push('!');
            }
            let badge_len = top_badges.chars().count() as i32;
            let name_max = (w - 2 - if badge_len > 0 { badge_len + 1 } else { 0 }).max(1) as usize;
            let line1 = truncate_chars(label, name_max);
            set_str_safe(buf, clip, x + 1, y + 1, &line1, inner_style);
            if badge_len > 0 {
                let bx = x + w - 1 - badge_len;
                let mut b_style = Style::default().fg(if placed.has_broken_exit {
                    theme::DANGER
                } else {
                    theme::POSITIVE
                });
                if let Some(bg) = tile_bg {
                    b_style = b_style.bg(bg);
                }
                set_str_safe(buf, clip, bx, y + 1, &top_badges, b_style);
            }

            let mut meta_style = Style::default().fg(theme::FG_MUTED);
            if let Some(bg) = tile_bg {
                meta_style = meta_style.bg(bg);
            }

            // Line 2: Flags / portal / script summary, or description excerpt
            let mut detail_parts: Vec<String> = Vec::new();
            if let Some(r) = room_tmpl {
                if !r.flags.is_empty() {
                    detail_parts.push(r.flags.join(" · "));
                }
                if !r.portals.is_empty() {
                    let kws: Vec<&str> = r.portals.iter().map(|p| p.keyword.as_str()).collect();
                    detail_parts.push(format!("◇ {}", kws.join(", ")));
                }
                if r.script.is_some() {
                    detail_parts.push("⚙ script".to_string());
                }
                if detail_parts.is_empty() && !r.description.trim().is_empty() {
                    detail_parts.push(strip_color_tags(&r.description));
                }
            }
            if !detail_parts.is_empty() {
                let line2 = truncate_chars(&detail_parts.join(" · "), text_max);
                set_str_safe(buf, clip, x + 1, y + 2, &line2, meta_style);
            }

            // Line 3: Spawn summary (left) + vertical/portal glyphs (right)
            let spawn_summary = match (placed.mob_count, placed.item_count) {
                (0, 0) => "No spawns".to_string(),
                (m, 0) => format!("{m} {}", if m == 1 { "mob" } else { "mobs" }),
                (0, i) => format!("{i} {}", if i == 1 { "item" } else { "items" }),
                (m, i) => format!("{m}m · {i}i"),
            };
            let glyphs = status_glyphs(placed);
            let g_len = glyphs.chars().count() as i32;
            let sum_max = (w - 2 - if g_len > 0 { g_len + 1 } else { 0 }).max(1) as usize;
            set_str_safe(
                buf,
                clip,
                x + 1,
                y + 3,
                &truncate_chars(&spawn_summary, sum_max),
                meta_style,
            );
            if g_len > 0 {
                let gx = x + w - 1 - g_len;
                let mut g_style = Style::default().fg(if placed.has_broken_exit {
                    theme::DANGER
                } else {
                    theme::PRIMARY
                });
                if let Some(bg) = tile_bg {
                    g_style = g_style.bg(bg);
                }
                set_str_safe(buf, clip, gx, y + 3, &glyphs, g_style);
            }
        }
    }
}

fn status_glyphs(placed: &PlacedRoom) -> String {
    let mut s = String::new();
    if placed.has_up && placed.has_down {
        s.push('◆');
    } else if placed.has_up {
        s.push('▲');
    } else if placed.has_down {
        s.push('▼');
    }
    if placed.has_portal {
        s.push('◇');
    }
    if placed.has_broken_exit {
        s.push('!');
    }
    s
}

fn render_quick_jump(
    qj: &mut super::QuickJumpModal,
    area: Rect,
    buf: &mut Buffer,
    mouse_pos: Option<(u16, u16)>,
    hit_rows: &mut Vec<(usize, Rect)>,
) {
    let layout = qj.modal.render_shell(area, buf, mouse_pos, 64, 18);
    let content = layout.content_area;
    if content.width < 8 || content.height < 3 {
        return;
    }

    let input_rect = Rect::new(content.x, content.y, content.width, 1);
    qj.input.render(
        buf,
        input_rect,
        true,
        theme::edit_cell(),
        Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
    );

    let list_y = content.y + 2;
    let list_h = content.height.saturating_sub(2) as usize;
    if list_h == 0 {
        return;
    }

    if qj.filtered.is_empty() {
        buf.set_stringn(
            content.x,
            list_y,
            "No matching rooms",
            content.width as usize,
            Style::default().fg(theme::FG_MUTED).bg(theme::BG),
        );
        return;
    }

    if qj.selected < qj.scroll {
        qj.scroll = qj.selected;
    } else if qj.selected >= qj.scroll + list_h {
        qj.scroll = qj.selected + 1 - list_h;
    }

    let row_w = content.width;
    for (vis_idx, &item_idx) in qj.filtered.iter().skip(qj.scroll).take(list_h).enumerate() {
        let f_idx = qj.scroll + vis_idx;
        let sy = list_y + vis_idx as u16;
        let row_rect = Rect::new(content.x, sy, row_w, 1);
        hit_rows.push((f_idx, row_rect));

        let is_sel = f_idx == qj.selected;
        let is_hov = is_hovered(row_rect, mouse_pos);
        let style = if is_sel {
            theme::selected_row()
        } else if is_hov {
            Style::default().fg(theme::FG).bg(theme::HOVER)
        } else {
            Style::default().fg(theme::FG_BRIGHT).bg(theme::BG)
        };
        for cx in row_rect.x..row_rect.x + row_rect.width {
            if let Some(cell) = buf.cell_mut((cx, sy)) {
                cell.set_char(' ');
                cell.set_style(style);
            }
        }
        let (area_id, room_id, room_name) = &qj.items[item_idx];
        let label = format!("{room_name}  ({area_id}:{room_id})");
        buf.set_stringn(row_rect.x, sy, &label, row_w as usize, style);
    }
}

fn render_help_modal(
    help: &mut crate::components::Modal,
    area: Rect,
    buf: &mut Buffer,
    mouse_pos: Option<(u16, u16)>,
) {
    let lines = [
        (
            "Arrows / hjkl / yubn",
            "Move along exits (cardinal + diagonal)",
        ),
        (
            "Shift+Arrows / Drag / Wheel",
            "Pan map camera (vertical & horizontal)",
        ),
        ("c", "Center camera on selected room"),
        ("+ / - / 0", "Zoom (25% / 100% / 150%, 0 resets)"),
        (
            "[ / ]  (or < / >)  /  \\",
            "Step Z-index down / up  /  Reset Z to 0",
        ),
        (
            "Enter / Double-Click",
            "Open selected room in Entities Editor",
        ),
        (
            "d  /  Click + stub",
            "Open Dig Room modal (8-way + up/down)",
        ),
        (
            "D (Shift+D)",
            "Quick-Dig chord (pick direction key or + stub)",
        ),
        ("L", "Link exit to an existing room (door/distance)"),
        ("p / P", "Follow portal / Add new portal"),
        (
            "+ / - / Del (in Inspector)",
            "Adjust exit distance / Unlink exit or portal",
        ),
        ("/  /  a", "Fuzzy Quick-Jump / Area Picker"),
        ("i  /  Tab", "Toggle Room Inspector / Switch pane focus"),
    ];
    let layout = help.render_shell(area, buf, mouse_pos, 72, (lines.len() as u16) + 7);
    let ca = layout.content_area;
    for (i, (k, desc)) in lines.iter().enumerate() {
        if i as u16 >= ca.height {
            break;
        }
        let y = ca.y + i as u16;
        let kw = 28usize.min(ca.width as usize / 2);
        buf.set_stringn(
            ca.x,
            y,
            k,
            kw,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        let desc_x = ca.x + kw as u16 + 1;
        let desc_w = ca.width.saturating_sub(kw as u16 + 1) as usize;
        buf.set_stringn(desc_x, y, desc, desc_w, theme::text());
    }
}

fn render_modal_error(modal_area: Option<Rect>, buf: &mut Buffer, err: &str) {
    let Some(ma) = modal_area else {
        return;
    };
    if ma.width < 10 || ma.height < 5 {
        return;
    }
    let y = ma.y + ma.height - 2;
    let x = ma.x + 2;
    let max_w = ma.width.saturating_sub(24) as usize;
    if max_w > 4 {
        let msg = format!("⚠ {err}");
        buf.set_stringn(
            x,
            y,
            &msg,
            max_w,
            Style::default()
                .fg(theme::DANGER)
                .bg(theme::BG)
                .add_modifier(Modifier::BOLD),
        );
    }
}

fn record_diag(
    cells: &mut std::collections::HashMap<(i32, i32), (char, Style)>,
    pos: (i32, i32),
    ch: char,
    style: Style,
) {
    cells
        .entry(pos)
        .and_modify(|(existing, _)| {
            if (*existing == '╱' && ch == '╲') || (*existing == '╲' && ch == '╱') {
                *existing = '╳';
            } else {
                *existing = ch;
            }
        })
        .or_insert((ch, style));
}

fn visible_node_rect(clip: Rect, x: i32, y: i32, w: i32, h: i32) -> Option<Rect> {
    let x0 = x.max(clip.x as i32);
    let y0 = y.max(clip.y as i32);
    let x1 = (x + w).min((clip.x + clip.width) as i32);
    let y1 = (y + h).min((clip.y + clip.height) as i32);
    if x1 > x0 && y1 > y0 {
        Some(Rect::new(
            x0 as u16,
            y0 as u16,
            (x1 - x0) as u16,
            (y1 - y0) as u16,
        ))
    } else {
        None
    }
}

fn is_hovered(rect: Rect, mouse_pos: Option<(u16, u16)>) -> bool {
    mouse_pos.is_some_and(|(c, r)| {
        c >= rect.x && c < rect.x + rect.width && r >= rect.y && r < rect.y + rect.height
    })
}

fn set_char_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, ch: char, style: Style) {
    if x >= area.x as i32
        && x < (area.x + area.width) as i32
        && y >= area.y as i32
        && y < (area.y + area.height) as i32
        && let Some(cell) = buf.cell_mut((x as u16, y as u16))
    {
        cell.set_char(ch);
        cell.set_style(style);
    }
}

fn set_str_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, s: &str, style: Style) {
    for (i, ch) in s.chars().enumerate() {
        set_char_safe(buf, area, x + i as i32, y, ch, style);
    }
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars == 1 {
        "…".to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

pub(super) fn strip_color_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        if ch == '{' {
            in_tag = true;
        } else if ch == '}' && in_tag {
            in_tag = false;
        } else if !in_tag {
            if ch == '\n' || ch == '\r' {
                out.push(' ');
            } else {
                out.push(ch);
            }
        }
    }
    out.split_whitespace().collect::<Vec<&str>>().join(" ")
}

fn wrap_text(text: &str, max_w: usize) -> Vec<String> {
    let max_w = max_w.max(1);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let w_len = word.chars().count();
        let cur_len = cur.chars().count();
        if !cur.is_empty() && cur_len + 1 + w_len > max_w {
            lines.push(cur);
            cur = String::new();
        }
        if cur.is_empty() {
            if w_len > max_w {
                lines.push(truncate_chars(word, max_w));
            } else {
                cur.push_str(word);
            }
        } else {
            cur.push(' ');
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}
