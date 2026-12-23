# Immortal Guide

This manual is for the game's immortal staff (Builders, Immortals, Gods, and Admins). It describes their roles, commands, safety mechanics, and logging/auditing requirements.

---

## Permission Tiers

The engine organizes staff into five hierarchical access levels. Commands are gated, and each tier inherits all commands of the levels below it.

| Access Level | Role          | Scope & Authority                                                           |
| :----------- | :------------ | :-------------------------------------------------------------------------- |
| `Player`     | Player        | Standard gameplay commands.                                                 |
| `Builder`    | Builder       | World-building, area maintenance, and template adjustments.                 |
| `Immortal`   | Moderator     | Player moderation, teleportation, diagnostic inspection, and chat channels. |
| `God`        | Administrator | Character manipulation, item loading, purging, banning, and freezing.       |
| `Admin`      | System Owner  | Server control, configuration overrides, shutdowns, and system diagnostics. |

> [!IMPORTANT]
> Command execution checks permission levels dynamically: `connection.access_level() >= command.access`. If a staff member attempts to run a command above their access level, the system rejects it.
>
> **Remote & AI Agent Immortal Access**: Most Immortal operations (`set_stat`, `load_mob`, `load_item`, `gecho`, `advance`, `stat`, `heal`, `damage`, `kill`, `revive`, `set_alignment`, `set_faction`, `purge_room`) are also available via the REST API (`/api/imm/*`) and MCP tools (`imm_*`) when authenticated with an API bearer key having `immortal`+ authority. Server shutdown (`imm.shutdown`) is restricted to `admin` accounts only. See [mcp_integration.md](mcp_integration.md).

---

## Command Registry

> **Status note:** Most staff-specific OLC and moderation commands are planned. Currently only `@award` is implemented (builder level). See the [Builder Manual](builder_manual.md) for planned OLC command reference.

### Builder Commands

- `@award <xp>` — Grants XP to yourself (for testing). Currently the only implemented staff command.
- (Planned: `@area`, `@dig`, `@link`, `@set`, `@desc`, `@portal`, `@mob`, `@item`, `@load`, `@validate` — see [Builder Manual](builder_manual.md))

### Immortal Commands

- `goto <room_id / player>` — Teleports the immortal instantly to the specified room or player.
- `at <room_id / player> <command>` — Executes a command at the location of the specified target without moving the immortal.
- `force <player> <command>` — Forces a player or mob to execute a command.
- `stat <target / item / room>` — Inspects detailed entity stats and properties.
- `@locate [item|mob|player|room] <query>` — Locates items (including on floors and inside containers), mobs, players, or rooms across the world (replaces `olocate`).
- `@load <template_id> [count] [player]` (alias: `@spawn`) — Spawns an item into your inventory (or a target player's inventory) or a mob into the current room.
- `@starter <player|self> [class_id]` — Grants a player their class starter equipment.
- `slay <mob_or_player>` — Instantly kills a mob or player in the current room.
- `purge [target|all|all.<query>]` — Despawns mobs, corpses, and non-scenery floor items in the current room (`purge all` preserves `fixed`/`unlisted` scenery items; name them explicitly to remove).
- `gecho <text>` — Broadcasts a message to the entire server.
- `immtalk <text>` — Sends a message on the private staff chat channel (alias: `imm`).
- `wizwho` — Lists all online staff and their current access level/visibility status.
- `wizin [status|off|0-4|rank]` — Sets staff invisibility level (`0`/`off`, `1` Player, `2` Builder, `3` Immortal, `4` Admin).
- `holylight` — Toggles Holy Light mode (lets you see hidden exits/portals, unlisted scenery items, invisible targets, and—for Admins—all `wizin` staff).
- `@teleport <entity> <room_id>` — Teleports the specified entity to another room.
- `switch <mob>` — Possesses an NPC, taking full control of its movement, inventory, and combat while keeping access to staff commands.
- `return` — Releases control of a possessed NPC, returning to the immortal character.

> **Multi-character login:** Immortal and higher accounts can log into multiple different characters at the same time. Logging into a character that is already online takes over that character's session.
>
> **Exact-match safety:** `quit` and `shutdown` must be typed out in full (prefix abbreviations are rejected). Typing `quit` in-game returns to the character selection menu without disconnecting.

### God Commands (planned)

- `@purge [target]` — Deletes transient entities (e.g. mobs, items, corpses) from the current room.
- `@slay <player / mob>` — Instantly reduces a target's health to 0, killing them.
- `@restore <player>` — Fully restores a player's health, mana, stamina, and resource pools.
- `@clone <entity>` — Spawns an exact copy of the specified entity in the current room.
- `ban <account / IP>` / `unban <account / IP>` — Restricts or restores connection access for accounts or IPs.
- `freeze <player>` / `unfreeze <player>` — Locks a player's account to prevent them from executing any commands.
- `load <item_id / mob_id>` — Loads a new instance of an item or mobile into the current room.

### Admin Commands (planned)

- `shutdown [now|<minutes>|cancel]` — `shutdown now` (or bare `shutdown`) stops the server immediately; `shutdown <minutes>` broadcasts an announced countdown before stopping; `shutdown cancel` aborts a pending schedule. Max delay is set by `[shutdown] max_delay_mins`.
- `wizlock` — Locks the server, permitting only staff with `Builder` access or higher to connect.

---

## Core Staff Mechanics

### Incognito Mode (`wizin`)

Staff invisibility uses numeric levels (`0`–`4`) or rank names (`off`, `player`, `builder`, `immortal`, `god`, `admin`):

- Levels `1`–`3` hide you from characters whose access level is strictly below that level.
- Level `4` (Admin invisibility) hides you from everyone **except** Admins who have `holylight` explicitly enabled.
- Hidden staff are omitted from `who`, room displays, room broadcasts (movement, `say`, `recall`, posture, preview, login/disconnect), target lookups, mob aggro, and area-of-effect skills/spells for anyone who cannot see them.
- Admins with `holylight` turned on can always see everyone, regardless of `wizin` level.
- Players can also configure personal targeting preferences with `toggle resurrect`, `toggle follow`, and `toggle portal` (Immortal+ staff bypass these toggles).
- Regular players cannot `quit` during active combat; if their connection drops mid-fight, their character remains live (`[Linkdead]`) until combat ends (15-second grace period) or 3 minutes pass, and reconnecting reattaches to their live body. Immortal+ staff can always `quit`.

### Holy Light (`holylight`)

Holy Light allows staff members to bypass standard visibility checks:

- See hidden exits and invisible characters.
- Detect incognito staff.
- Bypass zone darkness restrictions.

### The Void

The Void (`system:void`) is a permanent special room on every server — a fallback spawn area when no content spawn points exist and a secure holding area for misbehaving or parked characters. Its behavior is hardcoded:

- **Immortal transport is the only way in or out.** Teleport yourself (`goto`) or a player (`@teleport`) to the Void, and back out again. Players cannot follow; builders cannot link it into the world.
- **Staff bypass the isolation rules.** Immortal+ characters move, teleport, and communicate freely with Void occupants. Builders do _not_ bypass these rules.
- **Occupants are isolated from the world.** No movement, recall, portals, skills, or world-facing chat works, and `say`/`emote` still work room-locally. Dying in the Void keeps the occupant there.

See `game_mechanics.md` → _The Void_ for the full ruleset.

---

## Safety Invariants

To prevent accidental disruption of gameplay or abuse of staff commands, the command dispatcher enforces the following invariants:

1. **Combat Immunity**: Game systems skip damage calculations on entities containing the `Immortal` component. Immortals cannot be attacked or take damage from environmental hazards.
2. **Force Command Level Gate**: The `force` command checks the access level of both the executor and the target. A staff member cannot force an entity whose access level is equal to or higher than their own.
3. **Switch Command Target Restraints**: The `switch` command refuses player targets. Staff can only possess NPC entities.
4. **Purge Command Safeguards**: The `@purge` command rejects entities containing `Immortal` or `Player` components. It only operates on items, corpses, and NPCs.

---

## Auditing and Tracing

All administrative and destructive actions are logged for security and auditing purposes:

- Destructive commands (e.g., `slay`, `purge`, `ban`, `freeze`) emit high-priority trace logs via the `tracing::warn!` macro with a `"audit"` target.
- Logs include the administrator's account ID, the target name/ID, and the exact command executed.
- These events are written to the server's rotating log files and can be queried using the console's `audit` command.
