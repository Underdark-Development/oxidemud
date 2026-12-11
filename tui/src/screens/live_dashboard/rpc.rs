use super::*;
use crate::network::{ConnectionStatus, OnlinePlayerInfo, SpadeTelemetry};
use crate::screens::ScreenAction;

impl LiveDashboardScreen {
    pub(super) fn open_character_inspector(&mut self, player: OnlinePlayerInfo) {
        let name = player.name.clone();
        self.character_inspector.player = Some(player);
        self.character_inspector.health = None;
        self.character_inspector.mana = None;
        self.character_inspector.stamina = None;
        self.character_inspector.attributes = None;
        self.character_inspector.loading = true;
        self.character_inspector.error = None;
        self.character_inspector.is_open = true;

        // Query imm.stat
        self.action = ScreenAction::RpcCall {
            method: "imm.stat".into(),
            params: serde_json::json!({ "target_name": name }),
            description: format!("Character Stats for {name}"),
        };
    }

    pub(super) fn close_character_inspector(&mut self) {
        self.character_inspector.is_open = false;
        self.character_inspector.advance_dialog_open = false;
        self.character_inspector.force_cmd_dialog_open = false;
    }

    pub fn handle_rpc_response(&mut self, desc: &str, val: &serde_json::Value) {
        if desc.starts_with("Character Stats for") || val.get("health").is_some() {
            if let Some(ref current_p) = self.character_inspector.player {
                if let Some(target) = val.get("target").and_then(|t| t.as_str()) {
                    if !target.eq_ignore_ascii_case(&current_p.name) {
                        return;
                    }
                }
            }

            self.character_inspector.loading = false;
            self.character_inspector.error = None;

            if let Some(h) = val.get("health").filter(|v| v.is_object()) {
                let cur = h.get("current").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let max = h.get("max").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                self.character_inspector.health = Some(CharacterVitals { current: cur, max });
            }
            if let Some(m) = val.get("mana").filter(|v| v.is_object()) {
                let cur = m.get("current").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let max = m.get("max").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                self.character_inspector.mana = Some(CharacterVitals { current: cur, max });
            }
            if let Some(s) = val.get("stamina").filter(|v| v.is_object()) {
                let cur = s.get("current").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let max = s.get("max").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                self.character_inspector.stamina = Some(CharacterVitals { current: cur, max });
            }
            if let Some(a) = val.get("attributes").filter(|v| v.is_object()) {
                self.character_inspector.attributes = Some(CharacterAttributes {
                    strength: a.get("strength").and_then(|v| v.as_i64()).unwrap_or(10) as i32,
                    dexterity: a.get("dexterity").and_then(|v| v.as_i64()).unwrap_or(10) as i32,
                    constitution: a.get("constitution").and_then(|v| v.as_i64()).unwrap_or(10)
                        as i32,
                    intelligence: a.get("intelligence").and_then(|v| v.as_i64()).unwrap_or(10)
                        as i32,
                    wisdom: a.get("wisdom").and_then(|v| v.as_i64()).unwrap_or(10) as i32,
                    charisma: a.get("charisma").and_then(|v| v.as_i64()).unwrap_or(10) as i32,
                });
            }
        } else if self.character_inspector.is_open
            && (desc.starts_with("Heal ")
                || desc.starts_with("Revive ")
                || desc.starts_with("Advance ")
                || desc.starts_with("Force command on "))
        {
            if let Some(ref p) = self.character_inspector.player {
                let name = p.name.clone();
                self.character_inspector.loading = true;
                self.action = ScreenAction::RpcCall {
                    method: "imm.stat".into(),
                    params: serde_json::json!({ "target_name": name }),
                    description: format!("Character Stats for {name}"),
                };
            }
        }
    }

    pub fn handle_rpc_error(&mut self, desc: &str, err: &str) {
        if desc.starts_with("Character Stats for") {
            self.character_inspector.loading = false;
            self.character_inspector.error = Some(err.to_string());
        }
    }

    pub(super) fn submit_heal(&mut self) {
        if let Some(ref p) = self.character_inspector.player {
            let name = p.name.clone();
            self.action = ScreenAction::RpcCall {
                method: "imm.heal".into(),
                params: serde_json::json!({ "target_name": name }),
                description: format!("Heal {name}"),
            };
        }
    }

    pub(super) fn submit_revive(&mut self) {
        if let Some(ref p) = self.character_inspector.player {
            let name = p.name.clone();
            self.action = ScreenAction::RpcCall {
                method: "imm.revive".into(),
                params: serde_json::json!({ "target_name": name }),
                description: format!("Revive {name}"),
            };
        }
    }

    pub(super) fn submit_advance(&mut self, target_level: u8) {
        if target_level == 0 {
            self.log_stream.toast =
                Some(("Advance level must be >= 1".to_string(), Instant::now()));
            return;
        }
        if let Some(ref p) = self.character_inspector.player {
            let name = p.name.clone();
            self.action = ScreenAction::RpcCall {
                method: "imm.advance".into(),
                params: serde_json::json!({ "player_name": name, "target_level": target_level }),
                description: format!("Advance {name} to level {target_level}"),
            };
        }
        self.character_inspector.advance_dialog_open = false;
    }

    pub(super) fn submit_force_command(&mut self, command: &str) {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            self.log_stream.toast =
                Some(("Force command cannot be empty".to_string(), Instant::now()));
            return;
        }
        if let Some(ref p) = self.character_inspector.player {
            let name = p.name.clone();
            self.action = ScreenAction::RpcCall {
                method: "imm.force_command".into(),
                params: serde_json::json!({
                    "player_name": name,
                    "command": trimmed,
                    "confirm": true,
                }),
                description: format!("Force command on {name}: {trimmed}"),
            };
        }
        self.character_inspector.force_cmd_dialog_open = false;
    }

    pub(super) fn submit_teleport(&mut self, room_key: &str) {
        let trimmed = room_key.trim();
        if trimmed.is_empty() {
            self.log_stream.toast = Some((
                "Target room key cannot be empty".to_string(),
                Instant::now(),
            ));
            return;
        }
        if let Some(name) = self.teleport_target.take() {
            self.action = ScreenAction::RpcCall {
                method: "imm.teleport".into(),
                params: serde_json::json!({
                    "player_name": name,
                    "room_key": trimmed,
                }),
                description: format!("Teleport {name} to {trimmed}"),
            };
        }
        self.teleport_dialog_open = false;
        self.teleport_input.clear();
        self.teleport_cursor = 0;
    }

    pub(super) fn open_connect_dialog(
        &mut self,
        host: &str,
        port: u16,
        tls: bool,
        api_key: Option<&str>,
    ) {
        let mut state = ConnectDialogState::new(
            host.to_string(),
            port.to_string(),
            tls,
            api_key.unwrap_or("").to_string(),
            true,
        );
        state.is_open = true;
        self.connect_dialog = state;
    }

    pub fn update_telemetry(
        &mut self,
        telemetry: SpadeTelemetry,
        status: ConnectionStatus,
        ping_ms: u64,
    ) {
        self.status = status;
        self.ping_ms = ping_ms;
        let drift_u64 = (telemetry.pulse_drift_ms.max(0.0) * 10.0) as u64;
        self.drift_history.push(drift_u64);
        if self.drift_history.len() > 256 {
            self.drift_history.remove(0);
        }

        for log in telemetry.logs.clone() {
            self.add_log(log);
        }

        self.telemetry = Some(telemetry);
        self.apply_player_sort();
    }

    pub(super) fn handle_player_header_click(&mut self, col: usize) {
        if col == self.player_sort_column {
            self.player_sort_ascending = !self.player_sort_ascending;
        } else {
            self.player_sort_column = col.min(4);
            self.player_sort_ascending = true;
        }
        self.apply_player_sort();
    }

    pub(super) fn apply_player_sort(&mut self) {
        if let Some(ref mut t) = self.telemetry {
            let selected_name = self
                .table_state
                .selected()
                .and_then(|idx| t.players.get(idx).map(|p| p.name.clone()));

            let col = self.player_sort_column;
            let asc = self.player_sort_ascending;

            t.players.sort_by(|a, b| {
                let cmp = match col {
                    0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    1 => a
                        .level
                        .cmp(&b.level)
                        .then_with(|| a.race.to_lowercase().cmp(&b.race.to_lowercase()))
                        .then_with(|| a.class.to_lowercase().cmp(&b.class.to_lowercase()))
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                    2 => {
                        let ak = if a.is_ghost { i32::MIN } else { a.hp_current };
                        let bk = if b.is_ghost { i32::MIN } else { b.hp_current };
                        ak.cmp(&bk)
                            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    }
                    3 => a
                        .room
                        .to_lowercase()
                        .cmp(&b.room.to_lowercase())
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                    4 => a
                        .idle_secs
                        .cmp(&b.idle_secs)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                    _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                };
                if asc {
                    cmp
                } else {
                    cmp.reverse()
                }
            });

            if let Some(name) = selected_name {
                if let Some(new_idx) = t.players.iter().position(|p| p.name == name) {
                    self.table_state.select(Some(new_idx));
                } else if !t.players.is_empty() {
                    let clamped = self
                        .table_state
                        .selected()
                        .unwrap_or(0)
                        .min(t.players.len() - 1);
                    self.table_state.select(Some(clamped));
                } else {
                    self.table_state.select(None);
                }
            }
        }
    }

    pub(super) fn submit_reconnect(&mut self) {
        let mut host = self.connect_dialog.host.trim().to_string();
        let mut port = self
            .connect_dialog
            .port
            .trim()
            .parse::<u16>()
            .unwrap_or(8080);
        let mut tls = self.connect_dialog.tls;
        let mut url = None;

        if host.starts_with("ws://")
            || host.starts_with("wss://")
            || host.starts_with("http://")
            || host.starts_with("https://")
        {
            if let Some((parsed_host, parsed_port, parsed_tls)) =
                crate::network::parse_host_port_from_url(&host)
            {
                url = Some(host.clone());
                host = parsed_host;
                port = parsed_port;
                tls = parsed_tls;
            }
        }

        let api_key = if self.connect_dialog.api_key.trim().is_empty() {
            None
        } else {
            Some(self.connect_dialog.api_key.trim().to_string())
        };

        self.action = ScreenAction::Reconnect {
            host: host.clone(),
            port,
            tls,
            api_key,
            url,
            save_default: self.connect_dialog.save_default,
        };
        self.connect_dialog.is_open = false;
        self.connect_input = format!("{}:{}", host, port);
        self.status = ConnectionStatus::Connecting;
    }

    pub(super) fn submit_gecho(&mut self) {
        let msg = self.gecho_input.trim().to_string();
        if !msg.is_empty() {
            self.action = ScreenAction::RpcCall {
                method: "imm.gecho".into(),
                params: serde_json::json!({ "message": msg }),
                description: format!("Global Echo: \"{msg}\""),
            };
        }
        self.gecho_input.clear();
        self.gecho_cursor = 0;
        self.gecho_dialog_open = false;
    }

    pub(super) fn submit_shutdown(&mut self) {
        let delay = self.shutdown_delay_input.trim().parse::<u32>().ok();
        let delay_desc = match delay {
            Some(mins) => format!("{mins}m"),
            None => "immediate".to_string(),
        };
        self.action = ScreenAction::RpcCall {
            method: "imm.shutdown".into(),
            params: serde_json::json!({
                "confirm": true,
                "delay_mins": delay
            }),
            description: format!("Server Shutdown (delay: {delay_desc})"),
        };
        self.shutdown_dialog_open = false;
        self.shutdown_delay_input.clear();
        self.shutdown_cursor = 0;
    }

    pub(super) fn submit_kick(&mut self) {
        if let Some(target) = self.kick_target.take() {
            let msg = self.kick_message_input.trim();
            let params = if msg.is_empty() {
                serde_json::json!({
                    "player_name": target,
                    "confirm": true
                })
            } else {
                serde_json::json!({
                    "player_name": target,
                    "message": msg,
                    "confirm": true
                })
            };
            self.action = ScreenAction::RpcCall {
                method: "imm.kick".into(),
                params,
                description: format!("Kick Player {target}"),
            };
        }
        self.kick_dialog_open = false;
        self.kick_message_input.clear();
        self.kick_message_cursor = 0;
        self.kick_focus_idx = 1;
    }
}
