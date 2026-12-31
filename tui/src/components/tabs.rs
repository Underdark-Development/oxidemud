use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Widget,
};

use crate::theme;

/// Visual presentation of [`Tabs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabsStyle {
    /// Equal-width horizontal tabs with active underline on row + 1 (when height >= 2).
    #[default]
    Underline,
    /// Content-sized horizontal tabs with active underline on row + 1 (when height >= 2).
    CompactUnderline,
    /// Compact horizontal chip pills suitable for single-row filter bars.
    Chips,
}

pub struct Tabs<T> {
    pub titles: Vec<String>,
    pub active: usize,
    pub data: Vec<T>,
    pub variant: TabsStyle,
}

impl<T> Tabs<T> {
    pub fn new(titles: Vec<String>, data: Vec<T>) -> Self {
        Tabs {
            titles,
            active: 0,
            data,
            variant: TabsStyle::Underline,
        }
    }

    pub fn with_variant(mut self, variant: TabsStyle) -> Self {
        self.variant = variant;
        self
    }

    /// Computes the visible horizontal sliding window for `CompactUnderline` tabs
    /// so `self.active` always remains on-screen with `‹` / `›` overflow cues.
    fn compact_window(&self, area: Rect) -> (Vec<(usize, Rect)>, bool, bool) {
        if area.height == 0 || area.width == 0 || self.titles.is_empty() {
            return (Vec::new(), false, false);
        }
        let n = self.titles.len();
        let active = self.active.min(n - 1);
        let widths: Vec<u16> = self
            .titles
            .iter()
            .map(|t| t.chars().count() as u16 + 2)
            .collect();

        let fit_from = |start: usize| -> (Vec<(usize, Rect)>, bool, bool) {
            let has_left = start > 0;
            let left_pad = if has_left { 2u16 } else { 0u16 };
            let mut x = area.x + left_pad;
            let mut items = Vec::new();
            let mut end = start;
            while end < n {
                let is_last = end + 1 == n;
                let right_reserve = if is_last { 0u16 } else { 2u16 };
                let avail = (area.x + area.width)
                    .saturating_sub(right_reserve)
                    .saturating_sub(x);
                let w = widths[end];
                if !items.is_empty() && w > avail {
                    break;
                }
                let clipped_w = w.min((area.x + area.width).saturating_sub(x));
                if clipped_w == 0 {
                    break;
                }
                items.push((end, Rect::new(x, area.y, clipped_w, 1)));
                x = x.saturating_add(clipped_w + 2);
                end += 1;
            }
            let has_right = end < n;
            (items, has_left, has_right)
        };

        let mut start = 0usize;
        loop {
            let (items, has_left, has_right) = fit_from(start);
            let last_vis = items.last().map(|(i, _)| *i).unwrap_or(start);
            if active <= last_vis || start >= active {
                return (items, has_left, has_right);
            }
            start += 1;
        }
    }

    /// Compute bounding rects for every tab inside `area`.
    pub fn tab_rects(&self, area: Rect) -> Vec<Rect> {
        if area.height == 0 || area.width == 0 || self.titles.is_empty() {
            return Vec::new();
        }
        match self.variant {
            TabsStyle::Underline => {
                let tab_width = (area.width / self.titles.len() as u16).max(1);
                self.titles
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        let x = area.x + i as u16 * tab_width;
                        let w = tab_width.min((area.x + area.width).saturating_sub(x));
                        Rect::new(x, area.y, w, 1)
                    })
                    .collect()
            }
            TabsStyle::CompactUnderline => self
                .compact_window(area)
                .0
                .into_iter()
                .map(|(_, r)| r)
                .collect(),
            TabsStyle::Chips => {
                let mut rects = Vec::with_capacity(self.titles.len());
                let mut x = area.x;
                for title in &self.titles {
                    let w = title.chars().count() as u16 + 2;
                    if x >= area.x + area.width {
                        break;
                    }
                    let clipped_w = w.min((area.x + area.width).saturating_sub(x));
                    rects.push(Rect::new(x, area.y, clipped_w, 1));
                    x = x.saturating_add(clipped_w + 1);
                }
                rects
            }
        }
    }

    /// Hit-test `(col, row)` against tab rects rendered inside `area`.
    pub fn hit_test(&self, area: Rect, col: u16, row: u16) -> Option<usize> {
        if self.variant == TabsStyle::CompactUnderline {
            let (items, _, _) = self.compact_window(area);
            return items
                .into_iter()
                .find(|(_, r)| {
                    col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
                })
                .map(|(orig_idx, _)| orig_idx);
        }
        self.tab_rects(area)
            .iter()
            .position(|r| col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height)
    }

    pub fn select(&mut self, index: usize) {
        if index < self.titles.len() {
            self.active = index;
        }
    }

    pub fn next(&mut self) {
        if !self.titles.is_empty() {
            self.active = (self.active + 1) % self.titles.len();
        }
    }

    pub fn prev(&mut self) {
        if self.titles.is_empty() {
            return;
        }
        self.active = if self.active == 0 {
            self.titles.len() - 1
        } else {
            self.active - 1
        };
    }

    pub fn active_data(&self) -> Option<&T> {
        self.data.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut T> {
        self.data.get_mut(self.active)
    }
}

impl<T> Widget for &Tabs<T> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.height < 1 || area.width < 1 || self.titles.is_empty() {
            return;
        }

        match self.variant {
            TabsStyle::CompactUnderline => {
                let (items, has_left, has_right) = self.compact_window(area);
                let cue_style = Style::default().fg(theme::FG_MUTED);
                if has_left && area.width >= 2 {
                    buf.set_string(area.x, area.y, "‹ ", cue_style);
                }
                for (i, tab_area) in items {
                    if tab_area.width == 0 {
                        continue;
                    }
                    let title = &self.titles[i];
                    let is_active = i == self.active;
                    let style = if is_active {
                        Style::default()
                            .fg(theme::PRIMARY)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::FG_MUTED)
                    };
                    let padded = format!(" {title} ");
                    let line = Line::from(Span::styled(padded, style));
                    buf.set_line(tab_area.x, tab_area.y, &line, tab_area.width);
                    if is_active && area.height >= 2 {
                        let underline = Line::from(Span::styled(
                            "─".repeat(tab_area.width as usize),
                            Style::default()
                                .fg(theme::PRIMARY)
                                .add_modifier(Modifier::BOLD),
                        ));
                        buf.set_line(tab_area.x, tab_area.y + 1, &underline, tab_area.width);
                    }
                }
                if has_right && area.width >= 2 {
                    buf.set_string(area.x + area.width - 2, area.y, " ›", cue_style);
                }
            }
            TabsStyle::Underline => {
                let rects = self.tab_rects(area);
                for (i, (title, tab_area)) in self.titles.iter().zip(rects.iter()).enumerate() {
                    if tab_area.width == 0 {
                        continue;
                    }
                    let is_active = i == self.active;
                    let style = if is_active {
                        Style::default()
                            .fg(theme::PRIMARY)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::FG_MUTED)
                    };

                    let padding = tab_area
                        .width
                        .saturating_sub(title.chars().count() as u16 + 2)
                        / 2;
                    let padded = format!(" {}{} ", " ".repeat(padding as usize), title);

                    let line = Line::from(Span::styled(padded, style));
                    buf.set_line(tab_area.x, tab_area.y, &line, tab_area.width);

                    if is_active && area.height >= 2 {
                        let underline = Line::from(Span::styled(
                            "─".repeat(tab_area.width as usize),
                            Style::default()
                                .fg(theme::PRIMARY)
                                .add_modifier(Modifier::BOLD),
                        ));
                        buf.set_line(tab_area.x, tab_area.y + 1, &underline, tab_area.width);
                    }
                }
            }
            TabsStyle::Chips => {
                let rects = self.tab_rects(area);
                for (i, (title, rect)) in self.titles.iter().zip(rects.iter()).enumerate() {
                    let is_active = i == self.active;
                    let style = if is_active {
                        Style::default()
                            .fg(theme::FG_ON_ACCENT)
                            .bg(theme::PRIMARY)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::FG_MUTED).bg(theme::PANEL)
                    };
                    let label = format!(" {title} ");
                    buf.set_line(
                        rect.x,
                        rect.y,
                        &Line::from(Span::styled(label, style)),
                        rect.width,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_underline_scrolls_to_active_tab_and_preserves_hit_test_index() {
        let titles = vec![
            "All".into(),
            "Identity".into(),
            "Combat & Stats".into(),
            "Behavior & AI".into(),
            "Loot & Scripts".into(),
            "Custom Params".into(),
        ];
        let mut tabs =
            Tabs::new(titles, vec![0, 1, 2, 3, 4, 5]).with_variant(TabsStyle::CompactUnderline);
        tabs.select(5);

        let area = Rect::new(0, 0, 36, 2);
        let mut buf = Buffer::empty(area);
        (&tabs).render(area, &mut buf);
        let row0: String = (0..area.width).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(row0.starts_with("‹ "));
        assert!(row0.contains("Custom Params"));

        let (items, has_left, has_right) = tabs.compact_window(area);
        assert!(has_left);
        assert!(!has_right);
        let (orig_idx, last_rect) = items.last().copied().expect("last visible tab");
        assert_eq!(orig_idx, 5);
        assert_eq!(tabs.hit_test(area, last_rect.x + 1, last_rect.y), Some(5));
    }
}
