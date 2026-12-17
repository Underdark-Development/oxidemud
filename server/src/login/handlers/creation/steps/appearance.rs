use oxide_core::templates::TemplateRegistry;

use super::super::super::super::state::{
    CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::super::super::LoginFlow;
use super::super::helpers::*;
use super::*;

pub fn handle_appearance_height_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let bounds = get_race_appearance_bounds(flow, templates);

    match input.parse::<u8>() {
        Ok(height) if height >= bounds.height_min && height <= bounds.height_max => {
            flow.create_buffer.appearance_height = Some(height);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceWeight,
            ));
        }
        _ => {
            lines.push(format!(
                "Invalid height. Must be a number between {} and {}.",
                bounds.height_min, bounds.height_max
            ));
        }
    }
    lines
}

pub fn handle_appearance_weight_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let bounds = get_race_appearance_bounds(flow, templates);

    match input.parse::<u16>() {
        Ok(weight) if weight >= bounds.weight_min && weight <= bounds.weight_max => {
            flow.create_buffer.appearance_weight = Some(weight);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AppearanceBuild(bounds.allowed_builds.clone()),
            ));
        }
        _ => {
            lines.push(format!(
                "Invalid weight. Must be a number between {} and {}.",
                bounds.weight_min, bounds.weight_max
            ));
        }
    }
    lines
}

pub fn handle_appearance_build_state(
    flow: &mut LoginFlow,
    input: &str,
    _templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let input_lower = input.to_lowercase();

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceBuild(opts),
        )) => opts.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let matched = match_option_index_or_name(&input_lower, &options);
    if let Some(build) = matched {
        flow.create_buffer.appearance_build = Some(build.clone());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairStyle,
        ));
    } else {
        lines.push(format!("'{}' is not a valid build option.", input));
    }
    lines
}

pub fn handle_appearance_hair_style_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    if input.is_empty() {
        lines.push("Hair style cannot be empty.".to_string());
        return lines;
    }
    flow.create_buffer.appearance_hair_style = Some(input.to_string());
    let bounds = get_race_appearance_bounds(flow, templates);
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceHairColor(bounds.allowed_hair_colors.clone()),
    ));
    lines
}

pub fn handle_appearance_hair_color_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let input_lower = input.to_lowercase();

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHairColor(opts),
        )) => opts.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let matched = match_option_index_or_name(&input_lower, &options);
    if let Some(color) = matched {
        flow.create_buffer.appearance_hair_color = Some(color.clone());
        let bounds = get_race_appearance_bounds(flow, templates);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceEyeColor(bounds.allowed_eye_colors.clone()),
        ));
    } else {
        lines.push(format!("'{}' is not a valid hair color option.", input));
    }
    lines
}

pub fn handle_appearance_eye_color_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let input_lower = input.to_lowercase();

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceEyeColor(opts),
        )) => opts.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let matched = match_option_index_or_name(&input_lower, &options);
    if let Some(color) = matched {
        flow.create_buffer.appearance_eye_color = Some(color.clone());
        let bounds = get_race_appearance_bounds(flow, templates);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceSkinTone(bounds.allowed_skin_tones.clone()),
        ));
    } else {
        lines.push(format!("'{}' is not a valid eye color option.", input));
    }
    lines
}

pub fn handle_appearance_skin_tone_state(
    flow: &mut LoginFlow,
    input: &str,
    _templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();
    let input_lower = input.to_lowercase();

    let options = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceSkinTone(opts),
        )) => opts.clone(),
        _ => {
            lines.push("Session error. Starting over.".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Name,
            ));
            return lines;
        }
    };

    let matched = match_option_index_or_name(&input_lower, &options);
    if let Some(tone) = matched {
        flow.create_buffer.appearance_skin_tone = Some(tone.clone());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Age,
        ));
    } else {
        lines.push(format!("'{}' is not a valid skin tone option.", input));
    }
    lines
}

pub fn handle_age_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    let race = flow
        .create_buffer
        .race
        .as_deref()
        .and_then(|r_id| templates.and_then(|t| t.get_race(r_id)));

    let (age_default, age_max) = match race {
        Some(r) => (r.age_default, r.age_max),
        None => (20, 100),
    };

    if input.is_empty() {
        flow.create_buffer.age = Some(age_default);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description { lines: Vec::new() },
        ));
        return lines;
    }

    match input.parse::<u16>() {
        Ok(age) if age >= age_default && age <= age_max => {
            flow.create_buffer.age = Some(age);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Description { lines: Vec::new() },
            ));
        }
        _ => {
            lines.push(format!(
                "Invalid age. Must be a number between {} and {}.",
                age_default, age_max
            ));
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Skill Selection
// ---------------------------------------------------------------------------

const MAX_DESC_LINES: usize = 20;

pub fn handle_description_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();

    let state_lines = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Description { lines },
        )) => lines.clone(),
        _ => return lines,
    };

    let trimmed = input.trim_end();

    if trimmed == "." && state_lines.is_empty() {
        flow.create_buffer.description = Some(String::new());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Spawn,
        ));
        return lines;
    }

    if trimmed == "." {
        let desc = state_lines.join("\n");
        flow.create_buffer.description = Some(desc);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Spawn,
        ));
        return lines;
    }

    if state_lines.len() >= MAX_DESC_LINES {
        lines.push(format!(
            "Description cannot exceed {MAX_DESC_LINES} lines. Enter '.' on a blank line to finish."
        ));
        return lines;
    }

    let mut new_lines = state_lines;
    new_lines.push(input.to_string());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Description { lines: new_lines },
    ));
    lines
}

// ---------------------------------------------------------------------------
// Spawn Selection
// ---------------------------------------------------------------------------
