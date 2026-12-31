use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Clear, Widget},
};

use crate::components::CommandAction;
use crate::screens::ScreenId;
use crate::theme;

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub label: String,
    pub shortcut: Option<String>,
    pub action: CommandAction,
}

impl PaletteItem {
    pub fn new(label: &str, shortcut: Option<&str>, action: CommandAction) -> Self {
        Self {
            label: label.to_string(),
            shortcut: shortcut.map(|s| s.to_string()),
            action,
        }
    }
}

pub struct CommandPalette {
    pub input: String,
    pub selected_index: usize,
    pub scroll_offset: usize,
    pub items: Vec<PaletteItem>,
    contextual_items: Vec<PaletteItem>,
    pub item_rects: Vec<Rect>,
    pub hovered_index: Option<usize>,
    follow_selection: bool,
    last_list_height: usize,
}

impl CommandPalette {
    pub fn new() -> Self {
        let items = vec![
            PaletteItem::new(
                "Switch to Entities Editor",
                Some("F1"),
                CommandAction::SwitchScreen(ScreenId::Entities.as_index()),
            ),
            PaletteItem::new(
                "Switch to Map View",
                Some("F2"),
                CommandAction::SwitchScreen(ScreenId::MapView.as_index()),
            ),
            PaletteItem::new(
                "Switch to Validation Panel",
                Some("F3"),
                CommandAction::SwitchScreen(ScreenId::Validation.as_index()),
            ),
            PaletteItem::new(
                "Switch to Script Console",
                Some("F4"),
                CommandAction::SwitchScreen(ScreenId::ScriptConsole.as_index()),
            ),
            PaletteItem::new(
                "Switch to Live Dashboard",
                Some("F5"),
                CommandAction::SwitchScreen(ScreenId::LiveDashboard.as_index()),
            ),
            PaletteItem::new(
                "Toggle Spade Logs",
                Some("F6"),
                CommandAction::SwitchScreen(ScreenId::SpadeLogs.as_index()),
            ),
            PaletteItem::new(
                "Save Active Entity",
                Some("Ctrl+S"),
                CommandAction::SaveEntity,
            ),
            PaletteItem::new(
                "Duplicate Active Entity",
                None,
                CommandAction::DuplicateEntity,
            ),
            PaletteItem::new(
                "Save All Entities",
                Some("Ctrl+Shift+S"),
                CommandAction::SaveAllEntities,
            ),
            PaletteItem::new(
                "Reload Content Templates / Refresh from Server",
                Some("Ctrl+R"),
                CommandAction::ReloadContent,
            ),
            PaletteItem::new(
                "Refresh Entities from Server",
                None,
                CommandAction::RefreshServerContent,
            ),
            PaletteItem::new(
                "Revert Selected Entity Changes",
                None,
                CommandAction::RevertEntity,
            ),
            PaletteItem::new("Validate Content", None, CommandAction::ValidateContent),
            PaletteItem::new(
                "Show Notification History Log",
                None,
                CommandAction::ShowNotificationHistory,
            ),
            PaletteItem::new(
                "Toggle Raw TOML / Form View",
                Some("Ctrl+E"),
                CommandAction::ToggleViewMode,
            ),
            PaletteItem::new("Toggle Help Modal", Some("?"), CommandAction::ToggleHelp),
            PaletteItem::new(
                "Create Area",
                None,
                CommandAction::CreateEntity("area".to_string()),
            ),
            PaletteItem::new(
                "Create Room",
                None,
                CommandAction::CreateEntity("room".to_string()),
            ),
            PaletteItem::new(
                "Create Mob",
                None,
                CommandAction::CreateEntity("mob".to_string()),
            ),
            PaletteItem::new(
                "Create Item",
                None,
                CommandAction::CreateEntity("item".to_string()),
            ),
            PaletteItem::new(
                "Create Race",
                None,
                CommandAction::CreateEntity("race".to_string()),
            ),
            PaletteItem::new(
                "Create Class",
                None,
                CommandAction::CreateEntity("class".to_string()),
            ),
            PaletteItem::new(
                "Create Faction",
                None,
                CommandAction::CreateEntity("faction".to_string()),
            ),
            PaletteItem::new(
                "Create Quest",
                None,
                CommandAction::CreateEntity("quest".to_string()),
            ),
            PaletteItem::new(
                "Create Recipe",
                None,
                CommandAction::CreateEntity("recipe".to_string()),
            ),
            PaletteItem::new(
                "Create Skill",
                None,
                CommandAction::CreateEntity("skill".to_string()),
            ),
            PaletteItem::new(
                "Create Stance",
                None,
                CommandAction::CreateEntity("stance".to_string()),
            ),
            PaletteItem::new(
                "Create Set",
                None,
                CommandAction::CreateEntity("set".to_string()),
            ),
            PaletteItem::new(
                "Create Affix",
                None,
                CommandAction::CreateEntity("affix".to_string()),
            ),
            PaletteItem::new(
                "Create Passive",
                None,
                CommandAction::CreateEntity("passive".to_string()),
            ),
            PaletteItem::new(
                "Create Shop",
                None,
                CommandAction::CreateEntity("shop".to_string()),
            ),
            PaletteItem::new(
                "Create Deity",
                None,
                CommandAction::CreateEntity("deity".to_string()),
            ),
            PaletteItem::new("Connect to Server", None, CommandAction::ConnectServer),
            PaletteItem::new("Disconnect Server", None, CommandAction::DisconnectServer),
            PaletteItem::new("Expand All Nodes", Some("Ctrl+O"), CommandAction::ExpandAll),
            PaletteItem::new(
                "Collapse All Nodes",
                Some("Ctrl+W"),
                CommandAction::CollapseAll,
            ),
            PaletteItem::new("Search Entities", Some("/"), CommandAction::ToggleSearch),
            PaletteItem::new(
                "Switch Mode to Online (WSS)",
                None,
                CommandAction::SwitchMode(crate::app::Mode::Online),
            ),
            PaletteItem::new(
                "Switch Mode to Offline",
                None,
                CommandAction::SwitchMode(crate::app::Mode::Offline),
            ),
            PaletteItem::new("Show About Dialog", None, CommandAction::ShowAbout),
            PaletteItem::new("Quit Spade", Some("Ctrl+D"), CommandAction::Quit),
        ];

        Self {
            input: String::new(),
            selected_index: 0,
            scroll_offset: 0,
            items,
            contextual_items: Vec::new(),
            item_rects: Vec::new(),
            hovered_index: None,
            follow_selection: true,
            last_list_height: 11,
        }
    }

    pub fn reset(&mut self) {
        self.input.clear();
        self.selected_index = 0;
        self.scroll_offset = 0;
        self.contextual_items.clear();
        self.item_rects.clear();
        self.hovered_index = None;
        self.follow_selection = true;
    }

    pub fn reset_with_contextual(&mut self, contextual: Vec<(String, CommandAction)>) {
        self.reset();
        self.contextual_items = contextual
            .into_iter()
            .filter(|(_, action)| !matches!(action, CommandAction::Separator))
            .map(|(label, action)| PaletteItem::new(&label, None, action))
            .collect();
    }

    fn all_items(&self) -> Vec<PaletteItem> {
        if self.contextual_items.is_empty() {
            return self.items.clone();
        }
        let mut combined = Vec::with_capacity(self.contextual_items.len() + self.items.len());
        combined.extend(self.contextual_items.iter().cloned());
        combined.extend(self.items.iter().cloned());
        combined
    }

    pub fn filtered_items(&self) -> Vec<PaletteItem> {
        let source = self.all_items();
        if self.input.is_empty() {
            return source;
        }

        let mut scored: Vec<(usize, PaletteItem)> = source
            .into_iter()
            .filter_map(|item| {
                let score = match_score(&item.label, &self.input)?;
                Some((score, item))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));

        scored.into_iter().map(|(_, item)| item).collect()
    }

    pub fn ensure_selected_visible(&mut self, list_height: usize) {
        self.follow_selection = true;
        let filtered_len = self.filtered_items().len();
        if filtered_len == 0 || list_height == 0 {
            self.scroll_offset = 0;
            return;
        }
        if self.selected_index < self.scroll_offset {
            self.scroll_offset = self.selected_index;
        } else if self.selected_index >= self.scroll_offset + list_height {
            self.scroll_offset = self.selected_index + 1 - list_height;
        }
        let max_scroll = filtered_len.saturating_sub(list_height);
        if self.scroll_offset > max_scroll {
            self.scroll_offset = max_scroll;
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<CommandAction> {
        let filtered = self.filtered_items();
        if self.selected_index >= filtered.len() {
            self.selected_index = 0;
            self.scroll_offset = 0;
        }

        let list_height = self.last_list_height.max(1);

        match key.code {
            KeyCode::Up => {
                if !filtered.is_empty() {
                    if self.selected_index == 0 {
                        self.selected_index = filtered.len() - 1;
                        self.scroll_offset = filtered.len().saturating_sub(list_height);
                    } else {
                        self.selected_index -= 1;
                        self.ensure_selected_visible(list_height);
                    }
                }
                None
            }
            KeyCode::Down => {
                if !filtered.is_empty() {
                    if self.selected_index + 1 >= filtered.len() {
                        self.selected_index = 0;
                        self.scroll_offset = 0;
                    } else {
                        self.selected_index += 1;
                        self.ensure_selected_visible(list_height);
                    }
                }
                None
            }
            KeyCode::PageUp => {
                if !filtered.is_empty() {
                    self.selected_index = self.selected_index.saturating_sub(list_height);
                    self.ensure_selected_visible(list_height);
                }
                None
            }
            KeyCode::PageDown => {
                if !filtered.is_empty() {
                    self.selected_index =
                        (self.selected_index + list_height).min(filtered.len() - 1);
                    self.ensure_selected_visible(list_height);
                }
                None
            }
            KeyCode::Enter => {
                if !filtered.is_empty() && self.selected_index < filtered.len() {
                    Some(filtered[self.selected_index].action.clone())
                } else {
                    None
                }
            }
            KeyCode::Char(c) => {
                if key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
                {
                    return None;
                }
                self.input.push(c);
                self.selected_index = 0;
                self.scroll_offset = 0;
                self.follow_selection = true;
                None
            }
            KeyCode::Backspace => {
                self.input.pop();
                self.selected_index = 0;
                self.scroll_offset = 0;
                self.follow_selection = true;
                None
            }
            _ => None,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent, _area: Rect) -> Option<CommandAction> {
        let filtered = self.filtered_items();

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if self.scroll_offset > 0 {
                    self.follow_selection = false;
                    self.scroll_offset -= 1;
                }
                None
            }
            MouseEventKind::ScrollDown => {
                let list_height = self.last_list_height.max(1);
                let max_scroll = filtered.len().saturating_sub(list_height);
                if self.scroll_offset < max_scroll {
                    self.follow_selection = false;
                    self.scroll_offset += 1;
                }
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                for (i, rect) in self.item_rects.iter().enumerate() {
                    let item_idx = self.scroll_offset + i;
                    if mouse.column >= rect.x
                        && mouse.column < rect.x + rect.width
                        && mouse.row == rect.y
                        && item_idx < filtered.len()
                    {
                        self.selected_index = item_idx;
                        return Some(filtered[item_idx].action.clone());
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        let width = 60.min(area.width.saturating_sub(4));
        let height = 15.min(area.height.saturating_sub(4));

        let x = area.x + (area.width.saturating_sub(width)) / 2;
        let y = area.y + (area.height.saturating_sub(height)) / 2;
        let palette_area = Rect::new(x, y, width, height);

        crate::components::dim_backdrop(buf, area);
        Clear.render(palette_area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::border_accent())
            .title(ratatui::text::Span::styled(
                " Command Palette ",
                theme::text().add_modifier(Modifier::BOLD),
            ))
            .style(Style::default().bg(theme::BG_DARK));
        let inner = block.inner(palette_area);
        block.render(palette_area, buf);

        for iy in inner.y..inner.y + inner.height {
            for ix in inner.x..inner.x + inner.width {
                if let Some(cell) = buf.cell_mut((ix, iy)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::BG_DARK);
                }
            }
        }

        if inner.height < 3 || inner.width < 4 {
            return;
        }

        let prompt = "> ";
        buf.set_string(inner.x, inner.y, prompt, theme::prompt_style());

        let max_input_chars = inner.width.saturating_sub(3) as usize;
        if self.input.is_empty() {
            let ph: String = "Search commands...".chars().take(max_input_chars).collect();
            buf.set_string(
                inner.x + 2,
                inner.y,
                ph,
                Style::default().fg(theme::FG_FAINT).bg(theme::BG_DARK),
            );
        } else {
            let input_disp: String = self.input.chars().take(max_input_chars).collect();
            buf.set_string(
                inner.x + 2,
                inner.y,
                input_disp,
                Style::default().fg(theme::FG).bg(theme::BG_DARK),
            );
        }

        let cursor_x = inner.x + 2 + self.input.chars().count().min(max_input_chars) as u16;
        if cursor_x < inner.x + inner.width
            && let Some(cell) = buf.cell_mut((cursor_x, inner.y))
        {
            cell.set_bg(theme::HOVER);
            cell.set_fg(theme::BG);
        }

        let sep_y = inner.y + 1;
        for ix in inner.x..inner.x + inner.width {
            if let Some(cell) = buf.cell_mut((ix, sep_y)) {
                cell.set_char('─');
                cell.set_fg(theme::FG_MUTED);
                cell.set_bg(theme::BG_DARK);
            }
        }

        // Matching items list
        let filtered = self.filtered_items();
        let list_y = sep_y + 1;
        let list_height = inner.height.saturating_sub(2) as usize;
        self.last_list_height = list_height.max(1);

        if self.selected_index >= filtered.len() {
            self.selected_index = 0;
            self.scroll_offset = 0;
        }
        if self.follow_selection {
            self.ensure_selected_visible(list_height);
        } else {
            let max_scroll = filtered.len().saturating_sub(list_height);
            self.scroll_offset = self.scroll_offset.min(max_scroll);
        }

        self.item_rects.clear();
        self.hovered_index = None;

        for i in 0..list_height {
            let item_idx = self.scroll_offset + i;
            if item_idx >= filtered.len() {
                break;
            }
            let item = &filtered[item_idx];
            let item_y = list_y + i as u16;
            let is_selected = item_idx == self.selected_index;

            let row_rect = Rect::new(inner.x, item_y, inner.width, 1);
            self.item_rects.push(row_rect);

            if let Some((mx, my)) = mouse_pos
                && mx >= row_rect.x
                && mx < row_rect.x + row_rect.width
                && my == row_rect.y
            {
                self.hovered_index = Some(item_idx);
            }

            let is_hovered = self.hovered_index == Some(item_idx);

            let style = if is_selected {
                theme::selected_row()
            } else if is_hovered {
                Style::default().fg(theme::FG).bg(theme::HOVER)
            } else {
                Style::default().fg(theme::FG_BRIGHT).bg(theme::BG)
            };

            for ix in row_rect.x..row_rect.x + row_rect.width {
                if let Some(cell) = buf.cell_mut((ix, item_y)) {
                    cell.set_bg(style.bg.unwrap_or(theme::BG));
                }
            }

            let label_max = row_rect.width as usize;
            let display_label: String =
                format!(" {}", item.label).chars().take(label_max).collect();
            buf.set_string(row_rect.x, item_y, &display_label, style);

            if let Some(ref sc) = item.shortcut {
                let sc_str = format!("{} ", sc);
                let sc_w = sc_str.chars().count() as u16;
                let sc_x = (row_rect.x + row_rect.width).saturating_sub(sc_w);
                if sc_x > row_rect.x + display_label.chars().count() as u16 {
                    buf.set_string(sc_x, item_y, &sc_str, style);
                }
            }
        }
    }
}

impl Default for CommandPalette {
    fn default() -> Self {
        Self::new()
    }
}

fn match_score(label: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(1);
    }
    let label_lower = label.to_lowercase();
    let query_lower = query.to_lowercase();

    if label_lower == query_lower {
        return Some(1000);
    }
    if let Some(idx) = label_lower.find(&query_lower) {
        return Some(500usize.saturating_sub(idx));
    }
    let mut score = 0;
    let mut label_chars = label_lower.chars().enumerate();
    let mut last_idx = 0;
    let mut matched_chars = 0;
    for q_char in query_lower.chars() {
        let mut found = false;
        for (idx, l_char) in label_chars.by_ref() {
            if l_char == q_char {
                let gap = idx - last_idx;
                score += 100_usize.saturating_sub(gap * 5);
                last_idx = idx;
                matched_chars += 1;
                found = true;
                break;
            }
        }
        if !found {
            return None;
        }
    }
    if matched_chars == query_lower.chars().count() {
        Some(score.max(1))
    } else {
        None
    }
}
