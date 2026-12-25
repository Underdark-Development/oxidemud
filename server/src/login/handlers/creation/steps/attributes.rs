use oxide_core::templates::{SkillResolveError, TemplateRegistry};

use super::super::super::super::state::{
    CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::super::super::LoginFlow;
use super::super::helpers::*;
use super::*;

fn cancel_creation(flow: &mut LoginFlow) -> Vec<String> {
    clear_create_buffer(flow);
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    vec!["Character creation cancelled.".to_string()]
}

fn finish_attributes(
    flow: &mut LoginFlow,
    attrs: [u8; 6],
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
        attrs[0], attrs[1], attrs[2], attrs[3], attrs[4], attrs[5],
    ));
    if flow.return_to_confirm {
        flow.return_to_confirm = false;
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Confirm,
        ));
        Vec::new()
    } else {
        transition_from_attributes(flow, templates)
    }
}

pub fn handle_attributes_pick_method_state(
    flow: &mut LoginFlow,
    input: &str,
    _templates: Option<&TemplateRegistry>,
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
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Gender,
            ));
        }
        return Vec::new();
    }

    match lower.as_str() {
        "1" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPointBuy {
                    remaining: MAX_POINT_BUY_POINTS,
                    attrs: [8u8; 6],
                },
            ));
            Vec::new()
        }
        "2" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesArray {
                    values: STANDARD_ARRAY,
                    assign_idx: 0,
                    attrs: [0u8; 6],
                },
            ));
            Vec::new()
        }
        "3" => {
            let rolls = roll_all_stats();
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesRoll {
                    rolls,
                    assign_idx: 0,
                    attrs: [0u8; 6],
                    assign_order: [0usize; 6],
                    rerolls: MAX_REROLLS,
                },
            ));
            Vec::new()
        }
        _ => vec!["{red}Invalid selection.{/} Pick 1, 2, or 3.".to_string()],
    }
}

// ---------------------------------------------------------------------------
// Point-Buy (displays live resulting character stats; costs scale from 8..=18)
// ---------------------------------------------------------------------------

pub fn handle_point_buy_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim().to_ascii_lowercase();

    if input == "cancel" {
        return cancel_creation(flow);
    }
    if input == "back" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPickMethod,
        ));
        return Vec::new();
    }

    let (remaining, attrs) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
        )) => (*remaining, *attrs),
        _ => return Vec::new(),
    };

    if input == "done" || input == "d" || input == "c" || input == "confirm" {
        if remaining > 0 {
            return vec![format!(
                "{{yellow}}You still have {remaining} point(s) remaining.{{/}} Spend them or type 'reset' to start over."
            )];
        }
        return finish_attributes(flow, attrs, templates);
    }

    if input == "reset" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy {
                remaining: MAX_POINT_BUY_POINTS,
                attrs: [8u8; 6],
            },
        ));
        return Vec::new();
    }

    // Parse "str+", "str-", "str+2", "str +2", "str + 2", "str=15", "str 15".
    let (prefix, op, rest) = if let Some(pos) = input.find(['+', '-', '=']) {
        let p = input[..pos].trim();
        let ch = input.as_bytes()[pos] as char;
        let r = input[pos + 1..].trim();
        (p, ch, r)
    } else if let Some((p, r)) = input.split_once(' ') {
        (p.trim(), '=', r.trim())
    } else {
        return vec![
            "{yellow}Usage:{/} str+1, dex-1, str=12, 'reset', 'done', or 'back'.".to_string(),
        ];
    };

    let Some(idx) = stat_index(prefix) else {
        return vec![
            "{red}Unknown stat.{/} Use str/dex/int/wis/con/cha, or 'done' to finish.".to_string(),
        ];
    };

    let old_val = attrs[idx];

    match op {
        '+' | '-' => {
            let amount: u8 = if rest.is_empty() {
                1
            } else {
                match rest.parse::<u16>() {
                    Ok(n) if (1..=10).contains(&n) => n as u8,
                    _ => {
                        return vec![
                            "{red}Invalid adjustment.{/} Use a number from 1 to 10 (e.g. str+1)."
                                .to_string(),
                        ];
                    }
                }
            };

            if op == '+' {
                let Some(new_val) = old_val.checked_add(amount) else {
                    return vec![format!(
                        "{{red}}Cannot raise {} that far.{{/}}",
                        STAT_NAMES[idx]
                    )];
                };
                if new_val > 18 {
                    let offset = current_attr_offsets(
                        templates,
                        flow.create_buffer.race.as_deref(),
                        flow.create_buffer.class.as_deref(),
                    )[idx];
                    let shown_max = (18i16 + offset).clamp(3, 50);
                    return vec![format!(
                        "{{yellow}}{} is already near its maximum ({shown_max} max during creation).{{/}}",
                        STAT_NAMES[idx]
                    )];
                }
                let mut cost = 0u16;
                for v in old_val..new_val {
                    cost += point_buy_cost(v).unwrap_or(0) as u16;
                }
                if cost > remaining as u16 {
                    return vec![format!(
                        "{{red}}Not enough points.{{/}} You have {remaining} remaining, need {cost}."
                    )];
                }
                let mut new_attrs = attrs;
                new_attrs[idx] = new_val;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesPointBuy {
                        remaining: remaining - cost as u8,
                        attrs: new_attrs,
                    },
                ));
            } else {
                let Some(new_val) = old_val.checked_sub(amount) else {
                    return vec![format!(
                        "{{red}}Cannot lower {} that far.{{/}}",
                        STAT_NAMES[idx]
                    )];
                };
                if new_val < 8 {
                    let offset = current_attr_offsets(
                        templates,
                        flow.create_buffer.race.as_deref(),
                        flow.create_buffer.class.as_deref(),
                    )[idx];
                    let shown_min = (8i16 + offset).clamp(3, 50);
                    return vec![format!(
                        "{{yellow}}{} cannot be lowered below {shown_min}.{{/}}",
                        STAT_NAMES[idx]
                    )];
                }
                let mut refund = 0u16;
                for v in new_val..old_val {
                    refund += point_buy_cost(v).unwrap_or(0) as u16;
                }
                let mut new_attrs = attrs;
                new_attrs[idx] = new_val;
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesPointBuy {
                        remaining: remaining.saturating_add(refund.min(u8::MAX as u16) as u8),
                        attrs: new_attrs,
                    },
                ));
            }
            Vec::new()
        }
        '=' => {
            let target_shown: i16 = match rest.parse() {
                Ok(v) => v,
                Err(_) => {
                    return vec![
                        "{yellow}Usage:{/} str=12, str+1, str-1, or 'done' to finish.".to_string(),
                    ];
                }
            };
            let offset = current_attr_offsets(
                templates,
                flow.create_buffer.race.as_deref(),
                flow.create_buffer.class.as_deref(),
            )[idx];
            let base_val = target_shown - offset;
            if !(8..=18).contains(&base_val) {
                let lo = (8i16 + offset).clamp(3, 50);
                let hi = (18i16 + offset).clamp(3, 50);
                return vec![format!(
                    "{{yellow}}{} must be between {lo} and {hi}.{{/}}",
                    STAT_NAMES[idx]
                )];
            }
            let val = base_val as u8;
            if val == old_val {
                return Vec::new();
            }
            let mut new_attrs = attrs;
            new_attrs[idx] = val;
            let new_remaining = if val > old_val {
                let mut cost = 0u16;
                for v in old_val..val {
                    cost += point_buy_cost(v).unwrap_or(0) as u16;
                }
                if cost > remaining as u16 {
                    return vec![format!(
                        "{{red}}Not enough points.{{/}} You have {remaining} remaining, need {cost}."
                    )];
                }
                remaining - cost as u8
            } else {
                let mut refund = 0u16;
                for v in val..old_val {
                    refund += point_buy_cost(v).unwrap_or(0) as u16;
                }
                remaining.saturating_add(refund.min(u8::MAX as u16) as u8)
            };
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPointBuy {
                    remaining: new_remaining,
                    attrs: new_attrs,
                },
            ));
            Vec::new()
        }
        _ => vec!["{yellow}Usage:{/} str+1, dex-1, str=12, or 'done' to finish.".to_string()],
    }
}

// ---------------------------------------------------------------------------
// Standard Array
// ---------------------------------------------------------------------------

pub fn handle_standard_array_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim().to_ascii_lowercase();

    if input == "cancel" {
        return cancel_creation(flow);
    }
    if input == "back" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPickMethod,
        ));
        return Vec::new();
    }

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

    if input == "reset" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values: STANDARD_ARRAY,
                assign_idx: 0,
                attrs: [0u8; 6],
            },
        ));
        return Vec::new();
    }

    if input == "undo" {
        if assign_idx == 0 {
            return vec!["Nothing to undo.".to_string()];
        }
        let prev_idx = assign_idx - 1;
        let prev_val = values[prev_idx];
        let mut new_attrs = attrs;
        if let Some(pos) = new_attrs.iter().position(|&v| v == prev_val) {
            new_attrs[pos] = 0;
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values,
                assign_idx: prev_idx,
                attrs: new_attrs,
            },
        ));
        return Vec::new();
    }

    if assign_idx >= 6 {
        return finish_attributes(flow, attrs, templates);
    }

    let value_to_assign = values[assign_idx];
    match stat_index(&input) {
        Some(idx) => {
            if attrs[idx] != 0 {
                return vec![
                    "{yellow}That stat already has a value assigned. Pick another or type 'undo'.{/}"
                        .to_string(),
                ];
            }
            let mut new_attrs = attrs;
            new_attrs[idx] = value_to_assign;
            let new_idx = assign_idx + 1;
            if new_idx >= 6 {
                return finish_attributes(flow, new_attrs, templates);
            } else {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesArray {
                        values,
                        assign_idx: new_idx,
                        attrs: new_attrs,
                    },
                ));
            }
            Vec::new()
        }
        None => vec![
            "{yellow}Pick a stat (str/dex/int/wis/con/cha), 'undo', 'reset', or 'back'.{/}"
                .to_string(),
        ],
    }
}

// ---------------------------------------------------------------------------
// Roll
// ---------------------------------------------------------------------------

pub fn handle_roll_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let input = input.trim().to_ascii_lowercase();

    if input == "cancel" {
        return cancel_creation(flow);
    }
    if input == "back" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPickMethod,
        ));
        return Vec::new();
    }

    let (rolls, assign_idx, attrs, assign_order, rerolls) = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx,
                attrs,
                assign_order,
                rerolls,
            },
        )) => (*rolls, *assign_idx, *attrs, *assign_order, *rerolls),
        _ => return Vec::new(),
    };

    if input == "reset" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx: 0,
                attrs: [0u8; 6],
                assign_order: [0usize; 6],
                rerolls,
            },
        ));
        return Vec::new();
    }

    if input == "undo" {
        if assign_idx == 0 {
            return vec!["Nothing to undo.".to_string()];
        }
        let prev_idx = assign_idx - 1;
        let stat_to_clear = assign_order[prev_idx];
        let mut new_attrs = attrs;
        new_attrs[stat_to_clear] = 0;
        let mut new_order = assign_order;
        new_order[prev_idx] = 0;
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx: prev_idx,
                attrs: new_attrs,
                assign_order: new_order,
                rerolls,
            },
        ));
        return Vec::new();
    }

    if rerolls > 0 && (input == "reroll" || input == "r") {
        let new_rolls = roll_all_stats();
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls: new_rolls,
                assign_idx: 0,
                attrs: [0u8; 6],
                assign_order: [0usize; 6],
                rerolls: rerolls - 1,
            },
        ));
        return Vec::new();
    }

    if assign_idx >= 6 {
        return finish_attributes(flow, attrs, templates);
    }

    let value_to_assign = rolls[assign_idx];
    match stat_index(&input) {
        Some(idx) => {
            if attrs[idx] != 0 {
                return vec![
                    "{yellow}That stat already has a value assigned. Pick another or type 'undo'.{/}"
                        .to_string(),
                ];
            }
            let mut new_attrs = attrs;
            new_attrs[idx] = value_to_assign;
            let mut new_order = assign_order;
            new_order[assign_idx] = idx;
            let new_idx = assign_idx + 1;
            if new_idx >= 6 {
                return finish_attributes(flow, new_attrs, templates);
            } else {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesRoll {
                        rolls,
                        assign_idx: new_idx,
                        attrs: new_attrs,
                        assign_order: new_order,
                        rerolls,
                    },
                ));
            }
            Vec::new()
        }
        None => {
            if rerolls > 0 {
                vec![
                    "{yellow}Pick a stat (str/dex/int/wis/con/cha), 'reroll', 'undo', 'reset', or 'back'.{/}"
                        .to_string(),
                ]
            } else {
                vec![
                    "{yellow}Pick a stat (str/dex/int/wis/con/cha), 'undo', 'reset', or 'back'.{/}"
                        .to_string(),
                ]
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Skill Selection
// ---------------------------------------------------------------------------

pub fn handle_skill_selection_state(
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
            flow.return_to_confirm = false;
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Confirm,
            ));
        } else {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::Alignment,
            ));
        }
        return Vec::new();
    }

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

    if lower == "done!" || lower == "done" || lower == "d" {
        let max_selectable = (slots as usize).min(pool.len());
        if lower != "done!" && selected.len() < max_selectable {
            let rem = max_selectable - selected.len();
            return vec![format!(
                "{{yellow}}You still have {rem} skill pick(s) remaining.{{/}} Pick more or type 'done!' to continue without them."
            )];
        }
        flow.create_buffer.selected_skills = selected;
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

    if lower == "list" || lower == "l" {
        let mut lines = Vec::new();
        for (i, skill_id) in pool.iter().enumerate() {
            let name = templates
                .and_then(|t| t.get_skill(skill_id))
                .map(|s| s.name.as_str())
                .unwrap_or(skill_id);
            let marker = if selected.contains(skill_id) {
                "{green}[x]{/}"
            } else {
                "[ ]"
            };
            lines.push(format!("  {}. {marker} {name}", i + 1));
        }
        return lines;
    }

    if let Some(rest) = lower.strip_prefix("info ") {
        let target = rest.trim();
        let skill_id = match resolve_skill_token(target, templates, &pool) {
            Ok(id) => id,
            Err(msg) => return vec![format!("{{red}}{msg}{{/}}")],
        };
        if let Some(s) = templates.and_then(|t| t.get_skill(&skill_id)) {
            return vec![
                format!("{{bold}}{{cyan}}{}{{/}}", s.name),
                format!("  {}", s.description),
            ];
        }
        return vec![format!("No additional details for '{skill_id}'.")];
    }

    let parts: Vec<&str> = lower.splitn(2, ' ').collect();
    let (action, raw_target) = if parts.len() == 2 {
        (parts[0], parts[1].trim())
    } else {
        ("add", parts[0])
    };

    // Allow toggling by bare number (if already selected, remove it; else add it).
    let is_bare_number = parts.len() == 1 && raw_target.parse::<usize>().is_ok();
    let target_id = match resolve_skill_token(raw_target, templates, &pool) {
        Ok(id) => id,
        Err(msg) => return vec![format!("{{red}}{msg}{{/}}")],
    };
    let effective_action = if is_bare_number && selected.contains(&target_id) {
        "remove"
    } else {
        action
    };

    match effective_action {
        "add" | "a" | "take" | "t" => {
            if !pool.contains(&target_id) {
                return vec![format!(
                    "{{red}}'{}' is not available for your class.{{/}}",
                    escape_tags(raw_target)
                )];
            }
            if selected.contains(&target_id) {
                let name = templates
                    .and_then(|t| t.get_skill(&target_id))
                    .map(|s| s.name.as_str())
                    .unwrap_or(&target_id);
                return vec![format!("You already selected '{name}'.")];
            }
            if selected.len() >= slots as usize {
                return vec![format!(
                    "{{yellow}}You can only select {slots} skills.{{/}} Remove one first."
                )];
            }
            let mut new_selected = selected;
            new_selected.push(target_id);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::SkillSelection {
                    pool,
                    selected: new_selected,
                    slots,
                },
            ));
            Vec::new()
        }
        "remove" | "r" | "rm" => {
            if !selected.contains(&target_id) {
                return vec![format!(
                    "{{red}}'{}' is not selected.{{/}}",
                    escape_tags(raw_target)
                )];
            }
            let mut new_selected = selected;
            new_selected.retain(|s| s != &target_id);
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::SkillSelection {
                    pool,
                    selected: new_selected,
                    slots,
                },
            ));
            Vec::new()
        }
        _ => vec![
            "{yellow}Commands:{/} <num|skill> to toggle, add/remove <skill>, info <num|skill>, list, done, back, cancel."
                .to_string(),
        ],
    }
}

fn resolve_skill_token(
    input: &str,
    templates: Option<&TemplateRegistry>,
    pool: &[String],
) -> Result<String, String> {
    if let Ok(idx) = input.parse::<usize>() {
        if idx >= 1 && idx <= pool.len() {
            return Ok(pool[idx - 1].clone());
        }
        return Err(format!("Pick a skill number between 1 and {}.", pool.len()));
    }
    let Some(templates) = templates else {
        return if pool.iter().any(|p| p.eq_ignore_ascii_case(input)) {
            Ok(input.to_string())
        } else {
            Err(format!("'{input}' is not a valid skill."))
        };
    };

    match templates.resolve_skill(input, Some(pool)) {
        Ok(id) => Ok(id),
        Err(SkillResolveError::NotFound) => Err(format!("'{input}' is not a valid skill.")),
        Err(SkillResolveError::Multiple(candidates)) => {
            let names: Vec<String> = candidates.into_iter().map(|(_, name)| name).collect();
            Err(format!("Which skill did you mean? {}", names.join(", ")))
        }
    }
}
