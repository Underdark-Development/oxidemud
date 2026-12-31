use crate::components::CommandAction;
use crate::components::command_palette::CommandPalette;
use crate::components::menu_bar::MenuBar;
use crate::config_file::{PrefsConfig, SpadeConfig};
use crate::content::{self, FileMap};
use crate::network::ConnectionStatus;
use crate::screens::entities::EntitiesScreen;
use crate::screens::live_dashboard::LiveDashboardScreen;
use crate::screens::map_view::MapViewScreen;
use crate::screens::script_console::ScriptConsoleScreen;
use crate::screens::spade_logs::SpadeLogsScreen;
use crate::screens::validation_panel::ValidationPanelScreen;
use crate::screens::{Screen, ScreenId};
use oxide_core::templates::TemplateRegistry;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    crossterm::{
        execute,
        terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
    },
    layout::Rect,
};
use std::io;
use std::path::PathBuf;
use std::time::Instant;

type Tui = Terminal<CrosstermBackend<io::Stdout>>;

/// Returns the current UTC wall clock as `HH:MM:SS`.
fn now_hms() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    Offline,
    Online,
}

pub struct App {
    pub mode: Mode,
    pub should_quit: bool,
    pub mouse_pos: Option<(u16, u16)>,
    pub status_message: Option<(String, Instant)>,
    pub connection_url: Option<String>,
    pub connection_host: String,
    pub connection_port: u16,
    pub connection_tls: bool,
    pub api_key: Option<String>,
    pub prefs: PrefsConfig,
    pub content_path: PathBuf,
    pub screens: Vec<Box<dyn Screen>>,
    pub active_screen: ScreenId,
    pub prev_primary_screen: ScreenId,
    pub registry: TemplateRegistry,
    pub file_map: FileMap,
    pub menu_bar: MenuBar,
    pub command_palette_open: bool,
    pub command_palette: CommandPalette,
    pub quit_dialog: Option<crate::components::Dialog>,
    pub pending_quit_after_saves: bool,
    pub pending_save_rpcs: usize,
    pub notification_history: Vec<(String, String)>,
    pub notification_dialog: Option<crate::components::Dialog>,
    pub network_client: Option<crate::network::SpadeNetworkClient>,
    pub rpc_resp_tx:
        tokio::sync::mpsc::UnboundedSender<(String, Result<serde_json::Value, String>)>,
    pub rpc_resp_rx:
        tokio::sync::mpsc::UnboundedReceiver<(String, Result<serde_json::Value, String>)>,
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = restore_terminal();
    }
}

impl App {
    pub fn new(cli: crate::config::Config, file_config: SpadeConfig) -> Self {
        let mode = cli.mode();
        let mut host = cli
            .connect_host
            .unwrap_or_else(|| file_config.connection.host.clone());
        let mut port = cli.connect_port.unwrap_or(file_config.connection.port);
        let url = cli.url.clone();
        let mut tls = file_config.connection.tls
            || url
                .as_ref()
                .map(|u| u.starts_with("wss://") || u.starts_with("https://"))
                .unwrap_or(false);

        if let Some(ref u) = url
            && let Some((parsed_host, parsed_port, parsed_tls)) =
                crate::network::parse_host_port_from_url(u)
        {
            host = parsed_host;
            port = parsed_port;
            tls = parsed_tls;
        }

        let api_key = cli.api_key.or(file_config.connection.api_key);
        let content_path = PathBuf::from(file_config.content_path.clone());

        let (registry, file_map) = if mode == Mode::Online {
            (TemplateRegistry::default(), FileMap::new())
        } else {
            content::load_templates(&content_path)
        };
        let mut entities =
            EntitiesScreen::new_shared(content_path.clone(), registry.clone(), file_map.clone());
        entities.restore_drafts(crate::config_file::drafts::load());
        let mut map_view =
            MapViewScreen::new(content_path.clone(), registry.clone(), file_map.clone());
        let mut script_console = ScriptConsoleScreen::with_content_path(content_path.clone());
        let mut live_dashboard = LiveDashboardScreen::new();

        if mode == Mode::Online {
            entities.set_online_status(true);
            map_view.set_online(true);
            script_console.set_online(true);
        }

        let default_target = if let Some(ref u) = url {
            u.clone()
        } else {
            format!("{}:{}", host, port)
        };
        live_dashboard.connect_input = default_target;
        live_dashboard.connect_dialog = crate::screens::live_dashboard::ConnectDialogState::new(
            host.clone(),
            port.to_string(),
            tls,
            api_key.clone().unwrap_or_default(),
            true,
        );

        let screens: Vec<Box<dyn Screen>> = vec![
            Box::new(entities),
            Box::new(map_view),
            Box::new(ValidationPanelScreen::with_content_path_online(
                content_path.clone(),
                registry.clone(),
                mode == Mode::Online,
            )),
            Box::new(script_console),
            Box::new(live_dashboard),
            Box::new(SpadeLogsScreen::new()),
        ];

        let (rpc_resp_tx, rpc_resp_rx) = tokio::sync::mpsc::unbounded_channel();

        let active_screen = if let Some(ref screen_query) = cli.screen {
            match ScreenId::from_pattern(screen_query) {
                Some(screen_id) => screen_id,
                None => {
                    eprintln!(
                        "Warning: unknown screen '{}', defaulting to Entities Editor",
                        screen_query
                    );
                    ScreenId::Entities
                }
            }
        } else {
            ScreenId::Entities
        };
        let prev_primary_screen = if active_screen == ScreenId::SpadeLogs {
            ScreenId::Entities
        } else {
            active_screen
        };

        Self {
            mode,
            should_quit: false,
            mouse_pos: None,
            status_message: None,
            connection_url: url.clone(),
            connection_host: host.clone(),
            connection_port: port,
            connection_tls: tls,
            api_key: api_key.clone(),
            prefs: file_config.prefs,
            content_path,
            screens,
            active_screen,
            prev_primary_screen,
            registry,
            file_map,
            menu_bar: MenuBar::new(),
            command_palette_open: false,
            command_palette: CommandPalette::new(),
            quit_dialog: None,
            pending_quit_after_saves: false,
            pending_save_rpcs: 0,
            notification_history: Vec::new(),
            notification_dialog: None,
            rpc_resp_tx,
            rpc_resp_rx,
            network_client: if mode != Mode::Offline {
                Some(crate::network::SpadeNetworkClient::connect(
                    url.as_deref(),
                    &host,
                    port,
                    tls,
                    api_key,
                ))
            } else {
                None
            },
        }
    }

    pub fn connection_status(&self) -> ConnectionStatus {
        self.network_client
            .as_ref()
            .map(|c| c.status())
            .unwrap_or(ConnectionStatus::Disconnected)
    }

    pub fn ping_ms(&self) -> u64 {
        self.network_client
            .as_ref()
            .map(|c| c.ping_ms())
            .unwrap_or(0)
    }

    pub fn rpc(&self) -> Option<std::sync::Arc<oxide_ws_rpc::RpcClient>> {
        self.network_client.as_ref().and_then(|c| c.rpc())
    }

    /// Flushes modified builder drafts to the sidecar file on disk.
    fn flush_dirty_drafts(&mut self) {
        let entities_idx = ScreenId::Entities.as_index();
        let (mut drafts_dirty, mut pending_drafts) = (false, std::collections::BTreeMap::new());
        if let Some(entities) = self.screens[entities_idx]
            .as_any_mut()
            .downcast_mut::<crate::screens::entities::EntitiesScreen>()
        {
            drafts_dirty = entities.take_drafts_dirty();
            if drafts_dirty {
                pending_drafts = entities.drafts_map();
            }
        }
        if drafts_dirty && let Err(e) = crate::config_file::drafts::save(&pending_drafts) {
            self.add_spade_log(format!("[DRAFTS] Failed to persist drafts: {e}"));
            self.set_status(format!("⚠️ Draft persistence error: {e}"));
        }
    }

    /// Save all unsaved entities and scripts before quitting, aborting quit on error or waiting for RPC saves.
    pub fn save_all_and_quit(&mut self) {
        if self.mode == Mode::Online && self.rpc().is_none() {
            self.pending_quit_after_saves = false;
            self.set_status("⚠️ Save & Quit aborted: not connected to server RPC");
            return;
        }
        let mut save_error: Option<String> = None;
        let entities_idx = ScreenId::Entities.as_index();
        if self.screens[entities_idx].unsaved_count() > 0 {
            match self.screens[entities_idx].handle_command_action(&CommandAction::SaveAllEntities)
            {
                Ok(true) => {
                    self.propagate_registry();
                    self.handle_action();
                }
                Ok(false) => {}
                Err(e) => {
                    save_error = Some(e);
                }
            }
        }
        if save_error.is_none() {
            let script_idx = ScreenId::ScriptConsole.as_index();
            if self.screens[script_idx].unsaved_count() > 0 {
                match self.screens[script_idx].handle_command_action(&CommandAction::SaveEntity) {
                    Ok(true) => {
                        self.handle_action();
                    }
                    Ok(false) => {}
                    Err(e) => {
                        save_error = Some(e);
                    }
                }
            }
        }
        if let Some(e) = save_error {
            self.pending_quit_after_saves = false;
            self.set_status(format!("⚠️ Save & Quit aborted: {e}"));
        } else if self.pending_save_rpcs == 0 {
            self.flush_dirty_drafts();
            self.should_quit = true;
        } else {
            self.pending_quit_after_saves = true;
            self.set_status("Saving changes before quitting...");
        }
    }

    pub fn confirm_quit(&mut self) {
        let total_unsaved: usize = self.screens.iter().map(|s| s.unsaved_count()).sum();
        if total_unsaved > 0 {
            self.quit_dialog = Some(crate::components::Dialog::new(
                crate::theme::DialogTone::Destructive,
                "Unsaved Changes",
                &format!(
                    "You have unsaved changes in {} entity/entities.\nDo you want to save before quitting?",
                    total_unsaved
                ),
                &[
                    "Cancel".into(),
                    "Save & Quit".into(),
                    "Quit Without Saving".into(),
                ],
            ));
        } else {
            self.should_quit = true;
        }
    }

    pub fn active_screen(&self) -> &dyn Screen {
        &*self.screens[self.active_screen.as_index()]
    }

    pub fn active_screen_mut(&mut self) -> &mut dyn Screen {
        &mut *self.screens[self.active_screen.as_index()]
    }

    pub fn switch_screen(&mut self, id: ScreenId) {
        let target = if id == ScreenId::SpadeLogs && self.active_screen == ScreenId::SpadeLogs {
            self.prev_primary_screen
        } else {
            if self.active_screen != ScreenId::SpadeLogs {
                self.prev_primary_screen = self.active_screen;
            }
            id
        };
        self.active_screen = target;
        let entities_idx = ScreenId::Entities.as_index();
        if let Some(registry) = self.snapshot_entities_registry() {
            let idx = target.as_index();
            if idx < self.screens.len() && idx != entities_idx {
                self.screens[idx].update_registry(&registry);
            }
        }
        if target == ScreenId::MapView {
            self.sync_map_unsaved_state();
        }
    }

    pub fn refresh_remote_content(&mut self) {
        if self.mode != Mode::Online {
            self.reload_content();
            return;
        }
        if let Some(rpc) = self.rpc() {
            let desc = "fetch remote content catalog".to_string();
            let tx = self.rpc_resp_tx.clone();
            let params = serde_json::json!({ "include_content": true });
            self.add_spade_log("[RPC] Refreshing remote content (content.list)".to_string());
            self.set_status("Refreshing entities from server...");
            tokio::spawn(async move {
                let res = rpc
                    .call("content.list", params)
                    .await
                    .map_err(|e| e.to_string());
                let _ = tx.send((desc, res));
            });
        } else {
            self.set_status("⚠️ Cannot refresh: not connected to server. Auto-reconnecting...");
            self.add_spade_log(
                "[RPC ERROR] Cannot refresh: not connected to server RPC".to_string(),
            );
        }
    }

    pub fn reload_content(&mut self) {
        if self.mode == Mode::Online {
            self.refresh_remote_content();
        } else {
            self.screens[ScreenId::Entities.as_index()].reload();
            self.propagate_registry();
            self.set_status("Content reloaded from disk");
        }
    }

    /// Clones the Entities screen's registry into `self.registry` and returns
    /// the snapshot so callers can fan it out to other screens.
    fn snapshot_entities_registry(&mut self) -> Option<TemplateRegistry> {
        let entities_idx = ScreenId::Entities.as_index();
        if let Some(entities) = self.screens[entities_idx]
            .as_any_mut()
            .downcast_mut::<EntitiesScreen>()
        {
            entities.sync_detail_changes();
        }
        let registry = self.screens[entities_idx].registry()?.clone();
        self.registry = registry.clone();
        Some(registry)
    }

    /// Syncs unsaved room IDs and the saved baseline registry from EntitiesScreen into MapViewScreen.
    fn sync_map_unsaved_state(&mut self) {
        let (unsaved, baseline) = self.screens[ScreenId::Entities.as_index()]
            .as_any_mut()
            .downcast_ref::<EntitiesScreen>()
            .map(|e| (e.unsaved_room_ids(), e.registry.clone()))
            .unwrap_or_default();
        if let Some(map_view) = self.screens[ScreenId::MapView.as_index()]
            .as_any_mut()
            .downcast_mut::<MapViewScreen>()
        {
            map_view.set_unsaved_rooms(unsaved);
            map_view.set_baseline_registry(&baseline);
        }
    }

    /// Pushes the current Entities screen registry snapshot to every other
    /// screen. Called after any mutation that rebuilds the registry contents.
    fn propagate_registry(&mut self) {
        if let Some(registry) = self.snapshot_entities_registry() {
            for i in 1..self.screens.len() {
                self.screens[i].update_registry(&registry);
            }
        }
        self.sync_map_unsaved_state();
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    /// Records a timestamped entry in the Notification History dialog
    /// (bounded to the most recent entries so the dialog stays readable).
    pub fn push_notification(&mut self, msg: impl Into<String>) {
        let ts = now_hms();
        self.notification_history.push((ts, msg.into()));
        if self.notification_history.len() > 100 {
            self.notification_history.remove(0);
        }
    }

    pub fn add_spade_log(&mut self, line: String) {
        if let Some(screen) = self.screens.get_mut(ScreenId::SpadeLogs.as_index())
            && let Some(logs) = screen.as_any_mut().downcast_mut::<SpadeLogsScreen>()
        {
            logs.add_log(line);
        }
    }

    fn set_screens_online(&mut self, online: bool) {
        for screen in &mut self.screens {
            screen.set_online(online);
        }
    }

    pub fn toggle_mouse(&mut self) {
        self.prefs.mouse = !self.prefs.mouse;
        let mut stdout = io::stdout();
        use std::io::Write;
        let result = if self.prefs.mouse {
            execute!(stdout, ratatui::crossterm::event::EnableMouseCapture)
                .and_then(|_| write!(stdout, "\x1b[?1003h"))
                .and_then(|_| stdout.flush())
        } else {
            write!(stdout, "\x1b[?1003l")
                .and_then(|_| execute!(stdout, ratatui::crossterm::event::DisableMouseCapture))
                .map(|_| ())
        };
        match result {
            Ok(()) => {
                self.set_status(if self.prefs.mouse {
                    "Mouse input: on"
                } else {
                    "Mouse input: off"
                });
            }
            Err(e) => {
                self.add_spade_log(format!("[ERROR] Failed to toggle mouse capture: {e}"));
            }
        }
    }

    pub fn clear_hover(&mut self) {
        self.mouse_pos = None;
    }

    pub fn handle_command_action(&mut self, action: CommandAction) {
        match action {
            CommandAction::ValidateContent => {
                self.set_status("Opening Validation Panel");
                self.switch_screen(ScreenId::Validation);
            }
            CommandAction::Quit => {
                self.confirm_quit();
            }
            CommandAction::SwitchScreen(idx) => {
                if let Some(id) = ScreenId::from_index(idx) {
                    self.switch_screen(id);
                    let active_name = self.active_screen.name();
                    self.set_status(format!("Switched to {active_name}"));
                }
            }
            CommandAction::ShowNotificationHistory => {
                let history_text = if self.notification_history.is_empty() {
                    "No notifications logged yet.".to_string()
                } else {
                    self.notification_history
                        .iter()
                        .rev()
                        .take(15)
                        .map(|(t, m)| format!("[{t}] {m}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.notification_dialog = Some(crate::components::Dialog::new(
                    crate::theme::DialogTone::Info,
                    "Notification History",
                    &history_text,
                    &["Close".into()],
                ));
            }
            CommandAction::ShowAbout => {
                self.set_status(format!("OxideMUD — spade v{}", env!("CARGO_PKG_VERSION")));
            }
            CommandAction::ReloadContent | CommandAction::RefreshServerContent => {
                self.reload_content();
            }
            CommandAction::CreateEntity(cat) => {
                let entities_idx = ScreenId::Entities.as_index();
                if self.active_screen != ScreenId::Entities {
                    self.switch_screen(ScreenId::Entities);
                }
                match self.screens[entities_idx]
                    .handle_command_action(&CommandAction::CreateEntity(cat.clone()))
                {
                    Ok(true) => {
                        self.propagate_registry();
                        self.set_status(format!("Created new {cat}"));
                    }
                    Ok(false) => {
                        self.set_status(format!("Could not create new {cat}"));
                    }
                    Err(e) => {
                        self.set_status(format!("Error: {e}"));
                    }
                }
                self.handle_action();
            }
            CommandAction::SwitchMode(mode) => {
                let old_mode = self.mode;
                self.mode = mode;
                self.set_status(format!("Switched execution mode to {:?}", mode));
                if mode == Mode::Offline && old_mode != Mode::Offline {
                    self.pending_quit_after_saves = false;
                    self.pending_save_rpcs = 0;
                    self.network_client = None;
                    self.set_screens_online(false);
                    self.reload_content();
                } else if mode == Mode::Online && old_mode == Mode::Offline {
                    self.set_screens_online(true);
                    if self.network_client.is_none() {
                        let host = self.connection_host.clone();
                        let port = self.connection_port;
                        let url = self.connection_url.clone();
                        let tls = self.connection_tls;
                        let api_key = self.api_key.clone();
                        self.network_client = Some(crate::network::SpadeNetworkClient::connect(
                            url.as_deref(),
                            &host,
                            port,
                            tls,
                            api_key,
                        ));
                    } else if self.connection_status() == ConnectionStatus::Connected {
                        self.refresh_remote_content();
                    }
                }
            }
            CommandAction::ConnectServer => {
                let host = self.connection_host.clone();
                let port = self.connection_port;
                let url = self.connection_url.clone();
                let tls = self.connection_tls;
                let api_key = self.api_key.clone();
                self.add_spade_log(format!(
                    "[NETWORK] Connecting to {}:{} (tls: {})...",
                    host, port, tls
                ));
                self.network_client = Some(crate::network::SpadeNetworkClient::connect(
                    url.as_deref(),
                    &host,
                    port,
                    tls,
                    api_key,
                ));
                self.mode = Mode::Online;
                self.set_screens_online(true);
                self.set_status(format!("Connecting to {}:{}...", host, port));
            }
            CommandAction::DisconnectServer => {
                self.add_spade_log("[NETWORK] Disconnected from server (manual).".to_string());
                self.pending_quit_after_saves = false;
                self.pending_save_rpcs = 0;
                self.network_client = None;
                self.mode = Mode::Offline;
                self.set_screens_online(false);
                self.set_status("Disconnected from server.");
                self.push_notification("Disconnected from server — edits kept in memory");
                self.reload_content();
            }
            ref action => {
                let is_map_save = matches!(action, CommandAction::SaveEntity)
                    && self.active_screen == ScreenId::MapView;
                let target_screen = match action {
                    CommandAction::SaveAllEntities => ScreenId::Entities.as_index(),
                    _ if is_map_save => ScreenId::Entities.as_index(),
                    _ => self.active_screen.as_index(),
                };
                let effective_action = if is_map_save {
                    CommandAction::SaveAllEntities
                } else {
                    action.clone()
                };
                match self.screens[target_screen].handle_command_action(&effective_action) {
                    Ok(true) => {
                        if target_screen == ScreenId::Entities.as_index() {
                            self.propagate_registry();
                        }

                        let msg = match effective_action {
                            CommandAction::CreateEntity(cat) => format!("Created new {cat}"),
                            CommandAction::SaveEntity => "Entity saved".into(),
                            CommandAction::SaveAllEntities => "All entities saved".into(),
                            CommandAction::EditEntity => "Editing entity".into(),
                            CommandAction::DeleteEntity => "Deleting entity...".into(),
                            CommandAction::LookRoom => "Showing room preview".into(),
                            CommandAction::LookMobRoom => "Showing mob preview".into(),
                            CommandAction::LookMobDetail => "Showing mob detail".into(),
                            CommandAction::LookItem => "Showing item preview".into(),
                            CommandAction::GoToParent => "Navigated to parent".into(),
                            CommandAction::ExpandAll => "Expanded all nodes".into(),
                            CommandAction::CollapseAll => "Collapsed all nodes".into(),
                            CommandAction::ToggleSearch => "Search mode activated".into(),
                            CommandAction::ReloadContent => {
                                if self.mode == Mode::Online {
                                    "Refreshing from server...".into()
                                } else {
                                    "Content reloaded from disk".into()
                                }
                            }
                            CommandAction::RefreshServerContent => {
                                "Refreshing from server...".into()
                            }
                            CommandAction::RevertEntity => "Entity reverted to baseline".into(),
                            CommandAction::ToggleHelp => "Help toggled".into(),
                            _ => String::new(),
                        };
                        if !msg.is_empty() {
                            self.set_status(msg);
                        }
                    }
                    Ok(false) => {
                        self.set_status(format!("Not yet implemented: {action:?}"));
                    }
                    Err(e) => {
                        self.set_status(format!("Error: {e}"));
                    }
                }
                self.handle_action();
            }
        }
    }

    pub fn handle_action(&mut self) {
        for idx in 0..self.screens.len() {
            if let Some(msg) = self.screens[idx].take_status_message() {
                self.set_status(msg);
            }
            let action = self.screens[idx].take_action();
            match action {
                crate::screens::ScreenAction::Inspect(category, id) => {
                    self.switch_screen(ScreenId::Entities);
                    let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                    if let Some(entities) = entities_screen
                        .as_any_mut()
                        .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                    ) {
                        entities.inspect_entity(&category, &id);
                    }
                }
                crate::screens::ScreenAction::JumpToMapView(room_key) => {
                    self.switch_screen(ScreenId::MapView);
                    let map_screen = &mut self.screens[ScreenId::MapView.as_index()];
                    if let Some(map_view) = map_screen
                        .as_any_mut()
                        .downcast_mut::<crate::screens::map_view::MapViewScreen>(
                    ) {
                        map_view.focus_room(&room_key);
                    }
                }
                crate::screens::ScreenAction::StageRoomEdits {
                    edits,
                    inspect_after,
                } => {
                    let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                    if let Some(entities) = entities_screen
                        .as_any_mut()
                        .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                    ) {
                        entities.stage_room_edits(edits);
                    }
                    self.propagate_registry();
                    if let Some((category, id)) = inspect_after {
                        self.switch_screen(ScreenId::Entities);
                        let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                        if let Some(entities) = entities_screen
                            .as_any_mut()
                            .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                        ) {
                            entities.inspect_entity(&category, &id);
                        }
                    }
                }
                crate::screens::ScreenAction::ReloadContent => {
                    self.reload_content();
                }
                crate::screens::ScreenAction::ReloadAndInspect(category, id) => {
                    self.reload_content();
                    self.switch_screen(ScreenId::Entities);
                    let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                    if let Some(entities) = entities_screen
                        .as_any_mut()
                        .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                    ) {
                        entities.inspect_entity(&category, &id);
                    }
                }
                crate::screens::ScreenAction::LoadScript(path) => {
                    self.switch_screen(ScreenId::ScriptConsole);
                    self.screens[ScreenId::ScriptConsole.as_index()].load_script_file(&path);
                    self.set_status(format!("Loaded script {}", path.display()));
                }
                crate::screens::ScreenAction::RpcCall {
                    method,
                    params,
                    description,
                } => {
                    if let Some(rpc) = self.rpc() {
                        if description.starts_with("save remote entity ")
                            || description.starts_with("save remote script ")
                        {
                            self.pending_save_rpcs = self.pending_save_rpcs.saturating_add(1);
                        }
                        let desc = description.clone();
                        let tx = self.rpc_resp_tx.clone();
                        self.add_spade_log(format!("[RPC] Dispatching {description} ({method})"));
                        tokio::spawn(async move {
                            let res = rpc.call(&method, params).await.map_err(|e| e.to_string());
                            let _ = tx.send((desc, res));
                        });
                        self.set_status(format!("Sending {description}..."));
                    } else {
                        self.pending_quit_after_saves = false;
                        if let Some(dash) = self.screens[ScreenId::LiveDashboard.as_index()]
                            .as_any_mut()
                            .downcast_mut::<crate::screens::live_dashboard::LiveDashboardScreen>()
                        {
                            dash.clear_loading_spinners();
                        }
                        self.add_spade_log(format!(
                            "[RPC ERROR] Cannot {description}: not connected to server RPC (edits kept in memory)"
                        ));
                        self.set_status(format!(
                            "⚠️ Cannot {description}: not connected. Auto-reconnecting... (edits kept in memory)"
                        ));
                    }
                }
                crate::screens::ScreenAction::RpcBatch(calls) => {
                    if let Some(rpc) = self.rpc() {
                        let total = calls.len();
                        let all_writes = total > 0
                            && calls.iter().all(|a| {
                                matches!(
                                    a,
                                    crate::screens::ScreenAction::RpcCall { method, .. }
                                        if method == "content.write"
                                )
                            });
                        let has_write = calls.iter().any(|a| {
                            matches!(
                                a,
                                crate::screens::ScreenAction::RpcCall { method, .. }
                                    if method == "content.write"
                            )
                        });
                        let has_delete = calls.iter().any(|a| {
                            matches!(
                                a,
                                crate::screens::ScreenAction::RpcCall { method, .. }
                                    if method == "content.delete"
                            )
                        });
                        let run_sequential = has_write && has_delete;
                        if run_sequential {
                            let mut batch = Vec::new();
                            for action in calls {
                                if let crate::screens::ScreenAction::RpcCall {
                                    method,
                                    params,
                                    description,
                                } = action
                                {
                                    if description.starts_with("save remote entity ") {
                                        self.pending_save_rpcs =
                                            self.pending_save_rpcs.saturating_add(1);
                                    }
                                    self.add_spade_log(format!(
                                        "[RPC] Dispatching {description} ({method}) [sequential]"
                                    ));
                                    batch.push((method, params, description));
                                }
                            }
                            let tx = self.rpc_resp_tx.clone();
                            let rpc = rpc.clone();
                            tokio::spawn(async move {
                                let mut iter = batch.into_iter();
                                while let Some((method, params, desc)) = iter.next() {
                                    let res =
                                        rpc.call(&method, params).await.map_err(|e| e.to_string());
                                    let failed = res.is_err();
                                    let _ = tx.send((desc, res));
                                    if failed && method == "content.write" {
                                        for (_, _, skipped_desc) in iter {
                                            let _ = tx.send((
                                                skipped_desc,
                                                Err("skipped: earlier write in batch failed"
                                                    .to_string()),
                                            ));
                                        }
                                        break;
                                    }
                                }
                            });
                        } else {
                            for action in calls {
                                if let crate::screens::ScreenAction::RpcCall {
                                    method,
                                    params,
                                    description,
                                } = action
                                {
                                    if description.starts_with("save remote entity ") {
                                        self.pending_save_rpcs =
                                            self.pending_save_rpcs.saturating_add(1);
                                    }
                                    let desc = description.clone();
                                    let tx = self.rpc_resp_tx.clone();
                                    let rpc = rpc.clone();
                                    self.add_spade_log(format!(
                                        "[RPC] Dispatching {description} ({method})"
                                    ));
                                    tokio::spawn(async move {
                                        let res = rpc
                                            .call(&method, params)
                                            .await
                                            .map_err(|e| e.to_string());
                                        let _ = tx.send((desc, res));
                                    });
                                }
                            }
                        }
                        if all_writes {
                            self.set_status(format!("Saving {total} entities remotely..."));
                        } else {
                            self.set_status(format!("Dispatching {total} requests..."));
                        }
                    } else {
                        self.pending_quit_after_saves = false;
                        self.add_spade_log(
                            "[RPC ERROR] Cannot save entities: not connected to server RPC (edits kept in memory)".into(),
                        );
                        self.set_status("⚠️ Cannot save entities: not connected. Auto-reconnecting... (edits kept in memory)");
                    }
                }
                crate::screens::ScreenAction::Reconnect {
                    host,
                    port,
                    tls,
                    api_key,
                    url,
                    save_default,
                } => {
                    self.add_spade_log(format!(
                        "[NETWORK] Reconnecting to {}:{} (tls: {})...",
                        host, port, tls
                    ));
                    self.connection_host = host.clone();
                    self.connection_port = port;
                    self.connection_tls = tls;
                    self.api_key = api_key.clone();
                    self.connection_url = url.clone();
                    self.mode = Mode::Online;
                    self.pending_quit_after_saves = false;
                    self.pending_save_rpcs = 0;

                    if save_default {
                        let mut cfg = crate::config_file::load_config();
                        cfg.connection.host = host.clone();
                        cfg.connection.port = port;
                        cfg.connection.tls = tls;
                        cfg.connection.api_key = api_key.clone();
                        if let Err(e) = crate::config_file::save_config(&cfg) {
                            self.add_spade_log(format!(
                                "[CONFIG ERROR] Failed to save config: {e}"
                            ));
                            self.set_status(format!("Config save error: {e}"));
                        } else {
                            self.add_spade_log(
                                "[CONFIG] Connection saved to config.toml".to_string(),
                            );
                            self.set_status("Connection saved to config.toml");
                        }
                    }

                    self.network_client = Some(crate::network::SpadeNetworkClient::connect(
                        url.as_deref(),
                        &host,
                        port,
                        tls,
                        api_key,
                    ));
                    self.set_status(format!("Connecting to {}:{}...", host, port));
                }
                crate::screens::ScreenAction::None => {}
            }
        }
    }

    pub async fn run(&mut self) -> color_eyre::Result<()> {
        let mut terminal = init_terminal(self.prefs.mouse)?;
        let _guard = TerminalGuard;
        let mut event_loop = crate::event::EventLoop::new()?;
        let mut last_conn_status = self.connection_status();

        while !self.should_quit {
            // Persist unsaved builder drafts when they change.
            self.flush_dirty_drafts();

            while let Ok((desc, res)) = self.rpc_resp_rx.try_recv() {
                match res {
                    Ok(val) => {
                        let msg = val
                            .get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("Success");
                        self.add_spade_log(format!("[RPC SUCCESS] {desc}: {msg}"));
                        self.set_status(format!("{desc}: {msg}"));

                        if desc == "fetch remote content catalog" {
                            if let Some(files_val) = val.get("files").and_then(|f| f.as_array()) {
                                let mut parsed_files = Vec::new();
                                let mut content_files = Vec::new();
                                for f in files_val {
                                    if let (Some(path), Some(cat)) = (
                                        f.get("path").and_then(|p| p.as_str()),
                                        f.get("category").and_then(|c| c.as_str()),
                                    ) {
                                        parsed_files.push(
                                            crate::screens::entities::RemoteFileInfo {
                                                path: path.to_string(),
                                                category: cat.to_string(),
                                                size_bytes: f
                                                    .get("size_bytes")
                                                    .and_then(|s| s.as_u64())
                                                    .unwrap_or(0),
                                                modified: f
                                                    .get("modified")
                                                    .and_then(|m| m.as_u64())
                                                    .unwrap_or(0),
                                            },
                                        );
                                        if let Some(content) =
                                            f.get("content").and_then(|c| c.as_str())
                                        {
                                            content_files
                                                .push((path.to_string(), content.to_string()));
                                        }
                                    }
                                }
                                let count = parsed_files.len();
                                let entities_screen =
                                    &mut self.screens[ScreenId::Entities.as_index()];
                                let mut preserved_count = 0;
                                if let Some(entities) = entities_screen
                                    .as_any_mut()
                                    .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                                ) {
                                    entities.apply_remote_catalog(parsed_files);
                                    if !content_files.is_empty() {
                                        entities.apply_remote_content(content_files);
                                    }
                                    preserved_count = entities.unsaved_count();
                                }
                                self.propagate_registry();
                                if preserved_count > 0 {
                                    let plural = if preserved_count == 1 {
                                        "edit"
                                    } else {
                                        "edits"
                                    };
                                    self.set_status(format!(
                                        "Remote content synced: {count} files ({preserved_count} local {plural} preserved)"
                                    ));
                                } else {
                                    self.set_status(format!(
                                        "Remote content synced: {count} files"
                                    ));
                                }
                            }
                        } else if let Some(target) = desc.strip_prefix("save remote entity ") {
                            self.pending_save_rpcs = self.pending_save_rpcs.saturating_sub(1);
                            // Singleton config assets (motd, banner) collapse to
                            // `cat` only; recover cat == id from the plain form.
                            let (cat, id) = match target.split_once('/') {
                                Some((c, i)) => (c.to_string(), i.to_string()),
                                None => (target.to_string(), target.to_string()),
                            };
                            let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                            if let Some(entities) = entities_screen
                                .as_any_mut()
                                .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                            ) {
                                entities.commit_saved_entity(&cat, &id);
                            }
                            self.propagate_registry();
                            if val.get("renamed_from").is_some() {
                                // A rename rewrites files this client has not seen.
                                self.refresh_remote_content();
                            }
                            if self.pending_quit_after_saves && self.pending_save_rpcs == 0 {
                                self.should_quit = true;
                            }
                        } else if let Some(name) = desc.strip_prefix("save remote script ") {
                            self.pending_save_rpcs = self.pending_save_rpcs.saturating_sub(1);
                            if let Some(sc) = self.screens[ScreenId::ScriptConsole.as_index()]
                                .as_any_mut()
                                .downcast_mut::<ScriptConsoleScreen>()
                            {
                                sc.commit_remote_save(name);
                            }
                            if self.pending_quit_after_saves && self.pending_save_rpcs == 0 {
                                self.flush_dirty_drafts();
                                self.should_quit = true;
                            }
                        } else if let Some(path) = desc.strip_prefix("load remote script ") {
                            if let Some(content) = val.get("content").and_then(|c| c.as_str())
                                && let Some(sc) = self.screens[ScreenId::ScriptConsole.as_index()]
                                    .as_any_mut()
                                    .downcast_mut::<ScriptConsoleScreen>()
                            {
                                sc.apply_remote_script(path, content);
                            }
                        } else if desc.starts_with("delete remote entity ") {
                            self.propagate_registry();
                        }

                        let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                        if let Some(dash) =
                            screen.as_any_mut().downcast_mut::<LiveDashboardScreen>()
                        {
                            dash.handle_rpc_response(&desc, &val);
                        }
                        if desc == "Discard staged content" {
                            self.reload_content();
                        }
                    }
                    Err(err) => {
                        if desc.starts_with("save remote entity ")
                            || desc.starts_with("save remote script ")
                        {
                            self.pending_save_rpcs = self.pending_save_rpcs.saturating_sub(1);
                            if self.pending_quit_after_saves {
                                self.pending_quit_after_saves = false;
                                self.set_status(format!(
                                    "⚠️ Save & Quit aborted ({desc} failed): {err}"
                                ));
                            }
                        }
                        if desc.starts_with("save remote script ") {
                            if let Some(sc) = self.screens[ScreenId::ScriptConsole.as_index()]
                                .as_any_mut()
                                .downcast_mut::<ScriptConsoleScreen>()
                            {
                                sc.fail_remote_save(&err);
                            }
                        } else if desc.starts_with("load remote script ")
                            && let Some(sc) = self.screens[ScreenId::ScriptConsole.as_index()]
                                .as_any_mut()
                                .downcast_mut::<ScriptConsoleScreen>()
                        {
                            sc.fail_remote_load(&err);
                        }
                        self.add_spade_log(format!("[RPC ERROR] {desc} failed: {err}"));
                        if !self.pending_quit_after_saves {
                            self.set_status(format!("{desc} failed: {err}"));
                        }
                        if desc == "fetch remote content catalog" {
                            let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                            if let Some(entities) = entities_screen
                                .as_any_mut()
                                .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                            ) {
                                entities.set_sync_error(err.clone());
                            }
                        }
                        let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                        if let Some(dash) =
                            screen.as_any_mut().downcast_mut::<LiveDashboardScreen>()
                        {
                            dash.handle_rpc_error(&desc, &err);
                        }
                    }
                }
            }

            let current_status = if let Some(ref mut client) = self.network_client {
                let status = client.status();
                let ping = client.ping_ms();

                let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                if let Some(dash) = screen.as_any_mut().downcast_mut::<LiveDashboardScreen>() {
                    dash.status = status;
                    dash.ping_ms = ping;
                }

                let mut latest_telemetry = None;
                while let Some(t) = client.poll_telemetry() {
                    latest_telemetry = Some(t);
                }
                if let Some(telemetry) = latest_telemetry {
                    let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                    if let Some(dash) = screen.as_any_mut().downcast_mut::<LiveDashboardScreen>() {
                        dash.update_telemetry(telemetry, status, ping);
                    }
                }
                while let Some(log_line) = client.poll_log() {
                    let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                    if let Some(dash) = screen.as_any_mut().downcast_mut::<LiveDashboardScreen>() {
                        dash.add_log(log_line);
                    }
                }
                while let Some(client_log) = client.poll_client_log() {
                    let screen = &mut self.screens[ScreenId::SpadeLogs.as_index()];
                    if let Some(logs) = screen.as_any_mut().downcast_mut::<SpadeLogsScreen>() {
                        logs.add_log(client_log);
                    }
                }
                status
            } else {
                let screen = &mut self.screens[ScreenId::LiveDashboard.as_index()];
                if let Some(dash) = screen.as_any_mut().downcast_mut::<LiveDashboardScreen>() {
                    dash.status = ConnectionStatus::Disconnected;
                }
                ConnectionStatus::Disconnected
            };

            // Detect connection status transitions
            if current_status != last_conn_status {
                match current_status {
                    ConnectionStatus::Connected => {
                        self.set_status("✓ Connected to server (RPC & Telemetry ready)");
                        self.add_spade_log("[NETWORK] Connection established".into());
                        self.push_notification("Connected to server (RPC & Telemetry ready)");
                        if self.mode == Mode::Online {
                            self.set_screens_online(true);
                            // Auto-fetch remote content
                            if let Some(rpc) = self.rpc() {
                                let desc = "fetch remote content catalog".to_string();
                                let tx = self.rpc_resp_tx.clone();
                                let params = serde_json::json!({ "include_content": true });
                                self.add_spade_log(
                                    "[RPC] Auto-fetching remote content (content.list)".to_string(),
                                );
                                tokio::spawn(async move {
                                    let res = rpc
                                        .call("content.list", params)
                                        .await
                                        .map_err(|e| e.to_string());
                                    let _ = tx.send((desc, res));
                                });
                            }
                        }
                    }
                    ConnectionStatus::Connecting => {
                        self.set_status(format!(
                            "Connecting to {}:{}...",
                            self.connection_host, self.connection_port
                        ));
                        let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                        if let Some(entities) = entities_screen
                            .as_any_mut()
                            .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                        ) {
                            entities.set_online_status(false);
                        }
                    }
                    ConnectionStatus::Disconnected => {
                        if self.mode != Mode::Offline {
                            let reason = self
                                .network_client
                                .as_ref()
                                .and_then(|c| c.drop_reason())
                                .map(|r| format!(" ({r})"))
                                .unwrap_or_default();
                            self.set_status(format!(
                                "⚠️ Server connection lost{reason}. Auto-reconnecting..."
                            ));
                            self.add_spade_log(format!(
                                "[NETWORK] Server connection lost{reason}. Auto-reconnecting..."
                            ));
                            self.push_notification(format!(
                                "Server connection lost{reason} — auto-reconnecting"
                            ));
                        }
                        let entities_screen = &mut self.screens[ScreenId::Entities.as_index()];
                        if let Some(entities) = entities_screen
                            .as_any_mut()
                            .downcast_mut::<crate::screens::entities::EntitiesScreen>(
                        ) {
                            entities.set_online_status(false);
                        }
                    }
                }
                last_conn_status = current_status;
            }

            terminal.draw(|f| crate::ui::render(self, f))?;

            match event_loop.next().await? {
                crate::event::Event::Key(key) => crate::input::handle_key(self, key),
                crate::event::Event::Mouse(mouse) if self.prefs.mouse => {
                    self.mouse_pos = Some((mouse.column, mouse.row));
                    let size = terminal.size()?;
                    let main_area =
                        crate::ui::main_content_area(Rect::new(0, 0, size.width, size.height));

                    // Route mouse to quit dialog if active
                    if let Some(ref mut dialog) = self.quit_dialog {
                        self.menu_bar.hovered_label = None;
                        if let Some(btn) = dialog.handle_mouse(mouse) {
                            if btn == 0 {
                                self.quit_dialog = None;
                            } else if btn == 1 {
                                self.quit_dialog = None;
                                self.save_all_and_quit();
                            } else if btn == 2 {
                                self.quit_dialog = None;
                                self.should_quit = true;
                            }
                        }
                        continue;
                    }

                    // Route mouse to notification dialog if active
                    if let Some(ref mut dialog) = self.notification_dialog {
                        self.menu_bar.hovered_label = None;
                        if dialog.handle_mouse(mouse).is_some() {
                            self.notification_dialog = None;
                        }
                        continue;
                    }

                    // Route mouse to command palette if open
                    if self.command_palette_open {
                        self.menu_bar.hovered_label = None;
                        if let Some(action) = self
                            .command_palette
                            .handle_mouse(mouse, Rect::new(0, 0, size.width, size.height))
                        {
                            self.command_palette_open = false;
                            self.handle_command_action(action);
                        }

                        // Close palette if clicking outside its area
                        if mouse.kind
                            == ratatui::crossterm::event::MouseEventKind::Down(
                                ratatui::crossterm::event::MouseButton::Left,
                            )
                        {
                            let width = 60.min(size.width.saturating_sub(4));
                            let height = 15.min(size.height.saturating_sub(4));
                            let x = (size.width.saturating_sub(width)) / 2;
                            let y = (size.height.saturating_sub(height)) / 2;
                            let palette_rect = Rect::new(x, y, width, height);
                            if mouse.column < palette_rect.x
                                || mouse.column >= palette_rect.x + palette_rect.width
                                || mouse.row < palette_rect.y
                                || mouse.row >= palette_rect.y + palette_rect.height
                            {
                                self.command_palette_open = false;
                            }
                        }
                        continue;
                    }

                    // Route mouse to menu bar only when no screen modal overlay is active.
                    if !self.active_screen().modal_overlay_active()
                        && (mouse.row <= 1 || self.menu_bar.open_menu.is_some())
                    {
                        if let Some(action) = self
                            .menu_bar
                            .handle_mouse(mouse, Rect::new(0, 0, size.width, size.height))
                        {
                            self.handle_command_action(action);
                        }
                        continue;
                    }
                    // Mouse left the menu bar area with no menu open — clear hover
                    self.menu_bar.hovered_label = None;

                    let content_area = main_area;
                    self.active_screen_mut().handle_mouse(mouse, content_area);
                }
                _ => {}
            }

            self.handle_action();
        }

        // Flush any draft removals/updates produced during the final quit iteration.
        self.flush_dirty_drafts();
        Ok(())
    }
}

pub(crate) fn init_terminal(enable_mouse: bool) -> color_eyre::Result<Tui> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let _ = execute!(
        stdout,
        ratatui::crossterm::event::PushKeyboardEnhancementFlags(
            ratatui::crossterm::event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        )
    );
    if enable_mouse {
        execute!(stdout, ratatui::crossterm::event::EnableMouseCapture)?;
        use std::io::Write;
        write!(stdout, "\x1b[?1003h")?;
        stdout.flush()?;
    }
    let backend = CrosstermBackend::new(stdout);
    Ok(Terminal::new(backend)?)
}

pub(crate) fn restore_terminal() -> color_eyre::Result<()> {
    let mut stdout = io::stdout();
    use std::io::Write;
    let _ = write!(stdout, "\x1b[?1003l");
    let _ = execute!(
        stdout,
        ratatui::crossterm::event::PopKeyboardEnhancementFlags,
        LeaveAlternateScreen,
        ratatui::crossterm::event::DisableMouseCapture
    );
    let _ = disable_raw_mode();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn online_startup_skips_local_content_loading() {
        let file_cfg = SpadeConfig {
            content_path: PathBuf::from("../content")
                .canonicalize()
                .unwrap_or_else(|_| PathBuf::from("content"))
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };

        let cli = crate::config::Config {
            mode: Some(Mode::Online),
            url: None,
            connect_host: Some("127.0.0.1".to_string()),
            connect_port: Some(1),
            api_key: None,
            screen: Some("map".to_string()),
            #[cfg(debug_assertions)]
            prototype: false,
            subcommand: None,
        };

        let app = App::new(cli, file_cfg);
        assert_eq!(app.mode, Mode::Online);
        assert_eq!(app.active_screen, ScreenId::MapView);
        assert!(
            app.registry.areas.is_empty(),
            "online startup must not preload local content areas"
        );
        let map_screen = app.screens[ScreenId::MapView.as_index()]
            .as_any()
            .downcast_ref::<MapViewScreen>()
            .expect("map view screen");
        assert!(map_screen.registry().is_some_and(|r| r.areas.is_empty()));
    }
}
