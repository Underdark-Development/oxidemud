use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use oxide_core::templates::TemplateRegistry;
use ratatui::{
    buffer::Buffer,
    crossterm::event::KeyEvent,
    crossterm::event::MouseEvent,
    layout::{Constraint, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::Screen;
use crate::components::{
    CatalogContext, Chip, CommandAction, Dialog, InputFilter, RecordModal, ScrollState, Table,
    Tabs, TabsStyle, TextEditorAction, TextEditorModal, TextInput,
};
use crate::content::FileMap;

mod config_assets;
pub mod dynamic_form;
mod input;
mod persistence;
pub mod raw_editor;
mod render;
mod validation;

#[cfg(test)]
mod tests;

use raw_editor::{RawTomlEditor, ViewMode};
use validation::{template_exists_in_registry, try_deserialize_and_update};

#[derive(Debug, Clone)]
pub struct RecordModalState {
    pub array_path: String,
    pub record_index: usize,
    pub modal: RecordModal,
    pub is_new_entry: bool,
    pub prev_dirty: bool,
}

pub(super) enum EditMode {
    Idle,
    Inline {
        row: usize,
        input: TextInput,
        original: String,
    },
    Multiline {
        row: usize,
        modal: Box<TextEditorModal>,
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
    TagModal {
        field: String,
        modal: Box<RecordModal>,
    },
    RecordModal(Box<RecordModalState>),
}

pub struct EntityInspectorScreen {
    pub(crate) registry: TemplateRegistry,
    pub category: String,
    pub template_id: String,
    pub(super) table: Table,
    pub(super) scrollbar: ScrollState,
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
    pub row_metadata: Vec<dynamic_form::RowMeta>,
    pub view_mode: ViewMode,
    pub raw_editor: RawTomlEditor,
    pub pending_action: super::ScreenAction,
    pub mode_tabs: Tabs<ViewMode>,
    pub mode_tabs_rect: Option<Rect>,
    pub show_empty_fields: bool,
    pub collapsed_sections: HashSet<String>,
    pub expanded_empty_sections: HashSet<String>,
    pub collapsed_arrays: HashSet<String>,
    pub show_empty_chip_rect: Option<Rect>,
    pub last_table_width: u16,
    pub filter_active: bool,
    pub filter_input: TextInput,
    pub(super) clean_snapshot: Option<String>,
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
            view_mode: ViewMode::Structured,
            raw_editor: RawTomlEditor::new(),
            pending_action: super::ScreenAction::None,
            mode_tabs: Tabs::new(
                vec!["Form".into(), "Raw TOML (Ctrl+E)".into()],
                vec![ViewMode::Structured, ViewMode::RawToml],
            )
            .with_variant(TabsStyle::Chips),
            mode_tabs_rect: None,
            show_empty_fields: false,
            collapsed_sections: HashSet::new(),
            expanded_empty_sections: HashSet::new(),
            collapsed_arrays: HashSet::new(),
            show_empty_chip_rect: None,
            last_table_width: 60,
            filter_active: false,
            filter_input: TextInput::new().with_placeholder("filter fields..."),
            clean_snapshot: None,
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
        self.clean_snapshot = snapshot;
        if is_raw_content_category(&self.category) {
            if let Some(ref base) = self.clean_snapshot {
                self.raw_editor.set_clean_content(base.clone());
            }
        }
        self.recompute_dirty();
    }

    /// Marks the current entity state as clean and updates the clean baseline snapshot.
    pub fn mark_clean(&mut self) {
        self.is_draft = false;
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

    fn load_table(&mut self) {
        let mut table = Table::new(vec!["Field".into(), "Value".into()]);

        if is_raw_content_category(&self.category) {
            self.load_config_asset(&mut table);
            self.row_metadata.clear();
        } else {
            match self.serialize_registry_data() {
                Ok(toml_str) => match toml_str.parse::<toml::Value>() {
                    Ok(toml_val) => {
                        let opts = dynamic_form::FormViewOptions {
                            show_empty_fields: self.show_empty_fields,
                            collapsed_sections: &self.collapsed_sections,
                            expanded_empty_sections: &self.expanded_empty_sections,
                            collapsed_arrays: &self.collapsed_arrays,
                            filter: &self.filter_input.text,
                        };
                        self.row_metadata = dynamic_form::populate_dynamic_table_with_options(
                            &mut table,
                            &self.category,
                            &toml_val,
                            true,
                            &opts,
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
            .enumerate()
            .filter(|(i, _)| {
                !matches!(
                    self.row_metadata.get(*i),
                    Some(dynamic_form::RowMeta::SectionHeader { .. })
                )
            })
            .map(|(_, r)| UnicodeWidthStr::width(r[0].as_str()))
            .max()
            .unwrap_or(20);
        // +1 for the leading cell space, +2 for the row-symbol prefix inside col 0.
        let first_col_width = (max_field_len as u16 + 3).clamp(20, 32);
        table.column_widths = vec![Constraint::Length(first_col_width), Constraint::Fill(1)];

        if table.rows.is_empty() {
            let msg = if self.filter_input.text.trim().is_empty() {
                "template not found".to_string()
            } else {
                format!("no fields matching \"{}\"", self.filter_input.text.trim())
            };
            table.add_row(vec!["message".into(), msg]);
        }

        let prev_selected = self.table.selected;
        table.selected = prev_selected
            .map(|s| s.min(table.rows.len().saturating_sub(1)))
            .or(Some(0));
        self.table = table;
        if prev_selected.is_none() {
            // Land initial selection on the first actual field rather than a SectionHeader
            for _ in 0..self.table.rows.len() {
                if let Some(sel) = self.table.selected {
                    if matches!(
                        self.row_metadata.get(sel),
                        Some(dynamic_form::RowMeta::SectionHeader { .. })
                    ) {
                        self.table.select_next();
                        continue;
                    }
                }
                break;
            }
        }
        self.rebuild_custom_lines();
    }

    pub fn rebuild_custom_lines(&mut self) {
        self.table.custom_col1.clear();
        self.table.custom_full_row.clear();
        let selected_row = self.table.selected;
        let is_inline_editing = matches!(self.edit_mode, EditMode::Inline { .. });
        let editing_row = match &self.edit_mode {
            EditMode::Inline { row, .. }
            | EditMode::Multiline { row, .. }
            | EditMode::Dropdown { row, .. }
            | EditMode::MultiSelect { row, .. } => Some(*row),
            EditMode::Idle | EditMode::TagModal { .. } | EditMode::RecordModal(_) => None,
        };
        self.table.editing_cell = if is_inline_editing {
            editing_row.map(|r| (r, 1))
        } else {
            None
        };

        for (row_idx, meta) in self.row_metadata.iter().enumerate() {
            match meta {
                dynamic_form::RowMeta::SectionHeader {
                    title,
                    total_fields,
                    filled_fields,
                    collapsed,
                    ..
                } => {
                    let is_selected = selected_row == Some(row_idx);
                    let line = dynamic_form::build_section_header_line(
                        title,
                        *filled_fields,
                        *total_fields,
                        *collapsed,
                        is_selected,
                        self.last_table_width as usize,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::Scalar { field, value } => {
                    let is_cell_editing = is_inline_editing && editing_row == Some(row_idx);
                    if is_cell_editing {
                        continue;
                    }
                    let is_selected = selected_row == Some(row_idx);
                    if let Some(widget_line) =
                        self.build_scalar_value_line(field, value, is_selected)
                    {
                        self.table.custom_col1.insert(row_idx, widget_line);
                    }
                }
                dynamic_form::RowMeta::PrimitiveArray { field, values } => {
                    let is_selected = selected_row == Some(row_idx);
                    let line = self.build_primitive_array_line(field, values, is_selected);
                    self.table.custom_col1.insert(row_idx, line);
                }
                dynamic_form::RowMeta::ArrayHeader {
                    count, collapsed, ..
                } => {
                    let is_selected = selected_row == Some(row_idx);
                    let label = self
                        .table
                        .rows
                        .get(row_idx)
                        .map(|r| r[0].as_str())
                        .unwrap_or(meta.field_name());
                    let line = dynamic_form::build_array_header_line(
                        label,
                        *count,
                        *collapsed,
                        is_selected,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
                dynamic_form::RowMeta::ObjectArrayItem {
                    index,
                    summary,
                    badges,
                    ..
                } => {
                    let is_selected = selected_row == Some(row_idx);
                    let is_hovered = self.table.hovered == Some(row_idx);
                    let table_w = self.last_table_width.max(40) as usize;
                    let actions_w: usize = badges
                        .iter()
                        .map(|b| UnicodeWidthStr::width(b.text) + 2)
                        .sum::<usize>()
                        + badges.len().saturating_sub(1);
                    let right_x = table_w.saturating_sub(actions_w + 1).max(20) as u16;
                    self.table.set_row_badges(
                        row_idx,
                        crate::components::RowBadges::at_x(right_x, 1, badges.clone()),
                    );
                    let line = dynamic_form::build_object_array_item_line(
                        *index,
                        summary,
                        table_w,
                        actions_w,
                        is_selected,
                        is_hovered,
                    );
                    self.table.custom_full_row.insert(row_idx, line);
                }
            }
        }
    }

    fn build_primitive_array_line(
        &self,
        field: &str,
        values: &[String],
        is_selected: bool,
    ) -> Line<'static> {
        let has_picker = self.get_dropdown_options(field).is_some();
        let cue = if has_picker { "  ▾" } else { "  ✎" };
        let muted_style = if is_selected {
            crate::theme::selected_row()
        } else {
            Style::default().fg(crate::theme::FG_MUTED)
        };
        let accent_style = if is_selected {
            crate::theme::selected_row()
        } else {
            Style::default()
                .fg(crate::theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        };
        if values.is_empty() {
            return Line::from(vec![
                Span::raw(" "),
                Span::styled("(none)", muted_style),
                Span::styled(cue, accent_style),
            ]);
        }

        let mut spans = vec![Span::raw(" ")];
        let max_chips = 4usize;
        for (i, v) in values.iter().take(max_chips).enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            spans.push(Chip::new(v).on_selected_row(is_selected).to_span());
        }
        if values.len() > max_chips {
            spans.push(Span::styled(
                format!(" +{}", values.len() - max_chips),
                muted_style,
            ));
        }
        spans.push(Span::styled(cue, accent_style));
        Line::from(spans)
    }

    fn get_array_info_at_row(&self, row: usize) -> Option<(String, usize)> {
        if let Some(meta) = self.row_metadata.get(row) {
            match meta {
                dynamic_form::RowMeta::ObjectArrayItem {
                    array_field, index, ..
                } => return Some((array_field.clone(), *index)),
                dynamic_form::RowMeta::ArrayHeader { field, count, .. } => {
                    return Some((field.clone(), *count));
                }
                _ => {}
            }
        }
        parse_array_field(self.table.rows.get(row)?.first()?.trim())
    }

    fn get_array_len(&self, prefix: &str) -> usize {
        for meta in &self.row_metadata {
            if let dynamic_form::RowMeta::ArrayHeader { field, count, .. } = meta {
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

    pub(super) fn is_multiline_field(clean_field: &str, value: &str) -> bool {
        clean_field == "description"
            || clean_field.ends_with(".description")
            || clean_field.ends_with(".script")
            || value.contains('\n')
            || value.len() > 50
    }

    fn build_scalar_value_line(
        &self,
        field: &str,
        value: &str,
        is_selected: bool,
    ) -> Option<Line<'static>> {
        let trimmed = value.trim();
        let base_fg = if is_selected {
            crate::theme::BG
        } else {
            crate::theme::FG
        };
        let muted_style = if is_selected {
            crate::theme::selected_row()
        } else {
            Style::default().fg(crate::theme::FG_MUTED)
        };
        let accent_style = if is_selected {
            crate::theme::selected_row()
        } else {
            Style::default()
                .fg(crate::theme::PRIMARY)
                .add_modifier(Modifier::BOLD)
        };

        let lower = trimmed.to_lowercase();
        if lower == "true" || lower == "false" {
            let checked = lower == "true";
            let (mark, mark_style, label_style) = if checked {
                (
                    "[✓] ",
                    if is_selected {
                        crate::theme::selected_row()
                    } else {
                        Style::default()
                            .fg(crate::theme::POSITIVE)
                            .add_modifier(Modifier::BOLD)
                    },
                    Style::default().fg(base_fg),
                )
            } else {
                ("[ ] ", muted_style, muted_style)
            };
            return Some(Line::from(vec![
                Span::raw(" "),
                Span::styled(mark, mark_style),
                Span::styled(lower, label_style),
            ]));
        }

        // Script fields carry a trailing `[ Open Script ]` badge placed from rows[row][1],
        // so leave empty script fields blank to keep the chip uncrowded.
        if dynamic_form::is_script_field(field, value) {
            return None;
        }

        if trimmed.is_empty() {
            if self.get_dropdown_options(field).is_some() {
                return Some(Line::from(vec![
                    Span::raw(" "),
                    Span::styled("(unset)", muted_style),
                    Span::styled("  ▾", accent_style),
                ]));
            }
            if Self::is_multiline_field(field, value) {
                return Some(Line::from(vec![
                    Span::raw(" "),
                    Span::styled("(enter to edit)", muted_style),
                    Span::styled("  ✎", accent_style),
                ]));
            }
            return Some(Line::from(vec![
                Span::raw(" "),
                Span::styled("(unset)", muted_style),
            ]));
        }

        if self.get_dropdown_options(field).is_some() {
            return Some(Line::from(vec![
                Span::raw(" "),
                Span::styled(value.to_string(), Style::default().fg(base_fg)),
                Span::styled("  ▾", accent_style),
            ]));
        }

        if Self::is_multiline_field(field, value) {
            let single_line = value.replace('\n', " ");
            let excerpt: String = if single_line.chars().count() > 48 {
                let head: String = single_line.chars().take(47).collect();
                format!("{head}…")
            } else {
                single_line
            };
            return Some(Line::from(vec![
                Span::raw(" "),
                Span::styled(excerpt, Style::default().fg(base_fg)),
                Span::styled("  ✎", accent_style),
            ]));
        }

        None
    }

    pub(super) fn toggle_section(&mut self, id: &str, is_empty_section: bool) {
        if is_empty_section && !self.show_empty_fields {
            if self.expanded_empty_sections.contains(id) {
                self.expanded_empty_sections.remove(id);
                self.collapsed_sections.remove(id);
            } else {
                self.expanded_empty_sections.insert(id.to_string());
                self.collapsed_sections.remove(id);
            }
        } else if self.collapsed_sections.contains(id) {
            self.collapsed_sections.remove(id);
        } else {
            self.collapsed_sections.insert(id.to_string());
        }
        self.load_table();
    }

    fn detect_field_kind(&self, row: usize) -> EditMode {
        let value = &self.table.rows[row][1];
        let clean_field = self
            .row_metadata
            .get(row)
            .map(|m| m.field_name())
            .unwrap_or_else(|| self.table.rows[row][0].trim());

        if value.starts_with("(array") {
            return EditMode::Idle;
        }

        if Self::is_multiline_field(clean_field, value) {
            let title = format!("Edit {}", dynamic_form::humanize_key(clean_field));
            return EditMode::Multiline {
                row,
                modal: Box::new(TextEditorModal::new(title, value.clone())),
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

        let filter = if is_number || value.parse::<f64>().is_ok() {
            InputFilter::Number
        } else {
            InputFilter::Any
        };
        EditMode::Inline {
            row,
            input: TextInput::new()
                .with_filter(filter)
                .with_text(value.clone()),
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

        let (row, value_opt) = match &self.edit_mode {
            EditMode::Idle | EditMode::RecordModal(_) | EditMode::TagModal { .. } => return,
            EditMode::Inline { row, input, .. } => (*row, Some(input.text.clone())),
            EditMode::Multiline { row, modal, .. } => (*row, Some(modal.text.clone())),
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
                if let Some(dynamic_form::RowMeta::PrimitiveArray { field, .. }) =
                    self.row_metadata.get(*row).cloned()
                {
                    self.edit_mode = EditMode::Idle;
                    let _ = self.update_primitive_array(&field, &chosen);
                    return;
                }
                let value = chosen.join(", ");
                self.table.rows[*row][1] = value.clone();
                (*row, Some(value))
            }
        };

        let old_value = match &self.edit_mode {
            EditMode::Idle => return,
            m => match m {
                EditMode::Inline { original, .. }
                | EditMode::Multiline { original, .. }
                | EditMode::Dropdown { original, .. }
                | EditMode::MultiSelect { original, .. } => original.clone(),
                _ => return,
            },
        };
        self.edit_mode = EditMode::Idle;

        let field = if let Some(meta) = self.row_metadata.get(row) {
            match meta {
                dynamic_form::RowMeta::Scalar { field, .. } => field.clone(),
                other => other.field_name().to_string(),
            }
        } else {
            self.table.rows[row][0].trim().to_string()
        };

        if let Some(value) = value_opt {
            if value != old_value {
                if self.update_registry(&field, &value).is_ok() {
                    self.recompute_dirty();
                    self.load_table();
                } else {
                    self.table.rows[row][1] = old_value;
                }
            }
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
        let mut mobs: Vec<String> = self.registry.mobs.keys().cloned().collect();
        mobs.sort();
        let mut skills: Vec<String> = self.registry.skills.keys().cloned().collect();
        skills.sort();
        let mut factions: Vec<String> = self.registry.factions.keys().cloned().collect();
        factions.sort();

        let catalog = CatalogContext {
            classes,
            races,
            alignments,
            rooms,
            items,
            mobs,
            skills,
            factions,
        };

        let title = format!(
            "Edit {}: #{}",
            dynamic_form::humanize_key(array_path),
            record_index + 1
        );
        let mut modal = RecordModal::from_toml_table_for_array(title, array_path, record, &catalog);
        if let Some(target) = initial_field {
            if let Some(pos) = modal.fields.iter().position(|f| f.key == target) {
                modal.focused_index = pos;
            }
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

    pub(crate) fn is_modal_edit(&self) -> bool {
        Screen::modal_overlay_active(self)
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
                    | EditMode::RecordModal(_)
            )
    }

    fn is_editing(&self) -> bool {
        EntityInspectorScreen::is_editing(self)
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
        self.render_body(area, buf, mouse_pos);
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
    matches!(category, "socials" | "weather" | "motd" | "banner")
}

pub(super) fn parse_array_field(field: &str) -> Option<(String, usize)> {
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
