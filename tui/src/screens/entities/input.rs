use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::super::{
    Screen, ScreenAction, entity_inspector::EntityInspectorScreen, has_action_modifier,
};
use super::crud::{
    clean_remote_path, construct_fallback_path, find_room_area, normalize_category,
    remove_from_registry,
};
use super::*;
use crate::components::{CommandAction, ContextMenu, ContextMenuAction};
use oxide_core::format::preview;

fn is_folder_category(cat: &str) -> bool {
    matches!(cat, "areas_folder" | "rooms_folder" | "subareas_folder")
}

impl EntitiesScreen {
    pub(super) fn handle_search_key(&mut self, key: KeyEvent) {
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

    pub(super) fn handle_tree_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                self.tree.select_prev();
                if self.selected_collection_target().is_some() {
                    self.show_collection = true;
                }
            }
            KeyCode::Down => {
                self.tree.select_next();
                if self.selected_collection_target().is_some() {
                    self.show_collection = true;
                }
            }
            KeyCode::Enter => {
                if let Some(data) = self.tree.selected_data() {
                    if !data.id.is_empty() && !is_folder_category(&data.category) {
                        self.open_detail(data.category.clone(), data.id.clone());
                    } else if let Some(idx) = self.tree.selected
                        && let Some((_, node)) = self.tree.flatten().get(idx)
                        && !node.is_leaf()
                    {
                        self.tree.toggle_selected();
                        if !self.has_active_search() {
                            self.sync_expanded_keys_from_tree();
                        }
                        if self.selected_collection_target().is_some() {
                            self.show_collection = true;
                        }
                    } else if self.selected_collection_target().is_some() {
                        self.show_collection = true;
                        self.focus = Focus::Detail;
                    }
                }
            }
            KeyCode::Right => {
                if let Some(idx) = self.tree.selected
                    && let Some((_, node)) = self.tree.flatten().get(idx)
                    && !node.is_leaf()
                    && node.collapsed
                {
                    self.tree.toggle_selected();
                    if !self.has_active_search() {
                        self.sync_expanded_keys_from_tree();
                    }
                }
            }
            KeyCode::Left => {
                if let Some(idx) = self.tree.selected
                    && let Some((_, node)) = self.tree.flatten().get(idx)
                    && !node.is_leaf()
                    && !node.collapsed
                {
                    self.tree.toggle_selected();
                    if !self.has_active_search() {
                        self.sync_expanded_keys_from_tree();
                    }
                }
            }
            KeyCode::Char('n') if key.modifiers == KeyModifiers::CONTROL => {
                self.create_new_from_selection();
            }
            KeyCode::Char('/') if !has_action_modifier(&key) => {
                self.search_focus = true;
                self.search = Some(String::new());
                self.rebuild_tree();
            }
            _ => {}
        }
    }

    pub(super) fn handle_detail_key(&mut self, key: KeyEvent) {
        let mut deleted_data = None;
        let mut preview_req = false;
        let mut save_req = false;
        if let Some(ref mut detail) = self.detail {
            detail.handle_key(key);
            preview_req = detail.take_preview_request();
            save_req = detail.take_save_request();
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
        if preview_req {
            self.trigger_detail_preview();
        }
        if save_req {
            let _ = self.handle_command_action_inner(&CommandAction::SaveEntity);
        }
    }

    fn target_entity_for_look(&self, expected_category: &str) -> Option<String> {
        if let Some(ref d) = self.detail
            && !self.show_collection
            && d.category == expected_category
        {
            return Some(d.template_id.clone());
        }
        self.tree
            .selected_data()
            .filter(|d| d.category == expected_category && !d.id.is_empty())
            .map(|d| d.id.clone())
    }

    fn trigger_detail_preview(&mut self) {
        let cat = match self.detail.as_ref() {
            Some(d) => d.category.clone(),
            None => return,
        };
        let cmd = match cat.as_str() {
            "rooms" => CommandAction::LookRoom,
            "mobs" => CommandAction::LookMobDetail,
            "items" => CommandAction::LookItem,
            _ => return,
        };
        let _ = self.handle_command_action_inner(&cmd);
    }

    fn create_new_from_selection(&mut self) {
        let Some(info) = self.tree.selected_data().cloned() else {
            return;
        };
        if info.id.is_empty() {
            let cat = if info.category.is_empty() {
                "items"
            } else {
                &info.category
            };
            self.create_new_entity(cat, None);
        } else if info.category == "subareas_folder" {
            self.create_new_entity("areas", None);
        } else if info.category == "areas"
            || info.category == "areas_folder"
            || info.category == "rooms_folder"
            || info.category == "rooms"
        {
            let area_id = if matches!(
                info.category.as_str(),
                "areas" | "areas_folder" | "rooms_folder"
            ) {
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

    fn dispatch_context_action(&mut self, action: &str) {
        match action {
            "open" => {
                if let Some(data) = self.tree.selected_data().cloned()
                    && !data.id.is_empty()
                    && !is_folder_category(&data.category)
                {
                    self.open_detail(data.category, data.id);
                }
            }
            "duplicate" => {
                let _ = self.handle_command_action_inner(&CommandAction::DuplicateEntity);
            }
            "new" => {
                self.create_new_from_selection();
            }
            "delete" => {
                let _ = self.handle_command_action_inner(&CommandAction::DeleteEntity);
            }
            _ => {}
        }
    }

    pub(super) fn handle_tree_mouse(&mut self, mouse: MouseEvent, area: Rect, _tree_width: u16) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.tree.scroll_up(),
            MouseEventKind::ScrollDown => self.tree.scroll_down(),
            MouseEventKind::Down(MouseButton::Left) => {
                let row_in_tree = mouse.row.saturating_sub(area.y) as usize;
                let idx = row_in_tree.saturating_add(self.tree.scroll.offset);
                if idx < self.tree.flatten().len() {
                    if let Some((t, last_idx)) = self.last_click
                        && last_idx == idx
                        && t.elapsed() < Duration::from_millis(400)
                    {
                        self.last_click = None;
                        self.tree.selected = Some(idx);
                        self.tree.toggle_selected();
                        if !self.has_active_search() {
                            self.sync_expanded_keys_from_tree();
                        }
                        return;
                    }
                    self.last_click = Some((Instant::now(), idx));
                    self.tree.selected = Some(idx);
                    if let Some(data) = self.tree.selected_data() {
                        if !data.id.is_empty() && !is_folder_category(&data.category) {
                            self.open_detail(data.category.clone(), data.id.clone());
                        } else if self.selected_collection_target().is_some() {
                            self.show_collection = true;
                        }
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let row_in_tree = mouse.row.saturating_sub(area.y) as usize;
                let idx = row_in_tree.saturating_add(self.tree.scroll.offset);
                if idx < self.tree.flatten().len() {
                    self.tree.selected = Some(idx);
                    if let Some(data) = self.tree.selected_data() {
                        let mut items = Vec::new();
                        if !data.id.is_empty() && !is_folder_category(&data.category) {
                            items.push(("Open / Edit".to_string(), "open".to_string()));
                            if !crate::screens::entity_inspector::is_raw_content_category(
                                &data.category,
                            ) {
                                items.push(("Duplicate".to_string(), "duplicate".to_string()));
                                items.push(("New Entity".to_string(), "new".to_string()));
                                items.push(("Delete".to_string(), "delete".to_string()));
                            }
                        } else if is_folder_category(&data.category)
                            || (!data.category.is_empty()
                                && !crate::screens::entity_inspector::is_raw_content_category(
                                    &data.category,
                                ))
                        {
                            items.push(("New Entity".to_string(), "new".to_string()));
                        }
                        if !items.is_empty() {
                            self.context_menu =
                                Some(ContextMenu::new(items, mouse.column, mouse.row));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_key_inner(&mut self, key: KeyEvent) -> bool {
        if self.search_focus {
            self.handle_search_key(key);
            return true;
        }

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

        // A modal dialog in the detail pane captures all keys.
        if self
            .detail
            .as_ref()
            .is_some_and(|d| d.modal_overlay_active())
        {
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
            return true;
        }

        // Capture-all modal overlays: only overlay-dismiss keys pass through so
        // nothing bleeds through to the tree/detail beneath the help or preview.
        if self.show_help || self.preview.is_some() {
            match key.code {
                KeyCode::Char('?') if self.show_help && !has_action_modifier(&key) => {
                    self.show_help = false;
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.preview = None;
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

        // Strict Edit contract: when Detail has an active editor (inline text,
        // multiline, dropdown, Raw TOML), forward typing/editing keys directly to
        // Detail so bare `?` and `Tab` do not hijack editor input.
        if self.focus == Focus::Detail
            && !self.show_collection
            && self.detail.as_ref().is_some_and(|d| d.is_editing())
        {
            if matches!(key.code, KeyCode::BackTab)
                && self.detail.as_ref().is_some_and(|d| {
                    d.view_mode == crate::screens::entity_inspector::raw_editor::ViewMode::RawToml
                        && !d.is_modal_edit()
                })
            {
                self.sync_detail_changes();
                self.focus = Focus::Tree;
                return true;
            }
            self.handle_detail_key(key);
            return true;
        }

        if key.code == KeyCode::Char('?') && !has_action_modifier(&key) {
            self.show_help = !self.show_help;
            return true;
        }

        if key.code == KeyCode::Esc {
            if let Some(ref mut detail) = self.detail
                && !self.show_collection
                && detail.is_editing()
            {
                detail.handle_key(key);
                return true;
            }
            // Non-destructive Esc: focus returns to sidebar without closing or discarding detail.
            if self.focus == Focus::Detail {
                self.sync_detail_changes();
                self.focus = Focus::Tree;
                return true;
            }
            if self.focus == Focus::Tree && self.search.is_some() {
                self.search = None;
                self.rebuild_tree();
                return true;
            }
            return true;
        }

        if key.modifiers == KeyModifiers::CONTROL {
            match key.code {
                KeyCode::Char('o') | KeyCode::Char('O') => {
                    self.expand_all_tree();
                    return true;
                }
                KeyCode::Char('w') | KeyCode::Char('W') => {
                    self.collapse_all_tree();
                    return true;
                }
                _ => {}
            }
        }

        match (key.code, key.modifiers) {
            (KeyCode::BackTab, _) | (KeyCode::Tab, KeyModifiers::SHIFT) => match self.focus {
                Focus::Detail => {
                    self.focus = Focus::Tree;
                    return true;
                }
                Focus::Tree => {
                    let can_focus_collection = self.show_collection
                        && self
                            .selected_collection_target()
                            .is_some_and(|t| self.collection_has_unsaved(&t));
                    if can_focus_collection || (!self.show_collection && self.detail.is_some()) {
                        self.focus = Focus::Detail;
                        return true;
                    }
                }
            },
            (KeyCode::Tab, _) => match self.focus {
                Focus::Tree => {
                    let can_focus_collection = self.show_collection
                        && self
                            .selected_collection_target()
                            .is_some_and(|t| self.collection_has_unsaved(&t));
                    if can_focus_collection || (!self.show_collection && self.detail.is_some()) {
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
            Focus::Detail => {
                if (self.show_collection || self.detail.is_none())
                    && let Some(target) = self.selected_collection_target()
                {
                    self.handle_collection_key(key, &target);
                } else {
                    self.handle_detail_key(key);
                }
            }
        }
        true
    }

    pub(super) fn handle_mouse_inner(&mut self, mouse: MouseEvent, area: Rect) {
        if area.width < 2 {
            return;
        }

        if self.show_help || self.preview.is_some() {
            let close_clicked = self.overlay_modal.handle_mouse_click(mouse) == Some(0);
            let outside_clicked = matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
                && !self.overlay_modal.contains(mouse.column, mouse.row);
            if close_clicked || outside_clicked {
                self.show_help = false;
                self.preview = None;
            }
            return;
        }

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

        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.search_focus = false;
        }

        // A modal dialog or floating popup in the detail pane captures all mouse input
        // over the full screen viewport so clicks never bleed into sidebar controls.
        if self
            .detail
            .as_ref()
            .is_some_and(|d| d.modal_overlay_active())
        {
            let mut deleted_data = None;
            if let Some(ref mut detail) = self.detail {
                self.focus = Focus::Detail;
                detail.handle_mouse_overlay(mouse, area);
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
            return;
        }

        let tree_width = self.tree_width_pct(area.width);
        let hit_rect = |ro: Option<Rect>| {
            ro.is_some_and(|r| {
                mouse.column >= r.x
                    && mouse.column < r.x + r.width
                    && mouse.row >= r.y
                    && mouse.row < r.y + r.height
            })
        };

        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            if hit_rect(self.sidebar_new_rect) {
                self.create_new_from_selection();
                return;
            }
            if hit_rect(self.sidebar_search_rect) {
                self.search_focus = true;
                if self.search.is_none() {
                    self.search = Some(String::new());
                }
                return;
            }
            if self.is_online() && hit_rect(self.sidebar_sync_rect) {
                self.sync_state = RemoteSyncState::Syncing;
                self.pending_action = crate::screens::ScreenAction::RpcCall {
                    method: "content.list".to_string(),
                    params: serde_json::json!({ "include_content": true }),
                    description: "fetch remote content catalog".to_string(),
                };
                return;
            }
        }

        let show_footer = area.height >= 9;
        let footer_h = if show_footer { 2u16 } else { 0u16 };
        let tree_area = Rect::new(
            area.x,
            area.y + 3,
            tree_width,
            area.height.saturating_sub(3 + footer_h),
        );

        if mouse.column >= tree_area.x
            && mouse.column < tree_area.x + tree_area.width
            && mouse.row >= tree_area.y
            && mouse.row < tree_area.y + tree_area.height
        {
            if matches!(mouse.kind, MouseEventKind::Down(_)) {
                if let Some(ref mut detail) = self.detail {
                    detail.commit_inline_and_blur_filter();
                }
                self.sync_detail_changes();
                self.focus = Focus::Tree;
            }
            self.handle_tree_mouse(mouse, tree_area, tree_width);
        } else if mouse.column >= area.x + tree_width {
            if matches!(mouse.kind, MouseEventKind::Down(_)) {
                self.focus = Focus::Detail;
            }
            let detail_x = area.x + tree_width + 1;
            let detail_area = Rect::new(
                detail_x,
                area.y,
                area.width.saturating_sub(tree_width + 1),
                area.height.saturating_sub(1),
            );
            let collection_target = self.selected_collection_target();
            if (self.show_collection || self.detail.is_none())
                && let Some(ref target) = collection_target
            {
                self.handle_collection_mouse(mouse, target);
                return;
            }
            let mut deleted_data = None;
            let mut preview_req = false;
            let mut save_req = false;
            if let Some(ref mut detail) = self.detail {
                detail.handle_mouse(mouse, detail_area);
                preview_req = detail.take_preview_request();
                save_req = detail.take_save_request();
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
            if preview_req {
                self.trigger_detail_preview();
            }
            if save_req {
                let _ = self.handle_command_action_inner(&CommandAction::SaveEntity);
            }
        }
    }

    pub(super) fn handle_command_action_inner(
        &mut self,
        action: &CommandAction,
    ) -> Result<bool, String> {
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
                self.pending_action = ScreenAction::LoadScript(path);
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
                    self.sync_detail_changes();
                    self.rebuild_tree();
                    Ok(true)
                } else if let Some(data) = self.tree.selected_data() {
                    if !data.id.is_empty() {
                        self.open_detail(data.category.clone(), data.id.clone());
                        if let Some(ref mut detail) = self.detail {
                            detail.duplicate_entity();
                            self.sync_detail_changes();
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
                                if matches!(
                                    c.category.as_str(),
                                    "areas" | "areas_folder" | "rooms_folder"
                                ) =>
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
                if let Some(ref mut detail) = self.detail
                    && detail.is_editing()
                {
                    detail.commit_edit();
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
                    if let Some(raw) = self.raw_content_override(&cat) {
                        inspector.set_raw_content(&raw);
                    }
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
                    if (!self.file_map.contains_key(&cat)
                        || !self.file_map[&cat].contains_key(&lookup_key))
                        && let Ok(path) = inspector.resolve_save_path()
                    {
                        self.file_map
                            .entry(cat.clone())
                            .or_default()
                            .insert(lookup_key, path);
                    }
                    self.unsaved.remove(&(cat.clone(), id));
                    self.unsaved_raw_files.remove(&cat);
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
                    detail.validate_toml(&toml_str)?;
                    let new_id = detail.get_internal_id().unwrap_or_else(|| old_id.clone());
                    let area_id: String = if cat == "rooms" {
                        find_room_area(&self.registry, &old_id)
                            .or_else(|| find_room_area(&self.working_registry, &old_id))
                            .unwrap_or("")
                            .to_string()
                    } else {
                        String::new()
                    };
                    let old_lookup = if cat == "rooms" {
                        format!("{area_id}:{old_id}")
                    } else {
                        old_id.clone()
                    };
                    let old_raw_path = if let Some(path) =
                        self.file_map.get(&cat).and_then(|m| m.get(&old_lookup))
                    {
                        path.to_string_lossy().to_string()
                    } else if let Ok(path) = detail.resolve_save_path() {
                        path.to_string_lossy().to_string()
                    } else {
                        construct_fallback_path(&cat, &old_id, &area_id)
                    };
                    let old_rel_path = clean_remote_path(&old_raw_path, &self.content_path);
                    let new_rel_path = if old_id != new_id {
                        clean_remote_path(
                            &construct_fallback_path(&cat, &new_id, &area_id),
                            &self.content_path,
                        )
                    } else {
                        old_rel_path.clone()
                    };

                    detail.apply_changes(&mut self.working_registry);
                    if crate::screens::entity_inspector::is_raw_content_category(&cat) {
                        self.remote_raw_files.insert(cat.clone(), toml_str.clone());
                        self.unsaved_raw_files.remove(&cat);
                    }
                    if old_id != new_id {
                        remove_from_registry(&mut self.working_registry, &cat, &old_id);
                        remove_from_registry(&mut self.registry, &cat, &old_id);
                        self.unsaved.remove(&(cat.clone(), old_id.clone()));
                        self.draft_data.remove(&(cat.clone(), old_id.clone()));
                        self.drafts_dirty = true;
                        let new_lookup = if cat == "rooms" {
                            format!("{area_id}:{new_id}")
                        } else {
                            new_id.clone()
                        };
                        if let Some(m) = self.file_map.get_mut(&cat) {
                            m.remove(&old_lookup);
                            m.insert(new_lookup, std::path::PathBuf::from(&new_rel_path));
                        }
                    }

                    let write_call = crate::screens::ScreenAction::RpcCall {
                        method: "content.write".to_string(),
                        params: serde_json::json!({
                            "path": new_rel_path,
                            "content": toml_str,
                        }),
                        description: format!(
                            "save remote entity {}",
                            crate::content::display_ref(&cat, &new_id)
                        ),
                    };

                    if old_id != new_id && !is_draft && old_rel_path != new_rel_path {
                        let delete_call = crate::screens::ScreenAction::RpcCall {
                            method: "content.delete".to_string(),
                            params: serde_json::json!({ "path": old_rel_path, "confirm": true }),
                            description: format!(
                                "delete remote entity {}",
                                crate::content::display_ref(&cat, &old_id)
                            ),
                        };
                        self.pending_action =
                            crate::screens::ScreenAction::RpcBatch(vec![write_call, delete_call]);
                    } else {
                        self.pending_action = write_call;
                    }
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
                    if let Ok(new_path) = detail.resolve_save_path()
                        && let Some(cat_map) = self.file_map.get_mut(&cat)
                    {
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

                if is_draft {
                    let d = self.detail.as_mut().ok_or("No entity selected")?;
                    d.is_draft = false;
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
                    if let Ok(path) = d.resolve_save_path() {
                        self.file_map
                            .entry(cat.clone())
                            .or_default()
                            .insert(lookup_key, path);
                    }
                }
                self.unsaved.remove(&(cat.clone(), new_id));
                self.unsaved_raw_files.remove(&cat);
                self.rebuild_tree();
                Ok(true)
            }
            CommandAction::EditEntity => {
                if let Some(data) = self.tree.selected_data().cloned()
                    && !data.id.is_empty()
                {
                    self.open_detail(data.category.clone(), data.id.clone());
                }
                Ok(true)
            }
            CommandAction::DeleteEntity => {
                let data = match self.tree.selected_data().cloned() {
                    Some(d) if !d.id.is_empty() => d,
                    _ => return Ok(false),
                };
                if crate::screens::entity_inspector::is_raw_content_category(&data.category) {
                    return Err(format!(
                        "Cannot delete shared config asset '{}'",
                        data.category
                    ));
                }
                if self
                    .detail
                    .as_ref()
                    .is_none_or(|d| d.category != data.category || d.template_id != data.id)
                {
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
                let Some(room_id) = self.target_entity_for_look("rooms") else {
                    return Ok(false);
                };
                let room = match self
                    .working_registry
                    .areas
                    .iter()
                    .find_map(|(_, a)| a.rooms.get(&room_id))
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
                let Some(mob_id) = self.target_entity_for_look("mobs") else {
                    return Ok(false);
                };
                let mob = match self.working_registry.mobs.get(&mob_id) {
                    Some(m) => m,
                    None => return Ok(false),
                };
                let rt = preview::mob_room_appearance(&mob.name);
                self.show_preview(format!("Room Look: {}", mob.name), rt);
                Ok(true)
            }
            CommandAction::LookMobDetail => {
                let Some(mob_id) = self.target_entity_for_look("mobs") else {
                    return Ok(false);
                };
                let mob = match self.working_registry.mobs.get(&mob_id) {
                    Some(m) => m,
                    None => return Ok(false),
                };
                let rt = preview::mob_look_template(mob);
                self.show_preview(format!("Look at: {}", mob.name), rt);
                Ok(true)
            }
            CommandAction::LookItem => {
                let Some(item_id) = self.target_entity_for_look("items") else {
                    return Ok(false);
                };
                let item = match self.working_registry.items.get(&item_id) {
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
                self.expand_all_tree();
                Ok(true)
            }
            CommandAction::CollapseAll => {
                self.collapse_all_tree();
                Ok(true)
            }
            CommandAction::ToggleSearch => {
                self.search_focus = true;
                self.search.get_or_insert_with(String::new);
                Ok(true)
            }
            CommandAction::SaveAllEntities => {
                if let Some(ref mut detail) = self.detail
                    && detail.is_editing()
                {
                    detail.commit_edit();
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
                        let mut inspector = EntityInspectorScreen::new(
                            self.working_registry.clone(),
                            cat.clone(),
                            id.clone(),
                            self.file_map.clone(),
                            Some(self.content_path.clone()),
                            is_draft,
                        );
                        if let Some(raw) = self.raw_content_override(cat) {
                            inspector.set_raw_content(&raw);
                        }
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
                    if let Some(raw) = self.raw_content_override(cat) {
                        inspector.set_raw_content(&raw);
                    }
                    let result = inspector.save_to_disk();
                    match result {
                        Ok(()) => {
                            inspector.apply_changes(&mut self.working_registry);
                            inspector.apply_changes(&mut self.registry);
                            if crate::screens::entity_inspector::is_raw_content_category(cat) {
                                self.unsaved_raw_files.remove(cat);
                            }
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
                            if (!self.file_map.contains_key(cat)
                                || !self.file_map[cat].contains_key(&lookup_key))
                                && let Ok(path) = inspector.resolve_save_path()
                            {
                                self.file_map
                                    .entry(cat.clone())
                                    .or_default()
                                    .insert(lookup_key, path);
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
                        detail.mark_clean();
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
}
