# Game Mechanics

This reference is for server administrators and realm builders covering the rules, formulas, and player-facing systems that drive combat, progression, exploration, economy, and social play in OxideMUD.

> **Configurable Defaults:** Gameplay numbers described below (such as `max_level = 50`, XP mode, practice caps, PvP toggle, death/corpse behavior, regen multipliers, economy limits, movement stamina, and `recall` settings) reflect default values configurable in `content/rules.toml`.

---

## Combat System

Combat runs on a periodic **Combat Pulse** (default **every 2 seconds**, configurable via `combat.pulse_secs`). Each pulse, engaged combatants swing based on their weapon speed timer (minimum `0.5s` swing interval; fast weapons can strike more than once per pulse).

### 1. Attack Flow

1. **Target Verification:** Checks that attacker and target exist, are conscious/alive, in the same room, and allowed to fight (safe rooms block combat; mortal PvP is disabled by default and controlled by `combat.pvp_enabled` in `content/rules.toml`).
2. **Hit Check:** Rolls a `d20` and compares against the defender's Armor Class plus dodge bonuses.
3. **Damage Calculation:** Calculates base damage, applies modifiers and resistances, and triggers post-hit elemental affix damage and durability wear.
4. **Effects & Interruptions:** Taking damage interrupts active spellcasting when `combat.interrupt_casting_on_damage` is enabled. Active on-hit triggers and combat hooks fire for both sides.
5. **Death & Rewards:** NPCs die at `HP <= 0`. Players fall unconscious at `HP <= 0` and die at `HP <= -10` (configurable under `[death]`).

### 2. To-Hit Formula

```text
Roll + BAB + Strength Modifier + Attack Bonuses + Stance + Dual Wield Penalty + Modifiers >= AC + Dodge
```

- **Roll:** Random integer from `1` to `20`.
- **BAB (Base Attack Bonus):** Derived from class progression (falls back to character level when absent).
- **Strength Modifier:** `(Strength - 10) / 2` (integer division).
- **Attack Bonuses:** Sum of skill, passive, affix, and group formation `attack`/`hit`/`to_hit` bonuses.
- **Stance:** Active combat stance attack modifier.
- **Modifiers:** Script hit modifiers and weather `ranged_accuracy` / `ranged_accuracy_pct` (for ranged/thrown weapons).
- **Natural 1:** Always misses.
- **Natural 20 (Critical Hit):** Always hits and doubles calculated damage.

### 3. Defense (Armor Class) Formula

```text
AC = 10 + Level + Dexterity Modifier + Innate Armor + Equipped Armor + AC Bonuses + Stance
```

- **Equipped Armor:** Sum of `base + bonus` across all non-broken equipped armor and shields (broken items with `durability == 0` contribute `0`).
- **Shield Bonus:** A shield contributes its actual armor value (not a flat `+2`).
- **AC Bonuses:** Sum of `ac`/`armor_class` bonuses from buffs, passives, sets, and group formations.

### 4. Damage Formula

```text
Armed:   Damage = Weapon Dice + Strength Bonus + Damage Bonuses + Stance + Weather
Unarmed: Damage = Unarmed Dice + Strength Modifier + Level Bonus
```

- **One-Handed:** Full Strength Modifier.
- **Two-Handed:** `1.5×` Strength Modifier (rounded).
- **Off-Hand (Dual-Wield):** `0.5×` Strength Modifier (rounded).
- **Weather:** Matching `damage_<type>` and `ranged_attack` modifiers.
- **Unarmed:** Uses the entity's configurable unarmed attack (defaults to `1d4` bludgeon, `2.0s` speed). **Level Bonus** (`Level / 5`, integer division) applies to **players only**, not NPCs.

Final damage is clamped to a minimum of `1`, modified by script damage hooks, and followed by any post-hit elemental affix damage.

### 5. Weapon Styles, Flee & Casting

- **Two-Handed:** `1.5×` Strength damage bonus, **`1.2×` swing interval** (slower swings), and automatically unequips any shield/off-hand item.
- **Dual-Wield:** Primary hand `-2` to hit, off-hand `-4` to hit (halved to `-1` / `-2` with **Ambidexterity**). Off-hand deals `0.5×` Strength damage.
- **Flee (`flee`):** Checks `1d20 + DEX_mod >= combat.flee_dc` (default `10`) and moves through a random open, unlocked, visible exit.
- **Spellcasting (`use` / `cast`):** Cast times resolve every 250 ms and are **interrupted when taking damage** by default.

### 6. Item Durability & Repair

Weapons and armor wear down during combat. Broken items (`durability == 0`) grant `0` armor, cannot attack, and do not fire triggers.

- `repair <item>` (alias: `fix`) — Repairs a damaged item at a blacksmith/forge for **2 gold per missing durability point**.

---

## Damage Types & Resistances

Ten damage types are supported: `slash`, `pierce`, `bludgeon`, `fire`, `cold`, `lightning`, `acid`, `poison`, `magic`, and `true` (bypasses standard resistances).

| Multiplier | State      | Effect on Incoming Damage          |
| ---------- | ---------- | ---------------------------------- |
| `2.0`      | Vulnerable | Double damage                      |
| `1.0`      | Normal     | Standard damage                    |
| `0.5`      | Resistant  | Halved damage (rounded)            |
| `0.0`      | Immune     | Zero damage                        |
| `-1.0`     | Absorbed   | Reverses damage to heal the target |

---

## Death, Unconsciousness, Ghosts & Corpses

| Condition           | Entity Type | Result                                                  |
| ------------------- | ----------- | ------------------------------------------------------- |
| `HP <= 0`           | NPC         | Immediate death; corpse with loot drops, NPC despawned. |
| `-10 < HP <= 0`     | Player      | **Unconscious**; bleeds **1 HP per big tick**.          |
| `HP <= -10`         | Player      | **Dead**; death mode triggers (`ghost` or respawn).     |
| `die` (unconscious) | Player      | Voluntary death; triggers death handling immediately.   |

### Death Modes (`death.death_mode`)

- **`ghost` (default):** Spawns a player corpse, resets HP to `1`, returns the player to their recall room as a ghost (if already in the Void, they remain there), and lets them recover via `reclaim` or temple `revive`.
- **`temple_respawn`:** Respawns the player alive immediately at their recall temple with reduced resources (defaults: `5%` HP, `10%` Mana, `10%` Stamina).

### Gear Safety & XP Penalty

- **Equipment & Inventory on Death:** By default (`drop_equipment_on_death = false`, `drop_inventory_on_death = false`), gear stays safely on the player (taking `death_durability_loss_percent`, default `5%`, durability wear) so restarts or corpse decay cannot permanently destroy items. If dropping is enabled, items transfer to the player's corpse instead.
- **XP Penalty:** Lose `death.xp_loss_percent` (default **10%**) of current XP, capped to prevent losing more than `death.xp_loss_max_levels_back` (default **5**) levels (minimum level 1).

### Corpses & Looting

When a character or NPC dies, a transient corpse spawns in the room (not saved across server restarts):

- **Player corpses:** Decay after **30 minutes** (`player_corpse_decay_secs = 1800`).
- **NPC corpses:** NPC equipped items despawn on death; NPC corpses hold inventory plus **rolled loot-table drops** and decay after **5 minutes** (`npc_corpse_decay_secs = 300`).
- **Expiration:** Remaining items drop onto the room floor when a corpse decays.
- **Loot rules** (enforced by `loot`):
  - **Public:** Anyone can loot (default for NPC corpses).
  - **OwnerOnly:** Only the owner can loot (default for player corpses).
  - **GroupOnly:** Only the owner or their group members can loot.
  - **Faction:** Only players meeting the required faction standing can loot.
- **Commands:**
  - `loot <corpse>` — Transfers items from a corpse to your inventory (subject to the loot rule).
  - `corpse` (alias: `locatecorpse`) — Shows your corpse's room, decay countdown, and a shortest-path direction hint.
  - `reclaim` — Recovers your corpse from the same or an adjacent room (`reclaim_adjacent_room = true`), refunds `reclaim_xp_refund_percent` (default **50%**) of death XP loss, restores HP (`reclaim_hp_percent`), and grants `reclaim_grace_secs` (default **8s**) of non-aggro protection (cleared immediately on attack or offensive cast).
  - `revive` — With your corpse nearby, delegates to `reclaim`. Without your corpse in an `allow_revive` room, restores life and HP while applying optional **Resurrection Sickness** (`revive_sickness_secs = 120`, `-25%` combat penalty) and extra durability wear (`revive_extra_durability_loss_percent = 10%`).

### Unconscious & Ghost States

Players at `-10 < HP <= 0` lose **1 HP per big tick** (30–90s randomized, configurable). Only `quit`, `score`, `help`, and `die` are allowed while unconscious.

| Ghost Allowed                                | Ghost Blocked                                  |
| -------------------------------------------- | ---------------------------------------------- |
| `look`, `say` (ghost text), `tell`, `reply`  | Combat, equipment, and inventory commands      |
| `die`, `corpse`, `reclaim`, `revive`, moving | Rest state changes (`sit`, `rest`, `sleep`, …) |
| `score`, `help`, `quit`                      |                                                |

- **Doors:** Controlled by `ghost_pass_doors` — defaults to `"closed"` (ghosts phase through closed unlocked doors; `"all"` passes locked doors too; `"none"` blocks both).
- **Speech Garbling:** Optional `ghost_speech_garble` (default `false`) turns ghost local `say` into eerie whispers for living non-staff listeners without ghost sight while keeping custom ghost-say colors intact.
- **Visibility:** Living players cannot see ghosts directly; when a ghost arrives, they see _"You feel a sudden chill in the air."_ Observers with **`detect_ghost`**, other ghosts, `Immortal+` staff, or `HolyLight` see ghosts normally.

---

## Rest States & Regeneration

| State        | Movement | Combat | Regen Multiplier      |
| ------------ | -------- | ------ | --------------------- |
| Standing     | Yes      | Yes    | `1.0×`                |
| Sitting      | No       | No     | `2.0×`                |
| Resting      | No       | No     | `3.0×`                |
| Sleeping     | No       | No     | `5.0×`                |
| In Combat    | Yes      | Yes    | `0.25×`               |
| Unconscious  | No       | No     | `0.0×` (`-1 HP/tick`) |
| Dead (ghost) | Yes      | No     | `0.0×`                |

- `sit` — Transitions from Standing, Resting, or Sleeping to Sitting.
- `rest` — Transitions to Resting.
- `sleep` — Transitions to Sleeping.
- `wake` / `stand` — Transitions back to **Standing**.

Stun, casting, unconscious, and dead block rest commands. Sitting or resting combatants are automatically stood up on the next combat pulse.

### Game Loop Ticks

Intervals marked _(configurable)_ default to the values below and can be tuned in `content/rules.toml`:

| Tick         | Interval             | Responsibility                                                                                                                                                           |
| ------------ | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Player State | 250 ms               | Stun timers and spellcast completion.                                                                                                                                    |
| Skill Decay  | 1 s                  | Cooldowns and timed effect expirations.                                                                                                                                  |
| Room Pulse   | 2 s                  | Room-attached Rhai ambient pulse scripts.                                                                                                                                |
| Combat Pulse | 2 s _(configurable)_ | Attacks, weapon timers, AI pulses, stances, and group formation effects.                                                                                                 |
| Maintenance  | 5 s                  | Corpse decay, skill-gate auto-unequip, group grace cleanup (60s), linkdead expiry, shop restocks, area resets, dirty DB flush, hourly log pruning, and hourly DB backup. |
| Set Bonus    | 10 s                 | Re-evaluates equipment set bonuses.                                                                                                                                      |
| Time         | Config (def 24 s)    | Advances 1 in-game minute every `real_minutes_per_game_hour` real seconds.                                                                                               |
| Weather      | 300 s _(conf.)_      | Rolls per-area weather updates.                                                                                                                                          |
| Big Tick     | 30–90 s _(conf.)_    | HP and resource pool regeneration, unconscious bleed-out, and prompt refresh.                                                                                            |

### Regen Formulas

- **HP:** `(1 + max(0, (CON - 10) / 2)) × rest_multiplier × (tick_secs / 6.0)`, rounded, minimum `1` (capped to missing HP).
- **Resource Pools:** `base_per_6s × rest_multiplier × (tick_secs / 6.0)` where default `base_per_6s` is **Stamina `3`** and **Mana `2`**. _(Engine-reserved `Energy` and `Psi` pools default to `2` and `1` internally but are not yet enabled on player characters.)_

---

## Progression, Classes, Multi-Classing & Prestige

- **XP Mode (`progression.xp_mode`):**
  - **`"build_scaled"` (default):** Flat `base_xp_per_level` scaled by extra creation points above `base_creation_points` and the race's `xp_multiplier`.
  - **`"curve"`:** Uses an explicit `xp_table` or `level^xp_curve_exponent * xp_curve_multiplier` (default `level³ × 100`).
- **Kill XP & Group Sharing:** When `combat.kill_xp_level_diff_enabled = true`, kill XP scales by the level difference between mob and player. When an NPC dies, XP is split among eligible conscious group members in the same room with a group bonus of `1.0 + 0.1 × min(party_size, 5)`, adjusted by any multiclass XP penalty.
- **Training & Practice Pools:** By default (`progression.separate_train_pool = true`), characters maintain separate **Training Points** (attributes, HP/Mana/Stamina, `gain`) and **Practice Points** (skills/spells). Exchange between pools at a trainer using `gain convert` / `gain revert` (default ratio `10` practice points per `1` training point). Set `separate_train_pool = false` to use a single unified Practice Points pool.
- **Resource Growth (`progression.resource_growth_mode`):**
  - **`"accumulative"` (default):** Adds class-based HP, Mana, and Stamina gains on level-up and persists max values.
  - **`"formula"`:** Recalculates Mana (`level × 4 + INT × 2 + WIS × 2`) and Stamina (`level × 12 + STR × 2 + DEX × 2`) from level and attributes.
- **BAB Progression:** `full` (`level`), `medium` (`level × 3 / 4`), `poor` (`level / 2`).
- **Saving Throws (`Fortitude`/CON, `Reflex`/DEX, `Will`/WIS):** `good` (`2 + level / 2`), `poor` (`level / 3`); checks roll `1d20 + base_save + ability_mod >= DC`.
- **Multi-Classing & Prestige:** Commands `@advance [class_id]`, `@multi_class <class_id>`, and `@prestige <class_id>`. Cumulative BAB/saves apply, with a **20% XP penalty** per non-favored class beyond the first (configurable under `[progression]`). Prestige classes enforce level, class, skill, race, alignment, quest, and faction gates.

---

## Skills, Spells, Training & Stances

Custom skill and spell behaviors can be authored in Rhai scripts — see the [Scripting Guide](scripting_guide.md) for available hooks and scripting functions.

- **Legacy Mode (no skill groups):** Classes that do not define `base_groups`/`default_groups`/`allowed_groups` use `auto_skills` + `skill_pool`/`starting_skill_slots` at creation, with max practice rank `legacy_practice_base_cap + level × legacy_practice_per_level` (default `level × 5 + 5`, `+1` per practice point).
- **Group-Based Skill & Spell Progression Mode:**
  - **Base Groups (`base_groups`):** Granted free at character creation (built-in `recall` is always seeded at `world.recall_starting_rank`, default `50%`, plus any class weapon basic in `base_groups` at `40%`).
  - **Default vs. Customize Creation:** Players choose either the class's Default bundle (`default_groups` + `default_skills`) or Customize by spending Creation Points (default `40`) across `allowed_groups` and standalone skills with `class_costs`.
  - **Level-Gated Unlocks (`1–50`):** Entries unlock at `1%` (or `starting_rank`) as the character reaches their class unlock level during creation or level-up.
  - **Strict `skills` vs. `spells` Separation:**
    - `skills` (`sk`): Lists non-spell skills (`is_spell = false`) grouped by level with `%` proficiency (or `n/a` if not yet unlocked). Active skills can be invoked directly as commands (or via `use <skill> [target]`); passive skills trigger automatically.
    - `spells` (`sp`): Lists spells (`is_spell = true`) grouped by level with `%` proficiency and mana cost. Cast via `cast '<spell>' [target]` (supports quoted multi-word names and unquoted single-word names).
  - **Practice & Improve-by-Use:** At a matching trainer, `practice <skill|spell>` spends 1 practice point for an INT-scaled gain (`10–30%`) up to the **`75%`** practice cap. Beyond `75%`, abilities improve organically through live use up to `max_rank` (`100%`).
  - **Gain (`gain [list|info <name>|<name>]`):** At a trainer, spend points (creation point cost, minimum `1`) to purchase additional allowed groups or standalone skills post-creation, immediately unlocking entries at or below your current level.
- **`practice [skill]`** — Lists skills or spends 1 practice point at a matching trainer.
- **`train [attr|hp|mana|stamina]`** — Lists costs or trains stats/pools at a trainer (in separate-pool mode, attributes cost `train_attribute_cost`, default `1` training point; in unified-pool mode, `3` for prime attribute and `5` for others, cap **`50`**).
- **Skill Gates:** Checked on equip **and** every 5s maintenance tick; items failing a requirement are auto-unequipped back to inventory and set bonuses recalculate.
- **`stance [name]`** — Switches combat stance and expires any effects tied to stance changes:

| Stance      | Modifiers                                                            | Source            |
| ----------- | -------------------------------------------------------------------- | ----------------- |
| `defensive` | `+2 AC`, `-2 attack` (built-in also `-1 dmg`)                        | Template (lvl 1)  |
| `offensive` | `+2 damage`, `-2 AC` (built-in also `+1 attack`, alias `aggressive`) | Template (lvl 1)  |
| `evasive`   | `+3 AC`, `-1 attack`                                                 | Template (lvl 3)  |
| `berserk`   | `-4 AC`, `+2 attack`, `+4 damage`                                    | Built-in fallback |

---

## Movement, Sectors, Doors & Portals

- **Directions:** `n`, `s`, `e`, `w`, `u`, `d`, `ne`, `nw`, `se`, `sw`.
- **Movement Stamina & Sectors:** When `world.movement_stamina_enabled = true`, moving between rooms deducts stamina based on the destination room's `sector` looked up in `world.sector_move_costs` (ghosts and staff are exempt).
- **Doors & Containers:** `open`, `close`, `lock`, and `unlock` work on both door exits (template fields `door`, `closed`, `locked`, `key_id`) and closable/lockable containers.
- **Portals:** `enter <portal>` moves through keyword portals and brings followers.
- **Recall & Bind:** `recall`/`rec`/`/` is a non-overridable built-in engine skill that costs `world.recall_stamina_cost_percent` of current stamina (default `50%`), disengages combat, and respects `no_recall` and the Void. `bind`/`setrecall` sets recall in `safe` rooms only.
- **Follow:** `follow <player>` / `unfollow` (respects `toggle follow`).

---

## Visibility, Stealth, Linkdead & The Void

- **Visibility:** All visibility, room broadcasts, and target checks evaluate `Wizin` first (beating `HolyLight` for under-ranked observers; Admin `wizin 4` is visible only to Admins with `HolyLight`). Stealth checks cover `invisible`, `hidden`, `sneaking`, `blind`, and detectors (`detect_invis`, `detect_hidden`, `detect_ghost`).
- **Combat & Movement:** Moving breaks `hidden`; entering combat breaks `hidden` and `invisible` and reveals mortal invisibility/stealth to the opponent.
- **Linkdead Combat Persistence:** Disconnecting mid-combat keeps the character in-realm (`[Linkdead]` in `look`) until **15 seconds after combat ends/death** or a **180-second hard cap** (both configurable under `[world]`), after which the character is saved and removed.
- **The Void (`system:void`):** A permanent, indestructible room present on every server:
  - **Fallback spawn:** Used automatically when no area defines a valid starting spawn.
  - **Isolation:** Non-staff cannot leave by movement, doors, recall, portals, teleport, or death, and cannot send/receive global communication (`tell`, `reply`, `whisper`, channels, `shout`, `gsay`/`gtell`). Room-local `say` and `emote` still work. Skills are disabled.
  - **Staff bypass:** `Immortal+` staff can move, teleport, and communicate freely in the Void (Builders do not bypass isolation).
  - **Building protection:** Digging, linking, unlinking, portals, renaming, and deletion are refused in or targeting the Void.

---

## Groups & Formations

- **`group [status|invite|accept|leave|disband|kick|loot|formation|leader|say|tell]`**
- Max **6 members** (configurable), 30s invite expiry, 60s disconnect grace period.
- Loot modes: `freeforall`, `roundrobin`, `master`.
- Six formations (`default`, `line`, `scattered`, `column`, `wedge`, `shieldwall`) applying combat stat modifiers during the combat pulse.

---

## Quests, Factions, Crafting & Prayer

- **Quests:** `quest`/`quests [list|show|accept|complete|abandon]`, `talk`/`hail <npc>`, and `give <item> <npc>` (for `Deliver` objectives). Supports `Kill`, `Gather`, `Explore`, `Talk`, and `Deliver` objectives, group kill credit, auto-complete or turn-in, prerequisites, and repeatable quests.
- **Factions:** `faction`/`factions`. NPCs can hold standings with zero or more factions (entries with standing `>= 0` count as membership; negative standings are hostile). Faction NPCs aggro players whose standing drops below a faction's `aggro_below` threshold, and can also define an explicit `aggro_factions` list (narrowing `aggro_players`/`aggro_mobs`) with an optional `faction_aggro_threshold` checked against the mob's own faction(s). When `kill_impacts_faction` is enabled, killing the NPC applies either its explicit `kill_faction_impacts` list or a default `-10` penalty on each aligned faction, optionally propagating 1 level deep through allied/rival relationships.
- **Crafting:** `recipes`, `craft <recipe>`. Requires learned recipe, station room tag, skill rank, and materials. Failure salvages half materials (50% chance for qty 1); critical failure (`roll <= 5` when `success_chance < 100`) loses all materials. Quality scaling rolls `Fine` (≥15, `+1` weapon dmg) or `Masterwork` (≥20, `+2` weapon dmg).
- **Deities & Prayer:** `pray [deity]` (out of combat, per-deity cooldown, supports shrines to other deities). Restores HP/Mana/Stamina and applies a timed blessing buff.

---

## NPC AI & Area Resets

- **AI Modes:** `idle`, `wander`, `patrol`, `aggro`. NPCs flee below 25% HP (up to 3 attempts per engagement), suppress aggro in safe rooms, and check level-based aggro (`target_level <= npc_level + 3`).
- **Area Resets:** Default every **15 minutes (900s)** (`secs = 0` disables; configurable default under `[world]`). Respawns missing mobs/floor items and resets doors to template defaults.

---

## Prompt System & Player Settings

| Variable | Description            | Variable | Description         |
| -------- | ---------------------- | -------- | ------------------- |
| `%h/%H`  | Current / max HP       | `%s`     | Strength            |
| `%m/%M`  | Current / max Mana     | `%d`     | Dexterity           |
| `%v/%V`  | Current / max Stamina  | `%i`     | Intelligence        |
| `%l`     | Level                  | `%W`     | Wisdom              |
| `%x/%X`  | Current / remaining XP | `%o`     | Constitution        |
| `%n`     | Character name         | `%u`     | Charisma            |
| `%g`     | Wallet gold (copper)   | `%R`     | Rest state          |
| `%a`     | Alignment              | `%C`     | Combat state        |
| `%r`     | Current room name      | `%t`     | Time of day         |
| `%e`     | Available exits        | `%w`     | Active room weather |
| `%c`     | Newline (`\r\n`)       | `%%`     | Literal `%`         |

- **`prompt [template|reset]`** — View, set, or reset your prompt.
- **`width <columns>`** — Set line wrapping width (`0` = unlimited).
- **`toggle <resurrect|follow|portal>`** — Toggles `resurrect` (alias `res`; blocks player-cast resurrection scripts — self `reclaim`/`revive` are unaffected), `follow` (blocks following), or `portal` (alias `teleport`; blocks player-targeted teleport/portal).

---

## Communication, Markup & Aliases

| Command                                                                                 | Scope        | Notes                                                                     |
| --------------------------------------------------------------------------------------- | ------------ | ------------------------------------------------------------------------- |
| `say` (`'`, `"`)                                                                        | Room         | Local speech.                                                             |
| `emote` (`,`, `:`)                                                                      | Room         | Local emote.                                                              |
| `whisper <player> <msg>`                                                                | Room         | Private room speech.                                                      |
| `shout <msg>`                                                                           | Area         | Broadcasts to same-area players (blocked by `silent` rooms, not doors).   |
| `tell` (`>`), `reply` (`<`, `r`)                                                        | Global       | Private messaging across the realm.                                       |
| `gsay`, `gtell` (`;`)                                                                   | Group        | Room-only or realm-wide group chat.                                       |
| `ooc` (`=`), `gossip` (`.`, `goss`), `newbie` (`[`, `newb`, lvl 1–5), `auction` (`auc`) | Global (OOC) | Realm channels toggled via `channel [name [on\|off]]` (`channels` alias). |

- **Chat Markup Sanitization:** Players may use foreground colors (`black` remaps to `bright-black`) and mild modifiers (`bold`, `dim`, `italic`, `underline`, `strike`). Background colors, `blink`, `hidden`, and `reverse` are stripped; unknown or unclosed braces render literally.
- **Aliases:** `alias`, `alias <name>`, `alias <name> <command>`, `unalias <name>`. Alias names **cannot contain spaces** (max 32 chars; command max 256 chars; max 64 aliases per character by default; cannot self-reference or override `alias`/`unalias`). Example: `alias gc gtell` then `gc hello` runs `gtell hello`.

---

## Inventory, Equipment, Consumables & Restrictions

| Command                                | Description                                                        |
| -------------------------------------- | ------------------------------------------------------------------ |
| `inventory` / `inv` / `i`              | List carried items.                                                |
| `equipment` / `eq`                     | List equipped items.                                               |
| `get` / `take`                         | `get <item\|all\|all.<item>> [from <container>]`.                  |
| `drop`                                 | `drop <item\|all\|all.<item>>`.                                    |
| `put`                                  | `put <item\|all\|all.<item>> [in\|into] <container>`.              |
| `give`                                 | `give <item> [to] <player\|npc>` (supports quest `Deliver` turns). |
| `wear`, `wield`, `remove <slot\|item>` | Equip or unequip items.                                            |
| `examine` / `exa`                      | Inspect item stats, affixes, durability, and restrictions.         |
| `quaff`, `recite`/`read`, `zap`        | Use potions, scrolls, and wands.                                   |
| `eat`/`consume`, `drink`/`sip`, `fill` | Consume food/drink and refill drink containers.                    |

- **Equipment slots:** `head`, `neck`, `torso`, `arms`, `hands`, `finger`, `legs`, `feet`, `weapon`, `shield`, `ammo`, `back`, `waist`.
- **Containers:** Enforce max item count, max weight, `weight_reduction_pct`, self-nesting prevention, and closed/locked states.
- **Item restrictions:** `level_requirement`, `allowed_classes`, `allowed_races`, `allowed_alignments`, `requires_skill`, `fixed`/`!gettable`, and `unlisted`/`scenery`.

---

## Economy: Currency, Banking & Shops

- **Currency Rates:** `100 cp = 1 sp`, `100 sp = 1 gp`, `100 gp = 1 pp` (`10,000 cp = 1 gp`).
- **Banking (requires `banker = true` NPC):**

| Command                    | Description                                                                                 |
| -------------------------- | ------------------------------------------------------------------------------------------- |
| `balance` (alias `bank`)   | Shows bank balance and wallet coins.                                                        |
| `deposit <amount \| all>`  | Deposits whole gold, automatically converting wallet platinum/gold/silver/copper as needed. |
| `withdraw <amount \| all>` | Withdraws gold from your bank balance into your wallet.                                     |

- **Shops (requires NPC with `shop`):** `list`, `buy <item> [offer]`, `sell <item>`, `value <item>`. Enforces max 200 carried items (configurable) and `STR × 10` lbs carry limit on purchase. Default haggling params: `75%` floor, `60%` insult threshold, `4` rounds, `300s` cooldown.

---

## General Commands

- `score` / `stats` — Adaptive two-column character sheet showing base/effective attributes, AC, BAB, saves, carried weight, wallet, posture, and staff badges.
- `affects` / `effects` — Lists active buffs, debuffs, and script effects.
- `who`, `motd`, `help [topic|command]` (`?`), `socials` + social emotes.
- `bug`, `idea`, `typo`, `complaint`/`complain` — Submit player reports (500-char limit, 30s cooldown by default; unread staff replies notify on login).
- `quit` — Exact-match only; returns to character selection (blocked in combat for mortals).

---

## Time & Weather

- **Clock Model:** Default `real_minutes_per_game_hour = 24`, advancing 1 in-game minute every 24 real seconds (**1 in-game hour = 24 real minutes**, **1 in-game day = 9.6 real hours**). Configurable under `[time]` in `server.toml`.
- **Periods & Calendar:** `Night`, `Midnight`, `Dawn`, `Morning`, `Noon`, `Afternoon`, `Dusk`, `Evening` across 4 seasons (`Spring`, `Summer`, `Autumn`, `Winter`, 30 days each).
- **Weather:** Rolled **once per area** (default every 5 minutes), then modified per room via `no_weather`, `exclude_weather`, and `additional_weather`. Severe weather broadcasts `[Weather] <desc>` to occupants. Effects apply `damage_<type>`, `ranged_accuracy`, `ranged_accuracy_pct`, `ranged_attack`, and `dexterity`.
- **Commands:** `time` and `weather`. Prompt variables `%t` (time) and `%w` (weather).
