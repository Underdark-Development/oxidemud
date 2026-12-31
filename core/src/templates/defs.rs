use crate::components::CombatStats;
use crate::dice::DiceRoll;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;

// ---------------------------------------------------------------------------
// Dice roll helper for TOML — stored as string, parsed at use time
// ---------------------------------------------------------------------------

/// Custom deserialize for dice notation strings like "2d6" or "2d8+3".
/// Accepts a plain string in TOML: `dice = "2d6+3"`
#[derive(Debug, Clone, Serialize)]
pub struct DiceString(pub String);

impl DiceString {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for DiceString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        // Validate at parse time using DiceRoll parser
        if DiceRoll::from_str(&s).is_err() {
            return Err(serde::de::Error::custom(format!(
                "invalid dice notation: {s:?} — expected format like \"2d6\" or \"2d8+3\""
            )));
        }
        Ok(DiceString(s))
    }
}

// ---------------------------------------------------------------------------
// Race template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceAttributes {
    #[serde(default = "default_stat")]
    pub strength: u8,
    #[serde(default = "default_stat")]
    pub dexterity: u8,
    #[serde(default = "default_stat")]
    pub intelligence: u8,
    #[serde(default = "default_stat")]
    pub wisdom: u8,
    #[serde(default = "default_stat")]
    pub constitution: u8,
    #[serde(default = "default_stat")]
    pub charisma: u8,
}

impl Default for RaceAttributes {
    fn default() -> Self {
        RaceAttributes {
            strength: 10,
            dexterity: 10,
            intelligence: 10,
            wisdom: 10,
            constitution: 10,
            charisma: 10,
        }
    }
}

const fn default_stat() -> u8 {
    10
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenderPronouns {
    pub subject: String,
    pub object: String,
    pub possessive: String,
}

impl Default for GenderPronouns {
    fn default() -> Self {
        GenderPronouns {
            subject: "they".into(),
            object: "them".into(),
            possessive: "their".into(),
        }
    }
}

pub fn default_genders() -> Vec<String> {
    vec!["male".into(), "female".into(), "neutral".into()]
}

fn default_height_min() -> u8 {
    54
}

fn default_height_max() -> u8 {
    80
}

fn default_weight_min() -> u16 {
    90
}

fn default_weight_max() -> u16 {
    350
}

fn default_allowed_builds() -> Vec<String> {
    vec![
        "slim".into(),
        "average".into(),
        "athletic".into(),
        "stocky".into(),
    ]
}

fn default_allowed_hair_colors() -> Vec<String> {
    vec![
        "black".into(),
        "brown".into(),
        "blonde".into(),
        "red".into(),
        "white".into(),
        "gray".into(),
    ]
}

fn default_allowed_eye_colors() -> Vec<String> {
    vec![
        "brown".into(),
        "blue".into(),
        "green".into(),
        "hazel".into(),
        "gray".into(),
    ]
}

fn default_allowed_skin_tones() -> Vec<String> {
    vec![
        "fair".into(),
        "light".into(),
        "olive".into(),
        "tan".into(),
        "brown".into(),
        "dark".into(),
    ]
}

fn pick_effective_default(explicit: Option<&str>, allowed: &[String], preferred: &str) -> String {
    if let Some(val) = explicit {
        return allowed
            .iter()
            .find(|a| a.eq_ignore_ascii_case(val))
            .cloned()
            .unwrap_or_else(|| val.to_string());
    }
    allowed
        .iter()
        .find(|a| a.eq_ignore_ascii_case(preferred))
        .or_else(|| allowed.first())
        .cloned()
        .unwrap_or_else(|| preferred.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppearanceBounds {
    #[serde(default = "default_height_min")]
    pub height_min: u8,
    #[serde(default = "default_height_max")]
    pub height_max: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_default: Option<u8>,
    #[serde(default = "default_weight_min")]
    pub weight_min: u16,
    #[serde(default = "default_weight_max")]
    pub weight_max: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_default: Option<u16>,
    #[serde(default = "default_allowed_builds")]
    pub allowed_builds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_hair_styles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair_style_default: Option<String>,
    #[serde(default = "default_allowed_hair_colors")]
    pub allowed_hair_colors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair_color_default: Option<String>,
    #[serde(default = "default_allowed_eye_colors")]
    pub allowed_eye_colors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eye_color_default: Option<String>,
    #[serde(default = "default_allowed_skin_tones")]
    pub allowed_skin_tones: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_tone_default: Option<String>,
}

impl Default for AppearanceBounds {
    fn default() -> Self {
        AppearanceBounds {
            height_min: default_height_min(),
            height_max: default_height_max(),
            height_default: None,
            weight_min: default_weight_min(),
            weight_max: default_weight_max(),
            weight_default: None,
            allowed_builds: default_allowed_builds(),
            build_default: None,
            allowed_hair_styles: Vec::new(),
            hair_style_default: None,
            allowed_hair_colors: default_allowed_hair_colors(),
            hair_color_default: None,
            allowed_eye_colors: default_allowed_eye_colors(),
            eye_color_default: None,
            allowed_skin_tones: default_allowed_skin_tones(),
            skin_tone_default: None,
        }
    }
}

impl AppearanceBounds {
    /// Effective default height in inches, clamped to `height_min..=height_max`.
    pub fn effective_height_default(&self) -> u8 {
        let lo = self.height_min.min(self.height_max);
        let hi = self.height_min.max(self.height_max);
        self.height_default
            .map(|h| h.clamp(lo, hi))
            .unwrap_or(((lo as u16 + hi as u16) / 2) as u8)
    }

    /// Effective default weight in pounds, clamped to `weight_min..=weight_max`.
    pub fn effective_weight_default(&self) -> u16 {
        let lo = self.weight_min.min(self.weight_max);
        let hi = self.weight_min.max(self.weight_max);
        self.weight_default
            .map(|w| w.clamp(lo, hi))
            .unwrap_or(((lo as u32 + hi as u32) / 2) as u16)
    }

    /// Effective default build string.
    pub fn effective_build_default(&self) -> String {
        pick_effective_default(
            self.build_default.as_deref(),
            &self.allowed_builds,
            "average",
        )
    }

    /// Effective default hair style string.
    pub fn effective_hair_style_default(&self) -> String {
        if let Some(val) = self.hair_style_default.as_deref() {
            return self
                .allowed_hair_styles
                .iter()
                .find(|a| a.eq_ignore_ascii_case(val))
                .cloned()
                .unwrap_or_else(|| val.to_string());
        }
        self.allowed_hair_styles
            .first()
            .cloned()
            .unwrap_or_else(|| "short".to_string())
    }

    /// Effective default hair color string.
    pub fn effective_hair_color_default(&self) -> String {
        pick_effective_default(
            self.hair_color_default.as_deref(),
            &self.allowed_hair_colors,
            "brown",
        )
    }

    /// Effective default eye color string.
    pub fn effective_eye_color_default(&self) -> String {
        pick_effective_default(
            self.eye_color_default.as_deref(),
            &self.allowed_eye_colors,
            "brown",
        )
    }

    /// Effective default skin tone string.
    pub fn effective_skin_tone_default(&self) -> String {
        pick_effective_default(
            self.skin_tone_default.as_deref(),
            &self.allowed_skin_tones,
            "fair",
        )
    }
}

/// Configurable unarmed/barehand attack definition for races and mobs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UnarmedAttackDef {
    #[serde(default = "default_unarmed_damage")]
    pub damage: String,
    #[serde(default = "default_unarmed_damage_type")]
    pub damage_type: String,
    #[serde(default = "default_unarmed_verb_first")]
    pub verb_first: String,
    #[serde(default = "default_unarmed_verb_third")]
    pub verb_third: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

fn default_unarmed_damage() -> String {
    "1d4".to_string()
}

fn default_unarmed_damage_type() -> String {
    "bludgeon".to_string()
}

fn default_unarmed_verb_first() -> String {
    "punch".to_string()
}

fn default_unarmed_verb_third() -> String {
    "punches".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub attributes: RaceAttributes,
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_alignments: Vec<String>,
    #[serde(default)]
    pub racial_abilities: Vec<String>,
    #[serde(default)]
    pub allowed_genders: HashMap<String, GenderPronouns>,
    #[serde(default)]
    pub appearance_bounds: AppearanceBounds,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_min: Option<u16>,
    #[serde(default = "default_age")]
    pub age_default: u16,
    #[serde(default = "default_age_max")]
    pub age_max: u16,
    #[serde(default = "default_xp_multiplier")]
    pub xp_multiplier: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unarmed_attack: Option<UnarmedAttackDef>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

impl RaceTemplate {
    /// Minimum selectable starting age (falls back to `age_default` when `age_min` is omitted).
    pub fn effective_age_min(&self) -> u16 {
        self.age_min.unwrap_or(self.age_default)
    }
}

const fn default_xp_multiplier() -> f64 {
    1.0
}

const fn default_age() -> u16 {
    20
}

const fn default_age_max() -> u16 {
    100
}

// ---------------------------------------------------------------------------
// Class template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClassAttributeMods {
    #[serde(default)]
    pub strength: i8,
    #[serde(default)]
    pub dexterity: i8,
    #[serde(default)]
    pub intelligence: i8,
    #[serde(default)]
    pub wisdom: i8,
    #[serde(default)]
    pub constitution: i8,
    #[serde(default)]
    pub charisma: i8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WalletAmount {
    #[serde(default)]
    pub copper: u64,
    #[serde(default)]
    pub silver: u64,
    #[serde(default)]
    pub gold: u64,
    #[serde(default)]
    pub platinum: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PrestigeGate {
    #[serde(default)]
    pub requires_class: HashMap<String, u8>,
    #[serde(default)]
    pub requires_skills: HashMap<String, u16>,
    pub requires_race: Option<String>,
    pub requires_alignment: Option<String>,
    pub requires_quest: Option<String>,
    pub requires_faction: Option<String>,
    pub requires_level: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub prestige: bool,
    #[serde(default)]
    pub prestige_gate: Option<PrestigeGate>,
    #[serde(default = "default_hit_die")]
    pub hit_die: u8,
    #[serde(default)]
    pub attribute_mods: ClassAttributeMods,
    #[serde(default = "default_bab")]
    pub bab: String,
    #[serde(default = "default_save_progression")]
    pub fort_save: String,
    #[serde(default = "default_save_progression")]
    pub ref_save: String,
    #[serde(default = "default_save_progression")]
    pub will_save: String,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub allowed_alignments: Vec<String>,
    #[serde(default)]
    pub auto_skills: Vec<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
    #[serde(default)]
    pub skill_pool: Vec<String>,
    #[serde(default = "default_starting_skill_slots")]
    pub starting_skill_slots: u8,
    #[serde(default)]
    pub starting_items: Vec<String>,
    #[serde(default)]
    pub starting_gold: WalletAmount,
    #[serde(default = "default_deity_policy")]
    pub deity_policy: DeityPolicy,
    #[serde(default)]
    pub base_groups: Vec<String>,
    #[serde(default)]
    pub default_groups: Vec<String>,
    #[serde(default)]
    pub allowed_groups: Vec<String>,
    #[serde(default)]
    pub default_skills: Vec<String>,
    #[serde(default = "default_creation_points")]
    pub creation_points: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_gain_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_gain_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_gain_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_gain_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamina_gain_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamina_gain_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_hp: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_mana: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_stamina: Option<u16>,
}

impl ClassTemplate {
    pub fn uses_skill_groups(&self) -> bool {
        !self.base_groups.is_empty()
            || !self.default_groups.is_empty()
            || !self.allowed_groups.is_empty()
    }

    pub fn calculate_combat_stats(&self, level: u8) -> CombatStats {
        let bab = match self.bab.as_str() {
            "full" => level as i32,
            "medium" => ((level as i32) * 3) / 4,
            "poor" => (level as i32) / 2,
            _ => 0,
        };
        let fort = match self.fort_save.as_str() {
            "good" => 2 + (level as i32) / 2,
            "poor" => (level as i32) / 3,
            _ => 0,
        };
        let reflex = match self.ref_save.as_str() {
            "good" => 2 + (level as i32) / 2,
            "poor" => (level as i32) / 3,
            _ => 0,
        };
        let will = match self.will_save.as_str() {
            "good" => 2 + (level as i32) / 2,
            "poor" => (level as i32) / 3,
            _ => 0,
        };
        CombatStats {
            base_attack_bonus: bab,
            fort_save: fort,
            ref_save: reflex,
            will_save: will,
        }
    }
}

const fn default_starting_skill_slots() -> u8 {
    3
}

const fn default_creation_points() -> u16 {
    40
}

const fn default_starting_rank() -> u16 {
    1
}

// ---------------------------------------------------------------------------
// Skill / Spell Group template (ROM 2.4)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillGroupKind {
    #[default]
    SkillGroup,
    SpellSchool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillGroupEntry {
    pub skill_id: String,
    pub level: u8,
    #[serde(default)]
    pub class_levels: HashMap<String, u8>,
    #[serde(default = "default_starting_rank")]
    pub starting_rank: u16,
}

impl SkillGroupEntry {
    pub fn unlock_level_for_class(&self, class_id: &str) -> u8 {
        self.class_levels
            .get(class_id)
            .copied()
            .unwrap_or(self.level)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillGroupDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: SkillGroupKind,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub class_costs: HashMap<String, u16>,
    #[serde(default)]
    pub entries: Vec<SkillGroupEntry>,
}

impl SkillGroupDef {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: SkillGroupKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            description: String::new(),
            class_costs: HashMap::new(),
            entries: Vec::new(),
        }
    }

    pub fn cp_cost_for_class(&self, class_id: &str) -> Option<u16> {
        self.class_costs.get(class_id).copied()
    }
}

const fn default_hit_die() -> u8 {
    8
}

fn default_bab() -> String {
    "poor".to_string()
}

fn default_save_progression() -> String {
    "poor".to_string()
}

fn default_deity_policy() -> DeityPolicy {
    DeityPolicy::Any
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeityPolicy {
    Any,
    None,
    Required,
    Subset(Vec<String>),
}

impl<'de> Deserialize<'de> for DeityPolicy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct DeityPolicyVisitor;
        impl<'de> serde::de::Visitor<'de> for DeityPolicyVisitor {
            type Value = DeityPolicy;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter
                    .write_str("a string ('any', 'none', 'required') or a map with a 'subset' key")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "any" => Ok(DeityPolicy::Any),
                    "none" => Ok(DeityPolicy::None),
                    "required" => Ok(DeityPolicy::Required),
                    _ => Err(serde::de::Error::custom(format!(
                        "invalid deity policy string: {}",
                        value
                    ))),
                }
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut subset = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key == "subset" {
                        subset = Some(map.next_value::<Vec<String>>()?);
                    } else {
                        let _ = map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                if let Some(list) = subset {
                    Ok(DeityPolicy::Subset(list))
                } else {
                    Err(serde::de::Error::custom(
                        "missing 'subset' key for deity policy",
                    ))
                }
            }
        }

        deserializer.deserialize_any(DeityPolicyVisitor)
    }
}

impl Serialize for DeityPolicy {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            DeityPolicy::Any => serializer.serialize_str("any"),
            DeityPolicy::None => serializer.serialize_str("none"),
            DeityPolicy::Required => serializer.serialize_str("required"),
            DeityPolicy::Subset(list) => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("subset", list)?;
                map.end()
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PrayerEffect {
    pub buff_id: String,
    pub duration_secs: u64,
    pub cooldown_secs: u64,
    pub description: String,
    #[serde(default)]
    pub restore_hp_percent: f32,
    #[serde(default)]
    pub restore_mana_percent: f32,
    #[serde(default)]
    pub restore_stamina_percent: f32,
    #[serde(default)]
    pub restore_hp_flat: i32,
    #[serde(default)]
    pub restore_mana_flat: u16,
    #[serde(default)]
    pub restore_stamina_flat: u16,
    #[serde(default)]
    pub messages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeityTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub alignment: Option<String>,
    pub symbol: String,
    pub favored_weapon: Option<String>,
    #[serde(default)]
    pub tenets: Vec<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_alignments: Vec<String>,
    pub prayer_effect: Option<PrayerEffect>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestDef {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub level_requirement: u8,
    #[serde(default)]
    pub repeatable: bool,
    #[serde(default)]
    pub auto_complete: bool,
    pub giver_npc: Option<String>,
    pub turn_in_npc: Option<String>,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    pub objectives: Vec<QuestObjective>,
    pub rewards: QuestRewards,
    #[serde(default)]
    pub scripts: Option<QuestScripts>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type")]
pub enum QuestObjective {
    Kill { mob: String, count: u32 },
    Gather { item: String, count: u32 },
    Deliver { item: String, npc: String },
    Explore { room: String },
    Talk { npc: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuestRewards {
    #[serde(default)]
    pub xp: u64,
    #[serde(default)]
    pub gold: u64,
    #[serde(default)]
    pub items: Vec<QuestRewardItem>,
    #[serde(default)]
    pub faction: Vec<QuestRewardFaction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestRewardItem {
    pub item_template_id: String,
    #[serde(default = "default_reward_count")]
    pub count: u32,
}

fn default_reward_count() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestRewardFaction {
    pub faction_id: String,
    pub amount: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuestScripts {
    pub on_accept: Option<String>,
    pub on_update: Option<String>,
    pub on_complete: Option<String>,
}

// ---------------------------------------------------------------------------
// Faction template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactionDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub starting_standing: i32,
    #[serde(default = "default_min_standing")]
    pub min_standing: i32,
    #[serde(default = "default_max_standing")]
    pub max_standing: i32,
    pub ranks: Vec<FactionRank>,
    #[serde(default)]
    pub relationships: HashMap<String, f32>,
    pub aggro_below: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactionRank {
    pub name: String,
    pub threshold: i32,
}

fn default_min_standing() -> i32 {
    -10000
}

fn default_max_standing() -> i32 {
    10000
}

impl FactionDef {
    pub fn get_rank(&self, standing: i32) -> String {
        let mut best_rank = "Neutral".to_string();
        let mut max_threshold = i32::MIN;

        for rank in &self.ranks {
            if standing >= rank.threshold && rank.threshold >= max_threshold {
                best_rank = rank.name.clone();
                max_threshold = rank.threshold;
            }
        }
        best_rank
    }
}

// ---------------------------------------------------------------------------
// Recipe template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub station: Option<String>,
    pub skill_requirement: Option<RecipeSkillReq>,
    pub difficulty: u32,
    pub materials: Vec<RecipeMaterial>,
    pub result: RecipeResult,
    pub success_chance: u8,
    #[serde(default)]
    pub quality_scaling: bool,
    pub script: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeSkillReq {
    pub id: String,
    pub rank: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeMaterial {
    pub template_id: String,
    pub quantity: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeResult {
    pub template_id: String,
    pub quantity: u32,
}

// ---------------------------------------------------------------------------
// Stance template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StanceDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub ac_bonus: i8,
    #[serde(default)]
    pub attack_penalty: i8,
    #[serde(default)]
    pub damage_bonus: i8,
    #[serde(default)]
    pub ac_penalty: i8,
    #[serde(default = "default_min_level")]
    pub min_level: u8,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

const fn default_min_level() -> u8 {
    1
}

// ---------------------------------------------------------------------------
// Item template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponDef {
    pub damage: DiceString,
    pub damage_type: String,
    #[serde(default = "default_weapon_speed")]
    pub speed: f32,
    #[serde(default = "default_weapon_range")]
    pub range: String,
    #[serde(default = "default_weapon_hands")]
    pub hands: String,
}

fn default_weapon_speed() -> f32 {
    2.5
}

fn default_weapon_hands() -> String {
    "one_hand".to_string()
}

fn default_weapon_range() -> String {
    "melee".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentDef {
    pub slot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRequirement {
    pub id: String,
    #[serde(default)]
    pub level: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerDef {
    pub event: String,
    #[serde(default)]
    pub chance: u8,
    /// Skill/spell to cast when the trigger fires. Optional for script-driven
    /// triggers (`script` set) where the script performs its own effects.
    #[serde(default)]
    pub cast: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetMembership {
    pub id: String,
    pub piece_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsumableDef {
    #[serde(default)]
    pub kind: String,
    #[serde(default = "default_one_u16")]
    pub charges: u16,
    #[serde(default = "default_one_u16")]
    pub max_charges: u16,
    #[serde(default)]
    pub effect_script: Option<String>,
    #[serde(default)]
    pub restore_health: i32,
    #[serde(default)]
    pub restore_mana: i32,
    #[serde(default)]
    pub restore_stamina: i32,
    #[serde(default)]
    pub depleted_template: Option<String>,
    #[serde(default)]
    pub replenishable: bool,
    #[serde(default)]
    pub liquid_type: Option<String>,
}

fn default_one_u16() -> u16 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerDef {
    #[serde(default)]
    pub capacity_weight: f32,
    #[serde(default)]
    pub max_items: u16,
    #[serde(default)]
    pub weight_reduction_pct: u8,
    #[serde(default)]
    pub is_drink_container: bool,
    #[serde(default)]
    pub liquid_type: Option<String>,
    #[serde(default)]
    pub liquid_charges: u16,
    #[serde(default)]
    pub max_liquid_charges: u16,
    #[serde(default)]
    pub is_closed: bool,
    #[serde(default)]
    pub is_locked: bool,
    #[serde(default)]
    pub key_template_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArmorDef {
    #[serde(default)]
    pub base: i32,
    #[serde(default)]
    pub bonus: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DurabilityDef {
    pub max: u16,
    #[serde(default = "default_decay_rate")]
    pub decay_rate: f32,
}

fn default_decay_rate() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub item_type: String,
    #[serde(default)]
    pub subtype: String,
    /// Rarity tier (drop rates, affix budget, display color). Values:
    /// common, uncommon, rare, epic, legendary, artifact.
    #[serde(default = "default_rarity")]
    pub rarity: String,
    /// Craftsmanship quality (flavor/price modifier). Values: poor, standard,
    /// fine, masterwork. Distinct from `rarity` — a masterwork common item and
    /// a shoddy rare item are both valid.
    #[serde(default = "default_item_quality")]
    pub quality: String,
    #[serde(default)]
    pub level_requirement: u8,
    #[serde(default)]
    pub weight: f32,
    #[serde(default)]
    pub value: u64,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub allowed_alignments: Vec<String>,
    #[serde(default)]
    pub requires_skill: Option<SkillRequirement>,
    #[serde(default)]
    pub weapon: Option<WeaponDef>,
    #[serde(default)]
    pub armor: Option<ArmorDef>,
    #[serde(default)]
    pub equipment: Option<EquipmentDef>,
    #[serde(default)]
    pub set: Option<SetMembership>,
    #[serde(default)]
    pub consumable: Option<ConsumableDef>,
    #[serde(default)]
    pub container: Option<ContainerDef>,
    #[serde(default)]
    pub durability: Option<DurabilityDef>,
    #[serde(default)]
    pub triggers: Vec<TriggerDef>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

fn default_rarity() -> String {
    "common".to_string()
}

fn default_item_quality() -> String {
    "standard".to_string()
}

// ---------------------------------------------------------------------------
// Mob template
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthBounds {
    pub current: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobEquipmentEntry {
    pub template_id: String,
    pub slot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountRange {
    #[serde(default = "default_count_min")]
    pub min: u8,
    #[serde(default = "default_count_max")]
    pub max: u8,
}

const fn default_count_min() -> u8 {
    1
}

const fn default_count_max() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LootEntry {
    #[serde(default)]
    pub item: String,
    #[serde(default)]
    pub treasure_class: Option<String>,
    #[serde(default)]
    pub count: Option<CountRange>,
    #[serde(default = "default_chance")]
    pub chance: u8,
}

const fn default_chance() -> u8 {
    100
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LootTable {
    #[serde(default)]
    pub entries: Vec<LootEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobSkillEntry {
    pub id: String,
    #[serde(default)]
    pub level: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptHookEntry {
    pub event: String,
    pub script: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobFactionEntry {
    pub faction_id: String,
    #[serde(default)]
    pub standing: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobKillFactionImpact {
    pub faction_id: String,
    pub amount: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "MobTemplateRaw")]
pub struct MobTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub short_desc: String,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub attributes: RaceAttributes,
    pub health: HealthBounds,
    #[serde(default)]
    pub armor: i32,
    #[serde(default)]
    pub damage: Option<String>,
    #[serde(default)]
    pub damage_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unarmed_attack: Option<UnarmedAttackDef>,
    #[serde(default)]
    pub race: Option<String>,
    #[serde(default = "default_size")]
    pub size: String,
    #[serde(default)]
    pub equipment: Vec<MobEquipmentEntry>,
    #[serde(default)]
    pub xp_value: u64,
    #[serde(default)]
    pub loot: LootTable,
    #[serde(default = "default_ai_mode")]
    pub ai_mode: String,
    #[serde(default)]
    pub patrol_route: Vec<String>,
    #[serde(default)]
    pub wander_rooms: Vec<String>,
    #[serde(default)]
    pub wander_area: bool,
    #[serde(default)]
    pub aggro_range: u32,
    #[serde(default)]
    pub aggro_players: bool,
    #[serde(default)]
    pub aggro_mobs: bool,
    #[serde(default)]
    pub aggro_race: Vec<String>,
    #[serde(default)]
    pub factions: Vec<MobFactionEntry>,
    #[serde(default)]
    pub aggro_factions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_aggro_threshold: Option<i32>,
    #[serde(default)]
    pub kill_impacts_faction: bool,
    #[serde(default = "default_true")]
    pub kill_faction_propagate: bool,
    #[serde(default)]
    pub kill_faction_impacts: Vec<MobKillFactionImpact>,
    #[serde(default)]
    pub trainer_types: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub skills: Vec<MobSkillEntry>,
    #[serde(default)]
    pub shop: Option<String>,
    #[serde(default)]
    pub friendly: bool,
    #[serde(default)]
    pub banker: bool,
    #[serde(default)]
    pub scripts: Vec<ScriptHookEntry>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

/// Intermediate deserialization shape that accepts both the new multi-faction
/// schema and legacy single-field `faction` / `faction_standing` TOML files.
#[derive(Deserialize)]
struct MobTemplateRaw {
    id: String,
    name: String,
    description: String,
    #[serde(default)]
    short_desc: String,
    #[serde(default)]
    level: u8,
    #[serde(default)]
    attributes: RaceAttributes,
    health: HealthBounds,
    #[serde(default)]
    armor: i32,
    #[serde(default)]
    damage: Option<String>,
    #[serde(default)]
    damage_type: Option<String>,
    #[serde(default)]
    unarmed_attack: Option<UnarmedAttackDef>,
    #[serde(default)]
    race: Option<String>,
    #[serde(default = "default_size")]
    size: String,
    #[serde(default)]
    equipment: Vec<MobEquipmentEntry>,
    #[serde(default)]
    xp_value: u64,
    #[serde(default)]
    loot: LootTable,
    #[serde(default = "default_ai_mode")]
    ai_mode: String,
    #[serde(default)]
    patrol_route: Vec<String>,
    #[serde(default)]
    wander_rooms: Vec<String>,
    #[serde(default)]
    wander_area: bool,
    #[serde(default)]
    aggro_range: u32,
    #[serde(default)]
    aggro_players: bool,
    #[serde(default)]
    aggro_mobs: bool,
    #[serde(default)]
    aggro_race: Vec<String>,
    #[serde(default)]
    factions: Vec<MobFactionEntry>,
    #[serde(default)]
    faction: Option<String>,
    #[serde(default)]
    faction_standing: i32,
    #[serde(default)]
    aggro_factions: Vec<String>,
    #[serde(default)]
    faction_aggro_threshold: Option<i32>,
    #[serde(default)]
    kill_impacts_faction: Option<bool>,
    #[serde(default = "default_true")]
    kill_faction_propagate: bool,
    #[serde(default)]
    kill_faction_impacts: Vec<MobKillFactionImpact>,
    #[serde(default)]
    trainer_types: Vec<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    skills: Vec<MobSkillEntry>,
    #[serde(default)]
    shop: Option<String>,
    #[serde(default)]
    friendly: bool,
    #[serde(default)]
    banker: bool,
    #[serde(default)]
    scripts: Vec<ScriptHookEntry>,
    #[serde(default)]
    params: HashMap<String, String>,
}

impl From<MobTemplateRaw> for MobTemplate {
    fn from(raw: MobTemplateRaw) -> Self {
        let mut factions = raw.factions;
        let legacy_migrated = if factions.is_empty()
            && let Some(fid) = raw.faction
            && !fid.trim().is_empty()
        {
            factions.push(MobFactionEntry {
                faction_id: fid,
                standing: raw.faction_standing,
            });
            true
        } else {
            false
        };
        let kill_impacts_faction = raw.kill_impacts_faction.unwrap_or(legacy_migrated);

        MobTemplate {
            id: raw.id,
            name: raw.name,
            description: raw.description,
            short_desc: raw.short_desc,
            level: raw.level,
            attributes: raw.attributes,
            health: raw.health,
            armor: raw.armor,
            damage: raw.damage,
            damage_type: raw.damage_type,
            unarmed_attack: raw.unarmed_attack,
            race: raw.race,
            size: raw.size,
            equipment: raw.equipment,
            xp_value: raw.xp_value,
            loot: raw.loot,
            ai_mode: raw.ai_mode,
            patrol_route: raw.patrol_route,
            wander_rooms: raw.wander_rooms,
            wander_area: raw.wander_area,
            aggro_range: raw.aggro_range,
            aggro_players: raw.aggro_players,
            aggro_mobs: raw.aggro_mobs,
            aggro_race: raw.aggro_race,
            factions,
            aggro_factions: raw.aggro_factions,
            faction_aggro_threshold: raw.faction_aggro_threshold,
            kill_impacts_faction,
            kill_faction_propagate: raw.kill_faction_propagate,
            kill_faction_impacts: raw.kill_faction_impacts,
            trainer_types: raw.trainer_types,
            languages: raw.languages,
            skills: raw.skills,
            shop: raw.shop,
            friendly: raw.friendly,
            banker: raw.banker,
            scripts: raw.scripts,
            params: raw.params,
        }
    }
}

impl MobTemplate {
    /// Returns all faction entries this mob is aligned with (`standing >= 0`).
    pub fn aligned_factions(&self) -> impl Iterator<Item = &MobFactionEntry> {
        self.factions.iter().filter(|e| e.standing >= 0)
    }

    /// Returns the primary aligned faction ID (highest `standing >= 0`, first on tie).
    pub fn primary_faction(&self) -> Option<&str> {
        let mut best: Option<&MobFactionEntry> = None;
        for entry in self.aligned_factions() {
            if best.is_none_or(|b| entry.standing > b.standing) {
                best = Some(entry);
            }
        }
        best.map(|e| e.faction_id.as_str())
    }
}

fn default_true() -> bool {
    true
}

fn default_size() -> String {
    "medium".to_string()
}

fn default_ai_mode() -> String {
    "idle".to_string()
}

// ---------------------------------------------------------------------------
// Item set definitions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetCondition {
    pub piece_type: String,
    #[serde(default = "default_condition_min")]
    pub min: u8,
}

const fn default_condition_min() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetEffect {
    pub effect_type: String,
    #[serde(default)]
    pub stat: Option<String>,
    #[serde(default)]
    pub amount: Option<i32>,
    #[serde(default)]
    pub aura_id: Option<String>,
    #[serde(default)]
    pub radius: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetBonusEntry {
    #[serde(default)]
    pub min_pieces: u8,
    #[serde(default)]
    pub conditions: Vec<SetCondition>,
    #[serde(default)]
    pub effects: Vec<SetEffect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub bonuses: Vec<SetBonusEntry>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// Passive definitions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassiveEffect {
    pub effect_type: String,
    pub target: String,
    #[serde(default)]
    pub amount: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassiveDef {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub effects: Vec<PassiveEffect>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// Affix definitions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffixDef {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub affix_type: String,
    #[serde(default)]
    pub element: Option<String>,
    #[serde(default)]
    pub amount: Option<String>,
    #[serde(default)]
    pub stat: Option<String>,
    #[serde(default)]
    pub quality_min: String,
    #[serde(default)]
    pub slot: Vec<String>,
    #[serde(default = "default_weight")]
    pub weight: u32,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

const fn default_weight() -> u32 {
    1
}

// ---------------------------------------------------------------------------
// Area / Room template types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobSpawnEntry {
    pub template_id: String,
    #[serde(default = "default_mob_count")]
    pub count: u8,
    #[serde(default)]
    pub respawn_secs: Option<u64>,
}

const fn default_mob_count() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemSpawnEntry {
    pub template_id: String,
    #[serde(default = "default_item_count")]
    pub count: u8,
}

const fn default_item_count() -> u8 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoomContent {
    #[serde(default)]
    pub mobs: Vec<MobSpawnEntry>,
    #[serde(default)]
    pub items: Vec<ItemSpawnEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum ExitTemplate {
    Simple(String),
    Detailed {
        dest: String,
        #[serde(default)]
        door: bool,
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        locked: bool,
        key_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distance: Option<u8>,
        #[serde(default)]
        hidden: bool,
    },
}

impl ExitTemplate {
    pub fn dest(&self) -> &str {
        match self {
            ExitTemplate::Simple(d) => d.as_str(),
            ExitTemplate::Detailed { dest, .. } => dest.as_str(),
        }
    }

    pub fn distance(&self) -> u8 {
        match self {
            ExitTemplate::Simple(_) => 1,
            ExitTemplate::Detailed { distance, .. } => distance.unwrap_or(1).clamp(1, 10),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub area: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub exits: HashMap<String, ExitTemplate>,
    #[serde(default)]
    pub portals: Vec<RoomPortalTemplate>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub content: RoomContent,
    #[serde(default)]
    pub allow_revive: bool,
    #[serde(default)]
    pub no_weather: bool,
    #[serde(default)]
    pub exclude_weather: Vec<String>,
    #[serde(default)]
    pub additional_weather: HashMap<String, u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sector: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomPortalTemplate {
    pub keyword: String,
    pub dest: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_desc: Option<String>,
    #[serde(default)]
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResetInterval {
    pub secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnEntry {
    pub room: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_alignments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreaTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub level_range: Option<[u8; 2]>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub weather_zone: Option<String>,
    #[serde(default)]
    pub no_weather: bool,
    #[serde(default)]
    pub weather_matrix: HashMap<String, HashMap<String, u32>>,
    #[serde(default)]
    pub reset_interval: Option<ResetInterval>,
    #[serde(default)]
    pub credits: Option<String>,
    #[serde(default)]
    pub spawns: Vec<SpawnEntry>,
    #[serde(default)]
    pub rooms: HashMap<String, RoomTemplate>,
}

// ---------------------------------------------------------------------------
// Shop template types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopInventoryCount {
    pub min: u64,
    pub max: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopInventoryEntry {
    pub item: String,
    pub count: ShopInventoryCount,
    pub price: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShopTemplate {
    pub id: String,
    pub name: String,
    pub buy_rate: f64,
    pub sell_rate: f64,
    pub restock_secs: u64,
    #[serde(default)]
    pub inventory: Vec<ShopInventoryEntry>,
    #[serde(default)]
    pub buy_types: Vec<String>,
    #[serde(default)]
    pub price_mods: HashMap<String, f64>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// Validation error & Skill resolve error
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ValidationError {
    pub template_type: &'static str,
    pub template_id: String,
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}: {} — {}",
            self.template_type, self.template_id, self.field, self.message
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationWarning {
    pub template_type: &'static str,
    pub template_id: String,
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for ValidationWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}: {} — {}",
            self.template_type, self.template_id, self.field, self.message
        )
    }
}

// ---------------------------------------------------------------------------
// Channel scope — how far a channel's message propagates
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelScope {
    /// Sender's room only.
    Room,
    /// Room plus up to N hops via the exit graph (respects doors + silent rooms).
    Adjacent(u32),
    /// All rooms within the same area (respects doors + silent rooms).
    Area,
    /// All connected players regardless of location.
    #[default]
    Global,
}

// ---------------------------------------------------------------------------
// Channel definition — runtime config for chat channels
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelDef {
    pub id: String,
    pub name: String,
    /// Single-character prefix for shortcut dispatch, e.g. "=", ";", "[".
    /// Empty string means no shortcut.
    pub shortcut: String,
    /// Command aliases (e.g. "goss", "newb", "auc").
    pub aliases: Vec<String>,
    /// Format template with {player} and {message} interpolation.
    /// {player} renders as "You" for sender, player name for others.
    /// Include color tags directly, e.g. "{yellow}[OOC]{/} {player}: {message}"
    pub format: String,
    /// If true, skip ghost text formatting (OOC channels).
    pub is_ooc: bool,
    /// Minimum level allowed to send on this channel (1 = everyone).
    pub min_level_send: u8,
    /// Maximum level allowed to send on this channel (0 = unlimited).
    pub max_level_send: u8,
    /// Whether the channel is enabled by default for new characters.
    pub default_enabled: bool,
    /// Cooldown between sends in seconds (0 = no cooldown).
    pub cooldown_secs: u64,
    /// Scope/range of the channel (default: Global).
    pub scope: ChannelScope,
}

impl ChannelDef {
    pub fn render(&self, player_name: &str, message: &str, for_sender: bool) -> String {
        let p = if for_sender { "You" } else { player_name };
        self.format
            .replace("{player}", p)
            .replace("{message}", message)
    }
}

pub fn default_channel_defs() -> Vec<ChannelDef> {
    vec![
        ChannelDef {
            id: "ooc".into(),
            name: "OOC".into(),
            shortcut: "=".into(),
            aliases: vec![],
            format: "{yellow}[OOC]{/} {player}: {yellow}{message}{/}".into(),
            is_ooc: true,
            min_level_send: 1,
            max_level_send: 0,
            default_enabled: true,
            cooldown_secs: 0,
            scope: ChannelScope::Global,
        },
        ChannelDef {
            id: "gossip".into(),
            name: "Gossip".into(),
            shortcut: ".".into(),
            aliases: vec!["goss".into()],
            format: "{green}[Gossip]{/} {player}: {green}{message}{/}".into(),
            is_ooc: true,
            min_level_send: 1,
            max_level_send: 0,
            default_enabled: true,
            cooldown_secs: 0,
            scope: ChannelScope::Global,
        },
        ChannelDef {
            id: "newbie".into(),
            name: "Newbie".into(),
            shortcut: "[".into(),
            aliases: vec!["newb".into()],
            format: "{cyan}[Newbie]{/} {player}: {cyan}{message}{/}".into(),
            is_ooc: true,
            min_level_send: 1,
            max_level_send: 5,
            default_enabled: true,
            cooldown_secs: 0,
            scope: ChannelScope::Global,
        },
        ChannelDef {
            id: "auction".into(),
            name: "Auction".into(),
            shortcut: String::new(),
            aliases: vec!["auc".into()],
            format: "{magenta}[Auction]{/} {player}: {magenta}{message}{/}".into(),
            is_ooc: true,
            min_level_send: 1,
            max_level_send: 0,
            default_enabled: true,
            cooldown_secs: 0,
            scope: ChannelScope::Global,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialDef {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub char_no_target: Option<String>,
    #[serde(default)]
    pub room_no_target: Option<String>,
    #[serde(default)]
    pub char_self: Option<String>,
    #[serde(default)]
    pub room_self: Option<String>,
    #[serde(default)]
    pub char_target: Option<String>,
    #[serde(default)]
    pub room_target: Option<String>,
    #[serde(default)]
    pub target_char: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SkillResolveError {
    NotFound,
    Multiple(Vec<(String, String)>),
}

impl std::fmt::Display for SkillResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkillResolveError::NotFound => write!(f, "no matching skill found"),
            SkillResolveError::Multiple(candidates) => {
                let names: Vec<&str> = candidates.iter().map(|(id, _)| id.as_str()).collect();
                write!(f, "multiple skills match: {}", names.join(", "))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Reserved character names configuration (content/reserved_names.toml)
// ---------------------------------------------------------------------------

/// Configurable reserved character names loaded from `content/reserved_names.toml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReservedNamesConfig {
    /// Engine, targeting, and menu keywords blocked for everyone.
    #[serde(default)]
    pub system: Vec<String>,
    /// Staff and authority names reserved exclusively for Immortal+ accounts.
    #[serde(default)]
    pub imm_only: Vec<String>,
    /// Lowercase prefixes reserved exclusively for Immortal+ accounts.
    #[serde(default)]
    pub blocked_prefixes: Vec<String>,
    /// Generic creatures, fantasy races/classes, and NPC archetypes blocked for everyone.
    #[serde(default)]
    pub creatures: Vec<String>,
    /// Realm-specific custom reserved names blocked for everyone.
    #[serde(default)]
    pub custom: Vec<String>,
}

// ---------------------------------------------------------------------------
// Shared character attribute computation
// ---------------------------------------------------------------------------

/// Compute signed `[STR, DEX, INT, WIS, CON, CHA]` offsets contributed by a
/// character's race (relative to baseline `10`) and class `attribute_mods`.
pub fn compute_character_attr_offsets(
    race: Option<&RaceTemplate>,
    class: Option<&ClassTemplate>,
) -> [i16; 6] {
    let (r_str, r_dex, r_int, r_wis, r_con, r_cha) = race
        .map(|r| {
            (
                r.attributes.strength as i16 - 10,
                r.attributes.dexterity as i16 - 10,
                r.attributes.intelligence as i16 - 10,
                r.attributes.wisdom as i16 - 10,
                r.attributes.constitution as i16 - 10,
                r.attributes.charisma as i16 - 10,
            )
        })
        .unwrap_or((0, 0, 0, 0, 0, 0));

    let (c_str, c_dex, c_int, c_wis, c_con, c_cha) = class
        .map(|c| {
            (
                c.attribute_mods.strength as i16,
                c.attribute_mods.dexterity as i16,
                c.attribute_mods.intelligence as i16,
                c.attribute_mods.wisdom as i16,
                c.attribute_mods.constitution as i16,
                c.attribute_mods.charisma as i16,
            )
        })
        .unwrap_or((0, 0, 0, 0, 0, 0));

    [
        r_str + c_str,
        r_dex + c_dex,
        r_int + c_int,
        r_wis + c_wis,
        r_con + c_con,
        r_cha + c_cha,
    ]
}

/// Compute a character's final attributes from race baseline (offset from `10`),
/// class `attribute_mods`, and the player's allocated base attributes, clamped to `3..=50`.
pub fn compute_character_attributes(
    race: Option<&RaceTemplate>,
    class: Option<&ClassTemplate>,
    player_base: &crate::Attributes,
) -> crate::Attributes {
    let o = compute_character_attr_offsets(race, class);
    crate::Attributes::new(
        (player_base.strength as i16 + o[0]).clamp(3, 50) as u8,
        (player_base.dexterity as i16 + o[1]).clamp(3, 50) as u8,
        (player_base.intelligence as i16 + o[2]).clamp(3, 50) as u8,
        (player_base.wisdom as i16 + o[3]).clamp(3, 50) as u8,
        (player_base.constitution as i16 + o[4]).clamp(3, 50) as u8,
        (player_base.charisma as i16 + o[5]).clamp(3, 50) as u8,
    )
}
