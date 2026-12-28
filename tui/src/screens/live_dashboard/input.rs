use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Layout, Rect},
};

use std::time::Instant;

use super::dialogs::*;
use super::*;
use crate::screens::has_action_modifier;

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_char_boundary(s: &str, cursor: usize) -> usize {
    let cur = cursor.min(s.len());
    if cur == 0 {
        return 0;
    }
    s.char_indices()
        .map(|(idx, _)| idx)
        .take_while(|&idx| idx < cur)
        .last()
        .unwrap_or(0)
}

fn next_char_boundary(s: &str, cursor: usize) -> usize {
    let cur = cursor.min(s.len());
    s.char_indices()
        .map(|(idx, _)| idx)
        .find(|&idx| idx > cur)
        .unwrap_or(s.len())
}

pub(super) fn prev_word_boundary(s: &str, cursor: usize) -> usize {
    let cur = cursor.min(s.len());
    if cur == 0 {
        return 0;
    }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let idx = chars
        .iter()
        .position(|&(byte_idx, _)| byte_idx >= cur)
        .unwrap_or(chars.len());
    if idx == 0 {
        return 0;
    }
    let mut i = idx;
    while i > 0 && chars[i - 1].1.is_whitespace() {
        i -= 1;
    }
    if i == 0 {
        return 0;
    }
    if is_word_char(chars[i - 1].1) {
        while i > 0 && is_word_char(chars[i - 1].1) {
            i -= 1;
        }
    } else {
        while i > 0 && !is_word_char(chars[i - 1].1) && !chars[i - 1].1.is_whitespace() {
            i -= 1;
        }
    }
    if i < chars.len() { chars[i].0 } else { 0 }
}

pub(super) fn next_word_boundary(s: &str, cursor: usize) -> usize {
    let cur = cursor.min(s.len());
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let idx = chars
        .iter()
        .position(|&(byte_idx, _)| byte_idx >= cur)
        .unwrap_or(chars.len());
    if idx >= chars.len() {
        return s.len();
    }
    let mut i = idx;
    if chars[i].1.is_whitespace() {
        while i < chars.len() && chars[i].1.is_whitespace() {
            i += 1;
        }
    } else if is_word_char(chars[i].1) {
        while i < chars.len() && is_word_char(chars[i].1) {
            i += 1;
        }
    } else {
        while i < chars.len() && !is_word_char(chars[i].1) && !chars[i].1.is_whitespace() {
            i += 1;
        }
    }
    if i < chars.len() { chars[i].0 } else { s.len() }
}

pub(super) fn handle_text_field_key(
    text: &mut String,
    cursor: &mut usize,
    key: KeyEvent,
    is_digits_only: bool,
) -> bool {
    let m = key.modifiers;
    *cursor = (*cursor).min(text.len());
    if !text.is_char_boundary(*cursor) {
        *cursor = prev_char_boundary(text, *cursor);
    }

    // Line navigation (Home / Cmd+Left / Ctrl+A)
    if key.code == KeyCode::Home
        || (m.contains(KeyModifiers::SUPER) && key.code == KeyCode::Left)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('a'))
    {
        *cursor = 0;
        return true;
    }

    // Line navigation (End / Cmd+Right / Ctrl+E)
    if key.code == KeyCode::End
        || (m.contains(KeyModifiers::SUPER) && key.code == KeyCode::Right)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('e'))
    {
        *cursor = text.len();
        return true;
    }

    // Word navigation (Alt+Left / Option+Left / Ctrl+Left / Alt+b)
    if ((m.contains(KeyModifiers::ALT) || m.contains(KeyModifiers::CONTROL))
        && key.code == KeyCode::Left)
        || (m.contains(KeyModifiers::ALT) && key.code == KeyCode::Char('b'))
    {
        *cursor = prev_word_boundary(text, *cursor);
        return true;
    }

    // Word navigation (Alt+Right / Option+Right / Ctrl+Right / Alt+f)
    if ((m.contains(KeyModifiers::ALT) || m.contains(KeyModifiers::CONTROL))
        && key.code == KeyCode::Right)
        || (m.contains(KeyModifiers::ALT) && key.code == KeyCode::Char('f'))
    {
        *cursor = next_word_boundary(text, *cursor);
        return true;
    }

    // Line deletion to start (Cmd+Backspace / Ctrl+U)
    if (m.contains(KeyModifiers::SUPER) && key.code == KeyCode::Backspace)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('u'))
    {
        if *cursor > 0 {
            text.drain(..*cursor);
            *cursor = 0;
        }
        return true;
    }

    // Line deletion to end (Cmd+Delete / Ctrl+K)
    if (m.contains(KeyModifiers::SUPER) && key.code == KeyCode::Delete)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k'))
    {
        if *cursor < text.len() {
            text.truncate(*cursor);
        }
        return true;
    }

    // Word deletion backward (Alt+Backspace / Option+Backspace / Ctrl+Backspace / Ctrl+W)
    if (m.contains(KeyModifiers::ALT) && key.code == KeyCode::Backspace)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Backspace)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('w'))
    {
        let prev = prev_word_boundary(text, *cursor);
        if prev < *cursor {
            text.drain(prev..*cursor);
            *cursor = prev;
        }
        return true;
    }

    // Word deletion forward (Alt+Delete / Option+Delete / Ctrl+Delete / Alt+d)
    if (m.contains(KeyModifiers::ALT) && key.code == KeyCode::Delete)
        || (m.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Delete)
        || (m.contains(KeyModifiers::ALT) && key.code == KeyCode::Char('d'))
    {
        let next = next_word_boundary(text, *cursor);
        if next > *cursor {
            text.drain(*cursor..next);
        }
        return true;
    }

    // Single character deletion backward (Backspace / Ctrl+H)
    if key.code == KeyCode::Backspace
        || (m == KeyModifiers::CONTROL && key.code == KeyCode::Char('h'))
    {
        if *cursor > 0 {
            let prev = prev_char_boundary(text, *cursor);
            text.drain(prev..*cursor);
            *cursor = prev;
        }
        return true;
    }

    // Single character deletion forward (Delete / Ctrl+D)
    if key.code == KeyCode::Delete || (m == KeyModifiers::CONTROL && key.code == KeyCode::Char('d'))
    {
        if *cursor < text.len() {
            let next = next_char_boundary(text, *cursor);
            text.drain(*cursor..next);
        }
        return true;
    }

    // Single character navigation (Left / Ctrl+B)
    if key.code == KeyCode::Left || (m == KeyModifiers::CONTROL && key.code == KeyCode::Char('b')) {
        *cursor = prev_char_boundary(text, *cursor);
        return true;
    }

    // Single character navigation (Right / Ctrl+F)
    if key.code == KeyCode::Right || (m == KeyModifiers::CONTROL && key.code == KeyCode::Char('f'))
    {
        *cursor = next_char_boundary(text, *cursor);
        return true;
    }

    // Character insertion
    if let KeyCode::Char(c) = key.code
        && !m.contains(KeyModifiers::CONTROL)
        && !m.contains(KeyModifiers::SUPER)
        && !m.contains(KeyModifiers::ALT)
        && (!is_digits_only || c.is_ascii_digit())
    {
        text.insert(*cursor, c);
        *cursor += c.len_utf8();
        return true;
    }

    false
}

impl LiveDashboardScreen {
    pub(super) fn build_player_action_menu(
        player: &OnlinePlayerInfo,
        col: u16,
        row: u16,
    ) -> ContextMenu {
        let mut items = vec![
            ("Inspect Player".to_string(), "inspect".to_string()),
            ("Jump to Room (Map)".to_string(), "jump_map".to_string()),
            ("Edit Room Template".to_string(), "edit_room".to_string()),
        ];

        if player.is_ghost || (player.hp_max > 0 && player.hp_current <= -10) {
            items.push(("Revive".to_string(), "revive".to_string()));
        } else if player.hp_max > 0 && player.hp_current <= 0 {
            items.push(("Heal".to_string(), "heal".to_string()));
            items.push(("Revive".to_string(), "revive".to_string()));
        } else if player.hp_max > 0 && player.hp_current < player.hp_max {
            items.push(("Heal".to_string(), "heal".to_string()));
        }

        items.push(("Teleport Player...".to_string(), "teleport".to_string()));
        items.push(("Force Command...".to_string(), "force_cmd".to_string()));
        items.push(("Kick Player...".to_string(), "kick".to_string()));

        ContextMenu::new(items, col, row)
    }

    fn open_teleport_dialog(&mut self, player: &OnlinePlayerInfo) {
        self.teleport_target = Some(player.name.clone());
        self.teleport_input = player.room.clone();
        self.teleport_cursor = self.teleport_input.len();
        self.teleport_dialog_open = true;
    }

    fn open_action_menu_for_selected(&mut self) {
        let Some(sel) = self.table_state.selected() else {
            return;
        };
        let Some(player) = self.selected_player() else {
            return;
        };
        let offset = self.table_state.offset();
        let rel_row = sel.saturating_sub(offset) as u16;
        let anchor_col = self.players_rect.x.saturating_add(4);
        let anchor_row =
            (self.players_rect.y + 3 + rel_row).min(self.players_rect.bottom().saturating_sub(1));
        self.context_menu = Some(Self::build_player_action_menu(
            &player, anchor_col, anchor_row,
        ));
    }

    fn dispatch_context_action(&mut self, action: &str) {
        let Some(player) = self.selected_player() else {
            return;
        };
        match action {
            "inspect" => self.open_character_inspector(player),
            "jump_map" => {
                self.action = ScreenAction::JumpToMapView(player.room);
            }
            "edit_room" => {
                self.action = ScreenAction::Inspect("rooms".to_string(), player.room);
            }
            "heal" => {
                let name = player.name;
                self.action = ScreenAction::RpcCall {
                    method: "imm.heal".into(),
                    params: serde_json::json!({ "target_name": name }),
                    description: format!("Heal {name}"),
                };
            }
            "revive" => {
                let name = player.name;
                self.action = ScreenAction::RpcCall {
                    method: "imm.revive".into(),
                    params: serde_json::json!({ "target_name": name }),
                    description: format!("Revive {name}"),
                };
            }
            "teleport" => {
                self.open_teleport_dialog(&player);
            }
            "force_cmd" => {
                self.character_inspector.player = Some(player);
                self.character_inspector.force_cmd_dialog_open = true;
                self.character_inspector.force_cmd_input.clear();
                self.character_inspector.force_cmd_cursor = 0;
            }
            "kick" => {
                self.open_kick_dialog(player.name);
            }
            _ => {}
        }
    }

    pub(super) fn open_kick_dialog(&mut self, player_name: String) {
        self.kick_target = Some(player_name);
        self.kick_message_input.clear();
        self.kick_message_cursor = 0;
        self.kick_focus_idx = 1;
        self.kick_dialog_open = true;
    }

    pub(super) fn close_kick_dialog(&mut self) {
        self.kick_dialog_open = false;
        self.kick_target = None;
        self.kick_message_input.clear();
        self.kick_message_cursor = 0;
        self.kick_focus_idx = 1;
    }

    pub(super) fn handle_key_inner(&mut self, key: KeyEvent) -> bool {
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

        if self.command_bar.active {
            match key.code {
                KeyCode::Esc => {
                    self.command_bar.active = false;
                    self.command_bar.history_idx = None;
                    return true;
                }
                KeyCode::Enter => {
                    let cmd = self.command_bar.input.text.clone();
                    self.command_bar.input.clear();
                    self.command_bar.active = false;
                    self.submit_imm_command_bar(&cmd);
                    return true;
                }
                KeyCode::Up => {
                    if !self.command_bar.history.is_empty() {
                        let next_idx = match self.command_bar.history_idx {
                            None => self.command_bar.history.len() - 1,
                            Some(i) => i.saturating_sub(1),
                        };
                        self.command_bar.history_idx = Some(next_idx);
                        self.command_bar.input = crate::components::TextInput::new()
                            .with_text(self.command_bar.history[next_idx].clone());
                    }
                    return true;
                }
                KeyCode::Down => {
                    if let Some(i) = self.command_bar.history_idx {
                        if i + 1 < self.command_bar.history.len() {
                            self.command_bar.history_idx = Some(i + 1);
                            self.command_bar.input = crate::components::TextInput::new()
                                .with_text(self.command_bar.history[i + 1].clone());
                        } else {
                            self.command_bar.history_idx = None;
                            self.command_bar.input.clear();
                        }
                    }
                    return true;
                }
                _ => {
                    self.command_bar.input.handle_key(key);
                    return true;
                }
            }
        }

        if self.cancel_shutdown_dialog_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.cancel_shutdown_dialog_open = false;
                    return true;
                }
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.submit_cancel_shutdown();
                    return true;
                }
                _ => return true,
            }
        }

        if self.staging_state.discard_dialog_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.staging_state.discard_dialog_open = false;
                    return true;
                }
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.submit_staging_discard();
                    return true;
                }
                _ => return true,
            }
        }

        if self.staging_state.commit_dialog_open {
            let is_restart =
                self.staging_state.classification.as_deref() == Some("restart_required");
            match key.code {
                KeyCode::Esc => {
                    self.staging_state.commit_dialog_open = false;
                    return true;
                }
                KeyCode::Char(' ') if is_restart => {
                    self.staging_state.commit_auto_restart =
                        !self.staging_state.commit_auto_restart;
                    return true;
                }
                KeyCode::Enter => {
                    self.submit_staging_commit();
                    return true;
                }
                _ if is_restart && self.staging_state.commit_auto_restart => {
                    handle_text_field_key(
                        &mut self.staging_state.commit_delay_input,
                        &mut self.staging_state.commit_delay_cursor,
                        key,
                        true,
                    );
                    return true;
                }
                _ => return true,
            }
        }

        if self.player_filter.active {
            match key.code {
                KeyCode::Esc => {
                    self.player_filter.query.clear();
                    self.player_filter.cursor = 0;
                    self.player_filter.active = false;
                    return true;
                }
                KeyCode::Enter => {
                    self.player_filter.active = false;
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.player_filter.query,
                        &mut self.player_filter.cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        if self.connect_dialog.is_open {
            match key.code {
                KeyCode::Esc => {
                    self.connect_dialog.is_open = false;
                    return true;
                }
                KeyCode::Tab | KeyCode::Down => {
                    self.connect_dialog.active_field = self.connect_dialog.active_field.next();
                    self.connect_dialog.sync_cursor_to_end();
                    return true;
                }
                KeyCode::BackTab | KeyCode::Up => {
                    self.connect_dialog.active_field = self.connect_dialog.active_field.prev();
                    self.connect_dialog.sync_cursor_to_end();
                    return true;
                }
                KeyCode::Enter => {
                    self.submit_reconnect();
                    return true;
                }
                KeyCode::Char(' ') => match self.connect_dialog.active_field {
                    ConnectField::Tls => {
                        self.connect_dialog.tls = !self.connect_dialog.tls;
                        return true;
                    }
                    ConnectField::SaveDefault => {
                        self.connect_dialog.save_default = !self.connect_dialog.save_default;
                        return true;
                    }
                    _ => {}
                },
                _ => {}
            }

            match self.connect_dialog.active_field {
                ConnectField::Host => {
                    handle_text_field_key(
                        &mut self.connect_dialog.host,
                        &mut self.connect_dialog.host_cursor,
                        key,
                        false,
                    );
                    return true;
                }
                ConnectField::Port => {
                    handle_text_field_key(
                        &mut self.connect_dialog.port,
                        &mut self.connect_dialog.port_cursor,
                        key,
                        true,
                    );
                    return true;
                }
                ConnectField::Tls => match key.code {
                    KeyCode::Left | KeyCode::Right => {
                        self.connect_dialog.tls = !self.connect_dialog.tls;
                        return true;
                    }
                    _ => return true,
                },
                ConnectField::ApiKey => {
                    handle_text_field_key(
                        &mut self.connect_dialog.api_key,
                        &mut self.connect_dialog.api_key_cursor,
                        key,
                        false,
                    );
                    return true;
                }
                ConnectField::SaveDefault => match key.code {
                    KeyCode::Left | KeyCode::Right => {
                        self.connect_dialog.save_default = !self.connect_dialog.save_default;
                        return true;
                    }
                    _ => return true,
                },
            }
        }

        if self.gecho_dialog_open {
            match key.code {
                KeyCode::Esc => {
                    self.gecho_dialog_open = false;
                    self.gecho_input.clear();
                    self.gecho_cursor = 0;
                    return true;
                }
                KeyCode::Enter => {
                    self.submit_gecho();
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.gecho_input,
                        &mut self.gecho_cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        if self.kick_dialog_open {
            match key.code {
                KeyCode::Esc => {
                    self.close_kick_dialog();
                    return true;
                }
                KeyCode::Tab | KeyCode::BackTab => {
                    self.kick_focus_idx = usize::from(self.kick_focus_idx == 0);
                    return true;
                }
                KeyCode::Left | KeyCode::Right if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.kick_focus_idx = usize::from(self.kick_focus_idx == 0);
                    return true;
                }
                KeyCode::Enter => {
                    if self.kick_focus_idx == 0 {
                        self.submit_kick();
                    } else {
                        self.close_kick_dialog();
                    }
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.kick_message_input,
                        &mut self.kick_message_cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        if self.shutdown_dialog_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.shutdown_dialog_open = false;
                    self.shutdown_delay_input.clear();
                    self.shutdown_cursor = 0;
                    self.shutdown_focus_idx = 1;
                    return true;
                }
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.submit_shutdown();
                    return true;
                }
                KeyCode::Tab | KeyCode::BackTab => {
                    self.shutdown_focus_idx = usize::from(self.shutdown_focus_idx == 0);
                    return true;
                }
                KeyCode::Enter => {
                    if self.shutdown_focus_idx == 0 {
                        self.submit_shutdown();
                    } else {
                        self.shutdown_dialog_open = false;
                        self.shutdown_delay_input.clear();
                        self.shutdown_cursor = 0;
                        self.shutdown_focus_idx = 1;
                    }
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.shutdown_delay_input,
                        &mut self.shutdown_cursor,
                        key,
                        true,
                    );
                    return true;
                }
            }
        }

        if self.teleport_dialog_open {
            match key.code {
                KeyCode::Esc => {
                    self.teleport_dialog_open = false;
                    self.teleport_target = None;
                    return true;
                }
                KeyCode::Tab => {
                    if let Some(first) = self.teleport_suggestions().into_iter().next() {
                        self.teleport_input = first;
                        self.teleport_cursor = self.teleport_input.len();
                    }
                    return true;
                }
                KeyCode::Enter => {
                    let room = self.teleport_input.clone();
                    self.submit_teleport(&room);
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.teleport_input,
                        &mut self.teleport_cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        if self.character_inspector.advance_dialog_open {
            match key.code {
                KeyCode::Esc => {
                    self.character_inspector.advance_dialog_open = false;
                    return true;
                }
                KeyCode::Enter => {
                    match self.character_inspector.advance_input.trim().parse::<u8>() {
                        Ok(lvl) if lvl >= 1 => self.submit_advance(lvl),
                        _ => {
                            self.log_stream.toast =
                                Some(("Enter a valid level (1-255)".to_string(), Instant::now()));
                        }
                    }
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.character_inspector.advance_input,
                        &mut self.character_inspector.advance_cursor,
                        key,
                        true,
                    );
                    return true;
                }
            }
        }

        if self.character_inspector.force_cmd_dialog_open {
            match key.code {
                KeyCode::Esc => {
                    self.character_inspector.force_cmd_dialog_open = false;
                    return true;
                }
                KeyCode::Enter => {
                    let cmd = self.character_inspector.force_cmd_input.trim().to_string();
                    self.submit_force_command(&cmd);
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.character_inspector.force_cmd_input,
                        &mut self.character_inspector.force_cmd_cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        if self.character_inspector.is_open {
            match key.code {
                KeyCode::Esc => {
                    self.close_character_inspector();
                    return true;
                }
                KeyCode::Char('h') | KeyCode::Char('H') if !has_action_modifier(&key) => {
                    self.submit_heal();
                    return true;
                }
                KeyCode::Char('r') | KeyCode::Char('R') if !has_action_modifier(&key) => {
                    self.submit_revive();
                    return true;
                }
                KeyCode::Char('a') | KeyCode::Char('A') if !has_action_modifier(&key) => {
                    self.character_inspector.advance_dialog_open = true;
                    self.character_inspector.advance_input = "50".into();
                    self.character_inspector.advance_cursor = 2;
                    return true;
                }
                KeyCode::Char('m') | KeyCode::Char('M') if !has_action_modifier(&key) => {
                    self.character_inspector.force_cmd_dialog_open = true;
                    self.character_inspector.force_cmd_input.clear();
                    self.character_inspector.force_cmd_cursor = 0;
                    return true;
                }
                KeyCode::Char('t') | KeyCode::Char('T') if !has_action_modifier(&key) => {
                    if let Some(p) = self.character_inspector.player.clone() {
                        self.open_teleport_dialog(&p);
                    }
                    return true;
                }
                KeyCode::Char('k') | KeyCode::Char('K') if !has_action_modifier(&key) => {
                    if let Some(p) = self.character_inspector.player.as_ref() {
                        let name = p.name.clone();
                        self.open_kick_dialog(name);
                    }
                    return true;
                }
                _ => return true,
            }
        }

        // Filter Input Overlay
        if self.log_stream.filter_text.active {
            match key.code {
                KeyCode::Esc => {
                    self.log_stream.filter_text.query.clear();
                    self.log_stream.filter_text.cursor = 0;
                    self.log_stream.filter_text.active = false;
                    return true;
                }
                KeyCode::Enter => {
                    self.log_stream.filter_text.active = false;
                    return true;
                }
                _ => {
                    handle_text_field_key(
                        &mut self.log_stream.filter_text.query,
                        &mut self.log_stream.filter_text.cursor,
                        key,
                        false,
                    );
                    return true;
                }
            }
        }

        // Dedicated Full Log Screen View
        if self.view_mode == DashboardView::FullLog {
            match key.code {
                KeyCode::Esc if !self.log_stream.filter_text.query.trim().is_empty() => {
                    self.log_stream.filter_text.query.clear();
                    self.log_stream.filter_text.cursor = 0;
                    return true;
                }
                KeyCode::Esc | KeyCode::Tab | KeyCode::Char('q') | KeyCode::Char('Q')
                    if !has_action_modifier(&key) =>
                {
                    self.view_mode = DashboardView::Dashboard;
                    return true;
                }
                KeyCode::Char('l') | KeyCode::Char('L') if !has_action_modifier(&key) => {
                    self.view_mode = DashboardView::Dashboard;
                    return true;
                }
                KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.export_logs();
                    return true;
                }
                KeyCode::Char('c') | KeyCode::Char('C') if !has_action_modifier(&key) => {
                    self.logs.clear();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char(' ') if !has_action_modifier(&key) => {
                    self.log_stream.paused = !self.log_stream.paused;
                    self.log_stream.manual_paused = self.log_stream.paused;
                    self.log_scroll_paused = self.log_stream.paused;
                    return true;
                }
                KeyCode::Char('/') if !has_action_modifier(&key) => {
                    self.log_stream.filter_text.active = true;
                    self.log_stream.filter_text.cursor = self.log_stream.filter_text.query.len();
                    return true;
                }
                KeyCode::Char('[') if !has_action_modifier(&key) => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.prev();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char(']') if !has_action_modifier(&key) => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.next();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Left => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.prev();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Right => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.next();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char('k') if !has_action_modifier(&key) => {
                    self.scroll_log_up(1);
                    return true;
                }
                KeyCode::Char('j') if !has_action_modifier(&key) => {
                    self.scroll_log_down(1);
                    return true;
                }
                KeyCode::Up => {
                    self.scroll_log_up(1);
                    return true;
                }
                KeyCode::Down => {
                    self.scroll_log_down(1);
                    return true;
                }
                KeyCode::PageUp => {
                    self.scroll_log_up(10);
                    return true;
                }
                KeyCode::PageDown => {
                    self.scroll_log_down(10);
                    return true;
                }
                KeyCode::Home => {
                    self.scroll_log_to_top();
                    return true;
                }
                KeyCode::End => {
                    self.scroll_log_to_bottom();
                    return true;
                }
                _ => return false,
            }
        }

        // Export hotkey works anywhere in Dashboard
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('e') {
            self.export_logs();
            return true;
        }

        // Log-pane specific keys when DashboardPane::Logs is focused
        if self.focused_pane == DashboardPane::Logs {
            match key.code {
                KeyCode::Esc if !self.log_stream.filter_text.query.trim().is_empty() => {
                    self.log_stream.filter_text.query.clear();
                    self.log_stream.filter_text.cursor = 0;
                    return true;
                }
                KeyCode::Char('/') if !has_action_modifier(&key) => {
                    self.log_stream.filter_text.active = true;
                    self.log_stream.filter_text.cursor = self.log_stream.filter_text.query.len();
                    return true;
                }
                KeyCode::Char('C') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.logs.clear();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.logs.clear();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char(' ') if !has_action_modifier(&key) => {
                    self.log_stream.paused = !self.log_stream.paused;
                    self.log_stream.manual_paused = self.log_stream.paused;
                    self.log_scroll_paused = self.log_stream.paused;
                    return true;
                }
                KeyCode::Char('[') if !has_action_modifier(&key) => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.prev();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char(']') if !has_action_modifier(&key) => {
                    self.log_stream.filter_tab = self.log_stream.filter_tab.next();
                    self.log_stream.scroll_offset = 0;
                    return true;
                }
                KeyCode::Char('k') if !has_action_modifier(&key) => {
                    self.scroll_log_up(1);
                    return true;
                }
                KeyCode::Char('j') if !has_action_modifier(&key) => {
                    self.scroll_log_down(1);
                    return true;
                }
                KeyCode::Up => {
                    self.scroll_log_up(1);
                    return true;
                }
                KeyCode::Down => {
                    self.scroll_log_down(1);
                    return true;
                }
                KeyCode::PageUp => {
                    self.scroll_log_up(6);
                    return true;
                }
                KeyCode::PageDown => {
                    self.scroll_log_down(6);
                    return true;
                }
                KeyCode::Home => {
                    self.scroll_log_to_top();
                    return true;
                }
                KeyCode::End => {
                    self.scroll_log_to_bottom();
                    return true;
                }
                _ => {}
            }
        }

        // Global dashboard navigation
        match key.code {
            KeyCode::Tab => {
                self.focused_pane = self.focused_pane.next();
                true
            }
            KeyCode::BackTab => {
                self.focused_pane = self.focused_pane.prev();
                true
            }
            KeyCode::Char('1') if !has_action_modifier(&key) => {
                self.focused_pane = DashboardPane::Players;
                true
            }
            KeyCode::Char('2') if !has_action_modifier(&key) => {
                self.focused_pane = DashboardPane::Logs;
                true
            }
            KeyCode::Char('l') | KeyCode::Char('L') if !has_action_modifier(&key) => {
                self.view_mode = match self.view_mode {
                    DashboardView::Dashboard => DashboardView::FullLog,
                    DashboardView::FullLog => DashboardView::Dashboard,
                };
                true
            }
            KeyCode::Char(':') if !has_action_modifier(&key) => {
                self.command_bar.active = true;
                self.command_bar.history_idx = None;
                true
            }
            KeyCode::Char('m') | KeyCode::Char('M') if !has_action_modifier(&key) => {
                self.sparkline_metric = self.sparkline_metric.next();
                true
            }
            KeyCode::Char('p') | KeyCode::Char('P') if !has_action_modifier(&key) => {
                self.focused_pane = DashboardPane::Players;
                self.right_pane_tab = RightPaneTab::Staging;
                self.fetch_staging_status();
                true
            }
            KeyCode::Char('x') | KeyCode::Char('X') if !has_action_modifier(&key) => {
                if self
                    .telemetry
                    .as_ref()
                    .and_then(|t| t.shutdown.as_ref())
                    .is_some()
                {
                    self.cancel_shutdown_dialog_open = true;
                }
                true
            }
            KeyCode::Char('/')
                if !has_action_modifier(&key)
                    && self.focused_pane == DashboardPane::Players
                    && self.right_pane_tab == RightPaneTab::Players =>
            {
                self.player_filter.active = true;
                self.player_filter.cursor = self.player_filter.query.len();
                true
            }
            KeyCode::Char('[')
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                self.right_pane_tab = self.right_pane_tab.prev();
                if self.right_pane_tab == RightPaneTab::Staging {
                    self.fetch_staging_status();
                }
                true
            }
            KeyCode::Char(']')
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                self.right_pane_tab = self.right_pane_tab.next();
                if self.right_pane_tab == RightPaneTab::Staging {
                    self.fetch_staging_status();
                }
                true
            }
            KeyCode::Char('r') | KeyCode::Char('R')
                if !has_action_modifier(&key)
                    && self.focused_pane == DashboardPane::Players
                    && self.right_pane_tab == RightPaneTab::Staging =>
            {
                self.fetch_staging_status();
                true
            }
            KeyCode::Char('c') | KeyCode::Char('C') if !has_action_modifier(&key) => {
                self.connect_dialog.is_open = true;
                self.connect_dialog.active_field = ConnectField::Host;
                self.connect_dialog.sync_cursor_to_end();
                true
            }
            KeyCode::Char('g') | KeyCode::Char('G') if !has_action_modifier(&key) => {
                self.gecho_dialog_open = true;
                self.gecho_cursor = self.gecho_input.len();
                true
            }
            KeyCode::Char('K') if !has_action_modifier(&key) => {
                if let Some(p) = self.selected_player() {
                    self.open_kick_dialog(p.name);
                }
                true
            }
            KeyCode::Char('k') if !has_action_modifier(&key) => {
                if self.focused_pane == DashboardPane::Players {
                    match self.right_pane_tab {
                        RightPaneTab::Players => {
                            let len = self.visible_players().len();
                            if len > 0 {
                                let i = match self.table_state.selected() {
                                    Some(0) | None => len - 1,
                                    Some(i) => (i - 1).min(len - 1),
                                };
                                self.table_state.select(Some(i));
                            }
                        }
                        RightPaneTab::WorldAreas => {
                            let len = self
                                .telemetry
                                .as_ref()
                                .map(|t| t.area_stats.len())
                                .unwrap_or(0);
                            if len > 0 {
                                let i = match self.area_table_state.selected() {
                                    Some(0) | None => len - 1,
                                    Some(i) => (i - 1).min(len - 1),
                                };
                                self.area_table_state.select(Some(i));
                            }
                        }
                        RightPaneTab::Staging => {
                            self.staging_state.scroll_offset =
                                self.staging_state.scroll_offset.saturating_sub(1);
                        }
                    }
                    return true;
                }
                false
            }
            KeyCode::Char('s') | KeyCode::Char('S') if !has_action_modifier(&key) => {
                self.shutdown_focus_idx = 1;
                self.shutdown_dialog_open = true;
                self.shutdown_cursor = self.shutdown_delay_input.len();
                true
            }
            KeyCode::Char('i') | KeyCode::Char('I')
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                if let Some(p) = self.selected_player() {
                    self.open_character_inspector(p);
                }
                true
            }
            KeyCode::Char('t') | KeyCode::Char('T')
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                if let Some(p) = self.selected_player() {
                    self.open_teleport_dialog(&p);
                }
                true
            }
            KeyCode::Enter | KeyCode::Char(' ')
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                if self.right_pane_tab == RightPaneTab::Players {
                    self.open_action_menu_for_selected();
                    return true;
                }
                false
            }
            KeyCode::Char('j') | KeyCode::Down
                if !has_action_modifier(&key) && self.focused_pane == DashboardPane::Players =>
            {
                match self.right_pane_tab {
                    RightPaneTab::Players => {
                        let len = self.visible_players().len();
                        if len > 0 {
                            let i = match self.table_state.selected() {
                                Some(i) => (i + 1) % len,
                                None => 0,
                            };
                            self.table_state.select(Some(i));
                        }
                    }
                    RightPaneTab::WorldAreas => {
                        let len = self
                            .telemetry
                            .as_ref()
                            .map(|t| t.area_stats.len())
                            .unwrap_or(0);
                        if len > 0 {
                            let i = match self.area_table_state.selected() {
                                Some(i) => (i + 1) % len,
                                None => 0,
                            };
                            self.area_table_state.select(Some(i));
                        }
                    }
                    RightPaneTab::Staging => {
                        self.staging_state.scroll_offset =
                            self.staging_state.scroll_offset.saturating_add(1);
                    }
                }
                true
            }
            KeyCode::Up if self.focused_pane == DashboardPane::Players => {
                match self.right_pane_tab {
                    RightPaneTab::Players => {
                        let len = self.visible_players().len();
                        if len > 0 {
                            let i = match self.table_state.selected() {
                                Some(0) | None => len - 1,
                                Some(i) => (i - 1).min(len - 1),
                            };
                            self.table_state.select(Some(i));
                        }
                    }
                    RightPaneTab::WorldAreas => {
                        let len = self
                            .telemetry
                            .as_ref()
                            .map(|t| t.area_stats.len())
                            .unwrap_or(0);
                        if len > 0 {
                            let i = match self.area_table_state.selected() {
                                Some(0) | None => len - 1,
                                Some(i) => (i - 1).min(len - 1),
                            };
                            self.area_table_state.select(Some(i));
                        }
                    }
                    RightPaneTab::Staging => {
                        self.staging_state.scroll_offset =
                            self.staging_state.scroll_offset.saturating_sub(1);
                    }
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn handle_mouse_inner(&mut self, mouse: MouseEvent, area: Rect) {
        let (col, row) = (mouse.column, mouse.row);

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

        // 1. Connection Dialog mouse handling
        if self.connect_dialog.is_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let rect = self.connect_dialog_rect;
                if rect.width > 0 && rect.height > 0 {
                    // Click outside dialog closes/dismisses it
                    if col < rect.x
                        || col >= rect.x + rect.width
                        || row < rect.y
                        || row >= rect.y + rect.height
                    {
                        self.connect_dialog.is_open = false;
                        return;
                    }

                    let inner_y = rect.y + 1;
                    let inner_x = rect.x + 2;

                    let text_input_x = inner_x + 13 + 1;
                    if row == inner_y + 1 {
                        self.connect_dialog.active_field = ConnectField::Host;
                        if col >= text_input_x {
                            let click_col = (col - text_input_x) as usize;
                            self.connect_dialog.host_cursor = self
                                .connect_dialog
                                .host
                                .char_indices()
                                .nth(click_col)
                                .map(|(i, _)| i)
                                .unwrap_or(self.connect_dialog.host.len());
                        } else {
                            self.connect_dialog.host_cursor = self.connect_dialog.host.len();
                        }
                    } else if row == inner_y + 3 {
                        self.connect_dialog.active_field = ConnectField::Port;
                        if col >= text_input_x {
                            let click_col = (col - text_input_x) as usize;
                            self.connect_dialog.port_cursor = self
                                .connect_dialog
                                .port
                                .char_indices()
                                .nth(click_col)
                                .map(|(i, _)| i)
                                .unwrap_or(self.connect_dialog.port.len());
                        } else {
                            self.connect_dialog.port_cursor = self.connect_dialog.port.len();
                        }
                    } else if row == inner_y + 5 {
                        self.connect_dialog.active_field = ConnectField::Tls;
                        self.connect_dialog.tls = !self.connect_dialog.tls;
                    } else if row == inner_y + 7 {
                        self.connect_dialog.active_field = ConnectField::ApiKey;
                        if col >= text_input_x {
                            let click_col = (col - text_input_x) as usize;
                            self.connect_dialog.api_key_cursor = self
                                .connect_dialog
                                .api_key
                                .char_indices()
                                .nth(click_col)
                                .map(|(i, _)| i)
                                .unwrap_or(self.connect_dialog.api_key.len());
                        } else {
                            self.connect_dialog.api_key_cursor = self.connect_dialog.api_key.len();
                        }
                    } else if row == inner_y + 9 {
                        self.connect_dialog.active_field = ConnectField::SaveDefault;
                        self.connect_dialog.save_default = !self.connect_dialog.save_default;
                    } else if row
                        == inner_y + rect.height.saturating_sub(2).saturating_sub(2).min(12)
                    {
                        let rects = dialog_button_rects(rect, row, &CONNECT_BUTTONS);
                        if let Some(connect) = rects.first()
                            && col >= connect.x
                            && col < connect.x + connect.width
                        {
                            self.submit_reconnect();
                        }
                        if let Some(cancel) = rects.last()
                            && col >= cancel.x
                            && col < cancel.x + cancel.width
                        {
                            self.connect_dialog.is_open = false;
                        }
                    }
                }
            }
            return;
        }

        // 2. Kick Dialog mouse handling
        if self.kick_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.kick_dialog_rect;
                if r.width > 0 && r.height > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.close_kick_dialog();
                    } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                        let rects = dialog_button_rects(r, row, &KICK_BUTTONS);
                        if let Some(rect) = rects.first()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            self.submit_kick();
                        }
                        if let Some(rect) = rects.last()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            self.close_kick_dialog();
                        }
                    }
                }
            }
            return;
        }

        // 3. Gecho & Shutdown dialogs
        if self.gecho_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.gecho_dialog_rect;
                if r.width > 0
                    && (col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height)
                {
                    self.gecho_dialog_open = false;
                    self.gecho_input.clear();
                    self.gecho_cursor = 0;
                } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                    let rects = dialog_button_rects(r, row, &GECHO_BUTTONS);
                    if let Some(rect) = rects.first()
                        && col >= rect.x
                        && col < rect.x + rect.width
                    {
                        self.submit_gecho();
                    }
                    if let Some(rect) = rects.last()
                        && col >= rect.x
                        && col < rect.x + rect.width
                    {
                        self.gecho_dialog_open = false;
                        self.gecho_input.clear();
                        self.gecho_cursor = 0;
                    }
                }
            }
            return;
        }
        if self.shutdown_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.shutdown_dialog_rect;
                if r.width > 0
                    && (col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height)
                {
                    self.shutdown_dialog_open = false;
                    self.shutdown_delay_input.clear();
                    self.shutdown_cursor = 0;
                } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                    let rects = dialog_button_rects(r, row, &SHUTDOWN_BUTTONS);
                    if let Some(rect) = rects.first()
                        && col >= rect.x
                        && col < rect.x + rect.width
                    {
                        self.submit_shutdown();
                    }
                    if let Some(rect) = rects.last()
                        && col >= rect.x
                        && col < rect.x + rect.width
                    {
                        self.shutdown_dialog_open = false;
                        self.shutdown_delay_input.clear();
                        self.shutdown_cursor = 0;
                    }
                }
            }
            return;
        }

        // 3b. Advance Dialog
        if self.character_inspector.advance_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.character_inspector.advance_dialog_rect;
                if r.width > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.character_inspector.advance_dialog_open = false;
                    } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                        let rects = dialog_button_rects(r, row, &ADVANCE_BUTTONS);
                        if let Some(rect) = rects.first()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            match self.character_inspector.advance_input.trim().parse::<u8>() {
                                Ok(lvl) if lvl >= 1 => self.submit_advance(lvl),
                                _ => {
                                    self.log_stream.toast = Some((
                                        "Enter a valid level (1-255)".to_string(),
                                        Instant::now(),
                                    ));
                                }
                            }
                        }
                        if let Some(rect) = rects.last()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            self.character_inspector.advance_dialog_open = false;
                        }
                    }
                }
            }
            return;
        }

        // 3c. Force Command Dialog
        if self.character_inspector.force_cmd_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.character_inspector.force_cmd_dialog_rect;
                if r.width > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.character_inspector.force_cmd_dialog_open = false;
                    } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                        let rects = dialog_button_rects(r, row, &FORCE_CMD_BUTTONS);
                        if let Some(rect) = rects.first()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            let cmd = self.character_inspector.force_cmd_input.trim().to_string();
                            self.submit_force_command(&cmd);
                        }
                        if let Some(rect) = rects.last()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            self.character_inspector.force_cmd_dialog_open = false;
                        }
                    }
                }
            }
            return;
        }

        // 3c-2. Teleport Dialog
        if self.teleport_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.teleport_dialog_rect;
                if r.width > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.teleport_dialog_open = false;
                        self.teleport_target = None;
                    } else if row == r.y + 1 + r.height.saturating_sub(2) - 1 {
                        let rects = dialog_button_rects(r, row, &TELEPORT_BUTTONS);
                        if let Some(rect) = rects.first()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            let target_room = self.teleport_input.clone();
                            self.submit_teleport(&target_room);
                        }
                        if let Some(rect) = rects.last()
                            && col >= rect.x
                            && col < rect.x + rect.width
                        {
                            self.teleport_dialog_open = false;
                            self.teleport_target = None;
                        }
                    }
                }
            }
            return;
        }

        // 3c-2. Cancel Shutdown dialog mouse handling
        if self.cancel_shutdown_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.cancel_shutdown_dialog_rect;
                if r.width > 0 && r.height > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.cancel_shutdown_dialog_open = false;
                    } else if row == r.y + 1 + r.height.saturating_sub(2).saturating_sub(1) {
                        let rects = dialog_button_rects(r, row, &CANCEL_SHUTDOWN_BUTTONS);
                        if let Some(confirm) = rects.first()
                            && col >= confirm.x
                            && col < confirm.x + confirm.width
                        {
                            self.submit_cancel_shutdown();
                        }
                        if let Some(cancel) = rects.last()
                            && col >= cancel.x
                            && col < cancel.x + cancel.width
                        {
                            self.cancel_shutdown_dialog_open = false;
                        }
                    }
                }
            }
            return;
        }

        // 3c-3. Staging Commit dialog mouse handling
        if self.staging_state.commit_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.staging_state.commit_dialog_rect;
                if r.width > 0 && r.height > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.staging_state.commit_dialog_open = false;
                    } else {
                        let inner_y = r.y + 1;
                        let is_restart = self.staging_state.classification.as_deref()
                            == Some("restart_required");
                        let btn_row = inner_y + r.height.saturating_sub(2).saturating_sub(1);
                        if is_restart && row == inner_y + 2 {
                            self.staging_state.commit_auto_restart =
                                !self.staging_state.commit_auto_restart;
                        } else if row == btn_row {
                            let rects = dialog_button_rects(r, row, &STAGING_COMMIT_BUTTONS);
                            if let Some(confirm) = rects.first()
                                && col >= confirm.x
                                && col < confirm.x + confirm.width
                            {
                                self.submit_staging_commit();
                            }
                            if let Some(cancel) = rects.last()
                                && col >= cancel.x
                                && col < cancel.x + cancel.width
                            {
                                self.staging_state.commit_dialog_open = false;
                            }
                        }
                    }
                }
            }
            return;
        }

        // 3c-4. Staging Discard dialog mouse handling
        if self.staging_state.discard_dialog_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.staging_state.discard_dialog_rect;
                if r.width > 0 && r.height > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.staging_state.discard_dialog_open = false;
                    } else if row == r.y + 1 + r.height.saturating_sub(2).saturating_sub(1) {
                        let rects = dialog_button_rects(r, row, &STAGING_DISCARD_BUTTONS);
                        if let Some(confirm) = rects.first()
                            && col >= confirm.x
                            && col < confirm.x + confirm.width
                        {
                            self.submit_staging_discard();
                        }
                        if let Some(cancel) = rects.last()
                            && col >= cancel.x
                            && col < cancel.x + cancel.width
                        {
                            self.staging_state.discard_dialog_open = false;
                        }
                    }
                }
            }
            return;
        }

        // 3d. Character Inspector Drawer
        if self.character_inspector.is_open {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                let r = self.character_inspector.drawer_rect;
                if r.width > 0 {
                    if col < r.x || col >= r.x + r.width || row < r.y || row >= r.y + r.height {
                        self.close_character_inspector();
                        return;
                    }

                    for &(btn_id, rect) in &self.character_inspector.button_rects {
                        if col >= rect.x
                            && col < rect.x + rect.width
                            && row >= rect.y
                            && row < rect.y + rect.height
                        {
                            match btn_id {
                                "heal" => self.submit_heal(),
                                "revive" => self.submit_revive(),
                                "advance" => {
                                    self.character_inspector.advance_dialog_open = true;
                                    self.character_inspector.advance_input = "50".into();
                                    self.character_inspector.advance_cursor = 2;
                                }
                                "force_cmd" => {
                                    self.character_inspector.force_cmd_dialog_open = true;
                                    self.character_inspector.force_cmd_input.clear();
                                    self.character_inspector.force_cmd_cursor = 0;
                                }
                                "teleport" => {
                                    if let Some(p) = self.character_inspector.player.clone() {
                                        self.open_teleport_dialog(&p);
                                    }
                                }
                                "kick" => {
                                    if let Some(p) = self.character_inspector.player.as_ref() {
                                        let name = p.name.clone();
                                        self.open_kick_dialog(name);
                                    }
                                }
                                "close" => self.close_character_inspector(),
                                _ => {}
                            }
                            return;
                        }
                    }
                }
            }
            return;
        }

        // 4. Main Dashboard Panes
        let in_rect = |r: Rect| {
            r.width > 0
                && r.height > 0
                && col >= r.x
                && col < r.x + r.width
                && row >= r.y
                && row < r.y + r.height
        };

        match mouse.kind {
            MouseEventKind::ScrollUp
                if self.view_mode == DashboardView::FullLog || in_rect(self.logs_rect) =>
            {
                self.scroll_log_up(3);
                return;
            }
            MouseEventKind::ScrollDown
                if self.view_mode == DashboardView::FullLog || in_rect(self.logs_rect) =>
            {
                self.scroll_log_down(3);
                return;
            }
            MouseEventKind::ScrollUp
                if self.view_mode == DashboardView::Dashboard && in_rect(self.players_rect) =>
            {
                if self.right_pane_tab == RightPaneTab::Players {
                    let count = self.visible_players().len();
                    if count > 0 {
                        let cur = self.table_state.selected().unwrap_or(0);
                        self.table_state.select(Some(cur.saturating_sub(1)));
                    }
                } else if self.right_pane_tab == RightPaneTab::WorldAreas {
                    let cur = self.area_table_state.selected().unwrap_or(0);
                    self.area_table_state.select(Some(cur.saturating_sub(1)));
                }
                return;
            }
            MouseEventKind::ScrollDown
                if self.view_mode == DashboardView::Dashboard && in_rect(self.players_rect) =>
            {
                if self.right_pane_tab == RightPaneTab::Players {
                    let count = self.visible_players().len();
                    if count > 0 {
                        let cur = self.table_state.selected().unwrap_or(0);
                        self.table_state.select(Some((cur + 1).min(count - 1)));
                    }
                } else if self.right_pane_tab == RightPaneTab::WorldAreas {
                    let count = self
                        .telemetry
                        .as_ref()
                        .map(|t| t.area_stats.len())
                        .unwrap_or(0);
                    if count > 0 {
                        let cur = self.area_table_state.selected().unwrap_or(0);
                        self.area_table_state.select(Some((cur + 1).min(count - 1)));
                    }
                }
                return;
            }
            MouseEventKind::Down(MouseButton::Right)
                if self.view_mode == DashboardView::Dashboard && in_rect(self.players_rect) =>
            {
                self.focused_pane = DashboardPane::Players;
                if self.right_pane_tab == RightPaneTab::Players {
                    let min_data_row = self.players_rect.y + 3;
                    let max_data_row =
                        self.players_rect.y + self.players_rect.height.saturating_sub(1);
                    if row >= min_data_row && row < max_data_row {
                        let sel_idx = (row - min_data_row) as usize + self.table_state.offset();
                        let vis: Vec<OnlinePlayerInfo> =
                            self.visible_players().into_iter().cloned().collect();
                        if let Some(player) = vis.get(sel_idx) {
                            self.table_state.select(Some(sel_idx));
                            self.context_menu =
                                Some(Self::build_player_action_menu(player, col, row));
                        }
                    }
                }
                return;
            }
            _ => {}
        }

        if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
            if self.command_bar.active && !in_rect(self.command_bar.rect) {
                self.command_bar.active = false;
            }
            if self.player_filter.active && !in_rect(self.players_rect) {
                self.player_filter.active = false;
            }
            if self.log_stream.filter_text.active
                && self.view_mode != DashboardView::FullLog
                && !in_rect(self.logs_rect)
            {
                self.log_stream.filter_text.active = false;
            }
            if self.view_mode == DashboardView::FullLog || in_rect(self.logs_rect) {
                for &(tab, rect) in &self.log_stream.tab_rects {
                    if col >= rect.x
                        && col < rect.x + rect.width
                        && row >= rect.y
                        && row < rect.y + rect.height
                    {
                        self.log_stream.filter_tab = tab;
                        self.log_stream.scroll_offset = 0;
                        if self.view_mode != DashboardView::FullLog {
                            self.focused_pane = DashboardPane::Logs;
                        }
                        return;
                    }
                }
                let p_rect = self.log_stream.pause_chip_rect;
                if p_rect.width > 0
                    && col >= p_rect.x
                    && col < p_rect.x + p_rect.width
                    && row >= p_rect.y
                    && row < p_rect.y + p_rect.height
                {
                    self.log_stream.paused = !self.log_stream.paused;
                    self.log_stream.manual_paused = self.log_stream.paused;
                    self.log_scroll_paused = self.log_stream.paused;
                    if self.view_mode != DashboardView::FullLog {
                        self.focused_pane = DashboardPane::Logs;
                    }
                    return;
                }
                let f_rect = self.log_stream.filter_chip_rect;
                if f_rect.width > 0
                    && col >= f_rect.x
                    && col < f_rect.x + f_rect.width
                    && row >= f_rect.y
                    && row < f_rect.y + f_rect.height
                {
                    self.log_stream.filter_text.active = !self.log_stream.filter_text.active;
                    if self.log_stream.filter_text.active {
                        self.log_stream.filter_text.cursor =
                            self.log_stream.filter_text.query.len();
                    }
                    if self.view_mode != DashboardView::FullLog {
                        self.focused_pane = DashboardPane::Logs;
                    }
                    return;
                }
            }

            if self.view_mode == DashboardView::Dashboard {
                if in_rect(self.shutdown_cancel_btn_rect) {
                    self.cancel_shutdown_dialog_open = true;
                    return;
                }
                if in_rect(self.staging_review_btn_rect) {
                    self.focused_pane = DashboardPane::Players;
                    self.right_pane_tab = RightPaneTab::Staging;
                    self.fetch_staging_status();
                    return;
                }
                if in_rect(self.sparkline_rect) {
                    self.sparkline_metric = self.sparkline_metric.next();
                    return;
                }
                if in_rect(self.offline_connect_btn_rect) {
                    let host = self.connect_dialog.host.clone();
                    let port = self.connect_dialog.port.parse().unwrap_or(8080);
                    let tls = self.connect_dialog.tls;
                    let api_key = self.connect_dialog.api_key.clone();
                    self.open_connect_dialog(&host, port, tls, Some(&api_key));
                    return;
                }
                if in_rect(self.players_rect) {
                    self.focused_pane = DashboardPane::Players;
                    for &(tab, rect) in &self.right_tab_rects {
                        if col >= rect.x
                            && col < rect.x + rect.width
                            && row >= rect.y
                            && row < rect.y + rect.height
                        {
                            self.right_pane_tab = tab;
                            if tab == RightPaneTab::Staging {
                                self.fetch_staging_status();
                            }
                            return;
                        }
                    }
                    if self.right_pane_tab == RightPaneTab::Staging {
                        let clicked_btn = self
                            .staging_state
                            .btn_rects
                            .iter()
                            .find(|(_, r)| {
                                col >= r.x
                                    && col < r.x + r.width
                                    && row >= r.y
                                    && row < r.y + r.height
                            })
                            .map(|(id, _)| *id);
                        if let Some(btn_id) = clicked_btn {
                            match btn_id {
                                "refresh" => self.fetch_staging_status(),
                                "commit" => self.staging_state.commit_dialog_open = true,
                                "discard" => self.staging_state.discard_dialog_open = true,
                                _ => {}
                            }
                        }
                    } else if self.right_pane_tab == RightPaneTab::Players {
                        let header_row = self.players_rect.y + 2;
                        let min_data_row = self.players_rect.y + 3;
                        let max_data_row =
                            self.players_rect.y + self.players_rect.height.saturating_sub(1);
                        if row == header_row {
                            let header_inner = Rect::new(
                                self.players_rect.x + 1,
                                header_row,
                                self.players_rect.width.saturating_sub(2),
                                1,
                            );
                            let col_areas =
                                Layout::horizontal(super::render::PLAYER_TABLE_CONSTRAINTS)
                                    .split(header_inner);
                            for (col_idx, r) in col_areas.iter().enumerate() {
                                if col >= r.x && col < r.x + r.width {
                                    self.handle_player_header_click(col_idx);
                                    break;
                                }
                            }
                        } else if row >= min_data_row && row < max_data_row {
                            let rel_y = row - min_data_row;
                            let sel_idx = rel_y as usize + self.table_state.offset();
                            let vis: Vec<OnlinePlayerInfo> =
                                self.visible_players().into_iter().cloned().collect();
                            if let Some(player) = vis.get(sel_idx) {
                                self.table_state.select(Some(sel_idx));
                                self.context_menu =
                                    Some(Self::build_player_action_menu(player, col, row));
                            }
                        }
                    }
                } else if in_rect(self.logs_rect) {
                    self.focused_pane = DashboardPane::Logs;
                } else if in_rect(self.header_rect) {
                    let host = self.connect_dialog.host.clone();
                    let port = self.connect_dialog.port.parse().unwrap_or(8080);
                    let tls = self.connect_dialog.tls;
                    let api_key = self.connect_dialog.api_key.clone();
                    self.open_connect_dialog(&host, port, tls, Some(&api_key));
                }
            }
        }
    }
}
