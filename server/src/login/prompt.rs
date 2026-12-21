use tokio::sync::Mutex;

use oxide_core::templates::{DeityPolicy, TemplateRegistry};
use oxide_core::{Alignment, Name, World};

use crate::registry::ConnectionRegistry;

use super::state::{CharacterCreateSubstate, CharacterSelectSubstate, LoginState, LoginSubstate};
use super::LoginFlow;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const STAT_NAMES: [&str; 6] = [
    "Strength",
    "Dexterity",
    "Intelligence",
    "Wisdom",
    "Constitution",
    "Charisma",
];

fn format_menu_line(items: &[String], screen_width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current_line = String::new();
    let width = if screen_width > 0 {
        screen_width as usize
    } else {
        80
    };

    for item in items {
        if current_line.is_empty() {
            current_line.push_str(item);
        } else {
            let next_part = format!(" | {}", item);
            if current_line.len() + next_part.len() > width {
                lines.push(current_line);
                current_line = item.clone();
            } else {
                current_line.push_str(&next_part);
            }
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
    }
    lines
}

/// Retrieve the list of characters for the account stored in the flow and
/// return the character-selection screen as a vector of output lines.
pub async fn go_to_character_select(
    flow: &mut LoginFlow,
    db: Option<&Mutex<oxide_data::Database>>,
    templates: Option<&TemplateRegistry>,
    screen_width: u16,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());

    let world_ready = match templates {
        Some(t) => !t.races.is_empty(),
        None => false,
    };
    if !world_ready {
        lines.push("World building is still in progress — please check back later.".to_string());
        flow.disconnect_requested = true;
        return lines;
    }

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::Login(LoginSubstate::Username);
            return lines;
        }
    };

    let db = match db {
        Some(d) => d,
        None => {
            lines.push("Server error: database unavailable.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let db_guard = match db.try_lock() {
        Ok(g) => g,
        Err(_) => {
            lines.push("Server error: database unavailable.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let chars = match oxide_data::get_characters_by_account(db_guard.conn(), account_id) {
        Ok(c) => c,
        Err(e) => {
            lines.push(format!("DB error: {e}"));
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    lines.push("--- Character Selection ---".to_string());

    if chars.is_empty() {
        if flow.create_dismissed {
            let menu_items = vec![
                "C Create".to_string(),
                "P Password".to_string(),
                "DA Del Account".to_string(),
                "WHO Online".to_string(),
                "Q Quit".to_string(),
            ];
            lines.extend(format_menu_line(&menu_items, screen_width));
        } else {
            lines.push("You have no characters yet. Create one now? (y/n)".to_string());
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    for (i, ch) in chars.iter().enumerate() {
        lines.push(format!(
            "{}. {} — {} {} (Level {})",
            i + 1,
            ch.name,
            ch.race,
            ch.class,
            ch.level
        ));
    }
    lines.push(String::new());

    let menu_items = vec![
        format!("[1-{}] Play", chars.len()),
        "C Create".to_string(),
        "D [num] Delete".to_string(),
        "P Password".to_string(),
        "DA Del Account".to_string(),
        "WHO Online".to_string(),
        "Q Quit".to_string(),
    ];
    lines.extend(format_menu_line(&menu_items, screen_width));

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    lines
}

/// Return the race-selection prompt as a vector of output lines.
pub fn show_character_race_prompt(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let templates = match templates {
        Some(t) => t,
        None => {
            lines.push("No race templates available. Cannot create character.".to_string());
            return lines;
        }
    };

    lines.push(String::new());
    lines.push("--- Choose a Race ---".to_string());
    let mut races: Vec<(&str, &oxide_core::templates::RaceTemplate)> = templates
        .races
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    races.sort_by(|a, b| a.0.cmp(b.0));

    let ids: Vec<String> = races.iter().map(|(id, _)| id.to_string()).collect();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Race(ids),
    ));

    for (i, (_id, race)) in races.iter().enumerate() {
        lines.push(format!("{}. {} — {}", i + 1, race.name, race.description));
    }
    lines.push(format!("Pick a race by number (1-{}):", races.len()));
    lines
}

/// Return the class-selection prompt as a vector of output lines.
pub fn show_character_class_prompt(
    flow: &mut LoginFlow,
    templates: &TemplateRegistry,
) -> Vec<String> {
    let mut lines = Vec::new();
    let race_id = flow.create_buffer.race.as_deref().unwrap_or("");
    let available = templates.available_classes_for_race(race_id);

    let ids: Vec<String> = available.iter().map(|c| c.id.clone()).collect();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Class(ids),
    ));

    lines.push(String::new());
    lines.push("--- Choose a Class ---".to_string());

    for (i, class) in available.iter().enumerate() {
        lines.push(format!("{}. {} — {}", i + 1, class.name, class.description));
    }
    lines.push(format!("Pick a class by number (1-{}):", available.len()));
    lines
}

// ---------------------------------------------------------------------------
// Gender Selection
// ---------------------------------------------------------------------------

/// Return the gender-selection prompt as a vector of output lines.
pub fn show_character_gender_prompt(
    flow: &mut LoginFlow,
    templates: &TemplateRegistry,
) -> Vec<String> {
    let mut lines = Vec::new();

    let race_id = flow.create_buffer.race.as_deref().unwrap_or("unknown");
    let allowed_genders = templates
        .get_race(race_id)
        .map(|r| &r.allowed_genders)
        .cloned()
        .unwrap_or_default();

    let mut gender_ids: Vec<String> = allowed_genders.keys().cloned().collect();
    gender_ids.sort();

    lines.push(String::new());
    lines.push("--- Choose a Gender ---".to_string());

    for (i, gid) in gender_ids.iter().enumerate() {
        let pronoun_display = match allowed_genders.get(gid) {
            Some(_) if *gid == "male" => " (he/him/his)".to_string(),
            Some(_) if *gid == "female" => " (she/her/hers)".to_string(),
            Some(_) if *gid == "neutral" => " (they/them/their)".to_string(),
            Some(p) => format!(" ({}/{}/{})", p.subject, p.object, p.possessive),
            None => String::new(),
        };
        lines.push(format!("{}. {}{}", i + 1, gid, pronoun_display));
    }
    if allowed_genders.contains_key("other") {
        lines.push(String::new());
        lines.push("To define a custom gender, type: other:subject/object/possessive".to_string());
        lines.push("  Example: other:xe/xem/xyr".to_string());
    }
    lines.push(format!("Pick a gender by number (1-{}):", gender_ids.len()));
    lines
}

// ---------------------------------------------------------------------------
// Attribute Method Selection
// ---------------------------------------------------------------------------

pub fn show_attribute_method_prompt() -> Vec<String> {
    vec![
        String::new(),
        "--- Choose Your Approach ---".to_string(),
        "1. Distribute carefully".to_string(),
        "2. Choose from a set".to_string(),
        "3. Let fate decide".to_string(),
        String::new(),
        "Pick an approach (1-3):".to_string(),
    ]
}

// ---------------------------------------------------------------------------
// Point-Buy
// ---------------------------------------------------------------------------

pub fn show_point_buy_prompt(flow: &LoginFlow) -> Vec<String> {
    let mut lines = Vec::new();

    let (remaining, attrs) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
        )) => (*remaining, *attrs),
        _ => return lines,
    };

    let costs: Vec<String> = attrs
        .iter()
        .map(|&v| {
            if !(8..18).contains(&v) {
                String::new()
            } else {
                format!("({} pt)", point_buy_cost_str(v))
            }
        })
        .collect();

    lines.push(String::new());
    lines.push(format!(
        "--- Distribute Attributes ({} points remaining) ---",
        remaining
    ));
    lines.push(String::new());
    for i in 0..6 {
        let label = STAT_NAMES[i];
        let val = attrs[i];
        lines.push(format!("  {:<14} {:>2}  {}", label, val, costs[i]));
    }
    lines.push(String::new());
    lines.push("Commands: str+1, dex-1, str=12, or 'done' to finish.".to_string());
    lines.push("Type 'reset' to start over.".to_string());
    lines
}

fn point_buy_cost_str(current: u8) -> u8 {
    if !(8..18).contains(&current) {
        return 0;
    }
    let costs: [u8; 11] = [1, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4];
    costs[(current - 8) as usize]
}

// ---------------------------------------------------------------------------
// Standard Array
// ---------------------------------------------------------------------------

pub fn show_standard_array_prompt(flow: &LoginFlow) -> Vec<String> {
    let mut lines = Vec::new();

    let (values, assign_idx, attrs) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values,
                assign_idx,
                attrs,
            },
        )) => (*values, *assign_idx, *attrs),
        _ => return lines,
    };

    if assign_idx >= 6 {
        return lines;
    }

    let value_to_assign = values[assign_idx];

    // Show already-assigned stats
    lines.push(String::new());
    lines.push("--- Choose From a Set ---".to_string());
    lines.push(String::new());
    for i in 0..6 {
        let label = STAT_NAMES[i];
        if attrs[i] != 0 {
            lines.push(format!("  {:<14} {:>2}", label, attrs[i]));
        } else {
            lines.push(format!("  {:<14}   —", label));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "Assign {} to which stat? (str/dex/int/wis/con/cha)",
        value_to_assign
    ));
    lines.push("Type 'reset' to start over.".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Roll
// ---------------------------------------------------------------------------

pub fn show_roll_prompt(flow: &LoginFlow) -> Vec<String> {
    let mut lines = Vec::new();

    let (rolls, assign_idx, attrs, rerolls) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx,
                attrs,
                rerolls,
            },
        )) => (*rolls, *assign_idx, *attrs, *rerolls),
        _ => return lines,
    };

    // Show all rolled values
    lines.push(String::new());
    lines.push("--- Rolled Attributes ---".to_string());
    lines.push(String::new());
    let mut display_n = 1;
    for (i, roll) in rolls.iter().enumerate() {
        if i < assign_idx {
            continue;
        }
        lines.push(format!("  Roll {}: {:>2}", display_n, roll));
        display_n += 1;
    }

    // Show already-assigned stats
    lines.push(String::new());
    lines.push("Assigned so far:".to_string());
    for i in 0..6 {
        let label = STAT_NAMES[i];
        if attrs[i] != 0 {
            lines.push(format!("  {:<14} {:>2}", label, attrs[i]));
        } else {
            lines.push(format!("  {:<14}   —", label));
        }
    }

    lines.push(String::new());
    if assign_idx >= 6 {
        return lines;
    }

    let value_to_assign = rolls[assign_idx];
    if rerolls > 0 {
        lines.push(format!(
            "Assign {} to which stat? (str/dex/int/wis/con/cha), or 'reroll' to discard and re-roll all ({} left)",
            value_to_assign, rerolls
        ));
    } else {
        lines.push(format!(
            "Assign {} to which stat? (str/dex/int/wis/con/cha)",
            value_to_assign
        ));
    }
    lines.push("Type 'reset' to start over.".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Alignment
// ---------------------------------------------------------------------------

pub fn show_alignment_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();

    // Determine which alignments are valid for the chosen class and race
    let class_allowed: Vec<&str> = flow
        .create_buffer
        .class
        .as_deref()
        .and_then(|class_id| templates.and_then(|t| t.get_class(class_id)))
        .map(|class| {
            if class.allowed_alignments.is_empty() {
                Alignment::ALL.to_vec()
            } else {
                class
                    .allowed_alignments
                    .iter()
                    .map(|s| s.as_str())
                    .collect()
            }
        })
        .unwrap_or_else(|| Alignment::ALL.to_vec());

    let race_allowed: Vec<&str> = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|race_id| templates.and_then(|t| t.get_race(race_id)))
        .map(|race| {
            if race.allowed_alignments.is_empty() {
                Alignment::ALL.to_vec()
            } else {
                race.allowed_alignments.iter().map(|s| s.as_str()).collect()
            }
        })
        .unwrap_or_else(|| Alignment::ALL.to_vec());

    // Intersection: alignments must satisfy both race and class restrictions
    let allowed: Vec<&str> = class_allowed
        .into_iter()
        .filter(|a| race_allowed.contains(a))
        .collect();

    lines.push(String::new());
    lines.push("--- Choose Alignment ---".to_string());
    lines.push(String::new());

    // Display as a 3x3 grid: Lawful — Neutral — Chaotic rows
    lines.push(format!(
        "{:>8} {:20} {:20} {:20}",
        "", "Lawful", "Neutral", "Chaotic"
    ));
    lines.push(String::new());

    let grid = [
        ("lawful_good", "neutral_good", "chaotic_good"),
        ("lawful_neutral", "true_neutral", "chaotic_neutral"),
        ("lawful_evil", "neutral_evil", "chaotic_evil"),
    ];
    let row_labels = ["Good", "Neutral", "Evil"];
    let mut idx = 1;
    for (row_idx, (left, center, right)) in grid.iter().enumerate() {
        let left_str = if allowed.contains(left) {
            format!("{}. {}", idx, left.replace('_', " "))
        } else {
            format!("{}. {}", idx, "(unavailable)")
        };
        idx += 1;
        let center_str = if allowed.contains(center) {
            format!("{}. {}", idx, center.replace('_', " "))
        } else {
            format!("{}. {}", idx, "(unavailable)")
        };
        idx += 1;
        let right_str = if allowed.contains(right) {
            format!("{}. {}", idx, right.replace('_', " "))
        } else {
            format!("{}. {}", idx, "(unavailable)")
        };
        idx += 1;

        lines.push(format!(
            "{:<8} {:20} {:20} {:20}",
            row_labels[row_idx], left_str, center_str, right_str
        ));
    }

    lines.push(String::new());
    lines.push("Pick an alignment by number (1-9):".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Skill Selection
// ---------------------------------------------------------------------------

pub fn show_skill_selection_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();

    let (pool, selected, slots) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillSelection {
                pool,
                selected,
                slots,
            },
        )) => (pool.clone(), selected.clone(), *slots),
        _ => return lines,
    };

    lines.push(String::new());
    lines.push(format!("--- Choose Your Skills (pick {slots}) ---"));
    lines.push(String::new());

    for skill_id in &pool {
        let desc = templates
            .and_then(|t| t.get_skill(skill_id))
            .map(|s| s.description.as_str())
            .unwrap_or("");
        let marker = if selected.contains(skill_id) {
            "[x]"
        } else {
            "[ ]"
        };
        lines.push(format!("  {marker} {skill_id}: {desc}"));
    }

    let remaining = (slots as usize).saturating_sub(selected.len());
    lines.push(String::new());
    lines.push(format!("Remaining picks: {remaining}"));
    lines.push(String::new());
    lines.push("Commands: add <skill>, remove <skill>, list, done".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Confirm
// ---------------------------------------------------------------------------

/// Return the character-confirmation screen as a vector of output lines.
pub fn show_character_confirm(flow: &mut LoginFlow, templates: &TemplateRegistry) -> Vec<String> {
    let mut lines = Vec::new();

    let name = flow
        .create_buffer
        .name
        .clone()
        .unwrap_or_else(|| "?".to_string());
    let race_id = flow
        .create_buffer
        .race
        .clone()
        .unwrap_or_else(|| "?".to_string());
    let class_id = flow
        .create_buffer
        .class
        .clone()
        .unwrap_or_else(|| "?".to_string());
    let alignment = flow
        .create_buffer
        .alignment
        .clone()
        .unwrap_or_else(|| "?".to_string());
    let description = flow.create_buffer.description.clone().unwrap_or_default();
    let player_attrs = flow.create_buffer.attributes.clone().unwrap_or_default();

    let race = templates.get_race(&race_id);
    let class = templates.get_class(&class_id);

    let race_name = race.as_ref().map(|r| r.name.as_str()).unwrap_or("?");
    let class_name = class.as_ref().map(|c| c.name.as_str()).unwrap_or("?");

    // Compute final attributes
    let default_attrs = oxide_core::templates::RaceAttributes::default();
    let default_mods = oxide_core::templates::ClassAttributeMods::default();
    let race_attrs = race
        .as_ref()
        .map(|r| &r.attributes)
        .unwrap_or(&default_attrs);
    let class_mods = class
        .as_ref()
        .map(|c| &c.attribute_mods)
        .unwrap_or(&default_mods);

    let str = ((race_attrs.strength as i16 + class_mods.strength as i16)
        + player_attrs.strength as i16
        - 8)
    .clamp(3, 50) as u8;
    let dex = ((race_attrs.dexterity as i16 + class_mods.dexterity as i16)
        + player_attrs.dexterity as i16
        - 8)
    .clamp(3, 50) as u8;
    let int = ((race_attrs.intelligence as i16 + class_mods.intelligence as i16)
        + player_attrs.intelligence as i16
        - 8)
    .clamp(3, 50) as u8;
    let wis = ((race_attrs.wisdom as i16 + class_mods.wisdom as i16) + player_attrs.wisdom as i16
        - 8)
    .clamp(3, 50) as u8;
    let con = ((race_attrs.constitution as i16 + class_mods.constitution as i16)
        + player_attrs.constitution as i16
        - 8)
    .clamp(3, 50) as u8;
    let cha = ((race_attrs.charisma as i16 + class_mods.charisma as i16)
        + player_attrs.charisma as i16
        - 8)
    .clamp(3, 50) as u8;

    let default_wallet = oxide_core::templates::WalletAmount::default();
    let wallet = class
        .as_ref()
        .map(|c| &c.starting_gold)
        .unwrap_or(&default_wallet);

    lines.push(String::new());
    lines.push("--- Character Summary ---".to_string());
    lines.push(format!("  Name:       {name}"));

    let gender_display = flow.create_buffer.gender.as_deref().unwrap_or("?");
    let pronoun_s = flow.create_buffer.pronoun_subject.as_deref().unwrap_or("?");
    let pronoun_o = flow.create_buffer.pronoun_object.as_deref().unwrap_or("?");
    let pronoun_p = flow
        .create_buffer
        .pronoun_possessive
        .as_deref()
        .unwrap_or("?");
    lines.push(format!("  Race:       {race_name}"));
    lines.push(format!("  Class:      {class_name}"));
    lines.push(format!(
        "  Gender:     {gender_display} ({pronoun_s}/{pronoun_o}/{pronoun_p})"
    ));
    lines.push(format!("  Alignment:  {}", alignment.replace('_', " ")));

    let deity_display = flow.create_buffer.deity.as_deref().unwrap_or("none");
    let age_display = flow
        .create_buffer
        .age
        .map(|a| a.to_string())
        .unwrap_or_else(|| "?".to_string());
    let height_display = flow
        .create_buffer
        .appearance_height
        .map(|h| format!("{}in", h))
        .unwrap_or_else(|| "?".to_string());
    let weight_display = flow
        .create_buffer
        .appearance_weight
        .map(|w| format!("{}lbs", w))
        .unwrap_or_else(|| "?".to_string());
    let build_display = flow
        .create_buffer
        .appearance_build
        .as_deref()
        .unwrap_or("?");
    let hair_color = flow
        .create_buffer
        .appearance_hair_color
        .as_deref()
        .unwrap_or("?");
    let hair_style = flow
        .create_buffer
        .appearance_hair_style
        .as_deref()
        .unwrap_or("?");
    let eye_color = flow
        .create_buffer
        .appearance_eye_color
        .as_deref()
        .unwrap_or("?");
    let skin_tone = flow
        .create_buffer
        .appearance_skin_tone
        .as_deref()
        .unwrap_or("?");

    lines.push(format!("  Deity:      {deity_display}"));
    lines.push(format!("  Age:        {age_display}"));
    lines.push(format!(
        "  Appearance: Height: {height_display}, Weight: {weight_display}, Build: {build_display}"
    ));
    lines.push(format!(
        "              Hair: {hair_style} ({hair_color}), Eyes: {eye_color}, Skin: {skin_tone}"
    ));
    lines.push(String::new());
    lines.push(format!("  STR: {str}   DEX: {dex}   INT: {int}"));
    lines.push(format!("  WIS: {wis}   CON: {con}   CHA: {cha}"));
    lines.push(String::new());
    lines.push(format!(
        "  Gold:  {}g {}s {}c {}p",
        wallet.gold, wallet.silver, wallet.copper, wallet.platinum
    ));
    if !description.is_empty() {
        lines.push(format!(
            "  Desc: {}",
            description.lines().next().unwrap_or("")
        ));
        if description.lines().count() > 1 {
            lines.push("         ...".to_string());
        }
    }
    if let Some(r) = race {
        if !r.racial_abilities.is_empty() {
            lines.push(format!("  Racial:     {}", r.racial_abilities.join(", ")));
        }
    }
    if let Some(c) = class {
        let mut skill_list: Vec<String> = Vec::new();
        for auto in &c.auto_skills {
            let name = templates
                .get_skill(auto)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| auto.clone());
            skill_list.push(name);
        }
        for selected in &flow.create_buffer.selected_skills {
            if !c.auto_skills.contains(selected) {
                let name = templates
                    .get_skill(selected)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| selected.clone());
                skill_list.push(name);
            }
        }
        if !skill_list.is_empty() {
            lines.push(format!("  Skills:     {}", skill_list.join(", ")));
        }
        if !c.starting_items.is_empty() {
            lines.push(format!("  Equipment:  {}", c.starting_items.join(", ")));
        }
    }
    lines.push(String::new());
    lines.push("Accept this character? (y/n)".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Spawn Selection
// ---------------------------------------------------------------------------

/// Return the spawn-selection prompt as a vector of output lines.
pub fn show_spawn_prompt(flow: &LoginFlow, templates: &TemplateRegistry) -> Vec<String> {
    let mut lines = Vec::new();

    let race_id = flow.create_buffer.race.as_deref().unwrap_or("unknown");
    let class_id = flow.create_buffer.class.as_deref().unwrap_or("unknown");
    let alignment = flow
        .create_buffer
        .alignment
        .as_deref()
        .unwrap_or("true_neutral");

    let available = templates.available_spawns(race_id, class_id, alignment);

    lines.push(String::new());
    lines.push("--- Choose Your Starting Location ---".to_string());

    if available.is_empty() {
        lines.push(
            "No spawn points are configured. You will appear in the Void until a starting location becomes available."
                .to_string(),
        );
        lines.push("Press enter to continue.".to_string());
        return lines;
    }

    for (i, (area_id, spawn)) in available.iter().enumerate() {
        let area_name = templates
            .get_area(area_id)
            .map(|a| a.name.as_str())
            .unwrap_or(area_id);
        lines.push(format!(
            "{}. {} — {} ({})",
            i + 1,
            spawn.label,
            spawn.description,
            area_name
        ));
    }

    lines.push(format!(
        "Pick a starting location by number (1-{}):",
        available.len()
    ));
    lines
}

// ---------------------------------------------------------------------------
// WHO list
// ---------------------------------------------------------------------------

/// Return a list of online players visible to an observer of `observer_access`, sorted by name.
pub fn list_who_for(
    world: &World,
    registry: &ConnectionRegistry,
    observer_access: oxide_core::AccessLevel,
) -> Vec<String> {
    list_who_for_observer(world, registry, observer_access, false)
}

/// Return a list of online players visible to an observer, honoring Admin `HolyLight`
/// (which reveals even other Admins using `wizin 4`).
pub fn list_who_for_observer(
    world: &World,
    registry: &ConnectionRegistry,
    observer_access: oxide_core::AccessLevel,
    observer_has_holylight: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut entries: Vec<(String, String)> = Vec::new();

    for entity in registry.connected_entities() {
        let entity = oxide_core::resolve_original_entity(world, entity);
        let wizin = world
            .query_one::<&oxide_core::Wizin>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|w| w.0))
            .unwrap_or(0);
        if !oxide_core::can_see_wizin(world, observer_access, observer_has_holylight, entity) {
            continue;
        }

        let Some(name) = world
            .query_one::<&Name>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
        else {
            continue;
        };

        let level = world
            .query_one::<&oxide_core::Level>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|l| l.0));
        let race = world
            .query_one::<&oxide_core::Race>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()));
        let class_name = world
            .query_one::<&oxide_core::MultiClassInfo>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().filter(|mc| !mc.classes.is_empty()).map(|mc| {
                    mc.classes
                        .iter()
                        .map(|c| c.id.clone())
                        .collect::<Vec<_>>()
                        .join("/")
                })
            })
            .or_else(|| {
                world
                    .query_one::<&oxide_core::Class>(entity)
                    .ok()
                    .and_then(|mut q| q.get().map(|c| c.0.clone()))
            });

        let is_ghost = world
            .query_one::<&oxide_core::PlayerState>(entity)
            .ok()
            .and_then(|mut q| {
                q.get().map(|s| {
                    matches!(
                        s,
                        oxide_core::PlayerState::Dead
                            | oxide_core::PlayerState::Resting(oxide_core::RestState::Dead)
                    )
                })
            })
            .unwrap_or(false);

        let mut info_parts = Vec::new();
        if let Some(lv) = level {
            info_parts.push(format!("Lv {lv}"));
        }
        if let Some(r) = race {
            info_parts.push(r);
        }
        if let Some(c) = class_name {
            info_parts.push(c);
        }

        let mut tags = String::new();
        if !info_parts.is_empty() {
            tags.push_str(&format!("[{}] ", info_parts.join(" ")));
        }
        let mut suffixes = String::new();
        if wizin > 0 {
            suffixes.push_str(" [Wizin]");
        }
        if is_ghost {
            suffixes.push_str(" [Ghost]");
        }

        entries.push((name.to_lowercase(), format!("  {tags}{name}{suffixes}")));
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));

    lines.push(String::new());
    if entries.is_empty() {
        lines.push("No one else is online.".to_string());
        return lines;
    }

    lines.push(format!("Players online ({}):", entries.len()));
    for (_, line) in entries {
        lines.push(line);
    }
    lines.push(String::new());
    lines
}

/// Return a list of online players as output lines (filtering out hidden staff).
pub fn list_who(world: &World, registry: &ConnectionRegistry) -> Vec<String> {
    list_who_for(world, registry, oxide_core::AccessLevel::Player)
}

// ---------------------------------------------------------------------------
// Deity & Appearance Wizard Prompts
// ---------------------------------------------------------------------------

pub fn show_character_deity_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("--- Choose a Deity ---".to_string());
    if options.is_empty() {
        lines.push("No deities are available.".to_string());
        return lines;
    }
    for (i, deity_id) in options.iter().enumerate() {
        if let Some(t) = templates.and_then(|reg| reg.deities.get(deity_id)) {
            lines.push(format!("{}. {} - {}", i + 1, t.name, t.description));
            lines.push(format!("    Symbol:   {}", t.symbol));
            if let Some(ref align) = t.alignment {
                lines.push(format!("    Alignment: {}", align));
            }
            if !t.domains.is_empty() {
                lines.push(format!("    Domains:   {}", t.domains.join(", ")));
            }
        } else {
            lines.push(format!("{}. {}", i + 1, deity_id));
        }
    }
    lines.push(String::new());

    let class_policy = flow
        .create_buffer
        .class
        .as_deref()
        .and_then(|c_id| templates.and_then(|t| t.get_class(c_id)))
        .map(|class| &class.deity_policy)
        .unwrap_or(&DeityPolicy::Any);

    match class_policy {
        DeityPolicy::Any | DeityPolicy::None => {
            lines.push("Pick a deity by number, type the name, or type 'none':".to_string());
        }
        _ => {
            lines.push("Pick a deity by number or type the name:".to_string());
        }
    }
    lines
}

pub fn show_appearance_height_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    let race_bounds = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| &r.appearance_bounds);

    if let Some(bounds) = race_bounds {
        lines.push(format!(
            "Enter height in inches (allowed range: {} to {}):",
            bounds.height_min, bounds.height_max
        ));
    } else {
        lines.push("Enter height in inches:".to_string());
    }
    lines
}

pub fn show_appearance_weight_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    let race_bounds = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| &r.appearance_bounds);

    if let Some(bounds) = race_bounds {
        lines.push(format!(
            "Enter weight in pounds (allowed range: {} to {}):",
            bounds.weight_min, bounds.weight_max
        ));
    } else {
        lines.push("Enter weight in pounds:".to_string());
    }
    lines
}

pub fn show_appearance_build_prompt(_flow: &LoginFlow, options: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("--- Choose a Build ---".to_string());
    for (i, build) in options.iter().enumerate() {
        lines.push(format!("{}. {}", i + 1, build));
    }
    lines.push(String::new());
    lines.push("Pick a build by number or type the name:".to_string());
    lines
}

pub fn show_appearance_hair_color_prompt(_flow: &LoginFlow, options: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("--- Choose a Hair Color ---".to_string());
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("{}. {}", i + 1, opt));
    }
    lines.push(String::new());
    lines.push("Pick a hair color by number or type the name:".to_string());
    lines
}

pub fn show_appearance_hair_style_prompt() -> Vec<String> {
    vec![
        String::new(),
        "Enter hair style (e.g. short, long, curly, bald):".to_string(),
    ]
}

pub fn show_appearance_eye_color_prompt(_flow: &LoginFlow, options: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("--- Choose an Eye Color ---".to_string());
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("{}. {}", i + 1, opt));
    }
    lines.push(String::new());
    lines.push("Pick an eye color by number or type the name:".to_string());
    lines
}

pub fn show_appearance_skin_tone_prompt(_flow: &LoginFlow, options: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push("--- Choose a Skin Tone ---".to_string());
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("{}. {}", i + 1, opt));
    }
    lines.push(String::new());
    lines.push("Pick a skin tone by number or type the name:".to_string());
    lines
}

pub fn show_age_prompt(flow: &LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());
    let race = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)));

    if let Some(r) = race {
        lines.push(format!(
            "Enter age (default is {}, maximum is {}):",
            r.age_default, r.age_max
        ));
    } else {
        lines.push("Enter age:".to_string());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_menu_line() {
        let items = vec![
            "A Option".to_string(),
            "B Option".to_string(),
            "C Option".to_string(),
        ];

        // 1. Fits in a single line
        let lines = format_menu_line(&items, 80);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "A Option | B Option | C Option");

        // 2. Wraps at narrow width (fits 2 options)
        let lines = format_menu_line(&items, 20);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "A Option | B Option");
        assert_eq!(lines[1], "C Option");

        // 3. Wraps at extremely narrow width (1 option per line)
        let lines = format_menu_line(&items, 15);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "A Option");
        assert_eq!(lines[1], "B Option");
        assert_eq!(lines[2], "C Option");

        // 4. Wraps partially (fits 2 options)
        let lines = format_menu_line(&items, 25);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "A Option | B Option");
        assert_eq!(lines[1], "C Option");
    }

    #[test]
    fn test_phase6_list_who_for_filters_wizin_and_sorts() {
        let mut world = World::new();
        let mut reg = ConnectionRegistry::new();

        let (tx1, _rx1) = tokio::sync::mpsc::unbounded_channel();
        let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
        let (tx3, _rx3) = tokio::sync::mpsc::unbounded_channel();

        let zeta = world.spawn((
            Name::new("Zeta"),
            oxide_core::Level(5),
            oxide_core::Race("Elf".into()),
            oxide_core::Class("Mage".into()),
            oxide_core::PlayerState::Resting(oxide_core::RestState::Standing),
        ));
        let alpha = world.spawn((
            Name::new("Alpha"),
            oxide_core::Level(3),
            oxide_core::PlayerState::Dead,
        ));
        let hidden_admin = world.spawn((
            Name::new("HiddenAdmin"),
            oxide_core::Level(99),
            oxide_core::Wizin(oxide_core::AccessLevel::Admin as u8),
        ));

        reg.register(zeta, tx1);
        reg.register(alpha, tx2);
        reg.register(hidden_admin, tx3);

        // Player observer does not see HiddenAdmin in list or count
        let player_who = list_who_for(&world, &reg, oxide_core::AccessLevel::Player);
        assert!(player_who.iter().any(|l| l == "Players online (2):"));
        assert!(!player_who.iter().any(|l| l.contains("HiddenAdmin")));
        let alpha_idx = player_who.iter().position(|l| l.contains("Alpha")).unwrap();
        let zeta_idx = player_who.iter().position(|l| l.contains("Zeta")).unwrap();
        assert!(alpha_idx < zeta_idx);
        assert!(player_who[alpha_idx].contains("[Lv 3] Alpha [Ghost]"));
        assert!(player_who[zeta_idx].contains("[Lv 5 Elf Mage] Zeta"));

        // Admin observer without holylight does not see Wizin(4) HiddenAdmin
        let admin_who = list_who_for(&world, &reg, oxide_core::AccessLevel::Admin);
        assert!(admin_who.iter().any(|l| l == "Players online (2):"));
        assert!(!admin_who.iter().any(|l| l.contains("HiddenAdmin")));

        // Admin observer with holylight sees HiddenAdmin tagged [Wizin]
        let admin_hl_who =
            list_who_for_observer(&world, &reg, oxide_core::AccessLevel::Admin, true);
        assert!(admin_hl_who.iter().any(|l| l == "Players online (3):"));
        assert!(admin_hl_who
            .iter()
            .any(|l| l.contains("HiddenAdmin") && l.contains("[Wizin]")));
    }
}
