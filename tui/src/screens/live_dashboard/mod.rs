use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyEvent, MouseEvent},
    layout::Rect,
    widgets::TableState,
};
use std::collections::VecDeque;
use std::time::Instant;

use crate::components::{ContextMenu, ContextMenuAction};
use crate::network::{ConnectionStatus, OnlinePlayerInfo, SpadeTelemetry};
use crate::screens::{Screen, ScreenAction};

mod dialogs;
mod input;
mod render;
mod rpc;

#[cfg(test)]
mod tests;

#[cfg(test)]
use dialogs::dialog_button_rects;
#[cfg(test)]
use input::{next_word_boundary, prev_word_boundary};
#[cfg(test)]
pub use render::{format_log_line, split_highlight};
#[cfg(not(test))]
pub use render::{format_log_line, split_highlight};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardView {
    Dashboard,
    FullLog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardPane {
    Players,
    Logs,
}

impl DashboardPane {
    pub fn next(self) -> Self {
        match self {
            DashboardPane::Players => DashboardPane::Logs,
            DashboardPane::Logs => DashboardPane::Players,
        }
    }

    pub fn prev(self) -> Self {
        self.next()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFilterTab {
    #[default]
    All,
    Errors,
    Warnings,
    Info,
    NetworkRpc,
    Game,
}

impl LogFilterTab {
    pub fn all() -> &'static [LogFilterTab] {
        &[
            LogFilterTab::All,
            LogFilterTab::Errors,
            LogFilterTab::Warnings,
            LogFilterTab::Info,
            LogFilterTab::NetworkRpc,
            LogFilterTab::Game,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            LogFilterTab::All => "All",
            LogFilterTab::Errors => "Errors",
            LogFilterTab::Warnings => "Warnings",
            LogFilterTab::Info => "Info",
            LogFilterTab::NetworkRpc => "Network/RPC",
            LogFilterTab::Game => "Game",
        }
    }

    pub fn matches(self, line: &str) -> bool {
        let upper = line.to_uppercase();
        match self {
            LogFilterTab::All => true,
            LogFilterTab::Errors => {
                upper.contains("ERROR") || upper.contains("FATAL") || upper.contains("CRITICAL")
            }
            LogFilterTab::Warnings => upper.contains("WARN"),
            LogFilterTab::Info => {
                upper.contains("INFO") && !upper.contains("WARN") && !upper.contains("ERROR")
            }
            LogFilterTab::NetworkRpc => {
                upper.contains("[NETWORK")
                    || upper.contains("[RPC")
                    || upper.contains("[WS")
                    || upper.contains("[TELNET")
                    || upper.contains("CONNECTION")
                    || upper.contains("DISCONNECT")
            }
            LogFilterTab::Game => {
                upper.contains("[COMBAT")
                    || upper.contains("[GAME")
                    || upper.contains("[ROOM")
                    || upper.contains("[PLAYER")
                    || upper.contains("[MOB")
                    || upper.contains("[QUEST")
            }
        }
    }

    pub fn next(self) -> Self {
        match self {
            LogFilterTab::All => LogFilterTab::Errors,
            LogFilterTab::Errors => LogFilterTab::Warnings,
            LogFilterTab::Warnings => LogFilterTab::Info,
            LogFilterTab::Info => LogFilterTab::NetworkRpc,
            LogFilterTab::NetworkRpc => LogFilterTab::Game,
            LogFilterTab::Game => LogFilterTab::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            LogFilterTab::All => LogFilterTab::Game,
            LogFilterTab::Errors => LogFilterTab::All,
            LogFilterTab::Warnings => LogFilterTab::Errors,
            LogFilterTab::Info => LogFilterTab::Warnings,
            LogFilterTab::NetworkRpc => LogFilterTab::Info,
            LogFilterTab::Game => LogFilterTab::NetworkRpc,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LogFilterState {
    pub active: bool,
    pub query: String,
    pub cursor: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPaneTab {
    #[default]
    Players,
    WorldAreas,
    Staging,
}

impl RightPaneTab {
    pub fn all() -> &'static [RightPaneTab] {
        &[
            RightPaneTab::Players,
            RightPaneTab::WorldAreas,
            RightPaneTab::Staging,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            RightPaneTab::Players => "Players",
            RightPaneTab::WorldAreas => "World & Areas",
            RightPaneTab::Staging => "Staging",
        }
    }

    pub fn next(self) -> Self {
        match self {
            RightPaneTab::Players => RightPaneTab::WorldAreas,
            RightPaneTab::WorldAreas => RightPaneTab::Staging,
            RightPaneTab::Staging => RightPaneTab::Players,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            RightPaneTab::Players => RightPaneTab::Staging,
            RightPaneTab::WorldAreas => RightPaneTab::Players,
            RightPaneTab::Staging => RightPaneTab::WorldAreas,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SparklineMetric {
    #[default]
    TickDrift,
    CommandsPerMin,
    CpuPct,
}

impl SparklineMetric {
    pub fn next(self) -> Self {
        match self {
            SparklineMetric::TickDrift => SparklineMetric::CommandsPerMin,
            SparklineMetric::CommandsPerMin => SparklineMetric::CpuPct,
            SparklineMetric::CpuPct => SparklineMetric::TickDrift,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StagingStatusState {
    pub loading: bool,
    pub revision: u64,
    pub dirty: bool,
    pub pending_restart: bool,
    pub classification: Option<String>,
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
    pub reasons: Vec<String>,
    pub error: Option<String>,
    pub scroll_offset: usize,
    pub commit_dialog_open: bool,
    pub commit_auto_restart: bool,
    pub commit_delay_input: String,
    pub commit_delay_cursor: usize,
    pub commit_dialog_rect: Rect,
    pub discard_dialog_open: bool,
    pub discard_dialog_rect: Rect,
    pub btn_rects: Vec<(&'static str, Rect)>,
}

#[derive(Debug, Clone, Default)]
pub struct CommandBarState {
    pub active: bool,
    pub input: crate::components::TextInput,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct LogStreamState {
    pub filter_tab: LogFilterTab,
    pub scroll_offset: usize,
    pub paused: bool,
    pub manual_paused: bool,
    pub filter_text: LogFilterState,
    pub toast: Option<(String, Instant)>,
    pub toast_is_error: bool,
    pub tab_rects: Vec<(LogFilterTab, Rect)>,
    pub pause_chip_rect: Rect,
    pub filter_chip_rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CharacterVitals {
    pub current: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CharacterAttributes {
    pub strength: i32,
    pub dexterity: i32,
    pub constitution: i32,
    pub intelligence: i32,
    pub wisdom: i32,
    pub charisma: i32,
}

#[derive(Debug, Clone, Default)]
pub struct CharacterInspectorState {
    pub is_open: bool,
    pub player: Option<OnlinePlayerInfo>,
    pub health: Option<CharacterVitals>,
    pub mana: Option<CharacterVitals>,
    pub stamina: Option<CharacterVitals>,
    pub attributes: Option<CharacterAttributes>,
    pub gold_summary: Option<String>,
    pub bank_copper: Option<u64>,
    pub xp: Option<u64>,
    pub alignment: Option<String>,
    pub deity: Option<String>,
    pub active_quests_count: Option<usize>,
    pub inventory_count: Option<usize>,
    pub equipment_count: Option<usize>,
    pub loading: bool,
    pub error: Option<String>,
    pub advance_dialog_open: bool,
    pub advance_input: String,
    pub advance_cursor: usize,
    pub force_cmd_dialog_open: bool,
    pub force_cmd_input: String,
    pub force_cmd_cursor: usize,
    pub drawer_rect: Rect,
    pub button_rects: Vec<(&'static str, Rect)>,
    pub advance_dialog_rect: Rect,
    pub force_cmd_dialog_rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectField {
    Host,
    Port,
    Tls,
    ApiKey,
    SaveDefault,
}

impl ConnectField {
    pub fn next(self) -> Self {
        match self {
            ConnectField::Host => ConnectField::Port,
            ConnectField::Port => ConnectField::Tls,
            ConnectField::Tls => ConnectField::ApiKey,
            ConnectField::ApiKey => ConnectField::SaveDefault,
            ConnectField::SaveDefault => ConnectField::Host,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            ConnectField::Host => ConnectField::SaveDefault,
            ConnectField::Port => ConnectField::Host,
            ConnectField::Tls => ConnectField::Port,
            ConnectField::ApiKey => ConnectField::Tls,
            ConnectField::SaveDefault => ConnectField::ApiKey,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectDialogState {
    pub is_open: bool,
    pub active_field: ConnectField,
    pub host: String,
    pub host_cursor: usize,
    pub port: String,
    pub port_cursor: usize,
    pub tls: bool,
    pub api_key: String,
    pub api_key_cursor: usize,
    pub save_default: bool,
}

impl Default for ConnectDialogState {
    fn default() -> Self {
        Self {
            is_open: false,
            active_field: ConnectField::Host,
            host: "127.0.0.1".into(),
            host_cursor: "127.0.0.1".len(),
            port: "8080".into(),
            port_cursor: "8080".len(),
            tls: false,
            api_key: String::new(),
            api_key_cursor: 0,
            save_default: true,
        }
    }
}

impl ConnectDialogState {
    pub fn new(host: String, port: String, tls: bool, api_key: String, save_default: bool) -> Self {
        let host_cursor = host.len();
        let port_cursor = port.len();
        let api_key_cursor = api_key.len();
        Self {
            is_open: false,
            active_field: ConnectField::Host,
            host,
            host_cursor,
            port,
            port_cursor,
            tls,
            api_key,
            api_key_cursor,
            save_default,
        }
    }

    pub fn sync_cursor_to_end(&mut self) {
        match self.active_field {
            ConnectField::Host => self.host_cursor = self.host.len(),
            ConnectField::Port => self.port_cursor = self.port.len(),
            ConnectField::ApiKey => self.api_key_cursor = self.api_key.len(),
            _ => {}
        }
    }
}

pub struct LiveDashboardScreen {
    pub(super) action: ScreenAction,
    pub view_mode: DashboardView,
    pub focused_pane: DashboardPane,
    pub right_pane_tab: RightPaneTab,
    pub right_tab_rects: Vec<(RightPaneTab, Rect)>,
    pub sparkline_metric: SparklineMetric,
    pub sparkline_rect: Rect,
    pub telemetry: Option<SpadeTelemetry>,
    pub status: ConnectionStatus,
    pub ping_ms: u64,
    pub drift_history: Vec<u64>,
    pub cmd_rate_history: Vec<u64>,
    pub cpu_history: Vec<u64>,
    pub logs: VecDeque<String>,
    pub log_scroll_paused: bool,
    pub log_stream: LogStreamState,
    pub table_state: TableState,
    pub area_table_state: TableState,
    pub staging_state: StagingStatusState,
    pub command_bar: CommandBarState,
    pub player_filter: LogFilterState,
    pub known_rooms: Vec<String>,
    pub known_items: Vec<String>,
    pub known_mobs: Vec<String>,
    pub gecho_dialog_open: bool,
    pub gecho_input: String,
    pub gecho_cursor: usize,
    pub kick_dialog_open: bool,
    pub kick_target: Option<String>,
    pub kick_message_input: String,
    pub kick_message_cursor: usize,
    pub kick_focus_idx: usize,
    pub shutdown_dialog_open: bool,
    pub shutdown_delay_input: String,
    pub shutdown_cursor: usize,
    pub shutdown_focus_idx: usize,
    pub cancel_shutdown_dialog_open: bool,
    pub cancel_shutdown_dialog_rect: Rect,
    pub shutdown_cancel_btn_rect: Rect,
    pub staging_review_btn_rect: Rect,
    pub connect_dialog: ConnectDialogState,
    pub connect_input: String,
    pub metrics_rect: Rect,
    pub players_rect: Rect,
    pub logs_rect: Rect,
    pub header_rect: Rect,
    pub offline_connect_btn_rect: Rect,
    pub connect_dialog_rect: Rect,
    pub kick_dialog_rect: Rect,
    pub gecho_dialog_rect: Rect,
    pub shutdown_dialog_rect: Rect,
    pub teleport_dialog_open: bool,
    pub teleport_target: Option<String>,
    pub teleport_input: String,
    pub teleport_cursor: usize,
    pub teleport_dialog_rect: Rect,
    pub character_inspector: CharacterInspectorState,
    pub player_sort_column: usize,
    pub player_sort_ascending: bool,
    pub context_menu: Option<ContextMenu>,
}

impl LiveDashboardScreen {
    pub fn new() -> Self {
        let mut table_state = TableState::default();
        table_state.select(Some(0));
        let mut area_table_state = TableState::default();
        area_table_state.select(Some(0));

        LiveDashboardScreen {
            action: ScreenAction::None,
            view_mode: DashboardView::Dashboard,
            focused_pane: DashboardPane::Players,
            right_pane_tab: RightPaneTab::Players,
            right_tab_rects: Vec::new(),
            sparkline_metric: SparklineMetric::TickDrift,
            sparkline_rect: Rect::default(),
            telemetry: None,
            status: ConnectionStatus::Disconnected,
            ping_ms: 0,
            drift_history: Vec::new(),
            cmd_rate_history: Vec::new(),
            cpu_history: Vec::new(),
            logs: VecDeque::new(),
            log_scroll_paused: false,
            log_stream: LogStreamState::default(),
            table_state,
            area_table_state,
            staging_state: StagingStatusState::default(),
            command_bar: CommandBarState {
                input: crate::components::TextInput::new()
                    .with_placeholder("gecho, tp, heal, shutdown, commit, help..."),
                ..Default::default()
            },
            player_filter: LogFilterState::default(),
            known_rooms: Vec::new(),
            known_items: Vec::new(),
            known_mobs: Vec::new(),
            gecho_dialog_open: false,
            gecho_input: String::new(),
            gecho_cursor: 0,
            kick_dialog_open: false,
            kick_target: None,
            kick_message_input: String::new(),
            kick_message_cursor: 0,
            kick_focus_idx: 1,
            shutdown_dialog_open: false,
            shutdown_delay_input: String::new(),
            shutdown_cursor: 0,
            shutdown_focus_idx: 1,
            cancel_shutdown_dialog_open: false,
            cancel_shutdown_dialog_rect: Rect::default(),
            shutdown_cancel_btn_rect: Rect::default(),
            staging_review_btn_rect: Rect::default(),
            connect_dialog: ConnectDialogState::default(),
            connect_input: "127.0.0.1:8080".to_string(),
            metrics_rect: Rect::default(),
            players_rect: Rect::default(),
            logs_rect: Rect::default(),
            header_rect: Rect::default(),
            offline_connect_btn_rect: Rect::default(),
            connect_dialog_rect: Rect::default(),
            kick_dialog_rect: Rect::default(),
            gecho_dialog_rect: Rect::default(),
            shutdown_dialog_rect: Rect::default(),
            teleport_dialog_open: false,
            teleport_target: None,
            teleport_input: String::new(),
            teleport_cursor: 0,
            teleport_dialog_rect: Rect::default(),
            character_inspector: CharacterInspectorState::default(),
            player_sort_column: 0,
            player_sort_ascending: true,
            context_menu: None,
        }
    }

    /// Sets an informational or error toast in the log bar strip.
    pub(super) fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.log_stream.toast = Some((msg.into(), Instant::now()));
        self.log_stream.toast_is_error = is_error;
    }

    /// Returns player rows filtered by the inline player search query.
    pub(super) fn visible_players(&self) -> Vec<&OnlinePlayerInfo> {
        let Some(ref t) = self.telemetry else {
            return Vec::new();
        };
        let q = self.player_filter.query.trim().to_lowercase();
        if q.is_empty() {
            return t.players.iter().collect();
        }
        t.players
            .iter()
            .filter(|p| {
                p.name.to_lowercase().contains(&q)
                    || p.class.to_lowercase().contains(&q)
                    || p.race.to_lowercase().contains(&q)
                    || p.room.to_lowercase().contains(&q)
                    || p.area.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// Returns room autocomplete suggestions matching the current Teleport input.
    pub(super) fn teleport_suggestions(&self) -> Vec<String> {
        let q = self.teleport_input.trim().to_lowercase();
        if self.known_rooms.is_empty() {
            return Vec::new();
        }
        self.known_rooms
            .iter()
            .filter(|r| q.is_empty() || r.to_lowercase().contains(&q))
            .take(5)
            .cloned()
            .collect()
    }

    pub(super) fn selected_player(&self) -> Option<OnlinePlayerInfo> {
        let idx = self.table_state.selected()?;
        self.visible_players().get(idx).map(|p| (*p).clone())
    }

    pub fn add_log(&mut self, log: String) {
        crate::components::log_stream::push_bounded(
            &mut self.logs,
            &mut self.log_stream.scroll_offset,
            self.log_stream.paused,
            5000,
            log,
        );
    }

    /// Returns `true` if `line` passes both the active severity tab and the
    /// optional text query (case-insensitive substring).
    fn log_line_matches_filters(&self, line: &str) -> bool {
        if !self.log_stream.filter_tab.matches(line) {
            return false;
        }
        let query = self.log_stream.filter_text.query.trim();
        if query.is_empty() {
            return true;
        }
        line.to_lowercase().contains(&query.to_lowercase())
    }

    /// All log lines that pass the active severity tab and text query.
    fn filtered_log_lines(&self) -> Vec<&String> {
        self.logs
            .iter()
            .filter(|l| self.log_line_matches_filters(l))
            .collect()
    }

    /// True while the filter prompt or a toast occupies the one-row strip
    /// beneath the log feed.
    fn log_filter_prompt_active(&self) -> bool {
        self.log_stream.filter_text.active
            || (self.log_stream.toast.is_some()
                && self
                    .log_stream
                    .toast
                    .as_ref()
                    .map(|(_, t)| t.elapsed().as_secs() < 4)
                    .unwrap_or(false))
    }

    /// Returns the visible slice of the (severity/text-filtered) log feed for a
    /// `visible_h`-tall region, the filtered line count, and the scroll offset
    /// clamped to the valid range. The caller assigns the clamped offset. The
    /// slice is owned so it does not borrow `self` past this call.
    fn log_window(&self, visible_h: usize) -> (Vec<String>, usize, usize) {
        let filtered = self.filtered_log_lines();
        let total = filtered.len();
        let max_scroll = total.saturating_sub(visible_h);
        let clamped = self.log_stream.scroll_offset.min(max_scroll);
        let slice = if total == 0 {
            Vec::new()
        } else if clamped == 0 {
            let start = total.saturating_sub(visible_h);
            filtered[start..total]
                .iter()
                .map(|s| (*s).clone())
                .collect()
        } else {
            let end = total - clamped;
            let start = end.saturating_sub(visible_h);
            filtered[start..end].iter().map(|s| (*s).clone()).collect()
        };
        (slice, total, clamped)
    }

    pub fn scroll_log_up(&mut self, lines: usize) {
        let total = self.filtered_log_lines().len();
        self.log_stream.scroll_offset = self
            .log_stream
            .scroll_offset
            .saturating_add(lines)
            .min(total);
        self.log_stream.paused = true;
        self.log_scroll_paused = true;
    }

    pub fn scroll_log_down(&mut self, lines: usize) {
        self.log_stream.scroll_offset = self.log_stream.scroll_offset.saturating_sub(lines);
        if self.log_stream.scroll_offset == 0 && !self.log_stream.manual_paused {
            self.log_stream.paused = false;
            self.log_scroll_paused = false;
        }
    }

    pub fn scroll_log_to_top(&mut self) {
        let total = self.filtered_log_lines().len();
        self.log_stream.scroll_offset = total;
        self.log_stream.paused = true;
        self.log_scroll_paused = true;
    }

    pub fn scroll_log_to_bottom(&mut self) {
        self.log_stream.scroll_offset = 0;
        self.log_stream.paused = false;
        self.log_stream.manual_paused = false;
        self.log_scroll_paused = false;
    }

    pub fn export_logs(&mut self) {
        let filtered = self.filtered_log_lines();

        let count = filtered.len();
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let filename = format!("spade-logs-{}.log", now_secs);

        let content = filtered
            .iter()
            .map(|s| (*s).as_str())
            .collect::<Vec<_>>()
            .join("\n");
        match std::fs::write(&filename, content) {
            Ok(_) => {
                self.set_toast(format!("Exported {} lines to {}", count, filename), false);
            }
            Err(e) => {
                self.set_toast(format!("Export failed: {}", e), true);
            }
        }
    }
}

impl Default for LiveDashboardScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for LiveDashboardScreen {
    fn name(&self) -> &str {
        "Live Dashboard"
    }

    fn modal_overlay_active(&self) -> bool {
        self.connect_dialog.is_open
            || self.gecho_dialog_open
            || self.kick_dialog_open
            || self.shutdown_dialog_open
            || self.cancel_shutdown_dialog_open
            || self.staging_state.commit_dialog_open
            || self.staging_state.discard_dialog_open
            || self.teleport_dialog_open
            || self.log_stream.filter_text.active
            || self.player_filter.active
            || self.command_bar.active
            || self.character_inspector.is_open
            || self.character_inspector.advance_dialog_open
            || self.character_inspector.force_cmd_dialog_open
            || self.context_menu.is_some()
    }

    fn is_editing(&self) -> bool {
        self.command_bar.active || self.player_filter.active || self.log_stream.filter_text.active
    }

    fn update_registry(&mut self, registry: &oxide_core::templates::TemplateRegistry) {
        self.update_registry_catalog(registry);
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.action, ScreenAction::None)
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.handle_key_inner(key)
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.render_inner(area, buf, mouse_pos)
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        self.handle_mouse_inner(mouse, area)
    }
}
