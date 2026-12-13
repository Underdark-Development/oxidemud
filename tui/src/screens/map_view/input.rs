//! Keyboard and left-click/drag/scroll mouse handling for `Map View`.

use std::time::{Duration, Instant};

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};

use crate::components::{Button, DropdownAction, DropdownList, Modal, ModalKeyAction, TextInput};
use crate::screens::{has_action_modifier, ScreenAction};
use crate::theme::{ButtonVariant, DialogTone};

use super::layout::{normalize_dir, reverse_dir, split_room_ref};
use super::{
    AreaPickerState, DragPanState, InspectorAction, InspectorEntry, MapPane, MapViewScreen,
    QuickJumpModal, ZoomLevel,
};

impl MapViewScreen {
    pub(super) fn toggle_help_modal(&mut self) {
        if self.help_modal.is_some() {
            self.help_modal = None;
        } else {
            self.help_modal = Some(
                Modal::new("Map View Help")
                    .with_tone(DialogTone::Info)
                    .with_buttons(vec![Button::new("Close", ButtonVariant::Neutral)])
                    .with_size(64, 78, 16, 24),
            );
        }
    }

    pub(super) fn handle_key_impl(&mut self, key: KeyEvent) -> bool {
        // 1. Strict modal overlay capture
        if let Some(ref mut help) = self.help_modal {
            if matches!(key.code, KeyCode::Char('?')) && !has_action_modifier(&key) {
                self.help_modal = None;
                return true;
            }
            match help.handle_button_key(key) {
                ModalKeyAction::Dismiss | ModalKeyAction::ButtonClicked(_) => {
                    self.help_modal = None;
                }
                ModalKeyAction::Handled | ModalKeyAction::Ignored => {}
            }
            return true;
        }

        if let Some(ref mut unlink) = self.unlink_dialog {
            if let Some(choice) = unlink.dialog.handle_key(key) {
                if choice == 1 {
                    self.confirm_unlink_dialog();
                } else {
                    self.unlink_dialog = None;
                }
            }
            return true;
        }

        if let Some(ref mut dig) = self.dig_modal {
            if let Some(confirmed) = dig.modal.handle_key(key) {
                if confirmed {
                    self.submit_dig_modal();
                } else {
                    self.dig_modal = None;
                }
            }
            return true;
        }

        if let Some(ref mut link) = self.link_modal {
            if let Some(confirmed) = link.modal.handle_key(key) {
                if confirmed {
                    self.submit_link_modal();
                } else {
                    self.link_modal = None;
                }
            }
            return true;
        }

        if let Some(ref mut portal) = self.portal_modal {
            if let Some(confirmed) = portal.modal.handle_key(key) {
                if confirmed {
                    self.submit_portal_modal();
                } else {
                    self.portal_modal = None;
                }
            }
            return true;
        }

        if self.quick_jump.is_some() {
            return self.handle_quick_jump_key(key);
        }

        if self.area_picker.is_some() {
            return self.handle_area_picker_key(key);
        }

        // 2. Quick-Dig directional chord mode
        if self.quick_dig_active {
            return self.handle_quick_dig_key(key);
        }

        // 3. Global Map View shortcuts
        if !has_action_modifier(&key) {
            match key.code {
                KeyCode::Tab | KeyCode::BackTab => {
                    if self.show_inspector && self.hit_rects.inspector_area.is_some() {
                        self.focus_pane = match self.focus_pane {
                            MapPane::Canvas => MapPane::Inspector,
                            MapPane::Inspector => MapPane::Canvas,
                        };
                    }
                    return true;
                }
                KeyCode::Char('0') => {
                    self.zoom = ZoomLevel::Pct100;
                    return true;
                }
                KeyCode::Char('[') | KeyCode::Char('<') | KeyCode::PageDown => {
                    self.step_floor(-1, true);
                    return true;
                }
                KeyCode::Char(']') | KeyCode::Char('>') | KeyCode::PageUp => {
                    self.step_floor(1, true);
                    return true;
                }
                KeyCode::Char('\\') => {
                    self.jump_to_floor(0);
                    return true;
                }
                KeyCode::Char('c') => {
                    self.center_on_selected();
                    return true;
                }
                KeyCode::Char('d') => {
                    self.open_dig_modal(None);
                    return true;
                }
                KeyCode::Char('D') => {
                    if self.selected_room.is_some() {
                        self.quick_dig_active = true;
                    }
                    return true;
                }
                KeyCode::Char('L') => {
                    self.open_link_modal();
                    return true;
                }
                KeyCode::Char('p') => {
                    self.follow_portal_shortcut();
                    return true;
                }
                KeyCode::Char('P') => {
                    self.open_portal_modal();
                    return true;
                }
                KeyCode::Char('/') => {
                    self.open_quick_jump();
                    return true;
                }
                KeyCode::Char('a') => {
                    self.open_area_picker();
                    return true;
                }
                KeyCode::Char('i') => {
                    self.show_inspector = !self.show_inspector;
                    if !self.show_inspector {
                        self.focus_pane = MapPane::Canvas;
                    }
                    return true;
                }
                KeyCode::Char('?') => {
                    self.toggle_help_modal();
                    return true;
                }
                _ => {}
            }
        }

        // 4. Pane-specific keys
        match self.focus_pane {
            MapPane::Inspector if self.show_inspector => self.handle_inspector_key(key),
            _ => self.handle_canvas_key(key),
        }
    }

    fn handle_canvas_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers == KeyModifiers::SHIFT {
            match key.code {
                KeyCode::Up => {
                    self.pan_camera(0, -2);
                    return true;
                }
                KeyCode::Down => {
                    self.pan_camera(0, 2);
                    return true;
                }
                KeyCode::Left => {
                    self.pan_camera(-4, 0);
                    return true;
                }
                KeyCode::Right => {
                    self.pan_camera(4, 0);
                    return true;
                }
                _ => {}
            }
        }

        if has_action_modifier(&key) {
            return false;
        }

        match key.code {
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.zoom = self.zoom.zoom_in();
                true
            }
            KeyCode::Char('-') => {
                self.zoom = self.zoom.zoom_out();
                true
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('8') => {
                self.move_selection_dir("north");
                true
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('2') => {
                self.move_selection_dir("south");
                true
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('4') => {
                self.move_selection_dir("west");
                true
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('6') => {
                self.move_selection_dir("east");
                true
            }
            KeyCode::Char('y') | KeyCode::Char('7') => {
                self.move_selection_dir("northwest");
                true
            }
            KeyCode::Char('u') | KeyCode::Char('9') => {
                self.move_selection_dir("northeast");
                true
            }
            KeyCode::Char('b') | KeyCode::Char('1') => {
                self.move_selection_dir("southwest");
                true
            }
            KeyCode::Char('n') | KeyCode::Char('3') => {
                self.move_selection_dir("southeast");
                true
            }
            KeyCode::Enter => {
                self.inspect_selected_in_entities_editor();
                true
            }
            _ => false,
        }
    }

    fn handle_inspector_key(&mut self, key: KeyEvent) -> bool {
        if has_action_modifier(&key) {
            return false;
        }
        let entries = self.inspector_entries();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.inspector_index = self.inspector_index.saturating_sub(1);
                true
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !entries.is_empty() {
                    self.inspector_index = (self.inspector_index + 1).min(entries.len() - 1);
                }
                true
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.adjust_selected_exit_distance(1);
                true
            }
            KeyCode::Char('-') => {
                self.adjust_selected_exit_distance(-1);
                true
            }
            KeyCode::Enter => {
                if let Some(entry) = entries.get(self.inspector_index).cloned() {
                    self.activate_inspector_entry(&entry);
                }
                true
            }
            KeyCode::Delete | KeyCode::Backspace => {
                self.open_unlink_dialog_for_selected_entry();
                true
            }
            _ => false,
        }
    }

    fn handle_quick_dig_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            self.quick_dig_active = false;
            return true;
        }
        if has_action_modifier(&key) {
            return true;
        }
        let dir = match key.code {
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('8') => Some("north"),
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('2') => Some("south"),
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('4') => Some("west"),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('6') => Some("east"),
            KeyCode::Char('y') | KeyCode::Char('7') => Some("northwest"),
            KeyCode::Char('u') | KeyCode::Char('9') => Some("northeast"),
            KeyCode::Char('b') | KeyCode::Char('1') => Some("southwest"),
            KeyCode::Char('n') | KeyCode::Char('3') => Some("southeast"),
            KeyCode::Char(']') | KeyCode::Char('>') => Some("up"),
            KeyCode::Char('[') | KeyCode::Char('<') => Some("down"),
            _ => None,
        };
        if let Some(d) = dir {
            self.quick_dig_active = false;
            if let Err(err) = self.execute_quick_dig(d) {
                self.set_notice(err);
            }
        }
        true
    }

    fn handle_quick_jump_key(&mut self, key: KeyEvent) -> bool {
        let Some(ref mut qj) = self.quick_jump else {
            return false;
        };
        match key.code {
            KeyCode::Esc => {
                self.quick_jump = None;
                true
            }
            KeyCode::Up => {
                qj.selected = qj.selected.saturating_sub(1);
                true
            }
            KeyCode::Down => {
                if !qj.filtered.is_empty() {
                    qj.selected = (qj.selected + 1).min(qj.filtered.len() - 1);
                }
                true
            }
            KeyCode::Enter => {
                if let Some(&item_idx) = qj.filtered.get(qj.selected) {
                    let (area_id, room_id, _) = qj.items[item_idx].clone();
                    self.quick_jump = None;
                    self.focus_room(&format!("{area_id}:{room_id}"));
                } else {
                    self.quick_jump = None;
                }
                true
            }
            _ => {
                if qj.input.handle_key(key) {
                    refilter_quick_jump(qj);
                }
                true
            }
        }
    }

    fn handle_area_picker_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Char('a') && !has_action_modifier(&key) {
            self.area_picker = None;
            return true;
        }
        let Some(mut picker) = self.area_picker.take() else {
            return false;
        };
        match picker.dropdown.handle_key(key) {
            DropdownAction::Selected(idx) => {
                if let Some(area_id) = picker.area_ids.get(idx).cloned() {
                    self.switch_area(&area_id);
                }
            }
            DropdownAction::Dismiss => {}
            DropdownAction::Handled => {
                self.area_picker = Some(picker);
            }
        }
        true
    }

    pub(super) fn handle_mouse_impl(&mut self, mouse: MouseEvent, _area: Rect) {
        // Explicitly ignore right-click (terminals often hijack it).
        if matches!(
            mouse.kind,
            MouseEventKind::Down(MouseButton::Right)
                | MouseEventKind::Up(MouseButton::Right)
                | MouseEventKind::Drag(MouseButton::Right)
        ) {
            return;
        }

        // 1. Strict modal capture
        if let Some(ref mut help) = self.help_modal {
            if help.handle_mouse_click(mouse).is_some() {
                self.help_modal = None;
            }
            return;
        }
        if let Some(ref mut unlink) = self.unlink_dialog {
            if let Some(choice) = unlink.dialog.handle_mouse(mouse) {
                if choice == 1 {
                    self.confirm_unlink_dialog();
                } else {
                    self.unlink_dialog = None;
                }
            }
            return;
        }
        if let Some(ref mut dig) = self.dig_modal {
            if let Some(confirmed) = dig.modal.handle_mouse(mouse) {
                if confirmed {
                    self.submit_dig_modal();
                } else {
                    self.dig_modal = None;
                }
            }
            return;
        }
        if let Some(ref mut link) = self.link_modal {
            if let Some(confirmed) = link.modal.handle_mouse(mouse) {
                if confirmed {
                    self.submit_link_modal();
                } else {
                    self.link_modal = None;
                }
            }
            return;
        }
        if let Some(ref mut portal) = self.portal_modal {
            if let Some(confirmed) = portal.modal.handle_mouse(mouse) {
                if confirmed {
                    self.submit_portal_modal();
                } else {
                    self.portal_modal = None;
                }
            }
            return;
        }
        if let Some(ref mut qj) = self.quick_jump {
            if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                for &(f_idx, rect) in &self.hit_rects.quick_jump_rows {
                    if point_in_rect(mouse.column, mouse.row, rect) {
                        if let Some(&item_idx) = qj.filtered.get(f_idx) {
                            let (area_id, room_id, _) = qj.items[item_idx].clone();
                            self.quick_jump = None;
                            self.focus_room(&format!("{area_id}:{room_id}"));
                        }
                        return;
                    }
                }
            }
            return;
        }
        if let Some(mut picker) = self.area_picker.take() {
            match picker.dropdown.handle_mouse(mouse) {
                DropdownAction::Selected(idx) => {
                    if let Some(area_id) = picker.area_ids.get(idx).cloned() {
                        self.switch_area(&area_id);
                    }
                }
                DropdownAction::Dismiss => {}
                DropdownAction::Handled => {
                    self.area_picker = Some(picker);
                }
            }
            return;
        }

        // 2. Normal canvas / toolbar / inspector mouse interactions
        let col = mouse.column;
        let row = mouse.row;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // Toolbar chips & steppers
                if self
                    .hit_rects
                    .area_chip
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.open_area_picker();
                    return;
                }
                if self
                    .hit_rects
                    .z_dec
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.step_floor(-1, false);
                    return;
                }
                if self
                    .hit_rects
                    .z_reset
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.jump_to_floor(0);
                    return;
                }
                if self
                    .hit_rects
                    .z_inc
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.step_floor(1, false);
                    return;
                }
                if self
                    .hit_rects
                    .zoom_out
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.zoom = self.zoom.zoom_out();
                    return;
                }
                if self
                    .hit_rects
                    .zoom_reset
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.zoom = ZoomLevel::Pct100;
                    return;
                }
                if self
                    .hit_rects
                    .zoom_in
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.zoom = self.zoom.zoom_in();
                    return;
                }
                if self
                    .hit_rects
                    .jump_chip
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.open_quick_jump();
                    return;
                }
                if self
                    .hit_rects
                    .info_chip
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.show_inspector = !self.show_inspector;
                    if !self.show_inspector {
                        self.focus_pane = MapPane::Canvas;
                    }
                    return;
                }

                // Inspector Z-index buttons, action buttons & rows
                if self
                    .hit_rects
                    .inspector_area
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.focus_pane = MapPane::Inspector;
                    if self
                        .hit_rects
                        .inspector_z_dec
                        .is_some_and(|r| point_in_rect(col, row, r))
                    {
                        self.adjust_selected_room_z(-1);
                        return;
                    }
                    if self
                        .hit_rects
                        .inspector_z_inc
                        .is_some_and(|r| point_in_rect(col, row, r))
                    {
                        self.adjust_selected_room_z(1);
                        return;
                    }
                    for &(act, rect) in &self.hit_rects.inspector_buttons.clone() {
                        if point_in_rect(col, row, rect) {
                            match act {
                                InspectorAction::Edit => self.inspect_selected_in_entities_editor(),
                                InspectorAction::Dig => self.open_dig_modal(None),
                                InspectorAction::Link => self.open_link_modal(),
                                InspectorAction::Portal => self.open_portal_modal(),
                            }
                            return;
                        }
                    }
                    for &(idx, rect) in &self.hit_rects.inspector_rows.clone() {
                        if point_in_rect(col, row, rect) {
                            let same_row = self.inspector_index == idx;
                            self.inspector_index = idx;
                            if same_row {
                                if let Some(entry) = self.inspector_entries().get(idx).cloned() {
                                    self.activate_inspector_entry(&entry);
                                }
                            }
                            return;
                        }
                    }
                    return;
                }

                // Canvas: jump stubs, dig stubs, rooms, or start pan drag
                if self
                    .hit_rects
                    .canvas_area
                    .is_some_and(|r| point_in_rect(col, row, r))
                {
                    self.focus_pane = MapPane::Canvas;

                    for ((ta, tr), rect) in self.hit_rects.jump_stubs.clone() {
                        if point_in_rect(col, row, rect) {
                            self.focus_room(&format!("{ta}:{tr}"));
                            return;
                        }
                    }

                    for (dir, rect) in self.hit_rects.dig_stubs.clone() {
                        if point_in_rect(col, row, rect) {
                            if self.quick_dig_active {
                                self.quick_dig_active = false;
                                if let Err(err) = self.execute_quick_dig(&dir) {
                                    self.set_notice(err);
                                }
                            } else {
                                self.open_dig_modal(Some(&dir));
                            }
                            return;
                        }
                    }

                    for (room_id, rect) in self.hit_rects.room_rects.clone() {
                        if point_in_rect(col, row, rect) {
                            self.quick_dig_active = false;
                            let now = Instant::now();
                            let is_dbl = self.last_click.as_ref().is_some_and(|(last_id, ts)| {
                                last_id == &room_id
                                    && now.duration_since(*ts) < Duration::from_millis(500)
                            });
                            self.last_click = Some((room_id.clone(), now));
                            if let Some(placed) =
                                self.layout.as_ref().and_then(|l| l.rooms.get(&room_id))
                            {
                                self.last_xy = (placed.coord.0, placed.coord.1);
                            }
                            self.selected_room = Some((self.active_area.clone(), room_id));
                            self.inspector_index = 0;
                            if is_dbl {
                                self.inspect_selected_in_entities_editor();
                            }
                            return;
                        }
                    }

                    self.drag_pan = Some(DragPanState {
                        last_col: col,
                        last_row: row,
                        moved: false,
                    });
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(ref mut drag) = self.drag_pan {
                    let dx = drag.last_col as i32 - col as i32;
                    let dy = drag.last_row as i32 - row as i32;
                    if dx != 0 || dy != 0 {
                        drag.moved = true;
                        drag.last_col = col;
                        drag.last_row = row;
                        self.pan_camera(dx, dy);
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.drag_pan = None;
            }
            MouseEventKind::ScrollUp
                if self
                    .hit_rects
                    .canvas_area
                    .is_some_and(|r| point_in_rect(col, row, r)) =>
            {
                if mouse.modifiers.contains(KeyModifiers::SHIFT) {
                    self.pan_camera(-4, 0);
                } else {
                    self.pan_camera(0, -2);
                }
            }
            MouseEventKind::ScrollDown
                if self
                    .hit_rects
                    .canvas_area
                    .is_some_and(|r| point_in_rect(col, row, r)) =>
            {
                if mouse.modifiers.contains(KeyModifiers::SHIFT) {
                    self.pan_camera(4, 0);
                } else {
                    self.pan_camera(0, 2);
                }
            }
            MouseEventKind::ScrollLeft
                if self
                    .hit_rects
                    .canvas_area
                    .is_some_and(|r| point_in_rect(col, row, r)) =>
            {
                self.pan_camera(-4, 0);
            }
            MouseEventKind::ScrollRight
                if self
                    .hit_rects
                    .canvas_area
                    .is_some_and(|r| point_in_rect(col, row, r)) =>
            {
                self.pan_camera(4, 0);
            }
            _ => {}
        }
    }

    fn pan_camera(&mut self, dx: i32, dy: i32) {
        self.camera_pan.0 = (self.camera_pan.0 + dx).clamp(-400, 400);
        self.camera_pan.1 = (self.camera_pan.1 + dy).clamp(-200, 200);
        self.camera_detached = self.camera_pan != (0, 0);
    }

    /// Strictly follows available exits in `dir` (including reverse traversal of one-way exits).
    pub(super) fn move_selection_dir(&mut self, dir: &str) {
        let Some((area_id, room_id)) = self.selected_room.clone() else {
            return;
        };

        // 1. Outgoing exit in `dir` from selected room
        if let Some(room) = self
            .registry
            .areas
            .get(&area_id)
            .and_then(|a| a.rooms.get(&room_id))
        {
            for (raw_dir, exit_tpl) in &room.exits {
                if normalize_dir(raw_dir) == dir {
                    let (ta, tr) = split_room_ref(exit_tpl.dest(), &area_id);
                    if self
                        .registry
                        .areas
                        .get(&ta)
                        .and_then(|a| a.rooms.get(&tr))
                        .is_some()
                    {
                        self.focus_room(&format!("{ta}:{tr}"));
                        return;
                    }
                }
            }
        }

        // 2. Incoming one-way exit in `reverse_dir(dir)` pointing to this room
        let rev = reverse_dir(dir);
        let mut area_ids = self.sorted_area_ids();
        // Prefer staying in active_area first
        area_ids.sort_by_key(|a| (a != &area_id, a.clone()));

        for cand_area_id in area_ids {
            let Some(cand_area) = self.registry.areas.get(&cand_area_id) else {
                continue;
            };
            let mut rids: Vec<&String> = cand_area.rooms.keys().collect();
            rids.sort();
            for cand_room_id in rids {
                let Some(cand_room) = cand_area.rooms.get(cand_room_id) else {
                    continue;
                };
                for (raw_dir, exit_tpl) in &cand_room.exits {
                    if normalize_dir(raw_dir) == rev {
                        let (dest_a, dest_r) = split_room_ref(exit_tpl.dest(), &cand_area_id);
                        if dest_a == area_id && dest_r == room_id {
                            self.focus_room(&format!("{cand_area_id}:{cand_room_id}"));
                            return;
                        }
                    }
                }
            }
        }
    }

    pub(super) fn step_floor(&mut self, delta: i32, follow_exits: bool) {
        let next_z = (self.active_z + delta).clamp(-99, 99);
        let target_dir = if delta > 0 { "up" } else { "down" };

        // Follow an explicit up/down exit ONLY if `follow_exits` is true, selected_room is
        // currently on active_z, and its destination is in the matching direction (or in another area).
        if follow_exits {
            if let Some((ref area_id, ref room_id)) = self.selected_room.clone() {
                let selected_on_active_z = self
                    .layout
                    .as_ref()
                    .and_then(|l| l.rooms.get(room_id))
                    .is_some_and(|p| p.coord.2 == self.active_z);
                if selected_on_active_z {
                    if let Some(room) = self
                        .registry
                        .areas
                        .get(area_id)
                        .and_then(|a| a.rooms.get(room_id))
                    {
                        for (raw_dir, exit_tpl) in &room.exits {
                            if normalize_dir(raw_dir) == target_dir {
                                let (ta, tr) = split_room_ref(exit_tpl.dest(), area_id);
                                let dest_exists = self
                                    .registry
                                    .areas
                                    .get(&ta)
                                    .and_then(|a| a.rooms.get(&tr))
                                    .is_some();
                                let matches_dir = ta != *area_id
                                    || self
                                        .layout
                                        .as_ref()
                                        .and_then(|l| l.rooms.get(&tr))
                                        .is_some_and(|p| {
                                            (delta < 0 && p.coord.2 < self.active_z)
                                                || (delta > 0 && p.coord.2 > self.active_z)
                                        });
                                if dest_exists && matches_dir {
                                    self.focus_room(&format!("{ta}:{tr}"));
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }

        self.jump_to_floor(next_z);
    }

    pub(super) fn jump_to_floor(&mut self, z: i32) {
        if let Some(ref layout) = self.layout {
            if let Some((_, ref rid)) = self.selected_room {
                if let Some(placed) = layout.rooms.get(rid) {
                    self.last_xy = (placed.coord.0, placed.coord.1);
                }
            }
        }

        self.active_z = z.clamp(-99, 99);
        if let Some(ref layout) = self.layout {
            let on_floor = layout.rooms_on_floor(self.active_z);
            if on_floor.is_empty() {
                self.selected_room = None;
                self.inspector_index = 0;
            } else {
                let already_on_floor = self
                    .selected_room
                    .as_ref()
                    .and_then(|(_, r)| layout.rooms.get(r))
                    .is_some_and(|p| p.coord.2 == self.active_z);
                if !already_on_floor {
                    let (ref_x, ref_y) = self.last_xy;
                    if let Some(nearest) = on_floor.into_iter().min_by_key(|r| {
                        let dx = r.coord.0 - ref_x;
                        let dy = r.coord.1 - ref_y;
                        dx * dx + dy * dy
                    }) {
                        self.selected_room =
                            Some((self.active_area.clone(), nearest.room_id.clone()));
                        self.last_xy = (nearest.coord.0, nearest.coord.1);
                        self.inspector_index = 0;
                    }
                }
            }
        }
        self.center_on_selected();
    }

    fn follow_portal_shortcut(&mut self) {
        let Some((ref area_id, ref room_id)) = self.selected_room.clone() else {
            return;
        };
        let Some(room) = self
            .registry
            .areas
            .get(area_id)
            .and_then(|a| a.rooms.get(room_id))
            .cloned()
        else {
            return;
        };
        if room.portals.is_empty() {
            self.set_notice("Selected room has no portals (press P to add one)");
            return;
        }
        if room.portals.len() == 1 {
            let (ta, tr) = split_room_ref(&room.portals[0].dest, area_id);
            if self
                .registry
                .areas
                .get(&ta)
                .and_then(|a| a.rooms.get(&tr))
                .is_some()
            {
                self.focus_room(&format!("{ta}:{tr}"));
            } else {
                self.set_notice(format!("Broken portal target '{ta}:{tr}'"));
            }
        } else {
            self.show_inspector = true;
            self.focus_pane = MapPane::Inspector;
            self.inspector_index = room.exits.len();
            self.set_notice("Multiple portals — choose one in Inspector and press Enter");
        }
    }

    fn activate_inspector_entry(&mut self, entry: &InspectorEntry) {
        match entry {
            InspectorEntry::Exit {
                target_area,
                target_room,
                is_broken,
                ..
            }
            | InspectorEntry::Portal {
                target_area,
                target_room,
                is_broken,
                ..
            } => {
                if *is_broken {
                    self.set_notice(format!("Broken destination '{target_area}:{target_room}'"));
                } else {
                    self.focus_room(&format!("{target_area}:{target_room}"));
                }
            }
            InspectorEntry::Orphan { room_id } => {
                let area = self.active_area.clone();
                self.focus_room(&format!("{area}:{room_id}"));
            }
        }
    }

    fn inspect_selected_in_entities_editor(&mut self) {
        if let Some((ref area_id, ref room_id)) = self.selected_room {
            self.action =
                ScreenAction::Inspect("rooms".to_string(), format!("{area_id}:{room_id}"));
        }
    }

    pub(super) fn open_quick_jump(&mut self) {
        let mut items = Vec::new();
        for area_id in self.sorted_area_ids() {
            let Some(area) = self.registry.areas.get(&area_id) else {
                continue;
            };
            let mut rids: Vec<&String> = area.rooms.keys().collect();
            rids.sort();
            for rid in rids {
                let rname = area
                    .rooms
                    .get(rid)
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| rid.clone());
                items.push((area_id.clone(), rid.clone(), rname));
            }
        }
        let filtered: Vec<usize> = (0..items.len()).collect();
        self.quick_jump = Some(QuickJumpModal {
            modal: Modal::new("Quick Jump to Room (fuzzy search across all areas)")
                .with_buttons(vec![])
                .with_size(36, 68, 10, 20),
            input: TextInput::new()
                .with_placeholder("Search room name, ID, or acronym (e.g. rwt)..."),
            items,
            filtered,
            selected: 0,
            scroll: 0,
        });
    }

    pub(super) fn open_area_picker(&mut self) {
        let area_ids = self.sorted_area_ids();
        if area_ids.is_empty() {
            return;
        }
        let mut selected = 0;
        let options: Vec<String> = area_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                if id == &self.active_area {
                    selected = i;
                }
                let area = &self.registry.areas[id];
                let depth = id.matches('.').count();
                let base_name = if area.name.trim().is_empty() {
                    id.rsplit('.').next().unwrap_or(id)
                } else {
                    area.name.as_str()
                };
                if depth > 0 {
                    format!("{}└ {base_name}", "  ".repeat(depth))
                } else {
                    base_name.to_string()
                }
            })
            .collect();
        let anchor = self
            .hit_rects
            .area_chip
            .unwrap_or_else(|| Rect::new(1, 1, 22, 1));
        self.area_picker = Some(AreaPickerState {
            area_ids,
            dropdown: DropdownList::new(options, selected, anchor),
        });
    }
}

/// Scores a Quick Jump candidate for `query`. Higher score = better match.
pub(super) fn fuzzy_score(query: &str, name: &str, id: &str, area: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }

    if q.contains(':') {
        let full_name = format!("{area}:{name}").to_ascii_lowercase();
        let full_id = format!("{area}:{id}").to_ascii_lowercase();
        return score_field(&q, &full_id)
            .into_iter()
            .chain(score_field(&q, &full_name))
            .max();
    }

    let name_score = score_field(&q, name);
    let id_score = score_field(&q, id);
    if let Some(best) = name_score.into_iter().chain(id_score).max() {
        return Some(best);
    }

    // Area fallback only for 2+ char queries so 1-letter searches immediately filter rooms by name/ID.
    if q.chars().count() >= 2 {
        return score_field(&q, area).map(|s| (s / 20).max(10));
    }
    None
}

fn score_field(q: &str, candidate: &str) -> Option<i32> {
    let cand = candidate.to_ascii_lowercase();
    if cand == q {
        return Some(10_000);
    }
    if cand.starts_with(q) {
        let len_diff = (cand.len().saturating_sub(q.len())) as i32;
        return Some(5_000 - len_diff.min(500));
    }
    if let Some(pos) = cand.find(q) {
        return Some(2_500 - (pos as i32).min(500));
    }

    // Word-boundary / ordered subsequence fuzzy match (e.g. "rwt" -> "Ruined Watchtower")
    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = cand.chars().collect();
    let mut qi = 0usize;
    let mut first_pos = None;
    let mut last_pos = 0usize;
    let mut boundary_hits = 0i32;
    let mut consecutive_hits = 0i32;
    let mut prev_match_idx: Option<usize> = None;

    for (ci, &ch) in c_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        if ch == q_chars[qi] {
            if first_pos.is_none() {
                first_pos = Some(ci);
            }
            last_pos = ci;
            let is_boundary = ci == 0 || matches!(c_chars[ci - 1], ' ' | '_' | '-' | ':');
            if is_boundary {
                boundary_hits += 1;
            }
            if prev_match_idx.is_some_and(|p| p + 1 == ci) {
                consecutive_hits += 1;
            }
            prev_match_idx = Some(ci);
            qi += 1;
        }
    }

    if qi < q_chars.len() {
        return None;
    }

    let span = last_pos.saturating_sub(first_pos.unwrap_or(0)) as i32;
    let base = if boundary_hits >= 2 || boundary_hits as usize == q_chars.len() {
        1_200
    } else {
        400
    };
    Some((base + boundary_hits * 120 + consecutive_hits * 60 - span * 4).max(50))
}

pub(super) fn refilter_quick_jump(qj: &mut QuickJumpModal) {
    let q = qj.input.text.trim().to_string();
    if q.is_empty() {
        qj.filtered = (0..qj.items.len()).collect();
    } else {
        let mut scored: Vec<(i32, usize)> = qj
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, (area, id, name))| fuzzy_score(&q, name, id, area).map(|s| (s, i)))
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| qj.items[a.1].2.cmp(&qj.items[b.1].2))
                .then_with(|| qj.items[a.1].1.cmp(&qj.items[b.1].1))
        });
        qj.filtered = scored.into_iter().map(|(_, i)| i).collect();
    }
    qj.selected = 0;
    qj.scroll = 0;
}

fn point_in_rect(col: u16, row: u16, rect: Rect) -> bool {
    col >= rect.x && col < rect.x + rect.width && row >= rect.y && row < rect.y + rect.height
}
