//! Saving a renamed area, and warning first when other content depends on it.

use oxide_core::area_rename::{area_has_dependents, localize_area_id};
use oxide_core::templates::TemplateRegistry;
use ratatui::crossterm::event::{KeyEvent, MouseEvent};

use super::*;
use crate::components::Dialog;
use crate::theme::DialogTone;

impl EntitiesScreen {
    /// The unsaved rename of a saved area, as `(old, new)`.
    fn renamed_area(&self) -> Option<(String, String)> {
        self.renames
            .iter()
            .find(|((cat, _), _)| cat == "areas")
            .map(|((_, new), old)| (old.clone(), new.clone()))
    }

    fn has_area_dependents(&self, from: &str, to: &str) -> bool {
        let has_children = self
            .working_registry
            .areas
            .get(to)
            .is_some_and(|a| !a.rooms.is_empty())
            || self
                .working_registry
                .areas
                .keys()
                .any(|id| id.strip_prefix(to).is_some_and(|r| r.starts_with('.')));
        if has_children {
            return true;
        }
        let mut files = if self.is_online() {
            self.remote_files.clone()
        } else {
            match oxide_core::area_rename::read_content_files(&self.content_path) {
                Ok(files) => files,
                Err(_) => return true,
            }
        };
        for (cat, id) in &self.unsaved {
            if cat != "areas"
                && let Ok(toml_str) =
                    EntityInspectorScreen::serialize_from_registry(&self.working_registry, cat, id)
            {
                files.insert(format!("unsaved/{cat}/{id}"), toml_str);
            }
        }
        area_has_dependents(&files, from)
    }

    fn has_other_changes(&self, area_id: &str) -> bool {
        self.unsaved
            .iter()
            .chain(self.draft_data.keys())
            .any(|(cat, id)| cat != "areas" || id != area_id)
            || !self.unsaved_raw_files.is_empty()
    }

    fn open_rename_prompt(&mut self, from: &str, to: &str) {
        let mut message = format!(
            "Other content depends on area '{from}'. Saving the rename to '{to}' rewrites \
             references in rooms, sub-areas, exits, quests, skills and scripts.\n\n\
             Player saved locations are not moved, and a bare area ID in a script is not updated."
        );
        message.push_str(if self.has_other_changes(to) {
            "\n\nYou have other unsaved changes. Nothing can be saved while both are pending: \
             cancel the rename, save or revert the other changes, then rename again."
        } else {
            "\n\nSave the rename before making other changes."
        });
        self.rename_prompt = Some(Dialog::new(
            DialogTone::Confirm,
            "Rename Area?",
            &message,
            &["Cancel Rename".to_string(), "Keep Rename".to_string()],
        ));
    }

    /// Warns once about a newly entered area rename that affects other content.
    pub(super) fn check_area_rename(&mut self) {
        let Some((from, to)) = self.renamed_area() else {
            self.checked_rename = None;
            return;
        };
        let typing = self.detail.as_ref().is_some_and(|d| d.is_editing());
        if typing || self.checked_rename.as_ref() == Some(&to) {
            return;
        }
        if self.has_area_dependents(&from, &to) {
            self.open_rename_prompt(&from, &to);
        }
        self.checked_rename = Some(to);
    }

    pub(super) fn handle_rename_prompt_key(&mut self, key: KeyEvent) {
        if let Some(button) = self.rename_prompt.as_mut().and_then(|d| d.handle_key(key)) {
            self.answer_rename_prompt(button);
        }
    }

    pub(super) fn handle_rename_prompt_mouse(&mut self, mouse: MouseEvent) {
        if let Some(button) = self
            .rename_prompt
            .as_mut()
            .and_then(|d| d.handle_mouse(mouse))
        {
            self.answer_rename_prompt(button);
        }
    }

    fn answer_rename_prompt(&mut self, button: usize) {
        self.rename_prompt = None;
        if button == 0 {
            self.cancel_area_rename();
        }
    }

    /// Restores the old area ID, keeping any other edits made to the area.
    fn cancel_area_rename(&mut self) {
        let Some((from, to)) = self.renamed_area() else {
            return;
        };
        let inspecting = self
            .detail
            .as_ref()
            .is_some_and(|d| d.category == "areas" && d.template_id == to);
        if inspecting {
            self.detail = None;
        }
        self.renames.remove(&("areas".to_string(), to.clone()));
        self.unsaved.remove(&("areas".to_string(), to.clone()));
        self.checked_rename = None;

        if let Some(mut area) = self.working_registry.areas.remove(&to) {
            area.id = from.clone();
            for (id, room) in &mut area.rooms {
                room.area = from.clone();
                if let Some(draft) = self.draft_data.get_mut(&("rooms".to_string(), id.clone()))
                    && let Ok(toml_str) = toml::to_string_pretty(room)
                {
                    *draft = toml_str;
                    self.drafts_dirty = true;
                }
            }
            self.working_registry.areas.insert(from.clone(), area);
        }

        let text = |registry: &TemplateRegistry| {
            EntityInspectorScreen::serialize_from_registry(registry, "areas", &from).ok()
        };
        if text(&self.working_registry) != text(&self.registry) {
            self.unsaved.insert(("areas".to_string(), from.clone()));
        }
        self.rebuild_tree();
        if inspecting {
            self.open_detail("areas".to_string(), from);
        }
    }

    /// Returns `(old, new)` if saving `targets` has to rename an area. A rename
    /// with dependents rewrites files across the content tree, so it must be
    /// confirmed and saved on its own.
    pub(super) fn pending_area_rename(
        &mut self,
        targets: &[(String, String)],
    ) -> Result<Option<(String, String)>, String> {
        let Some((from, to)) = self.renamed_area() else {
            return Ok(None);
        };
        let includes_area = targets.iter().any(|(c, i)| c == "areas" && *i == to);
        if self.has_area_dependents(&from, &to) {
            let unconfirmed = self.checked_rename.as_ref() != Some(&to);
            if unconfirmed || self.has_other_changes(&to) || self.rename_prompt.is_some() {
                self.checked_rename = Some(to.clone());
                self.open_rename_prompt(&from, &to);
                return Err(format!(
                    "Area '{from}' was not saved as '{to}': confirm the rename, with no other unsaved changes"
                ));
            }
        }
        Ok(includes_area.then_some((from, to)))
    }

    /// Saves a renamed area. Offline this completes immediately; online it
    /// returns the RPC call to send.
    pub(super) fn save_area_rename(
        &mut self,
        from: &str,
        to: &str,
    ) -> Result<Option<crate::screens::ScreenAction>, String> {
        let inspector = self.new_inspector("areas".to_string(), to.to_string(), false);
        let toml_str = inspector
            .serialize_registry_data()
            .map_err(|e| e.to_string())?;
        inspector.validate_toml(&toml_str)?;

        if self.is_online() {
            return Ok(Some(crate::screens::ScreenAction::RpcCall {
                method: "content.rename_area".to_string(),
                params: serde_json::json!({
                    "from": from,
                    "to": to,
                    "content": localize_area_id(&toml_str),
                    "confirm": true,
                }),
                description: format!(
                    "save remote entity {}",
                    crate::content::display_ref("areas", to)
                ),
            }));
        }

        oxide_core::area_rename::rename_area_on_disk(
            &self.content_path,
            from,
            to,
            Some(&toml_str),
        )?;
        let key = ("areas".to_string(), to.to_string());
        self.renames.remove(&key);
        self.unsaved.remove(&key);
        self.checked_rename = None;
        self.detail = None;
        self.reload_from_disk();
        self.open_detail("areas".to_string(), to.to_string());
        Ok(None)
    }
}
