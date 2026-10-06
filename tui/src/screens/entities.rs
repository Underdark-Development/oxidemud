use oxide_core::templates::TemplateRegistry;
use oxide_core::templates::{
    AffixDef, AppearanceBounds, AreaTemplate, ClassAttributeMods, ClassTemplate, DeityPolicy,
    HealthBounds, ItemTemplate, LootTable, MobTemplate, PassiveDef, QuestDef, QuestRewards,
    RaceAttributes, RaceTemplate, RoomContent, RoomTemplate, SetDef, StanceDef, WalletAmount,
};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Color, Modifier as RatModifier, Style},
    widgets::{Block, Borders, Widget},
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{entity_inspector::EntityInspectorScreen, has_action_modifier, EntityContext, Screen};
use crate::components::{CommandAction, ScrollState, Tree};
use crate::content::{self, FileMap};
use crate::theme;

mod tree_builder;
use oxide_core::format::preview;
use oxide_core::format::RichText;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteSyncState {
    Local,
    Syncing,
    Synced { count: usize },
    Disconnected { count: usize },
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Tree,
    Detail,
}

#[derive(Debug, Clone)]
pub struct RemoteFileInfo {
    pub path: String,
    pub category: String,
    pub size_bytes: u64,
    pub modified: u64,
}

#[derive(Debug, Clone)]
pub struct NodeInfo {
    pub category: String,
    pub id: String,
}

struct PreviewState {
    title: String,
    content: RichText,
}

pub struct EntitiesScreen {
    tree: Tree<NodeInfo>,
    content_path: PathBuf,
    pub registry: TemplateRegistry,
    pub working_registry: TemplateRegistry,
    file_map: FileMap,
    scrollbar: ScrollState,
    last_click: Option<(Instant, usize)>,
    pub detail: Option<EntityInspectorScreen>,
    pub focus: Focus,
    sidebar_focused: bool,
    show_help: bool,
    search: Option<String>,
    search_focus: bool,
    preview: Option<PreviewState>,
    /// (category, id) -> raw TOML content for entities not yet written to disk.
    draft_data: HashMap<(String, String), String>,
    /// Entities with in-memory edits not yet saved to disk.
    unsaved: HashSet<(String, String)>,
    /// Remote file catalog received via content.list RPC endpoint.
    pub remote_catalog: Option<HashMap<String, RemoteFileInfo>>,
    /// Remote synchronization and connection state.
    pub sync_state: RemoteSyncState,
    /// Pending action to be taken by App event loop.
    pub pending_action: crate::screens::ScreenAction,
    /// Set whenever `draft_data` changes so the App can persist the sidecar.
    drafts_dirty: bool,
}

impl EntitiesScreen {
    pub fn new(content_path: PathBuf) -> Self {
        let (registry, file_map) = content::load_templates(&content_path);
        Self::new_shared(content_path, registry, file_map)
    }

    pub fn new_shared(
        content_path: PathBuf,
        registry: TemplateRegistry,
        file_map: FileMap,
    ) -> Self {
        let mut screen = EntitiesScreen {
            tree: Tree::new(Vec::new()),
            content_path,
            working_registry: registry.clone(),
            registry,
            file_map,
            scrollbar: ScrollState::new(),
            last_click: None,
            detail: None,
            focus: Focus::Tree,
            sidebar_focused: false,
            show_help: false,
            search: None,
            search_focus: false,
            preview: None,
            draft_data: HashMap::new(),
            unsaved: HashSet::new(),
            remote_catalog: None,
            sync_state: RemoteSyncState::Local,
            pending_action: crate::screens::ScreenAction::None,
            drafts_dirty: false,
        };
        screen.rebuild_tree();
        screen
    }

    pub fn is_online(&self) -> bool {
        matches!(
            self.sync_state,
            RemoteSyncState::Syncing
                | RemoteSyncState::Synced { .. }
                | RemoteSyncState::Disconnected { .. }
        )
    }

    pub fn set_online_status(&mut self, connected: bool) {
        match (&self.sync_state, connected) {
            (RemoteSyncState::Local, true) => {
                self.sync_state = RemoteSyncState::Syncing;
            }
            (RemoteSyncState::Synced { count }, false) => {
                self.sync_state = RemoteSyncState::Disconnected { count: *count };
            }
            (RemoteSyncState::Syncing, false) => {
                self.sync_state = RemoteSyncState::Disconnected { count: 0 };
            }
            (RemoteSyncState::Disconnected { count }, true) => {
                self.sync_state = RemoteSyncState::Synced { count: *count };
            }
            _ => {}
        }
    }

    pub fn set_sync_error(&mut self, err: String) {
        self.sync_state = RemoteSyncState::Error(err);
    }

    /// Inserts a draft and marks the sidecar dirty for persistence.
    fn insert_draft(&mut self, cat: String, id: String, toml: String) {
        self.draft_data.insert((cat, id), toml);
        self.drafts_dirty = true;
    }

    /// Removes a draft and marks the sidecar dirty for persistence.
    fn remove_draft(&mut self, cat: &str, id: &str) {
        self.draft_data.remove(&(cat.to_string(), id.to_string()));
        self.drafts_dirty = true;
    }

    /// Merges persisted drafts from a previous session into the working copy.
    pub fn restore_drafts(&mut self, drafts: BTreeMap<String, String>) {
        for (key, toml) in drafts {
            let Some((cat, id)) = key.split_once('/') else {
                continue;
            };
            let cat = cat.to_string();
            let id = id.to_string();
            insert_draft_into_registry(&mut self.registry, &cat, &id, &toml);
            insert_draft_into_registry(&mut self.working_registry, &cat, &id, &toml);
            self.draft_data.insert((cat, id), toml);
        }
        if !self.draft_data.is_empty() {
            self.rebuild_tree();
        }
    }

    /// Returns `true` if drafts changed since the last persistence.
    pub fn take_drafts_dirty(&mut self) -> bool {
        std::mem::take(&mut self.drafts_dirty)
    }

    /// Serializes the current draft set as `"{category}/{id}" -> TOML`.
    pub fn drafts_map(&self) -> BTreeMap<String, String> {
        self.draft_data
            .iter()
            .map(|((cat, id), toml)| (format!("{cat}/{id}"), toml.clone()))
            .collect()
    }

    /// Returns the connection/sync badge label and color for the header row.
    /// Empty label means no badge is shown (offline local mode).
    fn sync_badge_text(&self) -> (String, Color) {
        match &self.sync_state {
            RemoteSyncState::Local => (String::new(), theme::FG_MUTED),
            RemoteSyncState::Syncing => (" SYNCING… ".to_string(), theme::WARNING),
            RemoteSyncState::Synced { count } => (format!(" SYNCED ({count}) "), theme::POSITIVE),
            RemoteSyncState::Disconnected { count } => {
                (format!(" DISCONNECTED ({count}) "), theme::DANGER)
            }
            RemoteSyncState::Error(_) => (" SYNC ERROR ".to_string(), theme::DANGER),
        }
    }

    pub fn apply_remote_content(&mut self, files: Vec<(String, String)>) {
        self.sync_detail_changes();
        let count = files.len();
        let load = crate::content::load_registry_from_memory(&files);

        // Snapshot existing working registry, drafts, and unsaved edits
        let old_working = self.working_registry.clone();
        let preserved_unsaved = self.unsaved.clone();
        let preserved_drafts = self.draft_data.clone();

        // Update server baseline and file map
        self.registry = load.registry.clone();
        self.file_map = load.file_map;

        // Initialize new working registry from remote baseline
        let mut new_working = load.registry;

        // 1. Re-insert preserved drafts into working copy
        for ((cat, id), toml_str) in &preserved_drafts {
            insert_draft_into_registry(&mut new_working, cat, id, toml_str);
        }

        // 2. Re-apply preserved unsaved modifications from old working copy
        for (cat, id) in &preserved_unsaved {
            copy_entity_between_registries(&old_working, &mut new_working, cat, id);
        }

        self.working_registry = new_working;
        self.draft_data = preserved_drafts;
        self.unsaved = preserved_unsaved;
        self.sync_state = RemoteSyncState::Synced { count };
        self.rebuild_tree();

        // 3. Maintain open detail inspector if present
        if let Some(detail) = self.detail.take() {
            let cat = detail.category;
            let id = detail.template_id;
            let was_dirty = detail.dirty;
            let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
            if entity_exists_in_registry(&self.working_registry, &cat, &id) {
                let mut new_detail = EntityInspectorScreen::new(
                    self.working_registry.clone(),
                    cat,
                    id,
                    self.file_map.clone(),
                    Some(self.content_path.clone()),
                    is_draft,
                );
                if was_dirty {
                    new_detail.dirty = true;
                }
                self.detail = Some(new_detail);
            } else {
                self.focus = Focus::Tree;
            }
        }
    }

    /// Reverts unsaved changes on the currently selected or inspected entity,
    /// restoring it to the server/disk baseline (or removing it if it's an unsaved draft).
    pub fn revert_current_entity(&mut self) -> Result<bool, String> {
        let (cat, id) = if let Some(ref detail) = self.detail {
            (detail.category.clone(), detail.template_id.clone())
        } else if let Some(data) = self.tree.selected_data() {
            (data.category.clone(), data.id.clone())
        } else {
            return Err("No entity selected to revert".to_string());
        };

        if cat.is_empty() || id.is_empty() {
            return Err("No entity selected to revert".to_string());
        }

        let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
        if is_draft {
            self.remove_draft(&cat, &id);
            self.unsaved.remove(&(cat.clone(), id.clone()));
            remove_from_registry(&mut self.working_registry, &cat, &id);
            self.detail = None;
            self.focus = Focus::Tree;
            self.rebuild_tree();
            return Ok(true);
        }

        let was_unsaved = self.unsaved.remove(&(cat.clone(), id.clone()));
        let was_dirty = self.detail.as_ref().map(|d| d.dirty).unwrap_or(false);

        if !was_unsaved && !was_dirty {
            return Ok(false);
        }

        // Restore pristine version from self.registry into self.working_registry
        copy_entity_between_registries(&self.registry, &mut self.working_registry, &cat, &id);

        if let Some(ref detail) = self.detail {
            if detail.category == cat && detail.template_id == id {
                let new_detail = EntityInspectorScreen::new(
                    self.working_registry.clone(),
                    cat.clone(),
                    id.clone(),
                    self.file_map.clone(),
                    Some(self.content_path.clone()),
                    false,
                );
                self.detail = Some(new_detail);
            }
        }
        self.rebuild_tree();
        Ok(true)
    }

    pub fn commit_saved_entity(&mut self, cat: &str, id: &str) {
        if let Some(ref mut detail) = self.detail {
            if detail.category == cat && detail.template_id == id {
                detail.apply_changes(&mut self.working_registry);
                detail.dirty = false;
            }
        }
        copy_entity_between_registries(&self.working_registry, &mut self.registry, cat, id);
        self.unsaved.remove(&(cat.to_string(), id.to_string()));
        self.remove_draft(cat, id);
        self.rebuild_tree();
    }

    pub fn get_displayed_modified_room(&self, room_id: &str) -> Option<&RoomTemplate> {
        if let Some(room) = self.detail.as_ref().and_then(|d| d.working_room(room_id)) {
            return Some(room);
        }
        if self
            .unsaved
            .contains(&("rooms".to_string(), room_id.to_string()))
        {
            return self
                .working_registry
                .areas
                .values()
                .find_map(|a| a.rooms.get(room_id));
        }
        None
    }

    pub fn apply_remote_catalog(&mut self, files: Vec<RemoteFileInfo>) {
        let mut map = HashMap::new();
        for file in files {
            map.insert(file.path.clone(), file);
        }
        self.remote_catalog = Some(map);
    }

    pub fn reload_from_disk(&mut self) {
        self.sync_detail_changes();
        let saved_drafts = std::mem::take(&mut self.draft_data);
        let preserved_unsaved = std::mem::take(&mut self.unsaved);
        let old_working = self.working_registry.clone();
        let (mut registry, file_map) = content::load_templates(&self.content_path);
        // Re-insert draft entities into the new registry
        for ((cat, id), toml_str) in &saved_drafts {
            insert_draft_into_registry(&mut registry, cat, id, toml_str);
        }
        // Re-apply preserved unsaved modifications on top of the disk baseline
        for (cat, id) in &preserved_unsaved {
            copy_entity_between_registries(&old_working, &mut registry, cat, id);
        }
        self.registry = registry.clone();
        self.working_registry = registry;
        self.file_map = file_map;
        self.draft_data = saved_drafts;
        self.unsaved = preserved_unsaved;
        self.sync_state = RemoteSyncState::Local;
        // Maintain open detail inspector if present
        if let Some(detail) = self.detail.take() {
            let cat = detail.category;
            let id = detail.template_id;
            let was_dirty = detail.dirty;
            let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
            if entity_exists_in_registry(&self.working_registry, &cat, &id) {
                let mut new_detail = EntityInspectorScreen::new(
                    self.working_registry.clone(),
                    cat,
                    id,
                    self.file_map.clone(),
                    Some(self.content_path.clone()),
                    is_draft,
                );
                if was_dirty {
                    new_detail.dirty = true;
                }
                self.detail = Some(new_detail);
            } else {
                self.focus = Focus::Tree;
            }
        }
        self.show_help = false;
        self.search = None;
        self.search_focus = false;
        self.rebuild_tree();
    }

    pub fn registry(&self) -> &TemplateRegistry {
        &self.registry
    }

    fn tree_width_pct(&self, area_width: u16) -> u16 {
        (area_width * 25 / 100).clamp(20, 35)
    }

    fn sync_detail_changes(&mut self) {
        if let Some(ref mut detail) = self.detail {
            if detail.dirty {
                let old_id = detail.template_id.clone();
                detail.apply_changes(&mut self.working_registry);
                let renamed = detail.template_id != old_id;
                if renamed {
                    self.unsaved
                        .remove(&(detail.category.clone(), old_id.clone()));
                    self.draft_data.remove(&(detail.category.clone(), old_id));
                    self.drafts_dirty = true;
                }
                let inserted = self
                    .unsaved
                    .insert((detail.category.clone(), detail.template_id.clone()));
                if inserted || renamed {
                    self.rebuild_tree();
                }
            }
        }
    }

    fn open_detail(&mut self, category: String, template_id: String) {
        if let Some(ref detail) = self.detail {
            if detail.category == category && detail.template_id == template_id {
                self.focus = Focus::Detail;
                return;
            }
        }
        self.sync_detail_changes();
        let is_draft = self
            .draft_data
            .contains_key(&(category.clone(), template_id.clone()));
        let is_dirty = self
            .unsaved
            .contains(&(category.clone(), template_id.clone()));
        let mut detail = EntityInspectorScreen::new(
            self.working_registry.clone(),
            category,
            template_id,
            self.file_map.clone(),
            Some(self.content_path.clone()),
            is_draft,
        );
        if is_dirty {
            detail.dirty = true;
        }
        self.detail = Some(detail);
        self.focus = Focus::Detail;
    }

    fn create_new_entity(&mut self, category: &str, context_id: Option<&str>) {
        let category = normalize_category(category);
        // Shared-file categories (socials/weather/motd/banner) have no per-ID
        // templates, so there is nothing to create.
        if crate::screens::entity_inspector::is_raw_content_category(category) {
            return;
        }
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let stem = category.strip_suffix('s').unwrap_or(category);
        let id = format!("{stem}_{ts}");

        let toml_str = match generate_default_content(category, &id) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("failed to generate default content for {category}/{id}: {e}");
                return;
            }
        };

        // For rooms, directly insert into the parent area instead of
        // insert_draft_into_registry (which can't handle area-less rooms).
        if category == "rooms" {
            if let Some(area_id) = context_id {
                if let Ok(mut room) =
                    toml::from_str::<oxide_core::templates::RoomTemplate>(&toml_str)
                {
                    room.area = area_id.to_string();
                    if let Ok(new_toml) = toml::to_string_pretty(&room) {
                        if let Some(area) = self.registry.areas.get_mut(area_id) {
                            area.rooms.insert(id.clone(), room.clone());
                            self.insert_draft(category.to_string(), id.clone(), new_toml);
                        }
                        if let Some(area) = self.working_registry.areas.get_mut(area_id) {
                            area.rooms.insert(id.clone(), room);
                        }
                    }
                }
            }
        } else {
            insert_draft_into_registry(&mut self.registry, category, &id, &toml_str);
            insert_draft_into_registry(&mut self.working_registry, category, &id, &toml_str);
            self.insert_draft(category.to_string(), id.clone(), toml_str);
        }

        self.rebuild_tree();
        self.open_detail(category.to_string(), id);
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::ALT)
            || key.modifiers.contains(KeyModifiers::SUPER)
        {
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.search = None;
                self.search_focus = false;
                self.rebuild_tree();
            }
            KeyCode::Enter => {
                self.search_focus = false;
            }
            KeyCode::Backspace => {
                if let Some(ref mut s) = self.search {
                    s.pop();
                }
                self.rebuild_tree();
            }
            KeyCode::Char(c) if !c.is_control() && !has_action_modifier(&key) => {
                self.search.get_or_insert_with(String::new).push(c);
                self.rebuild_tree();
            }
            _ => {}
        }
    }

    fn handle_tree_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.tree.select_prev(),
            KeyCode::Down => self.tree.select_next(),
            KeyCode::Enter => {
                if let Some(data) = self.tree.selected_data() {
                    if !data.id.is_empty() && data.category != "areas_folder" {
                        self.open_detail(data.category.clone(), data.id.clone());
                    } else if let Some(idx) = self.tree.selected {
                        if let Some((_, node)) = self.tree.flatten().get(idx) {
                            if !node.is_leaf() {
                                self.tree.toggle_selected();
                            }
                        }
                    }
                }
            }
            KeyCode::Right => {
                if let Some(idx) = self.tree.selected {
                    if let Some((_, node)) = self.tree.flatten().get(idx) {
                        if !node.is_leaf() && node.collapsed {
                            self.tree.toggle_selected();
                        }
                    }
                }
            }
            KeyCode::Left => {
                if let Some(idx) = self.tree.selected {
                    if let Some((_, node)) = self.tree.flatten().get(idx) {
                        if !node.is_leaf() && !node.collapsed {
                            self.tree.toggle_selected();
                        }
                    }
                }
            }
            KeyCode::Char('n') if key.modifiers == KeyModifiers::CONTROL => {
                let node_info = self.tree.selected_data().cloned();
                if let Some(info) = node_info {
                    if info.id.is_empty() {
                        self.create_new_entity("items", None);
                    } else if info.category == "areas"
                        || info.category == "areas_folder"
                        || info.category == "rooms"
                    {
                        let area_id = if info.category == "areas" || info.category == "areas_folder"
                        {
                            Some(info.id.clone())
                        } else {
                            self.working_registry
                                .areas
                                .iter()
                                .find(|(_, a)| a.rooms.contains_key(&info.id))
                                .map(|(id, _)| id.clone())
                        };
                        if let Some(aid) = area_id {
                            self.create_new_entity("rooms", Some(&aid));
                        }
                    } else {
                        self.create_new_entity(&info.category, None);
                    }
                }
            }
            KeyCode::Char('/') if !has_action_modifier(&key) => {
                self.search_focus = true;
                self.search = Some(String::new());
                self.rebuild_tree();
            }
            _ => {}
        }
    }

    fn handle_detail_key(&mut self, key: KeyEvent) {
        let mut deleted_data = None;
        if let Some(ref mut detail) = self.detail {
            detail.handle_key(key);
            if detail.deleted {
                deleted_data = Some((
                    detail.category.clone(),
                    detail.template_id.clone(),
                    detail.is_draft,
                ));
            }
        }
        if let Some((cat, id, is_draft)) = deleted_data {
            self.apply_detail_deletion(&cat, &id, is_draft);
        }
        self.sync_detail_changes();
    }

    /// Apply the post-delete bookkeeping shared by keyboard and mouse deletes:
    /// clears the open detail, drops unsaved/draft state, and removes the
    /// entity from disk (local or remote).
    fn apply_detail_deletion(&mut self, cat: &str, id: &str, is_draft: bool) {
        self.detail = None;
        self.unsaved.remove(&(cat.to_string(), id.to_string()));
        if is_draft {
            // Remove from registry and drafts without reloading disk
            self.remove_draft(cat, id);
            remove_from_registry(&mut self.working_registry, cat, id);
            remove_from_registry(&mut self.registry, cat, id);
            self.rebuild_tree();
        } else if self.is_online() {
            let area_id = if cat == "rooms" {
                find_room_area(&self.registry, id)
                    .or_else(|| find_room_area(&self.working_registry, id))
                    .unwrap_or("")
            } else {
                ""
            };
            let lookup = if cat == "rooms" {
                format!("{area_id}:{id}")
            } else {
                id.to_string()
            };
            let raw_path = if let Some(path) = self.file_map.get(cat).and_then(|m| m.get(&lookup)) {
                path.to_string_lossy().to_string()
            } else {
                construct_fallback_path(cat, id, area_id)
            };
            let rel_path = clean_remote_path(&raw_path, &self.content_path);
            self.pending_action = crate::screens::ScreenAction::RpcCall {
                method: "content.delete".to_string(),
                params: serde_json::json!({
                    "path": rel_path,
                    "confirm": true,
                }),
                description: format!(
                    "delete remote entity {}",
                    crate::content::display_ref(cat, id)
                ),
            };
            remove_from_registry(&mut self.working_registry, cat, id);
            remove_from_registry(&mut self.registry, cat, id);
            self.rebuild_tree();
        } else {
            self.reload_from_disk();
        }
        self.focus = Focus::Tree;
    }

    fn handle_tree_mouse(&mut self, mouse: MouseEvent, area: Rect, _tree_width: u16) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.tree.scroll_up(),
            MouseEventKind::ScrollDown => self.tree.scroll_down(),
            MouseEventKind::Down(MouseButton::Left) => {
                let row_in_tree = mouse.row.saturating_sub(area.y) as usize;
                let idx = row_in_tree.saturating_add(self.tree.scroll.offset);
                if idx < self.tree.flatten().len() {
                    if let Some((t, last_idx)) = self.last_click {
                        if last_idx == idx && t.elapsed() < Duration::from_millis(400) {
                            self.last_click = None;
                            self.tree.selected = Some(idx);
                            self.tree.toggle_selected();
                            return;
                        }
                    }
                    self.last_click = Some((Instant::now(), idx));
                    self.tree.selected = Some(idx);
                    if let Some(data) = self.tree.selected_data() {
                        if !data.id.is_empty() && data.category != "areas_folder" {
                            self.open_detail(data.category.clone(), data.id.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn render_help(&self, area: Rect, buf: &mut Buffer) {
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
            "  Ctrl+S     Save entity",
            "  Ctrl+N     Create new entity",
            "  Ctrl+R     Reload / sync (online)",
            "  Ctrl+B     Toggle sidebar",
            "  Ctrl+1-9   Switch screens",
            "  Ctrl+D     Quit",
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

    fn rich_text_to_ratatui_style(seg: &oxide_core::format::Segment) -> Style {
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

    fn rich_text_to_buf(rt: &RichText, buf: &mut Buffer, x: u16, y: u16, max_w: u16, max_h: u16) {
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

    fn show_preview(&mut self, title: String, content: RichText) {
        self.preview = Some(PreviewState { title, content });
    }

    fn render_preview(&self, area: Rect, buf: &mut Buffer) {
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

    fn selected_entity_name(&self) -> Option<String> {
        let data = self.tree.selected_data()?;
        if data.id.is_empty() {
            return None;
        }
        if data.category == "areas" {
            return self
                .working_registry
                .areas
                .get(&data.id)
                .map(|a| a.name.clone());
        }
        if data.category == "rooms" {
            for area in self.working_registry.areas.values() {
                if let Some(room) = area.rooms.get(&data.id) {
                    return Some(room.name.clone());
                }
            }
            return None;
        }
        match data.category.as_str() {
            "mobs" => self
                .working_registry
                .mobs
                .get(&data.id)
                .map(|m| m.name.clone()),
            "items" => self
                .working_registry
                .items
                .get(&data.id)
                .map(|i| i.name.clone()),
            "quests" => self
                .working_registry
                .quests
                .get(&data.id)
                .map(|q| q.name.clone()),
            "factions" => self
                .working_registry
                .factions
                .get(&data.id)
                .map(|f| f.name.clone()),
            "recipes" => self
                .working_registry
                .recipes
                .get(&data.id)
                .map(|r| r.name.clone()),
            "races" => self
                .working_registry
                .races
                .get(&data.id)
                .map(|r| r.name.clone()),
            "classes" => self
                .working_registry
                .classes
                .get(&data.id)
                .map(|c| c.name.clone()),
            "skills" => self
                .working_registry
                .skills
                .get(&data.id)
                .map(|s| s.name.clone()),
            "stances" => self
                .working_registry
                .stances
                .get(&data.id)
                .map(|s| s.name.clone()),
            "sets" => self
                .working_registry
                .sets
                .get(&data.id)
                .map(|s| s.name.clone()),
            "affixes" => self
                .working_registry
                .affixes
                .get(&data.id)
                .map(|a| a.name.clone()),
            "passives" => self
                .working_registry
                .passives
                .get(&data.id)
                .map(|p| p.name.clone()),
            _ => None,
        }
    }
}

fn normalize_category(category: &str) -> &str {
    const MAP: &[(&str, &str)] = &[
        ("class", "classes"),
        ("race", "races"),
        ("skill", "skills"),
        ("stance", "stances"),
        ("set", "sets"),
        ("affix", "affixes"),
        ("passive", "passives"),
        ("item", "items"),
        ("mob", "mobs"),
        ("room", "rooms"),
        ("area", "areas"),
        ("quest", "quests"),
        ("faction", "factions"),
        ("recipe", "recipes"),
        ("shop", "shops"),
        ("deity", "deities"),
        ("social", "socials"),
    ];
    for (s, p) in MAP {
        if *s == category {
            return p;
        }
    }
    category
}

fn generate_default_content(
    category: &str,
    id: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let content = match category {
        "recipes" => toml::to_string_pretty(&oxide_core::RecipeDef {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            station: None,
            skill_requirement: None,
            difficulty: 1,
            materials: Vec::new(),
            result: oxide_core::RecipeResult {
                template_id: String::new(),
                quantity: 1,
            },
            success_chance: 95,
            quality_scaling: false,
            script: None,
        })?,
        "factions" => toml::to_string_pretty(&oxide_core::FactionDef {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            starting_standing: 0,
            min_standing: -10000,
            max_standing: 10000,
            ranks: Vec::new(),
            relationships: std::collections::HashMap::new(),
            aggro_below: -500,
        })?,
        "quests" => toml::to_string_pretty(&QuestDef {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            level_requirement: 1,
            repeatable: false,
            auto_complete: false,
            giver_npc: None,
            turn_in_npc: None,
            prerequisites: Vec::new(),
            objectives: Vec::new(),
            rewards: QuestRewards {
                xp: 0,
                gold: 0,
                items: Vec::new(),
                faction: Vec::new(),
            },
            scripts: None,
            params: HashMap::new(),
        })?,
        "items" => toml::to_string_pretty(&ItemTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            item_type: "misc".to_string(),
            subtype: String::new(),
            rarity: "common".to_string(),
            quality: "standard".to_string(),
            level_requirement: 1,
            weight: 1.0,
            value: 0,
            flags: Vec::new(),
            allowed_classes: Vec::new(),
            allowed_races: Vec::new(),
            allowed_alignments: Vec::new(),
            requires_skill: None,
            weapon: None,
            equipment: None,
            set: None,
            triggers: Vec::new(),
            params: HashMap::new(),
            ..Default::default()
        })?,
        "mobs" => toml::to_string_pretty(&MobTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            short_desc: String::new(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 10,
                max: 10,
            },
            armor: 0,
            damage: None,
            damage_type: None,
            race: None,
            size: "medium".to_string(),
            equipment: Vec::new(),
            xp_value: 0,
            loot: LootTable::default(),
            ai_mode: "idle".to_string(),
            patrol_route: Vec::new(),
            wander_rooms: Vec::new(),
            wander_area: false,
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: Vec::new(),
            faction: None,
            faction_standing: 0,
            trainer_types: Vec::new(),
            languages: Vec::new(),
            shop: None,
            friendly: false,
            banker: false,
            skills: Vec::new(),
            scripts: Vec::new(),
            params: HashMap::new(),
        })?,
        "races" => toml::to_string_pretty(&RaceTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            attributes: RaceAttributes::default(),
            allowed_classes: Vec::new(),
            allowed_alignments: Vec::new(),
            racial_abilities: Vec::new(),
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_default: 20,
            age_max: 100,
            params: HashMap::new(),
        })?,
        "classes" => toml::to_string_pretty(&ClassTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            hit_die: 8,
            attribute_mods: ClassAttributeMods::default(),
            bab: "poor".to_string(),
            fort_save: "poor".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: Vec::new(),
            allowed_alignments: Vec::new(),
            auto_skills: Vec::new(),
            params: HashMap::new(),
            skill_pool: Vec::new(),
            starting_skill_slots: 3,
            starting_items: Vec::new(),
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            prestige: false,
            prestige_gate: None,
        })?,
        "skills" => toml::to_string_pretty(&oxide_core::SkillDef::new(
            id,
            id,
            "",
            oxide_core::SkillType::Combat,
        ))?,
        "stances" => toml::to_string_pretty(&StanceDef {
            id: id.to_string(),
            name: id.to_string(),
            ac_bonus: 0,
            attack_penalty: 0,
            damage_bonus: 0,
            ac_penalty: 0,
            min_level: 1,
            params: HashMap::new(),
        })?,
        "sets" => toml::to_string_pretty(&SetDef {
            id: id.to_string(),
            name: id.to_string(),
            bonuses: Vec::new(),
            params: HashMap::new(),
        })?,
        "affixes" => toml::to_string_pretty(&AffixDef {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            affix_type: "prefix".to_string(),
            element: None,
            amount: None,
            stat: None,
            quality_min: "common".to_string(),
            slot: Vec::new(),
            weight: 1,
            params: HashMap::new(),
        })?,
        "passives" => toml::to_string_pretty(&PassiveDef {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            effects: Vec::new(),
            params: HashMap::new(),
        })?,
        "areas" => toml::to_string_pretty(&AreaTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
            rooms: HashMap::new(),
        })?,
        "rooms" => toml::to_string_pretty(&RoomTemplate {
            id: id.to_string(),
            area: String::new(),
            name: id.to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: RoomContent::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        })?,
        "shops" => toml::to_string_pretty(&oxide_core::templates::ShopTemplate {
            id: id.to_string(),
            name: id.to_string(),
            buy_rate: 1.0,
            sell_rate: 1.0,
            restock_secs: 300,
            inventory: Vec::new(),
            buy_types: Vec::new(),
            price_mods: HashMap::new(),
            params: HashMap::new(),
        })?,
        "deities" => toml::to_string_pretty(&oxide_core::templates::DeityTemplate {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            alignment: None,
            symbol: String::new(),
            favored_weapon: None,
            tenets: Vec::new(),
            domains: Vec::new(),
            allowed_races: Vec::new(),
            allowed_classes: Vec::new(),
            allowed_alignments: Vec::new(),
            prayer_effect: None,
            params: HashMap::new(),
        })?,
        _ => return Err(format!("unknown category: {category}").into()),
    };
    Ok(content)
}

/// Parse a raw TOML string into the proper struct and insert into the registry.
pub(super) fn insert_draft_into_registry(
    registry: &mut TemplateRegistry,
    category: &str,
    id: &str,
    toml_str: &str,
) {
    match category {
        "quests" => {
            if let Ok(t) = toml::from_str::<QuestDef>(toml_str) {
                registry.quests.insert(id.to_string(), t);
            }
        }
        "factions" => {
            if let Ok(t) = toml::from_str::<oxide_core::FactionDef>(toml_str) {
                registry.factions.insert(id.to_string(), t);
            }
        }
        "recipes" => {
            if let Ok(t) = toml::from_str::<oxide_core::RecipeDef>(toml_str) {
                registry.recipes.insert(id.to_string(), t);
            }
        }
        "items" => {
            if let Ok(t) = toml::from_str::<ItemTemplate>(toml_str) {
                registry.items.insert(id.to_string(), t);
            }
        }
        "mobs" => {
            if let Ok(t) = toml::from_str::<MobTemplate>(toml_str) {
                registry.mobs.insert(id.to_string(), t);
            }
        }
        "races" => {
            if let Ok(t) = toml::from_str::<RaceTemplate>(toml_str) {
                registry.races.insert(id.to_string(), t);
            }
        }
        "classes" => {
            if let Ok(t) = toml::from_str::<ClassTemplate>(toml_str) {
                registry.classes.insert(id.to_string(), t);
            }
        }
        "skills" => {
            if let Ok(t) = toml::from_str::<oxide_core::SkillDef>(toml_str) {
                registry.skills.insert(id.to_string(), t);
            }
        }
        "stances" => {
            if let Ok(t) = toml::from_str::<StanceDef>(toml_str) {
                registry.stances.insert(id.to_string(), t);
            }
        }
        "sets" => {
            if let Ok(t) = toml::from_str::<SetDef>(toml_str) {
                registry.sets.insert(id.to_string(), t);
            }
        }
        "affixes" => {
            if let Ok(t) = toml::from_str::<AffixDef>(toml_str) {
                registry.affixes.insert(id.to_string(), t);
            }
        }
        "passives" => {
            if let Ok(t) = toml::from_str::<PassiveDef>(toml_str) {
                registry.passives.insert(id.to_string(), t);
            }
        }
        "areas" => {
            if let Ok(t) = toml::from_str::<AreaTemplate>(toml_str) {
                registry.areas.insert(id.to_string(), t);
            }
        }
        "shops" => {
            if let Ok(t) = toml::from_str::<oxide_core::templates::ShopTemplate>(toml_str) {
                registry.shops.insert(id.to_string(), t);
            }
        }
        "deities" => {
            if let Ok(t) = toml::from_str::<oxide_core::templates::DeityTemplate>(toml_str) {
                registry.deities.insert(id.to_string(), t);
            }
        }
        "rooms" => {
            if let Ok(room) = toml::from_str::<RoomTemplate>(toml_str) {
                let area_id = room.area.clone();
                if !area_id.is_empty() {
                    if let Some(area) = registry.areas.get_mut(&area_id) {
                        area.rooms.insert(id.to_string(), room);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Remove an entity from the in-memory registry (used for draft deletion).
pub(crate) fn remove_from_registry(registry: &mut TemplateRegistry, category: &str, id: &str) {
    match category {
        "quests" => {
            registry.quests.remove(id);
        }
        "factions" => {
            registry.factions.remove(id);
        }
        "recipes" => {
            registry.recipes.remove(id);
        }
        "items" => {
            registry.items.remove(id);
        }
        "mobs" => {
            registry.mobs.remove(id);
        }
        "races" => {
            registry.races.remove(id);
        }
        "classes" => {
            registry.classes.remove(id);
        }
        "skills" => {
            registry.skills.remove(id);
        }
        "stances" => {
            registry.stances.remove(id);
        }
        "sets" => {
            registry.sets.remove(id);
        }
        "affixes" => {
            registry.affixes.remove(id);
        }
        "passives" => {
            registry.passives.remove(id);
        }
        "areas" => {
            registry.areas.remove(id);
        }
        "shops" => {
            registry.shops.remove(id);
        }
        "deities" => {
            registry.deities.remove(id);
        }
        "rooms" => {
            for area in registry.areas.values_mut() {
                area.rooms.remove(id);
            }
        }
        _ => {}
    }
}

/// Copy a single entity template from `src` registry into `dst` registry.
pub(crate) fn copy_entity_between_registries(
    src: &TemplateRegistry,
    dst: &mut TemplateRegistry,
    category: &str,
    id: &str,
) {
    match category {
        "quests" => {
            if let Some(t) = src.quests.get(id) {
                dst.quests.insert(id.to_string(), t.clone());
            }
        }
        "factions" => {
            if let Some(t) = src.factions.get(id) {
                dst.factions.insert(id.to_string(), t.clone());
            }
        }
        "recipes" => {
            if let Some(t) = src.recipes.get(id) {
                dst.recipes.insert(id.to_string(), t.clone());
            }
        }
        "items" => {
            if let Some(t) = src.items.get(id) {
                dst.items.insert(id.to_string(), t.clone());
            }
        }
        "mobs" => {
            if let Some(t) = src.mobs.get(id) {
                dst.mobs.insert(id.to_string(), t.clone());
            }
        }
        "races" => {
            if let Some(t) = src.races.get(id) {
                dst.races.insert(id.to_string(), t.clone());
            }
        }
        "classes" => {
            if let Some(t) = src.classes.get(id) {
                dst.classes.insert(id.to_string(), t.clone());
            }
        }
        "skills" => {
            if let Some(t) = src.skills.get(id) {
                dst.skills.insert(id.to_string(), t.clone());
            }
        }
        "stances" => {
            if let Some(t) = src.stances.get(id) {
                dst.stances.insert(id.to_string(), t.clone());
            }
        }
        "sets" => {
            if let Some(t) = src.sets.get(id) {
                dst.sets.insert(id.to_string(), t.clone());
            }
        }
        "affixes" => {
            if let Some(t) = src.affixes.get(id) {
                dst.affixes.insert(id.to_string(), t.clone());
            }
        }
        "passives" => {
            if let Some(t) = src.passives.get(id) {
                dst.passives.insert(id.to_string(), t.clone());
            }
        }
        "areas" => {
            if let Some(t) = src.areas.get(id) {
                dst.areas.insert(id.to_string(), t.clone());
            }
        }
        "shops" => {
            if let Some(t) = src.shops.get(id) {
                dst.shops.insert(id.to_string(), t.clone());
            }
        }
        "deities" => {
            if let Some(t) = src.deities.get(id) {
                dst.deities.insert(id.to_string(), t.clone());
            }
        }
        "rooms" => {
            if let Some((containing_area, room)) = src
                .areas
                .iter()
                .find_map(|(aid, a)| a.rooms.get(id).map(|r| (aid.as_str(), r.clone())))
            {
                let target_area = if !room.area.is_empty() {
                    room.area.as_str()
                } else {
                    containing_area
                };
                for area in dst.areas.values_mut() {
                    area.rooms.remove(id);
                }
                if let Some(area) = dst.areas.get_mut(target_area) {
                    area.rooms.insert(id.to_string(), room);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn find_room_area<'a>(registry: &'a TemplateRegistry, room_id: &str) -> Option<&'a str> {
    registry.areas.iter().find_map(|(area_id, area)| {
        if let Some(room) = area.rooms.get(room_id) {
            if !room.area.is_empty() {
                Some(room.area.as_str())
            } else {
                Some(area_id.as_str())
            }
        } else {
            None
        }
    })
}

pub(crate) fn clean_remote_path(path_str: &str, content_path: &Path) -> String {
    let p = Path::new(path_str);
    let relative = p.strip_prefix(content_path).unwrap_or(p);
    let s = relative.to_string_lossy().replace('\\', "/");
    let trimmed = s.trim_start_matches('/');
    let without_content = if let Some(rest) = trimmed.strip_prefix("content/") {
        rest
    } else if let Some(idx) = trimmed.rfind("/content/") {
        &trimmed[idx + "/content/".len()..]
    } else {
        trimmed
    };
    without_content.trim_start_matches('/').to_string()
}

fn construct_fallback_path(cat: &str, id: &str, area_id: &str) -> String {
    match cat {
        "rooms" => {
            if !area_id.is_empty() {
                format!("areas/{area_id}/rooms/{id}.toml")
            } else {
                format!("rooms/{id}.toml")
            }
        }
        "areas" => format!("areas/{id}/area.toml"),
        _ => format!("{cat}/{id}.toml"),
    }
}

pub fn entity_exists_in_registry(registry: &TemplateRegistry, cat: &str, id: &str) -> bool {
    match cat {
        "items" => registry.items.contains_key(id),
        "mobs" => registry.mobs.contains_key(id),
        "races" => registry.races.contains_key(id),
        "classes" => registry.classes.contains_key(id),
        "skills" => registry.skills.contains_key(id),
        "stances" => registry.stances.contains_key(id),
        "sets" => registry.sets.contains_key(id),
        "affixes" => registry.affixes.contains_key(id),
        "passives" => registry.passives.contains_key(id),
        "areas" => registry.areas.contains_key(id),
        "rooms" => registry.areas.values().any(|a| a.rooms.contains_key(id)),
        "quests" => registry.quests.contains_key(id),
        "factions" => registry.factions.contains_key(id),
        "recipes" => registry.recipes.contains_key(id),
        "shops" => registry.shops.contains_key(id),
        "deities" => registry.deities.contains_key(id),
        _ => false,
    }
}

impl Screen for EntitiesScreen {
    fn name(&self) -> &str {
        "Entities Editor"
    }

    fn reload(&mut self) {
        self.reload_from_disk();
    }

    fn registry(&self) -> Option<&TemplateRegistry> {
        Some(&self.registry)
    }

    fn update_registry(&mut self, registry: &TemplateRegistry) {
        self.registry = registry.clone();
        self.rebuild_tree();
    }

    fn inspect_entity(&mut self, category: &str, id: &str) {
        self.open_detail(category.to_string(), id.to_string());
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn take_action(&mut self) -> super::ScreenAction {
        if let Some(detail) = &mut self.detail {
            let act = detail.take_action();
            if !matches!(act, super::ScreenAction::None) {
                return act;
            }
        }
        std::mem::replace(&mut self.pending_action, super::ScreenAction::None)
    }

    fn modal_overlay_active(&self) -> bool {
        self.show_help
            || self.preview.is_some()
            || self
                .detail
                .as_ref()
                .is_some_and(|d| d.modal_overlay_active())
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if self.search_focus {
            self.handle_search_key(key);
            return true;
        }

        // A modal dialog in the detail pane captures all keys.
        if self
            .detail
            .as_ref()
            .is_some_and(|d| d.modal_overlay_active())
        {
            if let Some(ref mut detail) = self.detail {
                detail.handle_key(key);
            }
            return true;
        }

        // Capture-all modal overlays: only overlay-dismiss keys pass through so
        // nothing bleeds through to the tree/detail beneath the help or preview.
        if self.show_help || self.preview.is_some() {
            match key.code {
                KeyCode::Char('?') if self.show_help && !has_action_modifier(&key) => {
                    self.show_help = false;
                }
                KeyCode::Esc => {
                    if self.preview.is_some() {
                        self.preview = None;
                    } else if self.show_help {
                        self.show_help = false;
                    }
                }
                _ => {}
            }
            return true;
        }

        if key.code == KeyCode::Char('?') && !has_action_modifier(&key) {
            self.show_help = !self.show_help;
            return true;
        }

        if key.code == KeyCode::Esc {
            if let Some(ref mut detail) = self.detail {
                if detail.is_editing() {
                    detail.handle_key(key);
                    return true;
                }
            }
            if let Some(mut detail) = self.detail.take() {
                if detail.dirty {
                    detail.apply_changes(&mut self.working_registry);
                    self.unsaved
                        .insert((detail.category.clone(), detail.template_id.clone()));
                }
            }
            self.focus = Focus::Tree;
            self.rebuild_tree();
            return true;
        }

        match (key.code, key.modifiers) {
            (KeyCode::BackTab, _) | (KeyCode::Tab, KeyModifiers::SHIFT) => match self.focus {
                Focus::Detail => {
                    self.focus = Focus::Tree;
                    return true;
                }
                Focus::Tree => {
                    if self.detail.is_some() {
                        self.focus = Focus::Detail;
                        return true;
                    }
                }
            },
            (KeyCode::Tab, _) => match self.focus {
                Focus::Tree => {
                    if self.detail.is_some() {
                        self.focus = Focus::Detail;
                        return true;
                    }
                }
                Focus::Detail => {
                    self.focus = Focus::Tree;
                    return true;
                }
            },
            _ => {}
        }

        match self.focus {
            Focus::Tree => self.handle_tree_key(key),
            Focus::Detail => self.handle_detail_key(key),
        }
        true
    }

    fn unsaved_count(&self) -> usize {
        self.unsaved.len()
    }

    fn syntax_error_count(&self) -> usize {
        if let Some(ref detail) = self.detail {
            detail.syntax_error_count()
        } else {
            0
        }
    }

    fn validation_error_count(&self) -> usize {
        if let Some(ref detail) = self.detail {
            detail.validation_error_count()
        } else {
            0
        }
    }

    fn set_sidebar_focused(&mut self, focused: bool) {
        self.sidebar_focused = focused;
    }

    fn sidebar_focus_lost(&mut self, backward: bool) {
        self.focus = if backward { Focus::Detail } else { Focus::Tree };
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        if self.show_help || self.preview.is_some() || area.width < 2 {
            return;
        }

        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.search_focus = false;
        }

        let tree_width = self.tree_width_pct(area.width);

        // "Sync (Ctrl+R)" chip in the header row (right-aligned)
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && mouse.row == area.y
            && area.width >= 32
        {
            const CHIP_TXT: &str = " Sync (Ctrl+R) ";
            let chip_w = CHIP_TXT.chars().count() as u16;
            let chip_x_start = area.x + area.width.saturating_sub(chip_w);
            if mouse.column >= chip_x_start {
                self.sync_state = RemoteSyncState::Syncing;
                self.pending_action = crate::screens::ScreenAction::RpcCall {
                    method: "content.list".to_string(),
                    params: serde_json::json!({ "include_content": true }),
                    description: "sync from server".to_string(),
                };
                return;
            }
        }

        // A modal dialog in the detail pane captures all mouse input.
        if self
            .detail
            .as_ref()
            .is_some_and(|d| d.modal_overlay_active())
        {
            if let Some(ref mut detail) = self.detail {
                self.focus = Focus::Detail;
                let detail_x = area.x + tree_width + 1;
                let detail_area = Rect::new(
                    detail_x,
                    area.y + 1,
                    area.width.saturating_sub(tree_width).saturating_sub(1),
                    area.height.saturating_sub(1),
                );
                detail.handle_mouse(mouse, detail_area);
            }
            return;
        }

        let tree_area = Rect::new(
            area.x,
            area.y + 1,
            tree_width,
            area.height.saturating_sub(1),
        );

        if mouse.column >= tree_area.x
            && mouse.column < tree_area.x + tree_area.width
            && mouse.row >= tree_area.y
            && mouse.row < tree_area.y + tree_area.height
        {
            self.focus = Focus::Tree;
            self.handle_tree_mouse(mouse, tree_area, tree_width);
        } else if mouse.column >= area.x + tree_width {
            self.focus = Focus::Detail;
            let detail_x = area.x + tree_width + 1;
            let detail_area = Rect::new(
                detail_x,
                area.y + 1,
                area.width.saturating_sub(tree_width).saturating_sub(1),
                area.height.saturating_sub(1),
            );
            let mut deleted_data = None;
            if let Some(ref mut detail) = self.detail {
                detail.handle_mouse(mouse, detail_area);
                if detail.deleted {
                    deleted_data = Some((
                        detail.category.clone(),
                        detail.template_id.clone(),
                        detail.is_draft,
                    ));
                }
            }
            self.sync_detail_changes();
            if let Some((cat, id, is_draft)) = deleted_data {
                self.apply_detail_deletion(&cat, &id, is_draft);
            }
        }
    }

    fn selection_context(&self) -> Option<EntityContext> {
        let data = self.tree.selected_data()?;
        if data.id.is_empty() {
            return None;
        }
        let name = self.selected_entity_name()?;
        Some(EntityContext {
            category: data.category.clone(),
            id: data.id.clone(),
            name,
        })
    }

    fn contextual_commands(&self) -> Vec<(String, CommandAction)> {
        let data = match self.tree.selected_data() {
            Some(d) => d,
            None => return Vec::new(),
        };
        if data.id.is_empty() {
            return Vec::new();
        }
        let mut cmds = match data.category.as_str() {
            "rooms" => vec![
                ("Look".to_string(), CommandAction::LookRoom),
                ("Edit".to_string(), CommandAction::EditEntity),
                ("Delete".to_string(), CommandAction::DeleteEntity),
            ],
            "mobs" => vec![
                ("Room look".to_string(), CommandAction::LookMobRoom),
                ("Look at".to_string(), CommandAction::LookMobDetail),
                ("Edit".to_string(), CommandAction::EditEntity),
                ("Delete".to_string(), CommandAction::DeleteEntity),
            ],
            "items" => vec![
                ("Look at".to_string(), CommandAction::LookItem),
                ("Edit".to_string(), CommandAction::EditEntity),
                ("Delete".to_string(), CommandAction::DeleteEntity),
            ],
            _ => vec![
                ("Edit".to_string(), CommandAction::EditEntity),
                ("Delete".to_string(), CommandAction::DeleteEntity),
            ],
        };
        if self.detail.is_some()
            || self
                .unsaved
                .contains(&(data.category.clone(), data.id.clone()))
        {
            cmds.push(("Save".to_string(), CommandAction::SaveEntity));
        }
        if let Some(detail) = &self.detail {
            if let Some((_field, script_path)) = detail.get_first_script() {
                cmds.push((
                    "Open Script".to_string(),
                    CommandAction::OpenScript(Some(script_path.to_string_lossy().to_string())),
                ));
            }
        }
        cmds.push(("Duplicate".to_string(), CommandAction::DuplicateEntity));
        cmds
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        match action {
            CommandAction::OpenScript(path_opt) => {
                let path = if let Some(p) = path_opt {
                    std::path::PathBuf::from(p)
                } else if let Some(detail) = &self.detail {
                    detail
                        .get_first_script()
                        .map(|(_, p)| p)
                        .unwrap_or_else(|| detail.resolve_script_path(""))
                } else {
                    return Ok(false);
                };
                self.pending_action = super::ScreenAction::LoadScript(path);
                Ok(true)
            }
            CommandAction::ToggleViewMode => {
                if let Some(ref mut detail) = self.detail {
                    detail.toggle_view_mode();
                    Ok(true)
                } else {
                    Err("No entity selected to toggle view mode".to_string())
                }
            }
            CommandAction::DuplicateEntity => {
                if let Some(ref mut detail) = self.detail {
                    detail.duplicate_entity();
                    let cat = detail.category.clone();
                    let new_id = detail.template_id.clone();
                    self.unsaved.insert((cat, new_id));
                    self.rebuild_tree();
                    Ok(true)
                } else if let Some(data) = self.tree.selected_data() {
                    if !data.id.is_empty() {
                        self.open_detail(data.category.clone(), data.id.clone());
                        if let Some(ref mut detail) = self.detail {
                            detail.duplicate_entity();
                            let cat = detail.category.clone();
                            let new_id = detail.template_id.clone();
                            self.unsaved.insert((cat, new_id));
                            self.rebuild_tree();
                            Ok(true)
                        } else {
                            Err("Failed to duplicate entity".to_string())
                        }
                    } else {
                        Err("No entity selected to duplicate".to_string())
                    }
                } else {
                    Err("No entity selected to duplicate".to_string())
                }
            }
            CommandAction::CreateEntity(cat) => {
                let ctx = self.selection_context();
                let normalized = normalize_category(cat);
                let context_id = match normalized {
                    "rooms" => {
                        match ctx {
                            Some(ref c)
                                if c.category == "areas" || c.category == "areas_folder" =>
                            {
                                Some(c.id.clone())
                            }
                            Some(ref c) if c.category == "rooms" => {
                                // Find parent area
                                self.registry
                                    .areas
                                    .iter()
                                    .find(|(_, a)| a.rooms.contains_key(&c.id))
                                    .map(|(id, _)| id.clone())
                            }
                            _ => None,
                        }
                    }
                    "areas" => None,
                    _ => None,
                };
                self.create_new_entity(cat, context_id.as_deref());
                Ok(true)
            }
            CommandAction::SaveEntity => {
                if let Some(ref mut detail) = self.detail {
                    if detail.is_editing() {
                        detail.commit_edit();
                    }
                }
                let detail_open = self.detail.is_some();
                if !detail_open {
                    let data = self
                        .tree
                        .selected_data()
                        .ok_or_else(|| "No entity selected".to_string())?;
                    let cat = data.category.clone();
                    let id = data.id.clone();
                    let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
                    let mut inspector = EntityInspectorScreen::new(
                        self.working_registry.clone(),
                        cat.clone(),
                        id.clone(),
                        self.file_map.clone(),
                        Some(self.content_path.clone()),
                        is_draft,
                    );
                    if self.is_online() {
                        let toml_str = inspector
                            .serialize_registry_data()
                            .map_err(|e| e.to_string())?;
                        let area_id = if cat == "rooms" {
                            find_room_area(&self.registry, &id)
                                .or_else(|| find_room_area(&self.working_registry, &id))
                                .unwrap_or("")
                        } else {
                            ""
                        };
                        let lookup_key = if cat == "rooms" {
                            format!("{area_id}:{id}")
                        } else {
                            id.clone()
                        };
                        let raw_path = if let Some(path) =
                            self.file_map.get(&cat).and_then(|m| m.get(&lookup_key))
                        {
                            path.to_string_lossy().to_string()
                        } else if let Ok(path) = inspector.resolve_save_path() {
                            path.to_string_lossy().to_string()
                        } else {
                            construct_fallback_path(&cat, &id, area_id)
                        };
                        let rel_path = clean_remote_path(&raw_path, &self.content_path);
                        self.pending_action = crate::screens::ScreenAction::RpcCall {
                            method: "content.write".to_string(),
                            params: serde_json::json!({
                                "path": rel_path,
                                "content": toml_str,
                            }),
                            description: format!(
                                "save remote entity {}",
                                crate::content::display_ref(&cat, &id)
                            ),
                        };
                        return Ok(true);
                    }
                    inspector.save_to_disk()?;
                    inspector.apply_changes(&mut self.working_registry);
                    inspector.apply_changes(&mut self.registry);
                    self.remove_draft(&cat, &id);
                    let area_id = if cat == "rooms" {
                        find_room_area(&self.registry, &id)
                            .or_else(|| find_room_area(&self.working_registry, &id))
                            .unwrap_or("")
                    } else {
                        ""
                    };
                    let lookup_key = if cat == "rooms" {
                        format!("{area_id}:{id}")
                    } else {
                        id.clone()
                    };
                    if !self.file_map.contains_key(&cat)
                        || !self.file_map[&cat].contains_key(&lookup_key)
                    {
                        if let Ok(path) = inspector.resolve_save_path() {
                            self.file_map
                                .entry(cat.clone())
                                .or_default()
                                .insert(lookup_key, path);
                        }
                    }
                    self.unsaved.remove(&(cat, id));
                    self.rebuild_tree();
                    return Ok(true);
                }
                // Take save data before mutating
                let (is_draft, cat, old_id) = {
                    let d = self.detail.as_ref().ok_or("No entity selected")?;
                    (d.is_draft, d.category.clone(), d.template_id.clone())
                };

                if self.is_online() {
                    let detail = self.detail.as_mut().ok_or("No entity selected")?;
                    let toml_str = detail
                        .serialize_registry_data()
                        .map_err(|e| e.to_string())?;
                    let new_id = detail.template_id.clone();
                    let area_id = if cat == "rooms" {
                        find_room_area(&self.registry, &old_id)
                            .or_else(|| find_room_area(&self.working_registry, &old_id))
                            .unwrap_or("")
                    } else {
                        ""
                    };
                    let old_lookup = if cat == "rooms" {
                        format!("{area_id}:{old_id}")
                    } else {
                        old_id.clone()
                    };
                    let raw_path = if let Some(path) =
                        self.file_map.get(&cat).and_then(|m| m.get(&old_lookup))
                    {
                        path.to_string_lossy().to_string()
                    } else if let Ok(path) = detail.resolve_save_path() {
                        path.to_string_lossy().to_string()
                    } else {
                        construct_fallback_path(&cat, &new_id, area_id)
                    };
                    let rel_path = clean_remote_path(&raw_path, &self.content_path);

                    self.pending_action = crate::screens::ScreenAction::RpcCall {
                        method: "content.write".to_string(),
                        params: serde_json::json!({
                            "path": rel_path,
                            "content": toml_str,
                        }),
                        description: format!("save remote entity {cat}/{new_id}"),
                    };
                    return Ok(true);
                }

                // Save to disk
                let detail = self.detail.as_mut().ok_or("No entity selected")?;
                detail.save_to_disk()?;

                let new_id = detail.template_id.clone();
                detail.apply_changes(&mut self.working_registry);
                detail.apply_changes(&mut self.registry);
                detail.dirty = false;

                if old_id != new_id {
                    remove_from_registry(&mut self.working_registry, &cat, &old_id);
                    remove_from_registry(&mut self.registry, &cat, &old_id);
                    self.unsaved.remove(&(cat.clone(), old_id.clone()));
                    self.draft_data.remove(&(cat.clone(), old_id.clone()));
                    self.drafts_dirty = true;
                    if let Ok(new_path) = detail.resolve_save_path() {
                        if let Some(cat_map) = self.file_map.get_mut(&cat) {
                            let (old_lookup, new_lookup) = if cat == "rooms" {
                                let area_id = find_room_area(&self.registry, &new_id)
                                    .or_else(|| find_room_area(&self.working_registry, &new_id))
                                    .unwrap_or("");
                                (format!("{area_id}:{old_id}"), format!("{area_id}:{new_id}"))
                            } else {
                                (old_id.clone(), new_id.clone())
                            };
                            cat_map.remove(&old_lookup);
                            cat_map.insert(new_lookup, new_path);
                        }
                    }
                }

                if is_draft {
                    let d = self.detail.as_mut().ok_or("No entity selected")?;
                    d.is_draft = false;
                    d.content_path = None;
                    self.draft_data.remove(&(cat.clone(), new_id.clone()));
                    self.drafts_dirty = true;
                    let area_id = if cat == "rooms" {
                        find_room_area(&self.registry, &new_id)
                            .or_else(|| find_room_area(&self.working_registry, &new_id))
                            .unwrap_or("")
                    } else {
                        ""
                    };
                    let lookup_key = if cat == "rooms" {
                        format!("{area_id}:{new_id}")
                    } else {
                        new_id.clone()
                    };
                    if !self.file_map.contains_key(&cat)
                        || !self.file_map[&cat].contains_key(&lookup_key)
                    {
                        if let Ok(path) = d.resolve_save_path() {
                            self.file_map
                                .entry(cat.clone())
                                .or_default()
                                .insert(lookup_key, path);
                        }
                    }
                }
                self.unsaved.remove(&(cat, new_id));
                self.rebuild_tree();
                Ok(true)
            }
            CommandAction::EditEntity => {
                if let Some(data) = self.tree.selected_data().cloned() {
                    if !data.id.is_empty() {
                        self.open_detail(data.category.clone(), data.id.clone());
                    }
                }
                Ok(true)
            }
            CommandAction::DeleteEntity => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                if self.detail.is_none() {
                    self.open_detail(data.category.clone(), data.id.clone());
                }
                if let Some(ref mut detail) = self.detail {
                    let singular = crate::screens::entity_inspector::singularize(&data.category);
                    detail.delete_dialog = Some(crate::components::Dialog::new(
                        crate::theme::DialogTone::Destructive,
                        "Confirm Delete",
                        &format!("Delete {} \"{}\"?", singular, data.id),
                        &["Cancel".to_string(), "Delete".to_string()],
                    ));
                }
                Ok(true)
            }
            CommandAction::LookRoom => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if d.category == "rooms" && !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                let room = match self
                    .working_registry
                    .areas
                    .iter()
                    .find_map(|(_, a)| a.rooms.get(&data.id))
                {
                    Some(r) => r,
                    None => return Ok(false),
                };
                let exit_dirs: Vec<String> = room
                    .exits
                    .keys()
                    .filter_map(|dir| {
                        oxide_core::Direction::try_from(dir.as_str())
                            .map(|d| d.short_name().to_string())
                    })
                    .collect();
                let mob_names: Vec<String> = room
                    .content
                    .mobs
                    .iter()
                    .filter_map(|m| {
                        self.working_registry
                            .mobs
                            .get(&m.template_id)
                            .map(|mt| mt.name.clone())
                    })
                    .collect();
                let item_names: Vec<String> = room
                    .content
                    .items
                    .iter()
                    .filter_map(|i| {
                        self.working_registry
                            .items
                            .get(&i.template_id)
                            .map(|it| it.name.clone())
                    })
                    .collect();
                let rt = preview::room_look(
                    &room.name,
                    &room.description,
                    &exit_dirs,
                    &mob_names,
                    &item_names,
                );
                self.show_preview(format!("Room Look: {}", room.name), rt);
                Ok(true)
            }
            CommandAction::LookMobRoom => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if d.category == "mobs" && !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                let mob = match self.working_registry.mobs.get(&data.id) {
                    Some(m) => m,
                    None => return Ok(false),
                };
                let rt = preview::mob_room_appearance(&mob.name);
                self.show_preview(format!("Room Look: {}", mob.name), rt);
                Ok(true)
            }
            CommandAction::LookMobDetail => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if d.category == "mobs" && !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                let mob = match self.working_registry.mobs.get(&data.id) {
                    Some(m) => m,
                    None => return Ok(false),
                };
                let rt = preview::mob_look_template(mob);
                self.show_preview(format!("Look at: {}", mob.name), rt);
                Ok(true)
            }
            CommandAction::LookItem => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if d.category == "items" && !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                let item = match self.working_registry.items.get(&data.id) {
                    Some(i) => i,
                    None => return Ok(false),
                };
                let rt = preview::item_look_template(item);
                self.show_preview(format!("Look at: {}", item.name), rt);
                Ok(true)
            }
            CommandAction::GoToParent => {
                if let Some(parent_idx) = self.tree.selected_parent_index() {
                    self.tree.selected = Some(parent_idx);
                }
                Ok(true)
            }
            CommandAction::ExpandAll => {
                self.tree.expand_all();
                Ok(true)
            }
            CommandAction::CollapseAll => {
                self.tree.collapse_all();
                Ok(true)
            }
            CommandAction::ToggleSearch => {
                self.search_focus = true;
                self.search.get_or_insert_with(String::new);
                Ok(true)
            }
            CommandAction::SaveAllEntities => {
                if let Some(ref mut detail) = self.detail {
                    if detail.is_editing() {
                        detail.commit_edit();
                    }
                }
                self.sync_detail_changes();

                let mut targets: HashSet<(String, String)> = self.unsaved.iter().cloned().collect();
                targets.extend(self.draft_data.keys().cloned());

                if targets.is_empty() {
                    return Err("No unsaved entities".to_string());
                }

                if self.is_online() {
                    let mut calls = Vec::new();
                    for (cat, id) in &targets {
                        let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
                        let inspector = EntityInspectorScreen::new(
                            self.working_registry.clone(),
                            cat.clone(),
                            id.clone(),
                            self.file_map.clone(),
                            Some(self.content_path.clone()),
                            is_draft,
                        );
                        let toml_str = inspector
                            .serialize_registry_data()
                            .map_err(|e| e.to_string())?;
                        let area_id = if cat == "rooms" {
                            find_room_area(&self.working_registry, id)
                                .or_else(|| find_room_area(&self.registry, id))
                                .unwrap_or("")
                        } else {
                            ""
                        };
                        let lookup_key = if cat == "rooms" {
                            format!("{area_id}:{id}")
                        } else {
                            id.clone()
                        };
                        let raw_path = if let Some(path) =
                            self.file_map.get(cat).and_then(|m| m.get(&lookup_key))
                        {
                            path.to_string_lossy().to_string()
                        } else if let Ok(path) = inspector.resolve_save_path() {
                            path.to_string_lossy().to_string()
                        } else {
                            construct_fallback_path(cat, id, area_id)
                        };
                        let rel_path = clean_remote_path(&raw_path, &self.content_path);
                        calls.push(crate::screens::ScreenAction::RpcCall {
                            method: "content.write".to_string(),
                            params: serde_json::json!({
                                "path": rel_path,
                                "content": toml_str,
                            }),
                            description: format!(
                                "save remote entity {}",
                                crate::content::display_ref(cat, id)
                            ),
                        });
                    }
                    self.pending_action = crate::screens::ScreenAction::RpcBatch(calls);
                    return Ok(true);
                }

                let mut errors = Vec::new();
                for (cat, id) in &targets {
                    let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
                    let mut inspector = EntityInspectorScreen::new(
                        self.working_registry.clone(),
                        cat.clone(),
                        id.clone(),
                        self.file_map.clone(),
                        Some(self.content_path.clone()),
                        is_draft,
                    );
                    let result = inspector.save_to_disk();
                    match result {
                        Ok(()) => {
                            inspector.apply_changes(&mut self.working_registry);
                            inspector.apply_changes(&mut self.registry);
                            self.remove_draft(cat, id);
                            self.unsaved.remove(&(cat.clone(), id.clone()));
                            let area_id = if cat == "rooms" {
                                find_room_area(&self.registry, id)
                                    .or_else(|| find_room_area(&self.working_registry, id))
                                    .unwrap_or("")
                            } else {
                                ""
                            };
                            let lookup_key = if cat == "rooms" {
                                format!("{area_id}:{id}")
                            } else {
                                id.clone()
                            };
                            if !self.file_map.contains_key(cat)
                                || !self.file_map[cat].contains_key(&lookup_key)
                            {
                                if let Ok(path) = inspector.resolve_save_path() {
                                    self.file_map
                                        .entry(cat.clone())
                                        .or_default()
                                        .insert(lookup_key, path);
                                }
                            }
                        }
                        Err(e) => {
                            errors.push(format!("{}: {e}", crate::content::display_ref(cat, id)));
                        }
                    }
                }
                if let Some(ref mut detail) = self.detail {
                    let detail_target = (detail.category.clone(), detail.template_id.clone());
                    if targets.contains(&detail_target)
                        && !errors.iter().any(|e| {
                            e.starts_with(&format!(
                                "{}:",
                                crate::content::display_ref(&detail_target.0, &detail_target.1)
                            ))
                        })
                    {
                        detail.dirty = false;
                    }
                }
                self.rebuild_tree();
                if errors.is_empty() {
                    Ok(true)
                } else {
                    Err(format!(
                        "Saved {} entities, {} errors: {}",
                        targets.len() - errors.len(),
                        errors.len(),
                        errors.join("; ")
                    ))
                }
            }
            CommandAction::ReloadContent | CommandAction::RefreshServerContent => {
                if self.is_online() {
                    self.pending_action = crate::screens::ScreenAction::RpcCall {
                        method: "content.list".to_string(),
                        params: serde_json::json!({ "include_content": true }),
                        description: "fetch remote content catalog".to_string(),
                    };
                    Ok(true)
                } else {
                    self.reload_from_disk();
                    Ok(true)
                }
            }
            CommandAction::RevertEntity => self.revert_current_entity(),
            CommandAction::ToggleHelp => {
                self.show_help = !self.show_help;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        if area.width < 2 || area.height < 2 {
            return;
        }

        self.sync_detail_changes();

        let tree_muted = self.focus == Focus::Detail || self.sidebar_focused;
        let detail_muted = self.focus == Focus::Tree || self.sidebar_focused;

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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remote_sync_state_transitions() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        assert_eq!(screen.sync_state, RemoteSyncState::Local);
        assert!(!screen.is_online());

        // Connect
        screen.set_online_status(true);
        assert_eq!(screen.sync_state, RemoteSyncState::Syncing);
        assert!(screen.is_online());

        // Apply content
        screen.apply_remote_content(vec![]);
        assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 0 });
        assert!(screen.is_online());

        // Disconnect
        screen.set_online_status(false);
        assert_eq!(
            screen.sync_state,
            RemoteSyncState::Disconnected { count: 0 }
        );
        assert!(screen.is_online()); // Retains cache and marks disconnected

        // Reconnect
        screen.set_online_status(true);
        assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 0 });

        // Error
        screen.set_sync_error("Network timeout".to_string());
        assert_eq!(
            screen.sync_state,
            RemoteSyncState::Error("Network timeout".to_string())
        );
    }

    #[test]
    fn test_apply_remote_content_populates_registry() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_toml = r#"
id = "magic_wand"
name = "Magic Wand"
description = "A shimmering wooden wand."
item_type = "weapon"
weight = 1.0
value = 100
"#;
        let files = vec![("items/magic_wand.toml".to_string(), item_toml.to_string())];
        screen.apply_remote_content(files);

        assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
        assert!(screen.registry.items.contains_key("magic_wand"));
        assert_eq!(screen.registry.items["magic_wand"].name, "Magic Wand");
        assert!(screen.file_map.contains_key("items"));
        assert_eq!(
            screen.file_map["items"]["magic_wand"],
            PathBuf::from("items/magic_wand.toml")
        );
    }

    #[test]
    fn test_non_destructive_editing() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_toml = r#"
id = "dagger"
name = "Iron Dagger"
description = "A sharp blade."
item_type = "weapon"
weight = 1.0
value = 25
"#;
        screen.apply_remote_content(vec![(
            "items/dagger.toml".to_string(),
            item_toml.to_string(),
        )]);
        assert_eq!(screen.registry.items["dagger"].name, "Iron Dagger");

        // Open detail
        screen.open_detail("items".to_string(), "dagger".to_string());
        assert!(screen.detail.is_some());

        // Modify detail's working copy
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(item) = detail.registry.items.get_mut("dagger") {
                item.name = "Poisoned Dagger".to_string();
            }
        }

        // Authoritative registry in EntitiesScreen MUST STILL HAVE "Iron Dagger"
        assert_eq!(
            screen.registry.items["dagger"].name, "Iron Dagger",
            "Authoritative registry was modified before saving!"
        );

        // Commit save
        screen.commit_saved_entity("items", "dagger");

        // Now authoritative registry has "Poisoned Dagger"
        assert_eq!(
            screen.registry.items["dagger"].name, "Poisoned Dagger",
            "Registry should be updated after commit_saved_entity"
        );
    }

    #[test]
    fn test_rebuild_tree_preserves_selection_and_collapse() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = r#"
id = "vale"
name = "The Vale"
description = "Starting area."
"#;
        let item_toml = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            ("items/sword.toml".to_string(), item_toml.to_string()),
        ]);

        // Open the sword entity
        screen.open_detail("items".to_string(), "sword".to_string());
        assert!(screen.detail.is_some());

        // Locate sword in flattened tree and select it
        let flat = screen.tree.flatten();
        let sword_idx = flat
            .iter()
            .position(|(_, node)| node.data.category == "items" && node.data.id == "sword")
            .expect("sword should be in flattened tree");
        assert!(
            sword_idx > 0,
            "sword should not be at index 0 (which is Areas)"
        );
        screen.tree.selected = Some(sword_idx);

        // Edit form: mark dirty and sync detail changes (which triggers rebuild_tree)
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
        }
        screen.sync_detail_changes();

        // Selection should STILL be on sword, NOT reset to index 0 (Areas)!
        let new_selected_idx = screen.tree.selected.expect("should have selected item");
        let selected_data = screen
            .tree
            .selected_data()
            .expect("should have selected data");
        assert_eq!(selected_data.category, "items");
        assert_eq!(selected_data.id, "sword");
        assert_eq!(new_selected_idx, sword_idx);
    }

    #[test]
    fn test_reselection_preserves_modified_working_copy() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![
            ("items/sword.toml".to_string(), item_sword.to_string()),
            ("items/dagger.toml".to_string(), item_dagger.to_string()),
        ]);

        // Open sword entity
        screen.open_detail("items".to_string(), "sword".to_string());
        assert!(screen.detail.is_some());

        // Modify sword in detail
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(item) = detail.registry.items.get_mut("sword") {
                item.name = "Flaming Sword".to_string();
            }
        }
        screen.sync_detail_changes();

        // 1. Authoritative registry must still have original "Bronze Sword"
        assert_eq!(screen.registry.items["sword"].name, "Bronze Sword");
        // 2. Working registry must have "Flaming Sword"
        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");

        // 3. Re-click/re-open sword (same entity already open): should NOT reset the form!
        screen.open_detail("items".to_string(), "sword".to_string());
        let current_detail = screen.detail.as_ref().unwrap();
        assert_eq!(
            current_detail.registry.items["sword"].name, "Flaming Sword",
            "Clicking already open entity reset its working form!"
        );
        assert!(current_detail.dirty);

        // 4. Switch to dagger
        screen.open_detail("items".to_string(), "dagger".to_string());
        assert_eq!(screen.detail.as_ref().unwrap().template_id, "dagger");

        // 5. Switch back to sword: should load from working copy ("Flaming Sword"), not original!
        screen.open_detail("items".to_string(), "sword".to_string());
        let reloaded_detail = screen.detail.as_ref().unwrap();
        assert_eq!(
            reloaded_detail.registry.items["sword"].name, "Flaming Sword",
            "Re-opening previously edited entity reset its modified working copy!"
        );
        assert!(reloaded_detail.dirty, "Should maintain dirty state");

        // 6. Commit save
        screen.commit_saved_entity("items", "sword");
        assert_eq!(screen.registry.items["sword"].name, "Flaming Sword");
        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
        assert!(!screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));
        assert!(!screen.detail.as_ref().unwrap().dirty);
    }

    #[test]
    fn test_tree_mouse_click_selection_accuracy() {
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        use ratatui::layout::Rect;

        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![
            ("items/sword.toml".to_string(), item_sword.to_string()),
            ("items/dagger.toml".to_string(), item_dagger.to_string()),
        ]);

        let area = Rect::new(0, 0, 100, 40);
        let flat = screen.tree.flatten();
        assert!(flat.len() >= 3);

        // Click row 0 in tree (y = area.y + 1 = 1)
        let mouse_click_0 = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 1,
            modifiers: KeyModifiers::empty(),
        };
        screen.handle_mouse(mouse_click_0, area);
        assert_eq!(
            screen.tree.selected,
            Some(0),
            "Click on row 0 should select item 0"
        );

        // Click row 1 in tree (y = area.y + 1 + 1 = 2)
        let mouse_click_1 = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 2,
            modifiers: KeyModifiers::empty(),
        };
        screen.handle_mouse(mouse_click_1, area);
        assert_eq!(
            screen.tree.selected,
            Some(1),
            "Click on row 1 should select item 1"
        );

        // Click row 2 in tree (y = area.y + 1 + 2 = 3)
        let mouse_click_2 = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 3,
            modifiers: KeyModifiers::empty(),
        };
        screen.handle_mouse(mouse_click_2, area);
        assert_eq!(
            screen.tree.selected,
            Some(2),
            "Click on row 2 should select item 2"
        );
    }

    #[test]
    fn test_edit_mode_not_aborted_by_mouse_events() {
        use ratatui::crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind,
        };
        use ratatui::layout::Rect;

        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![(
            "items/sword.toml".to_string(),
            item_sword.to_string(),
        )]);

        // Open sword entity
        screen.open_detail("items".to_string(), "sword".to_string());
        assert!(screen.detail.is_some());
        assert_eq!(screen.focus, Focus::Detail);

        // Press Enter on the first field to start editing
        screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            screen.detail.as_ref().unwrap().is_editing(),
            "Detail should be in edit mode after Enter"
        );

        // Simulate a mouse move over the detail area
        let area = Rect::new(0, 0, 100, 40);
        let mouse_move = MouseEvent {
            kind: MouseEventKind::Moved,
            column: 50,
            row: 10,
            modifiers: KeyModifiers::empty(),
        };
        screen.handle_mouse(mouse_move, area);

        // Edit mode MUST NOT be aborted by mouse movement!
        assert!(
            screen.detail.as_ref().unwrap().is_editing(),
            "Edit mode should NOT be aborted by mouse movement"
        );
    }

    #[test]
    fn test_save_all_entities_offline() {
        let temp_dir = std::env::temp_dir().join(format!(
            "spade_save_all_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let items_dir = temp_dir.join("items");
        std::fs::create_dir_all(&items_dir).unwrap();

        let sword_file = items_dir.join("sword.toml");
        std::fs::write(
            &sword_file,
            "id = \"sword\"\nname = \"Bronze Sword\"\ndescription = \"A sword.\"\nitem_type = \"weapon\"\nweight = 1.0\nvalue = 10\n",
        )
        .unwrap();

        let dagger_file = items_dir.join("dagger.toml");
        std::fs::write(
            &dagger_file,
            "id = \"dagger\"\nname = \"Iron Dagger\"\ndescription = \"A dagger.\"\nitem_type = \"weapon\"\nweight = 0.5\nvalue = 5\n",
        )
        .unwrap();

        let mut screen =
            EntitiesScreen::new_shared(temp_dir.clone(), TemplateRegistry::new(), FileMap::new());
        screen.apply_remote_content(vec![
            (
                "items/sword.toml".to_string(),
                std::fs::read_to_string(&sword_file).unwrap(),
            ),
            (
                "items/dagger.toml".to_string(),
                std::fs::read_to_string(&dagger_file).unwrap(),
            ),
        ]);
        // Switch to offline mode for test
        screen.remote_catalog = None;
        screen.sync_state = RemoteSyncState::Local;
        let mut item_map = HashMap::new();
        item_map.insert("sword".to_string(), sword_file.clone());
        item_map.insert("dagger".to_string(), dagger_file.clone());
        screen.file_map.insert("items".to_string(), item_map);

        // Modify sword in working registry directly
        screen.working_registry.items.get_mut("sword").unwrap().name = "Flaming Sword".to_string();
        screen
            .unsaved
            .insert(("items".to_string(), "sword".to_string()));

        // Open dagger in detail and modify it
        screen.open_detail("items".to_string(), "dagger".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            detail.registry.items.get_mut("dagger").unwrap().name = "Poison Dagger".to_string();
        }

        // Save all entities
        let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
        assert_eq!(res, Ok(true));

        // Disk files updated
        let sword_content = std::fs::read_to_string(&sword_file).unwrap();
        assert!(sword_content.contains("Flaming Sword"));
        let dagger_content = std::fs::read_to_string(&dagger_file).unwrap();
        assert!(dagger_content.contains("Poison Dagger"));

        // In-memory registries updated
        assert_eq!(screen.registry.items["sword"].name, "Flaming Sword");
        assert_eq!(screen.registry.items["dagger"].name, "Poison Dagger");
        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
        assert_eq!(
            screen.working_registry.items["dagger"].name,
            "Poison Dagger"
        );

        // Unsaved cleared & detail dirty cleared
        assert!(screen.unsaved.is_empty());
        assert!(!screen.detail.as_ref().unwrap().dirty);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_save_all_entities_online_batch() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let item_sword = "id = \"sword\"\nname = \"Bronze Sword\"\ndescription = \"A sword.\"\nitem_type = \"weapon\"\n";
        let item_dagger = "id = \"dagger\"\nname = \"Iron Dagger\"\ndescription = \"A dagger.\"\nitem_type = \"weapon\"\n";
        screen.apply_remote_content(vec![
            ("items/sword.toml".to_string(), item_sword.to_string()),
            ("items/dagger.toml".to_string(), item_dagger.to_string()),
        ]);

        screen.working_registry.items.get_mut("sword").unwrap().name = "Sword+1".to_string();
        screen
            .unsaved
            .insert(("items".to_string(), "sword".to_string()));

        screen
            .working_registry
            .items
            .get_mut("dagger")
            .unwrap()
            .name = "Dagger+1".to_string();
        screen
            .unsaved
            .insert(("items".to_string(), "dagger".to_string()));

        let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
        assert_eq!(res, Ok(true));

        let action = screen.take_action();
        match action {
            crate::screens::ScreenAction::RpcBatch(calls) => {
                assert_eq!(calls.len(), 2);
            }
            other => panic!("Expected RpcBatch, got: {other:?}"),
        }
    }

    #[test]
    fn test_save_all_entities_empty_returns_err() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
        assert!(res.is_err());
        assert_eq!(res.unwrap_err(), "No unsaved entities");
    }

    #[test]
    fn test_room_save_path_resolution_with_empty_room_area() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
        let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/temple.toml".to_string(),
                room_toml.to_string(),
            ),
        ]);

        screen.open_detail("rooms".to_string(), "temple".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(r) = detail
                .registry
                .areas
                .get_mut("vale")
                .and_then(|a| a.rooms.get_mut("temple"))
            {
                r.name = "Temple of Light".to_string();
            }
        }

        let res = screen.handle_command_action(&CommandAction::SaveEntity);
        assert_eq!(res, Ok(true));

        let action = screen.take_action();
        match action {
            crate::screens::ScreenAction::RpcCall { method, params, .. } => {
                assert_eq!(method, "content.write");
                assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
                assert!(params["content"]
                    .as_str()
                    .unwrap()
                    .contains("Temple of Light"));
            }
            other => panic!("Expected RpcCall, got {other:?}"),
        }
    }

    #[test]
    fn test_room_save_fallback_path_with_empty_room_area() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
        let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/temple.toml".to_string(),
                room_toml.to_string(),
            ),
        ]);
        // Clear file_map to force fallback path resolution
        screen.file_map.clear();

        screen.open_detail("rooms".to_string(), "temple".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(r) = detail
                .registry
                .areas
                .get_mut("vale")
                .and_then(|a| a.rooms.get_mut("temple"))
            {
                r.name = "Temple of Light".to_string();
            }
        }

        let res = screen.handle_command_action(&CommandAction::SaveEntity);
        assert_eq!(res, Ok(true));

        let action = screen.take_action();
        match action {
            crate::screens::ScreenAction::RpcCall { method, params, .. } => {
                assert_eq!(method, "content.write");
                assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
            }
            other => panic!("Expected RpcCall, got {other:?}"),
        }
    }

    #[test]
    fn test_room_apply_changes_with_empty_room_area() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
        let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/temple.toml".to_string(),
                room_toml.to_string(),
            ),
        ]);

        screen.open_detail("rooms".to_string(), "temple".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(r) = detail
                .registry
                .areas
                .get_mut("vale")
                .and_then(|a| a.rooms.get_mut("temple"))
            {
                r.name = "Temple of Light".to_string();
            }
            detail.apply_changes(&mut screen.working_registry);
        }

        // Verify room is still present in working_registry under vale
        assert!(screen.working_registry.areas["vale"]
            .rooms
            .contains_key("temple"));
        assert_eq!(
            screen.working_registry.areas["vale"].rooms["temple"].name,
            "Temple of Light"
        );

        // Now commit saved entity
        screen.commit_saved_entity("rooms", "temple");
        assert!(screen.registry.areas["vale"].rooms.contains_key("temple"));
        assert_eq!(
            screen.registry.areas["vale"].rooms["temple"].name,
            "Temple of Light"
        );
    }

    #[test]
    fn test_room_delete_path_resolution_with_empty_room_area() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
        let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/temple.toml".to_string(),
                room_toml.to_string(),
            ),
        ]);

        screen.open_detail("rooms".to_string(), "temple".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.deleted = true;
        }
        screen.handle_detail_key(KeyEvent::from(KeyCode::Enter));

        let action = screen.take_action();
        match action {
            crate::screens::ScreenAction::RpcCall { method, params, .. } => {
                assert_eq!(method, "content.delete");
                assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
            }
            other => panic!("Expected RpcCall, got {other:?}"),
        }
    }

    #[test]
    fn test_clean_remote_path_normalizes_content_prefixes() {
        let content_path = PathBuf::from("content");
        assert_eq!(
            clean_remote_path("content/areas/vale/rooms/temple.toml", &content_path),
            "areas/vale/rooms/temple.toml"
        );
        assert_eq!(
            clean_remote_path(
                "/mock/content/areas/vale/rooms/temple.toml",
                &PathBuf::from("/mock/content"),
            ),
            "areas/vale/rooms/temple.toml"
        );
        assert_eq!(
            clean_remote_path(
                "/mock/custom/content/areas/vale/rooms/temple.toml",
                &content_path,
            ),
            "areas/vale/rooms/temple.toml"
        );
        assert_eq!(
            clean_remote_path("areas/vale/rooms/temple.toml", &content_path),
            "areas/vale/rooms/temple.toml"
        );
        assert_eq!(
            clean_remote_path("content/items/sword.toml", &content_path),
            "items/sword.toml"
        );
    }

    #[test]
    fn test_room_save_cleans_content_prefix_from_file_map() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
        let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
        screen.apply_remote_content(vec![
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/temple.toml".to_string(),
                room_toml.to_string(),
            ),
        ]);
        // Overwrite file_map to simulate local content startup prefix
        let mut rooms_map = HashMap::new();
        rooms_map.insert(
            "vale:temple".to_string(),
            PathBuf::from("content/areas/vale/rooms/temple.toml"),
        );
        screen.file_map.insert("rooms".to_string(), rooms_map);

        screen.open_detail("rooms".to_string(), "temple".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(r) = detail
                .registry
                .areas
                .get_mut("vale")
                .and_then(|a| a.rooms.get_mut("temple"))
            {
                r.name = "Temple of Light".to_string();
            }
        }

        let res = screen.handle_command_action(&CommandAction::SaveEntity);
        assert_eq!(res, Ok(true));

        let action = screen.take_action();
        match action {
            crate::screens::ScreenAction::RpcCall { method, params, .. } => {
                assert_eq!(method, "content.write");
                assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
                assert!(params["content"]
                    .as_str()
                    .unwrap()
                    .contains("Temple of Light"));
            }
            other => panic!("Expected RpcCall, got {other:?}"),
        }
    }

    #[test]
    fn test_apply_remote_content_preserves_unsaved_edits_and_drafts() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![
            ("items/sword.toml".to_string(), item_sword.to_string()),
            ("items/dagger.toml".to_string(), item_dagger.to_string()),
        ]);

        // 1. Edit sword in detail
        screen.open_detail("items".to_string(), "sword".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(item) = detail.registry.items.get_mut("sword") {
                item.name = "Flaming Sword".to_string();
            }
        }
        screen.sync_detail_changes();
        assert!(screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));

        // 2. Add a draft
        let draft_toml = r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#;
        screen.draft_data.insert(
            ("items".to_string(), "healing_potion".to_string()),
            draft_toml.to_string(),
        );
        insert_draft_into_registry(
            &mut screen.working_registry,
            "items",
            "healing_potion",
            draft_toml,
        );

        // 3. Simulate remote sync / reconnect where server sends updated dagger
        let server_dagger = r#"
id = "dagger"
name = "Silver Dagger"
description = "An updated dagger from server."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![
            ("items/sword.toml".to_string(), item_sword.to_string()),
            ("items/dagger.toml".to_string(), server_dagger.to_string()),
        ]);

        // Verify: server dagger was updated
        assert_eq!(screen.registry.items["dagger"].name, "Silver Dagger");
        assert_eq!(
            screen.working_registry.items["dagger"].name,
            "Silver Dagger"
        );

        // Verify: local unsaved edit on sword was PRESERVED
        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
        assert!(screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));
        assert!(screen.detail.as_ref().unwrap().dirty);
        assert_eq!(
            screen.detail.as_ref().unwrap().registry.items["sword"].name,
            "Flaming Sword"
        );

        // Verify: draft was PRESERVED
        assert!(screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string())));
        assert!(screen.working_registry.items.contains_key("healing_potion"));
    }

    #[test]
    fn test_revert_current_entity() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );

        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![(
            "items/sword.toml".to_string(),
            item_sword.to_string(),
        )]);

        // Edit sword
        screen.open_detail("items".to_string(), "sword".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(item) = detail.registry.items.get_mut("sword") {
                item.name = "Flaming Sword".to_string();
            }
        }
        screen.sync_detail_changes();
        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");

        // Revert entity
        let reverted = screen
            .revert_current_entity()
            .expect("revert should succeed");
        assert!(reverted);
        assert_eq!(screen.working_registry.items["sword"].name, "Bronze Sword");
        assert!(!screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));
        assert!(!screen.detail.as_ref().unwrap().dirty);

        // Revert again when clean returns Ok(false)
        let reverted_again = screen.revert_current_entity().unwrap();
        assert!(!reverted_again);
    }

    #[test]
    fn test_insert_and_remove_draft_mark_dirty() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        assert!(!screen.take_drafts_dirty());

        screen.insert_draft(
            "items".to_string(),
            "longsword".to_string(),
            "id = \"longsword\"\nname = \"Longsword\"\n".to_string(),
        );
        assert!(screen.take_drafts_dirty());
        assert!(screen
            .draft_data
            .contains_key(&("items".to_string(), "longsword".to_string())));

        // Restoring drafts must NOT flag dirty (already persisted)
        screen.restore_drafts(screen.drafts_map());
        screen.restore_drafts(std::collections::BTreeMap::new());
        assert!(!screen.take_drafts_dirty());

        screen.remove_draft("items", "longsword");
        assert!(screen.take_drafts_dirty());
        assert!(!screen
            .draft_data
            .contains_key(&("items".to_string(), "longsword".to_string())));
    }

    #[test]
    fn test_restore_drafts_rehydrates_registries() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let whole_draft = r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#;
        let drafts = std::collections::BTreeMap::from([(
            "items/healing_potion".to_string(),
            whole_draft.to_string(),
        )]);
        screen.restore_drafts(drafts);

        assert!(screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string())));
        assert!(screen.registry.items.contains_key("healing_potion"));
        assert!(screen.working_registry.items.contains_key("healing_potion"));
        assert_eq!(
            screen
                .drafts_map()
                .get("items/healing_potion")
                .map(String::as_str),
            Some(whole_draft)
        );
    }

    #[test]
    fn test_drafts_map_and_sidecar_roundtrip() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let whole_draft = r#"
id = "health_potion"
name = "Health Potion"
description = "Restores HP."
item_type = "consumable"
"#;
        screen.insert_draft(
            "items".to_string(),
            "health_potion".to_string(),
            whole_draft.to_string(),
        );
        let serialized = screen.drafts_map();
        assert!(serialized.contains_key("items/health_potion"));

        // Simulate sidecar persistence + restore into a fresh screen
        let path = std::env::temp_dir().join(format!(
            "spade_entities_drafts_test_{}.json",
            std::process::id()
        ));
        crate::config_file::drafts::save_path(&path, &serialized).unwrap();
        let reloaded = crate::config_file::drafts::load_path(&path);

        let mut fresh = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        fresh.restore_drafts(reloaded);
        assert!(fresh.working_registry.items.contains_key("health_potion"));
        assert!(fresh
            .draft_data
            .contains_key(&("items".to_string(), "health_potion".to_string())));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_reload_from_disk_preserves_unsaved_edits_and_drafts() {
        let temp_dir =
            std::env::temp_dir().join(format!("spade_reload_test_{}", std::process::id()));
        let items_dir = temp_dir.join("items");
        std::fs::create_dir_all(&items_dir).unwrap();
        std::fs::write(
            items_dir.join("sword.toml"),
            r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#,
        )
        .unwrap();

        let mut screen = EntitiesScreen::new(temp_dir.clone());
        assert_eq!(screen.registry.items["sword"].name, "Bronze Sword");
        assert!(screen.unsaved.is_empty());

        // Edit sword (unsaved)
        screen.open_detail("items".to_string(), "sword".to_string());
        if let Some(ref mut detail) = screen.detail {
            detail.dirty = true;
            if let Some(item) = detail.registry.items.get_mut("sword") {
                item.name = "Flaming Sword".to_string();
            }
            detail.apply_changes(&mut screen.working_registry);
        }
        screen.sync_detail_changes();
        assert!(screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));

        // Add a draft
        screen.insert_draft(
            "items".to_string(),
            "healing_potion".to_string(),
            r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#
            .to_string(),
        );

        // Simulate the offline reload (e.g. Ctrl+R in offline mode)
        screen.reload_from_disk();

        assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
        assert!(screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string())));
        assert!(screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string())));
        assert!(screen.working_registry.items.contains_key("healing_potion"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_bare_letter_keys_no_longer_trigger_actions() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![(
            "items/sword.toml".to_string(),
            item_sword.to_string(),
        )]);
        assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
        assert!(matches!(
            screen.pending_action,
            crate::screens::ScreenAction::None
        ));
        let drafts_before = screen.draft_data.len();
        let working_items_before = screen.working_registry.items.len();

        // Bare s / r / n in tree focus must not dispatch sync/create actions
        for key in ['s', 'r', 'n'] {
            screen.handle_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
        }

        assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
        assert!(matches!(
            screen.pending_action,
            crate::screens::ScreenAction::None
        ));
        assert_eq!(screen.draft_data.len(), drafts_before);
        assert_eq!(screen.working_registry.items.len(), working_items_before);
    }

    #[test]
    fn test_ctrl_n_creates_entity_from_tree_selection() {
        let mut screen = EntitiesScreen::new_shared(
            PathBuf::from("/mock/content"),
            TemplateRegistry::new(),
            FileMap::new(),
        );
        let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
        screen.apply_remote_content(vec![(
            "items/sword.toml".to_string(),
            item_sword.to_string(),
        )]);

        // Select the swords node in the tree
        let idx = screen
            .tree
            .flatten()
            .iter()
            .position(|(_, node)| node.data.category == "items" && node.data.id == "sword");
        let idx = idx.expect("sword node should exist in tree");
        screen.tree.selected = Some(idx);

        let items_before = screen.working_registry.items.len();
        screen.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));

        assert_eq!(screen.working_registry.items.len(), items_before + 1);
        assert_eq!(screen.draft_data.len(), 1);
        assert_eq!(screen.focus, Focus::Detail);
        let new_item = screen
            .working_registry
            .items
            .iter()
            .find(|(id, _)| *id != "sword")
            .map(|(id, _)| id.clone())
            .expect("a new item draft should exist");
        assert!(screen
            .draft_data
            .contains_key(&("items".to_string(), new_item)));

        // bare n must do nothing even with a selection
        screen.show_help = false;
        screen.focus = Focus::Tree;
        let before = screen.draft_data.len();
        screen.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(screen.draft_data.len(), before);
    }
}
