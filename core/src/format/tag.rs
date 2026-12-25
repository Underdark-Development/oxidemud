use super::color::Color;
use super::rich_text::{Modifier, RichText, Segment};

pub(crate) fn color_from_name(name: &str) -> Option<Color> {
    match name.to_lowercase().as_str() {
        "default" => Some(Color::Default),
        "black" => Some(Color::Black),
        "red" => Some(Color::Red),
        "green" => Some(Color::Green),
        "yellow" => Some(Color::Yellow),
        "blue" => Some(Color::Blue),
        "magenta" => Some(Color::Magenta),
        "cyan" => Some(Color::Cyan),
        "white" => Some(Color::White),
        "bright-black" | "brightblack" | "grey" | "gray" => Some(Color::BrightBlack),
        "bright-red" | "brightred" => Some(Color::BrightRed),
        "bright-green" | "brightgreen" => Some(Color::BrightGreen),
        "bright-yellow" | "brightyellow" => Some(Color::BrightYellow),
        "bright-blue" | "brightblue" => Some(Color::BrightBlue),
        "bright-magenta" | "brightmagenta" => Some(Color::BrightMagenta),
        "bright-cyan" | "brightcyan" => Some(Color::BrightCyan),
        "bright-white" | "brightwhite" => Some(Color::BrightWhite),
        _ => None,
    }
}

pub(crate) fn modifier_from_name(name: &str) -> Option<u8> {
    match name.to_lowercase().as_str() {
        "bold" => Some(Modifier::BOLD),
        "dim" => Some(Modifier::DIM),
        "italic" => Some(Modifier::ITALIC),
        "underline" => Some(Modifier::UNDERLINE),
        "blink" => Some(Modifier::BLINK),
        "reverse" => Some(Modifier::REVERSE),
        "hidden" => Some(Modifier::HIDDEN),
        "strike" => Some(Modifier::STRIKE),
        _ => None,
    }
}

/// Sanitize player-supplied markup (chat, emotes, channels) so players can use
/// foreground colors and mild text modifiers without griefing tags or broken
/// brace sequences.
///
/// - Allowed foreground colors: standard + bright names (`grey`/`gray`/`default`).
///   Foreground `black` is remapped to `bright-black` (dark grey) so it stays
///   legible on dark terminals without altering `{bg:black}` in world content.
/// - Allowed modifiers: `bold`, `dim`, `italic`, `underline`, `strike`.
/// - Disallowed tokens (`bg:*`, `hidden`, `blink`, `reverse`) are stripped.
/// - Unknown or unclosed `{...}` are escaped (`{{`) so they render literally
///   and never eat closing quotes or `{/}` resets.
pub fn sanitize_player_markup(input: &str) -> String {
    fn is_allowed_player_modifier(name: &str) -> bool {
        matches!(
            name.to_lowercase().as_str(),
            "bold" | "dim" | "italic" | "underline" | "strike"
        )
    }

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '{' {
            out.push(ch);
            continue;
        }
        if chars.peek() == Some(&'{') {
            chars.next();
            out.push_str("{{");
            continue;
        }

        let mut tag = String::new();
        let mut closed = false;
        for c in chars.by_ref() {
            if c == '}' {
                closed = true;
                break;
            }
            tag.push(c);
        }

        if !closed {
            // Preserve unclosed '{' and remainder literally without breaking outer resets.
            out.push_str("{{");
            out.push_str(&tag.replace('{', "{{"));
            break;
        }

        if tag == "/" {
            out.push_str("{/}");
            continue;
        }
        if let Some(mod_name) = tag.strip_prefix('/') {
            if is_allowed_player_modifier(mod_name) {
                out.push('{');
                out.push_str(&tag);
                out.push('}');
            } else if modifier_from_name(mod_name).is_none() {
                // Unknown closing tag: preserve literally.
                out.push_str("{{");
                out.push_str(&tag.replace('{', "{{"));
                out.push('}');
            }
            continue;
        }

        let mut kept: Vec<String> = Vec::new();
        let mut saw_known = false;
        for token in tag.split_whitespace() {
            let lower = token.to_lowercase();
            if lower.starts_with("bg:") {
                saw_known = true;
                // Strip background colors from player chat.
            } else if let Some(color) = color_from_name(&lower) {
                saw_known = true;
                if color == Color::Black {
                    kept.push("bright-black".to_string());
                } else {
                    kept.push(lower);
                }
            } else if modifier_from_name(&lower).is_some() {
                saw_known = true;
                if is_allowed_player_modifier(&lower) {
                    kept.push(lower);
                }
            }
        }

        if !saw_known {
            out.push_str("{{");
            out.push_str(&tag.replace('{', "{{"));
            out.push('}');
        } else if !kept.is_empty() {
            out.push('{');
            out.push_str(&kept.join(" "));
            out.push('}');
        }
    }

    out
}

/// Parse markup tags into formatted text.
///
/// Supported tags:
/// - `{color}` — set foreground color (`red`, `brightblue`, `bright-blue`, etc.)
/// - `{bg:color}` — set background color
/// - `{modifier}` — set modifier (`bold`, `italic`, `underline`, etc.)
/// - `{color modifier ...}` — multiple attributes in one tag (`{yellow bold}`)
/// - `{/}` — reset all formatting
/// - `{/modifier}` — clear a specific modifier
/// - `{{` — literal `{`
pub fn parse_tags(input: &str) -> RichText {
    let mut text = RichText::new();
    let mut fg = Color::Default;
    let mut bg = Color::Default;
    let mut modifiers = Modifier::new();
    let mut buf = String::new();
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                buf.push('{');
                continue;
            }
            if chars.peek() == Some(&'/') {
                chars.next();
                let mut tag = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    tag.push(c);
                }
                if !closed {
                    buf.push_str("{/");
                    buf.push_str(&tag);
                    break;
                }
                if tag.is_empty() {
                    if !buf.is_empty() {
                        text.push(Segment {
                            text: buf.clone(),
                            fg,
                            bg,
                            modifiers,
                        });
                        buf.clear();
                    }
                    fg = Color::Default;
                    bg = Color::Default;
                    modifiers = Modifier::new();
                } else if let Some(bits) = modifier_from_name(&tag) {
                    if !buf.is_empty() {
                        text.push(Segment {
                            text: buf.clone(),
                            fg,
                            bg,
                            modifiers,
                        });
                        buf.clear();
                    }
                    modifiers.remove(bits);
                } else {
                    buf.push_str("{/");
                    buf.push_str(&tag);
                    buf.push('}');
                }
                continue;
            }
            let mut tag = String::new();
            let mut closed = false;
            for c in chars.by_ref() {
                if c == '}' {
                    closed = true;
                    break;
                }
                tag.push(c);
            }
            if !closed {
                buf.push('{');
                buf.push_str(&tag);
                break;
            }
            let mut next_fg = fg;
            let mut next_bg = bg;
            let mut next_modifiers = modifiers;
            let mut matched_any = false;
            for token in tag.split_whitespace() {
                if let Some(color) = color_from_name(token) {
                    next_fg = color;
                    matched_any = true;
                } else if let Some(bits) = modifier_from_name(token) {
                    next_modifiers.set(bits);
                    matched_any = true;
                } else if let Some(bg_tag) = token.strip_prefix("bg:") {
                    if let Some(color) = color_from_name(bg_tag) {
                        next_bg = color;
                        matched_any = true;
                    }
                }
            }
            if !matched_any {
                buf.push('{');
                buf.push_str(&tag);
                buf.push('}');
                continue;
            }
            if !buf.is_empty() {
                text.push(Segment {
                    text: buf.clone(),
                    fg,
                    bg,
                    modifiers,
                });
                buf.clear();
            }
            fg = next_fg;
            bg = next_bg;
            modifiers = next_modifiers;
            continue;
        }
        buf.push(ch);
    }

    if !buf.is_empty() {
        text.push(Segment {
            text: buf,
            fg,
            bg,
            modifiers,
        });
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tags_plain() {
        let t = parse_tags("hello world");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].text, "hello world");
    }

    #[test]
    fn test_parse_tags_color() {
        let t = parse_tags("{red}hello");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].fg, Color::Red);
        assert_eq!(t.segments()[0].text, "hello");
    }

    #[test]
    fn test_parse_tags_reset() {
        let t = parse_tags("{red}hello{/} world");
        assert_eq!(t.segments().len(), 2);
        assert_eq!(t.segments()[0].fg, Color::Red);
        assert_eq!(t.segments()[0].text, "hello");
        assert_eq!(t.segments()[1].fg, Color::Default);
        assert_eq!(t.segments()[1].text, " world");
    }

    #[test]
    fn test_parse_tags_modifier() {
        let t = parse_tags("{bold}hello");
        assert_eq!(t.segments().len(), 1);
        assert!(t.segments()[0].modifiers.has(Modifier::BOLD));
        assert_eq!(t.segments()[0].text, "hello");
    }

    #[test]
    fn test_parse_tags_bg() {
        let t = parse_tags("{bg:red}hello");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].bg, Color::Red);
    }

    #[test]
    fn test_parse_tags_nested() {
        let t = parse_tags("{red}{bold}hello{/} world");
        assert_eq!(t.segments().len(), 2);
        assert_eq!(t.segments()[0].fg, Color::Red);
        assert!(t.segments()[0].modifiers.has(Modifier::BOLD));
        assert_eq!(t.segments()[0].text, "hello");
        assert_eq!(t.segments()[1].fg, Color::Default);
        assert!(!t.segments()[1].modifiers.has(Modifier::BOLD));
        assert_eq!(t.segments()[1].text, " world");
    }

    #[test]
    fn test_parse_tags_clear_modifier() {
        let t = parse_tags("{bold}{italic}hello{/italic} world");
        assert_eq!(t.segments().len(), 2);
        assert!(t.segments()[0].modifiers.has(Modifier::BOLD));
        assert!(t.segments()[0].modifiers.has(Modifier::ITALIC));
        assert!(t.segments()[1].modifiers.has(Modifier::BOLD));
        assert!(!t.segments()[1].modifiers.has(Modifier::ITALIC));
    }

    #[test]
    fn test_parse_tags_escaped_brace() {
        let t = parse_tags("{{hello");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].text, "{hello");
    }

    #[test]
    fn test_parse_tags_empty() {
        let t = parse_tags("");
        assert!(t.is_empty());
    }

    #[test]
    fn test_parse_tags_unknown_tag() {
        let t = parse_tags("{unknown}hello");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].text, "{unknown}hello");
        assert_eq!(t.segments()[0].fg, Color::Default);
    }

    #[test]
    fn test_parse_tags_unclosed_brace() {
        let t = parse_tags("{red}hi {oops");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].fg, Color::Red);
        assert_eq!(t.segments()[0].text, "hi {oops");
    }

    #[test]
    fn test_sanitize_player_markup() {
        let s = sanitize_player_markup(
            "{black}hi {bg:red}{hidden}{blink}{reverse}{bold}ok{/bold} {foo} {unclosed",
        );
        let parsed = parse_tags(&s);
        assert_eq!(parsed.segments()[0].fg, Color::BrightBlack);
        assert_eq!(parsed.segments()[0].bg, Color::Default);
        assert!(!parsed.segments()[0].modifiers.has(Modifier::HIDDEN));
        assert!(!parsed.segments()[0].modifiers.has(Modifier::BLINK));
        assert!(!parsed.segments()[0].modifiers.has(Modifier::REVERSE));
        assert!(parsed.segments()[1].modifiers.has(Modifier::BOLD));
        assert_eq!(parsed.plain(), "hi ok {foo} {unclosed");
    }

    #[test]
    fn test_parse_tags_bright_no_hyphen() {
        let t = parse_tags("{brightblue}magic item");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].fg, Color::BrightBlue);

        let hyphen = parse_tags("{bright-blue}magic item");
        assert_eq!(hyphen.segments()[0].fg, Color::BrightBlue);
    }

    #[test]
    fn test_parse_tags_multi_attribute() {
        let t = parse_tags("{yellow bold}critical hit!{/}");
        assert_eq!(t.segments().len(), 1);
        assert_eq!(t.segments()[0].fg, Color::Yellow);
        assert!(t.segments()[0].modifiers.has(Modifier::BOLD));
        assert_eq!(t.segments()[0].text, "critical hit!");
    }

    #[test]
    fn test_parse_tags_multi_attribute_with_bg() {
        let t = parse_tags("{green italic bg:black}system");
        assert_eq!(t.segments()[0].fg, Color::Green);
        assert_eq!(t.segments()[0].bg, Color::Black);
        assert!(t.segments()[0].modifiers.has(Modifier::ITALIC));
    }

    #[test]
    fn test_render_with_parse_full_flow() {
        let t = parse_tags("{red}hello{/} {green}world{/}");
        let rendered = t.render(true, true);
        assert!(rendered.starts_with("\x1b[0;31;49mhello"));
        assert!(rendered.contains("\x1b[0;32;49mworld"));
        assert!(rendered.ends_with("\x1b[0m"));
        assert_eq!(t.plain(), "hello world");
    }
}
