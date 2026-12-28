//! Reusable inline git-style diff component (`+ added` / `- removed`).

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

use crate::theme;

/// Kind of line inside an inline diff view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Added,
    Removed,
    Context,
    Separator,
}

/// A single rendered line in a [`DiffView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

/// Reusable inline line-diff widget with git-style red/green rows and optional overflow hint.
#[derive(Debug, Clone, Default)]
pub struct DiffView {
    pub lines: Vec<DiffLine>,
    pub scroll: usize,
    pub show_overflow_hint: bool,
}

impl DiffView {
    /// Builds a [`DiffView`] by diffing `old` against `new` with `context_lines` of surrounding context.
    pub fn from_texts(old: &str, new: &str, context_lines: usize) -> Self {
        Self {
            lines: compute_line_diff(old, new, context_lines),
            scroll: 0,
            show_overflow_hint: true,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Returns `(added_count, removed_count)`.
    pub fn stats(&self) -> (usize, usize) {
        let mut added = 0;
        let mut removed = 0;
        for line in &self.lines {
            match line.kind {
                DiffLineKind::Added => added += 1,
                DiffLineKind::Removed => removed += 1,
                DiffLineKind::Context | DiffLineKind::Separator => {}
            }
        }
        (added, removed)
    }

    /// Renders the diff lines inside `area` (filling added/removed rows full width).
    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 || self.lines.is_empty() {
            return;
        }

        let start = self.scroll.min(self.lines.len());
        let remaining = &self.lines[start..];
        let max_rows = area.height as usize;
        let truncate = self.show_overflow_hint && remaining.len() > max_rows && max_rows >= 2;
        let show_count = if truncate {
            max_rows - 1
        } else {
            remaining.len().min(max_rows)
        };

        for (i, line) in remaining.iter().take(show_count).enumerate() {
            let y = area.y + i as u16;
            let (prefix, style, fill_bg) = match line.kind {
                DiffLineKind::Added => (
                    "+ ",
                    Style::default().fg(theme::POSITIVE).bg(theme::POSITIVE_BG),
                    Some(theme::POSITIVE_BG),
                ),
                DiffLineKind::Removed => (
                    "- ",
                    Style::default().fg(theme::DANGER).bg(theme::DANGER_BG),
                    Some(theme::DANGER_BG),
                ),
                DiffLineKind::Context => ("  ", theme::text_muted(), None),
                DiffLineKind::Separator => ("", theme::text_faint(), None),
            };

            if let Some(bg) = fill_bg {
                for x in area.x..area.x + area.width {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_char(' ');
                        cell.set_style(Style::default().bg(bg));
                    }
                }
            }

            let rendered = format!("{prefix}{}", line.text);
            buf.set_stringn(area.x, y, &rendered, area.width as usize, style);
        }

        if truncate {
            let y = area.y + show_count as u16;
            let hidden = remaining.len() - show_count;
            let more_text = format!("… +{hidden} more");
            buf.set_stringn(
                area.x,
                y,
                &more_text,
                area.width as usize,
                theme::text_muted(),
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawOp {
    Context(usize), // index in old
    Remove(usize),  // index in old
    Add(usize),     // index in new
}

/// Computes an inline git-style line diff between `old` and `new` with `context_lines`
/// around each changed hunk (`0` emits strictly added/removed lines).
pub fn compute_line_diff(old: &str, new: &str, context_lines: usize) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    if old_lines == new_lines {
        return Vec::new();
    }

    // Strip common prefix and suffix before running LCS on the changed middle slice.
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < (old_lines.len() - prefix)
        && suffix < (new_lines.len() - prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid_end = old_lines.len() - suffix;
    let new_mid_end = new_lines.len() - suffix;

    let mut ops = Vec::with_capacity(old_lines.len() + new_lines.len());
    for i in 0..prefix {
        ops.push(RawOp::Context(i));
    }

    let mid_old = &old_lines[prefix..old_mid_end];
    let mid_new = &new_lines[prefix..new_mid_end];
    let m = mid_old.len();
    let n = mid_new.len();

    if m == 0 {
        for j in 0..n {
            ops.push(RawOp::Add(prefix + j));
        }
    } else if n == 0 {
        for i in 0..m {
            ops.push(RawOp::Remove(prefix + i));
        }
    } else if m.saturating_mul(n) > 100_000 {
        // Fallback for oversized inputs to avoid large DP tables: remove middle, then add middle.
        for i in 0..m {
            ops.push(RawOp::Remove(prefix + i));
        }
        for j in 0..n {
            ops.push(RawOp::Add(prefix + j));
        }
    } else {
        // Standard suffix LCS DP table on the middle slice.
        let cols = n + 1;
        let mut dp = vec![0usize; (m + 1) * cols];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * cols + j] = if mid_old[i] == mid_new[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }

        let mut i = 0;
        let mut j = 0;
        while i < m && j < n {
            if mid_old[i] == mid_new[j] {
                ops.push(RawOp::Context(prefix + i));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                ops.push(RawOp::Remove(prefix + i));
                i += 1;
            } else {
                ops.push(RawOp::Add(prefix + j));
                j += 1;
            }
        }
        while i < m {
            ops.push(RawOp::Remove(prefix + i));
            i += 1;
        }
        while j < n {
            ops.push(RawOp::Add(prefix + j));
            j += 1;
        }
    }

    for k in 0..suffix {
        ops.push(RawOp::Context(old_mid_end + k));
    }

    // Reorder within each contiguous change group so all Removes precede Adds (standard git style).
    let mut normalized = Vec::with_capacity(ops.len());
    let mut idx = 0;
    while idx < ops.len() {
        if matches!(ops[idx], RawOp::Context(_)) {
            normalized.push(ops[idx]);
            idx += 1;
            continue;
        }
        let start = idx;
        while idx < ops.len() && !matches!(ops[idx], RawOp::Context(_)) {
            idx += 1;
        }
        for &op in &ops[start..idx] {
            if matches!(op, RawOp::Remove(_)) {
                normalized.push(op);
            }
        }
        for &op in &ops[start..idx] {
            if matches!(op, RawOp::Add(_)) {
                normalized.push(op);
            }
        }
    }

    // Collect indices covered by hunks (non-context +/- `context_lines`).
    let mut keep = vec![false; normalized.len()];
    for (pos, op) in normalized.iter().enumerate() {
        if !matches!(op, RawOp::Context(_)) {
            let lo = pos.saturating_sub(context_lines);
            let hi = (pos + context_lines).min(normalized.len().saturating_sub(1));
            for slot in &mut keep[lo..=hi] {
                *slot = true;
            }
        }
    }

    let mut out = Vec::new();
    let mut emitted_any = false;
    let mut skipped_since_emit = false;
    for (pos, op) in normalized.iter().enumerate() {
        if !keep[pos] {
            if emitted_any {
                skipped_since_emit = true;
            }
            continue;
        }
        if context_lines > 0 && emitted_any && skipped_since_emit {
            out.push(DiffLine {
                kind: DiffLineKind::Separator,
                text: "···".to_string(),
            });
        }
        skipped_since_emit = false;
        emitted_any = true;
        match *op {
            RawOp::Context(old_i) => out.push(DiffLine {
                kind: DiffLineKind::Context,
                text: old_lines[old_i].to_string(),
            }),
            RawOp::Remove(old_i) => out.push(DiffLine {
                kind: DiffLineKind::Removed,
                text: old_lines[old_i].to_string(),
            }),
            RawOp::Add(new_i) => out.push(DiffLine {
                kind: DiffLineKind::Added,
                text: new_lines[new_i].to_string(),
            }),
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_texts_produce_empty_diff() {
        let s = "id = \"square\"\nname = \"Town Square\"\n";
        let diff = DiffView::from_texts(s, s, 2);
        assert!(diff.is_empty());
        assert_eq!(diff.stats(), (0, 0));
    }

    #[test]
    fn single_line_modification_orders_remove_then_add() {
        let old = "id = \"a\"\nname = \"Alpha\"\nz = 0\n";
        let new = "id = \"a\"\nname = \"Alpha\"\nz = -2\n";
        let diff = DiffView::from_texts(old, new, 0);
        assert_eq!(diff.stats(), (1, 1));
        assert_eq!(
            diff.lines,
            vec![
                DiffLine {
                    kind: DiffLineKind::Removed,
                    text: "z = 0".into(),
                },
                DiffLine {
                    kind: DiffLineKind::Added,
                    text: "z = -2".into(),
                },
            ]
        );
    }

    #[test]
    fn context_lines_and_separators_group_distant_hunks() {
        let old = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\n";
        let new = "L1\nl2\nl3\nl4\nl5\nl6\nl7\nL8\n";
        let diff = DiffView::from_texts(old, new, 1);
        assert!(
            diff.lines
                .iter()
                .any(|l| l.kind == DiffLineKind::Separator && l.text == "···")
        );
        assert!(
            diff.lines
                .iter()
                .any(|l| l.kind == DiffLineKind::Context && l.text == "l2")
        );
        assert!(
            diff.lines
                .iter()
                .any(|l| l.kind == DiffLineKind::Context && l.text == "l7")
        );
        assert!(!diff.lines.iter().any(|l| l.text == "l4"));
    }

    #[test]
    fn new_text_emits_only_added_lines_and_renders_git_colors() {
        let diff = DiffView::from_texts("", "id = \"new_room\"\nname = \"New Room\"\n", 0);
        assert_eq!(diff.stats(), (2, 0));
        assert!(diff.lines.iter().all(|l| l.kind == DiffLineKind::Added));

        let area = Rect::new(0, 0, 30, 4);
        let mut buf = Buffer::empty(area);
        let mod_diff = DiffView::from_texts("z = 0\n", "z = -1\n", 0);
        mod_diff.render(area, &mut buf);

        assert_eq!(buf[(0, 0)].symbol(), "-");
        assert_eq!(buf[(0, 0)].fg, theme::DANGER);
        assert_eq!(buf[(0, 0)].bg, theme::DANGER_BG);
        assert_eq!(buf[(20, 0)].bg, theme::DANGER_BG);

        assert_eq!(buf[(0, 1)].symbol(), "+");
        assert_eq!(buf[(0, 1)].fg, theme::POSITIVE);
        assert_eq!(buf[(0, 1)].bg, theme::POSITIVE_BG);
        assert_eq!(buf[(20, 1)].bg, theme::POSITIVE_BG);
    }
}
