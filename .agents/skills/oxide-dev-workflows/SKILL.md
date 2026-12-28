---
name: oxide-dev-workflows
description: >-
  Guides build, lint, test isolation, and MCP/staging development workflows in
  the OxideMUD Rust workspace. Use when building, testing, linting, editing
  content tools in oxide-mcp, or modifying OLC/staging/preview behavior in
  oxide-server and oxide-bin.
---

# OxideMUD Development & MCP/Staging Workflows

## Toolchain & Scoped Verification

1. Always run Cargo with working directory `oxidemud/` (not `--manifest-path` from a parent directory) so `rust-toolchain.toml` pins the required `rustc` version (`1.101`).
2. Inside the sandbox, pass `--offline` to Cargo commands.
3. Prefer fast scoped checks over full workspace test runs (per `AGENTS.md`, `lefthook` handles staged crate tests on commit):
   - Typecheck: `cd oxidemud && cargo check -p <crate> --offline`
   - Targeted tests: `cd oxidemud && cargo test -p <crate> <test_filter> --offline`
   - Content preflight: `cd oxidemud && cargo run -p oxide-bin --offline -- --validate-content`
   - Lint matching `just lint`: `cd oxidemud && cargo clippy --workspace --offline -- -D warnings`
   - Extra `--all-targets` lint (clean crates): `cd oxidemud && cargo clippy -p oxide-mcp -p oxide-data --all-targets --offline -- -D warnings`
   - Note: `cargo clippy --workspace --all-targets -- -D warnings` is clean as of Pass 2; run it when modifying test modules too.
4. **Pre-commit & Commit-msg Hooks (`lefthook`):** Commits run `just fmt` (`cargo fmt --all` + `dprint fmt`), `just lint`, `just test-staged {staged_files}`, and `cog verify` (requiring `type(scope): summary`). After editing Rust files, run `cargo clippy --workspace --offline -- -D warnings` once before committing to catch lints (e.g. `useless_conversion`, `type_complexity`) without waiting on a failed hook cycle. Check `git status` and stage only task-relevant files so `dprint`/`test-staged` stay scoped and unrelated working-tree edits are never swept in.
5. The Cargo package name for `tui/` is **`spade`** (not `oxide-tui`). Run `cargo test` commands sequentially rather than in parallel to avoid Cargo `target/` lock contention.
6. Avoid calling `.trim().split_whitespace()` — `cargo clippy -- -D warnings` flags `clippy::trim_split_whitespace`; call `.split_whitespace()` directly.
7. **Validation-first audit hardening:** When a content audit uncovers invalid template values or dangling cross-references that silently fail at runtime, add the check to `TemplateRegistry::validate()` (fatal) or `validate_warnings()` (advisory) in `core/src/templates/registry.rs`, then align `spade` dropdowns/validators, `oxide-mcp`, and `docs/builder_manual.md` in the same session.

## `oxide-mcp` Development Rules

- **Stdio hygiene:** Never write logs to `stdout`; `tracing-subscriber` and diagnostics MUST target `stderr`.
- **Comment- & version-preserving TOML edits:** Patch existing TOML files with `toml_edit::DocumentMut` so comments and `format_version` remain intact; validate modified documents against `oxide-core` parsers (such as `parse_versioned_toml`) before writing.
- **`rmcp` `ServerHandler` & annotations:** Use `#[tool_router]` with a stored `ToolRouter<Self>`, `#[tool_handler(router = self.tool_router)]`, `#[tool(..., annotations(...))]` hints (`read_only_hint`, `destructive_hint`, `idempotent_hint`, `open_world_hint`), and non-idempotent exclusion in `is_idempotent_rpc` for mutating RPCs (`content.write`, `content.delete`, `content.commit`, `content.discard`, non-stat `imm.*`).
- **Offline vs. Online parity:** Route content reads/writes through `HandlerContext` (`content.snapshot` + `revision` caching online; atomic local `.tmp` + rename offline) so tools and `oxide://` resources behave identically in both modes.

## Staging, Preview, & Test Isolation

- **Staging order for linked rooms (`@dig` / `link_rooms`):** Stage newly created room TOMLs _before_ updating the linking room's `[exits]`, because `stage_write_sync` validates the merged tree on every write and rejects exits targeting missing rooms.
- **Lock ordering for Builder Preview:** Acquire locks strictly in `world -> registry -> PREVIEW` order; `execute_preview_command` and `reload_preview` must never lock `WORLD` or `ConnectionRegistry`, and never hold `std::sync::Mutex` across `.await`.
- **Global state in tests:**
  - Any `oxide-server` test that mutates or replaces global `TEMPLATES` MUST hold `crate::server::TEMPLATE_TEST_LOCK` and call `crate::config::init(std::path::Path::new(""))` so parallel tests never race.
  - In `oxide-bin` tests, hold `commands::test_helpers::TEST_MUTEX` (via `init_test_templates()`) and update templates with `oxide_server::init_templates_for_test(...)` so both `oxide-server`'s `TEMPLATES` and `oxide-core`'s global templates stay synchronized.
  - Never set the process-global `CONTENT_PATH` `OnceLock` from multiple independent tests; keep per-test staging/OLC tests scoped to a thread-local override or direct path parameters.

## Core & Server API Gotchas

- `oxide_core::get_entity_name` returns **lowercase** strings; use `oxide_core::get_name` when display casing matters.
- `Wallet::new(copper, silver, gold, platinum)` takes **copper first** and platinum last.
- `Equipment.slots` is `Vec<(EquipmentSlot, Entity)>` (prefer `.equipped(&slot)` / `.equip(slot, item)`).
- `PlayerState` variants are `Resting(RestState)`, `Dead`, `Stunned { remaining_ms: u64 }`, and `Casting { remaining_ms: u64 }`.
- `TimePeriod` lives at `oxide_core::systems::time::TimePeriod` (not re-exported at the `oxide_core` root).
- Social templates interpolate `$n` / `$N` / `$m` / `$M` / `$s` / `$S` / `$o` / `$O` tokens (not `{actor}` / `{target}`).
- `ConnectionRegistry::broadcast_to_room*` sends raw bytes verbatim without appending `\r\n`; callers must include `\r\n` (unlike `commands::common::broadcast_to_room_except` and `ServerMessageBridge`, which append/normalize `\r\n`).
- Floor items are stored in `FloorItems(Vec<Entity>)` on room entities — **never** query `(&Position, &Item)` or `(&FloorItems, &Name)` (rooms use `(&FloorItems, &Room, &RoomKey)`).
- While staff possess a mob (`&Switched`), `conn.entity()` is the mob, not the player. Resolve staff rank checks, `Wizin`/`HolyLight`, `LastMessenger`, and player identity through `oxide_core::{resolve_original_entity, effective_access_level}`. `ConnectionRegistry::sender`/`is_connected` resolve parked original entities via `active_entity`.
- Internal protocol control frames (`b"\x00\xFFPROMPT\x00"`, `b"\x00\xFFCLOSE:"`, etc.) MUST use byte literals (`b"..."`), never `format!("\x00\xFF...")` (UTF-8 string literals reject `\xFF`).
- Measure visible character width of `{color}`-tagged strings with `oxide_core::format::parse_tags(s).plain().chars().count()` (e.g., for aligned multi-column output like `score`).
- Classic Diku/Merc immortal commands keep plain names (`goto`, `at`, `force`, `stat`, `gecho`, `immtalk`/`imm`, `wizwho`, `wizin`, `holylight`, `switch`, `return`, `slay`, `purge`, `shutdown`); world/content OLC commands use `@` (`@load`/`@spawn`, `@locate`, `@starter`, `@desc`, `@portal`, etc.).
- `Teleportable` lives at `oxide_core::components::room::Teleportable` (not re-exported at `oxide_core` root); `ItemFlags` is `{ fixed: bool, flags: Vec<String> }`; `RoomPortals(Vec<PortalExit>)` is a tuple struct.
- **API key scopes & expiry:** `/ws/spade` requires `"spade"`; `/ws/rpc` & `/api/*` accept `"mcp"` or `"spade"` via `validate_api_key_any_scope`. Always generate expiry timestamps in UTC (`chrono::Utc::now()`) to match SQLite `datetime('now')`.
- **Axum test compatibility:** Extract peer IP as `Option<ConnectInfo<SocketAddr>>` inside middleware so `tower::oneshot` unit tests work while `axum::serve` uses `into_make_service_with_connect_info::<SocketAddr>()`.
- **Cache & reconnect safety:** Key `SnapshotCache` on `(boot_id, revision)` (server emits per-process `boot_id` in `content.status`/`content.snapshot`) and invalidate on WS-RPC reconnect.
- **MCP errors & batch delete:** Prefix RPC failure strings with `"Error: "` so MCP sets `is_error: true`; use `content.delete_batch` for multi-file/area deletes.
- **Persistence & ECS gotchas:** SQLite `entities` type column is `type` (not `kind`); strip item `DbId`s recursively (`strip_item_db_ids_recursive`) on `drop`, `give`, and `spawn_corpse` and verify `is_item_entity_available_for_owner` / `is_item_entity_referenced` in `persistence.rs`; container component is `ItemContainer` (not `Container`); `EquipmentSlot` has `Shield` (no `OffHand`) and `unequip(&slot)` borrows; `class.attribute_mods` are baked once into `Attributes` at creation (never emit duplicate `passive:class:attr` `ActiveEffect`s).
- **Scripting & locking gotchas:** `oxide-scripting` enforces `#![forbid(unsafe_code)]`; `MessageCaptureGuard` enables `CAPTURED_MESSAGES` only during tests/script-test runner; never hold `std::sync::MutexGuard` across `.await` (even with `drop(guard);` — scope the lock in a block returning a value).
- **Docker & deploy gotchas:** `Dockerfile` uses an inline `setpriv` entrypoint to `chown` bind-mounted `/app/data /app/logs /app/content` on upgrade when started as UID 0 before dropping to non-root `oxide`; `deploy.yml` and `release.yml` accept `content_mode` (`preserve` default | `merge` | `overwrite`); pass `TUNNEL_TOKEN` base64-encoded instead of raw `sed`.
