# Architecture — OxideMUD Engine

## Overview

OxideMUD is a modern DIKU-style MUD engine written in Rust (edition 2024). It is event-driven, ECS-based, terminal-first, and built around strict driver/content separation: networking, ECS simulation, persistence, and scripting runtime support live in Rust crates, while gameplay content and world rules live in TOML templates and Rhai scripts under `content/`.

- **Tech Stack:** Rust, Tokio, `hecs` (ECS), `rusqlite` (SQLite WAL), `Rhai` (scripting), `axum` (HTTP/WS), `ratatui` (`spade` TUI), `rmcp` (MCP).
- **Source of Truth:** Rust source code and `content/` TOML templates are the sole source of truth for exact schemas, formulas, and behavior. Files in `docs/` are human-facing manuals for operators, staff, and builders.

---

## Workspace & Dependency DAG

```
oxidemud/
├── Cargo.toml     # Workspace root
├── core/          # ECS components, systems, rules, resources, templates, formatting, simulators
├── server/        # Network layer, telnet parser, command dispatch, login flow, HTTP/WS API
├── data/          # Persistence layer (SQLite schema, queries, WAL, migrations, integrity checks)
├── scripting/     # Rhai engine integration, sandboxing, bridges, and simulation test harness
├── bin/           # Executable server entrypoint (oxide-server), CLI, init, built-in commands
├── tui/           # spade terminal world builder & live operations dashboard
├── mcp/           # Model Context Protocol server (embedded HTTP & standalone stdio CLI)
└── ws-rpc/        # Shared JSON-RPC 2.0 framing & WebSocket RPC client
```

### Dependency DAG

- `core` and `ws-rpc` have no workspace dependencies.
- `data` and `scripting` depend on `core`.
- `mcp` depends only on `core` (`transport-io` default; `http-server` optional).
- `server` depends on `core`, `data`, `ws-rpc`, and `mcp` (`http-server`, no default features).
- `bin` (`oxide-server` binary) depends on `core`, `server`, `data`, and `scripting`.
- `tui` (`spade` binary) depends on `core`, `scripting`, and `ws-rpc`.

`content/` sits outside the workspace crates as a runtime disk directory.

---

## Core Engine Patterns

### State Machines

Major stateful subsystems use explicit state enums (`CombatState`, `AiState`, `PlayerState`, `LoginState`) in [`core/src/systems/`](core/src/systems) and [`server/src/login/`](server/src/login). Transition functions validate requested changes, update ECS components directly, and return typed outcome or transition values (such as `CombatOutcome`, `TimeEvent`, or transition tuples) to server dispatchers. Invalid transitions fail cleanly or return error messages without side effects.

### Game Loop & Scheduler

Runtime concurrency splits into two Tokio layers:

1. **Connection Loop ([`server/src/server.rs`](server/src/server.rs)):** Accepts TCP connections via `tokio::select!` and spawns per-client handler tasks.
2. **Game Loop ([`server/src/game_loop.rs`](server/src/game_loop.rs)):** Background loop driving periodic systems via `tokio::select!` intervals:
   - **Player State (`250ms`):** Stun and cast timer decay, pending cast completion, and pulse-drift telemetry.
   - **Skill Decay (`1s`):** Cooldown and temporary effect duration decrements.
   - **Room Pulse (`2s`):** Executes room-attached Rhai pulse scripts (`run_room_pulse`) using per-room intervals bounded by `rules.toml`.
   - **Combat & AI (`rules.combat.pulse_secs`, default `2s`):** Combat hits/damage, NPC AI pulses, stances, and group formation effects.
   - **Maintenance (`5s`):** Dirty player saves, corpse decay broadcasts, skill-gate checks, group cleanup, linkdead expiration, shop restocking, area resets, plus hourly off-thread log pruning and SQLite hot backups (`spawn_blocking`).
   - **Set Bonus (`10s`):** Reconciles equipped item set bonus thresholds.
   - **Time Advance (`config.time.real_minutes_per_game_hour`):** Advances the in-game clock and broadcasts period/season flavor to outdoor non-Void rooms.
   - **Weather (`rules.world.weather_tick_secs`, default `5m`):** Rolls per-area weather transitions honoring `no_weather`, `exclude_weather`, and `additional_weather`.
   - **Big Tick (`rules.regen.tick_min_secs..=tick_max_secs`, default `30–90s`):** Resource pool regeneration, bleedout checks, and prompt broadcasts.

### Command Dispatch Order

[`server/src/cmd.rs`](server/src/cmd.rs) resolves player input in priority order (built-in handlers live in [`bin/src/commands/`](bin/src/commands)):

1. **Contextual Entity Commands (`EntityCommands`):** Commands attached to rooms, items, or NPCs.
2. **Player Aliases (`Aliases`):** Per-character shortcuts (case-insensitive, single-level, non-recursive; `alias`/`unalias` are reserved).
3. **Dynamic Script Skills (`DynamicSkillRegistry`):** Rhai-registered custom abilities and commands.
4. **Static Engine Commands (`CommandDispatch`):** Built-in Rust handlers (case-insensitive; `quit` and `shutdown` are exact-only).

### Scripting & Decoupling

Core engine systems never hardcode skill or spell IDs. Instead, scripting integrates through:

- **Condition-Driven Expiration:** `EffectExpireCondition` cleans up active script effects on generic transitions (e.g., exiting combat, changing stances).
- **Implicit Context & Trait Bridges:** Thread-local guards pass execution context safely into Rhai; `ScriptingBridge` and `MessageOutputBridge` decouple `core` from runtime compilation and packet I/O.
- **Hook Categories:** Triggers, combat (`on_combat_hit`, `on_combat_damage`, `on_combat_round`), regen (`on_regen_tick`), economy (`on_haggle`), NPC AI (`on_ai_pulse`), rooms (`on_room_pulse`), speech (`on_say`), skill use (`on_use`), quests, and entity commands.
- **Hot-Reload & Script Testing:** File watching hot-reloads only Rhai scripts, `motd.txt`, and `banner.txt` (ignoring `.staging/`). [`scripting/src/bindings/simulation.rs`](scripting/src/bindings/simulation.rs) provides an isolated ECS harness for co-located `test_*` functions and `//#test` blocks.

---

## Server, API & Tooling

### Configuration & Lifecycle

- **Single Base-Directory Anchor:** `--base-dir` / `-B` (default: cwd) anchors every server path using fixed conventions (`server.toml`, `content/`, `content/motd.txt`, `content/banner.txt`, `data/mud.db`, `data/backups/`, `logs/`). Do not reintroduce per-path CLI flags or `[content].path` overrides.
- **Config Split:** `server.toml` holds operational settings (network, API, WebSockets, logging, time, shutdown) loaded once at startup; [`content/rules.toml`](content/rules.toml) holds world gameplay rules. CLI flags are `--host`, `--port`, `--base-dir`, `--validate-content`, `--migrate-content`, `--write`, `--version`, and `--help`.
- **Logging:** `RUST_LOG` overrides `[logging].log_level`, applied uniformly across stdout, rolling log files, and the Spade log stream.
- **Shutdown Coordinator:** [`server/src/shutdown.rs`](server/src/shutdown.rs) is the single source of truth for immediate shutdowns, epoch-cancellable announced countdowns (shared by console, in-game `shutdown`, REST/RPC/MCP, and `SIGUSR1`), and the console-only `wipe world [--keep <categories>]` shutdown-then-wipe lifecycle (drains connections, game loop, and API server without final saves before transactionally wiping world/character DB tables and non-kept content subdirectories).
- **Sessions & Possession:** Mortal duplicate logins take over via `ConnectionRegistry` (internal lifecycle systems never invoke `imm.*`). `Immortal+` accounts support concurrent multi-character login. Non-staff TCP drops during combat leave a `[Linkdead]` entity alive until post-combat grace or the hard cap expires. In-game `quit` returns to character selection. `switch`/`return` transfers registry ownership for mob possession. Multiline OLC description edits route through [`server/src/editor.rs`](server/src/editor.rs).

### Network, API, WebSockets & MCP

- **Telnet:** IAC state-machine parser ([`server/src/telnet/`](server/src/telnet)) supporting line mode, ANSI 16-color, NAWS, `TERMINAL_TYPE`, UTF-8, and `@apikey` login.
- **HTTP/WS Listener ([`server/src/api/`](server/src/api)):** `axum` server protected by scoped Bearer API keys and per-route/method RBAC:
  - **REST:** `/api/players`, `/api/character/{name}`, and 18 `/api/imm/*` administration routes (`64 KiB` body cap).
  - **`/ws/spade`:** Spade builder telemetry and live log stream (`spade` scope + `Immortal+`).
  - **`/ws/rpc`:** JSON-RPC 2.0 bridge (`oxide-ws-rpc`) for live queries, `imm.*` (including `imm.cancel_shutdown`), staged `content.*` (including the atomic `content.rename_area`, which shares `oxide_core::area_rename` with offline spade), and server-side `simulate.*` against merged committed + `.staging/` content. Destructive mutations require `confirm: true`.
  - **`/mcp`:** Embedded stateless Streamable HTTP MCP server (`rmcp`, configured under `[api.mcp]`) with Host-header DNS rebinding validation and per-caller RBAC propagated in-process to `ws_rpc`. Primary live-server interface for AI agents.
  - **`/ws/play`:** **Planned** — not yet mounted.
  - **TLS:** `[api.tls]` configuration and the non-loopback plain-HTTP refusal guard exist, but native TLS/ACME/dev-cert serving is **not yet implemented**; terminate TLS via a reverse proxy and configure `[api] trusted_proxies` if forwarding client IPs.
- **MCP Tooling ([`mcp/`](mcp)):** Exposes **126 tools** covering content CRUD, validation, search, live `imm_*` administration, and **13 real-engine gameplay simulators** ([`core/src/simulator.rs`](core/src/simulator.rs)) plus `validate_content_dag`. Runs in-process at `/mcp` (Streamable HTTP) or via standalone stdio `oxide-mcp [content_path]` (Offline Mode against local `content/`).

### Persistence, Staging & Content Versioning

- **SQLite Persistence:** Two-tier WAL-mode SQLite (`foreign_keys = ON`, `busy_timeout`, Unix `0o600` file permissions) with sequential `schema_version` migrations, 5-second dirty flushing, transactional player saves (including nested containers and custom item instance state), and hourly hot backups.
- **Staged Live Content:** Local `.toml` hot-reload is intentionally disabled. Live edits via MCP, `/ws/rpc`, or `@preview` stage into `content/.staging/` (with tombstones, monotonic revision, and SQLite referential-integrity delete checks in [`data/src/integrity.rs`](data/src/integrity.rs)) until published via validated `content.commit`, classified as `HotSafe` (hot-swap) or `RestartRequired` (`pending_restart` flag).
- **Content Versioning:** [`core/src/content_version.rs`](core/src/content_version.rs) tracks `format_version = 1` and `config_version = 1`. Parse and version errors fail loudly at startup and via `oxide-server --validate-content`. `oxide-server --migrate-content [--write]` performs comment-preserving upgrades via `toml_edit`.

### Security & Hardening

- **OOM Guard ([`server/src/memory.rs`](server/src/memory.rs)):** Samples host and cgroup RAM minus OS headroom, dynamically sizing Argon2 concurrency (`spawn_blocking`) and shedding heavy work (new TCP accepts, auth hashing, `content.write`, `simulate.*`) without dropping connected players or blocking `content.discard`, `imm.shutdown`, or `imm.kick`. Also exposes a per-boot UUID for MCP snapshot cache invalidation.
- **Input, Rate & Filesystem Limits ([`server/src/rate_limit.rs`](server/src/rate_limit.rs)):** Per-IP (IPv6 `/64`-bucketed) connection, active-socket, account-creation, login-failure, and API-auth cooldown limits (honoring `CF-Connecting-IP` / `X-Forwarded-For` only from `[api] trusted_proxies`); per-connection command token buckets; bounded pre/post-auth line reads; C0/C1 + ANSI ingress stripping; chat markup sanitization; bounded outbound client queues; content size/depth caps; symlink-escape and dotfile rejection.
- **Reserved Names:** [`content/reserved_names.toml`](content/reserved_names.toml) merges curated blocks with built-in defaults, template identifiers, and dynamic script skill names.

---

## Gameplay Systems Overview

- **Rules & Templates:** All game content lives in TOML templates under `content/`, governed by [`content/rules.toml`](content/rules.toml) (`GameRules`).
- **ECS & Resource Pools:** Components cover spatial rooms/exits/portals, characters, items/equipment/durability/containers/consumables, and resource pools. `Health`, `Mana`, and `Stamina` are fully wired; `Energy` and `Psi` are **partial** (core components + regen/skill-use/score/simulators only — not created on characters, persisted in SQLite, or configured in `rules.toml`).
- **Combat, Death & Recovery:** Handles hit rolls, AC, damage types, resistances, weapon styles/speeds, unarmed definitions, stances, BAB/saves, PvP/safe-room gating, combat durability wear & repair, and corpse decay/looting. Death mode is configurable (`ghost` vs. `temple_respawn`) with XP refund tiers, reclaim grace, resurrection sickness, durability penalties, and optional ghost speech garbling.
- **Progression, Races, Classes & Skills:** Supports `build_scaled` or `curve` XP, separate `TrainPoints`/`PracticePoints` (or unified pool), ROM-style skill/spell groups with improve-by-use, unified `SkillDef` abilities, multi-classing, and prestige gates. Race `languages` is currently **metadata-only**. Race templates support `age_min` and partial `[appearance_bounds]` with explicit `*_default` overrides and optional `allowed_hair_styles`, validated in `TemplateRegistry::validate()`. Character creation uses simplified ambiguity-aware trie matching (`oxide_core::trie::trie_match_name`) across race, class, gender, alignment, deity, skill/group, appearance option, spawn, stat, and edit-section inputs.
- **Shutdown/Restart Lockout & Notices:** `[shutdown] login_lockout_mins` (default `5`, `0` disables) blocks non-Immortal logins, signups, and world entry during the final window (Immortals+ granted with a notice; in-progress character creation persists before disconnecting). Post-MOTD greeting and `motd` commands show pending countdown warnings (plus the Immortal-only restriction line when locked). Countdown completion preserves `SHUTDOWN_KIND` without racing reset, `request_immediate_shutdown` is idempotent, and `ConnectionRegistry::close_all_sessions` deduplicates channels so clients receive one final `[Server]` notice before disconnect.
- **Visibility, Targetability & The Void:** Centralized in [`core/src/targeting.rs`](core/src/targeting.rs). `Wizin` (0–4) evaluates before `HolyLight` and composes with stealth, invisibility, blindness, and ghost state; `no_follow`, `no_portal`, and `no_resurrect` opt-outs are enforced (`TargetAction::Resurrect` → `TargetDenyReason::NoResurrect`, bypassed by self and `Immortal+`). `system:void` is an always-resident spawn/recall fallback and isolation room bypassed only by `Immortal+`.
- **Economy, Crafting & World Systems:** Four-tier currency, NPC shops (haggling, restock, faction pricing), and gold banking; crafting/recipes; quests (`Kill`, `Gather`, `Deliver`, `Explore`, `Talk` — no `Escort`); factions; groups & formations; deities & prayer; independent clock & per-area weather; channels, socials, aliases, and reports; zones/areas, resets, and doors (exit `key_id` cross-validated against item templates).
- **Spade Builder TUI:** Offline Builder and Online Builder/Live Dashboard are implemented (auto-reconnect with exponential backoff, persistent unsaved drafts, studio bridge, staging controls, immortal command bar, and switchable sparkline). Client Mode is planned.

---

## Spade TUI Design Contract

[`tui/src/theme.rs`](tui/src/theme.rs) is the single source of truth for Spade's 256-indexed dark-gray palette and style helpers; [`docs/spade_manual.md`](docs/spade_manual.md) covers user-facing screens and keybindings.

- **Visual Language:** Opencode-inspired surface hierarchy (`BG` → `BG_DARK` → `PANEL` → `SURFACE`), borderless CMS canvas with left accent rails (`▎`), hairline dividers, rounded borders (`╭─╮`) reserved for floating overlays, chip-style buttons (safe default focus on dialogs), inline bold titles, and filled `PRIMARY` selection. Shared components include `FormField`, `CollectionList`, `MetricStrip`, fuzzy-searchable `DropdownList` (via `components::fuzzy`), `Tabs`, `Checkbox`, `Chip`, `RecordModal`, and `TextEditorModal`. Components use semantic tokens only; raw colors are restricted to syntax highlighters and MUD `CoreColor` previews.
- **Interaction Invariants:** Keyboard-first, mouse-optional (hover never steals keyboard focus). Strict **Navigate vs. Edit** separation ensures bare shortcuts never fire while editing text. Modals and overlays dim the backdrop and capture 100% of input.
- **App Shell:** Top menu bar (`World / View / Help`), 5 core screens (`F1 Entities`, `F2 Map`, `F3 Validation`, `F4 Scripts`, `F5 Live Dashboard`) plus toggleable `Spade Logs` overlay, per-screen `HintBar`, and a 2-row bottom status bar.

---

## Implementation Status & Roadmap

> **Definition of Complete:** A subsystem is marked **Complete** only when fully implemented end-to-end (core logic, commands/tooling, persistence, and validation) — not merely when a session of work on it wraps up.

### Complete

- Core ECS, game loop & `rules.toml` engine
- TCP/Telnet baseline (line mode, ANSI 16, NAWS, `TERMINAL_TYPE`, UTF-8)
- Auth, character creation & session lifecycle (linkdead, multi-char staff, `switch`/`return`, multiline editor)
- Progression, skill/spell groups, multiclassing & prestige
- Combat, durability, containers & consumables
- Configurable death/ghost/temple recovery
- Economy, shops, banking & crafting
- Quests (`Kill`, `Gather`, `Deliver`, `Explore`, `Talk`), factions, groups & deities
- Time & per-area weather
- Visibility (`Wizin`/`HolyLight`/stealth) & The Void
- Rhai scripting, hooks, hot-reload & `test_*` simulation harness
- SQLite WAL persistence, migrations & hot backups
- Staging overlay & `@preview`
- REST, `/ws/rpc`, `/ws/spade`, embedded `/mcp` & stdio `oxide-mcp` (126 tools, 13 simulators)
- OOM & rate-limit hardening
- Content format v1 versioning & migration CLI
- Spade Offline/Online Builder & core Live Dashboard

### Partial

- **Resource Pools:** `Energy` and `Psi` are core-only (missing char creation, SQLite persistence, and `rules.toml` config).
- **Race Languages:** Template field only; no proficiency or translation mechanic.
- **Staff Commands:** Missing `ban`/`unban`, `freeze`/`unfreeze`, `@restore`, `@clone`, and `wizlock`.
- **API/WS TLS:** Config and non-loopback guard exist; native TLS/ACME/dev-cert serving is not wired.
- **Content Versioning:** v1 complete; v2+ multi-version loader compatibility window deferred until a breaking schema ships.
- **Spade Live Dashboard:** Core ops complete; subsystem profiling (Rhai latency, WAL sync percentiles, packet rates) planned.

### Planned

- **`/ws/play`:** WebSocket game session transport.
- **Protocol Expansion:** MTTS / 256-color, GMCP (core/room/char/comm modules, plus optional server-sent `Core.Supports.Set` package advertisement), MXP, MCCP, MSSP.
- **Spade Client Mode:** Integrated player MUD client (ANSI stream, scrollback, macros, profiles).
- **Post-1.0 LPC Importer:** Low-priority offline `lpc-to-oxide` transpiler with dynamic script state and delayed timers.

### Roadmap

1. **Close Partial Gaps:** Wire `Energy`/`Psi` persistence and config, and implement remaining staff moderation/admin commands (`ban`/`unban`, `freeze`/`unfreeze`, `@restore`, `@clone`, `wizlock`).
2. **Transport Security & Protocol Expansion (Phase 6):** Native TLS/ACME serving, `/ws/play` game session wiring, MTTS 256-color, GMCP, MXP, MCCP, and MSSP.
3. **Spade Client Mode & Profiling:** Standalone player MUD client mode plus Live Dashboard subsystem profiling.
4. **Post-1.0:** Versioned template compatibility window for breaking v2+ schemas, and the offline `lpc-to-oxide` mudlib importer.
