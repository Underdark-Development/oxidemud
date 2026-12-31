use super::*;
use crate::network::{ConnectionStatus, OnlinePlayerInfo, SpadeTelemetry};
use crate::screens::ScreenAction;

impl LiveDashboardScreen {
    /// Caches sorted room, item, and mob template IDs for Live Dashboard autocompletion.
    pub fn update_registry_catalog(&mut self, registry: &oxide_core::templates::TemplateRegistry) {
        let mut rooms = Vec::new();
        for (area_id, area) in &registry.areas {
            for room_id in area.rooms.keys() {
                rooms.push(format!("{area_id}:{room_id}"));
            }
        }
        rooms.sort();
        self.known_rooms = rooms;

        let mut items: Vec<String> = registry.items.keys().cloned().collect();
        items.sort();
        self.known_items = items;

        let mut mobs: Vec<String> = registry.mobs.keys().cloned().collect();
        mobs.sort();
        self.known_mobs = mobs;
    }

    pub(super) fn open_character_inspector(&mut self, player: OnlinePlayerInfo) {
        let name = player.name.clone();
        self.character_inspector.player = Some(player);
        self.character_inspector.health = None;
        self.character_inspector.mana = None;
        self.character_inspector.stamina = None;
        self.character_inspector.attributes = None;
        self.character_inspector.gold_summary = None;
        self.character_inspector.bank_copper = None;
        self.character_inspector.xp = None;
        self.character_inspector.alignment = None;
        self.character_inspector.deity = None;
        self.character_inspector.active_quests_count = None;
        self.character_inspector.inventory_count = None;
        self.character_inspector.equipment_count = None;
        self.character_inspector.loading = true;
        self.character_inspector.error = None;
        self.character_inspector.is_open = true;

        self.action = ScreenAction::RpcBatch(vec![
            ScreenAction::RpcCall {
                method: "imm.stat".into(),
                params: serde_json::json!({ "target_name": name }),
                description: format!("Character Stats for {name}"),
            },
            ScreenAction::RpcCall {
                method: "player.state".into(),
                params: serde_json::json!({ "name": name }),
                description: format!("Character Sheet for {name}"),
            },
        ]);
    }

    pub(super) fn fetch_staging_status(&mut self) {
        self.staging_state.loading = true;
        self.staging_state.error = None;
        self.action = ScreenAction::RpcCall {
            method: "content.status".into(),
            params: serde_json::json!({}),
            description: "Fetch staging status".into(),
        };
    }

    pub(super) fn submit_staging_commit(&mut self) {
        let delay = if self.staging_state.commit_auto_restart {
            self.staging_state
                .commit_delay_input
                .trim()
                .parse::<u32>()
                .ok()
        } else {
            None
        };
        let mut params = serde_json::json!({
            "confirm": true,
            "auto_restart": self.staging_state.commit_auto_restart,
        });
        if let Some(d) = delay {
            params["delay_mins"] = serde_json::json!(d);
        }
        self.staging_state.commit_dialog_open = false;
        self.action = ScreenAction::RpcCall {
            method: "content.commit".into(),
            params,
            description: "Commit staged content".into(),
        };
    }

    pub(super) fn submit_staging_discard(&mut self) {
        self.staging_state.discard_dialog_open = false;
        self.action = ScreenAction::RpcCall {
            method: "content.discard".into(),
            params: serde_json::json!({ "confirm": true }),
            description: "Discard staged content".into(),
        };
    }

    pub(super) fn submit_cancel_shutdown(&mut self) {
        self.cancel_shutdown_dialog_open = false;
        self.action = ScreenAction::RpcCall {
            method: "imm.cancel_shutdown".into(),
            params: serde_json::json!({ "confirm": true }),
            description: "Cancel scheduled shutdown".into(),
        };
    }

    pub(super) fn submit_imm_command_bar(&mut self, raw: &str) {
        let trimmed = raw.trim().trim_start_matches(':').trim();
        if trimmed.is_empty() {
            return;
        }
        if self.command_bar.history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.command_bar.history.push(trimmed.to_string());
            if self.command_bar.history.len() > 50 {
                self.command_bar.history.remove(0);
            }
        }
        self.command_bar.history_idx = None;
        self.add_log(format!("[IMM CMD] :{trimmed}"));

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let cmd = parts[0].to_ascii_lowercase();
        let rest = trimmed.strip_prefix(parts[0]).map(str::trim).unwrap_or("");

        match cmd.as_str() {
            "help" | "?" => {
                self.add_log(
                    "[IMM HELP] gecho <msg> | tp <player> <area:room> | heal <p> | revive <p> | \
                     damage <p> <amt> | kill <p> | advance <p> <lvl> | kick <p> [msg] | \
                     force <p> <cmd> | give <p> <item> [n] | loadmob <room> <mob> | \
                     loaditem <room> <item> [n] | purge <room> | align <p> <a> | \
                     faction <p> <f> <val> | shutdown [mins] | cancel-shutdown | commit | discard"
                        .to_string(),
                );
            }
            "gecho" if !rest.is_empty() => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.gecho".into(),
                    params: serde_json::json!({ "message": rest }),
                    description: format!("Global Echo: \"{rest}\""),
                };
            }
            "tp" | "teleport" if parts.len() >= 3 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.teleport".into(),
                    params: serde_json::json!({ "player_name": parts[1], "room_key": parts[2] }),
                    description: format!("Teleport {} to {}", parts[1], parts[2]),
                };
            }
            "heal" if parts.len() >= 2 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.heal".into(),
                    params: serde_json::json!({ "target_name": parts[1] }),
                    description: format!("Heal {}", parts[1]),
                };
            }
            "revive" if parts.len() >= 2 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.revive".into(),
                    params: serde_json::json!({ "target_name": parts[1] }),
                    description: format!("Revive {}", parts[1]),
                };
            }
            "damage" if parts.len() >= 3 => {
                if let Ok(amount) = parts[2].parse::<i32>() {
                    self.action = ScreenAction::RpcCall {
                        method: "imm.damage".into(),
                        params: serde_json::json!({ "target_name": parts[1], "amount": amount }),
                        description: format!("Damage {} by {}", parts[1], amount),
                    };
                } else {
                    self.set_toast("damage amount must be an integer", true);
                }
            }
            "kill" if parts.len() >= 2 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.kill".into(),
                    params: serde_json::json!({ "target_name": parts[1], "confirm": true }),
                    description: format!("Kill {}", parts[1]),
                };
            }
            "advance" if parts.len() >= 3 => {
                if let Ok(lvl) = parts[2].parse::<u8>() {
                    self.action = ScreenAction::RpcCall {
                        method: "imm.advance".into(),
                        params: serde_json::json!({ "player_name": parts[1], "target_level": lvl }),
                        description: format!("Advance {} to level {}", parts[1], lvl),
                    };
                } else {
                    self.set_toast("advance level must be 1-255", true);
                }
            }
            "kick" if parts.len() >= 2 => {
                self.open_kick_dialog(parts[1].to_string());
                if parts.len() > 2 {
                    self.kick_message_input = parts[2..].join(" ");
                    self.kick_message_cursor = self.kick_message_input.len();
                }
            }
            "force" if parts.len() >= 3 => {
                let forced = parts[2..].join(" ");
                self.action = ScreenAction::RpcCall {
                    method: "imm.force_command".into(),
                    params: serde_json::json!({
                        "player_name": parts[1],
                        "command": forced,
                        "confirm": true,
                    }),
                    description: format!("Force command on {}: {forced}", parts[1]),
                };
            }
            "give" if parts.len() >= 3 => {
                let count = parts
                    .get(3)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                self.action = ScreenAction::RpcCall {
                    method: "imm.put_item".into(),
                    params: serde_json::json!({
                        "player_name": parts[1],
                        "item_template_id": parts[2],
                        "count": count,
                    }),
                    description: format!("Give {} x{} to {}", parts[2], count, parts[1]),
                };
            }
            "loadmob" if parts.len() >= 3 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.load_mob".into(),
                    params: serde_json::json!({
                        "room_key": parts[1],
                        "mob_template_id": parts[2],
                    }),
                    description: format!("Load mob {} in {}", parts[2], parts[1]),
                };
            }
            "loaditem" if parts.len() >= 3 => {
                let count = parts
                    .get(3)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                self.action = ScreenAction::RpcCall {
                    method: "imm.load_item".into(),
                    params: serde_json::json!({
                        "room_key": parts[1],
                        "item_template_id": parts[2],
                        "count": count,
                    }),
                    description: format!("Load item {} x{} in {}", parts[2], count, parts[1]),
                };
            }
            "purge" if parts.len() >= 2 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.purge_room".into(),
                    params: serde_json::json!({ "room_key": parts[1], "confirm": true }),
                    description: format!("Purge room {}", parts[1]),
                };
            }
            "align" if parts.len() >= 3 => {
                self.action = ScreenAction::RpcCall {
                    method: "imm.set_alignment".into(),
                    params: serde_json::json!({ "player_name": parts[1], "alignment": parts[2] }),
                    description: format!("Set alignment of {} to {}", parts[1], parts[2]),
                };
            }
            "faction" if parts.len() >= 4 => {
                if let Ok(standing) = parts[3].parse::<i32>() {
                    self.action = ScreenAction::RpcCall {
                        method: "imm.set_faction".into(),
                        params: serde_json::json!({
                            "player_name": parts[1],
                            "faction_id": parts[2],
                            "standing": standing,
                        }),
                        description: format!(
                            "Set {} faction {} to {}",
                            parts[1], parts[2], standing
                        ),
                    };
                } else {
                    self.set_toast("faction standing must be an integer", true);
                }
            }
            "shutdown" => {
                self.shutdown_focus_idx = 1;
                self.shutdown_delay_input = parts.get(1).copied().unwrap_or("").to_string();
                self.shutdown_cursor = self.shutdown_delay_input.len();
                self.shutdown_dialog_open = true;
            }
            "cancel-shutdown" => {
                self.cancel_shutdown_dialog_open = true;
            }
            "commit" => {
                self.right_pane_tab = RightPaneTab::Staging;
                self.staging_state.commit_dialog_open = true;
            }
            "discard" => {
                self.right_pane_tab = RightPaneTab::Staging;
                self.staging_state.discard_dialog_open = true;
            }
            _ => {
                self.set_toast(
                    format!("Unknown/incomplete command ':{trimmed}' (try :help)"),
                    true,
                );
            }
        }
    }

    pub(super) fn close_character_inspector(&mut self) {
        self.character_inspector.is_open = false;
        self.character_inspector.advance_dialog_open = false;
        self.character_inspector.force_cmd_dialog_open = false;
    }

    pub fn handle_rpc_response(&mut self, desc: &str, val: &serde_json::Value) {
        if desc == "Fetch staging status" {
            self.staging_state.loading = false;
            self.staging_state.error = None;
            self.staging_state.revision = val.get("revision").and_then(|v| v.as_u64()).unwrap_or(0);
            self.staging_state.dirty = val.get("dirty").and_then(|v| v.as_bool()).unwrap_or(false);
            self.staging_state.pending_restart = val
                .get("pending_restart")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            self.staging_state.classification = val
                .get("classification")
                .and_then(|v| v.as_str())
                .map(String::from);
            let str_vec = |k: &str| {
                val.get(k)
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|i| i.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            self.staging_state.added = str_vec("added");
            self.staging_state.modified = str_vec("modified");
            self.staging_state.deleted = str_vec("deleted");
            self.staging_state.reasons = str_vec("reasons");
            return;
        }
        if desc == "Commit staged content" || desc == "Discard staged content" {
            let msg = val
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("Done");
            self.set_toast(msg.to_string(), false);
            self.fetch_staging_status();
            return;
        }
        if desc == "Cancel scheduled shutdown" {
            let msg = val
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("Shutdown cancelled");
            self.set_toast(msg.to_string(), false);
            return;
        }
        if desc.starts_with("Character Sheet for ") {
            if let Some(ref current_p) = self.character_inspector.player
                && let Some(name) = val.get("name").and_then(|v| v.as_str())
                && !name.eq_ignore_ascii_case(&current_p.name)
            {
                return;
            }
            self.character_inspector.xp = val.get("experience").and_then(|v| v.as_u64());
            self.character_inspector.alignment = val
                .get("alignment")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from);
            self.character_inspector.deity = val
                .get("deity")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from);
            self.character_inspector.bank_copper = val.get("bank_copper").and_then(|v| v.as_u64());
            self.character_inspector.active_quests_count = val
                .get("active_quests_count")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            self.character_inspector.inventory_count = val
                .get("inventory")
                .and_then(|v| v.as_array())
                .map(|a| a.len());
            self.character_inspector.equipment_count = val
                .get("equipment")
                .and_then(|v| v.as_object())
                .map(|o| o.len());
            if let Some(g) = val.get("gold").and_then(|v| v.as_object()) {
                let p = g.get("platinum").and_then(|v| v.as_u64()).unwrap_or(0);
                let go = g.get("gold").and_then(|v| v.as_u64()).unwrap_or(0);
                let s = g.get("silver").and_then(|v| v.as_u64()).unwrap_or(0);
                let c = g.get("copper").and_then(|v| v.as_u64()).unwrap_or(0);
                self.character_inspector.gold_summary = Some(format!("{p}p {go}g {s}s {c}c"));
            }
            return;
        }
        if desc.starts_with("Character Stats for") || val.get("health").is_some() {
            if let Some(ref current_p) = self.character_inspector.player
                && let Some(target) = val.get("target").and_then(|t| t.as_str())
                && !target.eq_ignore_ascii_case(&current_p.name)
            {
                return;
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
                || desc.starts_with("Teleport ")
                || desc.starts_with("Force command on "))
            && let Some(ref p) = self.character_inspector.player
        {
            let name = p.name.clone();
            self.character_inspector.loading = true;
            self.action = ScreenAction::RpcCall {
                method: "imm.stat".into(),
                params: serde_json::json!({ "target_name": name }),
                description: format!("Character Stats for {name}"),
            };
        }
    }

    pub fn handle_rpc_error(&mut self, desc: &str, err: &str) {
        if desc == "Fetch staging status" {
            self.staging_state.loading = false;
            self.staging_state.error = Some(err.to_string());
        } else if desc.starts_with("Character Stats for") {
            self.character_inspector.loading = false;
            self.character_inspector.error = Some(err.to_string());
        } else {
            self.set_toast(format!("{desc}: {err}"), true);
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
        self.cmd_rate_history.push(telemetry.commands_per_min);
        if self.cmd_rate_history.len() > 256 {
            self.cmd_rate_history.remove(0);
        }
        let cpu_u64 = (telemetry.cpu_usage_pct.max(0.0) * 10.0) as u64;
        self.cpu_history.push(cpu_u64);
        if self.cpu_history.len() > 256 {
            self.cpu_history.remove(0);
        }

        // Keep open Character Inspector synced with live player state.
        if self.character_inspector.is_open
            && let Some(ref current_p) = self.character_inspector.player
            && let Some(live_p) = telemetry
                .players
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&current_p.name))
        {
            self.character_inspector.player = Some(live_p.clone());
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
                if asc { cmp } else { cmp.reverse() }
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

        if (host.starts_with("ws://")
            || host.starts_with("wss://")
            || host.starts_with("http://")
            || host.starts_with("https://"))
            && let Some((parsed_host, parsed_port, parsed_tls)) =
                crate::network::parse_host_port_from_url(&host)
        {
            url = Some(host.clone());
            host = parsed_host;
            port = parsed_port;
            tls = parsed_tls;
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

    /// Clears transient loading spinners when an RPC cannot be dispatched (e.g. offline).
    pub fn clear_loading_spinners(&mut self) {
        self.staging_state.loading = false;
        self.character_inspector.loading = false;
    }

    pub(super) fn submit_shutdown(&mut self) {
        let raw_delay = self.shutdown_delay_input.trim();
        let delay = if raw_delay.is_empty() {
            None
        } else {
            match raw_delay.parse::<u32>() {
                Ok(mins) => Some(mins),
                Err(_) => {
                    self.set_toast(
                        format!(
                            "Invalid shutdown delay '{raw_delay}': enter whole minutes or leave blank for immediate."
                        ),
                        true,
                    );
                    return;
                }
            }
        };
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
