use oxide_core::templates::TemplateRegistry;
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyEvent, MouseEvent},
    layout::Rect,
    style::Color,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use super::{EntityContext, Screen, entity_inspector::EntityInspectorScreen};
use crate::components::{Button, CommandAction, ContextMenu, Modal, ScrollState, Tree};
use crate::content::{self, FileMap};
use crate::theme;
use oxide_core::format::RichText;

mod area_rename;
mod collection_view;
mod crud;
mod input;
mod render;
mod tree_builder;

#[cfg(test)]
mod tests;

pub use collection_view::{CollectionDashboardState, CollectionTarget, UnsavedCollectionItem};

pub(crate) use crud::{clean_remote_path, remove_from_registry};
pub use crud::{entity_exists_in_registry, insert_draft_into_registry};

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

pub(super) struct PreviewState {
    pub(super) title: String,
    pub(super) content: RichText,
}

pub struct EntitiesScreen {
    pub(super) tree: Tree<NodeInfo>,
    pub(super) expanded_keys: HashSet<String>,
    pub(super) content_path: PathBuf,
    pub registry: TemplateRegistry,
    pub working_registry: TemplateRegistry,
    pub(super) file_map: FileMap,
    pub(super) scrollbar: ScrollState,
    pub(super) last_click: Option<(Instant, usize)>,
    pub detail: Option<EntityInspectorScreen>,
    pub focus: Focus,
    pub(super) show_help: bool,
    pub(super) search: Option<String>,
    pub(super) search_focus: bool,
    pub(super) preview: Option<PreviewState>,
    /// (category, id) -> raw TOML content for entities not yet written to disk.
    pub(super) draft_data: HashMap<(String, String), String>,
    /// Entities with in-memory edits not yet saved to disk.
    pub(super) unsaved: HashSet<(String, String)>,
    /// (category, current id) -> on-disk id for saved entities with a pending rename.
    pub(super) renames: HashMap<(String, String), String>,
    /// Remote file catalog received via content.list RPC endpoint.
    pub remote_catalog: Option<HashMap<String, RemoteFileInfo>>,
    /// Remote raw content for singleton config/text files (`socials`, `weather`, `motd`, `banner`).
    pub(super) remote_raw_files: HashMap<String, String>,
    /// Unsaved in-memory edits for singleton config/text files preserved across entity switches.
    pub(super) unsaved_raw_files: HashMap<String, String>,
    /// Last fetched remote content, used to find what references an area.
    pub(super) remote_files: std::collections::BTreeMap<String, String>,
    /// New ID of the area rename already checked for dependents.
    pub(super) checked_rename: Option<String>,
    pub(super) rename_prompt: Option<crate::components::Dialog>,
    /// Remote synchronization and connection state.
    pub sync_state: RemoteSyncState,
    /// Pending action to be taken by App event loop.
    pub pending_action: crate::screens::ScreenAction,
    /// Set whenever `draft_data` changes so the App can persist the sidecar.
    pub(super) drafts_dirty: bool,
    pub(super) context_menu: Option<ContextMenu>,
    pub(super) overlay_modal: Modal,
    pub(super) collection_dashboard: CollectionDashboardState,
    pub(super) show_collection: bool,
    pub(super) sidebar_new_rect: Option<Rect>,
    pub(super) sidebar_search_rect: Option<Rect>,
    pub(super) sidebar_sync_rect: Option<Rect>,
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
            expanded_keys: HashSet::new(),
            content_path,
            working_registry: registry.clone(),
            registry,
            file_map,
            scrollbar: ScrollState::new(),
            last_click: None,
            detail: None,
            focus: Focus::Tree,
            show_help: false,
            search: None,
            search_focus: false,
            preview: None,
            draft_data: HashMap::new(),
            unsaved: HashSet::new(),
            renames: HashMap::new(),
            remote_catalog: None,
            remote_raw_files: HashMap::new(),
            unsaved_raw_files: HashMap::new(),
            remote_files: Default::default(),
            checked_rename: None,
            rename_prompt: None,
            sync_state: RemoteSyncState::Local,
            pending_action: crate::screens::ScreenAction::None,
            drafts_dirty: false,
            context_menu: None,
            overlay_modal: Modal::new("")
                .with_buttons(vec![Button::new("Close", theme::ButtonVariant::Neutral)]),
            collection_dashboard: CollectionDashboardState::new(),
            show_collection: false,
            sidebar_new_rect: None,
            sidebar_search_rect: None,
            sidebar_sync_rect: None,
        };
        screen.rebuild_tree();
        screen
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

    pub(super) fn total_entity_count(&self) -> usize {
        let r = &self.working_registry;
        let rooms: usize = r.areas.values().map(|a| a.rooms.len()).sum();
        r.areas.len()
            + rooms
            + r.items.len()
            + r.mobs.len()
            + r.quests.len()
            + r.factions.len()
            + r.recipes.len()
            + r.shops.len()
            + r.deities.len()
            + r.races.len()
            + r.classes.len()
            + r.skills.len()
            + r.stances.len()
            + r.sets.len()
            + r.affixes.len()
            + r.passives.len()
    }

    pub fn registry(&self) -> &TemplateRegistry {
        &self.registry
    }

    fn tree_width_pct(&self, area_width: u16) -> u16 {
        (area_width * 25 / 100).clamp(20, 35)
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
        Some(&self.working_registry)
    }

    fn update_registry(&mut self, registry: &TemplateRegistry) {
        self.registry = registry.clone();
        self.working_registry = registry.clone();
        self.rebuild_tree();
    }

    fn set_online(&mut self, online: bool) {
        self.set_online_status(online);
    }

    fn inspect_entity(&mut self, category: &str, id: &str) {
        let target_id = if category == "rooms" {
            id.split_once(':').map(|(_, r)| r).unwrap_or(id)
        } else {
            id
        };
        self.open_detail(category.to_string(), target_id.to_string());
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
            || self.rename_prompt.is_some()
            || self.preview.is_some()
            || self.context_menu.is_some()
            || self
                .detail
                .as_ref()
                .is_some_and(|d| d.modal_overlay_active())
    }

    fn is_editing(&self) -> bool {
        self.search_focus
            || (self.focus == Focus::Detail
                && !self.show_collection
                && self.detail.as_ref().is_some_and(|d| d.is_editing()))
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
        if let Some(detail) = &self.detail
            && let Some((_field, script_path)) = detail.get_first_script()
        {
            cmds.push((
                "Open Script".to_string(),
                CommandAction::OpenScript(Some(script_path.to_string_lossy().to_string())),
            ));
        }
        cmds.push(("Duplicate".to_string(), CommandAction::DuplicateEntity));
        cmds
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.handle_key_inner(key)
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        self.handle_mouse_inner(mouse, area)
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        self.handle_command_action_inner(action)
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.render_inner(area, buf, mouse_pos)
    }
}
