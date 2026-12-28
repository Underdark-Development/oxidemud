# MCP Integration Guide

This guide is for developers and administrators setting up the **Model Context Protocol (MCP)** server. The MCP server allows AI agents (e.g., Claude Desktop, Cursor, or custom IDE plugins) to read, write, edit, and validate the MUD game world database and TOML templates.

---

## Architecture Overview

For live servers, `oxide-server` hosts a **stateless Streamable HTTP MCP endpoint** directly at `/mcp` on the API listener (default port `8080`, behind your TLS-terminating reverse proxy). AI agents (Antigravity, Claude Code, Cursor, OpenCode, etc.) connect straight to `https://<host>/mcp` with a Bearer API key — no local `oxide-mcp` binary required.

```
[ Remote AI Agent ] <-- HTTPS POST /mcp (Streamable HTTP + Bearer Key) --> [ oxide-server ]
[ Local spade TUI ] <-- WSS /ws/rpc & /ws/spade (Bearer Key)           --> [ oxide-server ]
[ Local AI Agent  ] <-- stdio (JSON-RPC) --> [ oxide-mcp ] --> [ Local content/ TOMLs ] (Offline)
```

---

## Direct Remote Connection (Recommended: `/mcp` Streamable HTTP)

No local install is needed to connect to a running OxideMUD server. Generate an `mcp`-scoped API key on the server console (`apikey generate myagent --scope mcp`) and add the server URL to your agent config:

```json
{
  "mcpServers": {
    "oxide-builder": {
      "type": "http",
      "url": "https://mud.example.com/mcp",
      "headers": {
        "Authorization": "Bearer your-mcp-api-key"
      }
    }
  }
}
```

For local development against `oxide-server` running on loopback, use `http://127.0.0.1:8080/mcp`.

- **Stateless:** Each request is self-contained (`json_response = true`), with no server-side session state; agent connections survive `oxide-server` restarts without stale session errors.
- **Per-caller RBAC:** Every request authenticates via `Authorization: Bearer <key>` (`mcp` or `spade` scope). Permissions (Mortal / Immortal / Admin), Wizin visibility filtering, `confirm: true` checks, staging isolation, simulation concurrency limits, and OOM shedding match `/ws/rpc`.
- **Server Configuration (`server.toml`):** Optional `[api.mcp]` table controls `enabled` (default `true`), `allowed_hosts` (for `Host`-header DNS rebinding checks; loopback hosts, `realm_url`'s host, and `api.tls.acme_domain` are added automatically), and `max_body_bytes` (default `2097152`).

---

## Local `oxide-mcp` CLI (Offline Mode)

The standalone `oxide-mcp` binary runs **Offline Mode only**: direct atomic TOML editing and local gameplay simulation against a local `content/` directory without requiring a running `oxide-server`.

```bash
oxide-mcp [content_path]
```

Defaults to `./content` if `content_path` is omitted. For live servers, connect directly to `oxide-server`'s `/mcp` Streamable HTTP endpoint instead.

### Runtime Modes

| Mode             | Endpoint / Invocation      | Transport / Data Source                      | Description                                                                                                                                                  |
| :--------------- | :------------------------- | :------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Remote Mode**  | `https://<host>/mcp`       | Streamable HTTP (embedded in `oxide-server`) | Authenticates via Bearer API key with per-caller RBAC, stages content edits in `content/.staging/` isolated from live players, and runs live immortal tools. |
| **Offline Mode** | `oxide-mcp [content_path]` | Stdio / Local `content/` TOML files          | Direct atomic TOML file editing and local gameplay simulation without requiring a running server.                                                            |

---

## Exposed MCP Tools

AI agents can execute the following tools via JSON-RPC calls:

### World Editing (CRUD)

- `list_areas` / `get_area` — Lists all registered areas or retrieves metadata for a single area.
- `create_area` / `delete_area` — Creates or deletes area configurations (`delete_area` requires `confirm: true` and uses atomic batch deletion in Online Mode).
- `list_rooms` / `get_room` — Retrieves room structures.
- `create_room` / `update_room` / `delete_room` — Manages room instances (`delete_room` requires `confirm: true`).
- `link_rooms` — Connects two rooms via directional exits (supports optional `bidirectional: bool`).
- `add_portal` / `remove_portal` — Manages keyword-based portals (`add_portal` supports optional `description`, `room_desc`, and `flags`).
- `list_mobs` / `get_mob` / `create_mob` / `delete_mob` — Manages NPC templates (`delete_*` requires `confirm: true`).
- `list_items` / `get_item` / `create_item` / `delete_item` — Manages item templates.
- `list_shops` / `get_shop` / `create_shop` / `delete_shop` — Manages shop templates (similar CRUD sets exist for `quests`, `factions`, `recipes`, `deities`, `stances`, `sets`, `affixes`, `passives`, `skills`, `skill_groups`, `races`, `classes`, `mobs`, and `items`; all `delete_*` tools require `confirm: true`).
- `list_socials` / `get_social` / `create_social` / `update_social` / `delete_social` — Manages social emotes in `socials.toml` (comment-preserving via `toml_edit`; `delete_social` requires `confirm: true`).
- `get_weather` / `update_weather_condition` / `delete_weather_condition` — Reads and updates weather conditions in `weather.toml` (`delete_weather_condition` requires `confirm: true`; `condition_type` is `'base'` or `'modifier'`).
- `get_reserved_names` / `update_reserved_names` — Reads or updates `system`, `imm_only`, `blocked_prefixes`, `creatures`, and `custom` arrays in `content/reserved_names.toml`.
- `get_game_rules` / `update_game_rules` — Reads `content/rules.toml` (or built-in defaults if absent) and updates specific `[section]` keys while preserving above-line `#` comments via `toml_edit`. Validates rules before writing; staged changes require a server restart.
- `update_template` — Updates fields inline on any template (stamps `format_version`; rejects `category == "rooms"` in favor of `update_room`; supports nested dotted sub-area IDs like `vale.sewers`).
- `create_*` and `create_area` refuse to overwrite existing template IDs.

### Staging & Publishing (Online Only)

All `create_*`, `update_*`, and `delete_*` edits in Online Mode write/tombstone into `content/.staging/` on the server without touching committed files or affecting live players. Builders can inspect uncommitted edits in-game using `@preview enter`.

- `content_status` — Shows staged additions, modifications, deletions, current `revision`, `pending_restart` flag, and commit classification (`hot_safe` vs `restart_required`).
- `content_commit` — Validates the merged tree (including SQLite referential integrity on deleted templates) and promotes `.staging/` to committed content (requires `confirm: true`):
  - **`HotSafe` edits** (areas, rooms, items, mobs, shops, recipes, quests, factions, deities, dialogues, socials, weather, etc.; no deletes or structural files): any `Immortal+` key can commit and reconcile changes live into `WORLD`/`TEMPLATES` without restart.
  - **`RestartRequired` edits** (any template deletion, or additions/edits to `rules.toml`, `races`, `classes`, `skills`, `skill_groups`, `passives`, `sets`, `affixes`, `stances`): requires `Admin` access, promotes files to disk, sets `pending_restart = true`, and optionally triggers graceful shutdown when `auto_restart: true` (with optional `delay_mins`).
- `content_discard` — Reverts all uncommitted changes in `.staging/` (requires `confirm: true`).

### Template Lists & Inspect

- `list_classes` — Lists all class templates in the registry.
- `list_races` — Lists all race templates.
- `list_skills` — Lists all skill templates.
- `list_skill_groups` — Lists all skill and spell group templates.
- `list_stances` — Lists all stance templates.
- `list_passives` — Lists all passive trait definitions.
- `get_template_raw` — Returns the raw TOML content for any template category + ID.
- `search` — Performs a substring search across all template IDs, names, and descriptions.
- `get_stats` — Returns count summaries across all 17 categories (Areas, Rooms, Items, Mobs, Races, Classes, Skills, Skill Groups, Quests, Factions, Recipes, Shops, Deities, Stances, Sets, Affixes, Passives).

### Validation

- `validate` — Runs full cross-reference validation reporting parse errors (`[parse/...]`), cross-reference errors, and non-fatal warnings (`[warn/...]`).
- `validate_content_dag` — Validates skill prerequisite trees for circular dependency loops.

### Simulation Tools

All simulation tools execute real `oxide-core` game systems against the active content registry. In **Online Mode**, simulations run **server-side** on the OxideMUD server via `/ws/rpc` (`simulate.*`) against the merged `committed + .staging/` content and server database (requires `Builder+` access; capped at 2 concurrent runs with a 10-second timeout; pauses under memory pressure; never falls back to local simulation). In **Offline Mode**, simulations run locally inside `oxide-mcp` against local `content/` files.

- `simulate_combat` — Simulates `N` combat rounds between two mob templates (or a mob and a player-level character).
- `simulate_loot` — Rolls loot drops from a mob template across multiple iterations (optional `detailed: bool`).
- `simulate_ai_wander` — Simulates an NPC's AI wander path (`start_room_str`, `ticks`).
- `simulate_progression` — Simulates character level-by-level stat progression.
- `simulate_gear_loadout` — Simulates final stats with `equipped_items`.
- `simulate_shop_transaction` — Simulates buy/sell pricing across reputation levels.
- `simulate_character_creation` — Simulates starting stats, pools, and auto-learned skills for race/class combos.
- `simulate_crafting` — Simulates crafting odds, station checks, and quality outputs (optional `player_name` in Online Mode).
- `simulate_skill_use` — Simulates skill checks and resource costs (optional `actor_name` in Online Mode).
- `simulate_prayer` — Simulates prayer effects, cooldowns, and deity checks (optional `player_name` in Online Mode).
- `simulate_prestige_eligibility` — Evaluates prestige prerequisites (optional `player_name` in Online Mode).
- `simulate_group_formation` — Simulates group formation positioning and tactical stat bonuses.
- `simulate_death_penalty` — Simulates XP loss, corpse creation, and ghost transitions (optional `player_name` in Online Mode).

### Online Immortal Tools (`/mcp` Streamable HTTP)

When connected to a running `oxide-server` via `/mcp`, live immortal operations, player lookups, and staged content writes/deletes execute in-process with per-caller RBAC (destructive operations require `confirm: true`):

- `list_connected_players` — Lists currently connected players (filtered by Wizin visibility policy).
- `imm_put_item` — Spawns an item template directly into an online player's inventory.
- `imm_teleport` — Teleports an online player to a target room key.
- `imm_force_command` — Forces an online player entity to execute a command string (requires `confirm: true`).
- `imm_kick` — Disconnects (kicks) an online player with an optional message (requires `confirm: true`).
- `imm_set_stat` — Sets character attributes, HP/mana/stamina pools, level, or XP.
- `imm_load_mob` — Spawns an NPC template directly into a specified room.
- `imm_load_item` — Spawns an item template directly into a specified room.
- `imm_gecho` — Broadcasts a global echo message to all online players.
- `imm_advance` — Advances a player to a target level.
- `imm_stat` — Inspects ECS components and stats of a player or NPC entity.
- `imm_heal` — Fully restores a target's HP, mana, and stamina.
- `imm_damage` — Deals direct damage to a target entity.
- `imm_kill` — Instantly kills a target entity (requires `confirm: true`).
- `imm_revive` — Revives a dead or ghost target entity.
- `imm_set_alignment` — Modifies a player's alignment.
- `imm_set_faction` — Adjusts a player's standing with a faction.
- `imm_purge_room` — Purges all NPCs from a room (requires `confirm: true`).
- `imm_shutdown` — Initiates a graceful server shutdown, optionally delayed (`delay_mins`, whole minutes; 0 or omitted shuts down immediately). Requires `confirm: true` and **admin** account access (immortal/god keys are rejected).
- `imm_cancel_shutdown` — Cancels a scheduled graceful server shutdown. Requires `confirm: true` and **admin** account access.

---

## Resources Schema URIs

The MCP server exposes read-only resources and resource templates under `oxide://`:

- `oxide://stats` — Content counts across all template categories.
- `oxide://validation` — Current parse and cross-reference validation diagnostics.
- `oxide://staging/status` — Uncommitted `.staging/` diff, revision, commit classification, and `pending_restart` status.
- `oxide://weather` — Configured weather conditions, seasons, and zones from `weather.toml`.
- `oxide://socials` — Configured social emotes from `socials.toml`.
- `oxide://areas/{area_id}` — Area metadata, spawns, and room list.
- `oxide://rooms/{area_id}/{room_id}` — Room description, exits, portals, and spawns.
- `oxide://templates/{category}/{id}` — Raw TOML content for any template category and ID.

---

## Guided Prompts (Workflows)

Prompts provide structured workflow checklists for AI assistants:

- `design_area` (`theme`, optional `level_range`) — Inspects existing content, guides staged room/mob/item authoring, validates integrity, and simulates combat/drops before commit.
- `balance_encounter` (`mob_id`, optional `player_level`) — Runs `simulate_combat`, `simulate_loot`, and `simulate_death_penalty` against a mob template to tune encounters safely.
- `review_staged_changes` — Inspects `content_status`, validates templates and skill DAGs, and prepares a `HotSafe` vs `RestartRequired` commit summary.

---

## Claude Desktop / Offline Stdio Configuration

Modern MCP clients (Antigravity, Claude Code, Cursor, OpenCode) should connect directly to `https://mud.example.com/mcp` as shown above. For **Offline Mode** (editing a local `content/` directory with no running server):

```json
{
  "mcpServers": {
    "oxide-builder": {
      "command": "oxide-mcp",
      "args": ["/path/to/oxidemud/content"]
    }
  }
}
```

---

## API Key Authentication

MCP access at `/mcp` requires an API key with the `mcp` (or `spade`) scope. `mcp` is the default scope when generating keys from the server console:

```
apikey generate myagent --scope mcp
```

Keys can be scoped to `mcp` (`/ws/rpc` and REST access for AI agents), `spade` (builder access via Spade TUI, including `/ws/spade`), or both. Keys support optional expiration (`--expires 30d`) and can be revoked at any time.
