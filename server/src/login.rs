mod handlers;
mod prompt;
mod state;

pub use state::{
    ChangePasswordSubstate, CharacterCreateSubstate, CharacterSelectSubstate, LoginState,
    LoginSubstate,
};

pub use prompt::{list_who, list_who_for, list_who_for_observer};

use tokio::sync::Mutex;

use oxide_core::templates::TemplateRegistry;
use oxide_core::{AccessLevel, Entity, World};

use crate::registry::ConnectionRegistry;

/// Temporary buffer for character creation wizard data.
#[derive(Debug, Clone, Default)]
pub struct CharacterCreateBuffer {
    pub name: Option<String>,
    pub race: Option<String>,
    pub class: Option<String>,
    pub gender: Option<String>,
    pub pronoun_subject: Option<String>,
    pub pronoun_object: Option<String>,
    pub pronoun_possessive: Option<String>,
    pub spawn_key: Option<String>,
    pub attributes: Option<oxide_core::Attributes>,
    pub alignment: Option<String>,
    pub deity: Option<String>,
    pub appearance_height: Option<u8>,
    pub appearance_weight: Option<u16>,
    pub appearance_build: Option<String>,
    pub appearance_hair_style: Option<String>,
    pub appearance_hair_color: Option<String>,
    pub appearance_eye_color: Option<String>,
    pub appearance_skin_tone: Option<String>,
    pub age: Option<u16>,
    pub description: Option<String>,
    pub selected_skills: Vec<String>,
    pub customize_skills: Option<bool>,
    pub selected_groups: Vec<String>,
    pub selected_standalone_skills: Vec<String>,
    pub creation_points_spent: u16,
}

/// Owns all login / character-creation state. Kept independent of the
/// [`Connection`](crate::Connection) trait so it can be unit-tested without
/// transport infrastructure.
///
/// # Output model
///
/// Handlers return `Vec<String>` for display. Side-effects (echo, disconnect,
/// entity registration) are derived from state or tracked as flags that the
/// caller MUST apply:
///
/// 1. Call [`handle_input`](LoginFlow::handle_input) → get messages.
/// 2. Read [`expects_hidden_input`](LoginFlow::expects_hidden_input) → sync `set_echo()` on change.
/// 3. Send messages via `parse_tags(...).render(ansi, allow_blink)`.
/// 4. Read [`take_entity_just_spawned`](LoginFlow::take_entity_just_spawned) → register entity.
/// 5. Read [`take_disconnect`](LoginFlow::take_disconnect) → call `conn.disconnect()`.
pub struct LoginFlow {
    pub(crate) state: LoginState,
    create_buffer: CharacterCreateBuffer,
    /// Number of failed login attempts (reset on successful login).
    pub strikes: u8,
    /// The authenticated account ID (set after password/apikey verification or signup).
    pub account_id: Option<i64>,
    /// The authenticated account's display username.
    pub account_username: Option<String>,
    /// The authenticated account's access level.
    pub account_access: AccessLevel,
    /// Client terminal width reported by NAWS (0 = unknown, defaults to 80 on save).
    pub client_screen_width: u16,
    /// When `true`, completing an edited step jumps back to the Confirm screen.
    pub return_to_confirm: bool,

    /// The player entity after a successful login or character creation.
    entity: Option<Entity>,
    /// Set to `true` when `entity` is freshly spawned (one-shot flag).
    entity_just_spawned: bool,

    /// Optional peer IP address for per-IP login/account-creation rate limits.
    pub peer_ip: Option<std::net::IpAddr>,
    /// Whether the caller should disconnect the connection.
    pub disconnect_requested: bool,
}

impl Default for LoginFlow {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginFlow {
    pub fn new() -> Self {
        LoginFlow {
            state: LoginState::Login(LoginSubstate::Connected),
            create_buffer: CharacterCreateBuffer::default(),
            strikes: 0,
            account_id: None,
            account_username: None,
            account_access: AccessLevel::Player,
            client_screen_width: 80,
            return_to_confirm: false,
            entity: None,
            entity_just_spawned: false,
            peer_ip: None,
            disconnect_requested: false,
        }
    }

    // -- accessors -----------------------------------------------------------

    pub fn state(&self) -> &LoginState {
        &self.state
    }

    /// Whether the current state expects secret input (passwords).
    pub fn expects_hidden_input(&self) -> bool {
        self.state.expects_hidden_input()
    }

    /// Returns the disconnect flag and resets it to `false`.
    pub fn take_disconnect(&mut self) -> bool {
        std::mem::take(&mut self.disconnect_requested)
    }

    pub fn entity(&self) -> Option<Entity> {
        self.entity
    }

    /// Return to the character selection menu while preserving account identity.
    pub fn return_to_character_select(&mut self) {
        self.entity = None;
        self.entity_just_spawned = false;
        self.return_to_confirm = false;
        self.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    }

    /// Log out of the current account and return to the username prompt.
    pub fn logout_to_username(&mut self) {
        self.entity = None;
        self.entity_just_spawned = false;
        self.return_to_confirm = false;
        self.account_id = None;
        self.account_username = None;
        self.account_access = AccessLevel::Player;
        self.strikes = 0;
        self.state = LoginState::Login(LoginSubstate::Username);
    }

    /// Returns `true` if a new entity was spawned during the last
    /// [`handle_input`](LoginFlow::handle_input) call, and resets the flag.
    pub fn take_entity_just_spawned(&mut self) -> bool {
        std::mem::take(&mut self.entity_just_spawned)
    }

    // -- dispatch ------------------------------------------------------------

    /// Dispatch the user's input to the handler corresponding to the current
    /// [`LoginState`]. Returns lines to display (may contain `{color}` tags).
    pub async fn handle_input(
        &mut self,
        input: &str,
        db: Option<&Mutex<oxide_data::Database>>,
        templates: Option<&TemplateRegistry>,
        world: &Mutex<World>,
        registry: &Mutex<ConnectionRegistry>,
    ) -> Vec<String> {
        let mut lines = match &self.state {
            LoginState::Login(sub) => match sub {
                LoginSubstate::Connected => handlers::handle_connected_state(self),
                LoginSubstate::Username => {
                    handlers::handle_username_state(self, input, db, templates).await
                }
                LoginSubstate::Password { username, attempts } => {
                    handlers::handle_password_state(
                        self,
                        input,
                        db,
                        username.clone(),
                        *attempts,
                        templates,
                    )
                    .await
                }
                LoginSubstate::AccountCreateConfirm { .. } => {
                    handlers::handle_account_create_confirm_state(self, input)
                }
                LoginSubstate::AccountCreatePassword { username } => {
                    let u = username.clone();
                    handlers::handle_account_create_password_state(self, input, u)
                }
                LoginSubstate::AccountCreateConfirmPassword { username, password } => {
                    let u = username.clone();
                    let p = password.clone();
                    handlers::handle_account_create_confirm_password_state(
                        self, input, u, p, db, templates,
                    )
                    .await
                }
            },
            LoginState::CharacterSelect(sub) => match sub {
                CharacterSelectSubstate::List => {
                    handlers::handle_character_select_state(self, input, db, world, registry).await
                }
                CharacterSelectSubstate::ChangePassword(cp_sub) => match cp_sub {
                    ChangePasswordSubstate::Old => {
                        handlers::handle_change_password_old_state(self, input, db).await
                    }
                    ChangePasswordSubstate::New => {
                        handlers::handle_change_password_new_state(self, input)
                    }
                    ChangePasswordSubstate::Confirm { new_password } => {
                        let new_pw = new_password.clone();
                        handlers::handle_change_password_confirm_state(self, input, new_pw, db)
                            .await
                    }
                },
                CharacterSelectSubstate::CharacterDeleteConfirm { character_id, name } => {
                    let cid = *character_id;
                    let cname = name.clone();
                    handlers::handle_character_delete_confirm_state(
                        self, input, cid, cname, db, world,
                    )
                    .await
                }
                CharacterSelectSubstate::AccountDeleteConfirm => {
                    handlers::handle_account_delete_confirm_state(self, input, db, world).await
                }
                CharacterSelectSubstate::CharacterCreate(cc_sub) => match cc_sub {
                    CharacterCreateSubstate::Name => {
                        handlers::handle_character_create_name_state(
                            self, input, db, templates, world,
                        )
                        .await
                    }
                    CharacterCreateSubstate::Race(..) => {
                        handlers::handle_character_create_race_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Class(..) => {
                        handlers::handle_character_create_class_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Gender => {
                        handlers::handle_character_create_gender_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AttributesPickMethod => {
                        handlers::handle_attributes_pick_method_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AttributesPointBuy { .. } => {
                        handlers::handle_point_buy_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AttributesArray { .. } => {
                        handlers::handle_standard_array_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AttributesRoll { .. } => {
                        handlers::handle_roll_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Alignment => {
                        handlers::handle_alignment_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Deity(..) => {
                        handlers::handle_character_create_deity_state(self, input, templates)
                    }
                    CharacterCreateSubstate::SkillSelection { .. } => {
                        handlers::handle_skill_selection_state(self, input, templates)
                    }
                    CharacterCreateSubstate::SkillCustomizeChoice => {
                        handlers::handle_skill_customize_choice_state(self, input, templates)
                    }
                    CharacterCreateSubstate::SkillGroupCustomize { .. } => {
                        handlers::handle_skill_group_customize_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceMenu => {
                        handlers::handle_appearance_menu_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceHeight => {
                        handlers::handle_appearance_height_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceWeight => {
                        handlers::handle_appearance_weight_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceBuild(..) => {
                        handlers::handle_appearance_build_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceHairStyle => {
                        handlers::handle_appearance_hair_style_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceHairColor(..) => {
                        handlers::handle_appearance_hair_color_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceEyeColor(..) => {
                        handlers::handle_appearance_eye_color_state(self, input, templates)
                    }
                    CharacterCreateSubstate::AppearanceSkinTone(..) => {
                        handlers::handle_appearance_skin_tone_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Age => {
                        handlers::handle_age_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Description { .. } => {
                        handlers::handle_description_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Spawn => {
                        handlers::handle_spawn_select_state(self, input, templates)
                    }
                    CharacterCreateSubstate::Confirm => {
                        let mut w = world.lock().await;
                        handlers::handle_character_create_confirm_state(
                            self, input, db, &mut w, templates,
                        )
                        .await
                    }
                },
            },
            LoginState::Playing => Vec::new(),
        };

        if !lines.is_empty() && !lines[0].is_empty() {
            lines.insert(0, String::new());
        }
        lines
    }

    /// Return the lines that form the prompt for the current state.
    pub async fn show_state_prompt(
        &mut self,
        db: Option<&Mutex<oxide_data::Database>>,
        templates: Option<&TemplateRegistry>,
        world: Option<&Mutex<World>>,
        screen_width: u16,
    ) -> Vec<String> {
        match &self.state {
            LoginState::Login(sub) => match sub {
                LoginSubstate::Connected => {
                    self.state = LoginState::Login(LoginSubstate::Username);
                    vec!["{yellow}Enter your username:{/}".to_string()]
                }
                LoginSubstate::Username => {
                    vec!["{yellow}Enter your username:{/}".to_string()]
                }
                LoginSubstate::Password { .. } => {
                    vec!["{yellow}Password (Enter to go back):{/}".to_string()]
                }
                LoginSubstate::AccountCreateConfirm { username } => {
                    let safe_user = handlers::creation::helpers::escape_tags(username);
                    vec![format!(
                        "No account found for '{safe_user}'. {{yellow}}Create a new account? (y/n):{{/}}"
                    )]
                }
                LoginSubstate::AccountCreatePassword { .. } => {
                    vec![
                        "{yellow}Choose a password (8+ characters, Enter to cancel):{/}"
                            .to_string(),
                    ]
                }
                LoginSubstate::AccountCreateConfirmPassword { .. } => {
                    vec!["{yellow}Confirm password (Enter to cancel):{/}".to_string()]
                }
            },
            LoginState::CharacterSelect(sub) => match sub {
                CharacterSelectSubstate::List => {
                    prompt::go_to_character_select(self, db, templates, world, screen_width).await
                }
                CharacterSelectSubstate::ChangePassword(cp_sub) => match cp_sub {
                    ChangePasswordSubstate::Old => {
                        vec![
                            String::new(),
                            "{yellow}Enter current password (Enter to cancel):{/}".to_string(),
                        ]
                    }
                    ChangePasswordSubstate::New => {
                        vec![
                            String::new(),
                            "{yellow}Enter new password (8+ characters, Enter to cancel):{/}"
                                .to_string(),
                        ]
                    }
                    ChangePasswordSubstate::Confirm { .. } => {
                        vec![
                            String::new(),
                            "{yellow}Confirm new password (Enter to cancel):{/}".to_string(),
                        ]
                    }
                },
                CharacterSelectSubstate::CharacterDeleteConfirm { name, .. } => {
                    let safe_name = handlers::creation::helpers::escape_tags(name);
                    vec![
                        String::new(),
                        format!(
                            "{{red}}Permanent action:{{/}} type '{{bold}}{safe_name}{{/}}' to confirm deletion, or press Enter to cancel:"
                        ),
                    ]
                }
                CharacterSelectSubstate::AccountDeleteConfirm => {
                    vec![
                        String::new(),
                        "{red}Warning: this will permanently delete your account and ALL characters.{/}".to_string(),
                        "{yellow}Enter your password to confirm (or press Enter to cancel):{/}"
                            .to_string(),
                    ]
                }
                CharacterSelectSubstate::CharacterCreate(cc_sub) => match cc_sub {
                    CharacterCreateSubstate::Name => prompt::show_character_name_prompt(self),
                    CharacterCreateSubstate::Race(..) => {
                        prompt::show_character_race_prompt(self, templates)
                    }
                    CharacterCreateSubstate::Class(..) => {
                        if let Some(t) = templates {
                            prompt::show_character_class_prompt(self, t)
                        } else {
                            Vec::new()
                        }
                    }
                    CharacterCreateSubstate::Gender => {
                        if let Some(t) = templates {
                            prompt::show_character_gender_prompt(self, t)
                        } else {
                            Vec::new()
                        }
                    }
                    CharacterCreateSubstate::AttributesPickMethod => {
                        prompt::show_attribute_method_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AttributesPointBuy { .. } => {
                        prompt::show_point_buy_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AttributesArray { .. } => {
                        prompt::show_standard_array_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AttributesRoll { .. } => {
                        prompt::show_roll_prompt(self, templates)
                    }
                    CharacterCreateSubstate::Alignment => {
                        prompt::show_alignment_prompt(self, templates)
                    }
                    CharacterCreateSubstate::Deity(options) => {
                        prompt::show_character_deity_prompt(self, templates, options)
                    }
                    CharacterCreateSubstate::SkillSelection { .. } => {
                        prompt::show_skill_selection_prompt(self, templates)
                    }
                    CharacterCreateSubstate::SkillCustomizeChoice => {
                        prompt::show_skill_customize_choice_prompt(self, templates)
                    }
                    CharacterCreateSubstate::SkillGroupCustomize { .. } => {
                        prompt::show_skill_group_customize_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AppearanceMenu => {
                        prompt::show_appearance_menu_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AppearanceHeight => {
                        prompt::show_appearance_height_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AppearanceWeight => {
                        prompt::show_appearance_weight_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AppearanceBuild(options) => {
                        prompt::show_appearance_build_prompt(self, templates, options)
                    }
                    CharacterCreateSubstate::AppearanceHairStyle => {
                        prompt::show_appearance_hair_style_prompt(self, templates)
                    }
                    CharacterCreateSubstate::AppearanceHairColor(options) => {
                        prompt::show_appearance_hair_color_prompt(self, templates, options)
                    }
                    CharacterCreateSubstate::AppearanceEyeColor(options) => {
                        prompt::show_appearance_eye_color_prompt(self, templates, options)
                    }
                    CharacterCreateSubstate::AppearanceSkinTone(options) => {
                        prompt::show_appearance_skin_tone_prompt(self, templates, options)
                    }
                    CharacterCreateSubstate::Age => prompt::show_age_prompt(self, templates),
                    CharacterCreateSubstate::Description { .. } => {
                        prompt::show_description_prompt(self)
                    }
                    CharacterCreateSubstate::Spawn => {
                        if let Some(t) = templates {
                            prompt::show_spawn_prompt(self, t)
                        } else {
                            Vec::new()
                        }
                    }
                    CharacterCreateSubstate::Confirm => {
                        if let Some(t) = templates {
                            prompt::show_character_confirm(self, t)
                        } else {
                            Vec::new()
                        }
                    }
                },
            },
            LoginState::Playing => Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn in_state(&self, state: LoginState) -> bool {
        self.state == state
    }
}
