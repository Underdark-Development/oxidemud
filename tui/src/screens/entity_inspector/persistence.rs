use std::path::PathBuf;

use oxide_core::templates::{RoomTemplate, TemplateRegistry};

use super::super::entities::remove_from_registry;
use super::*;

fn area_dir_path(content_path: &std::path::Path, area_id: &str) -> PathBuf {
    let mut path = content_path.to_path_buf();
    for seg in area_id.split('.') {
        if !seg.is_empty() {
            path.push("areas");
            path.push(seg);
        }
    }
    path
}

impl EntityInspectorScreen {
    pub fn toggle_view_mode(&mut self) {
        match self.view_mode {
            ViewMode::Structured => {
                if let Ok(toml_str) = self.serialize_registry_data() {
                    self.raw_editor.set_content(&toml_str);
                    if let Some(ref base) = self.clean_snapshot {
                        self.raw_editor.set_clean_content(base.clone());
                    }
                    self.validate_raw_editor();
                }
                self.view_mode = ViewMode::RawToml;
                self.recompute_dirty();
            }
            ViewMode::RawToml => {
                let toml_str = self.raw_editor.to_string_content();
                match self.validate_toml(&toml_str) {
                    Ok(_) => {
                        super::super::entities::insert_draft_into_registry(
                            &mut self.registry,
                            &self.category,
                            &self.template_id,
                            &toml_str,
                        );
                        self.view_mode = ViewMode::Structured;
                        self.recompute_dirty();
                        self.load_table();
                    }
                    Err(e) => {
                        self.raw_editor.error = Some(raw_editor::RawEditorError {
                            line: 0,
                            col: 0,
                            message: format!("Cannot switch to Form mode: {e}"),
                            is_syntax: false,
                        });
                    }
                }
            }
        }
    }

    pub fn duplicate_entity(&mut self) {
        if is_raw_content_category(&self.category) {
            return;
        }
        if let Ok(raw_toml) = self.serialize_registry_data() {
            let base_id = self.template_id.clone();
            let mut suffix_idx = 1;
            let mut new_id = format!("{}_copy", base_id);
            while template_exists_in_registry(&self.registry, &self.category, &new_id) {
                new_id = format!("{}_copy_{}", base_id, suffix_idx);
                suffix_idx += 1;
            }
            let toml_str =
                dynamic_form::apply_field_update(&raw_toml, "id", &new_id).unwrap_or(raw_toml);
            super::super::entities::insert_draft_into_registry(
                &mut self.registry,
                &self.category,
                &new_id,
                &toml_str,
            );
            self.template_id = new_id;
            if self.view_mode == ViewMode::RawToml {
                self.raw_editor.set_content(&toml_str);
                self.validate_raw_editor();
            }
            self.dirty = true;
            self.is_draft = true;
            self.clean_snapshot = None;
            self.load_table();
        }
    }

    /// Persist the entity to disk with round-trip validation.
    /// Returns Ok(()) on success, Err(msg) on failure.
    pub fn save_to_disk(&mut self) -> Result<(), String> {
        let toml_str = self.serialize_registry_data().map_err(|e| e.to_string())?;

        // Round-trip validation: try to parse the serialized TOML back through the concrete struct.
        self.validate_toml(&toml_str)?;

        let old_id = self.original_id.clone();
        let new_id = self.get_internal_id().unwrap_or_else(|| old_id.clone());

        let old_path = self.resolve_save_path_for_id(&old_id)?;
        let new_path = self.resolve_save_path_for_id(&new_id)?;

        if !self.is_draft && old_path != new_path {
            if self.category == "areas" {
                if let (Some(old_parent), Some(new_parent)) = (old_path.parent(), new_path.parent())
                    && old_parent.exists()
                {
                    if let Some(grandparent) = new_parent.parent() {
                        std::fs::create_dir_all(grandparent)
                            .map_err(|e| format!("cannot create dir: {e}"))?;
                    }
                    std::fs::rename(old_parent, new_parent)
                        .map_err(|e| format!("failed to rename area dir: {e}"))?;
                }
            } else {
                if old_path.exists() {
                    let _ = std::fs::remove_file(&old_path);
                }
            }
        }

        if let Some(parent) = new_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot create dirs: {e}"))?;
        }
        std::fs::write(&new_path, &toml_str).map_err(|e| format!("write failed: {e}"))?;

        // Update the inspector's local registry mapping if the ID changed
        if old_id != new_id {
            match self.category.as_str() {
                "items" => {
                    if let Some(t) = self.registry.items.remove(&old_id) {
                        self.registry.items.insert(new_id.clone(), t);
                    }
                }
                "mobs" => {
                    if let Some(t) = self.registry.mobs.remove(&old_id) {
                        self.registry.mobs.insert(new_id.clone(), t);
                    }
                }
                "races" => {
                    if let Some(t) = self.registry.races.remove(&old_id) {
                        self.registry.races.insert(new_id.clone(), t);
                    }
                }
                "classes" => {
                    if let Some(t) = self.registry.classes.remove(&old_id) {
                        self.registry.classes.insert(new_id.clone(), t);
                    }
                }
                "skills" => {
                    if let Some(t) = self.registry.skills.remove(&old_id) {
                        self.registry.skills.insert(new_id.clone(), t);
                    }
                }
                "stances" => {
                    if let Some(t) = self.registry.stances.remove(&old_id) {
                        self.registry.stances.insert(new_id.clone(), t);
                    }
                }
                "sets" => {
                    if let Some(t) = self.registry.sets.remove(&old_id) {
                        self.registry.sets.insert(new_id.clone(), t);
                    }
                }
                "affixes" => {
                    if let Some(t) = self.registry.affixes.remove(&old_id) {
                        self.registry.affixes.insert(new_id.clone(), t);
                    }
                }
                "passives" => {
                    if let Some(t) = self.registry.passives.remove(&old_id) {
                        self.registry.passives.insert(new_id.clone(), t);
                    }
                }
                "areas" => {
                    if let Some(t) = self.registry.areas.remove(&old_id) {
                        self.registry.areas.insert(new_id.clone(), t);
                    }
                }
                "rooms" => {
                    for area in self.registry.areas.values_mut() {
                        if let Some(room) = area.rooms.remove(&old_id) {
                            area.rooms.insert(new_id.clone(), room);
                            break;
                        }
                    }
                }
                "shops" => {
                    if let Some(t) = self.registry.shops.remove(&old_id) {
                        self.registry.shops.insert(new_id.clone(), t);
                    }
                }
                "deities" => {
                    if let Some(t) = self.registry.deities.remove(&old_id) {
                        self.registry.deities.insert(new_id.clone(), t);
                    }
                }
                "quests" => {
                    if let Some(t) = self.registry.quests.remove(&old_id) {
                        self.registry.quests.insert(new_id.clone(), t);
                    }
                }
                "factions" => {
                    if let Some(t) = self.registry.factions.remove(&old_id) {
                        self.registry.factions.insert(new_id.clone(), t);
                    }
                }
                "recipes" => {
                    if let Some(t) = self.registry.recipes.remove(&old_id) {
                        self.registry.recipes.insert(new_id.clone(), t);
                    }
                }
                _ => {}
            }
            self.template_id = new_id.clone();
            self.original_id = new_id.clone();
            self.original_path = Some(new_path.clone());
        }

        // Record the saved file path in file_map and clear draft/raw dirty flags so
        // subsequent saves update the same path and keep clean state.
        let area_for_lookup = if self.category == "rooms" {
            self.registry
                .areas
                .iter()
                .find_map(|(aid, a)| {
                    a.rooms.get(&new_id).map(|r| {
                        if !r.area.is_empty() {
                            r.area.clone()
                        } else {
                            aid.clone()
                        }
                    })
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        let new_lookup = if self.category == "rooms" {
            format!("{area_for_lookup}:{new_id}")
        } else {
            new_id.clone()
        };
        if old_id != new_id {
            let old_lookup = if self.category == "rooms" {
                format!("{area_for_lookup}:{old_id}")
            } else {
                old_id
            };
            if let Some(m) = self.file_map.get_mut(&self.category) {
                m.remove(&old_lookup);
            }
        }
        self.file_map
            .entry(self.category.clone())
            .or_default()
            .insert(new_lookup, new_path);
        self.mark_clean();

        Ok(())
    }

    pub fn working_room(&self, room_id: &str) -> Option<&RoomTemplate> {
        if self.category == "rooms" && self.template_id == room_id && self.dirty {
            self.registry
                .areas
                .values()
                .find_map(|a| a.rooms.get(room_id))
        } else {
            None
        }
    }

    pub fn serialize_registry_data(&self) -> Result<String, Box<dyn std::error::Error>> {
        if self.view_mode == ViewMode::RawToml || is_raw_content_category(&self.category) {
            return Ok(self.raw_editor.to_string_content());
        }
        serialize_template_from_registry(&self.registry, &self.category, &self.template_id)
    }
}

/// Serializes a template `(category, template_id)` from `registry` into pretty TOML.
pub(crate) fn serialize_template_from_registry(
    registry: &TemplateRegistry,
    category: &str,
    template_id: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let s = match category {
        "items" => {
            toml::to_string_pretty(registry.items.get(template_id).ok_or("item not found")?)?
        }
        "mobs" => toml::to_string_pretty(registry.mobs.get(template_id).ok_or("mob not found")?)?,
        "races" => {
            toml::to_string_pretty(registry.races.get(template_id).ok_or("race not found")?)?
        }
        "classes" => {
            toml::to_string_pretty(registry.classes.get(template_id).ok_or("class not found")?)?
        }
        "skills" => {
            toml::to_string_pretty(registry.skills.get(template_id).ok_or("skill not found")?)?
        }
        "stances" => toml::to_string_pretty(
            registry
                .stances
                .get(template_id)
                .ok_or("stance not found")?,
        )?,
        "sets" => toml::to_string_pretty(registry.sets.get(template_id).ok_or("set not found")?)?,
        "affixes" => {
            toml::to_string_pretty(registry.affixes.get(template_id).ok_or("affix not found")?)?
        }
        "passives" => toml::to_string_pretty(
            registry
                .passives
                .get(template_id)
                .ok_or("passive not found")?,
        )?,
        "areas" => {
            let area = registry.areas.get(template_id).ok_or("area not found")?;
            // Write area metadata without rooms (rooms are separate files)
            let mut area_meta = area.clone();
            area_meta.rooms = std::collections::HashMap::new();
            toml::to_string_pretty(&area_meta)?
        }
        "rooms" => toml::to_string_pretty(
            &registry
                .areas
                .values()
                .find_map(|a| a.rooms.get(template_id))
                .ok_or("room not found")?,
        )?,
        "shops" => {
            toml::to_string_pretty(registry.shops.get(template_id).ok_or("shop not found")?)?
        }
        "deities" => {
            toml::to_string_pretty(registry.deities.get(template_id).ok_or("deity not found")?)?
        }
        "quests" => {
            toml::to_string_pretty(registry.quests.get(template_id).ok_or("quest not found")?)?
        }
        "factions" => toml::to_string_pretty(
            registry
                .factions
                .get(template_id)
                .ok_or("faction not found")?,
        )?,
        "recipes" => toml::to_string_pretty(
            registry
                .recipes
                .get(template_id)
                .ok_or("recipe not found")?,
        )?,
        cat => return Err(format!("unknown category: {cat}").into()),
    };
    Ok(s)
}

pub(crate) fn snapshots_equal(current: &str, baseline: &str) -> bool {
    if current == baseline {
        return true;
    }
    match (
        toml::from_str::<toml::Table>(current),
        toml::from_str::<toml::Table>(baseline),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

impl EntityInspectorScreen {
    pub(super) fn resolve_save_path_for_id(
        &self,
        target_id: &str,
    ) -> Result<std::path::PathBuf, String> {
        if is_raw_content_category(&self.category) {
            // Single shared file per category (may be `.txt`), resolved straight
            // from the FileMap without deriving a `{id}.toml` sibling name.
            return self
                .file_map
                .get(&self.category)
                .and_then(|m| m.get(target_id))
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "no file mapping for {}",
                        crate::content::display_ref(&self.category, target_id)
                    )
                });
        }
        let lookup_key = if self.category == "rooms" {
            let area_id = self
                .area_id
                .as_deref()
                .filter(|aid| self.registry.areas.contains_key(*aid))
                .or_else(|| {
                    self.registry.areas.iter().find_map(|(aid, a)| {
                        a.rooms.get(&self.template_id).map(|r| {
                            if !r.area.is_empty() {
                                r.area.as_str()
                            } else {
                                aid.as_str()
                            }
                        })
                    })
                })
                .ok_or_else(|| format!("cannot find area for room {}", self.template_id))?;
            format!("{}:{}", area_id, self.template_id)
        } else {
            self.template_id.clone()
        };

        if let Some(path) = self
            .file_map
            .get(&self.category)
            .and_then(|m| m.get(&lookup_key))
        {
            let mut new_path = path.clone();
            if self.category == "areas" {
                if let Some(parent) = path.parent()
                    && let Some(grandparent) = parent.parent()
                {
                    return Ok(grandparent.join(target_id).join("area.toml"));
                }
            } else {
                new_path.set_file_name(format!("{target_id}.toml"));
                return Ok(new_path);
            }
        }

        // Draft entity — construct path from content_path
        let cp = self
            .content_path
            .as_ref()
            .ok_or_else(|| "no content_path for draft".to_string())?;

        if self.category == "rooms" {
            let area_id = self
                .area_id
                .as_deref()
                .filter(|aid| self.registry.areas.contains_key(*aid))
                .or_else(|| {
                    self.registry.areas.iter().find_map(|(aid, a)| {
                        a.rooms.get(&self.template_id).map(|r| {
                            if !r.area.is_empty() {
                                r.area.as_str()
                            } else {
                                aid.as_str()
                            }
                        })
                    })
                })
                .ok_or_else(|| "cannot resolve area for draft room".to_string())?;
            Ok(area_dir_path(cp, area_id)
                .join("rooms")
                .join(format!("{target_id}.toml")))
        } else if self.category == "areas" {
            Ok(area_dir_path(cp, target_id).join("area.toml"))
        } else {
            let dir = cp.join(&self.category);
            Ok(dir.join(format!("{target_id}.toml")))
        }
    }

    pub fn get_internal_id(&self) -> Option<String> {
        match self.category.as_str() {
            "items" => self
                .registry
                .items
                .get(&self.template_id)
                .map(|i| i.id.clone()),
            "mobs" => self
                .registry
                .mobs
                .get(&self.template_id)
                .map(|m| m.id.clone()),
            "races" => self
                .registry
                .races
                .get(&self.template_id)
                .map(|r| r.id.clone()),
            "classes" => self
                .registry
                .classes
                .get(&self.template_id)
                .map(|c| c.id.clone()),
            "skills" => self
                .registry
                .skills
                .get(&self.template_id)
                .map(|s| s.id.clone()),
            "stances" => self
                .registry
                .stances
                .get(&self.template_id)
                .map(|s| s.id.clone()),
            "sets" => self
                .registry
                .sets
                .get(&self.template_id)
                .map(|s| s.id.clone()),
            "affixes" => self
                .registry
                .affixes
                .get(&self.template_id)
                .map(|a| a.id.clone()),
            "passives" => self
                .registry
                .passives
                .get(&self.template_id)
                .map(|p| p.id.clone()),
            "areas" => self
                .registry
                .areas
                .get(&self.template_id)
                .map(|a| a.id.clone()),
            "rooms" => self
                .registry
                .areas
                .values()
                .find_map(|a| a.rooms.get(&self.template_id))
                .map(|r| r.id.clone()),
            "shops" => self
                .registry
                .shops
                .get(&self.template_id)
                .map(|s| s.id.clone()),
            "deities" => self
                .registry
                .deities
                .get(&self.template_id)
                .map(|d| d.id.clone()),
            "quests" => self
                .registry
                .quests
                .get(&self.template_id)
                .map(|q| q.id.clone()),
            "factions" => self
                .registry
                .factions
                .get(&self.template_id)
                .map(|f| f.id.clone()),
            "recipes" => self
                .registry
                .recipes
                .get(&self.template_id)
                .map(|r| r.id.clone()),
            cat if is_raw_content_category(cat) => Some(self.template_id.clone()),
            _ => None,
        }
    }

    /// Delete the entity file from disk (no-op for drafts and shared-file
    /// config/text categories like socials, weather, motd, and banner).
    pub(super) fn delete_from_disk(&self) -> Result<(), Box<dyn std::error::Error>> {
        if self.is_draft || is_raw_content_category(&self.category) {
            return Ok(());
        }
        if self.category == "rooms" {
            let (containing_area, room) = self
                .registry
                .areas
                .iter()
                .find_map(|(aid, a)| a.rooms.get(&self.template_id).map(|r| (aid.as_str(), r)))
                .ok_or_else(|| format!("room '{}' not found in registry", self.template_id))?;
            let area_id = if !room.area.is_empty() {
                room.area.as_str()
            } else {
                containing_area
            };
            let room_key = format!("{}:{}", area_id, self.template_id);
            let path = self
                .file_map
                .get("rooms")
                .and_then(|m| m.get(&room_key))
                .ok_or_else(|| format!("room file for '{}' not found", self.template_id))?;
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            return Ok(());
        }

        let path = self
            .file_map
            .get(&self.category)
            .and_then(|m| m.get(&self.template_id))
            .ok_or_else(|| {
                format!(
                    "no file mapping for {}",
                    crate::content::display_ref(&self.category, &self.template_id)
                )
            })?;

        if path.exists() {
            if self.category == "areas"
                && path.file_name().and_then(|n| n.to_str()) == Some("area.toml")
            {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::remove_dir_all(parent);
                }
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }

    pub fn apply_changes(&mut self, registry: &mut TemplateRegistry) {
        if self.view_mode == ViewMode::RawToml && !is_raw_content_category(&self.category) {
            let raw = self.raw_editor.to_string_content();
            let raw_id = toml::from_str::<toml::Value>(&raw)
                .ok()
                .and_then(|v| v.get("id").and_then(|s| s.as_str()).map(|s| s.to_string()));
            let effective_id = raw_id.unwrap_or_else(|| self.template_id.clone());
            if effective_id != self.template_id {
                remove_from_registry(&mut self.registry, &self.category, &self.template_id);
                remove_from_registry(registry, &self.category, &self.template_id);
                self.template_id = effective_id;
            }
            let _ = try_deserialize_and_update(
                &self.category,
                &self.template_id,
                &raw,
                &mut self.registry,
            );
        }
        let prev_orig_id = self.original_id.clone();
        let old_id = self.template_id.clone();
        let new_id = self.get_internal_id().unwrap_or_else(|| old_id.clone());

        if old_id != new_id {
            if self.category == "rooms" {
                let key = self
                    .area_id
                    .as_deref()
                    .map(|aid| format!("{aid}:{old_id}"))
                    .unwrap_or_else(|| old_id.clone());
                remove_from_registry(registry, &self.category, &key);
                remove_from_registry(&mut self.registry, &self.category, &key);
            } else {
                remove_from_registry(registry, &self.category, &old_id);
                remove_from_registry(&mut self.registry, &self.category, &old_id);
            }
            self.template_id = new_id.clone();
        }
        if prev_orig_id != new_id && prev_orig_id != old_id {
            if self.category == "rooms" {
                let key = self
                    .area_id
                    .as_deref()
                    .map(|aid| format!("{aid}:{prev_orig_id}"))
                    .unwrap_or_else(|| prev_orig_id.clone());
                remove_from_registry(registry, &self.category, &key);
            } else {
                remove_from_registry(registry, &self.category, &prev_orig_id);
            }
        }

        let template_id = &self.template_id;
        match self.category.as_str() {
            "items" => {
                if let Some(t) = self.registry.items.get(template_id) {
                    registry.items.insert(template_id.clone(), t.clone());
                }
            }
            "mobs" => {
                if let Some(t) = self.registry.mobs.get(template_id) {
                    registry.mobs.insert(template_id.clone(), t.clone());
                }
            }
            "quests" => {
                if let Some(t) = self.registry.quests.get(template_id) {
                    registry.quests.insert(template_id.clone(), t.clone());
                }
            }
            "factions" => {
                if let Some(t) = self.registry.factions.get(template_id) {
                    registry.factions.insert(template_id.clone(), t.clone());
                }
            }
            "recipes" => {
                if let Some(t) = self.registry.recipes.get(template_id) {
                    registry.recipes.insert(template_id.clone(), t.clone());
                }
            }
            "races" => {
                if let Some(t) = self.registry.races.get(template_id) {
                    registry.races.insert(template_id.clone(), t.clone());
                }
            }
            "classes" => {
                if let Some(t) = self.registry.classes.get(template_id) {
                    registry.classes.insert(template_id.clone(), t.clone());
                }
            }
            "skills" => {
                if let Some(t) = self.registry.skills.get(template_id) {
                    registry.skills.insert(template_id.clone(), t.clone());
                }
            }
            "stances" => {
                if let Some(t) = self.registry.stances.get(template_id) {
                    registry.stances.insert(template_id.clone(), t.clone());
                }
            }
            "sets" => {
                if let Some(t) = self.registry.sets.get(template_id) {
                    registry.sets.insert(template_id.clone(), t.clone());
                }
            }
            "affixes" => {
                if let Some(t) = self.registry.affixes.get(template_id) {
                    registry.affixes.insert(template_id.clone(), t.clone());
                }
            }
            "passives" => {
                if let Some(t) = self.registry.passives.get(template_id) {
                    registry.passives.insert(template_id.clone(), t.clone());
                }
            }
            "areas" => {
                if let Some(t) = self.registry.areas.get(template_id) {
                    registry.areas.insert(template_id.clone(), t.clone());
                }
            }
            "rooms" => {
                let room_found = self
                    .area_id
                    .as_deref()
                    .and_then(|aid| {
                        self.registry
                            .areas
                            .get(aid)
                            .and_then(|a| a.rooms.get(template_id))
                            .map(|r| (aid.to_string(), r.clone()))
                    })
                    .or_else(|| {
                        self.registry.areas.iter().find_map(|(aid, a)| {
                            a.rooms.get(template_id).map(|r| (aid.clone(), r.clone()))
                        })
                    });
                if let Some((containing_area, room)) = room_found {
                    let target_id = if !room.area.is_empty() {
                        room.area.clone()
                    } else {
                        containing_area.clone()
                    };
                    if let Some(src_area) = registry.areas.get_mut(&containing_area) {
                        src_area.rooms.remove(&prev_orig_id);
                        src_area.rooms.remove(&old_id);
                        src_area.rooms.remove(template_id);
                    }
                    if target_id != containing_area
                        && let Some(dst_area) = registry.areas.get_mut(&target_id)
                    {
                        dst_area.rooms.remove(&prev_orig_id);
                        dst_area.rooms.remove(&old_id);
                    }
                    if let Some(target) = registry.areas.get_mut(&target_id) {
                        target.rooms.insert(template_id.clone(), room);
                    }
                }
            }
            "shops" => {
                if let Some(t) = self.registry.shops.get(template_id) {
                    registry.shops.insert(template_id.clone(), t.clone());
                }
            }
            "deities" => {
                if let Some(t) = self.registry.deities.get(template_id) {
                    registry.deities.insert(template_id.clone(), t.clone());
                }
            }
            "weather" => {
                registry.weather = self.registry.weather.clone();
            }
            "socials" => {
                registry.socials = self.registry.socials.clone();
            }
            _ => {}
        }
    }

    pub(super) fn update_registry(&mut self, field: &str, value: &str) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Ok(());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_field_update(&current_toml, field, value)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    pub fn resolve_script_path(&self, script_ref: &str) -> PathBuf {
        let base = if let Some(ref cp) = self.content_path {
            cp.join("scripts")
        } else {
            let derived = self
                .file_map
                .values()
                .flat_map(|m| m.values())
                .next()
                .and_then(|p| {
                    let mut curr = p.as_path();
                    while let Some(parent) = curr.parent() {
                        if curr.file_name().and_then(|n| n.to_str()) == Some("content") {
                            return Some(curr.join("scripts"));
                        }
                        curr = parent;
                    }
                    None
                });
            derived.unwrap_or_else(|| PathBuf::from("content/scripts"))
        };

        let trimmed = script_ref.trim();
        if trimmed.is_empty() {
            return base
                .join(&self.category)
                .join(format!("{}.rhai", self.template_id));
        }

        let rel = if let Some(stripped) = trimmed.strip_prefix("scripts/") {
            stripped
        } else {
            trimmed
        };

        let rel_with_ext = if !rel.ends_with(".rhai") {
            format!("{rel}.rhai")
        } else {
            rel.to_string()
        };

        base.join(rel_with_ext)
    }

    pub fn get_first_script(&self) -> Option<(String, PathBuf)> {
        for sec in &self.doc.sections {
            for block in &sec.blocks {
                match block {
                    document_model::FormBlock::ObjectCollection(coll) => {
                        for item in &coll.items {
                            if let Some(ref val) = item.script_val
                                && !val.is_empty()
                            {
                                return Some((
                                    format!("{}[{}].script", coll.field, item.index),
                                    self.resolve_script_path(val),
                                ));
                            }
                        }
                    }
                    document_model::FormBlock::ChipField(cf) => {
                        for (index, val) in cf.values.iter().enumerate() {
                            if (dynamic_form::is_script_field_name(&cf.field)
                                || val.ends_with(".rhai"))
                                && !val.is_empty()
                            {
                                return Some((
                                    format!("{}[{}]", cf.field, index),
                                    self.resolve_script_path(val),
                                ));
                            }
                        }
                    }
                    document_model::FormBlock::FieldGrid { fields, .. } => {
                        for f in fields {
                            if (dynamic_form::is_script_field_name(&f.field)
                                || f.value.ends_with(".rhai"))
                                && !f.value.is_empty()
                            {
                                return Some((f.field.clone(), self.resolve_script_path(&f.value)));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if matches!(
            self.category.as_str(),
            "skills" | "mobs" | "quests" | "items" | "rooms"
        ) {
            Some(("script".to_string(), self.resolve_script_path("")))
        } else {
            None
        }
    }
}
