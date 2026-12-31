use tokio::sync::Mutex;

use oxide_core::templates::{DeityPolicy, TemplateRegistry};
use oxide_core::{Name, World};

use crate::registry::ConnectionRegistry;

use super::LoginFlow;
use super::handlers::creation::helpers::{
    STAT_NAMES, current_attr_offsets, default_appearance_for_race, escape_tags,
    favored_attributes_for_class, format_height, format_wallet, point_buy_cost,
};
use super::state::{CharacterCreateSubstate, CharacterSelectSubstate, LoginState};

fn format_menu_line(items: &[String], screen_width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current_line = String::new();
    let width = if screen_width > 0 {
        screen_width as usize
    } else {
        80
    };

    for item in items {
        let item_plain_len = visible_len(item);
        if current_line.is_empty() {
            current_line.push_str(item);
        } else {
            let next_part = format!(" | {item}");
            if visible_len(&current_line) + 3 + item_plain_len > width {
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

fn visible_len(s: &str) -> usize {
    let mut len = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                len += 1;
                continue;
            }
            for inner in chars.by_ref() {
                if inner == '}' {
                    break;
                }
            }
            continue;
        }
        len += 1;
    }
    len
}

fn step_header(flow: &LoginFlow, title: &str) -> String {
    if flow.return_to_confirm {
        format!("{{bold}}{{cyan}}=== Edit: {title} ==={{/}}")
    } else {
        format!("{{bold}}{{cyan}}=== {title} ==={{/}}")
    }
}

fn nav_hint(flow: &LoginFlow) -> String {
    if flow.return_to_confirm {
        "{dim}Type 'back' to return to your character summary.{/}".to_string()
    } else {
        "{dim}Type 'back' to go back, or 'cancel' to abort.{/}".to_string()
    }
}

fn favored_hint(flow: &LoginFlow, templates: Option<&TemplateRegistry>) -> Option<String> {
    let class = flow
        .create_buffer
        .class
        .as_deref()
        .and_then(|cid| templates.and_then(|t| t.get_class(cid)))?;
    let favored = favored_attributes_for_class(class);
    if favored.is_empty() {
        None
    } else {
        Some(format!(
            "Favored for {}: {}",
            class.name,
            favored.join(", ")
        ))
    }
}

fn resolve_location_label(room_key: Option<&str>, templates: Option<&TemplateRegistry>) -> String {
    let Some(key) = room_key else {
        return "Unplaced".to_string();
    };
    if key == oxide_core::VOID_ROOM_KEY {
        return "The Void".to_string();
    }
    if let (Some(t), Some((area_id, room_id))) = (templates, key.split_once(':')) {
        if let Some(room) = t.get_room(area_id, room_id) {
            return room.name.clone();
        }
        if let Some(area) = t.get_area(area_id) {
            return area.name.clone();
        }
    }
    key.to_string()
}

/// Retrieve the list of characters for the account stored in the flow and
/// return the character-selection screen as a vector of output lines.
pub async fn go_to_character_select(
    flow: &mut LoginFlow,
    db: Option<&Mutex<oxide_data::Database>>,
    templates: Option<&TemplateRegistry>,
    world: Option<&Mutex<World>>,
    screen_width: u16,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(String::new());

    let world_ready = templates.is_some_and(|t| !t.races.is_empty());
    if !world_ready {
        lines.push("World building is still in progress — please check back later.".to_string());
        flow.disconnect_requested = true;
        return lines;
    }

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("{red}Session error. Starting over.{/}".to_string());
            flow.logout_to_username();
            return lines;
        }
    };

    let db = match db {
        Some(d) => d,
        None => {
            lines.push("{red}Server error: database unavailable.{/}".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let chars = {
        let db_guard = db.lock().await;
        match oxide_data::get_characters_by_account(db_guard.conn(), account_id) {
            Ok(c) => c,
            Err(e) => {
                lines.push(format!("{{red}}Database error: {e}{{/}}"));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
        }
    };

    // Snapshot online & linkdead entity DB IDs without holding locks long.
    let (online_ids, linkdead_ids): (
        std::collections::HashSet<i64>,
        std::collections::HashSet<i64>,
    ) = if let Some(w_mutex) = world {
        let w = w_mutex.lock().await;
        let online = w
            .query::<(&oxide_core::Player, &oxide_core::DbId)>()
            .iter()
            .map(|(_, db_id)| db_id.0)
            .collect();
        let linkdead = w
            .query::<(&oxide_core::DbId, &oxide_core::Linkdead)>()
            .iter()
            .map(|(db_id, _)| db_id.0)
            .collect();
        (online, linkdead)
    } else {
        Default::default()
    };

    let header = match flow.account_username.as_deref() {
        Some(user) => format!(
            "{{bold}}{{cyan}}=== Character Selection ({}) ==={{/}}",
            escape_tags(user)
        ),
        None => "{bold}{cyan}=== Character Selection ==={/}".to_string(),
    };
    lines.push(header);

    if chars.is_empty() {
        lines.push("You have no characters yet.".to_string());
        lines.push(String::new());
        let menu_items = vec![
            "{yellow}[C]{/} Create".to_string(),
            "{yellow}[P]{/} Password".to_string(),
            "{yellow}[M]{/} MOTD".to_string(),
            "{yellow}[WHO]{/} Online".to_string(),
            "{yellow}[L]{/} Logout".to_string(),
            "{yellow}[DA]{/} Del Account".to_string(),
            "{yellow}[Q]{/} Quit".to_string(),
        ];
        lines.extend(format_menu_line(&menu_items, screen_width));
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    for (i, ch) in chars.iter().enumerate() {
        let race_name = templates
            .and_then(|t| t.get_race(&ch.race))
            .map(|r| r.name.as_str())
            .unwrap_or(&ch.race);
        let class_name = templates
            .and_then(|t| t.get_class(&ch.class))
            .map(|c| c.name.as_str())
            .unwrap_or(&ch.class);
        let loc = resolve_location_label(
            ch.current_room_key.as_deref().or(ch.spawn_key.as_deref()),
            templates,
        );
        let status = if linkdead_ids.contains(&ch.entity_id) {
            " {yellow}[Linkdead]{/}"
        } else if online_ids.contains(&ch.entity_id) {
            " {green}[Online]{/}"
        } else {
            ""
        };
        lines.push(format!(
            "  {}. {{bold}}{}{{/}} — {} {} (Level {}) — {}{status}",
            i + 1,
            escape_tags(&ch.name),
            race_name,
            class_name,
            ch.level,
            escape_tags(&loc),
        ));
    }
    lines.push(String::new());

    let menu_items = vec![
        format!("{{yellow}}[1-{}]{{/}} Play", chars.len()),
        "{yellow}[C]{/} Create".to_string(),
        "{yellow}[D #]{/} Delete".to_string(),
        "{yellow}[P]{/} Password".to_string(),
        "{yellow}[M]{/} MOTD".to_string(),
        "{yellow}[WHO]{/} Online".to_string(),
        "{yellow}[L]{/} Logout".to_string(),
        "{yellow}[DA]{/} Del Account".to_string(),
        "{yellow}[Q]{/} Quit".to_string(),
    ];
    lines.extend(format_menu_line(&menu_items, screen_width));

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    lines
}

// ---------------------------------------------------------------------------
// Name, Race, Class, Gender
// ---------------------------------------------------------------------------

pub fn show_character_name_prompt(flow: &LoginFlow) -> Vec<String> {
    vec![
        String::new(),
        step_header(flow, "Step 1: Choose a Name"),
        "{yellow}Enter your character's name{/} (3-16 letters, hyphens, or apostrophes):"
            .to_string(),
        nav_hint(flow),
    ]
}

pub fn show_character_race_prompt(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let Some(templates) = templates else {
        lines.push("{red}No race templates available. Cannot create character.{/}".to_string());
        return lines;
    };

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

    lines.push(String::new());
    lines.push(step_header(flow, "Step 2: Choose a Race"));
    for (i, (_id, race)) in races.iter().enumerate() {
        lines.push(format!(
            "  {}. {{bold}}{}{{/}} — {}",
            i + 1,
            race.name,
            race.description
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Pick a race (1-{}, or name).{{/}} Type 'info <race>' for details.",
        races.len()
    ));
    lines.push(nav_hint(flow));
    lines
}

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
    lines.push(step_header(flow, "Step 3: Choose a Class"));

    if available.is_empty() {
        lines.push("{red}No playable classes are available for this race.{/}".to_string());
        lines.push("Type 'back' to choose another race.".to_string());
        return lines;
    }

    for (i, class) in available.iter().enumerate() {
        lines.push(format!(
            "  {}. {{bold}}{}{{/}} — {}",
            i + 1,
            class.name,
            class.description
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Pick a class (1-{}, or name).{{/}} Type 'info <class>' for details.",
        available.len()
    ));
    lines.push(nav_hint(flow));
    lines
}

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
    lines.push(step_header(flow, "Step 4: Choose a Gender"));

    if gender_ids.is_empty() {
        lines.push("No gender options configured; press Enter to continue.".to_string());
        return lines;
    }

    for (i, gid) in gender_ids.iter().enumerate() {
        let pronoun_display = allowed_genders
            .get(gid)
            .map(|p| format!(" ({}/{}/{})", p.subject, p.object, p.possessive))
            .unwrap_or_default();
        lines.push(format!("  {}. {{bold}}{gid}{{/}}{pronoun_display}", i + 1));
    }
    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Pick a gender (1-{}, or name):{{/}}",
        gender_ids.len()
    ));
    lines.push(nav_hint(flow));
    lines
}

// ---------------------------------------------------------------------------
// Attribute Allocation (shows live final character stats; no Race/Class breakdown)
// ---------------------------------------------------------------------------

pub fn show_attribute_method_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let methods = &oxide_core::game_rules().creation.allowed_stat_methods;
    let mut lines = vec![
        String::new(),
        step_header(flow, "Step 5: Choose Your Approach"),
    ];
    for (i, method) in methods.iter().enumerate() {
        let idx = i + 1;
        let desc = match method.as_str() {
            "point_buy" => {
                "{bold}Distribute carefully{/} — Tailor each attribute using a shared pool of points."
            }
            "standard_array" => {
                "{bold}Choose from a set{/}    — Assign a balanced set of six values."
            }
            "roll" => {
                "{bold}Let fate decide{/}      — Roll six random values (with a few rerolls)."
            }
            _ => continue,
        };
        lines.push(format!("  {idx}. {desc}"));
    }
    if let Some(hint) = favored_hint(flow, templates) {
        lines.push(String::new());
        lines.push(format!("  {{dim}}{hint}{{/}}"));
    }
    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Pick an approach (1-{}):{{/}}",
        methods.len()
    ));
    lines.push(nav_hint(flow));
    lines
}

pub fn show_point_buy_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let (remaining, attrs) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
        )) => (*remaining, *attrs),
        _ => return Vec::new(),
    };

    let offsets = current_attr_offsets(
        templates,
        flow.create_buffer.race.as_deref(),
        flow.create_buffer.class.as_deref(),
    );

    let mut lines = vec![
        String::new(),
        step_header(
            flow,
            &format!("Distribute Attributes ({remaining} points remaining)"),
        ),
    ];
    if let Some(hint) = favored_hint(flow, templates) {
        lines.push(format!("  {{dim}}{hint}{{/}}"));
    }
    lines.push(String::new());
    for i in 0..6 {
        let base = attrs[i];
        let shown = (base as i16 + offsets[i]).clamp(3, 50);
        let cost = match point_buy_cost(base) {
            Some(c) => format!("(next: {c} pt)"),
            None => "(max)".to_string(),
        };
        lines.push(format!("  {:<14} {:>2}  {cost}", STAT_NAMES[i], shown));
    }
    lines.push(String::new());
    lines.push(
        "{yellow}Commands:{/} str+1, dex-1, str=12, 'reset', or 'done' to finish.".to_string(),
    );
    lines.push(nav_hint(flow));
    lines
}

pub fn show_standard_array_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let (values, assign_idx, attrs) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values,
                assign_idx,
                attrs,
            },
        )) => (*values, *assign_idx, *attrs),
        _ => return Vec::new(),
    };

    if assign_idx >= 6 {
        return Vec::new();
    }

    let offsets = current_attr_offsets(
        templates,
        flow.create_buffer.race.as_deref(),
        flow.create_buffer.class.as_deref(),
    );

    let remaining_vals: Vec<String> = values[assign_idx..].iter().map(|v| v.to_string()).collect();
    let value_to_assign = values[assign_idx];

    let mut lines = vec![
        String::new(),
        step_header(flow, "Choose From a Set"),
        format!("  Remaining values: {}", remaining_vals.join(", ")),
    ];
    if let Some(hint) = favored_hint(flow, templates) {
        lines.push(format!("  {{dim}}{hint}{{/}}"));
    }
    lines.push(String::new());
    for i in 0..6 {
        if attrs[i] != 0 {
            let shown = (attrs[i] as i16 + offsets[i]).clamp(3, 50);
            lines.push(format!("  {:<14} {:>2}", STAT_NAMES[i], shown));
        } else {
            lines.push(format!("  {:<14}   —", STAT_NAMES[i]));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Assign {value_to_assign} to which stat?{{/}} (str/dex/int/wis/con/cha, 'undo', 'reset')"
    ));
    lines.push(nav_hint(flow));
    lines
}

pub fn show_roll_prompt(flow: &LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let (rolls, assign_idx, attrs, rerolls) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx,
                attrs,
                rerolls,
                ..
            },
        )) => (*rolls, *assign_idx, *attrs, *rerolls),
        _ => return Vec::new(),
    };

    if assign_idx >= 6 {
        return Vec::new();
    }

    let offsets = current_attr_offsets(
        templates,
        flow.create_buffer.race.as_deref(),
        flow.create_buffer.class.as_deref(),
    );

    let remaining_rolls: Vec<String> = rolls[assign_idx..].iter().map(|v| v.to_string()).collect();
    let value_to_assign = rolls[assign_idx];

    let mut lines = vec![
        String::new(),
        step_header(flow, "Let Fate Decide"),
        format!("  Remaining rolls: {}", remaining_rolls.join(", ")),
    ];
    if let Some(hint) = favored_hint(flow, templates) {
        lines.push(format!("  {{dim}}{hint}{{/}}"));
    }
    lines.push(String::new());
    for i in 0..6 {
        if attrs[i] != 0 {
            let shown = (attrs[i] as i16 + offsets[i]).clamp(3, 50);
            lines.push(format!("  {:<14} {:>2}", STAT_NAMES[i], shown));
        } else {
            lines.push(format!("  {:<14}   —", STAT_NAMES[i]));
        }
    }
    lines.push(String::new());
    if rerolls > 0 {
        lines.push(format!(
            "{{yellow}}Assign {value_to_assign} to which stat?{{/}} (str/dex/int/wis/con/cha, 'reroll' [{rerolls} left], 'undo', 'reset')"
        ));
    } else {
        lines.push(format!(
            "{{yellow}}Assign {value_to_assign} to which stat?{{/}} (str/dex/int/wis/con/cha, 'undo', 'reset')"
        ));
    }
    lines.push(nav_hint(flow));
    lines
}

// ---------------------------------------------------------------------------
// Alignment, Deity, Skills
// ---------------------------------------------------------------------------

pub fn show_alignment_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let allowed = super::handlers::creation::steps::allowed_alignments_for_flow(flow, templates);

    lines.push(String::new());
    lines.push(step_header(flow, "Step 6: Choose Alignment"));
    lines.push(String::new());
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
        let cell = |n: usize, key: &str| {
            if allowed.contains(&key) {
                format!("{n}. {}", key.replace('_', " "))
            } else {
                format!("{n}. (unavailable)")
            }
        };
        let l = cell(idx, left);
        idx += 1;
        let c = cell(idx, center);
        idx += 1;
        let r = cell(idx, right);
        idx += 1;
        lines.push(format!(
            "{:<8} {:20} {:20} {:20}",
            row_labels[row_idx], l, c, r
        ));
    }

    lines.push(String::new());
    lines.push("{yellow}Pick an alignment (1-9, or e.g. 'lg', 'true neutral'):{/}".to_string());
    lines.push(nav_hint(flow));
    lines
}

pub fn show_character_deity_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = vec![String::new(), step_header(flow, "Choose a Deity")];
    if options.is_empty() {
        lines.push("No deities are available.".to_string());
        return lines;
    }
    for (i, deity_id) in options.iter().enumerate() {
        if let Some(t) = templates.and_then(|reg| reg.deities.get(deity_id)) {
            lines.push(format!(
                "  {}. {{bold}}{}{{/}} — {}",
                i + 1,
                t.name,
                t.description
            ));
            if !t.symbol.is_empty() {
                lines.push(format!("     Symbol:    {}", t.symbol));
            }
            if let Some(ref align) = t.alignment {
                lines.push(format!("     Alignment: {}", align.replace('_', " ")));
            }
            if !t.domains.is_empty() {
                lines.push(format!("     Domains:   {}", t.domains.join(", ")));
            }
        } else {
            lines.push(format!("  {}. {deity_id}", i + 1));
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
            lines.push("{yellow}Pick a deity by number, name, or 'none':{/}".to_string());
        }
        _ => {
            lines.push("{yellow}Pick a deity by number or name:{/}".to_string());
        }
    }
    lines.push(nav_hint(flow));
    lines
}

pub fn show_skill_selection_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let (pool, selected, slots) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillSelection {
                pool,
                selected,
                slots,
            },
        )) => (pool.clone(), selected.clone(), *slots),
        _ => return Vec::new(),
    };

    let mut lines = vec![
        String::new(),
        step_header(flow, &format!("Choose Your Starting Skills (pick {slots})")),
        String::new(),
    ];

    for (i, skill_id) in pool.iter().enumerate() {
        let skill = templates.and_then(|t| t.get_skill(skill_id));
        let name = skill.map(|s| s.name.as_str()).unwrap_or(skill_id);
        let desc = skill.map(|s| s.description.as_str()).unwrap_or("");
        let marker = if selected.contains(skill_id) {
            "{green}[x]{/}"
        } else {
            "[ ]"
        };
        lines.push(format!(
            "  {}. {marker} {{bold}}{name}{{/}} — {desc}",
            i + 1
        ));
    }

    let remaining = (slots as usize).saturating_sub(selected.len());
    lines.push(String::new());
    lines.push(format!("  Remaining picks: {remaining}"));
    lines.push(
        "{yellow}Commands:{/} <num|skill> to toggle, 'info <num|skill>', 'list', 'done'"
            .to_string(),
    );
    lines.push(nav_hint(flow));
    lines
}

pub fn show_skill_customize_choice_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        step_header(flow, "Skills & Spell Groups"),
        String::new(),
    ];
    if let (Some(class_id), Some(t)) = (flow.create_buffer.class.as_deref(), templates)
        && let Some(class) = t.get_class(class_id)
    {
        if !class.base_groups.is_empty() {
            let names: Vec<String> = class
                .base_groups
                .iter()
                .map(|id| {
                    t.get_skill_group(id)
                        .map(|g| g.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            lines.push(format!("  Included free:   {}", names.join(", ")));
        }
        if !class.default_groups.is_empty() {
            let names: Vec<String> = class
                .default_groups
                .iter()
                .map(|id| {
                    t.get_skill_group(id)
                        .map(|g| g.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            lines.push(format!("  Default groups:  {}", names.join(", ")));
        }
        if !class.default_skills.is_empty() {
            let names: Vec<String> = class
                .default_skills
                .iter()
                .map(|id| {
                    t.get_skill(id)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            lines.push(format!("  Default skills:  {}", names.join(", ")));
        }
        lines.push(format!("  CP budget:       {}", class.creation_points));
    }
    lines.push(String::new());
    lines.push("{yellow}Do you wish to customize this character? (Y/N):{/}".to_string());
    lines.push(nav_hint(flow));
    lines
}

pub fn show_skill_group_customize_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let (selected_groups, selected_skills, cp_budget) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillGroupCustomize {
                selected_groups,
                selected_skills,
                cp_budget,
                ..
            },
        )) => (selected_groups.clone(), selected_skills.clone(), *cp_budget),
        _ => return Vec::new(),
    };
    let mut lines = vec![
        String::new(),
        step_header(flow, "Customize Skill Groups & Skills"),
        String::new(),
    ];
    if let (Some(class_id), Some(t)) = (flow.create_buffer.class.as_deref(), templates)
        && let Some(class) = t.get_class(class_id)
    {
        lines.extend(super::handlers::creation::steps::format_customize_choices(
            t,
            class,
            &selected_groups,
            &selected_skills,
            cp_budget,
        ));
    }
    lines.push(String::new());
    lines.push(
        "{yellow}Commands:{/} add <group|skill>, drop <group|skill>, list, info <name>, default, done"
            .to_string(),
    );
    lines.push(nav_hint(flow));
    lines
}

// ---------------------------------------------------------------------------
// Appearance Menu & Steps
// ---------------------------------------------------------------------------

pub fn show_appearance_menu_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let race = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)));
    let bounds = race
        .map(|r| r.appearance_bounds.clone())
        .unwrap_or_default();
    let age_default = race.map(|r| r.age_default).unwrap_or(20);
    let (dh, dw, dbuild, dhs, dhc, dec, dst, dage) =
        default_appearance_for_race(&bounds, age_default);

    let h = flow.create_buffer.appearance_height.unwrap_or(dh);
    let w = flow.create_buffer.appearance_weight.unwrap_or(dw);
    let build = flow
        .create_buffer
        .appearance_build
        .as_deref()
        .unwrap_or(&dbuild);
    let hs = flow
        .create_buffer
        .appearance_hair_style
        .as_deref()
        .unwrap_or(&dhs);
    let hc = flow
        .create_buffer
        .appearance_hair_color
        .as_deref()
        .unwrap_or(&dhc);
    let ec = flow
        .create_buffer
        .appearance_eye_color
        .as_deref()
        .unwrap_or(&dec);
    let st = flow
        .create_buffer
        .appearance_skin_tone
        .as_deref()
        .unwrap_or(&dst);
    let age = flow.create_buffer.age.unwrap_or(dage);

    let hair_str =
        if matches!(hs.to_ascii_lowercase().as_str(), "bald" | "none" | "shaved") || hc == "none" {
            escape_tags(hs)
        } else {
            format!("{} ({hc})", escape_tags(hs))
        };

    vec![
        String::new(),
        step_header(flow, "Appearance & Age"),
        format!(
            "  Current: {}, {w} lbs, {build} build, age {age}",
            format_height(h)
        ),
        format!("           Hair: {hair_str}, Eyes: {ec}, Skin: {st}"),
        String::new(),
        "  1. {bold}Customize{/}  — Step through each trait (Enter keeps default)".to_string(),
        "  2. {bold}Accept{/}     — Use the appearance shown above".to_string(),
        "  3. {bold}Randomize{/}  — Roll a new random look for your race".to_string(),
        String::new(),
        "{yellow}Pick an option (1-3, Enter to accept):{/}".to_string(),
        nav_hint(flow),
    ]
}

pub fn show_appearance_height_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let bounds = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.clone())
        .unwrap_or_default();
    let default_h = flow
        .create_buffer
        .appearance_height
        .unwrap_or_else(|| bounds.effective_height_default());
    vec![
        String::new(),
        format!(
            "{{yellow}}Height{{/}} ({}–{} / {}\"–{}\", e.g. 5'10\" or 70; Enter for {}, 'skip' for defaults):",
            format_height(bounds.height_min),
            format_height(bounds.height_max),
            bounds.height_min,
            bounds.height_max,
            format_height(default_h),
        ),
    ]
}

pub fn show_appearance_weight_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let bounds = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.clone())
        .unwrap_or_default();
    let default_w = flow
        .create_buffer
        .appearance_weight
        .unwrap_or_else(|| bounds.effective_weight_default());
    vec![
        String::new(),
        format!(
            "{{yellow}}Weight in pounds{{/}} ({}–{}; Enter for {default_w}, 'skip' for defaults):",
            bounds.weight_min, bounds.weight_max
        ),
    ]
}

pub fn show_appearance_build_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "{bold}{cyan}--- Choose a Build ---{/}".to_string(),
    ];
    for (i, build) in options.iter().enumerate() {
        lines.push(format!("  {}. {build}", i + 1));
    }
    let race_default = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.effective_build_default());
    let default_b = flow
        .create_buffer
        .appearance_build
        .as_deref()
        .or(race_default.as_deref())
        .or_else(|| options.first().map(String::as_str))
        .unwrap_or("average");
    lines.push(format!(
        "{{yellow}}Pick a build by number or name{{/}} (Enter for {default_b}, 'skip' for defaults):"
    ));
    lines
}

pub fn show_appearance_hair_style_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let bounds = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.clone())
        .unwrap_or_default();
    let default_hs = flow
        .create_buffer
        .appearance_hair_style
        .clone()
        .unwrap_or_else(|| bounds.effective_hair_style_default());
    if !bounds.allowed_hair_styles.is_empty() {
        let mut lines = vec![
            String::new(),
            "{bold}{cyan}--- Choose a Hair Style ---{/}".to_string(),
        ];
        for (i, opt) in bounds.allowed_hair_styles.iter().enumerate() {
            lines.push(format!("  {}. {opt}", i + 1));
        }
        lines.push(format!(
            "{{yellow}}Pick a hair style by number or name{{/}} (Enter for {default_hs}, 'skip' for defaults):"
        ));
        return lines;
    }
    vec![
        String::new(),
        format!(
            "{{yellow}}Hair style{{/}} (e.g. short, long, curly, braided, bald; Enter for {default_hs}, 'skip' for defaults):"
        ),
    ]
}

pub fn show_appearance_hair_color_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "{bold}{cyan}--- Choose a Hair Color ---{/}".to_string(),
    ];
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("  {}. {opt}", i + 1));
    }
    let race_default = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.effective_hair_color_default());
    let default_c = flow
        .create_buffer
        .appearance_hair_color
        .as_deref()
        .filter(|c| *c != "none")
        .or(race_default.as_deref())
        .or_else(|| options.first().map(String::as_str))
        .unwrap_or("brown");
    lines.push(format!(
        "{{yellow}}Pick a hair color by number or name{{/}} (Enter for {default_c}, 'skip' for defaults):"
    ));
    lines
}

pub fn show_appearance_eye_color_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "{bold}{cyan}--- Choose an Eye Color ---{/}".to_string(),
    ];
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("  {}. {opt}", i + 1));
    }
    let race_default = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.effective_eye_color_default());
    let default_c = flow
        .create_buffer
        .appearance_eye_color
        .as_deref()
        .or(race_default.as_deref())
        .or_else(|| options.first().map(String::as_str))
        .unwrap_or("brown");
    lines.push(format!(
        "{{yellow}}Pick an eye color by number or name{{/}} (Enter for {default_c}, 'skip' for defaults):"
    ));
    lines
}

pub fn show_appearance_skin_tone_prompt(
    flow: &LoginFlow,
    templates: Option<&TemplateRegistry>,
    options: &[String],
) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "{bold}{cyan}--- Choose a Skin Tone ---{/}".to_string(),
    ];
    for (i, opt) in options.iter().enumerate() {
        lines.push(format!("  {}. {opt}", i + 1));
    }
    let race_default = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| r.appearance_bounds.effective_skin_tone_default());
    let default_s = flow
        .create_buffer
        .appearance_skin_tone
        .as_deref()
        .or(race_default.as_deref())
        .or_else(|| options.first().map(String::as_str))
        .unwrap_or("fair");
    lines.push(format!(
        "{{yellow}}Pick a skin tone by number or name{{/}} (Enter for {default_s}, 'skip' for defaults):"
    ));
    lines
}

pub fn show_age_prompt(flow: &LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let (age_min, age_default, age_max) = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| (r.effective_age_min(), r.age_default, r.age_max))
        .unwrap_or((20, 20, 100));
    let current = flow.create_buffer.age.unwrap_or(age_default);
    vec![
        String::new(),
        format!(
            "{{yellow}}Age in years{{/}} ({age_min}–{age_max}; Enter for {current}, 'skip' for defaults):"
        ),
    ]
}

// ---------------------------------------------------------------------------
// Description Editor
// ---------------------------------------------------------------------------

pub fn show_description_prompt(flow: &LoginFlow) -> Vec<String> {
    let (lines_so_far, banner_shown) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description {
                lines,
                banner_shown,
            },
        )) => (lines, *banner_shown),
        _ => return Vec::new(),
    };

    let mut out = Vec::new();
    if !banner_shown {
        out.push(String::new());
        out.push(step_header(flow, "Character Description"));
        out.push(
            "Enter your description line by line. Type '.' on its own line to finish (or skip)."
                .to_string(),
        );
        out.push(
            "{dim}Commands: /l list, /r preview, /d [n] delete, /c clear, /h help, /back, /cancel.{/}"
                .to_string(),
        );
    }
    out.push(format!("{{yellow}}{}>{{/}}", lines_so_far.len() + 1));
    out
}

// ---------------------------------------------------------------------------
// Confirm (shows the character's own resulting sheet, matching `score`)
// ---------------------------------------------------------------------------

pub fn show_character_confirm(flow: &mut LoginFlow, templates: &TemplateRegistry) -> Vec<String> {
    let mut lines = Vec::new();

    let name = flow.create_buffer.name.as_deref().unwrap_or("?");
    let race_id = flow.create_buffer.race.as_deref().unwrap_or("?");
    let class_id = flow.create_buffer.class.as_deref().unwrap_or("?");
    let alignment = flow.create_buffer.alignment.as_deref().unwrap_or("?");
    let description = flow.create_buffer.description.as_deref().unwrap_or("");
    let player_attrs = flow.create_buffer.attributes.clone().unwrap_or_default();

    let race = templates.get_race(race_id);
    let class = templates.get_class(class_id);

    let race_name = race.map(|r| r.name.as_str()).unwrap_or(race_id);
    let class_name = class.map(|c| c.name.as_str()).unwrap_or(class_id);

    let (attrs, hp, _) = super::handlers::creation::helpers::compute_final_attributes(
        Some(templates),
        race_id,
        class_id,
        &player_attrs,
    );
    let mana = oxide_core::Mana::from_formula(1, attrs.intelligence as u16, attrs.wisdom as u16);
    let stamina =
        oxide_core::Stamina::from_formula(1, attrs.strength as u16, attrs.dexterity as u16);

    let wallet = super::handlers::creation::helpers::class_starting_gold(Some(templates), class_id);

    let deity_display = flow
        .create_buffer
        .deity
        .as_deref()
        .map(|did| {
            templates
                .deities
                .get(did)
                .map(|d| d.name.as_str())
                .unwrap_or(did)
        })
        .unwrap_or("None");

    let spawn_display = match flow.create_buffer.spawn_key.as_deref() {
        Some(oxide_core::VOID_ROOM_KEY) => "The Void".to_string(),
        Some(key) => {
            if let Some((area_id, room_id)) = key.split_once(':') {
                let area = templates.get_area(area_id);
                let label = area
                    .and_then(|a| a.spawns.iter().find(|s| s.room == room_id))
                    .map(|s| s.label.as_str())
                    .or_else(|| {
                        templates
                            .get_room(area_id, room_id)
                            .map(|r| r.name.as_str())
                    })
                    .unwrap_or(room_id);
                match area {
                    Some(a) => format!("{label} ({})", a.name),
                    None => label.to_string(),
                }
            } else {
                key.to_string()
            }
        }
        None => "?".to_string(),
    };

    let gender_display = flow.create_buffer.gender.as_deref().unwrap_or("?");
    let pronoun_s = flow.create_buffer.pronoun_subject.as_deref().unwrap_or("?");
    let pronoun_o = flow.create_buffer.pronoun_object.as_deref().unwrap_or("?");
    let pronoun_p = flow
        .create_buffer
        .pronoun_possessive
        .as_deref()
        .unwrap_or("?");
    let age_display = flow
        .create_buffer
        .age
        .map(|a| a.to_string())
        .unwrap_or_else(|| "?".to_string());
    let height_display = flow
        .create_buffer
        .appearance_height
        .map(format_height)
        .unwrap_or_else(|| "?".to_string());
    let weight_display = flow
        .create_buffer
        .appearance_weight
        .map(|w| format!("{w} lbs"))
        .unwrap_or_else(|| "?".to_string());
    let build_display = flow
        .create_buffer
        .appearance_build
        .as_deref()
        .unwrap_or("?");
    let hair_style = flow
        .create_buffer
        .appearance_hair_style
        .as_deref()
        .unwrap_or("?");
    let hair_color = flow
        .create_buffer
        .appearance_hair_color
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

    let hair_str = if matches!(
        hair_style.to_ascii_lowercase().as_str(),
        "bald" | "none" | "shaved"
    ) || hair_color == "none"
    {
        escape_tags(hair_style)
    } else {
        format!("{} ({hair_color})", escape_tags(hair_style))
    };

    lines.push(String::new());
    lines.push("{bold}{cyan}=== Character Summary ==={/}".to_string());
    lines.push(format!("  Name:       {{bold}}{}{{/}}", escape_tags(name)));
    lines.push(format!("  Race:       {race_name}   Class: {class_name}"));
    lines.push(format!(
        "  Gender:     {gender_display} ({pronoun_s}/{pronoun_o}/{pronoun_p})   Age: {age_display}"
    ));
    lines.push(format!(
        "  Alignment:  {}   Deity: {deity_display}",
        alignment.replace('_', " ")
    ));
    lines.push(format!("  Start:      {spawn_display}"));
    lines.push(format!(
        "  Appearance: {height_display}, {weight_display}, {build_display} build"
    ));
    lines.push(format!(
        "              Hair: {hair_str}, Eyes: {eye_color}, Skin: {skin_tone}"
    ));
    lines.push(String::new());
    lines.push(format!(
        "  STR: {:<4} DEX: {:<4} INT: {:<4}   HP:      {hp}/{hp}",
        attrs.strength, attrs.dexterity, attrs.intelligence
    ));
    lines.push(format!(
        "  WIS: {:<4} CON: {:<4} CHA: {:<4}   Mana:    {}/{}",
        attrs.wisdom, attrs.constitution, attrs.charisma, mana.current, mana.max
    ));
    lines.push(format!(
        "                                 Stamina: {}/{}",
        stamina.current, stamina.max
    ));
    lines.push(String::new());
    lines.push(format!("  Coin:       {}", format_wallet(&wallet)));

    if let Some(r) = race
        && !r.racial_abilities.is_empty()
    {
        let names: Vec<String> = r
            .racial_abilities
            .iter()
            .map(|ab| {
                templates
                    .get_passive(ab)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| ab.replace('_', " "))
            })
            .collect();
        lines.push(format!("  Traits:     {}", names.join(", ")));
    }
    if let Some(c) = class {
        if c.uses_skill_groups() {
            let chosen_groups = if flow.create_buffer.customize_skills == Some(true) {
                &flow.create_buffer.selected_groups
            } else {
                &c.default_groups
            };
            let chosen_skills = if flow.create_buffer.customize_skills == Some(true) {
                &flow.create_buffer.selected_standalone_skills
            } else {
                &c.default_skills
            };
            let mut group_names: Vec<String> = Vec::new();
            for gid in c.base_groups.iter().chain(chosen_groups.iter()) {
                let n = templates
                    .get_skill_group(gid)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| gid.replace('_', " "));
                if !group_names.contains(&n) {
                    group_names.push(n);
                }
            }
            if !group_names.is_empty() {
                lines.push(format!("  Groups:     {}", group_names.join(", ")));
            }
            if !chosen_skills.is_empty() {
                let snames: Vec<String> = chosen_skills
                    .iter()
                    .map(|sid| {
                        templates
                            .get_skill(sid)
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| sid.replace('_', " "))
                    })
                    .collect();
                lines.push(format!("  Skills:     {}", snames.join(", ")));
            }
            let cp = if flow.create_buffer.customize_skills == Some(true) {
                flow.create_buffer.creation_points_spent
            } else {
                oxide_core::calculate_creation_cp(templates, &c.id, chosen_groups, chosen_skills)
            };
            lines.push(format!("  CP:         {cp}/{}", c.creation_points));
        } else {
            let mut skill_list: Vec<String> = Vec::new();
            for auto in &c.auto_skills {
                let n = templates
                    .get_skill(auto)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| auto.replace('_', " "));
                skill_list.push(n);
            }
            for selected in &flow.create_buffer.selected_skills {
                if !c.auto_skills.contains(selected) {
                    let n = templates
                        .get_skill(selected)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| selected.replace('_', " "));
                    skill_list.push(n);
                }
            }
            if !skill_list.is_empty() {
                lines.push(format!("  Skills:     {}", skill_list.join(", ")));
            }
        }
        if !c.starting_items.is_empty() {
            let item_names: Vec<String> = c
                .starting_items
                .iter()
                .map(|id| {
                    templates
                        .get_item(id)
                        .map(|it| it.name.clone())
                        .unwrap_or_else(|| id.replace('_', " "))
                })
                .collect();
            lines.push(format!("  Equipment:  {}", item_names.join(", ")));
        }
    }
    if !description.is_empty() {
        let first = description.lines().next().unwrap_or("");
        lines.push(format!("  Desc:       {first}"));
        if description.lines().count() > 1 {
            lines.push("              ...".to_string());
        }
    }

    lines.push(String::new());
    lines.push(
        "{yellow}[Y]{/} Accept & Enter World | {yellow}[E <section>]{/} Edit | {yellow}[N]{/} Cancel"
            .to_string(),
    );
    lines.push(
        "{dim}Sections: name, race, class, gender, stats, alignment, deity, skills, appearance, desc, spawn.{/}"
            .to_string(),
    );
    lines
}

// ---------------------------------------------------------------------------
// Spawn Selection
// ---------------------------------------------------------------------------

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
    lines.push(step_header(flow, "Choose Your Starting Location"));

    if available.is_empty() {
        lines.push(
            "No spawn points are configured. You will appear in the Void until a starting location becomes available."
                .to_string(),
        );
        lines.push("{yellow}Press Enter to continue.{/}".to_string());
        return lines;
    }

    for (i, (area_id, spawn)) in available.iter().enumerate() {
        let area_name = templates
            .get_area(area_id)
            .map(|a| a.name.as_str())
            .unwrap_or(area_id);
        lines.push(format!(
            "  {}. {{bold}}{}{{/}} — {} ({area_name})",
            i + 1,
            spawn.label,
            spawn.description
        ));
    }

    lines.push(String::new());
    lines.push(format!(
        "{{yellow}}Pick a starting location (1-{}, or name):{{/}}",
        available.len()
    ));
    lines.push(nav_hint(flow));
    lines
}

// ---------------------------------------------------------------------------
// WHO list (kept plain-text for shared use with in-game `who` and unit tests)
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

        let lines = format_menu_line(&items, 80);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "A Option | B Option | C Option");

        let lines = format_menu_line(&items, 20);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "A Option | B Option");
        assert_eq!(lines[1], "C Option");

        let lines = format_menu_line(&items, 15);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "A Option");
        assert_eq!(lines[1], "B Option");
        assert_eq!(lines[2], "C Option");

        let lines = format_menu_line(&items, 25);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "A Option | B Option");
        assert_eq!(lines[1], "C Option");
    }

    #[test]
    fn test_phase6_list_who_for_filters_wizin_and_sorts() {
        let mut world = World::new();
        let mut reg = ConnectionRegistry::new();

        let (tx1, _rx1) = crate::ClientSender::channel();
        let (tx2, _rx2) = crate::ClientSender::channel();
        let (tx3, _rx3) = crate::ClientSender::channel();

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

        let player_who = list_who_for(&world, &reg, oxide_core::AccessLevel::Player);
        assert!(player_who.iter().any(|l| l == "Players online (2):"));
        assert!(!player_who.iter().any(|l| l.contains("HiddenAdmin")));
        let alpha_idx = player_who.iter().position(|l| l.contains("Alpha")).unwrap();
        let zeta_idx = player_who.iter().position(|l| l.contains("Zeta")).unwrap();
        assert!(alpha_idx < zeta_idx);
        assert!(player_who[alpha_idx].contains("[Lv 3] Alpha [Ghost]"));
        assert!(player_who[zeta_idx].contains("[Lv 5 Elf Mage] Zeta"));

        let admin_who = list_who_for(&world, &reg, oxide_core::AccessLevel::Admin);
        assert!(admin_who.iter().any(|l| l == "Players online (2):"));
        assert!(!admin_who.iter().any(|l| l.contains("HiddenAdmin")));

        let admin_hl_who =
            list_who_for_observer(&world, &reg, oxide_core::AccessLevel::Admin, true);
        assert!(admin_hl_who.iter().any(|l| l == "Players online (3):"));
        assert!(
            admin_hl_who
                .iter()
                .any(|l| l.contains("HiddenAdmin") && l.contains("[Wizin]"))
        );
    }
}
