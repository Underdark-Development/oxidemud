# Spade Manual

**Spade** is the interactive terminal-based builder tool and MUD client. Named after the `@dig` command, it serves as the unified interface for creating rooms, editing templates, running validations, and testing the game live.

---

## Invocation Modes & WebSocket Connectivity

| Command                               | Mode              | Status      | Description                                                                  |
| :------------------------------------ | :---------------- | :---------- | :--------------------------------------------------------------------------- |
| `spade` / `spade --mode offline`      | Offline Builder   | Implemented | Full-screen local TOML template editor, script console, & validation.        |
| `spade --mode online --url wss://...` | Online Builder    | Implemented | Full-screen online builder syncing template edits to server via WebSockets.  |
| `spade connect wss://<host>:<port>`   | Standalone Client | Implemented | Full-screen MUD player client (telnet/WebSocket stream, macros, scrollback). |

### Runtime Mode Switching

You can switch execution modes dynamically while Spade is running without restarting the app:

1. Open the Command Palette using `Ctrl + P`.
2. Type `Switch Mode` to select:
   - `Switch Mode to Offline`
   - `Switch Mode to Online (WSS)`
3. The bottom status bar and the Entities editor header immediately reflect the active mode. The bottom bar shows messages such as `[OFFLINE]` or `[ONLINE]`; the Entities header shows a connection badge (`local`, `online ●`, `disconnected ○`, `syncing`, or the last `error`) next to the world tree.

---

## Workspace Layout & Execution Modes

Spade supports three primary operational modes designed for different workflows:

1. **Offline Builder Mode (`spade` / `spade --mode offline`)**:
   - Dedicated full-screen workspace for offline content creation.
   - Access to the Entity Inspector (`F1`), Room Grid (`F2`), Template Validator (`F3`), Script Console (`F4`), Live Dashboard (`F5`), and Spade Logs (`F6`).
2. **Online Builder Mode (`spade --mode online`)**:
   - Full-screen builder environment connected to a live server via WebSockets.
   - Synchronizes template changes, area edits, and live validation results directly with the server runtime.
3. **Standalone Client Mode (`spade connect`)**:
   - Full-screen player terminal interface focused purely on playing the game.
   - Provides clean ANSI output stream, command input history, macros, and scrollback navigation.

---

## Editor Panels and Screens (F1–F6)

Use the function keys to switch between primary workspace panels:

### F1: Entities Editor

A split-pane editor:

- **Left**: World tree listing all templates grouped by category (Races, Classes, Items, Mobs, Areas, Skills, Stances, Passives, Affixes, Sets, Shops, Deities). A **Config & Assets** group lists the singleton shared files (Socials, Weather, Motd, Banner).
- **Right**: Inline field editor with text, number, multiline, and dropdown edit modes. Supports dirty tracking, undo for field edits, and delete with confirmation. Array fields render as sections with inline action chips ("+ Add Entry", "Clear", and per-item "▲"/"▼" reorder and "✕" remove); reorder via the chips or `Alt+Up`/`Alt+Down` on a selected array item.
- **Raw TOML**: `Ctrl+E` toggles between the structured form and a validated raw TOML editor. Shops and Deities validate against their template structs. Socials and Weather open directly in the raw TOML editor (they are shared single files validated against `WeatherConfig` and the socials map). Motd and Banner open as plain-text documents with no TOML validation. Saving persists the whole shared file back to disk.
- Context-sensitive **Command Sidebar** (right edge) showing available actions for the selected entity.
- **Online Content Synchronization**: When connected to a live server in Online Mode, press `Ctrl+R` or click the `Sync` chip in the header bar to query the remote content catalog over `/ws/rpc` (`content.list` and `content.read`). The header badge shows the remote sync state and synchronized file count. **Sync is non-destructive**: in-memory edits you have not saved yet, plus any unsaved drafts, survive the merge — the server baseline is updated and your local changes are re-applied on top. Reconnecting after a drop triggers the same merge automatically.
- **In-memory drafts persist to disk**: new entities created but not yet saved are written to `~/.config/spade/drafts.json` as you work, so unfinished builds survive a restart and are rehydrated automatically.

### Connection Handling

- Drops are detected automatically (`JSON-RPC` liveness checks and telemetry pings) and reconnection uses exponential backoff with jitter, capped so retries never flood the server.
- Every connect, drop, and sync error is pushed to the **Notification History** and the Spade Logs screen (F6), and the footer badge shows the reason for the last drop (`RPC connection lost`, `telemetry ping timeout`, `closed by server`, and so on).
- While disconnected, edits stay in memory and are visible in the editor. Attempts to save them remotely report the connection failure; nothing is discarded. In Offline Mode, `Ctrl+R` reloads templates from disk **without discarding** your unsaved edits or drafts — the disk files become the new baseline and your local changes are re-applied on top.

### F2: Room Grid

An ASCII-art map displaying the layout of the world:

- Centers on the selected room and runs a Breadth-First Search (BFS) to map exits.
- **Right Pane**: Lists exits and portal keywords.
- **Bottom Bar**: Allows executing quick digging commands (e.g. `@dig north new_room_id`).

### F3: Validation Panel

An interactive diagnostics suite:

- Runs `TemplateRegistry::validate()` and lists errors (broken exits, invalid field values, etc.) and warnings (missing descriptions).
- Errors displayed in a sortable table with columns: Type, ID, Field, Message.

### F4: Script Console

An execution environment for Rhai scripting:

- Write and execute multi-line Rhai scripts in a built-in editor with syntax highlighting (keyword colors, string highlighting, comment dimming).
- **Console Output** pane shows script results and error messages.
- Press `F9` to run the script. The engine discovers test functions (any function whose name starts with `test_`) and runs them in a try/catch harness.
- Press `Ctrl+W` to save the current `.rhai` buffer back to the file it was loaded from.

### F5: Live Dashboard

A real-time administrative and diagnostics dashboard for running servers:

- Displays live performance gauges (CPU tick drift, memory utilization, WAL size, dirty entities).
- Real-time tail of server audit and engine logs with severity tabs, a text **filter** (removes non-matching lines), and pause controls.
- Live character inspector drawer and direct immortal administrative actions.
- Online player table with an **Idle** column showing seconds since the player's last command or the end of their last combat, whichever is more recent. Players currently engaged in combat are always shown as `0s` (never idle).

---

## Keyboard and Controls Reference

### Navigation and Focus

- `Tab` / `Shift+Tab` — Cycle focus between active panes and the sidebar. The focused pane or field is highlighted with a cyan (primary) border and bold cyan title.
- `Arrows (↑/↓/←/→)` — Navigate lists, forms, and maps.
- `Enter` — Open a folder, select a list item, or confirm an action.
- `Escape` — Go back, dismiss context menus, or close modal dialogs.
- `Ctrl+P` — Open the Command Palette to search and execute any editor action.
- `Ctrl+H` or `?` — Toggle the overlay help screen.
- `Ctrl+D` — Quit Spade.

### Editing Files

- `Ctrl+S` — Save modified templates (persists TOML to disk).
- `Ctrl+R` — Reload from disk in Offline Mode, or refresh from the server in Online Mode (same as the `Sync` chip). Discards nothing — unsaved edits and drafts are preserved.
- `Ctrl+N` — Create a new entity based on the currently selected tree node.
- `Ctrl+Z` — Undo the last field edit.
- `/` — Open a search box to filter the active panel list.
- `Alt+Up` / `Alt+Down` — Move the selected array item up or down (reorder).

### Script Console

- `F9` — Run the current script and its test functions.
- `Ctrl+W` — Save the current script to disk (`motd`/`banner` style plain-text and config files in the Entities Editor use `Ctrl+E` + save).
- `Tab` — Switch focus between the script editor (top) and console output (bottom).

### General

- `Ctrl+M` — Toggle mouse support.

---

## Mouse and Scrolling Support

Spade features full mouse support, which can be toggled using `Ctrl+M`:

- **Left Click**: Select items, click sidebar command buttons, or select input fields.
- **Double Left Click**: Open templates, folders, or items.
- **Scroll Wheel**: Scroll up and down through help text, file previews, list boxes, and script editor / console output.
- `Ctrl+Click` on an entity preview in entities-screen table to navigate to that entity's detail view.

---

## Connection Profiles (`~/.config/spade/config.toml`)

Spade stores configuration in the user's home directory. You can pre-configure server parameters for future online mode:

```toml
[connection]
host = "127.0.0.1"
port = 4000
username = "admin"
tls = false

[prefs]
mouse = true
scrollback_size = 5000
sidebar_open = true
```

Builder drafts (unsaved new entities) are stored separately in `~/.config/spade/drafts.json` and reloaded on the next launch.

---

## Feature Status Summary

| Category              | Feature                                                      | Status      |
| :-------------------- | :----------------------------------------------------------- | :---------- |
| **Offline Builder**   | Entity tree + inline inspector                               | Implemented |
| **Offline Builder**   | Room grid (BFS map)                                          | Implemented |
| **Offline Builder**   | Template validation                                          | Implemented |
| **Offline Builder**   | Shops & Deities template editing                             | Implemented |
| **Offline Builder**   | Shared config/asset editing (socials, weather, motd, banner) | Implemented |
| **Offline Builder**   | Script console (editor + runner + save)                      | Implemented |
| **Offline Builder**   | Command Palette (Ctrl+P)                                     | Implemented |
| **Offline Builder**   | Menu bar (File/Edit/View)                                    | Implemented |
| **Offline Builder**   | Mouse support (click, scroll)                                | Implemented |
| **Offline Builder**   | TOML save-to-disk                                            | Implemented |
| **Online Client**     | Telnet connection                                            | Planned     |
| **Online Client**     | Macro sidebar                                                | Planned     |
| **Online Client**     | Scrollback buffer                                            | Planned     |
| **Online Client**     | Command history                                              | Planned     |
| **F6 Live Dashboard** | Performance gauges, log tail                                 | Planned     |
| **Right-click Menus** | Context menus on entities                                    | Planned     |
| **Pane Resizing**     | Drag panel borders                                           | Planned     |
