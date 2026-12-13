//! Spade `Map View` screen — 2-pane interactive 3D BFS world map.

mod actions;
mod input;
pub mod layout;
mod render;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use oxide_core::templates::{RoomTemplate, TemplateRegistry};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyEvent, MouseEvent},
    layout::Rect,
};

use crate::components::{CommandAction, Dialog, DropdownList, Modal, RecordModal, TextInput};
use crate::content::FileMap;
use crate::screens::{EntityContext, Screen, ScreenAction};

use layout::{build_area_layout, normalize_dir, split_room_ref, AreaLayout, ALL_DIRS};

/// 3 percentage-based zoom levels for rendering nodes on the map canvas (`+` / `-` / `0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoomLevel {
    Pct25,
    #[default]
    Pct100,
    Pct150,
}

impl ZoomLevel {
    pub fn zoom_in(self) -> Self {
        match self {
            Self::Pct25 => Self::Pct100,
            Self::Pct100 | Self::Pct150 => Self::Pct150,
        }
    }

    pub fn zoom_out(self) -> Self {
        match self {
            Self::Pct150 => Self::Pct100,
            Self::Pct100 | Self::Pct25 => Self::Pct25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pct25 => "25%",
            Self::Pct100 => "100%",
            Self::Pct150 => "150%",
        }
    }

    /// `(node_w, node_h, step_x, step_y)` in terminal cells.
    pub fn geometry(self) -> (i32, i32, i32, i32) {
        match self {
            Self::Pct25 => (3, 1, 4, 2),
            Self::Pct100 => (18, 3, 22, 5),
            Self::Pct150 => (26, 5, 32, 7),
        }
    }
}

/// Focused pane on the Map View screen (`Tab` / `Shift+Tab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapPane {
    #[default]
    Canvas,
    Inspector,
}

/// Interactive entry inside the Room Inspector list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectorEntry {
    Exit {
        dir: String,
        target_area: String,
        target_room: String,
        distance: u8,
        is_broken: bool,
    },
    Portal {
        index: usize,
        keyword: String,
        target_area: String,
        target_room: String,
        is_broken: bool,
    },
    Orphan {
        room_id: String,
    },
}

/// Action button inside the Room Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorAction {
    Edit,
    Dig,
    Link,
    Portal,
}

/// Cached screen-space hit-test rectangles populated during `render()`.
#[derive(Debug, Default)]
pub(super) struct HitRects {
    pub area_chip: Option<Rect>,
    pub z_dec: Option<Rect>,
    pub z_reset: Option<Rect>,
    pub z_inc: Option<Rect>,
    pub zoom_out: Option<Rect>,
    pub zoom_reset: Option<Rect>,
    pub zoom_in: Option<Rect>,
    pub jump_chip: Option<Rect>,
    pub info_chip: Option<Rect>,
    pub canvas_area: Option<Rect>,
    pub room_rects: Vec<(String, Rect)>,
    pub dig_stubs: Vec<(String, Rect)>,
    pub jump_stubs: Vec<((String, String), Rect)>,
    pub inspector_area: Option<Rect>,
    pub inspector_z_dec: Option<Rect>,
    pub inspector_z_inc: Option<Rect>,
    pub inspector_rows: Vec<(usize, Rect)>,
    pub inspector_buttons: Vec<(InspectorAction, Rect)>,
    pub quick_jump_rows: Vec<(usize, Rect)>,
}

/// Pre-filled `RecordModal` state for digging a new room.
pub struct DigModalState {
    pub area_id: String,
    pub parent_room_id: String,
    pub modal: RecordModal,
    pub error: Option<String>,
}

/// `RecordModal` state for linking an exit to an existing room.
pub struct LinkModalState {
    pub area_id: String,
    pub source_room_id: String,
    pub targets: Vec<String>,
    pub modal: RecordModal,
    pub error: Option<String>,
}

/// `RecordModal` state for adding a portal to a room.
pub struct PortalModalState {
    pub area_id: String,
    pub source_room_id: String,
    pub targets: Vec<String>,
    pub modal: RecordModal,
    pub error: Option<String>,
}

/// Confirmation dialog for unlinking an exit or removing a portal.
pub struct UnlinkDialogState {
    pub area_id: String,
    pub source_room_id: String,
    pub target: UnlinkTarget,
    pub target_area: String,
    pub target_room: String,
    pub remove_reverse: bool,
    pub dialog: Dialog,
}

#[derive(Debug, Clone)]
pub enum UnlinkTarget {
    Exit { dir: String },
    Portal { index: usize, keyword: String },
}

/// Instant ranked fuzzy cross-area room search modal (`/`).
pub struct QuickJumpModal {
    pub modal: Modal,
    pub input: TextInput,
    pub items: Vec<(String, String, String)>, // (area_id, room_id, room_name)
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub scroll: usize,
}

/// Reusable area picker dropdown (`a` or clicking Area chip).
pub struct AreaPickerState {
    pub area_ids: Vec<String>,
    pub dropdown: DropdownList,
}

/// Drag-to-pan state on the canvas.
#[derive(Debug, Clone, Copy)]
struct DragPanState {
    last_col: u16,
    last_row: u16,
    moved: bool,
}

/// Interactive 2-pane 3D BFS world map screen.
pub struct MapViewScreen {
    pub(super) registry: TemplateRegistry,
    pub(super) baseline_registry: TemplateRegistry,
    pub(super) is_online: bool,
    pub(super) unsaved_rooms: HashSet<String>,

    pub(super) active_area: String,
    pub(super) selected_room: Option<(String, String)>, // (area_id, room_id)
    pub(super) active_z: i32,
    pub(super) last_xy: (i32, i32),
    pub(super) layout: Option<AreaLayout>,

    pub(super) zoom: ZoomLevel,
    /// Camera offset in terminal cells relative to the centered selected room (0, 0 = centered).
    pub(super) camera_pan: (i32, i32),
    /// True when the camera was manually panned away from the selected room.
    pub(super) camera_detached: bool,

    pub(super) show_inspector: bool,
    pub(super) focus_pane: MapPane,
    pub(super) inspector_index: usize,

    pub(super) quick_dig_active: bool,
    pub(super) dig_modal: Option<DigModalState>,
    pub(super) link_modal: Option<LinkModalState>,
    pub(super) portal_modal: Option<PortalModalState>,
    pub(super) unlink_dialog: Option<UnlinkDialogState>,
    pub(super) quick_jump: Option<QuickJumpModal>,
    pub(super) area_picker: Option<AreaPickerState>,
    pub(super) help_modal: Option<Modal>,

    pub(super) pending_status: Option<String>,
    pub(super) last_click: Option<(String, Instant)>,
    drag_pan: Option<DragPanState>,
    pub(super) hit_rects: HitRects,
    pub(super) action: ScreenAction,
}

impl MapViewScreen {
    pub fn new(_content_path: PathBuf, registry: TemplateRegistry, _file_map: FileMap) -> Self {
        let mut screen = Self {
            baseline_registry: registry.clone(),
            registry,
            is_online: false,
            unsaved_rooms: HashSet::new(),
            active_area: String::new(),
            selected_room: None,
            active_z: 0,
            last_xy: (0, 0),
            layout: None,
            zoom: ZoomLevel::Pct100,
            camera_pan: (0, 0),
            camera_detached: false,
            show_inspector: true,
            focus_pane: MapPane::Canvas,
            inspector_index: 0,
            quick_dig_active: false,
            dig_modal: None,
            link_modal: None,
            portal_modal: None,
            unlink_dialog: None,
            quick_jump: None,
            area_picker: None,
            help_modal: None,
            pending_status: None,
            last_click: None,
            drag_pan: None,
            hit_rects: HitRects::default(),
            action: ScreenAction::None,
        };
        if let Some((spawn_area, spawn_room)) = screen.default_world_spawn() {
            screen.active_area = spawn_area.clone();
            screen.selected_room = Some((spawn_area, spawn_room));
        }
        screen.ensure_valid_selection();
        screen.rebuild_layout();
        screen.center_on_selected();
        screen
    }

    /// Updates the set of room IDs highlighted as having unsaved buffered changes.
    pub fn set_unsaved_rooms(&mut self, rooms: HashSet<String>) {
        self.unsaved_rooms = rooms;
    }

    /// Updates the saved baseline registry used to diff unsaved room edits.
    pub fn set_baseline_registry(&mut self, baseline: &TemplateRegistry) {
        self.baseline_registry = baseline.clone();
    }

    /// Finds the primary default spawn room (preferring top-level area + unrestricted spawn).
    fn default_world_spawn(&self) -> Option<(String, String)> {
        let mut area_ids = self.sorted_area_ids();
        // Top-level areas (no '.') before nested sub-areas
        area_ids.sort_by_key(|id| (id.contains('.'), id.clone()));

        // Pass 1: unrestricted spawn entry in a top-level (or any) area
        for area_id in &area_ids {
            if let Some(area) = self.registry.areas.get(area_id) {
                for sp in &area.spawns {
                    if sp.allowed_classes.is_empty()
                        && sp.allowed_races.is_empty()
                        && sp.allowed_alignments.is_empty()
                        && area.rooms.contains_key(&sp.room)
                    {
                        return Some((area_id.clone(), sp.room.clone()));
                    }
                }
            }
        }

        // Pass 2: any valid spawn entry
        for area_id in &area_ids {
            if let Some(area) = self.registry.areas.get(area_id) {
                for sp in &area.spawns {
                    if area.rooms.contains_key(&sp.room) {
                        return Some((area_id.clone(), sp.room.clone()));
                    }
                }
            }
        }

        None
    }

    /// Focuses the map on `room_key` (`"area:room"` or `"room"`).
    pub fn focus_room(&mut self, room_key: &str) {
        let target = if let Some((area, room)) = room_key.split_once(':') {
            self.registry
                .areas
                .get(area)
                .is_some_and(|a| a.rooms.contains_key(room))
                .then(|| (area.to_string(), room.to_string()))
        } else {
            self.sorted_area_ids().into_iter().find_map(|area_id| {
                self.registry.areas[&area_id]
                    .rooms
                    .contains_key(room_key)
                    .then(|| (area_id, room_key.to_string()))
            })
        };

        if let Some((area_id, room_id)) = target {
            self.active_area = area_id.clone();
            self.selected_room = Some((area_id, room_id.clone()));
            self.rebuild_layout();
            if let Some(placed) = self.layout.as_ref().and_then(|l| l.rooms.get(&room_id)) {
                self.active_z = placed.coord.2;
                self.last_xy = (placed.coord.0, placed.coord.1);
            }
            self.center_on_selected();
            self.inspector_index = 0;
        }
    }

    pub(super) fn switch_area(&mut self, area_id: &str) {
        if !self.registry.areas.contains_key(area_id) {
            return;
        }
        self.active_area = area_id.to_string();
        self.selected_room = None;
        self.rebuild_layout();
        self.select_default_room_for_area();
        self.center_on_selected();
        self.inspector_index = 0;
    }

    pub(super) fn rebuild_layout(&mut self) {
        self.ensure_valid_selection();
        if self.active_area.is_empty() {
            self.layout = None;
            return;
        }
        self.layout = build_area_layout(&self.registry, &self.active_area);
        if let Some(ref layout) = self.layout {
            if let Some((_, ref room_id)) = self.selected_room {
                if let Some(placed) = layout.rooms.get(room_id) {
                    self.active_z = placed.coord.2;
                    return;
                }
            }
            if !layout.floors.contains(&self.active_z) {
                self.active_z = if layout.floors.contains(&0) {
                    0
                } else {
                    layout.floors.first().copied().unwrap_or(0)
                };
            }
        }
    }

    pub(super) fn center_on_selected(&mut self) {
        self.camera_pan = (0, 0);
        self.camera_detached = false;
    }

    pub(super) fn set_notice(&mut self, msg: impl Into<String>) {
        self.pending_status = Some(msg.into());
    }

    fn ensure_valid_selection(&mut self) {
        if self.active_area.is_empty() || !self.registry.areas.contains_key(&self.active_area) {
            self.active_area = self.default_area_id().unwrap_or_default();
        }
        if self.active_area.is_empty() {
            self.selected_room = None;
            return;
        }
        let on_empty_floor = self.selected_room.is_none()
            && self.layout.as_ref().is_some_and(|l| {
                l.area_id == self.active_area && l.rooms_on_floor(self.active_z).is_empty()
            });
        if on_empty_floor {
            return;
        }
        let valid = self.selected_room.as_ref().is_some_and(|(a, r)| {
            a == &self.active_area
                && self
                    .registry
                    .areas
                    .get(a)
                    .is_some_and(|area| area.rooms.contains_key(r))
        });
        if !valid {
            self.select_default_room_for_area();
        }
    }

    fn select_default_room_for_area(&mut self) {
        let Some(area) = self.registry.areas.get(&self.active_area) else {
            self.selected_room = None;
            return;
        };
        let seed = area
            .spawns
            .iter()
            .find(|s| {
                s.allowed_classes.is_empty()
                    && s.allowed_races.is_empty()
                    && s.allowed_alignments.is_empty()
                    && area.rooms.contains_key(&s.room)
            })
            .or_else(|| {
                area.spawns
                    .iter()
                    .find(|s| area.rooms.contains_key(&s.room))
            })
            .map(|s| s.room.clone())
            .or_else(|| self.first_room_in_area(&self.active_area));
        self.selected_room = seed.map(|r| (self.active_area.clone(), r));
        if let Some((_, ref rid)) = self.selected_room {
            if let Some(z) = self
                .layout
                .as_ref()
                .and_then(|l| l.rooms.get(rid))
                .map(|r| r.coord.2)
            {
                self.active_z = z;
            }
        }
    }

    fn default_area_id(&self) -> Option<String> {
        let mut ids = self.sorted_area_ids();
        ids.sort_by_key(|id| (id.contains('.'), id.clone()));
        ids.iter()
            .find(|id| !self.registry.areas[*id].rooms.is_empty())
            .or_else(|| ids.first())
            .cloned()
    }

    fn first_room_in_area(&self, area_id: &str) -> Option<String> {
        let area = self.registry.areas.get(area_id)?;
        let mut ids: Vec<&String> = area.rooms.keys().collect();
        ids.sort();
        ids.first().map(|id| (*id).clone())
    }

    /// Returns the interactive entries (Exits, Portals, Orphans) displayed in the Inspector.
    pub(super) fn inspector_entries(&self) -> Vec<InspectorEntry> {
        let mut entries = Vec::new();
        if let Some((ref area_id, ref room_id)) = self.selected_room {
            if let Some(room) = self
                .registry
                .areas
                .get(area_id)
                .and_then(|a| a.rooms.get(room_id))
            {
                let mut sorted_exits: Vec<(&String, &oxide_core::templates::ExitTemplate)> =
                    room.exits.iter().collect();
                sorted_exits.sort_by_key(|(d, _)| {
                    let norm = normalize_dir(d);
                    let rank = ALL_DIRS
                        .iter()
                        .position(|&x| x == norm)
                        .unwrap_or(ALL_DIRS.len());
                    (rank, norm)
                });
                for (raw_dir, exit_tpl) in sorted_exits {
                    let (ta, tr) = split_room_ref(exit_tpl.dest(), area_id);
                    let is_broken = self
                        .registry
                        .areas
                        .get(&ta)
                        .and_then(|a| a.rooms.get(&tr))
                        .is_none();
                    entries.push(InspectorEntry::Exit {
                        dir: normalize_dir(raw_dir),
                        target_area: ta,
                        target_room: tr,
                        distance: exit_tpl.distance(),
                        is_broken,
                    });
                }

                for (idx, portal) in room.portals.iter().enumerate() {
                    let (ta, tr) = split_room_ref(&portal.dest, area_id);
                    let is_broken = self
                        .registry
                        .areas
                        .get(&ta)
                        .and_then(|a| a.rooms.get(&tr))
                        .is_none();
                    entries.push(InspectorEntry::Portal {
                        index: idx,
                        keyword: portal.keyword.clone(),
                        target_area: ta,
                        target_room: tr,
                        is_broken,
                    });
                }
            }
        }

        if let Some(ref layout) = self.layout {
            for orphan_id in &layout.orphans {
                entries.push(InspectorEntry::Orphan {
                    room_id: orphan_id.clone(),
                });
            }
        }

        entries
    }

    pub(super) fn open_dirs_for_selected(&self) -> Vec<String> {
        let Some((ref area_id, ref room_id)) = self.selected_room else {
            return ALL_DIRS.iter().map(|s| (*s).to_string()).collect();
        };
        let Some(room) = self
            .registry
            .areas
            .get(area_id)
            .and_then(|a| a.rooms.get(room_id))
        else {
            return ALL_DIRS.iter().map(|s| (*s).to_string()).collect();
        };
        let used: std::collections::HashSet<String> =
            room.exits.keys().map(|k| normalize_dir(k)).collect();
        ALL_DIRS
            .iter()
            .filter(|&&d| !used.contains(d))
            .map(|&d| d.to_string())
            .collect()
    }

    /// World-space anchor `(x, y, z)` around which the camera centers.
    pub(super) fn camera_anchor(&self) -> (i32, i32, i32) {
        if let Some(ref layout) = self.layout {
            if let Some((_, ref room_id)) = self.selected_room {
                if let Some(placed) = layout.rooms.get(room_id) {
                    if placed.coord.2 == self.active_z {
                        return placed.coord;
                    }
                }
            }
            let on_floor = layout.rooms_on_floor(self.active_z);
            if !on_floor.is_empty() {
                let sum_x: i32 = on_floor.iter().map(|r| r.coord.0).sum();
                let sum_y: i32 = on_floor.iter().map(|r| r.coord.1).sum();
                let n = on_floor.len() as i32;
                return (sum_x / n, sum_y / n, self.active_z);
            }
        }
        (0, 0, self.active_z)
    }

    pub(super) fn sorted_area_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.registry.areas.keys().cloned().collect();
        ids.sort();
        ids
    }
}

impl Screen for MapViewScreen {
    fn name(&self) -> &str {
        "Map View"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn modal_overlay_active(&self) -> bool {
        self.dig_modal.is_some()
            || self.link_modal.is_some()
            || self.portal_modal.is_some()
            || self.unlink_dialog.is_some()
            || self.quick_jump.is_some()
            || self.area_picker.is_some()
            || self.help_modal.is_some()
    }

    fn is_editing(&self) -> bool {
        self.dig_modal.is_some()
            || self.link_modal.is_some()
            || self.portal_modal.is_some()
            || self.quick_jump.is_some()
    }

    fn registry(&self) -> Option<&TemplateRegistry> {
        Some(&self.registry)
    }

    fn update_registry(&mut self, registry: &TemplateRegistry) {
        let was_empty = self.active_area.is_empty() && self.selected_room.is_none();
        self.registry = registry.clone();
        if was_empty {
            if let Some((spawn_area, spawn_room)) = self.default_world_spawn() {
                self.active_area = spawn_area.clone();
                self.selected_room = Some((spawn_area, spawn_room));
            }
            self.ensure_valid_selection();
            self.rebuild_layout();
            self.center_on_selected();
        } else {
            self.ensure_valid_selection();
            self.rebuild_layout();
        }
    }

    fn set_online(&mut self, online: bool) {
        self.is_online = online;
    }

    fn reload(&mut self) {
        self.rebuild_layout();
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.handle_key_impl(key)
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.render_impl(area, buf, mouse_pos);
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        self.handle_mouse_impl(mouse, area);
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
        let Some((area_id, room_id)) = self.selected_room.as_ref() else {
            return Vec::new();
        };
        let Some(room) = self
            .registry
            .areas
            .get(area_id)
            .and_then(|a| a.rooms.get(room_id))
        else {
            return Vec::new();
        };

        let mut cmds = Vec::new();
        let mut sorted_exits: Vec<(&String, &oxide_core::ExitTemplate)> =
            room.exits.iter().collect();
        sorted_exits.sort_by_key(|(dir, _)| dir.to_lowercase());
        for (dir, dest) in sorted_exits {
            let dest_str = dest.dest().to_string();
            cmds.push((
                format!("Go {dir} (to {dest_str})"),
                CommandAction::MoveToRoom(dest_str),
            ));
        }

        for portal in &room.portals {
            cmds.push((
                format!("Portal '{}' (to {})", portal.keyword, portal.dest),
                CommandAction::MoveToRoom(portal.dest.clone()),
            ));
        }

        for dir in self.open_dirs_for_selected() {
            cmds.push((format!("Dig {dir}"), CommandAction::DigRoom(dir)));
        }

        cmds
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        match action {
            CommandAction::MoveToRoom(dest) => {
                let default_area = self
                    .selected_room
                    .as_ref()
                    .map(|(a, _)| a.as_str())
                    .unwrap_or(&self.active_area);
                let (target_area, target_room) = split_room_ref(dest, default_area);
                if self
                    .registry
                    .areas
                    .get(&target_area)
                    .and_then(|a| a.rooms.get(&target_room))
                    .is_none()
                {
                    return Err(format!(
                        "Destination '{target_area}:{target_room}' not found"
                    ));
                }
                self.focus_room(&format!("{target_area}:{target_room}"));
                Ok(true)
            }
            CommandAction::DigRoom(dir) => {
                self.execute_quick_dig(&normalize_dir(dir))?;
                Ok(true)
            }
            CommandAction::ToggleHelp => {
                self.toggle_help_modal();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.action, ScreenAction::None)
    }

    fn take_status_message(&mut self) -> Option<String> {
        self.pending_status.take()
    }
}

/// Serializes `room` to canonical sorted-key TOML so line diffs are deterministic across `HashMap`s.
pub(super) fn serialize_room_canonical_toml(room: &RoomTemplate) -> String {
    toml::Value::try_from(room)
        .ok()
        .and_then(|v| toml::to_string_pretty(&v).ok())
        .or_else(|| toml::to_string_pretty(room).ok())
        .unwrap_or_default()
}
