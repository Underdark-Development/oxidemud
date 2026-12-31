use oxide_core::templates::TemplateRegistry;
use oxide_core::templates::{
    AffixDef, AppearanceBounds, AreaTemplate, ClassAttributeMods, ClassTemplate, DeityPolicy,
    HealthBounds, ItemTemplate, LootTable, MobTemplate, PassiveDef, QuestDef, QuestRewards,
    RaceAttributes, RaceTemplate, RoomContent, RoomTemplate, SetDef, StanceDef, WalletAmount,
};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::super::entity_inspector::EntityInspectorScreen;
use super::*;
use crate::content::{self};

impl EntitiesScreen {
    pub(super) fn is_online(&self) -> bool {
        matches!(
            self.sync_state,
            RemoteSyncState::Syncing
                | RemoteSyncState::Synced { .. }
                | RemoteSyncState::Disconnected { .. }
                | RemoteSyncState::Error(_)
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
                if *count == 0 {
                    self.sync_state = RemoteSyncState::Syncing;
                } else {
                    self.sync_state = RemoteSyncState::Synced { count: *count };
                }
            }
            (RemoteSyncState::Error(_), true) => {
                self.sync_state = RemoteSyncState::Syncing;
            }
            (RemoteSyncState::Error(_), false) => {
                self.sync_state = RemoteSyncState::Disconnected { count: 0 };
            }
            _ => {}
        }
    }

    pub fn set_sync_error(&mut self, err: String) {
        self.sync_state = RemoteSyncState::Error(err);
    }

    /// Inserts a draft and marks the sidecar dirty for persistence.
    pub(super) fn insert_draft(&mut self, cat: String, id: String, toml: String) {
        self.draft_data.insert((cat, id), toml);
        self.drafts_dirty = true;
    }

    /// Removes a draft and marks the sidecar dirty for persistence.
    pub(super) fn remove_draft(&mut self, cat: &str, id: &str) {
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
        self.drop_renamed_originals();
        self.draft_data = preserved_drafts;
        self.unsaved = preserved_unsaved;
        self.remote_raw_files.clear();
        self.remote_files = files
            .iter()
            .map(|(p, c)| (p.trim_start_matches("./").replace('\\', "/"), c.clone()))
            .collect();
        for (path, content) in &files {
            let norm = path.trim_start_matches("./").replace('\\', "/");
            match norm.as_str() {
                "rules.toml" => {
                    self.remote_raw_files
                        .insert("rules".to_string(), content.clone());
                }
                "socials.toml" => {
                    self.remote_raw_files
                        .insert("socials".to_string(), content.clone());
                }
                "weather.toml" => {
                    self.remote_raw_files
                        .insert("weather".to_string(), content.clone());
                }
                "reserved_names.toml" => {
                    self.remote_raw_files
                        .insert("reserved_names".to_string(), content.clone());
                }
                "motd.txt" => {
                    self.remote_raw_files
                        .insert("motd".to_string(), content.clone());
                }
                "banner.txt" => {
                    self.remote_raw_files
                        .insert("banner".to_string(), content.clone());
                }
                _ => {}
            }
        }
        self.unsaved_raw_files
            .retain(|cat, _| self.unsaved.contains(&(cat.clone(), cat.clone())));
        self.sync_state = RemoteSyncState::Synced { count };
        self.rebuild_tree();

        // 3. Maintain open detail inspector if present
        if let Some(detail) = self.detail.take() {
            let cat = detail.category;
            let id = detail.template_id;
            let was_dirty = detail.dirty;
            let prev_raw_text = (detail.view_mode
                == crate::screens::entity_inspector::ViewMode::RawToml
                && was_dirty)
                .then(|| detail.raw_editor.to_string_content());
            let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
            if entity_exists_in_registry(&self.working_registry, &cat, &id) {
                let mut new_detail = self.new_inspector(cat.clone(), id, is_draft);
                if let Some(raw) = self.raw_content_override(&cat) {
                    new_detail.set_raw_content(&raw);
                }
                self.apply_clean_baseline(&mut new_detail, was_dirty);
                if let Some(raw_text) = prev_raw_text {
                    new_detail.view_mode = crate::screens::entity_inspector::ViewMode::RawToml;
                    new_detail.raw_editor.set_content(&raw_text);
                    new_detail.validate_raw_editor();
                    new_detail.recompute_dirty();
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
            remove_from_registry(&mut self.registry, &cat, &id);
            self.detail = None;
            self.focus = Focus::Tree;
            self.rebuild_tree();
            return Ok(true);
        }

        let was_unsaved = self.unsaved.remove(&(cat.clone(), id.clone()));
        let was_raw_unsaved = self.unsaved_raw_files.remove(&cat).is_some();
        let was_dirty = self.detail.as_ref().map(|d| d.dirty).unwrap_or(false);

        if !was_unsaved && !was_raw_unsaved && !was_dirty {
            return Ok(false);
        }

        // Restore pristine version from self.registry into self.working_registry
        let id = match self.renames.remove(&(cat.clone(), id.clone())) {
            Some(original) => {
                remove_from_registry(
                    &mut self.working_registry,
                    &cat,
                    &scoped_id(&self.registry, &cat, &id, &id),
                );
                copy_entity_between_registries(
                    &self.registry,
                    &mut self.working_registry,
                    &cat,
                    &original,
                );
                if self.detail.take().is_some() {
                    self.open_detail(cat, original);
                }
                self.rebuild_tree();
                return Ok(true);
            }
            None => id,
        };
        copy_entity_between_registries(&self.registry, &mut self.working_registry, &cat, &id);

        if let Some(ref detail) = self.detail
            && detail.category == cat
            && detail.template_id == id
        {
            let mut new_detail = self.new_inspector(cat.clone(), id.clone(), false);
            if crate::screens::entity_inspector::is_raw_content_category(&cat) && self.is_online() {
                let baseline = self.remote_raw_files.get(&cat).cloned().unwrap_or_default();
                new_detail.set_raw_content(&baseline);
            }
            self.detail = Some(new_detail);
        }
        self.rebuild_tree();
        Ok(true)
    }

    /// Returns all room IDs currently buffered as unsaved edits or drafts.
    pub fn unsaved_room_ids(&self) -> std::collections::HashSet<String> {
        self.unsaved
            .iter()
            .chain(self.draft_data.keys())
            .filter(|(cat, _)| cat == "rooms")
            .map(|(_, id)| id.clone())
            .collect()
    }

    /// Stage room creations/modifications originating from Map View into the
    /// Entities unsaved buffer and draft store without writing to disk yet.
    pub fn stage_room_edits(&mut self, edits: Vec<crate::screens::StagedRoomEdit>) {
        self.sync_detail_changes();

        for edit in edits {
            if let Some(area) = self.working_registry.areas.get_mut(&edit.area_id) {
                area.rooms.insert(edit.room_id.clone(), edit.room.clone());
            } else {
                continue;
            }

            let key = ("rooms".to_string(), edit.room_id.clone());
            self.unsaved.insert(key.clone());

            if (edit.is_new || self.draft_data.contains_key(&key))
                && let Ok(toml_str) = toml::to_string_pretty(&edit.room)
            {
                self.insert_draft("rooms".to_string(), edit.room_id.clone(), toml_str);
            }

            if edit.is_new {
                let lookup_key = format!("{}:{}", edit.area_id, edit.room_id);
                let has_path = self
                    .file_map
                    .get("rooms")
                    .is_some_and(|m| m.contains_key(&lookup_key));
                if !has_path {
                    let room_path = if let Ok(area_dir) =
                        oxide_core::content::area_dir_from_file(&self.file_map, &edit.area_id)
                    {
                        area_dir
                            .join("rooms")
                            .join(format!("{}.toml", edit.room_id))
                    } else {
                        self.content_path.join(construct_fallback_path(
                            "rooms",
                            &edit.room_id,
                            &edit.area_id,
                        ))
                    };
                    self.file_map
                        .entry("rooms".to_string())
                        .or_default()
                        .insert(lookup_key, room_path);
                }
            }

            let matches_open_detail = self
                .detail
                .as_ref()
                .is_some_and(|d| d.category == "rooms" && d.template_id == edit.room_id);
            if matches_open_detail {
                let is_draft = self.draft_data.contains_key(&key);
                let mut new_detail =
                    self.new_inspector("rooms".to_string(), edit.room_id.clone(), is_draft);
                self.apply_clean_baseline(&mut new_detail, true);
                self.detail = Some(new_detail);
            }
        }

        self.rebuild_tree();
    }

    pub fn commit_saved_entity(&mut self, cat: &str, id: &str) {
        let mut prev_id = None;
        let mut prev_area_id: Option<String> = None;
        let mut saved_raw: Option<String> = None;
        if let Some(ref mut detail) = self.detail
            && detail.category == cat
            && (detail.template_id == id || detail.get_internal_id().as_deref() == Some(id))
        {
            let was_id = detail.original_id.clone();
            prev_area_id = detail.area_id.clone();
            if crate::screens::entity_inspector::is_raw_content_category(cat) {
                saved_raw = Some(detail.raw_editor.to_string_content());
            }
            detail.template_id = id.to_string();
            detail.apply_changes(&mut self.working_registry);
            detail.mark_clean();
            if was_id != detail.template_id {
                prev_id = Some(was_id);
            }
        }
        if crate::screens::entity_inspector::is_raw_content_category(cat) {
            if let Some(prev_unsaved) = self.unsaved_raw_files.remove(cat) {
                saved_raw.get_or_insert(prev_unsaved);
            }
            if let Some(raw) = saved_raw
                && self.is_online()
            {
                self.remote_raw_files.insert(cat.to_string(), raw);
            }
        }
        let original = self.renames.remove(&(cat.to_string(), id.to_string()));
        if prev_id.is_none()
            && let Some(original) = original
        {
            prev_area_id = find_room_area(&self.working_registry, id).map(str::to_string);
            prev_id = Some(original);
        }
        if let Some(old) = prev_id {
            let scoped_old = if cat == "rooms" {
                prev_area_id
                    .as_deref()
                    .map(|aid| format!("{aid}:{old}"))
                    .unwrap_or_else(|| old.clone())
            } else {
                old.clone()
            };
            remove_from_registry(&mut self.working_registry, cat, &scoped_old);
            remove_from_registry(&mut self.registry, cat, &scoped_old);
            self.unsaved.remove(&(cat.to_string(), old.clone()));
            self.remove_draft(cat, &old);
            if let Some(m) = self.file_map.get_mut(cat) {
                m.remove(&scoped_old);
            }
        }
        let area_id = if cat == "rooms" {
            prev_area_id
                .or_else(|| {
                    find_room_area(&self.working_registry, id)
                        .or_else(|| find_room_area(&self.registry, id))
                        .map(|s| s.to_string())
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        let lookup_key = if cat == "rooms" && !area_id.is_empty() {
            format!("{area_id}:{id}")
        } else {
            id.to_string()
        };
        if !self
            .file_map
            .get(cat)
            .is_some_and(|m| m.contains_key(&lookup_key))
        {
            let fallback = construct_fallback_path(cat, id, &area_id);
            self.file_map
                .entry(cat.to_string())
                .or_default()
                .insert(lookup_key, std::path::PathBuf::from(fallback));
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

    pub(super) fn reload_from_disk(&mut self) {
        self.sync_detail_changes();
        let saved_drafts = std::mem::take(&mut self.draft_data);
        let preserved_unsaved = std::mem::take(&mut self.unsaved);
        let old_working = self.working_registry.clone();
        let (pristine_registry, file_map) = content::load_templates(&self.content_path);
        let mut working = pristine_registry.clone();
        // Re-insert draft entities into the working copy (keeping pristine self.registry clean)
        for ((cat, id), toml_str) in &saved_drafts {
            insert_draft_into_registry(&mut working, cat, id, toml_str);
        }
        // Re-apply preserved unsaved modifications on top of the disk baseline
        for (cat, id) in &preserved_unsaved {
            copy_entity_between_registries(&old_working, &mut working, cat, id);
        }
        self.registry = pristine_registry;
        self.working_registry = working;
        self.drop_renamed_originals();
        self.file_map = file_map;
        self.draft_data = saved_drafts;
        self.unsaved = preserved_unsaved;
        self.sync_state = RemoteSyncState::Local;
        self.remote_raw_files.clear();
        self.unsaved_raw_files
            .retain(|cat, _| self.unsaved.contains(&(cat.clone(), cat.clone())));
        // Maintain open detail inspector if present
        if let Some(detail) = self.detail.take() {
            let cat = detail.category;
            let id = detail.template_id;
            let was_dirty = detail.dirty;
            let is_draft = self.draft_data.contains_key(&(cat.clone(), id.clone()));
            if entity_exists_in_registry(&self.working_registry, &cat, &id) {
                let mut new_detail = self.new_inspector(cat.clone(), id, is_draft);
                if let Some(raw) = self.unsaved_raw_files.get(&cat).cloned() {
                    new_detail.set_raw_content(&raw);
                }
                self.apply_clean_baseline(&mut new_detail, was_dirty);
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

    fn apply_clean_baseline(&self, detail: &mut EntityInspectorScreen, keep_dirty: bool) {
        if !detail.is_draft {
            let baseline =
                if crate::screens::entity_inspector::is_raw_content_category(&detail.category) {
                    if self.is_online() {
                        self.remote_raw_files.get(&detail.category).cloned()
                    } else {
                        detail
                            .resolve_save_path()
                            .ok()
                            .and_then(|p| std::fs::read_to_string(p).ok())
                    }
                } else {
                    EntityInspectorScreen::serialize_from_registry(
                        &self.registry,
                        &detail.category,
                        &detail.original_id,
                    )
                    .ok()
                };
            if let Some(base) = baseline {
                detail.set_clean_snapshot(Some(base));
            }
        }
        if keep_dirty && !detail.dirty {
            detail.dirty = true;
        }
    }

    pub fn sync_detail_changes(&mut self) {
        if let Some(ref mut detail) = self.detail {
            if detail.dirty {
                let old_id = detail.template_id.clone();
                detail.apply_changes(&mut self.working_registry);
                let new_id = detail.template_id.clone();
                let renamed = new_id != old_id;
                let was_draft = detail.is_draft
                    || self
                        .draft_data
                        .contains_key(&(detail.category.clone(), old_id.clone()));
                if renamed {
                    if !was_draft {
                        track_rename(&mut self.renames, &detail.category, &old_id, &new_id);
                    }
                    self.unsaved
                        .remove(&(detail.category.clone(), old_id.clone()));
                    if self
                        .draft_data
                        .remove(&(detail.category.clone(), old_id.clone()))
                        .is_some()
                    {
                        self.drafts_dirty = true;
                    }
                }
                if crate::screens::entity_inspector::is_raw_content_category(&detail.category) {
                    self.unsaved_raw_files.insert(
                        detail.category.clone(),
                        detail.raw_editor.to_string_content(),
                    );
                }
                if was_draft && let Ok(toml_str) = detail.serialize_registry_data() {
                    self.draft_data
                        .insert((detail.category.clone(), new_id.clone()), toml_str);
                    self.drafts_dirty = true;
                }
                let inserted = self.unsaved.insert((detail.category.clone(), new_id));
                if inserted || renamed {
                    self.rebuild_tree();
                }
            } else {
                let key = (detail.category.clone(), detail.template_id.clone());
                let removed = self.unsaved.remove(&key);
                let removed_raw = if crate::screens::entity_inspector::is_raw_content_category(
                    &detail.category,
                ) {
                    self.unsaved_raw_files.remove(&detail.category).is_some()
                } else {
                    false
                };
                if removed || removed_raw {
                    detail.apply_changes(&mut self.working_registry);
                    self.renames.remove(&key);
                    self.rebuild_tree();
                }
            }
        }
        self.check_area_rename();
    }

    /// Returns override raw content for singleton config/text categories (`socials`,
    /// `weather`, `motd`, `banner`), preferring unsaved edits and otherwise returning
    /// the fetched remote content when online.
    pub(super) fn raw_content_override(&self, category: &str) -> Option<String> {
        if !crate::screens::entity_inspector::is_raw_content_category(category) {
            return None;
        }
        if let Some(unsaved) = self.unsaved_raw_files.get(category) {
            return Some(unsaved.clone());
        }
        if self.is_online() {
            return Some(
                self.remote_raw_files
                    .get(category)
                    .cloned()
                    .unwrap_or_default(),
            );
        }
        None
    }

    pub(super) fn select_in_tree(&mut self, category: &str, template_id: &str) {
        if template_id.is_empty() {
            return;
        }
        if self.tree.select_where(|data| {
            !data.id.is_empty() && data.category == category && data.id == template_id
        }) {
            self.record_ancestor_keys_for(category, template_id);
        }
    }

    pub(super) fn open_detail(&mut self, category: String, template_id: String) {
        self.show_collection = false;
        if let Some(ref detail) = self.detail
            && detail.category == category
            && detail.template_id == template_id
        {
            self.select_in_tree(&category, &template_id);
            self.focus = Focus::Detail;
            return;
        }
        self.sync_detail_changes();
        let is_draft = self
            .draft_data
            .contains_key(&(category.clone(), template_id.clone()));
        let is_dirty = self
            .unsaved
            .contains(&(category.clone(), template_id.clone()));
        let mut detail = self.new_inspector(category.clone(), template_id.clone(), is_draft);
        if let Some(raw) = self.raw_content_override(&category) {
            detail.set_raw_content(&raw);
        }
        self.apply_clean_baseline(&mut detail, is_dirty);
        self.detail = Some(detail);
        self.select_in_tree(&category, &template_id);
        self.focus = Focus::Detail;
    }

    pub(super) fn new_inspector(
        &self,
        category: String,
        id: String,
        is_draft: bool,
    ) -> EntityInspectorScreen {
        let original = self.renames.get(&(category.clone(), id.clone())).cloned();
        let mut inspector = EntityInspectorScreen::new(
            self.working_registry.clone(),
            category,
            id,
            self.file_map.clone(),
            Some(self.content_path.clone()),
            is_draft,
        );
        if let Some(original) = original {
            inspector.original_id = original;
        }
        inspector
    }

    fn drop_renamed_originals(&mut self) {
        for ((cat, id), original) in &self.renames {
            let scoped = scoped_id(&self.working_registry, cat, id, original);
            remove_from_registry(&mut self.working_registry, cat, &scoped);
        }
    }

    /// Removes what is left of a saved entity's old ID once its rename is on disk.
    pub(super) fn finish_rename(&mut self, cat: &str, id: &str) {
        let Some(original) = self.renames.remove(&(cat.to_string(), id.to_string())) else {
            return;
        };
        let scoped = scoped_id(&self.working_registry, cat, id, &original);
        remove_from_registry(&mut self.working_registry, cat, &scoped);
        remove_from_registry(&mut self.registry, cat, &scoped);
        if let Some(paths) = self.file_map.get_mut(cat) {
            paths.remove(&scoped);
        }
    }

    /// Builds the RPC calls that save one entity, deleting the old file of a renamed one.
    pub(super) fn remote_save_calls(
        &self,
        inspector: &EntityInspectorScreen,
        cat: &str,
        id: &str,
    ) -> Result<Vec<crate::screens::ScreenAction>, String> {
        let mut toml_str = inspector
            .serialize_registry_data()
            .map_err(|e| e.to_string())?;
        if cat == "areas" {
            toml_str = oxide_core::area_rename::localize_area_id(&toml_str);
        }
        let area_id = if cat == "rooms" {
            find_room_area(&self.working_registry, id)
                .or_else(|| find_room_area(&self.registry, id))
                .unwrap_or("")
        } else {
            ""
        };
        let rel_path_of = |entity_id: &str| {
            let lookup_key = if cat == "rooms" {
                format!("{area_id}:{entity_id}")
            } else {
                entity_id.to_string()
            };
            let raw_path =
                if let Some(path) = self.file_map.get(cat).and_then(|m| m.get(&lookup_key)) {
                    path.to_string_lossy().to_string()
                } else if let Ok(path) = inspector.resolve_save_path() {
                    path.to_string_lossy().to_string()
                } else {
                    construct_fallback_path(cat, entity_id, area_id)
                };
            clean_remote_path(&raw_path, &self.content_path)
        };
        let original = self.renames.get(&(cat.to_string(), id.to_string()));
        let path = if original.is_some() {
            clean_remote_path(
                &construct_fallback_path(cat, id, area_id),
                &self.content_path,
            )
        } else {
            rel_path_of(id)
        };
        let mut calls = vec![crate::screens::ScreenAction::RpcCall {
            method: "content.write".to_string(),
            params: serde_json::json!({ "path": path, "content": toml_str }),
            description: format!(
                "save remote entity {}",
                crate::content::display_ref(cat, id)
            ),
        }];
        if let Some(original) = original {
            let old_path = rel_path_of(original);
            if old_path != path {
                calls.push(crate::screens::ScreenAction::RpcCall {
                    method: "content.delete".to_string(),
                    params: serde_json::json!({ "path": old_path, "confirm": true }),
                    description: format!(
                        "delete remote entity {}",
                        crate::content::display_ref(cat, original)
                    ),
                });
            }
        }
        Ok(calls)
    }

    pub(super) fn create_new_entity(&mut self, category: &str, context_id: Option<&str>) {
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
            if let Some(area_id) = context_id
                && let Ok(mut room) =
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
        } else {
            insert_draft_into_registry(&mut self.registry, category, &id, &toml_str);
            insert_draft_into_registry(&mut self.working_registry, category, &id, &toml_str);
            self.insert_draft(category.to_string(), id.clone(), toml_str);
        }

        self.rebuild_tree();
        self.open_detail(category.to_string(), id);
    }

    /// Apply the post-delete bookkeeping shared by keyboard and mouse deletes:
    /// clears the open detail, drops unsaved/draft state, and removes the
    /// entity from disk (local or remote).
    pub(super) fn apply_detail_deletion(&mut self, cat: &str, id: &str, is_draft: bool) {
        self.detail = None;
        self.unsaved.remove(&(cat.to_string(), id.to_string()));
        // A pending rename means the entity still exists under its saved ID.
        let original = self.renames.remove(&(cat.to_string(), id.to_string()));
        if original.is_some() {
            let current = scoped_id(&self.working_registry, cat, id, id);
            remove_from_registry(&mut self.working_registry, cat, &current);
        }
        let id = original.as_deref().unwrap_or(id);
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
            if cat == "areas"
                && let Some(prefix_dir) = rel_path.strip_suffix("/area.toml")
            {
                let dir_prefix = format!("{prefix_dir}/");
                let mut to_delete: Vec<String> = self
                    .file_map
                    .values()
                    .flat_map(|m| m.values())
                    .map(|p| clean_remote_path(&p.to_string_lossy(), &self.content_path))
                    .filter(|p| p.starts_with(&dir_prefix))
                    .collect();
                if !to_delete.iter().any(|p| p == &rel_path) {
                    to_delete.push(rel_path.clone());
                }
                to_delete.sort_by(|a, b| b.cmp(a));
                to_delete.dedup();
                self.pending_action = crate::screens::ScreenAction::RpcCall {
                    method: "content.delete_batch".to_string(),
                    params: serde_json::json!({
                        "paths": to_delete,
                        "confirm": true,
                    }),
                    description: format!(
                        "delete remote area {}",
                        crate::content::display_ref(cat, id)
                    ),
                };
                remove_from_registry(&mut self.working_registry, cat, id);
                remove_from_registry(&mut self.registry, cat, id);
                self.rebuild_tree();
                self.focus = Focus::Tree;
                return;
            }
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

    pub(super) fn selected_entity_name(&self) -> Option<String> {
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
            "shops" => self
                .working_registry
                .shops
                .get(&data.id)
                .map(|s| s.name.clone()),
            "deities" => self
                .working_registry
                .deities
                .get(&data.id)
                .map(|d| d.name.clone()),
            _ => None,
        }
    }
}

/// The key `remove_from_registry` needs for `target`, scoped to the room's area.
fn scoped_id(registry: &TemplateRegistry, cat: &str, room_id: &str, target: &str) -> String {
    match find_room_area(registry, room_id) {
        Some(area) if cat == "rooms" => format!("{area}:{target}"),
        _ => target.to_string(),
    }
}

fn track_rename(
    renames: &mut HashMap<(String, String), String>,
    cat: &str,
    old_id: &str,
    new_id: &str,
) {
    let original = renames
        .remove(&(cat.to_string(), old_id.to_string()))
        .unwrap_or_else(|| old_id.to_string());
    if original != new_id {
        renames.insert((cat.to_string(), new_id.to_string()), original);
    }
}

pub(super) fn normalize_category(category: &str) -> &str {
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

pub(super) fn generate_default_content(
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
            unarmed_attack: None,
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
            factions: Vec::new(),
            aggro_factions: Vec::new(),
            faction_aggro_threshold: None,
            kill_impacts_faction: false,
            kill_faction_propagate: true,
            kill_faction_impacts: Vec::new(),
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
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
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
            base_groups: Vec::new(),
            default_groups: Vec::new(),
            allowed_groups: Vec::new(),
            default_skills: Vec::new(),
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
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
            z: None,
            sector: None,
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
pub fn insert_draft_into_registry(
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
            if let Ok(mut t) =
                oxide_core::content_version::parse_versioned_toml::<AreaTemplate>("areas", toml_str)
            {
                if let Some(existing) = registry.areas.get(&t.id).or_else(|| registry.areas.get(id))
                {
                    t.rooms = existing.rooms.clone();
                }
                registry.areas.insert(id.to_string(), t);
            }
        }
        "shops" => {
            if let Ok(t) = oxide_core::content_version::parse_versioned_toml::<
                oxide_core::templates::ShopTemplate,
            >("shops", toml_str)
            {
                registry.shops.insert(id.to_string(), t);
            }
        }
        "deities" => {
            if let Ok(t) = oxide_core::content_version::parse_versioned_toml::<
                oxide_core::templates::DeityTemplate,
            >("deities", toml_str)
            {
                registry.deities.insert(id.to_string(), t);
            }
        }
        "rooms" => {
            if let Ok(mut room) =
                oxide_core::content_version::parse_versioned_toml::<RoomTemplate>("rooms", toml_str)
            {
                let area_id = if !room.area.is_empty() {
                    room.area.clone()
                } else {
                    find_room_area(registry, id).unwrap_or("").to_string()
                };
                if !area_id.is_empty() {
                    room.area = area_id.clone();
                    if let Some(area) = registry.areas.get_mut(&area_id) {
                        area.rooms.insert(id.to_string(), room);
                    }
                }
            }
        }
        "weather" => {
            if let Ok(t) = toml::from_str::<oxide_core::templates::WeatherConfig>(toml_str) {
                registry.weather = Some(t);
            }
        }
        "socials" => {
            if let Ok(map) = toml::from_str::<
                std::collections::HashMap<String, oxide_core::templates::SocialDef>,
            >(toml_str)
            {
                registry.socials = map;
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
            if let Some((aid, rid)) = id.split_once(':') {
                if let Some(area) = registry.areas.get_mut(aid) {
                    area.rooms.remove(rid);
                }
            } else {
                for area in registry.areas.values_mut() {
                    area.rooms.remove(id);
                }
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

pub(super) fn construct_fallback_path(cat: &str, id: &str, area_id: &str) -> String {
    match cat {
        "rooms" => {
            if !area_id.is_empty() {
                let area_path = area_id.replace('.', "/areas/");
                format!("areas/{area_path}/rooms/{id}.toml")
            } else {
                format!("rooms/{id}.toml")
            }
        }
        "areas" => {
            let id_path = id.replace('.', "/areas/");
            format!("areas/{id_path}/area.toml")
        }
        "rules" => "rules.toml".to_string(),
        "socials" => "socials.toml".to_string(),
        "weather" => "weather.toml".to_string(),
        "reserved_names" => "reserved_names.toml".to_string(),
        "motd" => "motd.txt".to_string(),
        "banner" => "banner.txt".to_string(),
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
        "socials" | "weather" | "motd" | "banner" => true,
        _ => false,
    }
}
