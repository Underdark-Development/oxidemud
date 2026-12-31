use crate::app::App;
use crate::components::CommandAction;
use crate::screens::ScreenId;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn handle_key(app: &mut App, key: KeyEvent) {
    app.clear_hover();

    // Quit dialog is active: route all keys to quit dialog
    if app.quit_dialog.is_some() {
        if key.code == KeyCode::Esc {
            app.quit_dialog = None;
            return;
        }
        if let Some(ref mut dialog) = app.quit_dialog
            && let Some(btn) = dialog.handle_key(key)
        {
            if btn == 0 {
                app.quit_dialog = None;
            } else if btn == 1 {
                app.quit_dialog = None;
                app.save_all_and_quit();
            } else if btn == 2 {
                app.quit_dialog = None;
                app.should_quit = true;
            }
        }
        return;
    }

    // Notification history dialog is active: route keys to notification dialog
    if app.notification_dialog.is_some() {
        if key.code == KeyCode::Esc || key.code == KeyCode::Enter {
            app.notification_dialog = None;
            return;
        }
        if let Some(ref mut dialog) = app.notification_dialog
            && dialog.handle_key(key).is_some()
        {
            app.notification_dialog = None;
        }
        return;
    }

    // Command palette is open: route to command palette
    if app.command_palette_open {
        let is_toggle_close = (key.code == KeyCode::Char('p') || key.code == KeyCode::Char('P'))
            && (key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.contains(KeyModifiers::SUPER));
        if key.code == KeyCode::Esc || is_toggle_close {
            app.command_palette_open = false;
            return;
        }
        if let Some(action) = app.command_palette.handle_key(key) {
            app.command_palette_open = false;
            app.handle_command_action(action);
        }
        return;
    }

    // Menu is open: route everything to menu bar
    if app.menu_bar.open_menu.is_some() {
        if key.code == KeyCode::Esc {
            app.menu_bar.close_all();
            return;
        }
        if let Some(action) = app.menu_bar.handle_key(key) {
            app.handle_command_action(action);
        }
        return;
    }

    // Screen-level modal overlay (help, preview, confirm dialog): route all
    // keys to the screen and suppress global shortcuts.
    if app.active_screen().modal_overlay_active() {
        app.active_screen_mut().handle_key(key);
        return;
    }

    // Global: Ctrl+P / Ctrl+Shift+P / Cmd+Shift+P to toggle command palette
    if (key.code == KeyCode::Char('p') || key.code == KeyCode::Char('P'))
        && (key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::SUPER))
    {
        app.command_palette_open = true;
        let contextual = app.active_screen().contextual_commands();
        app.command_palette.reset_with_contextual(contextual);
        return;
    }

    // Ctrl shortcuts (save, save all) always allowed in Navigate and Edit
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        if (key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S')))
            || (key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('S'))
        {
            app.handle_command_action(CommandAction::SaveAllEntities);
            return;
        }
        if key.code == KeyCode::Char('s') && !key.modifiers.contains(KeyModifiers::ALT) {
            app.handle_command_action(CommandAction::SaveEntity);
            return;
        }
    }

    // F1..F6: screen switching always allowed in non-modal Navigate and Edit
    if let KeyCode::F(n) = key.code
        && let Some(id) = ScreenId::from_fkey(n)
    {
        app.switch_screen(id);
        return;
    }

    // Global: Ctrl+D to quit (allowed while editing non-modal text areas)
    if (key.code == KeyCode::Char('d') || key.code == KeyCode::Char('D'))
        && key.modifiers == KeyModifiers::CONTROL
    {
        app.confirm_quit();
        return;
    }

    // Global: Ctrl+M to toggle mouse capture (allowed while editing non-modal text areas)
    if (key.code == KeyCode::Char('m') || key.code == KeyCode::Char('M'))
        && key.modifiers == KeyModifiers::CONTROL
    {
        app.toggle_mouse();
        return;
    }

    // Menu shortcuts (Alt+W / Alt+V / Alt+H) stay reachable even while editing
    // inline text fields per tui/AGENTS.md, without colliding with Alt+B/F/D word editing.
    if key.modifiers == KeyModifiers::ALT
        && matches!(key.code, KeyCode::Char('w' | 'W' | 'v' | 'V' | 'h' | 'H'))
    {
        if let Some(action) = app.menu_bar.handle_key(key) {
            app.handle_command_action(action);
        }
        return;
    }

    // In active Edit mode (inline text, Raw TOML, Script Editor, filter input),
    // remaining Alt/Ctrl word/redo shortcuts and printable characters belong
    // strictly to the focused editor.
    if app.active_screen().is_editing() {
        app.active_screen_mut().handle_key(key);
        return;
    }

    // Alt+letter: open menus (excluding digits)
    if key.modifiers.contains(KeyModifiers::ALT)
        && matches!(key.code, KeyCode::Char(c) if !c.is_ascii_digit())
    {
        if let Some(action) = app.menu_bar.handle_key(key) {
            app.handle_command_action(action);
        }
        return;
    }

    // Ctrl+R reload
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('r') {
        app.reload_content();
        return;
    }

    // Forward to active screen
    app.active_screen_mut().handle_key(key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Mode};
    use crate::config::Config;
    use crate::config_file::SpadeConfig;

    fn test_app() -> App {
        let cli = Config {
            mode: Some(Mode::Offline),
            url: None,
            connect_host: None,
            connect_port: None,
            api_key: None,
            screen: None,
            subcommand: None,
            #[cfg(debug_assertions)]
            prototype: false,
        };
        let config = SpadeConfig {
            content_path: std::env::temp_dir()
                .join("spade-nonexistent-content")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        App::new(cli, config)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    fn open_menu(app: &mut App, hotkey: char) {
        app.menu_bar
            .handle_key(KeyEvent::new(KeyCode::Char(hotkey), KeyModifiers::ALT));
        assert!(app.menu_bar.open_menu.is_some());
    }

    #[test]
    fn test_ui_render_clears_menu_bar_hover_when_overlay_opens() {
        let mut app = test_app();
        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).expect("test terminal");

        // Command palette open clears stale hovered_label on menu bar.
        app.menu_bar.hovered_label = Some(0);
        app.command_palette_open = true;
        terminal
            .draw(|f| crate::ui::render(&mut app, f))
            .expect("draw with command palette");
        assert!(app.menu_bar.hovered_label.is_none());

        // Screen modal overlay (e.g. Entities help) also clears stale hovered_label.
        app.command_palette_open = false;
        app.menu_bar.hovered_label = Some(1);
        handle_key(&mut app, key(KeyCode::Char('?')));
        assert!(app.active_screen().modal_overlay_active());
        terminal
            .draw(|f| crate::ui::render(&mut app, f))
            .expect("draw with screen modal");
        assert!(app.menu_bar.hovered_label.is_none());
    }

    #[test]
    fn test_app_starts_with_specified_screen() {
        let mut cli = Config {
            mode: Some(Mode::Offline),
            url: None,
            connect_host: None,
            connect_port: None,
            api_key: None,
            screen: Some("dash".to_string()),
            subcommand: None,
            #[cfg(debug_assertions)]
            prototype: false,
        };
        let config = SpadeConfig {
            content_path: std::env::temp_dir()
                .join("spade-nonexistent-content")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        let app = App::new(cli.clone(), config.clone());
        assert_eq!(app.active_screen, ScreenId::LiveDashboard);

        cli.screen = Some("map".to_string());
        let app2 = App::new(cli, config);
        assert_eq!(app2.active_screen, ScreenId::MapView);
    }

    #[test]
    fn open_menu_swallows_ctrl_p() {
        let mut app = test_app();
        open_menu(&mut app, 'w');

        handle_key(&mut app, ctrl(KeyCode::Char('p')));

        assert!(!app.command_palette_open);
        assert!(app.menu_bar.open_menu.is_some());
    }

    #[test]
    fn open_menu_swallows_global_shortcuts() {
        let mut app = test_app();
        open_menu(&mut app, 'v');

        handle_key(&mut app, key(KeyCode::F(2)));
        handle_key(&mut app, ctrl(KeyCode::Char('d')));
        handle_key(&mut app, ctrl(KeyCode::Char('s')));

        assert_eq!(app.active_screen, ScreenId::Entities);
        assert!(app.quit_dialog.is_none());
        assert!(app.menu_bar.open_menu.is_some());
    }

    #[test]
    fn screen_modal_swallows_global_shortcuts() {
        let mut app = test_app();
        app.active_screen_mut().handle_key(key(KeyCode::Char('?')));
        assert!(app.active_screen().modal_overlay_active());

        handle_key(&mut app, ctrl(KeyCode::Char('p')));
        handle_key(&mut app, key(KeyCode::F(2)));
        handle_key(&mut app, ctrl(KeyCode::Char('d')));

        assert!(!app.command_palette_open);
        assert_eq!(app.active_screen, ScreenId::Entities);
        assert!(app.quit_dialog.is_none());
        assert!(app.active_screen().modal_overlay_active());
    }

    #[test]
    fn esc_closes_screen_modal() {
        let mut app = test_app();
        app.active_screen_mut().handle_key(key(KeyCode::Char('?')));
        assert!(app.active_screen().modal_overlay_active());

        handle_key(&mut app, key(KeyCode::Esc));

        assert!(!app.active_screen().modal_overlay_active());
    }

    #[test]
    fn no_overlay_global_shortcuts_work() {
        let mut app = test_app();

        handle_key(&mut app, ctrl(KeyCode::Char('p')));
        assert!(app.command_palette_open);

        // Palette captures subsequent keys; Esc closes it.
        handle_key(&mut app, key(KeyCode::Char('x')));
        assert!(app.command_palette_open);
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(!app.command_palette_open);

        handle_key(&mut app, key(KeyCode::F(2)));
        assert_eq!(app.active_screen, ScreenId::MapView);
    }

    #[test]
    fn ctrl_shift_s_triggers_save_all() {
        let mut app = test_app();
        // With no unsaved entities, SaveAllEntities produces "Error: No unsaved entities"
        handle_key(
            &mut app,
            KeyEvent::new(
                KeyCode::Char('s'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
        );
        assert!(
            app.status_message
                .as_ref()
                .map(|(msg, _)| msg.as_str())
                .unwrap_or_default()
                .contains("No unsaved entities")
        );

        // Capital S with Ctrl also triggers SaveAllEntities
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('S'), KeyModifiers::CONTROL),
        );
        assert!(
            app.status_message
                .as_ref()
                .map(|(msg, _)| msg.as_str())
                .unwrap_or_default()
                .contains("No unsaved entities")
        );
    }

    #[test]
    fn ctrl_m_toggles_mouse_capture() {
        let mut app = test_app();
        assert!(app.prefs.mouse);

        handle_key(&mut app, ctrl(KeyCode::Char('m')));
        assert!(!app.prefs.mouse);
        assert!(
            app.status_message
                .as_ref()
                .map(|(msg, _)| msg.as_str())
                .unwrap_or_default()
                .contains("Mouse input: off")
        );

        // Capital M with Ctrl also toggles.
        handle_key(&mut app, ctrl(KeyCode::Char('M')));
        assert!(app.prefs.mouse);
        assert!(
            app.status_message
                .as_ref()
                .map(|(msg, _)| msg.as_str())
                .unwrap_or_default()
                .contains("Mouse input: on")
        );
    }

    #[test]
    fn script_console_editing_allows_global_navigation_and_quit_and_mouse() {
        let mut app = test_app();
        app.switch_screen(ScreenId::ScriptConsole);
        assert_eq!(app.active_screen, ScreenId::ScriptConsole);
        assert!(app.active_screen().is_editing());
        assert!(!app.active_screen().modal_overlay_active());

        // Ctrl+M still works while editing
        handle_key(&mut app, ctrl(KeyCode::Char('m')));
        assert!(!app.prefs.mouse);

        // F1 switches back to Entities even while ScriptConsole editor is active
        handle_key(&mut app, key(KeyCode::F(1)));
        assert_eq!(app.active_screen, ScreenId::Entities);

        // Switch back to ScriptConsole, make an edit, and test Ctrl+D quit dialog
        handle_key(&mut app, key(KeyCode::F(4)));
        assert_eq!(app.active_screen, ScreenId::ScriptConsole);
        handle_key(&mut app, key(KeyCode::Char('x')));
        handle_key(&mut app, ctrl(KeyCode::Char('d')));
        assert!(app.quit_dialog.is_some());
    }

    #[test]
    fn entities_search_editing_allows_f2_screen_switch() {
        let mut app = test_app();
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert!(app.active_screen().is_editing());
        assert!(!app.active_screen().modal_overlay_active());

        handle_key(&mut app, key(KeyCode::F(2)));
        assert_eq!(app.active_screen, ScreenId::MapView);
    }

    #[test]
    fn modal_overlay_still_blocks_fkeys_ctrl_d_and_ctrl_m() {
        let mut app = test_app();
        app.active_screen_mut().handle_key(key(KeyCode::Char('?')));
        assert!(app.active_screen().modal_overlay_active());

        let initial_mouse = app.prefs.mouse;
        handle_key(&mut app, key(KeyCode::F(2)));
        handle_key(&mut app, ctrl(KeyCode::Char('d')));
        handle_key(&mut app, ctrl(KeyCode::Char('m')));

        assert_eq!(app.active_screen, ScreenId::Entities);
        assert!(app.quit_dialog.is_none());
        assert_eq!(app.prefs.mouse, initial_mouse);
    }
}
