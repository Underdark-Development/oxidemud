//! Reusable bounded, pauseable, searchable log stream model and helpers.
//!
//! Shared between the Live Dashboard server logs pane and the Spade Logs view
//! so scrollback bounds, pause-offset pinning, UTF-8 highlight matching, and
//! log export work identically across both.

use std::collections::VecDeque;
use std::fs;
use std::time::Instant;

use ratatui::{style::Style, text::Span};

use crate::components::TextInput;

/// Shared bounded log stream state.
#[derive(Debug, Clone)]
pub struct LogStream {
    pub logs: VecDeque<String>,
    pub max_lines: usize,
    pub scroll_offset: usize,
    pub paused: bool,
    pub filter_active: bool,
    pub filter_input: TextInput,
    pub toast: Option<(String, Instant)>,
}

impl Default for LogStream {
    fn default() -> Self {
        Self::new(5000)
    }
}

impl LogStream {
    pub fn new(max_lines: usize) -> Self {
        Self {
            logs: VecDeque::new(),
            max_lines: max_lines.max(1),
            scroll_offset: 0,
            paused: false,
            filter_active: false,
            filter_input: TextInput::new().with_placeholder("filter logs..."),
            toast: None,
        }
    }

    pub fn set_max_lines(&mut self, max_lines: usize) {
        self.max_lines = max_lines.max(1);
        while self.logs.len() > self.max_lines {
            self.logs.pop_front();
        }
        self.scroll_offset = self.scroll_offset.min(self.logs.len().saturating_sub(1));
    }

    /// Push an already-formatted log line, preserving the visible viewport
    /// position while paused.
    pub fn push(&mut self, line: String) {
        push_bounded(
            &mut self.logs,
            &mut self.scroll_offset,
            self.paused,
            self.max_lines,
            line,
        );
    }

    pub fn clear(&mut self) {
        self.logs.clear();
        self.scroll_offset = 0;
        self.toast = Some(("Logs cleared".to_string(), Instant::now()));
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused {
            self.scroll_offset = 0;
        }
    }

    pub fn scroll_up(&mut self, amount: usize, max_scroll: usize) {
        self.paused = true;
        self.scroll_offset = self.scroll_offset.saturating_add(amount).min(max_scroll);
    }

    pub fn scroll_down(&mut self, amount: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(amount);
        if self.scroll_offset == 0 {
            self.paused = false;
        }
    }

    pub fn filter_query(&self) -> &str {
        self.filter_input.text.trim()
    }
}

/// Push a log line into a bounded `VecDeque` while preserving the caller's
/// scroll viewport offset when paused.
pub fn push_bounded(
    logs: &mut VecDeque<String>,
    scroll_offset: &mut usize,
    paused: bool,
    max_lines: usize,
    line: String,
) {
    logs.push_back(line);
    let popped = if logs.len() > max_lines.max(1) {
        logs.pop_front();
        true
    } else {
        false
    };

    if paused && !popped {
        *scroll_offset = scroll_offset
            .saturating_add(1)
            .min(logs.len().saturating_sub(1));
    } else if !paused {
        *scroll_offset = 0;
    }
}

impl LogStream {
    pub fn export_to_file(&mut self, filename_prefix: &str) {
        if self.logs.is_empty() {
            self.toast = Some(("No logs to export".to_string(), Instant::now()));
            return;
        }

        let total_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let filename = format!("{filename_prefix}-{total_secs}.log");
        let content: String = self.logs.iter().cloned().collect::<Vec<_>>().join("\n");

        match fs::write(&filename, content) {
            Ok(_) => {
                self.toast = Some((
                    format!("Exported {} lines to {}", self.logs.len(), filename),
                    Instant::now(),
                ));
            }
            Err(e) => {
                self.toast = Some((format!("Export failed: {e}"), Instant::now()));
            }
        }
    }
}

/// UTF-8-safe case-insensitive substring highlight splitter.
///
/// Maps each lowercased Unicode scalar back to its original UTF-8 byte span in
/// `text`, so multi-byte or case-expanding characters (`İ`, `ß`, emoji) never
/// slice off a UTF-8 char boundary.
pub fn split_highlight_utf8(
    text: &str,
    query: &str,
    base_style: Style,
    highlight_style: Style,
    spans: &mut Vec<Span<'static>>,
) {
    let trimmed_q = query.trim();
    if trimmed_q.is_empty() {
        spans.push(Span::styled(text.to_string(), base_style));
        return;
    }

    let q_chars: Vec<char> = trimmed_q.chars().flat_map(|c| c.to_lowercase()).collect();
    if q_chars.is_empty() {
        spans.push(Span::styled(text.to_string(), base_style));
        return;
    }

    let mapped: Vec<(usize, usize, char)> = text
        .char_indices()
        .flat_map(|(byte_start, ch)| {
            let byte_end = byte_start + ch.len_utf8();
            ch.to_lowercase().map(move |lc| (byte_start, byte_end, lc))
        })
        .collect();

    let mut last_byte = 0usize;
    let mut i = 0usize;
    while i + q_chars.len() <= mapped.len() {
        let matched = mapped[i..i + q_chars.len()]
            .iter()
            .zip(q_chars.iter())
            .all(|((_, _, c), q)| *c == *q);
        if matched {
            let match_start = mapped[i].0;
            let match_end = mapped[i + q_chars.len() - 1].1;
            if match_start >= last_byte {
                if match_start > last_byte {
                    spans.push(Span::styled(
                        text[last_byte..match_start].to_string(),
                        base_style,
                    ));
                }
                spans.push(Span::styled(
                    text[match_start..match_end].to_string(),
                    highlight_style,
                ));
                last_byte = match_end;
                i += q_chars.len();
                continue;
            }
        }
        i += 1;
    }

    if last_byte < text.len() {
        spans.push(Span::styled(text[last_byte..].to_string(), base_style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_stream_pins_viewport_offset_on_new_logs() {
        let mut stream = LogStream::new(100);
        stream.push("line 1".to_string());
        stream.push("line 2".to_string());
        stream.scroll_up(1, 10);
        assert!(stream.paused);
        assert_eq!(stream.scroll_offset, 1);

        stream.push("line 3".to_string());
        assert_eq!(stream.scroll_offset, 2);

        stream.scroll_down(2);
        assert!(!stream.paused);
        assert_eq!(stream.scroll_offset, 0);
    }

    #[test]
    fn utf8_highlight_handles_expanding_unicode_characters() {
        let mut spans = Vec::new();
        split_highlight_utf8(
            "İstanbul Straße ✨ match",
            "match",
            Style::default(),
            Style::default(),
            &mut spans,
        );
        let joined: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(joined, "İstanbul Straße ✨ match");
        assert_eq!(spans.last().map(|s| s.content.as_ref()), Some("match"));
    }

    #[test]
    fn respects_max_lines_scrollback() {
        let mut stream = LogStream::new(3);
        for i in 0..5 {
            stream.push(format!("line {i}"));
        }
        assert_eq!(stream.logs.len(), 3);
        assert_eq!(stream.logs.front().map(|s| s.as_str()), Some("line 2"));
    }
}
