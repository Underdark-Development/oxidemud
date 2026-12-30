//! Borderless horizontal KPI metric strip (`BG_DARK` tiles with muted label + bold value).

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};

use crate::theme;

/// Single KPI tile displayed in a [`MetricStrip`].
#[derive(Debug, Clone)]
pub struct MetricTile {
    pub label: String,
    pub value: String,
    pub tone: Option<Color>,
}

impl MetricTile {
    pub fn new(label: impl Into<String>, value: impl Into<String>, tone: Option<Color>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            tone,
        }
    }
}

/// Horizontal row of borderless surface-elevated metric tiles.
pub struct MetricStrip<'a> {
    pub tiles: &'a [MetricTile],
}

impl<'a> MetricStrip<'a> {
    pub fn new(tiles: &'a [MetricTile]) -> Self {
        Self { tiles }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if self.tiles.is_empty() || area.width < 12 || area.height < 2 {
            return;
        }
        let gap = 2u16;
        let count = self.tiles.len() as u16;
        let total_gaps = gap * count.saturating_sub(1);
        let tile_w = area.width.saturating_sub(total_gaps) / count;
        if tile_w < 6 {
            return;
        }

        let mut x = area.x;
        for tile in self.tiles {
            let w = tile_w.min(area.x.saturating_add(area.width).saturating_sub(x));
            if w < 4 {
                break;
            }
            for r in 0..area.height.min(2) {
                let y = area.y + r;
                for col in x..x + w {
                    if let Some(cell) = buf.cell_mut((col, y)) {
                        cell.set_char(' ');
                        cell.set_bg(theme::BG_DARK);
                    }
                }
            }
            let inner_w = w.saturating_sub(2) as usize;
            buf.set_stringn(
                x + 1,
                area.y,
                &tile.label,
                inner_w,
                Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
            );
            let val_fg = tile.tone.unwrap_or(theme::FG);
            buf.set_stringn(
                x + 1,
                area.y + 1,
                &tile.value,
                inner_w,
                Style::default()
                    .fg(val_fg)
                    .bg(theme::BG_DARK)
                    .add_modifier(Modifier::BOLD),
            );
            x = x.saturating_add(w + gap);
        }
    }
}

/// One proportional bar row inside a [`BarBreakdown`].
#[derive(Debug, Clone)]
pub struct BarRow {
    pub label: String,
    pub count: usize,
    pub total: usize,
    pub tone: Option<Color>,
}

impl BarRow {
    pub fn new(label: impl Into<String>, count: usize, total: usize, tone: Option<Color>) -> Self {
        Self {
            label: label.into(),
            count,
            total,
            tone,
        }
    }
}

/// Borderless proportional horizontal bar breakdown section.
pub struct BarBreakdown<'a> {
    pub title: &'a str,
    pub rows: &'a [BarRow],
}

impl<'a> BarBreakdown<'a> {
    pub fn new(title: &'a str, rows: &'a [BarRow]) -> Self {
        Self { title, rows }
    }

    /// Expected row height (title + hairline + rows, or 1 empty row).
    pub fn desired_height(&self) -> u16 {
        2 + self.rows.len().max(1) as u16
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if area.width < 18 || area.height < 3 {
            return;
        }
        buf.set_stringn(
            area.x,
            area.y,
            self.title,
            area.width as usize,
            Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
        );
        let rule = "─".repeat(area.width as usize);
        buf.set_string(
            area.x,
            area.y + 1,
            &rule,
            Style::default().fg(theme::FG_FAINT),
        );
        if self.rows.is_empty() {
            buf.set_stringn(
                area.x,
                area.y + 2,
                "(none)",
                area.width as usize,
                Style::default().fg(theme::FG_FAINT),
            );
            return;
        }

        let label_w = 16u16.min(area.width / 3).max(8);
        let stat_w = 10u16; // e.g. "  12  48%"
        let bar_w = area.width.saturating_sub(label_w + stat_w + 2).max(6);
        let body_rows = area.height.saturating_sub(2) as usize;

        for (i, row) in self.rows.iter().take(body_rows).enumerate() {
            let y = area.y + 2 + i as u16;
            buf.set_stringn(
                area.x,
                y,
                &row.label,
                label_w as usize,
                Style::default().fg(theme::FG_BRIGHT),
            );

            let bar_x = area.x + label_w + 1;
            let filled = if row.total > 0 {
                ((row.count as f64 / row.total as f64) * bar_w as f64).round() as usize
            } else {
                0
            }
            .min(bar_w as usize);
            let fill_color = row.tone.unwrap_or(theme::PRIMARY);
            if filled > 0 {
                buf.set_string(
                    bar_x,
                    y,
                    "█".repeat(filled),
                    Style::default().fg(fill_color),
                );
            }
            let empty = (bar_w as usize).saturating_sub(filled);
            if empty > 0 {
                buf.set_string(
                    bar_x + filled as u16,
                    y,
                    "░".repeat(empty),
                    Style::default().fg(theme::FG_FAINT),
                );
            }

            let pct = if row.total > 0 {
                ((row.count as f64 / row.total as f64) * 100.0).round() as usize
            } else {
                0
            };
            let stat_str = format!("{:>4} {:>3}%", row.count, pct);
            let stat_x = bar_x + bar_w + 1;
            if stat_x < area.x + area.width {
                buf.set_stringn(
                    stat_x,
                    y,
                    &stat_str,
                    (area.x + area.width).saturating_sub(stat_x) as usize,
                    Style::default().fg(theme::FG_MUTED),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_strip_renders_all_tiles_and_respects_bounds() {
        let tiles = vec![
            MetricTile::new("Total", "11", None),
            MetricTile::new("Modified", "2", Some(theme::WARNING)),
            MetricTile::new("Issues", "0", Some(theme::POSITIVE)),
        ];
        let mut buf = Buffer::empty(Rect::new(0, 0, 60, 2));
        MetricStrip::new(&tiles).render(Rect::new(0, 0, 60, 2), &mut buf);
        let row0: String = (0..60).map(|x| buf[(x, 0)].symbol()).collect();
        let row1: String = (0..60).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(row0.contains("Total"));
        assert!(row0.contains("Modified"));
        assert!(row1.contains("11"));
        assert!(row1.contains("2"));
    }
}
