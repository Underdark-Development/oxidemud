use crate::app::App;
use crate::theme;
use ratatui::{
    layout::{Constraint, Layout},
    style::Style,
    Frame,
};

pub fn render(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    let layout = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
    ]);
    let [top_area, sep_area, main_area, status_area] = layout.areas(area);

    // --- Top bar (menu bar) ---
    let screen_name = app.active_screen().name().to_string();
    app.menu_bar
        .render_top_bar(frame.buffer_mut(), top_area, &screen_name);

    // --- Separator ---
    let buf = frame.buffer_mut();
    for x in sep_area.x..sep_area.x + sep_area.width {
        if let Some(cell) = buf.cell_mut((x, sep_area.y)) {
            cell.set_char('─');
            cell.set_fg(theme::FG_MUTED);
            cell.set_bg(theme::PANEL);
        }
    }

    // --- Main area ---
    for y in main_area.y..main_area.y + main_area.height {
        for x in main_area.x..main_area.x + main_area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(theme::BG);
            }
        }
    }

    let content_area = main_area;

    // When an app-level overlay (palette, dialog, menu dropdown) is open, do
    // not propagate hover state so highlights never bleed through to the
    // underlying screen.
    let overlay_active = app.command_palette_open
        || app.quit_dialog.is_some()
        || app.notification_dialog.is_some()
        || app.menu_bar.open_menu.is_some();
    let mouse_pos = if overlay_active { None } else { app.mouse_pos };
    app.active_screen_mut().set_sidebar_focused(false);
    app.active_screen_mut().render(content_area, buf, mouse_pos);

    // --- Command Palette Overlay ---
    if app.command_palette_open {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_style(cell.style().add_modifier(ratatui::style::Modifier::DIM));
                    if cell.fg == theme::FG {
                        cell.set_fg(theme::FG_FAINT);
                    }
                }
            }
        }
        let mouse_pos = app.mouse_pos;
        app.command_palette.render(area, buf, mouse_pos);
    }

    // --- Quit Dialog Overlay ---
    if let Some(ref mut dialog) = app.quit_dialog {
        dialog.render(area, buf, app.mouse_pos);
    }

    // --- Notification History Dialog Overlay ---
    if let Some(ref mut dialog) = app.notification_dialog {
        dialog.render(area, buf, app.mouse_pos);
    }

    // --- Menu dropdown overlays (render last, on top of everything) ---
    app.menu_bar.render_dropdowns(buf, area);

    // --- Status bar ---
    let status_msg = app
        .status_message
        .as_ref()
        .filter(|(_, ts)| ts.elapsed() < std::time::Duration::from_secs(5))
        .map(|(msg, _)| msg.as_str());

    for y in status_area.y..status_area.y + status_area.height {
        for x in status_area.x..status_area.x + status_area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(theme::PANEL);
            }
        }
    }

    // Status line 0: Document metrics (left) and Mode badge with connection info (right-aligned)
    let (mode_badge, badge_fg, badge_bg) = match app.mode {
        crate::app::Mode::Offline => (" offline ".to_string(), theme::BG, theme::FG_MUTED),
        crate::app::Mode::Online => {
            let status = app.connection_status();
            let target = format!("{}:{}", app.connection_host, app.connection_port);
            match status {
                crate::network::ConnectionStatus::Connected => {
                    let ping = app.ping_ms();
                    (
                        format!(" online ● {target} ({ping}ms) "),
                        theme::BG,
                        theme::POSITIVE,
                    )
                }
                crate::network::ConnectionStatus::Connecting => (
                    format!(" connecting ◐ {target} "),
                    theme::BG,
                    theme::WARNING,
                ),
                crate::network::ConnectionStatus::Disconnected => {
                    let reason = app
                        .network_client
                        .as_ref()
                        .and_then(|c| c.drop_reason())
                        .map(|r| format!(" ({r})"))
                        .unwrap_or_default();
                    (
                        format!(" reconnecting ○ {target}{reason} "),
                        theme::FG,
                        theme::DANGER,
                    )
                }
            }
        }
    };
    let badge_x = (status_area.x + status_area.width).saturating_sub(mode_badge.len() as u16 + 1);

    // Render right-aligned mode badge
    buf.set_string(
        badge_x,
        status_area.y,
        &mode_badge,
        Style::default()
            .fg(badge_fg)
            .bg(badge_bg)
            .add_modifier(ratatui::style::Modifier::BOLD),
    );

    // Left-aligned metrics: unsaved changes, syntax errors, validation errors
    let unsaved = app.active_screen().unsaved_count();
    let syntax_errs = app.active_screen().syntax_error_count();
    let val_errs = app.active_screen().validation_error_count();

    let mut parts = Vec::new();
    if unsaved > 0 {
        let plural = if unsaved == 1 { "change" } else { "changes" };
        parts.push(format!("{unsaved} unsaved {plural}"));
    }
    if syntax_errs > 0 {
        let plural = if syntax_errs == 1 { "error" } else { "errors" };
        parts.push(format!("{syntax_errs} syntax {plural}"));
    }
    if val_errs > 0 {
        let plural = if val_errs == 1 { "error" } else { "errors" };
        parts.push(format!("{val_errs} validation {plural}"));
    }

    if !parts.is_empty() {
        let left_text = format!(" {}", parts.join(" | "));
        if status_area.x + (left_text.len() as u16) < badge_x {
            buf.set_string(
                status_area.x,
                status_area.y,
                &left_text,
                Style::default().fg(theme::FG).bg(theme::PANEL),
            );
        }
    }

    // Status line 1: reserved for messages (status updates, error alerts)
    if let Some(msg) = status_msg {
        let fg = if msg.starts_with('✓') {
            theme::POSITIVE
        } else if msg.starts_with("⚠️")
            || msg.contains("ERROR")
            || msg.contains("failed")
            || msg.contains("Error")
        {
            theme::DANGER
        } else {
            theme::WARNING
        };
        buf.set_string(
            status_area.x,
            status_area.y + 1,
            format!(" {msg}"),
            Style::default().fg(fg).bg(theme::PANEL),
        );
    }
}
