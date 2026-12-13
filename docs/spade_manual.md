# Spade Manual

**Spade** is the interactive terminal builder tool and MUD client for OxideMUD. Named after the `@dig` command, it provides a unified TUI for creating rooms, editing world templates, running validations, testing Rhai scripts, and monitoring live servers.

---

## Invocation Modes & Connectivity

| Command                               | Mode              | Description                                                                                                                                                                 |
| :------------------------------------ | :---------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `spade` / `spade --mode offline`      | Offline Builder   | Full-screen local TOML editor, map view, validator, script console, and offline dashboard card.                                                                             |
| `spade --mode online --url wss://...` | Online Builder    | Live WebSocket RPC (`content.*`, `imm.*`) + `/ws/spade` telemetry and log streaming.                                                                                        |
| `spade connect wss://<host>:<port>`   | Standalone Client | Full-screen MUD player client (stream output, command input, macros, scrollback).                                                                                           |
| `spade --prototype`                   | Design Gallery    | Scrollable design-system component gallery (`Button`, `ButtonRow`, `Tabs`, `TextInput`, `TextEditorModal`, `Dialog`, `RecordModal`, `ContextMenu`, `LogStream`, `HintBar`). |

### Runtime Mode Switching & Offline Dashboard Card

Switch modes while running via the **Command Palette** (`Ctrl+P` -> `Switch Mode`) or **World** menu (`Connect Server` / `Disconnect Server`):

- In **Online Mode**, edits are synchronized via `/ws/rpc` (`content.write` / `content.delete`) and telemetry streams over `/ws/spade`.
- In **Offline Mode** (or when disconnected with no cached telemetry), `F5 Live Dashboard` displays a centered **Connect to Server** card with a clickable `Connect to Server (C)` button alongside the server log stream.
- Connection drops trigger automatic exponential-backoff reconnects; drop reasons appear in the status bar badge, Notification History, and **Spade Logs**. Unsaved edits and drafts stay preserved in memory and merge cleanly upon sync.

---

## Chrome & Input Contract

### Top Bar, Command Palette & Bottom Chrome

- **Menu Bar** (`World` / `View` / `Help`): Press `Alt+W`, `Alt+V`, `Alt+H` or click labels to open dropdown menus. `←`/`→` switches between open menus.
- **Command Palette (`Ctrl+P`)**: Fuzzy search across screens, entity creators, save/sync actions, and entity commands.
- **Bottom Status Bar + HintBar**: Left metrics show `unsaved changes`, `syntax errors`, and `validation errors`; right badge shows connection mode and latency. Each screen renders a consistent bottom `HintBar` for contextual key bindings.

### Strict Two-Layer Input Contract (`Navigate` vs `Edit`)

1. **Navigate Mode**:
   - Bare navigation keys work (`↑`/`↓`/`j`/`k`, `←`/`→`/`h`/`l`, `Tab`/`Shift+Tab` to cycle panes, `/` to search, `?` for help, `Enter` to open/edit, `Space` to toggle booleans or center room).
2. **Edit Mode**:
   - Triggered when editing an inline scalar (`TextInput`), multiline `TextEditorModal`, dropdown/multiselect, `RecordModal`, Raw TOML (`Ctrl+E`), Script Console editor, or `/` search/filter input.
   - **Printable characters and editor keys belong strictly to the active editor** (`Alt+B`/`F`/`D`/arrows work for word editing in text inputs) — bare shortcut keys never hijack typing.
   - Inside **non-modal** text inputs (inline cell edit, `/` filter, Raw TOML, Script Console), global navigation and lifecycle shortcuts remain active: `F1`–`F6` screen switches, `Ctrl+P`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+D`, and `Ctrl+M`.
   - Active **modals** (`TextEditorModal`, `RecordModal`, `Dialog`, `Dropdown`, `MultiSelect`, `ContextMenu`, Help/Preview `Modal`, Command Palette, and open menus) render over a dimmed full viewport without bleed-through and capture all input until committed (`Ctrl+Enter`/`Ctrl+S` or `Save` button) or dismissed (`Esc` or `Cancel` button). `Tab` cycles between editor content and action buttons in `TextEditorModal` and `RecordModal`.
3. **Mouse Discipline**:
   - **Click-only focus**: Moving the pointer updates hover highlights only; focus changes exclusively on mouse click.
   - **Strict modal capture**: Active modals, dialogs, context menus, and open menu dropdowns absorb 100% of keyboard and mouse events so clicks never bleed through.

---

## Primary Screens (`F1`–`F5`) & Spade Logs

### F1: Entities Editor

Split-pane template and asset editor:

- **Left (World Tree)**: Groups templates by category (`races`, `classes`, `items`, `mobs`, `areas` & `rooms`, `stances`, `sets`, `affixes`, `passives`, `skills`, `shops`, `deities`, `quests`, `factions`, `recipes`) plus singleton **Config & Assets** (`socials.toml`, `weather.toml`, `motd.txt`, `banner.txt`).
  - Search with `/` across both entity names and IDs.
  - Right-click any entity or category header for a `ContextMenu` (`Open / Edit`, `Duplicate`, `New Entity`, `Delete`).
- **Right (Entity Inspector)**:
  - **Form / Raw TOML Chips & Header Toggles**: Switch between structured editing and live-validated Raw TOML with `Ctrl+E` or clicking the `TabsStyle::Chips` header pills. Click `Show empty (o)` or press `o` to reveal unset optional fields; press `/` to filter fields live (`Enter` keeps the filter applied while navigating, `Esc` clears it).
  - **Sectioned Inline Form**: Fields are grouped into collapsible titled sections (`Space` / `Enter` / `←` / `→`) with humanized labels and type widgets (`[✓]` / `[ ]` toggles, `▾` dropdowns, `✎` multiline fields, `(unset)` markers). Inline text and number cells use a horizontally scrolling `TextInput`, multiline fields open the word-wrapped `TextEditorModal` (`Ctrl+Enter`/`Ctrl+S` or `Save` button; `Esc`/`Cancel` to discard), and `Ctrl+Z` undoes the last commit.
  - **Arrays (`PrimitiveArray` & `RecordModal`)**: Primitive lists (`tags`, `flags`, `prerequisites`, etc.) render as single-line chip rows (`✎`) opening `MultiSelect` or a tag-list `RecordModal`. Structured object arrays (`spawns`, `loot`, `steps`, `rewards`, etc.) render as collapsible headers (`+ Add Entry`, `Clear`) with summary rows (`▲`, `▼`, `✎`, `✕`, `Script`); pressing `Enter`, `✎`, or `+`/`a` opens `RecordModal` (dropdown `Select` lists, `MultiSelect` flags, `TagList`, numbers, checkboxes), rolling back newly appended entries on `Cancel`.
  - **Singleton Assets**: `socials.toml`, `weather.toml`, `motd.txt`, and `banner.txt` load from disk offline or the remote server cache online and save directly via `content.write`.
  - **Drafts**: Unsaved new entities persist to `~/.config/spade/drafts.json` automatically across restarts.

### F2: Map View

Interactive 2-pane 3D BFS world map for navigating areas, inspecting room connections, digging/linking exits, and jumping straight to the Entities Editor:

- **Top Toolbar**: Choose an area (`a` or click `Area:` dropdown, with room count shown beside it), step Z-index floors (`[` / `]`, `<` / `>`, `\` to reset to `0`, or click `-` / `Z:` / `+`), adjust zoom percentage (`+` / `-` / `0` across **25%**, **100%**, and **150%**), open instant ranked fuzzy **Quick Jump** (`/`), and toggle the right **Inspector** (`i`).
- **Map Canvas**:
  - Centers by default on the main area's default spawn room and renders one area at a time across cardinal, diagonal (`NE`/`NW`/`SE`/`SW`), and vertical (`up`/`down`) exits, honoring optional room `z` overrides and multi-step `distance` spans.
  - At `25%` zoom, displays compact Unicode topology tiles (`▣`, `★`, `▲`/`▼`/`◆`, `◇`, `!`) with 1-character connectors; at `100%`–`150%`, renders rounded room cards with full-tile backgrounds on selection/hover and colored pill tags for portals and cross-area exits.
  - Navigate strictly along existing exits with `Arrows` / `hjkl` (cardinal) and `y`/`u`/`b`/`n` or numpad `1-9` (diagonal)—including reverse traversal of one-way exits—and pan freely with `Shift+Arrows`, left-click drag, or vertical/horizontal scroll wheel (`c` re-centers). Following a cross-area exit or portal switches the map to the destination area.
- **Dig, Link & Portals**:
  - **`d` (or click a `+` stub)**: Opens the pre-filled **Dig Room** modal (Direction dropdown, New Room ID, Room Name, Exit Distance, Two-Way Exit, and Open in Entities Editor checkboxes), writing offline or syncing via `content.write` online. Open `+` stubs appear tightly around the selected room for all 8 planar directions plus `+▲` (`up`) and `+▼` (`down`).
  - **`D` (`Shift+D`, Quick-Dig Chord)**: Highlights all open directions around the selected room; press any direction key (`Arrows` / `hjkl` / `yubn` / `[` `]`) or click a highlighted `+` stub to dig immediately.
  - **`L` (Link Exit)**: Connects the selected room to an existing same-area or cross-area room, with optional exit distance, two-way, and door/closed/locked settings.
  - **`p` / `P` (Portals)**: Press `p` to follow a portal (or pick one in the Inspector), or `P` to add a new portal.
- **Room Inspector (`Tab` / `i`)**: Shows the selected room's full `area:room_id`, editable `Floor Z` (`-`/`+`), flag chips, description excerpt, spawn/item counts, interactive Exits/Portals/Other Rooms list (`Enter` to follow, `+`/`-` to adjust exit distance, `Delete`/`Backspace` to unlink with confirmation), and quick action buttons (`Edit`, `+Dig`, `Link`, `Prtl`). Press `Enter` or double-click any room on the map to open it in Entities Editor.

### F3: Validation Panel

Diagnostics table covering both parse/load errors (`load_registry_report` offline) and cross-reference/schema checks (`TemplateRegistry::validate()`):

- Displays `Category`, `Entity ID`, `Error Kind` (`Reference`, `Syntax`, `Enum`, `Schema`, `Validation`), `Field`, and `Message`.
- Click any column header to sort; single-click selects, `Enter` or double-click jumps straight to the offending entity (including areas, rooms as `area:room`, shops, and deities).
- Status bar reports the active `validation error(s)` count.

### F4: Script Console

Rhai script editor and test runner:

- Multi-line syntax-highlighted editor with horizontal scrolling, UTF-8-safe cursor placement, `Home`/`End`/`PageUp`/`PageDown`, mouse cursor positioning, and dirty tracking (`*`).
- Press `F9` to run `//#test` blocks, `test_*` functions, or top-level expressions; captures `print()` and `debug()` output cleanly into the Console Output pane.
- Press `Ctrl+S` (or `Ctrl+W`) to save back to disk offline or via `content.write` online.

### F5: Live Dashboard

Real-time server telemetry and administration:

- **Offline / Disconnected**: Displays the centered Connect card (`Connect to Server (C)`).
- **Connected**: Shows status badge, realm name/version, OxideMUD engine version, host/ping/uptime header, process RSS memory (with peak), CPU load (with peak), active player (`max_clients`, with peak) gauges, live 250ms tick drift sparkline (with peak), full in-game clock & date, `DB` size / `WAL` dirty state / backup age, `Server` totals (`Accts`, `Chars`, `cmds/min`, `logins`), `Live` ECS counts (`Rooms`, `Mobs`, `Items`, `Combat`, `Corpses`, `Groups`, `ECS`), full `Content` template counts across all entity categories, sortable 5-column Online Players table (`Player` with colored staff role chips, `Character` `L<lvl> <race> <class>`, color-coded `HP / State` showing healthy/wounded/`INCAP`/`DYING`/`DEAD`/`GHOST`, `Room`, and humanized `Idle`), and filterable Server Logs (`TabsStyle::Chips` severity tabs, `/` text filter, pause-pinned scrollback, `C` clear in fullscreen, `Ctrl+E` export).
- **Players Action Menu & Studio Bridge**: Clicking any player row (or pressing `Enter`/`Space`) opens a context-aware menu (`Inspect Player`, `Jump to Room (Map)` to `F2`, `Edit Room Template` to `F1`, contextual `Heal`/`Revive`, `Teleport Player...` [`T`], `Force Command...`, `Kick Player...`).
- **Character Inspector**: Displays live `imm.stat` loading/error states, identity (`Level`, `Class`, `Race`, `Protocol`), vitals/attributes (without fabricated defaults on null/missing fields), and Immortal actions (`Heal`, `Revive`, `Advance`, `Teleport`, `Force Command`, `Kick`) with automatic stat refresh.

### Toggleable Overlay View: Spade Logs (`View -> Spade Logs` / `F6`)

Client telemetry, RPC, and network diagnostics backed by the shared `LogStream` (`VecDeque` ring buffer, `/` text filter with UTF-8 match highlighting, `Space` pause, `C` clear, `Ctrl+E` export to `spade-client-logs-<ts>.log`). Press `F6`, `Ctrl+P -> Toggle Spade Logs`, or `View -> Spade Logs` to toggle back to your active primary screen.

---

## Keyboard Reference

| Shortcut                    | Action                                                                                             |
| :-------------------------- | :------------------------------------------------------------------------------------------------- |
| `F1`–`F5`                   | Switch between primary screens (`Entities`, `Map View`, `Validation`, `Scripts`, `Live Dashboard`) |
| `F6`                        | Toggle Spade Logs view (also via `View -> Spade Logs` or `Ctrl+P`)                                 |
| `Ctrl+P`                    | Open Command Palette                                                                               |
| `Alt+W` / `Alt+V` / `Alt+H` | Open World / View / Help menu                                                                      |
| `Ctrl+S`                    | Save active entity / asset / script (or commit `TextEditorModal`)                                  |
| `Ctrl+Shift+S`              | Save all modified entities & drafts                                                                |
| `Ctrl+Enter`                | Commit & close `TextEditorModal` or `RecordModal`                                                  |
| `Ctrl+R`                    | Reload from disk (offline) or non-destructively sync remote catalog (online)                       |
| `Ctrl+E`                    | Toggle Form / Raw TOML in Entity Inspector                                                         |
| `Ctrl+N`                    | Create new entity under selected category/area                                                     |
| `Ctrl+Z`                    | Undo last field edit in Entity Inspector                                                           |
| `o`                         | Toggle unset optional fields (`Show empty`) in Entity Inspector form                               |
| `Arrows` / `hjkl` / `yubn`  | 8-way cardinal + diagonal exit navigation in Map View                                              |
| `+` / `-` / `0`             | Zoom (`25%` / `100%` / `150%`) or adjust exit distance in Map View Inspector                       |
| `[` / `]` / `\`             | Step Z-index floor down / up / reset to `0` in Map View                                            |
| `d` / `D` / `L` / `p` / `P` | Dig modal / Quick-Dig chord / Link exit / Follow portal / Add portal in Map View                   |
| `a` / `i` / `c`             | Area Picker / Toggle Inspector / Center camera in Map View                                         |
| `/`                         | Search/filter World Tree, Entity Inspector form fields, Log Stream, or Quick-Jump in Map View      |
| `Ctrl+M`                    | Toggle mouse capture                                                                               |
| `Ctrl+D`                    | Quit Spade (prompts `Cancel` / `Save & Quit` / `Quit Without Saving` if unsaved)                   |
| `F9`                        | Run Rhai script & tests in Script Console                                                          |
| `?` / `Esc`                 | Toggle contextual help / cancel edit or close top modal                                            |

---

## Configuration (`~/.config/spade/config.toml`)

```toml
content_path = "content"

[connection]
host = "127.0.0.1"
port = 8080
tls = false

[prefs]
mouse = true
scrollback_size = 5000
```
