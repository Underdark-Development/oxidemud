use oxide_core::templates::{
    compute_character_attr_offsets, compute_character_attributes, AppearanceBounds, ClassTemplate,
    DeityPolicy, RaceTemplate, TemplateRegistry,
};
use oxide_core::{LearnedSkills, Wallet};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const STANDARD_ARRAY: [u8; 6] = [15, 14, 13, 12, 10, 8];
#[cfg(test)]
pub const MAX_POINT_BUY_POINTS: u8 = 27;
pub const STAT_NAMES: [&str; 6] = [
    "Strength",
    "Dexterity",
    "Intelligence",
    "Wisdom",
    "Constitution",
    "Charisma",
];

/// Return the initial attribute-creation substate for the active game rules.
/// When only one stat method is configured in `allowed_stat_methods`, skip
/// the method picker menu and jump straight into that method.
pub fn initial_attribute_substate() -> crate::login::state::CharacterCreateSubstate {
    use crate::login::state::CharacterCreateSubstate;
    let rules = oxide_core::game_rules();
    let methods = &rules.creation.allowed_stat_methods;
    if methods.len() == 1 {
        match methods[0].as_str() {
            "point_buy" => {
                return CharacterCreateSubstate::AttributesPointBuy {
                    remaining: rules.creation.point_buy_budget,
                    attrs: [8u8; 6],
                };
            }
            "standard_array" => {
                let values: [u8; 6] = rules
                    .creation
                    .standard_array
                    .clone()
                    .try_into()
                    .unwrap_or(STANDARD_ARRAY);
                return CharacterCreateSubstate::AttributesArray {
                    values,
                    assign_idx: 0,
                    attrs: [0u8; 6],
                };
            }
            "roll" => {
                return CharacterCreateSubstate::AttributesRoll {
                    rolls: roll_all_stats(),
                    assign_idx: 0,
                    attrs: [0u8; 6],
                    assign_order: [0usize; 6],
                    rerolls: rules.creation.max_rerolls,
                };
            }
            _ => {}
        }
    }
    CharacterCreateSubstate::AttributesPickMethod
}

// ---------------------------------------------------------------------------
// Text / Markup / Formatting helpers
// ---------------------------------------------------------------------------

/// Escape `{` braces in user-controlled strings so `parse_tags` renders them
/// literally and never interprets them as color/formatting tags.
pub fn escape_tags(s: &str) -> String {
    s.replace('{', "{{")
}

/// Format height in inches as feet and inches (e.g. `70` -> `5'10"`).
pub fn format_height(inches: u8) -> String {
    format!("{}'{}\"", inches / 12, inches % 12)
}

/// Format a wallet, omitting zero tiers unless all are zero.
pub fn format_wallet(wallet: &Wallet) -> String {
    let mut parts = Vec::new();
    if wallet.platinum > 0 {
        parts.push(format!("{}p", wallet.platinum));
    }
    if wallet.gold > 0 {
        parts.push(format!("{}g", wallet.gold));
    }
    if wallet.silver > 0 {
        parts.push(format!("{}s", wallet.silver));
    }
    if wallet.copper > 0 {
        parts.push(format!("{}c", wallet.copper));
    }
    if parts.is_empty() {
        "0c".to_string()
    } else {
        parts.join(" ")
    }
}

/// Validate a character name: 3-16 ASCII letters, hyphens, or apostrophes,
/// starting and ending with a letter, with no consecutive punctuation.
pub fn is_valid_character_name(s: &str) -> bool {
    if !(3..=16).contains(&s.len()) {
        return false;
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let last = chars.clone().last().unwrap_or(first);
    if !first.is_ascii_alphabetic() || !last.is_ascii_alphabetic() {
        return false;
    }
    let mut prev_punct = false;
    for c in s.chars() {
        if c.is_ascii_alphabetic() {
            prev_punct = false;
        } else if c == '-' || c == '\'' {
            if prev_punct {
                return false;
            }
            prev_punct = true;
        } else {
            return false;
        }
    }
    true
}

/// Validate a hair style string: 1-32 printable non-control characters with no `{`/`}`.
pub fn is_valid_hair_style(s: &str) -> bool {
    let len = s.chars().count();
    (1..=32).contains(&len) && s.chars().all(|c| !c.is_control() && c != '{' && c != '}')
}

/// Parse a height entered as inches (`70`, `70in`, `70"`) or feet and inches
/// (`5'10`, `5'10"`, `5ft 10in`, `5 10`).
pub fn parse_height_input(input: &str) -> Option<u8> {
    let trimmed = input.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }

    // Plain inches: "70", "70in", "70\""
    if let Some(num) = trimmed
        .strip_suffix("in")
        .or_else(|| trimmed.strip_suffix('"'))
        .filter(|s| !s.contains('\'') && !s.contains("ft") && !s.contains(' '))
        .or_else(|| {
            if trimmed.bytes().all(|b| b.is_ascii_digit()) {
                Some(trimmed.as_str())
            } else {
                None
            }
        })
    {
        return num.trim().parse::<u8>().ok();
    }

    // Feet + inches: "5'10\"", "5'10", "5ft 10in", "5ft10"
    let normalized = trimmed
        .replace("feet", "'")
        .replace("ft", "'")
        .replace("inches", "")
        .replace("in", "")
        .replace('"', "");
    let (ft_str, in_str) = if let Some(pair) = normalized.split_once('\'') {
        pair
    } else {
        normalized.split_once(' ')?
    };
    let ft: u16 = ft_str.trim().parse().ok()?;
    let inches: u16 = if in_str.trim().is_empty() {
        0
    } else {
        in_str.trim().parse().ok()?
    };
    if inches >= 12 {
        return None;
    }
    let total = ft.checked_mul(12)?.checked_add(inches)?;
    u8::try_from(total).ok()
}

// ---------------------------------------------------------------------------
// Appearance defaults & randomization
// ---------------------------------------------------------------------------

pub fn default_appearance_for_race(
    bounds: &AppearanceBounds,
    age_default: u16,
) -> (u8, u16, String, String, String, String, String, u16) {
    let height = ((bounds.height_min as u16 + bounds.height_max as u16) / 2) as u8;
    let weight = ((bounds.weight_min as u32 + bounds.weight_max as u32) / 2) as u16;
    let build = bounds
        .allowed_builds
        .iter()
        .find(|b| b.eq_ignore_ascii_case("average"))
        .or_else(|| bounds.allowed_builds.first())
        .cloned()
        .unwrap_or_else(|| "average".to_string());
    let hair_style = "short".to_string();
    let hair_color = bounds
        .allowed_hair_colors
        .iter()
        .find(|c| c.eq_ignore_ascii_case("brown"))
        .or_else(|| bounds.allowed_hair_colors.first())
        .cloned()
        .unwrap_or_else(|| "brown".to_string());
    let eye_color = bounds
        .allowed_eye_colors
        .iter()
        .find(|c| c.eq_ignore_ascii_case("brown"))
        .or_else(|| bounds.allowed_eye_colors.first())
        .cloned()
        .unwrap_or_else(|| "brown".to_string());
    let skin_tone = bounds
        .allowed_skin_tones
        .iter()
        .find(|c| c.eq_ignore_ascii_case("fair"))
        .or_else(|| bounds.allowed_skin_tones.first())
        .cloned()
        .unwrap_or_else(|| "fair".to_string());
    (
        height,
        weight,
        build,
        hair_style,
        hair_color,
        eye_color,
        skin_tone,
        age_default,
    )
}

pub fn randomize_appearance_for_race(
    bounds: &AppearanceBounds,
    age_default: u16,
    age_max: u16,
) -> (u8, u16, String, String, String, String, String, u16) {
    const HAIR_STYLES: &[&str] = &[
        "short",
        "cropped",
        "shoulder-length",
        "long",
        "braided",
        "curly",
        "wavy",
        "tied back",
        "shaved",
        "bald",
    ];
    let h_lo = bounds.height_min.min(bounds.height_max);
    let h_hi = bounds.height_min.max(bounds.height_max);
    let height = if h_lo == h_hi {
        h_lo
    } else {
        fastrand::u8(h_lo..=h_hi)
    };
    let w_lo = bounds.weight_min.min(bounds.weight_max);
    let w_hi = bounds.weight_min.max(bounds.weight_max);
    let weight = if w_lo == w_hi {
        w_lo
    } else {
        fastrand::u16(w_lo..=w_hi)
    };
    let pick = |opts: &[String], fallback: &str| -> String {
        if opts.is_empty() {
            fallback.to_string()
        } else {
            opts[fastrand::usize(..opts.len())].clone()
        }
    };
    let build = pick(&bounds.allowed_builds, "average");
    let hair_style = HAIR_STYLES[fastrand::usize(..HAIR_STYLES.len())].to_string();
    let hair_color = if hair_style == "bald" {
        "none".to_string()
    } else {
        pick(&bounds.allowed_hair_colors, "brown")
    };
    let eye_color = pick(&bounds.allowed_eye_colors, "brown");
    let skin_tone = pick(&bounds.allowed_skin_tones, "fair");
    let a_lo = age_default.min(age_max);
    let a_hi = age_default.max(age_max);
    // Bias slightly toward younger/middle-aged characters rather than ancient.
    let span = a_hi.saturating_sub(a_lo);
    let age = if span == 0 {
        a_lo
    } else {
        a_lo + fastrand::u16(0..=(span / 2).max(1).min(span))
    };
    (
        height, weight, build, hair_style, hair_color, eye_color, skin_tone, age,
    )
}

// ---------------------------------------------------------------------------
// Qualitative immersion-first descriptions (no raw mechanics or bonus numbers)
// ---------------------------------------------------------------------------

/// Return a qualitative summary of a race's natural strengths and weaknesses.
pub fn describe_race_aptitudes(race: &RaceTemplate) -> Option<String> {
    let vals = [
        race.attributes.strength as i16 - 10,
        race.attributes.dexterity as i16 - 10,
        race.attributes.intelligence as i16 - 10,
        race.attributes.wisdom as i16 - 10,
        race.attributes.constitution as i16 - 10,
        race.attributes.charisma as i16 - 10,
    ];
    let strengths: Vec<&str> = vals
        .iter()
        .enumerate()
        .filter(|(_, &v)| v > 0)
        .map(|(i, _)| STAT_NAMES[i])
        .collect();
    let weaknesses: Vec<&str> = vals
        .iter()
        .enumerate()
        .filter(|(_, &v)| v < 0)
        .map(|(i, _)| STAT_NAMES[i])
        .collect();
    if strengths.is_empty() && weaknesses.is_empty() {
        return Some("Well-balanced across all attributes.".to_string());
    }
    let mut parts = Vec::new();
    if !strengths.is_empty() {
        parts.push(format!("Natural strengths: {}", strengths.join(", ")));
    }
    if !weaknesses.is_empty() {
        parts.push(format!("weaker in: {}", weaknesses.join(", ")));
    }
    Some(parts.join("; "))
}

/// Return the names of a class's favored attributes (positive `attribute_mods`).
pub fn favored_attributes_for_class(class: &ClassTemplate) -> Vec<&'static str> {
    let mods = [
        class.attribute_mods.strength,
        class.attribute_mods.dexterity,
        class.attribute_mods.intelligence,
        class.attribute_mods.wisdom,
        class.attribute_mods.constitution,
        class.attribute_mods.charisma,
    ];
    mods.iter()
        .enumerate()
        .filter(|(_, &m)| m > 0)
        .map(|(i, _)| STAT_NAMES[i])
        .collect()
}

/// Return a qualitative summary of a class's combat role and vitality without raw engine numbers.
pub fn describe_class_profile(class: &ClassTemplate) -> String {
    let vitality = match class.hit_die {
        11.. => "very high vitality",
        9..=10 => "high vitality",
        7..=8 => "moderate vitality",
        _ => "modest vitality",
    };
    let martial = match class.bab.as_str() {
        "full" => "strong martial training",
        "medium" => "versatile combat skill",
        _ => "light martial training",
    };
    let mut resiliences = Vec::new();
    if class.fort_save == "good" {
        resiliences.push("hardy endurance");
    }
    if class.ref_save == "good" {
        resiliences.push("quick reflexes");
    }
    if class.will_save == "good" {
        resiliences.push("steadfast willpower");
    }
    if resiliences.is_empty() {
        format!("{vitality}, {martial}.")
    } else {
        format!("{vitality}, {martial}, {}.", resiliences.join(", "))
    }
}

pub fn describe_deity_policy(policy: &DeityPolicy) -> Option<&'static str> {
    match policy {
        DeityPolicy::Required => Some("Requires choosing a patron deity."),
        DeityPolicy::Subset(_) => Some("Must follow a patron deity from a select pantheon."),
        DeityPolicy::None => Some("Does not pledge to a patron deity."),
        DeityPolicy::Any => None,
    }
}

// ---------------------------------------------------------------------------
// Attribute rolls & point-buy helpers
// ---------------------------------------------------------------------------

/// Roll 4d6 drop lowest, return the result.
pub fn roll_4d6_drop_lowest() -> u8 {
    let mut rolls: [u8; 4] = [
        fastrand::u8(1..=6),
        fastrand::u8(1..=6),
        fastrand::u8(1..=6),
        fastrand::u8(1..=6),
    ];
    rolls.sort_unstable();
    rolls[1] + rolls[2] + rolls[3]
}

/// Roll 6 sets of 4d6 drop lowest, return sorted descending.
pub fn roll_all_stats() -> [u8; 6] {
    let mut stats = [0u8; 6];
    for s in &mut stats {
        *s = roll_4d6_drop_lowest();
    }
    stats.sort_unstable_by(|a, b| b.cmp(a));
    stats
}

/// Match an option by 1-based index or by name (case-insensitive).
pub fn match_option_index_or_name<'a>(
    input_lower: &str,
    options: &'a [String],
) -> Option<&'a String> {
    if let Ok(idx) = input_lower.parse::<usize>() {
        if idx > 0 && idx <= options.len() {
            return Some(&options[idx - 1]);
        }
    }
    options.iter().find(|o| o.to_lowercase() == input_lower)
}

/// Parse a stat name abbreviation to index (0-5).
pub fn stat_index(s: &str) -> Option<usize> {
    match s {
        "str" | "strength" => Some(0),
        "dex" | "dexterity" => Some(1),
        "int" | "intelligence" => Some(2),
        "wis" | "wisdom" => Some(3),
        "con" | "constitution" => Some(4),
        "cha" | "charisma" => Some(5),
        _ => None,
    }
}

/// Cost to raise a stat from its current value by 1.
pub fn point_buy_cost(current: u8) -> Option<u8> {
    if !(8..18).contains(&current) {
        return None;
    }
    let rules = oxide_core::game_rules();
    rules
        .creation
        .point_buy_costs
        .get((current - 8) as usize)
        .copied()
}

/// Signed `[STR, DEX, INT, WIS, CON, CHA]` offsets for the character's chosen
/// race and class (internal helper for displaying live final stats during allocation).
pub fn current_attr_offsets(
    templates: Option<&TemplateRegistry>,
    race_id: Option<&str>,
    class_id: Option<&str>,
) -> [i16; 6] {
    let race = race_id.and_then(|id| templates.and_then(|t| t.get_race(id)));
    let class = class_id.and_then(|id| templates.and_then(|t| t.get_class(id)));
    compute_character_attr_offsets(race, class)
}

/// Compute final attributes from race offset (`attr - 10`) + class mod + player-chosen base,
/// plus starting HP and auto-granted racial/class skills.
pub fn compute_final_attributes(
    templates: Option<&TemplateRegistry>,
    race_id: &str,
    class_id: &str,
    player_base: &oxide_core::Attributes,
) -> (oxide_core::Attributes, i32, LearnedSkills) {
    let mut skills = LearnedSkills::new();
    let race = templates.and_then(|t| t.get_race(race_id));
    let class = templates.and_then(|t| t.get_class(class_id));

    if let Some(r) = race {
        for ability in &r.racial_abilities {
            skills.grant(ability);
        }
    }
    let hit_die = if let Some(c) = class {
        for skill_id in &c.auto_skills {
            skills.grant(skill_id);
        }
        c.hit_die
    } else {
        8
    };

    let attrs = compute_character_attributes(race, class, player_base);
    let hp = hit_die as i32 + (attrs.constitution as i32 - 10) / 2;

    (attrs, hp.max(1), skills)
}

/// Retrieve starting gold from class template.
pub fn class_starting_gold(templates: Option<&TemplateRegistry>, class_id: &str) -> Wallet {
    templates
        .and_then(|t| t.get_class(class_id))
        .map(|c| {
            Wallet::new(
                c.starting_gold.copper,
                c.starting_gold.silver,
                c.starting_gold.gold,
                c.starting_gold.platinum,
            )
        })
        .unwrap_or_default()
}
