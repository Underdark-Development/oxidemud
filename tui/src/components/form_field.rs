//! Borderless, surface-elevated CMS form field component.
//!
//! Uses `BG_DARK` / `PANEL` surface fills, a left accent rail (`▎`) on focus,
//! inline `Chip` actions, and rich-text wrapping instead of box-drawing cages.

use oxide_core::format::{RichText, parse_tags};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::components::{Chip, TextInput};
use crate::theme::{self, ButtonVariant};

/// Validation state of a form field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FieldStatus {
    #[default]
    Normal,
    Warning(String),
    Error(String),
}

impl FieldStatus {
    pub fn rail_color(&self, focused: bool) -> Option<Color> {
        match self {
            FieldStatus::Error(_) => Some(theme::DANGER),
            FieldStatus::Warning(_) => Some(theme::WARNING),
            FieldStatus::Normal => focused.then_some(theme::PRIMARY),
        }
    }

    pub fn message(&self) -> Option<(&str, Color)> {
        match self {
            FieldStatus::Error(m) => Some((m.as_str(), theme::DANGER)),
            FieldStatus::Warning(m) => Some((m.as_str(), theme::WARNING)),
            FieldStatus::Normal => None,
        }
    }
}

/// Hit-test bounding rectangles produced while rendering a [`FormField`].
#[derive(Debug, Clone, Copy, Default)]
pub struct FieldHitRects {
    pub field_rect: Rect,
    pub value_rect: Rect,
    pub action_rect: Option<Rect>,
}

/// Borderless surface-elevated form field renderer.
pub struct FormField<'a> {
    pub label: &'a str,
    pub focused: bool,
    pub hovered: bool,
    pub editing: bool,
    pub status: FieldStatus,
    pub unit: Option<&'a str>,
    pub action_chip: Option<(&'a str, ButtonVariant)>,
}

impl<'a> FormField<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            focused: false,
            hovered: false,
            editing: false,
            status: FieldStatus::Normal,
            unit: None,
            action_chip: None,
        }
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    pub fn status(mut self, status: FieldStatus) -> Self {
        self.status = status;
        self
    }

    pub fn unit(mut self, unit: Option<&'a str>) -> Self {
        self.unit = unit;
        self
    }

    pub fn action_chip(mut self, label: &'a str, variant: ButtonVariant) -> Self {
        self.action_chip = Some((label, variant));
        self
    }

    fn label_style(&self) -> Style {
        match &self.status {
            FieldStatus::Error(_) => Style::default()
                .fg(theme::DANGER)
                .add_modifier(Modifier::BOLD),
            FieldStatus::Warning(_) => Style::default()
                .fg(theme::WARNING)
                .add_modifier(Modifier::BOLD),
            FieldStatus::Normal if self.focused => Style::default()
                .fg(theme::PRIMARY)
                .add_modifier(Modifier::BOLD),
            FieldStatus::Normal if self.hovered => Style::default().fg(theme::FG_BRIGHT),
            FieldStatus::Normal => Style::default().fg(theme::FG_MUTED),
        }
    }

    fn surface_bg(&self) -> Color {
        if self.editing {
            theme::BG
        } else if self.focused {
            theme::SURFACE
        } else if self.hovered {
            theme::PANEL
        } else {
            theme::BG_DARK
        }
    }

    fn render_label_row(
        &self,
        buf: &mut Buffer,
        area: Rect,
        meta_suffix: Option<&str>,
    ) -> Option<Rect> {
        if area.height == 0 || area.width < 2 {
            return None;
        }
        let mut action_rect = None;
        let mut right_limit = area.x + area.width;

        if let Some((chip_label, variant)) = self.action_chip {
            let chip = Chip::new(chip_label).variant(variant);
            let cw = chip.width();
            if area.width > cw + 4 {
                let cx = right_limit.saturating_sub(cw);
                action_rect = Some(chip.render(buf, cx, area.y));
                right_limit = cx.saturating_sub(1);
            }
        }

        let avail = right_limit.saturating_sub(area.x) as usize;
        let label_w = UnicodeWidthStr::width(self.label);
        buf.set_stringn(area.x, area.y, self.label, avail, self.label_style());
        if let Some(meta) = meta_suffix
            && label_w + 2 < avail
        {
            buf.set_stringn(
                area.x + label_w as u16 + 1,
                area.y,
                meta,
                avail.saturating_sub(label_w + 1),
                Style::default().fg(theme::FG_FAINT),
            );
        }
        action_rect
    }

    fn fill_row(buf: &mut Buffer, rect: Rect, bg: Color) {
        if rect.height == 0 || rect.width == 0 {
            return;
        }
        for x in rect.x..rect.x + rect.width {
            if let Some(cell) = buf.cell_mut((x, rect.y)) {
                cell.set_char(' ');
                cell.set_bg(bg);
            }
        }
    }

    fn render_rail(&self, buf: &mut Buffer, x: u16, y: u16, bg: Color) {
        if let Some(rail_fg) = self.status.rail_color(self.focused) {
            buf.set_string(x, y, "▎", Style::default().fg(rail_fg).bg(bg));
        } else {
            buf.set_string(x, y, " ", Style::default().bg(bg));
        }
    }

    /// Renders a single-line scalar or select value field (2 rows: label + value).
    pub fn render_scalar(
        &self,
        area: Rect,
        buf: &mut Buffer,
        value: &str,
        placeholder: &str,
        is_select: bool,
    ) -> FieldHitRects {
        if area.width < 3 || area.height < 2 {
            return FieldHitRects::default();
        }
        let action_rect = self.render_label_row(buf, area, None);
        let value_rect = Rect::new(area.x, area.y + 1, area.width, 1);
        let bg = self.surface_bg();
        Self::fill_row(buf, value_rect, bg);
        self.render_rail(buf, value_rect.x, value_rect.y, bg);

        let right_cue = if is_select {
            Some(("▾", Style::default().fg(theme::PRIMARY).bg(bg)))
        } else {
            self.unit
                .map(|u| (u, Style::default().fg(theme::FG_MUTED).bg(bg)))
        };
        let cue_w = right_cue
            .map(|(t, _)| UnicodeWidthStr::width(t) as u16 + 1)
            .unwrap_or(0);
        let text_x = value_rect.x + 2;
        let text_max = value_rect.width.saturating_sub(3 + cue_w) as usize;

        let is_empty = value.trim().is_empty();
        let display = if is_empty { placeholder } else { value };
        let text_style = if is_empty {
            Style::default().fg(theme::FG_FAINT).bg(bg)
        } else if self.focused {
            Style::default()
                .fg(theme::FG)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::FG).bg(bg)
        };
        buf.set_stringn(text_x, value_rect.y, display, text_max, text_style);

        if let Some((cue, cue_style)) = right_cue
            && value_rect.width > cue_w + 2
        {
            let cx = value_rect.x + value_rect.width.saturating_sub(cue_w);
            buf.set_stringn(cx, value_rect.y, cue, cue_w as usize, cue_style);
        }

        if area.height >= 3
            && (self.focused || self.hovered)
            && let Some((msg, color)) = self.status.message()
        {
            buf.set_stringn(
                area.x,
                area.y + 2,
                format!("⚠ {msg}"),
                area.width as usize,
                Style::default().fg(color),
            );
        }

        FieldHitRects {
            field_rect: Rect::new(area.x, area.y, area.width, 2),
            value_rect,
            action_rect,
        }
    }

    /// Renders an active inline [`TextInput`] inside a borderless surface field.
    pub fn render_inline_input(
        &self,
        area: Rect,
        buf: &mut Buffer,
        input: &TextInput,
        cursor_visible: bool,
    ) -> FieldHitRects {
        if area.width < 3 || area.height < 2 {
            return FieldHitRects::default();
        }
        let action_rect = self.render_label_row(buf, area, None);
        let value_rect = Rect::new(area.x, area.y + 1, area.width, 1);
        let bg = theme::BG;
        Self::fill_row(buf, value_rect, bg);
        buf.set_string(
            value_rect.x,
            value_rect.y,
            "▎",
            Style::default()
                .fg(theme::PRIMARY)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        );

        let input_rect = Rect::new(
            value_rect.x + 2,
            value_rect.y,
            value_rect.width.saturating_sub(3),
            1,
        );
        let mut cloned = input.clone();
        cloned.render(
            buf,
            input_rect,
            cursor_visible,
            theme::edit_cell(),
            Style::default().fg(theme::FG_MUTED).bg(theme::BG_DARK),
        );

        FieldHitRects {
            field_rect: Rect::new(area.x, area.y, area.width, 2),
            value_rect,
            action_rect,
        }
    }

    /// Renders a wrapped multi-line prose preview block (with optional OxideMUD `{color}` tags).
    pub fn render_prose_preview(
        &self,
        area: Rect,
        buf: &mut Buffer,
        raw_text: &str,
        max_preview_lines: usize,
        rich_text: bool,
    ) -> FieldHitRects {
        if area.width < 4 || area.height < 2 {
            return FieldHitRects::default();
        }
        let inner_w = area.width.saturating_sub(3).max(1) as usize;
        let wrapped = if rich_text {
            wrap_rich_text(&parse_tags(raw_text), inner_w)
        } else {
            wrap_plain_text(raw_text, inner_w)
        };
        let total_lines = wrapped.len().max(1);
        let meta = if raw_text.trim().is_empty() {
            "(empty)".to_string()
        } else if total_lines == 1 {
            "(1 line)".to_string()
        } else {
            format!("({total_lines} lines)")
        };

        let action_rect = self.render_label_row(buf, area, Some(&meta));
        let body_rows = max_preview_lines
            .max(1)
            .min(area.height.saturating_sub(1) as usize);
        let bg = self.surface_bg();
        let value_rect = Rect::new(area.x, area.y + 1, area.width, body_rows as u16);

        for r in 0..body_rows {
            let y = value_rect.y + r as u16;
            Self::fill_row(buf, Rect::new(value_rect.x, y, value_rect.width, 1), bg);
            self.render_rail(buf, value_rect.x, y, bg);

            if raw_text.trim().is_empty() {
                if r == 0 {
                    buf.set_stringn(
                        value_rect.x + 2,
                        y,
                        "(press Enter to edit prose)",
                        inner_w,
                        Style::default().fg(theme::FG_FAINT).bg(bg),
                    );
                }
                continue;
            }

            if let Some(spans) = wrapped.get(r) {
                let is_last_and_clipped = r + 1 == body_rows && wrapped.len() > body_rows;
                let suffix = if is_last_and_clipped {
                    let more = wrapped.len() - body_rows;
                    format!(" (+{more} more)")
                } else {
                    String::new()
                };
                let limit_x = (value_rect.x + value_rect.width)
                    .saturating_sub(UnicodeWidthStr::width(suffix.as_str()) as u16 + 1);
                let mut cx = value_rect.x + 2;
                for (text, style) in spans {
                    let style = style.bg(bg);
                    for ch in text.chars() {
                        let cw = UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                        if cw == 0 {
                            continue;
                        }
                        if cx + cw > limit_x {
                            break;
                        }
                        if let Some(cell) = buf.cell_mut((cx, y)) {
                            cell.set_char(ch);
                            cell.set_style(style);
                        }
                        cx += cw;
                    }
                }
                if is_last_and_clipped {
                    buf.set_stringn(
                        cx,
                        y,
                        &suffix,
                        (value_rect.x + value_rect.width).saturating_sub(cx) as usize,
                        Style::default().fg(theme::FG_MUTED).bg(bg),
                    );
                }
            }
        }

        FieldHitRects {
            field_rect: Rect::new(area.x, area.y, area.width, 1 + value_rect.height),
            value_rect,
            action_rect,
        }
    }

    /// Renders a wrapping pill-chip well for flags, tags, and primitive arrays.
    pub fn render_chip_well(
        &self,
        area: Rect,
        buf: &mut Buffer,
        chips: &[String],
        action_label: &str,
    ) -> FieldHitRects {
        if area.width < 4 || area.height < 2 {
            return FieldHitRects::default();
        }
        let action_rect = self.render_label_row(buf, area, None);
        let bg = self.surface_bg();
        let value_rect = Rect::new(area.x, area.y + 1, area.width, 1);
        Self::fill_row(buf, value_rect, bg);
        self.render_rail(buf, value_rect.x, value_rect.y, bg);

        let mut x = value_rect.x + 2;
        let max_x = value_rect.x + value_rect.width.saturating_sub(1);
        let action_chip = Chip::new(action_label)
            .variant(ButtonVariant::Default)
            .active(self.focused);
        let action_w = action_chip.width();
        let show_action = value_rect.width > action_w + 4;
        let chips_max_x = if show_action {
            max_x.saturating_sub(action_w + 1)
        } else {
            max_x
        };

        if chips.is_empty() {
            let empty_text = "(none)";
            buf.set_stringn(
                x,
                value_rect.y,
                empty_text,
                chips_max_x.saturating_sub(x) as usize,
                Style::default().fg(theme::FG_FAINT).bg(bg),
            );
        } else {
            let mut hidden = 0usize;
            for (i, label) in chips.iter().enumerate() {
                let chip = Chip::new(label)
                    .variant(ButtonVariant::Default)
                    .on_selected_row(false);
                let cw = chip.width();
                let reserve_more = if i + 1 < chips.len() { 5u16 } else { 0u16 };
                if x + cw + reserve_more > chips_max_x {
                    hidden = chips.len() - i;
                    break;
                }
                chip.render(buf, x, value_rect.y);
                x += cw + 1;
            }
            if hidden > 0 && x + 2 <= chips_max_x {
                let more = format!("+{hidden}");
                buf.set_stringn(
                    x,
                    value_rect.y,
                    &more,
                    chips_max_x.saturating_sub(x) as usize,
                    Style::default().fg(theme::FG_MUTED).bg(bg),
                );
            }
        }

        if show_action {
            let ax = max_x.saturating_sub(action_w);
            let chip_rect = action_chip.render(buf, ax, value_rect.y);
            return FieldHitRects {
                field_rect: Rect::new(area.x, area.y, area.width, 2),
                value_rect,
                action_rect: action_rect.or(Some(chip_rect)),
            };
        }

        FieldHitRects {
            field_rect: Rect::new(area.x, area.y, area.width, 2),
            value_rect,
            action_rect,
        }
    }
}

/// Converts an OxideMUD `RichText` segment to a Ratatui `Style`.
pub fn rich_text_to_ratatui_style(seg: &oxide_core::format::Segment) -> Style {
    use oxide_core::format::Color as CoreColor;
    let fg = match seg.fg {
        CoreColor::Default => Color::Reset,
        CoreColor::Black => Color::Black,
        CoreColor::Red => Color::Red,
        CoreColor::Green => Color::Green,
        CoreColor::Yellow => Color::Yellow,
        CoreColor::Blue => Color::Blue,
        CoreColor::Magenta => Color::Magenta,
        CoreColor::Cyan => Color::Cyan,
        CoreColor::White => Color::White,
        CoreColor::BrightBlack => Color::Indexed(245),
        CoreColor::BrightRed => Color::LightRed,
        CoreColor::BrightGreen => Color::LightGreen,
        CoreColor::BrightYellow => Color::LightYellow,
        CoreColor::BrightBlue => Color::LightBlue,
        CoreColor::BrightMagenta => Color::LightMagenta,
        CoreColor::BrightCyan => Color::LightCyan,
        CoreColor::BrightWhite => Color::White,
        CoreColor::Indexed(i) => Color::Indexed(i),
    };
    let style = Style::default().fg(fg);
    let mut mods = Modifier::default();
    if seg.modifiers.has(oxide_core::format::Modifier::BOLD) {
        mods |= Modifier::BOLD;
    }
    if seg.modifiers.has(oxide_core::format::Modifier::ITALIC) {
        mods |= Modifier::ITALIC;
    }
    if seg.modifiers.has(oxide_core::format::Modifier::DIM) {
        mods |= Modifier::DIM;
    }
    if seg.modifiers.has(oxide_core::format::Modifier::UNDERLINE) {
        mods |= Modifier::UNDERLINED;
    }
    if seg.modifiers.has(oxide_core::format::Modifier::BLINK) {
        mods |= Modifier::SLOW_BLINK;
    }
    style.add_modifier(mods)
}

/// Wraps plain text into styled line slices fitting `max_width`.
pub fn wrap_plain_text(text: &str, max_width: usize) -> Vec<Vec<(String, Style)>> {
    let style = Style::default().fg(theme::FG);
    let width = max_width.max(4);
    let mut out = Vec::new();
    for raw_line in text.lines() {
        if raw_line.is_empty() {
            out.push(Vec::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0usize;
        for word in raw_line.split_inclusive(' ') {
            let ww = UnicodeWidthStr::width(word);
            if cur_w > 0 && cur_w + ww > width {
                out.push(vec![(cur.trim_end().to_string(), style)]);
                cur.clear();
                cur_w = 0;
            }
            cur.push_str(word);
            cur_w += ww;
        }
        if !cur.is_empty() || raw_line.is_empty() {
            out.push(vec![(cur.trim_end().to_string(), style)]);
        }
    }
    if out.is_empty() {
        out.push(Vec::new());
    }
    out
}

/// Wraps OxideMUD [`RichText`] into styled line slices fitting `max_width` at word boundaries.
pub fn wrap_rich_text(rt: &RichText, max_width: usize) -> Vec<Vec<(String, Style)>> {
    let width = max_width.max(4);
    let mut lines: Vec<Vec<(String, Style)>> = vec![Vec::new()];
    let mut cur_w = 0usize;

    // Buffer styled word tokens so a single word spanning two color segments stays together.
    let mut word_buf: Vec<(char, Style)> = Vec::new();
    let mut word_w = 0usize;

    let flush_word = |lines: &mut Vec<Vec<(String, Style)>>,
                      cur_w: &mut usize,
                      word_buf: &mut Vec<(char, Style)>,
                      word_w: &mut usize| {
        if word_buf.is_empty() {
            return;
        }
        if *cur_w > 0 && *cur_w + *word_w > width {
            lines.push(Vec::new());
            *cur_w = 0;
        }
        let mut idx = 0usize;
        while idx < word_buf.len() {
            let (ch, style) = word_buf[idx];
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if *cur_w > 0 && *cur_w + cw > width {
                lines.push(Vec::new());
                *cur_w = 0;
            }
            if let Some(last_line) = lines.last_mut() {
                if let Some((seg_text, seg_style)) = last_line.last_mut()
                    && *seg_style == style
                {
                    seg_text.push(ch);
                } else {
                    last_line.push((ch.to_string(), style));
                }
            }
            *cur_w += cw;
            idx += 1;
        }
        word_buf.clear();
        *word_w = 0;
    };

    for seg in rt.segments() {
        let mut style = rich_text_to_ratatui_style(seg);
        if style.fg == Some(Color::Reset) {
            style = style.fg(theme::FG);
        }
        for ch in seg.text.chars() {
            if ch == '\n' {
                flush_word(&mut lines, &mut cur_w, &mut word_buf, &mut word_w);
                lines.push(Vec::new());
                cur_w = 0;
                continue;
            }
            if ch == ' ' {
                flush_word(&mut lines, &mut cur_w, &mut word_buf, &mut word_w);
                if cur_w > 0 && cur_w < width {
                    if let Some(last_line) = lines.last_mut() {
                        if let Some((seg_text, seg_style)) = last_line.last_mut()
                            && *seg_style == style
                        {
                            seg_text.push(' ');
                        } else {
                            last_line.push((" ".to_string(), style));
                        }
                    }
                    cur_w += 1;
                } else if cur_w >= width {
                    lines.push(Vec::new());
                    cur_w = 0;
                }
                continue;
            }
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            word_buf.push((ch, style));
            word_w += cw;
        }
    }
    flush_word(&mut lines, &mut cur_w, &mut word_buf, &mut word_w);

    // Trim trailing spaces from wrapped lines for clean output.
    for line in &mut lines {
        while let Some((text, _)) = line.last_mut() {
            let trimmed = text.trim_end_matches(' ');
            if trimmed.len() == text.len() {
                break;
            }
            text.truncate(trimmed.len());
            if text.is_empty() {
                line.pop();
            } else {
                break;
            }
        }
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_and_prose_render_safely_on_tiny_viewport() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        let field = FormField::new("Name").focused(true);
        let rects = field.render_scalar(Rect::new(0, 0, 2, 1), &mut buf, "Town", "", false);
        assert_eq!(rects.value_rect.width, 0);
        let p_rects = field.render_prose_preview(Rect::new(0, 0, 2, 1), &mut buf, "Hi", 2, true);
        assert_eq!(p_rects.value_rect.width, 0);
    }

    #[test]
    fn scalar_field_renders_label_rail_and_select_caret() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 4));
        let field = FormField::new("Area")
            .focused(true)
            .status(FieldStatus::Normal);
        field.render_scalar(
            Rect::new(0, 0, 30, 3),
            &mut buf,
            "starting_vale",
            "(unset)",
            true,
        );
        let row0: String = (0..30).map(|x| buf[(x, 0)].symbol()).collect();
        let row1: String = (0..30).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(row0.contains("Area"));
        assert!(row1.starts_with('▎'));
        assert!(row1.contains("starting_vale"));
        assert!(row1.contains('▾'));
    }

    #[test]
    fn prose_preview_parses_rich_text_without_literal_tags() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 6));
        let field = FormField::new("Description").action_chip("✎ Edit", ButtonVariant::Default);
        field.render_prose_preview(
            Rect::new(0, 0, 40, 5),
            &mut buf,
            "The {yellow bold}square{/} glows.",
            3,
            true,
        );
        let text: String = (0..40).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(text.contains("The square glows."));
        assert!(!text.contains("{yellow"));
    }

    #[test]
    fn wrap_rich_text_breaks_on_word_boundaries() {
        let rt = parse_tags("The marble fountain sits at the center of the village square.");
        let lines = wrap_rich_text(&rt, 24);
        assert!(lines.len() >= 3);
        let joined: Vec<String> = lines
            .iter()
            .map(|segs| segs.iter().map(|(s, _)| s.as_str()).collect::<String>())
            .collect();
        // No line should break "center" mid-word.
        assert!(!joined.iter().any(|l| l.ends_with("cent")));
        assert!(joined.iter().any(|l| l.contains("center")));
    }

    #[test]
    fn chip_well_reserves_action_chip_when_chips_overflow() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 36, 2));
        let chips = vec![
            "indoors".into(),
            "no_magic".into(),
            "safe_room".into(),
            "sanctuary".into(),
        ];
        let hit = FormField::new("Flags").render_chip_well(
            Rect::new(0, 0, 36, 2),
            &mut buf,
            &chips,
            "+ Pick ▾",
        );
        let row1: String = (0..36).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(hit.action_rect.is_some());
        assert!(
            row1.contains("+ Pick ▾"),
            "expected action chip to stay visible: {row1:?}"
        );
    }
}
