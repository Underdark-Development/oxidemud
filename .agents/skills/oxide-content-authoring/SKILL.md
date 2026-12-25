---
name: oxide-content-authoring
description: >-
  Guides authoring, expanding, balancing, and auditing OxideMUD TOML content
  (areas, rooms, mobs, items, sets, classes, races, skills, quests, shops,
  factions) and Rhai content scripts. Use when creating or editing files under
  content/, resolving map geometry overlaps, tuning combat balance, or
  hardening TemplateRegistry validation.
---

# OxideMUD Content Authoring & Auditing

## Canonical Schema & Engine Constraints

1. **Valid stat names only (`VALID_STAT_NAMES`):** Never use invented names like `stat = "armor"`. Sets, non-elemental affixes, `stat`/`stat_bonus` passives, and skill `Buff`/`Debuff` effects MUST use canonical names from `oxide_core::templates::VALID_STAT_NAMES`: `strength`, `dexterity`, `intelligence`, `wisdom`, `constitution`, `charisma`, `ac`, `armor_class`, `damage`, `attack`, `hit`, `to_hit`, `dodge`.
2. **Verify engine support before adding fields/directories:** Check `core/src/templates/` before introducing new TOML keys or content folders (e.g., skill resource types are strictly `"mana"`, `"stamina"`, or `"none"` — never `"energy"`; there is no `content/recipes/` loader).
3. **Cross-reference integrity:**
   - Every class's `starting_items` must exist, pass class gates, and have `level_requirement <= 1` for non-prestige classes.
   - Every class's pool skills must include that class in `allowed_classes` and cover at least one allowed race for that class.
   - Check `item.triggers[].cast`, `mob.skills[].id`, `skill.requires_skill`, `mob.faction`, `quest.rewards.faction[].faction_id`, and `faction.relationships` keys against existing templates.
   - Verify mob equipment slots match item slots and do not combine a two-handed weapon with a shield.
   - Keep `patrol_route` and `wander_rooms` strictly adjacent step-by-step along real room exits.

### Adjacently-Tagged `Targeting` TOML Syntax

- Single target: `targeting = { type = "single", value = { range = 1 } }`
- Room AoE: `targeting = { type = "room" }`
- Self target: `targeting = { type = "selftarget" }`
- Optional target (e.g., `power_attack`, `identify`): pair `targeting` with `params = { optional_target = "true" }`.

### Rhai Script Safety & Sandbox Caps

- **AoE target selection:** Use `hostile_targets_in_room()` (filters players, friendlies, `Immortal`, `Wizin`, `Switched` originals, groupmates, and visibility) instead of raw `entities_in_room()`.
- **Debuff guards:** Gate debuff/proc effects behind `if dealt > 0 && get_hp(target) > 0` so safe-room/blocked/killing hits never apply lingering effects.
- **Active sandbox limits:** `no_module` (no `import`/`export`), `eval` disabled, 256 KiB max script file size, 8 `spawn_mob`/execution (`&Room` required), 64 emitted messages/execution, `0..=86_400s` cooldown/effect clamps (cap 64 effects/entity), `0..=health/mana/stamina.max` stat clamps, `0..=1000` skill rank clamp, `Player`/`Room` protected from `despawn`, `VoidRoom` rejected by `move_entity`, `DYNAMIC_SKILLS` capped at 128.

## Map Geometry & Spatial Layout

1. **Resolve overlaps with exit `distance` first:** When rooms collide on the 3D map grid, prefer setting `distance = 2` (or aligning diagonal exits) rather than contorting room topology or breaking natural geography. Keep connecting reverse exits symmetric in distance.
2. **Intentional mazes (`"non_euclidean"`):** When twisting, looping, or disorienting geometry is intentional, add `"non_euclidean"` to `area.flags` (whole area) or `room.flags` (specific room) to suppress spatial geometry warnings (overlaps, reverse-direction mismatches, exit distance mismatches) without suppressing fatal `validate()` errors.
3. **Sync prose with exit directions:** Whenever you add, move, or reorient an exit (especially hidden exits), re-read the room description and any clue text so compass directions match the actual `[exits]` keys.

## World & Gameplay Design Conventions

- **Mobs:** Never ship naked placeholder mobs with flat `10` stats. Give every mob role-appropriate attributes, HP, natural armor, `[unarmed_attack]`, thematic equipment kits, `faction`/`friendly`, and skills. Avoid co-spawning weak passive mobs in the same room as `aggro_mobs` creatures unless intended.
- **Locked doors & keys:** Place keys meaningfully away from the locked door and gate them behind a mob drop, quest step, or hidden location with a discoverable clue trail.
- **Shops & item sets:** Stock vendors with incremental upgrades over L1 starter gear, and spread set pieces across mixed sources (vendor purchase, quest reward, and mob drops).
- **No orphan content:** Do not place unused items on room floors or leave dangling `quest:*` flags when no quest or mechanic consumes them.
- **Combat balance:** Audit mob HP/AC/DPS and TTK against `oxide-core`'s actual combat and simulator formulas across the target level band rather than eyeballing numbers.

## Verification Checklist

Run sequentially from `oxidemud/` after content changes:

1. **Content preflight (must report `0` errors, `0` warnings):**
   `cargo run -p oxide-bin --offline -- --validate-content`
2. **Rhai content scripts:**
   `cargo test -p oxide-scripting test_all_content_scripts_compile_and_pass_test_functions --offline`
3. **Live-content loading assertions (update if mob/area/class/race/quest counts changed):**
   `cargo test -p oxide-bin init::tests --offline` and `cargo test -p oxide-bin templates::tests --offline`
4. **If an audit uncovered a silent bug class:** Add a fatal check to `TemplateRegistry::validate()` (or warning to `validate_warnings()`), align `spade` (`tui/`) and `oxide-mcp`, and update `docs/builder_manual.md` in the same session.
