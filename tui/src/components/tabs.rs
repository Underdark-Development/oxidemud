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
            TabsStyle::CompactUnderline => {
                let mut rects = Vec::with_capacity(self.titles.len());
                let mut x = area.x;
                for title in &self.titles {
                    let w = title.chars().count() as u16 + 2;
                    if x >= area.x + area.width {
                        break;
                    }
                    let clipped_w = w.min((area.x + area.width).saturating_sub(x));
                    rects.push(Rect::new(x, area.y, clipped_w, 1));
                    x = x.saturating_add(clipped_w + 2);
                }
                rects
            }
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

        let rects = self.tab_rects(area);
        match self.variant {
            TabsStyle::Underline | TabsStyle::CompactUnderline => {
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

                    let padding = if self.variant == TabsStyle::CompactUnderline {
                        0
                    } else {
                        tab_area
                            .width
                            .saturating_sub(title.chars().count() as u16 + 2)
                            / 2
                    };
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
