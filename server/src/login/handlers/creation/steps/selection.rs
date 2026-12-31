use tokio::sync::Mutex;

use oxide_core::templates::TemplateRegistry;
use oxide_core::{AccessLevel, Alignment, World};

use crate::login::prompt;
use crate::registry::ConnectionRegistry;

use super::super::super::super::LoginFlow;
use super::super::super::super::state::{
    ChangePasswordSubstate, CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::helpers::*;
use super::*;

fn cancel_creation(flow: &mut LoginFlow) -> Vec<String> {
    clear_create_buffer(flow);
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    vec!["Character creation cancelled.".to_string()]
}

fn return_to_confirm_state(flow: &mut LoginFlow) {
    flow.return_to_confirm = false;
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Confirm,
    ));
}

pub(super) fn transition_to_appearance_menu(flow: &mut LoginFlow) {
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceMenu,
    ));
}

pub(super) fn transition_to_description(flow: &mut LoginFlow) {
    let existing_lines = flow
        .create_buffer
        .description
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Description {
            lines: existing_lines,
            banner_shown: false,
        },
    ));
}

pub(super) fn transition_to_spawn(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let Some(t) = templates else {
        flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        return Vec::new();
    };
    let race_id = flow.create_buffer.race.as_deref().unwrap_or("unknown");
    let class_id = flow.create_buffer.class.as_deref().unwrap_or("unknown");
    let alignment = flow
        .create_buffer
        .alignment
        .as_deref()
        .unwrap_or("true_neutral");
    let available = t.available_spawns(race_id, class_id, alignment);
    if available.is_empty() {
        flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        return vec![
            "No starting locations are configured yet; you will start in the Void.".to_string(),
        ];
    }
    if available.len() == 1 && !flow.return_to_confirm {
        let (area_id, spawn) = available[0];
        flow.create_buffer.spawn_key = Some(format!("{area_id}:{}", spawn.room));
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        return vec![format!("Starting location set to: {}.", spawn.label)];
    }
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Spawn,
    ));
    Vec::new()
}

pub(crate) fn allowed_alignments_for_flow(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<&'static str> {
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

    Alignment::ALL
        .iter()
        .copied()
        .filter(|a| class_allowed.contains(a) && race_allowed.contains(a))
        .collect()
}

pub(super) fn transition_from_attributes(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let allowed = allowed_alignments_for_flow(flow, templates);
    if allowed.len() == 1 {
        let only = allowed[0];
        flow.create_buffer.alignment = Some(only.to_string());
        let mut lines = vec![format!(
            "Alignment set to: {} (only option for your race/class).",
            only.replace('_', " ")
        )];
        lines.extend(transition_to_deity(flow, templates));
        return lines;
    }
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Alignment,
    ));
    Vec::new()
}

fn start_character_creation(
    flow: &mut LoginFlow,
    account_id: i64,
    db_guard: &oxide_data::Database,
    char_count: usize,
) -> Vec<String> {
    let max_player_characters = oxide_core::game_rules().creation.max_characters_per_account;
    let is_staff = flow.account_access >= AccessLevel::Immortal
        || oxide_data::get_account_by_id(db_guard.conn(), account_id)
            .ok()
            .flatten()
            .is_some_and(|a| {
                matches!(
                    a.access_level.to_lowercase().as_str(),
                    "immortal" | "god" | "admin"
                )
            });
    if !is_staff && char_count >= max_player_characters {
        return vec![format!(
            "{{yellow}}You have reached the maximum of {max_player_characters} characters per account.{{/}}"
        )];
    }
    clear_create_buffer(flow);
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Name,
    ));
    vec!["{bold}{cyan}=== Create a New Character ==={/}".to_string()]
}

pub async fn handle_character_select_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &Mutex<World>,
    registry: &Mutex<ConnectionRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let trimmed = input.trim();

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("{red}Session error.{/} Please log in again.".to_string());
            flow.logout_to_username();
            return lines;
        }
    };

    let db_guard = db.lock().await;
    let chars = match oxide_data::get_characters_by_account(db_guard.conn(), account_id) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(account_id, error = %e, "Database error listing characters for account");
            lines.push(format!("{{red}}Database error: {e}{{/}}"));
            return lines;
        }
    };

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let cmd = parts.first().copied().unwrap_or("").to_ascii_lowercase();

    match cmd.as_str() {
        "c" | "create" => {
            let out = start_character_creation(flow, account_id, &db_guard, chars.len());
            drop(db_guard);
            lines.extend(out);
        }
        "y" | "yes" if chars.is_empty() => {
            let out = start_character_creation(flow, account_id, &db_guard, chars.len());
            drop(db_guard);
            lines.extend(out);
        }
        "who" => {
            drop(db_guard);
            let w = world.lock().await;
            let reg = registry.lock().await;
            let who_lines = prompt::list_who_for(&w, &reg, flow.account_access);
            for l in who_lines {
                lines.push(escape_tags(&l));
            }
        }
        "m" | "motd" => {
            drop(db_guard);
            if let Some(motd) = crate::get_motd() {
                lines.push("{bold}{cyan}=== Message of the Day ==={/}".to_string());
                lines.push(motd);
            } else {
                lines.push("No message of the day is currently set.".to_string());
            }
            lines.extend(crate::shutdown::pending_shutdown_warning_lines());
        }
        "p" | "password" => {
            drop(db_guard);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::Old,
            ));
        }
        "l" | "logout" => {
            drop(db_guard);
            flow.logout_to_username();
            lines.push("Logged out.".to_string());
        }
        "da" | "delaccount" => {
            drop(db_guard);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::AccountDeleteConfirm);
        }
        "h" | "help" | "?" => {
            drop(db_guard);
            lines.push("{bold}{cyan}=== Character Selection Commands ==={/}".to_string());
            lines.push("  <num> / play <num>   Enter the world with that character".to_string());
            lines.push("  c / create           Create a new character".to_string());
            lines.push("  d / delete <num>     Permanently delete a character".to_string());
            lines.push("  p / password         Change your account password".to_string());
            lines.push("  m / motd             View the message of the day".to_string());
            lines.push("  who                  List online players".to_string());
            lines.push("  l / logout           Log out to the username prompt".to_string());
            lines.push("  da / delaccount      Permanently delete your account".to_string());
            lines.push("  q / quit             Disconnect".to_string());
        }
        "q" | "quit" => {
            drop(db_guard);
            lines.push("Goodbye!".to_string());
            flow.disconnect_requested = true;
        }
        "d" | "del" | "delete" => {
            drop(db_guard);
            if chars.is_empty() {
                lines.push("You have no characters to delete.".to_string());
            } else if parts.len() < 2 {
                lines.push("{yellow}Usage:{/} delete <number> (e.g. 'd 1')".to_string());
            } else if let Ok(idx) = parts[1].parse::<usize>() {
                if idx == 0 || idx > chars.len() {
                    lines.push(
                        "{red}Invalid character selection.{/} Pick a number from the list."
                            .to_string(),
                    );
                } else {
                    let char_row = &chars[idx - 1];
                    flow.state = LoginState::CharacterSelect(
                        CharacterSelectSubstate::CharacterDeleteConfirm {
                            character_id: char_row.id,
                            name: std::sync::Arc::from(char_row.name.as_str()),
                        },
                    );
                }
            } else {
                lines.push("{yellow}Usage:{/} delete <number> (e.g. 'd 1')".to_string());
            }
        }
        "play" => {
            drop(db_guard);
            if chars.is_empty() {
                lines.push("You have no characters yet. Type 'c' to create one.".to_string());
            } else if let Some(idx) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) {
                lines
                    .extend(enter_character_by_index(flow, idx, &chars, db, world, registry).await);
            } else {
                lines.push("{yellow}Usage:{/} play <number> (or just type the number)".to_string());
            }
        }
        "" => {
            drop(db_guard);
        }
        _ => {
            drop(db_guard);
            if let Ok(idx) = trimmed.parse::<usize>() {
                if chars.is_empty() {
                    lines.push("You have no characters yet. Type 'c' to create one.".to_string());
                } else {
                    lines.extend(
                        enter_character_by_index(flow, idx, &chars, db, world, registry).await,
                    );
                }
            } else {
                lines.push(
                    "{yellow}Invalid input.{/} Pick a character number, or type 'help' for commands."
                        .to_string(),
                );
            }
        }
    }
    lines
}

async fn enter_character_by_index(
    flow: &mut LoginFlow,
    idx: usize,
    chars: &[oxide_data::CharacterRow],
    db: &Mutex<oxide_data::Database>,
    world: &Mutex<World>,
    registry: &Mutex<ConnectionRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    if idx == 0 || idx > chars.len() {
        lines.push(
            "{red}Invalid selection.{/} Pick a number from the list, or type 'c' to create a new character."
                .to_string(),
        );
        return lines;
    }

    if let Err(msg) = crate::login::handlers::auth::check_login_lockout(flow.account_access) {
        lines.push(msg);
        flow.disconnect_requested = true;
        return lines;
    }

    let char_row = chars[idx - 1].clone();
    // Character-level session takeover: if this exact character is already
    // online (e.g., Imm+ logged in on multiple clients), disconnect the old
    // session and await its cleanup before loading & spawning.
    let prev_session = {
        let mut reg = registry.lock().await;
        reg.take_character_session(char_row.entity_id)
    };
    if let Some(old) = prev_session {
        tracing::info!(
            character = %char_row.name,
            old_conn_id = %old.conn_id,
            "Character session replaced by new login"
        );
        let _ = old.tx.send(
            b"\x00\xFFCLOSE:Your character has been logged in from another location.".to_vec(),
        );
        let mut rx = old.cleanup_done;
        if tokio::time::timeout(std::time::Duration::from_secs(3), rx.wait_for(|&done| done))
            .await
            .is_err()
        {
            tracing::warn!(
                character = %char_row.name,
                old_conn_id = %old.conn_id,
                "Timed out waiting for replaced character session cleanup"
            );
        }
        lines.push(format!(
            "Previous session for {} disconnected.",
            escape_tags(&char_row.name)
        ));
    }

    let mut w = world.lock().await;
    let linkdead_ent = w
        .query::<(
            oxide_core::Entity,
            (&oxide_core::DbId, &oxide_core::Linkdead),
        )>()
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
        tracing::info!(
            character = %char_row.name,
            entity_id = char_row.entity_id,
            "Player reconnected to linkdead character"
        );
        lines.push(format!(
            "{{green}}Reconnecting to your body as {}...{{/}}",
            escape_tags(&char_row.name)
        ));
    } else {
        lines.extend(load_character(flow, &mut w, &char_row, db).await);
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
    templates: Option<&TemplateRegistry>,
    world: &Mutex<World>,
) -> Vec<String> {
    let name = input.trim();
    let lower = name.to_ascii_lowercase();
    if lower == "cancel" || lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
            return Vec::new();
        }
        return cancel_creation(flow);
    }

    if !is_valid_character_name(name) {
        return vec![
            "{red}Invalid name.{/} Use 3-16 letters, hyphens, or apostrophes (must start and end with a letter, no consecutive punctuation)."
                .to_string(),
        ];
    }

    // Check reserved names (configured TOML + auto-extracted templates + dynamic script commands).
    let is_reserved_template = match templates {
        Some(t) => t.is_reserved_character_name(name, flow.account_access),
        None => oxide_core::templates::is_builtin_reserved_name(name, flow.account_access),
    };
    if is_reserved_template || crate::server::is_registered_command_name(name) {
        return vec![
            "{red}That name is reserved and cannot be used.{/} Please choose another.".to_string(),
        ];
    }

    // Check live contextual entity commands registered on rooms/mobs/items by scripts.
    {
        let w = world.lock().await;
        let hits_entity_cmd = w.query::<&oxide_core::EntityCommands>().iter().any(|ec| {
            ec.commands
                .iter()
                .any(|c| c.command_name.eq_ignore_ascii_case(name))
        });
        if hits_entity_cmd {
            return vec![
                "{red}That name is reserved and cannot be used.{/} Please choose another."
                    .to_string(),
            ];
        }
    }

    let db = match db {
        Some(d) => d,
        None => return Vec::new(),
    };

    let existing = {
        let db_guard = db.lock().await;
        match oxide_data::get_character_by_name(db_guard.conn(), name) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!(character = %name, error = %e, "Database error checking character name availability");
                return vec![format!("{{red}}Database error: {e}{{/}}")];
            }
        }
    };

    if existing.is_some() {
        return vec!["{red}That name is already taken.{/} Please choose another.".to_string()];
    }

    flow.create_buffer.name = Some(name.to_string());
    if flow.return_to_confirm {
        return_to_confirm_state(flow);
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Race(Vec::new()),
        ));
    }
    Vec::new()
}

pub fn handle_character_create_race_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    if lower == "cancel" {
        return cancel_creation(flow);
    }
    if lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
        }
        return Vec::new();
    }

    let ordered_races = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Race(ids),
        )) => ids.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return vec!["{red}Session error. Returning to name step.{/}".to_string()];
        }
    };

    if lower == "info" {
        return vec!["{yellow}Usage:{/} info <number or race name>".to_string()];
    }

    if let Some(target) = lower.strip_prefix("info ") {
        let race_id = match resolve_id_by_index_or_trie(target.trim(), &ordered_races, |id| {
            templates
                .and_then(|t| t.get_race(id))
                .map(|r| r.name.as_str())
        }) {
            oxide_core::trie::NameMatch::One(id) => id,
            oxide_core::trie::NameMatch::Ambiguous(ids) => {
                let names: Vec<String> = ids
                    .iter()
                    .map(|id| {
                        templates
                            .and_then(|t| t.get_race(id))
                            .map(|r| r.name.clone())
                            .unwrap_or_else(|| id.clone())
                    })
                    .collect();
                return vec![format_ambiguous("race", &names)];
            }
            oxide_core::trie::NameMatch::None => {
                return vec!["{red}Unknown race.{/} Use 'info <number or name>'.".to_string()];
            }
        };
        if let Some(race) = templates.and_then(|t| t.get_race(&race_id)) {
            let mut out = vec![
                format!("{{bold}}{{cyan}}{}{{/}}", race.name),
                format!("  {}", race.description),
            ];
            if let Some(apt) = describe_race_aptitudes(race) {
                out.push(format!("  {apt}"));
            }
            if !race.racial_abilities.is_empty() {
                let trait_names: Vec<String> = race
                    .racial_abilities
                    .iter()
                    .map(|ab| {
                        templates
                            .and_then(|t| t.get_passive(ab))
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| ab.replace('_', " "))
                    })
                    .collect();
                out.push(format!("  Traits: {}", trait_names.join(", ")));
            }
            if let Some(t) = templates {
                let classes: Vec<String> = t
                    .available_classes_for_race(&race_id)
                    .into_iter()
                    .map(|c| c.name.clone())
                    .collect();
                if !classes.is_empty() {
                    out.push(format!("  Classes: {}", classes.join(", ")));
                }
            }
            if !race.allowed_alignments.is_empty() {
                let aligns: Vec<String> = race
                    .allowed_alignments
                    .iter()
                    .map(|a| a.replace('_', " "))
                    .collect();
                out.push(format!("  Alignments: {}", aligns.join(", ")));
            }
            return out;
        }
        return vec!["No details available for that race.".to_string()];
    }

    let race_id = match resolve_id_by_index_or_trie(&lower, &ordered_races, |id| {
        templates
            .and_then(|t| t.get_race(id))
            .map(|r| r.name.as_str())
    }) {
        oxide_core::trie::NameMatch::One(id) => id,
        oxide_core::trie::NameMatch::Ambiguous(ids) => {
            let names: Vec<String> = ids
                .iter()
                .map(|id| {
                    templates
                        .and_then(|t| t.get_race(id))
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            return vec![format_ambiguous("race", &names)];
        }
        oxide_core::trie::NameMatch::None => {
            return vec![
                "{red}Invalid selection.{/} Pick a race by number or name, or type 'info <race>'."
                    .to_string(),
            ];
        }
    };

    // Guard against races that have zero non-prestige classes configured.
    if let Some(t) = templates
        && t.available_classes_for_race(&race_id).is_empty()
    {
        return vec![
            "{red}That race currently has no playable classes available.{/} Please pick another."
                .to_string(),
        ];
    }

    let changed = flow.create_buffer.race.as_deref() != Some(race_id.as_str());
    flow.create_buffer.race = Some(race_id.clone());

    if flow.return_to_confirm && !changed {
        return_to_confirm_state(flow);
        return Vec::new();
    }

    if flow.return_to_confirm && changed {
        // Re-validate downstream fields invalidated by the race change.
        if let Some(t) = templates {
            let class_ok = flow.create_buffer.class.as_deref().is_some_and(|cid| {
                t.available_classes_for_race(&race_id)
                    .iter()
                    .any(|c| c.id == cid)
            });
            if !class_ok {
                flow.create_buffer.class = None;
                flow.create_buffer.selected_skills.clear();
                flow.create_buffer.customize_skills = None;
                flow.create_buffer.selected_groups.clear();
                flow.create_buffer.selected_standalone_skills.clear();
                flow.create_buffer.creation_points_spent = 0;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Class(Vec::new()),
                ));
                return vec!["Race changed; please choose a compatible class.".to_string()];
            }
            let gender_ok = flow.create_buffer.gender.as_deref().is_some_and(|gid| {
                t.get_race(&race_id).is_some_and(|r| {
                    r.allowed_genders.is_empty() || r.allowed_genders.contains_key(gid)
                })
            });
            if !gender_ok {
                flow.create_buffer.gender = None;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Gender,
                ));
                return vec!["Race changed; please choose a compatible gender.".to_string()];
            }
            if let Some(r) = t.get_race(&race_id) {
                let b = &r.appearance_bounds;
                let (dh, dw, dbuild, dhs, dhc, dec, dst, dage) =
                    default_appearance_for_race(b, r.age_default);
                if let Some(h) = flow.create_buffer.appearance_height {
                    flow.create_buffer.appearance_height =
                        Some(h.clamp(b.height_min, b.height_max));
                } else {
                    flow.create_buffer.appearance_height = Some(dh);
                }
                if let Some(w) = flow.create_buffer.appearance_weight {
                    flow.create_buffer.appearance_weight =
                        Some(w.clamp(b.weight_min, b.weight_max));
                } else {
                    flow.create_buffer.appearance_weight = Some(dw);
                }
                if let Some(age) = flow.create_buffer.age {
                    flow.create_buffer.age = Some(age.clamp(r.effective_age_min(), r.age_max));
                } else {
                    flow.create_buffer.age = Some(dage);
                }
                if flow
                    .create_buffer
                    .appearance_build
                    .as_deref()
                    .is_some_and(|v| {
                        !b.allowed_builds.is_empty() && !b.allowed_builds.iter().any(|x| x == v)
                    })
                {
                    flow.create_buffer.appearance_build = Some(dbuild);
                }
                if flow
                    .create_buffer
                    .appearance_hair_style
                    .as_deref()
                    .is_some_and(|v| {
                        !b.allowed_hair_styles.is_empty()
                            && !b.allowed_hair_styles.iter().any(|x| x == v)
                    })
                {
                    flow.create_buffer.appearance_hair_style = Some(dhs);
                }
                if flow
                    .create_buffer
                    .appearance_hair_color
                    .as_deref()
                    .is_some_and(|v| {
                        v != "none"
                            && !b.allowed_hair_colors.is_empty()
                            && !b.allowed_hair_colors.iter().any(|x| x == v)
                    })
                {
                    flow.create_buffer.appearance_hair_color = Some(dhc);
                }
                if flow
                    .create_buffer
                    .appearance_eye_color
                    .as_deref()
                    .is_some_and(|v| {
                        !b.allowed_eye_colors.is_empty()
                            && !b.allowed_eye_colors.iter().any(|x| x == v)
                    })
                {
                    flow.create_buffer.appearance_eye_color = Some(dec);
                }
                if flow
                    .create_buffer
                    .appearance_skin_tone
                    .as_deref()
                    .is_some_and(|v| {
                        !b.allowed_skin_tones.is_empty()
                            && !b.allowed_skin_tones.iter().any(|x| x == v)
                    })
                {
                    flow.create_buffer.appearance_skin_tone = Some(dst);
                }
            }
            let allowed_aligns = allowed_alignments_for_flow(flow, Some(t));
            let align_ok = flow
                .create_buffer
                .alignment
                .as_deref()
                .is_some_and(|a| allowed_aligns.contains(&a));
            if !align_ok {
                flow.create_buffer.alignment = None;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Alignment,
                ));
                return vec!["Race changed; please choose a compatible alignment.".to_string()];
            }
        }
        return_to_confirm_state(flow);
        return vec!["Race updated.".to_string()];
    }

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Class(Vec::new()),
    ));
    Vec::new()
}

pub fn handle_character_create_class_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    if lower == "cancel" {
        return cancel_creation(flow);
    }
    if lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Race(Vec::new()),
            ));
        }
        return Vec::new();
    }

    let ordered_classes = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Class(ids),
        )) => ids.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return vec!["{red}Session error. Returning to name step.{/}".to_string()];
        }
    };

    if ordered_classes.is_empty() {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Race(Vec::new()),
        ));
        return vec![
            "{red}No classes available for that race.{/} Please choose another race.".to_string(),
        ];
    }

    if lower == "info" {
        return vec!["{yellow}Usage:{/} info <number or class name>".to_string()];
    }

    if let Some(target) = lower.strip_prefix("info ") {
        let class_id = match resolve_id_by_index_or_trie(target.trim(), &ordered_classes, |id| {
            templates
                .and_then(|t| t.get_class(id))
                .map(|c| c.name.as_str())
        }) {
            oxide_core::trie::NameMatch::One(id) => id,
            oxide_core::trie::NameMatch::Ambiguous(ids) => {
                let names: Vec<String> = ids
                    .iter()
                    .map(|id| {
                        templates
                            .and_then(|t| t.get_class(id))
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| id.clone())
                    })
                    .collect();
                return vec![format_ambiguous("class", &names)];
            }
            oxide_core::trie::NameMatch::None => {
                return vec!["{red}Unknown class.{/} Use 'info <number or name>'.".to_string()];
            }
        };
        if let Some(class) = templates.and_then(|t| t.get_class(&class_id)) {
            let mut out = vec![
                format!("{{bold}}{{cyan}}{}{{/}}", class.name),
                format!("  {}", class.description),
                format!("  Profile: {}", describe_class_profile(class)),
            ];
            let favored = favored_attributes_for_class(class);
            if !favored.is_empty() {
                out.push(format!("  Favored attributes: {}", favored.join(", ")));
            }
            if let Some(policy_desc) = describe_deity_policy(&class.deity_policy) {
                out.push(format!("  Faith: {policy_desc}"));
            }
            if !class.auto_skills.is_empty() {
                let names: Vec<String> = class
                    .auto_skills
                    .iter()
                    .map(|sid| {
                        templates
                            .and_then(|t| t.get_skill(sid))
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| sid.replace('_', " "))
                    })
                    .collect();
                out.push(format!("  Core abilities: {}", names.join(", ")));
            }
            if !class.allowed_alignments.is_empty() {
                let aligns: Vec<String> = class
                    .allowed_alignments
                    .iter()
                    .map(|a| a.replace('_', " "))
                    .collect();
                out.push(format!("  Alignments: {}", aligns.join(", ")));
            }
            return out;
        }
        return vec!["No details available for that class.".to_string()];
    }

    let class_id = match resolve_id_by_index_or_trie(&lower, &ordered_classes, |id| {
        templates
            .and_then(|t| t.get_class(id))
            .map(|c| c.name.as_str())
    }) {
        oxide_core::trie::NameMatch::One(id) => id,
        oxide_core::trie::NameMatch::Ambiguous(ids) => {
            let names: Vec<String> = ids
                .iter()
                .map(|id| {
                    templates
                        .and_then(|t| t.get_class(id))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            return vec![format_ambiguous("class", &names)];
        }
        oxide_core::trie::NameMatch::None => {
            return vec![
                "{red}Invalid selection.{/} Pick a class by number or name, or type 'info <class>'."
                    .to_string(),
            ];
        }
    };

    let changed = flow.create_buffer.class.as_deref() != Some(class_id.as_str());
    flow.create_buffer.class = Some(class_id.clone());

    if flow.return_to_confirm && !changed {
        return_to_confirm_state(flow);
        return Vec::new();
    }
    if flow.return_to_confirm && changed {
        flow.create_buffer.selected_skills.clear();
        flow.create_buffer.customize_skills = None;
        flow.create_buffer.selected_groups.clear();
        flow.create_buffer.selected_standalone_skills.clear();
        flow.create_buffer.creation_points_spent = 0;
        if let Some(t) = templates {
            let allowed_aligns = allowed_alignments_for_flow(flow, Some(t));
            let align_ok = flow
                .create_buffer
                .alignment
                .as_deref()
                .is_some_and(|a| allowed_aligns.contains(&a));
            if !align_ok {
                flow.create_buffer.alignment = None;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Alignment,
                ));
                return vec!["Class changed; please choose a compatible alignment.".to_string()];
            }
            let allowed_deities = get_allowed_deities(flow, Some(t));
            let deity_ok = match &flow.create_buffer.deity {
                Some(d) => allowed_deities.contains(d),
                None => {
                    matches!(
                        t.get_class(&class_id).map(|c| &c.deity_policy),
                        Some(
                            oxide_core::templates::DeityPolicy::Any
                                | oxide_core::templates::DeityPolicy::None
                        )
                    ) || allowed_deities.is_empty()
                }
            };
            if !deity_ok {
                flow.create_buffer.deity = None;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Deity(allowed_deities),
                ));
                return vec!["Class changed; please choose a compatible deity.".to_string()];
            }
        }
        return_to_confirm_state(flow);
        return vec![
            "Class updated. (Remember to review your skills with 'edit skills'.)".to_string(),
        ];
    }

    // Auto-skip gender if race defines 0 or 1 allowed gender.
    if let Some(race_id) = flow.create_buffer.race.as_deref() {
        let allowed_genders = templates
            .and_then(|t| t.get_race(race_id))
            .map(|r| r.allowed_genders.clone())
            .unwrap_or_default();
        if allowed_genders.is_empty() {
            flow.create_buffer.gender = Some("neutral".into());
            flow.create_buffer.pronoun_subject = Some("they".into());
            flow.create_buffer.pronoun_object = Some("them".into());
            flow.create_buffer.pronoun_possessive = Some("their".into());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                initial_attribute_substate(),
            ));
            return Vec::new();
        }
        if allowed_genders.len() == 1
            && let Some((gid, pronouns)) = allowed_genders.into_iter().next()
        {
            flow.create_buffer.gender = Some(gid.clone());
            flow.create_buffer.pronoun_subject = Some(pronouns.subject);
            flow.create_buffer.pronoun_object = Some(pronouns.object);
            flow.create_buffer.pronoun_possessive = Some(pronouns.possessive);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                initial_attribute_substate(),
            ));
            return vec![format!("Gender set to: {gid}.")];
        }
    }

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Gender,
    ));
    Vec::new()
}

// ---------------------------------------------------------------------------
// Character Creation: Gender (strictly from race template; auto pronouns)
// ---------------------------------------------------------------------------

pub fn handle_character_create_gender_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim().to_ascii_lowercase();
    if input == "cancel" {
        return cancel_creation(flow);
    }
    if input == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Class(Vec::new()),
            ));
        }
        return Vec::new();
    }

    let Some(race_id) = flow.create_buffer.race.as_deref() else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Name,
        ));
        return vec!["{red}Session error. Returning to name step.{/}".to_string()];
    };

    let allowed_genders = templates
        .and_then(|t| t.get_race(race_id))
        .map(|r| r.allowed_genders.clone())
        .unwrap_or_default();

    if allowed_genders.is_empty() {
        flow.create_buffer.gender = Some("neutral".into());
        flow.create_buffer.pronoun_subject = Some("they".into());
        flow.create_buffer.pronoun_object = Some("them".into());
        flow.create_buffer.pronoun_possessive = Some("their".into());
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                initial_attribute_substate(),
            ));
        }
        return Vec::new();
    }

    let mut gender_ids: Vec<String> = allowed_genders.keys().cloned().collect();
    gender_ids.sort();

    match match_option_index_or_trie(&input, &gender_ids) {
        oxide_core::trie::NameMatch::One(gender_id) => {
            flow.create_buffer.gender = Some(gender_id.clone());
            if let Some(pronouns) = allowed_genders.get(gender_id) {
                flow.create_buffer.pronoun_subject = Some(pronouns.subject.clone());
                flow.create_buffer.pronoun_object = Some(pronouns.object.clone());
                flow.create_buffer.pronoun_possessive = Some(pronouns.possessive.clone());
            }
            if flow.return_to_confirm {
                return_to_confirm_state(flow);
            } else {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    initial_attribute_substate(),
                ));
            }
            Vec::new()
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().cloned().collect();
            vec![format_ambiguous("gender", &labels)]
        }
        oxide_core::trie::NameMatch::None => {
            vec!["{red}Invalid selection.{/} Pick a gender by number or name.".to_string()]
        }
    }
}

// ---------------------------------------------------------------------------
// Alignment
// ---------------------------------------------------------------------------

fn parse_alignment_input(input: &str) -> oxide_core::trie::NameMatch<&'static str> {
    use oxide_core::trie::NameMatch;
    let lower = input.trim().to_ascii_lowercase().replace('-', "_");
    if let Ok(idx) = lower.parse::<usize>()
        && (1..=9).contains(&idx)
    {
        return NameMatch::One(Alignment::ALL[idx - 1]);
    }
    match lower.as_str() {
        "lg" | "lawful good" | "lawful_good" => return NameMatch::One("lawful_good"),
        "ng" | "neutral good" | "neutral_good" => return NameMatch::One("neutral_good"),
        "cg" | "chaotic good" | "chaotic_good" => return NameMatch::One("chaotic_good"),
        "ln" | "lawful neutral" | "lawful_neutral" => return NameMatch::One("lawful_neutral"),
        "tn" | "n" | "neutral" | "true neutral" | "true_neutral" => {
            return NameMatch::One("true_neutral");
        }
        "cn" | "chaotic neutral" | "chaotic_neutral" => return NameMatch::One("chaotic_neutral"),
        "le" | "lawful evil" | "lawful_evil" => return NameMatch::One("lawful_evil"),
        "ne" | "neutral evil" | "neutral_evil" => return NameMatch::One("neutral_evil"),
        "ce" | "chaotic evil" | "chaotic_evil" => return NameMatch::One("chaotic_evil"),
        _ => {}
    }
    let candidates: Vec<([String; 2], &'static str)> = Alignment::ALL
        .iter()
        .copied()
        .map(|a| ([a.to_string(), a.replace('_', " ")], a))
        .collect();
    oxide_core::trie::trie_match_name(input, candidates)
}

pub fn handle_alignment_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let lower = input.trim().to_ascii_lowercase();
    if lower == "cancel" {
        return cancel_creation(flow);
    }
    if lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPickMethod,
            ));
        }
        return Vec::new();
    }

    let alignment = match parse_alignment_input(input) {
        oxide_core::trie::NameMatch::One(a) => a,
        oxide_core::trie::NameMatch::Ambiguous(list) => {
            let labels: Vec<String> = list.into_iter().map(|a| a.replace('_', " ")).collect();
            return vec![format_ambiguous("alignment", &labels)];
        }
        oxide_core::trie::NameMatch::None => {
            return vec![
                "{red}Invalid selection.{/} Pick a number 1-9 or name (e.g. 'lg', 'true neutral')."
                    .to_string(),
            ];
        }
    };

    let allowed = allowed_alignments_for_flow(flow, templates);
    if !allowed.contains(&alignment) {
        return vec![format!(
            "{{red}}{} is not allowed for your race and class.{{/}} Pick an available alignment.",
            alignment.replace('_', " ")
        )];
    }

    flow.create_buffer.alignment = Some(alignment.to_string());
    if flow.return_to_confirm {
        // Re-validate deity if alignment changed
        if let Some(t) = templates {
            let allowed_deities = get_allowed_deities(flow, Some(t));
            if let Some(ref d) = flow.create_buffer.deity
                && !allowed_deities.contains(d)
            {
                flow.create_buffer.deity = None;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Deity(allowed_deities),
                ));
                return vec![
                    "Alignment changed; your previous deity is incompatible. Choose a new deity."
                        .to_string(),
                ];
            }
        }
        return_to_confirm_state(flow);
        return Vec::new();
    }

    transition_to_deity(flow, templates)
}

pub(super) fn get_allowed_deities(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut allowed = Vec::new();
    let Some(templates) = templates else {
        return allowed;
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
        if let oxide_core::templates::DeityPolicy::Subset(subset) = policy
            && !subset.contains(id)
        {
            continue;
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
    Vec::new()
}

pub(super) fn transition_from_deity(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) {
    let class = flow
        .create_buffer
        .class
        .as_deref()
        .and_then(|class_id| templates.and_then(|t| t.get_class(class_id)));
    if class.is_some_and(|c| c.uses_skill_groups()) {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillCustomizeChoice,
        ));
        return;
    }
    let has_pool = class.is_some_and(|c| !c.skill_pool.is_empty() && c.starting_skill_slots > 0);

    if let Some(c) = class.filter(|_| has_pool) {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillSelection {
                pool: c.skill_pool.clone(),
                selected: flow.create_buffer.selected_skills.clone(),
                slots: c.starting_skill_slots,
            },
        ));
    } else {
        transition_to_appearance_menu(flow);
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
    let input = input.trim();
    let input_lower = input.to_ascii_lowercase();
    if input_lower == "cancel" {
        return cancel_creation(flow);
    }
    if input_lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Alignment,
            ));
        }
        return Vec::new();
    }

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Deity(opts),
        )) => opts.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return vec!["{red}Session error. Returning to name step.{/}".to_string()];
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
            if flow.return_to_confirm {
                return_to_confirm_state(flow);
            } else {
                transition_from_deity(flow, templates);
            }
            return Vec::new();
        }
        return vec![
            "{red}Your class requires you to choose a deity.{/} 'none' is not allowed.".to_string(),
        ];
    }

    match resolve_id_by_index_or_trie(&input_lower, &options, |id| {
        templates
            .and_then(|t| t.deities.get(id))
            .map(|d| d.name.as_str())
    }) {
        oxide_core::trie::NameMatch::One(deity_id) => {
            flow.create_buffer.deity = Some(deity_id);
            if flow.return_to_confirm {
                return_to_confirm_state(flow);
            } else {
                transition_from_deity(flow, templates);
            }
            Vec::new()
        }
        oxide_core::trie::NameMatch::Ambiguous(ids) => {
            let names: Vec<String> = ids
                .iter()
                .map(|id| {
                    templates
                        .and_then(|t| t.deities.get(id))
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            vec![format_ambiguous("deity", &names)]
        }
        oxide_core::trie::NameMatch::None => {
            vec![format!(
                "{{red}}'{}' is not a valid deity option.{{/}}",
                escape_tags(input)
            )]
        }
    }
}

pub fn handle_spawn_select_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "cancel" {
        return cancel_creation(flow);
    }
    if lower == "back" {
        if flow.return_to_confirm {
            return_to_confirm_state(flow);
        } else {
            transition_to_description(flow);
        }
        return Vec::new();
    }

    let Some(templates) = templates else {
        flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());
        return_to_confirm_state(flow);
        return Vec::new();
    };

    let Some(race_id) = flow.create_buffer.race.as_deref() else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Name,
        ));
        return vec!["{red}Session error. Returning to name step.{/}".to_string()];
    };
    let Some(class_id) = flow.create_buffer.class.as_deref() else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Name,
        ));
        return vec!["{red}Session error. Returning to name step.{/}".to_string()];
    };

    let alignment = flow
        .create_buffer
        .alignment
        .as_deref()
        .unwrap_or("true_neutral");
    let available = templates.available_spawns(race_id, class_id, alignment);

    if available.is_empty() {
        flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());
        return_to_confirm_state(flow);
        return vec![
            "No spawn points are configured. You will appear in the Void until a starting location becomes available."
                .to_string(),
        ];
    }

    if let Ok(idx) = trimmed.parse::<usize>()
        && idx > 0
        && idx <= available.len()
    {
        let (area_id, spawn) = available[idx - 1];
        flow.create_buffer.spawn_key = Some(format!("{area_id}:{}", spawn.room));
        return_to_confirm_state(flow);
        return Vec::new();
    }

    match oxide_core::trie::trie_match_name(
        trimmed,
        available.iter().map(|(area_id, spawn)| {
            (
                [spawn.label.as_str(), spawn.room.as_str()],
                (*area_id, *spawn),
            )
        }),
    ) {
        oxide_core::trie::NameMatch::One((area_id, spawn)) => {
            flow.create_buffer.spawn_key = Some(format!("{area_id}:{}", spawn.room));
            return_to_confirm_state(flow);
            Vec::new()
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().map(|(_, s)| s.label.clone()).collect();
            vec![format_ambiguous("starting location", &labels)]
        }
        oxide_core::trie::NameMatch::None => {
            vec![
                "{red}Invalid selection.{/} Pick a starting location by number or name."
                    .to_string(),
            ]
        }
    }
}
