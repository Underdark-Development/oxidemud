# Immortal Guide

This manual is for game staff (Builders, Immortals, Gods, and Admins). It describes permission tiers, implemented and planned commands, visibility rules, safety invariants, and auditing.

---

## Permission Tiers

Staff are organized into five hierarchical access levels. Each tier inherits all commands from the levels below it.

| Access Level | Role          | Scope & Authority                                                                     |
| :----------- | :------------ | :------------------------------------------------------------------------------------ |
| `Player`     | Player        | Standard gameplay commands.                                                           |
| `Builder`    | Builder       | Realm-building (OLC), preview realm, report moderation, and staff visibility/chat.    |
| `Immortal`   | Moderator     | Player moderation, teleportation, inspection, Void bypass, and multi-character login. |
| `God`        | Administrator | Mob possession (`switch`/`return`) and future ban/freeze/restore/clone tools.         |
| `Admin`      | System Owner  | XP awards, server shutdown, restart-required commits, and full staff visibility.      |

> [!IMPORTANT]
> Staff commands require the caller's access level to meet or exceed the command's required tier.
>
> **Remote & AI Agent Staff Access:** Immortal+ operations (`put_item`, `teleport`, `force_command`, `kick`, `set_stat`, `load_mob`, `load_item`, `gecho`, `advance`, `stat`, `heal`, `damage`, `kill`, `revive`, `set_alignment`, `set_faction`, `purge_room`, `shutdown`, and `cancel_shutdown` over `/ws/rpc` or `/mcp`) are available via REST (`/api/imm/*`), `/ws/rpc`, and embedded Streamable HTTP `/mcp` tools (`imm_*`). Destructive endpoints (`force_command`, `kick`, `kill`, `purge_room`, `shutdown`, `cancel_shutdown`) require `confirm: true`. Server shutdown and cancel-shutdown require `Admin` authority. See [MCP Integration Guide](mcp_integration.md).

---

## Command Registry

### Builder Commands (Implemented)

- `@preview <enter|exit|reload|status>` — Enter or exit the isolated Builder Preview realm (`[PREVIEW]` prompt), reload from committed + `.staging/`, or inspect staging diff/revision status. All live-server content-mutating OLC commands require preview mode.
- `@area <create|list|edit|delete|reset|save|desc>` — Manage area templates (`desc <area_id> [show|raw|edit]`).
- `@dig <direction> <room_id> <room_name>` — Dig a new room and bidirectional exit.
- `@link <direction> <target_room_key>` / `@unlink <direction>` — Link or remove room exits.
- `@set <self|room|target> <field> <value>` — Modify properties (room edits require preview mode).
- `@desc [show|raw|edit|set <text>|<text>]` — Inspect or edit the current room description.
- `@room delete [room_key]` — Delete a room (preview mode).
- `@portal <add|remove|hide|show|list|desc|room_desc>` — Manage portals (`list` and `desc|room_desc <name> [show|raw]` work outside `@preview`; mutations require preview mode).
- `@mob <add|remove|desc|edit>` — Spawn/despawn mobs or edit mob template descriptions/fields.
- `@item <create|desc|edit|delete>` — Create, edit, or delete item templates (preview mode).
- `@load <item|mob> <template_id> [count] [player]` (alias: `@spawn`) — Spawn items (count `1`–`20`; spawning for _another_ player requires `Immortal+`) or mobs (count `1`–`10`).
- `@validate [area_id]` — Run fatal cross-reference validation on the loaded realm templates.
- `@report <list [open|closed]|view <id>|close <id> [notes]|reply <id> <message>>` — Review, reply to, and close player bug/idea/typo/complaint reports (players are notified of unread replies on login).
- `immtalk <text>` (alias: `imm`) — Private staff chat channel.
- `wizwho` — Lists online staff with `[Rank] Name`.
- `wizin [status|off|0-4|rank]` — Set staff invisibility level (see below).
- `holylight` — Toggle Holy Light visibility mode (see below).

The multi-line description editor used by `@desc edit`, `@area desc edit`, `@mob desc edit`, `@item desc edit`, and `@portal desc edit` supports `.` (save), `/q` or `@q` (cancel), `/l` (raw list), `/r` (rendered color preview), `/d [n]` (delete line), `/c` (clear), and `/h` (help), capped at 50 lines / 8,192 bytes.

### Immortal Commands (Implemented)

- `stat [self|me|room|<player>|<mob>]` — Inspect detailed entity stats and properties (no args = current room; does not inspect items).
- `@locate [item|mob|player|room] <query>` — Locate items (including in containers/floors), mobs, players, or rooms across the realm.
- `@starter <player|self> [class_id]` — Grant class starter equipment.
- `@teleport <target_player> <area:room_id|target_player>` — Teleport a player to a room or another player.
- `slay <mob_or_player>` — Instantly kill a mob or player in the current room (rank-gated; refuses possessed mobs).
- `purge [target|all|all.<query>]` — Despawn mobs, corpses, and non-scenery floor items in the current room (skips possessed mobs and preserves `fixed`/`unlisted` scenery items under `purge all`).
- `force <player_or_mob> <command>` — Force a lower-ranked target to execute a command.
- `gecho <text>` — Broadcast a message to the entire server.

### God Commands

- `switch <mob>` _(Implemented)_ — Possess an NPC while retaining staff commands (refused in `@preview`, when already switched, or on already-possessed mobs).
- `return` _(Implemented)_ — Release control of a possessed NPC and return to your character.
- _(Planned: `@restore <player>`, `@clone <entity>`, `ban`/`unban`, `freeze`/`unfreeze`.)_

### Admin Commands

- `@award <xp>` _(Implemented)_ — Grant XP to yourself for testing.
- `shutdown [now|<minutes>|cancel]` _(Implemented)_ — In-game bare `shutdown` prints usage/status only; `shutdown now` stops immediately; `<minutes>` schedules an announced countdown (capped at `[shutdown] max_delay_mins`); `cancel` aborts.
- _(Planned: `wizlock`.)_

---

## Core Staff Mechanics

### Incognito Mode (`wizin`)

Staff invisibility uses numeric levels (`0`–`4`) or rank names:

| Level | Rank Alias                 | Hidden From                                          |
| :---- | :------------------------- | :--------------------------------------------------- |
| `0`   | `off`, `visible`, `player` | Nobody (visible to everyone).                        |
| `1`   | `builder`                  | Players.                                             |
| `2`   | `immortal`, `imm`          | Players and Builders.                                |
| `3`   | `god`                      | Players, Builders, and Immortals.                    |
| `4`   | `admin`                    | Everyone except **Admins** with `holylight` enabled. |

- Bare `wizin` toggles between `0` and your own rank level; you cannot set `wizin` above your own rank.
- Hidden staff are omitted from `who`, room displays, room broadcasts, target lookups, mob aggro, and AoE skills for anyone who cannot see them.

### Holy Light (`holylight`)

Holy Light bypasses normal concealment checks:

- Reveals hidden exits and hidden portals.
- Reveals unlisted scenery items and invisible, hidden, sneaking, or ghost characters.
- Bypasses blindness restrictions.
- **Does NOT beat higher-ranked `wizin`:** `wizin` is always evaluated first. Only **Admins** with `holylight` enabled can see `wizin 4` staff.

### Additional `Immortal+` Privileges

- Reserved authority titles and prefixes in `content/reserved_names.toml` (`imm_only`, `blocked_prefixes`) are exclusive to `Immortal+`.
- Exempt from the 10-character-per-account cap, safe-room/PvP combat blocks, ghost invisibility, and player `toggle` restrictions.
- Exempt from combat quit blocks (regular players stay `[Linkdead]` for 15s post-combat / 3 min cap if disconnected mid-fight).
- May log into multiple different characters simultaneously (logging into an already-online character takes over that session).
- `score` displays `[Wizin Lv N]` and `[HolyLight]` badges when active.
- `quit` and `shutdown` must be spelled out in full (no prefix abbreviations).

### The Void (`system:void`)

- Only `Immortal+` transport (`goto`, `@teleport`) can move players in or out of the Void.
- `Immortal+` staff bypass Void isolation rules; **Builders do not**.
- Occupants cannot move, recall, use portals, use skills, or send/receive global chat (`say`/`emote` remain room-local). Dying in the Void keeps the occupant there.

---

## Safety Invariants

1. **Combat Immunity:** All staff tiers (`Builder+`) are immune to combat and environmental damage.
2. **Force Rank Gate:** Cannot `force` any target whose access level is equal to or higher than your own.
3. **Slay Safeguards:** Cannot `slay` equal/higher-ranked staff or possessed mobs.
4. **Switch Restrictions:** `switch` refuses player targets, already-possessed mobs, switching while already switched, and use inside `@preview`.
5. **Purge Safeguards:** `purge` refuses players, staff, and possessed mobs, and preserves `fixed`/`unlisted` scenery items under `purge all`.

---

## Auditing and Activity Logs

All administrative, destructive, and privileged staff actions are logged for security and auditing purposes:

- Destructive and high-privilege commands (`slay`, `purge`, `force`, `gecho`, `@teleport`, `@starter`, `@award`, `shutdown`), equivalent destructive REST/RPC actions (`force_command`, `kick`, `gecho`, `kill`, `purge_room`, `shutdown`, `cancel_shutdown`), and sensitive server console actions (`kick`, account creation/access/password changes, character edits, API key generation/revocation/scope changes) are emitted as warning-level audit entries.
- Other state-changing staff API actions (such as `imm.teleport`, spawning mobs/items, adjusting stats, healing/damaging, or changing alignment/faction) and mob possession (`switch`/`return`) are emitted as informational audit entries.
- Audit records include the acting staff member or console action and the affected target/parameters, and never record passwords, password hashes, or raw API keys.
- All audit entries are written to the server's rotating log files and streamed live to connected Spade clients.
