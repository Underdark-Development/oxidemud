# MCP Integration Guide

This guide is for developers and administrators setting up the **Model Context Protocol (MCP)** server. The MCP server allows AI agents (e.g., Claude Desktop, Cursor, or custom IDE plugins) to read, write, edit, and validate the MUD game world database and TOML templates.

---

## Architecture Overview

The MCP server connects AI workflows directly to the MUD content files. It runs as a separate process communicating via standard input/output (stdio) streams.

```
[ AI Agent Client ] <--- stdio (JSON-RPC) ---> [ MCP Server Crate ] ---> [ Content TOMLs ]
                                                                     ---> [ SQLite Database ]
```

---

## Invocation and Configuration

Start the MCP server using the `oxide-mcp` binary:

```bash
cargo run --bin oxide-mcp [options] [content_path]
```

### Server Modes & Low-Friction Execution

The MCP server supports two runtime modes:

| Mode             | Trigger / CLI Flags            | Transport / Data Source                   | Description                                                                                                                                                                                                                                |
| :--------------- | :----------------------------- | :---------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Offline Mode** | Default                        | Stdio / Local `content/` TOML files       | Direct atomic TOML file editing and local gameplay simulation without requiring a running server.                                                                                                                                          |
| **Online Mode**  | `oxide-mcp --online` or `--ws` | WebSocket (`wss://.../ws/rpc`) / JSON-RPC | Connects to a live OxideMUD server over `/ws/rpc`, reads the merged tree via `content.snapshot` + monotonic `revision` caching, stages content edits in `content/.staging/` isolated from live players, and runs live immortal operations. |

#### Low-Friction Online Mode Execution

In **Online Mode** the MCP server maintains a pooled WebSocket connection to the running server's `/ws/rpc` bridge (lazily connected and automatically reconnected if the transport closes). Over that channel it reads the live merged tree via `content.snapshot` (cached by monotonic `revision`), stages writes and deletes via `content.write` / `content.delete` into `content/.staging/`, validates and publishes via `content_status` / `content_commit` / `content_discard`, looks up players, and executes live immortal operations — all authenticated with your API key.

AI Agents and developer tools can connect to a running server effortlessly:

```bash
# 1. Quick online connect to default local server (ws://127.0.0.1:8080/ws/rpc):
oxide-mcp --online

# 2. Connect to a custom WebSocket URL:
oxide-mcp --ws wss://mud.example.com/ws/rpc --key <API_KEY>

# 3. Environment Variable configuration:
export OXIDE_WS_URL="wss://mud.example.com/ws/rpc"
export OXIDE_API_KEY="your-api-key"
oxide-mcp
```

---

## Exposed MCP Tools

AI agents can execute the following tools via JSON-RPC calls:

### World Editing (CRUD)

- `list_areas` / `get_area` — Lists all registered areas or retrieves metadata for a single area.
- `create_area` / `delete_area` — Creates or deletes area configurations (`delete_area` requires `confirm: true` and uses atomic batch deletion in Online Mode).
- `list_rooms` / `get_room` — Retrieves room structures.
- `create_room` / `update_room` / `delete_room` — Manages room instances (`delete_room` requires `confirm: true`).
- `link_rooms` — Connects two rooms via directional exits.
- `add_portal` / `remove_portal` — Manages keyword-based portals.
- `list_mobs` / `get_mob` / `create_mob` / `delete_mob` — Manages NPC templates (`delete_*` requires `confirm: true`).
- `list_items` / `get_item` / `create_item` / `delete_item` — Manages item templates.
- `list_shops` / `get_shop` / `create_shop` / `delete_shop` — Manages shop templates (similar CRUD sets exist for `quests`, `factions`, `recipes`, `deities`, `stances`, `sets`, `affixes`, `passives`, `skills`, `races`, `classes`, `mobs`, and `items`; all `delete_*` tools require `confirm: true`).
- `list_socials` / `get_social` / `create_social` / `update_social` / `delete_social` — Manages social emotes in `socials.toml` (comment-preserving via `toml_edit`; `delete_social` requires `confirm: true`).
- `get_weather` / `update_weather_condition` / `delete_weather_condition` — Reads and updates weather conditions in `weather.toml` (`delete_weather_condition` requires `confirm: true`; `condition_type` is `'base'` or `'modifier'`).
- `update_template` — Updates fields inline on any template (stamps `format_version`; re-serializes typed templates via TOML pretty-printing).
- `create_*` and `create_area` refuse to overwrite existing template IDs.

### Staging & Publishing (Online Only)

All `create_*`, `update_*`, and `delete_*` edits in Online Mode write/tombstone into `content/.staging/` on the server without touching committed files or affecting live players. Builders can inspect uncommitted edits in-game using `@preview enter`.

- `content_status` — Shows staged additions, modifications, deletions, current `revision`, `pending_restart` flag, and commit classification (`hot_safe` vs `restart_required`).
- `content_commit` — Validates the merged tree (including SQLite referential integrity on deleted templates) and promotes `.staging/` to committed content (requires `confirm: true`):
  - **`HotSafe` edits** (areas, rooms, items, mobs, shops, recipes, quests, factions, deities, dialogues, socials, weather, etc.; no deletes or structural files): any `Immortal+` key can commit and reconcile changes live into `WORLD`/`TEMPLATES` without restart.
  - **`RestartRequired` edits** (any template deletion, or additions/edits to `races`, `classes`, `skills`, `passives`, `sets`, `affixes`, `stances`): requires `Admin` access, promotes files to disk, sets `pending_restart = true`, and optionally triggers graceful shutdown when `auto_restart: true` (with optional `delay_mins`).
- `content_discard` — Reverts all uncommitted changes in `.staging/` (requires `confirm: true`).

### Template Lists & Inspect

- `list_classes` — Lists all class templates in the registry.
- `list_races` — Lists all race templates.
- `list_skills` — Lists all skill templates.
- `list_stances` — Lists all stance templates.
- `list_passives` — Lists all passive trait definitions.
- `get_template_raw` — Returns the raw TOML content for any template category + ID.
- `search` — Performs a substring search across all template IDs, names, and descriptions.
- `get_stats` — Returns count summaries of races, classes, mobs, items, rooms, and areas.

### Validation

- `validate` — Runs full cross-reference validation on all templates, checking broken links, missing templates, attribute bounds, skill gates, and deity policies.
- `validate_content_dag` — Validates skill prerequisite trees for circular dependency loops.

### Simulation Tools

All simulation tools execute real `oxide-core` game systems against the active content registry. In **Online Mode**, simulations run **server-side** on the OxideMUD server via `/ws/rpc` (`simulate.*`) against the merged `committed + .staging/` content and server database (requires `Builder+` access; never falls back to local simulation). In **Offline Mode**, simulations run locally inside `oxide-mcp` against local `content/` files.

- `simulate_combat` — Simulates `N` combat rounds between two mob templates (or a mob and a player-level character). Returns round-by-round hit/miss/damage results and aggregate stats.
- `simulate_loot <mob_id> <iterations>` — Rolls loot drops from a mob template across multiple iterations and returns drop rate percentages.
- `simulate_ai_wander <mob_id> <start_room> <ticks>` — Simulates an NPC's AI wander path across a given number of ticks, reporting room visit frequency.
- `simulate_progression <race_id> <class_id> <start_level> <end_level>` — Simulates character level-by-level stat progression and returns the stat table.
- `simulate_gear_loadout <race_id> <class_id> <level> [items...]` — Simulates a character's final stats with a given set of equipped items.
- `simulate_shop_transaction <shop_id> <item_id>` — Simulates buy/sell pricing across reputation levels.
- `simulate_character_creation` — Simulates starting stats, pool calculations, and auto-learned skills for race and class combinations.
- `simulate_crafting` — Simulates crafting success probabilities, required stations, and recipe quality outputs.
- `simulate_skill_use` — Simulates skill usage checks, resource costs, and success rates.
- `simulate_prayer` — Simulates prayer buff effects, duration, cooldowns, and deity alignment checks.
- `simulate_prestige_eligibility` — Evaluates character stats/skills against prestige class prerequisites.
- `simulate_group_formation` — Simulates group formation positioning and tactical stat bonuses.
- `simulate_death_penalty` — Simulates XP loss, corpse creation, and ghost state transitions upon death.

### Online Immortal Tools (WebSocket JSON-RPC Bridge)

When configured with `--ws` (or `--online`) and `--key`, the MCP server connects to a live server over the WebSocket JSON-RPC bridge at `/ws/rpc`. Live immortal operations, player lookups, and content write/delete run over this channel. As with the destructive `imm_*` tools, `content.delete` requires an explicit `confirm: true` parameter; `content.write` caps message size and path depth:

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

## Claude Desktop Configuration

To connect the OxideMUD MCP server to Claude Desktop, add the following configuration to your `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "oxide-builder": {
      "command": "oxide-mcp",
      "args": [
        "/path/to/oxidemud/content",
        "--url", "http://localhost:8080",
        "--key", "your-mcp-api-key"
      ]
    }
  }
}
```

The `--url` and `--key` flags connect the MCP server to a running OxideMUD
instance for online-only tools (player list, teleport, force, give item). When
omitted, the server runs in offline mode using only the local TOML content
files.

---

## Content Versioning & Migration CLI

`oxide-mcp` also provides a comment-preserving migration subcommand for operators upgrading content trees or `server.toml`:

```bash
# Preview pending migrations (dry-run by default)
oxide-mcp migrate-content --config server.toml content

# Apply upgrades in place (refuses to downgrade newer versions)
oxide-mcp migrate-content --write --config server.toml content
```

When working from the source repository, `just migrate-content [--write --config server.toml]` wraps the same command.

---

## API Key Authentication

MCP access requires an API key with the `mcp` scope. Generate one from the MUD server console:

```
apikey generate myagent --scope mcp
```

Keys can be scoped to `mcp` (REST API access for AI agents), `spade` (builder access via Spade TUI), or both. Keys support optional expiration (`--expires 30d`) and can be revoked at any time.
