//! Color and style conventions for common MUD display elements.
//!
//! ROM 2.4–inspired color and style defaults for rooms, exits, speech, and errors.

use super::color::Color;
use super::rich_text::{Modifier, RichText, Segment};

/// Room name: cyan.
pub fn room_name(text: impl Into<String>) -> RichText {
    Segment::colored(text, Color::Cyan).into()
}

/// Exits/portals header: cyan.
pub fn exit_dir(text: impl Into<String>) -> RichText {
    Segment::colored(text, Color::Cyan).into()
}

/// Exits line following ROM 2.4 convention:
/// `[Exits: n s e]` where `[Exits:` and `]` are Cyan, and directions are BrightCyan.
/// If empty, displays `[Exits: none]` in Cyan.
pub fn exit_line<T: AsRef<str>>(exits: &[T]) -> RichText {
    let mut rt = RichText::new();
    rt.push(Segment::colored("[Exits:", Color::Cyan));
    if exits.is_empty() {
        rt.push(Segment::colored(" none", Color::Cyan));
    } else {
        for exit in exits {
            rt.push(Segment::colored(
                format!(" {}", exit.as_ref()),
                Color::BrightCyan,
            ));
        }
    }
    rt.push(Segment::colored("]", Color::Cyan));
    rt
}

/// Player name as a standalone line: default formatting.
pub fn player_name(text: impl Into<String>) -> RichText {
    player_name_segment(text).into()
}

/// Player name as a segment for composing into larger messages: default formatting.
pub fn player_name_segment(text: impl Into<String>) -> Segment {
    Segment::new(text)
}

/// Say text: dark green.
pub fn say_text(text: impl Into<String>) -> RichText {
    Segment::colored(text, Color::Green).into()
}

/// Error message: brightred.
pub fn error(text: impl Into<String>) -> RichText {
    Segment::colored(text, Color::BrightRed).into()
}

/// Emphasized text.
pub fn highlight(text: impl Into<String>) -> RichText {
    Segment::styled(text, Color::White, Color::Default, Modifier::new()).into()
}

/// Visual separator line.
pub fn separator(text: impl Into<String>) -> RichText {
    Segment::styled(text, Color::BrightBlack, Color::Default, Modifier::new()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_conventions_room_name() {
        let t = room_name("Tavern");
        assert_eq!(t.segments()[0].fg, Color::Cyan);
        assert_eq!(t.segments()[0].modifiers.bits(), 0);
        assert_eq!(t.segments()[0].text, "Tavern");
    }

    #[test]
    fn test_conventions_player_name() {
        let t = player_name("Alice");
        assert_eq!(t.segments()[0].fg, Color::Default);
        assert_eq!(t.segments()[0].modifiers.bits(), 0);
    }

    #[test]
    fn test_conventions_player_name_segment() {
        let s = player_name_segment("Alice");
        assert_eq!(s.fg, Color::Default);
        assert_eq!(s.modifiers.bits(), 0);
    }

    #[test]
    fn test_conventions_say_text() {
        let t = say_text("hello");
        assert_eq!(t.segments()[0].fg, Color::Green);
        assert_eq!(t.segments()[0].modifiers.bits(), 0);
    }

    #[test]
    fn test_conventions_error() {
        let t = error("error");
        assert_eq!(t.segments()[0].fg, Color::BrightRed);
    }

    #[test]
    fn test_conventions_exit_dir() {
        let t = exit_dir("[Exits: n e]");
        assert_eq!(t.segments()[0].fg, Color::Cyan);
    }

    #[test]
    fn test_conventions_exit_line() {
        let t = exit_line(&["n", "s"]);
        let rendered = t.render(true, true);
        assert!(rendered.contains("\x1b[0;36;49m[Exits:"));
        assert!(rendered.contains("\x1b[0;96;49m n"));
        assert!(rendered.contains("\x1b[0;96;49m s"));
        assert!(rendered.contains("\x1b[0;36;49m]"));

        let none_line = exit_line::<&str>(&[]);
        let rendered_none = none_line.render(true, true);
        assert!(rendered_none.contains("[Exits:"));
        assert!(rendered_none.contains("none"));
    }
}
