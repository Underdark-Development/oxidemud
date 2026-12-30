//! Configurable world gameplay rules loaded from `content/rules.toml`.
//!
//! Missing `content/rules.toml` files or omitted keys fall back to
//! [`GameRules::default()`], preserving all existing engine defaults verbatim.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::components::{SkillDef, SkillType, Targeting};
use crate::dice::DiceRoll;

/// Default commented `content/rules.toml` template.
///
/// All comments are placed strictly on lines above the section/key they document
/// (no trailing inline comments on `key = value` lines).
pub const DEFAULT_RULES_TOML: &str = r#"# World gameplay rules for OxideMUD.
# Every section and key is optional; omitted values fall back to the defaults below.
format_version = 1

# =============================================================================
# Progression, Levels, XP Curve & Attributes
# =============================================================================
[progression]
# Maximum mortal character level (1..=254). Enforced on level-up, XP progress,
# template validation (skill/group unlock levels), and simulators.
max_level = 50

# Exponent used in the default XP curve formula: XP(level) = level^exponent * multiplier.
# Used when `xp_mode = "curve"` and `xp_table` is not provided.
xp_curve_exponent = 3

# Base multiplier used in the default XP curve formula (>= 1).
# Used when `xp_mode = "curve"` and `xp_table` is not provided.
xp_curve_multiplier = 100

# Optional explicit cumulative XP threshold table indexed by level (e.g. index 1 = level 1).
# Uncomment to override `xp_curve_exponent` and `xp_curve_multiplier` when `xp_mode = "curve"`.
# xp_table = [0, 100, 800, 2700]

# XP progression mode.
# Valid values: "build_scaled" (flat per-level XP scaled by creation points and race multiplier),
# or "curve" (uses `xp_table` or `level^xp_curve_exponent * xp_curve_multiplier`).
xp_mode = "build_scaled"

# Base XP required per level when `xp_mode = "build_scaled"`.
base_xp_per_level = 1000

# Baseline creation point cost before extra points increase XP per level.
base_creation_points = 40

# Fractional XP-per-level increase for each creation point spent above `base_creation_points`.
# Example: 0.05 adds +5% XP per level per extra creation point.
creation_point_xp_step_percent = 0.05

# Use separate `TrainPoints` (attributes, HP/Mana/Stamina, `gain`) and `PracticePoints` (skills/spells).
# Set to false to use a single unified `PracticePoints` pool.
separate_train_pool = true

# Starting training points granted to new characters when `separate_train_pool = true`.
starting_train_points = 3

# Starting practice points granted to new characters.
starting_practice_points = 5

# Training points awarded on each level-up when `separate_train_pool = true`.
train_points_per_level = 1

# Training point cost per +1 attribute point when `separate_train_pool = true`.
train_attribute_cost = 1

# Maximum HP gained per `train hp` session when `separate_train_pool = true`.
train_hp_gain = 10

# Maximum Mana gained per `train mana` session when `separate_train_pool = true`.
train_mana_gain = 10

# Maximum Stamina gained per `train stamina` session when `separate_train_pool = true`.
train_stamina_gain = 10

# Number of practice points converted to/from 1 training point via `gain convert` / `gain revert`.
gain_convert_practices_per_train = 10

# How max HP, Mana, and Stamina grow on level-up.
# Valid values: "accumulative" (add class-based gains on level-up and persist max values),
# or "formula" (recalculate Mana and Stamina from level and attributes).
resource_growth_mode = "accumulative"

# Base practice points awarded on each level-up before adding WIS and INT modifiers:
# gain = (practice_points_base + WIS_mod + INT_mod).max(practice_points_min).
practice_points_base = 2

# Minimum practice points guaranteed on every level-up regardless of low WIS/INT.
practice_points_min = 1

# Restore HP, Mana, and Stamina to full whenever a character levels up.
full_heal_on_level_up = true

# Hard lower bound for any character attribute (>= 1, must be <= attribute_max).
attribute_min = 3

# Hard upper bound for any character attribute when clamping or training with `train`.
attribute_max = 50

# Practice point cost to raise a class's primary (highest-mod) attribute via `train`.
train_prime_cost = 3

# Practice point cost to raise a non-primary attribute via `train`.
train_non_prime_cost = 5

# Allow players to adopt additional classes via `@multi_class`.
multiclass_enabled = true

# Fractional XP penalty applied per additional non-favored class (0.0..=1.0).
# Example: 0.20 reduces XP by 20% for each extra non-favored class beyond the first.
multiclass_xp_penalty_per_class = 0.20

# Minimum XP multiplier floor after multiclass penalties are applied (0.0..=1.0).
multiclass_xp_min_multiplier = 0.20

# =============================================================================
# Character Creation
# =============================================================================
[creation]
# Maximum number of characters a single player account may hold (>= 1).
max_characters_per_account = 10

# Stat generation methods offered during character creation.
# Valid values: "point_buy", "standard_array", "roll".
# If only one method is listed, the picker menu is skipped automatically.
allowed_stat_methods = ["point_buy", "standard_array", "roll"]

# Total points available when allocating attributes via Point Buy.
point_buy_budget = 27

# Incremental point cost to raise a stat by 1 from 8 through 18 (must have 11 entries).
point_buy_costs = [1, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4]

# Fixed six-stat pool assigned during Standard Array creation (must have 6 entries).
standard_array = [15, 14, 13, 12, 10, 8]

# Maximum number of stat rerolls allowed during Roll creation.
max_rerolls = 3

# Fallback creation point budget for skill/spell group customization
# when a class template does not specify its own `creation_points`.
default_creation_points = 40

# Maximum number of lines accepted in the character description editor.
max_description_lines = 20

# Maximum total byte length of a character's description.
max_description_bytes = 4096

# =============================================================================
# Skills, Spells & Training
# =============================================================================
[skills]
# Default maximum proficiency (%) reachable through live use (>= 1).
max_skill_rank = 100

# Maximum proficiency (%) a trainer can raise a skill or spell to in group-based mode.
# Must be <= max_skill_rank; further gains come from improve-by-use.
practice_cap = 75

# Base proficiency (%) gained per `practice` point at INT 10 in group-based mode.
practice_gain_base = 15

# Minimum proficiency (%) gained per `practice` point in group-based mode.
practice_gain_min = 10

# Maximum proficiency (%) gained per `practice` point in group-based mode.
practice_gain_max = 30

# Additional proficiency (%) per point of INT above 10 (or subtracted below 10).
practice_int_scale = 2

# Base rank cap used by legacy (non-group) classes: cap = base + level * per_level.
legacy_practice_base_cap = 5

# Rank cap increase per character level for legacy (non-group) classes.
legacy_practice_per_level = 5

# Enable organic skill/spell proficiency improvement on live use.
improve_on_use_enabled = true

# Base chance (out of 1000) to gain +1% proficiency on successful skill/spell use.
improve_base_success_chance = 40

# Base chance (out of 1000) to gain +1% proficiency on failed skill/spell use.
improve_base_fail_chance = 20

# Maximum combined improve-by-use chance (out of 1000) after INT/WIS and rank room bonuses.
improve_max_chance = 250

# Maximum number of dynamically script-registered skills/spells allowed at runtime.
max_dynamic_skills = 128

# =============================================================================
# Combat & PvP
# =============================================================================
[combat]
# Duration in seconds of one combat pulse (>= 0.25). Controls attack timer cadence.
pulse_secs = 2.0

# Allow players to attack or cast offensive spells at other players outside safe rooms.
pvp_enabled = false

# Target Difficulty Class for fleeing combat: succeeds when d20 + DEX_mod >= flee_dc.
flee_dc = 10

# Base multiplier for kill XP: base_xp = mob_level^2 * kill_xp_base_factor.
kill_xp_base_factor = 50

# Scale kill XP by the level difference between defeated mob and player.
kill_xp_level_diff_enabled = true

# Fractional XP bonus per level the mob is above the player (e.g. 0.15 = +15% per level).
kill_xp_diff_bonus_per_level = 0.15

# Maximum kill XP multiplier when fighting higher-level mobs.
kill_xp_max_multiplier = 2.0

# Fractional XP penalty per level the mob is below the player (e.g. 0.15 = -15% per level).
kill_xp_diff_penalty_per_level = 0.15

# Level difference below the player at which a mob is treated as trivial (gray).
kill_xp_gray_con_diff = 8

# Minimum kill XP multiplier floor for trivial (gray) mobs.
kill_xp_gray_min_multiplier = 0.05

# Cancel an entity's in-progress spell cast whenever it takes combat damage.
interrupt_casting_on_damage = true

# Default unarmed damage dice used when neither a race nor mob defines an unarmed attack.
unarmed_default_damage = "1d4"

# Default unarmed attack interval in seconds (> 0.0).
unarmed_default_speed = 2.0

# =============================================================================
# Death, Unconsciousness & Corpses
# =============================================================================
[death]
# Lowest HP considered incapacitated (between 0 and this value; must be <= 0).
incapacitated_min_hp = -3

# Lowest HP considered mortally wounded (must be <= incapacitated_min_hp).
mortally_wounded_min_hp = -9

# HP at or below which a player truly dies and becomes a ghost (must be <= mortally_wounded_min_hp).
true_death_hp = -10

# HP lost per regeneration tick while an entity is unconscious and bleeding out.
bleedout_damage_per_tick = 1

# Fraction of current XP lost upon player death (0.0..=1.0; e.g. 0.10 = 10%).
xp_loss_percent = 0.10

# Caps death XP loss to the XP span of at most this many levels below the player's level.
xp_loss_max_levels_back = 5

# Player death handling mode.
# Valid values: "ghost" (spirit corpse-run with reclaim/revive/resurrect),
# or "temple_respawn" (respawn alive at recall temple with reduced resources).
death_mode = "ghost"

# Move equipped gear onto the player's corpse on death (false keeps equipment safely on the player).
drop_equipment_on_death = false

# Move carried inventory onto the player's corpse on death (false keeps inventory safely on the player).
drop_inventory_on_death = false

# How ghosts interact with closed and locked doors during a corpse run.
# Valid values: "closed" (phase through closed unlocked doors only), "all", or "none".
ghost_pass_doors = "closed"

# Allow ghosts to reclaim their corpse from an adjacent room (1 exit away).
reclaim_adjacent_room = true

# Seconds of non-aggro protection granted after reclaiming a corpse (0 disables).
# Cleared immediately if the player attacks or uses an offensive ability.
reclaim_grace_secs = 8

# Fraction of death XP loss refunded when reclaiming your corpse (0.0..=1.0).
reclaim_xp_refund_percent = 0.50

# Fraction of death XP loss refunded when resurrected by another player (0.0..=1.0).
resurrect_xp_refund_percent = 0.75

# Duration in seconds of Resurrection Sickness applied by temple `revive` (0 disables).
revive_sickness_secs = 120

# Combat roll and damage reduction applied while Resurrection Sickness is active (0.0..=0.75).
revive_sickness_penalty_percent = 0.25

# Fraction of max durability lost on equipped items upon death (0.0..=1.0; 0.0 disables).
death_durability_loss_percent = 0.05

# Additional fraction of max durability lost when using temple `revive` (0.0..=1.0; 0.0 disables).
revive_extra_durability_loss_percent = 0.10

# Fraction of max HP restored when respawning in `temple_respawn` mode (0.01..=1.0).
temple_respawn_hp_percent = 0.05

# Fraction of max Mana restored when respawning in `temple_respawn` mode (0.0..=1.0).
temple_respawn_mana_percent = 0.10

# Fraction of max Stamina restored when respawning in `temple_respawn` mode (0.0..=1.0).
temple_respawn_stamina_percent = 0.10

# Garble ghost local `say` into eerie spectral whispers for living listeners without ghost sight.
# Preserves custom ghost-say colors; `gtell`, `tell`, and `reply` remain ungarbled.
ghost_speech_garble = false

# Seconds before a player corpse decays and spills any remaining items onto the floor.
player_corpse_decay_secs = 1800

# Seconds before an NPC corpse decays and spills any remaining items onto the floor.
npc_corpse_decay_secs = 300

# Who may loot a player's corpse.
# Valid values: "owner_only", "group", "public".
player_corpse_loot_rule = "owner_only"

# Fraction of max HP restored when reclaiming your corpse (0.01..=1.0).
reclaim_hp_percent = 1.0

# Fraction of max HP restored when reviving at a temple/altar without reclaiming (0.01..=1.0).
revive_hp_percent = 1.0

# =============================================================================
# Resource Pools & Regeneration
# =============================================================================
[regen]
# Minimum seconds between randomized Merc-style regeneration ticks (>= 1).
tick_min_secs = 30

# Maximum seconds between randomized Merc-style regeneration ticks (>= tick_min_secs).
tick_max_secs = 90

# Base HP regenerated per 6 seconds before CON bonus and rest multiplier.
hp_base_regen = 1

# Base Mana regenerated per 6 seconds before rest multiplier.
mana_base_regen = 2

# Base Stamina regenerated per 6 seconds before rest multiplier.
stamina_base_regen = 3

# Mana formula coefficients: max_mana = level * mana_per_level + INT * mana_int_mult + WIS * mana_wis_mult.
mana_per_level = 4

# Mana gained per point of Intelligence.
mana_int_mult = 2

# Mana gained per point of Wisdom.
mana_wis_mult = 2

# Stamina formula coefficients: max_stamina = level * stamina_per_level + STR * stamina_str_mult + DEX * stamina_dex_mult.
stamina_per_level = 12

# Stamina gained per point of Strength.
stamina_str_mult = 2

# Stamina gained per point of Dexterity.
stamina_dex_mult = 2

# Regeneration rate multiplier while standing out of combat.
rest_mult_standing = 1.0

# Regeneration rate multiplier while sitting.
rest_mult_sitting = 2.0

# Regeneration rate multiplier while resting.
rest_mult_resting = 3.0

# Regeneration rate multiplier while sleeping.
rest_mult_sleeping = 5.0

# Regeneration rate multiplier while actively engaged in combat.
rest_mult_in_combat = 0.25

# =============================================================================
# Groups & Parties
# =============================================================================
[groups]
# Maximum number of players allowed in a single party (>= 2).
max_members = 6

# Seconds before a pending group invitation expires (>= 1).
invite_timeout_secs = 30

# Fractional kill XP bonus added per eligible group member in the room (e.g. 0.10 = +10%).
xp_bonus_per_member = 0.10

# Maximum number of group members counted toward the group XP bonus.
xp_bonus_max_members = 5

# =============================================================================
# Economy, Shops & Player Limits
# =============================================================================
[economy]
# Maximum number of items a player may hold in inventory when buying from shops.
max_inventory_items = 200

# Default minimum asking-price fraction a shopkeeper accepts when haggling (overridable per shop).
haggle_default_floor = 0.75

# Default maximum counter-offer rounds per haggle attempt (overridable per shop).
haggle_default_rounds = 4

# Default offer fraction below which a shopkeeper ends haggling in offense (overridable per shop).
haggle_default_insult_floor = 0.60

# Default cooldown in seconds after haggling before a player can haggle again (overridable per shop).
haggle_default_cooldown_secs = 300

# Maximum number of custom command aliases a single character may define.
max_aliases_per_character = 64

# Cooldown in seconds between player `bug`/`idea`/`typo`/`complaint` reports.
report_cooldown_secs = 30

# Maximum character length of a player report message.
max_report_chars = 500

# =============================================================================
# World Simulation & Linkdead Behavior
# =============================================================================
[world]
# Default seconds between area resets when an area template does not specify `reset_interval`.
default_area_reset_secs = 900

# Seconds between regional weather simulation ticks (>= 10).
weather_tick_secs = 300

# Number of AI pulses before a wandering mob attempts to move (~2s per pulse; >= 1).
ai_wander_pulse_threshold = 15

# Default interval in seconds for room pulse scripts when not overridden by the room.
default_room_pulse_secs = 10

# Minimum permitted room pulse script interval in seconds (>= 1).
min_room_pulse_secs = 2

# Maximum permitted room pulse script interval in seconds (>= default_room_pulse_secs).
max_room_pulse_secs = 3600

# Seconds a disconnected (linkdead) player remains in-world after combat ends or death.
linkdead_post_combat_grace_secs = 15

# Hard cap in seconds before a disconnected (linkdead) player is saved and removed from the world.
linkdead_hard_cap_secs = 180

# Starting proficiency (%) granted for the built-in `recall` skill at character creation.
recall_starting_rank = 50

# Fraction of current stamina consumed when executing the built-in `recall` command (0.0..=1.0).
recall_stamina_cost_percent = 0.50

# Enable skill-check and improve-by-use rolls on the built-in `recall` skill.
recall_skill_check_enabled = true

# Percentage penalty subtracted from the built-in `recall` skill check while in combat.
recall_combat_penalty = 25

# Charge stamina when living non-staff characters move between rooms.
movement_stamina_enabled = true

# Default stamina cost per room move when the destination room has no matching `sector`.
default_move_stamina_cost = 1

# Per-sector stamina cost table for room movement.
[world.sector_move_costs]
air = 2
city = 1
desert = 4
field = 2
forest = 3
hills = 4
inside = 1
mountain = 6
swamp = 5
water = 4
"#;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRules {
    pub progression: ProgressionRules,
    pub creation: CreationRules,
    pub skills: SkillRules,
    pub combat: CombatRules,
    pub death: DeathRules,
    pub regen: RegenRules,
    pub groups: GroupRules,
    pub economy: EconomyRules,
    pub world: WorldRules,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressionRules {
    pub max_level: u8,
    pub xp_curve_exponent: u32,
    pub xp_curve_multiplier: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xp_table: Option<Vec<u64>>,
    pub xp_mode: String,
    pub base_xp_per_level: u64,
    pub base_creation_points: u16,
    pub creation_point_xp_step_percent: f64,
    pub separate_train_pool: bool,
    pub starting_train_points: u32,
    pub starting_practice_points: u32,
    pub train_points_per_level: u32,
    pub train_attribute_cost: u32,
    pub train_hp_gain: i32,
    pub train_mana_gain: u16,
    pub train_stamina_gain: u16,
    pub gain_convert_practices_per_train: u32,
    pub resource_growth_mode: String,
    pub practice_points_base: i32,
    pub practice_points_min: u32,
    pub full_heal_on_level_up: bool,
    pub attribute_min: u8,
    pub attribute_max: u8,
    pub train_prime_cost: u32,
    pub train_non_prime_cost: u32,
    pub multiclass_enabled: bool,
    pub multiclass_xp_penalty_per_class: f32,
    pub multiclass_xp_min_multiplier: f32,
}

impl Default for ProgressionRules {
    fn default() -> Self {
        Self {
            max_level: 50,
            xp_curve_exponent: 3,
            xp_curve_multiplier: 100,
            xp_table: None,
            xp_mode: "build_scaled".to_string(),
            base_xp_per_level: 1000,
            base_creation_points: 40,
            creation_point_xp_step_percent: 0.05,
            separate_train_pool: true,
            starting_train_points: 3,
            starting_practice_points: 5,
            train_points_per_level: 1,
            train_attribute_cost: 1,
            train_hp_gain: 10,
            train_mana_gain: 10,
            train_stamina_gain: 10,
            gain_convert_practices_per_train: 10,
            resource_growth_mode: "accumulative".to_string(),
            practice_points_base: 2,
            practice_points_min: 1,
            full_heal_on_level_up: true,
            attribute_min: 3,
            attribute_max: 50,
            train_prime_cost: 3,
            train_non_prime_cost: 5,
            multiclass_enabled: true,
            multiclass_xp_penalty_per_class: 0.20,
            multiclass_xp_min_multiplier: 0.20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreationRules {
    pub max_characters_per_account: usize,
    pub allowed_stat_methods: Vec<String>,
    pub point_buy_budget: u8,
    pub point_buy_costs: Vec<u8>,
    pub standard_array: Vec<u8>,
    pub max_rerolls: u8,
    pub default_creation_points: u16,
    pub max_description_lines: usize,
    pub max_description_bytes: usize,
}

impl Default for CreationRules {
    fn default() -> Self {
        Self {
            max_characters_per_account: 10,
            allowed_stat_methods: vec![
                "point_buy".to_string(),
                "standard_array".to_string(),
                "roll".to_string(),
            ],
            point_buy_budget: 27,
            point_buy_costs: vec![1, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4],
            standard_array: vec![15, 14, 13, 12, 10, 8],
            max_rerolls: 3,
            default_creation_points: 40,
            max_description_lines: 20,
            max_description_bytes: 4096,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillRules {
    pub max_skill_rank: u16,
    #[serde(alias = "rom_practice_cap")]
    pub practice_cap: u16,
    #[serde(alias = "rom_practice_gain_base")]
    pub practice_gain_base: i32,
    #[serde(alias = "rom_practice_gain_min")]
    pub practice_gain_min: u16,
    #[serde(alias = "rom_practice_gain_max")]
    pub practice_gain_max: u16,
    #[serde(alias = "rom_practice_int_scale")]
    pub practice_int_scale: i32,
    pub legacy_practice_base_cap: u16,
    pub legacy_practice_per_level: u16,
    pub improve_on_use_enabled: bool,
    pub improve_base_success_chance: i32,
    pub improve_base_fail_chance: i32,
    pub improve_max_chance: u32,
    pub max_dynamic_skills: usize,
}

impl Default for SkillRules {
    fn default() -> Self {
        Self {
            max_skill_rank: 100,
            practice_cap: 75,
            practice_gain_base: 15,
            practice_gain_min: 10,
            practice_gain_max: 30,
            practice_int_scale: 2,
            legacy_practice_base_cap: 5,
            legacy_practice_per_level: 5,
            improve_on_use_enabled: true,
            improve_base_success_chance: 40,
            improve_base_fail_chance: 20,
            improve_max_chance: 250,
            max_dynamic_skills: 128,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CombatRules {
    pub pulse_secs: f32,
    pub pvp_enabled: bool,
    pub flee_dc: i32,
    pub kill_xp_base_factor: u64,
    pub kill_xp_level_diff_enabled: bool,
    pub kill_xp_diff_bonus_per_level: f64,
    pub kill_xp_max_multiplier: f64,
    pub kill_xp_diff_penalty_per_level: f64,
    pub kill_xp_gray_con_diff: u8,
    pub kill_xp_gray_min_multiplier: f64,
    pub interrupt_casting_on_damage: bool,
    pub unarmed_default_damage: String,
    pub unarmed_default_speed: f32,
}

impl Default for CombatRules {
    fn default() -> Self {
        Self {
            pulse_secs: 2.0,
            pvp_enabled: false,
            flee_dc: 10,
            kill_xp_base_factor: 50,
            kill_xp_level_diff_enabled: true,
            kill_xp_diff_bonus_per_level: 0.15,
            kill_xp_max_multiplier: 2.0,
            kill_xp_diff_penalty_per_level: 0.15,
            kill_xp_gray_con_diff: 8,
            kill_xp_gray_min_multiplier: 0.05,
            interrupt_casting_on_damage: true,
            unarmed_default_damage: "1d4".to_string(),
            unarmed_default_speed: 2.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeathRules {
    pub incapacitated_min_hp: i32,
    pub mortally_wounded_min_hp: i32,
    pub true_death_hp: i32,
    pub bleedout_damage_per_tick: i32,
    pub xp_loss_percent: f64,
    pub xp_loss_max_levels_back: u8,
    pub death_mode: String,
    pub drop_equipment_on_death: bool,
    pub drop_inventory_on_death: bool,
    pub ghost_pass_doors: String,
    pub reclaim_adjacent_room: bool,
    pub reclaim_grace_secs: u64,
    pub reclaim_xp_refund_percent: f64,
    pub resurrect_xp_refund_percent: f64,
    pub revive_sickness_secs: u64,
    pub revive_sickness_penalty_percent: f64,
    pub death_durability_loss_percent: f64,
    pub revive_extra_durability_loss_percent: f64,
    pub temple_respawn_hp_percent: f32,
    pub temple_respawn_mana_percent: f32,
    pub temple_respawn_stamina_percent: f32,
    pub ghost_speech_garble: bool,
    pub player_corpse_decay_secs: u64,
    pub npc_corpse_decay_secs: u64,
    pub player_corpse_loot_rule: String,
    pub reclaim_hp_percent: f32,
    pub revive_hp_percent: f32,
}

impl Default for DeathRules {
    fn default() -> Self {
        Self {
            incapacitated_min_hp: -3,
            mortally_wounded_min_hp: -9,
            true_death_hp: -10,
            bleedout_damage_per_tick: 1,
            xp_loss_percent: 0.10,
            xp_loss_max_levels_back: 5,
            death_mode: "ghost".to_string(),
            drop_equipment_on_death: false,
            drop_inventory_on_death: false,
            ghost_pass_doors: "closed".to_string(),
            reclaim_adjacent_room: true,
            reclaim_grace_secs: 8,
            reclaim_xp_refund_percent: 0.50,
            resurrect_xp_refund_percent: 0.75,
            revive_sickness_secs: 120,
            revive_sickness_penalty_percent: 0.25,
            death_durability_loss_percent: 0.05,
            revive_extra_durability_loss_percent: 0.10,
            temple_respawn_hp_percent: 0.05,
            temple_respawn_mana_percent: 0.10,
            temple_respawn_stamina_percent: 0.10,
            ghost_speech_garble: false,
            player_corpse_decay_secs: 1800,
            npc_corpse_decay_secs: 300,
            player_corpse_loot_rule: "owner_only".to_string(),
            reclaim_hp_percent: 1.0,
            revive_hp_percent: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegenRules {
    pub tick_min_secs: u64,
    pub tick_max_secs: u64,
    pub hp_base_regen: i32,
    pub mana_base_regen: u16,
    pub stamina_base_regen: u16,
    pub mana_per_level: u16,
    pub mana_int_mult: u16,
    pub mana_wis_mult: u16,
    pub stamina_per_level: u16,
    pub stamina_str_mult: u16,
    pub stamina_dex_mult: u16,
    pub rest_mult_standing: f32,
    pub rest_mult_sitting: f32,
    pub rest_mult_resting: f32,
    pub rest_mult_sleeping: f32,
    pub rest_mult_in_combat: f32,
}

impl Default for RegenRules {
    fn default() -> Self {
        Self {
            tick_min_secs: 30,
            tick_max_secs: 90,
            hp_base_regen: 1,
            mana_base_regen: 2,
            stamina_base_regen: 3,
            mana_per_level: 4,
            mana_int_mult: 2,
            mana_wis_mult: 2,
            stamina_per_level: 12,
            stamina_str_mult: 2,
            stamina_dex_mult: 2,
            rest_mult_standing: 1.0,
            rest_mult_sitting: 2.0,
            rest_mult_resting: 3.0,
            rest_mult_sleeping: 5.0,
            rest_mult_in_combat: 0.25,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupRules {
    pub max_members: usize,
    pub invite_timeout_secs: u64,
    pub xp_bonus_per_member: f32,
    pub xp_bonus_max_members: usize,
}

impl Default for GroupRules {
    fn default() -> Self {
        Self {
            max_members: 6,
            invite_timeout_secs: 30,
            xp_bonus_per_member: 0.10,
            xp_bonus_max_members: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EconomyRules {
    pub max_inventory_items: usize,
    pub haggle_default_floor: f64,
    pub haggle_default_rounds: u32,
    pub haggle_default_insult_floor: f64,
    pub haggle_default_cooldown_secs: u64,
    pub max_aliases_per_character: usize,
    pub report_cooldown_secs: u64,
    pub max_report_chars: usize,
}

impl Default for EconomyRules {
    fn default() -> Self {
        Self {
            max_inventory_items: 200,
            haggle_default_floor: 0.75,
            haggle_default_rounds: 4,
            haggle_default_insult_floor: 0.60,
            haggle_default_cooldown_secs: 300,
            max_aliases_per_character: 64,
            report_cooldown_secs: 30,
            max_report_chars: 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldRules {
    pub default_area_reset_secs: u64,
    pub weather_tick_secs: u64,
    pub ai_wander_pulse_threshold: u8,
    pub default_room_pulse_secs: u64,
    pub min_room_pulse_secs: u64,
    pub max_room_pulse_secs: u64,
    pub linkdead_post_combat_grace_secs: u64,
    pub linkdead_hard_cap_secs: u64,
    pub recall_starting_rank: u16,
    pub recall_stamina_cost_percent: f32,
    pub recall_skill_check_enabled: bool,
    pub recall_combat_penalty: u16,
    pub movement_stamina_enabled: bool,
    pub default_move_stamina_cost: u16,
    pub sector_move_costs: BTreeMap<String, u16>,
}

impl Default for WorldRules {
    fn default() -> Self {
        let sector_move_costs = [
            ("air", 2),
            ("city", 1),
            ("desert", 4),
            ("field", 2),
            ("forest", 3),
            ("hills", 4),
            ("inside", 1),
            ("mountain", 6),
            ("swamp", 5),
            ("water", 4),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        Self {
            default_area_reset_secs: 900,
            weather_tick_secs: 300,
            ai_wander_pulse_threshold: 15,
            default_room_pulse_secs: 10,
            min_room_pulse_secs: 2,
            max_room_pulse_secs: 3600,
            linkdead_post_combat_grace_secs: 15,
            linkdead_hard_cap_secs: 180,
            recall_starting_rank: 50,
            recall_stamina_cost_percent: 0.50,
            recall_skill_check_enabled: true,
            recall_combat_penalty: 25,
            movement_stamina_enabled: true,
            default_move_stamina_cost: 1,
            sector_move_costs,
        }
    }
}

impl GameRules {
    /// Validate all game rule bounds and cross-field invariants.
    /// Returns a list of `(field_path, message)` error tuples.
    pub fn validate(&self) -> Vec<(String, String)> {
        let mut errs = Vec::new();

        // [progression]
        let p = &self.progression;
        if p.max_level == 0 || p.max_level == u8::MAX {
            errs.push((
                "progression.max_level".into(),
                format!("must be between 1 and 254 (got {})", p.max_level),
            ));
        }
        if p.xp_curve_multiplier == 0 {
            errs.push((
                "progression.xp_curve_multiplier".into(),
                "must be at least 1".into(),
            ));
        }
        if let Some(ref table) = p.xp_table
            && table.is_empty()
        {
            errs.push((
                "progression.xp_table".into(),
                "must not be empty when specified".into(),
            ));
        }
        if p.attribute_min == 0 || p.attribute_min > p.attribute_max {
            errs.push((
                "progression.attribute_min".into(),
                format!(
                    "must be >= 1 and <= attribute_max ({}) (got {})",
                    p.attribute_max, p.attribute_min
                ),
            ));
        }
        if !(0.0..=1.0).contains(&p.multiclass_xp_penalty_per_class) {
            errs.push((
                "progression.multiclass_xp_penalty_per_class".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !matches!(p.xp_mode.as_str(), "build_scaled" | "curve") {
            errs.push((
                "progression.xp_mode".into(),
                format!(
                    "invalid xp_mode '{}' (expected build_scaled or curve)",
                    p.xp_mode
                ),
            ));
        }
        if p.base_xp_per_level == 0 {
            errs.push((
                "progression.base_xp_per_level".into(),
                "must be at least 1".into(),
            ));
        }
        if p.creation_point_xp_step_percent < 0.0 || !p.creation_point_xp_step_percent.is_finite() {
            errs.push((
                "progression.creation_point_xp_step_percent".into(),
                "must be a finite number >= 0.0".into(),
            ));
        }
        if !matches!(p.resource_growth_mode.as_str(), "accumulative" | "formula") {
            errs.push((
                "progression.resource_growth_mode".into(),
                format!(
                    "invalid resource_growth_mode '{}' (expected accumulative or formula)",
                    p.resource_growth_mode
                ),
            ));
        }
        if p.gain_convert_practices_per_train == 0 {
            errs.push((
                "progression.gain_convert_practices_per_train".into(),
                "must be at least 1".into(),
            ));
        }
        if !(0.0..=1.0).contains(&p.multiclass_xp_min_multiplier) {
            errs.push((
                "progression.multiclass_xp_min_multiplier".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }

        // [creation]
        let c = &self.creation;
        if c.max_characters_per_account == 0 {
            errs.push((
                "creation.max_characters_per_account".into(),
                "must be at least 1".into(),
            ));
        }
        if c.point_buy_costs.len() != 11 {
            errs.push((
                "creation.point_buy_costs".into(),
                format!(
                    "must have exactly 11 entries (got {})",
                    c.point_buy_costs.len()
                ),
            ));
        }
        if c.standard_array.len() != 6 {
            errs.push((
                "creation.standard_array".into(),
                format!(
                    "must have exactly 6 entries (got {})",
                    c.standard_array.len()
                ),
            ));
        }
        if c.allowed_stat_methods.is_empty() {
            errs.push((
                "creation.allowed_stat_methods".into(),
                "must include at least one stat method".into(),
            ));
        } else {
            for m in &c.allowed_stat_methods {
                if !matches!(m.as_str(), "point_buy" | "standard_array" | "roll") {
                    errs.push((
                        "creation.allowed_stat_methods".into(),
                        format!(
                            "invalid stat method '{m}' (expected point_buy, standard_array, or roll)"
                        ),
                    ));
                }
            }
        }
        if c.max_description_lines == 0 {
            errs.push((
                "creation.max_description_lines".into(),
                "must be at least 1".into(),
            ));
        }
        if c.max_description_bytes < 64 {
            errs.push((
                "creation.max_description_bytes".into(),
                "must be at least 64".into(),
            ));
        }

        // [skills]
        let s = &self.skills;
        if s.max_skill_rank == 0 {
            errs.push(("skills.max_skill_rank".into(), "must be at least 1".into()));
        }
        if s.practice_cap > s.max_skill_rank {
            errs.push((
                "skills.practice_cap".into(),
                format!(
                    "must be <= max_skill_rank ({}) (got {})",
                    s.max_skill_rank, s.practice_cap
                ),
            ));
        }
        if s.practice_gain_min > s.practice_gain_max {
            errs.push((
                "skills.practice_gain_min".into(),
                "must be <= practice_gain_max".into(),
            ));
        }
        if s.improve_max_chance > 1000 {
            errs.push((
                "skills.improve_max_chance".into(),
                "must be between 0 and 1000".into(),
            ));
        }
        if s.max_dynamic_skills == 0 {
            errs.push((
                "skills.max_dynamic_skills".into(),
                "must be at least 1".into(),
            ));
        }

        // [combat]
        let cb = &self.combat;
        if cb.pulse_secs < 0.25 || !cb.pulse_secs.is_finite() {
            errs.push((
                "combat.pulse_secs".into(),
                "must be a finite number >= 0.25".into(),
            ));
        }
        if cb.unarmed_default_damage.parse::<DiceRoll>().is_err() {
            errs.push((
                "combat.unarmed_default_damage".into(),
                format!("invalid dice expression '{}'", cb.unarmed_default_damage),
            ));
        }
        if cb.kill_xp_diff_bonus_per_level < 0.0 || !cb.kill_xp_diff_bonus_per_level.is_finite() {
            errs.push((
                "combat.kill_xp_diff_bonus_per_level".into(),
                "must be a finite number >= 0.0".into(),
            ));
        }
        if cb.kill_xp_max_multiplier < 1.0 || !cb.kill_xp_max_multiplier.is_finite() {
            errs.push((
                "combat.kill_xp_max_multiplier".into(),
                "must be a finite number >= 1.0".into(),
            ));
        }
        if cb.kill_xp_diff_penalty_per_level < 0.0 || !cb.kill_xp_diff_penalty_per_level.is_finite()
        {
            errs.push((
                "combat.kill_xp_diff_penalty_per_level".into(),
                "must be a finite number >= 0.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&cb.kill_xp_gray_min_multiplier) {
            errs.push((
                "combat.kill_xp_gray_min_multiplier".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if cb.unarmed_default_speed <= 0.0 || !cb.unarmed_default_speed.is_finite() {
            errs.push((
                "combat.unarmed_default_speed".into(),
                "must be a finite number > 0.0".into(),
            ));
        }

        // [death]
        let d = &self.death;
        if d.incapacitated_min_hp > 0 {
            errs.push(("death.incapacitated_min_hp".into(), "must be <= 0".into()));
        }
        if d.mortally_wounded_min_hp > d.incapacitated_min_hp {
            errs.push((
                "death.mortally_wounded_min_hp".into(),
                "must be <= incapacitated_min_hp".into(),
            ));
        }
        if d.true_death_hp > d.mortally_wounded_min_hp {
            errs.push((
                "death.true_death_hp".into(),
                "must be <= mortally_wounded_min_hp".into(),
            ));
        }
        if d.bleedout_damage_per_tick < 0 {
            errs.push((
                "death.bleedout_damage_per_tick".into(),
                "must be >= 0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.xp_loss_percent) {
            errs.push((
                "death.xp_loss_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.01..=1.0).contains(&d.reclaim_hp_percent) {
            errs.push((
                "death.reclaim_hp_percent".into(),
                "must be between 0.01 and 1.0".into(),
            ));
        }
        if !(0.01..=1.0).contains(&d.revive_hp_percent) {
            errs.push((
                "death.revive_hp_percent".into(),
                "must be between 0.01 and 1.0".into(),
            ));
        }
        if !matches!(d.death_mode.as_str(), "ghost" | "temple_respawn") {
            errs.push((
                "death.death_mode".into(),
                format!(
                    "invalid death_mode '{}' (expected ghost or temple_respawn)",
                    d.death_mode
                ),
            ));
        }
        if !matches!(d.ghost_pass_doors.as_str(), "closed" | "all" | "none") {
            errs.push((
                "death.ghost_pass_doors".into(),
                format!(
                    "invalid ghost_pass_doors '{}' (expected closed, all, or none)",
                    d.ghost_pass_doors
                ),
            ));
        }
        if !(0.0..=1.0).contains(&d.reclaim_xp_refund_percent) {
            errs.push((
                "death.reclaim_xp_refund_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.resurrect_xp_refund_percent) {
            errs.push((
                "death.resurrect_xp_refund_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.0..=0.75).contains(&d.revive_sickness_penalty_percent) {
            errs.push((
                "death.revive_sickness_penalty_percent".into(),
                "must be between 0.0 and 0.75".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.death_durability_loss_percent) {
            errs.push((
                "death.death_durability_loss_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.revive_extra_durability_loss_percent) {
            errs.push((
                "death.revive_extra_durability_loss_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.01..=1.0).contains(&d.temple_respawn_hp_percent) {
            errs.push((
                "death.temple_respawn_hp_percent".into(),
                "must be between 0.01 and 1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.temple_respawn_mana_percent) {
            errs.push((
                "death.temple_respawn_mana_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&d.temple_respawn_stamina_percent) {
            errs.push((
                "death.temple_respawn_stamina_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !matches!(
            d.player_corpse_loot_rule.to_ascii_lowercase().as_str(),
            "owner_only" | "group" | "public"
        ) {
            errs.push((
                "death.player_corpse_loot_rule".into(),
                format!(
                    "invalid loot rule '{}' (expected owner_only, group, or public)",
                    d.player_corpse_loot_rule
                ),
            ));
        }

        // [regen]
        let r = &self.regen;
        if r.tick_min_secs == 0 || r.tick_min_secs > r.tick_max_secs {
            errs.push((
                "regen.tick_min_secs".into(),
                "must be >= 1 and <= tick_max_secs".into(),
            ));
        }
        for (name, val) in [
            ("regen.rest_mult_standing", r.rest_mult_standing),
            ("regen.rest_mult_sitting", r.rest_mult_sitting),
            ("regen.rest_mult_resting", r.rest_mult_resting),
            ("regen.rest_mult_sleeping", r.rest_mult_sleeping),
            ("regen.rest_mult_in_combat", r.rest_mult_in_combat),
        ] {
            if val < 0.0 || !val.is_finite() {
                errs.push((name.into(), "must be a finite number >= 0.0".into()));
            }
        }

        // [groups]
        let g = &self.groups;
        if g.max_members < 2 {
            errs.push(("groups.max_members".into(), "must be at least 2".into()));
        }
        if g.invite_timeout_secs == 0 {
            errs.push((
                "groups.invite_timeout_secs".into(),
                "must be at least 1".into(),
            ));
        }
        if g.xp_bonus_per_member < 0.0 || !g.xp_bonus_per_member.is_finite() {
            errs.push((
                "groups.xp_bonus_per_member".into(),
                "must be a finite number >= 0.0".into(),
            ));
        }

        // [economy]
        let e = &self.economy;
        if e.max_inventory_items == 0 {
            errs.push((
                "economy.max_inventory_items".into(),
                "must be at least 1".into(),
            ));
        }
        if !(0.0..=1.0).contains(&e.haggle_default_floor) {
            errs.push((
                "economy.haggle_default_floor".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&e.haggle_default_insult_floor) {
            errs.push((
                "economy.haggle_default_insult_floor".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }
        if e.haggle_default_rounds == 0 {
            errs.push((
                "economy.haggle_default_rounds".into(),
                "must be at least 1".into(),
            ));
        }
        if e.max_report_chars < 10 {
            errs.push((
                "economy.max_report_chars".into(),
                "must be at least 10".into(),
            ));
        }

        // [world]
        let w = &self.world;
        if w.default_area_reset_secs < 10 {
            errs.push((
                "world.default_area_reset_secs".into(),
                "must be at least 10".into(),
            ));
        }
        if w.weather_tick_secs < 10 {
            errs.push((
                "world.weather_tick_secs".into(),
                "must be at least 10".into(),
            ));
        }
        if w.ai_wander_pulse_threshold == 0 {
            errs.push((
                "world.ai_wander_pulse_threshold".into(),
                "must be at least 1".into(),
            ));
        }
        if w.min_room_pulse_secs == 0
            || w.min_room_pulse_secs > w.default_room_pulse_secs
            || w.default_room_pulse_secs > w.max_room_pulse_secs
        {
            errs.push((
                "world.default_room_pulse_secs".into(),
                "must satisfy 1 <= min_room_pulse_secs <= default_room_pulse_secs <= max_room_pulse_secs".into(),
            ));
        }
        if w.recall_starting_rank == 0 {
            errs.push((
                "world.recall_starting_rank".into(),
                "must be at least 1".into(),
            ));
        }
        if !(0.0..=1.0).contains(&w.recall_stamina_cost_percent) {
            errs.push((
                "world.recall_stamina_cost_percent".into(),
                "must be between 0.0 and 1.0".into(),
            ));
        }

        errs
    }
}

static ACTIVE_GAME_RULES: OnceLock<RwLock<Arc<GameRules>>> = OnceLock::new();

fn rules_cell() -> &'static RwLock<Arc<GameRules>> {
    ACTIVE_GAME_RULES.get_or_init(|| RwLock::new(Arc::new(GameRules::default())))
}

/// Return the currently active global [`GameRules`] snapshot.
pub fn game_rules() -> Arc<GameRules> {
    rules_cell()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Replace the active global [`GameRules`] snapshot.
pub fn set_game_rules(rules: Arc<GameRules>) {
    let mut writer = rules_cell().write().unwrap_or_else(|e| e.into_inner());
    *writer = rules;
}

/// Returns `true` if `id` is a non-overridable built-in engine skill.
pub fn is_builtin_skill_id(id: &str) -> bool {
    id.eq_ignore_ascii_case("recall")
}

/// Return the built-in engine [`SkillDef`] for `recall`.
///
/// Worlds never need to create `content/skills/recall.toml` and cannot override it.
pub fn builtin_recall_skill() -> &'static SkillDef {
    static RECALL: OnceLock<SkillDef> = OnceLock::new();
    RECALL.get_or_init(|| {
        let mut s = SkillDef::new(
            "recall",
            "Recall",
            "Return to your bound recall point.",
            SkillType::Lore,
        );
        s.max_rank = 100;
        s.targeting = Targeting::SelfTarget;
        s.use_while_fighting = true;
        s.use_while_sitting = false;
        s.must_train = true;
        s
    })
}

#[cfg(test)]
pub(crate) fn global_rules_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_rules_toml_matches_defaults_and_has_no_inline_comments() {
        let parsed: GameRules =
            crate::content_version::parse_versioned_toml("rules", DEFAULT_RULES_TOML).unwrap();
        assert_eq!(parsed, GameRules::default());
        assert!(
            parsed.validate().is_empty(),
            "errors: {:?}",
            parsed.validate()
        );

        // Enforce above-line comment style: no trailing `#` on non-comment lines.
        for (idx, line) in DEFAULT_RULES_TOML.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            assert!(
                !trimmed.contains('#'),
                "inline comment found on line {}: {line}",
                idx + 1
            );
        }
    }

    #[test]
    fn test_partial_toml_uses_defaults() {
        let partial = r#"
[progression]
max_level = 60

[combat]
pvp_enabled = true
"#;
        let parsed: GameRules =
            crate::content_version::parse_versioned_toml("rules", partial).unwrap();
        assert_eq!(parsed.progression.max_level, 60);
        assert!(parsed.combat.pvp_enabled);
        assert_eq!(parsed.skills.practice_cap, 75);
        assert_eq!(parsed.groups.max_members, 6);
        assert!(parsed.validate().is_empty());
    }

    #[test]
    fn test_validate_catches_invalid_rules() {
        let mut r = GameRules::default();
        r.progression.max_level = 0;
        r.progression.attribute_min = 60;
        r.creation.point_buy_costs = vec![1, 2, 3];
        r.creation.allowed_stat_methods = vec!["invalid_method".into()];
        r.skills.practice_cap = 200;
        r.combat.unarmed_default_damage = "not_dice".into();
        r.death.true_death_hp = 5;
        r.regen.tick_min_secs = 120;
        r.regen.tick_max_secs = 60;
        r.groups.max_members = 1;
        r.world.min_room_pulse_secs = 50;
        r.world.default_room_pulse_secs = 10;

        let errs = r.validate();
        assert!(errs.iter().any(|(k, _)| k == "progression.max_level"));
        assert!(errs.iter().any(|(k, _)| k == "progression.attribute_min"));
        assert!(errs.iter().any(|(k, _)| k == "creation.point_buy_costs"));
        assert!(
            errs.iter()
                .any(|(k, _)| k == "creation.allowed_stat_methods")
        );
        assert!(errs.iter().any(|(k, _)| k == "skills.practice_cap"));
        assert!(
            errs.iter()
                .any(|(k, _)| k == "combat.unarmed_default_damage")
        );
        assert!(errs.iter().any(|(k, _)| k == "death.true_death_hp"));
        assert!(errs.iter().any(|(k, _)| k == "regen.tick_min_secs"));
        assert!(errs.iter().any(|(k, _)| k == "groups.max_members"));
        assert!(
            errs.iter()
                .any(|(k, _)| k == "world.default_room_pulse_secs")
        );
    }

    #[test]
    fn test_builtin_recall_rejected_in_registry_and_dynamic_skills() {
        let mut reg = crate::templates::TemplateRegistry::new();
        reg.skills.insert(
            "recall".into(),
            SkillDef::new("recall", "Custom Recall", "Override.", SkillType::Lore),
        );
        let errs = reg.validate();
        assert!(
            errs.iter().any(|e| e.message.contains("recall")),
            "expected built-in recall rejection, got: {errs:?}"
        );

        crate::register_dynamic_skill(crate::ScriptSkill {
            id: "recall".into(),
            name: "Recall".into(),
            short: "Override recall.".into(),
            command: Some("recall".into()),
            is_spell: false,
            topic: "Skills".into(),
            help_text: "Override.".into(),
            script: "recall.rhai".into(),
            restrictions: Default::default(),
        });
        assert!(crate::with_dynamic_skills(|r| !r
            .skills
            .contains_key("recall")));
    }

    #[test]
    fn test_custom_max_level_and_xp_table() {
        let mut rules = GameRules::default();
        rules.progression.max_level = 60;
        rules.progression.xp_table = Some(vec![0, 0, 200, 500, 1000]);

        let mut reg = crate::templates::TemplateRegistry::new();
        reg.rules = rules.clone();
        reg.classes.insert(
            "mage".into(),
            crate::templates::ClassTemplate {
                id: "mage".into(),
                name: "Mage".into(),
                description: "Caster.".into(),
                hit_die: 6,
                attribute_mods: crate::templates::ClassAttributeMods::default(),
                bab: "poor".into(),
                fort_save: "poor".into(),
                ref_save: "poor".into(),
                will_save: "good".into(),
                allowed_races: vec![],
                allowed_alignments: vec![],
                auto_skills: vec![],
                skill_pool: vec![],
                starting_skill_slots: 0,
                starting_items: vec![],
                starting_gold: crate::templates::WalletAmount::default(),
                deity_policy: crate::templates::DeityPolicy::Any,
                params: std::collections::HashMap::new(),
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
            },
        );
        let mut skill = SkillDef::new("nova", "Nova", "Big boom.", SkillType::Magic);
        skill.class_levels.insert("mage".into(), 55);
        reg.skills.insert("nova".into(), skill);
        assert!(
            reg.validate().is_empty(),
            "level 55 should be valid when max_level=60: {:?}",
            reg.validate()
        );

        reg.skills
            .get_mut("nova")
            .unwrap()
            .class_levels
            .insert("mage".into(), 61);
        assert!(!reg.validate().is_empty());

        let xp = crate::Experience(250);
        assert_eq!(crate::Experience::for_level_with(3, &rules), 500);
        assert_eq!(xp.to_next_level_with(2, &rules), 250);
        assert_eq!(xp.to_next_level_with(60, &rules), 0);
    }

    #[test]
    fn test_initial_skills_auto_seeds_builtin_recall_from_rules() {
        let mut reg = crate::templates::TemplateRegistry::new();
        reg.rules.world.recall_starting_rank = 65;
        let init = crate::initial_skills_for_groups(&reg, "mage", &[], &[], &[], 1);
        assert_eq!(init.get("recall").copied(), Some(65));
        assert_eq!(
            reg.get_skill("recall").map(|s| s.id.as_str()),
            Some("recall")
        );
    }

    #[test]
    fn test_rom_practice_gain_and_resources_respect_custom_rules() {
        let mut rules = GameRules::default();
        rules.skills.practice_gain_base = 20;
        rules.skills.practice_gain_min = 12;
        rules.skills.practice_gain_max = 25;
        rules.skills.practice_int_scale = 2;
        assert_eq!(crate::rom_practice_gain_with(10, &rules), 20);
        assert_eq!(crate::rom_practice_gain_with(20, &rules), 25);
        assert_eq!(crate::rom_practice_gain_with(2, &rules), 12);

        rules.regen.mana_per_level = 10;
        rules.regen.mana_int_mult = 3;
        rules.regen.mana_wis_mult = 1;
        let mana = crate::Mana::from_formula_with(5, 14, 10, &rules);
        assert_eq!(mana.max, 5 * 10 + 14 * 3 + 10);
    }

    #[test]
    fn test_phase2_build_scaled_xp_level_diff_and_death_modes() {
        let rules = GameRules::default();
        assert_eq!(rules.progression.xp_mode, "build_scaled");
        assert_eq!(
            crate::Experience::xp_per_level_for_character(40, 1.0, &rules),
            1000
        );
        // +10 CP * 5% = 1.5x, * 1.2 race mult = 1800
        assert_eq!(
            crate::Experience::xp_per_level_for_character(50, 1.2, &rules),
            1800
        );
        assert_eq!(crate::scale_kill_xp_by_level_diff(100, 5, 5, &rules), 100);
        assert_eq!(crate::scale_kill_xp_by_level_diff(100, 7, 5, &rules), 130);
        assert_eq!(crate::scale_kill_xp_by_level_diff(100, 1, 10, &rules), 5);

        let mut world = crate::World::new();
        let room = world.spawn((crate::Room::new("Town", "Safe."),));
        let player = world.spawn((
            crate::Player::new(1),
            crate::Position::new(room),
            crate::RecallRoom(room),
            crate::Health::new(100),
            crate::Mana::new(50),
            crate::Stamina::new(50),
            crate::Level(10),
            crate::Experience(5000),
            crate::PlayerState::default(),
        ));
        let corpse = crate::systems::combat::handle_death(&mut world, player).unwrap();
        let lost = world
            .query_one::<&crate::Corpse>(corpse)
            .unwrap()
            .get()
            .unwrap()
            .death_xp_lost;
        assert_eq!(lost, 500);
        assert!(matches!(
            world
                .query_one::<&crate::PlayerState>(player)
                .unwrap()
                .get()
                .unwrap(),
            crate::PlayerState::Dead
        ));

        crate::apply_reclaim_grace(&mut world, player, 10);
        assert!(crate::has_reclaim_grace(&world, player));
        crate::clear_reclaim_grace(&mut world, player);
        assert!(!crate::has_reclaim_grace(&world, player));
    }
}
