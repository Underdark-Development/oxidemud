# Scripting Guide — OxideMUD Engine

The Rhai scripting engine and script bindings are integrated directly into the game loop. Script files inside `content/scripts/` are lazily compiled on first execution, cached in memory, and hot-reloaded at runtime.

---

## 1. Overview

OxideMUD separates the engine binary from game content. The core server provides networking, persistence, state machines, and system pulses, while skills, spells, mob AI, quest triggers, room behaviors, and item procs live in `.rhai` files under `content/scripts/`.

Rhai is an embedded, lightweight, sandboxed scripting language.

---

## 2. The Security Sandbox

Because scripts can be edited by realm builders and reloaded live, the Rhai engine enforces strict resource and filesystem limits:

| Metric                   | Bounded Limit      | Protection                                            |
| :----------------------- | :----------------- | :---------------------------------------------------- |
| **Max Operations**       | 50,000 operations  | Prevents infinite loops and CPU hogging.              |
| **Max Call Stack**       | 32 call levels     | Prevents stack overflow crashes from recursion.       |
| **Max Expression Depth** | 128 global / 64 fn | Prevents deeply nested parser/evaluator abuse.        |
| **Max String Size**      | 10,000 characters  | Prevents memory exhaustion from huge strings.         |
| **Max Array Size**       | 1,024 elements     | Caps elements per array to prevent heap exhaustion.   |
| **Max Map Size**         | 512 entries        | Caps entries per map to prevent heap exhaustion.      |
| **Max Script File Size** | 256 KiB            | Rejects oversized `.rhai` files before compilation.   |
| **Messages per Frame**   | 64 messages        | Prevents message flooding inside a single script run. |
| **Spawns per Frame**     | 8 mob spawns       | Prevents runaway mob spawning from a script.          |
| **`eval` Disabled**      | Disabled           | Prevents dynamic code evaluation at runtime.          |

Additionally, the scripting sandbox:

- **Filesystem isolation:** Script paths resolve strictly inside `content/scripts/`. Absolute paths, `..` traversal, and symlinks escaping `content/scripts/` are rejected.
- **No Network / OS Access:** Sockets, HTTP requests, shell calls, and direct database access are unavailable inside scripts.

---

## 3. Lifecycle, Caching & Hot-Reloading

1. **Lazy Compilation & Caching:** Scripts are **not** pre-compiled on server startup. Each `.rhai` file is read, validated against the 256 KiB cap, compiled into a cached syntax tree on first execution, and reused on subsequent calls.
2. **Hot-Reloading:** A background watcher monitors `content/scripts/` with a 100 ms debounce window. Saving a script invalidates and reloads it without restarting the server; deleting a script evicts it from the cache. Changes inside `content/.staging/` are ignored by live hot-reload.
3. **Logging:** `print()` and `debug()` route to server debug logs in production rather than writing directly to standard output.
4. **Implicit Execution Context:** Active handles (`self`, `actor`, `target`, `room`) are resolved automatically from the current execution context — even inside nested helper functions.

---

## 4. Rhai Runtime API Reference

### 4.1 Entity Helpers

- `entity.id()` — numeric entity identifier
- `==`, `!=`, `to_string(entity)` — entity comparison and formatting
- `get_name(entity)`, `name(entity)`, `entity.name`, `entity.name()` — display name (defaults to `"Someone"`)

### 4.2 Messaging

All messaging calls are capped at **64 messages per script execution frame**:

| Function                                     | Description                                                               |
| :------------------------------------------- | :------------------------------------------------------------------------ |
| `send(msg)`                                  | Sends a line to the current `actor` (or `self`).                          |
| `send(entity, msg)` / `send_to(entity, msg)` | Sends a line to a specific entity (also available as `entity.send(msg)`). |
| `echo(msg)`                                  | Broadcasts to the current execution room.                                 |
| `echo(room, msg)` / `echo_to(room, msg)`     | Broadcasts to an explicit room.                                           |
| `echo_except(msg, exclude_arr)`              | Broadcasts to the current room, excluding listed entities.                |
| `echo_except(room, msg, exclude_arr)`        | Broadcasts to an explicit room, excluding listed entities.                |
| `echo_to_except(room, msg, exclude_arr)`     | Alias for explicit-room broadcast with exclusions.                        |

### 4.3 Stats, Vitals, Skills & Random

| Function                               | Notes / Bounds                                                                                                                            |
| :------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- |
| `get_hp(e)`, `get_max_hp(e)`           | Current / max hit points.                                                                                                                 |
| `set_hp(e, val)`                       | Clamped to `[0, max_hp]`.                                                                                                                 |
| `get_mana(e)`, `get_max_mana(e)`       | Current / max mana.                                                                                                                       |
| `set_mana(e, val)`                     | Clamped to `[0, max_mana]`.                                                                                                               |
| `get_stamina(e)`, `get_max_stamina(e)` | Current / max stamina.                                                                                                                    |
| `set_stamina(e, val)`                  | Clamped to `[0, max_stamina]`.                                                                                                            |
| `get_level(e)`                         | Current level (defaults to `1`).                                                                                                          |
| `get_attr(e, attr)`                    | Accepts `str`/`strength`, `dex`/`dexterity`, `con`/`constitution`, `int`/`intelligence`, `wis`/`wisdom`, `cha`/`charisma` (default `10`). |
| `set_attr(e, attr, val)`               | Clamped to `[3, 50]`.                                                                                                                     |
| `get_skill_rank(e, skill_id)`          | Current learned skill rank.                                                                                                               |
| `set_skill_rank(e, skill_id, rank)`    | Clamped to `[0, 1000]`.                                                                                                                   |
| `try_improve_skill(e, skill_id, ok)`   | Rolls organic improve-by-use progression per `content/rules.toml` rules; returns `bool`.                                                  |
| `set_script_param(key, val)`           | Sets a script parameter on `self` (or pass `(entity, key, val)`).                                                                         |
| `rand(low, high)`                      | Inclusive random integer (auto-swaps if `low > high`).                                                                                    |

### 4.4 Combat, Damage & Hit Context

- `damage(target, amount, damage_type)` — Applies typed damage (unknown type defaults to `magic`); returns damage dealt. Enforces safe-room rules, Immortal protection, mortal PvP blocks, and prevents damaging your own body while switched into a mob. On kill, triggers corpse loot tables, quest/faction kill hooks, and group XP awards.
- `damage(target, amount)` — Applies `true` damage (bypasses resistances).
- `hostile_targets_in_room()` — AoE helper returning valid hostile targets (excludes self, switched body, dead/unconscious, hidden/invisible/Wizin-hidden, Immortals, friendly/shopkeeper/banker/trainer NPCs, players/groupmates when cast by a player, and NPCs when cast by an NPC).
- `HitContext` (passed as `hit_ctx` in `on_combat_hit`):
  - Properties: `.attacker`, `.target`, `.is_offhand` (read-only), `.is_aborted`, `.hit_modifier`.
  - Methods: `.abort(reason)`, `.override_hit(outcome)`.
- `is_in_combat(entity)` — Returns whether the entity is currently engaged in combat.
- `get_combat_target(entity)` — Returns the entity's current combat target handle, or `()` if not in combat.
- `redirect_combat_target(attacker, new_target)` — Redirects an engaged combatant to a new target; returns `bool`.
- `interrupt_cast(target)` — Interrupts an in-progress spell cast; returns `bool`.
- `is_player_ghost(entity)` — Returns whether the entity is currently a dead player ghost.
- `revive_ghost(ghost, room, xp_refund_pct, hp_pct)` — Revives a player ghost into `room` with the specified XP refund fraction and HP fraction (respects the player's `no_resurrect` toggle); returns `bool`.
- `to_string(damage_type)` — Formats a damage type value.

### 4.5 Realm, Rooms, Movement & Spawning

- `get_room(entity)` — Returns the entity's current room handle.
- `entities_in_room()` / `entities_in_room(room)` / `entities(room)` — Lists entities in the current or given room.
- `room_exits(room)` — Returns exit direction strings.
- `room_exit_target(room, dir)` — Returns the destination room entity.
- `is_exit_closed(room, dir)` / `is_exit_locked(room, dir)` — Queries exit door state (always pass the room entity first).
- `set_exit_closed(room, dir, bool)` / `set_exit_locked(room, dir, bool)` — Updates exit door state.
- `move_entity(entity, dest_room)` — Moves an entity (refuses non-rooms and the Void).
- `spawn_mob(template_id, room)` — Spawns a mob (capped at **8 spawns per script frame**).
- `despawn(entity)` — Despawns an entity (silently refuses to despawn players or rooms).
- `follow(entity, target)` / `unfollow(entity)` — Updates follow links.

### 4.6 Cooldowns & Script Effects

- `set_cooldown(entity, skill_id, secs)` — Clamped to `[0, 86_400]` (24 hours).
- `is_on_cooldown(entity, skill_id)` — Checks whether a cooldown is active.
- `has_script_effect(entity, effect_id)` — Checks whether an effect is active.
- `remove_script_effect(entity, effect_id)` — Removes an effect and returns whether it existed.
- `apply_script_effect(target, id, source, duration_secs)` — Applies a basic effect (duration clamped to `[0, 86_400]`; **max 64 active script effects per entity**; re-applying the same `id` replaces the existing effect).
- `apply_script_effect(target, id, source, duration_secs, affects_display, expire_msg)` — 6-argument overload with display text and expiry message.
- `apply_script_effect_full(target, id, display_name, source, duration_secs, affects_display, name_prefix, name_suffix, short_desc_override, aura_text, expire_msg, opts_map)` — Full overload supporting `expire_conditions` in `opts_map`:
  - `timer` — Standard TTL countdown.
  - `exit_combat` — Expires automatically when leaving combat.
  - `change_stance` — Expires automatically when changing combat stance.
  - `custom` — Managed manually by script logic.

### 4.7 Equipment, Quests, Registration & Assertions

- `is_equipped(item)` — Returns whether an item is currently equipped.
- `get_equipped_in_slot(entity, slot_name)` — Returns the item entity equipped in `slot_name`, or `()` if empty.
- `unequip_slot(target, slot_name)` — Unequips the item in `slot_name` to inventory (or room floor if no inventory) and returns the item entity, or `()`.
- `get_item_template_id(item)` — Returns the item's template ID string.
- `get_item_tags(item)` — Returns an array of tags for the item (`item_type`, `subtype`, `weapon_type`, and comma-separated `params.tags`).
- `item_has_tag(item, tag)` — Case-insensitive check against the item's tags; returns `bool`.
- `get_weapon_damage_type(item)` — Returns the weapon's damage type string.
- `accept_quest(player, quest_id)` / `complete_quest(player, quest_id)` — Accepts or completes a quest; returns `bool`.
- `is_on_quest(player, quest_id)` / `has_completed_quest(player, quest_id)` — Checks quest status; returns `bool`.
- `register_skill(id, name, command, script, help_text, short [, allowed_classes])` — Dynamically registers a skill (capped at **128 total dynamic skills/spells**).
- `register_spell(id, name, spell_name, script, help_text, short [, allowed_classes])` — Dynamically registers a spell (shares the 128 cap).
- `register_entity_command(entity, command_name, script, help_text)` — Attaches a contextual command to a room, mob, or item.
- `assert(condition)` — Runtime assertion helper (primarily used in script tests).

---

## 5. Hook & Entrypoint Reference

| Trigger / Context                             | Entrypoint Called                                            | Scope Variables Provided                                                                                                         |
| :-------------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- |
| Item trigger (`on_hit`/`on_wear`/`on_remove`) | `fn on_trigger()`                                            | `self` (item), `actor`, `target`, plus trigger/entity `params`.                                                                  |
| Combat hit hook                               | `fn on_combat_hit()` returning `hit_ctx`                     | `hit_ctx` (runs across learned skill scripts of both sides).                                                                     |
| Combat damage hook                            | `fn on_combat_damage(damage, damage_type)`                   | Returns modified damage integer (clamped `>= 0`).                                                                                |
| Combat round hook                             | `fn on_combat_round(attacker, target)`                       | Runs across attacker's learned skill scripts each round; returns bonus swings (`0..=4`).                                         |
| Regen tick hook                               | `fn on_regen_tick(entity, hp_gain, mana_gain, stamina_gain)` | Returns modified `#{ hp, mana, stamina }` map or `[hp, mana, stamina]` array.                                                    |
| Haggle hook                                   | `fn on_haggle(buyer, shopkeeper, base_price, is_buying)`     | Runs across buyer's learned skill scripts during shop pricing; returns adjusted copper price (`>= 1`).                           |
| Mob AI pulse (`event = "ai"`)                 | `fn on_ai_pulse()`                                           | `self`, plus mob `params`. Returning a value suppresses default AI for that pulse.                                               |
| Room pulse (room `script`)                    | `fn on_room_pulse()`                                         | `self`, `room`, plus room `params` (`pulse_interval_secs` default `10`, clamped `2..=3600`; `pulse_when_empty = "true"` opt-in). |
| Room / NPC / Item say hook                    | `fn on_say()`                                                | `self`, `speaker`, `message`, plus `params`.                                                                                     |
| Template skill / spell use                    | `fn on_use()`                                                | `actor`, `target`.                                                                                                               |
| Dynamic skill / spell                         | `on_use()` → `on_cast()` → `main()` → top-level              | `actor`, `args`.                                                                                                                 |
| Contextual entity command                     | `on_command()` → `main()` → top-level                        | `self`, `actor`, `args`.                                                                                                         |
| Quest lifecycle script                        | **Top-level script body** (not a function)                   | `player`, `quest_id`, `rewards` (`xp`, `gold`, `items`, `faction`).                                                              |
| Command `script_predicate`                    | Inline expression, or file `can_use()` → top-level           | `actor`, `target`.                                                                                                               |

---

## 6. Engine Command Restrictions

Skill and contextual command definitions support built-in restriction gates evaluated automatically before calling any script:

- `allowed_classes`: Permitted classes (empty = all).
- `allowed_races`: Permitted races (empty = all).
- `min_level`: Minimum character level.
- `required_deity`: Required deity ID.
- `requires_equipped`: Item must be equipped to invoke its command.
- `script_predicate`: Inline Rhai boolean expression or `.rhai` path defining `can_use()`.
- `rejection_message`: Custom message displayed when a restriction blocks usage.

---

## 7. Script Testing Framework

Scripts can embed automated tests directly alongside production logic using either format:

1. **Co-located `fn test_*()` functions** (recommended) — discovered automatically when no `//#test` blocks are present.
2. **Inline `//#test [name]` ... `//#end` blocks** — stripped automatically before production compilation.

Each test runs in an isolated sandbox realm pre-populated with:

- `room` (with a `north` exit),
- `item` (`"Test Dagger"`),
- `actor` (`"Tester"`, level 10, 100 HP/MP/SP, default skill rank `100`),
- `target` (`"Target"`, level 10, 100 HP/MP/SP),
- `message = "open sesame"`, and a fresh `hit_ctx`.

**Test/simulation-only helpers** (never exposed on the live production server):

- Drivers: `simulate_skill_use([target|()])`, `simulate_combat_hit([attacker, target])`, `simulate_combat_damage([attacker, target,] dmg, dtype)`, `simulate_say([speaker,] msg)`, `simulate_command([actor,] [args])`, `simulate_trigger([actor, target])`, `simulate_ai_pulse([mob])`, `simulate_room_pulse([room])`.
- Message capture: `get_last_message([entity])`, `get_messages([entity])`, `clear_messages()`.
- Setup helpers: `spawn_test_room(name)`, `add_test_exit(room, dir, dest, closed, locked)`, `set_self(e)`, `set_target(e)`, `set_item(e)`, `set_hit_ctx(ctx)`, `set_message(msg)`.

---

## 8. Example Scripts

All examples below mirror the live scripts in `content/scripts/`.

### 8.1 Parry Skill (`content/scripts/skills/parry.rhai`)

```rhai
fn on_use() {
    let rank = get_skill_rank(actor, "parry");
    if rank == 0 {
        send("You have not practiced the art of parrying.");
        return;
    }

    if has_script_effect(actor, "parrying") {
        remove_script_effect(actor, "parrying");
        send("You lower your guard and stop attempting to parry incoming attacks.");
        echo(actor.name() + " lowers their guard.");
        return;
    }

    let chance = (rank * 60) / 100;
    apply_script_effect_full(
        actor,
        "parrying",
        "Parrying Stance",
        "Parry",
        3600,
        "Actively parrying incoming melee attacks",
        "", "", "", "",
        "You lower your guard and stop parrying.",
        #{
            "expire_conditions": ["exit_combat"]
        }
    );

    send("You focus on parrying incoming attacks!");
    echo(actor.name() + " readies their weapon, watching for incoming strikes.");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if !has_script_effect(ctx.target, "parrying") {
        return ctx;
    }

    let rank = get_skill_rank(ctx.target, "parry");
    if rank == 0 {
        return ctx;
    }

    let chance = (rank * 60) / 100;
    if rand(1, 100) <= chance {
        let defender_name = ctx.target.name();
        let attacker_name = ctx.attacker.name();

        ctx.target.send("You parry " + attacker_name + "'s attack!");
        ctx.attacker.send(defender_name + " parries your attack!");
        echo_except(defender_name + " parries " + attacker_name + "'s attack!", [ctx.target, ctx.attacker]);
        ctx.abort("");
    }

    return ctx;
}
```

### 8.2 Chain Lightning Spell (`content/scripts/spells/chain_lightning.rhai`)

```rhai
fn on_use() {
    if is_on_cooldown(actor, "chain_lightning") {
        send("Your hands are still tingling from the last spell cast.");
        return;
    }

    let targets = hostile_targets_in_room();
    if targets.len() == 0 {
        send("There is no one here to strike with chain lightning!");
        return;
    }

    let primary = targets[0];
    let primary_name = primary.name();

    send("A crackling arc of electric energy surges from your fingertips toward " + primary_name + "!");
    echo_except(actor.name() + " unleashes a blinding arc of chain lightning at " + primary_name + "!", [actor]);

    let dmg1 = rand(3, 24);
    let dealt1 = damage(primary, dmg1, "lightning");
    primary.send("A devastating bolt of lightning strikes you for " + dealt1 + " damage!");

    set_cooldown(actor, "chain_lightning", 10);

    if targets.len() > 1 && rand(1, 100) <= 75 {
        let sec = targets[1];
        let sec_name = sec.name();
        let dmg2 = rand(2, 12);
        echo("The lightning arcs sharply from " + primary_name + " to strike " + sec_name + "!");
        let dealt2 = damage(sec, dmg2, "lightning");
        sec.send("The arcing lightning shocks you for " + dealt2 + " damage!");

        if targets.len() > 2 && rand(1, 100) <= 50 {
            let tert = targets[2];
            let tert_name = tert.name();
            let dmg3 = rand(1, 6);
            echo("A residual spark jumps from " + sec_name + " to singe " + tert_name + "!");
            let dealt3 = damage(tert, dmg3, "lightning");
            tert.send("A residual spark singes you for " + dealt3 + " damage!");
        }
    }
}
```

### 8.3 Envenom Blade Command (`content/scripts/items/envenom_blade.rhai`)

```rhai
fn on_command() {
    if is_on_cooldown(actor, "envenom") {
        send("The blade is already glistening with fresh venom.");
        return;
    }

    send("You apply fresh venom to the serpent blade!");
    echo(actor.name() + " runs a vial of dark green venom along their blade.");

    apply_script_effect_full(
        self,
        "envenomed_blade",
        "Envenomed",
        "Envenom Blade",
        60,
        "Coated in virulent poison (+25% poison proc chance)",
        "a dripping venomous ",
        "",
        "a serpent dagger dripping with dark green venom",
        "drips with thick green poison.",
        "The extra venom wears off the blade.",
        #{}
    );

    set_cooldown(actor, "envenom", 45);
}
```

### 8.4 Poison Proc (`content/scripts/items/poison_proc.rhai`)

```rhai
fn on_trigger() {
    if get_hp(target) > 0 {
        let dealt = damage(target, 5, "poison");
        if dealt > 0 && get_hp(target) > 0 {
            target.send("You feel a burning poison enter your bloodstream!");
            echo_except(target.name() + " gasps as venom enters their wounds!", [target]);

            apply_script_effect_full(
                target,
                "serpent_poison",
                "Poisoned",
                "Serpent Venom",
                2,
                "Suffering from deadly serpent poison (-2 Con, 5 poison damage/sec)",
                "",
                " (poisoned)",
                "",
                "looks pale and is shivering from poison.",
                "The serpent venom leaves your veins.",
                #{}
            );
        }
    }
}
```

### 8.5 Mob AI Pulse (`content/scripts/mobs/goblin.rhai`)

```rhai
fn on_ai_pulse() {
    let hp = get_hp(self);
    let max_hp = get_max_hp(self);
    if hp > 0 && hp * 5 < max_hp {
        echo(get_name(self) + " screams: 'Arrgh! Me bleed! Run away!'");

        let room = get_room(self);
        let exits = room_exits(room);
        if exits.len() > 0 {
            let r_idx = rand(0, exits.len() - 1);
            let dir = exits[r_idx];
            let dest = room_exit_target(room, dir);

            move_entity(self, dest);
            echo(get_name(self) + " fled to the " + dir + ".");
        }
        return "wander";
    }
    return ();
}
```

### 8.6 Room Door Trigger (`content/scripts/rooms/open_sesame.rhai`)

```rhai
fn on_say() {
    let kw = if is_def_var("keyword") { keyword } else { "open sesame" };
    let dir = if is_def_var("direction") { direction } else { "north" };

    if message.to_lower() == kw.to_lower() {
        if is_exit_closed(self, dir) || is_exit_locked(self, dir) {
            set_exit_locked(self, dir, false);
            set_exit_closed(self, dir, false);
            echo("At the magic words, the " + dir + " door opens with a grinding rumble!");
        }
    }
}
```

### 8.7 Ambient Room Pulse (`on_room_pulse`)

Runs on a dedicated 2-second room pulse scheduler (decoupled from combat). Each room defaults to a **10-second** interval and skips empty rooms; override via room `params` (`pulse_interval_secs` clamped `2..=3600`, `pulse_when_empty = "true"`).

```rhai
fn on_room_pulse() {
    if rand(1, 6) == 1 {
        echo("A warm draft carries the faint scent of beeswax across the stone.");
    }
}

fn test_ambiance_runs() {
    simulate_room_pulse();
    assert(get_messages().len() <= 1);
}
```
