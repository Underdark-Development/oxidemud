use super::dialogs::{CONNECT_BUTTONS, KICK_BUTTONS, render_dialog_buttons};
use super::*;
use crate::network::{ContentEntityCounts, LiveEntityCounts, OnlinePlayerInfo};
use crate::theme;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

fn make_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn test_dialog_button_row_preserves_right_border() {
    let w = 66u16;
    let h = 2u16;
    let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
    for y in 0..h {
        if let Some(cell) = buf.cell_mut((w - 1, y)) {
            cell.set_symbol("│");
        }
    }
    render_dialog_buttons(
        &mut buf,
        Rect::new(0, 0, w, h),
        1,
        &[
            ("Connect (Enter)", crate::theme::ButtonVariant::Default),
            ("Cancel (Esc)", crate::theme::ButtonVariant::Neutral),
        ],
        0,
        None,
    );
    assert_eq!(buf[(w - 1, 1)].symbol(), "│");
    assert_eq!(buf[(w - 2, 1)].symbol(), " ");
}

#[test]
fn test_buttons_conform_to_design_guide() {
    // Verify 2-space gap and 1-space padding per side in dialog buttons
    let dialog_area = Rect::new(0, 0, 80, 5);
    let rects = dialog_button_rects(dialog_area, 3, &CONNECT_BUTTONS);
    assert_eq!(rects.len(), 2);
    // Connect (Enter) is 15 chars + 2 padding = 17 width
    assert_eq!(rects[0].width, 17);
    // Cancel (Esc) is 12 chars + 2 padding = 14 width
    assert_eq!(rects[1].width, 14);
    // Exactly 2-space gap between buttons
    assert_eq!(rects[1].x - (rects[0].x + rects[0].width), 2);

    // Verify rendered buffer has NO bracket characters for buttons
    let mut buf = Buffer::empty(dialog_area);
    render_dialog_buttons(&mut buf, dialog_area, 3, &CONNECT_BUTTONS, 0, None);
    for x in dialog_area.x..dialog_area.x + dialog_area.width {
        let ch = buf[(x, 3)].symbol();
        assert_ne!(ch, "[", "Found bracket '[' in button row at x={x}");
        assert_ne!(ch, "]", "Found bracket ']' in button row at x={x}");
    }

    // Test hover state activation:
    // 1. Hovering Connect button (Default variant) activates PRIMARY bg
    let mut buf_hover0 = Buffer::empty(dialog_area);
    render_dialog_buttons(
        &mut buf_hover0,
        dialog_area,
        3,
        &CONNECT_BUTTONS,
        0,
        Some((rects[0].x, 3)),
    );
    let cell0 = &buf_hover0[(rects[0].x + 1, 3)];
    assert_eq!(cell0.style().bg, Some(theme::PRIMARY));

    // 2. Hovering Cancel button (Neutral variant) activates FG_MUTED bg
    let mut buf_hover1 = Buffer::empty(dialog_area);
    render_dialog_buttons(
        &mut buf_hover1,
        dialog_area,
        3,
        &CONNECT_BUTTONS,
        0,
        Some((rects[1].x, 3)),
    );
    let cell1 = &buf_hover1[(rects[1].x + 1, 3)];
    assert_eq!(cell1.style().bg, Some(theme::FG_MUTED));
}

#[test]
fn test_gecho_action_emits_rpc_call() {
    let mut screen = LiveDashboardScreen::new();
    screen.status = ConnectionStatus::Connected;

    // Press 'g' to open gecho dialog
    assert!(screen.handle_key(make_key(KeyCode::Char('g'))));
    assert!(screen.gecho_dialog_open);
    assert!(screen.modal_overlay_active());

    // Type "Server rebooting soon"
    for c in "Server rebooting soon".chars() {
        screen.handle_key(make_key(KeyCode::Char(c)));
    }
    assert_eq!(screen.gecho_input, "Server rebooting soon");

    // Press Enter to submit
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.gecho_dialog_open);

    // Verify emitted ScreenAction
    match screen.take_action() {
        ScreenAction::RpcCall {
            method,
            params,
            description,
        } => {
            assert_eq!(method, "imm.gecho");
            assert_eq!(params["message"], "Server rebooting soon");
            assert!(description.contains("Global Echo"));
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_kick_action_emits_rpc_call() {
    let mut screen = LiveDashboardScreen::new();
    let telemetry = SpadeTelemetry {
        status: "connected".into(),
        uptime_secs: 100,
        memory_used_bytes: 1000,
        total_memory_bytes: 2000,
        wal_size_bytes: 0,
        dirty_entities: 0,
        pulse_drift_ms: 0.0,
        live: LiveEntityCounts {
            rooms: 10,
            mobs: 5,
            items: 5,
            ..Default::default()
        },
        game_time: "12:00".into(),
        players: vec![OnlinePlayerInfo {
            name: "Gimli".into(),
            level: 10,
            class: "Warrior".into(),
            race: "Dwarf".into(),
            room: "vale_start".into(),
            idle_secs: 12,
            protocol: "Telnet".into(),
            ..Default::default()
        }],
        logs: vec![],
        ..Default::default()
    };
    screen.update_telemetry(telemetry, ConnectionStatus::Connected, 5);

    // Press 'k' moves selection up in Players pane; 'K' (Shift+K) opens kick dialog
    assert!(screen.handle_key(make_key(KeyCode::Char('k'))));
    assert!(!screen.kick_dialog_open);
    assert!(screen.handle_key(make_key(KeyCode::Char('K'))));
    assert!(screen.kick_dialog_open);
    assert_eq!(screen.kick_target.as_deref(), Some("Gimli"));
    assert!(screen.modal_overlay_active());

    // Press Enter with default safe focus (Cancel) does NOT kick
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.kick_dialog_open);
    assert!(matches!(screen.take_action(), ScreenAction::None));

    // Re-open kick dialog with 'K', type an optional message (including 'y'/'n'), Tab -> Enter
    assert!(screen.handle_key(make_key(KeyCode::Char('K'))));
    assert!(screen.kick_dialog_open);
    for ch in "Bye now".chars() {
        assert!(screen.handle_key(make_key(KeyCode::Char(ch))));
    }
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.kick_dialog_open);

    match screen.take_action() {
        ScreenAction::RpcCall {
            method,
            params,
            description,
        } => {
            assert_eq!(method, "imm.kick");
            assert_eq!(params["player_name"], "Gimli");
            assert_eq!(params["message"], "Bye now");
            assert_eq!(params["confirm"], true);
            assert!(description.contains("Kick Player Gimli"));
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }

    // Re-open kick dialog with blank message -> omits message field
    assert!(screen.handle_key(make_key(KeyCode::Char('K'))));
    assert!(screen.kick_message_input.is_empty());
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.kick");
            assert_eq!(params["player_name"], "Gimli");
            assert!(params.get("message").is_none());
            assert_eq!(params["confirm"], true);
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_shutdown_action_emits_rpc_call() {
    let mut screen = LiveDashboardScreen::new();
    screen.status = ConnectionStatus::Connected;

    // Press 's' to open shutdown dialog
    assert!(screen.handle_key(make_key(KeyCode::Char('s'))));
    assert!(screen.shutdown_dialog_open);
    assert!(screen.modal_overlay_active());

    // Type delay "5"
    screen.handle_key(make_key(KeyCode::Char('5')));
    assert_eq!(screen.shutdown_delay_input, "5");

    // Press Enter with default safe focus (Cancel) cancels without shutting down
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.shutdown_dialog_open);
    assert!(matches!(screen.take_action(), ScreenAction::None));

    // Re-open shutdown dialog, enter delay "5", Tab to Shutdown and press Enter
    assert!(screen.handle_key(make_key(KeyCode::Char('s'))));
    screen.handle_key(make_key(KeyCode::Char('5')));
    screen.handle_key(make_key(KeyCode::Tab));
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.shutdown_dialog_open);

    // Verify emitted ScreenAction
    match screen.take_action() {
        ScreenAction::RpcCall {
            method,
            params,
            description,
        } => {
            assert_eq!(method, "imm.shutdown");
            assert_eq!(params["confirm"], true);
            assert_eq!(params["delay_mins"], 5);
            assert!(description.contains("Server Shutdown"));
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_dashboard_pane_focus_cycling_and_number_shortcuts() {
    let mut screen = LiveDashboardScreen::new();
    assert_eq!(screen.focused_pane, DashboardPane::Players);

    // Tab and BackTab toggle cleanly between Players and Logs (Metrics is non-focusable)
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(screen.focused_pane, DashboardPane::Logs);

    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(screen.focused_pane, DashboardPane::Players);

    assert!(screen.handle_key(make_key(KeyCode::BackTab)));
    assert_eq!(screen.focused_pane, DashboardPane::Logs);

    // Number keys 1 and 2 jump directly to Players and Logs
    assert!(screen.handle_key(make_key(KeyCode::Char('1'))));
    assert_eq!(screen.focused_pane, DashboardPane::Players);

    assert!(screen.handle_key(make_key(KeyCode::Char('2'))));
    assert_eq!(screen.focused_pane, DashboardPane::Logs);
}

#[test]
fn test_connect_dialog_multi_field_navigation_and_reconnect_action() {
    let mut screen = LiveDashboardScreen::new();

    // Press 'c' to open connect dialog
    assert!(screen.handle_key(make_key(KeyCode::Char('c'))));
    assert!(screen.connect_dialog.is_open);
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Host);
    assert!(screen.modal_overlay_active());

    // Clear default host and type "mud.oxide.org"
    screen.connect_dialog.host.clear();
    for c in "mud.oxide.org".chars() {
        screen.handle_key(make_key(KeyCode::Char(c)));
    }
    assert_eq!(screen.connect_dialog.host, "mud.oxide.org");

    // Tab to Port
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Port);
    screen.connect_dialog.port.clear();
    for c in "9000".chars() {
        screen.handle_key(make_key(KeyCode::Char(c)));
    }
    assert_eq!(screen.connect_dialog.port, "9000");

    // Tab to TLS and toggle on
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Tls);
    assert!(!screen.connect_dialog.tls);
    assert!(screen.handle_key(make_key(KeyCode::Char(' '))));
    assert!(screen.connect_dialog.tls);

    // Tab to ApiKey and type secret
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(screen.connect_dialog.active_field, ConnectField::ApiKey);
    for c in "adminkey123".chars() {
        screen.handle_key(make_key(KeyCode::Char(c)));
    }
    assert_eq!(screen.connect_dialog.api_key, "adminkey123");

    // Tab to SaveDefault
    assert!(screen.handle_key(make_key(KeyCode::Tab)));
    assert_eq!(
        screen.connect_dialog.active_field,
        ConnectField::SaveDefault
    );
    assert!(screen.connect_dialog.save_default);

    // Submit form
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.connect_dialog.is_open);

    // Verify emitted ScreenAction::Reconnect
    match screen.take_action() {
        ScreenAction::Reconnect {
            host,
            port,
            tls,
            api_key,
            save_default,
            ..
        } => {
            assert_eq!(host, "mud.oxide.org");
            assert_eq!(port, 9000);
            assert!(tls);
            assert_eq!(api_key.as_deref(), Some("adminkey123"));
            assert!(save_default);
        }
        other => panic!("Expected Reconnect action, got {other:?}"),
    }
}

#[test]
fn test_connect_dialog_url_auto_parse_on_reconnect() {
    let mut screen = LiveDashboardScreen::new();
    screen.open_connect_dialog("localhost", 4000, false, None);
    assert!(screen.connect_dialog.is_open);

    // Type full URL into host field
    screen.connect_dialog.host = "wss://game.domain.com:8443/ws/spade".into();

    // Submit
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.connect_dialog.is_open);

    // Verify auto-parsed parameters
    match screen.take_action() {
        ScreenAction::Reconnect {
            host,
            port,
            tls,
            url,
            ..
        } => {
            assert_eq!(host, "game.domain.com");
            assert_eq!(port, 8443);
            assert!(tls);
            assert_eq!(url.as_deref(), Some("wss://game.domain.com:8443/ws/spade"));
        }
        other => panic!("Expected Reconnect action, got {other:?}"),
    }
}

#[test]
fn test_ctrl_c_does_not_open_connect_dialog_but_bare_c_still_does() {
    let mut screen = LiveDashboardScreen::new();
    screen.status = ConnectionStatus::Disconnected;

    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(!screen.handle_key(ctrl_c));
    assert!(
        !screen.connect_dialog.is_open,
        "Ctrl+C must not open the connect dialog"
    );
    assert!(!screen.modal_overlay_active());

    let bare_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
    assert!(screen.handle_key(bare_c));
    assert!(
        screen.connect_dialog.is_open,
        "bare 'c' must still open the connect dialog"
    );
}

#[test]
fn test_mouse_interaction_with_connect_dialog() {
    let mut screen = LiveDashboardScreen::new();
    screen.open_connect_dialog("127.0.0.1", 8080, false, Some("key123"));
    assert!(screen.connect_dialog.is_open);

    let area = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    assert!(screen.connect_dialog_rect.width > 0);

    let dialog = screen.connect_dialog_rect;

    // 1. Click on Port row (inner_y + 3)
    let click_port = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: dialog.x + 10,
        row: dialog.y + 4,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_port, area);
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Port);

    // 2. Click on TLS row (inner_y + 5) -> toggles TLS
    assert!(!screen.connect_dialog.tls);
    let click_tls = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: dialog.x + 10,
        row: dialog.y + 6,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_tls, area);
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Tls);
    assert!(screen.connect_dialog.tls);

    // 3. Click the right-aligned Connect chip (row: dialog.y + 13)
    let btn_row = dialog.y + 13;
    let connect_btn = dialog_button_rects(dialog, btn_row, &CONNECT_BUTTONS)[0];
    let cancel_btn = dialog_button_rects(dialog, btn_row, &CONNECT_BUTTONS)[1];
    let click_connect_btn = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: connect_btn.x + 3,
        row: btn_row,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_connect_btn, area);
    assert!(!screen.connect_dialog.is_open);

    match screen.take_action() {
        ScreenAction::Reconnect {
            host,
            port,
            tls,
            api_key,
            ..
        } => {
            assert_eq!(host, "127.0.0.1");
            assert_eq!(port, 8080);
            assert!(tls);
            assert_eq!(api_key.as_deref(), Some("key123"));
        }
        other => panic!("Expected Reconnect action from button click, got {other:?}"),
    }

    // 4. Click at the old centered ghost position is inert
    screen.open_connect_dialog("127.0.0.1", 8080, false, None);
    assert!(screen.connect_dialog.is_open);
    let click_ghost = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: dialog.x + 20,
        row: btn_row,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_ghost, area);
    assert!(screen.connect_dialog.is_open);
    assert!(matches!(screen.take_action(), ScreenAction::None));

    // 5. Click the Cancel chip closes without submitting
    let click_cancel_btn = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: cancel_btn.x + 2,
        row: btn_row,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_cancel_btn, area);
    assert!(!screen.connect_dialog.is_open);
    assert!(matches!(screen.take_action(), ScreenAction::None));

    // 6. Click outside dialog dismisses
    screen.open_connect_dialog("127.0.0.1", 8080, false, None);
    assert!(screen.connect_dialog.is_open);
    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_outside, area);
    assert!(!screen.connect_dialog.is_open);
}

#[test]
fn test_mouse_chips_on_kick_dialog() {
    let mut screen = LiveDashboardScreen::new();
    screen.kick_target = Some("Player1".into());
    screen.kick_dialog_open = true;

    let area = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    assert!(screen.kick_dialog_rect.width > 0);

    let dialog = screen.kick_dialog_rect;
    let btn_row = dialog.y + 1 + dialog.height.saturating_sub(2) - 1;
    let rects = dialog_button_rects(dialog, btn_row, &KICK_BUTTONS);
    let click_at = |x: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: btn_row,
        modifiers: KeyModifiers::NONE,
    };

    screen.handle_mouse(click_at(rects[1].x + 2), area);
    assert!(!screen.kick_dialog_open);
    assert!(matches!(screen.take_action(), ScreenAction::None));

    screen.kick_target = Some("Player1".into());
    screen.kick_dialog_open = true;
    screen.handle_mouse(click_at(rects[0].x + 3), area);
    assert!(!screen.kick_dialog_open);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.kick");
            assert_eq!(params["player_name"], "Player1");
        }
        other => panic!("Expected RpcCall kick action, got {other:?}"),
    }
}

#[test]
fn test_mouse_interaction_with_dashboard_panes() {
    let mut screen = LiveDashboardScreen::new();
    let telemetry = SpadeTelemetry {
        status: "Running".into(),
        uptime_secs: 100,
        memory_used_bytes: 500,
        total_memory_bytes: 1000,
        wal_size_bytes: 0,
        dirty_entities: 0,
        pulse_drift_ms: 0.0,
        live: LiveEntityCounts {
            rooms: 5,
            mobs: 2,
            items: 3,
            ..Default::default()
        },
        game_time: "10:00".into(),
        players: vec![
            OnlinePlayerInfo {
                name: "Player1".into(),
                level: 1,
                class: "Warrior".into(),
                race: "Human".into(),
                room: "start".into(),
                idle_secs: 0,
                protocol: "Telnet".into(),
                ..Default::default()
            },
            OnlinePlayerInfo {
                name: "Player2".into(),
                level: 2,
                class: "Mage".into(),
                race: "Elf".into(),
                room: "tower".into(),
                idle_secs: 5,
                protocol: "WebSocket".into(),
                ..Default::default()
            },
        ],
        logs: vec![],
        ..Default::default()
    };
    screen.update_telemetry(telemetry, ConnectionStatus::Connected, 10);

    let area = Rect {
        x: 0,
        y: 0,
        width: 120,
        height: 30,
    };
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);

    // Click on Logs pane
    let logs_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: screen.logs_rect.x + 2,
        row: screen.logs_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(logs_click, area);
    assert_eq!(screen.focused_pane, DashboardPane::Logs);

    // Click on Players pane row 1 (Player2) opens contextual action menu
    let player2_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: screen.players_rect.x + 5,
        row: screen.players_rect.y + 4,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(player2_click, area);
    assert_eq!(screen.focused_pane, DashboardPane::Players);
    assert_eq!(screen.table_state.selected(), Some(1));
    assert!(screen.context_menu.is_some());

    // Dismiss the popup menu before clicking Metrics pane
    screen.handle_key(make_key(KeyCode::Esc));
    assert!(screen.context_menu.is_none());

    // Clicking System Health does NOT steal focus from Players
    let metrics_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: screen.metrics_rect.x + 2,
        row: screen.metrics_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(metrics_click, area);
    assert_eq!(screen.focused_pane, DashboardPane::Players);

    // Click on Header opens connect dialog
    let header_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: screen.header_rect.x + 5,
        row: screen.header_rect.y + 1,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(header_click, area);
    assert!(screen.connect_dialog.is_open);
}

#[test]
fn test_word_boundary_functions() {
    let s = "mud.oxide.org";
    // End of "mud.oxide.org" (13): word is "org" (indices 10..13)
    assert_eq!(prev_word_boundary(s, 13), 10);
    // At "." (10): punctuation is "." (indices 9..10)
    assert_eq!(prev_word_boundary(s, 10), 9);
    // At "oxide" (9): word is "oxide" (indices 4..9)
    assert_eq!(prev_word_boundary(s, 9), 4);
    // Start: 0
    assert_eq!(prev_word_boundary(s, 0), 0);

    // Forward
    assert_eq!(next_word_boundary(s, 0), 3); // "mud"
    assert_eq!(next_word_boundary(s, 3), 4); // "."
    assert_eq!(next_word_boundary(s, 4), 9); // "oxide"
    assert_eq!(next_word_boundary(s, 10), 13); // "org"
    assert_eq!(next_word_boundary(s, 13), 13);
}

#[test]
fn test_text_field_os_shortcuts() {
    let mut screen = LiveDashboardScreen::new();
    screen.open_connect_dialog("mud.oxide.org", 8080, false, None);
    assert_eq!(screen.connect_dialog.host, "mud.oxide.org");
    assert_eq!(screen.connect_dialog.host_cursor, 13);

    // 1. Option+Backspace (Alt+Backspace) deletes word backward: "org"
    screen.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT));
    assert_eq!(screen.connect_dialog.host, "mud.oxide.");
    assert_eq!(screen.connect_dialog.host_cursor, 10);

    // 2. Ctrl+W deletes word/symbol backward: "."
    screen.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    assert_eq!(screen.connect_dialog.host, "mud.oxide");
    assert_eq!(screen.connect_dialog.host_cursor, 9);

    // 3. Home / Cmd+Left moves to start
    screen.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SUPER));
    assert_eq!(screen.connect_dialog.host_cursor, 0);

    // 4. Option+Right moves word forward
    screen.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
    assert_eq!(screen.connect_dialog.host_cursor, 3); // after "mud"

    // 5. Option+Delete (Alt+Delete) deletes word forward: "."
    screen.handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::ALT));
    assert_eq!(screen.connect_dialog.host, "mudoxide");
    assert_eq!(screen.connect_dialog.host_cursor, 3);

    // 6. Cmd+Delete (Super+Delete) deletes to end of line: deletes "oxide"
    screen.handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::SUPER));
    assert_eq!(screen.connect_dialog.host, "mud");
    assert_eq!(screen.connect_dialog.host_cursor, 3);

    // 7. Cmd+Backspace (Super+Backspace) deletes to start of line: deletes "mud"
    screen.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::SUPER));
    assert_eq!(screen.connect_dialog.host, "");
    assert_eq!(screen.connect_dialog.host_cursor, 0);

    // 8. Type "hello world"
    for c in "hello world".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(screen.connect_dialog.host, "hello world");
    assert_eq!(screen.connect_dialog.host_cursor, 11);

    // 9. Ctrl+U deletes entire line to start
    screen.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(screen.connect_dialog.host, "");
    assert_eq!(screen.connect_dialog.host_cursor, 0);

    // 10. Port field ignores non-digits
    screen.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Port);
    screen.connect_dialog.port.clear();
    screen.connect_dialog.port_cursor = 0;
    for c in "abc890xyz!".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(screen.connect_dialog.port, "890");
}

#[test]
fn test_mouse_click_cursor_placement() {
    let mut screen = LiveDashboardScreen::new();
    screen.open_connect_dialog("example.com", 8080, false, None);

    let area = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);

    let dialog = screen.connect_dialog_rect;
    let inner_x = dialog.x + 2;
    let text_input_x = inner_x + 13 + 1;

    // Click on 4th character of Host ("m" in "example")
    let click_host = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: text_input_x + 4,
        row: dialog.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_host, area);
    assert_eq!(screen.connect_dialog.active_field, ConnectField::Host);
    assert_eq!(screen.connect_dialog.host_cursor, 4);
}

#[test]
fn test_log_stream_severity_filter_tabs() {
    assert_eq!(LogFilterTab::all().len(), 6);
    assert_eq!(LogFilterTab::All.next(), LogFilterTab::Errors);
    assert_eq!(LogFilterTab::All.prev(), LogFilterTab::Game);

    let err_line = "[2026-09-06] [SERVER] ERROR Database connection timed out";
    let warn_line = "[2026-09-06] [SERVER] WARN Memory threshold exceeded";
    let info_line = "[2026-09-06] [SERVER] INFO World tick completed in 2ms";
    let net_line = "[2026-09-06] [NETWORK] New WebSocket client connected from 127.0.0.1";
    let combat_line = "[2026-09-06] [COMBAT] Player attacked Goblin for 15 damage";

    assert!(LogFilterTab::All.matches(err_line));
    assert!(LogFilterTab::All.matches(warn_line));
    assert!(LogFilterTab::All.matches(info_line));
    assert!(LogFilterTab::All.matches(net_line));
    assert!(LogFilterTab::All.matches(combat_line));

    assert!(LogFilterTab::Errors.matches(err_line));
    assert!(!LogFilterTab::Errors.matches(info_line));

    assert!(LogFilterTab::Warnings.matches(warn_line));
    assert!(!LogFilterTab::Warnings.matches(err_line));

    assert!(LogFilterTab::Info.matches(info_line));
    assert!(!LogFilterTab::Info.matches(err_line));

    assert!(LogFilterTab::NetworkRpc.matches(net_line));
    assert!(!LogFilterTab::NetworkRpc.matches(combat_line));

    assert!(LogFilterTab::Game.matches(combat_line));
    assert!(!LogFilterTab::Game.matches(net_line));
}

#[test]
fn test_log_stream_scrollback_and_pause() {
    let mut screen = LiveDashboardScreen::new();
    for i in 0..50 {
        screen.add_log(format!("Log message line {i}"));
    }
    assert_eq!(screen.logs.len(), 50);
    assert_eq!(screen.log_stream.scroll_offset, 0);
    assert!(!screen.log_stream.paused);

    // Scroll up
    screen.scroll_log_up(5);
    assert_eq!(screen.log_stream.scroll_offset, 5);
    assert!(screen.log_stream.paused);

    // Scroll down
    screen.scroll_log_down(2);
    assert_eq!(screen.log_stream.scroll_offset, 3);
    assert!(screen.log_stream.paused);

    // Scroll to bottom
    screen.scroll_log_to_bottom();
    assert_eq!(screen.log_stream.scroll_offset, 0);
    assert!(!screen.log_stream.paused);

    // Scroll to top
    screen.scroll_log_to_top();
    assert_eq!(screen.log_stream.scroll_offset, 50);
    assert!(screen.log_stream.paused);
}

#[test]
fn test_log_filter_matching_and_clear() {
    let mut screen = LiveDashboardScreen::new();
    screen.add_log("alpha error 1".into());
    screen.add_log("beta warning 2".into());
    screen.add_log("gamma error 3".into());
    screen.add_log("delta info 4".into());
    screen.add_log("epsilon error 5".into());

    // Focus logs pane and press '/' to open filter
    screen.focused_pane = DashboardPane::Logs;
    screen.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    assert!(screen.log_stream.filter_text.active);

    // Type "error"
    for c in "error".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(screen.log_stream.filter_text.query, "error");

    // Commit filter with Enter
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!screen.log_stream.filter_text.active);
    assert_eq!(screen.log_stream.filter_text.query, "error");

    // Esc clears the filter query while active
    screen.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!screen.log_stream.filter_text.active);
    assert!(screen.log_stream.filter_text.query.is_empty());
}

#[test]
fn test_log_text_filter_removes_non_matching_lines() {
    let mut screen = LiveDashboardScreen::new();
    screen.add_log("alpha error 1".into());
    screen.add_log("beta warning 2".into());
    screen.add_log("gamma error 3".into());
    screen.add_log("delta info 4".into());
    screen.add_log("epsilon error 5".into());

    let area = Rect {
        x: 0,
        y: 0,
        width: 120,
        height: 30,
    };
    let mut buf = Buffer::empty(area);

    // Without a query, all 5 lines pass the combined filter.
    for l in &screen.logs {
        assert!(screen.log_line_matches_filters(l));
    }

    // Apply a text filter: only lines containing "error" should remain.
    screen.log_stream.filter_text.query = "error".to_string();
    let filtered_count = screen
        .logs
        .iter()
        .filter(|l| screen.log_line_matches_filters(l))
        .count();
    assert_eq!(filtered_count, 3);
    assert!(screen.log_line_matches_filters("alpha error 1"));
    assert!(!screen.log_line_matches_filters("beta warning 2"));
    assert!(screen.log_line_matches_filters("gamma error 3"));
    assert!(!screen.log_line_matches_filters("delta info 4"));
    assert!(screen.log_line_matches_filters("epsilon error 5"));

    // Render produces no panic and the chip reports the filtered count.
    screen.render(area, &mut buf, None);
    let chip_row = screen.log_stream.tab_rects[0].1.y;
    let mut chip_text = String::new();
    for x in 0..area.width {
        if let Some(cell) = buf.cell((x, chip_row)) {
            chip_text.push_str(cell.symbol());
        }
    }
    assert!(chip_text.contains("3 / 5 lines"), "chip text: {chip_text}");
}

#[test]
fn test_format_log_line_highlighting() {
    let line = "[2026-09-06] [NETWORK] ERROR connection failed";
    let formatted = format_log_line(line, "fail");
    // Spans: timestamp, tag, level/body with query match
    assert!(!formatted.spans.is_empty());
    let full_text: String = formatted.spans.iter().map(|s| s.content.as_ref()).collect();
    assert!(full_text.contains("connection failed"));

    // Match span should have bold styling
    let match_span = formatted.spans.iter().find(|s| s.content == "fail");
    assert!(match_span.is_some());
}

#[test]
fn test_log_mouse_scroll_and_tab_clicks() {
    let mut screen = LiveDashboardScreen::new();
    for i in 0..30 {
        screen.add_log(format!("[NETWORK] Client packet {i}"));
    }

    let area = Rect {
        x: 0,
        y: 0,
        width: 120,
        height: 30,
    };
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);

    // Verify tabs were registered in tab_rects
    assert!(!screen.log_stream.tab_rects.is_empty());

    // Click on 2nd tab (Errors)
    let errors_tab_rect = screen.log_stream.tab_rects[1].1;
    let click_errors = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: errors_tab_rect.x + 1,
        row: errors_tab_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_errors, area);
    assert_eq!(screen.log_stream.filter_tab, LogFilterTab::Errors);

    // Click back on 1st tab (All) to have logs to scroll
    let all_tab_rect = screen.log_stream.tab_rects[0].1;
    let click_all = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: all_tab_rect.x + 1,
        row: all_tab_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_all, area);
    assert_eq!(screen.log_stream.filter_tab, LogFilterTab::All);

    // Mouse Wheel Scroll Up over logs_rect
    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: screen.logs_rect.x + 2,
        row: screen.logs_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(scroll_up, area);
    assert_eq!(screen.log_stream.scroll_offset, 3);
    assert!(screen.log_stream.paused);

    // Mouse Wheel Scroll Down
    let scroll_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: screen.logs_rect.x + 2,
        row: screen.logs_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(scroll_down, area);
    assert_eq!(screen.log_stream.scroll_offset, 0);

    // Click on pause chip toggles pause
    screen.log_stream.paused = false;
    screen.log_scroll_paused = false;
    let pause_rect = screen.log_stream.pause_chip_rect;
    if pause_rect.width > 0 {
        let click_pause = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: pause_rect.x + 1,
            row: pause_rect.y,
            modifiers: KeyModifiers::NONE,
        };
        screen.handle_mouse(click_pause, area);
        assert!(screen.log_stream.paused);

        screen.handle_mouse(click_pause, area);
        assert!(!screen.log_stream.paused);
    }
}

#[test]
fn test_log_export_to_file() {
    let mut screen = LiveDashboardScreen::new();
    screen.add_log("Line 1 test export".into());
    screen.add_log("Line 2 test export".into());

    screen.export_logs();
    assert!(screen.log_stream.toast.is_some());
    let toast = screen.log_stream.toast.as_ref().unwrap().0.clone();
    assert!(toast.contains("Exported 2 lines to spade-logs-"));

    // Extract filename and verify file exists, then delete it
    if let Some(pos) = toast.find("spade-logs-") {
        let filename = &toast[pos..];
        assert!(std::path::Path::new(filename).exists());
        let _ = std::fs::remove_file(filename);
    }
}

#[test]
fn test_character_inspector_open_and_close() {
    let mut screen = LiveDashboardScreen::new();
    let player = OnlinePlayerInfo {
        name: "Gandalf".into(),
        level: 50,
        room: "Wizard Tower".into(),
        idle_secs: 12,
        class: "Mage".into(),
        race: "Human".into(),
        protocol: "Telnet".into(),
        ..Default::default()
    };

    // Open inspector
    screen.open_character_inspector(player);
    assert!(screen.character_inspector.is_open);
    assert_eq!(
        screen
            .character_inspector
            .player
            .as_ref()
            .map(|p| p.name.as_str()),
        Some("Gandalf")
    );
    match screen.take_action() {
        ScreenAction::RpcBatch(calls) => {
            assert_eq!(calls.len(), 2);
            match &calls[0] {
                ScreenAction::RpcCall { method, params, .. } => {
                    assert_eq!(method, "imm.stat");
                    assert_eq!(
                        params.get("target_name").and_then(|v| v.as_str()),
                        Some("Gandalf")
                    );
                }
                other => panic!("Expected RpcCall imm.stat, got {:?}", other),
            }
            match &calls[1] {
                ScreenAction::RpcCall { method, params, .. } => {
                    assert_eq!(method, "player.state");
                    assert_eq!(params.get("name").and_then(|v| v.as_str()), Some("Gandalf"));
                }
                other => panic!("Expected RpcCall player.state, got {:?}", other),
            }
        }
        other => panic!(
            "Expected RpcBatch([imm.stat, player.state]), got {:?}",
            other
        ),
    }

    // Close inspector via Esc
    assert!(screen.modal_overlay_active());
    let consumed = screen.handle_key(make_key(KeyCode::Esc));
    assert!(consumed);
    assert!(!screen.character_inspector.is_open);
    assert!(!screen.modal_overlay_active());
}

#[test]
fn test_character_inspector_rpc_response_parsing() {
    let mut screen = LiveDashboardScreen::new();
    let player = OnlinePlayerInfo {
        name: "Conan".into(),
        level: 30,
        room: "Arena".into(),
        idle_secs: 5,
        class: "Warrior".into(),
        race: "Human".into(),
        protocol: "WebSocket".into(),
        ..Default::default()
    };
    screen.open_character_inspector(player);

    let json_val = serde_json::json!({
        "target": "Conan",
        "health": { "current": 250, "max": 300 },
        "mana": { "current": 40, "max": 100 },
        "stamina": { "current": 180, "max": 200 },
        "attributes": {
            "strength": 18,
            "dexterity": 15,
            "constitution": 17,
            "intelligence": 10,
            "wisdom": 12,
            "charisma": 14
        }
    });

    screen.handle_rpc_response("Character Stats for Conan", &json_val);

    assert_eq!(
        screen.character_inspector.health,
        Some(CharacterVitals {
            current: 250,
            max: 300
        })
    );
    assert_eq!(
        screen.character_inspector.mana,
        Some(CharacterVitals {
            current: 40,
            max: 100
        })
    );
    assert_eq!(
        screen.character_inspector.stamina,
        Some(CharacterVitals {
            current: 180,
            max: 200
        })
    );
    assert_eq!(
        screen.character_inspector.attributes,
        Some(CharacterAttributes {
            strength: 18,
            dexterity: 15,
            constitution: 17,
            intelligence: 10,
            wisdom: 12,
            charisma: 14,
        })
    );
}

#[test]
fn test_character_inspector_imm_actions() {
    let mut screen = LiveDashboardScreen::new();
    let player = OnlinePlayerInfo {
        name: "Legolas".into(),
        level: 40,
        room: "Lothlorien".into(),
        idle_secs: 0,
        class: "Ranger".into(),
        race: "Elf".into(),
        protocol: "TLS-WebSocket".into(),
        ..Default::default()
    };
    screen.open_character_inspector(player);
    let _ = screen.take_action();

    // 1. Heal
    let consumed = screen.handle_key(make_key(KeyCode::Char('h')));
    assert!(consumed);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.heal");
            assert_eq!(
                params.get("target_name").and_then(|v| v.as_str()),
                Some("Legolas")
            );
        }
        other => panic!("Expected RpcCall imm.heal, got {:?}", other),
    }

    // 2. Revive
    let consumed = screen.handle_key(make_key(KeyCode::Char('r')));
    assert!(consumed);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.revive");
            assert_eq!(
                params.get("target_name").and_then(|v| v.as_str()),
                Some("Legolas")
            );
        }
        other => panic!("Expected RpcCall imm.revive, got {:?}", other),
    }

    // 3. Advance level dialog
    let consumed = screen.handle_key(make_key(KeyCode::Char('a')));
    assert!(consumed);
    assert!(screen.character_inspector.advance_dialog_open);
    // Type level "45"
    screen.character_inspector.advance_input = "45".into();
    let consumed = screen.handle_key(make_key(KeyCode::Enter));
    assert!(consumed);
    assert!(!screen.character_inspector.advance_dialog_open);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.advance");
            assert_eq!(
                params.get("player_name").and_then(|v| v.as_str()),
                Some("Legolas")
            );
            assert_eq!(
                params.get("target_level").and_then(|v| v.as_u64()),
                Some(45)
            );
        }
        other => panic!("Expected RpcCall imm.advance, got {:?}", other),
    }

    // 4. Force command dialog
    let consumed = screen.handle_key(make_key(KeyCode::Char('m')));
    assert!(consumed);
    assert!(screen.character_inspector.force_cmd_dialog_open);
    screen.character_inspector.force_cmd_input = "dance".into();
    let consumed = screen.handle_key(make_key(KeyCode::Enter));
    assert!(consumed);
    assert!(!screen.character_inspector.force_cmd_dialog_open);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.force_command");
            assert_eq!(
                params.get("player_name").and_then(|v| v.as_str()),
                Some("Legolas")
            );
            assert_eq!(
                params.get("command").and_then(|v| v.as_str()),
                Some("dance")
            );
            assert_eq!(params.get("confirm").and_then(|v| v.as_bool()), Some(true));
        }
        other => panic!("Expected RpcCall imm.force_command, got {:?}", other),
    }
}

#[test]
fn test_character_inspector_mouse_and_render() {
    let mut screen = LiveDashboardScreen::new();
    let player = OnlinePlayerInfo {
        name: "Frodo".into(),
        level: 15,
        room: "Bag End".into(),
        idle_secs: 2,
        class: "Burglar".into(),
        race: "Hobbit".into(),
        protocol: "Telnet".into(),
        ..Default::default()
    };
    screen.open_character_inspector(player);
    let _ = screen.take_action();

    let area = Rect::new(0, 0, 100, 40);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);

    // Verify drawer rendered
    assert!(screen.character_inspector.drawer_rect.width > 0);
    assert!(!screen.character_inspector.button_rects.is_empty());

    let btn_rect = |name: &str| -> Rect {
        screen
            .character_inspector
            .button_rects
            .iter()
            .find(|(id, _)| *id == name)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("missing {name} button rect"))
    };
    let heal_rect = btn_rect("heal");
    let revive_rect = btn_rect("revive");
    let advance_rect = btn_rect("advance");
    let teleport_rect = btn_rect("teleport");
    let force_rect = btn_rect("force_cmd");
    let kick_rect = btn_rect("kick");
    let close_rect = btn_rect("close");

    // 3x2 aligned grid and non-overlapping footer
    assert_eq!(heal_rect.y, revive_rect.y);
    assert_eq!(revive_rect.y, advance_rect.y);
    assert_eq!(teleport_rect.y, force_rect.y);
    assert_eq!(force_rect.y, kick_rect.y);
    assert!(teleport_rect.y > heal_rect.y);
    assert_eq!(heal_rect.x, teleport_rect.x);
    assert_eq!(revive_rect.x, force_rect.x);
    assert_eq!(advance_rect.x, kick_rect.x);
    assert!(close_rect.y > kick_rect.y + 1);

    // Find "heal" button rect and click it
    let click_heal = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: heal_rect.x,
        row: heal_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_heal, area);
    match screen.take_action() {
        ScreenAction::RpcCall { method, .. } => assert_eq!(method, "imm.heal"),
        other => panic!("Expected RpcCall imm.heal, got {:?}", other),
    }

    // Clicking outside drawer closes it
    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: screen.character_inspector.drawer_rect.x.saturating_sub(5),
        row: screen.character_inspector.drawer_rect.y + 5,
        modifiers: KeyModifiers::NONE,
    };
    screen.handle_mouse(click_outside, area);
    assert!(!screen.character_inspector.is_open);
}

#[test]
fn test_telemetry_header_clock_and_formatting() {
    assert_eq!(render::format_idle_secs(0), "active");
    assert_eq!(render::format_idle_secs(4), "active");
    assert_eq!(render::format_idle_secs(42), "42s");
    assert_eq!(render::format_idle_secs(125), "2m 5s");
    assert_eq!(render::format_idle_secs(3725), "1h 2m");

    assert_eq!(render::format_uptime_secs(15), "15s");
    assert_eq!(render::format_uptime_secs(185), "3m 5s");
    assert_eq!(render::format_uptime_secs(7320), "2h 2m");
    assert_eq!(render::format_uptime_secs(90060), "1d 1h 1m");

    let mut screen = LiveDashboardScreen::new();
    let telemetry = SpadeTelemetry {
        status: "connected".into(),
        uptime_secs: 7320,
        engine_version: "0.14.0".into(),
        memory_used_bytes: 512 * 1024 * 1024,
        peak_memory_bytes: 640 * 1024 * 1024,
        total_memory_bytes: 2 * 1024 * 1024 * 1024,
        cpu_usage_pct: 1.5,
        peak_cpu_pct: 4.2,
        db_size_bytes: 4 * 1024 * 1024,
        wal_size_bytes: 4096,
        last_backup_age_secs: Some(7200),
        dirty_entities: 0,
        pulse_drift_ms: 1.5,
        pulse_drift_peak_ms: 3.8,
        realm_name: "Aethelgard".into(),
        realm_version: "1.2.0".into(),
        max_clients: 128,
        peak_players: 14,
        total_accounts: 48,
        total_characters: 73,
        commands_per_min: 42,
        logins_since_boot: 19,
        live: LiveEntityCounts {
            rooms: 140,
            mobs: 42,
            items: 85,
            in_combat: 2,
            corpses: 1,
            groups: 3,
            total_entities: 310,
        },
        content: ContentEntityCounts {
            areas: 6,
            rooms: 140,
            mobs: 24,
            items: 48,
            shops: 2,
            quests: 1,
            factions: 3,
            races: 6,
            classes: 5,
            deities: 4,
            skills: 32,
            stances: 4,
            passives: 8,
            sets: 2,
            affixes: 12,
            recipes: 0,
            socials: 15,
        },
        game_time: "07:00 (Morning) — 3rd of Spring, Year 2".into(),
        players: vec![],
        logs: vec![],
        ..Default::default()
    };
    screen.update_telemetry(telemetry, ConnectionStatus::Connected, 8);

    let area = Rect::new(0, 0, 140, 36);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let mut flat = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            flat.push_str(buf[(x, y)].symbol());
        }
        flat.push('\n');
    }
    let m = screen.metrics_rect;
    let mut metrics_text = String::new();
    for y in (m.y + 1)..(m.y + m.height.saturating_sub(1)) {
        for x in (m.x + 1)..(m.x + m.width.saturating_sub(1)) {
            metrics_text.push_str(buf[(x, y)].symbol());
        }
        metrics_text.push('\n');
    }
    let metrics_norm = metrics_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    assert!(flat.contains("Online"), "header should show Online status");
    assert!(flat.contains("Aethelgard"), "header should show realm_name");
    assert!(flat.contains("1.2.0"), "header should show realm_version");
    assert!(
        flat.contains("OxideMUD v0.14.0"),
        "header should show engine_version"
    );
    assert!(
        metrics_text.contains("512.0 MB / 2.0 GB · peak 640.0 MB"),
        "memory gauge should show peak usage"
    );
    assert!(
        metrics_text.contains("1.5% · peak 4.2%"),
        "cpu gauge should show current and peak cpu load"
    );
    assert!(
        metrics_text.contains("0 / 128 Active · peak 14"),
        "players gauge should use max_clients and peak players"
    );
    assert!(
        metrics_text.contains("Tick Drift: 1.5ms (peak 3.8ms)"),
        "tick drift should show peak drift"
    );
    assert!(
        metrics_text.contains("07:00 (Morning) — 3rd of Spring, Year 2"),
        "clock row should display full time and date"
    );
    assert!(
        metrics_text.contains("4.0 MB · WAL 4 KB (clean) · Backup 2h 0m ago"),
        "DB row should display db size, WAL state, and backup age"
    );
    assert!(
        metrics_norm.contains("48 Accts · 73 Chars · 42 cmds/min · 19 logins"),
        "Server row should display account, character, cmd rate, and login stats"
    );
    assert!(
        metrics_norm
            .contains("140 Rooms · 42 Mobs · 85 Items · 2 Combat · 1 Corpses · 3 Groups · 310 ECS"),
        "live row should display spawned rooms/mobs/items, combat/corpses/groups, and total ECS"
    );
    assert!(
        metrics_text.contains("6 Areas · 140 Rooms · 24 Mobs · 48 Items"),
        "content row 1 should display areas/rooms/mobs/items"
    );
    assert!(
        metrics_text.contains("2 Shops · 1 Quests · 3 Factions"),
        "content row 2 should display shops/quests/factions"
    );
    assert!(
        metrics_text.contains("6 Races · 5 Classes · 4 Deities"),
        "content row 3 should display races/classes/deities"
    );
    assert!(
        metrics_text.contains("32 Skills · 4 Stances · 8 Passives"),
        "content row 4 should display skills/stances/passives"
    );
    assert!(
        metrics_text.contains("2 Sets · 12 Affixes · 0 Recipes · 15 Socials"),
        "content row 5 should display gear/social counts"
    );
    assert!(
        !flat.contains("Rhai Timers"),
        "placeholder Rhai Timers row should be removed"
    );
    assert!(
        flat.contains("No players currently online"),
        "empty players pane should render empty state message"
    );

    // Tick Drift title row stays default bg while the sparkline bar row uses BG_DARK
    let mut drift_title_y = None;
    for y in (m.y + 1)..(m.y + m.height.saturating_sub(1)) {
        let mut row_str = String::new();
        for x in (m.x + 1)..(m.x + m.width.saturating_sub(1)) {
            row_str.push_str(buf[(x, y)].symbol());
        }
        if row_str.contains("Tick Drift:") {
            drift_title_y = Some(y);
            break;
        }
    }
    let drift_title_y = drift_title_y.expect("Tick Drift title row should exist");
    let spark_bar_y = drift_title_y + 1;
    assert_ne!(
        buf[(m.x + 1, drift_title_y)].bg,
        theme::BG_DARK,
        "Tick Drift title row should not paint BG_DARK"
    );
    for x in (m.x + 1)..(m.x + m.width.saturating_sub(1)) {
        assert_eq!(
            buf[(x, spark_bar_y)].bg,
            theme::BG_DARK,
            "Tick Drift sparkline bar row should use full-width BG_DARK (col {x})"
        );
    }

    // max_clients == 0 falls back to "-" without a fake "/ 50" cap
    let mut no_cap_screen = LiveDashboardScreen::new();
    no_cap_screen.update_telemetry(
        SpadeTelemetry {
            status: "connected".into(),
            max_clients: 0,
            players: vec![],
            ..Default::default()
        },
        ConnectionStatus::Connected,
        5,
    );
    let mut no_cap_buf = Buffer::empty(area);
    no_cap_screen.render(area, &mut no_cap_buf, None);
    let mut no_cap_flat = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            no_cap_flat.push_str(no_cap_buf[(x, y)].symbol());
        }
        no_cap_flat.push('\n');
    }
    assert!(
        !no_cap_flat.contains("/ 50"),
        "zero max_clients must not render misleading / 50 fallback"
    );

    // drift_history retains up to 256 samples and fills wide sparkline widths past 30 cols
    let mut drift_screen = LiveDashboardScreen::new();
    for i in 0..80u64 {
        drift_screen.update_telemetry(
            SpadeTelemetry {
                status: "connected".into(),
                pulse_drift_ms: ((i % 5) + 1) as f64,
                max_clients: 128,
                ..Default::default()
            },
            ConnectionStatus::Connected,
            5,
        );
    }
    assert_eq!(drift_screen.drift_history.len(), 80);

    for _ in 0..220 {
        drift_screen.update_telemetry(
            SpadeTelemetry {
                status: "connected".into(),
                pulse_drift_ms: 2.0,
                max_clients: 128,
                ..Default::default()
            },
            ConnectionStatus::Connected,
            5,
        );
    }
    assert_eq!(drift_screen.drift_history.len(), 256);

    let wide_area = Rect::new(0, 0, 140, 36);
    let mut wide_buf = Buffer::empty(wide_area);
    drift_screen.render(wide_area, &mut wide_buf, None);
    let wm = drift_screen.metrics_rect;
    let mut w_title_y = None;
    for y in (wm.y + 1)..(wm.y + wm.height.saturating_sub(1)) {
        let mut s = String::new();
        for x in (wm.x + 1)..(wm.x + wm.width.saturating_sub(1)) {
            s.push_str(wide_buf[(x, y)].symbol());
        }
        if s.contains("Tick Drift:") {
            w_title_y = Some(y);
            break;
        }
    }
    let w_bar_y = w_title_y.expect("Tick Drift title row should exist") + 1;
    let rendered_bars = ((wm.x + 1)..(wm.x + wm.width.saturating_sub(1)))
        .filter(|&x| wide_buf[(x, w_bar_y)].symbol() != " ")
        .count();
    assert!(
        rendered_bars > 30,
        "sparkline should fill past 30 columns when data permits (got {rendered_bars})"
    );
}

#[test]
fn test_players_table_roles_hp_states_and_character_summary() {
    let orc = OnlinePlayerInfo {
        name: "Grom".into(),
        level: 17,
        race: "Orc".into(),
        class: "Warrior".into(),
        room: "starting_vale:arena".into(),
        idle_secs: 2,
        protocol: "Telnet".into(),
        hp_current: 120,
        hp_max: 120,
        is_ghost: false,
        access_level: "Admin".into(),
        ..Default::default()
    };
    assert_eq!(render::format_character_summary(&orc), "L17 Orc Warrior");
    assert_eq!(
        render::role_badge(&orc.access_level).map(|r| r.0),
        Some("Admin")
    );
    assert_eq!(render::role_badge("Builder").map(|r| r.0), Some("Bldr"));
    assert_eq!(render::role_badge("Player"), None);

    assert_eq!(render::format_hp_state(&orc).0, "120/120");
    let mut wounded = orc.clone();
    wounded.hp_current = 50;
    assert_eq!(render::format_hp_state(&wounded).0, "50/120");
    wounded.hp_current = -2;
    assert_eq!(render::format_hp_state(&wounded).0, "INCAP (-2)");
    wounded.hp_current = -6;
    assert_eq!(render::format_hp_state(&wounded).0, "DYING (-6)");
    wounded.hp_current = -10;
    assert_eq!(render::format_hp_state(&wounded).0, "DEAD (-10)");
    wounded.is_ghost = true;
    assert_eq!(render::format_hp_state(&wounded).0, "GHOST");

    let mut screen = LiveDashboardScreen::new();
    screen.update_telemetry(
        SpadeTelemetry {
            status: "connected".into(),
            players: vec![orc],
            ..Default::default()
        },
        ConnectionStatus::Connected,
        4,
    );
    let area = Rect::new(0, 0, 120, 30);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let mut flat = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            flat.push_str(buf[(x, y)].symbol());
        }
        flat.push('\n');
    }
    assert!(flat.contains("Grom"));
    assert!(flat.contains(" Admin "));
    assert!(flat.contains("L17 Orc Warrior"));
    assert!(flat.contains("120/120"));

    // Selected row preserves role chip colors/bg, HP semantic color, and row bg
    let row_y = (0..area.height)
        .find(|&y| {
            let line: String = (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect();
            line.contains("Grom") && line.contains("120/120")
        })
        .expect("rendered player row should exist");

    let find_sub_x = |needle: &str| -> u16 {
        let line: String = (0..area.width)
            .map(|x| buf[(x, row_y)].symbol().to_string())
            .collect();
        let byte_idx = line
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle}"));
        line[..byte_idx].chars().count() as u16
    };

    let admin_x = find_sub_x(" Admin ") + 1;
    assert_eq!(buf[(admin_x, row_y)].fg, theme::DANGER);
    assert_eq!(buf[(admin_x, row_y)].bg, theme::BG_DARK);

    let hp_x = find_sub_x("120/120");
    assert_eq!(buf[(hp_x, row_y)].fg, theme::POSITIVE);
    assert_eq!(buf[(hp_x, row_y)].bg, theme::SURFACE);

    let grom_x = find_sub_x("Grom");
    assert_eq!(buf[(grom_x, row_y)].fg, theme::FG_BRIGHT);
    assert_eq!(buf[(grom_x, row_y)].bg, theme::SURFACE);
}

#[test]
fn test_player_action_menu_contextual_items_studio_bridge_and_teleport() {
    let base = OnlinePlayerInfo {
        name: "Aria".into(),
        level: 12,
        race: "Elf".into(),
        class: "Cleric".into(),
        room: "starting_vale:town_square".into(),
        idle_secs: 0,
        protocol: "WebSocket".into(),
        hp_current: 100,
        hp_max: 100,
        is_ghost: false,
        access_level: "Immortal".into(),
        ..Default::default()
    };

    let healthy_menu = LiveDashboardScreen::build_player_action_menu(&base, 10, 10);
    assert!(
        !healthy_menu
            .items
            .iter()
            .any(|(_, id)| id == "heal" || id == "revive")
    );

    let mut wounded = base.clone();
    wounded.hp_current = 40;
    let wounded_menu = LiveDashboardScreen::build_player_action_menu(&wounded, 10, 10);
    assert!(wounded_menu.items.iter().any(|(_, id)| id == "heal"));
    assert!(!wounded_menu.items.iter().any(|(_, id)| id == "revive"));

    let mut incap = base.clone();
    incap.hp_current = -2;
    let incap_menu = LiveDashboardScreen::build_player_action_menu(&incap, 10, 10);
    assert!(incap_menu.items.iter().any(|(_, id)| id == "heal"));
    assert!(incap_menu.items.iter().any(|(_, id)| id == "revive"));

    let mut ghost = base.clone();
    ghost.is_ghost = true;
    ghost.hp_current = -10;
    let ghost_menu = LiveDashboardScreen::build_player_action_menu(&ghost, 10, 10);
    assert!(!ghost_menu.items.iter().any(|(_, id)| id == "heal"));
    assert!(ghost_menu.items.iter().any(|(_, id)| id == "revive"));

    // Drive Enter -> Jump to Room (Map), Edit Room Template, and Teleport modal
    let mut screen = LiveDashboardScreen::new();
    screen.update_telemetry(
        SpadeTelemetry {
            status: "connected".into(),
            players: vec![wounded],
            ..Default::default()
        },
        ConnectionStatus::Connected,
        5,
    );
    screen.focused_pane = DashboardPane::Players;
    screen.players_rect = Rect::new(50, 3, 60, 15);

    // Enter opens menu; Down + Enter selects "Jump to Room (Map)"
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(screen.context_menu.is_some());
    assert!(screen.handle_key(make_key(KeyCode::Down)));
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    match screen.take_action() {
        ScreenAction::JumpToMapView(rk) => assert_eq!(rk, "starting_vale:town_square"),
        other => panic!("expected JumpToMapView, got {other:?}"),
    }

    // Enter + Down x2 + Enter selects "Edit Room Template"
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(screen.handle_key(make_key(KeyCode::Down)));
    assert!(screen.handle_key(make_key(KeyCode::Down)));
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    match screen.take_action() {
        ScreenAction::Inspect(cat, id) => {
            assert_eq!(cat, "rooms");
            assert_eq!(id, "starting_vale:town_square");
        }
        other => panic!("expected Inspect rooms, got {other:?}"),
    }

    // 'T' opens Teleport modal prefilled with current room -> change to abyss:gate and Enter
    assert!(screen.handle_key(make_key(KeyCode::Char('t'))));
    assert!(screen.teleport_dialog_open);
    screen.teleport_input = "abyss:gate".into();
    screen.teleport_cursor = "abyss:gate".len();
    assert!(screen.handle_key(make_key(KeyCode::Enter)));
    assert!(!screen.teleport_dialog_open);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.teleport");
            assert_eq!(
                params.get("player_name").and_then(|v| v.as_str()),
                Some("Aria")
            );
            assert_eq!(
                params.get("room_key").and_then(|v| v.as_str()),
                Some("abyss:gate")
            );
        }
        other => panic!("expected imm.teleport RpcCall, got {other:?}"),
    }
}

#[test]
fn test_full_log_clear_logs_and_esc_behavior() {
    let mut screen = LiveDashboardScreen::new();
    screen.add_log("[INFO] First line".into());
    screen.add_log("[WARN] Second line".into());
    screen.view_mode = DashboardView::FullLog;
    screen.log_stream.filter_text.query = "WARN".into();

    // Ctrl+C must NOT clear logs
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(!screen.handle_key(ctrl_c));
    assert_eq!(screen.logs.len(), 2);

    // Esc clears active filter first (stays in FullLog)
    assert!(screen.handle_key(make_key(KeyCode::Esc)));
    assert!(screen.log_stream.filter_text.query.is_empty());
    assert_eq!(screen.view_mode, DashboardView::FullLog);

    // Bare 'c' clears logs cleanly
    assert!(screen.handle_key(make_key(KeyCode::Char('c'))));
    assert!(screen.logs.is_empty());

    // Esc when no filter is active closes FullLog back to Dashboard
    assert!(screen.handle_key(make_key(KeyCode::Esc)));
    assert_eq!(screen.view_mode, DashboardView::Dashboard);
}

#[test]
fn test_logs_pane_c_opens_settings_and_shift_c_clears_logs() {
    let mut screen = LiveDashboardScreen::new();
    screen.focused_pane = DashboardPane::Logs;
    screen.add_log("hello".into());
    screen.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert!(screen.connect_dialog.is_open);
    assert_eq!(screen.logs.len(), 1);
    screen.connect_dialog.is_open = false;

    screen.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT));
    assert!(screen.logs.is_empty());
}

#[test]
fn test_command_bar_dispatches_and_recalls_history() {
    let mut screen = LiveDashboardScreen::new();
    screen.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
    assert!(screen.command_bar.active);
    for ch in "gecho Hello world".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!screen.command_bar.active);
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.gecho");
            assert_eq!(params["message"], "Hello world");
        }
        other => panic!("expected RpcCall imm.gecho, got {other:?}"),
    }
    // Re-open and recall via Up arrow
    screen.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    assert_eq!(screen.command_bar.input.text, "gecho Hello world");
}

#[test]
fn test_shutdown_banner_and_cancel_rpc() {
    let mut screen = LiveDashboardScreen::new();
    let telemetry = SpadeTelemetry {
        shutdown: Some(crate::network::ShutdownTelemetry {
            kind: "shutdown".into(),
            remaining_secs: 125,
            reason: "patch".into(),
        }),
        ..Default::default()
    };
    screen.update_telemetry(telemetry, ConnectionStatus::Connected, 5);
    let area = Rect::new(0, 0, 120, 32);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    assert!(screen.shutdown_cancel_btn_rect.width > 0);

    screen.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert!(screen.cancel_shutdown_dialog_open);
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    match screen.take_action() {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.cancel_shutdown");
            assert_eq!(params["confirm"], true);
        }
        other => panic!("expected imm.cancel_shutdown, got {other:?}"),
    }
}

#[test]
fn test_staging_tab_and_sparkline_toggle() {
    let mut screen = LiveDashboardScreen::new();
    assert_eq!(screen.sparkline_metric, SparklineMetric::TickDrift);
    screen.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_eq!(screen.sparkline_metric, SparklineMetric::CommandsPerMin);
    screen.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_eq!(screen.sparkline_metric, SparklineMetric::CpuPct);

    screen.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    assert_eq!(screen.right_pane_tab, RightPaneTab::Staging);
    match screen.take_action() {
        ScreenAction::RpcCall { method, .. } => assert_eq!(method, "content.status"),
        other => panic!("expected content.status, got {other:?}"),
    }
}

#[test]
fn test_teleport_autocomplete_and_kick_z_order() {
    let mut screen = LiveDashboardScreen::new();
    screen.known_rooms = vec![
        "starting_vale:bakery".into(),
        "starting_vale:town_square".into(),
    ];
    screen.teleport_target = Some("Aria".into());
    screen.teleport_input = "town".into();
    screen.teleport_cursor = 4;
    screen.teleport_dialog_open = true;
    screen.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(screen.teleport_input, "starting_vale:town_square");

    // Both Character Inspector and Kick dialog open: Kick dialog renders on top
    screen.teleport_dialog_open = false;
    screen.character_inspector.player = Some(OnlinePlayerInfo {
        name: "Aria".into(),
        ..Default::default()
    });
    screen.character_inspector.is_open = true;
    screen.open_kick_dialog("Aria".into());
    let area = Rect::new(0, 0, 120, 32);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let top_row = screen.kick_dialog_rect.y;
    let mut row_txt = String::new();
    for x in screen.kick_dialog_rect.x..screen.kick_dialog_rect.x + screen.kick_dialog_rect.width {
        row_txt.push_str(buf[(x, top_row)].symbol());
    }
    assert!(
        row_txt.contains("Confirm Kick Player"),
        "expected Kick dialog title on top of Character Inspector, got: {row_txt}"
    );
}

#[test]
fn test_tiny_viewport_render_safety() {
    let mut screen = LiveDashboardScreen::new();
    for (w, h) in [(10, 6), (14, 8), (20, 10)] {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        screen.render(area, &mut buf, None);
    }

    let mut dialog = crate::components::Dialog::new(
        crate::theme::DialogTone::Info,
        "Test Title",
        "Some long message that must wrap or skip cleanly.",
        &["Cancel".into(), "OK".into()],
    );
    let mut modal = crate::components::Modal::new("Tiny Modal").with_buttons(vec![
        crate::components::Button::new("Close", crate::theme::ButtonVariant::Neutral),
    ]);
    let mut dd = crate::components::DropdownList::new(
        vec!["alpha".into(), "beta".into()],
        0,
        Rect::new(0, 0, 10, 1),
    );
    let mut menu = crate::components::menu_bar::MenuBar::new();
    menu.open_menu = Some(0);
    for (w, h) in [(8, 4), (12, 6), (14, 8)] {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        dialog.render(area, &mut buf, None);
        modal.render_shell(area, &mut buf, None, 40, 12);
        dd.render(area, &mut buf, None);
        menu.render_dropdowns(&mut buf, area);
    }
}

#[test]
fn test_overlay_dialogs_suppress_background_and_inspector_hover() {
    let area = Rect::new(0, 0, 120, 32);

    // 1. Sub-dialog over Character Inspector suppresses hover on Inspector action buttons.
    let mut screen = LiveDashboardScreen::new();
    screen.character_inspector.player = Some(OnlinePlayerInfo {
        name: "Aria".into(),
        ..Default::default()
    });
    screen.character_inspector.is_open = true;
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let heal_rect = screen
        .character_inspector
        .button_rects
        .iter()
        .find(|(name, _)| *name == "heal")
        .map(|(_, r)| *r)
        .expect("heal button rect");
    let hover_pt = (heal_rect.x, heal_rect.y);

    // Baseline: without sub-dialog, hovering Heal changes its rendered style.
    let mut buf_no_hover = Buffer::empty(area);
    let mut buf_hover = Buffer::empty(area);
    screen.render(area, &mut buf_no_hover, None);
    screen.render(area, &mut buf_hover, Some(hover_pt));
    assert_ne!(
        buf_no_hover[(hover_pt.0, hover_pt.1)].bg,
        buf_hover[(hover_pt.0, hover_pt.1)].bg,
        "baseline hover over Heal button should change its background"
    );

    // With Kick dialog open on top, hovering Heal must not change its background.
    screen.open_kick_dialog("Aria".into());
    let mut buf_dlg_none = Buffer::empty(area);
    let mut buf_dlg_hover = Buffer::empty(area);
    screen.render(area, &mut buf_dlg_none, None);
    screen.render(area, &mut buf_dlg_hover, Some(hover_pt));
    assert_eq!(
        buf_dlg_none[(hover_pt.0, hover_pt.1)],
        buf_dlg_hover[(hover_pt.0, hover_pt.1)],
        "Heal button behind Kick dialog must not receive hover highlight"
    );

    // 2. Offline connect dialog suppresses hover on the background Connect card button.
    let mut offline = LiveDashboardScreen::new();
    let mut obuf = Buffer::empty(area);
    offline.render(area, &mut obuf, None);
    let btn_rect = offline.offline_connect_btn_rect;
    assert!(btn_rect.width > 0 && btn_rect.height > 0);
    let opt = (btn_rect.x, btn_rect.y);
    let mut obuf_base = Buffer::empty(area);
    let mut obuf_hov = Buffer::empty(area);
    offline.render(area, &mut obuf_base, None);
    offline.render(area, &mut obuf_hov, Some(opt));
    assert_ne!(
        obuf_base[(opt.0, opt.1)].bg,
        obuf_hov[(opt.0, opt.1)].bg,
        "baseline hover over offline Connect button should highlight"
    );

    offline.connect_dialog.is_open = true;
    let mut obuf_dlg_base = Buffer::empty(area);
    let mut obuf_dlg_hov = Buffer::empty(area);
    offline.render(area, &mut obuf_dlg_base, None);
    offline.render(area, &mut obuf_dlg_hov, Some(opt));
    assert_eq!(
        obuf_dlg_base[(opt.0, opt.1)],
        obuf_dlg_hov[(opt.0, opt.1)],
        "offline Connect button behind Connect dialog must not highlight"
    );
}

#[test]
fn test_submit_shutdown_rejects_non_numeric_delay() {
    let mut screen = LiveDashboardScreen::new();
    screen.status = ConnectionStatus::Connected;
    screen.shutdown_dialog_open = true;
    screen.shutdown_delay_input = "5m".to_string();
    screen.submit_shutdown();
    assert!(screen.shutdown_dialog_open);
    assert!(matches!(screen.action, ScreenAction::None));
    assert!(screen.log_stream.toast.is_some());
    assert!(screen.log_stream.toast_is_error);

    screen.shutdown_delay_input = "10".to_string();
    screen.submit_shutdown();
    assert!(!screen.shutdown_dialog_open);
    match &screen.action {
        ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "imm.shutdown");
            assert_eq!(params.get("delay_mins").and_then(|v| v.as_u64()), Some(10));
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}
