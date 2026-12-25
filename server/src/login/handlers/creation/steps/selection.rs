use tokio::sync::Mutex;

use oxide_core::templates::TemplateRegistry;
use oxide_core::{Alignment, World};

use crate::login::prompt;
use crate::registry::ConnectionRegistry;

use super::super::super::super::state::{
    ChangePasswordSubstate, CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
    LoginSubstate,
};
use super::super::super::super::LoginFlow;
use super::super::helpers::*;
use super::*;

pub async fn handle_character_select_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &Mutex<World>,
    registry: &Mutex<ConnectionRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("Session error. Please log in again.".to_string());
            flow.state = LoginState::Login(LoginSubstate::Username);
            return lines;
        }
    };

    let db_guard = db.lock().await;
    let chars = match oxide_data::get_characters_by_account(db_guard.conn(), account_id) {
        Ok(c) => c,
        Err(e) => {
            lines.push(format!("DB error: {e}"));
            return lines;
        }
    };

    if chars.is_empty() {
        if flow.create_dismissed {
            drop(db_guard);
            match input.to_lowercase().as_str() {
                "c" => {
                    clear_create_buffer(flow);
                    lines.push(String::new());
                    lines.push("--- Create a New Character ---".to_string());
                    flow.state = LoginState::CharacterSelect(
                        CharacterSelectSubstate::CharacterCreate(CharacterCreateSubstate::Name),
                    );
                }
                "who" => {
                    let w = world.lock().await;
                    let reg = registry.lock().await;
                    lines.extend(prompt::list_who(&w, &reg));
                }
                "p" => {
                    flow.echo_on = true;
                    flow.state = LoginState::CharacterSelect(
                        CharacterSelectSubstate::ChangePassword(ChangePasswordSubstate::Old),
                    );
                }
                "da" => {
                    flow.echo_on = true;
                    flow.state =
                        LoginState::CharacterSelect(CharacterSelectSubstate::AccountDeleteConfirm);
                }
                "d" | "del" | "delete" => {
                    lines.push("You have no characters to delete.".to_string());
                }
                "q" | "quit" => {
                    lines.push("Goodbye!".to_string());
                    flow.disconnect_requested = true;
                }
                _ => {
                    lines.push(
                        "Type 'c' to create a character, 'p' to change password, 'da' to delete account, 'who' to see who's online, or 'q' to quit.".to_string(),
                    );
                }
            }
            return lines;
        }

        drop(db_guard);
        match input.to_lowercase().as_str() {
            "y" | "yes" | "c" => {
                clear_create_buffer(flow);
                lines.push(String::new());
                lines.push("--- Create a New Character ---".to_string());
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Name,
                ));
            }
            "n" | "no" => {
                flow.create_dismissed = true;
            }
            "who" => {
                let w = world.lock().await;
                let reg = registry.lock().await;
                lines.extend(prompt::list_who(&w, &reg));
            }
            "p" => {
                flow.echo_on = true;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                    ChangePasswordSubstate::Old,
                ));
            }
            "da" => {
                flow.echo_on = true;
                flow.state =
                    LoginState::CharacterSelect(CharacterSelectSubstate::AccountDeleteConfirm);
            }
            "q" | "quit" => {
                lines.push("Goodbye!".to_string());
                flow.disconnect_requested = true;
            }
            _ => {
                lines.push("You have no characters yet. Create one now? (y/n)".to_string());
            }
        }
        return lines;
    }

    let trimmed = input.trim();
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let cmd = parts.first().copied().unwrap_or("");

    match cmd.to_lowercase().as_str() {
        "c" => {
            const MAX_PLAYER_CHARACTERS: usize = 10;
            let access_level = oxide_data::get_account_by_id(db_guard.conn(), account_id)
                .ok()
                .flatten()
                .map(|a| a.access_level)
                .unwrap_or_default();
            let is_staff = matches!(
                access_level.to_lowercase().as_str(),
                "immortal" | "god" | "admin"
            );
            drop(db_guard);
            if !is_staff && chars.len() >= MAX_PLAYER_CHARACTERS {
                lines.push(format!(
                    "You have reached the maximum of {MAX_PLAYER_CHARACTERS} characters per account."
                ));
                return lines;
            }
            clear_create_buffer(flow);
            lines.push(String::new());
            lines.push("--- Create a New Character ---".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
        }
        "who" => {
            drop(db_guard);
            let w = world.lock().await;
            let reg = registry.lock().await;
            lines.extend(prompt::list_who(&w, &reg));
        }
        "p" => {
            drop(db_guard);
            flow.echo_on = true;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::Old,
            ));
        }
        "da" => {
            drop(db_guard);
            flow.echo_on = true;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::AccountDeleteConfirm);
        }
        "q" | "quit" => {
            drop(db_guard);
            lines.push("Goodbye!".to_string());
            flow.disconnect_requested = true;
        }
        "d" | "del" | "delete" => {
            if parts.len() < 2 {
                drop(db_guard);
                lines.push(
                    "Usage: d [number] (e.g., d 1 to delete the first character)".to_string(),
                );
            } else if let Ok(idx) = parts[1].parse::<usize>() {
                if idx == 0 || idx > chars.len() {
                    drop(db_guard);
                    lines.push(
                        "Invalid character selection. Pick a number from the list.".to_string(),
                    );
                } else {
                    let char_row = &chars[idx - 1];
                    let char_id = char_row.id;
                    let name = std::sync::Arc::from(char_row.name.as_str());
                    drop(db_guard);
                    flow.state = LoginState::CharacterSelect(
                        CharacterSelectSubstate::CharacterDeleteConfirm {
                            character_id: char_id,
                            name,
                        },
                    );
                }
            } else {
                drop(db_guard);
                lines.push("Invalid character number. Usage: d [number] (e.g., d 1)".to_string());
            }
        }
        _ => {
            if let Ok(idx) = trimmed.parse::<usize>() {
                if idx == 0 || idx > chars.len() {
                    drop(db_guard);
                    lines.push("Invalid selection. Pick a number from the list, or type 'c' to create a new character.".to_string());
                } else {
                    let char_row = chars[idx - 1].clone();
                    drop(db_guard);
                    // Character-level session takeover: if this exact character is already
                    // online (e.g., Imm+ logged in on multiple clients), disconnect the old
                    // session and await its cleanup before loading & spawning.
                    let prev_session = {
                        let mut reg = registry.lock().await;
                        reg.take_character_session(char_row.entity_id)
                    };
                    if let Some(old) = prev_session {
                        let _ = old.tx.send(
                            b"\x00\xFFCLOSE:Your character has been logged in from another location."
                                .to_vec(),
                        );
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(3),
                            old.cleanup_done.notified(),
                        )
                        .await;
                        lines.push(format!(
                            "Previous session for {} disconnected.",
                            char_row.name
                        ));
                    }
                    let mut w = world.lock().await;
                    let linkdead_ent = w
                        .query::<(&oxide_core::DbId, &oxide_core::Linkdead)>()
                        .iter()
                        .find_map(|(ent, (db_id, _))| {
                            if db_id.0 == char_row.entity_id {
                                Some(ent)
                            } else {
                                None
                            }
                        });
                    if let Some(existing_ent) = linkdead_ent {
                        let _ = w.remove_one::<oxide_core::Linkdead>(existing_ent);
                        flow.entity = Some(existing_ent);
                        flow.entity_just_spawned = true;
                        flow.state = LoginState::Playing;
                        lines.push(format!("Reconnecting to your body as {}...", char_row.name));
                    } else {
                        lines.extend(load_character(flow, &mut w, &char_row, db).await);
                    }
                }
            } else {
                drop(db_guard);
                lines.push(
                    "Invalid input. Choose a character number, or enter a menu option.".to_string(),
                );
            }
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Character Creation: Name, Race, Class
// ---------------------------------------------------------------------------

pub async fn handle_character_create_name_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let name = input.trim();
    if !is_valid_character_name(name) {
        lines.push("Invalid name. Use 3-16 letters, hyphens, or apostrophes.".to_string());
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    let db_guard = db.lock().await;
    let existing = match oxide_data::get_character_by_name(db_guard.conn(), name) {
        Ok(e) => e,
        Err(e) => {
            lines.push(format!("DB error: {e}"));
            return lines;
        }
    };
    drop(db_guard);

    if existing.is_some() {
        lines.push("That name is already taken. Please choose another.".to_string());
        return lines;
    }

    flow.create_buffer.name = Some(name.to_string());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Race(Vec::new()),
    ));
    lines
}

pub fn handle_character_create_race_state(
    flow: &mut LoginFlow,
    input: &str,
    _templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    let ordered_races = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Race(ids),
        )) => ids.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    match input.parse::<usize>() {
        Ok(idx) if idx > 0 && idx <= ordered_races.len() => {
            let race_id = ordered_races[idx - 1].clone();
            flow.create_buffer.race = Some(race_id);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Class(Vec::new()),
            ));
        }
        _ => {
            lines.push("Invalid selection.".to_string());
        }
    }
    lines
}

pub fn handle_character_create_class_state(
    flow: &mut LoginFlow,
    input: &str,
    _templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    let ordered_classes = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Class(ids),
        )) => ids.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    match input.parse::<usize>() {
        Ok(idx) if idx > 0 && idx <= ordered_classes.len() => {
            let class_id = ordered_classes[idx - 1].clone();
            flow.create_buffer.class = Some(class_id);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Gender,
            ));
        }
        _ => {
            lines.push("Invalid selection.".to_string());
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Character Creation: Gender
// ---------------------------------------------------------------------------

pub fn handle_character_create_gender_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim().to_lowercase();

    let race_id = match flow.create_buffer.race.as_deref() {
        Some(r) => r,
        None => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let allowed_genders = templates
        .and_then(|t| t.get_race(race_id))
        .map(|r| &r.allowed_genders)
        .cloned()
        .unwrap_or_default();

    // Parse input: number, or "other:<subject>/<object>/<possessive>"
    let mut gender_ids: Vec<String> = allowed_genders.keys().cloned().collect();
    gender_ids.sort();

    // Handle "other" input — requires pronoun specification
    if input.starts_with("other:") || input.starts_with("custom:") {
        let pronoun_str = input.split(':').nth(1).unwrap_or("");
        let parts: Vec<&str> = pronoun_str.split('/').collect();
        if parts.len() != 3 {
            lines.push("Invalid format. Use: other:subject/object/possessive".to_string());
            return lines;
        }
        let subject = parts[0].trim();
        let object = parts[1].trim();
        let possessive = parts[2].trim();
        if subject.is_empty() || object.is_empty() || possessive.is_empty() {
            lines.push("Pronouns must not be empty.".to_string());
            return lines;
        }
        flow.create_buffer.gender = Some("other".into());
        flow.create_buffer.pronoun_subject = Some(subject.into());
        flow.create_buffer.pronoun_object = Some(object.into());
        flow.create_buffer.pronoun_possessive = Some(possessive.into());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPickMethod,
        ));
        return lines;
    }

    // Number selection for standard genders
    if let Ok(idx) = input.parse::<usize>() {
        if idx > 0 && idx <= gender_ids.len() {
            let gender_id = gender_ids[idx - 1].clone();
            if gender_id == "other" {
                lines.push("Enter pronouns using: other:subject/object/possessive".to_string());
                return lines;
            }
            flow.create_buffer.gender = Some(gender_id.clone());
            // Look up pronouns from template, or use defaults
            if let Some(pronouns) = allowed_genders.get(&gender_id) {
                flow.create_buffer.pronoun_subject = Some(pronouns.subject.clone());
                flow.create_buffer.pronoun_object = Some(pronouns.object.clone());
                flow.create_buffer.pronoun_possessive = Some(pronouns.possessive.clone());
            }
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPickMethod,
            ));
            return lines;
        }
    }

    lines.push("Invalid selection.".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Attribute Method Selection
// ---------------------------------------------------------------------------

pub fn handle_alignment_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    let idx: usize = match input.parse() {
        Ok(i) if (1..=9).contains(&i) => i,
        _ => {
            lines.push("Invalid selection. Pick a number 1-9.".to_string());
            return lines;
        }
    };

    let alignment = Alignment::ALL[idx - 1];

    if let Some(templates) = templates {
        // Check class alignment restrictions
        if let Some(class_id) = flow.create_buffer.class.as_deref() {
            if let Some(class) = templates.get_class(class_id) {
                if !class.allowed_alignments.is_empty()
                    && !class.allowed_alignments.iter().any(|a| a == alignment)
                {
                    lines.push(format!(
                        "{} is not allowed for {}. Pick a valid alignment.",
                        alignment, class.name
                    ));
                    return lines;
                }
            }
        }

        // Check race alignment restrictions
        if let Some(race_id) = flow.create_buffer.race.as_deref() {
            if let Some(race) = templates.get_race(race_id) {
                if !race.allowed_alignments.is_empty()
                    && !race.allowed_alignments.iter().any(|a| a == alignment)
                {
                    lines.push(format!(
                        "{} is not allowed for {}. Pick a valid alignment.",
                        alignment, race.name
                    ));
                    return lines;
                }
            }
        }
    }

    flow.create_buffer.alignment = Some(alignment.to_string());
    lines.extend(transition_to_deity(flow, templates));
    lines
}

pub(super) fn get_allowed_deities(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut allowed = Vec::new();
    let templates = match templates {
        Some(t) => t,
        None => return allowed,
    };

    let race_id = flow.create_buffer.race.as_deref().unwrap_or("");
    let class_id = flow.create_buffer.class.as_deref().unwrap_or("");
    let alignment_str = flow.create_buffer.alignment.as_deref().unwrap_or("");

    let class = templates.get_class(class_id);
    let policy = class
        .map(|c| &c.deity_policy)
        .unwrap_or(&oxide_core::templates::DeityPolicy::Any);

    if matches!(policy, oxide_core::templates::DeityPolicy::None) {
        return allowed;
    }

    for (id, deity) in &templates.deities {
        if let oxide_core::templates::DeityPolicy::Subset(subset) = policy {
            if !subset.contains(id) {
                continue;
            }
        }
        if !deity.allowed_classes.is_empty()
            && !deity.allowed_classes.contains(&class_id.to_string())
        {
            continue;
        }
        if !deity.allowed_races.is_empty() && !deity.allowed_races.contains(&race_id.to_string()) {
            continue;
        }
        if !deity.allowed_alignments.is_empty()
            && !deity
                .allowed_alignments
                .contains(&alignment_str.to_string())
        {
            continue;
        }
        allowed.push(id.clone());
    }

    allowed.sort();
    allowed
}

pub(super) fn transition_to_deity(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let lines = Vec::new();
    let class_id = flow.create_buffer.class.as_deref().unwrap_or("");
    let class_policy = templates
        .and_then(|t| t.get_class(class_id))
        .map(|c| &c.deity_policy)
        .unwrap_or(&oxide_core::templates::DeityPolicy::Any);

    if matches!(class_policy, oxide_core::templates::DeityPolicy::None) {
        flow.create_buffer.deity = None;
        transition_from_deity(flow, templates);
    } else {
        let options = get_allowed_deities(flow, templates);
        if options.is_empty() {
            flow.create_buffer.deity = None;
            transition_from_deity(flow, templates);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Deity(options),
            ));
        }
    }
    lines
}

pub(super) fn transition_from_deity(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) {
    let class = flow
        .create_buffer
        .class
        .as_deref()
        .and_then(|class_id| templates.and_then(|t| t.get_class(class_id)));
    let has_pool = class.map(|c| !c.skill_pool.is_empty()).unwrap_or(false);

    if let Some(c) = class.filter(|_| has_pool) {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillSelection {
                pool: c.skill_pool.clone(),
                selected: Vec::new(),
                slots: c.starting_skill_slots,
            },
        ));
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHeight,
        ));
    }
}

pub(super) fn get_race_appearance_bounds(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> oxide_core::templates::AppearanceBounds {
    let race_id = flow.create_buffer.race.as_deref().unwrap_or("");
    templates
        .and_then(|t| t.get_race(race_id))
        .map(|r| r.appearance_bounds.clone())
        .unwrap_or_default()
}

pub fn handle_character_create_deity_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let input_lower = input.to_lowercase();

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Deity(opts),
        )) => opts.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let class_id = flow.create_buffer.class.as_deref().unwrap_or("");
    let class_policy = templates
        .and_then(|t| t.get_class(class_id))
        .map(|c| &c.deity_policy)
        .unwrap_or(&oxide_core::templates::DeityPolicy::Any);

    if input_lower == "none" {
        if matches!(
            class_policy,
            oxide_core::templates::DeityPolicy::Any | oxide_core::templates::DeityPolicy::None
        ) {
            flow.create_buffer.deity = None;
            transition_from_deity(flow, templates);
            return lines;
        } else {
            lines.push(
                "Your class requires you to choose a deity. 'none' is not allowed.".to_string(),
            );
            return lines;
        }
    }

    let matched_deity = if let Ok(idx) = input_lower.parse::<usize>() {
        if idx > 0 && idx <= options.len() {
            Some(&options[idx - 1])
        } else {
            None
        }
    } else {
        options.iter().find(|d| {
            d.to_lowercase() == input_lower
                || templates
                    .and_then(|t| t.deities.get(*d))
                    .map(|deity| deity.name.to_lowercase() == input_lower)
                    .unwrap_or(false)
        })
    };

    if let Some(deity_id) = matched_deity {
        flow.create_buffer.deity = Some(deity_id.clone());
        transition_from_deity(flow, templates);
    } else {
        lines.push(format!("'{}' is not a valid deity option.", input));
    }
    lines
}

pub fn handle_spawn_select_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let templates = match templates {
        Some(t) => t,
        None => {
            lines.push("No spawn points available.".to_string());
            return lines;
        }
    };

    let race_id = match flow.create_buffer.race.as_deref() {
        Some(r) => r,
        None => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let class_id = match flow.create_buffer.class.as_deref() {
        Some(c) => c,
        None => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let alignment = flow
        .create_buffer
        .alignment
        .as_deref()
        .unwrap_or("true_neutral");
    let available = templates.available_spawns(race_id, class_id, alignment);
    let input = input.trim();

    if available.is_empty() {
        // No configured spawns: land the character in the Void, which always
        // exists and keeps the character contained until an imm rescues them
        // or content adds a starting location.
        lines.push(
            "No spawn points are configured. You will appear in the Void until a starting location becomes available."
                .to_string(),
        );
        flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        return lines;
    }

    match input.parse::<usize>() {
        Ok(idx) if idx > 0 && idx <= available.len() => {
            let (area_id, spawn) = available[idx - 1];
            let spawn_key = format!("{}:{}", area_id, spawn.room);
            flow.create_buffer.spawn_key = Some(spawn_key);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Confirm,
            ));
        }
        _ => {
            lines.push("Invalid selection.".to_string());
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Confirm
// ---------------------------------------------------------------------------
