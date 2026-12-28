use std::str::FromStr;

use crate::dice::DiceRoll;
use crate::templates::{AffixDef, LootTable, TemplateRegistry};
use crate::{AffixMod, AffixModifiers, AffixNames, Entity, World};

/// Quality tiers that determine how many affixes an item can roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum QualityTier {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

impl QualityTier {
    /// Number of affixes this tier grants (prefix + suffix pairs).
    pub fn affix_count(self) -> usize {
        match self {
            QualityTier::Common => 0,
            QualityTier::Uncommon => 1,
            QualityTier::Rare => 2,
            QualityTier::Epic => 3,
            QualityTier::Legendary => 4,
        }
    }

    /// Name used in template `quality_min` filtering.
    pub fn as_str(self) -> &'static str {
        match self {
            QualityTier::Common => "common",
            QualityTier::Uncommon => "uncommon",
            QualityTier::Rare => "rare",
            QualityTier::Epic => "epic",
            QualityTier::Legendary => "legendary",
        }
    }
}

/// Result of a loot roll — entity creation is handled by the caller.
#[derive(Debug, Clone)]
pub struct ItemSpawn {
    pub template_id: String,
    pub count: u8,
    pub quality: QualityTier,
    pub prefix_ids: Vec<String>,
    pub suffix_ids: Vec<String>,
}

/// Roll loot from a mob's loot table.
pub fn roll_loot(table: &LootTable, mob_level: u8, templates: &TemplateRegistry) -> Vec<ItemSpawn> {
    let mut results = Vec::new();

    for entry in &table.entries {
        if entry.chance < 100 && fastrand::u8(0..100) >= entry.chance {
            continue;
        }

        if entry.item.is_empty() {
            continue;
        }

        // Determine count
        let count = match &entry.count {
            Some(c) => {
                let min = c.min;
                let max = c.max.max(min);
                if min == max {
                    min
                } else {
                    fastrand::u8(min..=max)
                }
            }
            None => 1,
        };

        // Roll quality based on mob level
        let quality = roll_quality(mob_level);

        // Roll affixes
        let (prefix_ids, suffix_ids) = roll_affixes(quality, &entry.item, templates);

        results.push(ItemSpawn {
            template_id: entry.item.clone(),
            count,
            quality,
            prefix_ids,
            suffix_ids,
        });
    }

    results
}

/// Roll quality tier based on mob level.
fn roll_quality(mob_level: u8) -> QualityTier {
    let roll = fastrand::u64(0..10_000);

    let (common, uncommon, rare, epic) = quality_thresholds(mob_level);

    if roll < common {
        QualityTier::Common
    } else if roll < uncommon {
        QualityTier::Uncommon
    } else if roll < rare {
        QualityTier::Rare
    } else if roll < epic {
        QualityTier::Epic
    } else {
        QualityTier::Legendary
    }
}

/// Quality thresholds per mob level (out of 10,000).
/// Higher-level mobs drop better loot more often while keeping all tiers reachable.
fn quality_thresholds(level: u8) -> (u64, u64, u64, u64) {
    let l = level as u64;
    // Common threshold decreases from 80% (lv 0) to 20% (lv 60+).
    let common = 8000u64.saturating_sub(l * 100).max(2000);
    let remaining = 10_000 - common;
    let uncommon_w = 1500 + l.min(100) * 30;
    let rare_w = 300 + l * 25;
    let epic_w = 150 + l * 15;
    let legendary_w = 50 + l * 10;
    let total_w = uncommon_w + rare_w + epic_w + legendary_w;

    let uncommon = common + (remaining * uncommon_w) / total_w;
    let rare = uncommon + (remaining * rare_w) / total_w;
    let epic = (rare + (remaining * epic_w) / total_w).min(9999);
    (common, uncommon, rare, epic)
}

/// Roll prefix and suffix affixes for an item.
fn roll_affixes(
    quality: QualityTier,
    item_template_id: &str,
    templates: &TemplateRegistry,
) -> (Vec<String>, Vec<String>) {
    let count = quality.affix_count();
    if count == 0 {
        return (vec![], vec![]);
    }

    // Determine the equipment slot from the item template
    let slot = templates
        .get_item(item_template_id)
        .and_then(|item| item.equipment.as_ref().map(|eq| eq.slot.clone()))
        .unwrap_or_default();

    let quality_str = quality.as_str();

    // Collect eligible affixes from the pool
    let mut eligible: Vec<&AffixDef> = Vec::new();
    for affix in templates.affixes.values() {
        if (affix.slot.is_empty() || affix.slot.contains(&slot))
            && quality_meets_min(quality_str, &affix.quality_min)
        {
            eligible.push(affix);
        }
    }

    if eligible.is_empty() {
        return (vec![], vec![]);
    }

    // Separate into prefixes and suffixes
    let prefixes: Vec<&&AffixDef> = eligible
        .iter()
        .filter(|a| a.affix_type == "prefix")
        .collect();
    let suffixes: Vec<&&AffixDef> = eligible
        .iter()
        .filter(|a| a.affix_type == "suffix")
        .collect();

    // Roll success for each of the `count` slots
    let mut num_prefixes = 0;
    let mut num_suffixes = 0;
    for _ in 0..count {
        if fastrand::bool() {
            // 50% chance per affix slot to roll an affix
            if fastrand::bool() {
                // 50% prefix, 50% suffix
                num_prefixes += 1;
            } else {
                num_suffixes += 1;
            }
        }
    }

    // Adjust if one pool is too small and the other can take more
    let max_prefixes = prefixes.len();
    let max_suffixes = suffixes.len();

    if num_prefixes > max_prefixes {
        let overflow = num_prefixes - max_prefixes;
        num_prefixes = max_prefixes;
        num_suffixes = (num_suffixes + overflow).min(max_suffixes);
    }
    if num_suffixes > max_suffixes {
        let overflow = num_suffixes - max_suffixes;
        num_suffixes = max_suffixes;
        num_prefixes = (num_prefixes + overflow).min(max_prefixes);
    }

    let prefix_ids = weighted_sample(&prefixes, num_prefixes);
    let suffix_ids = weighted_sample(&suffixes, num_suffixes);

    (prefix_ids, suffix_ids)
}

/// Check if a quality tier meets the minimum requirement.
fn quality_meets_min(tier: &str, min: &str) -> bool {
    let tiers = ["common", "uncommon", "rare", "epic", "legendary"];
    let tier_idx = tiers.iter().position(|t| *t == tier).unwrap_or(0);
    let min_idx = tiers.iter().position(|t| *t == min).unwrap_or(0);
    tier_idx >= min_idx
}

/// Weighted random sample from affix candidates.
fn weighted_sample(affixes: &[&&AffixDef], count: usize) -> Vec<String> {
    use std::collections::HashMap;

    if affixes.is_empty() || count == 0 {
        return vec![];
    }

    let mut remaining_weight: u32 = affixes.iter().map(|a| a.weight).sum();
    if remaining_weight == 0 {
        return vec![];
    }

    let mut selected: Vec<String> = Vec::new();
    let mut used: HashMap<usize, bool> = HashMap::new();

    for _ in 0..count {
        if used.len() >= affixes.len() || remaining_weight == 0 {
            break;
        }
        let roll = fastrand::u32(0..remaining_weight);
        let mut cumulative = 0u32;
        for (i, affix) in affixes.iter().enumerate() {
            if used.contains_key(&i) || affix.weight == 0 {
                continue;
            }
            cumulative += affix.weight;
            if roll < cumulative {
                selected.push(affix.id.clone());
                used.insert(i, true);
                remaining_weight = remaining_weight.saturating_sub(affix.weight);
                break;
            }
        }
    }

    selected
}

/// Apply affix stat modifiers to an existing item entity.
/// Attaches AffixNames (for display) and AffixModifiers (resolved stat bonuses).
pub fn apply_affixes_to_item(
    world: &mut World,
    item: Entity,
    prefix_ids: &[String],
    suffix_ids: &[String],
    templates: &TemplateRegistry,
) {
    if prefix_ids.is_empty() && suffix_ids.is_empty() {
        return;
    }

    let mut names: Vec<String> = Vec::new();
    let mut mods: Vec<AffixMod> = Vec::new();

    for affix_id in prefix_ids.iter().chain(suffix_ids) {
        if let Some(affix) = templates.get_affix(affix_id) {
            names.push(affix.name.clone());

            if let (Some(stat), Some(amount)) = (&affix.stat, &affix.amount) {
                let resolved = resolve_amount(amount);
                mods.push(AffixMod::stat(stat, resolved));
            } else if let (Some(element), Some(amount)) = (&affix.element, &affix.amount) {
                mods.push(AffixMod::elemental(element, amount));
            }
        }
    }

    let _ = world.insert(item, (AffixNames(names),));
    if !mods.is_empty() {
        let _ = world.insert(item, (AffixModifiers(mods),));
    }
}

/// Parse an amount string (dice notation or flat number) and return an average/rounded value.
fn resolve_amount(amount: &str) -> i32 {
    if let Ok(dice) = DiceRoll::from_str(amount) {
        dice.average_rounded()
    } else {
        amount.parse::<i32>().unwrap_or_default()
    }
}

/// Spawn a complete item entity from a loot roll result.
/// Returns the spawned entity.
pub fn spawn_loot_item(
    world: &mut World,
    spawn: &ItemSpawn,
    templates: &TemplateRegistry,
) -> Option<Entity> {
    let item_tmpl = templates.get_item(&spawn.template_id)?;
    let entity = item_tmpl.spawn(world);

    // Apply affixes (names + modifiers)
    apply_affixes_to_item(
        world,
        entity,
        &spawn.prefix_ids,
        &spawn.suffix_ids,
        templates,
    );

    Some(entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{AffixDef, EquipmentDef, ItemTemplate};

    fn make_templates() -> TemplateRegistry {
        let mut t = TemplateRegistry::new();
        t.items.insert(
            "test_weapon".into(),
            ItemTemplate {
                id: "test_weapon".into(),
                name: "Test Weapon".into(),
                description: ".".into(),
                item_type: "weapon".into(),
                subtype: String::new(),
                rarity: "common".into(),
                quality: "standard".into(),
                level_requirement: 0,
                weight: 0.0,
                value: 0,
                flags: vec![],
                allowed_classes: vec![],
                allowed_races: vec![],
                allowed_alignments: vec![],
                requires_skill: None,
                weapon: None,
                armor: None,
                equipment: Some(EquipmentDef {
                    slot: "weapon".into(),
                }),
                set: None,
                consumable: None,
                container: None,
                durability: None,
                triggers: vec![],
                params: std::collections::HashMap::new(),
            },
        );
        t.affixes.insert(
            "of_frost".into(),
            AffixDef {
                id: "of_frost".into(),
                name: "of Frost".into(),
                description: "Cold damage.".into(),
                affix_type: "suffix".into(),
                element: Some("cold".into()),
                amount: Some("1d6".into()),
                stat: None,
                quality_min: "uncommon".into(),
                slot: vec!["weapon".into()],
                weight: 1,
                params: std::collections::HashMap::new(),
            },
        );
        t.affixes.insert(
            "sharp".into(),
            AffixDef {
                id: "sharp".into(),
                name: "Sharp".into(),
                description: "+2 damage.".into(),
                affix_type: "prefix".into(),
                element: None,
                amount: Some("2".into()),
                stat: Some("damage".into()),
                quality_min: "common".into(),
                slot: vec!["weapon".into()],
                weight: 2,
                params: std::collections::HashMap::new(),
            },
        );
        t
    }

    #[test]
    fn test_quality_tier_ordering() {
        assert!(QualityTier::Common < QualityTier::Uncommon);
        assert!(QualityTier::Uncommon < QualityTier::Rare);
        assert!(QualityTier::Rare < QualityTier::Epic);
        assert!(QualityTier::Epic < QualityTier::Legendary);
    }

    #[test]
    fn test_quality_meets_min() {
        assert!(quality_meets_min("uncommon", "common"));
        assert!(quality_meets_min("uncommon", "uncommon"));
        assert!(!quality_meets_min("common", "uncommon"));
    }

    #[test]
    fn test_roll_quality_high_level() {
        // High-level mobs should have better quality distribution
        let q = roll_quality(50);
        // Just verify it returns a valid tier
        assert!(matches!(
            q,
            QualityTier::Common
                | QualityTier::Uncommon
                | QualityTier::Rare
                | QualityTier::Epic
                | QualityTier::Legendary
        ));
    }

    #[test]
    fn test_affix_slot_filter() {
        let templates = make_templates();
        let mut found = false;
        for _ in 0..100 {
            let (_prefixes, suffixes) =
                roll_affixes(QualityTier::Uncommon, "test_weapon", &templates);
            if !suffixes.is_empty() {
                assert_eq!(suffixes.len(), 1);
                assert!(suffixes.contains(&"of_frost".to_string()));
                found = true;
                break;
            }
        }
        assert!(found, "Should have eventually rolled a suffix");
    }

    #[test]
    fn test_roll_loot_always_drops() {
        let mut t = TemplateRegistry::new();
        t.items.insert(
            "test_item".into(),
            ItemTemplate {
                id: "test_item".into(),
                name: "Test Item".into(),
                description: ".".into(),
                item_type: "weapon".into(),
                subtype: String::new(),
                rarity: "common".into(),
                quality: "standard".into(),
                level_requirement: 0,
                weight: 0.0,
                value: 0,
                flags: vec![],
                allowed_classes: vec![],
                allowed_races: vec![],
                allowed_alignments: vec![],
                requires_skill: None,
                weapon: None,
                armor: None,
                equipment: Some(EquipmentDef {
                    slot: "weapon".into(),
                }),
                set: None,
                consumable: None,
                container: None,
                durability: None,
                triggers: vec![],
                params: std::collections::HashMap::new(),
            },
        );
        t.affixes.insert(
            "sharp".into(),
            AffixDef {
                id: "sharp".into(),
                name: "Sharp".into(),
                description: "+2 damage.".into(),
                affix_type: "prefix".into(),
                element: None,
                amount: Some("2".into()),
                stat: Some("damage".into()),
                quality_min: "common".into(),
                slot: vec!["weapon".into()],
                weight: 2,
                params: std::collections::HashMap::new(),
            },
        );

        let table = LootTable {
            entries: vec![crate::templates::LootEntry {
                item: "test_item".into(),
                treasure_class: None,
                count: None,
                chance: 100,
            }],
        };

        let spawns = roll_loot(&table, 10, &t);
        assert_eq!(spawns.len(), 1);
        assert_eq!(spawns[0].template_id, "test_item");
    }

    #[test]
    fn test_quality_thresholds_reachable_at_high_levels() {
        for lvl in [0u8, 64, 100, 200, 255] {
            let (common, uncommon, rare, epic) = quality_thresholds(lvl);
            assert!(common < uncommon, "level {lvl}: {common} < {uncommon}");
            assert!(uncommon < rare, "level {lvl}: {uncommon} < {rare}");
            assert!(rare < epic, "level {lvl}: {rare} < {epic}");
            assert!(epic < 10_000, "level {lvl}: {epic} < 10_000");
        }
    }

    #[test]
    fn test_weighted_sample_returns_full_count_and_unique() {
        let a1 = AffixDef {
            id: "a1".into(),
            name: "A1".into(),
            description: String::new(),
            affix_type: "prefix".into(),
            element: None,
            amount: Some("1".into()),
            stat: Some("damage".into()),
            quality_min: "common".into(),
            slot: vec![],
            weight: 100,
            params: std::collections::HashMap::new(),
        };
        let a2 = AffixDef {
            id: "a2".into(),
            name: "A2".into(),
            description: String::new(),
            affix_type: "prefix".into(),
            element: None,
            amount: Some("1".into()),
            stat: Some("hit".into()),
            quality_min: "common".into(),
            slot: vec![],
            weight: 1,
            params: std::collections::HashMap::new(),
        };
        let r1 = &a1;
        let r2 = &a2;
        let rr1 = &r1;
        let rr2 = &r2;
        for _ in 0..20 {
            let picked = weighted_sample(&[rr1, rr2], 2);
            assert_eq!(picked.len(), 2);
            assert_ne!(picked[0], picked[1]);
        }
    }

    #[test]
    fn test_spawn_loot_item_preserves_components_armor_and_elemental_affix() {
        let mut t = make_templates();
        t.items.insert(
            "frost_buckler".into(),
            ItemTemplate {
                id: "frost_buckler".into(),
                name: "Frost Buckler".into(),
                description: "Chilly shield.".into(),
                item_type: "armor".into(),
                subtype: "shield".into(),
                armor: Some(crate::templates::ArmorDef { base: 4, bonus: 1 }),
                durability: Some(crate::templates::defs::DurabilityDef {
                    max: 25,
                    decay_rate: 1.0,
                }),
                flags: vec!["!gettable".into()],
                equipment: Some(EquipmentDef {
                    slot: "shield".into(),
                }),
                ..Default::default()
            },
        );
        let mut world = World::new();
        let spawn = ItemSpawn {
            template_id: "frost_buckler".into(),
            quality: QualityTier::Uncommon,
            count: 1,
            prefix_ids: vec![],
            suffix_ids: vec!["of_frost".into()],
        };
        let item = spawn_loot_item(&mut world, &spawn, &t).unwrap();

        let armor = world
            .query_one::<&crate::Armor>(item)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(armor.total(), 5);
        assert!(
            world
                .query_one::<&crate::Durability>(item)
                .unwrap()
                .get()
                .is_some()
        );
        assert!(
            world
                .query_one::<&crate::ItemFlags>(item)
                .unwrap()
                .get()
                .unwrap()
                .fixed
        );
        let mods = world
            .query_one::<&AffixModifiers>(item)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(mods.0.len(), 1);
        assert_eq!(mods.0[0].element.as_deref(), Some("cold"));
        assert_eq!(mods.0[0].dice.as_deref(), Some("1d6"));
    }
}
