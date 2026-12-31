use oxide_core::templates::TemplateRegistry;

use super::super::super::super::LoginFlow;
use super::super::super::super::state::{
    CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::helpers::*;
use super::*;

fn cancel_creation(flow: &mut LoginFlow) -> Vec<String> {
    clear_create_buffer(flow);
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    vec!["Character creation cancelled.".to_string()]
}

fn fill_remaining_defaults(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) {
    let bounds = get_race_appearance_bounds(flow, templates);
    let (_, age_default, _) = race_age_bounds(flow, templates);
    let (h, w, build, hs, hc, ec, st, age) = default_appearance_for_race(&bounds, age_default);
    if flow.create_buffer.appearance_height.is_none() {
        flow.create_buffer.appearance_height = Some(h);
    }
    if flow.create_buffer.appearance_weight.is_none() {
        flow.create_buffer.appearance_weight = Some(w);
    }
    if flow.create_buffer.appearance_build.is_none() {
        flow.create_buffer.appearance_build = Some(build);
    }
    if flow.create_buffer.appearance_hair_style.is_none() {
        flow.create_buffer.appearance_hair_style = Some(hs);
    }
    if flow.create_buffer.appearance_hair_color.is_none() {
        flow.create_buffer.appearance_hair_color = Some(hc);
    }
    if flow.create_buffer.appearance_eye_color.is_none() {
        flow.create_buffer.appearance_eye_color = Some(ec);
    }
    if flow.create_buffer.appearance_skin_tone.is_none() {
        flow.create_buffer.appearance_skin_tone = Some(st);
    }
    if flow.create_buffer.age.is_none() {
        flow.create_buffer.age = Some(age);
    }
}

fn race_age_bounds(flow: &LoginFlow, templates: Option<&TemplateRegistry>) -> (u16, u16, u16) {
    flow.create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)))
        .map(|r| (r.effective_age_min(), r.age_default, r.age_max))
        .unwrap_or((20, 20, 100))
}

fn finish_appearance(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    if flow.return_to_confirm {
        flow.return_to_confirm = false;
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        Vec::new()
    } else {
        transition_to_description(flow);
        let _ = templates;
        Vec::new()
    }
}

fn skip_to_end_of_appearance(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    fill_remaining_defaults(flow, templates);
    let mut lines = vec!["Remaining appearance fields set to defaults.".to_string()];
    lines.extend(finish_appearance(flow, templates));
    lines
}

fn advance_to_build(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let bounds = get_race_appearance_bounds(flow, templates);
    if bounds.allowed_builds.is_empty() {
        flow.create_buffer.appearance_build = Some("average".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairStyle,
        ));
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceBuild(bounds.allowed_builds),
        ));
    }
    Vec::new()
}

fn advance_to_hair_color(
    flow: &mut LoginFlow,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let bounds = get_race_appearance_bounds(flow, templates);
    if bounds.allowed_hair_colors.is_empty() {
        flow.create_buffer.appearance_hair_color = Some("brown".to_string());
        advance_to_eye_color(flow, templates)
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairColor(bounds.allowed_hair_colors),
        ));
        Vec::new()
    }
}

fn advance_to_eye_color(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let bounds = get_race_appearance_bounds(flow, templates);
    if bounds.allowed_eye_colors.is_empty() {
        flow.create_buffer.appearance_eye_color = Some("brown".to_string());
        advance_to_skin_tone(flow, templates)
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceEyeColor(bounds.allowed_eye_colors),
        ));
        Vec::new()
    }
}

fn advance_to_skin_tone(flow: &mut LoginFlow, templates: Option<&TemplateRegistry>) -> Vec<String> {
    let bounds = get_race_appearance_bounds(flow, templates);
    if bounds.allowed_skin_tones.is_empty() {
        flow.create_buffer.appearance_skin_tone = Some("fair".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Age,
        ));
    } else {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceSkinTone(bounds.allowed_skin_tones),
        ));
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Appearance Menu (Customize / Accept Defaults / Randomize)
// ---------------------------------------------------------------------------

pub fn handle_appearance_menu_state(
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
            flow.return_to_confirm = false;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Confirm,
            ));
        } else {
            let class = flow
                .create_buffer
                .class
                .as_deref()
                .and_then(|cid| templates.and_then(|t| t.get_class(cid)));
            if let Some(c) = class.filter(|c| c.uses_skill_groups()) {
                let _ = c;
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
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Alignment,
                ));
            }
        }
        return Vec::new();
    }

    match lower.as_str() {
        "1" | "customize" | "custom" | "c" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceHeight,
            ));
            Vec::new()
        }
        "2" | "accept" | "keep" | "default" | "defaults" | "d" | "" => {
            fill_remaining_defaults(flow, templates);
            finish_appearance(flow, templates)
        }
        "3" | "random" | "randomize" | "r" => {
            let bounds = get_race_appearance_bounds(flow, templates);
            let (age_min, age_default, age_max) = race_age_bounds(flow, templates);
            let (h, w, build, hs, hc, ec, st, age) =
                randomize_appearance_for_race(&bounds, age_min, age_default, age_max);
            flow.create_buffer.appearance_height = Some(h);
            flow.create_buffer.appearance_weight = Some(w);
            flow.create_buffer.appearance_build = Some(build);
            flow.create_buffer.appearance_hair_style = Some(hs);
            flow.create_buffer.appearance_hair_color = Some(hc);
            flow.create_buffer.appearance_eye_color = Some(ec);
            flow.create_buffer.appearance_skin_tone = Some(st);
            flow.create_buffer.age = Some(age);
            vec!["Appearance randomized.".to_string()]
        }
        _ => vec![
            "{yellow}Pick 1 (Customize), 2 (Accept), 3 (Randomize), 'back', or 'cancel'.{/}"
                .to_string(),
        ],
    }
}

// ---------------------------------------------------------------------------
// Step-by-step appearance handlers
// ---------------------------------------------------------------------------

pub fn handle_appearance_height_state(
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
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceMenu,
        ));
        return Vec::new();
    }
    if lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let bounds = get_race_appearance_bounds(flow, templates);
    if trimmed.is_empty() {
        let default_h = flow
            .create_buffer
            .appearance_height
            .unwrap_or_else(|| bounds.effective_height_default());
        flow.create_buffer.appearance_height = Some(default_h);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceWeight,
        ));
        return Vec::new();
    }

    match parse_height_input(trimmed) {
        Some(height) if height >= bounds.height_min && height <= bounds.height_max => {
            flow.create_buffer.appearance_height = Some(height);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceWeight,
            ));
            Vec::new()
        }
        _ => vec![format!(
            "{{red}}Invalid height.{{/}} Enter between {} ({}\") and {} ({}\"), e.g. 5'10\" or 70.",
            format_height(bounds.height_min),
            bounds.height_min,
            format_height(bounds.height_max),
            bounds.height_max
        )],
    }
}

pub fn handle_appearance_weight_state(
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
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHeight,
        ));
        return Vec::new();
    }
    if lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let bounds = get_race_appearance_bounds(flow, templates);
    if trimmed.is_empty() {
        let default_w = flow
            .create_buffer
            .appearance_weight
            .unwrap_or_else(|| bounds.effective_weight_default());
        flow.create_buffer.appearance_weight = Some(default_w);
        return advance_to_build(flow, templates);
    }

    match trimmed
        .strip_suffix("lbs")
        .or_else(|| trimmed.strip_suffix("lb"))
        .unwrap_or(trimmed)
        .trim()
        .parse::<u16>()
    {
        Ok(weight) if weight >= bounds.weight_min && weight <= bounds.weight_max => {
            flow.create_buffer.appearance_weight = Some(weight);
            advance_to_build(flow, templates)
        }
        _ => vec![format!(
            "{{red}}Invalid weight.{{/}} Must be a number between {} and {} lbs.",
            bounds.weight_min, bounds.weight_max
        )],
    }
}

pub fn handle_appearance_build_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let input_lower = trimmed.to_ascii_lowercase();
    if input_lower == "cancel" {
        return cancel_creation(flow);
    }
    if input_lower == "back" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceWeight,
        ));
        return Vec::new();
    }
    if input_lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceBuild(opts),
        )) => opts.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceMenu,
            ));
            return vec!["{red}Session error. Returning to appearance menu.{/}".to_string()];
        }
    };

    if trimmed.is_empty() || options.is_empty() {
        let bounds = get_race_appearance_bounds(flow, templates);
        let default_build = flow
            .create_buffer
            .appearance_build
            .clone()
            .unwrap_or_else(|| bounds.effective_build_default());
        flow.create_buffer.appearance_build = Some(default_build);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairStyle,
        ));
        return Vec::new();
    }

    match match_option_index_or_trie(&input_lower, &options) {
        oxide_core::trie::NameMatch::One(build) => {
            flow.create_buffer.appearance_build = Some(build.clone());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceHairStyle,
            ));
            Vec::new()
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().cloned().collect();
            vec![format_ambiguous("build", &labels)]
        }
        oxide_core::trie::NameMatch::None => vec![format!(
            "{{red}}'{}' is not a valid build option.{{/}}",
            escape_tags(trimmed)
        )],
    }
}

pub fn handle_appearance_hair_style_state(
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
        advance_to_build(flow, templates);
        return Vec::new();
    }
    if lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let bounds = get_race_appearance_bounds(flow, templates);
    let style = if trimmed.is_empty() {
        flow.create_buffer
            .appearance_hair_style
            .clone()
            .unwrap_or_else(|| bounds.effective_hair_style_default())
    } else if !bounds.allowed_hair_styles.is_empty() {
        match match_option_index_or_trie(trimmed, &bounds.allowed_hair_styles) {
            oxide_core::trie::NameMatch::One(s) => s.clone(),
            oxide_core::trie::NameMatch::Ambiguous(matches) => {
                let labels: Vec<String> = matches.into_iter().cloned().collect();
                return vec![format_ambiguous("hair style", &labels)];
            }
            oxide_core::trie::NameMatch::None => {
                return vec![format!(
                    "{{red}}'{}' is not a valid hair style option.{{/}}",
                    escape_tags(trimmed)
                )];
            }
        }
    } else if !is_valid_hair_style(trimmed) {
        return vec![
            "{red}Invalid hair style.{/} Use 1-32 printable characters (no braces).".to_string(),
        ];
    } else {
        trimmed.to_string()
    };

    let is_bald = matches!(
        style.to_ascii_lowercase().as_str(),
        "bald" | "none" | "shaved"
    );
    flow.create_buffer.appearance_hair_style = Some(style);
    if is_bald {
        flow.create_buffer.appearance_hair_color = Some("none".to_string());
        advance_to_eye_color(flow, templates)
    } else {
        advance_to_hair_color(flow, templates)
    }
}

pub fn handle_appearance_hair_color_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let input_lower = trimmed.to_ascii_lowercase();
    if input_lower == "cancel" {
        return cancel_creation(flow);
    }
    if input_lower == "back" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairStyle,
        ));
        return Vec::new();
    }
    if input_lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairColor(opts),
        )) => opts.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceMenu,
            ));
            return vec!["{red}Session error. Returning to appearance menu.{/}".to_string()];
        }
    };

    if trimmed.is_empty() || options.is_empty() {
        let bounds = get_race_appearance_bounds(flow, templates);
        let default_color = flow
            .create_buffer
            .appearance_hair_color
            .clone()
            .filter(|c| c != "none")
            .unwrap_or_else(|| bounds.effective_hair_color_default());
        flow.create_buffer.appearance_hair_color = Some(default_color);
        return advance_to_eye_color(flow, templates);
    }

    match match_option_index_or_trie(&input_lower, &options) {
        oxide_core::trie::NameMatch::One(color) => {
            flow.create_buffer.appearance_hair_color = Some(color.clone());
            advance_to_eye_color(flow, templates)
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().cloned().collect();
            vec![format_ambiguous("hair color", &labels)]
        }
        oxide_core::trie::NameMatch::None => vec![format!(
            "{{red}}'{}' is not a valid hair color option.{{/}}",
            escape_tags(trimmed)
        )],
    }
}

pub fn handle_appearance_eye_color_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let input_lower = trimmed.to_ascii_lowercase();
    if input_lower == "cancel" {
        return cancel_creation(flow);
    }
    if input_lower == "back" {
        let is_bald = flow
            .create_buffer
            .appearance_hair_style
            .as_deref()
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "bald" | "none" | "shaved"));
        if is_bald {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceHairStyle,
            ));
        } else {
            advance_to_hair_color(flow, templates);
        }
        return Vec::new();
    }
    if input_lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceEyeColor(opts),
        )) => opts.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceMenu,
            ));
            return vec!["{red}Session error. Returning to appearance menu.{/}".to_string()];
        }
    };

    if trimmed.is_empty() || options.is_empty() {
        let bounds = get_race_appearance_bounds(flow, templates);
        let default_color = flow
            .create_buffer
            .appearance_eye_color
            .clone()
            .unwrap_or_else(|| bounds.effective_eye_color_default());
        flow.create_buffer.appearance_eye_color = Some(default_color);
        return advance_to_skin_tone(flow, templates);
    }

    match match_option_index_or_trie(&input_lower, &options) {
        oxide_core::trie::NameMatch::One(color) => {
            flow.create_buffer.appearance_eye_color = Some(color.clone());
            advance_to_skin_tone(flow, templates)
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().cloned().collect();
            vec![format_ambiguous("eye color", &labels)]
        }
        oxide_core::trie::NameMatch::None => vec![format!(
            "{{red}}'{}' is not a valid eye color option.{{/}}",
            escape_tags(trimmed)
        )],
    }
}

pub fn handle_appearance_skin_tone_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let trimmed = input.trim();
    let input_lower = trimmed.to_ascii_lowercase();
    if input_lower == "cancel" {
        return cancel_creation(flow);
    }
    if input_lower == "back" {
        advance_to_eye_color(flow, templates);
        return Vec::new();
    }
    if input_lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceSkinTone(opts),
        )) => opts.clone(),
        _ => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceMenu,
            ));
            return vec!["{red}Session error. Returning to appearance menu.{/}".to_string()];
        }
    };

    if trimmed.is_empty() || options.is_empty() {
        let bounds = get_race_appearance_bounds(flow, templates);
        let default_tone = flow
            .create_buffer
            .appearance_skin_tone
            .clone()
            .unwrap_or_else(|| bounds.effective_skin_tone_default());
        flow.create_buffer.appearance_skin_tone = Some(default_tone);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Age,
        ));
        return Vec::new();
    }

    match match_option_index_or_trie(&input_lower, &options) {
        oxide_core::trie::NameMatch::One(tone) => {
            flow.create_buffer.appearance_skin_tone = Some(tone.clone());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Age,
            ));
            Vec::new()
        }
        oxide_core::trie::NameMatch::Ambiguous(matches) => {
            let labels: Vec<String> = matches.into_iter().cloned().collect();
            vec![format_ambiguous("skin tone", &labels)]
        }
        oxide_core::trie::NameMatch::None => vec![format!(
            "{{red}}'{}' is not a valid skin tone option.{{/}}",
            escape_tags(trimmed)
        )],
    }
}

pub fn handle_age_state(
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
        advance_to_skin_tone(flow, templates);
        return Vec::new();
    }
    if lower == "skip" {
        return skip_to_end_of_appearance(flow, templates);
    }

    let (age_min, age_default, age_max) = race_age_bounds(flow, templates);
    if trimmed.is_empty() {
        flow.create_buffer.age = Some(flow.create_buffer.age.unwrap_or(age_default));
        return finish_appearance(flow, templates);
    }

    match trimmed.parse::<u16>() {
        Ok(age) if age >= age_min && age <= age_max => {
            flow.create_buffer.age = Some(age);
            finish_appearance(flow, templates)
        }
        _ => vec![format!(
            "{{red}}Invalid age.{{/}} Must be a number between {} and {} (Enter for {}).",
            age_min, age_max, age_default
        )],
    }
}

// ---------------------------------------------------------------------------
// Multi-line Description Editor
// ---------------------------------------------------------------------------

pub fn handle_description_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut state_lines = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description { lines, .. },
        )) => lines.clone(),
        _ => return Vec::new(),
    };

    let trimmed = input.trim();

    if trimmed == "/cancel" {
        return cancel_creation(flow);
    }
    if trimmed == "/back" {
        if flow.return_to_confirm {
            flow.return_to_confirm = false;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Confirm,
            ));
        } else {
            transition_to_appearance_menu(flow);
        }
        return Vec::new();
    }
    if trimmed.eq_ignore_ascii_case("/h") || trimmed.eq_ignore_ascii_case("/help") {
        return vec![
            "Description editor commands:".to_string(),
            "  .        Save description and continue (blank to skip)".to_string(),
            "  /l       List current lines".to_string(),
            "  /r       Preview rendered description".to_string(),
            "  /d [n]   Delete last line, or line number n".to_string(),
            "  /c       Clear all lines".to_string(),
            "  /back    Go back".to_string(),
            "  /cancel  Cancel character creation".to_string(),
        ];
    }
    if trimmed.eq_ignore_ascii_case("/l") {
        if state_lines.is_empty() {
            return vec!["(description is empty)".to_string()];
        }
        return state_lines
            .iter()
            .enumerate()
            .map(|(i, l)| format!("{:>2}: {}", i + 1, escape_tags(l)))
            .collect();
    }
    if trimmed.eq_ignore_ascii_case("/r") {
        if state_lines.is_empty() {
            return vec!["(description is empty)".to_string()];
        }
        let mut out = vec!["{bold}{cyan}--- Description Preview ---{/}".to_string()];
        for l in &state_lines {
            out.push(oxide_core::format::sanitize_player_markup(l));
        }
        out.push("{cyan}---------------------------{/}".to_string());
        return out;
    }
    if trimmed.eq_ignore_ascii_case("/c") {
        state_lines.clear();
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description {
                lines: state_lines,
                banner_shown: true,
            },
        ));
        return vec!["Description cleared.".to_string()];
    }
    if trimmed.eq_ignore_ascii_case("/d") {
        let msg = if state_lines.pop().is_some() {
            format!(
                "Last line deleted ({} line(s) remaining).",
                state_lines.len()
            )
        } else {
            "Description is already empty.".to_string()
        };
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description {
                lines: state_lines,
                banner_shown: true,
            },
        ));
        return vec![msg];
    }
    if let Some(rest) = trimmed
        .strip_prefix("/d ")
        .or_else(|| trimmed.strip_prefix("/D "))
    {
        return match rest.trim().parse::<usize>() {
            Ok(n) if n >= 1 && n <= state_lines.len() => {
                state_lines.remove(n - 1);
                let remaining = state_lines.len();
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Description {
                        lines: state_lines,
                        banner_shown: true,
                    },
                ));
                vec![format!("Deleted line {n} ({remaining} line(s) remaining).")]
            }
            _ => vec![format!(
                "{{red}}Invalid line number.{{/}} Use 1..={}.",
                state_lines.len()
            )],
        };
    }

    if trimmed == "." {
        let desc = state_lines
            .iter()
            .map(|l| oxide_core::format::sanitize_player_markup(l))
            .collect::<Vec<_>>()
            .join("\n");
        flow.create_buffer.description = Some(desc);
        if flow.return_to_confirm {
            flow.return_to_confirm = false;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Confirm,
            ));
            return Vec::new();
        }
        return transition_to_spawn(flow, templates);
    }

    let creation_rules = &oxide_core::game_rules().creation;
    let max_desc_lines = creation_rules.max_description_lines;
    let max_desc_bytes = creation_rules.max_description_bytes;

    if state_lines.len() >= max_desc_lines {
        return vec![format!(
            "{{yellow}}Description cannot exceed {max_desc_lines} lines.{{/}} Enter '.' to finish or '/d' to remove a line."
        )];
    }

    let current_bytes: usize = state_lines.iter().map(|l| l.len() + 1).sum();
    if current_bytes + input.len() + 1 > max_desc_bytes {
        return vec![format!(
            "{{yellow}}Description cannot exceed {max_desc_bytes} bytes.{{/}} Enter '.' to finish or '/d' to remove a line."
        )];
    }

    state_lines.push(input.to_string());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Description {
            lines: state_lines,
            banner_shown: true,
        },
    ));
    Vec::new()
}
