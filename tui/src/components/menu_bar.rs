use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::Style,
};

use super::dropdown::{dropdown_item_style, highlight_dropdown_row, render_dropdown_box};
use super::CommandAction;
use crate::screens::ScreenId;
use crate::theme;

const APP_NAME: &str = " spade ";

#[derive(Debug, Clone)]
pub struct MenuItem {
    pub label: String,
    pub shortcut: Option<String>,
    pub action: Option<CommandAction>,
    pub submenu: Vec<MenuItem>,
}

impl MenuItem {
    pub fn action(
        label: impl Into<String>,
        shortcut: Option<String>,
        action: CommandAction,
    ) -> Self {
        MenuItem {
            label: label.into(),
            shortcut,
            action: Some(action),
            submenu: Vec::new(),
        }
    }

    pub fn separator() -> Self {
        MenuItem {
            label: String::new(),
            shortcut: None,
            action: None,
            submenu: Vec::new(),
        }
    }

    pub fn submenu(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        MenuItem {
            label: label.into(),
            shortcut: None,
            action: None,
            submenu: items,
        }
    }

    pub fn is_separator(&self) -> bool {
        self.label.is_empty() && self.action.is_none() && self.submenu.is_empty()
    }

    pub fn has_submenu(&self) -> bool {
        !self.submenu.is_empty()
    }
}

#[derive(Debug, Clone)]
struct Menu {
    label: String,
    hotkey: char,
    items: Vec<MenuItem>,
    x_pos: u16,
}

impl Menu {
    fn new(label: &str, hotkey: char, items: Vec<MenuItem>) -> Self {
        Menu {
            label: label.to_string(),
            hotkey,
            items,
            x_pos: 0,
        }
    }

    fn label_end(&self) -> u16 {
        self.x_pos + self.label.len() as u16 + 2 // +2 for leading/trailing spaces
    }
}

#[derive(Debug, Clone)]
pub struct SubmenuState {
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
}

pub struct MenuBar {
    menus: Vec<Menu>,
    pub open_menu: Option<usize>,
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
    pub open_submenu: Option<Box<(usize, SubmenuState)>>,
    pub hovered_label: Option<usize>,
    last_hover_col: u16,
}

impl Default for MenuBar {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuBar {
    pub fn new() -> Self {
        let menus = Self::build_menus();
        MenuBar {
            menus,
            open_menu: None,
            selected: None,
            hovered: None,
            open_submenu: None,
            hovered_label: None,
            last_hover_col: 0,
        }
    }

    fn build_menus() -> Vec<Menu> {
        let new_items = vec![
            MenuItem::action("Area", None, CommandAction::CreateEntity("area".into())),
            MenuItem::action("Room", None, CommandAction::CreateEntity("room".into())),
            MenuItem::action("Mob", None, CommandAction::CreateEntity("mob".into())),
            MenuItem::action("Item", None, CommandAction::CreateEntity("item".into())),
            MenuItem::action("Race", None, CommandAction::CreateEntity("race".into())),
            MenuItem::action("Class", None, CommandAction::CreateEntity("class".into())),
            MenuItem::action("Skill", None, CommandAction::CreateEntity("skill".into())),
            MenuItem::action("Stance", None, CommandAction::CreateEntity("stance".into())),
            MenuItem::action("Set", None, CommandAction::CreateEntity("set".into())),
            MenuItem::action("Affix", None, CommandAction::CreateEntity("affix".into())),
            MenuItem::action(
                "Passive",
                None,
                CommandAction::CreateEntity("passive".into()),
            ),
            MenuItem::action(
                "Faction",
                None,
                CommandAction::CreateEntity("faction".into()),
            ),
            MenuItem::action("Quest", None, CommandAction::CreateEntity("quest".into())),
            MenuItem::action("Recipe", None, CommandAction::CreateEntity("recipe".into())),
            MenuItem::action("Shop", None, CommandAction::CreateEntity("shop".into())),
            MenuItem::action("Deity", None, CommandAction::CreateEntity("deity".into())),
        ];

        let screen_items: Vec<MenuItem> = ScreenId::all()
            .iter()
            .filter(|id| id.fkey().is_some())
            .map(|id| {
                let shortcut = id.fkey().map(|n| format!("F{n}"));
                MenuItem::action(
                    id.name(),
                    shortcut,
                    CommandAction::SwitchScreen(id.as_index()),
                )
            })
            .collect();

        vec![
            Menu::new(
                "World",
                'w',
                vec![
                    MenuItem::submenu("New", new_items),
                    MenuItem::separator(),
                    MenuItem::action("Save", Some("Ctrl+S".into()), CommandAction::SaveEntity),
                    MenuItem::action(
                        "Save All",
                        Some("Ctrl+Shift+S".into()),
                        CommandAction::SaveAllEntities,
                    ),
                    MenuItem::action("Revert Entity", None, CommandAction::RevertEntity),
                    MenuItem::action(
                        "Refresh / Reload",
                        Some("Ctrl+R".into()),
                        CommandAction::ReloadContent,
                    ),
                    MenuItem::separator(),
                    MenuItem::action("Connect / Reconnect", None, CommandAction::ConnectServer),
                    MenuItem::action("Disconnect Server", None, CommandAction::DisconnectServer),
                    MenuItem::separator(),
                    MenuItem::action("Quit", Some("Ctrl+D".into()), CommandAction::Quit),
                ],
            ),
            Menu::new(
                "View",
                'v',
                vec![
                    MenuItem::submenu("Screens", screen_items),
                    MenuItem::action(
                        "Spade Logs",
                        Some("F6".into()),
                        CommandAction::SwitchScreen(ScreenId::SpadeLogs.as_index()),
                    ),
                    MenuItem::separator(),
                    MenuItem::action(
                        "Toggle Raw TOML View",
                        Some("Ctrl+E".into()),
                        CommandAction::ToggleViewMode,
                    ),
                    MenuItem::action("Search", Some("/".into()), CommandAction::ToggleSearch),
                    MenuItem::separator(),
                    MenuItem::action("Expand All", None, CommandAction::ExpandAll),
                    MenuItem::action("Collapse All", None, CommandAction::CollapseAll),
                ],
            ),
            Menu::new(
                "Help",
                'h',
                vec![
                    MenuItem::action("Shortcuts", Some("?".into()), CommandAction::ToggleHelp),
                    MenuItem::separator(),
                    MenuItem::action("About", None, CommandAction::ShowAbout),
                ],
            ),
        ]
    }

    pub fn close_all(&mut self) {
        self.open_menu = None;
        self.selected = None;
        self.hovered = None;
        self.open_submenu = None;
    }

    pub fn render_top_bar(&mut self, buf: &mut Buffer, area: Rect, screen_name: &str) {
        if area.height < 1 {
            return;
        }

        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_bg(theme::PANEL);
            }
        }

        let mut x = area.x;

        buf.set_string(
            x,
            area.y,
            " ",
            Style::default().fg(theme::FG).bg(theme::PANEL),
        );
        x += 1;

        buf.set_string(
            x,
            area.y,
            APP_NAME,
            Style::default().fg(theme::FG).bg(theme::PANEL),
        );
        for (i, _) in APP_NAME.char_indices() {
            let cx = x + i as u16;
            if let Some(cell) = buf.cell_mut((cx, area.y)) {
                cell.set_fg(theme::BG);
                cell.set_bg(theme::FG);
            }
        }
        x += APP_NAME.len() as u16;

        for (i, menu) in self.menus.iter_mut().enumerate() {
            menu.x_pos = x;
            let is_active = self.open_menu == Some(i) || self.hovered_label == Some(i);
            let label = format!(" {} ", menu.label);
            let (fg, bg) = if is_active {
                (theme::BG, theme::FG)
            } else {
                (theme::FG, theme::PANEL)
            };
            buf.set_string(x, area.y, &label, Style::default().fg(fg).bg(bg));
            x += label.len() as u16;
        }

        let used = x - area.x;
        let name_w = screen_name.chars().count() as u16;
        let min_x = used.saturating_add(1);
        let sx = (area.width.saturating_sub(name_w) / 2).max(min_x);
        if sx + name_w <= area.width {
            buf.set_string(
                area.x + sx,
                area.y,
                screen_name,
                Style::default().fg(theme::FG_MUTED).bg(theme::PANEL),
            );
        }
    }

    pub fn render_dropdowns(&mut self, buf: &mut Buffer, area: Rect) {
        if self.open_menu.is_none() {
            return;
        }
        let Some(menu_idx) = self.open_menu else {
            return;
        };
        let menu = &self.menus[menu_idx];

        let items: Vec<&MenuItem> = menu.items.iter().collect();
        let dropdown_rect = self.dropdown_rect(area, menu_idx, &items);
        self.render_dropdown(
            buf,
            dropdown_rect,
            &items,
            self.selected,
            self.hovered,
            false,
        );

        if let Some(ref sub) = self.open_submenu {
            let sub_idx = sub.0;
            if sub_idx < menu.items.len() {
                let item = &menu.items[sub_idx];
                if item.has_submenu() {
                    let sub_items: Vec<&MenuItem> = item.submenu.iter().collect();
                    let sub_rect = self.submenu_rect(area, dropdown_rect, sub_idx, &sub_items);
                    self.render_dropdown(
                        buf,
                        sub_rect,
                        &sub_items,
                        sub.1.selected,
                        sub.1.hovered,
                        false,
                    );
                }
            }
        }
    }

    fn dropdown_rect(&self, area: Rect, menu_idx: usize, items: &[&MenuItem]) -> Rect {
        let menu = &self.menus[menu_idx];
        let mut max_w = 0u16;
        for item in items {
            if item.is_separator() {
                continue;
            }
            let label_w = item.label.len() as u16;
            let shortcut_w = item
                .shortcut
                .as_ref()
                .map(|s| s.len() as u16 + 2)
                .unwrap_or(0);
            max_w = max_w.max(label_w + shortcut_w);
        }
        let w = (max_w + 6).clamp(18, 40).min(area.width);
        let mut dropdown_x = menu.x_pos;
        if dropdown_x + w > area.x + area.width {
            dropdown_x = (area.x + area.width).saturating_sub(w);
        }
        let h = items.len() as u16 + 2;
        Rect::new(
            dropdown_x,
            area.y + 1,
            w,
            h.min(area.height.saturating_sub(2)),
        )
    }

    fn submenu_rect(
        &self,
        area: Rect,
        parent_rect: Rect,
        item_idx: usize,
        items: &[&MenuItem],
    ) -> Rect {
        let mut max_w = 0u16;
        for item in items {
            if item.is_separator() {
                continue;
            }
            let label_w = item.label.len() as u16;
            let shortcut_w = item
                .shortcut
                .as_ref()
                .map(|s| s.len() as u16 + 2)
                .unwrap_or(0);
            max_w = max_w.max(label_w + shortcut_w);
        }
        let w = (max_w + 6).clamp(18, 36).min(area.width.max(4));
        let sub_x = parent_rect.x.saturating_add(parent_rect.width);
        let sub_x = sub_x.min(area.x + area.width.saturating_sub(w));
        let item_y = parent_rect
            .y
            .saturating_add(1)
            .saturating_add(item_idx as u16);
        let h = (items.len() as u16 + 2).min(area.height.saturating_sub(2));
        Rect::new(sub_x, item_y, w, h)
    }

    fn render_dropdown(
        &self,
        buf: &mut Buffer,
        rect: Rect,
        items: &[&MenuItem],
        selected: Option<usize>,
        hovered: Option<usize>,
        _is_sub: bool,
    ) {
        if rect.height < 3 || rect.width < 4 {
            return;
        }
        render_dropdown_box(buf, rect, theme::border_accent());

        for (i, item) in items.iter().enumerate() {
            let y = rect.y + 1 + i as u16;
            if y >= rect.y + rect.height.saturating_sub(1) {
                break;
            }

            if item.is_separator() {
                let sep_x = rect.x.saturating_add(2);
                let sep_end = rect.x + rect.width.saturating_sub(2);
                for sx in sep_x..sep_end {
                    if let Some(cell) = buf.cell_mut((sx, y)) {
                        cell.set_char('─');
                        cell.set_fg(theme::FG_MUTED);
                        cell.set_bg(theme::BG);
                    }
                }
                continue;
            }

            let is_hovered = hovered == Some(i);
            let is_sel = selected == Some(i);
            let highlighted = is_hovered || is_sel;

            if highlighted {
                highlight_dropdown_row(buf, rect, y);
            }

            let item_style = dropdown_item_style(highlighted);

            let inner_w = rect.width.saturating_sub(2) as usize;
            let label = &item.label;
            let label_trimmed: String = label.chars().take(inner_w.saturating_sub(3)).collect();

            buf.set_string(rect.x + 2, y, &label_trimmed, item_style);

            let label_end = rect.x + 2 + label_trimmed.len() as u16;

            if item.has_submenu() {
                let is_open = self.open_submenu.as_ref().is_some_and(|s| s.0 == i);
                let arrow = if is_open { "▾" } else { "▸" };
                buf.set_string(rect.x + rect.width.saturating_sub(3), y, arrow, item_style);
            } else if let Some(ref shortcut) = item.shortcut {
                let shortcut_x = rect.x + rect.width.saturating_sub(2 + shortcut.len() as u16);
                if shortcut_x > label_end + 1 {
                    buf.set_string(shortcut_x, y, shortcut, item_style);
                }
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<CommandAction> {
        if let Some(menu_idx) = self.open_menu {
            if menu_idx >= self.menus.len() {
                self.close_all();
                return None;
            }
            let items = &self.menus[menu_idx].items;
            let visible: Vec<(usize, &MenuItem)> = items
                .iter()
                .enumerate()
                .filter(|(_, it)| !it.is_separator())
                .collect();

            if let Some(ref mut sub) = self.open_submenu {
                let sub_items = &items[sub.0].submenu;
                let sub_visible: Vec<(usize, &MenuItem)> = sub_items
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| !it.is_separator())
                    .collect();

                match key.code {
                    KeyCode::Up => {
                        if let Some(sel) = sub.1.selected {
                            let pos = sub_visible.iter().position(|(i, _)| *i == sel);
                            if let Some(p) = pos {
                                if p > 0 {
                                    sub.1.selected = Some(sub_visible[p - 1].0);
                                }
                            }
                        } else {
                            sub.1.selected = sub_visible.first().map(|(i, _)| *i);
                        }
                        return None;
                    }
                    KeyCode::Down => {
                        if let Some(sel) = sub.1.selected {
                            let pos = sub_visible.iter().position(|(i, _)| *i == sel);
                            if let Some(p) = pos {
                                if p + 1 < sub_visible.len() {
                                    sub.1.selected = Some(sub_visible[p + 1].0);
                                }
                            }
                        } else {
                            sub.1.selected = sub_visible.first().map(|(i, _)| *i);
                        }
                        return None;
                    }
                    KeyCode::Left | KeyCode::Esc => {
                        let parent_idx = sub.0;
                        self.open_submenu = None;
                        self.selected = Some(parent_idx);
                        return None;
                    }
                    KeyCode::Enter | KeyCode::Right => {
                        if let Some(sel) = sub.1.selected {
                            if sel < sub_items.len() {
                                let item = &sub_items[sel];
                                if let Some(ref action) = item.action {
                                    let a = action.clone();
                                    self.close_all();
                                    return Some(a);
                                }
                            }
                        }
                        return None;
                    }
                    _ => {}
                }
                return None;
            }

            match key.code {
                KeyCode::Up => {
                    if let Some(sel) = self.selected {
                        let pos = visible.iter().position(|(i, _)| *i == sel);
                        if let Some(p) = pos {
                            if p > 0 {
                                self.selected = Some(visible[p - 1].0);
                            }
                        }
                    } else {
                        self.selected = visible.first().map(|(i, _)| *i);
                    }
                    None
                }
                KeyCode::Down => {
                    if let Some(sel) = self.selected {
                        let pos = visible.iter().position(|(i, _)| *i == sel);
                        if let Some(p) = pos {
                            if p + 1 < visible.len() {
                                self.selected = Some(visible[p + 1].0);
                            }
                        }
                    } else {
                        self.selected = visible.first().map(|(i, _)| *i);
                    }
                    None
                }
                KeyCode::Right => {
                    if let Some(sel) = self.selected {
                        if sel < items.len() && items[sel].has_submenu() {
                            let first_sub =
                                items[sel].submenu.iter().position(|it| !it.is_separator());
                            self.open_submenu = Some(Box::new((
                                sel,
                                SubmenuState {
                                    selected: first_sub,
                                    hovered: None,
                                },
                            )));
                            return None;
                        }
                    }
                    if !self.menus.is_empty() {
                        let next_menu = (menu_idx + 1) % self.menus.len();
                        let first_sel = self.menus[next_menu]
                            .items
                            .iter()
                            .position(|it| !it.is_separator());
                        self.open_menu = Some(next_menu);
                        self.open_submenu = None;
                        self.selected = first_sel;
                        self.hovered = None;
                    }
                    None
                }
                KeyCode::Left => {
                    if !self.menus.is_empty() {
                        let prev_menu = (menu_idx + self.menus.len() - 1) % self.menus.len();
                        let first_sel = self.menus[prev_menu]
                            .items
                            .iter()
                            .position(|it| !it.is_separator());
                        self.open_menu = Some(prev_menu);
                        self.open_submenu = None;
                        self.selected = first_sel;
                        self.hovered = None;
                    }
                    None
                }
                KeyCode::Esc => {
                    self.close_all();
                    None
                }
                KeyCode::Enter => {
                    if let Some(sel) = self.selected {
                        if sel < items.len() {
                            let item = &items[sel];
                            if item.has_submenu() {
                                let first_sub =
                                    item.submenu.iter().position(|it| !it.is_separator());
                                self.open_submenu = Some(Box::new((
                                    sel,
                                    SubmenuState {
                                        selected: first_sub,
                                        hovered: None,
                                    },
                                )));
                                return None;
                            }
                            if let Some(ref action) = item.action {
                                let a = action.clone();
                                self.close_all();
                                return Some(a);
                            }
                        }
                    }
                    None
                }
                _ => None,
            }
        } else {
            match key.code {
                KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => {
                    let lower = c.to_ascii_lowercase();
                    for (i, menu) in self.menus.iter().enumerate() {
                        if menu.hotkey == lower {
                            if self.open_menu == Some(i) {
                                self.close_all();
                            } else {
                                self.open_menu = Some(i);
                                self.selected = None;
                                self.hovered = None;
                            }
                            return None;
                        }
                    }
                    None
                }
                _ => None,
            }
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent, full_area: Rect) -> Option<CommandAction> {
        let y = mouse.row;
        let x = mouse.column;

        // Top bar interactions
        if y == full_area.y {
            self.hovered_label = None;
            for (i, menu) in self.menus.iter().enumerate() {
                if x >= menu.x_pos && x < menu.label_end() {
                    self.hovered_label = Some(i);
                    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                        if self.open_menu == Some(i) {
                            self.close_all();
                        } else {
                            self.open_menu = Some(i);
                            self.selected = None;
                            self.hovered = None;
                        }
                        return None;
                    }
                }
            }
            if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                self.close_all();
            }
            return None;
        }

        // Clear top-bar hover once pointer leaves row 0 with no menu open.
        if self.open_menu.is_none() {
            self.hovered_label = None;
        }

        // Dropdown area interactions
        if let Some(menu_idx) = self.open_menu {
            if menu_idx >= self.menus.len() {
                return None;
            }
            let menu = &self.menus[menu_idx];
            let items: Vec<&MenuItem> = menu.items.iter().collect();
            let dropdown_rect = self.dropdown_rect(full_area, menu_idx, &items);

            let in_dropdown_interior = x > dropdown_rect.x
                && x < dropdown_rect.x + dropdown_rect.width.saturating_sub(1)
                && y > dropdown_rect.y
                && y < dropdown_rect.y + dropdown_rect.height.saturating_sub(1);

            if in_dropdown_interior {
                let row = (y - dropdown_rect.y - 1) as usize;
                if row < items.len() {
                    let item = items[row];
                    if item.is_separator() {
                        self.hovered = None;
                        return None;
                    }
                    self.hovered = Some(row);

                    if matches!(mouse.kind, MouseEventKind::Moved) {
                        let moving_right = x > self.last_hover_col;
                        self.last_hover_col = x;
                        if item.has_submenu() {
                            if self.open_submenu.as_ref().is_none_or(|s| s.0 != row) {
                                self.open_submenu = Some(Box::new((
                                    row,
                                    SubmenuState {
                                        selected: None,
                                        hovered: None,
                                    },
                                )));
                            }
                        } else if !(self.open_submenu.is_some() && moving_right) {
                            self.open_submenu = None;
                        }
                        return None;
                    }
                    self.last_hover_col = x;

                    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                        if item.has_submenu() {
                            self.open_submenu = Some(Box::new((
                                row,
                                SubmenuState {
                                    selected: None,
                                    hovered: None,
                                },
                            )));
                            return None;
                        }
                        if let Some(ref action) = item.action {
                            let a = action.clone();
                            self.close_all();
                            return Some(a);
                        }
                    }
                    return None;
                }
            }

            // Check submenu
            let mut in_submenu_interior = false;
            let submenu_stuff = self.open_submenu.as_ref().map(|sub| {
                let item = &menu.items[sub.0];
                (sub.0, item.has_submenu())
            });
            if let Some((sub_idx, has_sub)) = submenu_stuff {
                if has_sub {
                    let item = &menu.items[sub_idx];
                    let sub_items: Vec<&MenuItem> = item.submenu.iter().collect();
                    let sub_rect = self.submenu_rect(full_area, dropdown_rect, sub_idx, &sub_items);

                    if x > sub_rect.x
                        && x < sub_rect.x + sub_rect.width.saturating_sub(1)
                        && y > sub_rect.y
                        && y < sub_rect.y + sub_rect.height.saturating_sub(1)
                    {
                        in_submenu_interior = true;
                        let row = (y - sub_rect.y - 1) as usize;
                        if row < sub_items.len() {
                            let sub_item = sub_items[row];
                            if sub_item.is_separator() {
                                if let Some(ref mut sub) = self.open_submenu {
                                    sub.1.hovered = None;
                                }
                                return None;
                            }
                            if let Some(ref mut sub) = self.open_submenu {
                                sub.1.hovered = Some(row);
                            }

                            if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                                if let Some(ref action) = sub_item.action {
                                    let a = action.clone();
                                    self.close_all();
                                    return Some(a);
                                }
                            }
                            return None;
                        }
                    }
                }
            }

            if !in_dropdown_interior {
                self.hovered = None;
            }
            if !in_submenu_interior {
                if let Some(ref mut sub) = self.open_submenu {
                    sub.1.hovered = None;
                }
            }

            if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                self.close_all();
            }
            return None;
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bar_centers_screen_name_on_full_terminal_width() {
        let mut menu_bar = MenuBar::new();
        let area = Rect::new(0, 0, 100, 1);
        let mut buf = Buffer::empty(area);
        let title = "Live Dashboard";
        menu_bar.render_top_bar(&mut buf, area, title);

        let line: String = (0..area.width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect();
        let byte_idx = line.find(title).expect("screen title should render");
        let start_col = line[..byte_idx].chars().count() as u16;
        assert_eq!(start_col, (100 - title.chars().count() as u16) / 2);

        // Clamped bar clamps after menu items without overlapping "Help"
        let clamped = Rect::new(0, 0, 44, 1);
        let mut clamped_buf = Buffer::empty(clamped);
        menu_bar.render_top_bar(&mut clamped_buf, clamped, title);
        let clamped_line: String = (0..clamped.width)
            .map(|x| clamped_buf[(x, 0)].symbol().to_string())
            .collect();
        assert!(clamped_line.contains("Help"));
        assert!(clamped_line.contains(title));

        // Ultra-narrow bar omits the title instead of overlapping menu items
        let ultra_narrow = Rect::new(0, 0, 35, 1);
        let mut ultra_buf = Buffer::empty(ultra_narrow);
        menu_bar.render_top_bar(&mut ultra_buf, ultra_narrow, title);
        let ultra_line: String = (0..ultra_narrow.width)
            .map(|x| ultra_buf[(x, 0)].symbol().to_string())
            .collect();
        assert!(ultra_line.contains("Help"));
        assert!(!ultra_line.contains(title));
    }
}
