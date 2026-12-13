use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::{
    backend::TestBackend,
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    style::{Color, Modifier},
    Terminal,
};

use spade::app::{App, Mode};
use spade::config::Config;
use spade::config_file::SpadeConfig;
use spade::network::{
    ConnectionStatus, ContentEntityCounts, LiveEntityCounts, OnlinePlayerInfo, SpadeNetworkClient,
    SpadeTelemetry,
};
use spade::screens::live_dashboard::LiveDashboardScreen;
use spade::screens::ScreenId;

const COLS: u16 = 148;
const ROWS: u16 = 40;
const CELL_W: f64 = 8.1;
const CELL_H: f64 = 17.0;
const PAD_X: f64 = 12.0;
const PAD_Y: f64 = 12.0;
const ASCENT: f64 = 13.0;
const DEFAULT_BG: &str = "#0c0e12";
const DEFAULT_FG: &str = "#f1f5f9";

fn parse_out_dir() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--out" {
            if let Some(dir) = args.next() {
                return PathBuf::from(dir);
            }
        } else if let Some(dir) = arg.strip_prefix("--out=") {
            return PathBuf::from(dir);
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oxidemud-website/public/images/spade")
}

fn color_to_hex(color: Color, is_bg: bool) -> &'static str {
    match color {
        Color::Reset => {
            if is_bg {
                DEFAULT_BG
            } else {
                DEFAULT_FG
            }
        }
        Color::Black => {
            if is_bg {
                "#0c0e12"
            } else {
                "#1e2633"
            }
        }
        Color::Red => "#f87171",
        Color::Green => "#4ade80",
        Color::Yellow => "#facc15",
        Color::Blue => "#60a5fa",
        Color::Magenta => "#c084fc",
        Color::Cyan => "#22d3ee",
        Color::Gray => "#94a3b8",
        Color::DarkGray => "#64748b",
        Color::LightRed => "#fca5a5",
        Color::LightGreen => "#86efac",
        Color::LightYellow => "#fde047",
        Color::LightBlue => "#93c5fd",
        Color::LightMagenta => "#d8b4fe",
        Color::LightCyan => "#67e8f9",
        Color::White => "#f1f5f9",
        _ => "",
    }
}

fn resolve_color(color: Color, is_bg: bool) -> String {
    let fixed = color_to_hex(color, is_bg);
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(n) => indexed_to_hex(n),
        _ => {
            if is_bg {
                DEFAULT_BG.to_string()
            } else {
                DEFAULT_FG.to_string()
            }
        }
    }
}

fn indexed_to_hex(n: u8) -> String {
    const ANSI_16: [&str; 16] = [
        "#0c0e12", "#ef4444", "#4ade80", "#facc15", "#60a5fa", "#c084fc", "#22d3ee", "#cbd5e1",
        "#475569", "#f87171", "#86efac", "#fde047", "#93c5fd", "#d8b4fe", "#67e8f9", "#f8fafc",
    ];
    if (n as usize) < 16 {
        return ANSI_16[n as usize].to_string();
    }
    if n < 232 {
        let idx = n - 16;
        let r = idx / 36;
        let g = (idx % 36) / 6;
        let b = idx % 6;
        let steps: [u8; 6] = [0, 95, 135, 175, 215, 255];
        return format!(
            "#{:02x}{:02x}{:02x}",
            steps[r as usize], steps[g as usize], steps[b as usize]
        );
    }
    let v = 8 + 10 * (n - 232);
    format!("#{v:02x}{v:02x}{v:02x}")
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone, PartialEq, Eq)]
struct TextStyleKey {
    fg: String,
    bold: bool,
    italic: bool,
    dim: bool,
    underlined: bool,
}

fn buffer_to_svg(buf: &Buffer, title: &str) -> String {
    let width = buf.area.width as usize;
    let height = buf.area.height as usize;
    let svg_w = (width as f64) * CELL_W + PAD_X * 2.0;
    let svg_h = (height as f64) * CELL_H + PAD_Y * 2.0;

    let mut out = String::with_capacity(64 * 1024);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{svg_w:.1}" height="{svg_h:.1}" viewBox="0 0 {svg_w:.1} {svg_h:.1}" role="img" aria-label="{title}" shape-rendering="crispEdges">"#,
        title = escape_xml(title)
    );
    out.push_str(
        r#"  <style>
    text {
      font-family: "JetBrains Mono", "Fira Code", Menlo, Consolas, ui-monospace, monospace;
      font-size: 13.5px;
      font-variant-ligatures: none;
    }
  </style>
"#,
    );
    let _ = writeln!(
        out,
        r#"  <rect x="0" y="0" width="{svg_w:.1}" height="{svg_h:.1}" rx="6" fill="{DEFAULT_BG}" />"#,
    );

    // Pass 1: Background rectangles merged across contiguous horizontal cells.
    out.push_str("  <g>\n");
    for y in 0..height {
        let mut x = 0;
        while x < width {
            let cell = &buf[(x as u16, y as u16)];
            let reversed = cell.modifier.contains(Modifier::REVERSED);
            let bg_raw = if reversed { cell.fg } else { cell.bg };
            let bg = resolve_color(bg_raw, !reversed);
            if bg == DEFAULT_BG {
                x += 1;
                continue;
            }
            let start_x = x;
            x += 1;
            while x < width {
                let next = &buf[(x as u16, y as u16)];
                let next_rev = next.modifier.contains(Modifier::REVERSED);
                let next_bg = resolve_color(if next_rev { next.fg } else { next.bg }, !next_rev);
                if next_bg == bg {
                    x += 1;
                } else {
                    break;
                }
            }
            let rx = PAD_X + (start_x as f64) * CELL_W;
            let ry = PAD_Y + (y as f64) * CELL_H;
            let rw = ((x - start_x) as f64) * CELL_W + 0.35;
            let rh = CELL_H + 0.35;
            let _ = writeln!(
                out,
                r#"    <rect x="{rx:.2}" y="{ry:.2}" width="{rw:.2}" height="{rh:.2}" fill="{bg}" />"#
            );
        }
    }
    out.push_str("  </g>\n");

    // Pass 2: Text runs merged across contiguous cells with matching style.
    out.push_str("  <g>\n");
    for y in 0..height {
        let baseline_y = PAD_Y + (y as f64) * CELL_H + ASCENT;
        let mut x = 0;
        while x < width {
            let cell = &buf[(x as u16, y as u16)];
            let sym = cell.symbol();
            // Skip trailing continuation cells of wide characters or empty spaces.
            if sym.is_empty() || sym == " " {
                x += 1;
                continue;
            }
            let reversed = cell.modifier.contains(Modifier::REVERSED);
            let fg_raw = if reversed { cell.bg } else { cell.fg };
            let key = TextStyleKey {
                fg: resolve_color(fg_raw, reversed),
                bold: cell.modifier.contains(Modifier::BOLD),
                italic: cell.modifier.contains(Modifier::ITALIC),
                dim: cell.modifier.contains(Modifier::DIM),
                underlined: cell.modifier.contains(Modifier::UNDERLINED),
            };
            let start_x = x;
            let mut text = String::from(sym);
            x += 1;
            while x < width {
                let next = &buf[(x as u16, y as u16)];
                let next_sym = next.symbol();
                if next_sym.is_empty() {
                    // Wide-char continuation cell; advance without breaking run.
                    x += 1;
                    continue;
                }
                let next_rev = next.modifier.contains(Modifier::REVERSED);
                let next_fg = resolve_color(if next_rev { next.bg } else { next.fg }, next_rev);
                let next_key = TextStyleKey {
                    fg: next_fg,
                    bold: next.modifier.contains(Modifier::BOLD),
                    italic: next.modifier.contains(Modifier::ITALIC),
                    dim: next.modifier.contains(Modifier::DIM),
                    underlined: next.modifier.contains(Modifier::UNDERLINED),
                };
                if next_key == key {
                    text.push_str(next_sym);
                    x += 1;
                } else {
                    break;
                }
            }

            let trimmed = text.trim_end_matches(' ');
            if trimmed.is_empty() {
                continue;
            }
            let trimmed_cols = unicode_width::UnicodeWidthStr::width(trimmed);

            let tx = PAD_X + (start_x as f64) * CELL_W;
            let mut attrs = format!(r#"x="{tx:.2}" y="{baseline_y:.2}" fill="{}""#, key.fg);
            if trimmed_cols > 1 {
                let run_w = (trimmed_cols as f64) * CELL_W;
                let _ = write!(attrs, r#" textLength="{run_w:.2}" lengthAdjust="spacing""#);
            }
            if key.bold {
                attrs.push_str(r#" font-weight="bold""#);
            }
            if key.italic {
                attrs.push_str(r#" font-style="italic""#);
            }
            if key.dim {
                attrs.push_str(r#" opacity="0.6""#);
            }
            if key.underlined {
                attrs.push_str(r#" text-decoration="underline""#);
            }
            let _ = writeln!(
                out,
                r#"    <text {attrs} xml:space="preserve">{}</text>"#,
                escape_xml(trimmed)
            );
        }
    }
    out.push_str("  </g>\n");
    out.push_str("</svg>\n");
    out
}

fn content_dir() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../content")
        .to_string_lossy()
        .into_owned()
}

fn build_offline_app(screen_arg: Option<&str>) -> App {
    let mut args = vec!["spade".to_string()];
    if let Some(s) = screen_arg {
        args.push("--screen".to_string());
        args.push(s.to_string());
    }
    let cli = Config::parse_from_args(args);
    let mut file_config = SpadeConfig::default();
    file_config.content_path = content_dir();
    App::new(cli, file_config)
}

fn render_to_svg(app: &mut App, title: &str) -> String {
    let backend = TestBackend::new(COLS, ROWS);
    let mut terminal = Terminal::new(backend).expect("create TestBackend terminal");
    terminal
        .draw(|frame| spade::ui::render(app, frame))
        .expect("draw spade frame");
    buffer_to_svg(terminal.backend().buffer(), title)
}

fn capture_entities_editor(out_dir: &Path) {
    let mut app = build_offline_app(Some("entities"));
    // Expand and select a representative room in the World Tree, then inspect it.
    app.active_screen_mut()
        .inspect_entity("rooms", "town_square");
    // Move tree cursor down to highlight a node cleanly while keeping detail open.
    for _ in 0..4 {
        app.active_screen_mut()
            .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let svg = render_to_svg(&mut app, "Spade F1 Entities Editor");
    fs::write(out_dir.join("entities-editor.svg"), svg).expect("write entities-editor.svg");
}

fn capture_live_dashboard(out_dir: &Path) {
    let mut app = build_offline_app(Some("dash"));
    app.mode = Mode::Online;
    app.connection_host = "localhost".to_string();
    app.connection_port = 4000;
    app.network_client = Some(SpadeNetworkClient::mock_connected(18));

    let content_counts = ContentEntityCounts {
        areas: app.registry.areas.len(),
        rooms: app.registry.areas.values().map(|a| a.rooms.len()).sum(),
        mobs: app.registry.mobs.len(),
        items: app.registry.items.len(),
        shops: app.registry.shops.len(),
        quests: app.registry.quests.len(),
        factions: app.registry.factions.len(),
        races: app.registry.races.len(),
        classes: app.registry.classes.len(),
        deities: app.registry.deities.len(),
        skills: app.registry.skills.len(),
        stances: app.registry.stances.len(),
        passives: app.registry.passives.len(),
        sets: app.registry.sets.len(),
        affixes: app.registry.affixes.len(),
        recipes: app.registry.recipes.len(),
        socials: app.registry.socials.len(),
    };

    let sample_logs = vec![
        "19:41:08 INFO [NETWORK] Player 'Kaelen' authenticated via Telnet (198.51.100.42)"
            .to_string(),
        "19:41:14 INFO [GAME] Area 'starting_vale' reset complete (11 rooms, 18 spawns)"
            .to_string(),
        "19:41:29 INFO [COMBAT] Lyra engaged Goblin Raider in Forest Crossing".to_string(),
        "19:41:43 INFO [RPC] spade@studio: content.snapshot served (rev 48, 2.1ms)".to_string(),
        "19:41:56 WARN [NETWORK] Slow Telnet write buffer for 'Vexis' (48ms)".to_string(),
        "19:42:05 INFO [PERSIST] DirtyFlushSystem flushed 6 entities to SQLite WAL (0.8ms)"
            .to_string(),
        "19:42:18 INFO [GAME] Thorne completed quest 'clear_the_watchtower'".to_string(),
        "19:42:31 INFO [RPC] imm.stat inspected 'Elena' by 'Aldric'".to_string(),
    ];

    let players = vec![
        OnlinePlayerInfo {
            name: "Aldric".into(),
            level: 50,
            class: "Mage".into(),
            race: "High Elf".into(),
            room: "vale:square".into(),
            idle_secs: 2,
            protocol: "Telnet".into(),
            hp_current: 420,
            hp_max: 420,
            is_ghost: false,
            access_level: "Admin".into(),
        },
        OnlinePlayerInfo {
            name: "Elena".into(),
            level: 45,
            class: "Paladin".into(),
            race: "Human".into(),
            room: "ironhold:sanctum".into(),
            idle_secs: 18,
            protocol: "Telnet".into(),
            hp_current: 380,
            hp_max: 410,
            is_ghost: false,
            access_level: "Immortal".into(),
        },
        OnlinePlayerInfo {
            name: "Kaelen".into(),
            level: 38,
            class: "Ranger".into(),
            race: "Wood Elf".into(),
            room: "ashpeak:tower".into(),
            idle_secs: 45,
            protocol: "Telnet".into(),
            hp_current: 265,
            hp_max: 290,
            is_ghost: false,
            access_level: "Builder".into(),
        },
        OnlinePlayerInfo {
            name: "Lyra".into(),
            level: 14,
            class: "Rogue".into(),
            race: "Halfling".into(),
            room: "moonwood:glade".into(),
            idle_secs: 1,
            protocol: "Telnet".into(),
            hp_current: 64,
            hp_max: 165,
            is_ghost: false,
            access_level: "Player".into(),
        },
        OnlinePlayerInfo {
            name: "Thorne".into(),
            level: 19,
            class: "Warrior".into(),
            race: "Dwarf".into(),
            room: "sewers:cistern".into(),
            idle_secs: 0,
            protocol: "Telnet".into(),
            hp_current: 240,
            hp_max: 260,
            is_ghost: false,
            access_level: "Player".into(),
        },
        OnlinePlayerInfo {
            name: "Vexis".into(),
            level: 9,
            class: "Warlock".into(),
            race: "Tiefling".into(),
            room: "darkmire:crypt".into(),
            idle_secs: 135,
            protocol: "Telnet".into(),
            hp_current: -2,
            hp_max: 110,
            is_ghost: false,
            access_level: "Player".into(),
        },
    ];

    let telemetry = SpadeTelemetry {
        status: "online".into(),
        uptime_secs: 412_380,
        engine_version: env!("CARGO_PKG_VERSION").into(),
        memory_used_bytes: 46 * 1024 * 1024,
        peak_memory_bytes: 61 * 1024 * 1024,
        total_memory_bytes: 2 * 1024 * 1024 * 1024,
        cpu_usage_pct: 3.4,
        peak_cpu_pct: 11.8,
        db_size_bytes: 18 * 1024 * 1024,
        wal_size_bytes: 512 * 1024,
        last_backup_age_secs: Some(1420),
        dirty_entities: 4,
        pulse_drift_ms: 2.4,
        pulse_drift_peak_ms: 14.8,
        realm_name: "Aethelgard".into(),
        realm_version: "0.14.0".into(),
        max_clients: 200,
        peak_players: 42,
        total_accounts: 318,
        total_characters: 512,
        commands_per_min: 146,
        logins_since_boot: 89,
        live: LiveEntityCounts {
            rooms: content_counts.rooms,
            mobs: 48,
            items: 194,
            in_combat: 3,
            corpses: 2,
            groups: 4,
            total_entities: 312,
        },
        content: content_counts,
        game_time: "Day 14 of Frostfall, 19:42 (Dusk)".into(),
        players,
        logs: sample_logs.clone(),
    };

    let dash_screen = &mut app.screens[ScreenId::LiveDashboard.as_index()];
    if let Some(dash) = dash_screen
        .as_any_mut()
        .downcast_mut::<LiveDashboardScreen>()
    {
        dash.status = ConnectionStatus::Connected;
        dash.ping_ms = 18;
        dash.connect_input = "localhost:4000".into();
        dash.drift_history = vec![
            1, 2, 2, 3, 2, 1, 2, 4, 3, 2, 2, 1, 2, 5, 8, 4, 3, 2, 2, 1, 2, 3, 2, 2, 6, 11, 15, 7,
            3, 2, 2, 1, 2, 2, 3, 4, 2, 2, 1, 2, 3, 5, 3, 2, 2, 1, 2, 3, 2, 4, 7, 4, 2, 2, 1, 2, 3,
            2, 2, 2, 1, 2, 3, 2, 4, 3, 2, 2, 1, 2, 3, 2, 2, 3, 2, 1, 2, 3, 2, 2,
        ];
        dash.telemetry = Some(telemetry);
        dash.logs = VecDeque::from(sample_logs);
    }

    let svg = render_to_svg(&mut app, "Spade F5 Live Dashboard");
    fs::write(out_dir.join("live-dashboard.svg"), svg).expect("write live-dashboard.svg");
}

fn capture_command_palette(out_dir: &Path) {
    let mut app = build_offline_app(Some("entities"));
    app.active_screen_mut()
        .inspect_entity("mobs", "goblin_raider");
    app.command_palette_open = true;
    app.command_palette.reset();
    // Pre-select the 2nd command so the highlight row and shortcut column stand out clearly.
    app.command_palette.selected_index = 1;

    let svg = render_to_svg(&mut app, "Spade Ctrl+P Command Palette");
    fs::write(out_dir.join("command-palette.svg"), svg).expect("write command-palette.svg");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let out_dir = parse_out_dir();
    fs::create_dir_all(&out_dir).expect("create output directory");

    capture_entities_editor(&out_dir);
    capture_live_dashboard(&out_dir);
    capture_command_palette(&out_dir);

    println!("Generated Spade SVG captures in {}", out_dir.display());
}
