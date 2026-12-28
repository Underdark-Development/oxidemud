# Architecture — OxideMUD Engine

## Overview

OxideMUD is a modern DIKU-style MUD engine written in Rust. It is event-driven, ECS-based, terminal-first, and designed with extensible protocol support.

- **Tech Stack:** Rust, Tokio, hecs (ECS), rusqlite, Rhai (scripting)
- **Design Philosophy:** Strict driver/content separation. The engine provides core networking, ECS, persistence, and scripting runtime support. Game content (skills, spells, quests, mob AI, races, classes, items, deities) is specified in TOML templates and Rhai scripts rather than hardcoded in the engine.

> **Single Source of Truth & Documentation Guidelines:**
> The Rust source code across the workspace crates and TOML template definitions in `content/` are the **sole single source of truth** for exact struct fields, enum variants, command syntax, and formula implementations. Additional documentation files in `docs/` (e.g. [`docs/game_mechanics.md`](docs/game_mechanics.md) and [`docs/builder_manual.md`](docs/builder_manual.md)) are secondary human-written references for MUD builders and admins, and **are not a reliable source of truth** for implementation details as code evolves.
>
> - **Documentation Maintenance:** Developers and AI agents MUST update the corresponding files in `docs/` whenever implementing or modifying features to ensure human documentation remains accurate.
> - **Presentation Style:** Files in `docs/` must be written for human MUD creators—focusing conceptually on game rules, system behaviors, and TOML content formats. Avoid low-level Rust implementation details (e.g., specific Rust struct names, memory models, internal traits, or channel types) in `docs/`. Technical implementation details belong in Rust code comments and `ARCHITECTURE.md`.

---

## State Machine Pattern

Subsystems across the engine (such as `RoomState`, `CombatState`, NPC AI, and `LoginFlow`) are implemented as explicit state machines:

```
current_state → trigger_event → validate_transition(a, b) → emit StateChanged { entity, from, to }
```

- Each state machine exposes a `tick()` or transition function operating on state and context.
- Valid transitions emit typed events (e.g. `AiStateChanged`, `CombatStateChanged`) for subscribers. Invalid transitions fail silently or return error results.
- Implementations reside in [`core/src/systems/`](core/src/systems) and [`server/src/login/`](server/src/login).

---

## Cargo Workspace

The project is structured as a Rust Cargo workspace containing eight crates:

```
oxidemud/
├── Cargo.toml              # Workspace root
├── core/                   # ECS components, systems, events, resources, templates, formatting
├── server/                 # Network layer, telnet parser, command dispatch, login flow
├── data/                   # Persistence layer (SQLite schema, queries, WAL, migrations)
├── scripting/              # Rhai engine integration, sandboxing, and script bindings
├── bin/                    # Executable server entrypoint, CLI, system initialization
├── tui/                    # spade visual terminal world builder & client
├── mcp/                    # Model Context Protocol server bridge for AI agents
└── ws-rpc/                 # Shared JSON-RPC 2.0 framing & WebSocket RPC client (server, mcp, tui)
```

### Dependency DAG

- `core` has no workspace dependencies.
- `data` and `scripting` depend on `core`.
- `mcp` depends on `core` and `ws-rpc` (with optional `transport-io` default feature and `http-server` feature for embedded Streamable HTTP).
- `server` depends on `core`, `data`, `ws-rpc`, and `mcp` (`http-server` feature, no default features).
- `bin` depends on `core`, `server`, `data`, and `scripting`.
- `tui` (spade) depends on `core`, `scripting`, and `ws-rpc`.
- `ws-rpc` (`oxide-ws-rpc`) has no workspace dependencies; it provides the shared JSON-RPC 2.0 types and `RpcClient` used by `server`, `mcp`, and `tui`.

Game content TOML templates and Rhai scripts live outside the crates under the configurable `content/` directory.

---

## Game Loop & Scheduler

Concurrent execution is split into two main Tokio loop layers:

1. **Connection Loop ([`server/src/server.rs`](server/src/server.rs)):** Listens for incoming TCP client connections via `tokio::select!` and spawns client handler tasks.
2. **Game Loop ([`server/src/game_loop.rs`](server/src/game_loop.rs)):** A background task running periodic system pulses via `tokio::select!` intervals:
   - **Player State (250ms):** Casting and stun timer decrements.
   - **Skill Decay (1s):** Cooldowns and temporary buff duration decrements.
   - **Combat Pulse (2s):** Hit/damage processing, stance updates, NPC AI ticks.
   - **Maintenance (5s):** Dirty stat flushing, corpse decay (with room broadcasts), shop restocking, area resets, group cleanup, and hourly off-thread log pruning via `tokio::task::spawn_blocking`.
   - **Set Bonus (10s):** Re-evaluates equipped item set bonus thresholds.
   - **Weather (5min):** Rolls weather transitions per area, respecting `no_weather`, `exclude_weather`, and room-specific `additional_weather` overrides/augmentations, with severe base and modifier alerts.
   - **Time Advance:** Advances in-game clock and broadcasts `PeriodChanged` and `SeasonChanged` flavor text to outdoor (`!no_weather`) non-Void rooms only.
   - **Big Tick (30–90s random):** HP/Mana/Stamina/Energy/Psi recovery (`0.25x` in combat, `0` when dead or unconscious) and prompt broadcasts.

---

## Architecture & Subsystems Guidance

### ECS & Component Design

- **Spatial:** Room entities, exits (`Exit`, `RoomExits`), keyword portals (`PortalExit`, `RoomPortals`), flags, and directions. Located in [`core/src/components/room.rs`](core/src/components/room.rs).
- **Character:** Stats, Level/XP, Practice Points, Rest/Player State, Immortal flags, Deity, Gender, Appearance, Age, Recall room. Located in [`core/src/components/character.rs`](core/src/components/character.rs).
- **Resource Pools:** Health, Mana, Stamina, Energy, Psi pools managed in [`core/src/resources/`](core/src/resources).
- **Items & Equipment:** Slot allocations, weapon/armor attributes, durability, containers, item triggers, set trackers, active script effects. Located in [`core/src/components/item.rs`](core/src/components/item.rs).
- **In-Game Prompt:** Dynamic prompt string parsing (`Player.prompt`) supporting variables for stats, time, weather, combat state, and location.

### Command Dispatch Order

When a player submits input, [`server/src/cmd.rs`](server/src/cmd.rs) evaluates (with built-in handlers implemented in [`bin/src/commands/`](bin/src/commands)):

1. **Contextual Entity Commands (`EntityCommands`):** Commands attached to rooms, items, or NPCs.
2. **Player Aliases (`Aliases`):** Per-character command shortcuts stored as `HashMap<String, String>`, resolved before static dispatch. Case-insensitive; values may carry fixed arguments (e.g. `alias gob get orb`); args typed by the player are appended. Single-level resolution, no recursion. `alias`/`unalias` names are reserved and cannot be shadowed, and entity commands take precedence so room interactions always win. Persisted per character in `components_player_aliases`.
3. **Dynamic Script Skills (`DynamicSkillRegistry`):** Custom Rhai script commands and abilities.
4. **Static Engine Commands (`CommandDispatch`):** Built-in Rust handlers (movement, combat, info, builder, admin). Command lookup is case-insensitive.

### Server Configuration

The server uses a **single configurable base directory** for all paths.

- **`--base-dir` / `-B`** (default: current working directory) anchors every server path. All other paths are fixed conventions under it: `server.toml`, `content/`, `content/motd.txt`, `content/banner.txt`, `data/mud.db`, `data/backups/`, `logs/`. Relative paths never resolve against the process working directory when a base is given.
- Only `--host`, `--port`, `--version`, `--help`, `--base-dir`, `--validate-content`, `--migrate-content`, and `--write` remain as CLI flags. `server.toml` holds non-path runtime settings (`config_version`, `realm_name`, `realm_url`, `realm_version`, `max_clients`, `default_prompt`, `logging`, `api`, `websocket`, `time`, `shutdown`); path configuration deliberately lives outside it to avoid a circular config-with-path dependency.
- **Log level** comes from the `RUST_LOG` environment variable when set, otherwise from `[logging] log_level` (`error`, `warn`, `info`, `debug`, `trace`; default `info`). The filter is applied uniformly to the stdout, rolling-file, and spade broadcast fmt layers so all log sinks see the same verbosity. `RUST_LOG` is the escape hatch for short-lived deep debugging; normal production operation should rely on the configured default so dependency connection noise stays suppressed.
- **Path-handling invariants to preserve:**
  - A single `--base-dir` anchor is the only path knob; do not reintroduce per-item path flags (`--config-path`, `--content-path`, `--motd-path`, `--banner-path`, `--db-path`) or a `[content].path` section. Scripts, like all content subdirectories, live under `content/` and are not separately configurable.
  - Config-loading order: `Config::parse()` (CLI) and `server::config::init()` (server.toml) must both run before any code reads configurable values.
  - No runtime config modification/saving exists (`CONFIG.set` only once at startup via `config::init`). Do not add config-saving unless explicitly requested; if added, keep it in the config module.

### Server Lifecycle & Shutdown

`server/src/shutdown.rs` owns the single source of truth for server shutdown control. It exposes a registered `watch` channel, an immediate-shutdown request path, and an **announced countdown scheduler** with epoch-based cancellation. Delayed shutdowns (console `/api/imm/shutdown`, in-game `shutdown <minutes>`, MCP `imm_shutdown`, or the deploy `SIGUSR1` restart countdown) broadcast a shared mark schedule — schedule-time, hourly while more than five minutes remain, per-minute in the final five, a seconds tail, then the final "now" message — and fire the shutdown signal at the deadline. A delay cap is enforced from `[shutdown] max_delay_mins` (default 300). `cancel_scheduled_shutdown` bumps the epoch so any in-flight countdown task aborts before its next broadcast or fire.

**Session Takeover vs. Multi-Character Login:** For mortal accounts, a duplicate login on an already-connected account disconnects the prior session via `ConnectionRegistry` internal teardown in favor of the new connection. `Immortal+` accounts may log into multiple distinct characters concurrently (see below). Internal lifecycle systems never invoke `imm.*` commands or RPC handlers (which are strictly for immortal/staff invocation).

### Scripting & Engine Decoupling

Core Rust engine systems (`combat.rs`, `regen.rs`, etc.) do **not** contain hardcoded skill names, spell IDs, or content strings:

- **Condition-Driven Expiration (`EffectExpireCondition`):** Generic triggers clean up active script effects on state transitions (e.g. exiting combat, changing stances).
- **Implicit Context (`CURRENT_SCRIPT_CONTEXT`):** Thread-local guards pass execution context (`world`, `actor`, `target`, `room`) to Rhai scripts safely.
- **Bridges:** Trait abstractions (`ScriptingBridge`, `MessageOutputBridge`) decouple `core` from physical connection packet I/O and runtime compilation.
- **Co-Located Script Test Simulation Framework:** [`scripting/src/bindings/simulation.rs`](scripting/src/bindings/simulation.rs) provides an isolated ECS simulation harness for `test_*` functions inside `content/scripts/**/*.rhai` (and `//#test ... //#end` blocks, stripped in production).

### REST API & WebSockets

Implemented via `axum` in [`server/src/api/`](server/src/api):

- **REST API (64 KiB body cap):** HTTP endpoints for character querying (`/api/players`, `/api/character/:name`) and 18 immortal administration routes (`/api/imm/*`; `cancel_shutdown` is `/ws/rpc`-only), authenticated via bearer tokens.
- **Streamable HTTP MCP Endpoint (`/mcp`):** Embedded stateless `rmcp` `StreamableHttpService` (`legacy_session_mode = false`, `json_response = true`, configurable via `[api.mcp]`, 2 MiB default body limit) running `oxide_mcp::OxideMcpServer` in-process inside `oxide-server`. Calls route straight through `ws_rpc::handle_request` via `oxide_mcp::InProcessRpcBackend` with per-request `AuthedUser` RBAC propagated via `tokio::task_local!` (`CURRENT_MCP_CALLER`). Host-header DNS rebinding validation automatically allows loopback, `realm_url`'s host, `api.tls.acme_domain`, and `[api.mcp].allowed_hosts`.
- **WebSocket Endpoints:**
  - `/ws/spade` — Spade TUI builder telemetry & live log stream (requires `spade` scope + `Immortal+`).
  - `/ws/rpc` — JSON-RPC 2.0 bridge over WebSocket (`oxide_ws_rpc`) for live-server operations: `ping`, `players.list`, `player.state`, `imm.*` (including `imm.cancel_shutdown`), `content.list`/`read`/`write`/`delete`/`delete_batch`/`snapshot`/`status`/`diff`/`commit`/`discard`, and `simulate.*`. Authenticated via Bearer API key with per-method RBAC, `MAX_CONCURRENT_RPC_PER_CONN = 16`, and explicit `confirm: true` on destructive calls.
  - `/ws/play` — **Planned (Phase 6)**; not yet mounted in `server/src/api/mod.rs`.
- **TLS Policy & Current State:** `server.toml` / `ServerConfig` defines `[api.tls]` (`cert_path`, `key_path`, `acme_domain`, `acme_email`, `auto_dev_cert`, `allow_insecure_http`) and `server/src/api/` rejects non-loopback binds without TLS config or `allow_insecure_http = true`. Native TLS, ACME, and self-signed dev-cert serving are **planned** and not yet wired into `api/` (the server currently binds plain HTTP; terminate TLS via a reverse proxy until native TLS is implemented).

### OOM Guard, Rate Limiting & Hardening

- **Memory Pressure Guard ([`server/src/memory.rs`](server/src/memory.rs)):** 1-second `sysinfo` sampler tracking host + cgroup limits minus OS buffer (`max(128 MiB, 15% total)`, capped at 50%). Dynamically sizes `argon2_semaphore()` (`1..=clamp(2*cpus, 2, 16)`) with `spawn_blocking` offloading; load-sheds new TCP accepts, Argon2 auth/creation hashes, `content.write`, and `simulate.*` under pressure while never dropping connected players or blocking `content.discard`/`imm.shutdown`/`imm.kick`. Exposes process-unique UUID v4 `boot_id()` for MCP snapshot cache invalidation.
- **Rate Limits, Bounds & Sanitization ([`server/src/rate_limit.rs`](server/src/rate_limit.rs)):** Per-IP connection rate (20/min public), active connection cap (16 public / 64 loopback), account creation cap (5/hr public), failed login cooldown (10 / 5 min → 60s block), API auth failure cooldown (20/min → 60s HTTP 429), tracked IP map cap (4,096), per-connection token-bucket command limiter (20 burst, disconnects after 50 consecutive throttled commands), bounded line reads (`256` pre-auth / `1024` post-auth / `4096` playing), C0/C1 + ANSI stripping (`sanitize_inbound_line`), bounded outbound `ClientSender` queues (256), `MAX_CONTENT_BYTES = 1 MiB`, and symlink escape rejection (`reject_final_symlink`).
- **Staging Overlay & Builder Preview ([`server/src/api/staging.rs`](server/src/api/staging.rs), [`server/src/preview.rs`](server/src/preview.rs)):** Live edits stage to `content/.staging/` + `tombstones.json` with monotonic `STAGING_REVISION`, `HotSafe` vs `RestartRequired` commit classification, SQLite referential-integrity delete checks (`data/src/integrity.rs`), `pending_restart` flag, and isolated `@preview` world builder.
- **Reserved Character Names:** [`content/reserved_names.toml`](content/reserved_names.toml) (`ReservedNamesConfig`: `system`, `imm_only`, `blocked_prefixes`, `creatures`, `custom`) merged with built-in defaults, auto-extracted template IDs/names/words, and dynamic script commands/skills.
- **Character Creation Redesign ([`server/src/login/handlers/creation/`](server/src/login/handlers/creation)):** Multi-step flow with `escape_tags` markup defense, name validation, height/appearance randomization, 4d6-drop-lowest / standard array / 27-point-buy attribute allocation, qualitative race/class descriptions, and `@apikey <key>` telnet login.

### MCP Server — Imm Tools & Simulators

The MCP crate (`mcp/`) exposes **120 tools** over stdio (`rmcp`) to bridge AI agent operations with OxideMUD:

- **Immortal Online Tools (`mcp/src/server.rs`):** Connects to a running game server over `/ws/rpc` via `oxide_ws_rpc::RpcClient` for live immortal operations, player queries, and validated staged `content.write`/`content.delete` calls with per-method RBAC and `confirm: true` on destructive mutations.
- **Gameplay Simulators ([`core/src/simulator.rs`](core/src/simulator.rs)):** 13 real-engine simulation functions plus `validate_content_dag` executed locally in Offline Mode (`mcp/src/handlers/simulation.rs`) or **server-side** over `/ws/rpc` (`simulate.*`, [`server/src/api/sim_rpc.rs`](server/src/api/sim_rpc.rs)) against merged `committed + .staging/` content in Online Mode (capped at `MAX_CONCURRENT_SIMS = 2`, 10s timeout, OOM shedding).

---

## Gameplay Systems Guidance

- **Combat System:** Handles hit rolls, armor class, damage types, resistances, weapon styles (two-handed speed, dual-wield penalties, ambidexterity), weapon speed, critical hits, stances, BAB/saves, and target switching in `core/src/systems/combat.rs` (with secondary overview in [`docs/game_mechanics.md`](docs/game_mechanics.md)). Unarmed attacks use the configurable `UnarmedAttackDef` / `UnarmedAttack` component on both `MobTemplate` and `RaceTemplate` (no synthetic natural-weapon item). PvP `Hit`/`Miss` outcomes deliver to both combatants; room bystanders receive `Hit`, `Killed` (naming the killer and using `outcome.room`), `FleeSuccess` (departure direction + destination arrival), and `FleeFail` broadcasts, while combat `Miss` messages are squelched for room bystanders. Imm+ actors (including while switched into a mob) bypass `ROOM_SAFE` and PvP blocks, except they cannot attack their own parked original body.
- **Corpse & Looting:** Spawns corpses on death with decay timers (30 min player, 5 min mob) and configurable ownership rules (`Public`, `GroupOnly`, `OwnerOnly`, and `Faction` requiring standing ≥ 0). Expired corpses broadcast decay (and spilled-contents notices when items drop) to room occupants.
- **Action Gating, Visibility & Targetability:** Gameplay commands share `require_conscious_action` (`AllowSittingResting` / `RequireStanding`). Centralized visibility and targetability live in `core/src/targeting.rs` (`evaluate_visibility`, `check_targetable`): `Wizin` is evaluated first (levels 1–3 hide from ranks strictly below `N`; Admin `wizin 4` hides from everyone except Admins with `HolyLight` explicitly enabled) and renders `Undetectable`/`Silent` for unqualified observers, mobs, skills, and room/area AoE. Mortal `invisible`, `hidden`, `sneaking`, `ghost`, and `blind` flags compose orthogonally (`BroadcastVisibility::{Named, AsSomeone, Silent}`, fighting exception, `break_stealth_on_move`, `break_stealth_on_combat`). Room display and broadcasts (`move`, `enter`, `say`, `recall`, posture, `preview`, connect/disconnect) route through `broadcast_to_room_perceived`. Player opt-out toggles (`no_resurrect`, `no_follow`, `no_portal`) are enforced by `check_targetable` and bypassed by `Immortal+`. Room display also filters `EXIT_HIDDEN`, `"unlisted"`/`"scenery"` floor items, and `PORTAL_HIDDEN` / `RoomPortalTemplate::room_desc`.
- **Group & Party System:** Managed by `GroupManager` resource. Supports leadership, member roles, loot distribution modes, formations (Line, Column, Wedge, Shield Wall), XP bonuses, and grace periods for disconnects.
- **Unified Skill Model:** All abilities (combat, magic, tech, psionics, crafting, social) are defined as `SkillDef` templates in `content/skills/`. Supports auto-learning, trainer requirements, resource costs, cooldowns, and partial name resolution.
- **Races & Classes:** Fully data-driven via TOML templates in `content/races/` and `content/classes/`. Controls attributes, size, languages, traits, BAB/save progression, auto-skills, stances, and passives.
- **Prestige & Multi-Classing:** Multi-classing tracks per-class levels and applies non-favored class XP penalties. Prestige classes enforce gate prerequisites (`[prestige_gate]`).
- **Experience & Progression:** Cubic XP curve (`level³ × 100`). Automatic level-up awards attribute gains, practice points, BAB/save recalculations, and passive updates. Player death results in XP loss (without de-leveling), corpse creation, and transition to a Ghost state.
- **Training & Practice:** Single `PracticePoints` pool used for both stat increases (`train`) and skill rank upgrades (`practice`) at trainer NPCs.
- **Economy & Shops:** Four-tier decimal currency (copper, silver, gold, platinum). Merc-style NPC shops (`list`, `buy`, `sell`, `value` commands) with deterministic counter-offer haggling driven by charisma and faction reputation, per-shop `buy_types` gates on sellback, runtime stock with a restock cadence, and `price_mods` scaling prices by the player's faction rank. Banking: gold-only per-character bank accounts persisted in SQLite, gated by `banker = true` NPCs in the room (`balance`, `deposit`, `withdraw` commands).
- **Deity System:** Templates in `content/deities/*.toml`. Characters adopt deities subject to class policy (`any`, `none`, `required`, `subset`), granting prayer buffs subject to cooldowns.
- **Crafting & Recipes:** Material consumption, station verification (room flags/entities), difficulty checks, and quality margin scaling.
- **Quests & Factions:** Objective tracking (kill, gather, deliver, explore, escort), reward delivery, and faction standing propagation matrices.
- **Time & Weather Systems:** Independent in-game clock (configurable minutes per game hour, 8 named time periods, seasons) that broadcasts `PeriodChanged` and `SeasonChanged` flavor text to outdoor (`!no_weather`) non-Void rooms only. Data-driven composition weather model (base + modifier, season weights) in `content/weather.toml`: weather rolls **per area** to match `weather_states(zone_id, base, modifier)` persistence, skipping `no_weather` rooms and preferring canonical outdoor rooms (without `exclude_weather` or `additional_weather`) on save, keeping `no_weather` rooms clear on load, and letting room-specific `additional_weather` / `exclude_weather` override or augment area weather. Severe alerts fire for both base and modifier conditions.
- **Telnet & Communication:** Telnet IAC state machine parser (ANSI 16-color, NAWS, UTF-8, Keepalive). Channels (say, tell, shout, emote, ooc, gtell, etc.) and TOML socials (`content/socials.toml`, supporting self-targeting and color tags). `ROOM_SILENT` enforces Diku/Merc-style vocal suppression (blocking speech and verbal casting while permitting non-verbal/physical actions).
- **Session Lifecycle, Linkdead Combat Persistence, Multi-Character Login & In-Game Editor:** `quit` and `shutdown` are registered exact-only (never prefix-matched). Non-Imm+ players cannot `quit` during active combat; if a non-Imm+ player drops TCP mid-combat, their entity remains live with the `Linkdead` component (`[Linkdead]` in `look`) so combat continues. Reconnecting to a `Linkdead` character reattaches seamlessly; otherwise the `game_loop` expires it 15s after combat ends/death or after a 180s hard cap (saving and despawning via `despawn_saved_player_entity`). In-game `quit` returns to Character Selection without disconnecting. `Immortal+` accounts may log into multiple characters concurrently (`active_accounts` holds a `Vec` per account; `active_characters` enforces per-character takeover). Mob possession (`switch`/`return`) transfers registry ownership (`TransferRegistry`), with reverse lookup on `sender()`/`is_connected()` so DMs reach switched staff. Multimodal OLC description edits route through `LineEditorSession` / `EditorTarget` in `server/src/editor.rs`.
- **The Void:** Hardcoded, unmodifiable, always-resident holding room (`system:void`). Seeded by `bin::init::init_world` with `VoidRoom` + `RoomKey("system:void")` + `ROOM_NO_TELEPORT_IN | ROOM_NO_TELEPORT_OUT | ROOM_SILENT`; recreation is guaranteed via `ensure_void_room` so it is never permanently absent. Serves as (a) the character-creation spawn fallback when no content spawn point is valid (`server::login::creation` keeps the Void key un-healed; `finalize_character` places the player there), (b) the recall/home fallback for orphaned positions (`.expect` removed in favor of `ensure_void_room`), and (c) an imm secure-holding area. Core exposes guards in `core::util`: `is_void_room`, `is_staff` (access ≥ Immortal), and `is_void_isolated` (non-staff occupant). Isolation rules are enforced at the command layer: movement (out/in/follow), builder topology (`@dig`/`@link`/`@unlink`/`@portal`/delete/`@set`), recall/teleport (`EffectTemplate::Teleport`), and the `cmd_use` skill gate all reject with _"You cannot do that right now"_; death in the Void does not recall (`core::combat::handle_death` keeps the victim in place). Communication is room-local only: `say`/`emote` are allowed, while tells/reply/whisper/channels/shout/group chat are gated bidirectionally for isolated non-staff via `bin::commands::common` helpers (`void_gags_sending` for outbound, `void_blocks_delivery` for inbound), with staff senders bypassing. System/self feedback (prompts, regen/tick notices, staff `gecho`) is never filtered.
- **Persistence & Content Loading:** Two-tier SQLite persistence in WAL mode (`PRAGMA foreign_keys = ON`, `PRAGMA busy_timeout = 5000`, Unix `0o600` DB permissions) with dirty flushing every 5s, transactional player saves (`save_player_progress`, covering nested containers, custom item instances such as durability/affixes/consumable charges/weapon & armor overrides, stances, and channel preferences), and automated hot backups. Local TOML template hot-reload stays **disabled**: `spawn_hot_reload_processor` (`server/src/server.rs`) hot-reloads only **Rhai scripts**, `motd.txt`, and `banner.txt` via `notify` (ignoring `.staging/`). Live TOML reloads occur exclusively via staged `HotSafe` `content.commit`. Files that fail to parse are reported via startup warnings and `oxide-server --validate-content` preflight checks. A content library with zero usable spawn points is a startup **warning**, not an error — the Void fallback keeps new characters loadable.
- **Zone & Area System:** Areas group rooms into directories (`content/areas/<area_id>/`). Handles doors/locks, area flags, room flags, and automated area resets.
- **spade (Builder TUI):** Terminal tool providing world-building and live-server operations across two implemented modes, with a third planned:
  - **Offline Mode (Implemented):** Full-screen offline content creation (tree sidebar with substring search highlighting, schema-driven structured form editor with framed sub-tables and modals, raw TOML editor, 5-column sortable validation panel, 2-pane 3D BFS map view, cross-category search, script console, and spade logs).
  - **Online Mode (Implemented):** Full-screen online builder and live dashboard connected to a live server via `/ws/spade` and `/ws/rpc` for real-time area editing, player inspection/moderation, and server log streaming.
  - **Client Mode (Planned — Phase 6):** Standalone player MUD client terminal interface (ANSI streaming, scrollback buffer, macros, command history).
  - Features strict overlay input event isolation, floating error tooltips, and persistent notification history.
  - **Connection resilience:** WebSocket drops are auto-recovered with exponential backoff; server sync merges over the working copy so in-memory edits and drafts are never discarded. Unsaved drafts persist to `~/.config/spade/drafts.json` across restarts. Drop reasons and connection transitions feed the footer badge, Notification History, and Spade Logs.
- **MCP Server:** Stdio Model Context Protocol server in `mcp/` exposing content CRUD tools, validation, search, local gameplay simulators, and online `/ws/rpc` immortal tools to AI agents.

---

## Spade UI/UX Design Guide

Styling language for the spade builder TUI and client. The style is modeled on the opencode TUI aesthetic — **rounded borders, chip-style buttons, inline bold titles, and filled (primary-colored) selection** — while retaining spade's existing dark-gray palette rather than adopting opencode's colors. This section defines the standard; `tui/src/theme.rs` is the single source of truth for the token values and style helpers.

### Design principles

- **Keyboard-first, mouse-optional.** Every action reachable by keyboard; mouse (hover, click, wheel) augments, never gates. Overlays capture input strictly (no bleed-through to underlying panes when a palette, dialog, or menu is open).
- **Consistency over novelty.** Components reference semantic tokens, never raw colors. One selected-row treatment, one button language, one border tier across every screen.
- **Calm surfaces.** Dark panels, muted borders, minimal glyph noise. Color is reserved for meaning: primary = focus/action, danger = destructive, warning/positive = state.
- **Terminal safety.** No flicker, bounded allocations, graceful layout at small sizes, and a 256-color fallback for terminals without truecolor.

### Palette & semantic tokens

Tokens are 256-indexed to match the existing appearance exactly. Components must reference the role names, not the raw values.

| Token          | value            | Role                                                                    |
| :------------- | :--------------- | :---------------------------------------------------------------------- |
| `BG`           | black            | main canvas background (screens draw on this)                           |
| `PANEL`        | 236              | panel/chrome surface (menu bar, sidebar, status bar, overlay interiors) |
| `BG_DARK`      | 235              | deepest surface (dashboard gauges)                                      |
| `SURFACE`      | 238              | elevated surface (headers, table rows)                                  |
| `FG`           | white            | primary text                                                            |
| `FG_ON_ACCENT` | 16               | dark text rendered on bright accent fills                               |
| `FG_MUTED`     | 245              | secondary text                                                          |
| `FG_FAINT`     | 242              | de-emphasized text (dimmed overlay)                                     |
| `FG_BRIGHT`    | 250              | emphasized text                                                         |
| `PRIMARY`      | cyan             | focus, selection fill, active border, prompt                            |
| `DANGER`       | red              | destructive actions and errors                                          |
| `DANGER_BG`    | 52               | risk-tinted surface (rows with validation errors)                       |
| `WARNING`      | yellow           | warnings, status messages                                               |
| `POSITIVE`     | green            | success, connected state                                                |
| `POSITIVE_BG`  | 22               | positive-tinted surface (added/success highlight)                       |
| `HOVER`        | 240              | hover / dim highlight                                                   |
| `BORDER`       | 245              | normal border                                                           |
| `BORDER_FOCUS` | cyan (`PRIMARY`) | focused border                                                          |

### App shell layout

Three stacked regions: **menu bar** (1 row: `spade` + `World / View / Help` + centered screen name), **separator**, **main content** (each screen renders `HintBar` at the bottom of `main_area`), and **two-row bottom status bar** (Row 0: metrics left, mode/connection badge right; Row 1: transient status messages). Overlays (command palette, dialogs, record modals, dropdowns, notifications, Spade Logs) render **above** the shell and dim the content behind them (`dim_backdrop`).

Primary navigation exposes 5 core screens (`F1 Entities`, `F2 Map`, `F3 Validation`, `F4 Scripts`, `F5 Live Dashboard`), plus **Spade Logs** as a toggleable overlay/view (`View → Spade Logs`, `Ctrl+P`, or `F6` alias). When Offline or disconnected, `F5 Live Dashboard` presents a centered Connect prompt rather than empty zeroed telemetry gauges. `CommandSidebar` (`Ctrl+B`) is retired in favor of the Menu Bar, `Ctrl+P` Command Palette, and contextual right-click `ContextMenu`.

### Component standards

- **Buttons & ButtonRow:** chip style `Label` with one space padding each side, joined horizontally with two-space gaps (`Button` / `ButtonRow`). **Active** = `PRIMARY` background, dark text, bold; **inactive** = `PRIMARY` text on `BG`; **disabled** = faint text. Destructive-confirm buttons fill with `DANGER` and white bold text when selected; warning actions fill with `WARNING`. Keyboard: `←/→`/`Tab` cycle, `Enter`/`Space` activate the currently focused button, `Esc` cancels, and dialogs default focus to the **safe** option (`Cancel`/`No`).
- **Dialogs & RecordModal:** rounded border, muted (`BORDER`) or tone color (`DANGER` for destructive confirmations), content on `BG`, centered with dimmed backdrop. Title is an **inline bold `PRIMARY` line** (no title-bar strip) above the body/fields, with a right-aligned `ButtonRow` at the bottom. Complex sub-table rows and live-dashboard forms use scrollable `RecordModal`; alerts and confirmations use `Dialog`.
- **Inputs (`TextInput`):** all single-line inputs share one UTF-8-safe editor widget with `>` prompt (`prompt_style`), horizontal clipping, cursor movement/word editing, and consistent `PRIMARY`/`BG` cursor.
- **Tabs & ContextMenu:** section switches (log severity tabs, Form/Raw TOML toggle) use `Tabs`; contextual right-click actions across Entities and Live Dashboard players use `ContextMenu` (Map View uses left-click/keyboard-only interactions so terminal right-click interception never gets in the way).
- **Dropdowns & Checkboxes:** `DropdownList` provides interactive floating select menus (used by `RecordModal` `Select` fields and Map View's Area picker); `Checkbox` renders left-aligned `☑`/`☐` labels without redundant `"True"`/`"False"` text.
- **LogStream & HintBar:** log viewers share one `VecDeque`-backed `LogStream` widget with true scroll pause/resume, `/` live search highlighting, and `ButtonRow` chips; the bottom chrome displays `HintBar` consistently across screens.
- **Selection:** focused/hovered list, tree, table, and palette rows fill with `PRIMARY` (dark text, bold) — one treatment everywhere. The old gray-240 highlighted-row style is retired.
- **Borders:** idle panels use `BORDER`; the pane or field holding focus uses `BORDER_FOCUS`. Rounded corners (`╭─╮`) are required everywhere.
- **Menus, dropdowns, palette, tooltips:** share the rounded-border and filled-selection conventions; tooltips keep their severity coloring (`DANGER` for TOML errors, `WARNING` for validation warnings) on the border and title.
- **Forms:** inline scalar editing uses `▸` focus markers in `PRIMARY`, validation errors in `DANGER` with `⚠` prefix, and read-only values in `FG_MUTED`; structured multi-field row editing opens `RecordModal`; raw TOML mode (`Ctrl+E`) stays synced on save.
- **Status bar & mode badge:** mode badges (offline, or online with `connecting`/`connected`/`disconnected` states) keep their existing semantic colors (`POSITIVE`, `WARNING`, `DANGER`) measured by Unicode display width; transient status messages render in `WARNING`.

### Interaction conventions

- **Strict Navigate vs Edit modes:**
  - **Navigate mode** (trees, tables, map, dashboard): `Tab`/`Shift+Tab` cycle focus between panes; arrows / `j`/`k` navigate; `Enter` edits/opens; `/` searches; `?` opens contextual help; `F1`–`F5` (`F6` alias for Spade Logs) switch screens.
  - **Edit mode** (active inline field, `TextInput`, `RecordModal`, multiline box, `RawTomlEditor`, `ScriptConsole` editor): 100% of printable characters and cursor keys belong to the editor — bare shortcuts (`?`, `k`, `j`, `n`, `d`, `Space`) never fire mid-edit. Only `Esc` (exit/cancel), `Ctrl+S` (save), `Ctrl+Enter` (commit multiline/modal), and `Ctrl+P` (palette) escape.
- **Mouse:** click selects/focuses, double-click opens, right-click opens `ContextMenu`, wheel scrolls; hover highlights interactive rows only when no overlay owns focus and **never changes keyboard focus**. When any modal or overlay is active, it captures 100% of keyboard and mouse events (no bleed-through to the menu bar or underlying panes).

### Implementation status

`tui/src/theme.rs` (exported as `spade::theme`) is the single source of truth for the tokens and style helpers (`panel_style`, `canvas_style`, text helpers, `selected_row`, `edit_cell`, `chip_style`, `variant_fg`, `border_danger`, border helpers, `button_style`, `dialog_border_color`, `prompt_style`). All components and screens consume these tokens per the standards above; the only remaining raw colors are the syntax highlighter (TOML editor / script editor / file-browser preview tokens) and the `CoreColor` display mapping in the entities preview, both intentionally real-color. Spade's `docs/` user guides describe _usage_ only — this section owns the _visual contract_.

---

## Roadmap & Future Features

The following sections track implemented milestones alongside planned/future specs.

### 1. Item Durability, Containers & Consumables (Implemented)

- **Implemented:** `Durability` component/template, combat wear (`degrade_combat_durability` for weapons & armor), broken armor/shield AC skip (`current == 0`), `repair` command (inventory + equipped items, including `station:forge`), DB durability persistence, nested container content persistence across logout/restart, `ItemContainer`/`DrinkContainer` open/close/lock/unlock interactions, and `quaff`/`recite`/`zap`/`eat`/`drink`/`fill` commands (with multi-word targeting, script execution, and depletion handling).

---

### 2. Protocol Expansion Path (Phase 6 Specs)

#### GMCP (Planned)

Structured JSON over telnet subnegotiation (IAC SB GMCP ... IAC SE).

- **Modules:** Core (hello/supports), Room (Info), Char (Info/Skills/Inventory/QuestList), Comm (Channel), MGK (Target/Spell).
- Opt-in per client during negotiation.

> note: a user is requesting a custom GMCP feature:
> Hey, I've been thinking about it, and I'd really like to be able to tell what GMCP packages are being offered by by servers.
> [12:45 PM]Rahjiii 🗿: The GMCP protocol as originally defined, has the Core.Supports.Set function that the client uses to inform the server about what packages the client can support, but there is no corresponding message to let the server inform the client about what packages the servers supports.
> [12:47 PM]Rahjiii 🗿: I think the missing message could be solved by having the Server send its own Core.Supports.Set message listing the packages that it can offer.
> [12:48 PM]Rahjiii 🗿: Its already a well defined message, and it doesn't appear to break anything if the server sends it.
> [12:50 PM]Rahjiii 🗿: My goal is to be able to collect and make available raw real-world GMCP package deployment data, like I already do with TELOPT data, a-la https://lociterm.com/telnetsupport.json .
> [12:51 PM]Rahjiii 🗿: Would any game server operators be willing to add a server-generated Core.Supports.Set message at the start of GMCP to test it out?
> [12:51 PM]Rahjiii 🗿: Or is there maybe a better way to do this that I'm not seeing?
> [12:52 PM]xnimrodx: I would appreciate that sort of a data set.
> [12:57 PM]Rahjiii 🗿: And to be clear, all I am proposing is that the game server should send one message stating exactly which gmcp packages it supports, right after accepting the GMCP telopt, in the same format that the client sends its own. ex:
> Core.Supports.Set [
> "loci.clihelper 1",
> "client.media 1",
> "loci.hotkey 2",
> "loci.menu 1",
> "char.login 2"
> ]
>
> would there be any reason we couldn't implement something like this? is there a better way to do it?

#### MXP (Planned)

Clickable links, entities, and status gauges formatted as XML tags (`<send>`, `<a>`, `<img>`, `<!ENTITY>`).

- Locked protocol requiring initial `<VERSION>` exchange before activation.

#### Protocol Feature Status

- **Implemented:** Telnet (line mode), ANSI 16-color, NAWS, UTF-8, REST API, WebSockets (`/ws/spade`, `/ws/rpc`).
- **Planned / Incomplete:** Native TLS/ACME/dev-cert serving in `server/src/api/`, `/ws/play` game session wiring, 256-color (MTTS negotiation), GMCP, MXP, MCCP, MSSP.

---

### 3. LPC Mudlib Importer Specification (Post-1.0, Low Priority)

Outline for an offline transpiler and runner architecture (`lpc-to-oxide`) to convert legacy LPC mudlibs (rooms, items, NPCs, base objects) into TOML data templates and Rhai scripts.

#### Architecture Specifications:

1. **Stateful Object State Mapping:**
   - Add an in-memory `DynamicState` component (`HashMap<String, Dynamic>`) to the ECS.
   - When modified by scripts, flag the entity as `Dirty` for flush during the 5-second `DirtyFlush` maintenance tick.
   - Expose `self.get_state("key")` and `self.set_state("key", value)` to Rhai.

2. **Dynamic Commands (`add_action`):**
   - Add an `ActiveCommands` component to characters.
   - When entering rooms or equipping items, register dynamic command verbs.
   - Match verbs in `server/src/cmd.rs` using prefix matching, with engine built-in commands taking precedence.

3. **Pre-Movement Interception (`on_before_exit`):**
   - Implement `on_before_exit` hook run by `systems::movement` on room entities and NPCs.
   - Returning `false` or calling `cancel_move` aborts room transitions.

4. **Code Reuse & Inheritance:**
   - Flatten inheritance hierarchies during transpilation or generate Rhai `import` statements (e.g. `import "std/room" as room;`).

5. **Delayed Events & Heartbeats (`call_out`):**
   - Implement `ScriptTimerManager` resource in the ECS world to track delayed/recurring tasks on the 250ms Player State tick.

6. **Transpiler Pipeline:**
   - **Phase 1 (Preprocessing):** C-preprocessor pass with `--include-dir` to resolve macros and `#ifdef` conditionals.
   - **Phase 2 (Static Extraction):** Parse static setter calls (e.g. `set_short`, `set_long`) to generate TOML templates.
   - **Phase 3 (Behavior Transpilation):** Convert LPC callbacks (`init`, `hit_callback`) and efuns (`write`, `say`, `destruct`) into Rhai script functions.

---

### 4. Content Format Versioning & Migration (Implemented; v2+ Extensions Planned)

**Problem:** The TOML template format is implicitly versioned by the engine binary that parses it. Early versions will introduce breaking changes to template fields and `server.toml` keys; today such changes surface only as parse failures at load time, with no in-file signal of which engine version a content tree targets.

**Current state (implemented):**

- **Format & config versions:** [`core/src/content_version.rs`](core/src/content_version.rs) defines `CURRENT_FORMAT_VERSION = 1` and `CURRENT_CONFIG_VERSION = 1`. Every template file accepts an optional top-level `format_version` integer (absent = legacy `0`, compatible with `1`). Files with `format_version > 1` or non-integer values fail loudly as `ContentLoadError` entries; `server.toml` validates `config_version` similarly and emits warnings for unknown top-level keys or legacy `server_*` aliases.
- **Loader & preflight:** The loader never silently drops content: parse and version errors are logged as `tracing::warn!` at startup and reported by `oxide-server --validate-content` alongside `TemplateRegistry::validate()` cross-reference rules, exiting `0` (clean) or `1` (any error) without opening the database or binding ports.
- **Content migration CLI:** `oxide-server [--base-dir <dir>] --migrate-content [--write]` (or `just migrate-content [--write]`) upgrades templates and `server.toml` to the current version (including `server_*` → `realm_*` renames) using `toml_edit` to preserve comments and formatting, defaulting to dry-run and refusing to downgrade higher versions.
- **Database migrations:** The SQLite schema is versioned via the `schema_version` table with sequential, guard-checked migrations in `data/`.

**Future extensions (for breaking v2+ releases):**

1. **Versioned template enums:** Retain prior shapes as versioned deserializable structs (`ItemTemplateV1` → `ItemTemplateV2`) or in-memory `upgrade_table_in_memory` transforms in `content_version.rs` when breaking field changes ship.
2. **Compatibility window:** Support loading the current format plus at least one prior format version per category, giving operators a one-release grace window to run `migrate-content --write`.

**Interaction with deployments:** The deploy flow stages new binaries + `content.default/` without touching the live `content/` dir. Operators run `oxide-server --validate-content` against the live content with the new binary before rebooting; if a breaking format change ships, the release notes must say so and the migration tool is run during the maintenance window before cutover.

---

### 5. Spade Live Dashboard Enhancements

Live operations capabilities in Spade Live Dashboard (`F5`):

- **Studio Bridge (Implemented):** Jump to Room in Map View, Inspect Room Template in Entity Editor, and interactive Teleport modal with `Tab` room key auto-completion from the loaded `TemplateRegistry`.
- **Live Operations Panes & Banners (Implemented):** Conditional Shutdown/Restart countdown banner with `imm.cancel_shutdown`, conditional Staging banner, tabbed right pane (`Players` | `World & Areas` | `Staging`), enriched live player status chips (`LD`, `⚔`, `W1`–`W4`, `MOB`), active combats strip, per-area weather/population breakdown, `content.status`/`content.commit`/`content.discard` controls, and expanded Character Inspector combining `imm.stat` + `player.state`.
- **Integrated Immortal Command Bar (Implemented):** Bottom `:` prompt with `Up`/`Down` history recall dispatching staff commands directly over `/ws/rpc`.
- **Switchable Sparkline (Implemented):** Cycles between `Tick Drift (ms)`, `Commands / min`, and `CPU (%)` (`m` key or click).
- **Subsystem Profiling (Planned):** Additional telemetry for Rhai script execution latency, WAL sync latency percentiles, and network packet dispatch rates.

---

### 6. Development Roadmap Summary

- **Phase 0–3 (Core Engine & Content Baseline) ✓:** Cargo workspace, ECS, TCP/Telnet, Login/Char creation, combat, items, mobs, skills, races, classes, durability baseline.
- **Phase 4 (Advanced Gameplay) ✓:** Crafting, quests, factions, prestige, multi-classing, spells, economy, regeneration, time & weather.
- **Phase 5 (OLC, Tooling & REST API) ✓:** Online `@` commands, zone management, schema migrations, hot backup, Rhai hot-reload + script test framework, spade offline & online builder, REST API & `/ws/spade` + `/ws/rpc` WebSocket endpoints, MCP server with 13 simulators & online IMM tools.
- **Phase 6 (Protocol Expansion & spade MUD Client):** Native TLS/ACME serving, `/ws/play` game session wiring, MTTS 256-color, GMCP, MXP, MCCP, MSSP, and spade Client Mode. _(In Progress / Planned)_
