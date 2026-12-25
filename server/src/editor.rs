use oxide_core::{Entity, World};

use crate::connection::Connection;

pub const EDITOR_MAX_LINES: usize = 50;
pub const EDITOR_MAX_BYTES: usize = 8192;

/// Target entity/template updated when a [`LineEditorSession`] saves.
#[derive(Debug, Clone)]
pub enum EditorTarget {
    RoomDescription {
        room_entity: Entity,
        room_key: Option<String>,
    },
    MobDescription {
        template_id: String,
    },
    ItemDescription {
        template_id: String,
    },
    AreaDescription {
        area_id: String,
    },
    PortalDescription {
        room_entity: Entity,
        room_key: Option<String>,
        keyword: String,
        is_room_desc: bool,
    },
}

/// Result of feeding one input line into [`LineEditorSession::handle_line`].
#[derive(Debug, Clone)]
pub enum EditorStep {
    Continue,
    Save {
        target: EditorTarget,
        text: String,
        in_preview: bool,
    },
    Cancel,
}

/// Reusable, bounded, transport-agnostic in-game multi-line text editor.
///
/// Commands inside editor mode:
/// - `.` on its own line → save and exit
/// - `/q` or `@q`        → cancel without saving
/// - `/l`                → list numbered raw lines (color tags unparsed)
/// - `/r`                → render preview with color tags applied
/// - `/d [n]`            → delete last line or 1-based line `n`
/// - `/c`                → clear the buffer
/// - `/h`                → show command help
#[derive(Debug, Clone)]
pub struct LineEditorSession {
    pub title: String,
    pub lines: Vec<String>,
    pub target: EditorTarget,
    pub in_preview: bool,
}

impl LineEditorSession {
    pub fn new(
        title: impl Into<String>,
        existing_text: &str,
        target: EditorTarget,
        in_preview: bool,
    ) -> Self {
        let lines = if existing_text.trim().is_empty() {
            Vec::new()
        } else {
            existing_text.lines().map(str::to_string).collect()
        };
        Self {
            title: title.into(),
            lines,
            target,
            in_preview,
        }
    }

    pub fn entry_banner(&self) -> Vec<String> {
        let mut out = vec![
            format!("--- Editing: {} ---", self.title),
            format!(
                "Buffer has {} line(s) (max {EDITOR_MAX_LINES} lines / {EDITOR_MAX_BYTES} bytes).",
                self.lines.len()
            ),
            "Enter text line by line. '.' saves, '/q' cancels, '/l' list raw, '/r' preview, '/d [n]' delete, '/c' clear, '/h' help.".to_string(),
        ];
        if !self.lines.is_empty() {
            out.push("Current lines (use '/c' to start blank):".to_string());
            for (i, line) in self.lines.iter().enumerate() {
                out.push(format!("{:>3}: {line}", i + 1));
            }
        }
        out
    }

    fn total_bytes(&self) -> usize {
        self.lines.iter().map(|l| l.len() + 1).sum()
    }

    pub fn handle_line(
        &mut self,
        input: &str,
        ansi: bool,
        allow_blink: bool,
    ) -> (Vec<String>, EditorStep) {
        let trimmed = input.trim();

        if trimmed == "." {
            let text = self.lines.join("\n");
            return (
                Vec::new(),
                EditorStep::Save {
                    target: self.target.clone(),
                    text,
                    in_preview: self.in_preview,
                },
            );
        }

        if trimmed.eq_ignore_ascii_case("/q") || trimmed.eq_ignore_ascii_case("@q") {
            return (
                vec!["Edit cancelled. No changes saved.".to_string()],
                EditorStep::Cancel,
            );
        }

        if trimmed.eq_ignore_ascii_case("/h") {
            return (
                vec![
                    "Editor commands:".to_string(),
                    "  .        Save and exit".to_string(),
                    "  /q, @q   Cancel without saving".to_string(),
                    "  /l       List current lines (raw, with color codes)".to_string(),
                    "  /r       Preview rendered output (color codes applied)".to_string(),
                    "  /d [n]   Delete last line, or line number n".to_string(),
                    "  /c       Clear all lines in the buffer".to_string(),
                    "  /h       Show this help".to_string(),
                ],
                EditorStep::Continue,
            );
        }

        if trimmed.eq_ignore_ascii_case("/l") {
            if self.lines.is_empty() {
                return (vec!["(buffer is empty)".to_string()], EditorStep::Continue);
            }
            let out = self
                .lines
                .iter()
                .enumerate()
                .map(|(i, l)| format!("{:>3}: {l}", i + 1))
                .collect();
            return (out, EditorStep::Continue);
        }

        if trimmed.eq_ignore_ascii_case("/r") {
            if self.lines.is_empty() {
                return (vec!["(buffer is empty)".to_string()], EditorStep::Continue);
            }
            let joined = self.lines.join("\n");
            let rich = oxide_core::format::parse_tags(&joined);
            let rendered = rich.render(ansi, allow_blink);
            let mut out = vec!["--- Rendered Preview ---".to_string()];
            out.extend(rendered.lines().map(str::to_string));
            out.push("------------------------".to_string());
            return (out, EditorStep::Continue);
        }

        if trimmed.eq_ignore_ascii_case("/c") {
            self.lines.clear();
            return (vec!["Buffer cleared.".to_string()], EditorStep::Continue);
        }

        if trimmed.eq_ignore_ascii_case("/d") {
            if self.lines.pop().is_some() {
                return (
                    vec![format!(
                        "Last line deleted ({} line(s) remaining).",
                        self.lines.len()
                    )],
                    EditorStep::Continue,
                );
            }
            return (
                vec!["Buffer is already empty.".to_string()],
                EditorStep::Continue,
            );
        }

        if let Some(rest) = trimmed
            .strip_prefix("/d ")
            .or_else(|| trimmed.strip_prefix("/D "))
        {
            match rest.trim().parse::<usize>() {
                Ok(n) if n >= 1 && n <= self.lines.len() => {
                    self.lines.remove(n - 1);
                    return (
                        vec![format!(
                            "Deleted line {n} ({} line(s) remaining).",
                            self.lines.len()
                        )],
                        EditorStep::Continue,
                    );
                }
                _ => {
                    return (
                        vec![format!(
                            "Invalid line number. Use 1..={}.",
                            self.lines.len()
                        )],
                        EditorStep::Continue,
                    );
                }
            }
        }

        if self.lines.len() >= EDITOR_MAX_LINES {
            return (
                vec![format!(
                    "Buffer full ({EDITOR_MAX_LINES} lines max). Use '.' to save or '/d' to delete a line."
                )],
                EditorStep::Continue,
            );
        }

        if self.total_bytes() + input.len() + 1 > EDITOR_MAX_BYTES {
            return (
                vec![format!(
                    "Buffer would exceed {EDITOR_MAX_BYTES} bytes max. Use '.' to save or '/d' to delete a line."
                )],
                EditorStep::Continue,
            );
        }

        self.lines.push(input.to_string());
        (Vec::new(), EditorStep::Continue)
    }
}

fn area_rel_dir(area_id: &str) -> String {
    let parts: Vec<&str> = area_id.split('.').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        format!("areas/{area_id}")
    } else {
        format!("areas/{}", parts.join("/areas/"))
    }
}

fn stage_toml<T: serde::Serialize>(
    conn: &dyn Connection,
    rel_path: &str,
    value: &T,
) -> Result<(), String> {
    if !conn.is_in_preview() {
        return Ok(());
    }
    let Some(dir) = crate::get_content_path() else {
        return Ok(());
    };
    let raw =
        toml::to_string_pretty(value).map_err(|e| format!("Failed to serialize TOML: {e}"))?;
    crate::api::staging::stage_write_public(&dir, rel_path, &raw)
        .map(|_| ())
        .map_err(|e| format!("Failed to stage {rel_path}: {e}"))
}

/// Apply a saved [`EditorTarget`] directly to the given world and template registry,
/// staging the updated TOML file into `content/.staging/` when `conn.is_in_preview()`.
pub fn apply_editor_target(
    world: &mut World,
    templates: Option<&mut oxide_core::templates::TemplateRegistry>,
    conn: &dyn Connection,
    target: EditorTarget,
    text: String,
) -> Result<String, String> {
    match target {
        EditorTarget::RoomDescription {
            room_entity,
            room_key,
        } => {
            if let Ok(mut q) = world.query_one::<&mut oxide_core::Room>(room_entity) {
                if let Some(room) = q.get() {
                    room.description = text.clone();
                }
            }
            if let (Some(key_str), Some(reg)) = (room_key, templates) {
                if let Some((area_id, room_id)) = key_str.split_once(':') {
                    if let Some(area) = reg.areas.get_mut(area_id) {
                        if let Some(room) = area.rooms.get_mut(room_id) {
                            room.description = text;
                            stage_toml(
                                conn,
                                &format!("{}/rooms/{room_id}.toml", area_rel_dir(area_id)),
                                room,
                            )?;
                        }
                    }
                }
            }
            Ok("Room description updated.".to_string())
        }
        EditorTarget::MobDescription { template_id } => {
            let Some(reg) = templates else {
                return Err("Templates unavailable.".to_string());
            };
            let Some(mob) = reg.mobs.get_mut(&template_id) else {
                return Err(format!("Mob template '{template_id}' not found."));
            };
            mob.description = text;
            stage_toml(conn, &format!("mobs/{template_id}.toml"), mob)?;
            Ok(format!("Mob '{template_id}' description updated."))
        }
        EditorTarget::ItemDescription { template_id } => {
            let Some(reg) = templates else {
                return Err("Templates unavailable.".to_string());
            };
            let Some(item) = reg.items.get_mut(&template_id) else {
                return Err(format!("Item template '{template_id}' not found."));
            };
            item.description = text;
            stage_toml(conn, &format!("items/{template_id}.toml"), item)?;
            Ok(format!("Item '{template_id}' description updated."))
        }
        EditorTarget::AreaDescription { area_id } => {
            let Some(reg) = templates else {
                return Err("Templates unavailable.".to_string());
            };
            let Some(area) = reg.areas.get_mut(&area_id) else {
                return Err(format!("Area '{area_id}' not found."));
            };
            area.description = text;
            let mut meta = area.clone();
            meta.rooms.clear();
            stage_toml(
                conn,
                &format!("{}/area.toml", area_rel_dir(&area_id)),
                &meta,
            )?;
            Ok(format!("Area '{area_id}' description updated."))
        }
        EditorTarget::PortalDescription {
            room_entity,
            room_key,
            keyword,
            is_room_desc,
        } => {
            if let Ok(mut q) = world.query_one::<&mut oxide_core::RoomPortals>(room_entity) {
                if let Some(portals) = q.get() {
                    if let Some(p) = portals
                        .0
                        .iter_mut()
                        .find(|p| p.keyword.eq_ignore_ascii_case(&keyword))
                    {
                        if is_room_desc {
                            p.room_desc = if text.trim().is_empty() {
                                None
                            } else {
                                Some(text.clone())
                            };
                        } else {
                            p.description = text.clone();
                        }
                    }
                }
            }
            if let (Some(key_str), Some(reg)) = (room_key, templates) {
                if let Some((area_id, room_id)) = key_str.split_once(':') {
                    if let Some(area) = reg.areas.get_mut(area_id) {
                        if let Some(room) = area.rooms.get_mut(room_id) {
                            if let Some(p) = room
                                .portals
                                .iter_mut()
                                .find(|p| p.keyword.eq_ignore_ascii_case(&keyword))
                            {
                                if is_room_desc {
                                    p.room_desc = if text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(text)
                                    };
                                } else {
                                    p.description = text;
                                }
                                stage_toml(
                                    conn,
                                    &format!("{}/rooms/{room_id}.toml", area_rel_dir(area_id)),
                                    room,
                                )?;
                            }
                        }
                    }
                }
            }
            let field = if is_room_desc {
                "room description"
            } else {
                "description"
            };
            Ok(format!("Portal '{keyword}' {field} updated."))
        }
    }
}

/// Apply a saved [`EditorTarget`] to the live world and committed templates.
pub fn commit_editor_target(
    world: &mut World,
    conn: &mut dyn Connection,
    target: EditorTarget,
    text: String,
) -> Result<String, String> {
    let mut result = Err("Templates unavailable.".to_string());
    let _ = crate::update_templates(|reg| {
        result = apply_editor_target(world, Some(reg), conn, target, text);
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session() -> LineEditorSession {
        let mut world = World::new();
        let e = world.spawn(());
        LineEditorSession::new(
            "Test Room",
            "Line one\nLine two",
            EditorTarget::RoomDescription {
                room_entity: e,
                room_key: None,
            },
            false,
        )
    }

    #[test]
    fn test_editor_list_delete_preview_and_save() {
        let mut ed = sample_session();
        let (banner, _) = ed.handle_line("/l", true, false);
        assert_eq!(banner.len(), 2);
        assert!(banner[0].contains("Line one"));

        let (_, step) = ed.handle_line("{yellow}Line three{/}", true, false);
        assert!(matches!(step, EditorStep::Continue));

        let (preview, step) = ed.handle_line("/r", true, false);
        assert!(matches!(step, EditorStep::Continue));
        assert!(preview.iter().any(|l| l.contains("\x1b[")));

        let (_, step) = ed.handle_line("/d 2", true, false);
        assert!(matches!(step, EditorStep::Continue));

        let (_, step) = ed.handle_line(".", true, false);
        match step {
            EditorStep::Save { text, .. } => {
                assert_eq!(text, "Line one\n{yellow}Line three{/}");
            }
            _ => panic!("expected Save"),
        }
    }

    #[test]
    fn test_editor_cancel_and_clear() {
        let mut ed = sample_session();
        let (_, step) = ed.handle_line("/c", false, false);
        assert!(matches!(step, EditorStep::Continue));
        assert!(ed.lines.is_empty());

        let (msg, step) = ed.handle_line("/q", false, false);
        assert!(matches!(step, EditorStep::Cancel));
        assert!(msg.iter().any(|l| l.contains("cancelled")));
    }

    #[test]
    fn test_editor_enforces_line_limit() {
        let mut ed = sample_session();
        ed.lines.clear();
        for i in 0..EDITOR_MAX_LINES {
            let (_, step) = ed.handle_line(&format!("line {i}"), false, false);
            assert!(matches!(step, EditorStep::Continue));
        }
        let (msg, step) = ed.handle_line("overflow", false, false);
        assert!(matches!(step, EditorStep::Continue));
        assert!(msg.iter().any(|l| l.contains("Buffer full")));
    }
}
