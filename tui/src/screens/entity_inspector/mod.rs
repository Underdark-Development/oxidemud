use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use oxide_core::templates::{ExitTemplate, TemplateRegistry};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyEvent, MouseEvent},
    layout::Rect,
};

use super::Screen;
use crate::components::{
    CatalogContext, CommandAction, Dialog, DropdownList, InputFilter, RecordModal, RowErrorInfo,
    ScrollState, Tabs, TabsStyle, TextEditorModal, TextInput,
};
use crate::content::FileMap;

mod config_assets;
pub mod document_model;
pub mod dynamic_form;
mod input;
mod persistence;
pub mod raw_editor;
mod render;
mod validation;

#[cfg(test)]
mod tests;

use document_model::{CmsDocument, FocusTarget, PlacedTarget};
use raw_editor::RawTomlEditor;
pub use raw_editor::ViewMode;
use validation::{template_exists_in_registry, try_deserialize_and_update};

#[derive(Debug, Clone)]
pub struct RecordModalState {
    pub array_path: String,
    pub record_index: usize,
    pub modal: RecordModal,
    pub is_new_entry: bool,
    pub prev_dirty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct HeaderHitRects {
    pub preview_rect: Option<Rect>,
    pub empty_rect: Option<Rect>,
    pub save_rect: Option<Rect>,
    pub mode_tabs_rect: Option<Rect>,
    pub section_tabs_rect: Option<Rect>,
    pub validation_rect: Option<Rect>,
    pub filter_rect: Option<Rect>,
}

pub(super) enum EditMode {
    Idle,
    Inline {
        field: String,
        input: TextInput,
        original: String,
    },
    Multiline {
        field: String,
        modal: Box<TextEditorModal>,
        original: String,
    },
    Dropdown {
        field: String,
        dropdown: DropdownList,
        original: String,
    },
    MultiSelect {
        field: String,
        selection: usize,
        options: Vec<String>,
        labels: Vec<Option<String>>,
        selected: HashSet<String>,
        filter_input: TextInput,
    },
    TagModal {
        field: String,
        modal: Box<RecordModal>,
    },
    ExitModal {
        old_direction: Option<String>,
        modal: Box<RecordModal>,
        prev_dirty: bool,
    },
    RecordModal(Box<RecordModalState>),
}

pub struct EntityInspectorScreen {
    pub(crate) registry: TemplateRegistry,
    pub category: String,
    pub template_id: String,
    /// Original template ID before any unsaved rename (updated only on confirmed save / `mark_clean`).
    pub original_id: String,
    /// Owning area ID when inspecting a room, to avoid cross-area room ID collisions.
    pub area_id: Option<String>,
    pub(crate) display_name: String,
    pub(crate) doc: CmsDocument,
    pub(crate) section_tabs: Tabs<Option<String>>,
    pub(crate) active_section_tab: usize,
    pub(crate) placed_targets: Vec<PlacedTarget>,
    pub(crate) focus_idx: usize,
    pub(crate) preferred_x: Option<u16>,
    pub(crate) hovered_idx: Option<usize>,
    pub(crate) header_rects: HeaderHitRects,
    pub(crate) doc_scroll: ScrollState,
    pub(super) follow_focus: bool,
    pub(crate) field_errors: HashMap<String, RowErrorInfo>,
    pub(crate) last_body_area: Rect,
    pub(crate) last_canvas_area: Rect,
    pub(super) edit_mode: EditMode,
    pub dirty: bool,
    pub(super) cursor_blink_start: Instant,
    pub(super) file_map: FileMap,
    pub deleted: bool,
    pub delete_dialog: Option<Dialog>,
    pub content_path: Option<PathBuf>,
    pub is_draft: bool,
    pub muted: bool,
    pub(super) dropdown_rect: Option<Rect>,
    pub(super) dropdown_hovered: Option<usize>,
    pub(super) dropdown_scroll: usize,
    /// Original file path at construction time, used to detect file relocation.
    pub(super) original_path: Option<PathBuf>,
    pub view_mode: ViewMode,
    pub raw_editor: RawTomlEditor,
    pub pending_action: super::ScreenAction,
    pub mode_tabs: Tabs<ViewMode>,
    pub show_empty_fields: bool,
    pub collapsed_sections: HashSet<String>,
    pub expanded_empty_sections: HashSet<String>,
    pub collapsed_arrays: HashSet<String>,
    pub filter_active: bool,
    pub filter_input: TextInput,
    pub preview_requested: bool,
    pub save_requested: bool,
    pub(super) clean_snapshot: Option<String>,
    pub(super) load_error: Option<String>,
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
        let original_id = template_id.clone();
        let area_id = if category == "rooms" {
            registry
                .areas
                .iter()
                .find_map(|(aid, a)| a.rooms.contains_key(&template_id).then(|| aid.clone()))
        } else {
            None
        };
        let mut screen = EntityInspectorScreen {
            registry,
            category,
            display_name: template_id.clone(),
            original_id,
            area_id,
            template_id,
            doc: CmsDocument::default(),
            section_tabs: Tabs::new(vec!["All".into()], vec![None])
                .with_variant(TabsStyle::CompactUnderline),
            active_section_tab: 0,
            placed_targets: Vec::new(),
            focus_idx: 0,
            preferred_x: None,
            hovered_idx: None,
            header_rects: HeaderHitRects::default(),
            doc_scroll: ScrollState::new(),
            follow_focus: true,
            field_errors: HashMap::new(),
            last_body_area: Rect::default(),
            last_canvas_area: Rect::default(),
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
            view_mode: ViewMode::Structured,
            raw_editor: RawTomlEditor::new(),
            pending_action: super::ScreenAction::None,
            mode_tabs: Tabs::new(
                vec!["Editor".into(), "Raw TOML (Ctrl+E)".into()],
                vec![ViewMode::Structured, ViewMode::RawToml],
            )
            .with_variant(TabsStyle::Chips),
            show_empty_fields: false,
            collapsed_sections: HashSet::new(),
            expanded_empty_sections: HashSet::new(),
            collapsed_arrays: HashSet::new(),
            filter_active: false,
            filter_input: TextInput::new().with_placeholder("filter fields..."),
            preview_requested: false,
            save_requested: false,
            clean_snapshot: None,
            load_error: None,
        };
        screen.load_table();
        if is_raw_content_category(&screen.category)
            && let Ok(path) = screen.resolve_save_path()
            && let Ok(content) = std::fs::read_to_string(&path)
        {
            let mode = if matches!(screen.category.as_str(), "motd" | "banner") {
                raw_editor::Mode::Text
            } else {
                raw_editor::Mode::Toml
            };
            screen.raw_editor = RawTomlEditor::for_mode(mode);
            screen.raw_editor.set_content(&content);
            screen.view_mode = ViewMode::RawToml;
        }
        screen.clean_snapshot = if screen.is_draft {
            None
        } else if is_raw_content_category(&screen.category) {
            Some(screen.raw_editor.to_string_content())
        } else {
            screen.serialize_registry_data().ok()
        };
        screen.original_path = screen.resolve_save_path().ok();
        screen
    }

    /// Replace the raw editor contents for singleton config/text assets
    /// (`socials`, `weather`, `motd`, `banner`) without reading local disk.
    pub fn set_raw_content(&mut self, content: &str) {
        let mode = if matches!(self.category.as_str(), "motd" | "banner") {
            raw_editor::Mode::Text
        } else {
            raw_editor::Mode::Toml
        };
        self.raw_editor = RawTomlEditor::for_mode(mode);
        self.raw_editor.set_content(content);
        self.view_mode = ViewMode::RawToml;
        self.clean_snapshot = Some(self.raw_editor.to_string_content());
        self.recompute_dirty();
    }

    /// Sets the clean baseline snapshot and recomputes [`EntityInspectorScreen::dirty`].
    pub fn set_clean_snapshot(&mut self, snapshot: Option<String>) {
        if is_raw_content_category(&self.category) {
            self.clean_snapshot = snapshot.map(|base| RawTomlEditor::normalize_content(&base));
            if let Some(ref base) = self.clean_snapshot {
                self.raw_editor.set_clean_content(base.clone());
            }
        } else {
            self.clean_snapshot = snapshot;
        }
        self.recompute_dirty();
    }

    /// Marks the current entity state as clean and updates the clean baseline snapshot.
    pub fn mark_clean(&mut self) {
        self.is_draft = false;
        self.original_id = self.template_id.clone();
        self.raw_editor.mark_clean();
        self.clean_snapshot = if is_raw_content_category(&self.category) {
            Some(self.raw_editor.to_string_content())
        } else {
            self.serialize_registry_data().ok()
        };
        self.dirty = false;
    }

    /// Recomputes `dirty` by comparing the current entity/raw buffer to `clean_snapshot`.
    pub fn recompute_dirty(&mut self) {
        if self.is_draft {
            self.dirty = true;
            return;
        }
        if is_raw_content_category(&self.category) {
            let current = self.raw_editor.to_string_content();
            self.dirty = self.clean_snapshot.as_deref() != Some(current.as_str());
            self.raw_editor.dirty = self.dirty;
            return;
        }
        if self.view_mode == ViewMode::RawToml {
            if self.raw_editor.error.is_some() {
                self.dirty = self.raw_editor.dirty;
                return;
            }
            let current = self.raw_editor.to_string_content();
            self.dirty = match self.clean_snapshot.as_deref() {
                Some(base) => !persistence::snapshots_equal(&current, base),
                None => true,
            };
            self.raw_editor.dirty = self.dirty;
            return;
        }
        self.dirty = match (
            self.serialize_registry_data().ok(),
            self.clean_snapshot.as_deref(),
        ) {
            (Some(curr), Some(base)) => !persistence::snapshots_equal(&curr, base),
            _ => true,
        };
    }

    pub fn serialize_from_registry(
        registry: &TemplateRegistry,
        category: &str,
        template_id: &str,
    ) -> Result<String, Box<dyn std::error::Error>> {
        persistence::serialize_template_from_registry(registry, category, template_id)
    }

    /// Rebuilds the structured CMS document and section tabs from the current registry snapshot.
    pub(crate) fn load_table(&mut self) {
        let prev_focus = self.current_focus_target().cloned();
        self.load_error = None;
        if is_raw_content_category(&self.category) {
            let mut summary_table =
                crate::components::Table::new(vec!["Field".into(), "Value".into()]);
            self.load_config_asset(&mut summary_table);
            let mut scalars = Vec::new();
            for row in summary_table.rows {
                scalars.push(document_model::ScalarField {
                    field: row[0].clone(),
                    label: dynamic_form::humanize_key(&row[0]),
                    value: row[1].clone(),
                    is_select: false,
                    is_script: false,
                    unit: None,
                });
            }
            self.display_name = self.template_id.clone();
            self.doc = CmsDocument {
                sections: vec![document_model::CmsSection {
                    id: "asset".to_string(),
                    title: "Config Asset Summary".to_string(),
                    filled: scalars.len(),
                    total: scalars.len(),
                    collapsed: false,
                    blocks: vec![document_model::FormBlock::FieldGrid {
                        heading: None,
                        fields: scalars,
                    }],
                }],
            };
            self.rebuild_section_tabs();
            self.refresh_layout_cache(true);
            return;
        }

        let active_sec_id: Option<String> = self
            .section_tabs
            .data
            .get(self.active_section_tab)
            .and_then(|o| o.clone());
        let mut eff_collapsed = self.collapsed_sections.clone();
        let mut eff_expanded_empty = self.expanded_empty_sections.clone();
        if let Some(ref sec_id) = active_sec_id {
            eff_collapsed.remove(sec_id);
            eff_expanded_empty.insert(sec_id.clone());
        }

        match self.serialize_registry_data() {
            Ok(toml_str) => {
                match toml::from_str::<toml::Table>(&toml_str).map(toml::Value::Table) {
                    Ok(toml_val) => {
                        self.display_name = toml_val
                            .get("name")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| self.template_id.clone());

                        let opts = dynamic_form::FormViewOptions {
                            show_empty_fields: self.show_empty_fields,
                            collapsed_sections: &eff_collapsed,
                            expanded_empty_sections: &eff_expanded_empty,
                            collapsed_arrays: &self.collapsed_arrays,
                            filter: &self.filter_input.text,
                        };
                        self.doc = document_model::build_cms_document(
                            &self.category,
                            &toml_val,
                            &opts,
                            |field| self.get_dropdown_options(field).is_some(),
                        );
                    }
                    Err(e) => {
                        self.doc = CmsDocument::default();
                        self.load_error = Some(format!("Failed to parse TOML: {e}"));
                    }
                }
            }
            Err(e) => {
                self.doc = CmsDocument::default();
                self.load_error = Some(format!("Template not found or serialization failed: {e}"));
            }
        }

        self.rebuild_section_tabs();
        self.refresh_layout_cache(prev_focus.is_none());
        if let Some(ref prev) = prev_focus
            && let Some(pos) = self
                .placed_targets
                .iter()
                .position(|pt| same_focus_identity(&pt.target, prev))
        {
            self.focus_idx = pos;
        }
    }

    pub(crate) fn refresh_layout_cache(&mut self, land_on_first_field: bool) {
        let w = self.last_canvas_area.width.saturating_sub(4).max(76);
        let active_sec_id: Option<String> = self
            .section_tabs
            .data
            .get(self.active_section_tab)
            .and_then(|o| o.clone());
        let is_all_tab = active_sec_id.is_none();
        let (targets, _) = self.layout_document(w, active_sec_id.as_deref(), is_all_tab);
        self.placed_targets = targets;
        if self.placed_targets.is_empty() {
            self.focus_idx = 0;
        } else if land_on_first_field
            && (self.focus_idx == 0
                || matches!(
                    self.placed_targets.get(self.focus_idx).map(|p| &p.target),
                    Some(FocusTarget::SectionHeader { .. }) | None
                ))
        {
            if let Some(first_field) = self
                .placed_targets
                .iter()
                .position(|p| !matches!(p.target, FocusTarget::SectionHeader { .. }))
            {
                self.focus_idx = first_field;
            } else {
                self.focus_idx = 0;
            }
        } else {
            self.focus_idx = self.focus_idx.min(self.placed_targets.len() - 1);
        }
    }

    fn rebuild_section_tabs(&mut self) {
        let mut titles = vec!["All".to_string()];
        let mut data: Vec<Option<String>> = vec![None];
        for sec in &self.doc.sections {
            let short_count = if sec.filled > 0 {
                format!("{} ({})", sec.title, sec.filled)
            } else {
                sec.title.clone()
            };
            titles.push(short_count);
            data.push(Some(sec.id.clone()));
        }
        let max_idx = titles.len().saturating_sub(1);
        self.active_section_tab = self.active_section_tab.min(max_idx);
        let mut tabs = Tabs::new(titles, data).with_variant(TabsStyle::CompactUnderline);
        tabs.select(self.active_section_tab);
        self.section_tabs = tabs;
    }

    pub(crate) fn select_section_tab(&mut self, idx: usize) {
        let max_idx = self.section_tabs.titles.len().saturating_sub(1);
        self.active_section_tab = idx.min(max_idx);
        self.section_tabs.select(self.active_section_tab);
        self.doc_scroll.offset = 0;
        self.focus_idx = 0;
        self.preferred_x = None;
        self.follow_focus = true;
        self.load_table();
        self.refresh_layout_cache(true);
    }

    pub(crate) fn current_focus_target(&self) -> Option<&FocusTarget> {
        self.placed_targets.get(self.focus_idx).map(|p| &p.target)
    }

    #[cfg(test)]
    pub(crate) fn focus_field_by_path(&mut self, field_path: &str) -> bool {
        if let Some(pos) = self.placed_targets.iter().position(|p| match &p.target {
            FocusTarget::Scalar { field, .. }
            | FocusTarget::Prose { field, .. }
            | FocusTarget::Bool { field, .. }
            | FocusTarget::ChipField { field, .. }
            | FocusTarget::ArrayHeader { field, .. } => field == field_path,
            _ => false,
        }) {
            self.focus_idx = pos;
            self.preferred_x = None;
            return true;
        }
        false
    }

    pub(super) fn add_field(
        table: &mut crate::components::Table,
        field: &str,
        value: impl std::fmt::Display,
    ) {
        table.add_row(vec![field.to_string(), value.to_string()]);
    }

    pub(super) fn is_multiline_field(clean_field: &str, value: &str) -> bool {
        clean_field == "description"
            || clean_field.ends_with(".description")
            || clean_field.ends_with(".script")
            || value.contains('\n')
            || value.len() > 50
    }

    pub(super) fn toggle_section(&mut self, id: &str, is_empty_section: bool) {
        let expanded = if is_empty_section && !self.show_empty_fields {
            if self.expanded_empty_sections.contains(id) {
                self.expanded_empty_sections.remove(id);
                self.collapsed_sections.remove(id);
                false
            } else {
                self.expanded_empty_sections.insert(id.to_string());
                self.collapsed_sections.remove(id);
                true
            }
        } else if self.collapsed_sections.contains(id) {
            self.collapsed_sections.remove(id);
            true
        } else {
            self.collapsed_sections.insert(id.to_string());
            false
        };
        self.load_table();
        if expanded
            && self.doc_scroll.visible_lines > 0
            && let Some(header) = self.placed_targets.get(self.focus_idx)
            && let Some(next) = self.placed_targets.get(self.focus_idx + 1)
            && !matches!(next.target, FocusTarget::SectionHeader { .. })
        {
            let bot = (next.rect.y + next.rect.height) as usize;
            if bot > self.doc_scroll.offset + self.doc_scroll.visible_lines {
                self.doc_scroll.offset = bot.saturating_sub(self.doc_scroll.visible_lines);
            }
            let header_top = header.rect.y as usize;
            if self.doc_scroll.offset > header_top {
                self.doc_scroll.offset = header_top;
            }
        }
    }

    pub(super) fn build_dropdown(&self, field: &str, current: &str, anchor: Rect) -> DropdownList {
        let items = self.get_dropdown_items(field).unwrap_or_default();
        let mut options = Vec::with_capacity(items.len());
        let mut labels = Vec::with_capacity(items.len());
        for (id, name) in items {
            options.push(id);
            labels.push(name);
        }
        let base_seg = field
            .trim()
            .trim_start_matches("  ")
            .rsplit('.')
            .next()
            .unwrap_or(field)
            .split('[')
            .next()
            .unwrap_or(field);
        let effective_current = if base_seg == "ai_mode" && current == "aggressive" {
            "aggro"
        } else {
            current
        };
        let sel = options
            .iter()
            .position(|o| o == effective_current)
            .unwrap_or(0);
        let mut dd = DropdownList::new(options, sel, anchor);
        if labels.iter().any(|l| l.is_some()) {
            dd = dd.with_labels(labels);
        }
        dd
    }

    pub(super) fn build_catalog_context(&self) -> CatalogContext {
        let mut classes: Vec<String> = self.registry.classes.keys().cloned().collect();
        classes.sort();
        let mut races: Vec<String> = self.registry.races.keys().cloned().collect();
        races.sort();
        let alignments: Vec<String> = oxide_core::components::Alignment::ALL
            .iter()
            .map(|s| s.to_string())
            .collect();

        let mut rooms = Vec::new();
        let mut room_names = HashMap::new();
        for area in self.registry.areas.values() {
            for (room_id, room) in &area.rooms {
                let full_id = format!("{}:{}", area.id, room_id);
                room_names.insert(full_id.clone(), room.name.clone());
                room_names
                    .entry(room_id.clone())
                    .or_insert_with(|| room.name.clone());
                rooms.push(full_id);
            }
        }
        rooms.sort();

        let mut items: Vec<String> = self.registry.items.keys().cloned().collect();
        items.sort();
        let mut item_names = HashMap::new();
        let mut key_items = Vec::new();
        for (id, item) in &self.registry.items {
            item_names.insert(id.clone(), item.name.clone());
            if item.item_type == "key" {
                key_items.push(id.clone());
            }
        }
        key_items.sort();

        let mut mobs: Vec<String> = self.registry.mobs.keys().cloned().collect();
        mobs.sort();
        let mob_names: HashMap<String, String> = self
            .registry
            .mobs
            .iter()
            .map(|(id, m)| (id.clone(), m.name.clone()))
            .collect();

        let mut skills: Vec<String> = self.registry.skills.keys().cloned().collect();
        skills.sort();
        let skill_names: HashMap<String, String> = self
            .registry
            .skills
            .iter()
            .map(|(id, s)| (id.clone(), s.name.clone()))
            .collect();

        let mut factions: Vec<String> = self.registry.factions.keys().cloned().collect();
        factions.sort();
        let faction_names: HashMap<String, String> = self
            .registry
            .factions
            .iter()
            .map(|(id, f)| (id.clone(), f.name.clone()))
            .collect();

        CatalogContext {
            classes,
            races,
            alignments,
            rooms,
            items,
            mobs,
            skills,
            factions,
            room_names,
            item_names,
            mob_names,
            skill_names,
            faction_names,
            key_items,
        }
    }

    pub(super) fn detect_number_filter(clean_field: &str, value: &str) -> InputFilter {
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
                | "faction_aggro_threshold"
                | "standing"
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
                | "z"
        );
        if is_number || (!value.is_empty() && value.parse::<f64>().is_ok()) {
            InputFilter::Number
        } else {
            InputFilter::Any
        }
    }

    fn reset_cursor_blink(&mut self) {
        self.cursor_blink_start = Instant::now();
    }

    fn cursor_is_visible(&self) -> bool {
        let elapsed = self.cursor_blink_start.elapsed().as_millis();
        (elapsed / 500).is_multiple_of(2)
    }

    pub(crate) fn commit_edit(&mut self) {
        if let EditMode::TagModal { field, modal } = &self.edit_mode {
            let field = field.clone();
            let values: Vec<String> = modal
                .fields
                .first()
                .and_then(|f| match &f.value {
                    crate::components::RecordFieldValue::TagList { tags, .. } => Some(tags.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            self.edit_mode = EditMode::Idle;
            let _ = self.update_primitive_array(&field, &values);
            return;
        }

        if let EditMode::MultiSelect {
            field,
            options,
            selected,
            ..
        } = &self.edit_mode
        {
            let field = field.clone();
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
            self.edit_mode = EditMode::Idle;
            let _ = self.update_primitive_array(&field, &chosen);
            return;
        }

        let (field, new_value, old_value) = match &self.edit_mode {
            EditMode::Idle
            | EditMode::RecordModal(_)
            | EditMode::TagModal { .. }
            | EditMode::ExitModal { .. }
            | EditMode::MultiSelect { .. } => return,
            EditMode::Inline {
                field,
                input,
                original,
            } => (field.clone(), input.text.clone(), original.clone()),
            EditMode::Multiline {
                field,
                modal,
                original,
            } => (field.clone(), modal.text.clone(), original.clone()),
            EditMode::Dropdown {
                field,
                dropdown,
                original,
            } => {
                let val = dropdown
                    .options
                    .get(dropdown.selected)
                    .cloned()
                    .unwrap_or_else(|| original.clone());
                (field.clone(), val, original.clone())
            }
        };

        self.edit_mode = EditMode::Idle;
        if new_value != old_value && self.update_registry(&field, &new_value).is_ok() {
            self.recompute_dirty();
            self.load_table();
        }
    }

    pub(crate) fn update_primitive_array(
        &mut self,
        field_path: &str,
        values: &[String],
    ) -> Result<(), String> {
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml =
            dynamic_form::apply_primitive_array_update(&current_toml, field_path, values)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        self.recompute_dirty();
        self.load_table();
        Ok(())
    }

    pub(crate) fn upsert_exit(
        &mut self,
        old_dir: Option<&str>,
        new_dir: &str,
        exit: &ExitTemplate,
    ) -> Result<(), String> {
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_exit_upsert(&current_toml, old_dir, new_dir, exit)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        self.recompute_dirty();
        self.load_table();
        Ok(())
    }

    pub(crate) fn remove_exit(&mut self, dir: &str) -> Result<(), String> {
        let current_toml = self.serialize_registry_data().map_err(|e| e.to_string())?;
        let updated_toml = dynamic_form::apply_exit_remove(&current_toml, dir)?;
        try_deserialize_and_update(
            &self.category,
            &self.template_id,
            &updated_toml,
            &mut self.registry,
        )?;
        self.recompute_dirty();
        self.load_table();
        Ok(())
    }

    pub fn open_exit_modal(&mut self, existing_dir: Option<&str>) {
        if self.category != "rooms" {
            return;
        }
        let Ok(current_toml) = self.serialize_registry_data() else {
            return;
        };
        let Ok(root) = toml::from_str::<toml::Value>(&current_toml) else {
            return;
        };
        let exits = dynamic_form::extract_room_exits(&root);
        let used: HashSet<String> = exits.iter().map(|e| e.direction.clone()).collect();
        let mut available: Vec<String> = dynamic_form::COMPASS_DIRECTIONS
            .iter()
            .filter(|&&d| !used.contains(d) || existing_dir == Some(d))
            .map(|&d| d.to_string())
            .collect();
        if available.is_empty() {
            available = dynamic_form::COMPASS_DIRECTIONS
                .iter()
                .map(|&d| d.to_string())
                .collect();
        }

        let (title, dir, tpl, old_direction) = if let Some(d) = existing_dir {
            let found = exits
                .iter()
                .find(|e| e.direction == d)
                .map(|e| e.exit.clone())
                .unwrap_or_else(|| ExitTemplate::Simple(String::new()));
            (
                format!("Edit Exit: {d}"),
                d.to_string(),
                found,
                Some(d.to_string()),
            )
        } else {
            let first_dir = available
                .first()
                .cloned()
                .unwrap_or_else(|| "north".to_string());
            (
                "Add Room Exit".to_string(),
                first_dir,
                ExitTemplate::Simple(String::new()),
                None,
            )
        };

        let mut catalog = self.build_catalog_context();
        // Prioritize same-area rooms as bare room_ids, followed by cross-area `area:room_id`.
        let cur_area = root
            .get("area")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| {
                self.registry
                    .areas
                    .iter()
                    .find(|(_, a)| a.rooms.contains_key(&self.template_id))
                    .map(|(aid, _)| aid.clone())
            });
        let mut same_area = Vec::new();
        let mut cross_area = Vec::new();
        for (aid, area) in &self.registry.areas {
            for room_id in area.rooms.keys() {
                if cur_area.as_deref() == Some(aid.as_str()) {
                    if room_id != &self.template_id {
                        same_area.push(room_id.clone());
                    }
                } else {
                    cross_area.push(format!("{aid}:{room_id}"));
                }
            }
        }
        same_area.sort();
        cross_area.sort();
        same_area.extend(cross_area);
        catalog.rooms = same_area;

        let modal = RecordModal::for_exit(title, &dir, &tpl, available, &catalog);
        self.edit_mode = EditMode::ExitModal {
            old_direction,
            modal: Box::new(modal),
            prev_dirty: self.dirty,
        };
    }

    pub fn open_record_modal(
        &mut self,
        array_path: &str,
        record_index: usize,
        initial_field: Option<&str>,
    ) {
        self.open_record_modal_with_rollback(
            array_path,
            record_index,
            initial_field,
            false,
            self.dirty,
        );
    }

    pub fn open_record_modal_with_rollback(
        &mut self,
        array_path: &str,
        record_index: usize,
        initial_field: Option<&str>,
        is_new_entry: bool,
        prev_dirty: bool,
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

        let catalog = self.build_catalog_context();
        let title = format!(
            "Edit {}: #{}",
            dynamic_form::humanize_key(array_path),
            record_index + 1
        );
        let mut modal = RecordModal::from_toml_table_for_array(title, array_path, record, &catalog);
        if let Some(target) = initial_field
            && let Some(pos) = modal.fields.iter().position(|f| f.key == target)
        {
            modal.focused_index = pos;
        }

        self.edit_mode = EditMode::RecordModal(Box::new(RecordModalState {
            array_path: array_path.to_string(),
            record_index,
            modal,
            is_new_entry,
            prev_dirty,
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
        self.recompute_dirty();
        self.load_table();
        Ok(())
    }

    pub(crate) fn resolve_save_path(&self) -> Result<std::path::PathBuf, String> {
        self.resolve_save_path_for_id(&self.template_id)
    }

    pub fn take_action(&mut self) -> super::ScreenAction {
        std::mem::replace(&mut self.pending_action, super::ScreenAction::None)
    }

    pub fn take_preview_request(&mut self) -> bool {
        std::mem::take(&mut self.preview_requested)
    }

    pub fn take_save_request(&mut self) -> bool {
        std::mem::take(&mut self.save_requested)
    }

    pub(super) fn filter_bar_visible(&self) -> bool {
        self.filter_active || !self.filter_input.text.is_empty()
    }

    pub fn commit_inline_and_blur_filter(&mut self) {
        if matches!(self.edit_mode, EditMode::Inline { .. }) {
            self.commit_edit();
        }
        self.filter_active = false;
    }

    pub fn is_editing(&self) -> bool {
        !matches!(self.edit_mode, EditMode::Idle)
            || self.view_mode == ViewMode::RawToml
            || self.filter_active
    }

    pub fn is_inline_typing(&self) -> bool {
        matches!(self.edit_mode, EditMode::Inline { .. })
    }

    pub fn is_collection_focused(&self) -> bool {
        matches!(
            self.current_focus_target(),
            Some(
                FocusTarget::ExitsHeader
                    | FocusTarget::ExitItem { .. }
                    | FocusTarget::ArrayHeader { .. }
                    | FocusTarget::ArrayItem { .. }
            )
        )
    }

    /// True when a full-viewport modal dialog (`render_overlay`) is active.
    pub fn has_modal_dialog(&self) -> bool {
        self.delete_dialog.is_some()
            || matches!(
                self.edit_mode,
                EditMode::Multiline { .. }
                    | EditMode::TagModal { .. }
                    | EditMode::ExitModal { .. }
                    | EditMode::RecordModal(_)
            )
    }

    /// True when a field-anchored floating popup (rendered inside `render_body`) is active.
    pub fn has_floating_popup(&self) -> bool {
        matches!(
            self.edit_mode,
            EditMode::Dropdown { .. } | EditMode::MultiSelect { .. }
        )
    }

    pub(crate) fn is_modal_edit(&self) -> bool {
        Screen::modal_overlay_active(self)
    }

    pub(super) fn recompute_field_errors(&mut self, val_errors: &[String]) {
        self.field_errors.clear();
        // 1. TOML syntax/schema error
        if let Some(ref toml_err) = self.raw_editor.error {
            let msg = toml_err.message.clone();
            for sec in &self.doc.sections {
                for block in &sec.blocks {
                    match block {
                        document_model::FormBlock::FieldGrid { fields, .. } => {
                            for f in fields {
                                if f.field.len() > 1 && msg.contains(&f.field) {
                                    self.field_errors.insert(
                                        f.field.clone(),
                                        RowErrorInfo {
                                            message: msg.clone(),
                                            is_toml: true,
                                        },
                                    );
                                }
                            }
                        }
                        document_model::FormBlock::Prose(p)
                            if p.field.len() > 1 && msg.contains(&p.field) =>
                        {
                            self.field_errors.insert(
                                p.field.clone(),
                                RowErrorInfo {
                                    message: msg.clone(),
                                    is_toml: true,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
        // 2. Semantic validation errors
        for err in val_errors {
            if let Some(colon_pos) = err.find(':') {
                let err_field = err[..colon_pos].trim();
                self.field_errors
                    .entry(err_field.to_string())
                    .or_insert_with(|| RowErrorInfo {
                        message: err.clone(),
                        is_toml: false,
                    });
                // Normalize `exit.<dir>` to `exits.<dir>` for ExitsCollection rows.
                if let Some(dir) = err_field.strip_prefix("exit.") {
                    self.field_errors
                        .entry(format!("exits.{dir}"))
                        .or_insert_with(|| RowErrorInfo {
                            message: err.clone(),
                            is_toml: false,
                        });
                }
            }
        }
    }

    pub(super) fn get_array_len(&self, prefix: &str) -> usize {
        for sec in &self.doc.sections {
            for block in &sec.blocks {
                if let document_model::FormBlock::ObjectCollection(coll) = block
                    && coll.field == prefix
                {
                    return coll.count;
                }
            }
        }
        0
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
                EditMode::Multiline { .. }
                    | EditMode::Dropdown { .. }
                    | EditMode::MultiSelect { .. }
                    | EditMode::TagModal { .. }
                    | EditMode::ExitModal { .. }
                    | EditMode::RecordModal(_)
            )
    }

    fn is_editing(&self) -> bool {
        EntityInspectorScreen::is_editing(self)
    }

    fn unsaved_count(&self) -> usize {
        if self.dirty { 1 } else { 0 }
    }

    fn syntax_error_count(&self) -> usize {
        if let Some(ref err) = self.raw_editor.error {
            if !err.message.is_empty() { 1 } else { 0 }
        } else {
            0
        }
    }

    fn validation_error_count(&self) -> usize {
        self.validate_entity().len()
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.handle_key_inner(key)
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        self.handle_command_action_inner(action)
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        self.handle_mouse_inner(mouse, area)
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let body_mouse = if self.has_modal_dialog() {
            None
        } else {
            mouse_pos
        };
        self.render_body(area, buf, body_mouse);
        self.render_overlay(area, buf, mouse_pos);
    }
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

/// Whether a category is a single shared file edited as a whole rather than
/// a per-ID template. Socials/weather are singleton TOML config; motd/banner
/// are plain-text assets. See `config_assets` and `new`.
pub(super) fn is_raw_content_category(category: &str) -> bool {
    matches!(
        category,
        "rules" | "socials" | "weather" | "reserved_names" | "motd" | "banner"
    )
}

fn same_focus_identity(a: &FocusTarget, b: &FocusTarget) -> bool {
    match (a, b) {
        (
            FocusTarget::SectionHeader { section_id: sa, .. },
            FocusTarget::SectionHeader { section_id: sb, .. },
        ) => sa == sb,
        (FocusTarget::Scalar { field: fa, .. }, FocusTarget::Scalar { field: fb, .. })
        | (FocusTarget::Prose { field: fa, .. }, FocusTarget::Prose { field: fb, .. })
        | (FocusTarget::Bool { field: fa, .. }, FocusTarget::Bool { field: fb, .. })
        | (FocusTarget::ChipField { field: fa, .. }, FocusTarget::ChipField { field: fb, .. })
        | (
            FocusTarget::ArrayHeader { field: fa, .. },
            FocusTarget::ArrayHeader { field: fb, .. },
        ) => fa == fb,
        (FocusTarget::ExitsHeader, FocusTarget::ExitsHeader) => true,
        (FocusTarget::ExitItem { direction: da }, FocusTarget::ExitItem { direction: db }) => {
            da == db
        }
        (
            FocusTarget::ArrayItem {
                array_field: fa,
                index: ia,
                ..
            },
            FocusTarget::ArrayItem {
                array_field: fb,
                index: ib,
                ..
            },
        ) => fa == fb && ia == ib,
        _ => false,
    }
}
