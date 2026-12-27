use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Default practice cap (%) for ROM 2.4-style skill/spell groups.
pub const PRACTICE_CAP_DEFAULT: u16 = 75;

/// Default maximum proficiency (%) reachable through live use.
pub const MAX_SKILL_RANK: u16 = 100;

/// Marker component for NPC mobiles that can train skills.
/// Attached to NPC entities spawned from mob templates with `trainer_types`.
#[derive(Debug, Clone)]
pub struct Trainer {
    pub trainer_types: Vec<String>,
}

/// Marker component for NPC mobiles that can serve as bankers.
/// Attached to NPC entities spawned from mob templates with `banker = true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Banker;

impl Trainer {
    pub fn new(trainer_types: Vec<String>) -> Self {
        Trainer { trainer_types }
    }

    pub fn can_train(&self, skill_type: &str) -> bool {
        self.trainer_types.is_empty() || self.trainer_types.iter().any(|t| t == skill_type)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillType {
    Combat,
    Magic,
    Craft,
    Lore,
    Physical,
    Social,
}

impl SkillType {
    pub fn all() -> &'static [SkillType] {
        &[
            SkillType::Combat,
            SkillType::Magic,
            SkillType::Craft,
            SkillType::Lore,
            SkillType::Physical,
            SkillType::Social,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            SkillType::Combat => "combat",
            SkillType::Magic => "magic",
            SkillType::Craft => "craft",
            SkillType::Lore => "lore",
            SkillType::Physical => "physical",
            SkillType::Social => "social",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Targeting {
    #[default]
    SelfTarget,
    Single {
        range: u8,
    },
    Room,
    Area {
        radius: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum ResourceCost {
    #[default]
    None,
    Stamina(u16),
    Mana(u16),
    Energy(u16),
    Psi(u16),
    Gold(u64),
    Xp(u64),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum EffectTemplate {
    Damage {
        dice: String,
    },
    Heal {
        dice: String,
    },
    Buff {
        stat: String,
        amount: i32,
        duration: u32,
    },
    Debuff {
        stat: String,
        amount: i32,
        duration: u32,
    },
    Teleport {
        room: String,
    },
    Script {
        id: String,
    },
    Spawn {
        mob_id: String,
        count: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemporaryEffect {
    pub effect: EffectTemplate,
    pub remaining_secs: u32,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct SkillCooldowns {
    pub cooldowns: HashMap<String, u32>,
}

impl SkillCooldowns {
    pub fn set_cooldown(&mut self, skill_id: String, secs: u32) {
        if secs == 0 {
            self.cooldowns.remove(&skill_id);
        } else {
            self.cooldowns.insert(skill_id, secs);
        }
    }

    pub fn is_on_cooldown(&self, skill_id: &str) -> bool {
        self.cooldowns.get(skill_id).copied().unwrap_or(0) > 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub skill_type: SkillType,
    pub max_rank: u16,

    #[serde(default)]
    pub level_requirement: u8,
    #[serde(default)]
    pub cooldown_secs: u32,
    #[serde(default)]
    pub cast_time_ms: u64,
    #[serde(default)]
    pub targeting: Targeting,
    #[serde(default)]
    pub cost: ResourceCost,
    #[serde(default)]
    pub effect: Option<EffectTemplate>,
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub requires_skill: Option<String>,
    #[serde(default)]
    pub must_train: bool,
    #[serde(default)]
    pub trainer_types: Vec<String>,
    #[serde(default)]
    pub use_while_fighting: bool,
    #[serde(default)]
    pub use_while_sitting: bool,

    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,

    #[serde(default)]
    pub is_spell: bool,
    #[serde(default)]
    pub class_levels: HashMap<String, u8>,
    #[serde(default)]
    pub class_costs: HashMap<String, u16>,
}

impl SkillDef {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        skill_type: SkillType,
    ) -> Self {
        SkillDef {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            skill_type,
            max_rank: MAX_SKILL_RANK,
            level_requirement: 1,
            cooldown_secs: 0,
            cast_time_ms: 0,
            targeting: Targeting::SelfTarget,
            cost: ResourceCost::None,
            effect: None,
            allowed_classes: Vec::new(),
            allowed_races: Vec::new(),
            requires_skill: None,
            must_train: false,
            trainer_types: Vec::new(),
            use_while_fighting: true,
            use_while_sitting: false,
            script: None,
            params: HashMap::new(),
            is_spell: false,
            class_levels: HashMap::new(),
            class_costs: HashMap::new(),
        }
    }

    pub fn unlock_level_for_class(&self, class_id: &str) -> u8 {
        self.class_levels
            .get(class_id)
            .copied()
            .unwrap_or_else(|| self.level_requirement.max(1))
    }

    pub fn cp_cost_for_class(&self, class_id: &str) -> Option<u16> {
        self.class_costs.get(class_id).copied()
    }

    pub fn is_passive(&self) -> bool {
        self.effect.is_none()
            && self.script.as_deref().is_none_or(str::is_empty)
            && matches!(self.cost, ResourceCost::None)
    }
}

/// Tracks per-entity skill ranks.
#[derive(Debug, Clone)]
pub struct LearnedSkills {
    pub skills: HashMap<String, u16>,
}

impl LearnedSkills {
    pub fn new() -> Self {
        LearnedSkills {
            skills: HashMap::new(),
        }
    }

    pub fn grant(&mut self, skill_id: impl Into<String>) {
        self.skills.entry(skill_id.into()).or_insert(1);
    }

    pub fn has(&self, skill_id: &str) -> bool {
        self.skills.contains_key(skill_id)
    }

    pub fn rank(&self, skill_id: &str) -> u16 {
        self.skills.get(skill_id).copied().unwrap_or(0)
    }

    pub fn set_rank(&mut self, skill_id: &str, rank: u16) {
        self.skills.insert(skill_id.to_string(), rank);
    }
}

impl Default for LearnedSkills {
    fn default() -> Self {
        Self::new()
    }
}

/// Tracks a character's chosen ROM 2.4 skill/spell groups and standalone picks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedGroups {
    #[serde(default)]
    pub groups: HashSet<String>,
    #[serde(default)]
    pub standalone_skills: HashSet<String>,
    #[serde(default)]
    pub creation_points: u16,
}

impl LearnedGroups {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.standalone_skills.is_empty()
    }

    pub fn add_group(&mut self, id: impl Into<String>) {
        self.groups.insert(id.into());
    }

    pub fn has_group(&self, id: &str) -> bool {
        self.groups.contains(id)
    }

    pub fn add_standalone(&mut self, id: impl Into<String>) {
        self.standalone_skills.insert(id.into());
    }

    pub fn has_standalone(&self, id: &str) -> bool {
        self.standalone_skills.contains(id)
    }
}

/// Resource holding max skill rank per level for a given skill type.
#[derive(Debug, Clone)]
pub struct SkillCap {
    pub skill_type: SkillType,
    pub base_cap: u16,
    pub per_level: u16,
}

impl SkillCap {
    pub fn new(skill_type: SkillType) -> Self {
        SkillCap {
            skill_type,
            base_cap: 5,
            per_level: 5,
        }
    }

    pub fn for_level(&self, level: u8) -> u16 {
        self.base_cap + self.per_level * level as u16
    }

    pub fn defaults() -> Vec<SkillCap> {
        SkillType::all()
            .iter()
            .map(|&st| SkillCap::new(st))
            .collect()
    }
}

fn default_true() -> bool {
    true
}

/// Parameterized usage restrictions for dynamic skills, spells, and entity commands.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommandRestrictions {
    #[serde(default)]
    pub allowed_classes: Vec<String>,
    #[serde(default)]
    pub allowed_races: Vec<String>,
    #[serde(default)]
    pub min_level: u8,
    #[serde(default)]
    pub required_deity: Option<String>,
    #[serde(default)]
    pub requires_equipped: bool,
    #[serde(default)]
    pub script_predicate: Option<String>,
    #[serde(default)]
    pub rejection_message: Option<String>,
}

/// Contextual command attached to a specific entity (item, room, mob, object).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityCommandDef {
    pub command_name: String,
    pub help_text: String,
    pub script: String,
    #[serde(default)]
    pub restrictions: CommandRestrictions,
    #[serde(default)]
    pub get_message: Option<String>,
    #[serde(default)]
    pub equip_message: Option<String>,
    #[serde(default)]
    pub unequip_message: Option<String>,
    #[serde(default)]
    pub examine_hint: Option<String>,
}

/// Conditions under which an active script effect automatically expires.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectExpireCondition {
    Timer,
    ExitCombat,
    ChangeStance,
    Custom { condition_id: String },
}

impl EffectExpireCondition {
    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "exit_combat" => EffectExpireCondition::ExitCombat,
            "change_stance" => EffectExpireCondition::ChangeStance,
            "timer" => EffectExpireCondition::Timer,
            other => EffectExpireCondition::Custom {
                condition_id: other.to_string(),
            },
        }
    }
}

/// Active script effect (buff, debuff, aura, temporary weapon enchant).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveScriptEffect {
    pub id: String,
    pub display_name: String,
    pub source: String,
    pub description: String,
    pub remaining_secs: u32,
    #[serde(default)]
    pub expire_message: Option<String>,
    #[serde(default)]
    pub affects_display: Option<String>,
    #[serde(default = "default_true")]
    pub show_remaining_time: bool,
    #[serde(default = "default_true")]
    pub visible_in_affects: bool,
    #[serde(default)]
    pub name_prefix: Option<String>,
    #[serde(default)]
    pub name_suffix: Option<String>,
    #[serde(default)]
    pub short_desc_override: Option<String>,
    #[serde(default)]
    pub visible_on_look: bool,
    #[serde(default)]
    pub look_aura: Option<String>,
    #[serde(default)]
    pub expire_conditions: Vec<EffectExpireCondition>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

/// Component storing active temporary script effects on an entity or item.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveScriptEffects {
    pub effects: Vec<ActiveScriptEffect>,
}

impl ActiveScriptEffects {
    pub fn add_or_replace(&mut self, effect: ActiveScriptEffect) {
        self.effects.retain(|e| e.id != effect.id);
        self.effects.push(effect);
    }

    pub fn remove(&mut self, id: &str) -> Option<ActiveScriptEffect> {
        if let Some(pos) = self.effects.iter().position(|e| e.id == id) {
            Some(self.effects.remove(pos))
        } else {
            None
        }
    }

    pub fn has(&self, id: &str) -> bool {
        self.effects.iter().any(|e| e.id == id)
    }
}

/// Conditions for permanent passive affects on items or entities.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PassiveCondition {
    None,
    RequiresSet { set_id: String, count: u8 },
    RequiresClass { classes: Vec<String> },
    RequiresRace { races: Vec<String> },
    ScriptCondition { script: String },
}

/// Permanent passive affect bestowed by an item, equipment set, or entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermanentAffectDef {
    pub id: String,
    pub name: String,
    pub stat: String,
    pub amount: i32,
    pub condition: PassiveCondition,
    #[serde(default)]
    pub affects_display: Option<String>,
}

/// Component attached to items or entities holding permanent passive affects.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PermanentItemAffects {
    pub affects: Vec<PermanentAffectDef>,
}

/// Component attached to items, rooms, or entities holding custom contextual commands.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityCommands {
    pub commands: Vec<EntityCommandDef>,
}

impl EntityCommands {
    pub fn new() -> Self {
        EntityCommands {
            commands: Vec::new(),
        }
    }

    pub fn add(
        &mut self,
        command_name: impl Into<String>,
        script: impl Into<String>,
        help_text: impl Into<String>,
    ) {
        self.add_with_req(command_name, script, help_text, false);
    }

    pub fn add_with_req(
        &mut self,
        command_name: impl Into<String>,
        script: impl Into<String>,
        help_text: impl Into<String>,
        requires_equipped: bool,
    ) {
        self.add_full(EntityCommandDef {
            command_name: command_name.into(),
            script: script.into(),
            help_text: help_text.into(),
            restrictions: CommandRestrictions {
                requires_equipped,
                ..Default::default()
            },
            ..Default::default()
        });
    }

    pub fn add_full(&mut self, cmd: EntityCommandDef) {
        self.commands.retain(|c| c.command_name != cmd.command_name);
        self.commands.push(cmd);
    }

    pub fn find_exact(&self, name: &str) -> Option<&EntityCommandDef> {
        let name_lower = name.to_lowercase();
        self.commands
            .iter()
            .find(|c| c.command_name.to_lowercase() == name_lower)
    }

    pub fn find(&self, name: &str) -> Option<&EntityCommandDef> {
        let name_lower = name.to_lowercase();
        self.commands
            .iter()
            .find(|c| c.command_name.to_lowercase() == name_lower)
            .or_else(|| {
                self.commands
                    .iter()
                    .find(|c| c.command_name.to_lowercase().starts_with(&name_lower))
            })
    }
}
