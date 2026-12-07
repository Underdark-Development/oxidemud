use oxide_core::templates::{SkillResolveError, TemplateRegistry};

use super::super::super::super::state::{
    CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
};
use super::super::super::super::LoginFlow;
use super::super::helpers::*;

pub fn handle_attributes_pick_method_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match input.trim() {
        "1" => {
            let attrs = [8u8; 6];
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPointBuy {
                    remaining: MAX_POINT_BUY_POINTS,
                    attrs,
                },
            ));
        }
        "2" => {
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesArray {
                    values: STANDARD_ARRAY,
                    assign_idx: 0,
                    attrs: [0u8; 6],
                },
            ));
        }
        "3" => {
            let rolls = roll_all_stats();
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesRoll {
                    rolls,
                    assign_idx: 0,
                    attrs: [0u8; 6],
                    rerolls: MAX_REROLLS,
                },
            ));
        }
        _ => {
            lines.push("Invalid selection. Pick 1, 2, or 3.".to_string());
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Point-Buy
// ---------------------------------------------------------------------------

pub fn handle_point_buy_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim().to_lowercase();

    if input == "done" || input == "d" || input == "c" || input == "confirm" {
        let state = match &flow.state {
            LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
            )) => (*remaining, *attrs),
            _ => return lines,
        };
        if state.0 > 0 {
            lines.push(format!(
                "You still have {} point(s) remaining. Use them or type 'reset' to start over.",
                state.0
            ));
            return lines;
        }
        flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
            state.1[0], state.1[1], state.1[2], state.1[3], state.1[4], state.1[5],
        ));
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Alignment,
        ));
        return lines;
    }

    if input == "reset" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy {
                remaining: MAX_POINT_BUY_POINTS,
                attrs: [8u8; 6],
            },
        ));
        return lines;
    }

    // Parse "stat+", "stat-", "stat=N", "stat N", or "stat+N"/"stat-N"
    if let Some((prefix, rest)) = input.split_once(['+', '-', '=', ' ']) {
        let idx = match stat_index(prefix) {
            Some(i) => i,
            None => {
                lines.push(
                    "Unknown stat. Use str/dex/int/wis/con/cha, or 'done' to finish.".to_string(),
                );
                return lines;
            }
        };

        let sep = input.as_bytes()[prefix.len()] as char;

        match sep {
            '+' | '-' => {
                let rest = rest.trim();
                let amount: u8 = if rest.is_empty() {
                    1
                } else {
                    match rest.parse() {
                        Ok(n) if n >= 1 => n,
                        _ => {
                            lines.push("Use +1 or -1 to adjust.".to_string());
                            return lines;
                        }
                    }
                };

                let state = match &flow.state {
                    LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                        CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
                    )) => (*remaining, *attrs),
                    _ => return lines,
                };
                let old_val = state.1[idx];

                if sep == '+' {
                    if old_val + amount > 18 {
                        lines.push(format!("Maximum stat value is 18 (currently {old_val})."));
                        return lines;
                    }
                    let mut cost = 0u8;
                    for v in old_val..old_val + amount {
                        cost += point_buy_cost(v).unwrap_or(0);
                    }
                    if cost > state.0 {
                        lines.push(format!(
                            "Not enough points. You have {} remaining, need {cost}.",
                            state.0
                        ));
                        return lines;
                    }
                    let mut new_attrs = state.1;
                    new_attrs[idx] = old_val + amount;
                    flow.state =
                        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                            CharacterCreateSubstate::AttributesPointBuy {
                                remaining: state.0 - cost,
                                attrs: new_attrs,
                            },
                        ));
                } else {
                    if old_val < 8 + amount {
                        lines.push(format!("Minimum stat value is 8 (currently {old_val})."));
                        return lines;
                    }
                    let mut refund = 0u8;
                    for v in old_val - amount..old_val {
                        refund += point_buy_cost(v).unwrap_or(0);
                    }
                    let mut new_attrs = state.1;
                    new_attrs[idx] = old_val - amount;
                    flow.state =
                        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                            CharacterCreateSubstate::AttributesPointBuy {
                                remaining: state.0 + refund,
                                attrs: new_attrs,
                            },
                        ));
                }
                return lines;
            }
            '=' | ' ' => {
                let val: u8 = match rest.trim().parse() {
                    Ok(v) => v,
                    Err(_) => {
                        lines.push("Usage: str=12, str+1, str-1, or 'done' to finish.".to_string());
                        return lines;
                    }
                };
                if !(8..=18).contains(&val) {
                    lines.push("Stats must be between 8 and 18.".to_string());
                    return lines;
                }
                let state = match &flow.state {
                    LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                        CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
                    )) => (*remaining, *attrs),
                    _ => return lines,
                };
                let old_val = state.1[idx];
                if val == old_val {
                    return lines;
                }
                let cost_change = if val > old_val {
                    let mut cost = 0u8;
                    for v in old_val..val {
                        cost += point_buy_cost(v).unwrap_or(0);
                    }
                    if cost > state.0 {
                        lines.push(format!(
                            "Not enough points. You have {} remaining, need {cost}.",
                            state.0
                        ));
                        return lines;
                    }
                    cost
                } else {
                    let mut refund = 0u8;
                    for v in val..old_val {
                        refund += point_buy_cost(v).unwrap_or(0);
                    }
                    refund
                };
                let mut new_attrs = state.1;
                new_attrs[idx] = val;
                let new_remaining = if val > old_val {
                    state.0 - cost_change
                } else {
                    state.0 + cost_change
                };
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesPointBuy {
                        remaining: new_remaining,
                        attrs: new_attrs,
                    },
                ));
                return lines;
            }
            _ => {}
        }
    }

    lines.push("Usage: str+1, dex-1, str=12, or 'done' to finish.".to_string());
    lines
}

// ---------------------------------------------------------------------------
// Standard Array
// ---------------------------------------------------------------------------

pub fn handle_standard_array_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    if input == "reset" {
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values: STANDARD_ARRAY,
                assign_idx: 0,
                attrs: [0u8; 6],
            },
        ));
        return lines;
    }

    let state = match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                values,
                assign_idx,
                attrs,
            },
        )) => (*values, *assign_idx, *attrs),
        _ => return lines,
    };

    if state.1 >= 6 {
        flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
            state.2[0], state.2[1], state.2[2], state.2[3], state.2[4], state.2[5],
        ));
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Alignment,
        ));
        return lines;
    }

    let value_to_assign = state.0[state.1];
    match stat_index(input) {
        Some(idx) => {
            if state.2[idx] != 0 {
                lines.push("That stat already has a value assigned. Pick another.".to_string());
                return lines;
            }
            let mut new_attrs = state.2;
            new_attrs[idx] = value_to_assign;
            let new_idx = state.1 + 1;
            if new_idx >= 6 {
                flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
                    new_attrs[0],
                    new_attrs[1],
                    new_attrs[2],
                    new_attrs[3],
                    new_attrs[4],
                    new_attrs[5],
                ));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Alignment,
                ));
            } else {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesArray {
                        values: state.0,
                        assign_idx: new_idx,
                        attrs: new_attrs,
                    },
                ));
            }
        }
        None => {
            lines.push(
                "Pick a stat name (str, dex, int, wis, con, cha) to assign the value to."
                    .to_string(),
            );
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Roll
// ---------------------------------------------------------------------------

pub fn handle_roll_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim().to_lowercase();

    if input == "reset" {
        let rolls = roll_all_stats();
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls,
                assign_idx: 0,
                attrs: [0u8; 6],
                rerolls: MAX_REROLLS,
            },
        ));
        return lines;
    }

    let state = match &flow.state {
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

    if state.3 > 0 && (input == "reroll" || input == "r") {
        let new_rolls = roll_all_stats();
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesRoll {
                rolls: new_rolls,
                assign_idx: 0,
                attrs: [0u8; 6],
                rerolls: state.3 - 1,
            },
        ));
        return lines;
    }

    if state.1 >= 6 {
        flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
            state.2[0], state.2[1], state.2[2], state.2[3], state.2[4], state.2[5],
        ));
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::Alignment,
        ));
        return lines;
    }

    let value_to_assign = state.0[state.1];
    match stat_index(&input) {
        Some(idx) => {
            if state.2[idx] != 0 {
                lines.push("That stat already has a value assigned. Pick another.".to_string());
                return lines;
            }
            let mut new_attrs = state.2;
            new_attrs[idx] = value_to_assign;
            let new_idx = state.1 + 1;
            if new_idx >= 6 {
                flow.create_buffer.attributes = Some(oxide_core::Attributes::new(
                    new_attrs[0],
                    new_attrs[1],
                    new_attrs[2],
                    new_attrs[3],
                    new_attrs[4],
                    new_attrs[5],
                ));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::Alignment,
                ));
            } else {
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
                    CharacterCreateSubstate::AttributesRoll {
                        rolls: state.0,
                        assign_idx: new_idx,
                        attrs: new_attrs,
                        rerolls: state.3,
                    },
                ));
            }
        }
        None => {
            if state.1 == 0 && state.3 > 0 {
                lines.push("Pick a stat name (str, dex, int, wis, con, cha) to assign, or type 'reroll' to discard all assignments and re-roll.".to_string());
            } else {
                lines.push(
                    "Pick a stat name (str, dex, int, wis, con, cha) to assign the rolled value."
                        .to_string(),
                );
            }
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Alignment Selection
// ---------------------------------------------------------------------------

pub fn handle_skill_selection_state(
    flow: &mut LoginFlow,
    input: &str,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim().to_lowercase();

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

    if input == "done" || input == "d" {
        flow.create_buffer.selected_skills = selected;
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceHeight,
        ));
        return lines;
    }

    if input == "list" || input == "l" {
        for skill_id in &pool {
            let display = templates
                .and_then(|t| t.get_skill(skill_id))
                .map(|s| format!("{} — {}", s.id, s.name))
                .unwrap_or_else(|| skill_id.clone());
            let chosen = if selected.contains(skill_id) {
                " [selected]"
            } else {
                ""
            };
            lines.push(format!("  {display}{chosen}"));
        }
        return lines;
    }

    let parts: Vec<&str> = input.splitn(2, ' ').collect();
    let (action, raw_target) = if parts.len() == 2 {
        (parts[0], parts[1])
    } else {
        ("add", parts[0])
    };

    let target_id = match resolve_skill_input(raw_target, templates, Some(&pool)) {
        Ok(id) => id,
        Err(msg) => {
            lines.push(msg);
            return lines;
        }
    };

    match action {
        "add" | "a" | "take" | "t" => {
            if templates.is_none() && !pool.contains(&target_id) {
                lines.push(format!("'{target_id}' is not a valid skill."));
                return lines;
            }
            if selected.contains(&target_id) {
                lines.push(format!("You already selected '{target_id}'."));
                return lines;
            }
            if selected.len() >= slots as usize {
                lines.push(format!(
                    "You can only select {slots} skills. Use 'remove' first."
                ));
                return lines;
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
        }
        "remove" | "r" | "rm" => {
            if !selected.contains(&target_id) {
                lines.push(format!("'{target_id}' is not selected."));
                return lines;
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
        }
        _ => {
            lines.push("Commands: add <skill>, remove <skill>, list, done".to_string());
        }
    }

    lines
}

fn resolve_skill_input(
    input: &str,
    templates: Option<&TemplateRegistry>,
    pool: Option<&[String]>,
) -> Result<String, String> {
    let templates = match templates {
        Some(t) => t,
        None => return Ok(input.to_string()),
    };

    match templates.resolve_skill(input, pool) {
        Ok(id) => Ok(id),
        Err(SkillResolveError::NotFound) => Err(format!("'{input}' is not a valid skill.")),
        Err(SkillResolveError::Multiple(candidates)) => {
            let names: Vec<String> = candidates
                .into_iter()
                .map(|(id, name)| format!("{id} ({name})"))
                .collect();
            Err(format!("Which skill did you mean? {}", names.join(", ")))
        }
    }
}

// ---------------------------------------------------------------------------
// Description
// ---------------------------------------------------------------------------
