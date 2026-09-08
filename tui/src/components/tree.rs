use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Widget,
};

use crate::components::ScrollState;
use crate::theme;

#[derive(Clone)]
pub struct TreeNode<T> {
    pub label: String,
    pub data: T,
    pub children: Vec<TreeNode<T>>,
    pub collapsed: bool,
    pub dirty: bool,
}

impl<T> TreeNode<T> {
    pub fn new(label: String, data: T) -> Self {
        TreeNode {
            label,
            data,
            children: Vec::new(),
            collapsed: false,
            dirty: false,
        }
    }

    pub fn add_child(&mut self, child: TreeNode<T>) {
        self.children.push(child);
    }

    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }
}

#[derive(Clone)]
pub struct Tree<T> {
    pub roots: Vec<TreeNode<T>>,
    pub selected: Option<usize>,
    pub indent: u16,
    pub scroll: ScrollState,
    pub hovered: Option<usize>,
    pub muted: bool,
    pub search_filter: Option<String>,
}

impl<T> Tree<T> {
    pub fn new(roots: Vec<TreeNode<T>>) -> Self {
        Tree {
            roots,
            selected: None,
            indent: 2,
            scroll: ScrollState::new(),
            hovered: None,
            muted: false,
            search_filter: None,
        }
    }

    pub fn flatten(&self) -> Vec<(u16, &TreeNode<T>)> {
        let mut result = Vec::new();
        for node in &self.roots {
            flatten_node(node, 0, &mut result);
        }
        result
    }

    pub fn select_next(&mut self) {
        let count = self.flatten().len();
        if count == 0 {
            return;
        }
        let idx = self.selected.unwrap_or(0);
        self.selected = Some((idx + 1) % count);
        self.ensure_selected_visible();
    }

    pub fn select_prev(&mut self) {
        let count = self.flatten().len();
        if count == 0 {
            return;
        }
        let idx = self.selected.unwrap_or(0);
        self.selected = Some(if idx == 0 { count - 1 } else { idx - 1 });
        self.ensure_selected_visible();
    }

    pub fn toggle_selected(&mut self) {
        let idx = match self.selected {
            Some(i) => i,
            None => return,
        };
        let mut counter = 0;
        toggle_at(&mut self.roots, idx, &mut counter);
        self.ensure_selected_visible();
    }

    pub fn selected_data(&self) -> Option<&T> {
        let idx = self.selected?;
        self.flatten().get(idx).map(|(_, node)| &node.data)
    }

    pub fn ensure_selected_visible(&mut self) {
        let idx = match self.selected {
            Some(i) => i,
            None => return,
        };
        self.scroll.total_lines = self.flatten().len();
        if self.scroll.visible_lines == 0 {
            return;
        }
        if idx < self.scroll.offset {
            self.scroll.offset = idx;
        } else if idx >= self.scroll.offset + self.scroll.visible_lines {
            self.scroll.offset = idx
                .saturating_add(1)
                .saturating_sub(self.scroll.visible_lines);
        }
    }

    pub fn scroll_up(&mut self) {
        if self.scroll.offset > 0 {
            self.scroll.offset -= 1;
        }
    }

    pub fn scroll_down(&mut self) {
        let max = self
            .scroll
            .total_lines
            .saturating_sub(self.scroll.visible_lines);
        if self.scroll.offset < max {
            self.scroll.offset += 1;
        }
    }

    pub fn update_scroll(&mut self, area_height: usize) {
        let total = self.flatten().len();
        self.scroll.total_lines = total;
        self.scroll.visible_lines = area_height;
        self.ensure_selected_visible();
    }

    pub fn selected_parent_index(&self) -> Option<usize> {
        let idx = self.selected?;
        let flat = self.flatten();
        let (depth, _) = flat.get(idx)?;
        if *depth == 0 {
            return None;
        }
        for i in (0..idx).rev() {
            if let Some((d, _)) = flat.get(i) {
                if *d < *depth {
                    return Some(i);
                }
            }
        }
        None
    }

    pub fn expand_all(&mut self) {
        fn expand<T>(nodes: &mut [TreeNode<T>]) {
            for node in nodes.iter_mut() {
                node.collapsed = false;
                expand(&mut node.children);
            }
        }
        expand(&mut self.roots);
    }

    pub fn collapse_all(&mut self) {
        fn collapse<T>(nodes: &mut [TreeNode<T>]) {
            for node in nodes.iter_mut() {
                if !node.is_leaf() {
                    node.collapsed = true;
                }
                collapse(&mut node.children);
            }
        }
        collapse(&mut self.roots);
    }
}

fn flatten_node<'a, T>(
    node: &'a TreeNode<T>,
    depth: u16,
    result: &mut Vec<(u16, &'a TreeNode<T>)>,
) {
    result.push((depth, node));
    if !node.collapsed {
        for child in &node.children {
            flatten_node(child, depth + 1, result);
        }
    }
}

fn toggle_at<T>(nodes: &mut [TreeNode<T>], target: usize, counter: &mut usize) -> bool {
    for node in nodes.iter_mut() {
        if *counter == target {
            node.collapsed = !node.collapsed;
            return true;
        }
        *counter += 1;
        if !node.collapsed && toggle_at(&mut node.children, target, counter) {
            return true;
        }
    }
    false
}

impl<T> Widget for &Tree<T> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.height < 1 {
            return;
        }
        let flat = self.flatten();
        let offset = self.scroll.offset;
        let visible = self.scroll.visible_lines.max(1);

        for i in 0..visible {
            let idx = offset + i;
            if idx >= flat.len() {
                break;
            }
            let (depth, node) = flat[idx];
            let is_selected = Some(idx) == self.selected;
            let y = area.y + i as u16;

            if is_selected {
                for x in area.x..area.x + area.width {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_bg(theme::PRIMARY);
                    }
                }
            } else if self.hovered == Some(idx) {
                for x in area.x..area.x + area.width {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_bg(theme::HOVER);
                    }
                }
            }

            let indent_str = " ".repeat((depth * self.indent) as usize);
            let prefix = if node.is_leaf() {
                " "
            } else if node.collapsed {
                "▸"
            } else {
                "▾"
            };

            let text_fg = if self.muted {
                theme::FG_MUTED
            } else {
                theme::FG
            };
            let label_style = if is_selected {
                theme::selected_row()
            } else if self.hovered == Some(idx) {
                Style::default().fg(text_fg).bg(theme::HOVER)
            } else {
                Style::default().fg(text_fg)
            };

            let prefix_style = if is_selected {
                label_style
            } else {
                Style::default().fg(theme::FG_MUTED)
            };

            let marker_style = if self.muted {
                Style::default().fg(theme::FG_FAINT)
            } else {
                Style::default().fg(theme::FG_MUTED)
            };

            let mut label_spans: Vec<Span> = vec![Span::styled(indent_str, Style::default())];
            if node.dirty {
                label_spans.push(Span::styled(prefix.to_string(), prefix_style));
                label_spans.push(Span::styled("*".to_string(), marker_style));
            } else {
                label_spans.push(Span::styled(format!("{} ", prefix), prefix_style));
            }

            if let Some(ref filter) = self.search_filter {
                if !filter.is_empty() {
                    let label_lower = node.label.to_lowercase();
                    let filter_lower = filter.to_lowercase();
                    if let Some(match_pos) = label_lower.find(&filter_lower) {
                        let match_end = match_pos + filter_lower.len();
                        let before = &node.label[..match_pos];
                        let matched = &node.label[match_pos..match_end];
                        let after = &node.label[match_end..];

                        let highlight_style = Style::default().fg(theme::BG).bg(theme::WARNING);
                        if !before.is_empty() {
                            label_spans.push(Span::styled(before, label_style));
                        }
                        label_spans.push(Span::styled(matched, highlight_style));
                        if !after.is_empty() {
                            label_spans.push(Span::styled(after, label_style));
                        }
                    } else {
                        label_spans.push(Span::styled(&node.label, label_style));
                    }
                } else {
                    label_spans.push(Span::styled(&node.label, label_style));
                }
            } else {
                label_spans.push(Span::styled(&node.label, label_style));
            }

            let line = Line::from(label_spans);
            buf.set_line(area.x, y, &line, area.width);
        }
    }
}
