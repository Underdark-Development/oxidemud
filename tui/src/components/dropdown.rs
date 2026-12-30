//! Shared dropdown frame helpers and reusable fuzzy-searchable [`DropdownList`].

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, BorderType, Borders, Widget},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::components::TextInput;
use crate::components::fuzzy::{fuzzy_highlight_indices, fuzzy_match_item};
use crate::screens::has_action_modifier;
use crate::theme;

/// Draw the rounded border block and fill the interior with the canvas style.
pub fn render_dropdown_box(buf: &mut Buffer, rect: Rect, border_style: Style) {
    if rect.width < 4 || rect.height < 3 {
        return;
    }
    ratatui::widgets::Clear.render(rect, buf);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .style(theme::canvas_style());
    let inner = block.inner(rect);
    block.render(rect, buf);
    for y in inner.y..inner.y + inner.height {
        for x in inner.x..inner.x + inner.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_char(' ');
                cell.set_style(theme::canvas_style());
            }
        }
    }
}

/// Apply full-row selected background for a dropdown item row.
pub fn highlight_dropdown_row(buf: &mut Buffer, rect: Rect, y: u16) {
    for x in rect.x + 1..rect.x + rect.width - 1 {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_bg(theme::PRIMARY);
        }
    }
}

/// Style for a dropdown item label (highlighted or normal).
pub fn dropdown_item_style(highlighted: bool) -> Style {
    if highlighted {
        theme::selected_row()
    } else {
        Style::default().fg(theme::FG_MUTED).bg(theme::BG)
    }
}

/// Result of handling input inside [`DropdownList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownAction {
    Handled,
    Selected(usize),
    Dismiss,
}

/// Threshold above which dropdowns automatically enable live fuzzy search.
const AUTO_SEARCH_THRESHOLD: usize = 8;

/// Reusable floating dropdown selection menu anchored below (or above) a field.
///
/// Automatically enables live fuzzy search when `options.len() > 8` or when
/// display labels are supplied via [`DropdownList::with_labels`].
#[derive(Debug, Clone)]
pub struct DropdownList {
    pub options: Vec<String>,
    pub labels: Vec<Option<String>>,
    /// Canonical index into `options` of the currently highlighted item.
    pub selected: usize,
    pub scroll: usize,
    pub anchor: Rect,
    pub popup_rect: Option<Rect>,
    pub row_rects: Vec<(usize, Rect)>,
    pub max_visible: usize,
    pub searchable: bool,
    pub filter_input: TextInput,
    /// Canonical indices into `options` matching `filter_input`, sorted by score.
    pub filtered_indices: Vec<usize>,
    filtered_pos: usize,
}

impl DropdownList {
    pub fn new(options: Vec<String>, selected: usize, anchor: Rect) -> Self {
        let len = options.len();
        let sel = if len == 0 { 0 } else { selected.min(len - 1) };
        let filtered_indices: Vec<usize> = (0..len).collect();
        let searchable = len > AUTO_SEARCH_THRESHOLD;
        Self {
            options,
            labels: Vec::new(),
            selected: sel,
            scroll: 0,
            anchor,
            popup_rect: None,
            row_rects: Vec::new(),
            max_visible: 10,
            searchable,
            filter_input: TextInput::new().with_placeholder("type to filter..."),
            filtered_indices,
            filtered_pos: sel,
        }
    }

    /// Explicitly enable or disable live fuzzy search.
    pub fn with_searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self.refilter(false);
        self
    }

    /// Attach optional secondary display labels (parallel to `options`).
    /// Automatically enables fuzzy search for easier content-pointer lookup.
    pub fn with_labels(mut self, labels: Vec<Option<String>>) -> Self {
        let has_any = labels.iter().any(|l| l.is_some());
        self.labels = labels;
        if has_any || self.options.len() > AUTO_SEARCH_THRESHOLD {
            self.searchable = true;
        }
        self.refilter(false);
        self
    }

    fn label_for(&self, canonical_idx: usize) -> Option<&str> {
        self.labels
            .get(canonical_idx)
            .and_then(|l| l.as_deref())
            .filter(|s| !s.is_empty())
    }

    fn refilter(&mut self, reset_to_top: bool) {
        let q = self.filter_input.text.trim();
        if !self.searchable || q.is_empty() {
            self.filtered_indices = (0..self.options.len()).collect();
            if reset_to_top {
                self.filtered_pos = 0;
                self.scroll = 0;
            } else {
                self.filtered_pos = self
                    .filtered_indices
                    .iter()
                    .position(|&i| i == self.selected)
                    .unwrap_or(0);
            }
        } else {
            let mut scored: Vec<(i32, usize)> = self
                .options
                .iter()
                .enumerate()
                .filter_map(|(i, opt)| fuzzy_match_item(q, opt, self.label_for(i)).map(|s| (s, i)))
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            self.filtered_indices = scored.into_iter().map(|(_, i)| i).collect();
            self.filtered_pos = 0;
            self.scroll = 0;
        }

        if let Some(&canon) = self.filtered_indices.get(self.filtered_pos) {
            self.selected = canon;
        }
    }

    fn set_filtered_pos(&mut self, pos: usize) {
        if self.filtered_indices.is_empty() {
            self.filtered_pos = 0;
            return;
        }
        let clamped = pos.min(self.filtered_indices.len() - 1);
        self.filtered_pos = clamped;
        self.selected = self.filtered_indices[clamped];
    }

    pub fn render(&mut self, viewport: Rect, buf: &mut Buffer, mouse_pos: Option<(u16, u16)>) {
        self.row_rects.clear();
        self.popup_rect = None;
        if self.options.is_empty() || viewport.width < 8 || viewport.height < 4 {
            return;
        }

        let max_opt_w = self
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let id_w = UnicodeWidthStr::width(o.as_str()) as u16;
                let lbl_w = self
                    .label_for(i)
                    .map(|l| UnicodeWidthStr::width(l) as u16 + 2)
                    .unwrap_or(0);
                id_w + lbl_w
            })
            .max()
            .unwrap_or(10);
        let search_extra = u16::from(self.searchable);
        let min_w = if self.searchable { 26 } else { 14 };
        let desired_w = (max_opt_w + 4).max(self.anchor.width.min(36)).max(min_w);
        let max_w = viewport.width.saturating_sub(2);
        let width = desired_w.min(max_w).max(min_w.min(max_w));

        let avail_items = self.filtered_indices.len().max(1);
        let max_vis_cap = viewport.height.saturating_sub(4 + search_extra).max(1) as usize;
        let vis_count = avail_items.min(self.max_visible).min(max_vis_cap).max(1);
        let height = (vis_count as u16) + 2 + search_extra;

        let x = self
            .anchor
            .x
            .min(viewport.x + viewport.width.saturating_sub(width));
        let below_y = self.anchor.y + self.anchor.height;
        let y = if below_y + height <= viewport.y + viewport.height {
            below_y
        } else {
            self.anchor.y.saturating_sub(height).max(viewport.y)
        };

        let rect = Rect::new(x, y, width, height);
        self.popup_rect = Some(rect);
        render_dropdown_box(buf, rect, theme::border_accent());

        let inner_w = width.saturating_sub(2);
        let list_top_y = rect.y + 1 + search_extra;

        if self.searchable {
            let search_y = rect.y + 1;
            for cx in rect.x + 1..rect.x + width.saturating_sub(1) {
                if let Some(cell) = buf.cell_mut((cx, search_y)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::BG_DARK);
                }
            }
            buf.set_string(
                rect.x + 1,
                search_y,
                " / ",
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
            let count_str = format!("{}/{} ", self.filtered_indices.len(), self.options.len());
            let count_w = count_str.len() as u16;
            if inner_w > count_w + 5 {
                let count_x = rect.x + 1 + inner_w.saturating_sub(count_w);
                buf.set_string(
                    count_x,
                    search_y,
                    &count_str,
                    Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
                );
                let input_rect =
                    Rect::new(rect.x + 4, search_y, inner_w.saturating_sub(count_w + 4), 1);
                self.filter_input.render(
                    buf,
                    input_rect,
                    true,
                    Style::default().fg(theme::FG).bg(theme::BG_DARK),
                    Style::default().fg(theme::FG_FAINT).bg(theme::BG_DARK),
                );
            }
        }

        if self.filtered_indices.is_empty() {
            buf.set_stringn(
                rect.x + 1,
                list_top_y,
                " (no matches)",
                inner_w as usize,
                Style::default().fg(theme::FG_MUTED).bg(theme::BG),
            );
            return;
        }

        if self.filtered_pos < self.scroll {
            self.scroll = self.filtered_pos;
        } else if self.filtered_pos >= self.scroll + vis_count {
            self.scroll = self.filtered_pos + 1 - vis_count;
        }

        let query = self.filter_input.text.trim().to_string();

        for (row_idx, &canon_idx) in self
            .filtered_indices
            .iter()
            .skip(self.scroll)
            .take(vis_count)
            .enumerate()
        {
            let sy = list_top_y + row_idx as u16;
            let row_rect = Rect::new(rect.x + 1, sy, inner_w, 1);
            self.row_rects.push((canon_idx, row_rect));

            let is_hovered = mouse_pos.is_some_and(|(c, r)| {
                c >= row_rect.x
                    && c < row_rect.x + row_rect.width
                    && r >= row_rect.y
                    && r < row_rect.y + row_rect.height
            });
            let is_sel = self.scroll + row_idx == self.filtered_pos;
            if is_sel {
                highlight_dropdown_row(buf, rect, sy);
            } else if is_hovered {
                for cx in row_rect.x..row_rect.x + row_rect.width {
                    if let Some(cell) = buf.cell_mut((cx, sy)) {
                        cell.set_bg(theme::HOVER);
                    }
                }
            }
            let base_style = if is_sel {
                dropdown_item_style(true)
            } else if is_hovered {
                Style::default().fg(theme::FG).bg(theme::HOVER)
            } else {
                dropdown_item_style(false)
            };
            let hl_style = if is_sel {
                Style::default()
                    .fg(theme::FG_ON_ACCENT)
                    .bg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(if is_hovered { theme::HOVER } else { theme::BG })
                    .add_modifier(Modifier::BOLD)
            };

            let opt = self
                .options
                .get(canon_idx)
                .map(|s| s.as_str())
                .unwrap_or("");
            let hl_positions = if self.searchable && !query.is_empty() {
                fuzzy_highlight_indices(&query, opt)
            } else {
                Vec::new()
            };

            let mut cx = rect.x + 2;
            let max_x = rect.x + 1 + inner_w;
            for (ci, ch) in opt.chars().enumerate() {
                let cw = UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                if cw == 0 {
                    continue;
                }
                if cx + cw > max_x {
                    break;
                }
                let style = if hl_positions.contains(&ci) {
                    hl_style
                } else {
                    base_style
                };
                if let Some(cell) = buf.cell_mut((cx, sy)) {
                    cell.set_char(ch);
                    cell.set_style(style);
                }
                cx += cw;
            }

            if let Some(lbl) = self.label_for(canon_idx)
                && cx + 3 < max_x
            {
                let lbl_style = if is_sel {
                    Style::default().fg(theme::FG_ON_ACCENT).bg(theme::PRIMARY)
                } else if is_hovered {
                    Style::default().fg(theme::FG_BRIGHT).bg(theme::HOVER)
                } else {
                    Style::default().fg(theme::FG_FAINT).bg(theme::BG)
                };
                let lbl_hl_positions = if self.searchable && !query.is_empty() {
                    fuzzy_highlight_indices(&query, lbl)
                } else {
                    Vec::new()
                };
                cx += 2;
                for (ci, ch) in lbl.chars().enumerate() {
                    let cw = UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                    if cw == 0 {
                        continue;
                    }
                    if cx + cw > max_x {
                        break;
                    }
                    let style = if lbl_hl_positions.contains(&ci) {
                        hl_style
                    } else {
                        lbl_style
                    };
                    if let Some(cell) = buf.cell_mut((cx, sy)) {
                        cell.set_char(ch);
                        cell.set_style(style);
                    }
                    cx += cw;
                }
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> DropdownAction {
        if self.options.is_empty() {
            return DropdownAction::Dismiss;
        }

        if self.searchable {
            let flen = self.filtered_indices.len();
            match key.code {
                KeyCode::Esc => {
                    if !self.filter_input.text.is_empty() {
                        self.filter_input.clear();
                        self.refilter(true);
                        return DropdownAction::Handled;
                    }
                    return DropdownAction::Dismiss;
                }
                KeyCode::Enter => {
                    if flen > 0 {
                        return DropdownAction::Selected(self.selected);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::Up => {
                    if flen > 0 {
                        let next = if self.filtered_pos == 0 {
                            flen - 1
                        } else {
                            self.filtered_pos - 1
                        };
                        self.set_filtered_pos(next);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::Down => {
                    if flen > 0 {
                        self.set_filtered_pos((self.filtered_pos + 1) % flen);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::Char('p') if key.modifiers == KeyModifiers::CONTROL => {
                    if flen > 0 {
                        let next = if self.filtered_pos == 0 {
                            flen - 1
                        } else {
                            self.filtered_pos - 1
                        };
                        self.set_filtered_pos(next);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::Char('n') if key.modifiers == KeyModifiers::CONTROL => {
                    if flen > 0 {
                        self.set_filtered_pos((self.filtered_pos + 1) % flen);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::PageUp => {
                    if flen > 0 {
                        self.set_filtered_pos(self.filtered_pos.saturating_sub(self.max_visible));
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::PageDown => {
                    if flen > 0 {
                        self.set_filtered_pos((self.filtered_pos + self.max_visible).min(flen - 1));
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::Home if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                    if flen > 0 && self.filter_input.text.is_empty() {
                        self.set_filtered_pos(0);
                    } else {
                        self.filter_input.handle_key(key);
                    }
                    return DropdownAction::Handled;
                }
                KeyCode::End if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                    if flen > 0 && self.filter_input.text.is_empty() {
                        self.set_filtered_pos(flen - 1);
                    } else {
                        self.filter_input.handle_key(key);
                    }
                    return DropdownAction::Handled;
                }
                _ => {
                    let prev = self.filter_input.text.clone();
                    self.filter_input.handle_key(key);
                    if self.filter_input.text != prev {
                        self.refilter(true);
                    }
                    return DropdownAction::Handled;
                }
            }
        }

        let len = self.options.len();
        match key.code {
            KeyCode::Esc => DropdownAction::Dismiss,
            KeyCode::Enter | KeyCode::Char(' ') => DropdownAction::Selected(self.selected),
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.selected = if self.selected == 0 {
                    len - 1
                } else {
                    self.selected - 1
                };
                self.filtered_pos = self.selected;
                DropdownAction::Handled
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.selected = (self.selected + 1) % len;
                self.filtered_pos = self.selected;
                DropdownAction::Handled
            }
            KeyCode::Home => {
                self.selected = 0;
                self.filtered_pos = 0;
                DropdownAction::Handled
            }
            KeyCode::End => {
                self.selected = len - 1;
                self.filtered_pos = self.selected;
                DropdownAction::Handled
            }
            KeyCode::Char(c) if !has_action_modifier(&key) => {
                let lc = c.to_ascii_lowercase();
                for step in 1..=len {
                    let idx = (self.selected + step) % len;
                    if self.options[idx]
                        .trim_start()
                        .to_ascii_lowercase()
                        .starts_with(lc)
                    {
                        self.selected = idx;
                        self.filtered_pos = idx;
                        break;
                    }
                }
                DropdownAction::Handled
            }
            _ => DropdownAction::Handled,
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> DropdownAction {
        let flen = self.filtered_indices.len();
        match mouse.kind {
            MouseEventKind::ScrollUp if flen > 0 => {
                self.set_filtered_pos(self.filtered_pos.saturating_sub(1));
                DropdownAction::Handled
            }
            MouseEventKind::ScrollDown if flen > 0 => {
                self.set_filtered_pos((self.filtered_pos + 1).min(flen - 1));
                DropdownAction::Handled
            }
            MouseEventKind::Down(MouseButton::Left) => {
                for &(canon_idx, rect) in &self.row_rects {
                    if mouse.column >= rect.x
                        && mouse.column < rect.x + rect.width
                        && mouse.row >= rect.y
                        && mouse.row < rect.y + rect.height
                    {
                        self.selected = canon_idx;
                        if let Some(pos) =
                            self.filtered_indices.iter().position(|&i| i == canon_idx)
                        {
                            self.filtered_pos = pos;
                        }
                        return DropdownAction::Selected(canon_idx);
                    }
                }
                // Clicking inside the popup chrome (e.g. the `/ filter` bar) must keep it open.
                if let Some(popup) = self.popup_rect
                    && mouse.column >= popup.x
                    && mouse.column < popup.x + popup.width
                    && mouse.row >= popup.y
                    && mouse.row < popup.y + popup.height
                {
                    return DropdownAction::Handled;
                }
                DropdownAction::Dismiss
            }
            _ => DropdownAction::Handled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_list_navigates_selects_and_dismisses() {
        let mut dd = DropdownList::new(
            vec!["north".into(), "south".into(), "northeast".into()],
            0,
            Rect::new(2, 2, 16, 1),
        );
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 20));
        dd.render(Rect::new(0, 0, 40, 20), &mut buf, None);
        assert!(dd.popup_rect.is_some());
        assert_eq!(dd.row_rects.len(), 3);

        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
            DropdownAction::Handled
        );
        assert_eq!(dd.selected, 1);
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            DropdownAction::Selected(1)
        );
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            DropdownAction::Dismiss
        );
    }

    #[test]
    fn searchable_dropdown_filters_by_id_or_label_and_returns_canonical_index() {
        let options = vec![
            "copper_coin".into(),
            "iron_key".into(),
            "healing_potion".into(),
        ];
        let labels = vec![
            Some("Copper Coin".into()),
            Some("Heavy Iron Key".into()),
            Some("Healing Potion".into()),
        ];
        let mut dd = DropdownList::new(options, 0, Rect::new(2, 2, 20, 1)).with_labels(labels);
        assert!(dd.searchable);

        for ch in "hik".chars() {
            assert_eq!(
                dd.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
                DropdownAction::Handled
            );
        }
        assert_eq!(dd.filtered_indices, vec![1]);
        assert_eq!(dd.selected, 1);
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            DropdownAction::Selected(1)
        );

        // First Esc clears query; second Esc dismisses
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            DropdownAction::Handled
        );
        assert!(dd.filter_input.text.is_empty());
        assert_eq!(dd.filtered_indices.len(), 3);
        assert_eq!(
            dd.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            DropdownAction::Dismiss
        );

        // Clicking inside the popup search bar must keep the dropdown open.
        let mut buf = Buffer::empty(Rect::new(0, 0, 60, 20));
        dd.render(Rect::new(0, 0, 60, 20), &mut buf, None);
        let popup = dd.popup_rect.expect("popup rect");
        let click_search = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: popup.x + 3,
            row: popup.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(dd.handle_mouse(click_search), DropdownAction::Handled);

        // Clicking outside dismisses.
        let click_outside = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 58,
            row: 18,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(dd.handle_mouse(click_outside), DropdownAction::Dismiss);
    }
}
