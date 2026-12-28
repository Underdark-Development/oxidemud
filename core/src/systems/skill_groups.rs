use std::collections::{BTreeMap, HashMap, HashSet};

use crate::templates::TemplateRegistry;
use crate::{Attributes, Dirty, Entity, LearnedGroups, LearnedSkills, SkillDef, World};

/// Compute the initial skill map for a character from ROM `base_groups`,
/// chosen `groups`, and standalone picks up to `level`.
///
/// Entries from `base_groups` and `groups` whose unlock level for `class_id`
/// is `<= level` are granted at `max(existing_rank, entry.starting_rank.max(1))`.
/// Standalone picks whose class unlock level is `<= level` are granted at `1`
/// (unless already higher from a group entry).
pub fn initial_skills_for_groups(
    registry: &TemplateRegistry,
    class_id: &str,
    base_groups: &[String],
    chosen_groups: &[String],
    standalone_skills: &[String],
    level: u8,
) -> HashMap<String, u16> {
    let mut skills: HashMap<String, u16> = HashMap::new();

    for group_id in base_groups.iter().chain(chosen_groups.iter()) {
        if let Some(group) = registry.skill_groups.get(group_id) {
            for entry in &group.entries {
                if entry.unlock_level_for_class(class_id) <= level {
                    let start_rank = entry.starting_rank.max(1);
                    let cur = skills.entry(entry.skill_id.clone()).or_insert(0);
                    if start_rank > *cur {
                        *cur = start_rank;
                    }
                }
            }
        }
    }

    for skill_id in standalone_skills {
        if let Some(skill) = registry.get_skill(skill_id) {
            if skill.unlock_level_for_class(class_id) <= level {
                skills.entry(skill_id.clone()).or_insert(1);
            }
        } else {
            skills.entry(skill_id.clone()).or_insert(1);
        }
    }

    // Always seed built-in `recall` at the configured starting rank unless a
    // group entry already grants a higher rank.
    let recall_rank = registry.rules.world.recall_starting_rank.max(1);
    let cur = skills.entry("recall".to_string()).or_insert(0);
    if recall_rank > *cur {
        *cur = recall_rank;
    }

    skills
}

/// Scan a character's `LearnedGroups` (plus their class's `base_groups`) and
/// grant any unlearned skill or spell whose class unlock level is `<= new_level`.
///
/// Returns the sorted list of newly unlocked skill IDs.
pub fn unlock_skills_for_level(
    registry: &TemplateRegistry,
    class_id: &str,
    learned_groups: &LearnedGroups,
    learned_skills: &mut LearnedSkills,
    new_level: u8,
) -> Vec<String> {
    let mut newly_unlocked: Vec<String> = Vec::new();
    let mut seen_new: HashSet<String> = HashSet::new();

    let mut group_ids: HashSet<&str> = learned_groups.groups.iter().map(String::as_str).collect();
    if let Some(class) = registry.get_class(class_id) {
        for g in &class.base_groups {
            group_ids.insert(g.as_str());
        }
    }

    for group_id in group_ids {
        if let Some(group) = registry.skill_groups.get(group_id) {
            for entry in &group.entries {
                if entry.unlock_level_for_class(class_id) <= new_level
                    && learned_skills.rank(&entry.skill_id) == 0
                {
                    learned_skills.set_rank(&entry.skill_id, entry.starting_rank.max(1));
                    if seen_new.insert(entry.skill_id.clone()) {
                        newly_unlocked.push(entry.skill_id.clone());
                    }
                }
            }
        }
    }

    for skill_id in &learned_groups.standalone_skills {
        if learned_skills.rank(skill_id) > 0 {
            continue;
        }
        let unlock_lvl = registry
            .get_skill(skill_id)
            .map(|s| s.unlock_level_for_class(class_id))
            .unwrap_or(1);
        if unlock_lvl <= new_level {
            learned_skills.set_rank(skill_id, 1);
            if seen_new.insert(skill_id.clone()) {
                newly_unlocked.push(skill_id.clone());
            }
        }
    }

    newly_unlocked.sort();
    newly_unlocked
}

/// Return all skills (`is_spell == false`) or spells (`is_spell == true`) accessible
/// to a character through `learned_groups` (including class `base_groups`) or already
/// present in `learned_skills`, as `(unlock_level, skill_id, current_rank)` sorted by
/// `(unlock_level, display_name)`.
pub fn accessible_skills_for_character(
    registry: &TemplateRegistry,
    class_id: &str,
    learned_groups: &LearnedGroups,
    learned_skills: &LearnedSkills,
    is_spell: bool,
) -> Vec<(u8, String, u16)> {
    let mut best_level: BTreeMap<String, u8> = BTreeMap::new();

    let mut group_ids: HashSet<&str> = learned_groups.groups.iter().map(String::as_str).collect();
    if let Some(class) = registry.get_class(class_id) {
        for g in &class.base_groups {
            group_ids.insert(g.as_str());
        }
    }

    for group_id in group_ids {
        if let Some(group) = registry.skill_groups.get(group_id) {
            for entry in &group.entries {
                let lvl = entry.unlock_level_for_class(class_id);
                best_level
                    .entry(entry.skill_id.clone())
                    .and_modify(|cur| *cur = (*cur).min(lvl))
                    .or_insert(lvl);
            }
        }
    }

    for skill_id in &learned_groups.standalone_skills {
        let lvl = registry
            .get_skill(skill_id)
            .map(|s| s.unlock_level_for_class(class_id))
            .unwrap_or(1);
        best_level
            .entry(skill_id.clone())
            .and_modify(|cur| *cur = (*cur).min(lvl))
            .or_insert(lvl);
    }

    for skill_id in learned_skills.skills.keys() {
        let lvl = registry
            .get_skill(skill_id)
            .map(|s| s.unlock_level_for_class(class_id))
            .unwrap_or(1);
        best_level.entry(skill_id.clone()).or_insert(lvl);
    }

    let mut result: Vec<(u8, String, u16)> = best_level
        .into_iter()
        .filter_map(|(skill_id, lvl)| {
            let matches_kind = match registry.get_skill(&skill_id) {
                Some(def) => def.is_spell == is_spell,
                None => !is_spell,
            };
            if !matches_kind {
                return None;
            }
            let rank = learned_skills.rank(&skill_id);
            Some((lvl, skill_id, rank))
        })
        .collect();

    result.sort_by(|(lvl_a, id_a, _), (lvl_b, id_b, _)| {
        let name_a = registry
            .skills
            .get(id_a)
            .map(|s| s.name.as_str())
            .unwrap_or(id_a.as_str());
        let name_b = registry
            .skills
            .get(id_b)
            .map(|s| s.name.as_str())
            .unwrap_or(id_b.as_str());
        (lvl_a, name_a).cmp(&(lvl_b, name_b))
    });

    result
}

/// Return standalone skills that have an explicit Creation Point cost for `class_id`,
/// sorted by `(unlock_level_for_class, name)`.
pub fn class_available_standalone_skills<'a>(
    registry: &'a TemplateRegistry,
    class_id: &str,
) -> Vec<&'a SkillDef> {
    let mut skills: Vec<&SkillDef> = registry
        .skills
        .values()
        .filter(|s| s.class_costs.contains_key(class_id))
        .collect();
    skills.sort_by(|a, b| {
        (a.unlock_level_for_class(class_id), a.name.as_str())
            .cmp(&(b.unlock_level_for_class(class_id), b.name.as_str()))
    });
    skills
}

/// Calculate the total ROM Creation Points (CP) spent on `chosen_groups` and
/// `chosen_skills` for `class_id` (excluding free `base_groups`).
pub fn calculate_creation_cp(
    registry: &TemplateRegistry,
    class_id: &str,
    chosen_groups: &[String],
    chosen_skills: &[String],
) -> u16 {
    let base_groups: HashSet<&str> = registry
        .get_class(class_id)
        .map(|c| c.base_groups.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let mut total: u16 = 0;
    let mut seen_groups: HashSet<&str> = HashSet::new();
    for group_id in chosen_groups {
        if base_groups.contains(group_id.as_str()) || !seen_groups.insert(group_id.as_str()) {
            continue;
        }
        if let Some(cost) = registry
            .skill_groups
            .get(group_id)
            .and_then(|g| g.cp_cost_for_class(class_id))
        {
            total = total.saturating_add(cost);
        }
    }

    let mut seen_skills: HashSet<&str> = HashSet::new();
    for skill_id in chosen_skills {
        if !seen_skills.insert(skill_id.as_str()) {
            continue;
        }
        if let Some(cost) = registry
            .skills
            .get(skill_id)
            .and_then(|s| s.cp_cost_for_class(class_id))
        {
            total = total.saturating_add(cost);
        }
    }

    total
}

/// Group-based proficiency gain per `practice` session, scaled by Intelligence.
pub fn rom_practice_gain_with(intelligence: u8, rules: &crate::GameRules) -> u16 {
    let s = &rules.skills;
    let raw = (intelligence as i32 - 10) * s.practice_int_scale + s.practice_gain_base;
    raw.clamp(s.practice_gain_min as i32, s.practice_gain_max as i32) as u16
}

/// Group-based proficiency gain per `practice` session using active global rules.
pub fn rom_practice_gain(intelligence: u8) -> u16 {
    rom_practice_gain_with(intelligence, &crate::game_rules())
}

/// Deterministic improve-by-use check using explicit [`crate::GameRules`] and a roll in `0..1000`.
///
/// Only improves learned skills (`rank > 0`) that are strictly below `skill.max_rank`.
/// Returns `Some(new_rank)` when the skill improves by 1%.
pub fn try_improve_skill_with_roll_and_rules(
    learned: &mut LearnedSkills,
    skill: &SkillDef,
    intelligence: u8,
    wisdom: u8,
    success: bool,
    roll_0_to_999: u32,
    rules: &crate::GameRules,
) -> Option<u16> {
    let s = &rules.skills;
    if !s.improve_on_use_enabled {
        return None;
    }
    let rank = learned.rank(&skill.id);
    if rank == 0 || rank >= skill.max_rank {
        return None;
    }

    let int_bonus = ((intelligence as i32 - 10) * 2).max(0);
    let wis_bonus = (wisdom as i32 - 10).max(0);
    let room = skill.max_rank.saturating_sub(rank) as i32;
    let base = if success {
        s.improve_base_success_chance
    } else {
        s.improve_base_fail_chance
    };
    let chance =
        (base + int_bonus + wis_bonus + room / 2).clamp(10, s.improve_max_chance as i32) as u32;

    if roll_0_to_999 < chance {
        let new_rank = (rank + 1).min(skill.max_rank);
        learned.set_rank(&skill.id, new_rank);
        Some(new_rank)
    } else {
        None
    }
}

/// Deterministic improve-by-use check using active global rules and a roll in `0..1000`.
pub fn try_improve_skill_with_roll(
    learned: &mut LearnedSkills,
    skill: &SkillDef,
    intelligence: u8,
    wisdom: u8,
    success: bool,
    roll_0_to_999: u32,
) -> Option<u16> {
    try_improve_skill_with_roll_and_rules(
        learned,
        skill,
        intelligence,
        wisdom,
        success,
        roll_0_to_999,
        &crate::game_rules(),
    )
}

/// Roll a ROM-style improve-by-use check on a live entity after using or casting a skill/spell.
/// Marks the entity `Dirty` if its proficiency improved.
pub fn try_improve_skill_on_use(
    world: &mut World,
    entity: Entity,
    skill: &SkillDef,
    success: bool,
) -> Option<u16> {
    let attrs = world
        .query_one::<&Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let improved = {
        let mut q = world.query_one::<&mut LearnedSkills>(entity).ok()?;
        let learned = q.get()?;
        try_improve_skill_with_roll(
            learned,
            skill,
            attrs.intelligence,
            attrs.wisdom,
            success,
            fastrand::u32(0..1000),
        )
    };

    if improved.is_some() {
        let _ = world.insert(entity, (Dirty,));
    }

    improved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{
        ClassAttributeMods, ClassTemplate, DeityPolicy, SkillGroupDef, SkillGroupEntry,
        SkillGroupKind, WalletAmount,
    };
    use crate::{Level, ResourceCost, SkillType};

    fn sample_registry() -> TemplateRegistry {
        let mut reg = TemplateRegistry::new();

        let mut staff = SkillDef::new("staff", "Staff", "Staff mastery.", SkillType::Combat);
        staff.max_rank = 100;
        reg.skills.insert("staff".into(), staff);

        let mut magic_missile = SkillDef::new(
            "magic_missile",
            "Magic Missile",
            "Arcane bolt.",
            SkillType::Magic,
        );
        magic_missile.is_spell = true;
        magic_missile.cost = ResourceCost::Mana(10);
        reg.skills.insert("magic_missile".into(), magic_missile);

        let mut fireball = SkillDef::new("fireball", "Fireball", "Blazing orb.", SkillType::Magic);
        fireball.is_spell = true;
        fireball.cost = ResourceCost::Mana(25);
        reg.skills.insert("fireball".into(), fireball);

        let mut meditation =
            SkillDef::new("meditation", "Meditation", "Mana regen.", SkillType::Magic);
        meditation.is_spell = false;
        meditation.class_levels.insert("mage".into(), 6);
        meditation.class_costs.insert("mage".into(), 3);
        reg.skills.insert("meditation".into(), meditation);

        let mut basics = SkillGroupDef::new("basics", "Basics", SkillGroupKind::SkillGroup);
        basics.entries.push(SkillGroupEntry {
            skill_id: "recall".into(),
            level: 1,
            class_levels: HashMap::new(),
            starting_rank: 50,
        });
        reg.skill_groups.insert("basics".into(), basics);

        let mut mage_basics =
            SkillGroupDef::new("mage_basics", "Mage Basics", SkillGroupKind::SkillGroup);
        mage_basics.entries.push(SkillGroupEntry {
            skill_id: "staff".into(),
            level: 1,
            class_levels: HashMap::new(),
            starting_rank: 40,
        });
        reg.skill_groups.insert("mage_basics".into(), mage_basics);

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
            class_levels: HashMap::from([("mage".into(), 20)]),
            starting_rank: 1,
        });
        reg.skill_groups.insert("combat".into(), combat);

        let mage = ClassTemplate {
            id: "mage".into(),
            name: "Mage".into(),
            description: "Arcane caster.".into(),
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
            base_groups: vec!["basics".into(), "mage_basics".into()],
            default_groups: vec!["combat".into()],
            allowed_groups: vec!["combat".into()],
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
        reg.classes.insert("mage".into(), mage);
        reg
    }

    #[test]
    fn test_skill_group_toml_round_trip_and_validation() {
        let toml_str = r#"
id = "combat"
name = "Combat"
kind = "spell_school"
description = "Offensive magic."

[class_costs]
mage = 4

[[entries]]
skill_id = "magic_missile"
level = 1

[[entries]]
skill_id = "fireball"
level = 22
class_levels = { mage = 20 }
starting_rank = 1
"#;
        let parsed: SkillGroupDef = toml::from_str(toml_str).unwrap();
        assert_eq!(parsed.id, "combat");
        assert_eq!(parsed.kind, SkillGroupKind::SpellSchool);
        assert_eq!(parsed.cp_cost_for_class("mage"), Some(4));
        assert_eq!(parsed.entries[1].unlock_level_for_class("mage"), 20);
        assert_eq!(parsed.entries[1].unlock_level_for_class("cleric"), 22);

        let reserialized = toml::to_string_pretty(&parsed).unwrap();
        let reparsed: SkillGroupDef = toml::from_str(&reserialized).unwrap();
        assert_eq!(parsed, reparsed);

        let reg = sample_registry();
        assert!(reg.validate().is_empty(), "errors: {:?}", reg.validate());

        // Validation catches bad level (0 & > Level::MAX), unknown skill, starting_rank > max_rank,
        // and default_groups outside allowed_groups.
        let mut bad = reg.clone();
        bad.skill_groups
            .get_mut("combat")
            .unwrap()
            .entries
            .push(SkillGroupEntry {
                skill_id: "nonexistent".into(),
                level: Level::MAX + 1,
                class_levels: HashMap::from([("ghost_class".into(), 0)]),
                starting_rank: 150,
            });
        bad.skill_groups.get_mut("basics").unwrap().entries[0].starting_rank = 101;
        bad.classes.get_mut("mage").unwrap().default_groups = vec!["basics".into()];
        let errs = bad.validate();
        assert!(errs.iter().any(|e| e.message.contains("nonexistent")));
        assert!(
            errs.iter()
                .any(|e| e.message.contains("must be between 1 and 50"))
        );
        assert!(errs.iter().any(|e| e.message.contains("ghost_class")));
        assert!(errs.iter().any(|e| e.message.contains("max_rank")));
        assert!(
            errs.iter()
                .any(|e| e.message.contains("not listed in allowed_groups"))
        );
    }

    #[test]
    fn test_initial_skills_and_level_up_unlocks() {
        let reg = sample_registry();
        let init = initial_skills_for_groups(
            &reg,
            "mage",
            &["basics".into(), "mage_basics".into()],
            &["combat".into()],
            &["meditation".into()],
            1,
        );
        assert_eq!(init.get("recall").copied(), Some(50));
        assert_eq!(init.get("staff").copied(), Some(40));
        assert_eq!(init.get("magic_missile").copied(), Some(1));
        assert!(!init.contains_key("fireball"));
        assert!(!init.contains_key("meditation"));

        let mut lg = LearnedGroups::new();
        lg.add_group("combat");
        lg.add_standalone("meditation");
        let mut ls = LearnedSkills { skills: init };

        let at_6 = unlock_skills_for_level(&reg, "mage", &lg, &mut ls, 6);
        assert_eq!(at_6, vec!["meditation".to_string()]);
        assert_eq!(ls.rank("meditation"), 1);

        let at_20 = unlock_skills_for_level(&reg, "mage", &lg, &mut ls, 20);
        assert_eq!(at_20, vec!["fireball".to_string()]);
        assert_eq!(ls.rank("fireball"), 1);
    }

    #[test]
    fn test_cp_and_improve_by_use_and_accessible_separation() {
        let reg = sample_registry();
        // Base groups are excluded from CP total
        let cp = calculate_creation_cp(
            &reg,
            "mage",
            &["basics".into(), "combat".into()],
            &["meditation".into()],
        );
        assert_eq!(cp, 7);

        let mut lg = LearnedGroups::new();
        lg.add_group("combat");
        lg.add_standalone("meditation");
        let mut ls = LearnedSkills::new();
        ls.set_rank("recall", 50);
        ls.set_rank("staff", 40);
        ls.set_rank("magic_missile", 1);

        let skills = accessible_skills_for_character(&reg, "mage", &lg, &ls, false);
        let spells = accessible_skills_for_character(&reg, "mage", &lg, &ls, true);
        assert!(skills.iter().any(|(_, id, r)| id == "recall" && *r == 50));
        assert!(skills.iter().any(|(_, id, r)| id == "staff" && *r == 40));
        assert!(
            skills
                .iter()
                .any(|(lvl, id, r)| *lvl == 6 && id == "meditation" && *r == 0)
        );
        assert!(!skills.iter().any(|(_, id, _)| id == "fireball"));
        assert!(
            spells
                .iter()
                .any(|(lvl, id, r)| *lvl == 1 && id == "magic_missile" && *r == 1)
        );
        assert!(
            spells
                .iter()
                .any(|(lvl, id, r)| *lvl == 20 && id == "fireball" && *r == 0)
        );

        // Deterministic improve-by-use checks
        let fireball = reg.get_skill("fireball").unwrap();
        ls.set_rank("fireball", 75);
        assert_eq!(
            try_improve_skill_with_roll(&mut ls, fireball, 18, 14, true, 0),
            Some(76)
        );
        assert_eq!(
            try_improve_skill_with_roll(&mut ls, fireball, 18, 14, true, 999),
            None
        );
        ls.set_rank("fireball", 100);
        assert_eq!(
            try_improve_skill_with_roll(&mut ls, fireball, 18, 14, true, 0),
            None
        );
    }
}
