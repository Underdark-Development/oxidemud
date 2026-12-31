use std::fs;
use std::path::{Path, PathBuf};

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
};

use crate::components::{CommandAction, HintBar};
use crate::screens::{Screen, ScreenAction, has_action_modifier};
use crate::theme;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Console,
}

pub struct ScriptConsoleScreen {
    lines: Vec<String>,
    cursor_x: usize,
    cursor_y: usize,
    editor_scroll_y: usize,
    editor_scroll_x: usize,
    last_editor_w: usize,
    last_editor_h: usize,
    console_logs: Vec<String>,
    console_scroll: usize,
    focus: Focus,
    action: ScreenAction,
    /// Path to the `.rhai` file currently being edited, if any. Enables
    /// save-to-disk from the console.
    current_file: Option<PathBuf>,
    content_path: PathBuf,
    is_online: bool,
    dirty: bool,
    clean_content: String,
    pending_save_content: Option<String>,
    follow_cursor: bool,
}

impl Default for ScriptConsoleScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptConsoleScreen {
    pub fn new() -> Self {
        Self::with_content_path(PathBuf::from("content"))
    }

    pub fn with_content_path(content_path: PathBuf) -> Self {
        let initial_lines = vec![
            "// Press F9 to run this script or its test block".to_string(),
            "fn test_math() {".to_string(),
            "    let x = 2 + 3;".to_string(),
            "    if x != 5 { throw \"Math is broken\"; }".to_string(),
            "}".to_string(),
            "".to_string(),
            "let a = 10;".to_string(),
            "print(\"Script initialized.\");".to_string(),
        ];
        let clean_content = initial_lines.join("\n");
        let mut screen = ScriptConsoleScreen {
            lines: initial_lines,
            cursor_x: 0,
            cursor_y: 0,
            editor_scroll_y: 0,
            editor_scroll_x: 0,
            last_editor_w: 80,
            last_editor_h: 20,
            console_logs: vec![
                "Welcome to the Rhai Script Console.".to_string(),
                "Type your script above. Press Tab to switch panes, F9 to run.".to_string(),
            ],
            console_scroll: 0,
            focus: Focus::Editor,
            action: ScreenAction::None,
            current_file: None,
            content_path,
            is_online: false,
            dirty: false,
            clean_content,
            pending_save_content: None,
            follow_cursor: true,
        };
        screen.ensure_cursor_visible();
        screen
    }

    /// Commits a previously dispatched online `content.write` save once the server confirms it.
    pub fn commit_remote_save(&mut self, name: &str) {
        let saved = self
            .pending_save_content
            .take()
            .unwrap_or_else(|| self.lines.join("\n"));
        self.clean_content = saved;
        self.dirty = self.lines.join("\n") != self.clean_content;
        self.log_output(format!("--- Saved remote script {name} ---"));
    }

    /// Records a failed online `content.write` save while preserving the dirty flag.
    pub fn fail_remote_save(&mut self, err: &str) {
        self.pending_save_content = None;
        self.dirty = true;
        self.log_output(format!("Error saving remote script: {err}"));
    }

    /// Populates the editor buffer from a remote `content.read` response.
    pub fn apply_remote_script(&mut self, path: &str, content: &str) {
        self.lines = content.lines().map(|s| s.to_string()).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.clean_content = self.lines.join("\n");
        self.dirty = false;
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.editor_scroll_x = 0;
        self.editor_scroll_y = 0;
        self.follow_cursor = true;
        self.current_file = Some(PathBuf::from(path));
        self.log_output(format!("--- Loaded remote script {path} ---"));
    }

    /// Logs a failed remote `content.read` response.
    pub fn fail_remote_load(&mut self, err: &str) {
        self.log_output(format!("Error loading remote script: {err}"));
    }

    fn recompute_dirty(&mut self) {
        self.dirty = self.lines.join("\n") != self.clean_content;
    }

    fn log_output(&mut self, msg: String) {
        self.console_logs.push(msg);
        // Auto-scroll to bottom of console
        if self.console_logs.len() > 5 {
            self.console_scroll = self.console_logs.len() - 5;
        }
    }

    fn run_script(&mut self) {
        let code = self.lines.join("\n");
        self.log_output("--- Running script ---".to_string());

        let engine = oxide_scripting::ScriptEngine::default();

        // Check if there are any test functions / //#test blocks
        let (results, test_prints) = engine.run_tests_capturing_output(&code);
        for line in test_prints {
            self.log_output(line);
        }
        if !results.is_empty() {
            self.log_output(format!("Found {} test functions:", results.len()));
            let mut failed = 0;
            for res in results {
                if res.success {
                    self.log_output(format!("  [OK]  {}", res.name));
                } else {
                    failed += 1;
                    self.log_output(format!(
                        "  [FAIL] {} — {}",
                        res.name,
                        res.error.as_deref().unwrap_or("unknown error")
                    ));
                }
            }
            if failed == 0 {
                self.log_output("All tests passed successfully!".to_string());
            } else {
                self.log_output(format!("{} tests failed.", failed));
            }
        } else {
            // No tests, evaluate and capture stdout/debug output
            let (res, prints) = engine.eval_capturing_output(&code);
            let had_prints = !prints.is_empty();
            for line in prints {
                self.log_output(line);
            }
            match res {
                Ok(Some(val)) => {
                    self.log_output(format!("=> {val}"));
                }
                Ok(None) => {
                    if !had_prints {
                        self.log_output(
                            "Execution completed successfully with no output.".to_string(),
                        );
                    }
                }
                Err(e) => {
                    self.log_output(format!("Error: {}", e));
                }
            }
        }
    }

    fn clamp_char_boundary(s: &str, idx: usize) -> usize {
        let mut c = idx.min(s.len());
        while c > 0 && !s.is_char_boundary(c) {
            c -= 1;
        }
        c
    }

    fn prev_char_boundary(s: &str, idx: usize) -> usize {
        let mut c = Self::clamp_char_boundary(s, idx);
        if c == 0 {
            return 0;
        }
        c -= 1;
        while c > 0 && !s.is_char_boundary(c) {
            c -= 1;
        }
        c
    }

    fn next_char_boundary(s: &str, idx: usize) -> usize {
        let mut c = Self::clamp_char_boundary(s, idx);
        if c >= s.len() {
            return s.len();
        }
        c += 1;
        while c < s.len() && !s.is_char_boundary(c) {
            c += 1;
        }
        c
    }

    fn insert_char(&mut self, c: char) {
        let line = &mut self.lines[self.cursor_y];
        self.cursor_x = Self::clamp_char_boundary(line, self.cursor_x);
        line.insert(self.cursor_x, c);
        self.cursor_x += c.len_utf8();
        self.recompute_dirty();
        self.ensure_cursor_visible();
    }

    fn insert_newline(&mut self) {
        let line = &mut self.lines[self.cursor_y];
        self.cursor_x = Self::clamp_char_boundary(line, self.cursor_x);
        let next_part = line.split_off(self.cursor_x);
        self.lines.insert(self.cursor_y + 1, next_part);
        self.cursor_y += 1;
        self.cursor_x = 0;
        self.recompute_dirty();
        self.ensure_cursor_visible();
    }

    fn delete_prev_char(&mut self) {
        if self.cursor_x > 0 {
            let line = &mut self.lines[self.cursor_y];
            let cur = Self::clamp_char_boundary(line, self.cursor_x);
            if cur > 0 {
                let prev = Self::prev_char_boundary(line, cur);
                line.remove(prev);
                self.cursor_x = prev;
                self.recompute_dirty();
                self.ensure_cursor_visible();
                return;
            }
        }
        if self.cursor_y > 0 {
            let current_line = self.lines.remove(self.cursor_y);
            self.cursor_y -= 1;
            let prev_line = &mut self.lines[self.cursor_y];
            self.cursor_x = prev_line.len();
            prev_line.push_str(&current_line);
            self.recompute_dirty();
            self.ensure_cursor_visible();
        }
    }

    fn delete_next_char(&mut self) {
        let line = &mut self.lines[self.cursor_y];
        self.cursor_x = Self::clamp_char_boundary(line, self.cursor_x);
        if self.cursor_x < line.len() {
            line.remove(self.cursor_x);
            self.recompute_dirty();
        } else if self.cursor_y + 1 < self.lines.len() {
            let next_line = self.lines.remove(self.cursor_y + 1);
            self.lines[self.cursor_y].push_str(&next_line);
            self.recompute_dirty();
        }
    }

    fn move_cursor_up(&mut self) {
        if self.cursor_y > 0 {
            self.cursor_y -= 1;
            self.cursor_x = Self::clamp_char_boundary(&self.lines[self.cursor_y], self.cursor_x);
            self.ensure_cursor_visible();
        }
    }

    fn move_cursor_down(&mut self) {
        if self.cursor_y + 1 < self.lines.len() {
            self.cursor_y += 1;
            self.cursor_x = Self::clamp_char_boundary(&self.lines[self.cursor_y], self.cursor_x);
            self.ensure_cursor_visible();
        }
    }

    fn move_cursor_left(&mut self) {
        if self.cursor_x > 0 {
            self.cursor_x = Self::prev_char_boundary(&self.lines[self.cursor_y], self.cursor_x);
            self.ensure_cursor_visible();
        } else if self.cursor_y > 0 {
            self.cursor_y -= 1;
            self.cursor_x = self.lines[self.cursor_y].len();
            self.ensure_cursor_visible();
        }
    }

    fn move_cursor_right(&mut self) {
        let line = &self.lines[self.cursor_y];
        let cur = Self::clamp_char_boundary(line, self.cursor_x);
        if cur < line.len() {
            self.cursor_x = Self::next_char_boundary(line, cur);
            self.ensure_cursor_visible();
        } else if self.cursor_y + 1 < self.lines.len() {
            self.cursor_y += 1;
            self.cursor_x = 0;
            self.ensure_cursor_visible();
        }
    }

    fn cursor_char_col(&self) -> usize {
        let line = &self.lines[self.cursor_y];
        let safe_x = Self::clamp_char_boundary(line, self.cursor_x);
        line[..safe_x].width()
    }

    fn ensure_cursor_visible(&mut self) {
        self.follow_cursor = true;
        if self.cursor_y < self.editor_scroll_y {
            self.editor_scroll_y = self.cursor_y;
        }
        let h = self.last_editor_h.max(1);
        if self.cursor_y >= self.editor_scroll_y + h {
            self.editor_scroll_y = self.cursor_y - h + 1;
        }
        let col = self.cursor_char_col();
        let w = self.last_editor_w.max(1);
        if col < self.editor_scroll_x {
            self.editor_scroll_x = col;
        } else if col >= self.editor_scroll_x + w {
            self.editor_scroll_x = col - w + 1;
        }
    }

    fn save_script_result(&mut self) -> Result<(), String> {
        let path = self.current_file.clone().ok_or_else(|| {
            "No file loaded — cannot save. Open a .rhai script first.".to_string()
        })?;
        let content = self.lines.join("\n");
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if self.is_online {
            let rel_path = crate::screens::entities::clean_remote_path(
                &path.to_string_lossy(),
                &self.content_path,
            );
            self.pending_save_content = Some(content.clone());
            self.action = ScreenAction::RpcCall {
                method: "content.write".to_string(),
                params: serde_json::json!({
                    "path": rel_path,
                    "content": content,
                }),
                description: format!("save remote script {name}"),
            };
            self.log_output(format!("--- Saving remote script {name}... ---"));
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create directories: {e}"))?;
        }
        fs::write(&path, &content).map_err(|e| format!("Save failed: {e}"))?;
        self.clean_content = content;
        self.dirty = false;
        self.log_output(format!("--- Saved script {name} ---"));
        Ok(())
    }
}

impl Screen for ScriptConsoleScreen {
    fn name(&self) -> &str {
        if self.dirty {
            "Script Console *"
        } else {
            "Script Console"
        }
    }

    fn unsaved_count(&self) -> usize {
        usize::from(self.dirty)
    }

    fn is_editing(&self) -> bool {
        self.focus == Focus::Editor
    }

    fn set_online(&mut self, online: bool) {
        self.is_online = online;
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn handle_command_action(&mut self, action: &CommandAction) -> Result<bool, String> {
        if matches!(action, CommandAction::SaveEntity) {
            self.save_script_result()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        match self.focus {
            Focus::Editor => match key.code {
                KeyCode::Tab => {
                    self.focus = Focus::Console;
                    true
                }
                KeyCode::Char(c) if !has_action_modifier(&key) => {
                    self.insert_char(c);
                    true
                }
                KeyCode::Enter => {
                    self.insert_newline();
                    true
                }
                KeyCode::Backspace => {
                    self.delete_prev_char();
                    true
                }
                KeyCode::Delete => {
                    self.delete_next_char();
                    true
                }
                KeyCode::Home => {
                    self.cursor_x = 0;
                    self.ensure_cursor_visible();
                    true
                }
                KeyCode::End => {
                    self.cursor_x = self.lines[self.cursor_y].len();
                    self.ensure_cursor_visible();
                    true
                }
                KeyCode::Up => {
                    self.move_cursor_up();
                    true
                }
                KeyCode::Down => {
                    self.move_cursor_down();
                    true
                }
                KeyCode::Left => {
                    self.move_cursor_left();
                    true
                }
                KeyCode::Right => {
                    self.move_cursor_right();
                    true
                }
                KeyCode::PageUp => {
                    let step = self.last_editor_h.max(1);
                    self.cursor_y = self.cursor_y.saturating_sub(step);
                    self.cursor_x =
                        Self::clamp_char_boundary(&self.lines[self.cursor_y], self.cursor_x);
                    self.ensure_cursor_visible();
                    true
                }
                KeyCode::PageDown => {
                    let step = self.last_editor_h.max(1);
                    self.cursor_y = (self.cursor_y + step).min(self.lines.len().saturating_sub(1));
                    self.cursor_x =
                        Self::clamp_char_boundary(&self.lines[self.cursor_y], self.cursor_x);
                    self.ensure_cursor_visible();
                    true
                }
                KeyCode::F(9) => {
                    self.run_script();
                    true
                }
                KeyCode::Char('s' | 'w') if key.modifiers == KeyModifiers::CONTROL => {
                    self.save_script_file();
                    true
                }
                _ => false,
            },
            Focus::Console => match key.code {
                KeyCode::Tab => {
                    self.focus = Focus::Editor;
                    true
                }
                KeyCode::Up => {
                    if self.console_scroll > 0 {
                        self.console_scroll -= 1;
                    }
                    true
                }
                KeyCode::Down => {
                    if self.console_scroll + 1 < self.console_logs.len() {
                        self.console_scroll += 1;
                    }
                    true
                }
                KeyCode::Home => {
                    self.console_scroll = 0;
                    true
                }
                KeyCode::End => {
                    self.console_scroll = self.console_logs.len().saturating_sub(1);
                    true
                }
                KeyCode::F(9) => {
                    self.run_script();
                    true
                }
                KeyCode::Char('s' | 'w') if key.modifiers == KeyModifiers::CONTROL => {
                    self.save_script_file();
                    true
                }
                _ => false,
            },
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, _mouse_pos: Option<(u16, u16)>) {
        if area.width < 4 || area.height < 3 {
            return;
        }
        let main_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let hint_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);

        let v_layout = Layout::vertical([Constraint::Percentage(70), Constraint::Percentage(30)]);
        let [top_area, bottom_area] = v_layout.areas(main_area);

        // Render editor pane
        let editor_focused = self.focus == Focus::Editor;
        let editor_border_style = if editor_focused {
            theme::border_accent()
        } else {
            theme::border_muted()
        };
        let editor_title = if let Some(ref f) = self.current_file {
            let fname = f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "script.rhai".into());
            let star = if self.dirty { " *" } else { "" };
            format!(" Script Editor: {fname}{star} ")
        } else if self.dirty {
            " Script Editor * ".to_string()
        } else {
            " Script Editor ".to_string()
        };
        draw_border(buf, top_area, &editor_title, editor_border_style);

        let editor_inner = Rect::new(
            top_area.x + 1,
            top_area.y + 1,
            top_area.width.saturating_sub(2),
            top_area.height.saturating_sub(2),
        );

        // Adjust scroll view vertically & horizontally
        let visible_height = editor_inner.height as usize;
        let line_num_w = (self.lines.len().max(1).to_string().len() + 3).max(6);
        let visible_code_width = editor_inner.width.saturating_sub(line_num_w as u16) as usize;
        self.last_editor_h = visible_height.max(1);
        self.last_editor_w = visible_code_width.max(1);
        if self.follow_cursor {
            self.ensure_cursor_visible();
        } else {
            let max_y = self.lines.len().saturating_sub(1);
            self.editor_scroll_y = self.editor_scroll_y.min(max_y);
        }

        // Draw editor lines
        let num_digits = line_num_w.saturating_sub(3);
        for i in 0..visible_height {
            let idx = self.editor_scroll_y + i;
            if idx >= self.lines.len() {
                break;
            }
            let line_str = &self.lines[idx];

            // Line number
            let num_style = Style::default().fg(theme::FG_FAINT);
            let num_str = format!("{:>width$} │ ", idx + 1, width = num_digits);
            set_str_safe(
                buf,
                editor_inner,
                editor_inner.x as i32,
                (editor_inner.y + i as u16) as i32,
                &num_str,
                num_style,
            );

            // Slice line horizontally by display width to align with cursor_char_col()
            let mut skipped_w = 0usize;
            let mut byte_start = line_str.len();
            for (b, ch) in line_str.char_indices() {
                if skipped_w >= self.editor_scroll_x {
                    byte_start = b;
                    break;
                }
                skipped_w += ch.width().unwrap_or(0);
            }
            let sliced = &line_str[byte_start..];
            let line = highlight_line(sliced);
            buf.set_line(
                editor_inner.x + line_num_w as u16,
                editor_inner.y + i as u16,
                &line,
                editor_inner.width.saturating_sub(line_num_w as u16),
            );
        }

        // Draw visual cursor block
        if editor_focused {
            let col_w = self.cursor_char_col();
            let cx = editor_inner.x as i32
                + line_num_w as i32
                + (col_w as i32 - self.editor_scroll_x as i32);
            let cy = editor_inner.y as i32 + (self.cursor_y as i32 - self.editor_scroll_y as i32);
            if cx >= editor_inner.x as i32 + line_num_w as i32
                && cx < (editor_inner.x + editor_inner.width) as i32
                && cy >= editor_inner.y as i32
                && cy < (editor_inner.y + editor_inner.height) as i32
                && let Some(cell) = buf.cell_mut((cx as u16, cy as u16))
            {
                if cell.symbol() == " " || cell.symbol().is_empty() {
                    cell.set_char(' ');
                }
                cell.set_style(Style::default().add_modifier(Modifier::REVERSED));
            }
        }

        // Render console pane
        let console_focused = self.focus == Focus::Console;
        let console_border_style = if console_focused {
            theme::border_accent()
        } else {
            theme::border_muted()
        };
        draw_border(buf, bottom_area, " Console Output ", console_border_style);

        let console_inner = Rect::new(
            bottom_area.x + 1,
            bottom_area.y + 1,
            bottom_area.width.saturating_sub(2),
            bottom_area.height.saturating_sub(2),
        );

        let c_visible_height = console_inner.height as usize;
        if self.console_scroll + c_visible_height > self.console_logs.len() {
            self.console_scroll = self.console_logs.len().saturating_sub(c_visible_height);
        }

        for i in 0..c_visible_height {
            let idx = self.console_scroll + i;
            if idx >= self.console_logs.len() {
                break;
            }
            let log_line = &self.console_logs[idx];
            set_str_safe(
                buf,
                console_inner,
                console_inner.x as i32,
                (console_inner.y + i as u16) as i32,
                log_line,
                Style::default().fg(theme::FG_BRIGHT),
            );
        }

        HintBar::new(&[
            ("Tab", "Switch Pane"),
            ("F9", "Run Script"),
            ("Ctrl+S", "Save .rhai"),
            ("Home/End/Arrows", "Move & Scroll"),
        ])
        .render(buf, hint_area);
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        let main_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        let v_layout = Layout::vertical([Constraint::Percentage(70), Constraint::Percentage(30)]);
        let [top_area, bottom_area] = v_layout.areas(main_area);

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if mouse.row >= bottom_area.y {
                    self.console_scroll = self.console_scroll.saturating_sub(3);
                } else {
                    self.follow_cursor = false;
                    self.editor_scroll_y = self.editor_scroll_y.saturating_sub(3);
                }
            }
            MouseEventKind::ScrollDown => {
                if mouse.row >= bottom_area.y {
                    let max = self.console_logs.len().saturating_sub(1);
                    self.console_scroll = (self.console_scroll + 3).min(max);
                } else {
                    self.follow_cursor = false;
                    let max = self.lines.len().saturating_sub(1);
                    self.editor_scroll_y = (self.editor_scroll_y + 3).min(max);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if mouse.row >= top_area.y && mouse.row < top_area.y + top_area.height {
                    self.focus = Focus::Editor;
                    let editor_inner_y = top_area.y + 1;
                    let editor_code_x = top_area.x + 1 + 6;
                    if mouse.row >= editor_inner_y {
                        let clicked_line = self.editor_scroll_y
                            + mouse.row.saturating_sub(editor_inner_y) as usize;
                        self.cursor_y = clicked_line.min(self.lines.len().saturating_sub(1));
                        let line = &self.lines[self.cursor_y];
                        let char_col = self.editor_scroll_x
                            + mouse.column.saturating_sub(editor_code_x) as usize;
                        self.cursor_x = line
                            .char_indices()
                            .nth(char_col)
                            .map(|(b, _)| b)
                            .unwrap_or(line.len());
                        self.ensure_cursor_visible();
                    }
                } else if mouse.row >= bottom_area.y
                    && mouse.row < bottom_area.y + bottom_area.height
                {
                    self.focus = Focus::Console;
                }
            }
            _ => {}
        }
    }

    fn load_script_file(&mut self, path: &Path) {
        if self.is_online {
            let rel_path = crate::screens::entities::clean_remote_path(
                &path.to_string_lossy(),
                &self.content_path,
            );
            self.current_file = Some(PathBuf::from(&rel_path));
            self.action = ScreenAction::RpcCall {
                method: "content.read".to_string(),
                params: serde_json::json!({ "path": rel_path }),
                description: format!("load remote script {rel_path}"),
            };
            self.log_output(format!("--- Loading remote script {rel_path}... ---"));
            return;
        }
        let exists = path.exists();
        let content = fs::read_to_string(path).unwrap_or_else(|_| {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("script");
            format!("// Rhai script: {name}\n\nfn main() {{\n    \n}}\n")
        });
        self.lines = content.lines().map(|s| s.to_string()).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.editor_scroll_y = 0;
        self.editor_scroll_x = 0;
        self.focus = Focus::Editor;
        self.current_file = Some(path.to_path_buf());
        self.clean_content = self.lines.join("\n");
        self.dirty = false;

        let file_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if exists {
            self.log_output(format!("--- Loaded script {} ---", file_name));
        } else {
            self.log_output(format!(
                "--- New script target: {} (press Ctrl+S to save) ---",
                file_name
            ));
        }
    }

    /// Write the current buffer back to disk (or server when online). No-op if no
    /// file was loaded (unsaved scratch buffer).
    fn save_script_file(&mut self) {
        if let Err(err) = self.save_script_result() {
            self.log_output(format!("--- {err} ---"));
        }
    }

    fn take_action(&mut self) -> ScreenAction {
        std::mem::replace(&mut self.action, ScreenAction::None)
    }
}

fn highlight_line(line: &str) -> Line<'_> {
    use ratatui::text::Span;
    let mut spans = Vec::new();

    if line.trim().is_empty() {
        return Line::from(vec![Span::raw(line.to_string())]);
    }

    if line.trim().starts_with("//") {
        spans.push(Span::styled(
            line.to_string(),
            Style::default().fg(theme::FG_MUTED),
        ));
    } else {
        let words = line.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_');
        for word in words {
            let trimmed = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
            let style = match trimmed {
                "let" | "const" | "fn" | "if" | "else" | "while" | "for" | "in" | "return"
                | "import" | "as" => Style::default()
                    .fg(theme::PRIMARY)
                    .add_modifier(Modifier::BOLD),
                "true" | "false" => Style::default().fg(theme::POSITIVE),
                _ if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_numeric()) => {
                    Style::default().fg(theme::PRIMARY)
                }
                _ => Style::default().fg(theme::FG),
            };

            if word.contains('"') || word.contains('\'') {
                spans.push(Span::styled(
                    word.to_string(),
                    Style::default().fg(theme::WARNING),
                ));
            } else {
                spans.push(Span::styled(word.to_string(), style));
            }
        }
    }

    Line::from(spans)
}

fn draw_border(buf: &mut Buffer, area: Rect, title: &str, style: Style) {
    if area.width < 2 || area.height < 2 {
        return;
    }

    // Horizontal borders
    for x in area.x..area.x + area.width {
        set_char_safe(buf, area, x as i32, area.y as i32, '─', style);
        set_char_safe(
            buf,
            area,
            x as i32,
            (area.y + area.height - 1) as i32,
            '─',
            style,
        );
    }
    // Vertical borders
    for y in area.y..area.y + area.height {
        set_char_safe(buf, area, area.x as i32, y as i32, '│', style);
        set_char_safe(
            buf,
            area,
            (area.x + area.width - 1) as i32,
            y as i32,
            '│',
            style,
        );
    }
    // Corners
    set_char_safe(buf, area, area.x as i32, area.y as i32, '╭', style);
    set_char_safe(
        buf,
        area,
        (area.x + area.width - 1) as i32,
        area.y as i32,
        '╮',
        style,
    );
    set_char_safe(
        buf,
        area,
        area.x as i32,
        (area.y + area.height - 1) as i32,
        '╰',
        style,
    );
    set_char_safe(
        buf,
        area,
        (area.x + area.width - 1) as i32,
        (area.y + area.height - 1) as i32,
        '╯',
        style,
    );

    // Title
    if title.chars().count() + 2 < area.width as usize {
        let x = area.x + 1;
        set_str_safe(
            buf,
            area,
            x as i32,
            area.y as i32,
            title,
            style.add_modifier(Modifier::BOLD),
        );
    }
}

fn set_char_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, ch: char, style: Style) {
    if x >= area.x as i32
        && x < (area.x + area.width) as i32
        && y >= area.y as i32
        && y < (area.y + area.height) as i32
        && let Some(cell) = buf.cell_mut((x as u16, y as u16))
    {
        cell.set_char(ch);
        cell.set_style(style);
    }
}

fn set_str_safe(buf: &mut Buffer, area: Rect, x: i32, y: i32, s: &str, style: Style) {
    for (i, ch) in s.chars().enumerate() {
        set_char_safe(buf, area, x + i as i32, y, ch, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_console_captures_rhai_print_and_utf8_editing() {
        let mut screen = ScriptConsoleScreen::new();
        assert!(screen.is_editing());
        assert_eq!(screen.unsaved_count(), 0);

        // Insert UTF-8 text safely and test Home/End
        screen.lines = vec!["print(\"hélp 🚀\");".to_string()];
        screen.cursor_y = 0;
        screen.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        assert_eq!(screen.cursor_x, screen.lines[0].len());
        screen.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(screen.cursor_x, 0);

        screen.run_script();
        assert!(
            screen.console_logs.iter().any(|l| l.contains("hélp 🚀")),
            "expected captured Rhai print output in {:?}",
            screen.console_logs
        );
    }

    #[test]
    fn script_console_clears_dirty_when_edited_back_to_clean() {
        let mut screen = ScriptConsoleScreen::new();
        assert_eq!(screen.unsaved_count(), 0);

        screen.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(screen.unsaved_count(), 1);

        screen.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(screen.unsaved_count(), 0);
    }

    #[test]
    fn commit_remote_save_preserves_dirty_for_in_flight_edits() {
        let mut screen = ScriptConsoleScreen::new();
        screen.set_online(true);
        let original = screen.lines.join("\n");
        screen.pending_save_content = Some(original);
        // Edit made while the remote save RPC was in flight.
        screen.handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        assert!(screen.dirty);

        screen.commit_remote_save("test.rhai");
        assert!(
            screen.dirty,
            "buffer modified while save was in flight must remain dirty"
        );
    }
}
