use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use oxide_core::templates::{RoomTemplate, TemplateRegistry};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
};

use crate::components::{CommandAction, ContextMenu, ContextMenuAction, HintBar};
use crate::content::FileMap;
use crate::screens::{has_action_modifier, EntityContext, Screen, ScreenAction};
use crate::theme;
use ratatui::widgets::Widget;

#[derive(Debug, Clone)]
struct GridCell {
    label: String,
    dir: String,
    dest: Option<(String, String)>,
    is_dig: bool,
}

pub struct RoomGridScreen {
    content_path: PathBuf,
    is_online: bool,
    registry: TemplateRegistry,
    file_map: FileMap,
    active_room: Option<(String, String)>, // (area_id, room_id)
    selected_room: Option<(String, String)>,
    selected_cell: Option<(i32, i32)>, // (dx, dy) relative to center (0, 0)
    last_click: Option<((i32, i32), Instant)>,
    action: ScreenAction,
    context_menu: Option<ContextMenu>,
}

impl RoomGridScreen {
    pub fn new(content_path: PathBuf, registry: TemplateRegistry, file_map: FileMap) -> Self {
        let mut screen = RoomGridScreen {
            content_path,
            is_online: false,
            registry,
            file_map,
            active_room: None,
            selected_room: None,
            selected_cell: Some((0, 0)),
            last_click: None,
            action: ScreenAction::None,
            context_menu: None,
        };
        screen.rebuild_graph();
        screen
    }

    pub fn focus_room(&mut self, room_key: &str) {
        let target = if let Some((area, room)) = room_key.split_once(':') {
            self.registry
                .areas
                .get(area)
                .is_some_and(|a| a.rooms.contains_key(room))
                .then(|| (area.to_string(), room.to_string()))
        } else {
            self.registry.areas.iter().find_map(|(area_id, area)| {
                area.rooms
                    .contains_key(room_key)
                    .then(|| (area_id.clone(), room_key.to_string()))
            })
        };
        if let Some(found) = target {
            self.active_room = Some(found);
            self.rebuild_graph();
        }
    }

    pub fn rebuild_graph(&mut self) {
        if self.active_room.is_none() {
            self.active_room = self.find_first_room();
        } else if let Some((ref area_id, ref room_id)) = self.active_room {
            if !self.registry.areas.contains_key(area_id)
                || !self.registry.areas[area_id].rooms.contains_key(room_id)
            {
                self.active_room = self.find_first_room();
            }
        }

        // Reset selection to center (0, 0) when centering the map
        self.selected_cell = Some((0, 0));
        self.selected_room = self.active_room.clone();
    }

    fn find_first_room(&self) -> Option<(String, String)> {
        for (area_id, area) in &self.registry.areas {
            if let Some(room_id) = area.rooms.keys().next() {
                return Some((area_id.clone(), room_id.clone()));
            }
        }
        None
    }

    fn get_grid_cells(&self) -> HashMap<(i32, i32), GridCell> {
        let mut cells = HashMap::new();
        let (active_area_id, active_room_id) = match &self.active_room {
            Some(r) => r,
            None => return cells,
        };
        let area = match self.registry.areas.get(active_area_id) {
            Some(a) => a,
            None => return cells,
        };
        let room = match area.rooms.get(active_room_id) {
            Some(r) => r,
            None => return cells,
        };

        // Center cell
        cells.insert(
            (0, 0),
            GridCell {
                label: "Active".to_string(),
                dir: String::new(),
                dest: Some((active_area_id.clone(), active_room_id.clone())),
                is_dig: false,
            },
        );

        // Define adjacent directions + Up/Down offsets
        let dirs = &[
            ("north", "North", (0, -1)),
            ("south", "South", (0, 1)),
            ("east", "East", (1, 0)),
            ("west", "West", (-1, 0)),
            ("northeast", "NE", (1, -1)),
            ("northwest", "NW", (-1, -1)),
            ("southeast", "SE", (1, 1)),
            ("southwest", "SW", (-1, 1)),
            ("up", "Up", (-2, 0)),
            ("down", "Down", (2, 0)),
        ];

        let standard_dig_dirs = &["north", "south", "east", "west", "up", "down"];

        for &(dir_name, display_label, (dx, dy)) in dirs {
            let mut target_dest = None;
            for (ex_dir, dest_str) in &room.exits {
                let ex_lower = ex_dir.to_lowercase();
                if ex_lower == dir_name
                    || (dir_name == "north" && ex_lower == "n")
                    || (dir_name == "south" && ex_lower == "s")
                    || (dir_name == "east" && ex_lower == "e")
                    || (dir_name == "west" && ex_lower == "w")
                    || (dir_name == "northeast" && ex_lower == "ne")
                    || (dir_name == "northwest" && ex_lower == "nw")
                    || (dir_name == "southeast" && ex_lower == "se")
                    || (dir_name == "southwest" && ex_lower == "sw")
                    || (dir_name == "up" && ex_lower == "u")
                    || (dir_name == "down" && ex_lower == "d")
                {
                    target_dest = Some(dest_str);
                    break;
                }
            }

            if let Some(dest_str) = target_dest {
                let dest_val = dest_str.dest();
                let (target_area, target_room) = if let Some((a, r)) = dest_val.split_once(':') {
                    (a.to_string(), r.to_string())
                } else {
                    (active_area_id.clone(), dest_val.to_string())
                };
                cells.insert(
                    (dx, dy),
                    GridCell {
                        label: display_label.to_string(),
                        dir: dir_name.to_string(),
                        dest: Some((target_area, target_room)),
                        is_dig: false,
                    },
                );
            } else if standard_dig_dirs.contains(&dir_name) {
                cells.insert(
                    (dx, dy),
                    GridCell {
                        label: display_label.to_string(),
                        dir: dir_name.to_string(),
                        dest: None,
                        is_dig: true,
                    },
                );
            }
        }

        // Portals (up to 4 mapped to outer corners)
        let portal_positions = &[(-2, -1), (2, -1), (-2, 1), (2, 1)];
        for (i, portal) in room.portals.iter().enumerate() {
            if i >= portal_positions.len() {
                break;
            }
            let (dx, dy) = portal_positions[i];
            let (target_area, target_room) = if let Some((a, r)) = portal.dest.split_once(':') {
                (a.to_string(), r.to_string())
            } else {
                (active_area_id.clone(), portal.dest.clone())
            };
            cells.insert(
                (dx, dy),
                GridCell {
                    label: format!("Portal:{}", portal.keyword),
                    dir: portal.keyword.clone(),
                    dest: Some((target_area, target_room)),
                    is_dig: false,
                },
            );
        }

        cells
    }

    fn move_selection(&mut self, ndx: i32, ndy: i32) {
        let (cx, cy) = self.selected_cell.unwrap_or((0, 0));
        let nx = (cx + ndx).clamp(-2, 2);
        let ny = (cy + ndy).clamp(-1, 1);
        self.selected_cell = Some((nx, ny));

        let cells = self.get_grid_cells();
        self.selected_room = cells.get(&(nx, ny)).and_then(|c| c.dest.clone());
    }

    fn cell_at_point(&self, area: Rect, col: u16, row: u16) -> Option<(i32, i32)> {
        let map_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let center_x = map_area.x as i32 + map_area.width as i32 / 2;
        let center_y = map_area.y as i32 + map_area.height as i32 / 2;
        let col = col as i32;
        let row = row as i32;
        for dx in -2..=2 {
            for dy in -1..=1 {
                let rx = center_x + dx * 20 - 8;
                let ry = center_y + dy * 7 - 2;
                if col >= rx && col < rx + 16 && row >= ry && row < ry + 5 {
                    return Some((dx, dy));
                }
            }
        }
        None
    }

    fn dispatch_context_action(&mut self, action: &str) {
        if let Some(rest) = action.strip_prefix("inspect:") {
            if let Some((area_id, room_id)) = rest.split_once(':') {
                self.action =
                    ScreenAction::Inspect("rooms".to_string(), format!("{area_id}:{room_id}"));
            }
        } else if let Some(rest) = action.strip_prefix("center:") {
            if let Some((area_id, room_id)) = rest.split_once(':') {
                self.active_room = Some((area_id.to_string(), room_id.to_string()));
                self.selected_cell = Some((0, 0));
                self.rebuild_graph();
            }
        } else if let Some(dir) = action.strip_prefix("dig:") {
            let _ = self.handle_command_action(&CommandAction::DigRoom(dir.to_string()));
        }
    }
}

impl Screen for RoomGridScreen {
    fn name(&self) -> &str {
        "Room Grid"
    }

    fn modal_overlay_active(&self) -> bool {
        self.context_menu.is_some()
    }

    fn registry(&self) -> Option<&TemplateRegistry> {
        Some(&self.registry)
    }

    fn update_registry(&mut self, registry: &TemplateRegistry) {
        self.registry = registry.clone();
        self.rebuild_graph();
    }

    fn set_online(&mut self, online: bool) {
        self.is_online = online;
    }

    fn reload(&mut self) {
        if self.is_online {
            self.rebuild_graph();
            return;
        }
        let (registry, file_map) = crate::content::load_templates(&self.content_path);
        self.registry = registry;
        self.file_map = file_map;
        self.rebuild_graph();
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if let Some(ref mut menu) = self.context_menu {
            match menu.handle_key(key) {
                ContextMenuAction::Handled => return true,
                ContextMenuAction::Dismiss => {
                    self.context_menu = None;
                    return true;
                }
                ContextMenuAction::Triggered(act) => {
                    self.context_menu = None;
                    self.dispatch_context_action(&act);
                    return true;
                }
            }
        }
        match key.code {
            KeyCode::Char(' ') if !has_action_modifier(&key) => {
                if let Some(ref selected) = self.selected_room {
                    self.active_room = Some(selected.clone());
                    self.rebuild_graph();
                }
                true
            }
            KeyCode::Enter => {
                let cell_coord = self.selected_cell.unwrap_or((0, 0));
                let cells = self.get_grid_cells();
                if let Some(cell) = cells.get(&cell_coord) {
                    if cell.is_dig {
                        let _ =
                            self.handle_command_action(&CommandAction::DigRoom(cell.dir.clone()));
                    } else if let Some(ref selected) = self.selected_room {
                        self.action = ScreenAction::Inspect(
                            "rooms".to_string(),
                            format!("{}:{}", selected.0, selected.1),
                        );
                    }
                }
                true
            }
            KeyCode::Up => {
                self.move_selection(0, -1);
                true
            }
            KeyCode::Down => {
                self.move_selection(0, 1);
                true
            }
            KeyCode::Right => {
                self.move_selection(1, 0);
                true
            }
            KeyCode::Left => {
                self.move_selection(-1, 0);
                true
            }
            _ => false,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, _mouse_pos: Option<(u16, u16)>) {
        if area.width < 4 || area.height < 2 {
            return;
        }
        let map_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let hint_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);

        let center_x = map_area.x as i32 + map_area.width as i32 / 2;
        let center_y = map_area.y as i32 + map_area.height as i32 / 2;

        let cells = self.get_grid_cells();
        let selected_coord = self.selected_cell.unwrap_or((0, 0));

        // 1. Draw connection lines from center (0, 0)
        let line_style = Style::default().fg(theme::HOVER);
        let active_key = self.active_room.clone();

        if let Some((active_area, active_room)) = active_key {
            for (&(dx, dy), cell) in &cells {
                if (dx == 0 && dy == 0) || cell.is_dig {
                    continue;
                }

                // Find reverse exit back to active room
                let has_reverse = if let Some((ref target_area, ref target_room)) = cell.dest {
                    if let Some(target_room_tmpl) = self
                        .registry
                        .areas
                        .get(target_area)
                        .and_then(|a| a.rooms.get(target_room))
                    {
                        target_room_tmpl.exits.values().any(|dest_tpl| {
                            let dest_str = dest_tpl.dest();
                            let (ba, br) = if let Some((a, r)) = dest_str.split_once(':') {
                                (a, r)
                            } else {
                                (target_area.as_str(), dest_str)
                            };
                            ba == active_area && br == active_room
                        })
                    } else {
                        false
                    }
                } else {
                    false
                };

                // Coordinates for cells
                let rx_a = center_x - 8; // Center cell x
                let ry_a = center_y - 2; // Center cell y

                let rx_b = center_x + dx * 20 - 8;
                let ry_b = center_y + dy * 7 - 2;

                let conn_style = if cell.dest.as_ref().is_some_and(|(ta, tr)| {
                    self.registry
                        .areas
                        .get(ta)
                        .and_then(|a| a.rooms.get(tr))
                        .is_none()
                }) {
                    Style::default().fg(theme::DANGER)
                } else {
                    line_style
                };

                if dx == 0 && dy == -1 {
                    // North
                    if has_reverse {
                        set_char_safe(buf, map_area, rx_a + 8, ry_a - 1, '│', conn_style);
                        set_char_safe(buf, map_area, rx_a + 8, ry_a - 2, '│', conn_style);
                    } else {
                        set_char_safe(buf, map_area, rx_a + 8, ry_a - 1, '│', conn_style);
                        set_char_safe(buf, map_area, rx_a + 8, ry_a - 2, '^', conn_style);
                    }
                } else if dx == 0 && dy == 1 {
                    // South
                    if has_reverse {
                        set_char_safe(buf, map_area, rx_a + 8, ry_a + 5, '│', conn_style);
                        set_char_safe(buf, map_area, rx_a + 8, ry_a + 6, '│', conn_style);
                    } else {
                        set_char_safe(buf, map_area, rx_a + 8, ry_a + 5, '│', conn_style);
                        set_char_safe(buf, map_area, rx_a + 8, ry_a + 6, 'v', conn_style);
                    }
                } else if dx == 1 && dy == 0 {
                    // East
                    let label = if has_reverse {
                        "────"
                    } else {
                        "───>"
                    };
                    set_str_safe(buf, map_area, rx_a + 16, ry_a + 2, label, conn_style);
                } else if dx == -1 && dy == 0 {
                    // West
                    let label = if has_reverse {
                        "────"
                    } else {
                        "<───"
                    };
                    set_str_safe(buf, map_area, rx_b + 16, ry_b + 2, label, conn_style);
                } else if dx == 1 && dy == -1 {
                    // Northeast
                    set_char_safe(buf, map_area, rx_a + 16, ry_a, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a + 17, ry_a - 1, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a + 18, ry_a - 2, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a + 19, ry_a - 3, '/', conn_style);
                } else if dx == -1 && dy == -1 {
                    // Northwest
                    set_char_safe(buf, map_area, rx_a - 1, ry_a, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a - 2, ry_a - 1, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a - 3, ry_a - 2, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a - 4, ry_a - 3, '\\', conn_style);
                } else if dx == 1 && dy == 1 {
                    // Southeast
                    set_char_safe(buf, map_area, rx_a + 16, ry_a + 4, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a + 17, ry_a + 5, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a + 18, ry_a + 6, '\\', conn_style);
                    set_char_safe(buf, map_area, rx_a + 19, ry_a + 7, '\\', conn_style);
                } else if dx == -1 && dy == 1 {
                    // Southwest
                    set_char_safe(buf, map_area, rx_a - 1, ry_a + 4, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a - 2, ry_a + 5, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a - 3, ry_a + 6, '/', conn_style);
                    set_char_safe(buf, map_area, rx_a - 4, ry_a + 7, '/', conn_style);
                }
            }
        }

        // 2. Draw cell boxes
        for (&(dx, dy), cell) in &cells {
            let rx = center_x + dx * 20 - 8;
            let ry = center_y + dy * 7 - 2;

            let is_selected = selected_coord == (dx, dy);

            if cell.is_dig {
                draw_dig_box(buf, map_area, rx, ry, &cell.label, is_selected);
            } else if let Some(ref dest) = cell.dest {
                let is_active = dx == 0 && dy == 0;
                let room_name = self
                    .registry
                    .areas
                    .get(&dest.0)
                    .and_then(|a| a.rooms.get(&dest.1))
                    .map(|r| r.name.as_str());
                let is_broken = !is_active && room_name.is_none();
                draw_box(
                    buf,
                    map_area,
                    (rx, ry),
                    &dest.1,
                    &cell.label,
                    room_name,
                    (is_active, is_selected, is_broken),
                );
            }
        }

        HintBar::new(&[
            ("Arrows", "Select"),
            ("Space", "Center"),
            ("Enter/DblClick", "Edit or Dig"),
            ("Right-Click", "Menu"),
        ])
        .render(buf, hint_area);

        if let Some(ref menu) = self.context_menu {
            menu.render(area, buf);
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        if let Some(ref mut menu) = self.context_menu {
            match menu.handle_mouse(mouse, area) {
                ContextMenuAction::Handled => return,
                ContextMenuAction::Dismiss => {
                    self.context_menu = None;
                    return;
                }
                ContextMenuAction::Triggered(act) => {
                    self.context_menu = None;
                    self.dispatch_context_action(&act);
                    return;
                }
            }
        }

        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            if let Some((dx, dy)) = self.cell_at_point(area, mouse.column, mouse.row) {
                let now = Instant::now();
                let is_double_click = if let Some((ref last_pos, last_time)) = self.last_click {
                    last_pos == &(dx, dy)
                        && now.duration_since(last_time) < std::time::Duration::from_millis(500)
                } else {
                    false
                };

                self.selected_cell = Some((dx, dy));
                self.last_click = Some(((dx, dy), now));

                let cells = self.get_grid_cells();
                if let Some(cell) = cells.get(&(dx, dy)) {
                    if let Some(ref dest) = cell.dest {
                        self.selected_room = Some(dest.clone());
                    } else {
                        self.selected_room = None;
                    }

                    if is_double_click {
                        if cell.is_dig {
                            let _ = self
                                .handle_command_action(&CommandAction::DigRoom(cell.dir.clone()));
                        } else if let Some(ref dest) = cell.dest {
                            self.action = ScreenAction::Inspect(
                                "rooms".to_string(),
                                format!("{}:{}", dest.0, dest.1),
                            );
                        }
                    }
                }
            }
        } else if mouse.kind == MouseEventKind::Down(MouseButton::Right) {
            if let Some((dx, dy)) = self.cell_at_point(area, mouse.column, mouse.row) {
                let cells = self.get_grid_cells();
                if let Some(cell) = cells.get(&(dx, dy)) {
                    self.selected_cell = Some((dx, dy));
                    self.selected_room = cell.dest.clone();
                    let mut items = Vec::new();
                    if cell.is_dig {
                        items.push((format!("Dig {}", cell.dir), format!("dig:{}", cell.dir)));
                    } else if let Some((ref aid, ref rid)) = cell.dest {
                        items.push(("Inspect Room".to_string(), format!("inspect:{aid}:{rid}")));
                        items.push(("Center on Room".to_string(), format!("center:{aid}:{rid}")));
                        if let Some(room) =
                            self.registry.areas.get(aid).and_then(|a| a.rooms.get(rid))
                        {
                            for dir in ["north", "east", "south", "west"] {
                                let has_dir = room.exits.keys().any(|k| {
                                    let kl = k.to_lowercase();
                                    kl == dir || (kl.len() == 1 && dir.starts_with(&kl))
                                });
                                if !has_dir {
                                    items.push((format!("Dig {dir}"), format!("dig:{dir}")));
                                }
                            }
                        }
                    }
                    if !items.is_empty() {
                        self.context_menu = Some(ContextMenu::new(items, mouse.column, mouse.row));
                    }
                }
            }
        }
    }

    fn selection_context(&self) -> Option<EntityContext> {
        let (area_id, room_id) = self.selected_room.as_ref()?;
        let area = self.registry.areas.get(area_id)?;
        let room = area.rooms.get(room_id)?;
        Some(EntityContext {
            category: "rooms".to_string(),
            id: room_id.clone(),
            name: room.name.clone(),
        })
    }

    fn contextual_commands(&self) -> Vec<(String, CommandAction)> {
        // If we have selected_room, use it. Otherwise fall back to active_room.
        let (area_id, room_id) = match &self.selected_room {
            Some(s) => s.clone(),
            None => match &self.active_room {
                Some(a) => a.clone(),
                None => return Vec::new(),
            },
        };

        let area = match self.registry.areas.get(&area_id) {
            Some(a) => a,
            None => return Vec::new(),
        };
        let room = match area.rooms.get(&room_id) {
            Some(r) => r,
            None => return Vec::new(),
        };

        let mut cmds = Vec::new();

        // 1. Movement options
        let mut sorted_exits: Vec<(&String, &oxide_core::ExitTemplate)> =
            room.exits.iter().collect();
        sorted_exits.sort_by_key(|(dir, _)| dir.to_lowercase());
        for (dir, dest) in sorted_exits {
            let dest_str = dest.dest().to_string();
            let label = format!("Go {} (to {})", dir, dest_str);
            cmds.push((label, CommandAction::MoveToRoom(dest_str)));
        }

        // Portals
        for portal in &room.portals {
            let label = format!("Portal '{}' (to {})", portal.keyword, portal.dest);
            cmds.push((label, CommandAction::MoveToRoom(portal.dest.clone())));
        }

        // 2. Digging options
        let standard_dirs = &["north", "south", "east", "west", "up", "down"];
        for dir in standard_dirs {
            let exists = room.exits.keys().any(|k| {
                let k_lower = k.to_lowercase();
                k_lower == *dir || (k_lower.len() == 1 && dir.starts_with(&k_lower))
            });
            if !exists {
                cmds.push((
                    format!("Dig {}", dir),
                    CommandAction::DigRoom(dir.to_string()),
                ));
            }
        }

        cmds
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        match action {
            CommandAction::MoveToRoom(dest) => {
                let current = self
                    .selected_room
                    .as_ref()
                    .or(self.active_room.as_ref())
                    .ok_or("No room selected")?;
                let (target_area, target_room) = if let Some((a, r)) = dest.split_once(':') {
                    (a.to_string(), r.to_string())
                } else {
                    (current.0.clone(), dest.clone())
                };

                self.active_room = Some((target_area.clone(), target_room.clone()));
                self.selected_room = Some((target_area, target_room));
                self.selected_cell = Some((0, 0));
                self.rebuild_graph();
                Ok(true)
            }
            CommandAction::DigRoom(dir) => {
                let (area_id, parent_id) = self
                    .selected_room
                    .as_ref()
                    .or(self.active_room.as_ref())
                    .ok_or("No room selected")?
                    .clone();

                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let new_room_id = format!("room_{ts}");

                let cp = &self.content_path;
                let parent_path = crate::content::room_path(&self.file_map, &area_id, &parent_id)
                    .unwrap_or_else(|| {
                        cp.join("areas")
                            .join(&area_id)
                            .join("rooms")
                            .join(format!("{parent_id}.toml"))
                    });

                let new_room_path = cp
                    .join("areas")
                    .join(&area_id)
                    .join("rooms")
                    .join(format!("{new_room_id}.toml"));

                // Update parent room exits in registry
                let parent_toml = {
                    let area = self
                        .registry
                        .areas
                        .get_mut(&area_id)
                        .ok_or_else(|| "Area not found in registry".to_string())?;
                    let parent_room = area
                        .rooms
                        .get_mut(&parent_id)
                        .ok_or_else(|| "Parent room not found in area".to_string())?;
                    parent_room.exits.insert(
                        dir.clone(),
                        oxide_core::ExitTemplate::Simple(new_room_id.clone()),
                    );

                    toml::to_string_pretty(parent_room)
                        .map_err(|e| format!("failed to serialize parent room: {e}"))?
                };
                if !self.is_online {
                    if let Some(parent_dir) = parent_path.parent() {
                        fs::create_dir_all(parent_dir)
                            .map_err(|e| format!("cannot create parent dir: {e}"))?;
                    }
                    fs::write(&parent_path, &parent_toml)
                        .map_err(|e| format!("failed to write parent room: {e}"))?;
                }

                // Create new room in registry
                let new_toml = {
                    let rev = reverse_dir(dir);
                    let mut exits = HashMap::new();
                    exits.insert(rev, oxide_core::ExitTemplate::Simple(parent_id.clone()));

                    let new_room = RoomTemplate {
                        id: new_room_id.clone(),
                        area: area_id.clone(),
                        name: "A newly dug room".to_string(),
                        description: "You see a newly dug room here.".to_string(),
                        exits,
                        portals: Vec::new(),
                        flags: Vec::new(),
                        content: Default::default(),
                        allow_revive: false,
                        no_weather: false,
                        exclude_weather: Vec::new(),
                        additional_weather: HashMap::new(),
                        script: None,
                        params: HashMap::new(),
                    };

                    let new_toml = toml::to_string_pretty(&new_room)
                        .map_err(|e| format!("failed to serialize new room: {e}"))?;
                    if !self.is_online {
                        if let Some(new_dir) = new_room_path.parent() {
                            fs::create_dir_all(new_dir)
                                .map_err(|e| format!("cannot create new room dir: {e}"))?;
                        }
                        fs::write(&new_room_path, &new_toml)
                            .map_err(|e| format!("failed to write new room: {e}"))?;
                    }

                    // Insert into registry
                    let area = self
                        .registry
                        .areas
                        .get_mut(&area_id)
                        .ok_or_else(|| format!("area '{area_id}' not found"))?;
                    area.rooms.insert(new_room_id.clone(), new_room);
                    new_toml
                };

                if self.is_online {
                    let parent_rel = crate::screens::entities::clean_remote_path(
                        &parent_path.to_string_lossy(),
                        &self.content_path,
                    );
                    let new_rel = crate::screens::entities::clean_remote_path(
                        &new_room_path.to_string_lossy(),
                        &self.content_path,
                    );
                    self.file_map
                        .entry("rooms".to_string())
                        .or_default()
                        .insert(format!("{area_id}:{new_room_id}"), PathBuf::from(&new_rel));
                    self.action = ScreenAction::RpcBatch(vec![
                        ScreenAction::RpcCall {
                            method: "content.write".to_string(),
                            params: serde_json::json!({
                                "path": parent_rel,
                                "content": parent_toml,
                            }),
                            description: format!("save remote entity rooms/{parent_id}"),
                        },
                        ScreenAction::RpcCall {
                            method: "content.write".to_string(),
                            params: serde_json::json!({
                                "path": new_rel,
                                "content": new_toml,
                            }),
                            description: format!("save remote entity rooms/{new_room_id}"),
                        },
                        ScreenAction::RpcCall {
                            method: "content.list".to_string(),
                            params: serde_json::json!({ "include_content": true }),
                            description: "fetch remote content catalog".to_string(),
                        },
                    ]);
                }

                self.selected_room = Some((area_id.clone(), new_room_id.clone()));
                self.active_room = Some((area_id, new_room_id));
                self.selected_cell = Some((0, 0));

                self.reload();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.action, ScreenAction::None)
    }
}

fn reverse_dir(dir: &str) -> String {
    match dir.to_lowercase().as_str() {
        "north" | "n" => "south".to_string(),
        "south" | "s" => "north".to_string(),
        "east" | "e" => "west".to_string(),
        "west" | "w" => "east".to_string(),
        "northeast" | "ne" => "southwest".to_string(),
        "northwest" | "nw" => "southeast".to_string(),
        "southeast" | "se" => "northwest".to_string(),
        "southwest" | "sw" => "northeast".to_string(),
        "up" | "u" => "down".to_string(),
        "down" | "d" => "up".to_string(),
        other => other.to_string(),
    }
}

fn set_char_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, ch: char, style: Style) {
    if x >= area.x as i32
        && x < (area.x + area.width) as i32
        && y >= area.y as i32
        && y < (area.y + area.height) as i32
    {
        if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
            cell.set_char(ch);
            cell.set_style(style);
        }
    }
}

fn set_str_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, s: &str, style: Style) {
    for (i, ch) in s.chars().enumerate() {
        set_char_safe(buf, area, x + i as i32, y, ch, style);
    }
}

fn draw_box(
    buf: &mut Buffer,
    area: Rect,
    pos: (i32, i32),
    room_id: &str,
    label: &str,
    room_name: Option<&str>,
    flags: (bool, bool, bool), // (is_active, is_selected, is_broken)
) {
    let (x, y) = pos;
    let (is_active, is_selected, is_broken) = flags;
    let border_style = if is_broken {
        Style::default()
            .fg(theme::DANGER)
            .add_modifier(Modifier::BOLD)
    } else if is_active {
        Style::default()
            .fg(theme::POSITIVE)
            .add_modifier(Modifier::BOLD)
    } else if is_selected {
        Style::default()
            .fg(theme::WARNING)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    let text_style = if is_broken {
        Style::default().fg(theme::DANGER)
    } else if is_active || is_selected {
        Style::default().fg(theme::FG).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::FG_BRIGHT)
    };

    set_str_safe(buf, area, x, y, "╭──────────────╮", border_style);
    set_str_safe(buf, area, x, y + 1, "│              │", border_style);
    set_str_safe(buf, area, x, y + 2, "├──────────────┤", border_style);
    set_str_safe(buf, area, x, y + 3, "│              │", border_style);
    set_str_safe(buf, area, x, y + 4, "╰──────────────╯", border_style);

    let padded_label = format!(" {} ", label);
    if padded_label.len() <= 14 {
        let pad = (14 - padded_label.len()) / 2;
        set_str_safe(
            buf,
            area,
            x + 1 + pad as i32,
            y,
            &padded_label,
            border_style.add_modifier(Modifier::BOLD),
        );
    }

    let display_id: String = room_id.chars().take(14).collect();
    let pad = 14usize.saturating_sub(display_id.chars().count()) / 2;
    set_str_safe(
        buf,
        area,
        x + 1 + pad as i32,
        y + 1,
        &display_id,
        text_style,
    );

    let name_to_draw = if is_broken {
        Some("! broken exit")
    } else {
        room_name
    };
    if let Some(name) = name_to_draw {
        let display_name: String = name.chars().take(14).collect();
        let pad_name = 14usize.saturating_sub(display_name.chars().count()) / 2;
        set_str_safe(
            buf,
            area,
            x + 1 + pad_name as i32,
            y + 3,
            &display_name,
            text_style,
        );
    }
}

fn draw_dig_box(buf: &mut Buffer, area: Rect, x: i32, y: i32, dir_label: &str, is_selected: bool) {
    let border_style = if is_selected {
        Style::default()
            .fg(theme::WARNING)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::SURFACE)
    };

    let text_style = if is_selected {
        Style::default()
            .fg(theme::WARNING)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::FG_FAINT)
    };

    set_str_safe(buf, area, x, y, "╭╌╌╌╌╌╌╌╌╌╌╌╌╌╌╮", border_style);
    set_str_safe(buf, area, x, y + 1, "╎              ╎", border_style);
    set_str_safe(buf, area, x, y + 2, "╎              ╎", border_style);
    set_str_safe(buf, area, x, y + 3, "╎              ╎", border_style);
    set_str_safe(buf, area, x, y + 4, "╰╌╌╌╌╌╌╌╌╌╌╌╌╌╌╯", border_style);

    let display_str = format!("+ Dig {}", dir_label);
    let char_count = display_str.chars().count();
    if char_count <= 14 {
        let pad = (14 - char_count) / 2;
        set_str_safe(
            buf,
            area,
            x + 1 + pad as i32,
            y + 2,
            &display_str,
            text_style,
        );
    } else {
        let truncated: String = display_str.chars().take(14).collect();
        set_str_safe(buf, area, x + 1, y + 2, &truncated, text_style);
    }
}
