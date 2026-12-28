//! Map mutations (Dig, Quick-Dig, Link, Portal, Unlink, Z/Distance edits) and modal builders.

use std::collections::HashMap;

use oxide_core::content::validate_content_id;
use oxide_core::templates::{ExitTemplate, RoomPortalTemplate, RoomTemplate};

use crate::components::{Button, Dialog, RecordField, RecordFieldValue, RecordModal};
use crate::screens::{ScreenAction, StagedRoomEdit};
use crate::theme::{ButtonVariant, DialogTone};

use super::layout::{normalize_dir, reverse_dir, short_dir, split_room_ref};
use super::{
    DigModalState, InspectorEntry, LinkModalState, MapViewScreen, PortalModalState,
    UnlinkDialogState, UnlinkTarget,
};

impl MapViewScreen {
    fn suggest_room_id(&self, area_id: &str, base_room_id: &str, dir: &str) -> String {
        let suffix = short_dir(dir).to_ascii_lowercase();
        let candidate_base = format!("{base_room_id}_{suffix}");
        let rooms = self.registry.areas.get(area_id).map(|a| &a.rooms);

        if validate_content_id(&candidate_base).is_ok()
            && !rooms.is_some_and(|r| r.contains_key(&candidate_base))
        {
            return candidate_base;
        }
        for i in 2..=999 {
            let cand = format!("{candidate_base}_{i}");
            if validate_content_id(&cand).is_ok() && !rooms.is_some_and(|r| r.contains_key(&cand)) {
                return cand;
            }
        }
        format!(
            "room_{}",
            std::time::UNIX_EPOCH
                .elapsed()
                .map(|d| d.as_secs())
                .unwrap_or(1)
        )
    }

    fn available_target_rooms(&self, source_area: &str, source_room: &str) -> Vec<String> {
        let mut same_area = Vec::new();
        let mut other_areas = Vec::new();

        let mut area_ids: Vec<&String> = self.registry.areas.keys().collect();
        area_ids.sort();

        for area_id in area_ids {
            let Some(area) = self.registry.areas.get(area_id) else {
                continue;
            };
            let mut room_ids: Vec<&String> = area.rooms.keys().collect();
            room_ids.sort();
            for room_id in room_ids {
                if area_id == source_area && room_id == source_room {
                    continue;
                }
                if area_id == source_area {
                    same_area.push(room_id.clone());
                } else {
                    other_areas.push(format!("{area_id}:{room_id}"));
                }
            }
        }

        same_area.extend(other_areas);
        same_area
    }

    /// Opens the pre-filled Dig Room modal for the currently selected room.
    pub(super) fn open_dig_modal(&mut self, preselect_dir: Option<&str>) {
        let Some((area_id, parent_id)) = self.selected_room.clone() else {
            self.set_notice("No room selected to dig from");
            return;
        };
        let open_dirs = self.open_dirs_for_selected();
        if open_dirs.is_empty() {
            self.set_notice("All 10 exit directions are already used on this room");
            return;
        }

        let selected_idx = preselect_dir
            .and_then(|d| {
                let norm = normalize_dir(d);
                open_dirs.iter().position(|o| *o == norm)
            })
            .unwrap_or(0);
        let initial_dir = &open_dirs[selected_idx];
        let suggested_id = self.suggest_room_id(&area_id, &parent_id, initial_dir);

        let fields = vec![
            RecordField::new(
                "dir",
                "Direction",
                RecordFieldValue::Select {
                    options: open_dirs,
                    selected: selected_idx,
                },
            ),
            RecordField::text("room_id", "New Room ID", suggested_id),
            RecordField::text("room_name", "Room Name", "New Room"),
            RecordField::number("distance", "Exit Distance", "1"),
            RecordField::new("two_way", "Two-Way Exit", RecordFieldValue::Bool(true)),
            RecordField::new(
                "open_in_editor",
                "Open in Entities Editor",
                RecordFieldValue::Bool(false),
            ),
        ];

        let modal = RecordModal::from_fields(
            format!("Dig Room from {parent_id}"),
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Dig Room", ButtonVariant::Default),
            ],
        );

        self.dig_modal = Some(DigModalState {
            area_id,
            parent_room_id: parent_id,
            modal,
            error: None,
        });
    }

    /// Submits the active Dig modal, returning `true` if the modal should close.
    pub(super) fn submit_dig_modal(&mut self) -> bool {
        let Some(state) = self.dig_modal.as_ref() else {
            return true;
        };

        let dir = match &state.modal.fields[0].value {
            RecordFieldValue::Select { options, selected } => {
                options.get(*selected).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let new_room_id = match &state.modal.fields[1].value {
            RecordFieldValue::Text(input) => input.text.trim().to_string(),
            _ => String::new(),
        };
        let new_room_name = match &state.modal.fields[2].value {
            RecordFieldValue::Text(input) => input.text.trim().to_string(),
            _ => String::new(),
        };
        let distance = match &state.modal.fields[3].value {
            RecordFieldValue::Number(input) => {
                input.text.trim().parse::<u8>().unwrap_or(1).clamp(1, 10)
            }
            _ => 1,
        };
        let two_way = matches!(state.modal.fields[4].value, RecordFieldValue::Bool(true));
        let open_in_editor = matches!(state.modal.fields[5].value, RecordFieldValue::Bool(true));

        let area_id = state.area_id.clone();
        let parent_id = state.parent_room_id.clone();

        match self.execute_dig(
            &area_id,
            &parent_id,
            &dir,
            &new_room_id,
            &new_room_name,
            distance,
            two_way,
            open_in_editor,
        ) {
            Ok(()) => {
                self.dig_modal = None;
                true
            }
            Err(err) => {
                if let Some(ref mut st) = self.dig_modal {
                    st.error = Some(err);
                }
                false
            }
        }
    }

    /// Executes an instant Quick-Dig (`D` chord or Command Palette `DigRoom`).
    pub(super) fn execute_quick_dig(&mut self, dir: &str) -> Result<(), String> {
        let Some((area_id, parent_id)) = self.selected_room.clone() else {
            return Err("No room selected".to_string());
        };
        let norm_dir = normalize_dir(dir);
        let room = self
            .registry
            .areas
            .get(&area_id)
            .and_then(|a| a.rooms.get(&parent_id))
            .ok_or_else(|| "Selected room not found".to_string())?;
        if room.exits.keys().any(|k| normalize_dir(k) == norm_dir) {
            return Err(format!("Exit '{norm_dir}' already exists on {parent_id}"));
        }

        let new_room_id = self.suggest_room_id(&area_id, &parent_id, &norm_dir);
        self.execute_dig(
            &area_id,
            &parent_id,
            &norm_dir,
            &new_room_id,
            "New Room",
            1,
            true,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_dig(
        &mut self,
        area_id: &str,
        parent_id: &str,
        dir: &str,
        new_room_id: &str,
        new_room_name: &str,
        distance: u8,
        two_way: bool,
        open_in_editor: bool,
    ) -> Result<(), String> {
        validate_content_id(new_room_id)?;
        let norm_dir = normalize_dir(dir);
        if norm_dir.is_empty() {
            return Err("Direction cannot be empty".to_string());
        }
        let dist = distance.clamp(1, 10);

        {
            let area = self
                .registry
                .areas
                .get(area_id)
                .ok_or_else(|| format!("Area '{area_id}' not found"))?;
            if area.rooms.contains_key(new_room_id) {
                return Err(format!(
                    "Room '{new_room_id}' already exists in area '{area_id}'"
                ));
            }
            let parent = area
                .rooms
                .get(parent_id)
                .ok_or_else(|| format!("Parent room '{parent_id}' not found"))?;
            if parent.exits.keys().any(|k| normalize_dir(k) == norm_dir) {
                return Err(format!("Exit '{norm_dir}' already exists on '{parent_id}'"));
            }
        }

        let room_name = if new_room_name.trim().is_empty() {
            "New Room".to_string()
        } else {
            new_room_name.trim().to_string()
        };

        let make_exit = |dest: String| -> ExitTemplate {
            if dist > 1 {
                ExitTemplate::Detailed {
                    dest,
                    door: false,
                    closed: false,
                    locked: false,
                    key_id: None,
                    distance: Some(dist),
                    hidden: false,
                }
            } else {
                ExitTemplate::Simple(dest)
            }
        };

        // Preserve explicit z when digging horizontally from a room that has explicit z (or inherit None).
        let inherited_z = self
            .layout
            .as_ref()
            .and_then(|l| l.rooms.get(parent_id))
            .and_then(|pr| {
                let dz = super::layout::dir_delta(&norm_dir)
                    .map(|d| d.2)
                    .unwrap_or(0);
                if pr.explicit_z.is_some() || dz != 0 {
                    // Only pin explicit z on new room if parent had explicit z; vertical exits naturally offset via BFS.
                    pr.explicit_z.map(|pz| pz + dz * (dist as i32))
                } else {
                    None
                }
            });

        let mut new_exits = HashMap::new();
        if two_way {
            new_exits.insert(reverse_dir(&norm_dir), make_exit(parent_id.to_string()));
        }

        let new_room = RoomTemplate {
            id: new_room_id.to_string(),
            area: area_id.to_string(),
            name: room_name,
            description: "You see a newly dug room here.".to_string(),
            exits: new_exits,
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            z: inherited_z,
            sector: None,
            script: None,
            params: HashMap::new(),
        };

        let parent_updated = {
            let area = self
                .registry
                .areas
                .get_mut(area_id)
                .ok_or_else(|| format!("Area '{area_id}' not found"))?;
            let parent_room = area
                .rooms
                .get_mut(parent_id)
                .ok_or_else(|| format!("Parent room '{parent_id}' not found"))?;
            parent_room
                .exits
                .insert(norm_dir.clone(), make_exit(new_room_id.to_string()));
            parent_room.clone()
        };

        if let Some(area) = self.registry.areas.get_mut(area_id) {
            area.rooms.insert(new_room_id.to_string(), new_room.clone());
        }

        let inspect_after =
            open_in_editor.then(|| ("rooms".to_string(), format!("{area_id}:{new_room_id}")));
        self.stage_room_edits(
            vec![
                StagedRoomEdit {
                    area_id: area_id.to_string(),
                    room_id: parent_id.to_string(),
                    room: parent_updated,
                    is_new: false,
                },
                StagedRoomEdit {
                    area_id: area_id.to_string(),
                    room_id: new_room_id.to_string(),
                    room: new_room,
                    is_new: true,
                },
            ],
            inspect_after,
        );
        self.focus_room(&format!("{area_id}:{new_room_id}"));
        self.set_notice(format!(
            "Dug {norm_dir} -> {new_room_id} (unsaved — Ctrl+S to save)"
        ));

        Ok(())
    }

    /// Opens the Link Exit modal (`L`) to wire an exit to an existing room.
    pub(super) fn open_link_modal(&mut self) {
        let Some((area_id, source_id)) = self.selected_room.clone() else {
            self.set_notice("No room selected");
            return;
        };
        let open_dirs = self.open_dirs_for_selected();
        if open_dirs.is_empty() {
            self.set_notice("All 10 exit directions are already used on this room");
            return;
        }
        let targets = self.available_target_rooms(&area_id, &source_id);
        if targets.is_empty() {
            self.set_notice("No other rooms available to link");
            return;
        }

        let fields = vec![
            RecordField::new(
                "dir",
                "Direction",
                RecordFieldValue::Select {
                    options: open_dirs,
                    selected: 0,
                },
            ),
            RecordField::new(
                "target",
                "Target Room",
                RecordFieldValue::Select {
                    options: targets.clone(),
                    selected: 0,
                },
            ),
            RecordField::number("distance", "Exit Distance", "1"),
            RecordField::new("two_way", "Two-Way Exit", RecordFieldValue::Bool(true)),
            RecordField::new("door", "Is Door", RecordFieldValue::Bool(false)),
            RecordField::new("closed", "Starts Closed", RecordFieldValue::Bool(false)),
            RecordField::new("locked", "Starts Locked", RecordFieldValue::Bool(false)),
            RecordField::new("hidden", "Hidden Exit", RecordFieldValue::Bool(false)),
        ];

        let modal = RecordModal::from_fields(
            format!("Link Exit from {source_id}"),
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Link Exit", ButtonVariant::Default),
            ],
        );

        self.link_modal = Some(LinkModalState {
            area_id,
            source_room_id: source_id,
            targets,
            modal,
            error: None,
        });
    }

    pub(super) fn submit_link_modal(&mut self) -> bool {
        let Some(state) = self.link_modal.as_ref() else {
            return true;
        };

        let dir = match &state.modal.fields[0].value {
            RecordFieldValue::Select { options, selected } => {
                options.get(*selected).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let target_raw = match &state.modal.fields[1].value {
            RecordFieldValue::Select { options, selected } => {
                options.get(*selected).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let distance = match &state.modal.fields[2].value {
            RecordFieldValue::Number(input) => {
                input.text.trim().parse::<u8>().unwrap_or(1).clamp(1, 10)
            }
            _ => 1,
        };
        let two_way = matches!(state.modal.fields[3].value, RecordFieldValue::Bool(true));
        let door = matches!(state.modal.fields[4].value, RecordFieldValue::Bool(true));
        let closed = matches!(state.modal.fields[5].value, RecordFieldValue::Bool(true));
        let locked = matches!(state.modal.fields[6].value, RecordFieldValue::Bool(true));
        let hidden = state
            .modal
            .fields
            .get(7)
            .is_some_and(|f| matches!(f.value, RecordFieldValue::Bool(true)));

        let area_id = state.area_id.clone();
        let source_id = state.source_room_id.clone();

        match self.execute_link(
            &area_id,
            &source_id,
            &dir,
            &target_raw,
            distance,
            two_way,
            door,
            closed,
            locked,
            hidden,
        ) {
            Ok(()) => {
                self.link_modal = None;
                true
            }
            Err(err) => {
                if let Some(ref mut st) = self.link_modal {
                    st.error = Some(err);
                }
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_link(
        &mut self,
        area_id: &str,
        source_id: &str,
        dir: &str,
        target_raw: &str,
        distance: u8,
        two_way: bool,
        door: bool,
        closed: bool,
        locked: bool,
        hidden: bool,
    ) -> Result<(), String> {
        let norm_dir = normalize_dir(dir);
        let dist = distance.clamp(1, 10);
        let (target_area, target_room) = split_room_ref(target_raw, area_id);

        if self
            .registry
            .areas
            .get(&target_area)
            .and_then(|a| a.rooms.get(&target_room))
            .is_none()
        {
            return Err(format!(
                "Target room '{target_area}:{target_room}' not found"
            ));
        }

        let rev_dir = reverse_dir(&norm_dir);
        let forward_dest = if target_area == area_id {
            target_room.clone()
        } else {
            format!("{target_area}:{target_room}")
        };
        let reverse_dest = if target_area == area_id {
            source_id.to_string()
        } else {
            format!("{area_id}:{source_id}")
        };

        let make_exit = |dest: String| -> ExitTemplate {
            if door || closed || locked || hidden || dist > 1 {
                ExitTemplate::Detailed {
                    dest,
                    door,
                    closed,
                    locked,
                    key_id: None,
                    distance: (dist > 1).then_some(dist),
                    hidden,
                }
            } else {
                ExitTemplate::Simple(dest)
            }
        };

        if two_way {
            if let Some(target_tmpl) = self
                .registry
                .areas
                .get(&target_area)
                .and_then(|a| a.rooms.get(&target_room))
            {
                if target_tmpl
                    .exits
                    .keys()
                    .any(|k| normalize_dir(k) == rev_dir)
                {
                    return Err(format!(
                        "Target '{target_room}' already has a '{rev_dir}' exit"
                    ));
                }
            }
        }

        let source_room = {
            let area = self
                .registry
                .areas
                .get_mut(area_id)
                .ok_or_else(|| format!("Area '{area_id}' not found"))?;
            let src = area
                .rooms
                .get_mut(source_id)
                .ok_or_else(|| format!("Room '{source_id}' not found"))?;
            if src.exits.keys().any(|k| normalize_dir(k) == norm_dir) {
                return Err(format!("Exit '{norm_dir}' already exists on '{source_id}'"));
            }
            src.exits.insert(norm_dir.clone(), make_exit(forward_dest));
            src.clone()
        };

        let mut edits = vec![StagedRoomEdit {
            area_id: area_id.to_string(),
            room_id: source_id.to_string(),
            room: source_room,
            is_new: false,
        }];

        if two_way {
            let t_area = self
                .registry
                .areas
                .get_mut(&target_area)
                .ok_or_else(|| format!("Target area '{target_area}' not found"))?;
            let dst = t_area
                .rooms
                .get_mut(&target_room)
                .ok_or_else(|| format!("Target room '{target_room}' not found"))?;
            dst.exits.insert(rev_dir.clone(), make_exit(reverse_dest));
            if !(target_area == area_id && target_room == source_id) {
                edits.push(StagedRoomEdit {
                    area_id: target_area,
                    room_id: target_room.clone(),
                    room: dst.clone(),
                    is_new: false,
                });
            }
        }

        self.stage_room_edits(edits, None);
        self.rebuild_layout();
        self.set_notice(format!(
            "Linked {norm_dir} -> {target_room} (unsaved — Ctrl+S to save)"
        ));
        Ok(())
    }

    /// Adjusts the selected room's explicit `z` floor attribute and stages the edit.
    pub(super) fn adjust_selected_room_z(&mut self, delta: i32) {
        let Some((area_id, room_id)) = self.selected_room.clone() else {
            return;
        };
        let current_z = self
            .registry
            .areas
            .get(&area_id)
            .and_then(|a| a.rooms.get(&room_id))
            .and_then(|r| r.z)
            .or_else(|| {
                self.layout
                    .as_ref()
                    .and_then(|l| l.rooms.get(&room_id))
                    .map(|p| p.coord.2)
            })
            .unwrap_or(0);
        let next_z = (current_z + delta).clamp(-99, 99);

        let Some(updated_room) = self
            .registry
            .areas
            .get_mut(&area_id)
            .and_then(|a| a.rooms.get_mut(&room_id))
            .map(|room| {
                room.z = Some(next_z);
                room.clone()
            })
        else {
            return;
        };

        self.stage_room_edits(
            vec![StagedRoomEdit {
                area_id,
                room_id: room_id.clone(),
                room: updated_room,
                is_new: false,
            }],
            None,
        );
        self.active_z = next_z;
        self.rebuild_layout();
        self.center_on_selected();
        self.set_notice(format!(
            "Set {room_id} Z-index to {next_z} (unsaved — Ctrl+S to save)"
        ));
    }

    /// Adjusts the currently selected exit's `distance` attribute (1..=10) in Inspector,
    /// syncs the matching return exit on the destination room, and stages the edits.
    pub(super) fn adjust_selected_exit_distance(&mut self, delta: i8) {
        let Some((area_id, room_id)) = self.selected_room.clone() else {
            return;
        };
        let entries = self.inspector_entries();
        let Some(InspectorEntry::Exit {
            dir,
            distance,
            target_area,
            target_room,
            ..
        }) = entries.get(self.inspector_index).cloned()
        else {
            return;
        };
        let next_dist = (distance as i16 + delta as i16).clamp(1, 10) as u8;
        if next_dist == distance {
            return;
        }

        let is_self_loop = target_area == area_id && target_room == room_id;
        let expected_rev = reverse_dir(&dir);

        let (updated_source, self_loop_synced_rev) = {
            let Some(room) = self
                .registry
                .areas
                .get_mut(&area_id)
                .and_then(|a| a.rooms.get_mut(&room_id))
            else {
                return;
            };
            let Some(key) = room.exits.keys().find(|k| normalize_dir(k) == dir).cloned() else {
                return;
            };
            if let Some(exit_tpl) = room.exits.get_mut(&key) {
                *exit_tpl = apply_exit_distance(exit_tpl, next_dist);
            }

            let synced_rev = if is_self_loop {
                find_return_exit_key(
                    room,
                    &target_area,
                    &area_id,
                    &room_id,
                    &expected_rev,
                    Some(&dir),
                )
                .and_then(|rev_key| {
                    room.exits.get_mut(&rev_key).map(|rev_tpl| {
                        *rev_tpl = apply_exit_distance(rev_tpl, next_dist);
                        rev_key
                    })
                })
            } else {
                None
            };

            (room.clone(), synced_rev)
        };

        let mut edits = vec![StagedRoomEdit {
            area_id: area_id.clone(),
            room_id: room_id.clone(),
            room: updated_source,
            is_new: false,
        }];

        let synced_rev_key = if is_self_loop {
            self_loop_synced_rev
        } else if let Some(target) = self
            .registry
            .areas
            .get_mut(&target_area)
            .and_then(|a| a.rooms.get_mut(&target_room))
        {
            if let Some(rev_key) = find_return_exit_key(
                target,
                &target_area,
                &area_id,
                &room_id,
                &expected_rev,
                None,
            ) {
                if let Some(rev_tpl) = target.exits.get_mut(&rev_key) {
                    *rev_tpl = apply_exit_distance(rev_tpl, next_dist);
                }
                edits.push(StagedRoomEdit {
                    area_id: target_area,
                    room_id: target_room.clone(),
                    room: target.clone(),
                    is_new: false,
                });
                Some(rev_key)
            } else {
                None
            }
        } else {
            None
        };

        self.stage_room_edits(edits, None);
        self.rebuild_layout();
        if let Some(rev_key) = synced_rev_key {
            self.set_notice(format!(
                "Exit '{dir}' distance set to {next_dist} (synced '{rev_key}' in {target_room})"
            ));
        } else {
            self.set_notice(format!("Exit '{dir}' distance set to {next_dist}"));
        }
    }

    /// Opens the Add Portal modal (`P`).
    pub(super) fn open_portal_modal(&mut self) {
        let Some((area_id, source_id)) = self.selected_room.clone() else {
            self.set_notice("No room selected");
            return;
        };
        let targets = self.available_target_rooms(&area_id, &source_id);
        if targets.is_empty() {
            self.set_notice("No other rooms available for portal target");
            return;
        }

        let fields = vec![
            RecordField::text("keyword", "Keyword", "portal"),
            RecordField::new(
                "target",
                "Target Room",
                RecordFieldValue::Select {
                    options: targets.clone(),
                    selected: 0,
                },
            ),
            RecordField::text(
                "description",
                "Description",
                "A shimmering portal beckons from the shadows.",
            ),
            RecordField::text("room_desc", "Room Line (optional)", ""),
            RecordField::new("two_way", "Two-Way Portal", RecordFieldValue::Bool(true)),
        ];

        let modal = RecordModal::from_fields(
            format!("Add Portal from {source_id}"),
            fields,
            vec![
                Button::new("Cancel", ButtonVariant::Neutral),
                Button::new("Add Portal", ButtonVariant::Default),
            ],
        );

        self.portal_modal = Some(PortalModalState {
            area_id,
            source_room_id: source_id,
            targets,
            modal,
            error: None,
        });
    }

    pub(super) fn submit_portal_modal(&mut self) -> bool {
        let Some(state) = self.portal_modal.as_ref() else {
            return true;
        };
        let keyword = match &state.modal.fields[0].value {
            RecordFieldValue::Text(input) => input.text.trim().to_string(),
            _ => String::new(),
        };
        let target_raw = match &state.modal.fields[1].value {
            RecordFieldValue::Select { options, selected } => {
                options.get(*selected).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let description = match &state.modal.fields[2].value {
            RecordFieldValue::Text(input) => input.text.trim().to_string(),
            _ => String::new(),
        };
        let room_desc = state
            .modal
            .fields
            .get(3)
            .and_then(|f| match &f.value {
                RecordFieldValue::Text(input) => Some(input.text.trim().to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty());
        let two_way = state
            .modal
            .fields
            .get(4)
            .is_some_and(|f| matches!(f.value, RecordFieldValue::Bool(true)));

        let area_id = state.area_id.clone();
        let source_id = state.source_room_id.clone();

        match self.execute_add_portal(
            &area_id,
            &source_id,
            &keyword,
            &target_raw,
            &description,
            room_desc,
            two_way,
        ) {
            Ok(()) => {
                self.portal_modal = None;
                true
            }
            Err(err) => {
                if let Some(ref mut st) = self.portal_modal {
                    st.error = Some(err);
                }
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_add_portal(
        &mut self,
        area_id: &str,
        source_id: &str,
        keyword: &str,
        target_raw: &str,
        description: &str,
        room_desc: Option<String>,
        two_way: bool,
    ) -> Result<(), String> {
        let kw = keyword.trim().to_string();
        if kw.is_empty() {
            return Err("Portal keyword cannot be empty".to_string());
        }
        let (target_area, target_room) = split_room_ref(target_raw, area_id);
        if self
            .registry
            .areas
            .get(&target_area)
            .and_then(|a| a.rooms.get(&target_room))
            .is_none()
        {
            return Err(format!(
                "Target room '{target_area}:{target_room}' not found"
            ));
        }

        let forward_dest = if target_area == area_id {
            target_room.clone()
        } else {
            format!("{target_area}:{target_room}")
        };
        let reverse_dest = if target_area == area_id {
            source_id.to_string()
        } else {
            format!("{area_id}:{source_id}")
        };

        let desc = if description.trim().is_empty() {
            format!("A portal ({kw}) leads onward.")
        } else {
            description.trim().to_string()
        };

        let source_room = {
            let area = self
                .registry
                .areas
                .get_mut(area_id)
                .ok_or_else(|| format!("Area '{area_id}' not found"))?;
            let src = area
                .rooms
                .get_mut(source_id)
                .ok_or_else(|| format!("Room '{source_id}' not found"))?;
            if src
                .portals
                .iter()
                .any(|p| p.keyword.eq_ignore_ascii_case(&kw))
            {
                return Err(format!("Portal '{kw}' already exists on '{source_id}'"));
            }
            src.portals.push(RoomPortalTemplate {
                keyword: kw.clone(),
                dest: forward_dest,
                description: desc.clone(),
                room_desc: room_desc.clone(),
                flags: Vec::new(),
            });
            src.clone()
        };

        let mut edits = vec![StagedRoomEdit {
            area_id: area_id.to_string(),
            room_id: source_id.to_string(),
            room: source_room,
            is_new: false,
        }];

        if two_way {
            let t_area = self
                .registry
                .areas
                .get_mut(&target_area)
                .ok_or_else(|| format!("Target area '{target_area}' not found"))?;
            let dst = t_area
                .rooms
                .get_mut(&target_room)
                .ok_or_else(|| format!("Target room '{target_room}' not found"))?;
            if !dst
                .portals
                .iter()
                .any(|p| p.keyword.eq_ignore_ascii_case(&kw))
            {
                dst.portals.push(RoomPortalTemplate {
                    keyword: kw.clone(),
                    dest: reverse_dest,
                    description: desc,
                    room_desc: room_desc.clone(),
                    flags: Vec::new(),
                });
                if !(target_area == area_id && target_room == source_id) {
                    edits.push(StagedRoomEdit {
                        area_id: target_area,
                        room_id: target_room.clone(),
                        room: dst.clone(),
                        is_new: false,
                    });
                }
            }
        }

        self.stage_room_edits(edits, None);
        self.rebuild_layout();
        self.set_notice(format!(
            "Added portal '{kw}' -> {target_room} (unsaved — Ctrl+S to save)"
        ));
        Ok(())
    }

    /// Opens a confirmation dialog to unlink the currently focused Inspector exit or portal.
    pub(super) fn open_unlink_dialog_for_selected_entry(&mut self) {
        let Some((area_id, source_id)) = self.selected_room.clone() else {
            return;
        };
        let entries = self.inspector_entries();
        let Some(entry) = entries.get(self.inspector_index).cloned() else {
            return;
        };

        match entry {
            InspectorEntry::Exit {
                dir,
                target_area,
                target_room,
                ..
            } => {
                let has_reverse = self
                    .registry
                    .areas
                    .get(&target_area)
                    .and_then(|a| a.rooms.get(&target_room))
                    .is_some_and(|t| {
                        t.exits.values().any(|ex| {
                            let (ra, rr) = split_room_ref(ex.dest(), &target_area);
                            ra == area_id && rr == source_id
                        })
                    });

                let msg = if has_reverse {
                    format!(
                        "Remove the '{dir}' exit from '{source_id}' and its reverse exit from '{target_room}'?"
                    )
                } else {
                    format!("Remove the '{dir}' exit from '{source_id}' to '{target_room}'?")
                };
                let dialog = Dialog::new(
                    DialogTone::Destructive,
                    "Unlink Exit",
                    &msg,
                    &["Cancel".into(), "Unlink".into()],
                );
                self.unlink_dialog = Some(UnlinkDialogState {
                    area_id,
                    source_room_id: source_id,
                    target: UnlinkTarget::Exit { dir },
                    target_area,
                    target_room,
                    remove_reverse: has_reverse,
                    dialog,
                });
            }
            InspectorEntry::Portal {
                index,
                keyword,
                target_area,
                target_room,
                ..
            } => {
                let has_reverse = self
                    .registry
                    .areas
                    .get(&target_area)
                    .and_then(|a| a.rooms.get(&target_room))
                    .is_some_and(|t| {
                        t.portals.iter().any(|p| {
                            let (ra, rr) = split_room_ref(&p.dest, &target_area);
                            ra == area_id && rr == source_id
                        })
                    });
                let msg = if has_reverse {
                    format!(
                        "Remove portal '{keyword}' from '{source_id}' and its matching return portal from '{target_room}'?"
                    )
                } else {
                    format!("Remove portal '{keyword}' from '{source_id}'?")
                };
                let dialog = Dialog::new(
                    DialogTone::Destructive,
                    "Remove Portal",
                    &msg,
                    &["Cancel".into(), "Remove".into()],
                );
                self.unlink_dialog = Some(UnlinkDialogState {
                    area_id,
                    source_room_id: source_id,
                    target: UnlinkTarget::Portal { index, keyword },
                    target_area,
                    target_room,
                    remove_reverse: has_reverse,
                    dialog,
                });
            }
            InspectorEntry::Orphan { .. } => {}
        }
    }

    pub(super) fn confirm_unlink_dialog(&mut self) {
        let Some(state) = self.unlink_dialog.take() else {
            return;
        };
        if let Err(err) = self.execute_unlink(&state) {
            self.set_notice(format!("Unlink failed: {err}"));
        }
    }

    pub(super) fn execute_unlink(&mut self, state: &UnlinkDialogState) -> Result<(), String> {
        let area_id = &state.area_id;
        let source_id = &state.source_room_id;

        let source_room = {
            let area = self
                .registry
                .areas
                .get_mut(area_id)
                .ok_or_else(|| format!("Area '{area_id}' not found"))?;
            let src = area
                .rooms
                .get_mut(source_id)
                .ok_or_else(|| format!("Room '{source_id}' not found"))?;
            match &state.target {
                UnlinkTarget::Exit { dir } => {
                    let norm = normalize_dir(dir);
                    let keys: Vec<String> = src
                        .exits
                        .keys()
                        .filter(|k| normalize_dir(k) == norm)
                        .cloned()
                        .collect();
                    for k in keys {
                        src.exits.remove(&k);
                    }
                }
                UnlinkTarget::Portal { index, keyword } => {
                    if *index < src.portals.len() && src.portals[*index].keyword == *keyword {
                        src.portals.remove(*index);
                    } else if let Some(pos) = src.portals.iter().position(|p| p.keyword == *keyword)
                    {
                        src.portals.remove(pos);
                    }
                }
            }
            src.clone()
        };

        let mut edits = vec![StagedRoomEdit {
            area_id: area_id.clone(),
            room_id: source_id.clone(),
            room: source_room,
            is_new: false,
        }];

        if state.remove_reverse
            && !(state.target_area == *area_id && state.target_room == *source_id)
        {
            if let Some(target_room) = self
                .registry
                .areas
                .get_mut(&state.target_area)
                .and_then(|a| a.rooms.get_mut(&state.target_room))
            {
                let mut changed = false;
                match &state.target {
                    UnlinkTarget::Exit { .. } => {
                        let rev_keys: Vec<String> = target_room
                            .exits
                            .iter()
                            .filter(|(_, tpl)| {
                                let (ra, rr) = split_room_ref(tpl.dest(), &state.target_area);
                                ra == *area_id && rr == *source_id
                            })
                            .map(|(k, _)| k.clone())
                            .collect();
                        for k in rev_keys {
                            target_room.exits.remove(&k);
                            changed = true;
                        }
                    }
                    UnlinkTarget::Portal { .. } => {
                        let before = target_room.portals.len();
                        target_room.portals.retain(|p| {
                            let (ra, rr) = split_room_ref(&p.dest, &state.target_area);
                            !(ra == *area_id && rr == *source_id)
                        });
                        changed = target_room.portals.len() != before;
                    }
                }
                if changed {
                    edits.push(StagedRoomEdit {
                        area_id: state.target_area.clone(),
                        room_id: state.target_room.clone(),
                        room: target_room.clone(),
                        is_new: false,
                    });
                }
            }
        }

        self.stage_room_edits(edits, None);
        self.rebuild_layout();
        self.inspector_index = self
            .inspector_index
            .min(self.inspector_entries().len().saturating_sub(1));
        self.set_notice("Connection removed (unsaved — Ctrl+S to save)");
        Ok(())
    }

    fn stage_room_edits(
        &mut self,
        edits: Vec<StagedRoomEdit>,
        inspect_after: Option<(String, String)>,
    ) {
        for edit in &edits {
            self.unsaved_rooms.insert(edit.room_id.clone());
        }
        self.action = ScreenAction::StageRoomEdits {
            edits,
            inspect_after,
        };
    }
}

/// Update an exit template's `distance` (1..=10), preserving door/key state or collapsing back to `Simple` when 1.
fn apply_exit_distance(exit_tpl: &ExitTemplate, next_dist: u8) -> ExitTemplate {
    match exit_tpl.clone() {
        ExitTemplate::Simple(dest) => {
            if next_dist > 1 {
                ExitTemplate::Detailed {
                    dest,
                    door: false,
                    closed: false,
                    locked: false,
                    key_id: None,
                    distance: Some(next_dist),
                    hidden: false,
                }
            } else {
                ExitTemplate::Simple(dest)
            }
        }
        ExitTemplate::Detailed {
            dest,
            door,
            closed,
            locked,
            key_id,
            hidden,
            ..
        } => {
            if !door && !closed && !locked && !hidden && key_id.is_none() && next_dist == 1 {
                ExitTemplate::Simple(dest)
            } else {
                ExitTemplate::Detailed {
                    dest,
                    door,
                    closed,
                    locked,
                    key_id,
                    distance: (next_dist > 1).then_some(next_dist),
                    hidden,
                }
            }
        }
    }
}

/// Find the exit key on `target` that leads back to `(source_area, source_room)`,
/// preferring `expected_rev` if multiple exits connect back.
fn find_return_exit_key(
    target: &RoomTemplate,
    target_area: &str,
    source_area: &str,
    source_room: &str,
    expected_rev: &str,
    exclude_norm_dir: Option<&str>,
) -> Option<String> {
    let mut matches: Vec<String> = target
        .exits
        .iter()
        .filter(|(k, tpl)| {
            if let Some(ex) = exclude_norm_dir {
                if normalize_dir(k) == ex {
                    return false;
                }
            }
            let (ra, rr) = split_room_ref(tpl.dest(), target_area);
            ra == source_area && rr == source_room
        })
        .map(|(k, _)| k.clone())
        .collect();
    matches.sort();
    matches
        .iter()
        .find(|k| normalize_dir(k) == expected_rev)
        .cloned()
        .or_else(|| matches.into_iter().next())
}
