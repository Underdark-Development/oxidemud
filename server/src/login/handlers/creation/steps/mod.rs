use super::super::super::LoginFlow;

mod appearance;
mod attributes;
mod persistence;
mod selection;

#[cfg(test)]
mod tests;

pub use appearance::{
    handle_age_state, handle_appearance_build_state, handle_appearance_eye_color_state,
    handle_appearance_hair_color_state, handle_appearance_hair_style_state,
    handle_appearance_height_state, handle_appearance_menu_state,
    handle_appearance_skin_tone_state, handle_appearance_weight_state, handle_description_state,
};
pub use attributes::{
    handle_attributes_pick_method_state, handle_point_buy_state, handle_roll_state,
    handle_skill_customize_choice_state, handle_skill_group_customize_state,
    handle_skill_selection_state, handle_standard_array_state,
};
pub use persistence::{handle_character_create_confirm_state, load_character};
pub use selection::{
    handle_alignment_state, handle_character_create_class_state,
    handle_character_create_deity_state, handle_character_create_gender_state,
    handle_character_create_name_state, handle_character_create_race_state,
    handle_character_select_state, handle_spawn_select_state,
};

pub(crate) use attributes::format_customize_choices;
pub(crate) use selection::allowed_alignments_for_flow;
use selection::{
    get_allowed_deities, get_race_appearance_bounds, transition_from_attributes,
    transition_to_appearance_menu, transition_to_description, transition_to_spawn,
};

pub fn clear_create_buffer(flow: &mut LoginFlow) {
    flow.return_to_confirm = false;
    flow.create_buffer.name = None;
    flow.create_buffer.race = None;
    flow.create_buffer.class = None;
    flow.create_buffer.gender = None;
    flow.create_buffer.pronoun_subject = None;
    flow.create_buffer.pronoun_object = None;
    flow.create_buffer.pronoun_possessive = None;
    flow.create_buffer.spawn_key = None;
    flow.create_buffer.attributes = None;
    flow.create_buffer.alignment = None;
    flow.create_buffer.deity = None;
    flow.create_buffer.appearance_height = None;
    flow.create_buffer.appearance_weight = None;
    flow.create_buffer.appearance_build = None;
    flow.create_buffer.appearance_hair_style = None;
    flow.create_buffer.appearance_hair_color = None;
    flow.create_buffer.appearance_eye_color = None;
    flow.create_buffer.appearance_skin_tone = None;
    flow.create_buffer.age = None;
    flow.create_buffer.description = None;
    flow.create_buffer.selected_skills.clear();
    flow.create_buffer.customize_skills = None;
    flow.create_buffer.selected_groups.clear();
    flow.create_buffer.selected_standalone_skills.clear();
    flow.create_buffer.creation_points_spent = 0;
}
