use super::defs::*;
use super::weather::WeatherConfig;
use crate::components::{EffectTemplate, EquipmentSlot, SkillDef};
use std::collections::{HashMap, HashSet, VecDeque};
use std::str::FromStr;

/// Canonical stat names recognized by `resolve_attr_idx` and `get_stat_bonus`.
pub const VALID_STAT_NAMES: &[&str] = &[
    "strength",
    "dexterity",
    "intelligence",
    "wisdom",
    "constitution",
    "charisma",
    "ac",
    "armor_class",
    "damage",
    "attack",
    "hit",
    "to_hit",
    "dodge",
];

/// Returns `true` if `stat` matches a canonical runtime stat identifier (case-insensitive).
pub fn is_valid_stat_name(stat: &str) -> bool {
    VALID_STAT_NAMES
        .iter()
        .any(|valid| valid.eq_ignore_ascii_case(stat))
}

fn format_invalid_stat_msg(stat: &str) -> String {
    if stat.eq_ignore_ascii_case("armor") {
        "unknown stat 'armor' (did you mean 'ac'?)".to_string()
    } else {
        format!(
            "unknown stat '{stat}'; valid stats: {}",
            VALID_STAT_NAMES.join(", ")
        )
    }
}

fn is_non_euclidean_area(area: &AreaTemplate) -> bool {
    area.flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("non_euclidean"))
}

fn is_non_euclidean_room(room: &RoomTemplate) -> bool {
    room.flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("non_euclidean"))
}

fn exit_dir_offset(dir: &str) -> Option<(i32, i32, i32)> {
    match normalize_exit_dir(dir).as_str() {
        "north" => Some((0, -1, 0)),
        "south" => Some((0, 1, 0)),
        "east" => Some((1, 0, 0)),
        "west" => Some((-1, 0, 0)),
        "northeast" => Some((1, -1, 0)),
        "northwest" => Some((-1, -1, 0)),
        "southeast" => Some((1, 1, 0)),
        "southwest" => Some((-1, 1, 0)),
        "up" => Some((0, 0, 1)),
        "down" => Some((0, 0, -1)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Derived indices — pre-computed lookup tables
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct DerivedIndices {
    /// Set ID → item template IDs that belong to it
    pub items_by_set: HashMap<String, Vec<String>>,
    /// Equipment slot name → item template IDs for that slot
    pub items_by_slot: HashMap<String, Vec<String>>,
    /// Lowercase reserved names blocked for everyone (system, creatures, custom, in-game entities/commands).
    pub reserved_all: HashSet<String>,
    /// Lowercase names reserved exclusively for Immortal+ staff accounts.
    pub reserved_imm_only: HashSet<String>,
    /// Lowercase prefixes reserved exclusively for Immortal+ staff accounts.
    pub reserved_imm_prefixes: Vec<String>,
}

const BUILTIN_RESERVED_SYSTEM: &[&str] = &[
    "all",
    "any",
    "back",
    "both",
    "cancel",
    "corpse",
    "create",
    "delete",
    "done",
    "each",
    "everyone",
    "exit",
    "group",
    "guest",
    "help",
    "here",
    "info",
    "list",
    "logout",
    "look",
    "me",
    "motd",
    "myself",
    "nobody",
    "none",
    "nothing",
    "party",
    "player",
    "quit",
    "random",
    "remove",
    "reroll",
    "reset",
    "room",
    "self",
    "skip",
    "someone",
    "something",
    "target",
    "undo",
    "void",
    "who",
];

const BUILTIN_RESERVED_IMM_ONLY: &[&str] = &[
    "admin",
    "administrator",
    "builder",
    "coder",
    "creator",
    "deity",
    "demigod",
    "dev",
    "developer",
    "dm",
    "gamemaster",
    "gm",
    "god",
    "goddess",
    "imm",
    "immortal",
    "implementor",
    "mod",
    "moderator",
    "operator",
    "overlord",
    "overseer",
    "owner",
    "root",
    "server",
    "staff",
    "superuser",
    "sysop",
    "system",
    "wiz",
    "wizard",
];

const BUILTIN_RESERVED_IMM_PREFIXES: &[&str] =
    &["admin", "sysop", "staff", "imm", "god", "gm", "mod"];

const RESERVED_STOP_WORDS: &[&str] = &[
    "the", "and", "for", "from", "with", "into", "onto", "over", "under", "near", "that", "this",
    "its", "his", "her", "their", "our", "your",
];

fn insert_reserved_token(set: &mut HashSet<String>, raw: &str) {
    let trimmed = raw.trim().to_ascii_lowercase();
    if !trimmed.is_empty() {
        set.insert(trimmed);
    }
}

fn insert_reserved_name_and_words(set: &mut HashSet<String>, id: &str, name: &str) {
    insert_reserved_token(set, id);
    insert_reserved_token(set, name);
    for word in name.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'' && c != '-') {
        let lower = word
            .trim_matches(|c| c == '\'' || c == '-')
            .to_ascii_lowercase();
        if lower.len() >= 3 && !RESERVED_STOP_WORDS.contains(&lower.as_str()) {
            set.insert(lower);
        }
    }
}

/// Check built-in reserved names when no `TemplateRegistry` is loaded.
pub fn is_builtin_reserved_name(name: &str, access_level: crate::AccessLevel) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if BUILTIN_RESERVED_SYSTEM.contains(&lower.as_str()) {
        return true;
    }
    if access_level < crate::AccessLevel::Immortal {
        if BUILTIN_RESERVED_IMM_ONLY.contains(&lower.as_str()) {
            return true;
        }
        if BUILTIN_RESERVED_IMM_PREFIXES
            .iter()
            .any(|p| lower.starts_with(p))
        {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Registry — holds all template types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct TemplateRegistry {
    pub races: HashMap<String, RaceTemplate>,
    pub classes: HashMap<String, ClassTemplate>,
    pub items: HashMap<String, ItemTemplate>,
    pub mobs: HashMap<String, MobTemplate>,
    pub stances: HashMap<String, StanceDef>,
    pub sets: HashMap<String, SetDef>,
    pub affixes: HashMap<String, AffixDef>,
    pub passives: HashMap<String, PassiveDef>,
    pub areas: HashMap<String, AreaTemplate>,
    pub skills: HashMap<String, SkillDef>,
    pub skill_groups: HashMap<String, SkillGroupDef>,
    pub shops: HashMap<String, ShopTemplate>,
    pub deities: HashMap<String, DeityTemplate>,
    pub quests: HashMap<String, QuestDef>,
    pub factions: HashMap<String, FactionDef>,
    pub recipes: HashMap<String, RecipeDef>,
    pub socials: HashMap<String, SocialDef>,
    pub weather: Option<WeatherConfig>,
    pub reserved_names: ReservedNamesConfig,
    pub rules: crate::GameRules,
    pub indices: DerivedIndices,
}

impl TemplateRegistry {
    pub fn new() -> Self {
        TemplateRegistry::default()
    }

    /// Validate all templates and return any errors found.
    pub fn validate(&self) -> Vec<ValidationError> {
        let mut errors = Vec::new();
        let max_level = self.rules.progression.max_level;

        // Validate world gameplay rules (content/rules.toml)
        for (field, message) in self.rules.validate() {
            errors.push(ValidationError {
                template_type: "rules",
                template_id: "rules".into(),
                field,
                message,
            });
        }

        // Validate race ↔ class cross-references and race age/appearance bounds
        for (id, race) in &self.races {
            for class_id in &race.allowed_classes {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "race",
                        template_id: id.clone(),
                        field: "allowed_classes".into(),
                        message: format!("references unknown class template: {class_id}"),
                    });
                }
            }

            let age_min = race.effective_age_min();
            if race.age_max == 0 {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "age_max".into(),
                    message: "age_max must be greater than 0".into(),
                });
            }
            if age_min > race.age_default {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "age_min".into(),
                    message: format!(
                        "age_min ({age_min}) must be <= age_default ({})",
                        race.age_default
                    ),
                });
            }
            if race.age_default > race.age_max {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "age_default".into(),
                    message: format!(
                        "age_default ({}) must be <= age_max ({})",
                        race.age_default, race.age_max
                    ),
                });
            }

            let b = &race.appearance_bounds;
            if b.height_min == 0 || b.height_min > b.height_max {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "appearance_bounds.height_min".into(),
                    message: format!(
                        "height_min ({}) must be > 0 and <= height_max ({})",
                        b.height_min, b.height_max
                    ),
                });
            }
            if let Some(h_def) = b.height_default
                && (h_def < b.height_min || h_def > b.height_max)
            {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "appearance_bounds.height_default".into(),
                    message: format!(
                        "height_default ({h_def}) must be within height_min..=height_max ({}..={})",
                        b.height_min, b.height_max
                    ),
                });
            }
            if b.weight_min == 0 || b.weight_min > b.weight_max {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "appearance_bounds.weight_min".into(),
                    message: format!(
                        "weight_min ({}) must be > 0 and <= weight_max ({})",
                        b.weight_min, b.weight_max
                    ),
                });
            }
            if let Some(w_def) = b.weight_default
                && (w_def < b.weight_min || w_def > b.weight_max)
            {
                errors.push(ValidationError {
                    template_type: "race",
                    template_id: id.clone(),
                    field: "appearance_bounds.weight_default".into(),
                    message: format!(
                        "weight_default ({w_def}) must be within weight_min..=weight_max ({}..={})",
                        b.weight_min, b.weight_max
                    ),
                });
            }
            for (opt_default, allowed, field_name) in [
                (
                    b.build_default.as_deref(),
                    b.allowed_builds.as_slice(),
                    "appearance_bounds.build_default",
                ),
                (
                    b.hair_style_default.as_deref(),
                    b.allowed_hair_styles.as_slice(),
                    "appearance_bounds.hair_style_default",
                ),
                (
                    b.hair_color_default.as_deref(),
                    b.allowed_hair_colors.as_slice(),
                    "appearance_bounds.hair_color_default",
                ),
                (
                    b.eye_color_default.as_deref(),
                    b.allowed_eye_colors.as_slice(),
                    "appearance_bounds.eye_color_default",
                ),
                (
                    b.skin_tone_default.as_deref(),
                    b.allowed_skin_tones.as_slice(),
                    "appearance_bounds.skin_tone_default",
                ),
            ] {
                if let Some(val) = opt_default
                    && !allowed.is_empty()
                    && !allowed.iter().any(|a| a.eq_ignore_ascii_case(val))
                {
                    errors.push(ValidationError {
                        template_type: "race",
                        template_id: id.clone(),
                        field: field_name.into(),
                        message: format!(
                            "default value '{val}' is not in allowed list {allowed:?}"
                        ),
                    });
                }
            }
        }

        for (id, class) in &self.classes {
            for race_id in &class.allowed_races {
                if !self.races.contains_key(race_id) {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "allowed_races".into(),
                        message: format!("references unknown race template: {race_id}"),
                    });
                }
            }
            if let DeityPolicy::Subset(list) = &class.deity_policy {
                for deity_id in list {
                    if !self.deities.contains_key(deity_id) {
                        errors.push(ValidationError {
                            template_type: "class",
                            template_id: id.clone(),
                            field: "deity_policy".into(),
                            message: format!("subset references unknown deity: {deity_id}"),
                        });
                    }
                }
            }

            // Class ↔ skill references & allowed_classes consistency
            for (field, skill_list) in [
                ("auto_skills", &class.auto_skills),
                ("skill_pool", &class.skill_pool),
            ] {
                for skill_id in skill_list {
                    let Some(skill) = self.get_skill(skill_id) else {
                        errors.push(ValidationError {
                            template_type: "class",
                            template_id: id.clone(),
                            field: field.into(),
                            message: format!("references unknown skill: {skill_id}"),
                        });
                        continue;
                    };
                    if !skill.allowed_classes.is_empty()
                        && !skill.allowed_classes.iter().any(|c| c == id)
                    {
                        errors.push(ValidationError {
                            template_type: "class",
                            template_id: id.clone(),
                            field: field.into(),
                            message: format!(
                                "includes skill '{skill_id}', whose allowed_classes {:?} excludes '{id}'",
                                skill.allowed_classes
                            ),
                        });
                    }
                }
            }

            // ROM 2.4 skill group references
            for (field, group_list) in [
                ("base_groups", &class.base_groups),
                ("default_groups", &class.default_groups),
                ("allowed_groups", &class.allowed_groups),
            ] {
                for group_id in group_list {
                    if !self.skill_groups.contains_key(group_id) {
                        errors.push(ValidationError {
                            template_type: "class",
                            template_id: id.clone(),
                            field: field.into(),
                            message: format!("references unknown skill group: {group_id}"),
                        });
                    }
                }
            }
            if !class.allowed_groups.is_empty() {
                for group_id in &class.default_groups {
                    if !class.allowed_groups.iter().any(|g| g == group_id) {
                        errors.push(ValidationError {
                            template_type: "class",
                            template_id: id.clone(),
                            field: "default_groups".into(),
                            message: format!(
                                "includes group '{group_id}' which is not listed in allowed_groups"
                            ),
                        });
                    }
                }
            }
            for skill_id in &class.default_skills {
                let Some(skill) = self.get_skill(skill_id) else {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "default_skills".into(),
                        message: format!("references unknown skill: {skill_id}"),
                    });
                    continue;
                };
                if !skill.allowed_classes.is_empty()
                    && !skill.allowed_classes.iter().any(|c| c == id)
                {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "default_skills".into(),
                        message: format!(
                            "includes skill '{skill_id}', whose allowed_classes {:?} excludes '{id}'",
                            skill.allowed_classes
                        ),
                    });
                }
            }

            // Class starting_items existence, level requirement, and allowed_classes consistency
            for item_id in &class.starting_items {
                let Some(item) = self.items.get(item_id) else {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "starting_items".into(),
                        message: format!("references unknown item: {item_id}"),
                    });
                    continue;
                };
                if !class.prestige && item.level_requirement > 1 {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "starting_items".into(),
                        message: format!(
                            "starting item '{item_id}' has level_requirement {} (> 1) for non-prestige class '{id}'",
                            item.level_requirement
                        ),
                    });
                }
                if !item.allowed_classes.is_empty() && !item.allowed_classes.iter().any(|c| c == id)
                {
                    errors.push(ValidationError {
                        template_type: "class",
                        template_id: id.clone(),
                        field: "starting_items".into(),
                        message: format!(
                            "starting item '{item_id}' restricts allowed_classes to {:?}, excluding '{id}'",
                            item.allowed_classes
                        ),
                    });
                }
            }
        }

        // Validate items
        for (id, item) in &self.items {
            // Set membership
            if let Some(set) = &item.set
                && !self.sets.contains_key(&set.id)
            {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "set.id".into(),
                    message: format!("references unknown set: {}", set.id),
                });
            }

            // Skill requirement
            if let Some(req) = &item.requires_skill
                && !self.skills.contains_key(&req.id)
            {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "requires_skill.id".into(),
                    message: format!("references unknown skill: {}", req.id),
                });
            }

            // Allowed classes
            for class_id in &item.allowed_classes {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "item",
                        template_id: id.clone(),
                        field: "allowed_classes".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
            }

            // Item type validation. item_type is a free-form label at runtime
            // (systems only ever compare it against shop buy-type lists), so
            // this list is advisory and tracks types shipped in content/.
            let valid_types = [
                "weapon",
                "armor",
                "potion",
                "scroll",
                "food",
                "drink",
                "container",
                "key",
                "quest",
                "misc",
                "treasure",
                "light",
                "wand",
            ];
            if !item.item_type.is_empty() && !valid_types.contains(&item.item_type.as_str()) {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "item_type".into(),
                    message: format!("invalid item type '{}'", item.item_type),
                });
            }

            // Rarity validation (drop tier: affix budget, display color)
            let valid_rarities = [
                "common",
                "uncommon",
                "rare",
                "epic",
                "legendary",
                "artifact",
            ];
            if !item.rarity.is_empty() && !valid_rarities.contains(&item.rarity.as_str()) {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "rarity".into(),
                    message: format!("invalid rarity '{}'", item.rarity),
                });
            }

            // Quality validation (craftsmanship: poor/standard/fine/masterwork)
            let valid_qualities = ["poor", "standard", "fine", "masterwork"];
            if !item.quality.is_empty() && !valid_qualities.contains(&item.quality.as_str()) {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "quality".into(),
                    message: format!("invalid quality '{}'", item.quality),
                });
            }

            // Weapon validation
            if let Some(ref w) = item.weapon {
                let valid_hands = [
                    "one_hand",
                    "two_hand",
                    "one_or_two_hand",
                    "onehand",
                    "twohand",
                    "one_hand_or_two_hand",
                ];
                if !w.hands.is_empty() && !valid_hands.contains(&w.hands.to_lowercase().as_str()) {
                    errors.push(ValidationError {
                        template_type: "item",
                        template_id: id.clone(),
                        field: "weapon.hands".into(),
                        message: format!("invalid hands mode '{}'", w.hands),
                    });
                }
            }

            // Armor validation
            if let Some(ref a) = item.armor
                && a.base < 0
            {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "armor.base".into(),
                    message: format!("armor base ({}) cannot be negative", a.base),
                });
            }

            // Allowed races
            for race_id in &item.allowed_races {
                if !self.races.contains_key(race_id) {
                    errors.push(ValidationError {
                        template_type: "item",
                        template_id: id.clone(),
                        field: "allowed_races".into(),
                        message: format!("references unknown race: {race_id}"),
                    });
                }
            }

            // Consumable depleted_template
            if let Some(ref c) = item.consumable
                && let Some(ref dep_id) = c.depleted_template
                && !self.items.contains_key(dep_id)
            {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "consumable.depleted_template".into(),
                    message: format!("references unknown item: {dep_id}"),
                });
            }

            // Container key_template_id
            if let Some(ref cont) = item.container
                && let Some(ref key_id) = cont.key_template_id
                && !self.items.contains_key(key_id)
            {
                errors.push(ValidationError {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "container.key_template_id".into(),
                    message: format!("references unknown item: {key_id}"),
                });
            }

            // Item triggers cast skill reference
            for (idx, tr) in item.triggers.iter().enumerate() {
                if !tr.cast.is_empty() && !self.skills.contains_key(&tr.cast) {
                    errors.push(ValidationError {
                        template_type: "item",
                        template_id: id.clone(),
                        field: format!("triggers[{idx}].cast"),
                        message: format!("references unknown skill: {}", tr.cast),
                    });
                }
            }
        }

        // Validate skills
        for (id, skill) in &self.skills {
            if crate::is_builtin_skill_id(id) || crate::is_builtin_skill_id(&skill.id) {
                errors.push(ValidationError {
                    template_type: "skill",
                    template_id: id.clone(),
                    field: "id".into(),
                    message: "skill 'recall' is a built-in engine skill and cannot be overridden"
                        .into(),
                });
            }
            for class_id in &skill.allowed_classes {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "skill",
                        template_id: id.clone(),
                        field: "allowed_classes".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
            }
            if let Some(ref req_id) = skill.requires_skill
                && !req_id.is_empty()
                && !self.skills.contains_key(req_id)
            {
                errors.push(ValidationError {
                    template_type: "skill",
                    template_id: id.clone(),
                    field: "requires_skill".into(),
                    message: format!("references unknown skill: {req_id}"),
                });
            }
            if let Some(EffectTemplate::Buff { stat, .. } | EffectTemplate::Debuff { stat, .. }) =
                &skill.effect
                && !is_valid_stat_name(stat)
            {
                errors.push(ValidationError {
                    template_type: "skill",
                    template_id: id.clone(),
                    field: "effect.stat".into(),
                    message: format_invalid_stat_msg(stat),
                });
            }
            for (class_id, &lvl) in &skill.class_levels {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "skill",
                        template_id: id.clone(),
                        field: "class_levels".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
                if lvl == 0 || lvl > max_level {
                    errors.push(ValidationError {
                        template_type: "skill",
                        template_id: id.clone(),
                        field: format!("class_levels.{class_id}"),
                        message: format!("unlock level {lvl} must be between 1 and {max_level}"),
                    });
                }
            }
            for class_id in skill.class_costs.keys() {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "skill",
                        template_id: id.clone(),
                        field: "class_costs".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
            }
        }

        // Validate skill groups (ROM 2.4)
        for (id, group) in &self.skill_groups {
            for class_id in group.class_costs.keys() {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "skill_group",
                        template_id: id.clone(),
                        field: "class_costs".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
            }
            for (idx, entry) in group.entries.iter().enumerate() {
                let skill = self.get_skill(&entry.skill_id);
                if skill.is_none() {
                    errors.push(ValidationError {
                        template_type: "skill_group",
                        template_id: id.clone(),
                        field: format!("entries[{idx}].skill_id"),
                        message: format!("references unknown skill: {}", entry.skill_id),
                    });
                }
                if entry.level == 0 || entry.level > max_level {
                    errors.push(ValidationError {
                        template_type: "skill_group",
                        template_id: id.clone(),
                        field: format!("entries[{idx}].level"),
                        message: format!(
                            "unlock level {} must be between 1 and {max_level}",
                            entry.level
                        ),
                    });
                }
                if entry.starting_rank == 0 {
                    errors.push(ValidationError {
                        template_type: "skill_group",
                        template_id: id.clone(),
                        field: format!("entries[{idx}].starting_rank"),
                        message: "starting_rank must be at least 1".into(),
                    });
                } else if let Some(s) = skill
                    && entry.starting_rank > s.max_rank
                {
                    errors.push(ValidationError {
                        template_type: "skill_group",
                        template_id: id.clone(),
                        field: format!("entries[{idx}].starting_rank"),
                        message: format!(
                            "starting_rank {} exceeds skill '{}' max_rank {}",
                            entry.starting_rank, entry.skill_id, s.max_rank
                        ),
                    });
                }
                for (class_id, &lvl) in &entry.class_levels {
                    if !self.classes.contains_key(class_id) {
                        errors.push(ValidationError {
                            template_type: "skill_group",
                            template_id: id.clone(),
                            field: format!("entries[{idx}].class_levels"),
                            message: format!("references unknown class: {class_id}"),
                        });
                    }
                    if lvl == 0 || lvl > max_level {
                        errors.push(ValidationError {
                            template_type: "skill_group",
                            template_id: id.clone(),
                            field: format!("entries[{idx}].class_levels.{class_id}"),
                            message: format!(
                                "unlock level {lvl} must be between 1 and {max_level}"
                            ),
                        });
                    }
                }
            }
        }

        // Validate stat names in sets, affixes, and passives
        for (id, set) in &self.sets {
            for (b_idx, bonus) in set.bonuses.iter().enumerate() {
                for (e_idx, eff) in bonus.effects.iter().enumerate() {
                    if eff.effect_type.eq_ignore_ascii_case("stat") {
                        match eff.stat.as_deref() {
                            Some(s) if !s.is_empty() && is_valid_stat_name(s) => {}
                            Some(s) if !s.is_empty() => {
                                errors.push(ValidationError {
                                    template_type: "set",
                                    template_id: id.clone(),
                                    field: format!("bonuses[{b_idx}].effects[{e_idx}].stat"),
                                    message: format_invalid_stat_msg(s),
                                });
                            }
                            _ => {
                                errors.push(ValidationError {
                                    template_type: "set",
                                    template_id: id.clone(),
                                    field: format!("bonuses[{b_idx}].effects[{e_idx}].stat"),
                                    message: "stat effect is missing a valid 'stat' name".into(),
                                });
                            }
                        }
                    }
                }
            }
        }

        for (id, affix) in &self.affixes {
            if affix.element.is_none()
                && let Some(ref s) = affix.stat
                && !s.is_empty()
                && !is_valid_stat_name(s)
            {
                errors.push(ValidationError {
                    template_type: "affix",
                    template_id: id.clone(),
                    field: "stat".into(),
                    message: format_invalid_stat_msg(s),
                });
            }
        }

        for (id, passive) in &self.passives {
            for (e_idx, eff) in passive.effects.iter().enumerate() {
                if (eff.effect_type.eq_ignore_ascii_case("stat")
                    || eff.effect_type.eq_ignore_ascii_case("stat_bonus"))
                    && !is_valid_stat_name(&eff.target)
                {
                    errors.push(ValidationError {
                        template_type: "passive",
                        template_id: id.clone(),
                        field: format!("effects[{e_idx}].target"),
                        message: format_invalid_stat_msg(&eff.target),
                    });
                }
            }
        }

        // Validate mobs
        for (id, mob) in &self.mobs {
            let mut has_two_hand_weapon = false;
            let mut has_shield = false;

            for eq_entry in &mob.equipment {
                if EquipmentSlot::from_str(&eq_entry.slot).is_err() {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: "equipment".into(),
                        message: format!("invalid equipment slot '{}'", eq_entry.slot),
                    });
                }
                if eq_entry.slot.eq_ignore_ascii_case("shield") {
                    has_shield = true;
                }
                match self.items.get(&eq_entry.template_id) {
                    None => {
                        errors.push(ValidationError {
                            template_type: "mob",
                            template_id: id.clone(),
                            field: "equipment".into(),
                            message: format!(
                                "references unknown item template: {}",
                                eq_entry.template_id
                            ),
                        });
                    }
                    Some(item) => {
                        if let Some(ref item_eq) = item.equipment
                            && !item_eq.slot.eq_ignore_ascii_case(&eq_entry.slot)
                        {
                            errors.push(ValidationError {
                                template_type: "mob",
                                template_id: id.clone(),
                                field: "equipment".into(),
                                message: format!(
                                    "item '{}' is equipped in slot '{}', but item slot is '{}'",
                                    eq_entry.template_id, eq_entry.slot, item_eq.slot
                                ),
                            });
                        }
                        if eq_entry.slot.eq_ignore_ascii_case("weapon")
                            && item.weapon.as_ref().is_some_and(|w| {
                                matches!(
                                    w.hands.to_lowercase().as_str(),
                                    "two_hand" | "twohand" | "two_handed" | "twohanded"
                                )
                            })
                        {
                            has_two_hand_weapon = true;
                        }
                    }
                }
            }

            if has_two_hand_weapon && has_shield {
                errors.push(ValidationError {
                    template_type: "mob",
                    template_id: id.clone(),
                    field: "equipment".into(),
                    message: "cannot equip both a two-handed weapon and a shield".into(),
                });
            }

            for entry in &mob.loot.entries {
                if !entry.item.is_empty() && !self.items.contains_key(&entry.item) {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: "loot".into(),
                        message: format!("references unknown item template: {}", entry.item),
                    });
                }
            }

            if let Some(ref race_id) = mob.race
                && !self.races.contains_key(race_id)
            {
                errors.push(ValidationError {
                    template_type: "mob",
                    template_id: id.clone(),
                    field: "race".into(),
                    message: format!("references unknown race: {race_id}"),
                });
            }

            if let Some(ref shop_id) = mob.shop
                && !self.shops.contains_key(shop_id)
            {
                errors.push(ValidationError {
                    template_type: "mob",
                    template_id: id.clone(),
                    field: "shop".into(),
                    message: format!("references unknown shop: {shop_id}"),
                });
            }

            for (idx, sk) in mob.skills.iter().enumerate() {
                if !self.skills.contains_key(&sk.id) {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: format!("skills[{idx}].id"),
                        message: format!("references unknown skill: {}", sk.id),
                    });
                }
            }

            let mut seen_factions = std::collections::HashSet::new();
            for (idx, entry) in mob.factions.iter().enumerate() {
                if !self.factions.contains_key(&entry.faction_id) {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: format!("factions[{idx}].faction_id"),
                        message: format!("references unknown faction: {}", entry.faction_id),
                    });
                }
                if !entry.faction_id.is_empty() && !seen_factions.insert(entry.faction_id.as_str())
                {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: format!("factions[{idx}].faction_id"),
                        message: format!("duplicate faction entry: {}", entry.faction_id),
                    });
                }
            }

            for fac_id in &mob.aggro_factions {
                if !self.factions.contains_key(fac_id) {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: "aggro_factions".into(),
                        message: format!("references unknown faction: {fac_id}"),
                    });
                }
            }

            for (idx, impact) in mob.kill_faction_impacts.iter().enumerate() {
                if !self.factions.contains_key(&impact.faction_id) {
                    errors.push(ValidationError {
                        template_type: "mob",
                        template_id: id.clone(),
                        field: format!("kill_faction_impacts[{idx}].faction_id"),
                        message: format!("references unknown faction: {}", impact.faction_id),
                    });
                }
            }
        }

        // Validate shops
        for (id, shop) in &self.shops {
            for (idx, entry) in shop.inventory.iter().enumerate() {
                if !self.items.contains_key(&entry.item) {
                    errors.push(ValidationError {
                        template_type: "shop",
                        template_id: id.clone(),
                        field: format!("inventory[{idx}].item"),
                        message: format!("references unknown item template: {}", entry.item),
                    });
                }
            }
        }

        // Validate passives referenced by race/class/items
        for race in self.races.values() {
            for ability in &race.racial_abilities {
                if !self.passives.contains_key(ability) {
                    errors.push(ValidationError {
                        template_type: "race",
                        template_id: race.id.clone(),
                        field: "racial_abilities".into(),
                        message: format!("references unknown passive: {ability}"),
                    });
                }
            }
        }

        // Validate areas and their rooms
        for (area_id, area) in &self.areas {
            for (room_id, room) in &area.rooms {
                for (dir, exit_tpl) in &room.exits {
                    let dest = exit_tpl.dest();
                    if let Some((target_area, target_room)) = dest.split_once(':') {
                        if !self.areas.contains_key(target_area) {
                            errors.push(ValidationError {
                                template_type: "area",
                                template_id: area_id.clone(),
                                field: format!("rooms.{room_id}.exits"),
                                message: format!("references unknown area '{target_area}'"),
                            });
                        } else if !self.room_exists(target_area, target_room) {
                            errors.push(ValidationError {
                                template_type: "area",
                                template_id: area_id.clone(),
                                field: format!("rooms.{room_id}.exits"),
                                message: format!(
                                    "references unknown room '{target_room}' in area '{target_area}'"
                                ),
                            });
                        }
                    } else if !area.rooms.contains_key(dest) {
                        errors.push(ValidationError {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.exits"),
                            message: format!(
                                "references unknown room '{dest}' in area '{area_id}'"
                            ),
                        });
                    }
                    if let ExitTemplate::Detailed {
                        key_id: Some(key_id),
                        ..
                    } = exit_tpl
                        && !key_id.trim().is_empty()
                        && !self.items.contains_key(key_id)
                    {
                        errors.push(ValidationError {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.exits.{dir}.key_id"),
                            message: format!("references unknown item: {key_id}"),
                        });
                    }
                }
                for portal in &room.portals {
                    if let Some((target_area, target_room)) = portal.dest.split_once(':') {
                        if !self.areas.contains_key(target_area) {
                            errors.push(ValidationError {
                                template_type: "area",
                                template_id: area_id.clone(),
                                field: format!("rooms.{room_id}.portals"),
                                message: format!("references unknown area '{target_area}'"),
                            });
                        } else if !self.room_exists(target_area, target_room) {
                            errors.push(ValidationError {
                                template_type: "area",
                                template_id: area_id.clone(),
                                field: format!("rooms.{room_id}.portals"),
                                message: format!(
                                    "references unknown room '{target_room}' in area '{target_area}'"
                                ),
                            });
                        }
                    } else if !area.rooms.contains_key(&portal.dest) {
                        errors.push(ValidationError {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.portals"),
                            message: format!(
                                "references unknown room '{}' in area '{}'",
                                portal.dest, area_id
                            ),
                        });
                    }
                }
                for entry in &room.content.mobs {
                    if !self.mobs.contains_key(&entry.template_id) {
                        errors.push(ValidationError {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.content.mobs"),
                            message: format!(
                                "references unknown mob template '{}'",
                                entry.template_id
                            ),
                        });
                    }
                }
                for entry in &room.content.items {
                    if !self.items.contains_key(&entry.template_id) {
                        errors.push(ValidationError {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.content.items"),
                            message: format!(
                                "references unknown item template '{}'",
                                entry.template_id
                            ),
                        });
                    }
                }
            }

            // Validate patrol_route & wander_rooms for mobs spawned in this area
            let mut area_mob_ids: HashSet<&str> = HashSet::new();
            for room in area.rooms.values() {
                for entry in &room.content.mobs {
                    area_mob_ids.insert(entry.template_id.as_str());
                }
            }
            for mob_id in area_mob_ids {
                let Some(mob) = self.mobs.get(mob_id) else {
                    continue;
                };
                for wr in &mob.wander_rooms {
                    if !area.rooms.contains_key(wr) {
                        errors.push(ValidationError {
                            template_type: "mob",
                            template_id: mob.id.clone(),
                            field: "wander_rooms".into(),
                            message: format!("references unknown room '{wr}' in area '{area_id}'"),
                        });
                    }
                }
                for pr in &mob.patrol_route {
                    if !area.rooms.contains_key(pr) {
                        errors.push(ValidationError {
                            template_type: "mob",
                            template_id: mob.id.clone(),
                            field: "patrol_route".into(),
                            message: format!("references unknown room '{pr}' in area '{area_id}'"),
                        });
                    }
                }
                for pair in mob.patrol_route.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    if a == b {
                        continue;
                    }
                    let Some(room_a) = area.rooms.get(a) else {
                        continue;
                    };
                    if !area.rooms.contains_key(b) {
                        continue;
                    }
                    let adjacent = room_a.exits.values().any(|ex| {
                        let (ta, tr) = ex
                            .dest()
                            .split_once(':')
                            .unwrap_or((area_id.as_str(), ex.dest()));
                        ta == area_id.as_str() && tr == b.as_str()
                    });
                    if !adjacent {
                        errors.push(ValidationError {
                            template_type: "mob",
                            template_id: mob.id.clone(),
                            field: "patrol_route".into(),
                            message: format!(
                                "non-adjacent patrol step '{a}' -> '{b}' in area '{area_id}'"
                            ),
                        });
                    }
                }
            }

            // Validate spawn entries
            for (i, spawn) in area.spawns.iter().enumerate() {
                if !area.rooms.contains_key(&spawn.room) {
                    errors.push(ValidationError {
                        template_type: "area",
                        template_id: area_id.clone(),
                        field: format!("spawns[{i}].room"),
                        message: format!(
                            "references unknown room '{}' in area '{}'",
                            spawn.room, area_id
                        ),
                    });
                }
            }
        }

        // A world with zero spawn points is valid: new characters and failed
        // spawn lookups fall back to the Void room. Boot-time callers surface
        // this as a warning rather than a validation error.

        // Validate deities
        for (id, deity) in &self.deities {
            if let Some(align) = &deity.alignment
                && !crate::components::Alignment::is_valid(align)
            {
                errors.push(ValidationError {
                    template_type: "deity",
                    template_id: id.clone(),
                    field: "alignment".into(),
                    message: format!("invalid alignment: {align}"),
                });
            }
            for race_id in &deity.allowed_races {
                if !self.races.contains_key(race_id) {
                    errors.push(ValidationError {
                        template_type: "deity",
                        template_id: id.clone(),
                        field: "allowed_races".into(),
                        message: format!("references unknown race: {race_id}"),
                    });
                }
            }
            for class_id in &deity.allowed_classes {
                if !self.classes.contains_key(class_id) {
                    errors.push(ValidationError {
                        template_type: "deity",
                        template_id: id.clone(),
                        field: "allowed_classes".into(),
                        message: format!("references unknown class: {class_id}"),
                    });
                }
            }
            if let Some(effect) = &deity.prayer_effect {
                for (field, val) in [
                    (
                        "prayer_effect.restore_hp_percent",
                        effect.restore_hp_percent,
                    ),
                    (
                        "prayer_effect.restore_mana_percent",
                        effect.restore_mana_percent,
                    ),
                    (
                        "prayer_effect.restore_stamina_percent",
                        effect.restore_stamina_percent,
                    ),
                ] {
                    if !val.is_finite() || !(0.0..=1.0).contains(&val) {
                        errors.push(ValidationError {
                            template_type: "deity",
                            template_id: id.clone(),
                            field: field.into(),
                            message: format!("must be between 0.0 and 1.0 (got {val})"),
                        });
                    }
                }
                if effect.restore_hp_flat < 0 {
                    errors.push(ValidationError {
                        template_type: "deity",
                        template_id: id.clone(),
                        field: "prayer_effect.restore_hp_flat".into(),
                        message: format!("must be non-negative (got {})", effect.restore_hp_flat),
                    });
                }
            }
            for align in &deity.allowed_alignments {
                if !crate::components::Alignment::is_valid(align) {
                    errors.push(ValidationError {
                        template_type: "deity",
                        template_id: id.clone(),
                        field: "allowed_alignments".into(),
                        message: format!("invalid alignment constraint: {align}"),
                    });
                }
            }
        }

        // Validate quests
        for (id, quest) in &self.quests {
            if let Some(giver) = &quest.giver_npc
                && !self.mobs.contains_key(giver)
            {
                errors.push(ValidationError {
                    template_type: "quest",
                    template_id: id.clone(),
                    field: "giver_npc".into(),
                    message: format!("references unknown mob: {giver}"),
                });
            }
            if let Some(turn_in) = &quest.turn_in_npc
                && !self.mobs.contains_key(turn_in)
            {
                errors.push(ValidationError {
                    template_type: "quest",
                    template_id: id.clone(),
                    field: "turn_in_npc".into(),
                    message: format!("references unknown mob: {turn_in}"),
                });
            }
            for prereq in &quest.prerequisites {
                if !self.quests.contains_key(prereq) {
                    errors.push(ValidationError {
                        template_type: "quest",
                        template_id: id.clone(),
                        field: "prerequisites".into(),
                        message: format!("references unknown quest prerequisite: {prereq}"),
                    });
                }
            }
            for (idx, obj) in quest.objectives.iter().enumerate() {
                match obj {
                    QuestObjective::Kill { mob, .. } => {
                        if !self.mobs.contains_key(mob) {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].mob", idx),
                                message: format!("references unknown mob: {mob}"),
                            });
                        }
                    }
                    QuestObjective::Gather { item, .. } => {
                        if !self.items.contains_key(item) {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].item", idx),
                                message: format!("references unknown item: {item}"),
                            });
                        }
                    }
                    QuestObjective::Deliver { item, npc } => {
                        if !self.items.contains_key(item) {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].item", idx),
                                message: format!("references unknown item: {item}"),
                            });
                        }
                        if !self.mobs.contains_key(npc) {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].npc", idx),
                                message: format!("references unknown mob: {npc}"),
                            });
                        }
                    }
                    QuestObjective::Explore { room } => {
                        let mut valid = false;
                        if let Some((area_id, room_id)) = room.split_once(':')
                            && let Some(area) = self.areas.get(area_id)
                            && area.rooms.contains_key(room_id)
                        {
                            valid = true;
                        }
                        if !valid {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].room", idx),
                                message: format!("references unknown room: {room}"),
                            });
                        }
                    }
                    QuestObjective::Talk { npc } => {
                        if !self.mobs.contains_key(npc) {
                            errors.push(ValidationError {
                                template_type: "quest",
                                template_id: id.clone(),
                                field: format!("objectives[{}].npc", idx),
                                message: format!("references unknown mob: {npc}"),
                            });
                        }
                    }
                }
            }
            for (idx, item_reward) in quest.rewards.items.iter().enumerate() {
                if !self.items.contains_key(&item_reward.item_template_id) {
                    errors.push(ValidationError {
                        template_type: "quest",
                        template_id: id.clone(),
                        field: format!("rewards.items[{}].item_template_id", idx),
                        message: format!(
                            "references unknown item: {}",
                            item_reward.item_template_id
                        ),
                    });
                }
            }
            for (idx, fac_reward) in quest.rewards.faction.iter().enumerate() {
                if !self.factions.contains_key(&fac_reward.faction_id) {
                    errors.push(ValidationError {
                        template_type: "quest",
                        template_id: id.clone(),
                        field: format!("rewards.faction[{idx}].faction_id"),
                        message: format!("references unknown faction: {}", fac_reward.faction_id),
                    });
                }
            }
        }

        // Validate faction relationships
        for (id, fac) in &self.factions {
            for target_fac in fac.relationships.keys() {
                if !self.factions.contains_key(target_fac) {
                    errors.push(ValidationError {
                        template_type: "faction",
                        template_id: id.clone(),
                        field: "relationships".into(),
                        message: format!("references unknown faction: {target_fac}"),
                    });
                }
            }
        }

        errors
    }

    /// Find the connecting return exit on the destination room of `(area_id, room_id, dir, exit_tpl)`.
    ///
    /// Returns `(target_area, target_room, rev_key, rev_exit_tpl)` when the destination room
    /// has an exit whose destination resolves back to `(area_id, room_id)`.
    pub fn find_connecting_return_exit<'a>(
        &'a self,
        area_id: &str,
        room_id: &str,
        dir: &str,
        exit_tpl: &ExitTemplate,
    ) -> Option<(&'a str, &'a str, &'a str, &'a ExitTemplate)> {
        let dest = exit_tpl.dest();
        let (target_area, target_room) = dest.split_once(':').unwrap_or((area_id, dest));
        let (target_area_key, area) = self.areas.get_key_value(target_area)?;
        let (target_room_key, target_room_tpl) = area.rooms.get_key_value(target_room)?;
        let target_area = target_area_key.as_str();
        let target_room = target_room_key.as_str();

        let is_self_loop = target_area == area_id && target_room == room_id;
        let expected_rev = reverse_exit_dir(dir);

        let mut matches: Vec<(&'a str, &'a ExitTemplate)> = target_room_tpl
            .exits
            .iter()
            .filter(|(k, rev_tpl)| {
                if is_self_loop && k.as_str() == dir {
                    return false;
                }
                let (ra, rr) = rev_tpl
                    .dest()
                    .split_once(':')
                    .unwrap_or((target_area, rev_tpl.dest()));
                ra == area_id && rr == room_id
            })
            .map(|(k, v)| (k.as_str(), v))
            .collect();

        matches.sort_by(|a, b| a.0.cmp(b.0));

        let (rev_key, rev_tpl) = matches
            .iter()
            .copied()
            .find(|(k, _)| normalize_exit_dir(k) == expected_rev)
            .or_else(|| matches.into_iter().next())?;

        Some((target_area, target_room, rev_key, rev_tpl))
    }

    /// Validate non-fatal template consistency warnings (e.g. mismatched bidirectional exit distances).
    pub fn validate_warnings(&self) -> Vec<ValidationWarning> {
        let mut warnings = Vec::new();

        for (id, item) in &self.items {
            if item.item_type == "armor" && item.armor.is_none() {
                warnings.push(ValidationWarning {
                    template_type: "item",
                    template_id: id.clone(),
                    field: "armor".into(),
                    message: "armor item has no [armor] base/bonus section".into(),
                });
            }
        }

        // Skill race coverage warnings (class allows a race that a pool skill excludes)
        for (cid, class) in &self.classes {
            for (field, skill_list) in [
                ("auto_skills", &class.auto_skills),
                ("skill_pool", &class.skill_pool),
            ] {
                for skill_id in skill_list {
                    let Some(skill) = self.skills.get(skill_id) else {
                        continue;
                    };
                    if skill.allowed_races.is_empty() {
                        continue;
                    }
                    for race_id in &class.allowed_races {
                        if !skill.allowed_races.iter().any(|r| r == race_id) {
                            warnings.push(ValidationWarning {
                                template_type: "class",
                                template_id: cid.clone(),
                                field: field.into(),
                                message: format!(
                                    "skill '{skill_id}' restricts allowed_races to {:?}, excluding race '{race_id}' allowed by class '{cid}'",
                                    skill.allowed_races
                                ),
                            });
                        }
                    }
                }
            }
        }

        for (area_id, area) in &self.areas {
            let area_non_euclidean = is_non_euclidean_area(area);

            // Exit distance and reverse-direction mismatch warnings
            for (room_id, room) in &area.rooms {
                let room_non_euclidean = is_non_euclidean_room(room);
                for (dir, exit_tpl) in &room.exits {
                    let Some((target_area, target_room, rev_key, rev_tpl)) =
                        self.find_connecting_return_exit(area_id, room_id, dir, exit_tpl)
                    else {
                        continue;
                    };

                    // Deduplicate unordered exit pairs so each mismatch is reported once.
                    if (area_id.as_str(), room_id.as_str(), dir.as_str())
                        >= (target_area, target_room, rev_key)
                    {
                        continue;
                    }

                    let target_area_non_euclidean = self
                        .areas
                        .get(target_area)
                        .is_some_and(is_non_euclidean_area);
                    let target_room_non_euclidean = self
                        .areas
                        .get(target_area)
                        .and_then(|a| a.rooms.get(target_room))
                        .is_some_and(is_non_euclidean_room);
                    if area_non_euclidean
                        || target_area_non_euclidean
                        || room_non_euclidean
                        || target_room_non_euclidean
                    {
                        continue;
                    }

                    let d1 = exit_tpl.distance();
                    let d2 = rev_tpl.distance();
                    if d1 != d2 {
                        let target_display = if target_area == area_id {
                            target_room.to_string()
                        } else {
                            format!("{target_area}:{target_room}")
                        };
                        warnings.push(ValidationWarning {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{room_id}.exits.{dir}.distance"),
                            message: format!(
                                "exit '{dir}' to '{target_display}' has distance {d1}, but return exit '{rev_key}' has distance {d2}"
                            ),
                        });
                    }

                    if target_area == area_id {
                        let expected_rev = reverse_exit_dir(dir);
                        if normalize_exit_dir(rev_key) != expected_rev {
                            warnings.push(ValidationWarning {
                                template_type: "area",
                                template_id: area_id.clone(),
                                field: format!("rooms.{room_id}.exits.{dir}"),
                                message: format!(
                                    "exit '{dir}' to '{target_room}' returns via '{rev_key}' instead of '{expected_rev}' (add 'non_euclidean' flag to suppress intentional twists)"
                                ),
                            });
                        }
                    }
                }
            }

            // Same-area 3D map coordinate overlap warnings
            if !area_non_euclidean {
                let mut sorted_room_ids: Vec<&str> =
                    area.rooms.keys().map(String::as_str).collect();
                sorted_room_ids.sort();

                let spawn_roots: Vec<&str> = area
                    .spawns
                    .iter()
                    .map(|s| s.room.as_str())
                    .filter(|rid| area.rooms.contains_key(*rid))
                    .collect();

                let mut visited: HashSet<&str> = HashSet::new();
                for root in spawn_roots.into_iter().chain(sorted_room_ids) {
                    if visited.contains(root) {
                        continue;
                    }
                    let Some(root_room) = area.rooms.get(root) else {
                        continue;
                    };
                    if is_non_euclidean_room(root_room) {
                        visited.insert(root);
                        continue;
                    }

                    let mut coords: HashMap<&str, (i32, i32, i32)> = HashMap::new();
                    let mut queue: VecDeque<&str> = VecDeque::new();
                    coords.insert(root, (0, 0, root_room.z.unwrap_or(0)));
                    visited.insert(root);
                    queue.push_back(root);

                    while let Some(u) = queue.pop_front() {
                        let (ux, uy, uz) = coords[u];
                        let Some(u_room) = area.rooms.get(u) else {
                            continue;
                        };
                        let mut exits: Vec<(&str, &ExitTemplate)> =
                            u_room.exits.iter().map(|(k, v)| (k.as_str(), v)).collect();
                        exits.sort_by(|a, b| a.0.cmp(b.0));

                        for (dir, exit_tpl) in exits {
                            let dest = exit_tpl.dest();
                            let (ta, tr) = dest.split_once(':').unwrap_or((area_id.as_str(), dest));
                            if ta != area_id.as_str() {
                                continue;
                            }
                            let Some(v_room) = area.rooms.get(tr) else {
                                continue;
                            };
                            if is_non_euclidean_room(v_room) {
                                continue;
                            }
                            let Some((dx, dy, dz)) = exit_dir_offset(dir) else {
                                continue;
                            };
                            if coords.contains_key(tr) {
                                continue;
                            }
                            let dist = exit_tpl.distance() as i32;
                            let nx = ux + dx * dist;
                            let ny = uy + dy * dist;
                            let nz = v_room.z.unwrap_or(uz + dz);
                            coords.insert(tr, (nx, ny, nz));
                            visited.insert(tr);
                            queue.push_back(tr);
                        }
                    }

                    let mut by_pos: HashMap<(i32, i32, i32), Vec<&str>> = HashMap::new();
                    for (rid, pos) in coords {
                        by_pos.entry(pos).or_default().push(rid);
                    }
                    let mut overlaps: Vec<_> = by_pos
                        .into_iter()
                        .filter(|(_, rids)| rids.len() > 1)
                        .collect();
                    overlaps.sort_by_key(|(pos, _)| *pos);

                    for ((x, y, z), mut rids) in overlaps {
                        rids.sort();
                        warnings.push(ValidationWarning {
                            template_type: "area",
                            template_id: area_id.clone(),
                            field: format!("rooms.{}.coordinates", rids[0]),
                            message: format!(
                                "rooms {} overlap at map coordinate ({x}, {y}, {z}); adjust exits/distance or add 'non_euclidean' flag",
                                rids.join(", ")
                            ),
                        });
                    }
                }
            }
        }

        warnings.sort_by(|a, b| {
            (a.template_type, &a.template_id, &a.field, &a.message).cmp(&(
                b.template_type,
                &b.template_id,
                &b.field,
                &b.message,
            ))
        });

        warnings
    }

    /// Build derived indices from all loaded templates.
    pub fn build_indices(&mut self) {
        let mut items_by_set: HashMap<String, Vec<String>> = HashMap::new();
        let mut items_by_slot: HashMap<String, Vec<String>> = HashMap::new();

        for (id, item) in &self.items {
            if let Some(set) = &item.set {
                items_by_set
                    .entry(set.id.clone())
                    .or_default()
                    .push(id.clone());
            }

            if let Some(eq) = &item.equipment {
                items_by_slot
                    .entry(eq.slot.clone())
                    .or_default()
                    .push(id.clone());
            }
        }

        let (reserved_all, reserved_imm_only, reserved_imm_prefixes) =
            self.compute_reserved_name_indices();

        self.indices = DerivedIndices {
            items_by_set,
            items_by_slot,
            reserved_all,
            reserved_imm_only,
            reserved_imm_prefixes,
        };
    }

    fn compute_reserved_name_indices(&self) -> (HashSet<String>, HashSet<String>, Vec<String>) {
        let mut reserved_all = HashSet::new();
        for &w in BUILTIN_RESERVED_SYSTEM {
            reserved_all.insert(w.to_string());
        }
        for entry in self
            .reserved_names
            .system
            .iter()
            .chain(self.reserved_names.creatures.iter())
            .chain(self.reserved_names.custom.iter())
        {
            insert_reserved_token(&mut reserved_all, entry);
        }

        // Auto-extract in-game entity & command names from loaded templates.
        for (id, d) in &self.deities {
            insert_reserved_name_and_words(&mut reserved_all, id, &d.name);
        }
        for (id, m) in &self.mobs {
            insert_reserved_name_and_words(&mut reserved_all, id, &m.name);
        }
        for (id, r) in &self.races {
            insert_reserved_name_and_words(&mut reserved_all, id, &r.name);
        }
        for (id, c) in &self.classes {
            insert_reserved_name_and_words(&mut reserved_all, id, &c.name);
        }
        for (id, f) in &self.factions {
            insert_reserved_name_and_words(&mut reserved_all, id, &f.name);
        }
        for (id, s) in &self.stances {
            insert_reserved_name_and_words(&mut reserved_all, id, &s.name);
        }
        for (area_id, area) in &self.areas {
            insert_reserved_name_and_words(&mut reserved_all, area_id, &area.name);
            for (room_id, room) in &area.rooms {
                insert_reserved_name_and_words(&mut reserved_all, room_id, &room.name);
                for portal in &room.portals {
                    insert_reserved_token(&mut reserved_all, &portal.keyword);
                }
            }
        }
        for (id, skill) in &self.skills {
            insert_reserved_name_and_words(&mut reserved_all, id, &skill.name);
        }
        for (id, social) in &self.socials {
            insert_reserved_name_and_words(&mut reserved_all, id, &social.name);
        }

        let mut reserved_imm_only = HashSet::new();
        for &w in BUILTIN_RESERVED_IMM_ONLY {
            reserved_imm_only.insert(w.to_string());
        }
        for entry in &self.reserved_names.imm_only {
            insert_reserved_token(&mut reserved_imm_only, entry);
        }

        let reserved_imm_prefixes: Vec<String> = if self.reserved_names.blocked_prefixes.is_empty()
        {
            BUILTIN_RESERVED_IMM_PREFIXES
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            self.reserved_names
                .blocked_prefixes
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        };

        (reserved_all, reserved_imm_only, reserved_imm_prefixes)
    }

    /// Returns `true` if `name` is reserved for a character created by an account
    /// with `access_level`. Checks configured lists, auto-extracted template names
    /// (deities, mobs, races, classes, factions, stances, areas, rooms, portals,
    /// skills, socials), and dynamic script-registered skills/commands.
    pub fn is_reserved_character_name(&self, name: &str, access_level: crate::AccessLevel) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return true;
        }

        // Check dynamic script-registered skills and direct commands.
        let hits_dynamic = crate::scripting::with_dynamic_skills(|ds| {
            ds.direct_commands.contains_key(&lower)
                || ds.skills.contains_key(&lower)
                || ds
                    .skills
                    .values()
                    .any(|s| s.name.eq_ignore_ascii_case(&lower))
        });
        if hits_dynamic {
            return true;
        }

        // If build_indices() hasn't been called (e.g. unit test), compute on the fly.
        if self.indices.reserved_all.is_empty() {
            let (all, imm_only, prefixes) = self.compute_reserved_name_indices();
            if all.contains(&lower) {
                return true;
            }
            if access_level < crate::AccessLevel::Immortal {
                return imm_only.contains(&lower)
                    || prefixes
                        .iter()
                        .any(|p| !p.is_empty() && lower.starts_with(p));
            }
            return false;
        }

        if self.indices.reserved_all.contains(&lower) {
            return true;
        }
        if access_level < crate::AccessLevel::Immortal {
            if self.indices.reserved_imm_only.contains(&lower) {
                return true;
            }
            if self
                .indices
                .reserved_imm_prefixes
                .iter()
                .any(|p| !p.is_empty() && lower.starts_with(p))
            {
                return true;
            }
        }
        false
    }

    // ── Race helpers ──

    pub fn get_race(&self, id: &str) -> Option<&RaceTemplate> {
        self.races.get(id)
    }

    pub fn get_class(&self, id: &str) -> Option<&ClassTemplate> {
        self.classes.get(id)
    }

    pub fn available_classes_for_race(&self, race_id: &str) -> Vec<&ClassTemplate> {
        let race = match self.races.get(race_id) {
            Some(r) => r,
            None => return Vec::new(),
        };
        let mut classes: Vec<&ClassTemplate> = self
            .classes
            .values()
            .filter(|c| {
                !c.prestige
                    && (race.allowed_classes.is_empty() || race.allowed_classes.contains(&c.id))
                    && (c.allowed_races.is_empty()
                        || c.allowed_races.contains(&race_id.to_string()))
            })
            .collect();
        classes.sort_by(|a, b| a.id.cmp(&b.id));
        classes
    }

    pub fn available_races_for_class(&self, class_id: &str) -> Vec<&RaceTemplate> {
        let class = match self.classes.get(class_id) {
            Some(c) => c,
            None => return Vec::new(),
        };
        let mut races: Vec<&RaceTemplate> = self
            .races
            .values()
            .filter(|r| {
                (r.allowed_classes.is_empty() || r.allowed_classes.contains(&class_id.to_string()))
                    && (class.allowed_races.is_empty()
                        || class.allowed_races.contains(&r.id.to_string()))
            })
            .collect();
        races.sort_by(|a, b| a.id.cmp(&b.id));
        races
    }

    // ── Item helpers ──

    pub fn get_item(&self, id: &str) -> Option<&ItemTemplate> {
        self.items.get(id)
    }

    // ── Mob helpers ──

    pub fn get_mob(&self, id: &str) -> Option<&MobTemplate> {
        self.mobs.get(id)
    }

    // ── Stance helpers ──

    pub fn get_stance(&self, id: &str) -> Option<&StanceDef> {
        self.stances.get(id)
    }

    // ── Set helpers ──

    pub fn get_set(&self, id: &str) -> Option<&SetDef> {
        self.sets.get(id)
    }

    // ── Passive helpers ──

    pub fn get_passive(&self, id: &str) -> Option<&PassiveDef> {
        self.passives.get(id)
    }

    pub fn passives_for_race(&self, race_id: &str) -> Vec<&PassiveDef> {
        self.races
            .get(race_id)
            .map(|race| {
                race.racial_abilities
                    .iter()
                    .filter_map(|id| self.passives.get(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    // ── Skill helpers ──

    pub fn get_skill(&self, id: &str) -> Option<&SkillDef> {
        if crate::is_builtin_skill_id(id) {
            return Some(crate::builtin_recall_skill());
        }
        self.skills.get(id)
    }

    pub fn get_skill_group(&self, id: &str) -> Option<&SkillGroupDef> {
        self.skill_groups.get(id)
    }

    pub fn resolve_skill_group(
        &self,
        input: &str,
        pool: Option<&[String]>,
    ) -> Result<String, SkillResolveError> {
        let mut seen = std::collections::HashSet::new();
        let candidates: Vec<&SkillGroupDef> = if let Some(pool) = pool {
            pool.iter()
                .filter_map(|id| self.skill_groups.get(id.as_str()))
                .filter(|g| seen.insert(g.id.as_str()))
                .collect()
        } else {
            self.skill_groups.values().collect()
        };

        match crate::trie::trie_match_name(
            input,
            candidates.into_iter().map(|g| {
                (
                    [g.id.as_str(), g.name.as_str()],
                    (g.id.clone(), g.name.clone()),
                )
            }),
        ) {
            crate::trie::NameMatch::None => Err(SkillResolveError::NotFound),
            crate::trie::NameMatch::One((id, _)) => Ok(id),
            crate::trie::NameMatch::Ambiguous(items) => Err(SkillResolveError::Multiple(items)),
        }
    }

    pub fn resolve_skill(
        &self,
        input: &str,
        pool: Option<&[String]>,
    ) -> Result<String, SkillResolveError> {
        let mut seen = std::collections::HashSet::new();
        let candidates: Vec<&SkillDef> = if let Some(pool) = pool {
            pool.iter()
                .filter_map(|id| self.get_skill(id.as_str()))
                .filter(|s| seen.insert(s.id.as_str()))
                .collect()
        } else {
            let mut all: Vec<&SkillDef> = self.skills.values().collect();
            if !all.iter().any(|s| crate::is_builtin_skill_id(&s.id)) {
                all.push(crate::builtin_recall_skill());
            }
            all
        };

        match crate::trie::trie_match_name(
            input,
            candidates.into_iter().map(|s| {
                (
                    [s.id.as_str(), s.name.as_str()],
                    (s.id.clone(), s.name.clone()),
                )
            }),
        ) {
            crate::trie::NameMatch::None => Err(SkillResolveError::NotFound),
            crate::trie::NameMatch::One((id, _)) => Ok(id),
            crate::trie::NameMatch::Ambiguous(items) => Err(SkillResolveError::Multiple(items)),
        }
    }

    // ── Area helpers ──

    pub fn get_area(&self, id: &str) -> Option<&AreaTemplate> {
        self.areas.get(id)
    }

    // ── Room helpers ──

    pub fn get_room(&self, area_id: &str, room_id: &str) -> Option<&RoomTemplate> {
        self.areas.get(area_id)?.rooms.get(room_id)
    }

    pub fn get_room_mut(&mut self, area_id: &str, room_id: &str) -> Option<&mut RoomTemplate> {
        self.areas.get_mut(area_id)?.rooms.get_mut(room_id)
    }

    pub fn room_exists(&self, area_id: &str, room_id: &str) -> bool {
        self.areas
            .get(area_id)
            .is_some_and(|a| a.rooms.contains_key(room_id))
    }

    pub fn available_spawns(
        &self,
        race: &str,
        class: &str,
        alignment: &str,
    ) -> Vec<(&str, &SpawnEntry)> {
        let mut result = Vec::new();
        for (area_id, area) in &self.areas {
            for spawn in &area.spawns {
                let race_ok =
                    spawn.allowed_races.is_empty() || spawn.allowed_races.iter().any(|r| r == race);
                let class_ok = spawn.allowed_classes.is_empty()
                    || spawn.allowed_classes.iter().any(|c| c == class);
                let align_ok = spawn.allowed_alignments.is_empty()
                    || spawn.allowed_alignments.iter().any(|a| a == alignment);
                if race_ok && class_ok && align_ok {
                    result.push((area_id.as_str(), spawn));
                }
            }
        }
        result.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.room.cmp(&b.1.room)));
        result
    }

    pub fn find_room_by_key(&self, world: &crate::World, key: &str) -> Option<crate::Entity> {
        use crate::RoomKey;
        let mut query = world.query::<(crate::Entity, (&RoomKey,))>();
        for (e, (sk,)) in query.iter() {
            if sk.0 == key {
                return Some(e);
            }
        }
        None
    }

    // ── Shop helpers ──

    pub fn get_shop(&self, id: &str) -> Option<&ShopTemplate> {
        self.shops.get(id)
    }

    // ── Affix helpers ──

    pub fn get_affix(&self, id: &str) -> Option<&AffixDef> {
        self.affixes.get(id)
    }

    // ── Social helpers ──

    pub fn get_social(&self, id: &str) -> Option<&SocialDef> {
        self.socials.get(id)
    }

    pub fn resolve_social(&self, input: &str) -> Option<&SocialDef> {
        let lower = input.to_lowercase();
        if let Some(s) = self.socials.get(&lower) {
            return Some(s);
        }
        if let Some(s) = self.socials.get(input) {
            return Some(s);
        }
        for (key, social) in &self.socials {
            if key.starts_with(&lower) || social.name.to_lowercase().starts_with(&lower) {
                return Some(social);
            }
        }
        None
    }

    // ── Index helpers ──

    pub fn items_for_set(&self, set_id: &str) -> Option<&[String]> {
        self.indices.items_by_set.get(set_id).map(|v| v.as_slice())
    }

    pub fn items_for_slot(&self, slot: &str) -> Option<&[String]> {
        self.indices.items_by_slot.get(slot).map(|v| v.as_slice())
    }
}

fn normalize_exit_dir(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "n" | "north" => "north".to_string(),
        "s" | "south" => "south".to_string(),
        "e" | "east" => "east".to_string(),
        "w" | "west" => "west".to_string(),
        "ne" | "northeast" => "northeast".to_string(),
        "nw" | "northwest" => "northwest".to_string(),
        "se" | "southeast" => "southeast".to_string(),
        "sw" | "southwest" => "southwest".to_string(),
        "u" | "up" => "up".to_string(),
        "d" | "down" => "down".to_string(),
        other => other.to_string(),
    }
}

fn reverse_exit_dir(dir: &str) -> String {
    match normalize_exit_dir(dir).as_str() {
        "north" => "south".to_string(),
        "south" => "north".to_string(),
        "east" => "west".to_string(),
        "west" => "east".to_string(),
        "northeast" => "southwest".to_string(),
        "northwest" => "southeast".to_string(),
        "southeast" => "northwest".to_string(),
        "southwest" => "northeast".to_string(),
        "up" => "down".to_string(),
        "down" => "up".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    fn test_race() -> RaceTemplate {
        RaceTemplate {
            id: "human".into(),
            name: "Human".into(),
            description: "A versatile race.".into(),
            attributes: RaceAttributes::default(),
            allowed_classes: vec!["warrior".into(), "mage".into()],
            allowed_alignments: Vec::new(),
            racial_abilities: vec!["adaptability".into()],
            allowed_genders: HashMap::new(),
            appearance_bounds: AppearanceBounds::default(),
            age_min: None,
            age_default: 20,
            age_max: 100,
            xp_multiplier: 1.0,
            unarmed_attack: None,
            params: HashMap::new(),
        }
    }

    fn test_class() -> ClassTemplate {
        ClassTemplate {
            id: "warrior".into(),
            name: "Warrior".into(),
            description: "A master of arms.".into(),
            hit_die: 10,
            attribute_mods: ClassAttributeMods {
                strength: 2,
                constitution: 1,
                ..Default::default()
            },
            bab: "full".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "poor".to_string(),
            allowed_races: vec!["human".into()],
            allowed_alignments: Vec::new(),
            auto_skills: vec!["power_attack".into(), "shield_bash".into()],
            skill_pool: vec![
                "power_attack".into(),
                "shield_bash".into(),
                "tactics".into(),
            ],
            starting_skill_slots: 3,
            starting_items: Vec::new(),
            starting_gold: WalletAmount::default(),
            deity_policy: DeityPolicy::Any,
            params: HashMap::new(),
            prestige: false,
            prestige_gate: None,
            base_groups: Vec::new(),
            default_groups: Vec::new(),
            allowed_groups: Vec::new(),
            default_skills: Vec::new(),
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
        }
    }

    #[test]
    fn test_get_race() {
        let reg = TemplateRegistry::new();
        let reg = TemplateRegistry {
            races: vec![("human".into(), test_race())].into_iter().collect(),
            ..reg
        };
        assert!(reg.get_race("human").is_some());
        assert!(reg.get_race("elf").is_none());
    }

    #[test]
    fn test_get_class() {
        let mut reg = TemplateRegistry::new();
        reg.classes.insert("warrior".into(), test_class());
        assert!(reg.get_class("warrior").is_some());
        assert!(reg.get_class("mage").is_none());
    }

    #[test]
    fn test_available_classes_for_race() {
        let mut reg = TemplateRegistry::new();
        reg.classes.insert("warrior".into(), test_class());
        let mut mage = test_class();
        mage.id = "mage".into();
        mage.allowed_races = vec!["human".into()];
        reg.classes.insert("mage".into(), mage);
        let mut elf_class = test_class();
        elf_class.id = "elf_only".into();
        elf_class.allowed_races = vec!["elf".into()];
        reg.classes.insert("elf_only".into(), elf_class);

        reg.races.insert("human".into(), test_race());
        let available = reg.available_classes_for_race("human");
        assert_eq!(available.len(), 2);
        assert!(available.iter().any(|c| c.id == "warrior"));
        assert!(available.iter().any(|c| c.id == "mage"));
    }

    #[test]
    fn test_available_classes_for_race_excludes_prestige() {
        let mut reg = TemplateRegistry::new();
        let mut human = test_race();
        human.allowed_classes.clear();
        reg.races.insert("human".into(), human);
        reg.classes.insert("warrior".into(), test_class());
        let mut prestige = test_class();
        prestige.id = "paladin".into();
        prestige.prestige = true;
        prestige.allowed_races = vec!["human".into()];
        reg.classes.insert("paladin".into(), prestige);

        let available = reg.available_classes_for_race("human");
        assert_eq!(available.len(), 1);
        assert_eq!(available[0].id, "warrior");
    }

    #[test]
    fn test_available_races_for_class_uses_and_logic() {
        let mut reg = TemplateRegistry::new();
        let mut human = test_race();
        human.id = "human".into();
        human.allowed_classes = vec!["warrior".into()];
        reg.races.insert("human".into(), human);

        let mut elf = test_race();
        elf.id = "elf".into();
        elf.allowed_classes = vec!["mage".into()];
        reg.races.insert("elf".into(), elf);

        let mut mage = test_class();
        mage.id = "mage".into();
        mage.allowed_races = vec!["human".into(), "elf".into()];
        reg.classes.insert("mage".into(), mage);

        let races = reg.available_races_for_class("mage");
        assert_eq!(races.len(), 1);
        assert_eq!(races[0].id, "elf");
    }

    #[test]
    fn test_compute_character_attributes_uses_minus_10_baseline() {
        let race = RaceTemplate {
            attributes: RaceAttributes {
                strength: 12,
                dexterity: 9,
                intelligence: 10,
                wisdom: 11,
                constitution: 12,
                charisma: 8,
            },
            ..test_race()
        };
        let mut class = test_class();
        class.attribute_mods = ClassAttributeMods {
            strength: 2,
            dexterity: 0,
            intelligence: 0,
            wisdom: 0,
            constitution: 1,
            charisma: 0,
        };
        let base = crate::Attributes::new(15, 14, 13, 12, 10, 8);
        let final_attrs = compute_character_attributes(Some(&race), Some(&class), &base);
        // STR: 15 + (12-10) + 2 = 19, DEX: 14 + (9-10) = 13, INT: 13, WIS: 13, CON: 13, CHA: 6
        assert_eq!(final_attrs.strength, 19);
        assert_eq!(final_attrs.dexterity, 13);
        assert_eq!(final_attrs.intelligence, 13);
        assert_eq!(final_attrs.wisdom, 13);
        assert_eq!(final_attrs.constitution, 13);
        assert_eq!(final_attrs.charisma, 6);
    }

    #[test]
    fn test_reserved_character_names_and_imm_bypass() {
        let mut reg = TemplateRegistry::new();
        reg.reserved_names = ReservedNamesConfig {
            system: vec!["void".into()],
            imm_only: vec!["god".into()],
            blocked_prefixes: vec!["imm".into(), "admin".into()],
            creatures: vec!["kobold".into(), "snake".into()],
            custom: vec!["customban".into()],
        };
        reg.deities.insert(
            "solaris".into(),
            DeityTemplate {
                id: "solaris".into(),
                name: "Solaris".into(),
                description: String::new(),
                alignment: None,
                symbol: String::new(),
                favored_weapon: None,
                tenets: vec![],
                domains: vec![],
                allowed_races: vec![],
                allowed_classes: vec![],
                allowed_alignments: vec![],
                prayer_effect: None,
                params: HashMap::new(),
            },
        );
        let mut area = AreaTemplate {
            id: "starting_vale".into(),
            name: "The Starting Vale".into(),
            description: String::new(),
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
        area.rooms.insert(
            "riverside".into(),
            RoomTemplate {
                id: "riverside".into(),
                name: "Riverside Crossing".into(),
                description: String::new(),
                area: "starting_vale".into(),
                flags: vec![],
                exits: HashMap::new(),
                portals: vec![],
                content: RoomContent::default(),
                script: None,
                allow_revive: false,
                z: Some(0),
                sector: None,
                no_weather: false,
                exclude_weather: vec![],
                additional_weather: HashMap::new(),
                params: HashMap::new(),
            },
        );
        reg.areas.insert("starting_vale".into(), area);
        reg.build_indices();

        let player = crate::AccessLevel::Player;
        let imm = crate::AccessLevel::Immortal;

        // Blocked for everyone
        assert!(reg.is_reserved_character_name("void", player));
        assert!(reg.is_reserved_character_name("void", imm));
        assert!(reg.is_reserved_character_name("Kobold", player));
        assert!(reg.is_reserved_character_name("snake", imm));
        assert!(reg.is_reserved_character_name("Solaris", player));
        assert!(reg.is_reserved_character_name("Riverside", player));
        assert!(reg.is_reserved_character_name("customban", player));

        // Imm-only and prefix rules
        assert!(reg.is_reserved_character_name("god", player));
        assert!(!reg.is_reserved_character_name("god", imm));
        assert!(reg.is_reserved_character_name("ImmKlanni", player));
        assert!(!reg.is_reserved_character_name("ImmKlanni", imm));
        assert!(reg.is_reserved_character_name("AdminBob", player));
        assert!(!reg.is_reserved_character_name("AdminBob", imm));

        // Normal name allowed
        assert!(!reg.is_reserved_character_name("Aragorn", player));
    }

    #[test]
    fn test_dice_string_deserialize() {
        let toml_str = r#"dice = "2d6+3""#;
        #[derive(Deserialize)]
        struct Wrapper {
            dice: DiceString,
        }
        let w: Wrapper = toml::from_str(toml_str).unwrap();
        assert_eq!(w.dice.as_str(), "2d6+3");
    }

    #[test]
    fn test_dice_string_invalid() {
        let toml_str = r#"dice = "not_dice""#;
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct Wrapper {
            dice: DiceString,
        }
        assert!(toml::from_str::<Wrapper>(toml_str).is_err());
    }

    #[test]
    fn test_item_template_defaults() {
        let toml_str = r#"
id = "test_sword"
name = "Test Sword"
description = "A test blade."
item_type = "weapon"
"#;
        let item: ItemTemplate = toml::from_str(toml_str).unwrap();
        assert_eq!(item.rarity, "common");
        assert_eq!(item.quality, "standard");
        assert_eq!(item.level_requirement, 0);
        assert!(item.weapon.is_none());
        assert!(item.equipment.is_none());
    }

    #[test]
    fn test_mob_template_parse() {
        let toml_str = r#"
id = "goblin"
name = "goblin"
description = "A goblin."
health = { current = 20, max = 20 }
"#;
        let mob: MobTemplate = toml::from_str(toml_str).unwrap();
        assert_eq!(mob.id, "goblin");
        assert_eq!(mob.health.max, 20);
        assert_eq!(mob.ai_mode, "idle");
        assert_eq!(mob.size, "medium");
    }

    #[test]
    fn test_stance_def_parse() {
        let toml_str = r#"
id = "defensive"
name = "Defensive Stance"
ac_bonus = 2
attack_penalty = -2
"#;
        let stance: StanceDef = toml::from_str(toml_str).unwrap();
        assert_eq!(stance.ac_bonus, 2);
        assert_eq!(stance.attack_penalty, -2);
        assert_eq!(stance.min_level, 1);
    }

    #[test]
    fn test_set_def_parse() {
        let toml_str = r#"
id = "templar_armor"
name = "Templar Armor Set"
[[bonuses]]
min_pieces = 2
effects = [{ effect_type = "stat", stat = "constitution", amount = 2 }]
"#;
        let set: SetDef = toml::from_str(toml_str).unwrap();
        assert_eq!(set.id, "templar_armor");
        assert_eq!(set.bonuses.len(), 1);
        assert_eq!(set.bonuses[0].min_pieces, 2);
    }

    #[test]
    fn test_class_attribute_mods_default() {
        let m = ClassAttributeMods::default();
        assert_eq!(m.strength, 0);
    }

    #[test]
    fn test_race_defaults() {
        let r = RaceTemplate {
            id: "test".into(),
            name: "Test".into(),
            description: "Desc.".into(),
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
        assert_eq!(r.attributes.strength, 10);
        assert!(r.allowed_classes.is_empty());
    }

    #[test]
    fn test_available_races_for_class() {
        let mut reg = TemplateRegistry::new();
        let mut elf_race = test_race();
        elf_race.id = "elf".into();
        elf_race.allowed_classes = vec!["mage".into()];
        reg.races.insert("elf".into(), elf_race);
        reg.races.insert("human".into(), test_race());

        reg.classes.insert("warrior".into(), test_class());
        let available = reg.available_races_for_class("warrior");
        assert_eq!(available.len(), 1);
        assert_eq!(available[0].id, "human");
    }

    fn make_test_room(area: &str, id: &str) -> RoomTemplate {
        RoomTemplate {
            id: id.into(),
            area: area.into(),
            name: id.into(),
            description: String::new(),
            exits: HashMap::new(),
            portals: Vec::new(),
            flags: Vec::new(),
            content: RoomContent::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            z: None,
            sector: None,
            script: None,
            params: HashMap::new(),
        }
    }

    fn make_test_area(id: &str, rooms: HashMap<String, RoomTemplate>) -> AreaTemplate {
        AreaTemplate {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
            rooms,
        }
    }

    fn detailed_exit(dest: &str, distance: u8) -> ExitTemplate {
        ExitTemplate::Detailed {
            dest: dest.into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(distance),
            hidden: false,
        }
    }

    #[test]
    fn test_validate_warnings_exit_distance_mismatch() {
        // (a) Mismatched same-area bidirectional distances -> 1 warning (and 0 fatal errors)
        let mut reg = TemplateRegistry::new();
        let mut a = make_test_room("vale", "a");
        a.exits.insert("north".into(), detailed_exit("b", 3));
        let mut b = make_test_room("vale", "b");
        b.exits
            .insert("south".into(), ExitTemplate::Simple("a".into()));
        let mut rooms = HashMap::new();
        rooms.insert("a".into(), a);
        rooms.insert("b".into(), b);
        reg.areas
            .insert("vale".into(), make_test_area("vale", rooms));

        assert!(reg.validate().is_empty());
        let warnings = reg.validate_warnings();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].field, "rooms.a.exits.north.distance");
        assert!(warnings[0].message.contains("distance 3"));
        assert!(warnings[0].message.contains("distance 1"));

        // (b) Matching distances -> 0 warnings
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("b")
            .unwrap()
            .exits
            .insert("south".into(), detailed_exit("a", 3));
        assert!(reg.validate_warnings().is_empty());

        // (c) One-way exit with distance > 1 -> 0 warnings
        let mut c = make_test_room("vale", "c");
        c.exits.insert("east".into(), detailed_exit("b", 4));
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .insert("c".into(), c);
        assert!(reg.validate_warnings().is_empty());

        // (d) Cross-area mismatch -> 1 warning
        let mut d = make_test_room("other", "d");
        d.exits.insert("west".into(), detailed_exit("vale:c", 2));
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("c")
            .unwrap()
            .exits
            .insert("east".into(), detailed_exit("other:d", 5));
        let mut other_rooms = HashMap::new();
        other_rooms.insert("d".into(), d);
        reg.areas
            .insert("other".into(), make_test_area("other", other_rooms));

        let cross_warnings = reg.validate_warnings();
        assert_eq!(cross_warnings.len(), 1);
        assert!(cross_warnings[0].message.contains("distance 2"));
        assert!(cross_warnings[0].message.contains("distance 5"));
    }

    #[test]
    fn test_validate_stat_names_and_suggestions() {
        let mut reg = TemplateRegistry::new();
        reg.sets.insert(
            "bad_set".into(),
            SetDef {
                id: "bad_set".into(),
                name: "Bad Set".into(),
                bonuses: vec![SetBonusEntry {
                    min_pieces: 2,
                    conditions: vec![],
                    effects: vec![SetEffect {
                        effect_type: "stat".into(),
                        stat: Some("armor".into()),
                        amount: Some(1),
                        aura_id: None,
                        radius: None,
                    }],
                }],
                params: HashMap::new(),
            },
        );
        reg.affixes.insert(
            "bad_affix".into(),
            AffixDef {
                id: "bad_affix".into(),
                name: "Bad".into(),
                description: String::new(),
                affix_type: "prefix".into(),
                element: None,
                amount: Some("1".into()),
                stat: Some("defense".into()),
                quality_min: "common".into(),
                slot: vec![],
                weight: 1,
                params: HashMap::new(),
            },
        );
        reg.passives.insert(
            "bad_passive".into(),
            PassiveDef {
                id: "bad_passive".into(),
                name: "Bad Passive".into(),
                description: String::new(),
                effects: vec![PassiveEffect {
                    effect_type: "stat_bonus".into(),
                    target: "armor".into(),
                    amount: Some(1),
                }],
                params: HashMap::new(),
            },
        );
        reg.passives.insert(
            "good_passive".into(),
            PassiveDef {
                id: "good_passive".into(),
                name: "Good Passive".into(),
                description: String::new(),
                effects: vec![PassiveEffect {
                    effect_type: "skill_boost".into(),
                    target: "self".into(),
                    amount: Some(1),
                }],
                params: HashMap::new(),
            },
        );
        let mut bad_skill = SkillDef::new(
            "bad_buff",
            "Bad Buff",
            "desc",
            crate::components::SkillType::Magic,
        );
        bad_skill.effect = Some(EffectTemplate::Buff {
            stat: "armor".into(),
            amount: 2,
            duration: 10,
        });
        reg.skills.insert("bad_buff".into(), bad_skill);

        let errors = reg.validate();
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "set" && e.message.contains("did you mean 'ac'?"))
        );
        assert!(errors
            .iter()
            .any(|e| e.template_type == "affix" && e.message.contains("unknown stat 'defense'")));
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "passive" && e.template_id == "bad_passive")
        );
        assert!(
            !errors
                .iter()
                .any(|e| e.template_type == "passive" && e.template_id == "good_passive")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "skill" && e.message.contains("did you mean 'ac'?"))
        );
    }

    #[test]
    fn test_validate_class_mob_and_patrol_consistency() {
        let mut reg = TemplateRegistry::new();
        let mut warrior_only =
            SkillDef::new("bash", "Bash", "desc", crate::components::SkillType::Combat);
        warrior_only.allowed_classes = vec!["warrior".into()];
        warrior_only.requires_skill = Some("missing_prereq".into());
        reg.skills.insert("bash".into(), warrior_only);

        let high_lvl_dagger = ItemTemplate {
            id: "high_dagger".into(),
            name: "High Dagger".into(),
            description: String::new(),
            item_type: "weapon".into(),
            level_requirement: 2,
            equipment: Some(EquipmentDef {
                slot: "weapon".into(),
            }),
            weapon: Some(WeaponDef {
                damage: DiceString("1d4".into()),
                damage_type: "pierce".into(),
                speed: 1.5,
                range: "melee".into(),
                hands: "two_hand".into(),
            }),
            ..Default::default()
        };
        reg.items.insert("high_dagger".into(), high_lvl_dagger);

        let shield_item = ItemTemplate {
            id: "buckler".into(),
            name: "Buckler".into(),
            description: String::new(),
            item_type: "armor".into(),
            equipment: Some(EquipmentDef {
                slot: "shield".into(),
            }),
            armor: Some(ArmorDef { base: 1, bonus: 0 }),
            ..Default::default()
        };
        reg.items.insert("buckler".into(), shield_item);

        let mut cls = test_class();
        cls.id = "paladin".into();
        cls.skill_pool = vec!["bash".into()];
        cls.starting_items = vec!["high_dagger".into()];
        reg.classes.insert("paladin".into(), cls);

        // Mob with 2H + shield conflict and non-adjacent patrol step
        let mob = MobTemplate {
            id: "guard".into(),
            name: "Guard".into(),
            description: String::new(),
            short_desc: String::new(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 20,
                max: 20,
            },
            armor: 0,
            damage: None,
            damage_type: None,
            unarmed_attack: None,
            race: None,
            size: "medium".into(),
            equipment: vec![
                MobEquipmentEntry {
                    template_id: "high_dagger".into(),
                    slot: "weapon".into(),
                },
                MobEquipmentEntry {
                    template_id: "buckler".into(),
                    slot: "shield".into(),
                },
            ],
            xp_value: 0,
            loot: LootTable::default(),
            ai_mode: "patrol".into(),
            patrol_route: vec!["r1".into(), "r3".into()],
            wander_rooms: vec!["missing_room".into()],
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
        let mut r1 = make_test_room("town", "r1");
        r1.exits
            .insert("north".into(), ExitTemplate::Simple("r2".into()));
        r1.content.mobs.push(MobSpawnEntry {
            template_id: "guard".into(),
            count: 1,
            respawn_secs: None,
        });
        let mut r2 = make_test_room("town", "r2");
        r2.exits
            .insert("south".into(), ExitTemplate::Simple("r1".into()));
        r2.exits
            .insert("north".into(), ExitTemplate::Simple("r3".into()));
        let mut r3 = make_test_room("town", "r3");
        r3.exits
            .insert("south".into(), ExitTemplate::Simple("r2".into()));
        let mut rooms = HashMap::new();
        rooms.insert("r1".into(), r1);
        rooms.insert("r2".into(), r2);
        rooms.insert("r3".into(), r3);
        reg.areas
            .insert("town".into(), make_test_area("town", rooms));
        reg.mobs.insert("guard".into(), mob);

        let errors = reg.validate();
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "skill" && e.field == "requires_skill")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "class" && e.field == "skill_pool")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "class" && e.field == "starting_items")
        );
        assert!(errors.iter().any(|e| e.template_type == "mob"
            && e.field == "equipment"
            && e.message.contains("two-handed")));
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "mob" && e.field == "wander_rooms")
        );
        assert!(errors.iter().any(|e| e.template_type == "mob"
            && e.field == "patrol_route"
            && e.message.contains("non-adjacent")));
    }

    #[test]
    fn test_validate_warnings_overlap_distance_and_non_euclidean_suppression() {
        // Two rooms collide at (1, -1, 0): square(0,0) -> north market(0,-1) -> east apoth(1,-1)
        // AND square(0,0) -> northeast inn(1,-1)
        let mut reg = TemplateRegistry::new();
        let mut sq = make_test_room("vale", "square");
        sq.exits
            .insert("north".into(), ExitTemplate::Simple("market".into()));
        sq.exits
            .insert("northeast".into(), ExitTemplate::Simple("inn".into()));
        let mut market = make_test_room("vale", "market");
        market
            .exits
            .insert("south".into(), ExitTemplate::Simple("square".into()));
        market
            .exits
            .insert("east".into(), ExitTemplate::Simple("apoth".into()));
        let mut apoth = make_test_room("vale", "apoth");
        apoth
            .exits
            .insert("west".into(), ExitTemplate::Simple("market".into()));
        let mut inn = make_test_room("vale", "inn");
        inn.exits
            .insert("southwest".into(), ExitTemplate::Simple("square".into()));
        let mut rooms = HashMap::new();
        rooms.insert("square".into(), sq);
        rooms.insert("market".into(), market);
        rooms.insert("apoth".into(), apoth);
        rooms.insert("inn".into(), inn);
        reg.areas
            .insert("vale".into(), make_test_area("vale", rooms));

        let w = reg.validate_warnings();
        assert!(
            w.iter().any(|w| w.message.contains("overlap")),
            "expected coordinate overlap warning, got {w:?}"
        );

        // Suppressing via area flag silences geometry warnings
        reg.areas
            .get_mut("vale")
            .unwrap()
            .flags
            .push("non_euclidean".into());
        assert!(reg.validate_warnings().is_empty());

        // Without area flag, exit distance = 2 resolves the overlap cleanly
        reg.areas.get_mut("vale").unwrap().flags.clear();
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("square")
            .unwrap()
            .exits
            .insert("north".into(), detailed_exit("market", 2));
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("market")
            .unwrap()
            .exits
            .insert("south".into(), detailed_exit("square", 2));
        assert!(reg.validate_warnings().is_empty());

        // Reverse-direction mismatch warning is suppressed by room-level non_euclidean flag
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("inn")
            .unwrap()
            .exits
            .clear();
        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("inn")
            .unwrap()
            .exits
            .insert("west".into(), ExitTemplate::Simple("square".into()));
        assert!(
            reg.validate_warnings()
                .iter()
                .any(|w| w.message.contains("returns via 'northeast'"))
        );

        reg.areas
            .get_mut("vale")
            .unwrap()
            .rooms
            .get_mut("inn")
            .unwrap()
            .flags
            .push("non_euclidean".into());
        assert!(reg.validate_warnings().is_empty());
    }

    #[test]
    fn test_validate_triggers_mob_skills_and_factions() {
        let mut reg = TemplateRegistry::new();

        // Item trigger casting unknown skill
        reg.items.insert(
            "bad_club".into(),
            ItemTemplate {
                id: "bad_club".into(),
                name: "Bad Club".into(),
                description: String::new(),
                item_type: "weapon".into(),
                triggers: vec![TriggerDef {
                    event: "on_hit".into(),
                    chance: 10,
                    cast: "no_such_skill".into(),
                    target: "target".into(),
                    script: None,
                    params: HashMap::new(),
                }],
                ..Default::default()
            },
        );

        // Mob referencing unknown skill and unknown faction
        reg.mobs.insert(
            "bad_mob".into(),
            MobTemplate {
                id: "bad_mob".into(),
                name: "Bad Mob".into(),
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
                size: "medium".into(),
                equipment: vec![],
                xp_value: 0,
                loot: LootTable::default(),
                ai_mode: "idle".into(),
                patrol_route: vec![],
                wander_rooms: vec![],
                wander_area: false,
                aggro_range: 0,
                aggro_players: false,
                aggro_mobs: false,
                aggro_race: vec![],
                factions: vec![MobFactionEntry {
                    faction_id: "no_such_faction".into(),
                    standing: 0,
                }],
                aggro_factions: vec!["no_such_aggro_faction".into()],
                faction_aggro_threshold: None,
                kill_impacts_faction: true,
                kill_faction_propagate: true,
                kill_faction_impacts: vec![MobKillFactionImpact {
                    faction_id: "no_such_impact_faction".into(),
                    amount: -10,
                }],
                trainer_types: vec![],
                languages: vec![],
                skills: vec![MobSkillEntry {
                    id: "no_such_skill".into(),
                    level: 10,
                }],
                shop: None,
                friendly: false,
                banker: false,
                scripts: vec![],
                params: HashMap::new(),
            },
        );

        // Quest rewarding unknown faction
        reg.quests.insert(
            "bad_quest".into(),
            QuestDef {
                id: "bad_quest".into(),
                name: "Bad Quest".into(),
                description: String::new(),
                level_requirement: 1,
                repeatable: false,
                auto_complete: false,
                giver_npc: None,
                turn_in_npc: None,
                prerequisites: vec![],
                objectives: vec![],
                rewards: QuestRewards {
                    faction: vec![QuestRewardFaction {
                        faction_id: "no_such_faction".into(),
                        amount: 10,
                    }],
                    ..Default::default()
                },
                scripts: None,
                params: HashMap::new(),
            },
        );

        // Faction relationship pointing to unknown faction
        let mut rels = HashMap::new();
        rels.insert("ghost_faction".into(), 0.5);
        reg.factions.insert(
            "guard".into(),
            FactionDef {
                id: "guard".into(),
                name: "Guard".into(),
                description: String::new(),
                starting_standing: 0,
                min_standing: -1000,
                max_standing: 1000,
                ranks: vec![],
                relationships: rels,
                aggro_below: -500,
            },
        );

        let errors = reg.validate();
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "item" && e.field == "triggers[0].cast")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "mob" && e.field == "skills[0].id")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "mob" && e.field == "factions[0].faction_id")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "mob" && e.field == "aggro_factions")
        );
        assert!(errors.iter().any(|e| {
            e.template_type == "mob" && e.field == "kill_faction_impacts[0].faction_id"
        }));
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "quest" && e.field == "rewards.faction[0].faction_id")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.template_type == "faction" && e.field == "relationships")
        );
    }

    #[test]
    fn test_validate_exit_key_id_checks_item_templates() {
        let mut reg = TemplateRegistry::new();
        reg.items.insert(
            "real_key".into(),
            ItemTemplate {
                id: "real_key".into(),
                name: "Real Key".into(),
                description: String::new(),
                item_type: "key".into(),
                ..Default::default()
            },
        );
        let mut room_a = RoomTemplate {
            id: "a".into(),
            area: "vale".into(),
            name: "Room A".into(),
            description: String::new(),
            exits: HashMap::new(),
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
        room_a.exits.insert(
            "north".into(),
            ExitTemplate::Detailed {
                dest: "b".into(),
                door: true,
                closed: true,
                locked: true,
                key_id: Some("real_key".into()),
                distance: None,
                hidden: false,
            },
        );
        room_a.exits.insert(
            "south".into(),
            ExitTemplate::Detailed {
                dest: "b".into(),
                door: true,
                closed: true,
                locked: true,
                key_id: Some("missing_key".into()),
                distance: None,
                hidden: false,
            },
        );
        let room_b = RoomTemplate {
            id: "b".into(),
            area: "vale".into(),
            name: "Room B".into(),
            description: String::new(),
            exits: HashMap::new(),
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
        let mut rooms = HashMap::new();
        rooms.insert("a".into(), room_a);
        rooms.insert("b".into(), room_b);
        reg.areas.insert(
            "vale".into(),
            AreaTemplate {
                id: "vale".into(),
                name: "Vale".into(),
                description: String::new(),
                level_range: None,
                flags: vec![],
                weather_zone: None,
                no_weather: false,
                weather_matrix: HashMap::new(),
                reset_interval: None,
                credits: None,
                spawns: vec![],
                rooms,
            },
        );

        let errs = reg.validate();
        assert!(errs.iter().any(|e| {
            e.template_type == "area"
                && e.field == "rooms.a.exits.south.key_id"
                && e.message.contains("missing_key")
        }));
        assert!(!errs.iter().any(|e| e.field == "rooms.a.exits.north.key_id"));
    }

    #[test]
    fn test_partial_appearance_bounds_deserialization() {
        let raw = r#"
id = "halfling"
name = "Halfling"
description = "Small folk."
age_min = 18
age_default = 25
age_max = 150

[appearance_bounds]
height_min = 32
height_max = 42
height_default = 36
"#;
        let race: RaceTemplate =
            toml::from_str(raw).expect("partial appearance_bounds should parse");
        assert_eq!(race.effective_age_min(), 18);
        assert_eq!(race.appearance_bounds.height_min, 32);
        assert_eq!(race.appearance_bounds.height_max, 42);
        assert_eq!(race.appearance_bounds.effective_height_default(), 36);
        // Unspecified fields fall back to defaults.
        assert_eq!(race.appearance_bounds.weight_min, 90);
        assert_eq!(race.appearance_bounds.weight_max, 350);
        assert!(!race.appearance_bounds.allowed_builds.is_empty());
    }

    #[test]
    fn test_race_appearance_and_age_validation() {
        let mut reg = TemplateRegistry::new();
        let mut race = test_race();
        race.allowed_classes.clear();
        race.racial_abilities.clear();
        race.age_min = Some(30);
        race.age_default = 20;
        race.age_max = 100;
        race.appearance_bounds.height_min = 50;
        race.appearance_bounds.height_max = 40;
        race.appearance_bounds.height_default = Some(60);
        race.appearance_bounds.build_default = Some("giant".into());
        reg.races.insert(race.id.clone(), race);

        let errs = reg.validate();
        assert!(errs.iter().any(|e| e.field == "age_min"));
        assert!(
            errs.iter()
                .any(|e| e.field == "appearance_bounds.height_min")
        );
        assert!(
            errs.iter()
                .any(|e| e.field == "appearance_bounds.height_default")
        );
        assert!(
            errs.iter()
                .any(|e| e.field == "appearance_bounds.build_default")
        );
    }

    #[test]
    fn test_resolve_skill_and_group_trie_word_matching() {
        let mut reg = TemplateRegistry::new();
        reg.skills.insert(
            "power_strike".into(),
            SkillDef::new(
                "power_strike",
                "Power Strike",
                "A heavy blow.",
                crate::SkillType::Combat,
            ),
        );
        reg.skills.insert(
            "shield_bash".into(),
            SkillDef::new(
                "shield_bash",
                "Shield Bash",
                "A bash.",
                crate::SkillType::Combat,
            ),
        );
        assert_eq!(
            reg.resolve_skill("strike", None).ok().as_deref(),
            Some("power_strike")
        );
        assert_eq!(
            reg.resolve_skill("pow", None).ok().as_deref(),
            Some("power_strike")
        );

        reg.skill_groups.insert(
            "divination".into(),
            SkillGroupDef::new("divination", "Divination", SkillGroupKind::SpellSchool),
        );
        reg.skill_groups.insert(
            "divine_magic".into(),
            SkillGroupDef::new("divine_magic", "Divine Magic", SkillGroupKind::SpellSchool),
        );
        assert!(matches!(
            reg.resolve_skill_group("div", None),
            Err(SkillResolveError::Multiple(items)) if items.len() == 2
        ));
        assert_eq!(
            reg.resolve_skill_group("magic", None).ok().as_deref(),
            Some("divine_magic")
        );
    }
}
