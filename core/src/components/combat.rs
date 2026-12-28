use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;

use crate::dice::DiceRoll;
use crate::Entity;

#[derive(Debug, Clone)]
pub struct Health {
    pub current: i32,
    pub max: i32,
}

impl Health {
    pub fn new(max: i32) -> Self {
        Health { current: max, max }
    }

    pub fn is_alive(&self) -> bool {
        self.current > 0
    }

    pub fn is_dead(&self) -> bool {
        self.current <= 0
    }

    pub fn damage(&mut self, amount: i32) {
        self.current -= amount;
    }

    pub fn heal(&mut self, amount: i32) {
        self.current = (self.current + amount).min(self.max);
    }

    pub fn is_conscious(&self) -> bool {
        self.current > 0
    }

    pub fn is_unconscious(&self) -> bool {
        self.current <= 0
    }

    pub fn is_incapacitated_with(&self, rules: &crate::GameRules) -> bool {
        self.current <= 0 && self.current >= rules.death.incapacitated_min_hp
    }

    pub fn is_mortally_wounded_with(&self, rules: &crate::GameRules) -> bool {
        self.current < rules.death.incapacitated_min_hp
            && self.current >= rules.death.mortally_wounded_min_hp
    }

    pub fn is_truly_dead_with(&self, rules: &crate::GameRules) -> bool {
        self.current <= rules.death.true_death_hp
    }

    pub fn is_incapacitated(&self) -> bool {
        self.is_incapacitated_with(&crate::game_rules())
    }

    pub fn is_mortally_wounded(&self) -> bool {
        self.is_mortally_wounded_with(&crate::game_rules())
    }

    pub fn is_truly_dead(&self) -> bool {
        self.is_truly_dead_with(&crate::game_rules())
    }
}

impl Health {
    pub const BASE_REGEN: i32 = 1;

    pub fn regen_amount(&self, constitution: u8, rest_mult: f32, tick_duration: Duration) -> i32 {
        if rest_mult <= 0.0 || tick_duration.is_zero() {
            return 0;
        }
        let con_bonus = (constitution as i32 - 10) / 2;
        let base_per_6s = crate::game_rules().regen.hp_base_regen + con_bonus.max(0);
        let ticks = tick_duration.as_secs_f32() / 6.0;
        let amount = (base_per_6s as f32 * rest_mult * ticks).round() as i32;
        (self.max - self.current).max(0).min(amount.max(1))
    }
}

#[derive(Debug, Clone)]
pub struct Damage(pub i32);

/// Configurable unarmed/barehand attack data for a mob or player race.
/// Used automatically whenever `EquipmentSlot::Weapon` is empty (unarmed or disarmed).
#[derive(Debug, Clone)]
pub struct UnarmedAttack {
    pub damage_dice: DiceRoll,
    pub damage_type: DamageType,
    pub verb_first: String,
    pub verb_third: String,
    pub instrument: Option<String>,
    pub speed: f32,
}

impl Default for UnarmedAttack {
    fn default() -> Self {
        let cb = &crate::game_rules().combat;
        let damage_dice = cb
            .unarmed_default_damage
            .parse::<DiceRoll>()
            .unwrap_or_else(|_| DiceRoll::new(1, 4, 0));
        Self {
            damage_dice,
            damage_type: DamageType::Bludgeon,
            verb_first: "punch".to_string(),
            verb_third: "punches".to_string(),
            instrument: None,
            speed: cb.unarmed_default_speed,
        }
    }
}

impl UnarmedAttack {
    /// Construct from a template [`crate::templates::UnarmedAttackDef`], safely falling back to defaults on invalid dice/damage_type strings.
    pub fn from_def(def: &crate::templates::UnarmedAttackDef) -> Self {
        let default = Self::default();
        let damage_dice = def
            .damage
            .parse::<DiceRoll>()
            .unwrap_or(default.damage_dice);
        let damage_type = DamageType::from_str(&def.damage_type).unwrap_or(default.damage_type);
        let verb_first = if def.verb_first.trim().is_empty() {
            default.verb_first
        } else {
            def.verb_first.trim().to_string()
        };
        let verb_third = if def.verb_third.trim().is_empty() {
            default.verb_third
        } else {
            def.verb_third.trim().to_string()
        };
        let instrument = def
            .instrument
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let speed = def.speed.unwrap_or(default.speed).max(0.5);
        Self {
            damage_dice,
            damage_type,
            verb_first,
            verb_third,
            instrument,
            speed,
        }
    }
}

/// Verb metadata carried on combat outcomes for custom unarmed/barehand attacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackVerb {
    pub verb_first: String,
    pub verb_third: String,
    pub instrument: Option<String>,
    pub possessive: String,
}

#[derive(Debug, Clone)]
pub struct Armor {
    pub base: i32,
    pub bonus: i32,
}

impl Armor {
    pub fn total(&self) -> i32 {
        self.base + self.bonus
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CombatState {
    #[default]
    NotInCombat,
    Engaged {
        target: Entity,
        round_started: std::time::Instant,
        stance: Option<String>,
    },
    Fleeing {
        target: Entity,
        attempts: u8,
    },
}

impl CombatState {
    pub fn is_in_combat(&self) -> bool {
        !matches!(self, CombatState::NotInCombat)
    }

    pub fn target(&self) -> Option<Entity> {
        match self {
            CombatState::NotInCombat => None,
            CombatState::Engaged { target, .. } => Some(*target),
            CombatState::Fleeing { target, .. } => Some(*target),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageType {
    Slash,
    Pierce,
    Bludgeon,
    Fire,
    Cold,
    Lightning,
    Acid,
    Poison,
    Magic,
    True,
}

impl DamageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            DamageType::Slash => "slash",
            DamageType::Pierce => "pierce",
            DamageType::Bludgeon => "bludgeon",
            DamageType::Fire => "fire",
            DamageType::Cold => "cold",
            DamageType::Lightning => "lightning",
            DamageType::Acid => "acid",
            DamageType::Poison => "poison",
            DamageType::Magic => "magic",
            DamageType::True => "true",
        }
    }

    pub fn all() -> &'static [DamageType] {
        &[
            DamageType::Slash,
            DamageType::Pierce,
            DamageType::Bludgeon,
            DamageType::Fire,
            DamageType::Cold,
            DamageType::Lightning,
            DamageType::Acid,
            DamageType::Poison,
            DamageType::Magic,
            DamageType::True,
        ]
    }
}

impl FromStr for DamageType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "slash" => Ok(DamageType::Slash),
            "pierce" => Ok(DamageType::Pierce),
            "bludgeon" => Ok(DamageType::Bludgeon),
            "fire" => Ok(DamageType::Fire),
            "cold" => Ok(DamageType::Cold),
            "lightning" => Ok(DamageType::Lightning),
            "acid" => Ok(DamageType::Acid),
            "poison" => Ok(DamageType::Poison),
            "magic" => Ok(DamageType::Magic),
            "true" => Ok(DamageType::True),
            _ => Err(()),
        }
    }
}

impl DamageType {
    pub fn name(&self) -> &'static str {
        match self {
            DamageType::Slash => "slash",
            DamageType::Pierce => "pierce",
            DamageType::Bludgeon => "bludgeon",
            DamageType::Fire => "fire",
            DamageType::Cold => "cold",
            DamageType::Lightning => "lightning",
            DamageType::Acid => "acid",
            DamageType::Poison => "poison",
            DamageType::Magic => "magic",
            DamageType::True => "true",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CombatStats {
    pub base_attack_bonus: i32,
    pub fort_save: i32,
    pub ref_save: i32,
    pub will_save: i32,
}

#[derive(Debug, Clone)]
pub struct ActiveStance(pub Option<String>);

/// Accumulated seconds toward next combat swing (governed by `Weapon::effective_speed`).
#[derive(Debug, Clone, Copy, Default)]
pub struct AttackTimer(pub f32);

/// Damage type → multiplier. 1.0 = normal, 2.0 = vulnerable,
/// 0.5 = resistant, 0.0 = immune, -1.0 = absorbed (healed; `apply` returns negative).
#[derive(Debug, Clone)]
pub struct Resistance(pub HashMap<DamageType, f32>);

impl Resistance {
    pub fn multiplier(&self, dt: &DamageType) -> f32 {
        self.0.get(dt).copied().unwrap_or(1.0)
    }

    /// Returns positive damage dealt, `0` if immune, or negative amount (`-heal`)
    /// when `multiplier < 0.0` (damage absorption).
    pub fn apply(&self, amount: i32, dt: &DamageType) -> i32 {
        let mult = self.multiplier(dt);
        if mult == 0.0 {
            return 0;
        }
        if mult < 0.0 {
            // Absorbed — return negative amount so callers heal |val| instead of dealing damage.
            return -((amount as f32 * -mult).round() as i32);
        }
        (amount as f32 * mult).round() as i32
    }
}

#[derive(Debug, Clone)]
pub struct Corpse {
    pub owner: Option<Entity>,
    pub owner_db_id: Option<i64>,
    pub created_at: std::time::Instant,
    pub decay_secs: u64,
    pub lootable_by: LootRule,
    pub faction_id: Option<String>,
    pub death_xp_lost: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootRule {
    Public,
    GroupOnly,
    OwnerOnly,
    Faction,
}

/// Damage dice + type — uses standard dice notation via `DiceRoll`.
#[derive(Debug, Clone)]
pub struct DamageDice {
    pub dice: DiceRoll,
    pub damage_type: DamageType,
}

impl DamageDice {
    pub fn new(dice: DiceRoll, damage_type: DamageType) -> Self {
        DamageDice { dice, damage_type }
    }

    pub fn roll(&self) -> i32 {
        self.dice.roll()
    }

    pub fn min(&self) -> i32 {
        self.dice.min()
    }

    pub fn max(&self) -> i32 {
        self.dice.max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_health_new() {
        let h = Health::new(100);
        assert_eq!(h.current, 100);
        assert_eq!(h.max, 100);
        assert!(h.is_alive());
        assert!(!h.is_dead());
    }

    #[test]
    fn test_health_damage() {
        let mut h = Health::new(100);
        h.damage(30);
        assert_eq!(h.current, 70);
        assert!(h.is_alive());
    }

    #[test]
    fn test_health_damage_negative() {
        let mut h = Health::new(100);
        h.damage(200);
        assert_eq!(h.current, -100);
        assert!(h.is_dead());
    }

    #[test]
    fn test_health_heal() {
        let mut h = Health::new(100);
        h.damage(50);
        h.heal(20);
        assert_eq!(h.current, 70);
    }

    #[test]
    fn test_health_heal_clamp() {
        let mut h = Health::new(100);
        h.damage(10);
        h.heal(50);
        assert_eq!(h.current, 100);
    }

    #[test]
    fn test_armor_total() {
        let a = Armor { base: 10, bonus: 5 };
        assert_eq!(a.total(), 15);
    }

    #[test]
    fn test_armor_total_no_bonus() {
        let a = Armor { base: 10, bonus: 0 };
        assert_eq!(a.total(), 10);
    }
}
