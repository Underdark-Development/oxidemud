# Builder Manual

This manual is for realm builders and game designers. It describes the layout and format of content templates, `content/rules.toml`, in-game creation (OLC) commands, and validation rules.

---

## Content Directory Layout

All realm content templates live in TOML files under the `content/` directory (with `server.toml` sitting alongside `content/` in the server base directory):

```
content/
├── README.md                         # Overview of content categories
├── rules.toml                        # Configurable realm gameplay rules
├── areas/
│   └── <area_id>/
│       ├── area.toml                 # Area metadata and spawn points
│       ├── rooms/
│       │   ├── <room_id_1>.toml      # Room template 1
│       │   └── <room_id_2>.toml      # Room template 2
│       └── areas/                    # Optional nested sub-areas
│           └── <sub_area_id>/
│               ├── area.toml         # Sub-area metadata
│               └── rooms/            # Sub-area room templates
├── mobs/
│   └── <mob_id>.toml                 # NPC template files
├── items/
│   └── <item_id>.toml                # Item template files
├── races/
│   └── <race_id>.toml                # Playable race definitions
├── classes/
│   └── <class_id>.toml               # Class and prestige class definitions
├── deities/
│   └── <deity_id>.toml               # Deities, domains, and blessings
├── skills/
│   └── <skill_id>.toml               # Skills and spells
├── skill_groups/
│   └── <group_id>.toml               # Skill and spell group definitions
├── recipes/                          # Optional crafting blueprints
│   └── <recipe_id>.toml
├── quests/
│   └── <quest_id>.toml               # Quests and rewards
├── factions/
│   └── <faction_id>.toml             # Factions, ranks, and relationships
├── shops/
│   └── <shop_id>.toml                # Vendor shop configurations
├── affixes/
│   └── <affix_id>.toml               # Item prefix/suffix definitions
├── sets/
│   └── <set_id>.toml                 # Item set definitions and tier bonuses
├── passives/
│   └── <passive_id>.toml             # Passive trait definitions
├── stances/
│   └── <stance_id>.toml              # Combat stance definitions
├── scripts/                          # Custom Rhai scripts
│   ├── items/
│   ├── mobs/
│   ├── quests/
│   ├── rooms/
│   ├── skills/
│   └── spells/
├── motd.txt                          # Message of the Day (hot-reloaded)
├── banner.txt                        # Pre-login ASCII banner (hot-reloaded)
├── reserved_names.toml               # Reserved character names and staff prefixes
├── socials.toml                      # Social emote definitions
└── weather.toml                      # Weather conditions and climate matrices
```

> **Note:** `recipes/` is optional; the engine loads it if present, though the default content tree ships with no recipe files yet. On a running server, live edits made through MCP or in-game `@preview` OLC stage into `content/.staging/` until committed.

---

## General Conventions

### Template Versioning

All TOML template files accept an optional top-level `format_version` integer (currently `1`; omitted defaults to legacy `0`). Files targeting a newer version than the running engine fail preflight and startup validation. Run `oxide-server --migrate-content [--write]` to stamp or upgrade templates cleanly while preserving comments.

### Room Key Notation

Cross-area room references use **colon notation**: `area_id:room_id` (for example, `starting_vale:town_square`). Dots are reserved strictly for nested sub-area IDs (for example, `starting_vale.sewers:sewer_entrance`). Within the same area, exits, `patrol_route`, and `wander_rooms` accept bare room IDs.

### Realm Gameplay Rules (`content/rules.toml`)

Server-wide gameplay defaults live in `content/rules.toml` (`format_version = 1`), organized into 9 optional sections:

- **`[progression]`** — `max_level`, `xp_mode` (`"build_scaled"` or `"curve"`), `separate_train_pool`, `resource_growth_mode`, training/practice costs, and multiclass XP penalties.
- **`[creation]`** — Character-per-account limit, allowed stat allocation methods, point-buy budget/costs, standard array, rerolls, and description limits.
- **`[skills]`** — `max_skill_rank`, `practice_cap`, INT-scaled practice gains, legacy caps, improve-by-use chances, and dynamic skill limit.
- **`[combat]`** — `pulse_secs`, `pvp_enabled`, `flee_dc`, kill XP scaling, casting interruption on damage, and default unarmed attack.
- **`[death]`** — `death_mode` (`"ghost"` or `"temple_respawn"`), HP thresholds, XP loss/refund tiers, gear drop flags, corpse decay timers, `ghost_pass_doors`, reclaim grace, Resurrection Sickness, durability wear, and ghost speech garbling.
- **`[regen]`** — Big-tick min/max intervals, base regen rates, Mana/Stamina formula coefficients, and rest-state multipliers.
- **`[groups]`** — Maximum party size, invite timeout, and group XP bonus settings.
- **`[economy]`** — Inventory cap, default shop haggling settings, alias cap, and player report cooldown/length.
- **`[world]`** — Default area reset and weather tick intervals, AI wander threshold, room pulse bounds, linkdead expiry timers, built-in `recall` behavior, and `sector_move_costs`.

Place comments strictly on lines above each section or key (avoid trailing inline comments). Staged edits to `content/rules.toml` are restart-required and take effect after restarting `oxide-server`.

> **Built-In `recall` Skill:** Realms cannot define a custom skill with `id = "recall"`. `recall` is a non-overridable built-in skill configured through the `[world]` section of `content/rules.toml`.

---

## Geography: Areas & Rooms

### Areas

Stored at `content/areas/<area_id>/area.toml`. Defines a geographic zone of rooms and optional starting spawn locations. Sub-areas live under `<area_id>/areas/<sub_area_id>/` and resolve using dot-notated IDs (e.g., `parent_id.sub_id`).

```toml
format_version = 1
id = "starting_vale"
name = "Starting Vale"
description = "A tranquil valley where new adventurers begin their journey."
level_range = [1, 5]
weather_zone = "temperate"
credits = "Designed by Builder Staff"
flags = ["safe"]

[reset_interval]
secs = 900    # Defaults to 900 (15 min) if omitted; set 0 to disable resets

[[spawns]]
room = "town_square"
label = "Village Square"
description = "Begin your journey in the sunlit heart of the vale."
allowed_races = []
allowed_classes = []
allowed_alignments = []
```

**Spawn behavior:** Character creation offers entries from `[[spawns]]` defined in area files (`room`, `label`, and `description` are required; `allowed_races`, `allowed_classes`, and `allowed_alignments` are optional filters). When no area defines a valid spawn, new characters automatically fall back to the Void (`system:void`) until content supplies a usable spawn. The Void cannot be built on or linked to.

**Area weather fields:**

| Field            | Type   | Default | Description                                                     |
| ---------------- | ------ | ------- | --------------------------------------------------------------- |
| `weather_zone`   | string | —       | Reference a zone defined in `content/weather.toml`              |
| `weather_matrix` | table  | —       | Inline per-season probability matrix (overrides `weather_zone`) |
| `no_weather`     | bool   | `false` | Disable weather for the entire area (all rooms inherit this)    |

```toml
[weather_matrix.spring]
clear = 40
rain = 30
fog = 20
strong_wind = 10
```

> **Intentional Non-Euclidean / Maze Geometry:** Content validation warns on mismatched exit distances, non-opposite return exits, and overlapping same-area 3D map coordinates. Add `"non_euclidean"` to an area's `flags` (suppresses all spatial warnings in that area) or a room's `flags` (suppresses warnings involving that room). Fatal validation errors are never suppressed.

### Rooms

Stored at `content/areas/<area_id>/rooms/<room_id>.toml`.

```toml
id = "temple_square"
area = "midgaard"
name = "Temple Square"
description = "A large open square paved with granite cobblestones."
sector = "city"        # Looked up in [world.sector_move_costs] in rules.toml
allow_revive = true    # Ghosts can revive here without their corpse
z = 0                  # Optional explicit map floor Z-index (inferred if omitted)
flags = ["portal_in"]
script = "rooms/square.rhai"  # Optional Rhai script (say/pulse/entity hooks)

# Exits are a table keyed by direction (shorthand string or detailed table)
[exits]
north = "temple_entrance"
south = "midgaard:market_square"
east = { dest = "armory", door = true, closed = true, locked = true, key_id = "iron_key", distance = 2, hidden = false }

# Portals represent keyword-based movement
[[portals]]
keyword = "archway"
dest = "midgaard:temple_altar"
description = "A shimmering stone archway."
room_desc = "A shimmering archway beckons along the north wall."
flags = ["hidden"]

# Room content: mobs and floor items spawned on area reset
[[content.mobs]]
template_id = "city_guard"
count = 2
respawn_secs = 300

[[content.items]]
template_id = "torch"
count = 1
```

Optional room fields:

- **`sector`** — Terrain key (e.g., `city`, `inside`, `field`, `forest`, `hills`, `mountain`, `water`, `air`, `desert`, `swamp`) looked up in `[world.sector_move_costs]` in `content/rules.toml` for movement stamina costs.
- **`[params]`** — Optional string-to-string table passed to attached scripts (for example, `pulse_interval_secs` and `pulse_when_empty`).

#### Room Flags

| Flag              | Effect                                                       |
| ----------------- | ------------------------------------------------------------ |
| `portal_in`       | Marks room as a portal destination candidate.                |
| `portal_out`      | Marks room as a portal departure point.                      |
| `no_teleport`     | Blocks teleporting both into and out of the room.            |
| `no_teleport_in`  | Blocks teleporting into the room.                            |
| `no_teleport_out` | Blocks teleporting out of the room.                          |
| `safe`            | Prevents combat and aggro; allows `bind`/`setrecall`.        |
| `no_recall`       | Blocks `recall` from the room.                               |
| `silent`          | Blocks `shout` from entering or leaving the room.            |
| `non_euclidean`   | Suppresses spatial exit/coordinate validation warnings here. |

#### Room Weather Fields

| Field                | Type  | Default | Description                                                   |
| -------------------- | ----- | ------- | ------------------------------------------------------------- |
| `no_weather`         | bool  | `false` | Disable weather for this room (indoors, underground)          |
| `exclude_weather`    | list  | `[]`    | Remove specific conditions from the area's weather set        |
| `additional_weather` | table | `{}`    | Add conditions not in the area's matrix (probability weights) |

#### Exit Fields

Each entry under `[exits]` is keyed by direction (`north`, `south`, `east`, `west`, `up`, `down`, `northeast`, `northwest`, `southeast`, `southwest`). Use a plain string (`north = "other_room"`) for a simple exit, or an inline/sub-table for extra options:

| Field      | Type    | Default | Description                                                                               |
| ---------- | ------- | ------- | ----------------------------------------------------------------------------------------- |
| `dest`     | String  | —       | Destination room (`room_id` in same area, or `area_id:room_id` across areas).             |
| `door`     | Bool    | `false` | Whether this exit has a door.                                                             |
| `closed`   | Bool    | `false` | Whether the door starts closed (blocks movement).                                         |
| `locked`   | Bool    | `false` | Whether the door starts locked.                                                           |
| `key_id`   | String  | —       | Item template ID required to lock/unlock this door (not yet validated against templates). |
| `hidden`   | Bool    | `false` | Hides the exit from normal exit listings (revealed by Holy Light).                        |
| `distance` | Integer | `1`     | Optional map span distance (`1`–`10`) used by Spade's Map View for spacing.               |

The `open`, `close`, `lock`, and `unlock` commands operate on both door exits and closable/lockable containers.

#### Room Content

- `[[content.mobs]]`: `template_id` (required), `count` (optional, default `1`), `respawn_secs` (optional).
- `[[content.items]]`: `template_id` (required), `count` (optional, default `1`).

---

## Entities & Gear: Mobs & Items

### Mobs

Stored under `content/mobs/<mob_id>.toml`.

```toml
id = "city_guard"
name = "a city guard"
description = "A stout guard in chainmail patrols the streets."
short_desc = "A guard is standing here."
level = 5
race = "human"
size = "medium"
armor = 12
xp_value = 250

# AI behavior mode: idle, wander, patrol, aggro (alias: aggressive)
ai_mode = "patrol"

# Bare same-area room IDs
patrol_route = ["guard_post", "temple_square", "market_square"]
wander_rooms = ["temple_square", "market_square"]
wander_area = true

friendly = false
banker = false
aggro_range = 5
aggro_players = true
aggro_mobs = false
aggro_race = []

kill_impacts_faction = true

[[factions]]
faction_id = "midgaard_guards"
standing = 0
trainer_types = ["attributes", "combat", "weapon"]
languages = ["common", "dwarvish"]

[[skills]]
id = "shield_block"
level = 3

[[scripts]]
event = "ai"
script = "mobs/guard_ai.rhai"

[unarmed_attack]
damage = "1d6+1"
damage_type = "bludgeon"
verb_first = "punch"
verb_third = "punches"
speed = 2.0

[health]
current = 100
max = 100

[attributes]
strength = 14
dexterity = 12
intelligence = 10
wisdom = 10
constitution = 14
charisma = 10

[[equipment]]
template_id = "steel_shortsword"
slot = "weapon"

[[loot.entries]]
item = "copper_coin"
chance = 100
count = { min = 5, max = 15 }

[[loot.entries]]
item = "healing_potion"
chance = 25
```

> **Unarmed Attacks:** Both mobs and races support an optional `[unarmed_attack]` section with `damage` (default `"1d4"`), `damage_type` (default `"bludgeon"`), `verb_first` (default `"punch"`), `verb_third` (default `"punches"`), optional `instrument` (e.g. `"claws"`), and optional `speed` (default `2.0`, minimum `0.5`s). This is also used whenever a character or mob is disarmed. Legacy top-level `damage` / `damage_type` fields on a mob act only as fallbacks when `[unarmed_attack]` is omitted.

> **Attributes Warning:** `[attributes]` requires **full names** (`strength`, `dexterity`, `intelligence`, `wisdom`, `constitution`, `charisma`). Abbreviated names like `str` or `dex` are silently ignored and default to `10`.

#### Mob Schema Fields

| Field                     | Type    | Default    | Description                                                                                                                                                                  |
| ------------------------- | ------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`                      | String  | —          | Unique identifier for the mob template.                                                                                                                                      |
| `name`                    | String  | —          | Display name seen in room descriptions.                                                                                                                                      |
| `description`             | String  | —          | Full description on `look` (supports color tags).                                                                                                                            |
| `short_desc`              | String  | —          | Brief description shown in room entity list. Falls back to `name`.                                                                                                           |
| `level`                   | Integer | `0`        | NPC level; affects hit/damage and XP calculations.                                                                                                                           |
| `race`                    | String  | —          | Race template ID.                                                                                                                                                            |
| `size`                    | String  | `"medium"` | Size category: `tiny`, `small`, `medium`, `large`, `huge`.                                                                                                                   |
| `armor`                   | Integer | `0`        | Base armor class value.                                                                                                                                                      |
| `damage`                  | String  | —          | Legacy fallback unarmed damage dice when `[unarmed_attack]` is omitted.                                                                                                      |
| `damage_type`             | String  | —          | Legacy fallback unarmed damage type when `[unarmed_attack]` is omitted.                                                                                                      |
| `xp_value`                | Integer | `0`        | XP awarded when killed.                                                                                                                                                      |
| `shop`                    | String  | —          | Shop template ID if this NPC is a vendor.                                                                                                                                    |
| `factions`                | Array   | `[]`       | `[[factions]]` entries with `faction_id` and `standing`. Standing `>= 0` counts as faction membership (highest `>= 0` is primary for shops and corpses); `< 0` is hostile.   |
| `aggro_factions`          | Array   | `[]`       | Explicit faction IDs this NPC aggros against (gated by `aggro_players`/`aggro_mobs`). When non-empty, narrows targeting to matching faction members.                         |
| `faction_aggro_threshold` | Integer | —          | Optional standing threshold against this NPC's own aligned faction(s). When unset, always aggros `aggro_factions` members; when set, only aggros those below this threshold. |
| `kill_impacts_faction`    | Bool    | `false`    | If true, killing this NPC adjusts the killer's faction standing (using `kill_faction_impacts`, or `-10` on aligned factions when empty).                                     |
| `kill_faction_propagate`  | Bool    | `true`     | If true, kill faction adjustments propagate 1 level deep through faction relationships.                                                                                      |
| `kill_faction_impacts`    | Array   | `[]`       | `[[kill_faction_impacts]]` entries with `faction_id` and signed `amount` applied when `kill_impacts_faction = true`.                                                         |
| `friendly`                | Bool    | `false`    | If true, never aggroes players.                                                                                                                                              |
| `banker`                  | Bool    | `false`    | If true, offers `balance`, `deposit`, and `withdraw` services.                                                                                                               |
| `ai_mode`                 | String  | `"idle"`   | AI behavior: `idle`, `wander`, `patrol`, `aggro` (alias `aggressive`).                                                                                                       |
| `patrol_route`            | Array   | `[]`       | Bare same-area room IDs for patrol waypoints (consecutive steps must be adjacent).                                                                                           |
| `wander_rooms`            | Array   | `[]`       | Bare same-area room IDs to wander (empty = any in area).                                                                                                                     |
| `wander_area`             | Bool    | `false`    | If true, wanders anywhere in the current area.                                                                                                                               |
| `aggro_range`             | Integer | `0`        | Room-distance to detect targets (`0` = same room only).                                                                                                                      |
| `aggro_players`           | Bool    | `false`    | If true, aggroes on player characters.                                                                                                                                       |
| `aggro_mobs`              | Bool    | `false`    | If true, aggroes on other NPCs.                                                                                                                                              |
| `aggro_race`              | Array   | `[]`       | Only aggro specific races (empty = all races).                                                                                                                               |
| `trainer_types`           | Array   | `[]`       | Training categories: `attributes`, `combat`, `weapon`, `magic`, `crafting`.                                                                                                  |
| `languages`               | Array   | `[]`       | Languages stored on the template (metadata only; no translation system yet).                                                                                                 |
| `scripts`                 | Array   | `[]`       | Script hooks (AI pulse uses `event = "ai"`).                                                                                                                                 |
| `health`                  | Section | —          | `{ current, max }` starting hit points.                                                                                                                                      |
| `attributes`              | Section | —          | `{ strength, dexterity, intelligence, wisdom, constitution, charisma }` (default `10`).                                                                                      |
| `unarmed_attack`          | Section | —          | Natural weapon stats (see callout above).                                                                                                                                    |
| `equipment`               | Array   | `[]`       | `{ template_id, slot }` (validated against item slot and two-handed/shield conflicts).                                                                                       |
| `loot`                    | Section | —          | `[[loot.entries]]` with `item`, `chance` (default `100`), `count` (`{ min, max }`).                                                                                          |
| `skills`                  | Array   | `[]`       | `{ id, level }`.                                                                                                                                                             |
| `params`                  | Table   | `{}`       | Optional string key-value parameters passed to attached scripts.                                                                                                             |

> **Note on `treasure_class`:** While `treasure_class` is accepted in loot entry parsing, entries without an `item` template ID are currently skipped during loot rolls.

### Items

Stored under `content/items/<item_id>.toml`.

```toml
id = "steel_shortsword"
name = "a steel shortsword"
description = "A serviceable steel shortsword."
item_type = "weapon"
subtype = "sword"
rarity = "common"
quality = "standard"
level_requirement = 1
weight = 3.0
value = 500
flags = ["metal"]

allowed_classes = ["warrior", "paladin"]
allowed_races = []
allowed_alignments = []

# Optional skill gate — checked on equip and every 5s maintenance tick
requires_skill = { id = "two_handed", level = 1 }

[weapon]
damage = "1d6"
damage_type = "pierce"
speed = 2.5
range = "melee"
hands = "one_hand"    # "one_hand" (default), "two_hand", or "one_or_two_hand"

[equipment]
slot = "weapon"

[[triggers]]
event = "on_hit"
chance = 50
script = "items/poison_proc.rhai"
target = "target"

[set]
id = "leather_set"
piece_type = "gloves"
```

#### Core Item Schema Fields

| Field                | Type         | Description                                                                                                                                                                                           |
| -------------------- | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`                 | String       | Unique identifier of the item template.                                                                                                                                                               |
| `name`               | String       | Short display name.                                                                                                                                                                                   |
| `description`        | String       | Description seen when examining the item (supports color tags).                                                                                                                                       |
| `item_type`          | String       | `weapon`, `armor`, `potion`, `scroll`, `food`, `drink`, `container`, `key`, `quest`, `misc`, `treasure`, `light`, `wand`.                                                                             |
| `subtype`            | String       | Sub-category details (e.g., `sword`, `shield`, `vest`).                                                                                                                                               |
| `rarity`             | String       | `common`, `uncommon`, `rare`, `epic`, `legendary`, `artifact`.                                                                                                                                        |
| `quality`            | String       | Craftsmanship: `poor`, `standard`, `fine`, `masterwork` (distinct from rarity).                                                                                                                       |
| `level_requirement`  | Integer      | Minimum level required to equip/use.                                                                                                                                                                  |
| `weight`             | Float        | Weight in pounds.                                                                                                                                                                                     |
| `value`              | Integer      | Vendor value in copper pieces (`100 cp = 1 sp`, `100 sp = 1 gp`, `100 gp = 1 pp`; `10,000 cp = 1 gp`).                                                                                                |
| `flags`              | Array        | Special tags: `fixed` / `!gettable` (immovable scenery, skipped by `purge all`), `unlisted` / `scenery` (hidden from floor list and `get all`).                                                       |
| `allowed_classes`    | Array        | Classes permitted to equip/use (empty = all).                                                                                                                                                         |
| `allowed_races`      | Array        | Races permitted to equip/use (empty = all).                                                                                                                                                           |
| `allowed_alignments` | Array        | Alignments permitted to equip/use (empty = all).                                                                                                                                                      |
| `requires_skill`     | Inline Table | `{ id = "skill_id", level = N }` — checked on equip and continuously every 5s maintenance tick (auto-unequips on failure).                                                                            |
| `weapon`             | Section      | Weapon stats (`damage`, `damage_type`, `speed` default `2.5`s, `range`: `melee`/`ranged`/`reach`/`thrown`, `hands`).                                                                                  |
| `armor`              | Section      | Armor class stats (`base` ≥ 0, optional `bonus` default `0`).                                                                                                                                         |
| `equipment`          | Section      | Wear `slot`: `head`, `neck`, `torso`, `arms`, `hands`, `finger`, `legs`, `feet`, `weapon`, `shield`, `ammo`, `back`, `waist`.                                                                         |
| `set`                | Section      | Links item to a set (`id`, `piece_type`).                                                                                                                                                             |
| `consumable`         | Section      | `kind`, `charges`, `max_charges`, `restore_health`/`mana`/`stamina`, `effect_script`, `depleted_template`, `replenishable`, `liquid_type`.                                                            |
| `container`          | Section      | `capacity_weight`, `max_items`, `weight_reduction_pct`, `is_drink_container`, `liquid_type` (default `"water"`), `liquid_charges`, `max_liquid_charges`, `is_closed`, `is_locked`, `key_template_id`. |
| `durability`         | Section      | `max`, `decay_rate`.                                                                                                                                                                                  |
| `triggers`           | Array        | Event-driven trigger definitions (see below).                                                                                                                                                         |
| `params`             | Table        | Optional string key-value parameters passed to attached scripts.                                                                                                                                      |

### Item Triggers

Triggers fire skills or Rhai scripts on game events for **equipped, non-broken items only** (inventory items and broken items do not trigger).

```toml
[[triggers]]
event = "on_hit"
chance = 50                      # Percentage chance (1-100)
script = "items/poison_proc.rhai"
target = "target"                # "self" or opponent (default opponent if omitted)
# cast = "weaken"                # Optional when `script` is set
# params = { key = "value" }     # Optional script parameters
```

| Event       | Fires When                                |
| ----------- | ----------------------------------------- |
| `on_wear`   | Item is worn or wielded                   |
| `on_remove` | Item is removed or unwielded              |
| `on_hit`    | Combat hit resolves (fires on both sides) |

Multiple triggers on the same item roll independently.

### Item Sets

Defined in `content/sets/<set_id>.toml`. Bonuses activate when enough pieces of the set are equipped and are re-evaluated on equip/remove and skill-gate auto-unequip.

```toml
id = "leather_set"
name = "Leather Armor Set"

[[bonuses]]
min_pieces = 2
effects = [{ effect_type = "stat", stat = "ac", amount = 1 }]

[[bonuses]]
min_pieces = 4
effects = [
    { effect_type = "stat", stat = "ac", amount = 3 },
    { effect_type = "stat", stat = "dexterity", amount = 1 }
]
```

- `id`, `name`: Unique identifier and display name.
- `bonuses`: Array of tier entries with `min_pieces`, optional `conditions` (`{ piece_type, min }`), and `effects`.
- Canonical `stat` names: `strength`, `dexterity`, `intelligence`, `wisdom`, `constitution`, `charisma`, `ac`, `armor_class`, `damage`, `attack`, `hit`, `to_hit`, `dodge`.
- Optional `params` table for script metadata.

### Item Rarity, Quality & Affixes

Items have two independent tier axes:

- **Rarity** (`rarity`): `common`, `uncommon`, `rare`, `epic`, `legendary`, `artifact` (random loot currently rolls `common` through `legendary`, with 0–4 affixes).
- **Quality** (`quality`): `poor`, `standard`, `fine`, `masterwork` (craftsmanship tier).

| Tier      | Max Affixes |
| --------- | ----------- |
| Common    | 0           |
| Uncommon  | 1           |
| Rare      | 2           |
| Epic      | 3           |
| Legendary | 4           |

#### Affix Templates

Stored in `content/affixes/<affix_id>.toml`.

```toml
id = "of_might"
name = "of Might"
description = "+2 Strength"
type = "suffix"                # prefix or suffix
stat = "strength"              # target stat name (or use `element` for elemental damage)
amount = "2"                   # integer or dice notation (e.g. "1d6")
quality_min = "uncommon"       # minimum rarity required to roll this affix
slot = ["weapon", "torso"]     # eligible slots
weight = 5                     # relative selection weight (default 1)
```

Include `"of "` directly in suffix `name` values (the engine does not auto-prepend `"of "`). When inspected with `examine`, rolled affixes are displayed in brackets alongside the item name (`[affix1 affix2] <item>`). Elemental damage affixes use `element` (e.g. `"cold"`) with dice notation in `amount` (e.g. `"1d6"`). Optional `params` table is supported.

---

## Character Systems

### Races

Stored in `content/races/<race_id>.toml`.

- Core fields: `id`, `name`, `description`, `[attributes]` (full names, default `10`), `xp_multiplier` (default `1.0`, scales build-scaled XP per level), `allowed_classes`, `allowed_alignments`, `racial_abilities` (passive IDs), `age_min` (optional; falls back to `age_default`), `age_default` (default `20`), `age_max` (default `100`), optional `[unarmed_attack]`, optional `params`.
- `[allowed_genders.<key>]`: `subject`, `object`, `possessive` pronoun strings.
- `[appearance_bounds]` (partial tables supported; omitted fields fall back to defaults): `height_min`/`height_max`/`height_default`, `weight_min`/`weight_max`/`weight_default`, `allowed_builds`/`build_default`, `allowed_hair_styles`/`hair_style_default` (empty list allows free-text), `allowed_hair_colors`/`hair_color_default`, `allowed_eye_colors`/`eye_color_default`, `allowed_skin_tones`/`skin_tone_default`.

### Classes

Stored in `content/classes/<class_id>.toml`.

- Core fields: `id`, `name`, `description`, `prestige` (bool), `hit_die` (default `8`), `[attribute_mods]`, `bab` (`full`/`medium`/`poor`), `fort_save`/`ref_save`/`will_save` (`good`/`poor`), `allowed_races`, `allowed_alignments`, `auto_skills`, `skill_pool`, `starting_skill_slots` (default `3`), `starting_items`, `[starting_gold]` (`copper`, `silver`, `gold`, `platinum`), `params`.
- Optional skill group fields: `base_groups` (granted free at creation), `default_groups` (default creation bundle), `allowed_groups` (available for Customize / `gain`), `default_skills` (standalone default skills), `creation_points` (creation point budget, default `40`). When any of `base_groups`/`default_groups`/`allowed_groups` is non-empty, character creation uses the Default vs. Customize flow instead of `skill_pool`.
- Optional resource growth fields: `hp_gain_min`/`hp_gain_max`, `mana_gain_min`/`mana_gain_max`, `stamina_gain_min`/`stamina_gain_max`, `starting_hp`/`starting_mana`/`starting_stamina`.
- `deity_policy`: `"any"`, `"none"`, `"required"`, or `{ subset = ["deity_a", "deity_b"] }`.
- `[prestige_gate]` (for prestige classes): `requires_class`, `requires_skills`, `requires_race`, `requires_alignment`, `requires_quest`, `requires_faction`, `requires_level`.

### Skills & Spells

Stored in `content/skills/<skill_id>.toml`.

```toml
id = "power_strike"
name = "Power Strike"
description = "A heavy blow trading accuracy for raw force."
skill_type = "combat"
max_rank = 100
level_requirement = 1
cooldown_secs = 8
cast_time_ms = 0
targeting = { type = "single" }
cost = { type = "stamina", value = 10 }
effect = { type = "damage", value = "2d6" }
allowed_classes = ["warrior"]
allowed_races = []
must_train = true
trainer_types = ["combat"]
use_while_fighting = true
use_while_sitting = false
script = "skills/power_strike.rhai"
```

| Field                | Type    | Required | Description                                                                                                        |
| -------------------- | ------- | -------- | ------------------------------------------------------------------------------------------------------------------ |
| `id`                 | String  | Yes      | Unique skill identifier.                                                                                           |
| `name`               | String  | Yes      | Display name.                                                                                                      |
| `description`        | String  | Yes      | In-game description.                                                                                               |
| `skill_type`         | String  | Yes      | `combat`, `magic`, `craft`, `lore`, `physical`, `social`.                                                          |
| `max_rank`           | Integer | Yes      | Maximum learnable rank.                                                                                            |
| `level_requirement`  | Integer | No       | Minimum character level.                                                                                           |
| `cooldown_secs`      | Integer | No       | Cooldown duration in seconds.                                                                                      |
| `cast_time_ms`       | Integer | No       | Cast time in milliseconds (interrupted by taking damage).                                                          |
| `targeting`          | Table   | No       | `{ type = "selftarget" \| "single" \| "room" \| "area", value = ... }`.                                            |
| `cost`               | Table   | No       | `{ type = "none" \| "stamina" \| "mana" \| "energy" \| "psi" \| "gold" \| "xp", value = ... }`.                    |
| `effect`             | Table   | No       | Effect variant: `damage`, `heal`, `buff`, `debuff`, `teleport`, `script`, or `spawn`.                              |
| `allowed_classes`    | Array   | No       | Permitted classes (empty = all).                                                                                   |
| `allowed_races`      | Array   | No       | Permitted races (empty = all).                                                                                     |
| `requires_skill`     | String  | No       | Prerequisite skill ID (checked for circular prerequisite chains).                                                  |
| `must_train`         | Bool    | No       | Requires visiting a trainer to learn/advance.                                                                      |
| `trainer_types`      | Array   | No       | Trainer categories that can teach this skill.                                                                      |
| `use_while_fighting` | Bool    | No       | Whether usable during combat.                                                                                      |
| `use_while_sitting`  | Bool    | No       | Whether usable while sitting/resting.                                                                              |
| `is_spell`           | Bool    | No       | `true` for spells (`spells` list, `cast '<spell>'`); `false` for skills (`skills` list, direct commands/passives). |
| `class_levels`       | Map     | No       | Per-class unlock level overrides (`1..=50`), falling back to `level_requirement`.                                  |
| `class_costs`        | Map     | No       | Per-class Creation Point (CP) cost when bought standalone during Customize or `gain`.                              |
| `script`             | String  | No       | Rhai script path relative to `content/scripts/`.                                                                   |
| `params`             | Table   | No       | Optional string key-value parameters.                                                                              |

### Skill & Spell Groups

Stored in `content/skill_groups/<group_id>.toml`.

```toml
id = "combat"
name = "Combat"
kind = "spell_school" # "skill_group" | "spell_school"
description = "Offensive elemental and arcane force magic."

[class_costs]
mage = 4

[[entries]]
skill_id = "magic_missile"
level = 1

[[entries]]
skill_id = "fireball"
level = 22
# Optional per-class unlock override & starting proficiency (%):
# class_levels = { mage = 22 }
# starting_rank = 1
```

### Passive Traits

Stored in `content/passives/<passive_id>.toml`.

```toml
id = "dwarven_resilience"
name = "Dwarven Resilience"
description = "Hardened by stone and mountain air."

[[effects]]
effect_type = "stat"
target = "constitution"
amount = 1
```

| Field         | Type   | Description                                          |
| ------------- | ------ | ---------------------------------------------------- |
| `id`          | String | Unique passive identifier.                           |
| `name`        | String | Display name.                                        |
| `description` | String | Description shown to players.                        |
| `effects`     | Array  | Array of `{ effect_type, target, amount? }` entries. |
| `params`      | Table  | Optional string key-value parameters.                |

### Combat Stances

Stored in `content/stances/<stance_id>.toml`. Players switch stances with the `stance` command. Built-in fallback stances are `defensive`, `offensive` (alias `aggressive`), and `berserk`; the default content tree ships `defensive.toml`, `evasive.toml`, and `offensive.toml`.

```toml
id = "evasive"
name = "Evasive"
ac_bonus = 3
attack_penalty = 1
damage_bonus = 0
ac_penalty = 0
min_level = 3
```

| Field            | Type    | Default | Description                                       |
| ---------------- | ------- | ------- | ------------------------------------------------- |
| `id`             | String  | —       | Unique stance identifier.                         |
| `name`           | String  | —       | Display name.                                     |
| `ac_bonus`       | Integer | `0`     | Flat bonus added to AC.                           |
| `attack_penalty` | Integer | `0`     | Penalty subtracted from attack rolls.             |
| `damage_bonus`   | Integer | `0`     | Flat bonus added to damage.                       |
| `ac_penalty`     | Integer | `0`     | Penalty subtracted from AC.                       |
| `min_level`      | Integer | `1`     | Minimum character level required.                 |
| `params`         | Table   | `{}`    | Optional string key-value parameters for scripts. |

### Deities

Stored in `content/deities/<deity_id>.toml`.

- Fields: `id`, `name`, `description`, `alignment`, `symbol`, `favored_weapon`, `tenets`, `domains`, `allowed_races`, `allowed_classes`, `allowed_alignments`, `params`.
- `[prayer_effect]`: `buff_id`, `duration_secs`, `cooldown_secs`, `description`, plus optional restoration and flavor fields: `restore_hp_percent`, `restore_mana_percent`, `restore_stamina_percent` (`0.0`–`1.0`), `restore_hp_flat`, `restore_mana_flat`, `restore_stamina_flat`, and `messages`.

---

## Realm Systems: Quests, Factions, Shops & Crafting

### Quests

Stored in `content/quests/<quest_id>.toml`.

| Field               | Type    | Required | Description                                                                                                      |
| ------------------- | ------- | -------- | ---------------------------------------------------------------------------------------------------------------- |
| `id`                | String  | Yes      | Unique quest identifier.                                                                                         |
| `name`              | String  | Yes      | Player-facing quest title.                                                                                       |
| `description`       | String  | Yes      | Quest journal description.                                                                                       |
| `level_requirement` | Integer | No       | Minimum level (default `0`).                                                                                     |
| `repeatable`        | Bool    | No       | Allow repeating after completion (default `false`).                                                              |
| `auto_complete`     | Bool    | No       | Complete immediately when all objectives are met (default `false`).                                              |
| `giver_npc`         | String  | No       | Mob template ID of the quest giver.                                                                              |
| `turn_in_npc`       | String  | No       | Mob template ID for quest turn-in.                                                                               |
| `prerequisites`     | Array   | No       | Quest IDs required before accepting.                                                                             |
| `objectives`        | Array   | Yes      | Objective tables (see below).                                                                                    |
| `rewards`           | Section | Yes      | `xp`, `gold`, `[[rewards.items]]` (`item_template_id`, `count`), `[[rewards.faction]]` (`faction_id`, `amount`). |
| `scripts`           | Section | No       | Optional `on_accept`, `on_update`, and `on_complete` Rhai script paths.                                          |
| `params`            | Table   | No       | Optional string key-value parameters.                                                                            |

**Objective types:**

- **Kill**: `{ type = "Kill", mob = "wolf", count = 3 }`
- **Gather**: `{ type = "Gather", item = "wolf_pelt", count = 2 }`
- **Deliver**: `{ type = "Deliver", item = "old_letter", npc = "mayor" }`
- **Explore**: `{ type = "Explore", room = "midgaard:temple_altar" }`
- **Talk**: `{ type = "Talk", npc = "old_hermit" }`

### Factions

Stored in `content/factions/<faction_id>.toml`.

| Field               | Type    | Required | Description                                                                  |
| ------------------- | ------- | -------- | ---------------------------------------------------------------------------- |
| `id`                | String  | Yes      | Unique faction identifier.                                                   |
| `name`              | String  | Yes      | Display name.                                                                |
| `description`       | String  | Yes      | Faction lore description.                                                    |
| `starting_standing` | Integer | Yes      | Default reputation score for new characters.                                 |
| `min_standing`      | Integer | No       | Minimum reputation score (default `-10000`).                                 |
| `max_standing`      | Integer | No       | Maximum reputation score (default `10000`).                                  |
| `ranks`             | Array   | Yes      | `[[ranks]]` entries with `name` and `threshold`.                             |
| `relationships`     | Map     | No       | Inter-faction propagation multipliers keyed by other faction ID.             |
| `aggro_below`       | Integer | Yes      | Standing threshold below which faction NPCs automatically attack the player. |

### Shops

Stored in `content/shops/<shop_id>.toml`. Attached to an NPC via the mob's `shop` field. The mob's primary aligned faction (`standing >= 0`) selects the active `price_mods` rank tier.

```toml
id = "elias_wares"
name = "Elias's General Store"
buy_rate = 0.5
sell_rate = 1.5
restock_secs = 300
buy_types = ["potion"]

[price_mods]
Adored = 0.85
Friendly = 0.95
Neutral = 1.0
Hostile = 1.5

[params]
haggle_floor = "0.75"
insult_floor = "0.60"
haggle_rounds = "4"
haggle_cooldown_secs = "300"

[[inventory]]
item = "healing_salve"
count = { min = 2, max = 5 }
price = 0    # 0 uses item's base value; non-zero overrides base copper price before sell_rate × rep_mult
```

| Field          | Type    | Description                                                                                              |
| -------------- | ------- | -------------------------------------------------------------------------------------------------------- |
| `id`           | String  | Unique shop identifier.                                                                                  |
| `name`         | String  | Shop display name.                                                                                       |
| `buy_rate`     | Number  | Fraction of base value paid when buying from players.                                                    |
| `sell_rate`    | Number  | Multiplier applied to the base copper price when selling to players.                                     |
| `restock_secs` | Integer | Seconds between automatic restocks.                                                                      |
| `inventory`    | Array   | `item` (template ID), `count` (`{ min, max }` table), `price` (required integer; `0` uses item `value`). |
| `buy_types`    | Array   | Item types/subtypes bought back from players (empty = buys nothing).                                     |
| `price_mods`   | Map     | Price multiplier per faction rank (defaults to `1.0` if no match).                                       |
| `params`       | Map     | Haggling knobs: `haggle_floor`, `insult_floor`, `haggle_rounds`, `haggle_cooldown_secs`.                 |

### Crafting Recipes

Stored in `content/recipes/<recipe_id>.toml` (optional directory).

- Fields: `id`, `name`, `description`, `station`, `[skill_requirement]` (`id`, `rank`), `difficulty`, `[[materials]]` (`template_id`, `quantity`), `[result]` (`template_id`, `quantity`), `success_chance`, `quality_scaling`, optional `script`.

---

## Realm-Wide Config & Assets

### Reserved Character Names (`reserved_names.toml`)

`content/reserved_names.toml` controls which character names are blocked during character creation, organized into five lists:

- **`system`**: Engine, targeting, and menu keywords blocked for everyone.
- **`imm_only`**: Staff and authority names reserved exclusively for Immortal+ accounts.
- **`blocked_prefixes`**: Lowercase prefixes (e.g. `admin`, `imm`, `god`, `gm`, `mod`) reserved exclusively for Immortal+ accounts.
- **`creatures`**: Generic fantasy creatures, beasts, monsters, races, classes, and NPC archetypes blocked for everyone.
- **`custom`**: Realm-specific custom names blocked for everyone.

If `reserved_names.toml` is missing, built-in fallback lists apply automatically. In addition to `reserved_names.toml`, character creation automatically rejects names matching any loaded deity, mob/NPC, race, class, faction, stance, area, room, portal keyword, skill, social, built-in command, script-registered command, or contextual entity command registered on loaded rooms, mobs, or items.

### Social Emotes (`socials.toml`)

Stored at `content/socials.toml` as a table keyed by social ID. Each entry supports `name`, `char_no_target`, `room_no_target`, `char_self`, `room_self`, `char_target`, `room_target`, and `target_char`.

Pronoun tokens: `$n`/`$N` (actor/target name), `$m`/`$M` (him/her/them), `$s`/`$S` (his/her/their), `$o`/`$O` (he/she/they).

### Weather (`weather.toml`)

Stored at `content/weather.toml`.

- `[conditions.<id>]`: `name`, `description`, `severity` (`minor`/`severe`), `condition_type` (`base`/`modifier`), and `[conditions.<id>.effects]` (`damage_fire`, `damage_lightning`, `ranged_accuracy`, `ranged_accuracy_pct`, `ranged_attack`, `dexterity`, or any `damage_<type>` modifier).
- `[seasons.<season>]`: `available = [...]` list of condition IDs.
- `[zones.<zone>.<season>]`: Probability weight map for each weather condition.

### Text Assets (`motd.txt` & `banner.txt`)

- `content/motd.txt` — Message of the Day shown after login (supports color tags, hot-reloaded on save).
- `content/banner.txt` — Pre-login welcome banner displayed on initial connection (hot-reloaded on save).

---

## In-Game Builder (OLC) Commands

Builders and higher staff inspect and edit the realm in-game using OLC commands. On a running server, **all content-mutating OLC commands require entering Builder Preview mode first** (`@preview enter`) and write exclusively to `content/.staging/` without affecting live players or committed files until published.

### Preview & Realm Building (Builder+)

- `@preview <enter|exit|reload|status>` — Enter or exit the isolated Builder Preview realm (`[PREVIEW]` prompt), reload from committed + `.staging/`, or inspect staging diff/revision status.
- `@area <create|list|edit|delete|reset|save|desc>` — Manage area templates (`desc <area_id> [show|raw|edit]`; mutations require preview mode).
- `@dig <direction> <room_id> <room_name>` — Digs a new room and bidirectional exit (preview mode; refused in the Void).
- `@link <direction> <target_room_key>` — Links an exit from the current room (preview mode; refused in or to the Void).
- `@unlink <direction>` — Removes an exit (preview mode; refused in the Void).
- `@set <self|room|target> <field> <value>` — Modifies properties (room edits require preview mode; refused in the Void).
- `@desc [show|raw|edit|set <text>|<text>]` — Views or edits the current room description. The multi-line editor supports `.` (save), `/q` or `@q` (cancel), `/l` (raw list), `/r` (rendered color preview), `/d [n]` (delete line), `/c` (clear), and `/h` (help), capped at 50 lines / 8,192 bytes.
- `@room delete [room_key]` — Deletes a room (preview mode).
- `@portal <add|remove|hide|show|list|desc|room_desc>` — Manages room portals. `list` and `desc|room_desc <name> [show|raw]` are read-only and work outside `@preview`; mutating subcommands (`add`, `remove`, `hide`, `show`, `desc|room_desc edit|<text>`) require preview mode and refuse the Void. Mark portals `flags = ["hidden"]` to omit them from room prose while allowing `look <keyword>` / `enter <keyword>`.
- `@mob <add|remove|desc|edit>` — Spawns/despawns mobs in the room or edits mob template descriptions/fields (template edits require preview mode).
- `@item <create|desc|edit|delete>` — Creates, edits, or deletes item templates in preview mode (`desc` supports `show`/`raw`/`edit`).
- `@load <item|mob> <template_id> [count] [player]` (alias: `@spawn`) — Spawns items (count 1–20; targeting another player requires Immortal+) or mobs (count 1–10).
- `@validate [area_id]` — Reports fatal cross-reference errors on the loaded realm templates (preview or live).
- `@report <list [open|closed]|view <id>|close <id> [notes]|reply <id> <message>>` — Manages player bug/idea/typo/complaint reports.
- `immtalk` (alias: `imm`), `wizwho`, `wizin`, `holylight` — Staff communication and visibility controls (see [Immortal Guide](immortal_guide.md)).

### Other `@` Staff Commands

- `@locate [item|mob|player|room] <query>` — Searches the realm for matching entities (Immortal+).
- `@starter <player|self> [class_id]` — Grants starter equipment/setup (Immortal+).
- `@teleport <player> <area:room_id|target_player>` — Teleports a player (Immortal+).
- `@award <xp_amount>` — Grants XP to yourself (Admin).

There are no in-game `@commit` or `@discard` commands; publishing or discarding staged `.staging/` edits is performed through MCP (`content_commit`, `content_discard`), `/ws/rpc`, or Spade.

---

## Validation and Integrity Checks

The engine validates content on startup, via `oxide-server --validate-content`, and through the MCP `validate` (full errors + warnings) and `validate_content_dag` (circular skill prerequisite check) tools.

**Fatal errors** (block startup/commit):

- Invalid TOML syntax or unsupported `format_version`.
- Broken exit, portal, spawn, room content, quest (`Explore`), or mob patrol/wander room references (including non-adjacent consecutive patrol steps).
- Missing referenced templates (races, classes, sets, shops, factions, skills, skill groups, loot items, quest NPCs/items/factions, prerequisites, container `key_template_id`, consumable `depleted_template`).
- Invalid `item_type`, `rarity`, `quality`, `weapon.hands`, negative `armor.base`, or canonical stat names on skills, sets, non-elemental affixes, and passives.
- Invalid class/item/mob constraints (class `auto_skills`/`skill_pool`/`starting_items` mismatches, non-prestige class `level_requirement > 1` starting items, mob equipment slot mismatch, two-handed weapon + shield conflict).
- Circular skill prerequisite chains (`validate_content_dag`).

**Non-fatal warnings**:

- Armor items (`item_type = "armor"`) missing an `[armor]` section.
- Class skills whose `allowed_races` excludes a race allowed by the class.
- Zero spawn points across all areas (new characters fall back to the Void).
- Spatial geometry warnings (mismatched exit distances, non-opposite return exits, overlapping same-area 3D coordinates — suppressed by `non_euclidean`).

---

## Hot-Reloading & Publishing Changes

Local `.toml` template hot-reloading is **disabled** so live player state, items, and room entities never drift out of sync with disk edits. Instead, publishing follows two paths:

- **Local disk edits / MCP offline mode:** Edit TOML files under `content/`, validate (`oxide-mcp` `validate` or `oxide-server --validate-content`), and **restart the game server** to load the updated templates. (Rhai scripts, `content/motd.txt`, and `content/banner.txt` hot-reload automatically when saved.)
- **Live server workflow (MCP remote mode & in-game `@preview`):**
  1. Both MCP writes and in-game `@preview` OLC edits write into `content/.staging/` rather than committed files or live memory.
  2. Builders test uncommitted changes in-game via `@preview enter` / `@preview reload`.
  3. Staff commit hot-safe changes (or Admins commit structural/deletion changes that require a restart) via MCP `content_commit`, `/ws/rpc`, or Spade. Deletions are checked for database referential integrity before committing. Structural/delete commits promote to disk and flag the server as pending restart.
