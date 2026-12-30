use crate::Entity;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RestState {
    #[default]
    Standing,
    Sitting,
    Resting,
    Sleeping,
    Unconscious,
    Dead,
}

impl RestState {
    pub fn can_stand(&self) -> bool {
        matches!(
            self,
            RestState::Sitting | RestState::Resting | RestState::Sleeping
        )
    }

    pub fn can_sit(&self) -> bool {
        matches!(self, RestState::Standing)
    }

    pub fn can_rest(&self) -> bool {
        matches!(self, RestState::Sitting)
    }

    pub fn can_sleep(&self) -> bool {
        matches!(self, RestState::Resting)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerState {
    Resting(RestState),
    Stunned { remaining_ms: u64 },
    Casting { remaining_ms: u64 },
    Dead,
}

impl Default for PlayerState {
    fn default() -> Self {
        PlayerState::Resting(RestState::Standing)
    }
}

/// Active spell/ability cast awaiting `PlayerState::Casting` completion.
#[derive(Debug, Clone)]
pub struct PendingCast {
    pub skill_id: String,
    pub target: Option<Entity>,
    pub args: String,
    pub is_dynamic_spell: bool,
}

/// Component representing an entity following another entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Following {
    pub target: Entity,
    pub autofollow: bool,
}

impl PlayerState {
    pub fn rest(&self) -> RestState {
        match self {
            PlayerState::Resting(rest) => *rest,
            PlayerState::Stunned { .. } => RestState::Standing,
            PlayerState::Casting { .. } => RestState::Standing,
            PlayerState::Dead => RestState::Dead,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Player {
    pub account_id: i64,
    pub prompt: Option<String>,
    pub screen_width: u16,
    pub no_resurrect: bool,
    pub no_follow: bool,
    pub no_portal: bool,
}

/// Attached to a player entity that dropped its connection during combat so it
/// remains live in the world until combat finishes (grace period) or a hard cap elapses.
#[derive(Debug, Clone)]
pub struct Linkdead {
    pub db_id: i64,
    pub account_id: i64,
    pub disconnected_at: std::time::Instant,
    pub combat_ended_at: Option<std::time::Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastMessenger(pub Entity);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecallRoom(pub Entity);

/// The entity's gender identity with pronoun resolution.
///
/// Common genders with their default pronouns:
/// - male   → (he, him, his)
/// - female → (she, her, hers)
/// - neutral → (they, them, their)
///
/// Custom genders (e.g. from `other` selection) store explicit pronouns.
#[derive(Debug, Clone)]
pub struct Gender {
    pub gender: String,
    pub pronoun_subject: String,
    pub pronoun_object: String,
    pub pronoun_possessive: String,
}

impl Gender {
    pub fn male() -> Self {
        Gender {
            gender: "male".into(),
            pronoun_subject: "he".into(),
            pronoun_object: "him".into(),
            pronoun_possessive: "his".into(),
        }
    }

    pub fn female() -> Self {
        Gender {
            gender: "female".into(),
            pronoun_subject: "she".into(),
            pronoun_object: "her".into(),
            pronoun_possessive: "hers".into(),
        }
    }

    pub fn neutral() -> Self {
        Gender {
            gender: "neutral".into(),
            pronoun_subject: "they".into(),
            pronoun_object: "them".into(),
            pronoun_possessive: "their".into(),
        }
    }

    pub fn new(
        gender: impl Into<String>,
        subject: impl Into<String>,
        object: impl Into<String>,
        possessive: impl Into<String>,
    ) -> Self {
        Gender {
            gender: gender.into(),
            pronoun_subject: subject.into(),
            pronoun_object: object.into(),
            pronoun_possessive: possessive.into(),
        }
    }
}

impl Default for Gender {
    fn default() -> Self {
        Gender::neutral()
    }
}

/// Structured physical appearance, bounded by race template defaults.
#[derive(Debug, Clone)]
pub struct Appearance {
    pub height: u8,  // inches
    pub weight: u16, // pounds
    pub build: String,
    pub hair_color: String,
    pub hair_style: String,
    pub eye_color: String,
    pub skin_tone: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            height: 66,
            weight: 160,
            build: "average".into(),
            hair_color: "brown".into(),
            hair_style: "straight".into(),
            eye_color: "brown".into(),
            skin_tone: "fair".into(),
        }
    }
}

/// Character age. Initial value comes from race template default.
#[derive(Debug, Clone, Copy, Default)]
pub struct Age(pub u16);

/// The entity's chosen deity (None = no deity).
#[derive(Debug, Clone)]
pub struct Deity(pub Option<String>);

/// Tracks the last time a player offered a prayer to their deity.
#[derive(Debug, Clone, Copy)]
pub struct PrayerCooldown {
    pub last_prayed: std::time::Instant,
}

/// Tracks the last time a player issued a command or exited combat.
///
/// Idle time is measured from this stamp unless the player is currently
/// engaged in combat, in which case they are never considered idle.
#[derive(Debug, Clone, Copy)]
pub struct LastActivity(pub std::time::Instant);

/// The entity's race (e.g. "human", "elf").
#[derive(Debug, Clone)]
pub struct Race(pub String);

/// The entity's class (e.g. "warrior", "mage").
#[derive(Debug, Clone)]
pub struct Class(pub String);

/// The entity's short description (for room look display).
#[derive(Debug, Clone)]
pub struct ShortDesc(pub String);

/// Marker component for NPCs that should not be auto-attacked by guards.
#[derive(Debug, Clone, Copy)]
pub struct Friendly;

/// Per-player channel preferences (channel_id → enabled).
/// Persisted as JSON in the database.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChannelPrefs(pub HashMap<String, bool>);

/// Per-player command aliases (alias → command).
/// Keys are normalized to lowercase at set time and at lookup.
/// Persisted as JSON in the database.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Aliases(pub HashMap<String, String>);

impl Aliases {
    pub fn resolve(&self, input: &str) -> Option<&str> {
        self.0.get(&input.to_ascii_lowercase()).map(|s| s.as_str())
    }

    pub fn set(&mut self, name: &str, command: &str) {
        self.0
            .insert(name.to_ascii_lowercase(), command.to_string());
    }

    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.0.remove(&name.to_ascii_lowercase())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(&name.to_ascii_lowercase())
    }
}

impl ChannelPrefs {
    pub fn is_enabled(&self, channel_id: &str) -> bool {
        self.0.get(channel_id).copied().unwrap_or(true)
    }

    pub fn set_enabled(&mut self, channel_id: String, enabled: bool) {
        self.0.insert(channel_id, enabled);
    }

    pub fn toggle(&mut self, channel_id: &str) -> bool {
        let current = self.is_enabled(channel_id);
        self.0.insert(channel_id.to_string(), !current);
        !current
    }
}

impl Player {
    pub fn new(account_id: i64) -> Self {
        Player {
            account_id,
            prompt: None,
            screen_width: 80,
            no_resurrect: false,
            no_follow: false,
            no_portal: false,
        }
    }

    pub fn can_be_resurrected(&self) -> bool {
        !self.no_resurrect
    }
}

#[derive(Debug, Clone)]
pub struct Npc {
    pub template_id: String,
    pub ai_mode: String,
    pub aggro_range: u32,
    pub aggro_players: bool,
    pub aggro_mobs: bool,
    pub aggro_race: Vec<String>,
    pub aggro_factions: Vec<String>,
    pub faction_aggro_threshold: Option<i32>,
    pub script: Option<String>,
    pub spawn_room: Option<Entity>,
    pub flee_attempts: u8,
}

impl Npc {
    pub fn new(template_id: impl Into<String>) -> Self {
        Npc {
            template_id: template_id.into(),
            ai_mode: "idle".to_string(),
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: Vec::new(),
            aggro_factions: Vec::new(),
            faction_aggro_threshold: None,
            script: None,
            spawn_room: None,
            flee_attempts: 0,
        }
    }

    pub fn new_with_aggro(
        template_id: impl Into<String>,
        aggro_range: u32,
        aggro_players: bool,
        aggro_mobs: bool,
        aggro_race: Vec<String>,
    ) -> Self {
        Npc {
            template_id: template_id.into(),
            ai_mode: "idle".to_string(),
            aggro_range,
            aggro_players,
            aggro_mobs,
            aggro_race,
            aggro_factions: Vec::new(),
            faction_aggro_threshold: None,
            script: None,
            spawn_room: None,
            flee_attempts: 0,
        }
    }

    pub fn with_aggro_factions(mut self, aggro_factions: Vec<String>) -> Self {
        self.aggro_factions = aggro_factions;
        self
    }

    pub fn with_faction_aggro_threshold(mut self, threshold: Option<i32>) -> Self {
        self.faction_aggro_threshold = threshold;
        self
    }

    pub fn with_ai_mode(mut self, ai_mode: impl Into<String>) -> Self {
        self.ai_mode = ai_mode.into();
        self
    }

    pub fn with_script(mut self, script: Option<String>) -> Self {
        self.script = script;
        self
    }

    pub fn with_spawn_room(mut self, room: Entity) -> Self {
        self.spawn_room = Some(room);
        self
    }
}

/// Ordered list of room waypoints for patrol routes.
/// Resolved from template room IDs at spawn time.
#[derive(Debug, Clone)]
pub struct PatrolRoute(pub Vec<Entity>);

/// Set of allowed rooms for bounded wandering.
/// If absent, wander uses any exit (unbounded).
#[derive(Debug, Clone)]
pub struct WanderBounds(pub Vec<Entity>);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attributes {
    pub strength: u8,
    pub dexterity: u8,
    pub intelligence: u8,
    pub wisdom: u8,
    pub constitution: u8,
    pub charisma: u8,
}

impl Attributes {
    pub const MAX: u8 = 50;
    pub const MIN: u8 = 3;

    pub fn new(
        strength: u8,
        dexterity: u8,
        intelligence: u8,
        wisdom: u8,
        constitution: u8,
        charisma: u8,
    ) -> Self {
        let rules = crate::game_rules();
        let min = rules.progression.attribute_min;
        let max = rules.progression.attribute_max.max(min);
        Attributes {
            strength: strength.clamp(min, max),
            dexterity: dexterity.clamp(min, max),
            intelligence: intelligence.clamp(min, max),
            wisdom: wisdom.clamp(min, max),
            constitution: constitution.clamp(min, max),
            charisma: charisma.clamp(min, max),
        }
    }
}

impl Default for Attributes {
    fn default() -> Self {
        Attributes::new(10, 10, 10, 10, 10, 10)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level(pub u8);

impl Level {
    pub const MAX: u8 = 50;
}

impl Default for Level {
    fn default() -> Self {
        Level(1)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Experience(pub u64);

/// Unified practice pool for learning and improving skills and spells.
/// When `progression.separate_train_pool = false`, also spent via `train`.
#[derive(Debug, Clone, Copy, Default)]
pub struct PracticePoints(pub u32);

/// Dedicated training pool for attributes, max HP/Mana/Stamina (`train`), and
/// acquiring skill/spell groups or standalone abilities (`gain`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrainPoints(pub u32);

#[derive(Debug, Clone, Default)]
pub struct Golds {
    pub copper: u64,
}

/// Multi-denomination currency wallet.
///
/// Exchange rates (all 100:1): 100 copper = 1 silver, 100 silver = 1 gold,
/// 100 gold = 1 platinum.
#[derive(Debug, Clone, Default)]
pub struct Wallet {
    pub copper: u64,
    pub silver: u64,
    pub gold: u64,
    pub platinum: u64,
}

impl Wallet {
    pub const COPPER_PER_SILVER: u64 = 100;
    pub const SILVER_PER_GOLD: u64 = 100;
    pub const GOLD_PER_PLATINUM: u64 = 100;

    pub fn new(copper: u64, silver: u64, gold: u64, platinum: u64) -> Self {
        Wallet {
            copper,
            silver,
            gold,
            platinum,
        }
    }

    /// Total value expressed in copper pieces.
    pub fn total_copper(&self) -> u64 {
        let silver_cp = self.silver.saturating_mul(Self::COPPER_PER_SILVER);
        let gold_cp = self
            .gold
            .saturating_mul(Self::COPPER_PER_SILVER)
            .saturating_mul(Self::SILVER_PER_GOLD);
        let plat_cp = self
            .platinum
            .saturating_mul(Self::COPPER_PER_SILVER)
            .saturating_mul(Self::SILVER_PER_GOLD)
            .saturating_mul(Self::GOLD_PER_PLATINUM);
        self.copper
            .saturating_add(silver_cp)
            .saturating_add(gold_cp)
            .saturating_add(plat_cp)
    }

    /// Add another wallet's contents into this one.
    pub fn add(&mut self, other: &Wallet) {
        self.copper = self.copper.saturating_add(other.copper);
        self.silver = self.silver.saturating_add(other.silver);
        self.gold = self.gold.saturating_add(other.gold);
        self.platinum = self.platinum.saturating_add(other.platinum);
    }

    /// Deduct an amount of copper, returning true if successful.
    /// Converts higher denominations as needed.
    pub fn deduct_copper(&mut self, amount: u64) -> bool {
        let total = self.total_copper();
        if total < amount {
            return false;
        }
        let remaining = total - amount;
        self.copper = remaining % Self::COPPER_PER_SILVER;
        let remaining = remaining / Self::COPPER_PER_SILVER;
        self.silver = remaining % Self::SILVER_PER_GOLD;
        let remaining = remaining / Self::SILVER_PER_GOLD;
        self.gold = remaining % Self::GOLD_PER_PLATINUM;
        self.platinum = remaining / Self::GOLD_PER_PLATINUM;
        true
    }
}

/// Per-character bank balance, denominated in gold pieces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BankAccount(pub u64);

impl BankAccount {
    pub fn new(gold: u64) -> Self {
        BankAccount(gold)
    }
}

/// The entity's alignment on the lawful–chaotic × good–evil grid.
///
/// Valid values: `lawful_good`, `neutral_good`, `chaotic_good`,
/// `lawful_neutral`, `true_neutral`, `chaotic_neutral`,
/// `lawful_evil`, `neutral_evil`, `chaotic_evil`.
#[derive(Debug, Clone)]
pub struct Alignment(pub String);

impl Alignment {
    /// All 9 valid alignment strings.
    pub const ALL: &'static [&'static str] = &[
        "lawful_good",
        "neutral_good",
        "chaotic_good",
        "lawful_neutral",
        "true_neutral",
        "chaotic_neutral",
        "lawful_evil",
        "neutral_evil",
        "chaotic_evil",
    ];

    pub fn is_valid(s: &str) -> bool {
        Self::ALL.contains(&s)
    }
}

impl Default for Alignment {
    fn default() -> Self {
        Alignment("true_neutral".to_string())
    }
}

/// A multi-line character description supporting ANSI color.
#[derive(Debug, Clone, Default)]
pub struct Description(pub String);

#[derive(Debug, Clone)]
pub struct Name(pub String);

impl Name {
    pub fn new(name: impl Into<String>) -> Self {
        Name(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for Name {
    fn default() -> Self {
        Name("Adventurer".to_string())
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::ops::Deref for Name {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl From<String> for Name {
    fn from(s: String) -> Self {
        Name(s)
    }
}

impl From<&str> for Name {
    fn from(s: &str) -> Self {
        Name(s.to_string())
    }
}

impl Experience {
    pub fn for_level_with(level: u8, rules: &crate::GameRules) -> u64 {
        let p = &rules.progression;
        if let Some(ref table) = p.xp_table {
            if let Some(&val) = table.get(level as usize) {
                return val;
            }
            if let Some(&last) = table.last() {
                return last;
            }
        }
        (level as u64)
            .saturating_pow(p.xp_curve_exponent)
            .saturating_mul(p.xp_curve_multiplier)
    }

    pub fn for_next_level_with(level: u8, rules: &crate::GameRules) -> u64 {
        Self::for_level_with(level.saturating_add(1), rules)
    }

    pub fn to_next_level_with(&self, level: u8, rules: &crate::GameRules) -> u64 {
        if level >= rules.progression.max_level {
            return 0;
        }
        Self::for_next_level_with(level, rules).saturating_sub(self.0)
    }

    pub fn for_level(level: u8) -> u64 {
        Self::for_level_with(level, &crate::game_rules())
    }

    pub fn for_next_level(level: u8) -> u64 {
        Self::for_next_level_with(level, &crate::game_rules())
    }

    pub fn to_next_level(&self, level: u8) -> u64 {
        self.to_next_level_with(level, &crate::game_rules())
    }

    /// XP required per level in `build_scaled` mode, scaled by character creation points
    /// and racial XP multiplier.
    pub fn xp_per_level_for_character(cp: u16, race_xp_mult: f64, rules: &crate::GameRules) -> u64 {
        let p = &rules.progression;
        let extra_cp = cp.saturating_sub(p.base_creation_points) as f64;
        let cp_mult = (1.0 + extra_cp * p.creation_point_xp_step_percent).max(0.1);
        let race_mult = race_xp_mult.max(0.1);
        ((p.base_xp_per_level as f64) * cp_mult * race_mult)
            .round()
            .max(1.0) as u64
    }

    /// Cumulative XP anchor for `level`, honoring `xp_mode` (`"build_scaled"` or `"curve"`).
    pub fn for_level_for_character(
        level: u8,
        cp: u16,
        race_xp_mult: f64,
        rules: &crate::GameRules,
    ) -> u64 {
        if rules.progression.xp_mode == "build_scaled" {
            let per_level = Self::xp_per_level_for_character(cp, race_xp_mult, rules);
            (level.saturating_sub(1) as u64).saturating_mul(per_level)
        } else {
            Self::for_level_with(level, rules)
        }
    }

    /// XP needed to advance from `level` to `level + 1`, honoring `xp_mode`.
    /// Note: `award_xp` and `apply_class_progression` subtract this threshold on level-up.
    pub fn for_next_level_for_character(
        level: u8,
        cp: u16,
        race_xp_mult: f64,
        rules: &crate::GameRules,
    ) -> u64 {
        if rules.progression.xp_mode == "build_scaled" {
            Self::xp_per_level_for_character(cp, race_xp_mult, rules)
        } else {
            Self::for_next_level_with(level, rules)
        }
    }

    /// Remaining XP required to advance from `level` to `level + 1`, honoring `xp_mode`.
    pub fn to_next_level_for_character(
        &self,
        level: u8,
        cp: u16,
        race_xp_mult: f64,
        rules: &crate::GameRules,
    ) -> u64 {
        if level >= rules.progression.max_level {
            return 0;
        }
        Self::for_next_level_for_character(level, cp, race_xp_mult, rules).saturating_sub(self.0)
    }

    /// Resolve `(creation_points, race_xp_multiplier)` for `entity`, matching
    /// `award_xp`, `score`, and prompt `%X`.
    pub fn character_xp_params(
        world: &crate::World,
        entity: Entity,
        templates: Option<&crate::templates::TemplateRegistry>,
        rules: &crate::GameRules,
    ) -> (u16, f64) {
        let cp = world
            .query_one::<&crate::LearnedGroups>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|lg| lg.creation_points))
            .filter(|&c| c > 0)
            .unwrap_or(rules.progression.base_creation_points);
        let race_xp_mult = world
            .query_one::<&Race>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()))
            .and_then(|rid| templates.and_then(|t| t.get_race(&rid).map(|r| r.xp_multiplier)))
            .unwrap_or(1.0);
        (cp, race_xp_mult)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum AccessLevel {
    Player,
    Builder,
    Immortal,
    God,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Immortal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wizin(pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolyLight;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switched {
    pub original_entity: Entity,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct ClassEntry {
    pub id: String,
    pub level: u8,
    pub is_favored: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default, PartialEq, Eq)]
pub struct MultiClassInfo {
    pub classes: Vec<ClassEntry>,
}

impl MultiClassInfo {
    pub fn new() -> Self {
        MultiClassInfo {
            classes: Vec::new(),
        }
    }

    pub fn total_level(&self) -> u8 {
        self.classes
            .iter()
            .fold(0u8, |acc, c| acc.saturating_add(c.level))
    }

    pub fn has_class(&self, class_id: &str) -> bool {
        self.classes.iter().any(|c| c.id == class_id)
    }

    pub fn class_level(&self, class_id: &str) -> u8 {
        self.classes
            .iter()
            .find(|c| c.id == class_id)
            .map(|c| c.level)
            .unwrap_or(0)
    }

    pub fn add_class(&mut self, class_id: String, level: u8, is_favored: bool) {
        if !self.has_class(&class_id) {
            self.classes.push(ClassEntry {
                id: class_id,
                level,
                is_favored,
            });
        }
    }

    pub fn advance_class(&mut self, class_id: &str) {
        if let Some(entry) = self.classes.iter_mut().find(|c| c.id == class_id) {
            entry.level = entry.level.saturating_add(1);
        }
    }

    pub fn xp_penalty_multiplier(&self) -> f32 {
        let non_favored_count = self.classes.iter().filter(|c| !c.is_favored).count();
        if non_favored_count <= 1 {
            1.0
        } else {
            let p = &crate::game_rules().progression;
            let penalty = (non_favored_count - 1) as f32 * p.multiclass_xp_penalty_per_class;
            (1.0 - penalty).max(p.multiclass_xp_min_multiplier)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attributes_default() {
        let a = Attributes::default();
        assert_eq!(a.strength, 10);
        assert_eq!(a.dexterity, 10);
        assert_eq!(a.intelligence, 10);
        assert_eq!(a.wisdom, 10);
        assert_eq!(a.constitution, 10);
        assert_eq!(a.charisma, 10);
    }

    #[test]
    fn test_attributes_clamp() {
        let a = Attributes::new(100, 1, 10, 10, 10, 10);
        assert_eq!(a.strength, Attributes::MAX);
        assert_eq!(a.dexterity, Attributes::MIN);
    }

    #[test]
    fn test_experience_for_level() {
        assert_eq!(Experience::for_level(1), 100);
        assert_eq!(Experience::for_level(2), 800);
        assert_eq!(Experience::for_level(10), 100_000);
    }

    #[test]
    fn test_experience_to_next_level() {
        let xp = Experience(0);
        assert_eq!(xp.to_next_level(1), 800); // 800 - 0
        let xp = Experience(400);
        assert_eq!(xp.to_next_level(1), 400); // 800 - 400
        let xp = Experience(100);
        assert_eq!(xp.to_next_level(1), 700); // 800 - 100
        // Already past threshold
        let xp = Experience(900);
        assert_eq!(xp.to_next_level(1), 0); // saturated at 0
    }

    #[test]
    fn test_player_default_prompt() {
        let p = Player::new(42);
        assert_eq!(p.account_id, 42);
        assert_eq!(p.prompt, None);
    }

    #[test]
    fn test_player_can_be_resurrected() {
        let mut p = Player::new(42);
        assert!(p.can_be_resurrected());
        p.no_resurrect = true;
        assert!(!p.can_be_resurrected());
    }

    #[test]
    fn test_name_new() {
        let n = Name::new("Alice");
        assert_eq!(n.as_str(), "Alice");
    }

    #[test]
    fn test_bank_account_default() {
        let b = BankAccount::default();
        assert_eq!(b.0, 0);
    }

    #[test]
    fn test_bank_account_new() {
        let b = BankAccount::new(500);
        assert_eq!(b.0, 500);
    }

    #[test]
    fn test_name_default() {
        let n = Name::default();
        assert_eq!(n.as_str(), "Adventurer");
    }

    #[test]
    fn test_name_display() {
        let n = Name::new("Bob");
        assert_eq!(format!("{n}"), "Bob");
    }

    #[test]
    fn test_name_from_string() {
        let n: Name = "Charlie".to_string().into();
        assert_eq!(n.as_str(), "Charlie");
    }

    #[test]
    fn test_name_from_str() {
        let n: Name = "Diana".into();
        assert_eq!(n.as_str(), "Diana");
    }

    #[test]
    fn test_name_deref() {
        let n = Name::new("Eve");
        assert_eq!(n.len(), 3);
        assert!(n.starts_with("E"));
    }

    // ── Wallet tests ──

    #[test]
    fn test_wallet_new() {
        let w = Wallet::new(50, 2, 1, 0);
        assert_eq!(w.copper, 50);
        assert_eq!(w.silver, 2);
        assert_eq!(w.gold, 1);
        assert_eq!(w.platinum, 0);
    }

    #[test]
    fn test_wallet_total_copper() {
        let w = Wallet::new(50, 2, 1, 0);
        // 50 + 2*100 + 1*100*100 = 50 + 200 + 10_000 = 10_250
        assert_eq!(w.total_copper(), 10_250);
    }

    #[test]
    fn test_wallet_add() {
        let mut w1 = Wallet::new(50, 2, 0, 0);
        let w2 = Wallet::new(50, 0, 1, 0);
        w1.add(&w2);
        assert_eq!(w1.copper, 100);
        assert_eq!(w1.silver, 2);
        assert_eq!(w1.gold, 1);
    }

    #[test]
    fn test_wallet_deduct_simple() {
        let mut w = Wallet::new(100, 0, 0, 0);
        assert!(w.deduct_copper(30));
        assert_eq!(w.copper, 70);
    }

    #[test]
    fn test_wallet_deduct_breaks_denominations() {
        let mut w = Wallet::new(0, 1, 0, 0);
        assert!(w.deduct_copper(50));
        // 100 - 50 = 50 copper
        assert_eq!(w.copper, 50);
        assert_eq!(w.silver, 0);
    }

    #[test]
    fn test_wallet_deduct_insufficient() {
        let mut w = Wallet::new(50, 0, 0, 0);
        assert!(!w.deduct_copper(100));
        assert_eq!(w.copper, 50);
    }

    // ── Alignment tests ──

    #[test]
    fn test_alignment_is_valid() {
        assert!(Alignment::is_valid("lawful_good"));
        assert!(Alignment::is_valid("true_neutral"));
        assert!(Alignment::is_valid("chaotic_evil"));
        assert!(!Alignment::is_valid("good"));
        assert!(!Alignment::is_valid(""));
    }

    #[test]
    fn test_alignment_default() {
        let a = Alignment::default();
        assert_eq!(a.0, "true_neutral");
    }

    // ── Aliases tests ──

    #[test]
    fn test_aliases_default_empty() {
        let a = Aliases::default();
        assert!(a.0.is_empty());
    }

    #[test]
    fn test_aliases_set_and_resolve_case_insensitive() {
        let mut a = Aliases::default();
        a.set("GC", "gtell");
        assert_eq!(a.resolve("gc"), Some("gtell"));
        assert_eq!(a.resolve("GC"), Some("gtell"));
        assert!(a.contains("gc"));
        assert!(a.contains("GC"));
    }

    #[test]
    fn test_aliases_set_overwrites_case_insensitive() {
        let mut a = Aliases::default();
        a.set("gc", "gtell");
        a.set("GC", "say");
        assert_eq!(a.0.len(), 1);
        assert_eq!(a.resolve("gc"), Some("say"));
    }

    #[test]
    fn test_aliases_remove_case_insensitive() {
        let mut a = Aliases::default();
        a.set("gc", "gtell");
        assert_eq!(a.remove("GC"), Some("gtell".to_string()));
        assert!(!a.contains("gc"));
        assert_eq!(a.remove("gc"), None);
    }

    #[test]
    fn test_aliases_resolve_missing() {
        let mut a = Aliases::default();
        a.set("l", "look");
        assert_eq!(a.resolve("x"), None);
    }

    #[test]
    fn test_all_alignments_count() {
        assert_eq!(Alignment::ALL.len(), 9);
    }

    #[test]
    fn test_description_default() {
        let d = Description::default();
        assert_eq!(d.0, "");
    }

    #[test]
    fn test_overflow_safe_level_and_wallet() {
        let xp = Experience(0);
        assert_eq!(xp.to_next_level(u8::MAX), 0);
        assert!(Experience::for_next_level(u8::MAX) > 0);

        let mut mc = MultiClassInfo::new();
        mc.add_class("warrior".to_string(), 200, true);
        mc.add_class("mage".to_string(), 100, false);
        assert_eq!(mc.total_level(), u8::MAX);
        let mut max_mc = MultiClassInfo::new();
        max_mc.add_class("warrior".to_string(), u8::MAX, true);
        max_mc.advance_class("warrior");
        assert_eq!(max_mc.class_level("warrior"), u8::MAX);

        let w = Wallet::new(u64::MAX, u64::MAX, u64::MAX, u64::MAX);
        assert_eq!(w.total_copper(), u64::MAX);
    }
}
