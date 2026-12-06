use std::path::PathBuf;
use std::time::Instant;

use oxide_core::templates::{RoomTemplate, TemplateRegistry};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

use super::entities::remove_from_registry;
use super::{has_action_modifier, Screen};
use crate::components::dropdown::{
    dropdown_item_style, highlight_dropdown_row, render_dropdown_box,
};
use crate::components::{
    BadgeKind, Button, CatalogContext, CommandAction, Dialog, RecordModal, ScrollState, Table,
};
use crate::content::FileMap;
use crate::theme::{self, ButtonState, ButtonVariant};

mod config_assets;
pub mod dynamic_form;
pub mod raw_editor;
use raw_editor::{RawTomlEditor, ViewMode};

#[derive(Debug, Clone)]
pub struct RecordModalState {
    pub array_path: String,
    pub record_index: usize,
    pub modal: RecordModal,
}

enum EditMode {
    Idle,
    Text {
        row: usize,
        cursor: usize,
        original: String,
    },
    Number {
        row: usize,
        cursor: usize,
        original: String,
    },
    Multiline {
        row: usize,
        cursor: usize,
        scroll: usize,
        original: String,
    },
    Dropdown {
        row: usize,
        selection: usize,
        options: Vec<String>,
        original: String,
    },
    MultiSelect {
        row: usize,
        selection: usize,
        options: Vec<String>,
        selected: std::collections::HashSet<String>,
        original: String,
    },
    SpawnDetail(Box<SpawnDetailModalState>),
    RecordModal(Box<RecordModalState>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpawnModalField {
    Label,
    Room,
    Description,
    AllowedClasses,
    AllowedRaces,
    AllowedAlignments,
    CancelBtn,
    SaveBtn,
}

#[derive(Debug, Clone)]
pub struct SpawnDetailModalState {
    pub spawn_index: usize,
    pub label: String,
    pub label_cursor: usize,
    pub room: String,
    pub room_cursor: usize,
    pub description: String,
    pub desc_cursor: usize,
    pub desc_scroll: usize,
    pub allowed_classes: std::collections::BTreeSet<String>,
    pub class_options: Vec<String>,
    pub class_cursor: usize,
    pub allowed_races: std::collections::BTreeSet<String>,
    pub race_options: Vec<String>,
    pub race_cursor: usize,
    pub allowed_alignments: std::collections::BTreeSet<String>,
    pub alignment_options: Vec<String>,
    pub alignment_cursor: usize,
    pub focused_field: SpawnModalField,
    pub field_rects: std::collections::HashMap<SpawnModalField, Rect>,
    pub class_chip_rects: Vec<Rect>,
    pub race_chip_rects: Vec<Rect>,
    pub alignment_chip_rects: Vec<Rect>,
    pub cancel_btn_rect: Option<Rect>,
    pub save_btn_rect: Option<Rect>,
}

pub struct EntityInspectorScreen {
    pub(crate) registry: TemplateRegistry,
    pub category: String,
    pub template_id: String,
    table: Table,
    scrollbar: ScrollState,
    edit_mode: EditMode,
    pub dirty: bool,
    cursor_blink_start: Instant,
    file_map: FileMap,
    pub deleted: bool,
    pub delete_dialog: Option<Dialog>,
    pub content_path: Option<PathBuf>,
    pub is_draft: bool,
    pub muted: bool,
    dropdown_rect: Option<Rect>,
    dropdown_hovered: Option<usize>,
    dropdown_scroll: usize,
    /// Original file path at construction time, used to detect file relocation.
    original_path: Option<PathBuf>,
    pub row_metadata: Vec<dynamic_form::RowMeta>,
    pub active_sub_col: usize,
    pub view_mode: ViewMode,
    pub raw_editor: RawTomlEditor,
    pub pending_action: super::ScreenAction,
    pub form_btn_rect: Option<Rect>,
    pub raw_btn_rect: Option<Rect>,
}

impl EntityInspectorScreen {
    pub fn new(
        registry: TemplateRegistry,
        category: String,
        template_id: String,
        file_map: FileMap,
        content_path: Option<PathBuf>,
        is_draft: bool,
    ) -> Self {
        let mut screen = EntityInspectorScreen {
            registry,
            category,
            template_id,
            table: Table::new(vec!["Field".into(), "Value".into()]),
            scrollbar: ScrollState::new(),
            edit_mode: EditMode::Idle,
            dirty: false,
            cursor_blink_start: Instant::now(),
            file_map,
            deleted: false,
            delete_dialog: None,
            content_path,
            is_draft,
            muted: false,
            dropdown_rect: None,
            dropdown_hovered: None,
            dropdown_scroll: 0,
            original_path: None,
            row_metadata: Vec::new(),
            active_sub_col: 0,
            view_mode: ViewMode::Structured,
            raw_editor: RawTomlEditor::new(),
            pending_action: super::ScreenAction::None,
            form_btn_rect: None,
            raw_btn_rect: None,
        };
        screen.load_table();
        if is_raw_content_category(&screen.category) {
            if let Ok(path) = screen.resolve_save_path() {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    let mode = if matches!(screen.category.as_str(), "motd" | "banner") {
                        raw_editor::Mode::Text
                    } else {
                        raw_editor::Mode::Toml
                    };
                    screen.raw_editor = RawTomlEditor::for_mode(mode);
                    screen.raw_editor.set_content(&content);
                    screen.view_mode = ViewMode::RawToml;
                }
            }
        }
        screen.original_path = screen.resolve_save_path().ok();
        screen
    }

    pub fn validate_entity(&self) -> Vec<String> {
        let mut errors = Vec::new();

        let room_exists = |room_ref: &str| -> bool {
            if room_ref.is_empty() {
                return true;
            }
            if let Some((target_area, target_room)) = room_ref.split_once(':') {
                self.registry.room_exists(target_area, target_room)
            } else {
                self.registry
                    .areas
                    .values()
                    .any(|a| a.rooms.contains_key(room_ref))
            }
        };

        match self.category.as_str() {
            "rooms" => {
                if let Some((containing_area, room)) =
                    self.registry.areas.iter().find_map(|(aid, a)| {
                        a.rooms.get(&self.template_id).map(|r| (aid.as_str(), r))
                    })
                {
                    let current_area_id = if !room.area.is_empty() {
                        room.area.as_str()
                    } else {
                        containing_area
                    };

                    let validate_destination =
                        |dest: &str, field_prefix: &str, errors: &mut Vec<String>| {
                            if dest.is_empty() {
                                return;
                            }
                            if let Some((target_area, target_room)) = dest.split_once(':') {
                                if !self.registry.areas.contains_key(target_area) {
                                    errors.push(format!(
                                        "{field_prefix}: references unknown area '{target_area}'"
                                    ));
                                } else if !self.registry.room_exists(target_area, target_room) {
                                    errors.push(format!(
                                        "{field_prefix}: destination room '{target_room}' does not exist in area '{target_area}'"
                                    ));
                                }
                            } else if !current_area_id.is_empty() {
                                if !self.registry.room_exists(current_area_id, dest) {
                                    errors.push(format!(
                                        "{field_prefix}: destination room '{dest}' does not exist in area '{current_area_id}'"
                                    ));
                                }
                            } else if !room_exists(dest) {
                                errors.push(format!(
                                    "{field_prefix}: destination room '{dest}' does not exist"
                                ));
                            }
                        };

                    // Validate exits
                    for (dir, exit) in &room.exits {
                        let dest = exit.dest();
                        validate_destination(dest, &format!("exit.{dir}"), &mut errors);
                    }
                    // Validate portals
                    for (i, portal) in room.portals.iter().enumerate() {
                        validate_destination(&portal.dest, &format!("portal[{i}]"), &mut errors);
                    }
                    // Validate mob spawns
                    for (i, spawn) in room.content.mobs.iter().enumerate() {
                        if !spawn.template_id.is_empty()
                            && !self.registry.mobs.contains_key(&spawn.template_id)
                        {
                            errors.push(format!(
                                "content.mobs[{i}]: mob template '{}' does not exist",
                                spawn.template_id
                            ));
                        }
                    }
                    // Validate item spawns
                    for (i, spawn) in room.content.items.iter().enumerate() {
                        if !spawn.template_id.is_empty()
                            && !self.registry.items.contains_key(&spawn.template_id)
                        {
                            errors.push(format!(
                                "content.items[{i}]: item template '{}' does not exist",
                                spawn.template_id
                            ));
                        }
                    }
                }
            }
            "items" => {
                if let Some(item) = self.registry.items.get(&self.template_id) {
                    let valid_types = [
                        "weapon",
                        "armor",
                        "potion",
                        "scroll",
                        "food",
                        "drink",
                        "container",
                        "key",
                        "quest",
                        "misc",
                        "treasure",
                        "light",
                        "wand",
                    ];
                    if !item.item_type.is_empty() && !valid_types.contains(&item.item_type.as_str())
                    {
                        errors.push(format!("item_type: invalid item type '{}'", item.item_type));
                    }
                    let valid_rarities = [
                        "common",
                        "uncommon",
                        "rare",
                        "epic",
                        "legendary",
                        "artifact",
                    ];
                    if !item.rarity.is_empty() && !valid_rarities.contains(&item.rarity.as_str()) {
                        errors.push(format!("rarity: invalid rarity '{}'", item.rarity));
                    }
                    let valid_qualities = ["poor", "standard", "fine", "masterwork"];
                    if !item.quality.is_empty() && !valid_qualities.contains(&item.quality.as_str())
                    {
                        errors.push(format!("quality: invalid quality '{}'", item.quality));
                    }
                    if let Some(ref w) = item.weapon {
                        let valid_hands = [
                            "one_hand",
                            "two_hand",
                            "one_or_two_hand",
                            "onehand",
                            "twohand",
                            "one_hand_or_two_hand",
                        ];
                        if !w.hands.is_empty()
                            && !valid_hands.contains(&w.hands.to_lowercase().as_str())
                        {
                            errors.push(format!("weapon.hands: invalid hands mode '{}'", w.hands));
                        }
                        let valid_dmg = [
                            "slashing",
                            "piercing",
                            "bludgeoning",
                            "fire",
                            "cold",
                            "lightning",
                            "acid",
                            "poison",
                            "holy",
                            "shadow",
                            "arcane",
                        ];
                        if !w.damage_type.is_empty() && !valid_dmg.contains(&w.damage_type.as_str())
                        {
                            errors.push(format!(
                                "weapon.damage_type: invalid damage type '{}'",
                                w.damage_type
                            ));
                        }
                    }
                    if let Some(ref eq) = item.equipment {
                        let valid_slots = [
                            "head", "neck", "torso", "back", "arms", "hands", "finger", "legs",
                            "feet", "shield", "weapon", "ranged", "ammo", "wrist", "waist",
                        ];
                        if !eq.slot.is_empty() && !valid_slots.contains(&eq.slot.as_str()) {
                            errors.push(format!("equipment.slot: invalid slot '{}'", eq.slot));
                        }
                    }
                }
            }
            "mobs" => {
                if let Some(mob) = self.registry.mobs.get(&self.template_id) {
                    let valid_modes = ["idle", "wander", "patrol", "aggressive", "guard", "flee"];
                    if !mob.ai_mode.is_empty() && !valid_modes.contains(&mob.ai_mode.as_str()) {
                        errors.push(format!("ai_mode: invalid AI mode '{}'", mob.ai_mode));
                    }
                    let valid_sizes = ["tiny", "small", "medium", "large", "huge", "giant"];
                    if !mob.size.is_empty() && !valid_sizes.contains(&mob.size.as_str()) {
                        errors.push(format!("size: invalid size '{}'", mob.size));
                    }
                    for entry in &mob.equipment {
                        if !entry.template_id.is_empty()
                            && !self.registry.items.contains_key(&entry.template_id)
                        {
                            errors.push(format!(
                                "equipment.{}: item template '{}' does not exist",
                                entry.slot, entry.template_id
                            ));
                        }
                    }
                    for (i, entry) in mob.loot.entries.iter().enumerate() {
                        if !entry.item.is_empty() && !self.registry.items.contains_key(&entry.item)
                        {
                            errors.push(format!(
                                "loot.entries[{i}]: item template '{}' does not exist",
                                entry.item
                            ));
                        }
                    }
                    for room_id in &mob.patrol_route {
                        if !room_exists(room_id) {
                            errors.push(format!("patrol_route: room '{room_id}' does not exist"));
                        }
                    }
                }
            }
            _ => {}
        }

        errors
    }

    pub fn validate_raw_editor(&mut self) {
        let category = self.category.clone();
        self.raw_editor.validate_with_schema(|content| {
            try_parse_category(&category, content).unwrap_or(Ok(()))
        });
        if self.raw_editor.error.is_none() {
            let sem_errors = self.validate_entity();
            if let Some(err) = sem_errors.first() {
                self.raw_editor.error = Some(raw_editor::RawEditorError {
                    line: 0,
                    col: 0,
                    message: err.clone(),
                    is_syntax: false,
                });
            }
        }
    }

    pub fn toggle_view_mode(&mut self) {
        match self.view_mode {
            ViewMode::Structured => {
                if let Ok(toml_str) = self.serialize_registry_data() {
                    self.raw_editor.set_content(&toml_str);
                    self.validate_raw_editor();
                }
                self.view_mode = ViewMode::RawToml;
            }
            ViewMode::RawToml => {
                let toml_str = self.raw_editor.to_string_content();
                match self.validate_toml(&toml_str) {
                    Ok(_) => {
                        super::entities::insert_draft_into_registry(
                            &mut self.registry,
                            &self.category,
                            &self.template_id,
                            &toml_str,
                        );
                        self.load_table();
                        self.view_mode = ViewMode::Structured;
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
        if let Ok(toml_str) = self.serialize_registry_data() {
            let base_id = self.template_id.clone();
            let mut suffix_idx = 1;
            let mut new_id = format!("{}_copy", base_id);
            while template_exists_in_registry(&self.registry, &self.category, &new_id) {
                new_id = format!("{}_copy_{}", base_id, suffix_idx);
                suffix_idx += 1;
            }
            super::entities::insert_draft_into_registry(
                &mut self.registry,
                &self.category,
                &new_id,
                &toml_str,
            );
            self.template_id = new_id;
            self.dirty = true;
            self.is_draft = true;
            self.load_table();
        }
    }

    fn load_table(&mut self) {
        let mut table = Table::new(vec!["Field".into(), "Value".into()]);

        if is_raw_content_category(&self.category) {
            self.load_config_asset(&mut table);
            self.row_metadata.clear();
        } else {
            match self.serialize_registry_data() {
                Ok(toml_str) => match toml_str.parse::<toml::Value>() {
                    Ok(toml_val) => {
                        self.row_metadata = dynamic_form::populate_dynamic_table(
                            &mut table,
                            &self.category,
                            &toml_val,
                            true,
                        );
                    }
                    Err(e) => {
                        self.row_metadata.clear();
                        table.add_row(vec!["error".into(), format!("failed to parse TOML: {e}")]);
                    }
                },
                Err(e) => {
                    self.row_metadata.clear();
                    table.add_row(vec![
                        "error".into(),
                        format!("template not found or serialization failed: {e}"),
                    ]);
                }
            }
        }

        let max_field_len = table
            .rows
            .iter()
            .map(|r| UnicodeWidthStr::width(r[0].as_str()))
            .max()
            .unwrap_or(20);
        // +1 for the leading cell space, +2 for the row-symbol prefix inside col 0.
        let first_col_width = (max_field_len as u16 + 3).max(23);
        table.column_widths = vec![Constraint::Length(first_col_width), Constraint::Fill(1)];

        if table.rows.is_empty() {
            table.add_row(vec!["message".into(), "template not found".into()]);
        }

        let prev_selected = self.table.selected;
        table.selected = prev_selected
            .map(|s| s.min(table.rows.len().saturating_sub(1)))
            .or(Some(0));
        self.table = table;
        self.skip_decoration_rows_forward();
        self.clamp_active_sub_col();
        self.rebuild_custom_lines();
    }

    pub fn rebuild_custom_lines(&mut self) {
        self.table.custom_col1.clear();
        self.table.custom_full_row.clear();
        let selected_row = self.table.selected;
        let is_inline_editing = matches!(
            self.edit_mode,
            EditMode::Text { .. } | EditMode::Number { .. }
        );
        let editing_row = match &self.edit_mode {
            EditMode::Text { row, .. }
            | EditMode::Number { row, .. }
            | EditMode::Multiline { row, .. }
            | EditMode::Dropdown { row, .. }
            | EditMode::MultiSelect { row, .. } => Some(*row),
            EditMode::Idle | EditMode::SpawnDetail(_) | EditMode::RecordModal(_) => None,
        };
        self.table.editing_cell = if is_inline_editing {
            editing_row.map(|r| (r, 1))
        } else {
            None
        };

        for (row_idx, meta) in self.row_metadata.iter().enumerate() {
            match meta {
                dynamic_form::RowMeta::ArrayHeader { field, count } => {
                    let is_selected = selected_row == Some(row_idx);
                    let line = dynamic_form::build_array_header_line(field, *count, is_selected);
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::TableTopBorder {
                    col_widths,
                    actions_width,
                    ..
                } => {
                    let line = dynamic_form::build_sub_table_top_border(
                        col_widths,
                        *actions_width,
                        dynamic_form::TABLE_INDENT,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::SubTableHeader {
                    columns,
                    col_widths,
                    actions_width,
                    ..
                } => {
                    let line = dynamic_form::build_sub_table_header_line(
                        columns,
                        col_widths,
                        *actions_width,
                        dynamic_form::TABLE_INDENT,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::TableHeaderSep {
                    col_widths,
                    actions_width,
                    ..
                } => {
                    let line = dynamic_form::build_sub_table_header_sep(
                        col_widths,
                        *actions_width,
                        dynamic_form::TABLE_INDENT,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::SubTableRow {
                    index,
                    col_widths,
                    values,
                    actions_width,
                    ..
                } => {
                    let is_selected = selected_row == Some(row_idx);
                    let display_values: Vec<String> = if editing_row == Some(row_idx) {
                        values
                            .iter()
                            .enumerate()
                            .map(|(i, v)| {
                                if i == self.active_sub_col {
                                    self.table
                                        .rows
                                        .get(row_idx)
                                        .map(|r| r[1].clone())
                                        .unwrap_or_else(|| v.clone())
                                } else {
                                    v.clone()
                                }
                            })
                            .collect()
                    } else {
                        values.clone()
                    };

                    let is_cell_editing =
                        is_selected && is_inline_editing && editing_row == Some(row_idx);
                    let active_col = if is_selected {
                        Some(self.active_sub_col)
                    } else {
                        None
                    };
                    let is_hovered = self.table.hovered == Some(row_idx);
                    let line = dynamic_form::build_sub_table_row_line(
                        *index,
                        &display_values,
                        col_widths,
                        *actions_width,
                        active_col,
                        dynamic_form::TABLE_INDENT,
                        is_cell_editing,
                        is_hovered,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::TableBottomBorder {
                    col_widths,
                    actions_width,
                    ..
                } => {
                    let line = dynamic_form::build_sub_table_bottom_border(
                        col_widths,
                        *actions_width,
                        dynamic_form::TABLE_INDENT,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                _ => {}
            }
        }
    }

    fn clamp_active_sub_col(&mut self) {
        if let Some(sel) = self.table.selected {
            if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                self.row_metadata.get(sel)
            {
                if !columns.is_empty() && self.active_sub_col >= columns.len() {
                    self.active_sub_col = columns.len().saturating_sub(1);
                }
            }
        }
    }

    fn skip_decoration_rows_forward(&mut self) {
        for _ in 0..self.table.rows.len() {
            if let Some(sel) = self.table.selected {
                if let Some(meta) = self.row_metadata.get(sel) {
                    if meta.is_decoration() {
                        self.table.select_next();
                        continue;
                    }
                }
            }
            break;
        }
    }

    fn skip_decoration_rows_backward(&mut self) {
        for _ in 0..self.table.rows.len() {
            if let Some(sel) = self.table.selected {
                if let Some(meta) = self.row_metadata.get(sel) {
                    if meta.is_decoration() {
                        self.table.select_prev();
                        continue;
                    }
                }
            }
            break;
        }
    }

    fn get_array_info_at_row(&self, row: usize) -> Option<(String, usize)> {
        if let Some(meta) = self.row_metadata.get(row) {
            match meta {
                dynamic_form::RowMeta::SubTableRow {
                    array_field, index, ..
                } => return Some((array_field.clone(), *index)),
                dynamic_form::RowMeta::ArrayPrimitiveRow {
                    array_field, index, ..
                } => return Some((array_field.clone(), *index)),
                dynamic_form::RowMeta::ArrayHeader { field, count } => {
                    return Some((field.clone(), *count));
                }
                _ => {}
            }
        }
        parse_array_field(self.table.rows.get(row)?.first()?.trim())
    }

    fn get_array_len(&self, prefix: &str) -> usize {
        for meta in &self.row_metadata {
            if let dynamic_form::RowMeta::ArrayHeader { field, count } = meta {
                if field == prefix {
                    return *count;
                }
            }
        }
        0
    }

    pub(super) fn add_field(table: &mut Table, field: &str, value: impl std::fmt::Display) {
        table.add_row(vec![field.to_string(), value.to_string()]);
    }

    fn detect_field_kind(&self, row: usize) -> EditMode {
        let value = &self.table.rows[row][1];
        let clean_field = self.table.rows[row][0].trim();

        if value.starts_with("(array") {
            return EditMode::Idle;
        }

        if clean_field == "description"
            || clean_field.ends_with(".description")
            || clean_field.ends_with(".script")
            || value.len() > 50
        {
            return EditMode::Multiline {
                row,
                cursor: value.len(),
                scroll: 0,
                original: value.clone(),
            };
        }

        if let Some(options) = self.get_dropdown_options(clean_field) {
            let sel = options.iter().position(|o| o == value).unwrap_or(0);
            return EditMode::Dropdown {
                row,
                selection: sel,
                options,
                original: value.clone(),
            };
        }

        let is_number = matches!(
            clean_field
                .rsplit('.')
                .next()
                .unwrap_or(clean_field)
                .trim_end_matches(']'),
            "level"
                | "weight"
                | "value"
                | "speed"
                | "chance"
                | "min"
                | "max"
                | "max_items"
                | "capacity_weight"
                | "charges"
                | "count"
                | "armor"
                | "xp_value"
                | "aggro_range"
                | "faction_standing"
                | "current"
                | "hp"
                | "mp"
                | "min_level"
                | "quality_min"
                | "hit_die"
                | "max_rank"
                | "min_pieces"
                | "secs"
                | "radius"
                | "amount"
                | "ac_bonus"
                | "attack_penalty"
                | "damage_bonus"
                | "ac_penalty"
                | "strength"
                | "dexterity"
                | "constitution"
                | "intelligence"
                | "wisdom"
                | "charisma"
                | "copper"
                | "silver"
                | "gold"
                | "platinum"
                | "level_requirement"
                | "starting_skill_slots"
                | "respawn_secs"
                | "reset_secs"
                | "price"
                | "pieces_required"
                | "rep_required"
                | "min_count"
                | "max_count"
                | "multiplier"
        );

        if is_number || value.parse::<f64>().is_ok() {
            return EditMode::Number {
                row,
                cursor: value.len(),
                original: value.clone(),
            };
        }

        EditMode::Text {
            row,
            cursor: value.len(),
            original: value.clone(),
        }
    }

    fn reset_cursor_blink(&mut self) {
        self.cursor_blink_start = Instant::now();
    }

    fn cursor_is_visible(&self) -> bool {
        let elapsed = self.cursor_blink_start.elapsed().as_millis();
        (elapsed / 500).is_multiple_of(2)
    }

    fn start_edit(&mut self, row: usize) {
        self.reset_cursor_blink();
        if row >= self.table.rows.len() {
            return;
        }

        let meta = match self.row_metadata.get(row).cloned() {
            Some(m) => m,
            None => return,
        };

        if meta.is_decoration() || matches!(meta, dynamic_form::RowMeta::ArrayHeader { .. }) {
            return;
        }
        if let dynamic_form::RowMeta::Scalar { field, value } = &meta {
            let lower = value.trim().to_lowercase();
            if lower == "true" || lower == "false" {
                let new_val = if lower == "true" { "false" } else { "true" };
                let _ = self.update_registry(field, new_val);
                self.dirty = true;
                self.load_table();
                self.table.selected = Some(row);
                return;
            }
        }
        match &meta {
            dynamic_form::RowMeta::SubTableRow {
                array_field,
                index,
                columns,
                values,
                ..
            } => {
                if array_field == "spawns" {
                    self.open_spawn_detail_modal(*index);
                    return;
                }
                if columns.is_empty() {
                    return;
                }
                if self.active_sub_col >= columns.len() {
                    self.active_sub_col = columns.len().saturating_sub(1);
                }
                let col = &columns[self.active_sub_col];
                let val = values.get(self.active_sub_col).cloned().unwrap_or_default();
                let is_primitive = columns.len() == 1 && col == "value";
                let is_nested_array = !is_primitive && dynamic_form::is_array_field_name(col);
                let full_field = if is_primitive {
                    format!("{array_field}[{index}]")
                } else {
                    format!("{array_field}[{index}].{col}")
                };

                self.table.rows[row][1] = val.clone();

                let dropdown_opts = if is_primitive {
                    self.get_dropdown_options(array_field)
                        .or_else(|| self.get_dropdown_options(&full_field))
                } else {
                    self.get_dropdown_options(col)
                        .or_else(|| self.get_dropdown_options(&full_field))
                };

                if is_nested_array {
                    let mut selected = std::collections::HashSet::new();
                    for item in val.split(',') {
                        let trimmed = item.trim();
                        if !trimmed.is_empty() {
                            selected.insert(trimmed.to_string());
                        }
                    }

                    if let Some(mut options) = dropdown_opts {
                        for s in &selected {
                            if !options.contains(s) {
                                options.push(s.clone());
                            }
                        }
                        self.edit_mode = EditMode::MultiSelect {
                            row,
                            selection: 0,
                            options,
                            selected,
                            original: val,
                        };
                    } else {
                        self.edit_mode = EditMode::Text {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    }
                    return;
                }

                if let Some(options) = dropdown_opts {
                    let sel = options.iter().position(|o| o == &val).unwrap_or(0);
                    self.edit_mode = EditMode::Dropdown {
                        row,
                        selection: sel,
                        options,
                        original: val,
                    };
                } else {
                    let target_name = if is_primitive {
                        array_field.as_str()
                    } else {
                        col.as_str()
                    };
                    let is_number = matches!(
                        target_name.rsplit('.').next().unwrap_or(target_name),
                        "level"
                            | "weight"
                            | "value"
                            | "speed"
                            | "chance"
                            | "min"
                            | "max"
                            | "count"
                            | "armor"
                            | "xp_value"
                            | "aggro_range"
                            | "current"
                            | "hp"
                            | "mp"
                            | "reset_secs"
                            | "respawn_secs"
                            | "price"
                            | "amount"
                            | "pieces_required"
                            | "min_count"
                            | "max_count"
                            | "multiplier"
                            | "secs"
                    ) || val.parse::<f64>().is_ok();

                    if is_number {
                        self.edit_mode = EditMode::Number {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    } else {
                        self.edit_mode = EditMode::Text {
                            row,
                            cursor: val.len(),
                            original: val,
                        };
                    }
                }
                return;
            }
            dynamic_form::RowMeta::ArrayPrimitiveRow {
                array_field, index, ..
            } => {
                let full_field = format!("{array_field}[{index}]");
                let val = self.table.rows[row][1].clone();
                if let Some(options) = self
                    .get_dropdown_options(array_field)
                    .or_else(|| self.get_dropdown_options(&full_field))
                {
                    let sel = options.iter().position(|o| o == &val).unwrap_or(0);
                    self.edit_mode = EditMode::Dropdown {
                        row,
                        selection: sel,
                        options,
                        original: val,
                    };
                } else if val.parse::<f64>().is_ok() {
                    self.edit_mode = EditMode::Number {
                        row,
                        cursor: val.len(),
                        original: val,
                    };
                } else {
                    self.edit_mode = EditMode::Text {
                        row,
                        cursor: val.len(),
                        original: val,
                    };
                }
                return;
            }
            _ => {}
        }

        self.edit_mode = self.detect_field_kind(row);
    }

    pub(crate) fn commit_edit(&mut self) {
        if matches!(self.edit_mode, EditMode::SpawnDetail(_)) {
            self.save_spawn_modal();
            return;
        }
        let (row, value_opt) = match &self.edit_mode {
            EditMode::Idle | EditMode::SpawnDetail(_) | EditMode::RecordModal(_) => return,
            EditMode::Text { row, .. } | EditMode::Number { row, .. } => {
                (*row, Some(self.table.rows[*row][1].clone()))
            }
            EditMode::Multiline { row, .. } => (*row, Some(self.table.rows[*row][1].clone())),
            EditMode::Dropdown {
                row,
                selection,
                options,
                ..
            } => {
                let value = options
                    .get(*selection)
                    .cloned()
                    .unwrap_or_else(|| self.table.rows[*row][1].clone());
                self.table.rows[*row][1] = value.clone();
                (*row, Some(value))
            }
            EditMode::MultiSelect {
                row,
                options,
                selected,
                ..
            } => {
                let mut chosen: Vec<String> = options
                    .iter()
                    .filter(|o| selected.contains(*o))
                    .cloned()
                    .collect();
                for s in selected {
                    if !options.contains(s) {
                        chosen.push(s.clone());
                    }
                }
                let value = chosen.join(", ");
                self.table.rows[*row][1] = value.clone();
                (*row, Some(value))
            }
        };

        let old_value = match &self.edit_mode {
            EditMode::Idle => return,
            m => match m {
                EditMode::Text { original, .. }
                | EditMode::Number { original, .. }
                | EditMode::Multiline { original, .. }
                | EditMode::Dropdown { original, .. }
                | EditMode::MultiSelect { original, .. } => original.clone(),
                _ => return,
            },
        };
        self.edit_mode = EditMode::Idle;

        let field = if let Some(meta) = self.row_metadata.get(row) {
            match meta {
                dynamic_form::RowMeta::SubTableRow {
                    array_field,
                    index,
                    columns,
                    ..
                } => {
                    let col = columns
                        .get(self.active_sub_col)
                        .cloned()
                        .unwrap_or_default();
                    if columns.len() == 1 && col == "value" {
                        format!("{array_field}[{index}]")
                    } else {
                        format!("{array_field}[{index}].{col}")
                    }
                }
                dynamic_form::RowMeta::ArrayPrimitiveRow {
                    array_field, index, ..
                } => {
                    format!("{array_field}[{index}]")
                }
                _ => self.table.rows[row][0].trim().to_string(),
            }
        } else {
            self.table.rows[row][0].trim().to_string()
        };

        if let Some(value) = value_opt {
            if value != old_value {
                if self.update_registry(&field, &value).is_ok() {
                    self.dirty = true;
                    self.load_table();
                } else if let Some(dynamic_form::RowMeta::SubTableRow {
                    col_widths, values, ..
                }) = self.row_metadata.get(row)
                {
                    self.table.rows[row][1] =
                        dynamic_form::format_sub_table_row(values, col_widths);
                } else {
                    self.table.rows[row][1] = old_value;
                }
            } else if let Some(dynamic_form::RowMeta::SubTableRow {
                col_widths, values, ..
            }) = self.row_metadata.get(row)
            {
                self.table.rows[row][1] = dynamic_form::format_sub_table_row(values, col_widths);
            }
        }
    }

    pub(crate) fn open_spawn_detail_modal(&mut self, spawn_index: usize) {
        let (label, room, description, allowed_classes, allowed_races, allowed_alignments) =
            if let Some(area) = self.registry.areas.get(&self.template_id) {
                if let Some(spawn) = area.spawns.get(spawn_index) {
                    (
                        spawn.label.clone(),
                        spawn.room.clone(),
                        spawn.description.clone(),
                        spawn
                            .allowed_classes
                            .iter()
                            .cloned()
                            .collect::<std::collections::BTreeSet<_>>(),
                        spawn
                            .allowed_races
                            .iter()
                            .cloned()
                            .collect::<std::collections::BTreeSet<_>>(),
                        spawn
                            .allowed_alignments
                            .iter()
                            .cloned()
                            .collect::<std::collections::BTreeSet<_>>(),
                    )
                } else {
                    Default::default()
                }
            } else if let Ok(toml_str) = self.serialize_registry_data() {
                if let Ok(val) = toml_str.parse::<toml::Value>() {
                    if let Some(spawns) = val.get("spawns").and_then(|v| v.as_array()) {
                        if let Some(toml::Value::Table(tbl)) = spawns.get(spawn_index) {
                            let label = tbl
                                .get("label")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let room = tbl
                                .get("room")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let description = tbl
                                .get("description")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let classes = tbl
                                .get("allowed_classes")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let races = tbl
                                .get("allowed_races")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let aligns = tbl
                                .get("allowed_alignments")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            (label, room, description, classes, races, aligns)
                        } else {
                            Default::default()
                        }
                    } else {
                        Default::default()
                    }
                } else {
                    Default::default()
                }
            } else {
                Default::default()
            };

        let mut class_options: Vec<String> = self.registry.classes.keys().cloned().collect();
        class_options.sort();
        let mut race_options: Vec<String> = self.registry.races.keys().cloned().collect();
        race_options.sort();
        let alignment_options: Vec<String> = oxide_core::components::Alignment::ALL
            .iter()
            .map(|s| s.to_string())
            .collect();

        let label_cursor = label.chars().count();
        let room_cursor = room.chars().count();
        let desc_cursor = description.chars().count();

        self.edit_mode = EditMode::SpawnDetail(Box::new(SpawnDetailModalState {
            spawn_index,
            label,
            label_cursor,
            room,
            room_cursor,
            description,
            desc_cursor,
            desc_scroll: 0,
            allowed_classes,
            class_options,
            class_cursor: 0,
            allowed_races,
            race_options,
            race_cursor: 0,
            allowed_alignments,
            alignment_options,
            alignment_cursor: 0,
            focused_field: SpawnModalField::Label,
            field_rects: std::collections::HashMap::new(),
            class_chip_rects: Vec::new(),
            race_chip_rects: Vec::new(),
            alignment_chip_rects: Vec::new(),
            cancel_btn_rect: None,
            save_btn_rect: None,
        }));
    }

    pub(crate) fn update_spawn_entry(
        &mut self,
        state: &SpawnDetailModalState,
    ) -> Result<(), String> {
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let classes: Vec<String> = state.allowed_classes.iter().cloned().collect();
        let races: Vec<String> = state.allowed_races.iter().cloned().collect();
        let alignments: Vec<String> = state.allowed_alignments.iter().cloned().collect();

        let updated_toml = dynamic_form::apply_spawn_update(
            &current_toml,
            state.spawn_index,
            &state.label,
            &state.room,
            &state.description,
            &classes,
            &races,
            &alignments,
        )?;

        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;

        self.dirty = true;
        self.load_table();
        Ok(())
    }

    fn save_spawn_modal(&mut self) {
        if let EditMode::SpawnDetail(ref state) = self.edit_mode {
            let state_clone = (**state).clone();
            self.edit_mode = EditMode::Idle;
            if let Err(e) = self.update_spawn_entry(&state_clone) {
                tracing::error!("Failed to update spawn entry: {e}");
            }
        }
    }

    pub fn open_record_modal(
        &mut self,
        array_path: &str,
        record_index: usize,
        initial_field: Option<&str>,
    ) {
        let current_toml = match self.serialize_registry_data() {
            Ok(s) => s,
            Err(_) => return,
        };
        let root: toml::Value = match toml::from_str(&current_toml) {
            Ok(v) => v,
            Err(_) => return,
        };
        let parts = dynamic_form::parse_path_segments(array_path);
        let mut curr = &root;
        for part in parts {
            curr = match part {
                dynamic_form::Segment::Key(k) => match curr.get(&k) {
                    Some(v) => v,
                    None => return,
                },
                dynamic_form::Segment::Index(i) => match curr.get(i) {
                    Some(v) => v,
                    None => return,
                },
            };
        }
        let arr = match curr.as_array() {
            Some(a) => a,
            None => return,
        };
        let record = match arr.get(record_index).and_then(|v| v.as_table()) {
            Some(t) => t,
            None => return,
        };

        let mut classes: Vec<String> = self.registry.classes.keys().cloned().collect();
        classes.sort();
        let mut races: Vec<String> = self.registry.races.keys().cloned().collect();
        races.sort();
        let alignments: Vec<String> = oxide_core::components::Alignment::ALL
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut rooms = Vec::new();
        for area in self.registry.areas.values() {
            for room_id in area.rooms.keys() {
                rooms.push(format!("{}:{}", area.id, room_id));
            }
        }
        rooms.sort();
        let mut items: Vec<String> = self.registry.items.keys().cloned().collect();
        items.sort();

        let catalog = CatalogContext {
            classes,
            races,
            alignments,
            rooms,
            items,
        };

        let title = format!(
            "Edit {}: #{}",
            dynamic_form::humanize_key(array_path),
            record_index
        );
        let mut modal = RecordModal::from_toml_table(title, record, &catalog);
        if let Some(target) = initial_field {
            if let Some(pos) = modal.fields.iter().position(|f| f.key == target) {
                modal.focused_index = pos;
            }
        }

        self.edit_mode = EditMode::RecordModal(Box::new(RecordModalState {
            array_path: array_path.to_string(),
            record_index,
            modal,
        }));
    }

    pub(crate) fn update_record_entry(
        &mut self,
        array_path: &str,
        index: usize,
        table: &toml::map::Map<String, toml::Value>,
    ) -> Result<(), String> {
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml =
            dynamic_form::apply_record_update(&current_toml, array_path, index, table)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        self.dirty = true;
        self.load_table();
        Ok(())
    }

    /// Persist the entity to disk with round-trip validation.
    /// Returns Ok(()) on success, Err(msg) on failure.
    pub fn save_to_disk(&mut self) -> Result<(), String> {
        let toml_str = self.serialize_registry_data().map_err(|e| e.to_string())?;

        // Round-trip validation: try to parse the serialized TOML back through the concrete struct.
        self.validate_toml(&toml_str)?;

        let old_id = self.template_id.clone();
        let new_id = self.get_internal_id().unwrap_or_else(|| old_id.clone());

        let old_path = self.resolve_save_path_for_id(&old_id)?;
        let new_path = self.resolve_save_path_for_id(&new_id)?;

        if !self.is_draft && old_path != new_path {
            if self.category == "areas" {
                if let (Some(old_parent), Some(new_parent)) = (old_path.parent(), new_path.parent())
                {
                    if old_parent.exists() {
                        if let Some(grandparent) = new_parent.parent() {
                            std::fs::create_dir_all(grandparent)
                                .map_err(|e| format!("cannot create dir: {e}"))?;
                        }
                        std::fs::rename(old_parent, new_parent)
                            .map_err(|e| format!("failed to rename area dir: {e}"))?;
                    }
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
            self.original_path = Some(new_path);
        }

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
        let s = match self.category.as_str() {
            "items" => toml::to_string_pretty(
                self.registry
                    .items
                    .get(&self.template_id)
                    .ok_or("item not found")?,
            )?,
            "mobs" => toml::to_string_pretty(
                self.registry
                    .mobs
                    .get(&self.template_id)
                    .ok_or("mob not found")?,
            )?,
            "races" => toml::to_string_pretty(
                self.registry
                    .races
                    .get(&self.template_id)
                    .ok_or("race not found")?,
            )?,
            "classes" => toml::to_string_pretty(
                self.registry
                    .classes
                    .get(&self.template_id)
                    .ok_or("class not found")?,
            )?,
            "skills" => toml::to_string_pretty(
                self.registry
                    .skills
                    .get(&self.template_id)
                    .ok_or("skill not found")?,
            )?,
            "stances" => toml::to_string_pretty(
                self.registry
                    .stances
                    .get(&self.template_id)
                    .ok_or("stance not found")?,
            )?,
            "sets" => toml::to_string_pretty(
                self.registry
                    .sets
                    .get(&self.template_id)
                    .ok_or("set not found")?,
            )?,
            "affixes" => toml::to_string_pretty(
                self.registry
                    .affixes
                    .get(&self.template_id)
                    .ok_or("affix not found")?,
            )?,
            "passives" => toml::to_string_pretty(
                self.registry
                    .passives
                    .get(&self.template_id)
                    .ok_or("passive not found")?,
            )?,
            "areas" => {
                let area = self
                    .registry
                    .areas
                    .get(&self.template_id)
                    .ok_or("area not found")?;
                // Write area metadata without rooms (rooms are separate files)
                let mut area_meta = area.clone();
                area_meta.rooms = std::collections::HashMap::new();
                toml::to_string_pretty(&area_meta)?
            }
            "rooms" => toml::to_string_pretty(
                &self
                    .registry
                    .areas
                    .values()
                    .find_map(|a| a.rooms.get(&self.template_id))
                    .ok_or("room not found")?,
            )?,
            "shops" => toml::to_string_pretty(
                self.registry
                    .shops
                    .get(&self.template_id)
                    .ok_or("shop not found")?,
            )?,
            "deities" => toml::to_string_pretty(
                self.registry
                    .deities
                    .get(&self.template_id)
                    .ok_or("deity not found")?,
            )?,
            "quests" => toml::to_string_pretty(
                self.registry
                    .quests
                    .get(&self.template_id)
                    .ok_or("quest not found")?,
            )?,
            "factions" => toml::to_string_pretty(
                self.registry
                    .factions
                    .get(&self.template_id)
                    .ok_or("faction not found")?,
            )?,
            "recipes" => toml::to_string_pretty(
                self.registry
                    .recipes
                    .get(&self.template_id)
                    .ok_or("recipe not found")?,
            )?,
            cat if is_raw_content_category(cat) => return Ok(self.raw_editor.to_string_content()),
            cat => return Err(format!("unknown category: {cat}").into()),
        };
        Ok(s)
    }

    pub(crate) fn resolve_save_path(&self) -> Result<std::path::PathBuf, String> {
        self.resolve_save_path_for_id(&self.template_id)
    }

    fn resolve_save_path_for_id(&self, target_id: &str) -> Result<std::path::PathBuf, String> {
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
                .registry
                .areas
                .iter()
                .find_map(|(aid, a)| {
                    a.rooms.get(&self.template_id).map(|r| {
                        if !r.area.is_empty() {
                            r.area.as_str()
                        } else {
                            aid.as_str()
                        }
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
                if let Some(parent) = path.parent() {
                    if let Some(grandparent) = parent.parent() {
                        return Ok(grandparent.join(target_id).join("area.toml"));
                    }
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
                .registry
                .areas
                .iter()
                .find_map(|(aid, a)| {
                    a.rooms.get(&self.template_id).map(|r| {
                        if !r.area.is_empty() {
                            r.area.as_str()
                        } else {
                            aid.as_str()
                        }
                    })
                })
                .ok_or_else(|| "cannot resolve area for draft room".to_string())?;
            Ok(cp
                .join("areas")
                .join(area_id)
                .join("rooms")
                .join(format!("{target_id}.toml")))
        } else if self.category == "areas" {
            Ok(cp.join("areas").join(target_id).join("area.toml"))
        } else {
            let dir = cp.join(&self.category);
            Ok(dir.join(format!("{target_id}.toml")))
        }
    }

    fn get_internal_id(&self) -> Option<String> {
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

    fn validate_toml(&self, toml_str: &str) -> Result<(), String> {
        match category_type_label(&self.category) {
            Some(label) => try_parse_category(&self.category, toml_str)
                .ok_or_else(|| format!("unknown category: {}", self.category))
                .and_then(|r| r.map_err(|e| format!("invalid {label}: {e}"))),
            None if matches!(self.category.as_str(), "motd" | "banner") => Ok(()),
            None => Err(format!("unknown category: {}", self.category)),
        }
    }

    /// Delete the entity file from disk (no-op for drafts and shared-file
    /// config/text categories like socials, weather, motd, and banner).
    fn delete_from_disk(&self) -> Result<(), Box<dyn std::error::Error>> {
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
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
    pub fn apply_changes(&mut self, registry: &mut TemplateRegistry) {
        let old_id = self.template_id.clone();
        let new_id = self.get_internal_id().unwrap_or_else(|| old_id.clone());

        if old_id != new_id {
            remove_from_registry(registry, &self.category, &old_id);
            self.template_id = new_id.clone();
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
                if let Some((containing_area, room)) =
                    self.registry.areas.iter().find_map(|(aid, a)| {
                        a.rooms.get(template_id).map(|r| (aid.clone(), r.clone()))
                    })
                {
                    let target_id = if !room.area.is_empty() {
                        room.area.clone()
                    } else {
                        containing_area
                    };
                    for area in registry.areas.values_mut() {
                        area.rooms.remove(&old_id);
                        area.rooms.remove(template_id);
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
            _ => {}
        }
    }

    fn cancel_edit(&mut self) {
        if matches!(
            self.edit_mode,
            EditMode::SpawnDetail(_) | EditMode::RecordModal(_)
        ) {
            self.edit_mode = EditMode::Idle;
            return;
        }
        let (row, original) = match &self.edit_mode {
            EditMode::Idle | EditMode::SpawnDetail(_) | EditMode::RecordModal(_) => return,
            EditMode::Text { row, original, .. }
            | EditMode::Number { row, original, .. }
            | EditMode::Multiline { row, original, .. }
            | EditMode::Dropdown { row, original, .. }
            | EditMode::MultiSelect { row, original, .. } => (*row, original.clone()),
        };
        self.edit_mode = EditMode::Idle;

        if let Some(dynamic_form::RowMeta::SubTableRow {
            col_widths, values, ..
        }) = self.row_metadata.get(row)
        {
            self.table.rows[row][1] = dynamic_form::format_sub_table_row(values, col_widths);
        } else {
            self.table.rows[row][1] = original;
        }
    }

    fn insert_char(&mut self, c: char) {
        if matches!(self.edit_mode, EditMode::Number { .. })
            && !c.is_ascii_digit()
            && c != '.'
            && c != '-'
        {
            return;
        }
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c2, ..
            }
            | EditMode::Number {
                row: r, cursor: c2, ..
            }
            | EditMode::Multiline {
                row: r, cursor: c2, ..
            } => (*r, *c2),
            _ => return,
        };
        self.table.rows[row][1].insert(cursor, c);
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. }
            | EditMode::Number { cursor: c2, .. }
            | EditMode::Multiline { cursor: c2, .. } => *c2 += 1,
            _ => {}
        }
    }

    fn delete_char(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            }
            | EditMode::Multiline {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        let s = &mut self.table.rows[row][1];
        if cursor < s.len() {
            s.remove(cursor);
        }
    }

    fn backspace_char(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            }
            | EditMode::Multiline {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        if cursor == 0 {
            return;
        }
        self.table.rows[row][1].remove(cursor - 1);
        match &mut self.edit_mode {
            EditMode::Text { cursor: c2, .. }
            | EditMode::Number { cursor: c2, .. }
            | EditMode::Multiline { cursor: c2, .. } => *c2 -= 1,
            _ => {}
        }
    }

    fn cursor_left(&mut self) {
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => {
                *cursor = cursor.saturating_sub(1);
            }
            _ => {}
        }
    }

    fn cursor_right(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text {
                row: r, cursor: c, ..
            }
            | EditMode::Number {
                row: r, cursor: c, ..
            }
            | EditMode::Multiline {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        let len = self.table.rows[row][1].len();
        if cursor < len {
            match &mut self.edit_mode {
                EditMode::Text { cursor: c2, .. }
                | EditMode::Number { cursor: c2, .. }
                | EditMode::Multiline { cursor: c2, .. } => *c2 += 1,
                _ => {}
            }
        }
    }

    fn cursor_home(&mut self) {
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => {
                *cursor = 0;
            }
            _ => {}
        }
    }

    fn cursor_end(&mut self) {
        let row = match &self.edit_mode {
            EditMode::Text { row: r, .. }
            | EditMode::Number { row: r, .. }
            | EditMode::Multiline { row: r, .. } => *r,
            _ => return,
        };
        let len = self.table.rows[row][1].len();
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => *cursor = len,
            _ => {}
        }
    }

    fn cursor_word_left(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        let s = &self.table.rows[row][1];
        if cursor == 0 {
            return;
        }
        let mut pos = cursor;
        let bytes = s.as_bytes();
        // Skip trailing whitespace
        while pos > 0 && bytes[pos - 1] == b' ' {
            pos -= 1;
        }
        // Skip word characters
        while pos > 0 && bytes[pos - 1] != b' ' {
            pos -= 1;
        }
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    fn cursor_word_right(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        let s = &self.table.rows[row][1];
        let len = s.len();
        if cursor >= len {
            return;
        }
        let bytes = s.as_bytes();
        let mut pos = cursor;
        // Skip current word
        while pos < len && bytes[pos] != b' ' {
            pos += 1;
        }
        // Skip whitespace
        while pos < len && bytes[pos] == b' ' {
            pos += 1;
        }
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    fn delete_to_home(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        if cursor == 0 {
            return;
        }
        self.table.rows[row][1].drain(..cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => *cursor = 0,
            _ => {}
        }
    }

    fn delete_to_end(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        let s = &mut self.table.rows[row][1];
        if cursor >= s.len() {
            return;
        }
        s.truncate(cursor);
    }

    fn delete_word_backward(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        if cursor == 0 {
            return;
        }
        let s = &self.table.rows[row][1].clone();
        let bytes = s.as_bytes();
        let mut pos = cursor;
        // Skip trailing whitespace
        while pos > 0 && bytes[pos - 1] == b' ' {
            pos -= 1;
        }
        // Skip word characters
        while pos > 0 && bytes[pos - 1] != b' ' {
            pos -= 1;
        }
        let s = &mut self.table.rows[row][1];
        s.drain(pos..cursor);
        match &mut self.edit_mode {
            EditMode::Text { cursor, .. }
            | EditMode::Number { cursor, .. }
            | EditMode::Multiline { cursor, .. } => *cursor = pos,
            _ => {}
        }
    }

    fn delete_word_forward(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Text { row, cursor, .. }
            | EditMode::Number { row, cursor, .. }
            | EditMode::Multiline { row, cursor, .. } => (*row, *cursor),
            _ => return,
        };
        let s = &self.table.rows[row][1].clone();
        let len = s.len();
        if cursor >= len {
            return;
        }
        let bytes = s.as_bytes();
        let mut pos = cursor;
        // Skip word characters
        while pos < len && bytes[pos] != b' ' {
            pos += 1;
        }
        // Skip whitespace
        while pos < len && bytes[pos] == b' ' {
            pos += 1;
        }
        let s = &mut self.table.rows[row][1];
        s.drain(cursor..pos);
    }

    fn multiline_newline(&mut self) {
        let (row, cursor) = match &self.edit_mode {
            EditMode::Multiline {
                row: r, cursor: c, ..
            } => (*r, *c),
            _ => return,
        };
        self.table.rows[row][1].insert(cursor, '\n');
        if let EditMode::Multiline { cursor: c2, .. } = &mut self.edit_mode {
            *c2 += 1
        }
    }

    fn update_registry(&mut self, field: &str, value: &str) -> Result<(), String> {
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

    pub fn take_action(&mut self) -> super::ScreenAction {
        std::mem::replace(&mut self.pending_action, super::ScreenAction::None)
    }
}

impl EntityInspectorScreen {
    pub(super) fn is_editing(&self) -> bool {
        !matches!(self.edit_mode, EditMode::Idle)
    }
}

impl Screen for EntityInspectorScreen {
    fn name(&self) -> &str {
        if self.dirty {
            "Entity Inspector *"
        } else {
            "Entity Inspector"
        }
    }

    fn take_action(&mut self) -> super::ScreenAction {
        std::mem::replace(&mut self.pending_action, super::ScreenAction::None)
    }

    fn modal_overlay_active(&self) -> bool {
        self.delete_dialog.is_some()
            || matches!(
                self.edit_mode,
                EditMode::SpawnDetail(_) | EditMode::RecordModal(_)
            )
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if let Some(ref mut dialog) = self.delete_dialog {
            if let Some(btn) = dialog.handle_key(key) {
                if btn == 0 {
                    // Cancel
                    self.delete_dialog = None;
                } else if btn == 1 {
                    // Confirm delete (convention: button[1] = destructive action)
                    if let Err(e) = self.delete_from_disk() {
                        tracing::error!(
                            "failed to delete {}/{}: {e}",
                            self.category,
                            self.template_id
                        );
                    }
                    self.deleted = true;
                }
            }
            return true;
        }

        if (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('e'))
            || key.code == KeyCode::F(12)
        {
            self.toggle_view_mode();
            return true;
        }

        if self.view_mode == ViewMode::RawToml {
            let handled = self.raw_editor.handle_key(key);
            self.validate_raw_editor();
            if self.raw_editor.dirty {
                self.dirty = true;
            }
            return handled;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_key(key);
            match res {
                Some(true) => {
                    let path = state.array_path.clone();
                    let idx = state.record_index;
                    let table = state.modal.to_toml_table();
                    self.edit_mode = EditMode::Idle;
                    let _ = self.update_record_entry(&path, idx, &table);
                }
                Some(false) => {
                    self.edit_mode = EditMode::Idle;
                }
                None => {}
            }
            return true;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_key_idle(key),
            EditMode::Text { .. } | EditMode::Number { .. } => self.handle_key_inline(key),
            EditMode::Multiline { .. } => self.handle_key_multiline(key),
            EditMode::Dropdown { .. } => self.handle_key_dropdown(key),
            EditMode::MultiSelect { .. } => self.handle_key_multiselect(key),
            EditMode::SpawnDetail(_) => {
                self.handle_key_spawn_modal(key);
            }
            EditMode::RecordModal(_) => {}
        }
        true
    }

    fn unsaved_count(&self) -> usize {
        if self.dirty {
            1
        } else {
            0
        }
    }

    fn syntax_error_count(&self) -> usize {
        if let Some(ref err) = self.raw_editor.error {
            if !err.message.is_empty() {
                1
            } else {
                0
            }
        } else {
            0
        }
    }

    fn validation_error_count(&self) -> usize {
        self.validate_entity().len()
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        if matches!(action, CommandAction::SaveEntity) {
            self.save_to_disk()?;
            return Ok(true);
        }
        if matches!(action, CommandAction::ToggleViewMode) {
            self.toggle_view_mode();
            return Ok(true);
        }
        Ok(false)
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        if let Some(ref mut dialog) = self.delete_dialog {
            if let Some(btn) = dialog.handle_mouse(mouse) {
                if btn == 0 {
                    self.delete_dialog = None;
                } else if btn == 1 {
                    if let Err(e) = self.delete_from_disk() {
                        tracing::error!(
                            "failed to delete {}/{}: {e}",
                            self.category,
                            self.template_id
                        );
                    }
                    self.deleted = true;
                }
            }
            return;
        }

        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            if let Some(rect) = self.form_btn_rect {
                if mouse.column >= rect.x
                    && mouse.column < rect.x + rect.width
                    && mouse.row == rect.y
                {
                    self.view_mode = ViewMode::Structured;
                    return;
                }
            }
            if let Some(rect) = self.raw_btn_rect {
                if mouse.column >= rect.x
                    && mouse.column < rect.x + rect.width
                    && mouse.row == rect.y
                {
                    self.view_mode = ViewMode::RawToml;
                    return;
                }
            }
        }

        if self.view_mode == ViewMode::RawToml {
            let inner_area = Rect::new(
                area.x,
                area.y + 1,
                area.width,
                area.height.saturating_sub(1),
            );
            self.raw_editor.handle_mouse(mouse, inner_area);
            return;
        }
        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            let res = state.modal.handle_mouse(mouse);
            match res {
                Some(true) => {
                    let path = state.array_path.clone();
                    let idx = state.record_index;
                    let table = state.modal.to_toml_table();
                    self.edit_mode = EditMode::Idle;
                    let _ = self.update_record_entry(&path, idx, &table);
                }
                Some(false) => {
                    self.edit_mode = EditMode::Idle;
                }
                None => {}
            }
            return;
        }

        match self.edit_mode {
            EditMode::Idle => self.handle_mouse_idle(mouse, area),
            EditMode::Dropdown { .. } => self.handle_mouse_dropdown(mouse, area),
            EditMode::MultiSelect { .. } => self.handle_mouse_multiselect(mouse, area),
            EditMode::SpawnDetail(_) => self.handle_mouse_spawn_modal(mouse, area),
            _ => {}
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        if area.width < 3 || area.height < 2 {
            return;
        }

        self.dropdown_rect = None;

        let val_errors = self.validate_entity();
        let err_suffix = if let Some(err) = val_errors.first() {
            format!("  │  ⚠ {}", err)
        } else {
            String::new()
        };
        let dirty_suffix = if self.dirty || self.raw_editor.dirty {
            " *"
        } else {
            ""
        };
        let info = format!(
            " {} > {}{}{}",
            self.category, self.template_id, dirty_suffix, err_suffix
        );
        let header_style = if val_errors.is_empty() {
            theme::text()
                .fg(theme::PRIMARY)
                .add_modifier(ratatui::style::Modifier::BOLD)
        } else {
            theme::text()
                .fg(theme::WARNING)
                .add_modifier(ratatui::style::Modifier::BOLD)
        };
        buf.set_string(area.x, area.y, &info, header_style);

        // Render Button components for Form and Raw TOML
        let raw_btn = Button::new("Raw TOML (Ctrl+E)", ButtonVariant::Default);
        let form_btn = Button::new("Form", ButtonVariant::Default);
        let right_x = area.x + area.width;
        let raw_x = right_x.saturating_sub(raw_btn.width() + 1);
        let form_x = raw_x.saturating_sub(form_btn.width() + 1);

        let form_state = if self.view_mode == ViewMode::Structured {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        let raw_state = if self.view_mode == ViewMode::RawToml {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };

        if form_x > area.x + (info.len() as u16) + 2 {
            self.form_btn_rect = Some(form_btn.render(buf, form_x, area.y, form_state));
            self.raw_btn_rect = Some(raw_btn.render(buf, raw_x, area.y, raw_state));
        } else {
            self.form_btn_rect = None;
            self.raw_btn_rect = None;
        }

        let inner_area = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );

        if self.view_mode == ViewMode::RawToml {
            self.raw_editor.render(inner_area, buf, !self.muted);
            return;
        }

        if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(area, buf, mouse_pos);
            return;
        }

        self.table.row_errors.clear();

        // 1. TOML Syntax / Schema Errors
        if let Some(ref toml_err) = self.raw_editor.error {
            let msg = toml_err.message.clone();
            for (row_idx, row) in self.table.rows.iter().enumerate() {
                if let Some(meta) = self.row_metadata.get(row_idx) {
                    if meta.is_decoration() {
                        continue;
                    }
                }
                let f_name = row[0].trim();
                if f_name.len() > 1 && msg.contains(f_name) {
                    self.table.row_errors.insert(
                        row_idx,
                        crate::components::table::RowErrorInfo {
                            message: msg.clone(),
                            is_toml: true,
                        },
                    );
                }
            }
        }

        // 2. Semantic Validation Errors (TOML errors take precedence)
        for err in &val_errors {
            if let Some(colon_pos) = err.find(':') {
                let err_field = &err[..colon_pos];
                for (row_idx, row) in self.table.rows.iter().enumerate() {
                    if let Some(meta) = self.row_metadata.get(row_idx) {
                        if meta.is_decoration() {
                            continue;
                        }
                    }
                    let field_name = row[0].trim();
                    if field_name.is_empty() {
                        continue;
                    }
                    let is_match = field_name == err_field
                        || field_name.ends_with(err_field)
                        || err_field.ends_with(field_name)
                        || err_field.split('.').next_back() == Some(field_name);
                    if is_match {
                        self.table.row_errors.entry(row_idx).or_insert_with(|| {
                            crate::components::table::RowErrorInfo {
                                message: err.clone(),
                                is_toml: false,
                            }
                        });
                    }
                }
            }
        }

        let content_lines = area.height.saturating_sub(2) as usize;
        self.table.update_scroll(content_lines);

        self.table.hovered = match self.edit_mode {
            EditMode::Dropdown { .. } | EditMode::SpawnDetail(_) => None,
            _ => mouse_pos.and_then(|(col, row)| {
                let table_top = area.y + 2;
                if row >= table_top
                    && row < table_top + content_lines as u16
                    && col >= area.x
                    && col < area.x + area.width
                {
                    let line = (row - table_top) as usize;
                    let idx = line + self.table.scroll.offset;
                    (idx < self.table.rows.len()).then_some(idx)
                } else {
                    None
                }
            }),
        };
        self.scrollbar = ScrollState {
            offset: self.table.scroll.offset,
            visible_lines: self.table.scroll.visible_lines,
            total_lines: self.table.scroll.total_lines,
        };

        self.table.muted = self.muted;
        let table_area = Rect::new(
            area.x,
            area.y + 1,
            area.width.saturating_sub(1),
            area.height.saturating_sub(2),
        );
        self.rebuild_custom_lines();
        self.table.render_table(table_area, buf);

        let scrollbar_area = Rect::new(
            area.x + area.width - 1,
            area.y + 1,
            1,
            area.height.saturating_sub(2),
        );
        self.scrollbar.render(scrollbar_area, buf);

        match &self.edit_mode {
            EditMode::Text { row, cursor, .. } | EditMode::Number { row, cursor, .. } => {
                self.render_cursor(area, buf, *row, *cursor);
            }
            EditMode::Multiline {
                row,
                cursor,
                scroll,
                ..
            } => {
                self.render_multiline(area, buf, *row, *cursor, *scroll);
            }
            EditMode::Dropdown { row, selection, .. } => {
                // Recompute hover from current mouse_pos so it's render-cycle
                // accurate, not dependent on handle_mouse_dropdown timing.
                if let Some(rect) = self.dropdown_rect {
                    let inner_top = rect.y + 1;
                    let inner_bottom = rect.y + rect.height - 1;
                    self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
                        let inside_inner = col > rect.x
                            && col < rect.x + rect.width - 1
                            && row_pos >= inner_top
                            && row_pos < inner_bottom;
                        if inside_inner {
                            let idx = self.dropdown_scroll + (row_pos - inner_top) as usize;
                            if let EditMode::Dropdown { options, .. } = &self.edit_mode {
                                (idx < options.len()).then_some(idx)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    });
                }
                self.render_dropdown(area, buf, *row, *selection);
            }
            EditMode::MultiSelect { row, selection, .. } => {
                if let Some(rect) = self.dropdown_rect {
                    let inner_top = rect.y + 1;
                    let inner_bottom = rect.y + rect.height - 1;
                    self.dropdown_hovered = mouse_pos.and_then(|(col, row_pos)| {
                        let inside_inner = col > rect.x
                            && col < rect.x + rect.width - 1
                            && row_pos >= inner_top
                            && row_pos < inner_bottom;
                        if inside_inner {
                            let idx = self.dropdown_scroll + (row_pos - inner_top) as usize;
                            if let EditMode::MultiSelect { options, .. } = &self.edit_mode {
                                (idx < options.len()).then_some(idx)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    });
                }
                self.render_multiselect(area, buf, *row, *selection);
            }
            EditMode::Idle | EditMode::SpawnDetail(_) | EditMode::RecordModal(_) => {
                self.dropdown_hovered = None;
            }
        }

        if let Some(ref mut dialog) = self.delete_dialog {
            dialog.render(area, buf, mouse_pos);
        } else if matches!(self.edit_mode, EditMode::SpawnDetail(_)) {
            self.render_spawn_modal(area, buf);
        } else if let EditMode::RecordModal(ref mut state) = self.edit_mode {
            state.modal.render(area, buf, mouse_pos);
        }
    }
}

// ---------------------------------------------------------------------------
// Idle-mode handlers
// ---------------------------------------------------------------------------
impl EntityInspectorScreen {
    fn handle_key_idle(&mut self, key: KeyEvent) {
        if (key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::SUPER))
            && key.modifiers.contains(KeyModifiers::SHIFT)
        {
            match key.code {
                KeyCode::Char('d') | KeyCode::Char('D') => {
                    self.duplicate_entity();
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        if idx > 0 && self.swap_array_entries(&prefix, idx, idx - 1).is_ok() {
                            self.dirty = true;
                            self.load_table();
                            self.table.selected = Some(row.saturating_sub(1));
                        }
                    }
                }
            }
            KeyCode::Down if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        let total = self.get_array_len(&prefix);
                        if idx + 1 < total && self.swap_array_entries(&prefix, idx, idx + 1).is_ok()
                        {
                            self.dirty = true;
                            self.load_table();
                            self.table.selected = Some(row + 1);
                        }
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.table.select_prev();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.table.select_next();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::Left | KeyCode::Char('h') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { .. }) =
                        self.row_metadata.get(row)
                    {
                        self.active_sub_col = self.active_sub_col.saturating_sub(1);
                    }
                }
            }
            KeyCode::Right | KeyCode::Char('l') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col + 1 < columns.len() {
                            self.active_sub_col += 1;
                        }
                    }
                }
            }
            KeyCode::Home => {
                self.table.select_first();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::End => {
                self.table.select_last();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::PageUp => {
                self.table.page_up();
                self.skip_decoration_rows_backward();
                self.clamp_active_sub_col();
            }
            KeyCode::PageDown => {
                self.table.page_down();
                self.skip_decoration_rows_forward();
                self.clamp_active_sub_col();
            }
            KeyCode::Enter => {
                if let Some(row) = self.table.selected {
                    self.start_edit(row);
                }
            }
            KeyCode::Tab => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col + 1 < columns.len() {
                            self.active_sub_col += 1;
                        } else {
                            self.table.select_next();
                            self.skip_decoration_rows_forward();
                            self.active_sub_col = 0;
                        }
                    } else {
                        self.start_edit(row);
                    }
                }
            }
            KeyCode::BackTab => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::SubTableRow { .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col > 0 {
                            self.active_sub_col -= 1;
                        } else {
                            self.table.select_prev();
                            self.skip_decoration_rows_backward();
                            if let Some(sel) = self.table.selected {
                                if let Some(dynamic_form::RowMeta::SubTableRow {
                                    columns: prev_cols,
                                    ..
                                }) = self.row_metadata.get(sel)
                                {
                                    self.active_sub_col = prev_cols.len().saturating_sub(1);
                                }
                            }
                        }
                    }
                }
            }
            KeyCode::Char(' ') if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    if let Some(dynamic_form::RowMeta::Scalar { field, value }) =
                        self.row_metadata.get(row).cloned()
                    {
                        let lower = value.trim().to_lowercase();
                        if lower == "true" || lower == "false" {
                            let new_val = if lower == "true" { "false" } else { "true" };
                            let _ = self.update_registry(&field, new_val);
                            self.dirty = true;
                            self.load_table();
                            self.table.selected = Some(row);
                        }
                    }
                }
            }
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char('a')
                if !has_action_modifier(&key) =>
            {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        match self.add_array_entry(&prefix, idx) {
                            Ok(_) => {
                                self.dirty = true;
                                self.load_table();
                                self.table.selected = Some(row);
                            }
                            Err(e) => {
                                tracing::error!("failed to add array entry: {e}");
                            }
                        }
                    }
                }
            }
            KeyCode::Char('-') | KeyCode::Delete if !has_action_modifier(&key) => {
                if let Some(row) = self.table.selected {
                    if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                        if matches!(
                            self.row_metadata.get(row),
                            Some(
                                dynamic_form::RowMeta::SubTableRow { .. }
                                    | dynamic_form::RowMeta::ArrayPrimitiveRow { .. }
                            )
                        ) {
                            match self.remove_array_entry(&prefix, idx) {
                                Ok(_) => {
                                    self.dirty = true;
                                    self.load_table();
                                    if let Some(ref mut sel) = self.table.selected {
                                        if *sel >= self.table.rows.len() {
                                            self.table.selected =
                                                self.table.rows.len().checked_sub(1).or(Some(0));
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("failed to remove array entry: {e}");
                                }
                            }
                        }
                    }
                }
            }
            KeyCode::Char('D') if !has_action_modifier(&key) => {
                if is_raw_content_category(&self.category) {
                    return;
                }
                self.delete_dialog = Some(Dialog::new(
                    crate::theme::DialogTone::Destructive,
                    "Confirm Delete",
                    &format!(
                        "Delete {} \"{}\"?",
                        singularize(&self.category),
                        self.template_id
                    ),
                    &["Cancel".to_string(), "Delete".to_string()],
                ));
            }
            _ => {}
        }
    }

    fn add_array_entry(&mut self, prefix: &str, _index: usize) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_add(&current_toml, prefix)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    fn remove_array_entry(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_remove(&current_toml, prefix, index)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    fn clear_array(&mut self, prefix: &str) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_field_update(&current_toml, prefix, "[]")?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    fn swap_array_entries(&mut self, prefix: &str, i1: usize, i2: usize) -> Result<(), String> {
        if is_raw_content_category(&self.category) {
            return Err("raw content does not support array operations".to_string());
        }
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_array_move(&current_toml, prefix, i1, i2)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        Ok(())
    }

    fn handle_mouse_idle(&mut self, mouse: MouseEvent, area: Rect) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.table.scroll_up(),
            MouseEventKind::ScrollDown => self.table.scroll_down(),
            MouseEventKind::Down(MouseButton::Left) => {
                let row = (mouse.row as usize)
                    .saturating_sub(area.y as usize)
                    .saturating_sub(2)
                    .saturating_add(self.table.scroll.offset);
                if row < self.table.rows.len() {
                    let field = self.table.rows[row][0].clone();

                    // Route clicks on action badges trailing a cell's text.
                    // Mirror the table render rect so a clipped badge is not clickable.
                    let render_rect = Rect::new(
                        area.x,
                        area.y + 1,
                        area.width.saturating_sub(1),
                        area.height.saturating_sub(2),
                    );
                    let x = mouse.column;
                    for span in self.table.badge_spans(row, render_rect) {
                        if x < span.x0 || x >= span.x1 {
                            continue;
                        }
                        match span.kind {
                            BadgeKind::OpenScript => {
                                let (field, val) =
                                    if let Some(dynamic_form::RowMeta::SubTableRow {
                                        array_field,
                                        index,
                                        columns,
                                        values,
                                        ..
                                    }) = self.row_metadata.get(row)
                                    {
                                        let is_primitive = columns.len() == 1
                                            && columns.first().map(|c| c.as_str()) == Some("value");
                                        if is_primitive {
                                            (
                                                format!("{array_field}[{index}]"),
                                                values.first().cloned().unwrap_or_default(),
                                            )
                                        } else {
                                            let mut found = None;
                                            for (c_idx, col) in columns.iter().enumerate() {
                                                let fp = format!("{array_field}[{index}].{col}");
                                                let v =
                                                    values.get(c_idx).cloned().unwrap_or_default();
                                                if dynamic_form::is_script_field(&fp, &v) {
                                                    found = Some((fp, v));
                                                    break;
                                                }
                                            }
                                            found.unwrap_or_else(|| {
                                                (
                                                    format!("{array_field}[{index}].script"),
                                                    String::new(),
                                                )
                                            })
                                        }
                                    } else if let Some(dynamic_form::RowMeta::ArrayPrimitiveRow {
                                        array_field,
                                        index,
                                        value,
                                    }) = self.row_metadata.get(row)
                                    {
                                        (format!("{array_field}[{index}]"), value.clone())
                                    } else {
                                        (
                                            self.table
                                                .rows
                                                .get(row)
                                                .map(|r| r[0].trim().to_string())
                                                .unwrap_or_default(),
                                            self.table
                                                .rows
                                                .get(row)
                                                .map(|r| r[1].trim().to_string())
                                                .unwrap_or_default(),
                                        )
                                    };

                                let script_path = if val.is_empty() {
                                    let rel =
                                        format!("{}/{}.rhai", self.category, self.template_id);
                                    let _ = self.update_registry(&field, &rel);
                                    self.load_table();
                                    self.dirty = true;
                                    self.resolve_script_path(&rel)
                                } else {
                                    self.resolve_script_path(&val)
                                };
                                self.pending_action = super::ScreenAction::LoadScript(script_path);
                                return;
                            }
                            BadgeKind::Edit => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if prefix == "spawns" {
                                        self.open_spawn_detail_modal(idx);
                                        return;
                                    }
                                }
                            }
                            BadgeKind::AddEntry => {
                                let prefix = if let Some(dynamic_form::RowMeta::ArrayHeader {
                                    field,
                                    ..
                                }) = self.row_metadata.get(row)
                                {
                                    field.clone()
                                } else {
                                    field.trim().trim_end_matches("[]").to_string()
                                };
                                let idx = self.get_array_len(&prefix);
                                if let Err(e) = self.add_array_entry(&prefix, idx) {
                                    tracing::error!("add array entry error: {e}");
                                } else {
                                    self.dirty = true;
                                    self.load_table();
                                    if prefix == "spawns" {
                                        self.open_spawn_detail_modal(idx);
                                        return;
                                    }
                                }
                                self.table.selected = Some(row);
                                return;
                            }
                            BadgeKind::Clear => {
                                let prefix = if let Some(dynamic_form::RowMeta::ArrayHeader {
                                    field,
                                    ..
                                }) = self.row_metadata.get(row)
                                {
                                    field.clone()
                                } else {
                                    field.trim().trim_end_matches("[]").to_string()
                                };
                                if let Err(e) = self.clear_array(&prefix) {
                                    tracing::error!("clear array error: {e}");
                                } else {
                                    self.dirty = true;
                                    self.load_table();
                                }
                                self.table.selected = Some(row);
                                return;
                            }
                            BadgeKind::MoveUp => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if idx > 0
                                        && self.swap_array_entries(&prefix, idx, idx - 1).is_ok()
                                    {
                                        self.dirty = true;
                                        self.load_table();
                                        self.table.selected = Some(row.saturating_sub(1));
                                    }
                                    return;
                                }
                            }
                            BadgeKind::MoveDown => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if self.swap_array_entries(&prefix, idx, idx + 1).is_ok() {
                                        self.dirty = true;
                                        self.load_table();
                                        self.table.selected = Some(row + 1);
                                    }
                                    return;
                                }
                            }
                            BadgeKind::Remove => {
                                if let Some((prefix, idx)) = self.get_array_info_at_row(row) {
                                    if let Err(e) = self.remove_array_entry(&prefix, idx) {
                                        tracing::error!("remove array entry error: {e}");
                                    } else {
                                        self.dirty = true;
                                        self.load_table();
                                    }
                                    self.table.selected = Some(row.saturating_sub(1));
                                    return;
                                }
                            }
                        }
                        return;
                    }

                    if let Some(meta) = self.row_metadata.get(row) {
                        if meta.is_decoration() {
                            return;
                        }
                    }

                    let was_already_selected = self.table.selected == Some(row);
                    self.table.selected = Some(row);

                    if let Some(dynamic_form::RowMeta::SubTableRow {
                        col_widths,
                        columns,
                        ..
                    }) = self.row_metadata.get(row)
                    {
                        let rel_x = (x as usize).saturating_sub(area.x as usize);
                        let clicked_col = dynamic_form::sub_table_find_col_at_x(
                            col_widths,
                            rel_x,
                            dynamic_form::TABLE_INDENT,
                        );
                        if clicked_col < columns.len() {
                            self.active_sub_col = clicked_col;
                        }
                    }

                    if was_already_selected {
                        self.start_edit(row);
                    }
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------------------
    // Inline (Text / Number) edit handlers
    // ---------------------------------------------------------------------------
    fn handle_key_inline(&mut self, key: KeyEvent) {
        self.reset_cursor_blink();
        let m = key.modifiers;
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Tab => {
                let current_row = self.table.selected;
                self.commit_edit();
                if let Some(row) = current_row {
                    if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
                        self.row_metadata.get(row)
                    {
                        if self.active_sub_col + 1 < columns.len() {
                            self.active_sub_col += 1;
                            self.start_edit(row);
                        }
                    }
                }
            }

            // Line navigation
            KeyCode::Home => self.cursor_home(),
            KeyCode::End => self.cursor_end(),
            KeyCode::Char('a') if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER => {
                self.cursor_home()
            }
            KeyCode::Char('e') if m == KeyModifiers::CONTROL || m == KeyModifiers::SUPER => {
                self.cursor_end()
            }

            // Word navigation
            KeyCode::Left if m.contains(KeyModifiers::CONTROL) => self.cursor_word_left(),
            KeyCode::Right if m.contains(KeyModifiers::CONTROL) => self.cursor_word_right(),
            KeyCode::Char('b') if m.contains(KeyModifiers::ALT) => self.cursor_word_left(),
            KeyCode::Char('f') if m.contains(KeyModifiers::ALT) => self.cursor_word_right(),

            // Plain arrows
            KeyCode::Left => self.cursor_left(),
            KeyCode::Right => self.cursor_right(),

            // Line deletion
            KeyCode::Backspace if m.contains(KeyModifiers::SUPER) => self.delete_to_home(),
            KeyCode::Delete if m.contains(KeyModifiers::SUPER) => self.delete_to_end(),
            KeyCode::Char('u') if m.contains(KeyModifiers::CONTROL) => self.delete_to_home(),
            KeyCode::Char('k') if m.contains(KeyModifiers::CONTROL) => self.delete_to_end(),

            // Word deletion
            KeyCode::Char('w') if m.contains(KeyModifiers::CONTROL) => self.delete_word_backward(),
            KeyCode::Backspace if m.contains(KeyModifiers::ALT) => self.delete_word_backward(),
            KeyCode::Char('d') if m.contains(KeyModifiers::ALT) => self.delete_word_forward(),

            // Single char deletion
            KeyCode::Backspace => self.backspace_char(),
            KeyCode::Delete => self.delete_char(),

            KeyCode::Char(c) if !has_action_modifier(&key) => self.insert_char(c),
            _ => {}
        }
    }

    fn render_cursor(&mut self, area: Rect, buf: &mut Buffer, row: usize, cursor: usize) {
        let visible_row = row.saturating_sub(self.table.scroll.offset);
        if visible_row >= self.table.scroll.visible_lines {
            return;
        }

        let y = area.y + 1 + 1 + visible_row as u16;
        if y >= area.y + area.height {
            return;
        }

        let (cell_x, c_cursor, max_x) =
            if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
                self.row_metadata.get(row)
            {
                let offset = dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16;
                let w = col_widths.get(self.active_sub_col).copied().unwrap_or(16) as u16;
                let value = self
                    .table
                    .rows
                    .get(row)
                    .and_then(|r| r.get(1))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                (
                    area.x + offset,
                    cursor.min(value.len()),
                    area.x + offset + w,
                )
            } else {
                let base_x = self.table.col_x(1, area) + 1;
                let w = self.table.col_width(1, area);
                let value = self
                    .table
                    .rows
                    .get(row)
                    .and_then(|r| r.get(1))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                (
                    base_x,
                    cursor.min(value.len()),
                    base_x + w.saturating_sub(1),
                )
            };

        let x = cell_x + c_cursor as u16;

        if x >= max_x || x >= area.x + area.width {
            return;
        }

        let show = self.cursor_is_visible();
        if show {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(theme::PRIMARY);
                cell.set_fg(theme::BG);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Multiline edit handlers
// ---------------------------------------------------------------------------
impl EntityInspectorScreen {
    fn handle_key_multiline(&mut self, key: KeyEvent) {
        self.reset_cursor_blink();
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::F(2) => self.commit_edit(),
            KeyCode::Enter => self.multiline_newline(),
            KeyCode::Backspace => self.backspace_char(),
            KeyCode::Delete => self.delete_char(),
            KeyCode::Left => self.cursor_left(),
            KeyCode::Right => self.cursor_right(),
            KeyCode::Home => self.cursor_home(),
            KeyCode::End => self.cursor_end(),
            KeyCode::Up => self.multiline_scroll_up(),
            KeyCode::Down => self.multiline_scroll_down(),
            KeyCode::Char(c) if !has_action_modifier(&key) => self.insert_char(c),
            _ => {}
        }
    }

    fn multiline_scroll_up(&mut self) {
        if let EditMode::Multiline { scroll, .. } = &mut self.edit_mode {
            *scroll = scroll.saturating_sub(1);
        }
    }

    fn multiline_scroll_down(&mut self) {
        if let EditMode::Multiline { scroll, .. } = &mut self.edit_mode {
            *scroll += 1;
        }
    }

    fn render_multiline(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        _row: usize,
        cursor: usize,
        scroll: usize,
    ) {
        let value = match &self.edit_mode {
            EditMode::Multiline { row, .. } => &self.table.rows[*row][1],
            _ => return,
        };

        let box_width = area.width.clamp(20, 60);
        let box_height = area.height.clamp(6, 18);
        let x = area.x + (area.width.saturating_sub(box_width)) / 2;
        let y = area.y + (area.height.saturating_sub(box_height)) / 2;

        let overlay = Rect::new(x, y, box_width, box_height);
        let block = Block::default()
            .title(" Edit (Esc=cancel, F2=save) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::border_accent())
            .style(theme::canvas_style());
        let inner = block.inner(overlay);
        block.render(overlay, buf);

        let inner_width = inner.width.saturating_sub(1) as usize;
        if inner_width == 0 || inner.height < 2 {
            return;
        }

        let lines = wrap_text(value, inner_width);
        let total_lines = lines.len();
        let max_scroll = total_lines.saturating_sub(inner.height as usize);
        let effective_scroll = scroll.min(max_scroll);

        let visible_lines = lines
            .iter()
            .skip(effective_scroll)
            .take(inner.height as usize);

        let cursor_vpos = cursor_visual_pos(value, cursor, inner_width);
        let cursor_visual_row = cursor_vpos.0;
        let cursor_visual_col = cursor_vpos.1;

        let cursor_visible = cursor_visual_row >= effective_scroll
            && cursor_visual_row < effective_scroll + inner.height as usize;

        for (i, line) in visible_lines.enumerate() {
            let y = inner.y + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            buf.set_string(inner.x, y, line, theme::text());
        }

        if cursor_visible {
            let render_row = cursor_visual_row.saturating_sub(effective_scroll);
            let y = inner.y + render_row as u16;
            let x = inner.x + cursor_visual_col as u16;
            if x < inner.x + inner.width && y < inner.y + inner.height {
                let show = self.cursor_is_visible();
                if show {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_bg(theme::PRIMARY);
                        cell.set_fg(theme::BG);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dropdown edit handlers
// ---------------------------------------------------------------------------
impl EntityInspectorScreen {
    fn handle_key_dropdown(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Up | KeyCode::Char('k') => {
                if let EditMode::Dropdown { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            KeyCode::Char(c) if c.is_ascii_alphanumeric() => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    if let Some(pos) = options
                        .iter()
                        .position(|o| o.starts_with(c))
                        .filter(|&p| p != *selection)
                    {
                        *selection = pos;
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_mouse_dropdown(&mut self, mouse: MouseEvent, _area: Rect) {
        let rect = match self.dropdown_rect {
            Some(r) => r,
            None => return,
        };

        let col = mouse.column;
        let row = mouse.row;
        let inside_inner = col > rect.x
            && col < rect.x + rect.width - 1
            && row > rect.y
            && row < rect.y + rect.height - 1;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if inside_inner {
                    if let EditMode::Dropdown {
                        selection, options, ..
                    } = &mut self.edit_mode
                    {
                        let clicked_idx = self.dropdown_scroll + (row - (rect.y + 1)) as usize;
                        if clicked_idx < options.len() {
                            *selection = clicked_idx;
                            self.commit_edit();
                        }
                    }
                } else {
                    self.cancel_edit();
                }
            }
            MouseEventKind::ScrollUp => {
                if let EditMode::Dropdown { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let EditMode::Dropdown {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            _ => {}
        }
    }

    fn render_dropdown(&mut self, area: Rect, buf: &mut Buffer, row: usize, selection: usize) {
        let options = match &self.edit_mode {
            EditMode::Dropdown { options, .. } => options.clone(),
            _ => return,
        };

        if options.is_empty() {
            return;
        }

        let visible_row = row.saturating_sub(self.table.scroll.offset);
        let row_y = area.y + 1 + 1 + visible_row as u16;

        let max_option_len = options.iter().map(|o| o.len()).max().unwrap_or(10);
        let col_width = self.table.col_width(1, area);
        let max_width = ((max_option_len + 7) as u16)
            .max(col_width)
            .max(25)
            .min(area.width.saturating_sub(4));

        let box_height = (options.len() as u16).min(10).saturating_add(2);
        let mut box_y = row_y + 1;
        if box_y + box_height > area.y + area.height {
            box_y = row_y.saturating_sub(box_height);
        }

        let cell_x = if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
            self.row_metadata.get(row)
        {
            area.x
                + dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16
        } else {
            self.table.col_x(1, area) + 1
        };

        let mut box_x = cell_x;
        if box_x + max_width > area.x + area.width {
            box_x = (area.x + area.width).saturating_sub(max_width);
        }
        let overlay = Rect::new(box_x, box_y, max_width, box_height);
        self.dropdown_rect = Some(overlay);

        render_dropdown_box(buf, overlay, theme::border_accent());

        let visible_count = (overlay.height.saturating_sub(2)) as usize;
        let scroll = selection.saturating_sub(visible_count.saturating_sub(1));
        self.dropdown_scroll = scroll;

        for i in 0..visible_count {
            let idx = scroll + i;
            if idx >= options.len() {
                break;
            }
            let y = overlay.y + 1 + i as u16;
            let is_selected = idx == selection;
            let is_hovered = self.dropdown_hovered == Some(idx);
            let highlighted = is_selected || is_hovered;

            if highlighted {
                highlight_dropdown_row(buf, overlay, y);
            }

            let item_style = dropdown_item_style(highlighted);
            let prefix = if is_selected { "▸ " } else { "  " };
            let text = format!("{prefix}{}", options[idx]);
            buf.set_string(overlay.x + 2, y, &text, item_style);
        }
    }

    fn handle_key_multiselect(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.cancel_edit(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Char(' ') => {
                if let EditMode::MultiSelect {
                    selection,
                    options,
                    selected,
                    ..
                } = &mut self.edit_mode
                {
                    if let Some(opt) = options.get(*selection) {
                        if selected.contains(opt) {
                            selected.remove(opt);
                        } else {
                            selected.insert(opt.clone());
                        }
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            KeyCode::Char(c) if c.is_ascii_alphanumeric() => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    if let Some(pos) = options
                        .iter()
                        .position(|o| o.starts_with(c))
                        .filter(|&p| p != *selection)
                    {
                        *selection = pos;
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_mouse_multiselect(&mut self, mouse: MouseEvent, _area: Rect) {
        let rect = match self.dropdown_rect {
            Some(r) => r,
            None => return,
        };

        let col = mouse.column;
        let row = mouse.row;
        let inside_inner = col > rect.x
            && col < rect.x + rect.width - 1
            && row > rect.y
            && row < rect.y + rect.height - 1;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if inside_inner {
                    if let EditMode::MultiSelect {
                        selection,
                        options,
                        selected,
                        ..
                    } = &mut self.edit_mode
                    {
                        let clicked_idx = self.dropdown_scroll + (row - (rect.y + 1)) as usize;
                        if clicked_idx < options.len() {
                            *selection = clicked_idx;
                            let opt = options[clicked_idx].clone();
                            if selected.contains(&opt) {
                                selected.remove(&opt);
                            } else {
                                selected.insert(opt);
                            }
                        }
                    }
                } else {
                    self.commit_edit();
                }
            }
            MouseEventKind::ScrollUp => {
                if let EditMode::MultiSelect { selection, .. } = &mut self.edit_mode {
                    *selection = selection.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let EditMode::MultiSelect {
                    selection, options, ..
                } = &mut self.edit_mode
                {
                    let max = options.len().saturating_sub(1);
                    *selection = (*selection + 1).min(max);
                }
            }
            _ => {}
        }
    }

    fn render_multiselect(&mut self, area: Rect, buf: &mut Buffer, row: usize, selection: usize) {
        let (options, selected) = match &self.edit_mode {
            EditMode::MultiSelect {
                options, selected, ..
            } => (options.clone(), selected.clone()),
            _ => return,
        };

        if options.is_empty() {
            return;
        }

        let visible_row = row.saturating_sub(self.table.scroll.offset);
        let row_y = area.y + 1 + 1 + visible_row as u16;

        let max_option_len = options.iter().map(|o| o.len()).max().unwrap_or(10);
        let col_width = self.table.col_width(1, area);
        let max_width = ((max_option_len + 12) as u16)
            .max(col_width)
            .max(30)
            .min(area.width.saturating_sub(4));

        let box_height = (options.len() as u16).min(10).saturating_add(2);
        let mut box_y = row_y + 1;
        if box_y + box_height > area.y + area.height {
            box_y = row_y.saturating_sub(box_height);
        }

        let cell_x = if let Some(dynamic_form::RowMeta::SubTableRow { col_widths, .. }) =
            self.row_metadata.get(row)
        {
            area.x
                + dynamic_form::sub_table_cell_x(
                    col_widths,
                    self.active_sub_col,
                    dynamic_form::TABLE_INDENT,
                ) as u16
        } else {
            self.table.col_x(1, area) + 1
        };

        let mut box_x = cell_x;
        if box_x + max_width > area.x + area.width {
            box_x = (area.x + area.width).saturating_sub(max_width);
        }
        let overlay = Rect::new(box_x, box_y, max_width, box_height);
        self.dropdown_rect = Some(overlay);

        render_dropdown_box(buf, overlay, theme::border_accent());

        let hint = " Space: toggle ";
        if overlay.width as usize > hint.len() + 4 {
            buf.set_string(overlay.x + 2, overlay.y, hint, theme::border_accent());
        }

        let visible_count = (overlay.height.saturating_sub(2)) as usize;
        let scroll = selection.saturating_sub(visible_count.saturating_sub(1));
        self.dropdown_scroll = scroll;

        for i in 0..visible_count {
            let idx = scroll + i;
            if idx >= options.len() {
                break;
            }
            let y = overlay.y + 1 + i as u16;
            let is_selected = idx == selection;
            let is_hovered = self.dropdown_hovered == Some(idx);
            let highlighted = is_selected || is_hovered;

            if highlighted {
                highlight_dropdown_row(buf, overlay, y);
            }

            let item_style = dropdown_item_style(highlighted);
            let is_checked = selected.contains(&options[idx]);
            let check_mark = if is_checked { "[x] " } else { "[ ] " };
            let prefix = if is_selected { "▸ " } else { "  " };
            let text = format!("{prefix}{check_mark}{}", options[idx]);
            buf.set_string(overlay.x + 2, y, &text, item_style);
        }
    }

    fn handle_key_spawn_modal(&mut self, key: KeyEvent) -> bool {
        self.reset_cursor_blink();
        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return false,
        };

        match key.code {
            KeyCode::Esc => {
                self.edit_mode = EditMode::Idle;
                true
            }
            KeyCode::Tab => {
                state.focused_field = match state.focused_field {
                    SpawnModalField::Label => SpawnModalField::Room,
                    SpawnModalField::Room => SpawnModalField::Description,
                    SpawnModalField::Description => SpawnModalField::AllowedClasses,
                    SpawnModalField::AllowedClasses => SpawnModalField::AllowedRaces,
                    SpawnModalField::AllowedRaces => SpawnModalField::AllowedAlignments,
                    SpawnModalField::AllowedAlignments => SpawnModalField::CancelBtn,
                    SpawnModalField::CancelBtn => SpawnModalField::SaveBtn,
                    SpawnModalField::SaveBtn => SpawnModalField::Label,
                };
                true
            }
            KeyCode::BackTab => {
                state.focused_field = match state.focused_field {
                    SpawnModalField::Label => SpawnModalField::SaveBtn,
                    SpawnModalField::Room => SpawnModalField::Label,
                    SpawnModalField::Description => SpawnModalField::Room,
                    SpawnModalField::AllowedClasses => SpawnModalField::Description,
                    SpawnModalField::AllowedRaces => SpawnModalField::AllowedClasses,
                    SpawnModalField::AllowedAlignments => SpawnModalField::AllowedRaces,
                    SpawnModalField::CancelBtn => SpawnModalField::AllowedAlignments,
                    SpawnModalField::SaveBtn => SpawnModalField::CancelBtn,
                };
                true
            }
            KeyCode::Enter => {
                match state.focused_field {
                    SpawnModalField::CancelBtn => {
                        self.edit_mode = EditMode::Idle;
                    }
                    SpawnModalField::SaveBtn
                    | SpawnModalField::Label
                    | SpawnModalField::Room
                    | SpawnModalField::Description => {
                        self.save_spawn_modal();
                    }
                    SpawnModalField::AllowedClasses
                    | SpawnModalField::AllowedRaces
                    | SpawnModalField::AllowedAlignments => {
                        self.save_spawn_modal();
                    }
                }
                true
            }
            KeyCode::Left => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        state.label_cursor = state.label_cursor.saturating_sub(1);
                    }
                    SpawnModalField::Room => {
                        state.room_cursor = state.room_cursor.saturating_sub(1);
                    }
                    SpawnModalField::Description => {
                        state.desc_cursor = state.desc_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedClasses => {
                        state.class_cursor = state.class_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedRaces => {
                        state.race_cursor = state.race_cursor.saturating_sub(1);
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.alignment_cursor = state.alignment_cursor.saturating_sub(1);
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::CancelBtn;
                    }
                }
                true
            }
            KeyCode::Right => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor < state.label.len() {
                            state.label_cursor += 1;
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor < state.room.len() {
                            state.room_cursor += 1;
                        }
                    }
                    SpawnModalField::Description => {
                        if state.desc_cursor < state.description.len() {
                            state.desc_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedClasses => {
                        if state.class_cursor + 1 < state.class_options.len() {
                            state.class_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedRaces => {
                        if state.race_cursor + 1 < state.race_options.len() {
                            state.race_cursor += 1;
                        }
                    }
                    SpawnModalField::AllowedAlignments => {
                        if state.alignment_cursor + 1 < state.alignment_options.len() {
                            state.alignment_cursor += 1;
                        }
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::SaveBtn;
                    }
                }
                true
            }
            KeyCode::Up => {
                match state.focused_field {
                    SpawnModalField::Label => {}
                    SpawnModalField::Room => state.focused_field = SpawnModalField::Label,
                    SpawnModalField::Description => state.focused_field = SpawnModalField::Room,
                    SpawnModalField::AllowedClasses => {
                        state.focused_field = SpawnModalField::Description
                    }
                    SpawnModalField::AllowedRaces => {
                        state.focused_field = SpawnModalField::AllowedClasses
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.focused_field = SpawnModalField::AllowedRaces
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {
                        state.focused_field = SpawnModalField::AllowedAlignments;
                    }
                }
                true
            }
            KeyCode::Down => {
                match state.focused_field {
                    SpawnModalField::Label => state.focused_field = SpawnModalField::Room,
                    SpawnModalField::Room => state.focused_field = SpawnModalField::Description,
                    SpawnModalField::Description => {
                        state.focused_field = SpawnModalField::AllowedClasses
                    }
                    SpawnModalField::AllowedClasses => {
                        state.focused_field = SpawnModalField::AllowedRaces
                    }
                    SpawnModalField::AllowedRaces => {
                        state.focused_field = SpawnModalField::AllowedAlignments
                    }
                    SpawnModalField::AllowedAlignments => {
                        state.focused_field = SpawnModalField::CancelBtn
                    }
                    SpawnModalField::CancelBtn | SpawnModalField::SaveBtn => {}
                }
                true
            }
            KeyCode::Char(' ') => {
                match state.focused_field {
                    SpawnModalField::AllowedClasses => {
                        if let Some(c) = state.class_options.get(state.class_cursor) {
                            if state.allowed_classes.contains(c) {
                                state.allowed_classes.remove(c);
                            } else {
                                state.allowed_classes.insert(c.clone());
                            }
                        }
                    }
                    SpawnModalField::AllowedRaces => {
                        if let Some(r) = state.race_options.get(state.race_cursor) {
                            if state.allowed_races.contains(r) {
                                state.allowed_races.remove(r);
                            } else {
                                state.allowed_races.insert(r.clone());
                            }
                        }
                    }
                    SpawnModalField::AllowedAlignments => {
                        if let Some(a) = state.alignment_options.get(state.alignment_cursor) {
                            if state.allowed_alignments.contains(a) {
                                state.allowed_alignments.remove(a);
                            } else {
                                state.allowed_alignments.insert(a.clone());
                            }
                        }
                    }
                    SpawnModalField::CancelBtn => {
                        self.edit_mode = EditMode::Idle;
                    }
                    SpawnModalField::SaveBtn => {
                        self.save_spawn_modal();
                    }
                    SpawnModalField::Label => {
                        let idx = state.label_cursor.min(state.label.len());
                        state.label.insert(idx, ' ');
                        state.label_cursor += 1;
                    }
                    SpawnModalField::Room => {
                        let idx = state.room_cursor.min(state.room.len());
                        state.room.insert(idx, ' ');
                        state.room_cursor += 1;
                    }
                    SpawnModalField::Description => {
                        let idx = state.desc_cursor.min(state.description.len());
                        state.description.insert(idx, ' ');
                        state.desc_cursor += 1;
                    }
                }
                true
            }
            KeyCode::Char(c) => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        let idx = state.label_cursor.min(state.label.len());
                        state.label.insert(idx, c);
                        state.label_cursor += 1;
                    }
                    SpawnModalField::Room => {
                        let idx = state.room_cursor.min(state.room.len());
                        state.room.insert(idx, c);
                        state.room_cursor += 1;
                    }
                    SpawnModalField::Description => {
                        let idx = state.desc_cursor.min(state.description.len());
                        state.description.insert(idx, c);
                        state.desc_cursor += 1;
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Backspace => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor > 0 && !state.label.is_empty() {
                            state.label_cursor -= 1;
                            state.label.remove(state.label_cursor);
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor > 0 && !state.room.is_empty() {
                            state.room_cursor -= 1;
                            state.room.remove(state.room_cursor);
                        }
                    }
                    SpawnModalField::Description
                        if state.desc_cursor > 0 && !state.description.is_empty() =>
                    {
                        state.desc_cursor -= 1;
                        state.description.remove(state.desc_cursor);
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Delete => {
                match state.focused_field {
                    SpawnModalField::Label => {
                        if state.label_cursor < state.label.len() {
                            state.label.remove(state.label_cursor);
                        }
                    }
                    SpawnModalField::Room => {
                        if state.room_cursor < state.room.len() {
                            state.room.remove(state.room_cursor);
                        }
                    }
                    SpawnModalField::Description if state.desc_cursor < state.description.len() => {
                        state.description.remove(state.desc_cursor);
                    }
                    _ => {}
                }
                true
            }
            KeyCode::Home => {
                match state.focused_field {
                    SpawnModalField::Label => state.label_cursor = 0,
                    SpawnModalField::Room => state.room_cursor = 0,
                    SpawnModalField::Description => state.desc_cursor = 0,
                    _ => {}
                }
                true
            }
            KeyCode::End => {
                match state.focused_field {
                    SpawnModalField::Label => state.label_cursor = state.label.len(),
                    SpawnModalField::Room => state.room_cursor = state.room.len(),
                    SpawnModalField::Description => state.desc_cursor = state.description.len(),
                    _ => {}
                }
                true
            }
            _ => false,
        }
    }

    fn handle_mouse_spawn_modal(&mut self, mouse: MouseEvent, _area: Rect) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let col = mouse.column;
        let row = mouse.row;

        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return,
        };

        if let Some(r) = state.cancel_btn_rect {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                self.edit_mode = EditMode::Idle;
                return;
            }
        }

        if let Some(r) = state.save_btn_rect {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                self.save_spawn_modal();
                return;
            }
        }

        for (i, r) in state.class_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedClasses;
                state.class_cursor = i;
                if let Some(c) = state.class_options.get(i) {
                    if state.allowed_classes.contains(c) {
                        state.allowed_classes.remove(c);
                    } else {
                        state.allowed_classes.insert(c.clone());
                    }
                }
                return;
            }
        }

        for (i, r) in state.race_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedRaces;
                state.race_cursor = i;
                if let Some(race) = state.race_options.get(i) {
                    if state.allowed_races.contains(race) {
                        state.allowed_races.remove(race);
                    } else {
                        state.allowed_races.insert(race.clone());
                    }
                }
                return;
            }
        }

        for (i, r) in state.alignment_chip_rects.iter().enumerate() {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = SpawnModalField::AllowedAlignments;
                state.alignment_cursor = i;
                if let Some(a) = state.alignment_options.get(i) {
                    if state.allowed_alignments.contains(a) {
                        state.allowed_alignments.remove(a);
                    } else {
                        state.allowed_alignments.insert(a.clone());
                    }
                }
                return;
            }
        }

        for (field, r) in &state.field_rects {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                state.focused_field = *field;
                return;
            }
        }
    }

    fn render_spawn_modal(&mut self, area: Rect, buf: &mut Buffer) {
        let state = match &mut self.edit_mode {
            EditMode::SpawnDetail(s) => s,
            _ => return,
        };

        state.field_rects.clear();
        state.class_chip_rects.clear();
        state.race_chip_rects.clear();
        state.alignment_chip_rects.clear();
        state.cancel_btn_rect = None;
        state.save_btn_rect = None;

        let width = 72.min(area.width.saturating_sub(2)).max(50);
        let height = 23.min(area.height.saturating_sub(2)).max(18);
        let x = area.x + (area.width.saturating_sub(width)) / 2;
        let y = area.y + (area.height.saturating_sub(height)) / 2;
        let modal_area = Rect::new(x, y, width, height);

        let title = format!("Edit Spawn: #{}", state.spawn_index);
        clear_and_fill_modal(modal_area, &title, theme::PRIMARY, buf);

        let inner_x = modal_area.x + 3;
        let inner_w = modal_area.width.saturating_sub(6);
        let field_box_w = (inner_w.saturating_sub(16)).min(48) as usize;
        let mut curr_y = modal_area.y + 2;

        // 1. Text Fields (label, room, description)
        let is_label_focused = state.focused_field == SpawnModalField::Label;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "label",
            &state.label,
            state.label_cursor,
            field_box_w,
            Some("e.g. default_spawn"),
            is_label_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Label,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        let is_room_focused = state.focused_field == SpawnModalField::Room;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "room",
            &state.room,
            state.room_cursor,
            field_box_w,
            Some("room template id"),
            is_room_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Room,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        let is_desc_focused = state.focused_field == SpawnModalField::Description;
        render_modal_text_field(
            buf,
            inner_x,
            curr_y,
            "description",
            &state.description,
            state.desc_cursor,
            field_box_w,
            Some("optional spawn description"),
            is_desc_focused,
        );
        state.field_rects.insert(
            SpawnModalField::Description,
            Rect::new(inner_x, curr_y, inner_w, 1),
        );
        curr_y += 1;

        // BLANK LINE separating text fields from restrictions
        curr_y += 1;

        // 2. Allowed Classes
        let is_classes_focused = state.focused_field == SpawnModalField::AllowedClasses;
        let class_ind = if is_classes_focused { "▸ " } else { "  " };
        let class_hdr_style = if is_classes_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            class_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(inner_x + 2, curr_y, "allowed_classes:", 16, class_hdr_style);
        curr_y += 1;

        let mut chip_x = inner_x + 2;
        for (i, class_name) in state.class_options.iter().enumerate() {
            let is_checked = state.allowed_classes.contains(class_name);
            let is_active = is_classes_focused && state.class_cursor == i;
            let chip_w = 4 + class_name.chars().count() as u16;
            if chip_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                chip_x = inner_x + 2;
            }
            render_checkbox_chip(buf, chip_x, curr_y, class_name, is_checked, is_active);
            state
                .class_chip_rects
                .push(Rect::new(chip_x, curr_y, chip_w, 1));
            chip_x += chip_w + 2;
        }
        curr_y += 1;

        // BLANK LINE separating classes from races
        curr_y += 1;

        // 3. Allowed Races
        let is_races_focused = state.focused_field == SpawnModalField::AllowedRaces;
        let race_ind = if is_races_focused { "▸ " } else { "  " };
        let race_hdr_style = if is_races_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            race_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(inner_x + 2, curr_y, "allowed_races:", 14, race_hdr_style);
        curr_y += 1;

        let mut race_x = inner_x + 2;
        for (i, race_name) in state.race_options.iter().enumerate() {
            let is_checked = state.allowed_races.contains(race_name);
            let is_active = is_races_focused && state.race_cursor == i;
            let chip_w = 4 + race_name.chars().count() as u16;
            if race_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                race_x = inner_x + 2;
            }
            render_checkbox_chip(buf, race_x, curr_y, race_name, is_checked, is_active);
            state
                .race_chip_rects
                .push(Rect::new(race_x, curr_y, chip_w, 1));
            race_x += chip_w + 2;
        }
        curr_y += 1;

        // BLANK LINE separating races from alignments
        curr_y += 1;

        // 4. Allowed Alignments
        let is_align_focused = state.focused_field == SpawnModalField::AllowedAlignments;
        let align_ind = if is_align_focused { "▸ " } else { "  " };
        let align_hdr_style = if is_align_focused {
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG_BRIGHT)
        };
        buf.set_stringn(
            inner_x,
            curr_y,
            align_ind,
            2,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(
            inner_x + 2,
            curr_y,
            "allowed_alignments:",
            19,
            align_hdr_style,
        );
        curr_y += 1;

        let mut align_x = inner_x + 2;
        for (i, align_name) in state.alignment_options.iter().enumerate() {
            let is_checked = state.allowed_alignments.contains(align_name);
            let is_active = is_align_focused && state.alignment_cursor == i;
            let chip_w = 4 + align_name.chars().count() as u16;
            if align_x + chip_w > inner_x + inner_w {
                curr_y += 1;
                align_x = inner_x + 2;
            }
            render_checkbox_chip(buf, align_x, curr_y, align_name, is_checked, is_active);
            state
                .alignment_chip_rects
                .push(Rect::new(align_x, curr_y, chip_w, 1));
            align_x += chip_w + 2;
        }

        // 5. Footer buttons (right-aligned)
        let footer_y = modal_area.y + modal_area.height - 3;
        let cancel_btn = Button::new("Cancel (Esc)", ButtonVariant::Neutral);
        let save_btn = Button::new("Save (Enter)", ButtonVariant::Default);
        let gap = 2u16;

        let buttons_total_w = cancel_btn.width() + gap + save_btn.width();
        let buttons_x = inner_x + inner_w.saturating_sub(buttons_total_w);

        let cancel_state = if state.focused_field == SpawnModalField::CancelBtn {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };
        let save_state = if state.focused_field == SpawnModalField::SaveBtn {
            ButtonState::Active
        } else {
            ButtonState::Inactive
        };

        let cancel_rect = cancel_btn.render(buf, buttons_x, footer_y, cancel_state);
        state.cancel_btn_rect = Some(cancel_rect);

        let save_x = buttons_x + cancel_btn.width() + gap;
        let save_rect = save_btn.render(buf, save_x, footer_y, save_state);
        state.save_btn_rect = Some(save_rect);

        // 6. Centered keyboard navigation hints
        let hint_line = "Tab/Shift+Tab Navigate  •  Space Toggle  •  Enter Save  •  Esc Cancel";
        let hint_len = hint_line.chars().count() as u16;
        let hint_x = modal_area.x + (modal_area.width.saturating_sub(hint_len)) / 2;
        buf.set_string(
            hint_x,
            modal_area.y + modal_area.height - 2,
            hint_line,
            Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
        );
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
        for meta in &self.row_metadata {
            match meta {
                dynamic_form::RowMeta::SubTableRow {
                    array_field,
                    index,
                    columns,
                    values,
                    ..
                } => {
                    let is_primitive =
                        columns.len() == 1 && columns.first().map(|c| c.as_str()) == Some("value");
                    if is_primitive {
                        let fp = format!("{array_field}[{index}]");
                        let val = values.first().map(|s| s.as_str()).unwrap_or("");
                        if (dynamic_form::is_script_field_name(array_field)
                            || val.ends_with(".rhai"))
                            && !val.is_empty()
                        {
                            return Some((fp, self.resolve_script_path(val)));
                        }
                    } else {
                        for (c_idx, col) in columns.iter().enumerate() {
                            let fp = format!("{array_field}[{index}].{col}");
                            let val = values.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                            if (dynamic_form::is_script_field_name(col) || val.ends_with(".rhai"))
                                && !val.is_empty()
                            {
                                return Some((fp, self.resolve_script_path(val)));
                            }
                        }
                    }
                }
                dynamic_form::RowMeta::ArrayPrimitiveRow {
                    array_field,
                    index,
                    value,
                } => {
                    let fp = format!("{array_field}[{index}]");
                    if (dynamic_form::is_script_field_name(array_field) || value.ends_with(".rhai"))
                        && !value.is_empty()
                    {
                        return Some((fp, self.resolve_script_path(value)));
                    }
                }
                dynamic_form::RowMeta::Scalar { field, value }
                    if (dynamic_form::is_script_field_name(field) || value.ends_with(".rhai"))
                        && !value.is_empty() =>
                {
                    return Some((field.clone(), self.resolve_script_path(value)));
                }
                _ => {}
            }
        }
        for row in &self.table.rows {
            let field = row[0].trim();
            let val = row[1].trim();
            if (dynamic_form::is_script_field_name(field) || val.ends_with(".rhai"))
                && !val.is_empty()
            {
                return Some((field.to_string(), self.resolve_script_path(val)));
            }
        }
        for row in &self.table.rows {
            let field = row[0].trim();
            if dynamic_form::is_script_field_name(field) {
                return Some((field.to_string(), self.resolve_script_path("")));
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

    pub fn get_dropdown_options(&self, field: &str) -> Option<Vec<String>> {
        let clean = field.trim().trim_start_matches("  ");
        let last_seg = clean.rsplit('.').next().unwrap_or(clean);
        let base_seg = last_seg.split('[').next().unwrap_or(last_seg);

        match base_seg {
            "item_type" => Some(
                vec![
                    "weapon",
                    "armor",
                    "potion",
                    "scroll",
                    "food",
                    "drink",
                    "container",
                    "key",
                    "quest",
                    "misc",
                    "treasure",
                    "light",
                    "wand",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            ),
            "skill_type" => Some(
                oxide_core::components::skills::SkillType::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "quality" => Some(
                vec!["poor", "standard", "fine", "masterwork"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "ai_mode" => Some(
                vec!["idle", "wander", "patrol", "aggressive", "guard", "flee"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "size" => Some(
                vec!["tiny", "small", "medium", "large", "huge", "giant"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "slot" => Some(
                oxide_core::components::item::EquipmentSlot::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "damage_type" => Some(
                oxide_core::components::combat::DamageType::all()
                    .iter()
                    .map(|d| d.as_str().to_string())
                    .collect(),
            ),
            "range" => Some(
                oxide_core::components::item::WeaponRange::all()
                    .iter()
                    .map(|r| r.as_str().to_string())
                    .collect(),
            ),
            "hands" => Some(
                oxide_core::components::item::WeaponHands::all()
                    .iter()
                    .map(|h| h.as_str().to_string())
                    .collect(),
            ),
            "consumable_kind" => Some(
                oxide_core::components::item::ConsumableKind::all()
                    .iter()
                    .map(|k| k.as_str().to_string())
                    .collect(),
            ),
            "trigger" => Some(vec![
                "on_spawn".to_string(),
                "on_tick".to_string(),
                "on_death".to_string(),
                "on_combat".to_string(),
                "on_interact".to_string(),
            ]),
            "event" => Some(vec![
                "on_hit".to_string(),
                "on_equip".to_string(),
                "on_unequip".to_string(),
                "on_use".to_string(),
                "on_tick".to_string(),
                "on_kill".to_string(),
                "on_death".to_string(),
                "on_damage".to_string(),
            ]),
            "target" => Some(vec![
                "target".to_string(),
                "self".to_string(),
                "room".to_string(),
                "attacker".to_string(),
            ]),
            "condition" => Some(vec![
                "none".to_string(),
                "equipped".to_string(),
                "held".to_string(),
            ]),
            "type" if clean == "type" || clean.ends_with(".type") => {
                Some(vec!["prefix".to_string(), "suffix".to_string()])
            }
            "quality_min" => Some(
                vec!["common", "uncommon", "rare", "epic", "legendary"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "friendly" | "banker" | "wander_area" | "aggro_players" | "is_locked" | "is_opaque"
            | "allow_revive" | "allow_rest" | "allow_combat" | "indoors" | "pvp" | "unique"
            | "two_handed" | "stackable" | "decayable" | "default" | "unlimited" => {
                Some(vec!["true".to_string(), "false".to_string()])
            }
            "race" | "allowed_races" | "aggro_race" => {
                let mut opts: Vec<String> = self.registry.races.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "class" | "allowed_classes" => {
                let mut opts: Vec<String> = self.registry.classes.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "skill" | "skills" => {
                let mut opts: Vec<String> = self.registry.skills.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "trainer_types" => Some(
                oxide_core::components::SkillType::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "allowed_alignments" => Some(
                oxide_core::components::Alignment::ALL
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
            "exclude_weather" => self.registry.weather.as_ref().map(|w| {
                let mut opts: Vec<String> = w.conditions.keys().cloned().collect();
                opts.sort();
                opts
            }),
            "faction" => {
                let mut opts: Vec<String> = self.registry.factions.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "deity" => {
                let mut opts: Vec<String> = self.registry.deities.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "area" => {
                let mut opts: Vec<String> = self.registry.areas.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "stance" => {
                let mut opts: Vec<String> = self.registry.stances.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "set" => {
                let mut opts: Vec<String> = self.registry.sets.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "mob" => {
                let mut opts: Vec<String> = self.registry.mobs.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "item" => {
                let mut opts: Vec<String> = self.registry.items.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            _ => None,
        }
    }

    // end of EntityInspectorScreen
}

// ---------------------------------------------------------------------------
// Spawn Modal Helpers
// ---------------------------------------------------------------------------

fn clear_and_fill_modal(area: Rect, title: &str, border_color: Color, buf: &mut Buffer) {
    Clear.render(area, buf);
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(' ');
                cell.set_style(Style::default().bg(theme::BG_DARK));
            }
        }
    }
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().fg(border_color).bg(theme::BG_DARK))
        .render(area, buf);

    let title_w = title.chars().count() as u16;
    if area.width >= title_w + 2 {
        for cx in (area.x + 1)..(area.x + area.width - 1) {
            if let Some(cell) = buf.cell_mut((cx, area.y)) {
                cell.set_char(' ');
                cell.set_style(Style::default().bg(theme::BG_DARK));
            }
        }
        let title_x = area.x + (area.width - title_w) / 2;
        buf.set_string(
            title_x,
            area.y,
            title,
            Style::default()
                .fg(border_color)
                .bg(theme::BG_DARK)
                .add_modifier(Modifier::BOLD),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_modal_text_field(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    value: &str,
    cursor: usize,
    field_width: usize,
    placeholder: Option<&str>,
    is_focused: bool,
) {
    let label_style = if is_focused {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    let bracket_style = if is_focused {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::HOVER)
    };

    let bg_color = if is_focused {
        theme::BG
    } else {
        theme::BG_DARK
    };

    let text_style = if is_focused {
        Style::default().fg(theme::FG).bg(bg_color)
    } else {
        Style::default().fg(theme::FG_BRIGHT).bg(bg_color)
    };

    let label_str = format!("{:<13}", label);
    buf.set_string(x, y, &label_str, label_style);

    let input_x = x + 13;
    buf.set_string(input_x, y, "[", bracket_style);

    let interior_x = input_x + 1;
    for i in 0..field_width {
        if let Some(cell) = buf.cell_mut((interior_x + i as u16, y)) {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(bg_color));
        }
    }

    let max_chars = field_width.saturating_sub(2);
    let total_chars = value.chars().count();
    let char_cursor = value[..cursor.min(value.len())].chars().count();
    let scroll_offset = if char_cursor >= max_chars {
        char_cursor + 1 - max_chars
    } else {
        0
    };

    if value.is_empty() {
        if let Some(ph) = placeholder {
            let ph_disp: String = ph.chars().take(max_chars).collect();
            buf.set_string(
                interior_x + 1,
                y,
                &ph_disp,
                Style::default().fg(theme::FG_FAINT).bg(bg_color),
            );
        }
    } else {
        let val_disp: String = value.chars().skip(scroll_offset).take(max_chars).collect();
        buf.set_string(interior_x + 1, y, &val_disp, text_style);
    }

    if is_focused {
        let cursor_col = char_cursor.saturating_sub(scroll_offset);
        let cursor_offset = interior_x + 1 + (cursor_col.min(max_chars) as u16);
        if let Some(cell) = buf.cell_mut((cursor_offset, y)) {
            if cursor_col < max_chars && char_cursor < total_chars && !value.is_empty() {
                cell.set_style(
                    Style::default()
                        .fg(theme::BG)
                        .bg(theme::PRIMARY)
                        .add_modifier(Modifier::BOLD),
                );
            } else {
                cell.set_char('█');
                cell.set_style(Style::default().fg(theme::PRIMARY).bg(bg_color));
            }
        }
    }

    buf.set_string(interior_x + field_width as u16, y, "]", bracket_style);
}

fn render_checkbox_chip(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    is_checked: bool,
    is_cursor_active: bool,
) -> u16 {
    let bracket_style = if is_cursor_active {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::HOVER)
    };

    let text_style = if is_cursor_active {
        Style::default()
            .fg(theme::PRIMARY)
            .add_modifier(Modifier::BOLD)
    } else if is_checked {
        Style::default().fg(theme::FG_BRIGHT)
    } else {
        Style::default().fg(theme::FG_MUTED)
    };

    buf.set_string(x, y, "[", bracket_style);

    if let Some(cell) = buf.cell_mut((x + 1, y)) {
        if is_checked {
            cell.set_char('X');
            cell.set_style(
                Style::default()
                    .fg(theme::POSITIVE)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
        } else {
            cell.set_char(' ');
            cell.set_style(Style::default().bg(theme::BG_DARK));
        }
    }

    buf.set_string(x + 2, y, "]", bracket_style);
    buf.set_string(x + 4, y, label, text_style);

    4 + label.chars().count() as u16
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------
/// Parse category content as that category's template type.
///
/// Returns `None` for categories without a parseable template type
/// (`motd`, `banner`, unknown). Both the structured save path and the raw
/// editor share this mapping so their coverage cannot drift.
fn try_parse_category(category: &str, content: &str) -> Option<Result<(), toml::de::Error>> {
    let parsed: Result<(), toml::de::Error> = match category {
        "items" => toml::from_str::<oxide_core::templates::ItemTemplate>(content).map(|_| ()),
        "mobs" => toml::from_str::<oxide_core::templates::MobTemplate>(content).map(|_| ()),
        "races" => toml::from_str::<oxide_core::templates::RaceTemplate>(content).map(|_| ()),
        "classes" => toml::from_str::<oxide_core::templates::ClassTemplate>(content).map(|_| ()),
        "skills" => toml::from_str::<oxide_core::SkillDef>(content).map(|_| ()),
        "stances" => toml::from_str::<oxide_core::templates::StanceDef>(content).map(|_| ()),
        "sets" => toml::from_str::<oxide_core::templates::SetDef>(content).map(|_| ()),
        "affixes" => toml::from_str::<oxide_core::templates::AffixDef>(content).map(|_| ()),
        "passives" => toml::from_str::<oxide_core::templates::PassiveDef>(content).map(|_| ()),
        "quests" => toml::from_str::<oxide_core::templates::QuestDef>(content).map(|_| ()),
        "recipes" => toml::from_str::<oxide_core::templates::RecipeDef>(content).map(|_| ()),
        "factions" => toml::from_str::<oxide_core::templates::FactionDef>(content).map(|_| ()),
        "areas" => toml::from_str::<oxide_core::templates::AreaTemplate>(content).map(|_| ()),
        "rooms" => toml::from_str::<oxide_core::templates::RoomTemplate>(content).map(|_| ()),
        "shops" => toml::from_str::<oxide_core::templates::ShopTemplate>(content).map(|_| ()),
        "deities" => toml::from_str::<oxide_core::templates::DeityTemplate>(content).map(|_| ()),
        "socials" => toml::from_str::<
            std::collections::HashMap<String, oxide_core::templates::SocialDef>,
        >(content)
        .map(|_| ()),
        "weather" => toml::from_str::<oxide_core::templates::WeatherConfig>(content).map(|_| ()),
        _ => return None,
    };
    Some(parsed)
}

/// Human label for a category's template type, used in validation messages.
fn category_type_label(category: &str) -> Option<&'static str> {
    match category {
        "items" => Some("ItemTemplate"),
        "mobs" => Some("MobTemplate"),
        "races" => Some("RaceTemplate"),
        "classes" => Some("ClassTemplate"),
        "skills" => Some("SkillDef"),
        "stances" => Some("StanceDef"),
        "sets" => Some("SetDef"),
        "affixes" => Some("AffixDef"),
        "passives" => Some("PassiveDef"),
        "quests" => Some("QuestDef"),
        "recipes" => Some("RecipeDef"),
        "factions" => Some("FactionDef"),
        "areas" => Some("AreaTemplate"),
        "rooms" => Some("RoomTemplate"),
        "shops" => Some("ShopTemplate"),
        "deities" => Some("DeityTemplate"),
        "socials" => Some("socials.toml"),
        "weather" => Some("WeatherConfig"),
        _ => None,
    }
}

fn try_deserialize_and_update(
    category: &str,
    template_id: &str,
    content: &str,
    registry: &mut TemplateRegistry,
) -> Result<(), String> {
    match category {
        "items" => {
            let val = toml::from_str::<oxide_core::templates::ItemTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.items.insert(template_id.to_string(), val);
        }
        "mobs" => {
            let val = toml::from_str::<oxide_core::templates::MobTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.mobs.insert(template_id.to_string(), val);
        }
        "races" => {
            let val = toml::from_str::<oxide_core::templates::RaceTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.races.insert(template_id.to_string(), val);
        }
        "classes" => {
            let val = toml::from_str::<oxide_core::templates::ClassTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.classes.insert(template_id.to_string(), val);
        }
        "skills" => {
            let val = toml::from_str::<oxide_core::SkillDef>(content).map_err(|e| e.to_string())?;
            registry.skills.insert(template_id.to_string(), val);
        }
        "stances" => {
            let val = toml::from_str::<oxide_core::templates::StanceDef>(content)
                .map_err(|e| e.to_string())?;
            registry.stances.insert(template_id.to_string(), val);
        }
        "sets" => {
            let val = toml::from_str::<oxide_core::templates::SetDef>(content)
                .map_err(|e| e.to_string())?;
            registry.sets.insert(template_id.to_string(), val);
        }
        "affixes" => {
            let val = toml::from_str::<oxide_core::templates::AffixDef>(content)
                .map_err(|e| e.to_string())?;
            registry.affixes.insert(template_id.to_string(), val);
        }
        "passives" => {
            let val = toml::from_str::<oxide_core::templates::PassiveDef>(content)
                .map_err(|e| e.to_string())?;
            registry.passives.insert(template_id.to_string(), val);
        }
        "quests" => {
            let val = toml::from_str::<oxide_core::templates::QuestDef>(content)
                .map_err(|e| e.to_string())?;
            registry.quests.insert(template_id.to_string(), val);
        }
        "recipes" => {
            let val = toml::from_str::<oxide_core::templates::RecipeDef>(content)
                .map_err(|e| e.to_string())?;
            registry.recipes.insert(template_id.to_string(), val);
        }
        "factions" => {
            let val = toml::from_str::<oxide_core::templates::FactionDef>(content)
                .map_err(|e| e.to_string())?;
            registry.factions.insert(template_id.to_string(), val);
        }
        "areas" => {
            let mut val = toml::from_str::<oxide_core::templates::AreaTemplate>(content)
                .map_err(|e| e.to_string())?;
            if let Some(existing) = registry.areas.get(template_id) {
                val.rooms = existing.rooms.clone();
            }
            registry.areas.insert(template_id.to_string(), val);
        }
        "rooms" => {
            let val = toml::from_str::<oxide_core::templates::RoomTemplate>(content)
                .map_err(|e| e.to_string())?;
            let area_key = registry.areas.iter().find_map(|(aid, a)| {
                if a.rooms.contains_key(template_id) {
                    Some(aid.clone())
                } else {
                    None
                }
            });
            if let Some(ak) = area_key {
                if let Some(area) = registry.areas.get_mut(&ak) {
                    area.rooms.insert(template_id.to_string(), val);
                }
            } else if let Some(area) = registry.areas.get_mut(&val.area) {
                area.rooms.insert(template_id.to_string(), val);
            }
        }
        "shops" => {
            let val = toml::from_str::<oxide_core::templates::ShopTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.shops.insert(template_id.to_string(), val);
        }
        "deities" => {
            let val = toml::from_str::<oxide_core::templates::DeityTemplate>(content)
                .map_err(|e| e.to_string())?;
            registry.deities.insert(template_id.to_string(), val);
        }
        _ => return Err(format!("unsupported category for update: {category}")),
    }
    Ok(())
}

pub fn singularize(s: &str) -> String {
    if let Some(stripped) = s.strip_suffix("ies") {
        format!("{}y", stripped)
    } else if let Some(stripped) = s
        .strip_suffix("ses")
        .or_else(|| s.strip_suffix("xes"))
        .or_else(|| s.strip_suffix("ches"))
        .or_else(|| s.strip_suffix("shes"))
    {
        stripped.to_string()
    } else if s.ends_with('s') && !s.ends_with("ss") {
        s[..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut remaining = line;
        while !remaining.is_empty() {
            let chunk_width = max_width.min(remaining.len());
            let (chunk, rest) = remaining.split_at(chunk_width);
            lines.push(chunk.to_string());
            remaining = rest;
        }
    }
    lines
}

fn cursor_visual_pos(text: &str, cursor: usize, line_width: usize) -> (usize, usize) {
    let prefix = &text[..cursor.min(text.len())];
    let lines_before = prefix.matches('\n').count();
    let last_newline = prefix.rfind('\n');
    let col = match last_newline {
        Some(pos) => prefix.len() - pos - 1,
        None => prefix.len(),
    };
    let visual_row = lines_before + col / line_width;
    let visual_col = col % line_width;
    (visual_row, visual_col)
}

/// Whether a category is a single shared file edited as a whole rather than
/// a per-ID template. Socials/weather are singleton TOML config; motd/banner
/// are plain-text assets. See `config_assets` and `new`.
pub(super) fn is_raw_content_category(category: &str) -> bool {
    matches!(category, "socials" | "weather" | "motd" | "banner")
}

fn parse_array_field(field: &str) -> Option<(String, usize)> {
    let open_bracket = field.find('[')?;
    let close_bracket = field.find(']')?;
    if close_bracket > open_bracket {
        let prefix = field[..open_bracket].to_string();
        let idx_str = &field[open_bracket + 1..close_bracket];
        if idx_str.is_empty() {
            return Some((prefix, 0));
        } else if let Ok(idx) = idx_str.parse::<usize>() {
            return Some((prefix, idx));
        }
    }
    None
}

fn template_exists_in_registry(registry: &TemplateRegistry, category: &str, id: &str) -> bool {
    match category {
        "rooms" => registry.areas.values().any(|a| a.rooms.contains_key(id)),
        "mobs" => registry.mobs.contains_key(id),
        "items" => registry.items.contains_key(id),
        "quests" => registry.quests.contains_key(id),
        "recipes" => registry.recipes.contains_key(id),
        "factions" => registry.factions.contains_key(id),
        "races" => registry.races.contains_key(id),
        "classes" => registry.classes.contains_key(id),
        "areas" => registry.areas.contains_key(id),
        "skills" => registry.skills.contains_key(id),
        "stances" => registry.stances.contains_key(id),
        "sets" => registry.sets.contains_key(id),
        "affixes" => registry.affixes.contains_key(id),
        "passives" => registry.passives.contains_key(id),
        "shops" => registry.shops.contains_key(id),
        "deities" => registry.deities.contains_key(id),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxide_core::templates::{AreaTemplate, ExitTemplate, RoomPortalTemplate, RoomTemplate};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::collections::HashMap;

    fn make_test_inspector(
        rooms: Vec<RoomTemplate>,
        target_room_id: &str,
    ) -> EntityInspectorScreen {
        let mut registry = TemplateRegistry::default();
        let mut area = AreaTemplate {
            id: "starting_vale".to_string(),
            name: "Starting Vale".to_string(),
            description: String::new(),
            rooms: HashMap::new(),
            level_range: Some([1, 10]),
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
        };

        for r in rooms {
            area.rooms.insert(r.id.clone(), r);
        }
        registry.areas.insert("starting_vale".to_string(), area);

        let mut other_area = AreaTemplate {
            id: "other_area".to_string(),
            name: "Other Area".to_string(),
            description: String::new(),
            rooms: HashMap::new(),
            level_range: Some([1, 10]),
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
        };
        other_area.rooms.insert(
            "gate".to_string(),
            RoomTemplate {
                id: "gate".to_string(),
                area: "other_area".to_string(),
                name: "Gate".to_string(),
                description: String::new(),
                exits: HashMap::new(),
                portals: Vec::new(),
                flags: Vec::new(),
                content: Default::default(),
                allow_revive: false,
                no_weather: false,
                exclude_weather: Vec::new(),
                additional_weather: HashMap::new(),
                script: None,
                params: HashMap::new(),
            },
        );
        registry.areas.insert("other_area".to_string(), other_area);

        EntityInspectorScreen::new(
            registry,
            "rooms".to_string(),
            target_room_id.to_string(),
            HashMap::new(),
            None,
            false,
        )
    }

    #[test]
    fn test_validate_room_exits_unqualified_and_qualified() {
        let mut room1 = RoomTemplate {
            id: "room1".to_string(),
            area: "starting_vale".to_string(),
            name: "Room 1".to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };
        room1.exits.insert(
            "north".to_string(),
            ExitTemplate::Simple("room2".to_string()),
        );
        room1.exits.insert(
            "east".to_string(),
            ExitTemplate::Simple("starting_vale:room2".to_string()),
        );
        room1.exits.insert(
            "south".to_string(),
            ExitTemplate::Simple("other_area:gate".to_string()),
        );

        let room2 = RoomTemplate {
            id: "room2".to_string(),
            area: "starting_vale".to_string(),
            name: "Room 2".to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let inspector = make_test_inspector(vec![room1, room2], "room1");
        let errors = inspector.validate_entity();
        assert!(errors.is_empty(), "expected no errors, got: {:?}", errors);
    }

    #[test]
    fn test_validate_room_exits_invalid_destinations() {
        let mut room1 = RoomTemplate {
            id: "room1".to_string(),
            area: "starting_vale".to_string(),
            name: "Room 1".to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };
        room1.exits.insert(
            "north".to_string(),
            ExitTemplate::Simple("nonexistent".to_string()),
        );
        room1.exits.insert(
            "east".to_string(),
            ExitTemplate::Simple("starting_vale:nonexistent".to_string()),
        );
        room1.exits.insert(
            "south".to_string(),
            ExitTemplate::Simple("missing_area:gate".to_string()),
        );

        let inspector = make_test_inspector(vec![room1], "room1");
        let errors = inspector.validate_entity();
        assert_eq!(errors.len(), 3, "expected 3 errors, got: {:?}", errors);
        assert!(errors
            .iter()
            .any(|e| e.contains("exit.north")
                && e.contains("does not exist in area 'starting_vale'")));
        assert!(errors.iter().any(
            |e| e.contains("exit.east") && e.contains("does not exist in area 'starting_vale'")
        ));
        assert!(errors
            .iter()
            .any(|e| e.contains("exit.south")
                && e.contains("references unknown area 'missing_area'")));
    }

    #[test]
    fn test_validate_room_portals() {
        let room1 = RoomTemplate {
            id: "room1".to_string(),
            area: "starting_vale".to_string(),
            name: "Room 1".to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: vec![
                RoomPortalTemplate {
                    keyword: "portal1".to_string(),
                    dest: "other_area:gate".to_string(),
                    description: "A portal".to_string(),
                    flags: Vec::new(),
                },
                RoomPortalTemplate {
                    keyword: "portal2".to_string(),
                    dest: "invalid_area:room".to_string(),
                    description: "Broken portal".to_string(),
                    flags: Vec::new(),
                },
            ],
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let inspector = make_test_inspector(vec![room1], "room1");
        let errors = inspector.validate_entity();
        assert_eq!(errors.len(), 1, "expected 1 error, got: {:?}", errors);
        assert!(
            errors[0].contains("portal[1]")
                && errors[0].contains("references unknown area 'invalid_area'")
        );
    }

    #[test]
    fn ctrl_c_does_not_insert_inline_char_but_bare_c_still_does() {
        let room1 = RoomTemplate {
            id: "room1".to_string(),
            area: "starting_vale".to_string(),
            name: "Room 1".to_string(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };
        let mut inspector = make_test_inspector(vec![room1], "room1");
        inspector.start_edit(0);
        let original = inspector.table.rows[0][1].clone();

        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        inspector.handle_key_inline(ctrl_c);
        assert_eq!(
            inspector.table.rows[0][1], original,
            "Ctrl+C must not insert 'c' into the inline field"
        );

        let bare_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        inspector.handle_key_inline(bare_c);
        assert!(
            inspector.table.rows[0][1].ends_with('c'),
            "bare 'c' must still insert into the inline field"
        );
    }

    #[test]
    fn test_dynamic_form_skill_shows_all_properties_and_open_script_badge() {
        let mut registry = TemplateRegistry::default();
        let mut skill = oxide_core::SkillDef::new(
            "fireball",
            "Fireball",
            "A ball of fire",
            oxide_core::components::skills::SkillType::Magic,
        );
        skill.script = Some("spells/fireball.rhai".to_string());
        registry.skills.insert("fireball".to_string(), skill);

        let inspector = EntityInspectorScreen::new(
            registry,
            "skills".to_string(),
            "fireball".to_string(),
            HashMap::new(),
            Some(std::path::PathBuf::from("/test/content")),
            false,
        );

        let field_names: Vec<String> = inspector
            .table
            .rows
            .iter()
            .map(|r| r[0].trim().to_string())
            .collect();

        // Must contain all properties including optional ones
        assert!(field_names.contains(&"id".to_string()));
        assert!(field_names.contains(&"name".to_string()));
        assert!(field_names.contains(&"description".to_string()));
        assert!(field_names.contains(&"skill_type".to_string()));
        assert!(field_names.contains(&"max_rank".to_string()));
        assert!(field_names.contains(&"level_requirement".to_string()));
        assert!(field_names.contains(&"cooldown_secs".to_string()));
        assert!(field_names.iter().any(|f| f.starts_with("targeting")));
        assert!(field_names.iter().any(|f| f.starts_with("cost")));
        assert!(field_names.contains(&"allowed_classes".to_string()));
        assert!(field_names.contains(&"allowed_races".to_string()));
        assert!(field_names.contains(&"requires_skill".to_string()));
        assert!(field_names.contains(&"must_train".to_string()));
        assert!(field_names.contains(&"trainer_types".to_string()));
        assert!(field_names.contains(&"use_while_fighting".to_string()));
        assert!(field_names.contains(&"use_while_sitting".to_string()));
        assert!(field_names.contains(&"script".to_string()));
        assert!(field_names.contains(&"params".to_string()));

        // The script field row must have BadgeKind::OpenScript
        let script_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "script")
            .expect("script row must exist");
        let badges = inspector
            .table
            .overlays
            .get(script_row_idx)
            .and_then(|o| o.as_ref());
        assert!(badges.is_some(), "script row must have badges");
        assert!(
            badges
                .unwrap()
                .badges
                .iter()
                .any(|b| matches!(b.kind, crate::components::BadgeKind::OpenScript)),
            "script row must have OpenScript badge"
        );
    }

    #[test]
    fn test_open_script_badge_click_emits_load_script_action() {
        let mut registry = TemplateRegistry::default();
        let mut skill = oxide_core::SkillDef::new(
            "chain_lightning",
            "Chain Lightning",
            "Shocking",
            oxide_core::components::skills::SkillType::Magic,
        );
        skill.script = Some("spells/chain_lightning.rhai".to_string());
        registry.skills.insert("chain_lightning".to_string(), skill);

        let mut inspector = EntityInspectorScreen::new(
            registry,
            "skills".to_string(),
            "chain_lightning".to_string(),
            HashMap::new(),
            Some(std::path::PathBuf::from("/workspace/content")),
            false,
        );

        let script_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "script")
            .unwrap();

        // Render table to populate badge render rects
        let render_rect = Rect::new(0, 1, 80, 20);
        let spans = inspector.table.badge_spans(script_row_idx, render_rect);
        let open_script_span = spans
            .iter()
            .find(|s| matches!(s.kind, crate::components::BadgeKind::OpenScript))
            .expect("must have OpenScript badge span");

        // Simulate left click on the badge
        let mouse_event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: open_script_span.x0,
            row: (script_row_idx as u16) + 2,
            modifiers: KeyModifiers::NONE,
        };
        inspector.handle_mouse_idle(mouse_event, Rect::new(0, 0, 80, 24));

        match inspector.take_action() {
            super::super::ScreenAction::LoadScript(p) => {
                assert!(
                    p.ends_with("content/scripts/spells/chain_lightning.rhai"),
                    "unexpected script path: {:?}",
                    p
                );
            }
            other => panic!("expected LoadScript action, got: {:?}", other),
        }
    }

    #[test]
    fn test_dropdown_options_enums_and_registry() {
        let mut registry = TemplateRegistry::default();
        let race: oxide_core::templates::RaceTemplate =
            toml::from_str("id = 'elf'\nname = 'Elf'\ndescription = ''\n").unwrap();
        registry.races.insert("elf".to_string(), race);

        let class: oxide_core::templates::ClassTemplate =
            toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
        registry.classes.insert("mage".to_string(), class);

        let inspector = EntityInspectorScreen::new(
            registry,
            "races".to_string(),
            "elf".to_string(),
            HashMap::new(),
            None,
            false,
        );

        // Enums
        let skill_types = inspector.get_dropdown_options("skill_type").unwrap();
        assert!(skill_types.contains(&"combat".to_string()));
        assert!(skill_types.contains(&"magic".to_string()));

        let damage_types = inspector
            .get_dropdown_options("weapon.damage_type")
            .unwrap();
        assert!(damage_types.contains(&"slash".to_string()));
        assert!(damage_types.contains(&"fire".to_string()));

        let slots = inspector.get_dropdown_options("equipment.slot").unwrap();
        assert!(slots.contains(&"head".to_string()));
        assert!(slots.contains(&"torso".to_string()));

        let ranges = inspector.get_dropdown_options("weapon.range").unwrap();
        assert!(ranges.contains(&"melee".to_string()));
        assert!(ranges.contains(&"ranged".to_string()));

        let hands = inspector.get_dropdown_options("weapon.hands").unwrap();
        assert!(hands.contains(&"one_hand".to_string()));
        assert!(hands.contains(&"two_hand".to_string()));

        let consumables = inspector.get_dropdown_options("consumable_kind").unwrap();
        assert!(consumables.contains(&"potion".to_string()));
        assert!(consumables.contains(&"scroll".to_string()));

        // Registry dynamic foreign keys
        let races = inspector.get_dropdown_options("race").unwrap();
        assert!(races.contains(&"elf".to_string()));
        let allowed_races = inspector.get_dropdown_options("allowed_races").unwrap();
        assert!(allowed_races.contains(&"elf".to_string()));

        let classes = inspector.get_dropdown_options("class").unwrap();
        assert!(classes.contains(&"mage".to_string()));
        let allowed_classes = inspector.get_dropdown_options("allowed_classes").unwrap();
        assert!(allowed_classes.contains(&"mage".to_string()));

        let trainer_types = inspector.get_dropdown_options("trainer_types").unwrap();
        assert!(trainer_types.contains(&"combat".to_string()));

        let alignments = inspector
            .get_dropdown_options("allowed_alignments")
            .unwrap();
        assert!(alignments.contains(&"lawful_good".to_string()));
    }

    #[test]
    fn test_dynamic_form_update_registry() {
        let mut registry = TemplateRegistry::default();
        let skill = oxide_core::SkillDef::new(
            "heal",
            "Heal",
            "Heals wounds",
            oxide_core::components::skills::SkillType::Magic,
        );
        registry.skills.insert("heal".to_string(), skill);

        let mut inspector = EntityInspectorScreen::new(
            registry,
            "skills".to_string(),
            "heal".to_string(),
            HashMap::new(),
            None,
            false,
        );

        // Update description
        inspector
            .update_registry("description", "Restores health points")
            .unwrap();
        assert_eq!(
            inspector.registry.skills.get("heal").unwrap().description,
            "Restores health points"
        );

        // Update level_requirement (number)
        inspector.update_registry("level_requirement", "5").unwrap();
        assert_eq!(
            inspector
                .registry
                .skills
                .get("heal")
                .unwrap()
                .level_requirement,
            5
        );

        // Update must_train (boolean)
        inspector.update_registry("must_train", "true").unwrap();
        assert!(inspector.registry.skills.get("heal").unwrap().must_train);

        // Update script
        inspector
            .update_registry("script", "spells/heal.rhai")
            .unwrap();
        assert_eq!(
            inspector
                .registry
                .skills
                .get("heal")
                .unwrap()
                .script
                .as_deref(),
            Some("spells/heal.rhai")
        );

        // Array operations: add allowed_classes
        inspector.add_array_entry("allowed_classes", 0).unwrap();
        assert_eq!(
            inspector
                .registry
                .skills
                .get("heal")
                .unwrap()
                .allowed_classes
                .len(),
            1
        );
    }

    #[test]
    fn test_sub_table_rendering_and_navigation() {
        let room = RoomTemplate {
            id: "portal_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Portal Room".to_string(),
            description: "A room with portals".to_string(),
            exits: HashMap::new(),
            portals: vec![RoomPortalTemplate {
                keyword: "mirror".to_string(),
                dest: "other_area:gate".to_string(),
                description: "A shimmering obsidian mirror.".to_string(),
                flags: Vec::new(),
            }],
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "portal_room");

        // Find portals header row
        let header_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "portals")
            .expect("portals header row should exist");

        // The following rows are TableTopBorder, SubTableHeader, TableHeaderSep, SubTableRow [0], TableBottomBorder
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx),
            Some(dynamic_form::RowMeta::ArrayHeader { count: 1, .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 1),
            Some(dynamic_form::RowMeta::TableTopBorder { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 2),
            Some(dynamic_form::RowMeta::SubTableHeader { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 3),
            Some(dynamic_form::RowMeta::TableHeaderSep { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 4),
            Some(dynamic_form::RowMeta::SubTableRow { index: 0, .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 5),
            Some(dynamic_form::RowMeta::TableBottomBorder { .. })
        ));

        // Test navigation skipping decoration rows (TopBorder, SubTableHeader, TableHeaderSep)
        inspector.table.selected = Some(header_row_idx);
        let down_event = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
        inspector.handle_key(down_event);

        // Should have skipped all decoration rows directly to SubTableRow!
        assert_eq!(inspector.table.selected, Some(header_row_idx + 4));

        // Test 2D cell navigation on SubTableRow
        assert_eq!(inspector.active_sub_col, 0);

        let right_event = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
        inspector.handle_key(right_event);
        assert_eq!(inspector.active_sub_col, 1);

        let left_event = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
        inspector.handle_key(left_event);
        assert_eq!(inspector.active_sub_col, 0);

        // Test cell editing
        // Move to column for 'keyword'
        if let Some(dynamic_form::RowMeta::SubTableRow { columns, .. }) =
            inspector.row_metadata.get(header_row_idx + 4).cloned()
        {
            let kw_col = columns.iter().position(|c| c == "keyword").unwrap();
            inspector.active_sub_col = kw_col;

            // Start edit via Enter
            let enter_event = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
            inspector.handle_key(enter_event);
            assert!(inspector.is_editing());

            // Type a new character 's'
            let char_event = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE);
            inspector.handle_key(char_event);

            // Commit edit via Enter
            let commit_event = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
            inspector.handle_key(commit_event);
            assert!(!inspector.is_editing());
            assert!(inspector.dirty);

            let room_after = inspector
                .registry
                .areas
                .get("starting_vale")
                .unwrap()
                .rooms
                .get("portal_room")
                .unwrap();
            assert_eq!(room_after.portals[0].keyword, "mirrors");
        }
    }

    #[test]
    fn test_sub_table_add_and_remove() {
        let room = RoomTemplate {
            id: "portal_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Portal Room".to_string(),
            description: "A room with portals".to_string(),
            exits: HashMap::new(),
            portals: vec![RoomPortalTemplate {
                keyword: "mirror".to_string(),
                dest: "other_area:gate".to_string(),
                description: "A shimmering obsidian mirror.".to_string(),
                flags: Vec::new(),
            }],
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "portal_room");

        // Add entry via 'a'
        let header_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "portals")
            .expect("portals header row should exist");

        inspector.table.selected = Some(header_row_idx);
        let add_event = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        inspector.handle_key(add_event);

        let room_after = inspector
            .registry
            .areas
            .get("starting_vale")
            .unwrap()
            .rooms
            .get("portal_room")
            .unwrap();
        assert_eq!(room_after.portals.len(), 2);

        // Remove the second entry via Delete key on that row
        let sub_row_1 = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "[1]")
            .expect("second portal row should exist");
        inspector.table.selected = Some(sub_row_1);

        let del_event = KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE);
        inspector.handle_key(del_event);

        let room_final = inspector
            .registry
            .areas
            .get("starting_vale")
            .unwrap()
            .rooms
            .get("portal_room")
            .unwrap();
        assert_eq!(room_final.portals.len(), 1);
    }

    #[test]
    fn test_primitive_array_table_rendering_and_editing() {
        let room = RoomTemplate {
            id: "flag_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Flag Room".to_string(),
            description: "A room with primitive array flags".to_string(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: vec!["indoors".to_string(), "peaceful".to_string()],
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "flag_room");

        // Find flags header row
        let header_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "flags")
            .expect("flags header row should exist");

        // Array has 2 items -> framed table rows
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx),
            Some(dynamic_form::RowMeta::ArrayHeader { count: 2, .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 1),
            Some(dynamic_form::RowMeta::TableTopBorder { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 2),
            Some(dynamic_form::RowMeta::SubTableHeader { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 3),
            Some(dynamic_form::RowMeta::TableHeaderSep { .. })
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 4),
            Some(dynamic_form::RowMeta::SubTableRow {
                index: 0,
                ref columns,
                ref values,
                ..
            }) if columns == &["value"] && values == &["indoors"]
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 5),
            Some(dynamic_form::RowMeta::SubTableRow {
                index: 1,
                ref columns,
                ref values,
                ..
            }) if columns == &["value"] && values == &["peaceful"]
        ));
        assert!(matches!(
            inspector.row_metadata.get(header_row_idx + 6),
            Some(dynamic_form::RowMeta::TableBottomBorder { .. })
        ));

        // Test editing a primitive array entry
        inspector.table.selected = Some(header_row_idx + 4);
        inspector.active_sub_col = 0;

        // Start edit via Enter
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(inspector.is_editing());

        // Append 'X'
        inspector.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));

        // Commit edit
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!inspector.is_editing());
        assert!(inspector.dirty);

        let room_after = inspector
            .registry
            .areas
            .get("starting_vale")
            .unwrap()
            .rooms
            .get("flag_room")
            .unwrap();
        assert_eq!(room_after.flags[0], "indoorsX");
    }

    #[test]
    fn test_inline_edit_cell_styling_and_cursor() {
        let room = RoomTemplate {
            id: "style_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Style Room".to_string(),
            description: "A room for testing edit style".to_string(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: vec!["indoors".to_string()],
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "style_room");

        // 1. Scalar row edit: edit 'name'
        let name_row = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "name")
            .expect("name row should exist");

        inspector.table.selected = Some(name_row);
        assert_eq!(inspector.table.editing_cell, None);

        // Enter edit mode
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(inspector.is_editing());
        inspector.rebuild_custom_lines();
        assert_eq!(inspector.table.editing_cell, Some((name_row, 1)));

        // Cancel edit
        inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!inspector.is_editing());
        inspector.rebuild_custom_lines();
        assert_eq!(inspector.table.editing_cell, None);

        // 2. SubTableRow edit: edit flags[0]
        let flag_row = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "[0]")
            .expect("flag row 0 should exist");

        inspector.table.selected = Some(flag_row);
        inspector.active_sub_col = 0;

        // Enter edit mode
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(inspector.is_editing());
        inspector.rebuild_custom_lines();

        // The sub_table_row custom line for flag_row should be present in custom_full_row
        let custom_line = inspector.table.custom_full_row.get(&flag_row).unwrap();
        // In the custom line, the span for "indoors" should have theme::edit_cell() style (bg is BG / Black)
        let cell_span = custom_line
            .spans
            .iter()
            .find(|s| s.content.contains("indoors"))
            .expect("span containing indoors should exist");
        assert_eq!(cell_span.style.bg, Some(theme::BG));
        assert_eq!(cell_span.style.fg, Some(theme::FG));
    }

    #[test]
    fn test_area_spawns_sub_table_columns_and_multiselect() {
        let mut registry = TemplateRegistry::default();
        let class_mage: oxide_core::templates::ClassTemplate =
            toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
        let class_warrior: oxide_core::templates::ClassTemplate =
            toml::from_str("id = 'warrior'\nname = 'Warrior'\ndescription = ''\n").unwrap();
        registry.classes.insert("mage".to_string(), class_mage);
        registry
            .classes
            .insert("warrior".to_string(), class_warrior);

        let area = oxide_core::templates::AreaTemplate {
            id: "vale".to_string(),
            name: "The Vale".to_string(),
            description: "A valley".to_string(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![oxide_core::templates::SpawnEntry {
                room: "town_square".to_string(),
                label: "Village Square".to_string(),
                description: "Starting location".to_string(),
                allowed_classes: vec!["mage".to_string()],
                allowed_races: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms: HashMap::new(),
        };
        registry.areas.insert("vale".to_string(), area);

        let mut inspector = EntityInspectorScreen::new(
            registry,
            "areas".to_string(),
            "vale".to_string(),
            HashMap::new(),
            None,
            false,
        );

        // Find spawns sub_table row
        let sub_row_idx = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].trim() == "[0]")
            .expect("spawn row 0 should exist");

        // Verify columns on SubTableRow
        if let Some(dynamic_form::RowMeta::SubTableRow {
            columns, values, ..
        }) = inspector.row_metadata.get(sub_row_idx)
        {
            assert!(columns.contains(&"room".to_string()));
            assert!(columns.contains(&"label".to_string()));
            assert!(columns.contains(&"restrictions".to_string()));

            let restr_col = columns.iter().position(|c| c == "restrictions").unwrap();
            assert_eq!(values[restr_col], "class: mage");

            inspector.table.selected = Some(sub_row_idx);
        } else {
            panic!("expected SubTableRow at sub_row_idx");
        }

        // Press Enter on spawn row -> should open SpawnDetail modal!
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(inspector.is_editing());

        match &mut inspector.edit_mode {
            EditMode::SpawnDetail(state) => {
                assert_eq!(state.label, "Village Square");
                assert_eq!(state.room, "town_square");
                assert!(state.allowed_classes.contains("mage"));
                assert!(!state.allowed_classes.contains("warrior"));
                assert!(state.class_options.contains(&"mage".to_string()));
                assert!(state.class_options.contains(&"warrior".to_string()));

                // Focus AllowedClasses and cursor on warrior
                state.focused_field = SpawnModalField::AllowedClasses;
                state.class_cursor = state
                    .class_options
                    .iter()
                    .position(|c| c == "warrior")
                    .unwrap();
            }
            other => panic!(
                "expected SpawnDetail mode, got discriminant {:?}",
                std::mem::discriminant(other)
            ),
        }

        // Toggle warrior on with Space
        inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));

        // Switch to Save button and press Enter
        if let EditMode::SpawnDetail(ref mut state) = inspector.edit_mode {
            state.focused_field = SpawnModalField::SaveBtn;
        }
        inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!inspector.is_editing());
        assert!(inspector.dirty);

        // Verify that registry now has both mage and warrior in allowed_classes
        let area_after = inspector.registry.areas.get("vale").unwrap();
        assert_eq!(area_after.spawns.len(), 1);
        assert!(area_after.spawns[0]
            .allowed_classes
            .contains(&"mage".to_string()));
        assert!(area_after.spawns[0]
            .allowed_classes
            .contains(&"warrior".to_string()));

        // Verify the sub-table row in the table now displays updated restrictions
        let sub_row_after = &inspector.table.rows[sub_row_idx];
        assert!(sub_row_after[1].contains("mage") && sub_row_after[1].contains("warrior"));
    }

    #[test]
    fn test_spawn_modal_render_and_dropdown_event_options() {
        let mut registry = TemplateRegistry::default();
        let class_mage: oxide_core::templates::ClassTemplate =
            toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
        registry.classes.insert("mage".to_string(), class_mage);

        let area = oxide_core::templates::AreaTemplate {
            id: "vale".to_string(),
            name: "The Vale".to_string(),
            description: "A valley".to_string(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![oxide_core::templates::SpawnEntry {
                room: "town_square".to_string(),
                label: "Village Square".to_string(),
                description: "Starting location".to_string(),
                allowed_classes: vec!["mage".to_string()],
                allowed_races: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms: HashMap::new(),
        };
        registry.areas.insert("vale".to_string(), area);

        let mut inspector = EntityInspectorScreen::new(
            registry,
            "areas".to_string(),
            "vale".to_string(),
            HashMap::new(),
            None,
            false,
        );

        // Verify dropdown options for event, target, condition
        let event_opts = inspector
            .get_dropdown_options("event")
            .expect("event options");
        assert!(event_opts.contains(&"on_hit".to_string()));
        assert!(event_opts.contains(&"on_damage".to_string()));
        assert!(event_opts.contains(&"on_equip".to_string()));

        let target_opts = inspector
            .get_dropdown_options("target")
            .expect("target options");
        assert!(target_opts.contains(&"target".to_string()));
        assert!(target_opts.contains(&"self".to_string()));

        let cond_opts = inspector
            .get_dropdown_options("condition")
            .expect("condition options");
        assert!(cond_opts.contains(&"none".to_string()));
        assert!(cond_opts.contains(&"equipped".to_string()));

        // Open modal
        inspector.open_spawn_detail_modal(0);
        assert!(matches!(inspector.edit_mode, EditMode::SpawnDetail(_)));

        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 30));
        inspector.render(Rect::new(0, 0, 80, 30), &mut buf, None);

        // Find cell containing "mage" in the modal area
        let mut found_mage_cell = false;
        for y in 0..30 {
            for x in 0..75 {
                let cell = buf.cell((x, y)).unwrap();
                if cell.symbol() == "m" {
                    let next_a = buf.cell((x + 1, y)).map(|c| c.symbol()).unwrap_or("");
                    let next_g = buf.cell((x + 2, y)).map(|c| c.symbol()).unwrap_or("");
                    let next_e = buf.cell((x + 3, y)).map(|c| c.symbol()).unwrap_or("");
                    if next_a == "a" && next_g == "g" && next_e == "e" {
                        found_mage_cell = true;
                        // Crucial UX check: checkbox chips must NOT have grey theme::SURFACE background!
                        assert_ne!(cell.style().bg, Some(theme::SURFACE));
                        assert_eq!(cell.style().bg, Some(theme::BG_DARK));
                    }
                }
            }
        }
        assert!(
            found_mage_cell,
            "mage checkbox chip should be rendered in modal"
        );
    }

    #[test]
    fn test_spacebar_toggles_boolean_scalar_row() {
        let room = RoomTemplate {
            id: "revive_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Revive Room".to_string(),
            description: "A room for testing".to_string(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "revive_room");

        // Find allow_revive row
        let revive_row = inspector
            .table
            .rows
            .iter()
            .position(|r| r[0].contains("allow_revive"))
            .expect("allow_revive row must exist");

        inspector.table.selected = Some(revive_row);
        assert_eq!(inspector.table.rows[revive_row][1], "false");

        // Press Space to toggle
        inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(inspector.dirty);
        assert_eq!(inspector.table.rows[revive_row][1], "true");

        let room_check = inspector
            .registry
            .areas
            .get("starting_vale")
            .unwrap()
            .rooms
            .get("revive_room")
            .unwrap();
        assert!(room_check.allow_revive);

        // Press Space again to toggle back
        inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert_eq!(inspector.table.rows[revive_row][1], "false");
        let room_check2 = inspector
            .registry
            .areas
            .get("starting_vale")
            .unwrap()
            .rooms
            .get("revive_room")
            .unwrap();
        assert!(!room_check2.allow_revive);
    }

    #[test]
    fn test_record_modal_opens_and_renders() {
        let room = RoomTemplate {
            id: "portal_room_modal".to_string(),
            area: "starting_vale".to_string(),
            name: "Portal Room".to_string(),
            description: "A room with portals".to_string(),
            exits: HashMap::new(),
            portals: vec![RoomPortalTemplate {
                keyword: "mirror".to_string(),
                dest: "other_area:gate".to_string(),
                description: "A shimmering obsidian mirror.".to_string(),
                flags: Vec::new(),
            }],
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "portal_room_modal");

        // Open the record modal for portals[0]
        inspector.open_record_modal("portals", 0, Some("keyword"));
        assert!(inspector.modal_overlay_active());
        assert!(matches!(inspector.edit_mode, EditMode::RecordModal(_)));

        // Render to buffer and verify title and button elements exist
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        inspector.render(Rect::new(0, 0, 80, 24), &mut buf, None);

        let mut found_save_btn = false;
        for y in 0..24 {
            for x in 0..76 {
                let s0 = buf.cell((x, y)).map(|c| c.symbol()).unwrap_or("");
                let s1 = buf.cell((x + 1, y)).map(|c| c.symbol()).unwrap_or("");
                let s2 = buf.cell((x + 2, y)).map(|c| c.symbol()).unwrap_or("");
                let s3 = buf.cell((x + 3, y)).map(|c| c.symbol()).unwrap_or("");
                if s0 == "S" && s1 == "a" && s2 == "v" && s3 == "e" {
                    found_save_btn = true;
                }
            }
        }
        assert!(
            found_save_btn,
            "Save button should render in RecordModal shell"
        );

        // Press Esc to dismiss
        inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!inspector.modal_overlay_active());
        assert!(matches!(inspector.edit_mode, EditMode::Idle));
    }

    #[test]
    fn test_mode_button_chips_and_mouse_click() {
        let room = RoomTemplate {
            id: "mode_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Mode Room".to_string(),
            description: "Room for testing mode buttons".to_string(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "mode_room");
        assert_eq!(inspector.view_mode, ViewMode::Structured);

        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        inspector.render(area, &mut buf, None);

        let raw_rect = inspector
            .raw_btn_rect
            .expect("raw_btn_rect should be computed");
        let form_rect = inspector
            .form_btn_rect
            .expect("form_btn_rect should be computed");

        // Click on raw button
        inspector.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: raw_rect.x,
                row: raw_rect.y,
                modifiers: KeyModifiers::NONE,
            },
            area,
        );
        assert_eq!(inspector.view_mode, ViewMode::RawToml);

        // Click on form button
        inspector.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: form_rect.x,
                row: form_rect.y,
                modifiers: KeyModifiers::NONE,
            },
            area,
        );
        assert_eq!(inspector.view_mode, ViewMode::Structured);
    }

    #[test]
    fn test_validation_tooltip_does_not_appear_on_table_border() {
        let room = RoomTemplate {
            id: "err_room".to_string(),
            area: "starting_vale".to_string(),
            name: "Error Room".to_string(),
            description: "Room with bad portal".to_string(),
            exits: HashMap::new(),
            portals: vec![RoomPortalTemplate {
                keyword: "mirror".to_string(),
                dest: "nonexistent_area:void".to_string(),
                description: "A bad portal".to_string(),
                flags: Vec::new(),
            }],
            flags: Vec::new(),
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            params: HashMap::new(),
        };

        let mut inspector = make_test_inspector(vec![room], "err_room");
        let val_errors = inspector.validate_entity();
        assert!(
            !val_errors.is_empty(),
            "Room should have validation error for invalid portal"
        );

        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);

        // Render once to populate row_errors
        inspector.render(area, &mut buf, None);
        assert!(!inspector.table.row_errors.is_empty());

        // Make sure no decoration border rows received an error entry
        for (idx, meta) in inspector.row_metadata.iter().enumerate() {
            if meta.is_decoration() {
                assert!(
                    !inspector.table.row_errors.contains_key(&idx),
                    "Decoration border row {} should not have row_errors",
                    idx
                );
            }
        }

        // Select the row that has the error
        let err_row_idx = *inspector.table.row_errors.keys().next().unwrap();
        inspector.table.selected = Some(err_row_idx);

        let buffer_has_tooltip = |b: &Buffer| -> bool {
            for y in 0..area.height {
                for x in 0..area.width.saturating_sub(16) {
                    let mut s = String::new();
                    for dx in 0..16 {
                        if let Some(cell) = b.cell((x + dx, y)) {
                            s.push_str(cell.symbol());
                        }
                    }
                    if s.contains("Validation Error") {
                        return true;
                    }
                }
            }
            false
        };

        // 1. Hover on top border of table (area.y + 1 or area.y)
        let mut buf_border = Buffer::empty(area);
        inspector.render(area, &mut buf_border, Some((area.x + 5, area.y + 1)));
        assert!(
            !buffer_has_tooltip(&buf_border),
            "TooltipPopup should NOT render when mouse is over a table border"
        );

        // 2. Hover directly on the error row
        let mut buf_hover = Buffer::empty(area);
        let row_screen_y = area.y + 2 + err_row_idx as u16;
        if row_screen_y < area.height {
            inspector.render(area, &mut buf_hover, Some((area.x + 10, row_screen_y)));
            assert!(
                buffer_has_tooltip(&buf_hover),
                "TooltipPopup SHOULD render when hovering directly on error row"
            );
        }
    }
}
