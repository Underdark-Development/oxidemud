use crate::systems::ai::run_ai_pulse;
use crate::systems::combat::{calculate_ac, calculate_damage, calculate_hit, handle_death};
use crate::systems::crafting::{can_craft_recipe, craft_recipe};
use crate::systems::group::run_formation_effects;
use crate::systems::loot::roll_loot;
use crate::systems::multi_class::satisfies_prestige_gate;
use crate::systems::passive::apply_all_passives;
use crate::systems::prayer::{apply_prayer_effect, check_deity_eligibility};
use crate::systems::set_bonus::evaluate_set_bonuses;
use crate::templates::TemplateRegistry;
use crate::{
    ActiveEffect, AiState, Alignment, Armor, Attributes, Class, Corpse, Direction, Energy,
    Equipment, EquipmentSlot, Exit, FactionStanding, Formation, Group, GroupMemberInfo, Health,
    Inventory, Item, LearnedRecipes, LearnedSkills, Level, LootMode, Mana, MultiClassInfo, Name,
    Player, PlayerState, Position, Psi, QuestLog, Race, RestState, Room, RoomAllowRevive,
    RoomExits, RoomKey, RoomTags, SetTracker, SkillCooldowns, Stamina, Weapon, World,
    apply_skill_effect, can_use_skill, deduct_resource_cost, spawn_room_mob,
};

const MAX_SIM_ITERATIONS: u32 = 10_000;
const MAX_DETAILED_LOOT_ITERATIONS: u32 = 200;
const MAX_SIM_ROUNDS: u32 = 10_000;
const MAX_SIM_TICKS: u32 = 10_000;
pub const MAX_SIM_EQUIPPED_ITEMS: usize = 64;
pub const MAX_SIM_GROUP_MEMBERS: usize = 64;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SimulateCombatParams {
    pub attacker_template: Option<String>,
    pub attacker_weapon: Option<String>,
    pub attacker_level: Option<u8>,
    pub defender_template: Option<String>,
    pub defender_level: Option<u8>,
    pub defender_ac_override: Option<i32>,
    pub rounds: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SimulateCharacterCreationParams {
    pub race_id: String,
    pub class_id: String,
    pub strength: u8,
    pub dexterity: u8,
    pub intelligence: u8,
    pub wisdom: u8,
    pub constitution: u8,
    pub charisma: u8,
    pub selected_skills: Option<Vec<String>>,
    #[serde(default)]
    pub selected_groups: Option<Vec<String>>,
    #[serde(default)]
    pub customize: Option<bool>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SimulateSkillUseParams {
    pub skill_id: String,
    pub actor_name: Option<String>,
    pub actor_level: Option<u8>,
    pub actor_class: Option<String>,
    pub actor_race: Option<String>,
    pub strength: Option<u8>,
    pub dexterity: Option<u8>,
    pub intelligence: Option<u8>,
    pub wisdom: Option<u8>,
    pub constitution: Option<u8>,
    pub charisma: Option<u8>,
    pub skill_rank: Option<u16>,
    pub target_level: Option<u8>,
}
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

// --- Loot Simulator ---
pub fn simulate_loot(
    registry: &TemplateRegistry,
    mob_id: &str,
    iterations: u32,
    detailed: bool,
) -> Result<String, String> {
    if iterations == 0 || iterations > MAX_SIM_ITERATIONS {
        return Err(format!(
            "iterations must be between 1 and {MAX_SIM_ITERATIONS}"
        ));
    }
    if detailed && iterations > MAX_DETAILED_LOOT_ITERATIONS {
        return Err(format!(
            "detailed loot simulation is capped at {MAX_DETAILED_LOOT_ITERATIONS} iterations"
        ));
    }
    let mob = registry
        .mobs
        .get(mob_id)
        .ok_or_else(|| format!("Mob template '{}' not found", mob_id))?;

    if detailed {
        let mut out = format!(
            "### Detailed Loot Simulation for `{}` ({} Corpse rolls)\n\n",
            mob_id, iterations
        );
        for i in 1..=iterations {
            let spawns = roll_loot(&mob.loot, mob.level, registry);
            out.push_str(&format!("*   **Corpse #{}**:\n", i));
            if spawns.is_empty() {
                out.push_str("    *   *(No loot drops)*\n");
            } else {
                for spawn in spawns {
                    let name = registry
                        .items
                        .get(&spawn.template_id)
                        .map(|item| item.name.as_str())
                        .unwrap_or("Unknown Item");

                    let affixes = if spawn.prefix_ids.is_empty() && spawn.suffix_ids.is_empty() {
                        "None".to_string()
                    } else {
                        let mut parts = Vec::new();
                        for p in &spawn.prefix_ids {
                            parts.push(format!("prefix: {}", p));
                        }
                        for s in &spawn.suffix_ids {
                            parts.push(format!("suffix: {}", s));
                        }
                        parts.join(", ")
                    };

                    out.push_str(&format!(
                        "    *   `{}` ({}) x{} | Quality: `{:?}` | Affixes: `{}`\n",
                        spawn.template_id, name, spawn.count, spawn.quality, affixes
                    ));
                }
            }
        }
        return Ok(out);
    }

    let mut drop_counts: HashMap<String, u32> = HashMap::new();
    let mut total_drops = 0;

    for _ in 0..iterations {
        let spawns = roll_loot(&mob.loot, mob.level, registry);
        for spawn in spawns {
            *drop_counts.entry(spawn.template_id.clone()).or_insert(0) += 1;
            total_drops += 1;
        }
    }

    let mut out = format!("### Loot Simulation Results for `{}`\n", mob_id);
    out.push_str(&format!("*   **Iterations (Corpses)**: {}\n", iterations));
    out.push_str(&format!("*   **Total Items Dropped**: {}\n\n", total_drops));
    out.push_str("| Item ID | Name | Times Dropped | Observed Drop Rate | Expected (Template) |\n");
    out.push_str("|---|---|---|---|---|\n");

    let mut entries: Vec<(&String, &u32)> = drop_counts.iter().collect();
    entries.sort_by(|a, b| b.1.cmp(a.1));

    for (item_id, count) in entries {
        let name = registry
            .items
            .get(item_id)
            .map(|i| i.name.as_str())
            .unwrap_or("Unknown Item");

        let observed_rate = (*count as f64 / iterations as f64) * 100.0;

        let expected_chance = mob
            .loot
            .entries
            .iter()
            .find(|e| e.item == *item_id)
            .map(|e| e.chance as f64)
            .unwrap_or(0.0);

        out.push_str(&format!(
            "| `{}` | {} | {} | {:.2}% | {:.2}% |\n",
            item_id, name, count, observed_rate, expected_chance
        ));
    }

    Ok(out)
}

// --- Combat Simulator ---
pub fn simulate_combat(
    registry: &TemplateRegistry,
    params: &SimulateCombatParams,
) -> Result<String, String> {
    if params.rounds == 0 || params.rounds > MAX_SIM_ROUNDS {
        return Err(format!("rounds must be between 1 and {MAX_SIM_ROUNDS}"));
    }
    let mut world = World::new();
    let room = world.spawn(());

    // 1. Attacker Setup (use MobTemplate::spawn so equipment, ArmorDef, and unarmed attacks apply)
    let attacker = if let Some(tmpl_id) = &params.attacker_template {
        let mob = registry
            .mobs
            .get(tmpl_id.as_str())
            .ok_or_else(|| format!("Attacker template '{}' not found", tmpl_id))?;
        let ent = mob.spawn(&mut world, room, registry);
        if let Some(lvl) = params.attacker_level {
            let _ = world.insert(ent, (Level(lvl),));
        }
        let _ = world.insert(ent, (Health::new(1000),));
        ent
    } else {
        world.spawn((
            Level(params.attacker_level.unwrap_or(1)),
            Health::new(1000),
            Attributes::new(10, 10, 10, 10, 10, 10),
            Position::new(room),
            Equipment::new(),
        ))
    };

    let mut attacker_weapon_speed: Option<f32> = None;
    if let Some(wep_id) = &params.attacker_weapon {
        let wep_tmpl = registry
            .items
            .get(wep_id)
            .ok_or_else(|| format!("Weapon template '{}' not found", wep_id))?;
        if let Some(wpn_def) = &wep_tmpl.weapon {
            let dice = wpn_def.damage.as_str().parse().map_err(|_| {
                format!(
                    "Invalid weapon damage notation '{}'",
                    wpn_def.damage.as_str()
                )
            })?;
            let damage_type = wpn_def
                .damage_type
                .parse()
                .map_err(|_| format!("Invalid damage type '{}'", wpn_def.damage_type))?;

            let hands = match wpn_def.hands.to_lowercase().as_str() {
                "twohand" | "twohanded" | "two_hand" | "two_handed" => crate::WeaponHands::TwoHand,
                _ => {
                    if wep_tmpl
                        .requires_skill
                        .as_ref()
                        .map(|s| s.id == "two_handed")
                        .unwrap_or(false)
                    {
                        crate::WeaponHands::TwoHand
                    } else {
                        crate::WeaponHands::OneHand
                    }
                }
            };
            let range = if wpn_def.range.trim().is_empty() {
                crate::WeaponRange::Melee
            } else {
                crate::WeaponRange::from_str_lossy(&wpn_def.range)
            };
            attacker_weapon_speed = Some(wpn_def.speed);

            let wep_entity = world.spawn((Weapon {
                damage_dice: dice,
                damage_type,
                speed: wpn_def.speed,
                range,
                hands,
            },));
            let mut attacker_eq = world
                .query_one::<&Equipment>(attacker)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();
            attacker_eq.equip(EquipmentSlot::Weapon, wep_entity);
            if hands == crate::WeaponHands::TwoHand {
                attacker_eq.unequip(&EquipmentSlot::Shield);
            }
            let _ = world.insert(attacker, (attacker_eq,));
        } else {
            return Err(format!("Item template '{}' is not a weapon", wep_id));
        }
    } else if let Ok(mut q_eq) = world.query_one::<&Equipment>(attacker)
        && let Some(wep_ent) = q_eq.get().and_then(|eq| {
            eq.slots
                .iter()
                .find(|(s, _)| *s == EquipmentSlot::Weapon)
                .map(|(_, e)| *e)
        })
    {
        attacker_weapon_speed = world
            .query_one::<&Weapon>(wep_ent)
            .ok()
            .and_then(|mut q| q.get().map(|w| w.speed));
    }

    // 2. Defender Setup (use MobTemplate::spawn so equipped ArmorDef gear applies)
    let defender = if let Some(tmpl_id) = &params.defender_template {
        let mob = registry
            .mobs
            .get(tmpl_id.as_str())
            .ok_or_else(|| format!("Defender template '{}' not found", tmpl_id))?;
        let ent = mob.spawn(&mut world, room, registry);
        if let Some(lvl) = params.defender_level {
            let _ = world.insert(ent, (Level(lvl),));
        }
        if let Some(ac) = params.defender_ac_override {
            let _ = world.insert(ent, (Armor { base: ac, bonus: 0 }, Equipment::new()));
        }
        let _ = world.insert(ent, (Health::new(1000),));
        ent
    } else {
        world.spawn((
            Level(params.defender_level.unwrap_or(1)),
            Health::new(1000),
            Attributes::new(10, 10, 10, 10, 10, 10),
            Position::new(room),
            Armor {
                base: params.defender_ac_override.unwrap_or(0),
                bonus: 0,
            },
            Equipment::new(),
        ))
    };

    // 3. Run Rounds
    let mut hits = 0;
    let mut crits = 0;
    let mut misses = 0;
    let mut total_damage = 0;
    let mut log_lines = Vec::new();

    for r in 1..=params.rounds {
        let hit_result = calculate_hit(&mut world, attacker, defender, false);
        if matches!(hit_result, crate::HitResult::Hit | crate::HitResult::Crit) {
            let (mut damage, damage_type) = calculate_damage(&mut world, attacker, defender, false);

            let is_crit = hit_result == crate::HitResult::Crit;
            if is_crit {
                damage *= 2;
                crits += 1;
            } else {
                hits += 1;
            }
            total_damage += damage;

            log_lines.push(format!(
                "| Round {} | HIT{} | {} | {:?} |",
                r,
                if is_crit { " (CRIT)" } else { "" },
                damage,
                damage_type
            ));
        } else {
            misses += 1;
            log_lines.push(format!("| Round {} | MISS | - | - |", r));
        }
    }

    let mut out = "### Combat Simulation Summary\n\n".to_string();
    out.push_str(&format!("*   **Rounds Simulated**: {}\n", params.rounds));
    out.push_str(&format!(
        "*   **Total Hits**: {} ({:.2}%)\n",
        hits + crits,
        ((hits + crits) as f64 / params.rounds as f64) * 100.0
    ));
    out.push_str(&format!("*   **Critical Hits**: {}\n", crits));
    out.push_str(&format!(
        "*   **Misses**: {} ({:.2}%)\n",
        misses,
        (misses as f64 / params.rounds as f64) * 100.0
    ));
    out.push_str(&format!("*   **Total Damage**: {}\n", total_damage));
    out.push_str(&format!(
        "*   **Average Damage/Round**: {:.2}\n",
        total_damage as f64 / params.rounds as f64
    ));
    if let Some(speed) = attacker_weapon_speed {
        out.push_str(&format!("*   **Attacker Weapon Speed**: {:.2}s\n", speed));
    }
    out.push('\n');

    out.push_str("#### Combat Log\n\n");
    out.push_str("| Round | Outcome | Damage | Damage Type |\n");
    out.push_str("|---|---|---|---|\n");
    for line in log_lines {
        out.push_str(&line);
        out.push('\n');
    }

    Ok(out)
}

// --- Progression Simulator ---
pub fn simulate_progression(
    registry: &TemplateRegistry,
    race_id: &str,
    class_id: &str,
    start_level: u8,
    end_level: u8,
) -> Result<String, String> {
    let race = registry
        .races
        .get(race_id)
        .ok_or_else(|| format!("Race template '{}' not found", race_id))?;
    let class = registry
        .classes
        .get(class_id)
        .ok_or_else(|| format!("Class template '{}' not found", class_id))?;
    let max_level = registry.rules.progression.max_level;
    if end_level > max_level {
        return Err(format!(
            "end_level ({end_level}) exceeds configured max_level ({max_level})"
        ));
    }

    let base_attrs = crate::templates::compute_character_attributes(
        Some(race),
        Some(class),
        &Attributes::new(10, 10, 10, 10, 10, 10),
    );
    let base_str = base_attrs.strength;
    let base_dex = base_attrs.dexterity;
    let base_int = base_attrs.intelligence;
    let base_wis = base_attrs.wisdom;
    let base_con = base_attrs.constitution;
    let base_cha = base_attrs.charisma;

    let mut out = format!(
        "### Progression Simulation for `{} {}`\n\n",
        race.name, class.name
    );
    let rules = &registry.rules;
    let xp_per_level = crate::Experience::xp_per_level_for_character(
        class.creation_points,
        race.xp_multiplier,
        rules,
    );
    out.push_str(&format!(
        "XP Mode: {} ({} XP/level at {} CP, race x{:.2})\n",
        rules.progression.xp_mode, xp_per_level, class.creation_points, race.xp_multiplier
    ));
    if rules.progression.separate_train_pool {
        out.push_str(&format!(
            "Starting Pools: {} train(s), {} practice(s) (+{} train/level)\n",
            rules.progression.starting_train_points,
            rules.progression.starting_practice_points,
            rules.progression.train_points_per_level
        ));
    }
    out.push_str("| Level | Max HP | Max Mana | Max Stamina | Strength | Dexterity | Intel | Wisdom | Const | Charisma | BAB | Fort/Ref/Will Saves |\n");
    out.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|\n");

    let con_mod = (base_con as i32 - 10) / 2;
    let int_mod = (base_int as i32 - 10) / 2;
    let wis_mod = (base_wis as i32 - 10) / 2;
    let str_mod = (base_str as i32 - 10) / 2;
    let dex_mod = (base_dex as i32 - 10) / 2;
    let hit_die = class.hit_die;
    let accumulative = rules.progression.resource_growth_mode == "accumulative";

    let mut current_hp = class
        .starting_hp
        .unwrap_or((hit_die as i32 + con_mod).max(1));
    let mut current_mana = class
        .starting_mana
        .unwrap_or(Mana::from_formula_with(1, base_int as u16, base_wis as u16, rules).max);
    let mut current_stamina = class
        .starting_stamina
        .unwrap_or(Stamina::from_formula_with(1, base_str as u16, base_dex as u16, rules).max);

    let avg_gain = |lo: Option<u8>, hi: Option<u8>, fallback: u16, bonus: i32, floor: i32| -> u16 {
        let base = match (lo, hi) {
            (Some(a), Some(b)) => (a as i32 + b as i32) / 2,
            (Some(a), None) => a as i32,
            (None, Some(b)) => b as i32,
            (None, None) => fallback as i32,
        };
        (base + bonus).max(floor) as u16
    };

    for level in 1..=end_level {
        if level > 1 {
            let hp_gain =
                if accumulative && (class.hp_gain_min.is_some() || class.hp_gain_max.is_some()) {
                    avg_gain(
                        class.hp_gain_min,
                        class.hp_gain_max,
                        hit_die.max(1) as u16,
                        con_mod,
                        1,
                    ) as i32
                } else {
                    (hit_die as i32 + con_mod).max(1)
                };
            current_hp += hp_gain;
            if accumulative {
                current_mana = current_mana.saturating_add(avg_gain(
                    class.mana_gain_min,
                    class.mana_gain_max,
                    rules.regen.mana_per_level,
                    int_mod.max(wis_mod).max(0),
                    0,
                ));
                current_stamina = current_stamina.saturating_add(avg_gain(
                    class.stamina_gain_min,
                    class.stamina_gain_max,
                    rules.regen.stamina_per_level,
                    str_mod.max(dex_mod).max(0),
                    1,
                ));
            }
        }

        if level >= start_level {
            let max_mana = if accumulative {
                current_mana
            } else {
                Mana::from_formula_with(level as u16, base_int as u16, base_wis as u16, rules).max
            };
            let max_stamina = if accumulative {
                current_stamina
            } else {
                Stamina::from_formula_with(level as u16, base_str as u16, base_dex as u16, rules)
                    .max
            };

            let combat_stats = class.calculate_combat_stats(level);

            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | +{} | +{}/+{}/+{} |\n",
                level,
                current_hp,
                max_mana,
                max_stamina,
                base_str,
                base_dex,
                base_int,
                base_wis,
                base_con,
                base_cha,
                combat_stats.base_attack_bonus,
                combat_stats.fort_save,
                combat_stats.ref_save,
                combat_stats.will_save
            ));
        }
    }

    if class.uses_skill_groups() {
        let mut lg = crate::LearnedGroups::new();
        for g in class.base_groups.iter().chain(class.default_groups.iter()) {
            lg.add_group(g.clone());
        }
        for s in &class.default_skills {
            lg.add_standalone(s.clone());
        }
        let empty_skills = LearnedSkills::new();
        let mut unlocks: Vec<(u8, &str, String)> = Vec::new();
        for (lvl, sid, _) in
            crate::accessible_skills_for_character(registry, class_id, &lg, &empty_skills, false)
        {
            if lvl >= start_level && lvl <= end_level {
                let name = registry
                    .skills
                    .get(&sid)
                    .map(|s| s.name.clone())
                    .unwrap_or(sid);
                unlocks.push((lvl, "Skill", name));
            }
        }
        for (lvl, sid, _) in
            crate::accessible_skills_for_character(registry, class_id, &lg, &empty_skills, true)
        {
            if lvl >= start_level && lvl <= end_level {
                let name = registry
                    .skills
                    .get(&sid)
                    .map(|s| s.name.clone())
                    .unwrap_or(sid);
                unlocks.push((lvl, "Spell", name));
            }
        }
        unlocks.sort_by(|a, b| (a.0, a.1, a.2.as_str()).cmp(&(b.0, b.1, b.2.as_str())));
        if !unlocks.is_empty() {
            out.push_str("\n#### Skill & Spell Unlock Schedule (Default Bundle):\n");
            out.push_str("| Level | Kind | Name |\n");
            out.push_str("|---|---|---|\n");
            for (lvl, kind, name) in unlocks {
                out.push_str(&format!("| {lvl} | {kind} | {name} |\n"));
            }
        }
    }

    Ok(out)
}

// --- Gear Loadout Simulator ---
pub fn simulate_gear_loadout(
    registry: &TemplateRegistry,
    race_id: &str,
    class_id: &str,
    level: u8,
    equipped_items: &[String],
) -> Result<String, String> {
    if equipped_items.len() > MAX_SIM_EQUIPPED_ITEMS {
        return Err(format!(
            "equipped_items cannot exceed {MAX_SIM_EQUIPPED_ITEMS} items"
        ));
    }
    let mut world = World::new();
    let room = world.spawn(());

    let race = registry
        .races
        .get(race_id)
        .ok_or_else(|| format!("Race template '{}' not found", race_id))?;
    let class = registry
        .classes
        .get(class_id)
        .ok_or_else(|| format!("Class template '{}' not found", class_id))?;
    let max_level = registry.rules.progression.max_level;
    if level > max_level {
        return Err(format!(
            "level ({level}) exceeds configured max_level ({max_level})"
        ));
    }

    let attrs = crate::templates::compute_character_attributes(
        Some(race),
        Some(class),
        &Attributes::new(10, 10, 10, 10, 10, 10),
    );
    let base_str = attrs.strength;
    let base_dex = attrs.dexterity;
    let base_int = attrs.intelligence;
    let base_wis = attrs.wisdom;
    let base_con = attrs.constitution;

    let con_mod = (base_con as i32 - 10) / 2;
    let mut hp_val = class.hit_die as i32 + con_mod;
    for _ in 2..=level {
        hp_val += (class.hit_die as i32 + con_mod).max(1);
    }
    let hp = Health::new(hp_val.max(1));
    let mana = crate::Mana::from_formula(level as u16, base_int as u16, base_wis as u16);
    let stamina = crate::Stamina::from_formula(level as u16, base_str as u16, base_dex as u16);

    let mut equipment = Equipment::new();

    for item_id in equipped_items {
        let item_tmpl = registry
            .items
            .get(item_id)
            .ok_or_else(|| format!("Item template '{}' not found", item_id))?;

        let item_entity = item_tmpl.spawn(&mut world);

        let slot = if let Some(eq_def) = &item_tmpl.equipment {
            EquipmentSlot::from_str(&eq_def.slot)
                .map_err(|_| format!("Invalid slot '{}'", eq_def.slot))?
        } else if item_tmpl.item_type == "weapon" {
            EquipmentSlot::Weapon
        } else {
            EquipmentSlot::Torso
        };

        equipment.equip(slot, item_entity);
    }

    let char_entity = world.spawn((
        crate::Race(race_id.to_string()),
        crate::Class(class_id.to_string()),
        Level(level),
        hp,
        mana,
        stamina,
        attrs,
        Position::new(room),
        equipment,
        Vec::<ActiveEffect>::new(),
    ));

    apply_all_passives(&mut world, char_entity, registry);
    evaluate_set_bonuses(&mut world, char_entity, &registry.sets);

    let final_attrs = crate::get_modified_attributes(&world, char_entity);
    let final_str = final_attrs.strength as i32;
    let final_dex = final_attrs.dexterity as i32;
    let final_int = final_attrs.intelligence as i32;
    let final_wis = final_attrs.wisdom as i32;
    let final_con = final_attrs.constitution as i32;
    let final_cha = final_attrs.charisma as i32;

    // Leave Armor.bonus = 0 so calculate_ac does not double-count ActiveEffect AC bonuses.
    let _ = world.insert(char_entity, (Armor { base: 0, bonus: 0 },));
    let final_ac = calculate_ac(&world, char_entity);
    let max_hp = world
        .query_one::<&Health>(char_entity)
        .ok()
        .and_then(|mut q| q.get().map(|h| h.max))
        .unwrap_or(0);
    let max_mana = world
        .query_one::<&Mana>(char_entity)
        .ok()
        .and_then(|mut q| q.get().map(|m| m.max))
        .unwrap_or(0);
    let max_stamina = world
        .query_one::<&Stamina>(char_entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| s.max))
        .unwrap_or(0);

    let mut out = format!(
        "### Gear Loadout Simulation for `{} {}` (Level {})\n\n",
        race.name, class.name, level
    );
    out.push_str("**Equipped Items**:\n");
    for item_id in equipped_items {
        let name = registry
            .items
            .get(item_id)
            .map(|i| i.name.as_str())
            .unwrap_or("Unknown Item");
        out.push_str(&format!("*   `{}` ({})\n", item_id, name));
    }

    out.push_str("\n**Final Stats**:\n");
    out.push_str(&format!("*   **Armor Class (AC)**: {}\n", final_ac));
    out.push_str(&format!("*   **Max Health**: {}\n", max_hp));
    out.push_str(&format!("*   **Max Mana**: {}\n", max_mana));
    out.push_str(&format!("*   **Max Stamina**: {}\n", max_stamina));
    out.push_str(&format!(
        "*   **Attributes**: STR: {}, DEX: {}, INT: {}, WIS: {}, CON: {}, CHA: {}\n",
        final_str, final_dex, final_int, final_wis, final_con, final_cha
    ));

    out.push_str("\n**Active Set Bonuses**:\n");
    if let Ok(mut q) = world.query_one::<&SetTracker>(char_entity)
        && let Some(tracker) = q.get()
    {
        if tracker.0.is_empty() {
            out.push_str("None\n");
        } else {
            for (set_id, count) in &tracker.0 {
                let set_name = registry
                    .sets
                    .get(set_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or(set_id.as_str());
                out.push_str(&format!(
                    "*   **{}**: {} piece(s) equipped\n",
                    set_name, count
                ));
            }
        }
    }

    out.push_str("\n**Active Triggers**:\n");
    let mut has_triggers = false;
    if let Ok(mut eq) = world.query_one::<&Equipment>(char_entity)
        && let Some(eq_val) = eq.get()
    {
        for (_slot, item_entity) in &eq_val.slots {
            if let Ok(mut t_q) = world.query_one::<&crate::ItemTriggers>(*item_entity)
                && let Some(triggers) = t_q.get()
            {
                for trig in &triggers.0 {
                    has_triggers = true;
                    let item_name = world
                        .query_one::<&crate::Name>(*item_entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|n| n.to_string()))
                        .unwrap_or_else(|| "Item".to_string());
                    out.push_str(&format!(
                        "*   `{}`: on `{}`: {}% chance to cast `{}` on `{}`\n",
                        item_name, trig.event, trig.chance, trig.cast, trig.target
                    ));
                }
            }
        }
    }
    if !has_triggers {
        out.push_str("None\n");
    }

    Ok(out)
}

// --- AI Wander Simulator ---
pub fn simulate_ai_wander(
    registry: &TemplateRegistry,
    mob_id: &str,
    start_room_str: &str,
    ticks: u32,
) -> Result<String, String> {
    if ticks == 0 || ticks > MAX_SIM_TICKS {
        return Err(format!("ticks must be between 1 and {MAX_SIM_TICKS}"));
    }

    let mob = registry
        .mobs
        .get(mob_id)
        .ok_or_else(|| format!("Mob template '{}' not found", mob_id))?;

    let (start_area, start_room) = if let Some((a, r)) = start_room_str.split_once(':') {
        (a.to_string(), r.to_string())
    } else if let Some((a, r)) = start_room_str.split_once('.') {
        (a.to_string(), r.to_string())
    } else {
        return Err("Start room must be in area_id:room_id or area_id.room_id format".to_string());
    };

    if !registry.room_exists(&start_area, &start_room) {
        return Err(format!(
            "Start room '{}:{}' not found in registry",
            start_area, start_room
        ));
    }

    let area_tmpl = registry
        .areas
        .get(&start_area)
        .ok_or_else(|| format!("Area '{}' not found in registry", start_area))?;

    // Spawn all rooms from the registry into a throwaway World and wire exits so
    // `run_ai_pulse` executes genuine ECS AI state transitions and `WanderBounds`.
    let mut world = World::new();
    let mut room_map: HashMap<String, crate::Entity> = HashMap::new();
    let mut entity_to_key: HashMap<crate::Entity, String> = HashMap::new();

    for area in registry.areas.values() {
        for (room_id, room_tpl) in &area.rooms {
            let key = format!("{}:{room_id}", area.id);
            let ent = world.spawn((
                Room::new(&room_tpl.name, &room_tpl.description),
                RoomKey(key.clone()),
            ));
            let _ = world.insert(ent, (Position::new(ent),));
            room_map.insert(key.clone(), ent);
            entity_to_key.insert(ent, key);
        }
    }

    for area in registry.areas.values() {
        for (room_id, room_tpl) in &area.rooms {
            let Some(&room_ent) = room_map.get(&format!("{}:{room_id}", area.id)) else {
                continue;
            };
            let mut exits = Vec::new();
            for (dir_str, exit_tpl) in &room_tpl.exits {
                let Some(direction) = Direction::try_from(dir_str) else {
                    continue;
                };
                let dest_str = exit_tpl.dest();
                let dest_key = if dest_str.contains(':') {
                    dest_str.to_string()
                } else {
                    format!("{}:{dest_str}", area.id)
                };
                if let Some(&dest_ent) = room_map.get(&dest_key) {
                    exits.push(Exit::new(direction, dest_ent));
                }
            }
            if !exits.is_empty() {
                let _ = world.insert(room_ent, (RoomExits(exits),));
            }
        }
    }

    let start_key = format!("{start_area}:{start_room}");
    let start_room_ent = *room_map
        .get(&start_key)
        .ok_or_else(|| format!("Start room '{start_key}' not found in world"))?;

    let area_room_map: HashMap<&str, crate::Entity> = area_tmpl
        .rooms
        .keys()
        .filter_map(|rid| {
            room_map
                .get(&format!("{}:{rid}", area_tmpl.id))
                .map(|&ent| (rid.as_str(), ent))
        })
        .collect();

    let npc_entity = spawn_room_mob(
        &mut world,
        area_tmpl,
        start_room_ent,
        mob,
        &area_room_map,
        registry,
    );
    // Ensure the wander simulator always exercises `AiState::Wander` even if the
    // template's default `ai_mode` is e.g. `"idle"`.
    let _ = world.insert(npc_entity, (AiState::Wander { counter: 0 },));

    let mut path = Vec::new();
    path.push(start_key.clone());

    let mut visitation: HashMap<String, u32> = HashMap::new();
    *visitation.entry(start_key.clone()).or_insert(0) += 1;

    let mut last_room_key = start_key;
    for _ in 0..ticks {
        run_ai_pulse(&mut world);
        let cur_key = world
            .query_one::<&Position>(npc_entity)
            .ok()
            .and_then(|mut q| q.get().and_then(|p| entity_to_key.get(&p.room)).cloned())
            .unwrap_or_else(|| last_room_key.clone());
        if cur_key != last_room_key {
            path.push(cur_key.clone());
            last_room_key = cur_key.clone();
        }
        *visitation.entry(cur_key).or_insert(0) += 1;
    }

    let mut out = format!("### AI Wander Simulation for `{}`\n", mob_id);
    out.push_str(&format!("*   **Start Room**: `{}`\n", start_room_str));
    out.push_str(&format!("*   **Total Ticks**: {}\n\n", ticks));

    out.push_str("**Path Visited**:\n");
    let truncate_path = if path.len() > 15 {
        let mut p_str = path[0..10].join(" ➔ ");
        p_str.push_str(" ➔ ... ➔ ");
        p_str.push_str(&path[path.len() - 5..].join(" ➔ "));
        p_str
    } else {
        path.join(" ➔ ")
    };
    out.push_str(&format!("*   {}\n\n", truncate_path));

    out.push_str("**Room Visit Frequencies**:\n\n");
    out.push_str("| Room | Visits | Visitation Rate |\n");
    out.push_str("|---|---|---|\n");

    let mut visit_entries: Vec<(&String, &u32)> = visitation.iter().collect();
    visit_entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (room_key, count) in visit_entries {
        let rate = (*count as f64 / (ticks + 1) as f64) * 100.0;
        out.push_str(&format!("| `{}` | {} | {:.2}% |\n", room_key, count, rate));
    }

    Ok(out)
}

// --- Shop Pricing Simulator ---
pub fn simulate_shop_transaction(
    registry: &TemplateRegistry,
    shop_id: &str,
    item_id: &str,
) -> Result<String, String> {
    let shop = registry
        .shops
        .get(shop_id)
        .ok_or_else(|| format!("Shop template '{}' not found", shop_id))?;
    let item = registry
        .items
        .get(item_id)
        .ok_or_else(|| format!("Item template '{}' not found", item_id))?;

    // Prefer the shop's per-entry price override, else the item's base value.
    let base = shop
        .inventory
        .iter()
        .find(|e| e.item == item_id)
        .map(|e| crate::base_price(e, item))
        .unwrap_or(item.value);

    let buys = crate::shop_buys_item(shop, item);

    fn fmt_coins(copper: u64) -> String {
        let total_cp = copper;
        let gp = total_cp / 10000;
        let rem = total_cp % 10000;
        let sp = rem / 100;
        let cp = rem % 100;

        let mut parts = Vec::new();
        if gp > 0 {
            parts.push(format!("{}gp", gp));
        }
        if sp > 0 || gp > 0 {
            parts.push(format!("{}sp", sp));
        }
        parts.push(format!("{}cp", cp));
        parts.join(" ")
    }

    let mut out = format!(
        "### Shop Pricing Simulation: Item `{}` at `{}`\n",
        item.name, shop.name
    );
    out.push_str(&format!(
        "*   **Base Value**: {} ({:.0} cp)\n",
        fmt_coins(base),
        base
    ));
    out.push_str(&format!(
        "*   **Shop Buy Markup (Sell Rate)**: {:.2}x\n",
        shop.sell_rate
    ));
    out.push_str(&format!(
        "*   **Shop Sell Markdown (Buy Rate)**: {:.2}x\n",
        shop.buy_rate
    ));
    out.push_str(&format!(
        "*   **Buyback**: {}\n\n",
        if buys {
            "accepted"
        } else {
            "not accepted for this item"
        }
    ));

    // Reputation tiers come from the shop's own price_mods, with a Neutral
    // fallback, so the sim always reflects the shop's pricing config.
    let mut mods: Vec<(String, f64)> = shop
        .price_mods
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    if !mods.iter().any(|(k, _)| k.eq_ignore_ascii_case("Neutral")) {
        mods.push(("Neutral".to_string(), 1.0));
    }
    mods.sort_by(|a, b| a.1.total_cmp(&b.1));

    out.push_str(
        "| Reputation Level | Buying from Shop (Player Cost) | Selling to Shop (Player Gain) |\n",
    );
    out.push_str("|---|---|---|\n");

    for (name, mult) in &mods {
        let player_buy = crate::asking_price(shop, base, *mult);
        let player_sell = crate::sell_price(shop, base, *mult);

        out.push_str(&format!(
            "| **{}** | {} ({:.0} cp) | {} |\n",
            name,
            fmt_coins(player_buy),
            player_buy as f64,
            if buys {
                format!("{} ({:.0} cp)", fmt_coins(player_sell), player_sell as f64)
            } else {
                "not bought".to_string()
            }
        ));
    }

    Ok(out)
}

// --- Content Cycle Validator ---
pub fn validate_content_dag(registry: &TemplateRegistry) -> Result<String, String> {
    let mut skill_deps: HashMap<String, String> = HashMap::new();
    for (id, skill) in &registry.skills {
        if let Some(ref req) = skill.requires_skill {
            let trimmed = req.trim();
            if !trimmed.is_empty() {
                skill_deps.insert(id.clone(), trimmed.to_string());
            }
        }
    }

    let mut visited = HashSet::new();
    let mut stack = HashSet::new();
    let mut cycles = Vec::new();

    fn detect_cycles(
        node: &str,
        graph: &HashMap<String, String>,
        visited: &mut HashSet<String>,
        stack: &mut HashSet<String>,
        path: &mut Vec<String>,
        cycles: &mut Vec<String>,
    ) {
        visited.insert(node.to_string());
        stack.insert(node.to_string());
        path.push(node.to_string());

        if let Some(next) = graph.get(node) {
            if !visited.contains(next) {
                detect_cycles(next, graph, visited, stack, path, cycles);
            } else if stack.contains(next) {
                let start_idx = path.iter().position(|x| x == next).unwrap_or(0);
                let cycle = path[start_idx..].join(" ➔ ") + " ➔ " + next;
                cycles.push(cycle);
            }
        }

        path.pop();
        stack.remove(node);
    }

    let mut skill_ids: Vec<&String> = skill_deps.keys().collect();
    skill_ids.sort();
    for skill_id in skill_ids {
        if !visited.contains(skill_id) {
            let mut path = Vec::new();
            detect_cycles(
                skill_id,
                &skill_deps,
                &mut visited,
                &mut stack,
                &mut path,
                &mut cycles,
            );
        }
    }

    let mut out = "### Content DAG Integrity Report\n\n".to_string();
    if cycles.is_empty() {
        out.push_str("✅ **Success**: No circular skill dependency loops detected.\n");
    } else {
        out.push_str(
            "❌ **Error**: Circular dependency loops detected in skill prerequisites:\n\n",
        );
        for cycle in cycles {
            out.push_str(&format!("*   `{}`\n", cycle));
        }
    }

    let mut broken = Vec::new();
    let mut deps_sorted: Vec<(&String, &String)> = skill_deps.iter().collect();
    deps_sorted.sort_by(|a, b| a.0.cmp(b.0));
    for (skill, req) in deps_sorted {
        if !registry.skills.contains_key(req) {
            broken.push(format!(
                "Skill `{}` requires non-existent skill `{}`",
                skill, req
            ));
        }
    }

    if !broken.is_empty() {
        out.push_str("\n⚠️ **Broken References**:\n\n");
        for brk in broken {
            out.push_str(&format!("*   {}\n", brk));
        }
    }

    Ok(out)
}

pub fn simulate_character_creation(
    registry: &TemplateRegistry,
    params: &SimulateCharacterCreationParams,
) -> Result<String, String> {
    let race = registry
        .races
        .get(params.race_id.as_str())
        .ok_or_else(|| format!("Race '{}' not found", params.race_id))?;

    let class = registry
        .classes
        .get(params.class_id.as_str())
        .ok_or_else(|| format!("Class '{}' not found", params.class_id))?;

    // Validate attributes (Standard Array or Point-Buy)
    let base_attrs = [
        params.strength,
        params.dexterity,
        params.intelligence,
        params.wisdom,
        params.constitution,
        params.charisma,
    ];
    let mut sorted_attrs = base_attrs;
    sorted_attrs.sort();
    let creation_rules = &registry.rules.creation;
    let mut expected_array = creation_rules.standard_array.clone();
    expected_array.sort();

    let mut is_valid = creation_rules
        .allowed_stat_methods
        .iter()
        .any(|m| m == "standard_array")
        && sorted_attrs.as_slice() == expected_array.as_slice();
    if !is_valid
        && creation_rules
            .allowed_stat_methods
            .iter()
            .any(|m| m == "point_buy")
    {
        // Try point buy check
        let mut total_cost = 0u16;
        let mut point_buy_ok = true;
        for &v in &base_attrs {
            if !(8..=18).contains(&v) {
                point_buy_ok = false;
                break;
            }
            let mut current = 8;
            let mut cost = 0u16;
            while current < v {
                let idx = (current - 8) as usize;
                let Some(&step) = creation_rules.point_buy_costs.get(idx) else {
                    point_buy_ok = false;
                    break;
                };
                cost += step as u16;
                current += 1;
            }
            total_cost += cost;
        }
        if point_buy_ok && total_cost == creation_rules.point_buy_budget as u16 {
            is_valid = true;
        }
    }

    if !is_valid {
        return Err(format!(
            "Attributes must match either Standard Array {:?} or Point-Buy ({} points spent, max 18 per stat)",
            creation_rules.standard_array, creation_rules.point_buy_budget
        ));
    }

    // Compute final attributes (race offset from 10 + class mods + chosen)
    let final_attrs = crate::templates::compute_character_attributes(
        Some(race),
        Some(class),
        &Attributes::new(
            params.strength,
            params.dexterity,
            params.intelligence,
            params.wisdom,
            params.constitution,
            params.charisma,
        ),
    );
    let final_str = final_attrs.strength;
    let final_dex = final_attrs.dexterity;
    let final_int = final_attrs.intelligence;
    let final_wis = final_attrs.wisdom;
    let final_con = final_attrs.constitution;
    let final_cha = final_attrs.charisma;

    let hp = class.hit_die as i32 + (final_con as i32 - 10) / 2;
    let hp = hp.max(1);

    let mana =
        crate::Mana::from_formula_with(1, final_int as u16, final_wis as u16, &registry.rules);
    let stamina =
        crate::Stamina::from_formula_with(1, final_str as u16, final_dex as u16, &registry.rules);

    let mut auto_skills = HashSet::new();
    for ability in &race.racial_abilities {
        auto_skills.insert(ability.clone());
    }
    for skill_id in &class.auto_skills {
        auto_skills.insert(skill_id.clone());
    }
    if let Some(ref selected_skills) = params.selected_skills {
        for skill_id in selected_skills {
            auto_skills.insert(skill_id.clone());
        }
    }

    let mut auto_skills_sorted: Vec<String> = auto_skills.into_iter().collect();
    auto_skills_sorted.sort();

    let gold = &class.starting_gold;

    let mut out = format!(
        "### Character Creation Simulation: Race = `{}`, Class = `{}`\n\n",
        params.race_id, params.class_id
    );
    out.push_str("#### Base Attributes (Chosen):\n");
    out.push_str(&format!(
        "*   Str: {}, Dex: {}, Int: {}, Wis: {}, Con: {}, Cha: {}\n\n",
        params.strength,
        params.dexterity,
        params.intelligence,
        params.wisdom,
        params.constitution,
        params.charisma
    ));
    out.push_str("#### Final Attributes:\n");
    out.push_str(&format!(
        "*   Str: {} (Racial Base: {}, Class Mod: {})\n",
        final_str, race.attributes.strength, class.attribute_mods.strength
    ));
    out.push_str(&format!(
        "*   Dex: {} (Racial Base: {}, Class Mod: {})\n",
        final_dex, race.attributes.dexterity, class.attribute_mods.dexterity
    ));
    out.push_str(&format!(
        "*   Int: {} (Racial Base: {}, Class Mod: {})\n",
        final_int, race.attributes.intelligence, class.attribute_mods.intelligence
    ));
    out.push_str(&format!(
        "*   Wis: {} (Racial Base: {}, Class Mod: {})\n",
        final_wis, race.attributes.wisdom, class.attribute_mods.wisdom
    ));
    out.push_str(&format!(
        "*   Con: {} (Racial Base: {}, Class Mod: {})\n",
        final_con, race.attributes.constitution, class.attribute_mods.constitution
    ));
    out.push_str(&format!(
        "*   Cha: {} (Racial Base: {}, Class Mod: {})\n\n",
        final_cha, race.attributes.charisma, class.attribute_mods.charisma
    ));
    out.push_str("#### Derived Resources:\n");
    out.push_str(&format!(
        "*   **Hit Points (HP)**: {} (Hit Die: d{})\n",
        hp, class.hit_die
    ));
    out.push_str(&format!("*   **Mana**: {}\n", mana.max));
    out.push_str(&format!("*   **Stamina**: {}\n\n", stamina.max));
    out.push_str("#### Starting Gold:\n");
    out.push_str(&format!(
        "*   Copper: {}, Silver: {}, Gold: {}, Platinum: {}\n\n",
        gold.copper, gold.silver, gold.gold, gold.platinum
    ));
    if class.uses_skill_groups() {
        let customize = params.customize.unwrap_or(false) || params.selected_groups.is_some();
        let chosen_groups: Vec<String> = if customize {
            params.selected_groups.clone().unwrap_or_default()
        } else {
            class.default_groups.clone()
        };
        let chosen_skills: Vec<String> = if customize {
            params.selected_skills.clone().unwrap_or_default()
        } else {
            class.default_skills.clone()
        };

        if customize {
            for gid in &chosen_groups {
                if !registry.skill_groups.contains_key(gid) {
                    return Err(format!("Unknown skill group '{gid}'"));
                }
                if !class.allowed_groups.is_empty()
                    && !class.base_groups.contains(gid)
                    && !class.allowed_groups.contains(gid)
                {
                    return Err(format!(
                        "Skill group '{gid}' is not allowed for class '{}'",
                        params.class_id
                    ));
                }
            }
        }

        let cp_spent = crate::calculate_creation_cp(
            registry,
            &params.class_id,
            &chosen_groups,
            &chosen_skills,
        );
        if customize && cp_spent > class.creation_points {
            return Err(format!(
                "Creation points exceeded: spent {cp_spent}, budget {}",
                class.creation_points
            ));
        }

        let initial_skills = crate::initial_skills_for_groups(
            registry,
            &params.class_id,
            &class.base_groups,
            &chosen_groups,
            &chosen_skills,
            1,
        );

        let mut all_groups: Vec<String> = class.base_groups.clone();
        for g in &chosen_groups {
            if !all_groups.contains(g) {
                all_groups.push(g.clone());
            }
        }
        all_groups.sort();

        out.push_str(&format!(
            "#### Skill Groups (CP: {cp_spent}/{}):\n",
            class.creation_points
        ));
        if all_groups.is_empty() {
            out.push_str("*   *(None)*\n");
        } else {
            for g in &all_groups {
                out.push_str(&format!("*   `{g}`\n"));
            }
        }

        let mut start_skills: Vec<(String, u16)> = Vec::new();
        let mut start_spells: Vec<(String, u16)> = Vec::new();
        for (sid, rank) in initial_skills {
            if registry.skills.get(&sid).is_some_and(|s| s.is_spell) {
                start_spells.push((sid, rank));
            } else {
                start_skills.push((sid, rank));
            }
        }
        start_skills.sort();
        start_spells.sort();

        out.push_str("\n#### Starting Skills (Level 1):\n");
        if start_skills.is_empty() {
            out.push_str("*   *(None)*\n");
        } else {
            for (s, r) in &start_skills {
                out.push_str(&format!("*   `{s}` ({r}%)\n"));
            }
        }
        out.push_str("\n#### Starting Spells (Level 1):\n");
        if start_spells.is_empty() {
            out.push_str("*   *(None)*\n");
        } else {
            for (s, r) in &start_spells {
                out.push_str(&format!("*   `{s}` ({r}%)\n"));
            }
        }
    } else {
        out.push_str("#### Auto-Granted Skills:\n");
        if auto_skills_sorted.is_empty() {
            out.push_str("*   *(None)*\n");
        } else {
            for s in auto_skills_sorted {
                out.push_str(&format!("*   `{}`\n", s));
            }
        }
    }

    Ok(out)
}

pub fn simulate_crafting(
    registry: &TemplateRegistry,
    recipe_id: &str,
    _player_level: u8,
    dexterity: u8,
    intelligence: u8,
    skill_rank: u16,
    has_station: bool,
) -> Result<String, String> {
    let recipe = registry
        .recipes
        .get(recipe_id)
        .ok_or_else(|| format!("Recipe '{}' not found", recipe_id))?;

    let item_res = registry
        .items
        .get(&recipe.result.template_id)
        .ok_or_else(|| {
            format!(
                "Resulting item template '{}' not found",
                recipe.result.template_id
            )
        })?;

    let mut world = World::new();
    let room = world.spawn(());
    if has_station && let Some(ref req_station) = recipe.station {
        let _ = world.insert(room, (RoomTags::new(vec![req_station.clone()]),));
    }

    let mut learned_recipes = LearnedRecipes::new();
    learned_recipes.learn(recipe_id);

    let mut learned_skills = LearnedSkills::new();
    if let Some(ref req) = recipe.skill_requirement {
        learned_skills.skills.insert(req.id.clone(), skill_rank);
    }

    let mut inventory = Inventory::default();
    for mat in &recipe.materials {
        for _ in 0..mat.quantity {
            let ent = if let Some(tmpl) = registry.items.get(&mat.template_id) {
                tmpl.spawn(&mut world)
            } else {
                world.spawn((Item::new(&mat.template_id), Name::new(&mat.template_id)))
            };
            inventory.0.push(ent);
        }
    }

    let player = world.spawn((
        Name::new("Crafter"),
        Position::new(room),
        learned_recipes,
        learned_skills,
        Attributes::new(10, dexterity, intelligence, 10, 10, 10),
        inventory,
    ));

    if let Err(reason) = can_craft_recipe(&world, player, recipe_id, registry) {
        return Ok(format!(
            "### Crafting Simulation Failed\n\n*   **Reason**: {reason}\n"
        ));
    }

    let mut out = format!("### Crafting Simulation: Recipe = `{}`\n\n", recipe.name);
    out.push_str(&format!(
        "*   **Result Item**: `{}` ({})\n",
        recipe.result.template_id, item_res.name
    ));
    out.push_str(&format!("*   **Skill Rank**: {}\n", skill_rank));
    out.push_str(&format!(
        "*   **Base Success Chance**: {}%\n\n",
        recipe.success_chance
    ));

    match craft_recipe(&mut world, player, recipe_id, registry) {
        Ok(msg) => {
            let inv_count = world
                .query_one::<&Inventory>(player)
                .ok()
                .and_then(|mut q| q.get().map(|inv| inv.0.len()))
                .unwrap_or(0);
            out.push_str("#### Outcome: SUCCESS\n");
            out.push_str(&format!("*   **Core Result**: {msg}\n"));
            out.push_str(&format!("*   **Resulting Inventory Items**: {inv_count}\n"));
        }
        Err(msg) => {
            out.push_str("#### Outcome: FAILURE\n");
            out.push_str(&format!("*   **Core Result**: {msg}\n"));
        }
    }

    Ok(out)
}

pub fn simulate_skill_use(
    registry: &TemplateRegistry,
    params: &SimulateSkillUseParams,
) -> Result<String, String> {
    let skill = registry
        .skills
        .get(params.skill_id.as_str())
        .ok_or_else(|| format!("Skill template '{}' not found", params.skill_id))?;

    let mut world = World::new();
    let room = world.spawn(());

    let actor_attrs = Attributes::new(
        params.strength.unwrap_or(10),
        params.dexterity.unwrap_or(10),
        params.intelligence.unwrap_or(10),
        params.wisdom.unwrap_or(10),
        params.constitution.unwrap_or(10),
        params.charisma.unwrap_or(10),
    );
    let mut actor_skills = LearnedSkills::new();
    let rank = params.skill_rank.unwrap_or(1);
    actor_skills.skills.insert(params.skill_id.clone(), rank);
    // Grant prerequisite skill chain so simulate_skill_use doesn't fail on
    // requires_skill when testing an advanced skill in isolation.
    let mut prereq = skill.requires_skill.clone();
    let mut guard = 0usize;
    while let Some(req_id) = prereq {
        if guard > 16 {
            break;
        }
        guard += 1;
        actor_skills.skills.entry(req_id.clone()).or_insert(rank);
        prereq = registry
            .skills
            .get(req_id.as_str())
            .and_then(|s| s.requires_skill.clone());
    }

    let actor = world.spawn((
        crate::Name("Actor".to_string()),
        Level(params.actor_level.unwrap_or(1)),
        Health::new(100),
        Mana::new(100),
        Stamina::new(100),
        Energy::new(100),
        Psi::new(100),
        crate::Wallet::new(0, 0, 10, 0),
        crate::Experience(1000),
        actor_skills,
        PlayerState::Resting(RestState::Standing),
        Position::new(room),
        SkillCooldowns::default(),
        crate::CombatState::NotInCombat,
        actor_attrs,
    ));

    if let Some(ref c) = params.actor_class {
        let _ = world.insert(actor, (crate::Class(c.clone()),));
    }
    if let Some(ref r) = params.actor_race {
        let _ = world.insert(actor, (crate::Race(r.clone()),));
    }

    let is_self_target = matches!(skill.targeting, crate::Targeting::SelfTarget);
    let target = if is_self_target {
        actor
    } else {
        world.spawn((
            crate::Name("Target".to_string()),
            Level(params.target_level.unwrap_or(1)),
            Health::new(100),
            Position::new(room),
        ))
    };

    let mut out = format!(
        "### Skill/Spell Use Simulation: Skill = `{}`\n\n",
        skill.name
    );

    match can_use_skill(&world, actor, skill, Some(target)) {
        Ok(_) => {
            out.push_str("*   **Validation Check**: PASSED\n");
            let _ = deduct_resource_cost(&mut world, actor, &skill.cost);
            out.push_str(&format!("*   **Resource Cost**: `{:?}`\n", skill.cost));

            if let Some(effect) = &skill.effect {
                let messages = apply_skill_effect(
                    &mut world,
                    actor,
                    Some(target),
                    effect,
                    &skill.name,
                    registry,
                );

                out.push_str("\n#### Resolution Log:\n");
                if messages.is_empty() {
                    out.push_str("*   *(No output messages generated)*\n");
                } else {
                    for m in messages {
                        out.push_str(&format!("*   {}\n", m));
                    }
                }
            } else {
                out.push_str("\n*   *This skill has no effect defined in its template.*\n");
            }

            let final_mana = world
                .query_one::<&Mana>(actor)
                .map(|mut q| q.get().map(|m| m.current).unwrap_or(0))
                .unwrap_or(0);
            let final_stamina = world
                .query_one::<&Stamina>(actor)
                .map(|mut q| q.get().map(|m| m.current).unwrap_or(0))
                .unwrap_or(0);
            let final_hp = world
                .query_one::<&Health>(actor)
                .map(|mut q| q.get().map(|m| m.current).unwrap_or(0))
                .unwrap_or(0);
            let target_hp = world
                .query_one::<&Health>(target)
                .map(|mut q| q.get().map(|m| m.current).unwrap_or(0))
                .unwrap_or(0);

            out.push_str("\n#### Post-execution States:\n");
            out.push_str(&format!("*   Actor HP: {}\n", final_hp));
            out.push_str(&format!("*   Actor Mana: {}\n", final_mana));
            out.push_str(&format!("*   Actor Stamina: {}\n", final_stamina));
            out.push_str(&format!("*   Target HP: {}\n", target_hp));
        }
        Err(err_msg) => {
            out.push_str("*   **Validation Check**: FAILED\n");
            out.push_str(&format!("*   **Error Reason**: {}\n", err_msg));
        }
    }

    Ok(out)
}

pub fn simulate_prayer(
    registry: &TemplateRegistry,
    deity_id: &str,
    player_race: &str,
    player_class: &str,
    player_alignment: &str,
    _cleric_level: Option<u8>,
    _wisdom: u8,
) -> Result<String, String> {
    let deity = registry
        .deities
        .get(deity_id)
        .ok_or_else(|| format!("Deity '{}' not found", deity_id))?;

    let _race = registry
        .races
        .get(player_race)
        .ok_or_else(|| format!("Race '{}' not found", player_race))?;

    let class = registry
        .classes
        .get(player_class)
        .ok_or_else(|| format!("Class '{}' not found", player_class))?;

    let elig = check_deity_eligibility(
        deity_id,
        deity,
        class,
        player_race,
        player_class,
        player_alignment,
    );
    let eligible = elig.is_eligible();

    let mut out = format!(
        "### Deity Adoption & Prayer Simulation: Deity = `{}`\n\n",
        deity.name
    );
    out.push_str("#### Eligibility Matrix:\n");
    out.push_str(&format!(
        "*   Class Deity Policy check: {}\n",
        if elig.policy_ok { "PASSED" } else { "FAILED" }
    ));
    out.push_str(&format!(
        "*   Race restriction check: {}\n",
        if elig.race_ok { "PASSED" } else { "FAILED" }
    ));
    out.push_str(&format!(
        "*   Class restriction check: {}\n",
        if elig.class_ok { "PASSED" } else { "FAILED" }
    ));
    out.push_str(&format!(
        "*   Alignment restriction check: {}\n\n",
        if elig.align_ok { "PASSED" } else { "FAILED" }
    ));
    out.push_str(&format!(
        "*   **Overall Eligibility**: {}\n\n",
        if eligible {
            "**ELIGIBLE**"
        } else {
            "**INELIGIBLE**"
        }
    ));

    if eligible {
        if let Some(effect) = &deity.prayer_effect {
            let mut world = World::new();
            let player = world.spawn((
                Health {
                    current: 50,
                    max: 100,
                },
                Mana {
                    current: 50,
                    max: 100,
                },
                Stamina {
                    current: 50,
                    max: 100,
                },
                crate::ActiveScriptEffects::default(),
            ));

            let messages = apply_prayer_effect(&mut world, player, deity_id, effect);

            let hp_after = world
                .query_one::<&Health>(player)
                .ok()
                .and_then(|mut q| q.get().map(|h| h.current))
                .unwrap_or(50);
            let mana_after = world
                .query_one::<&Mana>(player)
                .ok()
                .and_then(|mut q| q.get().map(|m| m.current))
                .unwrap_or(50);
            let stam_after = world
                .query_one::<&Stamina>(player)
                .ok()
                .and_then(|mut q| q.get().map(|s| s.current))
                .unwrap_or(50);
            let active_effects = world
                .query_one::<&crate::ActiveScriptEffects>(player)
                .ok()
                .and_then(|mut q| q.get().map(|s| s.effects.clone()))
                .unwrap_or_default();

            out.push_str("#### Prayer Simulation (Core Execution):\n");
            out.push_str(&format!("*   **Buff / Effect ID**: `{}`\n", effect.buff_id));
            out.push_str(&format!(
                "*   **Base Duration**: {} seconds\n",
                effect.duration_secs
            ));
            out.push_str(&format!(
                "*   **Cooldown**: {} seconds\n",
                effect.cooldown_secs
            ));
            out.push_str(&format!(
                "*   **Resource Restoration (from 50/100 baseline)**: HP +{}, Mana +{}, Stamina +{}\n",
                hp_after - 50,
                mana_after - 50,
                stam_after - 50
            ));
            if let Some(eff) = active_effects.first() {
                out.push_str(&format!(
                    "*   **Applied ActiveEffect**: `source={}`, `stat={}` ({}s)\n",
                    eff.source, eff.display_name, eff.remaining_secs
                ));
            }
            for m in messages {
                out.push_str(&format!("*   **Message**: {m}\n"));
            }
            out.push_str(&format!(
                "*   **Flavor Description**: *\"{}\"*\n",
                effect.description
            ));
        } else {
            out.push_str("#### Prayer Simulation:\n");
            out.push_str("*   *This deity does not have an active prayer effect defined in their template.*\n");
        }
    }

    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn simulate_prestige_eligibility(
    registry: &TemplateRegistry,
    prestige_class_id: &str,
    base_classes: &HashMap<String, u8>,
    skill_ranks: &HashMap<String, u16>,
    completed_quests: &[String],
    faction_standings: &HashMap<String, i32>,
    player_race: Option<&str>,
    player_alignment: Option<&str>,
) -> Result<String, String> {
    let p_class = registry
        .classes
        .get(prestige_class_id)
        .ok_or_else(|| format!("Prestige class '{}' not found", prestige_class_id))?;

    let gate = p_class.prestige_gate.as_ref().ok_or_else(|| {
        format!(
            "Class '{}' is not configured as a prestige class (missing prestige_gate)",
            prestige_class_id
        )
    })?;

    let mut world = World::new();
    let total_level = base_classes
        .values()
        .copied()
        .fold(0u8, u8::saturating_add)
        .max(1);
    let mc_info = MultiClassInfo {
        classes: base_classes
            .iter()
            .map(|(id, &level)| crate::components::character::ClassEntry {
                id: id.clone(),
                level,
                is_favored: false,
            })
            .collect(),
    };
    let mut learned_skills = LearnedSkills::new();
    learned_skills.skills = skill_ranks.clone();
    let quest_log = QuestLog {
        active: HashMap::new(),
        completed: completed_quests.iter().cloned().collect(),
    };
    let faction_standing = FactionStanding {
        standings: faction_standings.clone(),
    };

    let player = world.spawn((
        Level(total_level),
        mc_info.clone(),
        learned_skills,
        quest_log,
        faction_standing,
    ));
    if let Some(r) = player_race {
        let _ = world.insert(player, (Race(r.to_string()),));
    }
    if let Some(a) = player_alignment {
        let _ = world.insert(player, (Alignment(a.to_string()),));
    }

    let gate_result = satisfies_prestige_gate(&world, player, gate, registry);

    let mut out = format!("### Prestige Class Eligibility: `{}`\n\n", p_class.name);
    out.push_str("#### Requirements Checklist:\n");

    if let Some(req_lvl) = gate.requires_level {
        let met = total_level >= req_lvl;
        out.push_str(&format!(
            "*   [{}] Total character level >= {} (Current: {})\n",
            if met { "x" } else { " " },
            req_lvl,
            total_level
        ));
    }
    for (class_id, req_lvl) in &gate.requires_class {
        let current_lvl = mc_info.class_level(class_id);
        let met = current_lvl >= *req_lvl;
        out.push_str(&format!(
            "*   [{}] Level in class `{}` >= {} (Current: {})\n",
            if met { "x" } else { " " },
            class_id,
            req_lvl,
            current_lvl
        ));
    }
    for (skill_id, req_rank) in &gate.requires_skills {
        let current_rank = skill_ranks.get(skill_id).copied().unwrap_or(0);
        let met = current_rank >= *req_rank;
        out.push_str(&format!(
            "*   [{}] Rank in skill `{}` >= {} (Current: {})\n",
            if met { "x" } else { " " },
            skill_id,
            req_rank,
            current_rank
        ));
    }
    if let Some(ref req_race) = gate.requires_race {
        let actual = player_race.unwrap_or("");
        let met = actual.eq_ignore_ascii_case(req_race);
        out.push_str(&format!(
            "*   [{}] Race is `{}` (Current: `{}`)\n",
            if met { "x" } else { " " },
            req_race,
            if actual.is_empty() {
                "unspecified"
            } else {
                actual
            }
        ));
    }
    if let Some(ref req_align) = gate.requires_alignment {
        let actual = player_alignment.unwrap_or("");
        let met = actual.eq_ignore_ascii_case(req_align);
        out.push_str(&format!(
            "*   [{}] Alignment is `{}` (Current: `{}`)\n",
            if met { "x" } else { " " },
            req_align,
            if actual.is_empty() {
                "unspecified"
            } else {
                actual
            }
        ));
    }
    if let Some(ref req_quest) = gate.requires_quest {
        let met = completed_quests.iter().any(|q| q == req_quest);
        out.push_str(&format!(
            "*   [{}] Completed quest: `{}`\n",
            if met { "x" } else { " " },
            req_quest
        ));
    }
    if let Some(ref req_faction) = gate.requires_faction
        && let Some((fac_id, req_str)) = req_faction.split_once(':')
        && let Ok(req_val) = req_str.parse::<i32>()
    {
        let current_val = faction_standings.get(fac_id).copied().unwrap_or(0);
        let met = current_val >= req_val;
        out.push_str(&format!(
            "*   [{}] Standing with faction `{}` >= {} (Current: {})\n",
            if met { "x" } else { " " },
            fac_id,
            req_val,
            current_val
        ));
    }

    match gate_result {
        Ok(()) => {
            out.push_str("\n*   **Final Status**: **ELIGIBLE TO ADOPT**\n");
        }
        Err(reason) => {
            out.push_str("\n*   **Final Status**: **NOT ELIGIBLE**\n");
            out.push_str(&format!("*   **Reason**: {reason}\n"));
        }
    }

    Ok(out)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MockMember {
    pub class_id: String,
    pub has_shield: bool,
    pub is_front_row: bool,
}

pub fn simulate_group_formation(formation: &str, members: &[MockMember]) -> Result<String, String> {
    if members.is_empty() {
        return Err("Group must have at least 1 member".to_string());
    }
    if members.len() > MAX_SIM_GROUP_MEMBERS {
        return Err(format!(
            "Group cannot exceed {MAX_SIM_GROUP_MEMBERS} members"
        ));
    }

    let fmt = match formation.trim().to_lowercase().as_str() {
        "default" => Formation::Default,
        "line" => Formation::Line,
        "scattered" => Formation::Scattered,
        "column" => Formation::Column,
        "wedge" => Formation::Wedge,
        "shield wall" | "shield_wall" | "shieldwall" => Formation::ShieldWall,
        _ => return Err(format!("Unknown formation '{formation}'")),
    };

    let mut world = World::new();
    let room = world.spawn(());
    let now = std::time::Instant::now();
    let mut member_entities = Vec::with_capacity(members.len());
    let mut group_members = Vec::with_capacity(members.len());

    for (idx, m) in members.iter().enumerate() {
        let mut eq = Equipment::new();
        if m.has_shield {
            let shield = world.spawn((
                Item::new("sim_shield"),
                Name::new("Shield"),
                Armor { base: 2, bonus: 0 },
            ));
            eq.equip(EquipmentSlot::Shield, shield);
        }
        let ent = world.spawn((
            Position::new(room),
            Class(m.class_id.clone()),
            eq,
            Vec::<ActiveEffect>::new(),
        ));
        member_entities.push(ent);
        group_members.push(GroupMemberInfo {
            entity: Some(ent),
            db_id: (idx + 1) as i64,
            name: format!("Member{}", idx + 1),
            joined_at: now,
            disconnected_at: None,
        });
    }

    let leader = member_entities[0];
    world.spawn((Group {
        leader,
        members: group_members,
        loot_mode: LootMode::FreeForAll,
        formation: fmt,
    },));

    run_formation_effects(&mut world);

    let mut out = format!("### Group Formation Simulation: `{}`\n\n", formation);
    out.push_str(&format!("*   **Party Size**: {}\n", members.len()));

    let mut any_effects = false;
    let member_effects: Vec<Vec<ActiveEffect>> = member_entities
        .iter()
        .map(|&ent| {
            let effs = world
                .query_one::<&Vec<ActiveEffect>>(ent)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();
            if !effs.is_empty() {
                any_effects = true;
            }
            effs
        })
        .collect();

    if fmt != Formation::Default && !any_effects {
        out.push_str(
            "*   **Status**: **INVALID FORMATION** (Party size or shield requirements not met by core rules)\n",
        );
        return Ok(out);
    }

    out.push_str("| Member # | Class | Role | Shield? | Modifiers Applied |\n");
    out.push_str("|---|---|---|---|---|\n");

    for (idx, (m, effs)) in members.iter().zip(member_effects.iter()).enumerate() {
        let role = if idx == 0 { "Leader" } else { "Member" };
        let shield_str = if m.has_shield { "Yes" } else { "No" };
        let modifiers = if effs.is_empty() {
            "None".to_string()
        } else {
            effs.iter()
                .map(|e| match (&e.stat, e.amount) {
                    (Some(s), Some(a)) => format!("{a:+} {s}"),
                    (Some(s), None) => s.clone(),
                    _ => e.source.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        out.push_str(&format!(
            "| #{} | {} | {} | {} | {} |\n",
            idx + 1,
            m.class_id,
            role,
            shield_str,
            modifiers
        ));
    }

    out.push_str("\n*   **Status**: **ACTIVE & VALID**\n");
    Ok(out)
}

pub fn simulate_death_penalty(
    current_level: u8,
    current_xp: u64,
    allow_revive_room: bool,
) -> Result<String, String> {
    if !(1..=100).contains(&current_level) {
        return Err("Level must be between 1 and 100".to_string());
    }

    let mut world = World::new();
    let room = world.spawn((Room::new("Sim Room", ""),));
    if allow_revive_room {
        let _ = world.insert(room, (RoomAllowRevive,));
    }

    let victim = world.spawn((
        Name::new("Player"),
        Player {
            account_id: 1,
            prompt: None,
            screen_width: 80,
            no_resurrect: false,
            no_follow: false,
            no_portal: false,
        },
        Level(current_level),
        crate::Experience(current_xp),
        Health::new(100),
        Position::new(room),
        PlayerState::Resting(RestState::Standing),
        Inventory::default(),
        Equipment::new(),
    ));

    let corpse_ent = handle_death(&mut world, victim);

    let actual_xp = world
        .query_one::<&crate::Experience>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|x| x.0))
        .unwrap_or(current_xp);
    let actual_penalty = current_xp.saturating_sub(actual_xp);
    let post_hp = world
        .query_one::<&Health>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|h| h.current))
        .unwrap_or(1);
    let post_state = world
        .query_one::<&PlayerState>(victim)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(PlayerState::Dead);
    let decay_secs = corpse_ent
        .and_then(|c| {
            world
                .query_one::<&Corpse>(c)
                .ok()
                .and_then(|mut q| q.get().map(|c| c.decay_secs))
        })
        .unwrap_or(1800);

    let min_level = if current_level > 5 {
        current_level - 5
    } else {
        1
    };
    let min_xp_floor = (min_level as u64).pow(3) * 100;

    let mut out = format!(
        "### Player Death & Ghost Simulation: Level {}\n\n",
        current_level
    );
    out.push_str("#### Experience Penalty:\n");
    out.push_str(&format!("*   **Current Experience**: {} XP\n", current_xp));
    out.push_str(&format!(
        "*   **De-level Protection Floor (Level {} Floor)**: {} XP\n",
        min_level, min_xp_floor
    ));
    out.push_str(&format!(
        "*   **Actual Penalty Applied**: -{} XP\n",
        actual_penalty
    ));
    out.push_str(&format!(
        "*   **Post-Death Experience**: {} XP\n\n",
        actual_xp
    ));

    out.push_str("#### State & Resurrect Changes:\n");
    out.push_str(&format!("*   **Health Restored**: `{}` HP\n", post_hp));
    out.push_str(&format!("*   **Post-Death State**: `{:?}`\n", post_state));
    out.push_str(&format!(
        "*   **Corpse Decay Duration**: {} minutes ({} seconds)\n",
        decay_secs / 60,
        decay_secs
    ));
    out.push_str(&format!(
        "*   **Revive Room allowed**: {}\n",
        if allow_revive_room {
            "Yes (Naked revive allowed without corpse)"
        } else {
            "No (Must walk back to corpse to reclaim)"
        }
    ));

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{DeityTemplate, PrayerEffect, *};
    use crate::{EffectTemplate, ResourceCost, SkillDef, SkillType, Targeting};

    #[test]
    fn test_simulate_loot() {
        let mut registry = TemplateRegistry::new();
        let mob = MobTemplate {
            id: "goblin".to_string(),
            name: "Goblin".to_string(),
            description: "A small goblin".to_string(),
            short_desc: "a small goblin".to_string(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 12,
                max: 12,
            },
            armor: 5,
            damage: None,
            damage_type: None,
            unarmed_attack: None,
            race: None,
            size: "medium".to_string(),
            equipment: vec![],
            xp_value: 10,
            loot: LootTable {
                entries: vec![LootEntry {
                    item: "copper_coin".to_string(),
                    treasure_class: None,
                    count: Some(CountRange { min: 1, max: 5 }),
                    chance: 100,
                }],
            },
            ai_mode: "wander".to_string(),
            patrol_route: vec![],
            wander_rooms: vec![],
            wander_area: false,
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: vec![],
            factions: vec![],
            aggro_factions: vec![],
            faction_aggro_threshold: None,
            kill_impacts_faction: false,
            kill_faction_propagate: true,
            kill_faction_impacts: vec![],
            trainer_types: vec![],
            languages: vec![],
            skills: vec![],
            shop: None,
            friendly: false,
            banker: false,
            scripts: vec![],
            params: HashMap::new(),
        };
        registry.mobs.insert("goblin".to_string(), mob);

        let res = simulate_loot(&registry, "goblin", 10, false).unwrap();
        assert!(res.contains("Loot Simulation Results for `goblin`"));
        assert!(res.contains("Iterations (Corpses)"));

        let res_det = simulate_loot(&registry, "goblin", 10, true).unwrap();
        assert!(res_det.contains("Detailed Loot Simulation for `goblin`"));
    }

    #[test]
    fn test_simulate_combat() {
        let registry = TemplateRegistry::new();
        let res = simulate_combat(
            &registry,
            &SimulateCombatParams {
                attacker_template: None,
                attacker_weapon: None,
                attacker_level: Some(5),
                defender_template: None,
                defender_level: Some(5),
                defender_ac_override: Some(10),
                rounds: 5,
            },
        )
        .unwrap();
        assert!(res.contains("Combat Simulation Summary"));
        assert!(res.contains("Rounds Simulated"));
    }

    #[test]
    fn test_simulate_progression() {
        let mut registry = TemplateRegistry::new();
        let race = RaceTemplate {
            id: "human".to_string(),
            name: "Human".to_string(),
            description: "A versatile human".to_string(),
            attributes: RaceAttributes::default(),
            allowed_classes: vec![],
            allowed_alignments: vec![],
            racial_abilities: vec![],
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
            params: HashMap::new(),
        };
        let class = ClassTemplate {
            id: "warrior".to_string(),
            name: "Warrior".to_string(),
            description: "A battle-hardened warrior".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods::default(),
            bab: "good".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
        };
        registry.races.insert("human".to_string(), race);
        registry.classes.insert("warrior".to_string(), class);

        let res = simulate_progression(&registry, "human", "warrior", 1, 5).unwrap();
        assert!(res.contains("Progression Simulation for `Human Warrior`"));
    }

    #[test]
    fn test_simulate_character_creation() {
        let mut registry = TemplateRegistry::new();
        let race = RaceTemplate {
            id: "human".to_string(),
            name: "Human".to_string(),
            description: "A versatile human".to_string(),
            attributes: RaceAttributes {
                strength: 10,
                dexterity: 10,
                intelligence: 10,
                wisdom: 10,
                constitution: 10,
                charisma: 10,
            },
            allowed_classes: vec![],
            allowed_alignments: vec![],
            racial_abilities: vec!["human_versatility".to_string()],
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
            params: HashMap::new(),
        };
        let class = ClassTemplate {
            id: "warrior".to_string(),
            name: "Warrior".to_string(),
            description: "A battle-hardened warrior".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods {
                strength: 2,
                dexterity: 0,
                intelligence: 0,
                wisdom: 0,
                constitution: 1,
                charisma: 0,
            },
            bab: "good".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec!["swordplay".to_string()],
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount {
                copper: 100,
                silver: 10,
                gold: 5,
                platinum: 1,
            },
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
        };
        registry.races.insert("human".to_string(), race);
        registry.classes.insert("warrior".to_string(), class);

        // Test with Standard Array: [15, 14, 13, 12, 10, 8]
        let res = simulate_character_creation(
            &registry,
            &SimulateCharacterCreationParams {
                race_id: "human".into(),
                class_id: "warrior".into(),
                strength: 15,
                dexterity: 14,
                intelligence: 13,
                wisdom: 12,
                constitution: 10,
                charisma: 8,
                selected_skills: Some(vec!["shield_bash".to_string()]),
                selected_groups: None,
                customize: None,
            },
        )
        .unwrap();

        assert!(res.contains("Character Creation Simulation: Race = `human`, Class = `warrior`"));
        assert!(res.contains("Final Attributes:"));
        assert!(res.contains("Str: 17")); // (10 - 10) (race) + 2 (class) + 15 (chosen) = 17
        assert!(res.contains("Con: 11")); // (10 - 10) (race) + 1 (class) + 10 (chosen) = 11
        assert!(res.contains("Hit Points (HP)**: 10")); // 10 (hit die) + (11-10)/2 = 10
        assert!(res.contains("swordplay"));
        assert!(res.contains("human_versatility"));
        assert!(res.contains("shield_bash"));
        assert!(res.contains("Platinum: 1"));

        // Test with invalid stats (should fail)
        let fail_res = simulate_character_creation(
            &registry,
            &SimulateCharacterCreationParams {
                race_id: "human".into(),
                class_id: "warrior".into(),
                strength: 18,
                dexterity: 18,
                intelligence: 18,
                wisdom: 18,
                constitution: 18,
                charisma: 18,
                selected_skills: None,
                selected_groups: None,
                customize: None,
            },
        );
        assert!(fail_res.is_err());
    }

    #[test]
    fn test_simulate_gear_loadout() {
        let mut registry = TemplateRegistry::new();
        let race = RaceTemplate {
            id: "human".to_string(),
            name: "Human".to_string(),
            description: "A versatile human".to_string(),
            attributes: RaceAttributes::default(),
            allowed_classes: vec![],
            allowed_alignments: vec![],
            racial_abilities: vec![],
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
            params: HashMap::new(),
        };
        let class = ClassTemplate {
            id: "warrior".to_string(),
            name: "Warrior".to_string(),
            description: "A battle-hardened warrior".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods::default(),
            bab: "good".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
        };
        let item = ItemTemplate {
            id: "sword".to_string(),
            name: "Iron Sword".to_string(),
            description: "A standard sword".to_string(),
            item_type: "weapon".to_string(),
            subtype: "sword".to_string(),
            quality: "common".to_string(),
            level_requirement: 1,
            weight: 3.0,
            value: 10,
            flags: vec![],
            allowed_classes: vec![],
            allowed_races: vec![],
            allowed_alignments: vec![],
            requires_skill: None,
            weapon: Some(WeaponDef {
                damage: DiceString("1d6".to_string()),
                damage_type: "slash".to_string(),
                speed: 1.5,
                range: "melee".to_string(),
                hands: "OneHand".to_string(),
            }),
            equipment: None,
            set: None,
            triggers: vec![],
            params: HashMap::new(),
            ..Default::default()
        };
        registry.races.insert("human".to_string(), race);
        registry.classes.insert("warrior".to_string(), class);
        registry.items.insert("sword".to_string(), item);

        let res = simulate_gear_loadout(&registry, "human", "warrior", 5, &["sword".to_string()])
            .unwrap();
        assert!(res.contains("Gear Loadout Simulation for `Human Warrior`"));
        assert!(res.contains("Iron Sword"));
    }

    #[test]
    fn test_simulate_ai_wander() {
        let mut registry = TemplateRegistry::new();
        let mob = MobTemplate {
            id: "goblin".to_string(),
            name: "Goblin".to_string(),
            description: "A goblin".to_string(),
            short_desc: "".to_string(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 12,
                max: 12,
            },
            armor: 5,
            damage: None,
            damage_type: None,
            unarmed_attack: None,
            race: None,
            size: "medium".to_string(),
            equipment: vec![],
            xp_value: 10,
            loot: LootTable::default(),
            ai_mode: "wander".to_string(),
            patrol_route: vec![],
            wander_rooms: vec![],
            wander_area: false,
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: vec![],
            factions: vec![],
            aggro_factions: vec![],
            faction_aggro_threshold: None,
            kill_impacts_faction: false,
            kill_faction_propagate: true,
            kill_faction_impacts: vec![],
            trainer_types: vec![],
            languages: vec![],
            skills: vec![],
            shop: None,
            friendly: false,
            banker: false,
            scripts: vec![],
            params: HashMap::new(),
        };
        registry.mobs.insert("goblin".to_string(), mob);

        let mut area = AreaTemplate {
            id: "forest".to_string(),
            name: "The Forest".to_string(),
            description: "".to_string(),
            level_range: None,
            flags: vec![],
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![],
            rooms: HashMap::new(),
        };

        let r1 = RoomTemplate {
            id: "room1".to_string(),
            area: "forest".to_string(),
            name: "Room 1".to_string(),
            description: "".to_string(),
            exits: HashMap::from([(
                "east".to_string(),
                ExitTemplate::Simple("forest:room2".to_string()),
            )]),
            portals: vec![],
            flags: vec![],
            content: RoomContent::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: vec![],
            additional_weather: HashMap::new(),
            z: None,
            sector: None,
            script: None,
            params: HashMap::new(),
        };

        let r2 = RoomTemplate {
            id: "room2".to_string(),
            area: "forest".to_string(),
            name: "Room 2".to_string(),
            description: "".to_string(),
            exits: HashMap::from([(
                "west".to_string(),
                ExitTemplate::Simple("forest:room1".to_string()),
            )]),
            portals: vec![],
            flags: vec![],
            content: RoomContent::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: vec![],
            additional_weather: HashMap::new(),
            z: None,
            sector: None,
            script: None,
            params: HashMap::new(),
        };

        area.rooms.insert("room1".to_string(), r1);
        area.rooms.insert("room2".to_string(), r2);
        registry.areas.insert("forest".to_string(), area);

        let res = simulate_ai_wander(&registry, "goblin", "forest:room1", 5).unwrap();
        assert!(res.contains("AI Wander Simulation for `goblin`"));
        assert!(res.contains("Room Visit Frequencies"));
    }

    #[test]
    fn test_simulate_shop_transaction() {
        let mut registry = TemplateRegistry::new();
        let shop = ShopTemplate {
            id: "shop".to_string(),
            name: "General Store".to_string(),
            buy_rate: 0.5,
            sell_rate: 1.2,
            restock_secs: 300,
            inventory: vec![],
            buy_types: vec![],
            price_mods: HashMap::new(),
            params: HashMap::new(),
        };
        let item = ItemTemplate {
            id: "sword".to_string(),
            name: "Iron Sword".to_string(),
            description: "A standard sword".to_string(),
            item_type: "weapon".to_string(),
            subtype: "sword".to_string(),
            quality: "common".to_string(),
            level_requirement: 1,
            weight: 3.0,
            value: 100,
            flags: vec![],
            allowed_classes: vec![],
            allowed_races: vec![],
            allowed_alignments: vec![],
            requires_skill: None,
            set: None,
            triggers: vec![],
            params: HashMap::new(),
            ..Default::default()
        };
        registry.shops.insert("shop".to_string(), shop);
        registry.items.insert("sword".to_string(), item);

        let res = simulate_shop_transaction(&registry, "shop", "sword").unwrap();
        assert!(res.contains("Shop Pricing Simulation: Item `Iron Sword` at `General Store`"));
        assert!(res.contains("Reputation Level"));
    }

    #[test]
    fn test_validate_content_dag() {
        let mut registry = TemplateRegistry::new();
        let mut s1 = SkillDef::new("skill1", "Skill 1", "", SkillType::Magic);
        s1.requires_skill = Some("skill2".to_string());
        let mut s2 = SkillDef::new("skill2", "Skill 2", "", SkillType::Magic);
        s2.requires_skill = Some("skill1".to_string());

        let mut s3 = SkillDef::new("skill3", "Skill 3", "", SkillType::Magic);
        s3.requires_skill = Some("skill4".to_string());
        let mut s4 = SkillDef::new("skill4", "Skill 4", "", SkillType::Magic);
        s4.requires_skill = Some("skill3".to_string());

        let mut s5 = SkillDef::new("skill5", "Skill 5", "", SkillType::Magic);
        s5.requires_skill = Some("missing_skill".to_string());

        registry.skills.insert("skill1".to_string(), s1);
        registry.skills.insert("skill2".to_string(), s2);
        registry.skills.insert("skill3".to_string(), s3);
        registry.skills.insert("skill4".to_string(), s4);
        registry.skills.insert("skill5".to_string(), s5);

        let res = validate_content_dag(&registry).unwrap();
        assert!(res.contains("Circular dependency loops detected"));
        assert!(res.contains("skill1 ➔ skill2 ➔ skill1"));
        assert!(res.contains("skill3 ➔ skill4 ➔ skill3"));
        assert!(res.contains("non-existent skill `missing_skill`"));
    }

    #[test]
    fn test_simulate_crafting() {
        let mut registry = TemplateRegistry::new();
        let recipe = RecipeDef {
            id: "potion".to_string(),
            name: "Healing Potion".to_string(),
            description: "Restores health".to_string(),
            station: Some("alchemy_lab".to_string()),
            skill_requirement: Some(RecipeSkillReq {
                id: "alchemy".to_string(),
                rank: 5,
            }),
            difficulty: 5,
            materials: vec![],
            result: RecipeResult {
                template_id: "red_potion".to_string(),
                quantity: 1,
            },
            success_chance: 80,
            quality_scaling: false,
            script: None,
        };
        let item = ItemTemplate {
            id: "red_potion".to_string(),
            name: "Red Potion".to_string(),
            description: "Restores 50 HP".to_string(),
            item_type: "usable".to_string(),
            subtype: "potion".to_string(),
            quality: "common".to_string(),
            level_requirement: 1,
            weight: 0.5,
            value: 10,
            flags: vec![],
            allowed_classes: vec![],
            allowed_races: vec![],
            allowed_alignments: vec![],
            requires_skill: None,
            weapon: None,
            equipment: None,
            set: None,
            triggers: vec![],
            params: HashMap::new(),
            ..Default::default()
        };
        registry.recipes.insert("potion".to_string(), recipe);
        registry.items.insert("red_potion".to_string(), item);

        let res_no_station = simulate_crafting(&registry, "potion", 1, 10, 10, 5, false).unwrap();
        assert!(
            res_no_station.contains("requires a alchemy_lab to craft"),
            "got: {res_no_station}"
        );

        let res_low_skill = simulate_crafting(&registry, "potion", 1, 10, 10, 2, true).unwrap();
        assert!(
            res_low_skill.contains("need rank 5 in 'alchemy'"),
            "got: {res_low_skill}"
        );

        let res_success = simulate_crafting(&registry, "potion", 1, 10, 10, 6, true).unwrap();
        assert!(res_success.contains("Crafting Simulation: Recipe = `Healing Potion`"));
    }

    #[test]
    fn test_simulate_skill_use() {
        let mut registry = TemplateRegistry::new();
        let mut skill = SkillDef::new("heal", "Lesser Heal", "Heals target", SkillType::Magic);
        skill.max_rank = 5;
        skill.level_requirement = 1;
        skill.cooldown_secs = 5;
        skill.targeting = Targeting::Single { range: 10 };
        skill.cost = ResourceCost::Mana(10);
        skill.effect = Some(EffectTemplate::Heal {
            dice: "1d8+2".to_string(),
        });
        registry.skills.insert("heal".to_string(), skill);

        let res = simulate_skill_use(
            &registry,
            &SimulateSkillUseParams {
                skill_id: "heal".into(),
                actor_name: None,
                actor_level: Some(1),
                actor_class: None,
                actor_race: None,
                strength: Some(10),
                dexterity: Some(10),
                intelligence: Some(10),
                wisdom: Some(10),
                constitution: Some(10),
                charisma: Some(10),
                skill_rank: Some(1),
                target_level: Some(1),
            },
        )
        .unwrap();

        assert!(res.contains("Skill/Spell Use Simulation: Skill = `Lesser Heal`"));
        assert!(res.contains("Validation Check**: PASSED"));
        assert!(res.contains("Resource Cost"));
    }

    #[test]
    fn test_simulate_prayer() {
        let mut registry = TemplateRegistry::new();
        let race = RaceTemplate {
            id: "human".to_string(),
            name: "Human".to_string(),
            description: "".to_string(),
            attributes: RaceAttributes::default(),
            allowed_classes: vec![],
            allowed_alignments: vec![],
            racial_abilities: vec![],
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
            params: HashMap::new(),
        };
        let class = ClassTemplate {
            id: "cleric".to_string(),
            name: "Cleric".to_string(),
            description: "".to_string(),
            hit_die: 8,
            attribute_mods: ClassAttributeMods::default(),
            bab: "medium".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "good".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            params: HashMap::new(),
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            prestige: false,
            prestige_gate: None,
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
        };
        let deity = DeityTemplate {
            id: "sol".to_string(),
            name: "Sol".to_string(),
            description: "".to_string(),
            alignment: None,
            symbol: "".to_string(),
            favored_weapon: None,
            tenets: vec![],
            domains: vec![],
            allowed_alignments: vec!["lawful good".to_string()],
            allowed_classes: vec![],
            allowed_races: vec![],
            prayer_effect: Some(PrayerEffect {
                buff_id: "sol_blessing".to_string(),
                description: "Warm light".to_string(),
                duration_secs: 60,
                cooldown_secs: 300,
                restore_hp_percent: 0.25,
                restore_stamina_percent: 0.50,
                ..Default::default()
            }),
            params: HashMap::new(),
        };
        registry.races.insert("human".to_string(), race);
        registry.classes.insert("cleric".to_string(), class);
        registry.deities.insert("sol".to_string(), deity);

        let res = simulate_prayer(
            &registry,
            "sol",
            "human",
            "cleric",
            "lawful good",
            Some(5),
            14,
        )
        .unwrap();
        assert!(res.contains("Deity Adoption & Prayer Simulation: Deity = `Sol`"));
        assert!(res.contains("Overall Eligibility**: **ELIGIBLE**"));
        assert!(res.contains("Buff / Effect ID**: `sol_blessing`"));

        let res_fail = simulate_prayer(
            &registry,
            "sol",
            "human",
            "cleric",
            "chaotic evil",
            Some(5),
            14,
        )
        .unwrap();
        assert!(res_fail.contains("Overall Eligibility**: **INELIGIBLE**"));
    }

    #[test]
    fn test_simulate_prestige_eligibility() {
        let mut registry = TemplateRegistry::new();
        let class = ClassTemplate {
            id: "paladin".to_string(),
            name: "Paladin".to_string(),
            description: "".to_string(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods::default(),
            bab: "full".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            params: HashMap::from([
                ("prestige".to_string(), "true".to_string()),
                ("requires_class".to_string(), "warrior:5".to_string()),
                ("requires_skills".to_string(), "swordplay:5".to_string()),
            ]),
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            prestige: true,
            prestige_gate: Some(crate::templates::PrestigeGate {
                requires_class: std::collections::HashMap::from([("warrior".to_string(), 5)]),
                requires_skills: std::collections::HashMap::from([("swordplay".to_string(), 5)]),
                ..Default::default()
            }),
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
            creation_points: 40,
            hp_gain_min: None,
            hp_gain_max: None,
            mana_gain_min: None,
            mana_gain_max: None,
            stamina_gain_min: None,
            stamina_gain_max: None,
            starting_hp: None,
            starting_mana: None,
            starting_stamina: None,
        };
        registry.classes.insert("paladin".to_string(), class);

        let mut base_classes = HashMap::new();
        base_classes.insert("warrior".to_string(), 5);

        let mut skill_ranks = HashMap::new();
        skill_ranks.insert("swordplay".to_string(), 5);

        let res = simulate_prestige_eligibility(
            &registry,
            "paladin",
            &base_classes,
            &skill_ranks,
            &[],
            &HashMap::new(),
            None,
            None,
        )
        .unwrap();

        assert!(res.contains("Prestige Class Eligibility: `Paladin`"));
        assert!(res.contains("Final Status**: **ELIGIBLE TO ADOPT**"));

        let res_fail = simulate_prestige_eligibility(
            &registry,
            "paladin",
            &HashMap::from([("warrior".to_string(), 2)]),
            &skill_ranks,
            &[],
            &HashMap::new(),
            None,
            None,
        )
        .unwrap();
        assert!(res_fail.contains("Final Status**: **NOT ELIGIBLE**"));
    }

    #[test]
    fn test_simulate_group_formation() {
        let members = vec![
            MockMember {
                class_id: "warrior".to_string(),
                has_shield: true,
                is_front_row: true,
            },
            MockMember {
                class_id: "cleric".to_string(),
                has_shield: true,
                is_front_row: false,
            },
        ];

        let res = simulate_group_formation("shield wall", &members).unwrap();
        assert!(res.contains("Group Formation Simulation: `shield wall`"));
        assert!(res.contains("Status**: **ACTIVE & VALID**"));
        assert!(res.contains("+2 ac"));

        let res_scattered = simulate_group_formation("scattered", &members).unwrap();
        assert!(res_scattered.contains("-2 ac"));
        assert!(res_scattered.contains("+2 dodge"));
        assert!(!res_scattered.contains("10%"));
    }

    #[test]
    fn test_simulate_death_penalty() {
        let res = simulate_death_penalty(10, 20000, true).unwrap();
        assert!(res.contains("Player Death & Ghost Simulation: Level 10"));
        assert!(res.contains("Actual Penalty Applied**: -2000 XP"));

        // High-XP cap check: in default build_scaled mode (1000 XP/lvl), level 10 -> floor L5,
        // max_loss = (9 - 4) * 1000 = 5000. With 1_000_000 XP, 10% = 100_000, capped at 5_000.
        let res_high = simulate_death_penalty(10, 1_000_000, false).unwrap();
        assert!(
            res_high.contains("Actual Penalty Applied**: -5000 XP"),
            "got: {res_high}"
        );
    }

    #[test]
    fn test_simulator_loop_caps() {
        let mut registry = TemplateRegistry::new();
        let mob = MobTemplate {
            id: "goblin".to_string(),
            name: "Goblin".to_string(),
            description: String::new(),
            short_desc: String::new(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 10,
                max: 10,
            },
            armor: 0,
            damage: None,
            damage_type: None,
            unarmed_attack: None,
            race: None,
            size: "medium".to_string(),
            equipment: vec![],
            xp_value: 0,
            loot: LootTable::default(),
            ai_mode: "wander".to_string(),
            patrol_route: vec![],
            wander_rooms: vec![],
            wander_area: false,
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: vec![],
            factions: vec![],
            aggro_factions: vec![],
            faction_aggro_threshold: None,
            kill_impacts_faction: false,
            kill_faction_propagate: true,
            kill_faction_impacts: vec![],
            trainer_types: vec![],
            languages: vec![],
            skills: vec![],
            shop: None,
            friendly: false,
            banker: false,
            scripts: vec![],
            params: HashMap::new(),
        };
        registry.mobs.insert("goblin".to_string(), mob);

        assert!(simulate_loot(&registry, "goblin", MAX_SIM_ITERATIONS + 1, false).is_err());
        assert!(
            simulate_loot(&registry, "goblin", MAX_DETAILED_LOOT_ITERATIONS + 1, true).is_err()
        );
        assert!(
            simulate_combat(
                &registry,
                &SimulateCombatParams {
                    attacker_template: None,
                    attacker_weapon: None,
                    attacker_level: None,
                    defender_template: None,
                    defender_level: None,
                    defender_ac_override: None,
                    rounds: MAX_SIM_ROUNDS + 1,
                }
            )
            .is_err()
        );
        assert!(simulate_ai_wander(&registry, "goblin", "a:b", MAX_SIM_TICKS + 1).is_err());
        let too_many_items = vec!["sword".to_string(); MAX_SIM_EQUIPPED_ITEMS + 1];
        assert!(simulate_gear_loadout(&registry, "human", "warrior", 1, &too_many_items).is_err());
        let too_many_members: Vec<MockMember> = (0..=MAX_SIM_GROUP_MEMBERS)
            .map(|_| MockMember {
                class_id: "warrior".to_string(),
                has_shield: false,
                is_front_row: true,
            })
            .collect();
        assert!(simulate_group_formation("Line", &too_many_members).is_err());
    }

    #[test]
    fn test_simulate_rom_skill_groups_creation_and_progression() {
        use crate::templates::{SkillGroupDef, SkillGroupEntry, SkillGroupKind};
        let mut reg = TemplateRegistry::new();

        let mut magic_missile = crate::SkillDef::new(
            "magic_missile",
            "Magic Missile",
            "Bolt.",
            crate::SkillType::Magic,
        );
        magic_missile.is_spell = true;
        reg.skills.insert("magic_missile".into(), magic_missile);

        let mut fireball =
            crate::SkillDef::new("fireball", "Fireball", "Boom.", crate::SkillType::Magic);
        fireball.is_spell = true;
        reg.skills.insert("fireball".into(), fireball);

        let mut basics = SkillGroupDef::new("basics", "Basics", SkillGroupKind::SkillGroup);
        basics.entries.push(SkillGroupEntry {
            skill_id: "recall".into(),
            level: 1,
            class_levels: HashMap::new(),
            starting_rank: 50,
        });
        reg.skill_groups.insert("basics".into(), basics);

        let mut combat = SkillGroupDef::new("combat", "Combat", SkillGroupKind::SpellSchool);
        combat.class_costs.insert("mage".into(), 4);
        combat.entries.push(SkillGroupEntry {
            skill_id: "magic_missile".into(),
            level: 1,
            class_levels: HashMap::new(),
            starting_rank: 1,
        });
        combat.entries.push(SkillGroupEntry {
            skill_id: "fireball".into(),
            level: 22,
            class_levels: HashMap::new(),
            starting_rank: 1,
        });
        reg.skill_groups.insert("combat".into(), combat);

        let mut expensive =
            SkillGroupDef::new("expensive", "Expensive", SkillGroupKind::SpellSchool);
        expensive.class_costs.insert("mage".into(), 50);
        reg.skill_groups.insert("expensive".into(), expensive);

        reg.races.insert(
            "human".into(),
            RaceTemplate {
                id: "human".into(),
                name: "Human".into(),
                description: "".into(),
                attributes: RaceAttributes::default(),
                allowed_classes: vec![],
                allowed_alignments: vec![],
                racial_abilities: vec![],
                allowed_genders: HashMap::new(),
                appearance_bounds: AppearanceBounds::default(),
                age_min: None,
                age_default: 20,
                age_max: 100,
                xp_multiplier: 1.0,
                unarmed_attack: None,
                params: HashMap::new(),
            },
        );
        reg.classes.insert(
            "mage".into(),
            ClassTemplate {
                id: "mage".into(),
                name: "Mage".into(),
                description: "".into(),
                prestige: false,
                prestige_gate: None,
                hit_die: 6,
                attribute_mods: ClassAttributeMods::default(),
                bab: "poor".into(),
                fort_save: "poor".into(),
                ref_save: "poor".into(),
                will_save: "good".into(),
                allowed_races: vec![],
                allowed_alignments: vec![],
                auto_skills: vec![],
                params: HashMap::new(),
                skill_pool: vec![],
                starting_skill_slots: 0,
                starting_items: vec![],
                starting_gold: WalletAmount::default(),
                deity_policy: DeityPolicy::Any,
                base_groups: vec!["basics".into()],
                default_groups: vec!["combat".into()],
                allowed_groups: vec!["combat".into(), "expensive".into()],
                default_skills: vec![],
                creation_points: 40,
                hp_gain_min: None,
                hp_gain_max: None,
                mana_gain_min: None,
                mana_gain_max: None,
                stamina_gain_min: None,
                stamina_gain_max: None,
                starting_hp: None,
                starting_mana: None,
                starting_stamina: None,
            },
        );

        let default_res = simulate_character_creation(
            &reg,
            &SimulateCharacterCreationParams {
                race_id: "human".into(),
                class_id: "mage".into(),
                strength: 13,
                dexterity: 10,
                intelligence: 15,
                wisdom: 14,
                constitution: 12,
                charisma: 8,
                selected_skills: None,
                selected_groups: None,
                customize: Some(false),
            },
        )
        .unwrap();
        assert!(default_res.contains("Skill Groups (CP: 4/40)"));
        assert!(default_res.contains("`recall` (50%)"));
        assert!(default_res.contains("`magic_missile` (1%)"));
        assert!(!default_res.contains("`fireball`"));

        let overflow = simulate_character_creation(
            &reg,
            &SimulateCharacterCreationParams {
                race_id: "human".into(),
                class_id: "mage".into(),
                strength: 13,
                dexterity: 10,
                intelligence: 15,
                wisdom: 14,
                constitution: 12,
                charisma: 8,
                selected_skills: None,
                selected_groups: Some(vec!["expensive".into()]),
                customize: Some(true),
            },
        );
        assert!(overflow.is_err());

        let prog = simulate_progression(&reg, "human", "mage", 1, 25).unwrap();
        assert!(prog.contains("Skill & Spell Unlock Schedule"));
        assert!(prog.contains("| 22 | Spell | Fireball |"));
    }
}
