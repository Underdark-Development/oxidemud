use std::path::PathBuf;
use std::time::{Duration, Instant};

use oxide_core::content::ContentLoadError;
use oxide_core::templates::TemplateRegistry;
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::{Constraint, Rect},
    style::Style,
    widgets::Widget,
};

use super::{Screen, ScreenAction};
use crate::components::{HintBar, ScrollState, Table};
use crate::theme;

pub struct ValidationPanelScreen {
    content_path: Option<PathBuf>,
    is_online: bool,
    registry: TemplateRegistry,
    load_errors: Vec<ContentLoadError>,
    table: Table,
    scrollbar: ScrollState,
    error_count: usize,
    warning_count: usize,
    last_click: Option<(Instant, usize)>,
    pending_action: ScreenAction,
    sort_column: usize,
    sort_ascending: bool,
}

fn map_issue_location(template_type: &str, template_id: &str, field: &str) -> (String, String) {
    if template_type == "area" && field.starts_with("rooms.") {
        let room_id = field.split('.').nth(1).unwrap_or("");
        if room_id.is_empty() {
            ("rooms".to_string(), template_id.to_string())
        } else {
            ("rooms".to_string(), format!("{template_id}:{room_id}"))
        }
    } else {
        let cat = match template_type {
            "area" => "areas".to_string(),
            "room" => "rooms".to_string(),
            "mob" => "mobs".to_string(),
            "item" => "items".to_string(),
            "quest" => "quests".to_string(),
            "recipe" => "recipes".to_string(),
            "faction" => "factions".to_string(),
            "race" => "races".to_string(),
            "class" => "classes".to_string(),
            "deity" => "deities".to_string(),
            "affix" => "affixes".to_string(),
            "passive" => "passives".to_string(),
            "stance" => "stances".to_string(),
            "set" => "sets".to_string(),
            "shop" => "shops".to_string(),
            "skill" => "skills".to_string(),
            other => format!("{other}s"),
        };
        (cat, template_id.to_string())
    }
}

fn classify_error_kind(msg: &str, field: &str) -> &'static str {
    let msg_lower = msg.to_lowercase();
    let field_lower = field.to_lowercase();
    if msg_lower.contains("does not exist")
        || msg_lower.contains("unknown")
        || msg_lower.contains("referential")
        || msg_lower.contains("dangling")
        || field_lower.contains("exit")
        || field_lower.contains("destination")
    {
        "Reference"
    } else if msg_lower.contains("syntax")
        || msg_lower.contains("parse")
        || msg_lower.contains("toml")
    {
        "Syntax"
    } else if msg_lower.contains("enum")
        || msg_lower.contains("invalid option")
        || msg_lower.contains("invalid ")
        || field_lower.contains("hands")
        || field_lower.contains("slot")
        || field_lower.contains("quality")
        || field_lower.contains("item_type")
        || field_lower.contains("damage_type")
    {
        "Enum"
    } else if msg_lower.contains("schema") || msg_lower.contains("expected") {
        "Schema"
    } else {
        "Validation"
    }
}

impl ValidationPanelScreen {
    pub fn new(registry: TemplateRegistry) -> Self {
        Self::new_inner(None, registry, false)
    }

    pub fn with_content_path(content_path: PathBuf, registry: TemplateRegistry) -> Self {
        Self::new_inner(Some(content_path), registry, false)
    }

    pub fn with_content_path_online(
        content_path: PathBuf,
        registry: TemplateRegistry,
        online: bool,
    ) -> Self {
        Self::new_inner(Some(content_path), registry, online)
    }

    fn new_inner(content_path: Option<PathBuf>, registry: TemplateRegistry, online: bool) -> Self {
        let mut screen = ValidationPanelScreen {
            content_path,
            is_online: online,
            registry,
            load_errors: Vec::new(),
            table: Table::new(vec![
                "Category".into(),
                "Entity ID".into(),
                "Error Kind".into(),
                "Field".into(),
                "Message".into(),
            ]),
            scrollbar: ScrollState::new(),
            error_count: 0,
            warning_count: 0,
            last_click: None,
            pending_action: ScreenAction::None,
            sort_column: 0,
            sort_ascending: true,
        };
        screen.run_validation();
        screen
    }

    fn run_validation(&mut self) {
        if !self.is_online {
            if let Some(ref cp) = self.content_path {
                if cp.exists() {
                    let report = oxide_core::content::load_registry_report(cp);
                    self.load_errors = report.errors;
                }
            }
        } else {
            self.load_errors.clear();
        }

        let errors = self.registry.validate();
        let warnings = self.registry.validate_warnings();
        self.error_count = errors.len() + self.load_errors.len();
        self.warning_count = warnings.len();

        let mut headers = vec![
            "Category".to_string(),
            "Entity ID".to_string(),
            "Error Kind".to_string(),
            "Field".to_string(),
            "Message".to_string(),
        ];
        if self.sort_column < headers.len() {
            headers[self.sort_column].push_str(if self.sort_ascending { " ▲" } else { " ▼" });
        }

        let mut row_data: Vec<[String; 5]> = Vec::new();

        for load_err in &self.load_errors {
            let file_stem = load_err
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("file");
            let entity_id = if load_err.category == "areas" && file_stem == "area" {
                load_err
                    .path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or(file_stem)
                    .to_string()
            } else if load_err.category == "rooms" {
                let area_id = load_err
                    .path
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str());
                match area_id {
                    Some(area) if !area.is_empty() => format!("{area}:{file_stem}"),
                    _ => file_stem.to_string(),
                }
            } else {
                file_stem.to_string()
            };
            let field = load_err.path.to_string_lossy().to_string();
            row_data.push([
                load_err.category.clone(),
                entity_id,
                "Syntax".to_string(),
                field,
                load_err.message.clone(),
            ]);
        }

        for err in &errors {
            let (category, entity_id) =
                map_issue_location(err.template_type, &err.template_id, &err.field);
            let kind = classify_error_kind(&err.message, &err.field).to_string();

            row_data.push([
                category,
                entity_id,
                kind,
                err.field.clone(),
                err.message.clone(),
            ]);
        }

        for warn in &warnings {
            let (category, entity_id) =
                map_issue_location(warn.template_type, &warn.template_id, &warn.field);
            row_data.push([
                category,
                entity_id,
                "Warning".to_string(),
                warn.field.clone(),
                warn.message.clone(),
            ]);
        }

        let max_cat = row_data
            .iter()
            .map(|r| r[0].len())
            .max()
            .unwrap_or(8)
            .max(10)
            + 3;
        let max_id = row_data
            .iter()
            .map(|r| r[1].len())
            .max()
            .unwrap_or(10)
            .max(12)
            + 3;
        let max_kind = row_data
            .iter()
            .map(|r| r[2].len())
            .max()
            .unwrap_or(10)
            .max(12)
            + 3;
        let max_field = row_data
            .iter()
            .map(|r| r[3].len())
            .max()
            .unwrap_or(8)
            .max(8)
            + 3;

        let w_cat = (max_cat as u16).clamp(11, 16);
        let w_id = (max_id as u16).clamp(14, 24);
        let w_kind = (max_kind as u16).clamp(12, 14); // Tightened error kind column width
        let w_field = (max_field as u16).clamp(10, 16); // Tightened field column width

        let mut table = Table::new(headers);
        table.column_widths = vec![
            Constraint::Length(w_cat),
            Constraint::Length(w_id),
            Constraint::Length(w_kind),
            Constraint::Length(w_field),
            Constraint::Fill(1),
        ];

        let sort_col = self.sort_column.min(4);
        let sort_asc = self.sort_ascending;
        row_data.sort_by(|a, b| {
            let cmp = a[sort_col].to_lowercase().cmp(&b[sort_col].to_lowercase());
            if sort_asc {
                cmp
            } else {
                cmp.reverse()
            }
        });

        for row in row_data {
            table.add_row(row.to_vec());
        }

        if self.error_count == 0 && self.warning_count == 0 {
            table.add_row(vec![
                "✓".into(),
                "All good".into(),
                "Clean".into(),
                "no errors".into(),
                "template registry validated successfully".into(),
            ]);
        }

        let prev_selected = self.table.selected;
        let prev_scroll = self.table.scroll.offset;
        self.table = table;
        if !self.table.rows.is_empty() {
            self.table.selected = prev_selected.map(|i| i.min(self.table.rows.len() - 1));
            self.table.scroll.offset = prev_scroll.min(self.table.rows.len() - 1);
        }
    }

    fn inspect_selected_error(&mut self) {
        if self.error_count == 0 && self.warning_count == 0 {
            return;
        }
        if let Some(idx) = self.table.selected {
            if idx < self.table.rows.len() {
                let row = &self.table.rows[idx];
                let category = row[0].clone();
                let target_id = row[1].clone();
                self.pending_action = ScreenAction::Inspect(category, target_id);
            }
        }
    }

    fn handle_header_click(&mut self, col: usize) {
        if col == self.sort_column {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = col.min(4);
            self.sort_ascending = true;
        }
        self.run_validation();
    }
}

impl Screen for ValidationPanelScreen {
    fn name(&self) -> &str {
        "Validation Panel"
    }

    fn reload(&mut self) {
        self.run_validation();
    }

    fn set_online(&mut self, online: bool) {
        self.is_online = online;
    }

    fn validation_error_count(&self) -> usize {
        self.error_count
    }

    fn update_registry(&mut self, registry: &TemplateRegistry) {
        self.registry = registry.clone();
        self.run_validation();
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.pending_action, ScreenAction::None)
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.table.select_prev(),
            KeyCode::Down | KeyCode::Char('j') => self.table.select_next(),
            KeyCode::Home => self.table.select_first(),
            KeyCode::End => self.table.select_last(),
            KeyCode::PageUp => self.table.page_up(),
            KeyCode::PageDown => self.table.page_down(),
            KeyCode::Enter => self.inspect_selected_error(),
            _ => return false,
        }
        true
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if self.table.selected.unwrap_or(0) > 0 {
                    self.table.select_prev();
                }
            }
            MouseEventKind::ScrollDown => {
                if !self.table.rows.is_empty()
                    && self.table.selected.unwrap_or(0) + 1 < self.table.rows.len()
                {
                    self.table.select_next();
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let header_y = area.y + 1;
                let table_top = area.y + 2;
                let content_lines = area.height.saturating_sub(3) as usize;

                if mouse.row == header_y {
                    let layout_rect = Rect::new(area.x, header_y, area.width.saturating_sub(1), 1);
                    let col_areas = self.table.col_areas(layout_rect);
                    for (col, r) in col_areas.iter().enumerate() {
                        if mouse.column >= r.x && mouse.column < r.x + r.width {
                            self.handle_header_click(col);
                            break;
                        }
                    }
                } else if mouse.row >= table_top && mouse.row < table_top + content_lines as u16 {
                    let clicked_row = (mouse.row - table_top) as usize + self.table.scroll.offset;
                    if clicked_row < self.table.rows.len() {
                        let now = Instant::now();
                        let is_double_click = self.last_click.is_some_and(|(t, last_row)| {
                            last_row == clicked_row
                                && now.duration_since(t) < Duration::from_millis(400)
                        });
                        self.table.selected = Some(clicked_row);
                        self.last_click = Some((now, clicked_row));
                        if is_double_click {
                            self.inspect_selected_error();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, _mouse_pos: Option<(u16, u16)>) {
        if area.width < 4 || area.height < 3 {
            return;
        }

        let color = if self.error_count > 0 {
            theme::DANGER
        } else if self.warning_count > 0 {
            theme::WARNING
        } else {
            theme::POSITIVE
        };
        let status = match (self.error_count, self.warning_count) {
            (0, 0) => " validation passed — no errors ".to_string(),
            (0, w) => format!(
                " 0 errors, {w} warning(s)  │  Click header to sort, Enter/double-click to edit "
            ),
            (e, 0) => format!(
                " {e} error(s) found  │  Click header to sort, Enter/double-click error to edit "
            ),
            (e, w) => format!(
                " {e} error(s), {w} warning(s)  │  Click header to sort, Enter/double-click to edit "
            ),
        };
        buf.set_string(area.x, area.y, &status, Style::default().fg(color));

        let table_height = area.height.saturating_sub(2);
        let content_lines = table_height.saturating_sub(1) as usize;
        self.table.update_scroll(content_lines);
        self.scrollbar = ScrollState {
            offset: self.table.scroll.offset,
            visible_lines: self.table.scroll.visible_lines,
            total_lines: self.table.scroll.total_lines,
        };

        let table_area = Rect::new(
            area.x,
            area.y + 1,
            area.width.saturating_sub(1),
            table_height,
        );
        self.table.render_table(table_area, buf);

        let scrollbar_area = Rect::new(area.x + area.width - 1, area.y + 1, 1, table_height);
        self.scrollbar.render(scrollbar_area, buf);

        let hint_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
        HintBar::new(&[
            ("↑/↓", "Select"),
            ("Enter/DblClick", "Inspect"),
            ("Click Header", "Sort"),
            ("F1-F5", "Screens"),
        ])
        .render(buf, hint_area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validation_classification_and_deity_jump() {
        assert_eq!(
            classify_error_kind("references unknown mob: goblin", "spawns"),
            "Reference"
        );
        assert_eq!(
            classify_error_kind("unexpected TOML syntax", "file"),
            "Syntax"
        );
        assert_eq!(
            classify_error_kind("invalid hands mode 'three'", "weapon.hands"),
            "Enum"
        );

        let mut reg = TemplateRegistry::default();
        let mut class_tpl: oxide_core::templates::ClassTemplate =
            toml::from_str("id = 'cleric'\nname = 'Cleric'\ndescription = ''\n").unwrap();
        class_tpl.deity_policy =
            oxide_core::templates::DeityPolicy::Subset(vec!["missing_deity".to_string()]);
        reg.classes.insert("cleric".to_string(), class_tpl);

        let panel = ValidationPanelScreen::new(reg);
        assert_eq!(panel.validation_error_count(), 1);
        assert_eq!(panel.table.rows[0][2], "Reference");
    }

    #[test]
    fn test_exit_distance_mismatch_reported_as_warning() {
        use oxide_core::templates::{AreaTemplate, ExitTemplate, RoomContent, RoomTemplate};
        use std::collections::HashMap;

        let make_room = |id: &str| RoomTemplate {
            id: id.into(),
            area: "vale".into(),
            name: id.into(),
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
        };

        let mut reg = TemplateRegistry::default();
        let mut a = make_room("a");
        a.exits.insert(
            "north".into(),
            ExitTemplate::Detailed {
                dest: "b".into(),
                door: false,
                closed: false,
                locked: false,
                key_id: None,
                distance: Some(3),
                hidden: false,
            },
        );
        let mut b = make_room("b");
        b.exits
            .insert("south".into(), ExitTemplate::Simple("a".into()));
        let mut rooms = HashMap::new();
        rooms.insert("a".into(), a);
        rooms.insert("b".into(), b);
        reg.areas.insert(
            "vale".into(),
            AreaTemplate {
                id: "vale".into(),
                name: "Vale".into(),
                description: String::new(),
                level_range: None,
                flags: Vec::new(),
                weather_zone: None,
                no_weather: false,
                weather_matrix: HashMap::new(),
                reset_interval: None,
                credits: None,
                spawns: Vec::new(),
                rooms,
            },
        );

        let mut panel = ValidationPanelScreen::new(reg);
        assert_eq!(panel.validation_error_count(), 0);
        assert_eq!(panel.warning_count, 1);
        assert_eq!(panel.table.rows.len(), 1);
        assert_eq!(panel.table.rows[0][0], "rooms");
        assert_eq!(panel.table.rows[0][1], "vale:a");
        assert_eq!(panel.table.rows[0][2], "Warning");

        panel.table.selected = Some(0);
        panel.inspect_selected_error();
        match panel.take_action() {
            ScreenAction::Inspect(cat, id) => {
                assert_eq!(cat, "rooms");
                assert_eq!(id, "vale:a");
            }
            other => panic!("expected ScreenAction::Inspect, got {other:?}"),
        }
    }
}
