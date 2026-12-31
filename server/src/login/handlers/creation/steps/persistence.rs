use tokio::sync::Mutex;

use oxide_core::templates::TemplateRegistry;
use oxide_core::{
    Alignment, Class, CombatStats, DbId, Description, Equipment, Experience, Gender, Health,
    Inventory, LastActivity, Level, Mana, Name, Player, PlayerState, Position, PracticePoints,
    Race, RecallRoom, Stamina, Wallet, World,
};

use super::super::super::super::LoginFlow;
use super::super::super::super::state::{
    CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::helpers::*;
use super::*;

pub async fn handle_character_create_confirm_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &mut World,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "y" | "yes" | "accept" => finalize_character(flow, db, world, templates).await,
        "n" | "no" | "cancel" => {
            clear_create_buffer(flow);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            vec!["Character creation cancelled.".to_string()]
        }
        "e" | "edit" => vec![
            "{yellow}Edit which section?{/} e <name|race|class|gender|stats|alignment|deity|skills|appearance|desc|spawn}"
                .to_string(),
        ],
        _ => {
            let target = lower
                .strip_prefix("edit ")
                .or_else(|| lower.strip_prefix("e "))
                .map(str::trim);
            let Some(field) = target else {
                return vec![
                    "{yellow}Type 'y' to create, 'e <section>' to edit, or 'n' to cancel.{/}"
                        .to_string(),
                ];
            };
            jump_to_edit_section(flow, field, templates)
        }
    }
}

fn jump_to_edit_section(
    flow: &mut LoginFlow,
    field: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    const SECTIONS: &[(&[&str], &str)] = &[
        (&["name"], "name"),
        (&["race"], "race"),
        (&["class"], "class"),
        (&["gender", "pronouns"], "gender"),
        (&["stats", "attributes", "attr"], "stats"),
        (&["alignment", "align"], "alignment"),
        (&["deity", "god", "faith"], "deity"),
        (&["skills", "skill"], "skills"),
        (&["appearance", "look", "age"], "appearance"),
        (&["desc", "description"], "desc"),
        (&["spawn", "location", "start"], "spawn"),
    ];

    let matched = match oxide_core::trie::trie_match_name(
        field,
        SECTIONS.iter().map(|&(keys, canon)| (keys, canon)),
    ) {
        oxide_core::trie::NameMatch::One(canon) => canon,
        oxide_core::trie::NameMatch::Ambiguous(items) => {
            flow.return_to_confirm = false;
            let labels: Vec<String> = items.into_iter().map(str::to_string).collect();
            return vec![format_ambiguous("section", &labels)];
        }
        oxide_core::trie::NameMatch::None => {
            flow.return_to_confirm = false;
            return vec![
                "{red}Unknown section.{/} Choose: name, race, class, gender, stats, alignment, deity, skills, appearance, desc, spawn."
                    .to_string(),
            ];
        }
    };

    flow.return_to_confirm = true;
    match matched {
        "name" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
        }
        "race" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Race(Vec::new()),
            ));
        }
        "class" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Class(Vec::new()),
            ));
        }
        "gender" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Gender,
            ));
        }
        "stats" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPickMethod,
            ));
        }
        "alignment" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Alignment,
            ));
        }
        "deity" => {
            let options = get_allowed_deities(flow, templates);
            if options.is_empty() {
                flow.return_to_confirm = false;
                return vec![
                    "No deities are available for your race, class, and alignment.".to_string(),
                ];
            }
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Deity(options),
            ));
        }
        "skills" => {
            let class = flow
                .create_buffer
                .class
                .as_deref()
                .and_then(|cid| templates.and_then(|t| t.get_class(cid)));
            if class.is_some_and(|c| c.uses_skill_groups()) {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::SkillCustomizeChoice,
                ));
            } else if let Some(c) =
                class.filter(|c| !c.skill_pool.is_empty() && c.starting_skill_slots > 0)
            {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::SkillSelection {
                        pool: c.skill_pool.clone(),
                        selected: flow.create_buffer.selected_skills.clone(),
                        slots: c.starting_skill_slots,
                    },
                ));
            } else {
                flow.return_to_confirm = false;
                return vec!["Your class has no optional starting skills to choose.".to_string()];
            }
        }
        "appearance" => {
            transition_to_appearance_menu(flow);
        }
        "desc" => {
            transition_to_description(flow);
        }
        "spawn" => {
            return transition_to_spawn(flow, templates);
        }
        _ => {
            flow.return_to_confirm = false;
            return vec![
                "{red}Unknown section.{/} Choose: name, race, class, gender, stats, alignment, deity, skills, appearance, desc, spawn."
                    .to_string(),
            ];
        }
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Character creation finalisation
// ---------------------------------------------------------------------------

fn check_session<T>(
    value: Option<T>,
    label: &str,
    lines: &mut Vec<String>,
    flow: &mut LoginFlow,
) -> Option<T> {
    match value {
        Some(v) => Some(v),
        None => {
            lines.push(format!("Session error: no {label}. Starting over."));
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            None
        }
    }
}

async fn finalize_character(
    flow: &mut LoginFlow,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &mut World,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();

    let name = match check_session(flow.create_buffer.name.clone(), "name", &mut lines, flow) {
        Some(n) => n,
        None => return lines,
    };
    let race_id = match check_session(flow.create_buffer.race.clone(), "race", &mut lines, flow) {
        Some(r) => r,
        None => return lines,
    };
    let class_id = match check_session(flow.create_buffer.class.clone(), "class", &mut lines, flow)
    {
        Some(c) => c,
        None => return lines,
    };
    let player_base_attrs = match check_session(
        flow.create_buffer.attributes.clone(),
        "attributes",
        &mut lines,
        flow,
    ) {
        Some(a) => a,
        None => return lines,
    };
    let alignment = match check_session(
        flow.create_buffer.alignment.clone(),
        "alignment",
        &mut lines,
        flow,
    ) {
        Some(a) => a,
        None => return lines,
    };
    let description = flow.create_buffer.description.clone().unwrap_or_default();
    let spawn_key = match check_session(
        flow.create_buffer.spawn_key.clone(),
        "spawn location",
        &mut lines,
        flow,
    ) {
        Some(s) => s,
        None => return lines,
    };
    let account_id = match check_session(flow.account_id, "account", &mut lines, flow) {
        Some(id) => id,
        None => return lines,
    };

    let db_con = match db {
        Some(d) => d,
        None => {
            lines.push("Server error: database unavailable.".to_string());
            return lines;
        }
    };

    let (attrs, hp, mut skills) =
        compute_final_attributes(templates, &race_id, &class_id, &player_base_attrs);
    let mana = Mana::from_formula(1, attrs.intelligence as u16, attrs.wisdom as u16);
    let stamina = Stamina::from_formula(1, attrs.strength as u16, attrs.dexterity as u16);
    let class = templates.and_then(|t| t.get_class(&class_id));
    let mut learned_groups = oxide_core::LearnedGroups::new();
    if let (Some(c), Some(t)) = (class, templates) {
        if c.uses_skill_groups() {
            let chosen_groups: Vec<String> = if flow.create_buffer.customize_skills == Some(true) {
                flow.create_buffer.selected_groups.clone()
            } else {
                c.default_groups.clone()
            };
            let chosen_standalone: Vec<String> =
                if flow.create_buffer.customize_skills == Some(true) {
                    flow.create_buffer.selected_standalone_skills.clone()
                } else {
                    c.default_skills.clone()
                };
            for g in &c.base_groups {
                learned_groups.add_group(g.clone());
            }
            for g in &chosen_groups {
                learned_groups.add_group(g.clone());
            }
            for s in &chosen_standalone {
                learned_groups.add_standalone(s.clone());
            }
            learned_groups.creation_points = if flow.create_buffer.customize_skills == Some(true) {
                flow.create_buffer.creation_points_spent
            } else {
                oxide_core::calculate_creation_cp(t, &class_id, &chosen_groups, &chosen_standalone)
            };
            let initial = oxide_core::initial_skills_for_groups(
                t,
                &class_id,
                &c.base_groups,
                &chosen_groups,
                &chosen_standalone,
                1,
            );
            for (skill_id, rank) in initial {
                let existing = skills.rank(&skill_id);
                if rank > existing {
                    skills.set_rank(&skill_id, rank);
                }
            }
        } else {
            for skill_id in &flow.create_buffer.selected_skills {
                skills.grant(skill_id);
            }
        }
    } else {
        for skill_id in &flow.create_buffer.selected_skills {
            skills.grant(skill_id);
        }
    }
    let starting_gold = class_starting_gold(templates, &class_id);
    let combat_stats = if let Some(c) = class {
        c.calculate_combat_stats(1)
    } else {
        CombatStats::default()
    };

    let room_entity = match templates.and_then(|t| t.find_room_by_key(world, &spawn_key)) {
        Some(r) => r,
        // The Void is not content-backed, so resolve it directly.
        None if spawn_key == oxide_core::VOID_ROOM_KEY => oxide_core::ensure_void_room(world),
        None => {
            lines.push("Error: The selected starting room could not be found. Please select a starting location again.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Spawn,
            ));
            return lines;
        }
    };

    let db_guard = db_con.lock().await;

    let race_defaults = {
        let bounds = get_race_appearance_bounds(flow, templates);
        let age_default = templates
            .and_then(|t| t.get_race(&race_id))
            .map(|r| r.age_default)
            .unwrap_or(20);
        default_appearance_for_race(&bounds, age_default)
    };
    let (def_h, def_w, def_build, def_hs, def_hc, def_ec, def_st, def_age) = race_defaults;

    let appearance = oxide_core::Appearance {
        height: flow.create_buffer.appearance_height.unwrap_or(def_h),
        weight: flow.create_buffer.appearance_weight.unwrap_or(def_w),
        build: flow
            .create_buffer
            .appearance_build
            .clone()
            .unwrap_or(def_build),
        hair_color: flow
            .create_buffer
            .appearance_hair_color
            .clone()
            .unwrap_or(def_hc),
        hair_style: flow
            .create_buffer
            .appearance_hair_style
            .clone()
            .unwrap_or(def_hs),
        eye_color: flow
            .create_buffer
            .appearance_eye_color
            .clone()
            .unwrap_or(def_ec),
        skin_tone: flow
            .create_buffer
            .appearance_skin_tone
            .clone()
            .unwrap_or(def_st),
    };

    let age = flow.create_buffer.age.unwrap_or(def_age) as i32;
    let gender_id = flow
        .create_buffer
        .gender
        .clone()
        .unwrap_or_else(|| "neutral".into());
    let pronoun_s = flow
        .create_buffer
        .pronoun_subject
        .clone()
        .unwrap_or_else(|| "they".into());
    let pronoun_o = flow
        .create_buffer
        .pronoun_object
        .clone()
        .unwrap_or_else(|| "them".into());
    let pronoun_p = flow
        .create_buffer
        .pronoun_possessive
        .clone()
        .unwrap_or_else(|| "their".into());

    let screen_width = if flow.client_screen_width > 0 {
        flow.client_screen_width
    } else {
        80
    };
    let tx_result = db_guard.with_transaction(|conn_db| {
        let max_player_characters = oxide_core::game_rules().creation.max_characters_per_account;
        let access_level = oxide_data::get_account_by_id(conn_db, account_id)?
            .map(|a| a.access_level)
            .unwrap_or_else(|| "player".to_string());
        let is_staff = matches!(
            access_level.to_lowercase().as_str(),
            "immortal" | "god" | "admin"
        );
        if !is_staff {
            let count = oxide_data::get_characters_by_account(conn_db, account_id)?.len();
            if count >= max_player_characters {
                return Err(oxide_data::DbError::InvalidParameterName(format!(
                    "MAX_CHARACTERS:{max_player_characters}"
                )));
            }
        }
        let rules = oxide_core::game_rules();
        let entity_id = oxide_data::insert_entity(conn_db, "player")?;
        oxide_data::save_player_component(conn_db, entity_id, account_id, None, screen_width)?;
        oxide_data::save_practice_points(
            conn_db,
            entity_id,
            rules.progression.starting_practice_points as i64,
        )?;
        oxide_data::save_train_points(
            conn_db,
            entity_id,
            rules.progression.starting_train_points as i64,
        )?;
        oxide_data::save_attributes_component(
            conn_db,
            entity_id,
            &oxide_data::AttributesRow {
                strength: attrs.strength,
                dexterity: attrs.dexterity,
                intelligence: attrs.intelligence,
                wisdom: attrs.wisdom,
                constitution: attrs.constitution,
                charisma: attrs.charisma,
            },
        )?;
        oxide_data::save_health_component(conn_db, entity_id, hp, hp)?;
        oxide_data::save_mana_component(
            conn_db,
            entity_id,
            mana.current as i32,
            Some(mana.max as i32),
        )?;
        oxide_data::save_stamina_component(
            conn_db,
            entity_id,
            stamina.current as i32,
            Some(stamina.max as i32),
        )?;
        oxide_data::save_level_component(conn_db, entity_id, 1)?;
        oxide_data::save_experience_component(conn_db, entity_id, 0)?;
        oxide_data::save_combat_stats_component(
            conn_db,
            entity_id,
            combat_stats.base_attack_bonus,
            combat_stats.fort_save,
            combat_stats.ref_save,
            combat_stats.will_save,
        )?;
        oxide_data::save_alignment_component(conn_db, entity_id, &alignment)?;
        if !description.is_empty() {
            oxide_data::save_description_component(conn_db, entity_id, &description)?;
        }
        oxide_data::save_golds_component(
            conn_db,
            entity_id,
            starting_gold.copper as i64,
            starting_gold.silver as i64,
            starting_gold.gold as i64,
            starting_gold.platinum as i64,
        )?;
        oxide_data::save_skills(conn_db, entity_id, &skills.skills)?;
        if !learned_groups.is_empty()
            && let Ok(json) = serde_json::to_string(&learned_groups)
        {
            oxide_data::save_learned_groups_component(conn_db, entity_id, &json)?;
        }
        oxide_data::save_appearance_component(conn_db, entity_id, &appearance)?;
        oxide_data::save_age_component(conn_db, entity_id, age)?;
        if let Some(ref deity_id) = flow.create_buffer.deity {
            oxide_data::save_deity_component(conn_db, entity_id, deity_id)?;
        }
        let char_id = oxide_data::create_character(
            conn_db,
            &oxide_data::CreateCharacterParams {
                account_id,
                name: name.clone(),
                race: race_id.clone(),
                class: class_id.clone(),
                entity_id,
                spawn_key: Some(spawn_key.clone()),
                current_room_key: None,
            },
        )?;
        oxide_data::update_character_recall_room_key(conn_db, entity_id, &spawn_key)?;
        oxide_data::update_character_gender(
            conn_db, char_id, &gender_id, &pronoun_s, &pronoun_o, &pronoun_p,
        )?;
        Ok((entity_id, access_level))
    });

    let (entity_id, access_level) = match tx_result {
        Ok(res) => res,
        Err(e) if oxide_data::is_unique_constraint_error(&e) => {
            lines.push(
                "{red}Someone just took that character name!{/} Please choose another name:"
                    .to_string(),
            );
            flow.return_to_confirm = true;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
        Err(oxide_data::DbError::InvalidParameterName(ref msg))
            if msg.starts_with("MAX_CHARACTERS:") =>
        {
            lines.push(
                "{red}You have reached the maximum number of characters per account.{/}"
                    .to_string(),
            );
            clear_create_buffer(flow);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
        Err(e) => {
            tracing::error!(
                account_id,
                character = %name,
                error = %e,
                "Failed to create character in database"
            );
            lines.push(format!("{{red}}Error creating character: {e}{{/}}"));
            return lines;
        }
    };

    tracing::info!(
        account_id,
        entity_id,
        character = %name,
        race = %race_id,
        class = %class_id,
        "Created new character"
    );

    let level_enum = match access_level.to_lowercase().as_str() {
        "builder" => oxide_core::AccessLevel::Builder,
        "immortal" => oxide_core::AccessLevel::Immortal,
        "god" => oxide_core::AccessLevel::God,
        "admin" => oxide_core::AccessLevel::Admin,
        _ => oxide_core::AccessLevel::Player,
    };

    drop(db_guard);

    if let Err(msg) = crate::login::handlers::auth::check_login_lockout(level_enum) {
        clear_create_buffer(flow);
        lines.push(format!(
            "{{green}}Character '{}' has been created and saved!{{/}}",
            escape_tags(&name)
        ));
        lines.push(msg);
        flow.disconnect_requested = true;
        return lines;
    }

    let player = world.spawn((
        Position::new(room_entity),
        Name::new(name.clone()),
        Player::new(account_id),
        Race(race_id.clone()),
        Class(class_id.clone()),
        Gender::new(
            gender_id.clone(),
            pronoun_s.clone(),
            pronoun_o.clone(),
            pronoun_p.clone(),
        ),
        attrs,
        Health::new(hp),
        mana,
        stamina,
        Level::default(),
        Experience::default(),
        RecallRoom(room_entity),
        PlayerState::default(),
        level_enum,
    ));

    if level_enum > oxide_core::AccessLevel::Player {
        let _ = world.insert(player, (oxide_core::Immortal,));
    }

    let age_comp = oxide_core::Age(age as u16);
    let deity_comp = oxide_core::Deity(flow.create_buffer.deity.clone());
    let mut multiclass_info = oxide_core::MultiClassInfo::default();
    multiclass_info.add_class(class_id.clone(), 1, true);

    let rules = oxide_core::game_rules();
    let _ = world.insert(
        player,
        (
            skills,
            DbId::new(entity_id),
            Alignment(alignment),
            Description(description),
            starting_gold,
            oxide_core::BankAccount::default(),
            Inventory::new(),
            Equipment::new(),
            oxide_core::PracticePoints(rules.progression.starting_practice_points),
            oxide_core::TrainPoints(rules.progression.starting_train_points),
            combat_stats,
            appearance,
            age_comp,
            deity_comp,
        ),
    );
    let _ = world.insert(
        player,
        (
            oxide_core::QuestLog::default(),
            oxide_core::FactionStanding::default(),
            oxide_core::LearnedRecipes::default(),
            learned_groups,
            multiclass_info,
            LastActivity(std::time::Instant::now()),
        ),
    );

    if let Some(templates) = templates {
        let unarmed = templates
            .get_race(&race_id)
            .and_then(|r| r.unarmed_attack.as_ref())
            .map(oxide_core::UnarmedAttack::from_def)
            .unwrap_or_default();
        let _ = world.insert(player, (unarmed,));
        oxide_core::systems::passive::apply_all_passives(world, player, templates);
    }

    if let (Some(class), Some(t)) = (class, templates) {
        let _ = oxide_core::spawn_class_starting_items(world, player, &class.id, t);
    }

    flow.entity = Some(player);
    flow.entity_just_spawned = true;
    clear_create_buffer(flow);

    lines.push(String::new());
    lines.push(format!(
        "{{green}}Welcome, {}! Your adventure begins.{{/}}",
        escape_tags(&name)
    ));
    flow.state = LoginState::Playing;
    lines
}

// ---------------------------------------------------------------------------
// Load an existing character
// ---------------------------------------------------------------------------

pub async fn load_character(
    flow: &mut LoginFlow,
    world: &mut World,
    char_row: &oxide_data::CharacterRow,
    db: &Mutex<oxide_data::Database>,
) -> Vec<String> {
    let mut lines = Vec::new();

    let entity_id = char_row.entity_id;
    let already_in_world = world
        .query::<(&oxide_core::Player, &DbId)>()
        .iter()
        .any(|(_, db_id)| db_id.0 == entity_id);
    if already_in_world {
        lines.push("That character is already logged in. Please try again shortly.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    let db_guard = db.lock().await;
    let conn_db = db_guard.conn();

    let attrs = oxide_data::load_attributes_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|a| {
            oxide_core::Attributes::new(
                a.strength,
                a.dexterity,
                a.intelligence,
                a.wisdom,
                a.constitution,
                a.charisma,
            )
        })
        .unwrap_or_default();

    let hp = oxide_data::load_health_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|(current, max)| Health { current, max })
        .unwrap_or_else(|| Health::new(20));

    let mana = {
        let level = oxide_data::load_level_component(conn_db, entity_id)
            .ok()
            .flatten()
            .unwrap_or(1);
        let formula_max =
            Mana::from_formula(level as u16, attrs.intelligence as u16, attrs.wisdom as u16).max;
        let (current, max) = match oxide_data::load_mana_component(conn_db, entity_id)
            .ok()
            .flatten()
        {
            Some((cur, Some(m))) => {
                let max = m.max(0) as u16;
                (cur.clamp(0, max as i32) as u16, max)
            }
            Some((cur, None)) => (cur.clamp(0, formula_max as i32) as u16, formula_max),
            None => (formula_max, formula_max),
        };
        Mana { current, max }
    };

    let stamina = {
        let level = oxide_data::load_level_component(conn_db, entity_id)
            .ok()
            .flatten()
            .unwrap_or(1);
        let formula_max =
            Stamina::from_formula(level as u16, attrs.strength as u16, attrs.dexterity as u16).max;
        let (current, max) = match oxide_data::load_stamina_component(conn_db, entity_id)
            .ok()
            .flatten()
        {
            Some((cur, Some(m))) => {
                let max = m.max(0) as u16;
                (cur.clamp(0, max as i32) as u16, max)
            }
            Some((cur, None)) => (cur.clamp(0, formula_max as i32) as u16, formula_max),
            None => (formula_max, formula_max),
        };
        Stamina { current, max }
    };

    if oxide_data::load_mana_component(conn_db, entity_id)
        .ok()
        .flatten()
        .is_none()
    {
        let _ = oxide_data::save_mana_component(
            conn_db,
            entity_id,
            mana.current as i32,
            Some(mana.max as i32),
        );
    }
    if oxide_data::load_stamina_component(conn_db, entity_id)
        .ok()
        .flatten()
        .is_none()
    {
        let _ = oxide_data::save_stamina_component(
            conn_db,
            entity_id,
            stamina.current as i32,
            Some(stamina.max as i32),
        );
    }

    let level = oxide_data::load_level_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|l| Level(l as u8))
        .unwrap_or_default();

    let xp = oxide_data::load_experience_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|x| Experience(x as u64))
        .unwrap_or_default();

    let alignment = oxide_data::load_alignment_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(Alignment)
        .unwrap_or_default();

    let description = oxide_data::load_description_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(Description)
        .unwrap_or_default();

    let (prompt, screen_width) = oxide_data::load_player_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|(_, prompt, width)| (prompt, width))
        .unwrap_or_else(|| (None, 80));

    let practice_points = oxide_data::load_practice_points(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|p| p as u32)
        .unwrap_or(0);
    let train_points = oxide_data::load_train_points(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|p| p as u32)
        .unwrap_or(0);

    let combat_stats = oxide_data::load_combat_stats_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|(bab, fort, ref_save, will)| CombatStats {
            base_attack_bonus: bab,
            fort_save: fort,
            ref_save,
            will_save: will,
        })
        .unwrap_or_else(|| {
            let c_id = &char_row.class;
            if let Some(t) = crate::get_templates()
                && let Some(class_template) = t.get_class(c_id)
            {
                return class_template.calculate_combat_stats(level.0);
            }
            CombatStats::default()
        });

    tracing::debug!(
        entity_id,
        prompt = ?prompt,
        "load_character: loaded prompt from DB"
    );

    let mut player_comp = Player::new(char_row.account_id);
    player_comp.prompt = prompt;
    player_comp.screen_width = screen_width;

    let gold = oxide_data::load_golds_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|(copper, silver, gold, platinum)| {
            Wallet::new(copper as u64, silver as u64, gold as u64, platinum as u64)
        })
        .unwrap_or_default();

    let bank_account = oxide_core::BankAccount(
        oxide_data::load_bank_account_component(conn_db, entity_id)
            .ok()
            .flatten()
            .map(|g| g as u64)
            .unwrap_or(0),
    );

    let skills_map = oxide_data::load_skills(conn_db, entity_id)
        .ok()
        .unwrap_or_default();
    let mut skills = oxide_core::LearnedSkills::new();
    for (skill_id, rank) in skills_map {
        skills.set_rank(&skill_id, rank);
    }

    let quest_log = oxide_data::load_quest_log_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|json| {
            serde_json::from_str::<oxide_core::QuestLog>(&json).unwrap_or_else(|e| {
                tracing::warn!(
                    entity_id,
                    component = "quest_log",
                    error = %e,
                    "Failed to deserialize character component JSON; using default"
                );
                oxide_core::QuestLog::default()
            })
        })
        .unwrap_or_default();

    let faction_standing = oxide_data::load_faction_standing_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|json| {
            serde_json::from_str::<oxide_core::FactionStanding>(&json).unwrap_or_else(|e| {
                tracing::warn!(
                    entity_id,
                    component = "faction_standing",
                    error = %e,
                    "Failed to deserialize character component JSON; using default"
                );
                oxide_core::FactionStanding::default()
            })
        })
        .unwrap_or_default();

    let learned_recipes = oxide_data::load_learned_recipes_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|json| {
            serde_json::from_str::<oxide_core::LearnedRecipes>(&json).unwrap_or_else(|e| {
                tracing::warn!(
                    entity_id,
                    component = "learned_recipes",
                    error = %e,
                    "Failed to deserialize character component JSON; using default"
                );
                oxide_core::LearnedRecipes::default()
            })
        })
        .unwrap_or_default();

    let learned_groups = oxide_data::load_learned_groups_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|json| {
            serde_json::from_str::<oxide_core::LearnedGroups>(&json).unwrap_or_else(|e| {
                tracing::warn!(
                    entity_id,
                    component = "learned_groups",
                    error = %e,
                    "Failed to deserialize character component JSON; using default"
                );
                oxide_core::LearnedGroups::default()
            })
        })
        .unwrap_or_default();

    let multiclass_json = oxide_data::load_multiclass_component(conn_db, entity_id)
        .ok()
        .flatten();
    let multiclass_info = multiclass_json
        .map(|json| {
            serde_json::from_str::<oxide_core::MultiClassInfo>(&json).unwrap_or_else(|e| {
                tracing::warn!(
                    entity_id,
                    component = "multiclass_info",
                    error = %e,
                    "Failed to deserialize character component JSON; using default"
                );
                oxide_core::MultiClassInfo::default()
            })
        })
        .unwrap_or_else(|| {
            let mut mc = oxide_core::MultiClassInfo::default();
            mc.add_class(char_row.class.clone(), char_row.level as u8, true);
            mc
        });

    let inv_rows = oxide_data::load_inventory(conn_db, entity_id).unwrap_or_default();
    let mut inventory = oxide_core::Inventory::new();
    if let Some(ref templates) = crate::get_templates() {
        for (item_db_id, _) in inv_rows {
            if let Ok(Some(template_id)) = oxide_data::load_item_component(conn_db, item_db_id) {
                if let Some(item_tmpl) = templates.get_item(&template_id) {
                    let item_entity =
                        spawn_loaded_item(world, &db_guard, item_db_id, item_tmpl, templates, 0);
                    inventory.0.push(item_entity);
                } else {
                    tracing::warn!(
                        entity_id,
                        item_db_id,
                        template_id = %template_id,
                        "Missing item template while loading character inventory; item skipped"
                    );
                }
            }
        }
    }

    let eq_rows = oxide_data::load_equipment(conn_db, entity_id).unwrap_or_default();
    let mut equipment = oxide_core::Equipment::new();
    if let Some(ref templates) = crate::get_templates() {
        for (slot_str, item_db_id) in eq_rows {
            if let Ok(slot) = std::str::FromStr::from_str(&slot_str)
                && let Ok(Some(template_id)) = oxide_data::load_item_component(conn_db, item_db_id)
            {
                if let Some(item_tmpl) = templates.get_item(&template_id) {
                    let item_entity =
                        spawn_loaded_item(world, &db_guard, item_db_id, item_tmpl, templates, 0);
                    equipment.equip(slot, item_entity);
                } else {
                    tracing::warn!(
                        entity_id,
                        item_db_id,
                        template_id = %template_id,
                        "Missing item template while loading character equipment; item skipped"
                    );
                }
            }
        }
    }

    let active_stance = oxide_data::load_stance_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(oxide_core::ActiveStance);

    let appearance = oxide_data::load_appearance_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(
            |(height, weight, build, hair_color, hair_style, eye_color, skin_tone)| {
                oxide_core::Appearance {
                    height: height as u8,
                    weight: weight as u16,
                    build,
                    hair_color,
                    hair_style,
                    eye_color,
                    skin_tone,
                }
            },
        )
        .unwrap_or_default();

    let age = oxide_data::load_age_component(conn_db, entity_id)
        .ok()
        .flatten()
        .map(|a| oxide_core::Age(a as u16))
        .unwrap_or_default();

    let deity = oxide_core::Deity(
        oxide_data::load_deity_component(conn_db, entity_id)
            .ok()
            .flatten(),
    );

    let valid_spawn_key = char_row
        .spawn_key
        .as_deref()
        .filter(|key| *key == oxide_core::VOID_ROOM_KEY)
        .map(|key| key.to_string())
        .or_else(|| {
            char_row.spawn_key.as_deref().and_then(|key| {
                let templates = crate::get_templates()?;
                let race = &char_row.race;
                let class = &char_row.class;
                let alignment_str = alignment.0.as_str();
                let available = templates.available_spawns(race, class, alignment_str);
                if available
                    .iter()
                    .any(|(area_id, spawn)| format!("{}:{}", area_id, spawn.room) == key)
                {
                    Some(key.to_string())
                } else {
                    available
                        .first()
                        .map(|(area_id, spawn)| format!("{}:{}", area_id, spawn.room))
                }
            })
        })
        .or_else(|| {
            // No stored spawn or no valid one: use the first configured spawn,
            // or the Void (which always exists) when content defines none.
            let templates = crate::get_templates()?;
            let race = &char_row.race;
            let class = &char_row.class;
            let alignment_str = alignment.0.as_str();
            templates
                .available_spawns(race, class, alignment_str)
                .first()
                .map(|(area_id, spawn)| format!("{}:{}", area_id, spawn.room))
                .or_else(|| Some(oxide_core::VOID_ROOM_KEY.to_string()))
        });

    if let Some(ref healed_key) = valid_spawn_key
        && char_row.spawn_key.as_ref() != Some(healed_key)
    {
        tracing::info!(
            entity_id,
            old_spawn_key = ?char_row.spawn_key,
            new_spawn_key = healed_key,
            "Healing corrupted/missing character spawn_key in database"
        );
        if let Err(e) = oxide_data::update_character_spawn_key(conn_db, entity_id, healed_key) {
            tracing::warn!(
                entity_id,
                new_spawn_key = healed_key,
                error = %e,
                "Failed to persist healed character spawn_key"
            );
        }
    }

    let access_level = if let Some(account_id) = flow.account_id {
        oxide_data::get_account_by_id(conn_db, account_id)
            .ok()
            .flatten()
            .map(|a| a.access_level)
            .unwrap_or_else(|| "player".to_string())
    } else {
        "player".to_string()
    };

    let level_enum = match access_level.to_lowercase().as_str() {
        "builder" => oxide_core::AccessLevel::Builder,
        "immortal" => oxide_core::AccessLevel::Immortal,
        "god" => oxide_core::AccessLevel::God,
        "admin" => oxide_core::AccessLevel::Admin,
        _ => oxide_core::AccessLevel::Player,
    };

    let saved_player_state = oxide_data::load_player_state_component(conn_db, entity_id)
        .ok()
        .flatten();

    drop(db_guard);

    let room = char_row
        .current_room_key
        .as_deref()
        .and_then(|key| crate::get_templates().and_then(|t| t.find_room_by_key(world, key)))
        .or_else(|| {
            valid_spawn_key
                .as_deref()
                .and_then(|key| crate::get_templates().and_then(|t| t.find_room_by_key(world, key)))
        })
        .unwrap_or_else(|| oxide_core::ensure_void_room(world));

    let recall_room = char_row
        .recall_room_key
        .as_deref()
        .and_then(|key| crate::get_templates().and_then(|t| t.find_room_by_key(world, key)))
        .or_else(|| {
            valid_spawn_key
                .as_deref()
                .and_then(|key| crate::get_templates().and_then(|t| t.find_room_by_key(world, key)))
        })
        .unwrap_or_else(|| oxide_core::ensure_void_room(world));

    let restored_state = match saved_player_state.as_deref() {
        Some("dead") => PlayerState::Dead,
        Some("unconscious") => PlayerState::Resting(oxide_core::RestState::Unconscious),
        _ if hp.current <= 0 => PlayerState::Resting(oxide_core::RestState::Unconscious),
        _ => PlayerState::default(),
    };

    let player = world.spawn((
        Position::new(room),
        Name::new(char_row.name.clone()),
        player_comp,
        Race(char_row.race.clone()),
        Class(char_row.class.clone()),
        Gender::new(
            char_row.gender.clone(),
            char_row.pronoun_subject.clone(),
            char_row.pronoun_object.clone(),
            char_row.pronoun_possessive.clone(),
        ),
        attrs,
        hp,
        mana,
        stamina,
        level,
        xp,
        RecallRoom(recall_room),
        restored_state,
        level_enum,
    ));

    if level_enum > oxide_core::AccessLevel::Player {
        let _ = world.insert(player, (oxide_core::Immortal,));
    }

    let _ = world.insert(
        player,
        (
            skills,
            DbId::new(entity_id),
            alignment,
            description,
            gold,
            bank_account,
            inventory,
            equipment,
            PracticePoints(practice_points),
            oxide_core::TrainPoints(train_points),
            combat_stats,
            appearance,
            LastActivity(std::time::Instant::now()),
        ),
    );

    let _ = world.insert(
        player,
        (
            age,
            deity,
            quest_log,
            faction_standing,
            learned_recipes,
            learned_groups,
            multiclass_info,
        ),
    );

    if let Some(stance) = active_stance {
        let _ = world.insert(player, (stance,));
    }

    let unarmed = crate::get_templates()
        .and_then(|t| {
            t.get_race(&char_row.race)
                .and_then(|r| r.unarmed_attack.as_ref())
                .map(oxide_core::UnarmedAttack::from_def)
        })
        .unwrap_or_default();
    let _ = world.insert(player, (unarmed,));

    if let Some(templates) = crate::get_templates() {
        oxide_core::systems::passive::apply_all_passives(world, player, &templates);
    }

    flow.entity = Some(player);
    flow.entity_just_spawned = true;

    lines.push(String::new());
    lines.push(format!("Welcome back, {}!", char_row.name));
    flow.state = LoginState::Playing;
    lines
}

const MAX_CONTAINER_LOAD_DEPTH: usize = 8;

/// Spawn a persisted item from its template and restore DB instance state and nested containers.
fn spawn_loaded_item(
    world: &mut World,
    db: &oxide_data::Database,
    item_db_id: i64,
    item_tmpl: &oxide_core::templates::ItemTemplate,
    templates: &oxide_core::templates::TemplateRegistry,
    depth: usize,
) -> oxide_core::Entity {
    let conn = db.conn();
    let item_entity = item_tmpl.spawn(world);
    let _ = world.insert(item_entity, (oxide_core::DbId::new(item_db_id),));

    if let Ok(Some((current, max, decay_rate))) =
        oxide_data::load_durability_component(conn, item_db_id)
    {
        let _ = world.insert(
            item_entity,
            (oxide_core::Durability {
                current,
                max,
                decay_rate: decay_rate as f32,
            },),
        );
    }

    if let Ok(Some((dice_str, dtype_str, speed, range_str))) =
        oxide_data::load_weapon_component(conn, item_db_id)
        && let (Ok(damage_dice), Ok(damage_type)) = (
            dice_str.parse::<oxide_core::dice::DiceRoll>(),
            dtype_str.parse::<oxide_core::DamageType>(),
        )
    {
        let hands = world
            .query_one::<&oxide_core::Weapon>(item_entity)
            .ok()
            .and_then(|mut q| q.get().map(|w| w.hands))
            .unwrap_or(oxide_core::WeaponHands::OneHand);
        let _ = world.insert(
            item_entity,
            (oxide_core::Weapon {
                damage_dice,
                damage_type,
                speed: speed as f32,
                range: oxide_core::WeaponRange::from_str_lossy(&range_str),
                hands,
            },),
        );
    }

    if let Ok(Some(inst)) = oxide_data::load_item_instance_component(conn, item_db_id) {
        if let Some(custom_name) = inst.custom_name {
            let _ = world.insert(item_entity, (oxide_core::Name::new(custom_name),));
        }
        if let Some(json) = inst.affix_names_json
            && let Ok(affix_names) = serde_json::from_str::<oxide_core::AffixNames>(&json)
        {
            let _ = world.insert(item_entity, (affix_names,));
        }
        if let Some(json) = inst.affix_mods_json
            && let Ok(affix_mods) = serde_json::from_str::<oxide_core::AffixModifiers>(&json)
        {
            let _ = world.insert(item_entity, (affix_mods,));
        }
        if let Some(charges) = inst.consumable_charges
            && let Ok(mut q) = world.query_one::<&mut oxide_core::Consumable>(item_entity)
            && let Some(c) = q.get()
        {
            c.charges = charges;
        }
        if (inst.drink_charges.is_some() || inst.drink_liquid_type.is_some())
            && let Ok(mut q) = world.query_one::<&mut oxide_core::DrinkContainer>(item_entity)
            && let Some(dc) = q.get()
        {
            if let Some(charges) = inst.drink_charges {
                dc.charges = charges;
            }
            if let Some(liquid) = inst.drink_liquid_type {
                dc.liquid_type = liquid;
            }
        }
        if (inst.container_is_closed.is_some() || inst.container_is_locked.is_some())
            && let Ok(mut q) = world.query_one::<&mut oxide_core::ItemContainer>(item_entity)
            && let Some(cont) = q.get()
        {
            if let Some(closed) = inst.container_is_closed {
                cont.is_closed = closed;
            }
            if let Some(locked) = inst.container_is_locked {
                cont.is_locked = locked;
            }
        }
    }

    let has_container = world
        .query_one::<&oxide_core::ItemContainer>(item_entity)
        .is_ok_and(|mut q| q.get().is_some());
    if has_container
        && depth < MAX_CONTAINER_LOAD_DEPTH
        && let Ok(children) = oxide_data::load_container_items(conn, item_db_id)
    {
        let mut loaded_children = Vec::new();
        for (child_db_id, _) in children {
            if let Ok(Some(child_tpl_id)) = oxide_data::load_item_component(conn, child_db_id)
                && let Some(child_tmpl) = templates.get_item(&child_tpl_id)
            {
                loaded_children.push(spawn_loaded_item(
                    world,
                    db,
                    child_db_id,
                    child_tmpl,
                    templates,
                    depth + 1,
                ));
            }
        }
        if let Ok(mut q) = world.query_one::<&mut oxide_core::ItemContainer>(item_entity)
            && let Some(cont) = q.get()
        {
            cont.contents = loaded_children;
        }
    }

    item_entity
}
