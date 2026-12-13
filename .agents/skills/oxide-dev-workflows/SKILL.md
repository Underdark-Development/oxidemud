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

1. Always run Cargo with working directory `oxidemud/` (not `--manifest-path` from a parent directory) so `rust-toolchain.toml` pins the required `rustc` version (`1.98`).
2. Inside the sandbox, pass `--offline` to Cargo commands.
3. Prefer fast scoped checks over full workspace test runs (per `AGENTS.md`, `lefthook` handles staged crate tests on commit):
   - Typecheck: `cd oxidemud && cargo check -p <crate> --offline`
   - Targeted tests: `cd oxidemud && cargo test -p <crate> <test_filter> --offline`
   - Lint matching `just lint`: `cd oxidemud && cargo clippy --workspace --offline -- -D warnings`
   - Extra `--all-targets` lint (clean crates): `cd oxidemud && cargo clippy -p oxide-mcp -p oxide-data --all-targets --offline -- -D warnings`
   - Note: `cargo clippy -p oxide-server --all-targets` currently hits pre-existing `await_holding_lock` / test-module lints in untouched test blocks (`cmd.rs`, `auth.rs`, `creation/steps/tests.rs`, `server.rs`); avoid treating those pre-existing test lints as regressions from new code.

## `oxide-mcp` Development Rules

- **Stdio hygiene:** Never write logs to `stdout`; `tracing-subscriber` and diagnostics MUST target `stderr`.
- **Comment- & version-preserving TOML edits:** Patch existing TOML files with `toml_edit::DocumentMut` so comments and `format_version` remain intact; validate modified documents against `oxide-core` parsers (such as `parse_versioned_toml`) before writing.
- **`rmcp` `ServerHandler` & annotations:** Use `#[tool_router]` with a stored `ToolRouter<Self>`, `#[tool_handler(router = self.tool_router)]`, `#[tool(..., annotations(...))]` hints (`read_only_hint`, `destructive_hint`, `idempotent_hint`, `open_world_hint`), and non-idempotent exclusion in `is_idempotent_rpc` for mutating RPCs (`content.write`, `content.delete`, `content.commit`, `content.discard`, non-stat `imm.*`).
- **Offline vs. Online parity:** Route content reads/writes through `HandlerContext` (`content.snapshot` + `revision` caching online; atomic local `.tmp` + rename offline) so tools and `oxide://` resources behave identically in both modes.

## Staging, Preview, & Test Isolation

- **Staging order for linked rooms (`@dig` / `link_rooms`):** Stage newly created room TOMLs _before_ updating the linking room's `[exits]`, because `stage_write_sync` validates the merged tree on every write and rejects exits targeting missing rooms.
- **Lock ordering for Builder Preview:** Acquire locks strictly in `world -> registry -> PREVIEW` order; `execute_preview_command` and `reload_preview` must never lock `WORLD` or `ConnectionRegistry`, and never hold `std::sync::Mutex` across `.await`.
- **Global state in tests:**
  - Any `oxide-server` test that mutates or replaces global `TEMPLATES` MUST hold `crate::server::TEMPLATE_TEST_LOCK` so parallel tests (`load_character` / creation steps) never race.
  - Never set the process-global `CONTENT_PATH` `OnceLock` from multiple independent tests; keep per-test staging/OLC tests scoped to a thread-local override or direct path parameters.
