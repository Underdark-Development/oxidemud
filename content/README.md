# OxideMUD Content Directory (`content/`)

This directory contains all game data templates, server configuration files, text banners, and dynamic Rhai scripts. OxideMUD follows a strict **driver/content separation design**: the engine binary (`oxide-server`) provides networking, persistence, and ECS execution, while all game content, balance formulas, and scripting logic live in this directory.

---

## Server Configuration & Data Files

The following server-level data and text asset files live in the root of `content/`:

- **`motd.txt`** — Message of the Day banner displayed to players immediately after logging into the game.
- **`banner.txt`** — Welcome ASCII art banner displayed on initial socket connection before authentication.
- **`reserved_names.toml`** — Reserved character names and staff prefixes blocked during character creation (`system`, `imm_only`, `blocked_prefixes`, `creatures`, and `custom`).
- **`rules.toml`** — Configurable world gameplay rules (`format_version = 1`), covering all 9 gameplay domains: `[progression]`, `[creation]`, `[skills]`, `[combat]`, `[death]`, `[regen]`, `[groups]`, `[economy]`, and `[world]`. Comments are placed strictly on lines above each section/key. Note that `recall` is a non-overridable built-in engine skill whose behavior knobs (`recall_starting_rank`, `recall_stamina_cost_percent`, `recall_skill_check_enabled`) live under `[world]`.
- **`socials.toml`** — Social emote verb definitions (`bounce`, `nod`, `smile`, `giggle`, etc.) supporting target and untargeted messaging.
- **`weather.toml`** — World weather system data definitions, seasonal climate weight matrices, base weather types, and room/area weather modifiers.

> **Note:** `server.toml` (the master engine configuration file) lives in the **server base directory** alongside `content/`, not inside `content/`.

---

## Content Category Subdirectories

Game content is organized into subdirectories by template category. All content templates use TOML data format, while dynamic behaviors use Rhai scripts (`.rhai`). On a running server, live edits via MCP or in-game `@preview` OLC stage into `content/.staging/` until committed.

- **`affixes/`** — Item prefix and suffix stat or elemental modifier templates.
- **`areas/`** — Zone and room layout definitions supporting hierarchical parent/sub-area nesting. Each area lives in its own directory (`content/areas/<area_id>/`):
  - **`area.toml`** — Master zone metadata file containing the area's display name, recommended level range, climate, spawn entries, author details, reset intervals, and zone-wide flags.
  - **`rooms/`** — Subdirectory containing individual room definition files (`.toml`) specifying descriptions, optional floor `z` level, directional exits, keyword portals, and room contents for this zone.
  - **`areas/`** — Optional subdirectory containing nested sub-areas (`content/areas/<area_id>/areas/<sub_area_id>/`), allowing sub-zones to define their own `area.toml` and `rooms/` hierarchy while maintaining dot-notated parent linkage (e.g. `parent_id.sub_id`).
- **`classes/`** — Character class templates (creation attribute modifiers, hit dice, saving throws, BAB progression, auto-granted skills, deity policies, and prestige gates).
- **`deities/`** — Deity templates and prayer blessing buff definitions.
- **`factions/`** — Faction definitions, starting/min/max standing, rank thresholds, inter-faction relationship multipliers, and aggro thresholds.
- **`items/`** — Equipment, weapon, armor, container, and consumable item templates.
- **`mobs/`** — Non-Player Character (NPC) templates (monsters, merchants, trainers, bosses).
- **`passives/`** — Passive trait definitions and racial/class passive skill behaviors.
- **`quests/`** — Quest templates (objectives, prerequisites, rewards, and optional lifecycle scripts).
- **`races/`** — Playable race templates (base attribute modifiers, pronouns, appearance bounds, racial abilities, and unarmed attack defaults).
- **`recipes/`** — Optional crafting recipe templates (stations, material lists, skill requirements, and results; supported by the engine even when empty).
- **`scripts/`** — Rhai dynamic script files (`.rhai`) organized into `items/`, `mobs/`, `quests/`, `rooms/`, `skills/`, and `spells/` subdirectories.
- **`sets/`** — Item set bonus threshold specifications.
- **`shops/`** — Vendor shop definitions (inventory lists, buy/sell rates, faction price modifiers, haggling parameters, and restock policies).
- **`skills/`** — Unified skill and spell templates (resource costs, cooldowns, trainer prerequisites, gates, `is_spell`, `class_levels`, `class_costs`).
- **`skill_groups/`** — Group-based skill group and spell school definitions (`entries` with unlock levels and starting ranks, per-class creation point costs).
- **`stances/`** — Martial and combat stance definitions.
