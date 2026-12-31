# Spade Manual

**Spade** is the interactive terminal studio for OxideMUD. Named after the `@dig` command, it gives builders and administrators a unified terminal interface for creating rooms, editing realm templates, running validations, testing Rhai scripts, and monitoring live servers.

---

## Invocation Modes & Connectivity

| Command                               | Mode                              | Description                                                                                                                   |
| :------------------------------------ | :-------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| `spade` / `spade --mode offline`      | Offline Builder                   | Local template editor, 3D map view, content validator, script console, and offline connection prompt.                         |
| `spade --mode online --url wss://...` | Online Builder                    | Live WebSocket connection for synchronized realm editing, server telemetry, player administration, and real-time log streams. |
| `spade connect <target> [port]`       | Online Builder                    | Shortcut into Online Builder mode (accepts URL or `host [port]`, requires API key).                                           |
| _(No CLI subcommand yet)_             | Integrated MUD Client _(Planned)_ | Built-in player MUD client mode with saved connection profiles, scrollback, and macros.                                       |

### Runtime Mode Switching & Reconnecting

Switch between offline and online modes while running via the **Command Palette** (`Ctrl+P` -> `Switch Mode`) or the **World** menu (`Connect / Reconnect`):

- In **Online Mode**, template edits sync directly with the running server while telemetry and server logs stream in real time.
- In **Offline Mode** (or when disconnected without cached telemetry), the **Live Dashboard** displays a centered **Connect to Server** card with a `Connect to Server (C)` button alongside the server log stream.
- Connection drops automatically retry with exponential backoff; disconnect reasons appear in the status badge, Notification History, and **Spade Logs**. Unsaved edits and drafts stay preserved in memory and merge cleanly once reconnected.

---

## Interface & Navigation

### Menus, Command Palette & Status Bar

- **Menu Bar** (`World` / `View` / `Help`): Press `Alt+W`, `Alt+V`, `Alt+H` or click a menu label to open it. Use `←`/`→` to switch between open menus.
- **Command Palette (`Ctrl+P`)**: Fuzzy search across screens, entity creators, save/sync actions, and entity commands.
- **Status Bar & Shortcut Hints**: Each screen renders a contextual shortcut bar at the bottom of its main content pane, right above the 2-row bottom status bar. Row 0 shows `unsaved changes`, `syntax errors`, and `validation errors` on the left and your mode/connection badge on the right; Row 1 displays transient 5-second status/error/success messages.

### Navigating vs. Editing

- **While browsing**: Bare navigation and action keys work directly (`↑`/`↓`/`←`/`→`, `Tab`/`Shift+Tab` to cycle panes, `/` to search or filter, `?` for help, `Enter` to open or edit, and `Space` to toggle checkboxes or select options). `j`/`k`/`h`/`l` work in Entity Inspector, Map View, Validation Panel, Live Dashboard, and Spade Logs (the World Tree uses arrow keys only).
- **While typing**: Once you focus an inline text field, search bar, multiline editor, Raw TOML view, or the Script Console editor, every keystroke goes straight to your text (including word-navigation shortcuts like `Alt+B`/`F`/`D`) so bare hotkeys never hijack typing. Global shortcuts (`F1`–`F6` screen switches, `Alt+W`/`Alt+V`/`Alt+H`, `Ctrl+P`/`Ctrl+Shift+P`/`Cmd+P`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+D`, `Ctrl+M`) remain active unless a popup dialog is open.
- **Popups & Dialogs**: Modal editors, confirmation dialogs, dropdowns, and menus dim the background and keep focus until you save (`Ctrl+Enter`/`Ctrl+S` or `Save`) or dismiss (`Esc` or `Cancel`). Inside multiline and entry editors, `Tab` cycles between the fields and the action buttons.
- **Mouse Support**: Moving the pointer highlights hovered items without stealing focus; clicking focuses or activates them.

---

## Screens

### Entities Editor

Borderless Content Management System (CMS) editor for realm templates and shared configuration assets:

- **Content Sidebar (Left Pane)**: Organizes templates by category (`races`, `classes`, `items`, `mobs`, `areas` & `rooms`, `stances`, `sets`, `affixes`, `passives`, `skills`, `shops`, `deities`, `quests`, `factions`, `recipes`) plus shared **Config & Assets** (`rules.toml`, `reserved_names.toml`, `socials.toml`, `weather.toml`, `motd.txt`, `banner.txt`).
  - Persistent filter bar (`/` or click) searches across both entity names and IDs, with total entity count shown on the right. Categories start collapsed by default (`Ctrl+O` expands all, `Ctrl+W` collapses all). Active searches temporarily reveal matches across collapsed categories; clearing search restores unopened categories to collapsed while keeping any category you opened expanded.
  - Header **`+ New`** chip creates a new entity under the selected category or area (`Ctrl+N`).
  - Footer strip shows unsaved count (`● N unsaved`) and, in Online Mode, a **`Sync`** chip (`Ctrl+R`) with connection status.
  - Right-click any entity or category header for quick actions (`Open / Edit`, `Duplicate`, `New Entity`, `Delete`).
- **Collection Dashboard (Right Pane — Category Selected)**: Selecting any category folder (`Items`, `Mobs`, `Quests`, …) or an area's `Rooms` folder opens an analytics overview showing **`Total`** and **`Modified / Drafts`** tiles, category-specific proportional bar breakdowns (e.g. _By Item Type_ / _By Rarity_ for items, _By AI Mode_ / _By Level Tier_ for mobs, _Top Room Flags_ for rooms), domain highlights (level/value ranges, connectivity, spawns, scripts), `+ New` and `Map (F2)` actions, and a conditional **Unsaved in this Category** quick-jump list whenever modified or draft entries exist.
- **Entity Editor (Right Pane — Entity Selected)**:
  - **Sticky Document Header**: Displays entity type badge (`ROOM`, `MOB`, `ITEM`, …), display name, ID slug, status pills (`Draft`, `● Mod`, validation warning count), and direct action chips (`Preview (v)`, `Empty (o)`, `Editor | Raw TOML (Ctrl+E)`, and `Save`).
  - **Hybrid Section Tabs**: Switch between **`All`** (full scrollable document) and individual sections (`Identity`, `Exits & Portals`, `Environment & Flags`, `Content & Scripts`, etc.) with `[` / `]`, `1`–`9`, or mouse click.
  - **Responsive CMS Layout**: Short fields pack into multi-column grids on wide terminals with left accent focus rails; `Description` fields render as full-width wrapped rich-text previews (click `✎ Edit` or press `Enter` for the full-screen editor); booleans group into horizontal checkbox rows; flags and tags render as wrapping pill-chip wells.
  - **2D Keyboard Navigation & Rapid Entry**: Use `Arrows` / `hjkl` to move vertically and horizontally across fields in the grid. Press `Enter` to edit inline, `Space` to toggle checkboxes or open pickers, and **`Tab` / `Shift+Tab` while typing** to commit and jump straight to the next/previous field. Pressing `Esc` while browsing returns focus to the sidebar without closing your open entity.
  - **Room Exits Editor**: Room exits are managed in a dedicated **Exits** collection supporting both simple exits and detailed exits (`door`, `closed`, `locked`, `key_id` with key items prioritized, `distance`, and `hidden`). Press `a` / `+` or click `+ Add Exit`, `Enter` / `e` / `✎` to edit, and `-` / `Delete` / `✕` to remove.
  - **Fuzzy-Searchable Pickers**: Dropdowns and large multi-select pickers for content pointers (`mobs`, `items`, `rooms`, `skills`, `keys`, `quests`, `factions`, etc.) display human names beside IDs and support live fuzzy filtering (including acronyms like `hik` → `Heavy Iron Key`).
  - **Raw TOML Mode (`Ctrl+E`)**: Live-validated TOML editor with **soft word-wrapping enabled by default** (`Alt+Z` or click `Wrap: On/Off` in the footer to toggle horizontal scrolling), multi-line triple-quoted string highlighting, continuation gutter markers, and `Ctrl+Z` / `Ctrl+Y` undo/redo.
  - **Config & Text Assets**: `rules.toml`, `reserved_names.toml`, `socials.toml`, `weather.toml`, `motd.txt`, and `banner.txt` load from disk offline or from the server online and save directly.
  - **Automatic Drafts**: Unsaved new entities persist automatically in `~/.config/spade/drafts.json` across restarts.
  - **Changing IDs**: Edit the `ID` field and save; the old file is removed. For an already-saved **area**, saving a new ID renames its folder (including sub-areas) and updates references in rooms, exits, portals, quests, skills, mobs and scripts. If anything depends on the area (rooms, sub-areas or references to it), you are warned as soon as you change the ID and can keep or cancel the rename. Such a rename must be saved on its own, so save or revert your other changes before renaming. An area nothing depends on renames without a warning. A sub-area keeps its parent (`vale.sewers` can become `vale.drains`). Online, the rename is staged on the server like any other edit. Characters saved inside a renamed area are not moved, a bare area ID in a script is not updated, and other renames do not update references to the old ID.

### Map View

Interactive 2-pane 3D realm map for navigating areas, inspecting room connections, digging or linking exits, and jumping straight to the **Entities Editor**:

- **Top Toolbar**: Switch areas (`a` or click `Area:`, with room count shown beside it), step vertical Z-index floors (`[` / `]`, `<` / `>`, `\` to reset to `0`, or click `-` / `Z:` / `+`), change zoom (`+` / `-` / `0` across **25%**, **100%**, and **150%**), open fuzzy **Quick Jump** (`/`), and toggle the right **Inspector** (`i`).
- **Map Canvas**:
  - Centers by default on the main area's default spawn room and renders one area at a time across cardinal, diagonal (`NE`/`NW`/`SE`/`SW`), and vertical (`up`/`down`) exits, honoring room `z` floor overrides and multi-step `distance` spans.
  - At `25%` zoom, displays compact topology tiles (`▣`, `★`, `▲`/`▼`/`◆`, `◇`, `!`) with 1-character connectors; at `100%`–`150%`, renders rounded room cards with full-tile highlights on selection/hover and colored pill tags for portals and cross-area exits.
  - Step along existing exits with `Arrows` / `hjkl` (cardinal) and `y`/`u`/`b`/`n` or numpad `1-9` (diagonal)—including reverse traversal of one-way exits—and pan freely with `Shift+Arrows`, left-click drag, or scroll wheel (`c` re-centers). Following a cross-area exit or portal switches the map to the destination area.
- **Dig, Link & Portals**:
  - **`d` (or click a `+` stub)**: Opens the pre-filled **Dig Room** dialog (Direction, New Room ID, Room Name, Exit Distance, Two-Way Exit, and Open in Entities Editor). Dig, Quick-Dig, Link, Portal, Unlink, and Z/distance edits **stage unsaved edits in memory** — press `Ctrl+S` to write locally offline or sync online. Open `+` stubs appear around the selected room for all 8 planar directions plus `+▲` (`up`) and `+▼` (`down`).
  - **`D` (`Shift+D`, Quick-Dig)**: Highlights open directions around the selected room; press any direction key (`Arrows` / `hjkl` / `yubn` / numpad `1-9` / `[` `]` / `<` `>`) or click a highlighted `+` stub to dig immediately.
  - **`L` (Link Exit)**: Connects the selected room to an existing same-area or cross-area room, with optional exit distance, two-way, and door/closed/locked settings.
  - **`p` / `P` (Portals)**: Press `p` to follow a portal (or pick one in the Inspector), or `P` to add a new portal.
- **Room Inspector (`Tab` / `i`)**: Shows the selected room's full `area:room_id`, editable `Floor Z` (`-`/`+`), flag chips, description excerpt, spawn/item counts, interactive Exits/Portals/Other Rooms list (`Enter` to follow, `+`/`-` to adjust exit distance, `Delete`/`Backspace` to unlink with confirmation), and quick action buttons (`Edit`, `+Dig`, `Link`, `Prtl`). Press `Enter` or double-click any room on the map to open it in the **Entities Editor**.

### Validation Panel

Diagnostics table covering both file parse/load errors and template cross-reference/schema checks:

- Displays `Category`, `Entity ID`, `Error Kind` (`Reference`, `Syntax`, `Enum`, `Schema`, `Validation`, `Warning`, `Clean`), `Field`, and `Message`.
- Header shows both error and warning counts. Click any column header to sort; single-click selects, and `Enter` or double-click jumps straight to the offending entity (including areas, rooms as `area:room`, shops, and deities).
- The bottom status bar reports the active `validation error(s)` count.

### Script Console

Rhai script editor and test runner:

- Multi-line syntax-highlighted editor with horizontal scrolling, UTF-8-safe cursor placement, `Home`/`End`/`PageUp`/`PageDown`, mouse cursor positioning, and unsaved indicator (`*`).
- Press `F9` to run `//#test` blocks, `test_*` functions, or top-level expressions; `print()` and `debug()` output streams directly into the Console Output pane.
- Press `Ctrl+S` (or `Ctrl+W`) to save back to disk offline or to the running server online.

### Live Dashboard

Real-time server telemetry and administration:

- **Offline / Disconnected**: Displays the centered Connect card (`Connect to Server (C)`).
- **Connected**: Displays connection status, realm name/version, OxideMUD engine version, host/ping/uptime, process RSS memory (with peak), CPU load (with peak), active player capacity (with peak, linkdead, and lobby session counts when non-zero), a switchable telemetry sparkline (`m` or click to cycle **Tick Drift**, **Commands/min**, and **CPU History**), full in-game clock & date, database size / pending saves / live backup age, `Server` totals (`Accts`, `Chars`, `cmds/min`, `logins`), `Live` entity counts, full `Content` template counts, and filterable Server Logs (severity tabs, `/` text filter, pause-pinned scrollback, `Shift+C` or `Ctrl+L` clear, `Ctrl+E` export).
- **Conditional Status Banners**: Appears automatically above the main split when a **Shutdown/Restart Countdown** is active (live `MM:SS` timer with `Cancel (X)` confirmation) or when **Staged Content** changes or a pending restart exist (`Review (P)` jumps directly to the Staging tab).
- **Tabbed Right Pane (`Players` | `World & Areas` | `Staging`)**: Switch tabs by clicking or pressing `[`/`]` while the right pane is focused (`P` jumps to Staging).
  - **Players**: Sortable 5-column table with colored staff role chips and live status pill chips (`LD` linkdead, `⚔` combat, `W1`–`W4` wizin level, `MOB` possession; `GHOST` appears in the HP column), inline `/` player search, mouse-wheel scrolling, and click/`Enter` action menu (`Inspect Player` / `i`, `Jump to Room (Map)`, `Edit Room Template`, `Heal`/`Revive`, `Teleport Player...` / `t` with `Tab` room auto-completion, `Force Command...`, `Kick Player...` / `Shift+K`).
  - **World & Areas**: Live per-area population, mob count, active combat count, and weather, plus an Active Combats strip showing current fights and HP percentages.
  - **Staging**: Shows staged content status (`Hot-Safe` vs `Restart Required`), added/modified/deleted file paths, classification reasons, and actions to **Refresh** (`R`), **Commit / Publish** (with optional restart countdown for structural changes), or **Discard All**.
- **Character Inspector**: Shows live identity, vitals, attributes, and extended character sheet details alongside Immortal hotkeys (`H` Heal, `R` Revive, `A` Advance, `M` Force Command, `T` Teleport, `K` Kick, `Esc` Close) with automatic refresh.
- **Immortal Command Bar (`:`)**: Press `:` anywhere on the dashboard to open a bottom command bar with `Up`/`Down` history recall. Supports `:gecho`, `:tp` (`:teleport`), `:heal`, `:revive`, `:damage`, `:kill`, `:advance`, `:kick`, `:force`, `:give`, `:loadmob`, `:loaditem`, `:purge`, `:align`, `:faction`, `:shutdown`, `:cancel-shutdown`, `:commit`, `:discard`, and `:help` (`:?`).
- **Additional Dashboard Shortcuts**: `1`/`2` focus Right pane vs Logs pane, `l`/`L` toggles full-screen Server Logs, `c`/`C` (or clicking the header bar) opens Connect/Reconnect, `g`/`G` opens Global Echo, `s`/`S` opens Server Shutdown, and in the Logs pane `Space` pauses/resumes and `[`/`]` cycles severity tabs.

### Spade Logs

Toggleable client telemetry, RPC, and network diagnostics overlay (`View -> Spade Logs` or `F6`), featuring text filtering with match highlighting (`/`), pause (`Space`), clear (`c`/`C`), and log export (`Ctrl+E` to `spade-client-logs-<ts>.log`). Press `F6`, `Ctrl+P -> Toggle Spade Logs`, or `View -> Spade Logs` to return to your previous screen.

---

## Keyboard Reference

| Shortcut                    | Action                                                                                             |
| :-------------------------- | :------------------------------------------------------------------------------------------------- |
| `F1`–`F5`                   | Switch between primary screens (`Entities`, `Map View`, `Validation`, `Scripts`, `Live Dashboard`) |
| `F6`                        | Toggle Spade Logs overlay (also via `View -> Spade Logs` or `Ctrl+P`)                              |
| `Ctrl+P`                    | Open Command Palette                                                                               |
| `Alt+W` / `Alt+V` / `Alt+H` | Open World / View / Help menu                                                                      |
| `Ctrl+S`                    | Save active entity, asset, or script (or commit multiline editor)                                  |
| `Ctrl+Shift+S`              | Save all modified entities & drafts                                                                |
| `Ctrl+Enter`                | Save & close multiline editor or entry editor                                                      |
| `Ctrl+R`                    | Reload from disk (offline) or sync remote catalog (online)                                         |
| `Ctrl+E`                    | Toggle Form / Raw TOML in Entity Inspector                                                         |
| `Ctrl+N`                    | Create new entity under selected category/area                                                     |
| `Ctrl+O` / `Ctrl+W`         | Expand all / collapse all categories in the Entities sidebar                                       |
| `Ctrl+Z` / `Ctrl+Y`         | Undo / redo edits in Raw TOML view (Entity Inspector)                                              |
| `o`                         | Toggle unset optional fields (`Show empty`) in Entity Inspector form                               |
| `Arrows` / `hjkl` / `yubn`  | 8-way cardinal + diagonal exit navigation in Map View                                              |
| `[` / `]` / `\`             | Step Z-index floor down / up / reset to `0` (`PageUp`/`PageDown` also step Z) in Map View          |
| `+` / `=` / `-` / `0`       | Zoom (`25%` / `100%` / `150%`) or adjust exit distance in Map View Inspector                       |
| `d` / `D` / `L` / `p` / `P` | Dig dialog / Quick-Dig / Link exit / Follow portal / Add portal in Map View                        |
| `a` / `i` / `c`             | Area Picker / Toggle Inspector / Center camera in Map View                                         |
| `/`                         | Search/filter World Tree, Entity Inspector fields, logs, or Quick-Jump in Map View                 |
| `Ctrl+M`                    | Toggle mouse capture                                                                               |
| `Ctrl+D`                    | Quit Spade (prompts `Cancel` / `Save & Quit` / `Quit Without Saving` if unsaved)                   |
| `F9`                        | Run Rhai script & tests in Script Console                                                          |
| `?` / `Esc`                 | Toggle contextual help / cancel edit or close top popup                                            |

---

## CLI Options

- `-m, --mode <offline|online>` — Launch mode (auto-inferred `online` when `--url`, `--host`, `--api-key`, or `connect` is passed).
- `-u, --url <url>` — Server URL (`ws://`, `wss://`, `http://`, or `https://`).
- `-H, --host <host>` (alias `--connect-host`), `-p, --port <port>` (alias `--connect-port`).
- `-k, --api-key <key>` (alias `--key`) — Bearer API key (`spade` scope, `Immortal+` account).
- `-s, --screen <pattern>` — Startup screen (`1`–`6`, `f1`–`f6`, or names like `entities`, `map`, `val`, `scripts`, `live`, `logs`).
- `connect <target> [port]` — Shorthand to open Online Builder mode directly.

---

## Configuration (`~/.config/spade/config.toml`)

```toml
content_path = "content"

[connection]
host = "127.0.0.1"
port = 8080
tls = false
# api_key = "your-spade-api-key"  # File permissions are tightened to 0600 on Unix when saved with api_key

[prefs]
mouse = true
scrollback_size = 5000
```
