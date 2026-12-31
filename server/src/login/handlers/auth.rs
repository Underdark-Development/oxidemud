use std::sync::Arc;

use tokio::sync::Mutex;

use oxide_core::AccessLevel;
use oxide_core::templates::TemplateRegistry;

use super::super::LoginFlow;
use super::super::state::{
    ChangePasswordSubstate, CharacterSelectSubstate, LoginState, LoginSubstate,
};
use super::creation::helpers::escape_tags;

// ---------------------------------------------------------------------------
// Handler helpers
// ---------------------------------------------------------------------------

/// Validates a username: 3-20 chars, alphanumeric plus hyphens and underscores.
fn is_valid_username(s: &str) -> bool {
    if s.len() < 3 || s.len() > 20 {
        return false;
    }
    s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn world_building_ready(templates: Option<&TemplateRegistry>) -> bool {
    match templates {
        Some(t) => !t.races.is_empty(),
        None => false,
    }
}

pub(crate) fn parse_access_level(s: &str) -> AccessLevel {
    match s.to_lowercase().as_str() {
        "builder" => AccessLevel::Builder,
        "immortal" => AccessLevel::Immortal,
        "god" => AccessLevel::God,
        "admin" => AccessLevel::Admin,
        _ => AccessLevel::Player,
    }
}

/// Check whether imminent-shutdown/restart login lockout blocks `access`.
/// Returns `Err(msg)` for blocked non-Immortal accounts, `Ok(Some(note))` for
/// Immortal+ accounts allowed through during lockout, or `Ok(None)` when open.
pub(crate) fn check_login_lockout(access: AccessLevel) -> Result<Option<String>, String> {
    let Some(info) = crate::shutdown::login_lockout_status() else {
        return Ok(None);
    };
    let remaining = crate::shutdown::format_remaining_duration(info.remaining_secs);
    if access < AccessLevel::Immortal {
        Err(format!(
            "{{yellow}}Server {} in progress ({} remaining). Logins are restricted to Immortals only — please try again shortly.{{/}}",
            info.kind, remaining
        ))
    } else {
        Ok(Some(format!(
            "{{yellow}}Note: Server {} in progress ({} remaining). Player logins are locked; Immortal access granted.{{/}}",
            info.kind, remaining
        )))
    }
}

/// Verify a password using Argon2 offloaded via `spawn_blocking`, guarded by
/// the server's RAM headroom check and concurrency semaphore. Never call while
/// holding a database or `World` mutex.
async fn verify_password_guarded(
    peer_ip: Option<std::net::IpAddr>,
    input_pw: String,
    password_hash: String,
) -> Result<bool, String> {
    if !crate::memory::has_memory_headroom(crate::memory::ARGON2_MEMORY_ESTIMATE_BYTES) {
        tracing::warn!(
            ip = ?peer_ip,
            "Rejected password verification: memory pressure active"
        );
        return Err(
            "Server is temporarily busy verifying logins. Please try again shortly.".to_string(),
        );
    }
    let _argon2_permit = crate::memory::argon2_semaphore()
        .acquire()
        .await
        .map_err(|_| {
            tracing::error!("Argon2 semaphore closed during password verification");
            "Authentication service unavailable.".to_string()
        })?;

    match tokio::task::spawn_blocking(move || {
        oxide_data::verify_password(&input_pw, &password_hash)
    })
    .await
    {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => {
            tracing::error!(error = %e, "Password verification failed");
            Err("Authentication error. Please try again.".to_string())
        }
        Err(e) => {
            tracing::error!(error = %e, "Password verification task failed");
            Err("Authentication error. Please try again.".to_string())
        }
    }
}

/// Hash a password using Argon2 offloaded via `spawn_blocking`, guarded by RAM
/// headroom check and semaphore. Never call while holding a lock.
async fn hash_password_guarded(
    peer_ip: Option<std::net::IpAddr>,
    password: String,
) -> Result<String, String> {
    if !crate::memory::has_memory_headroom(crate::memory::ARGON2_MEMORY_ESTIMATE_BYTES) {
        tracing::warn!(
            ip = ?peer_ip,
            "Rejected password hashing: memory pressure active"
        );
        return Err("Server is temporarily low on memory. Please try again shortly.".to_string());
    }
    let _argon2_permit = crate::memory::argon2_semaphore()
        .acquire()
        .await
        .map_err(|_| {
            tracing::error!("Argon2 semaphore closed during password hashing");
            "Authentication service unavailable.".to_string()
        })?;

    match tokio::task::spawn_blocking(move || oxide_data::hash_password(&password)).await {
        Ok(Ok(h)) => Ok(h),
        Ok(Err(e)) => {
            tracing::error!(error = %e, "Password hashing failed");
            Err("Password hashing error. Please try again.".to_string())
        }
        Err(e) => {
            tracing::error!(error = %e, "Password hashing task failed");
            Err("Password hashing error. Please try again.".to_string())
        }
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

pub fn handle_connected_state(flow: &mut LoginFlow) -> Vec<String> {
    flow.state = LoginState::Login(LoginSubstate::Username);
    Vec::new()
}

pub async fn handle_username_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input = input.trim();

    if crate::rate_limit::is_login_blocked(flow.peer_ip) {
        tracing::warn!(
            target: "security",
            ip = ?flow.peer_ip,
            "Rejected login attempt: IP in cooldown"
        );
        lines.push(
            "{red}Too many failed login attempts from your address. Please wait a minute.{/}"
                .to_string(),
        );
        flow.disconnect_requested = true;
        return lines;
    }

    // API key login: @apikey <key>
    if let Some(rest) = input.strip_prefix("@apikey")
        && (rest.is_empty() || rest.starts_with(' '))
    {
        let key = rest.trim();
        if key.is_empty() {
            lines.push("{yellow}Usage:{/} @apikey <your-api-key>".to_string());
            return lines;
        }
        let db = match db {
            Some(d) => d,
            None => return lines,
        };
        let (account_id, username, access_level) = {
            let db_guard = db.lock().await;
            match oxide_data::validate_api_key(db_guard.conn(), key, Some("spade")) {
                Ok(Some(t)) => t,
                Ok(None) => {
                    crate::rate_limit::record_failed_login(flow.peer_ip);
                    lines.push("{red}Invalid or expired API key.{/}".to_string());
                    flow.strikes += 1;
                    tracing::warn!(
                        target: "security",
                        ip = ?flow.peer_ip,
                        strikes = flow.strikes,
                        "Failed telnet @apikey authentication"
                    );
                    if flow.strikes >= 3 {
                        lines.push("{red}Too many failed attempts. Disconnecting.{/}".to_string());
                        flow.disconnect_requested = true;
                    }
                    return lines;
                }
                Err(e) => {
                    tracing::error!(error = %e, "Database error validating telnet API key");
                    lines.push(format!("{{red}}Database error: {e}{{/}}"));
                    return lines;
                }
            }
        };

        let parsed_access = parse_access_level(&access_level);
        let lockout_note = match check_login_lockout(parsed_access) {
            Ok(note) => note,
            Err(msg) => {
                lines.push(msg);
                flow.disconnect_requested = true;
                return lines;
            }
        };

        {
            let db_guard = db.lock().await;
            let _ = oxide_data::update_last_login(db_guard.conn(), account_id);
        }

        tracing::info!(
            account_id,
            username = %username,
            ip = ?flow.peer_ip,
            "Account authenticated via @apikey"
        );
        flow.strikes = 0;
        flow.account_id = Some(account_id);
        flow.account_access = parsed_access;
        let safe_user = escape_tags(&username);
        flow.account_username = Some(username);
        lines.push(format!(
            "{{green}}Welcome, {safe_user}!{{/}} (authenticated via API key)"
        ));
        if let Some(note) = lockout_note {
            lines.push(note);
        }
        if !world_building_ready(templates) {
            lines
                .push("World building is still in progress — please check back later.".to_string());
            flow.disconnect_requested = true;
            return lines;
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    let username = input;
    if !is_valid_username(username) {
        lines.push(
            "{red}Invalid username.{/} Use 3-20 letters, numbers, hyphens, or underscores."
                .to_string(),
        );
        flow.strikes += 1;
        if flow.strikes >= 3 {
            lines.push("{red}Too many failed attempts. Disconnecting.{/}".to_string());
            flow.disconnect_requested = true;
        }
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    let existing = {
        let db_guard = db.lock().await;
        match oxide_data::get_account_by_username(db_guard.conn(), username) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!(error = %e, "Database error looking up account during login");
                lines.push(format!("{{red}}Database error: {e}{{/}}"));
                return lines;
            }
        }
    };

    if let Some(acc) = existing {
        flow.state = LoginState::Login(LoginSubstate::Password {
            username: Arc::from(acc.username),
            attempts: 0,
        });
    } else if let Err(msg) = check_login_lockout(AccessLevel::Player) {
        lines.push(msg);
        flow.disconnect_requested = true;
    } else {
        flow.state = LoginState::Login(LoginSubstate::AccountCreateConfirm {
            username: Arc::from(username),
        });
    }
    lines
}

pub async fn handle_password_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    username: Arc<str>,
    attempts: u8,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input_pw = input.trim();

    if input_pw.is_empty() {
        flow.state = LoginState::Login(LoginSubstate::Username);
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    let (account_id, password_hash, access_level, display_name) = {
        let db_guard = db.lock().await;
        let account = match oxide_data::get_account_by_username(db_guard.conn(), &username) {
            Ok(Some(a)) => a,
            Ok(None) => {
                tracing::warn!(username = %username, "Account disappeared during password step");
                lines.push("{red}Account not found. Please try again.{/}".to_string());
                flow.state = LoginState::Login(LoginSubstate::Username);
                return lines;
            }
            Err(e) => {
                tracing::error!(error = %e, "Database error loading account for password verification");
                lines.push(format!("{{red}}Database error: {e}{{/}}"));
                return lines;
            }
        };
        (
            account.id,
            account.password_hash,
            account.access_level,
            account.username,
        )
    };

    let valid =
        match verify_password_guarded(flow.peer_ip, input_pw.to_string(), password_hash).await {
            Ok(v) => v,
            Err(msg) => {
                lines.push(format!("{{red}}{msg}{{/}}"));
                return lines;
            }
        };

    if valid {
        let parsed_access = parse_access_level(&access_level);
        let lockout_note = match check_login_lockout(parsed_access) {
            Ok(note) => note,
            Err(msg) => {
                lines.push(msg);
                flow.disconnect_requested = true;
                return lines;
            }
        };

        {
            let db_guard = db.lock().await;
            let _ = oxide_data::update_last_login(db_guard.conn(), account_id);
        }

        flow.strikes = 0;
        flow.account_id = Some(account_id);
        flow.account_access = parsed_access;
        let safe_user = escape_tags(&display_name);
        flow.account_username = Some(display_name);
        lines.push(format!("{{green}}Welcome back, {safe_user}!{{/}}"));
        if let Some(note) = lockout_note {
            lines.push(note);
        }
        if !world_building_ready(templates) {
            lines
                .push("World building is still in progress — please check back later.".to_string());
            flow.disconnect_requested = true;
            return lines;
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    } else {
        crate::rate_limit::record_failed_login(flow.peer_ip);
        let new_attempts = attempts + 1;
        tracing::warn!(
            target: "security",
            username = %username,
            ip = ?flow.peer_ip,
            attempt = new_attempts,
            "Failed password authentication"
        );
        if new_attempts >= 3 {
            lines.push("{red}Too many failed attempts. Disconnecting.{/}".to_string());
            flow.disconnect_requested = true;
        } else {
            lines.push(format!(
                "{{red}}Invalid password.{{/}} ({new_attempts}/3 attempts)"
            ));
            flow.state = LoginState::Login(LoginSubstate::Password {
                username,
                attempts: new_attempts,
            });
        }
    }
    lines
}

pub fn handle_account_create_confirm_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match input.trim().to_lowercase().as_str() {
        "y" | "yes" => {
            if let LoginState::Login(LoginSubstate::AccountCreateConfirm { username }) = &flow.state
            {
                let u = username.clone();
                flow.state =
                    LoginState::Login(LoginSubstate::AccountCreatePassword { username: u });
            }
        }
        "n" | "no" | "" => {
            flow.state = LoginState::Login(LoginSubstate::Username);
        }
        _ => {
            lines.push("{yellow}Please answer y or n.{/}".to_string());
        }
    }
    lines
}

pub fn handle_account_create_password_state(
    flow: &mut LoginFlow,
    input: &str,
    username: Arc<str>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let password = input.trim();
    if password.is_empty() {
        flow.state = LoginState::Login(LoginSubstate::Username);
        return lines;
    }
    if password.len() < 8 {
        lines.push("{red}Password must be at least 8 characters.{/}".to_string());
        return lines;
    }

    flow.state = LoginState::Login(LoginSubstate::AccountCreateConfirmPassword {
        username,
        password: Arc::from(password),
    });
    lines
}

pub async fn handle_account_create_confirm_password_state(
    flow: &mut LoginFlow,
    input: &str,
    username: Arc<str>,
    stored_password: Arc<str>,
    db: Option<&Mutex<oxide_data::Database>>,
    templates: Option<&TemplateRegistry>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let confirm = input.trim();
    if confirm.is_empty() {
        flow.state = LoginState::Login(LoginSubstate::Username);
        return lines;
    }

    if confirm != &*stored_password {
        lines.push("{red}Passwords do not match. Please try again.{/}".to_string());
        flow.state = LoginState::Login(LoginSubstate::AccountCreatePassword { username });
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => return lines,
    };

    if let Err(msg) = check_login_lockout(AccessLevel::Player) {
        lines.push(msg);
        flow.disconnect_requested = true;
        return lines;
    }

    if !crate::rate_limit::allow_account_creation(flow.peer_ip) {
        tracing::warn!(
            target: "security",
            ip = ?flow.peer_ip,
            "Rejected account creation: per-IP hourly limit exceeded"
        );
        lines.push(
            "{red}Too many accounts created from your address recently. Please try again later.{/}"
                .to_string(),
        );
        flow.disconnect_requested = true;
        return lines;
    }

    let hash = match hash_password_guarded(flow.peer_ip, stored_password.to_string()).await {
        Ok(h) => h,
        Err(msg) => {
            lines.push(format!("{{red}}{msg}{{/}}"));
            return lines;
        }
    };

    let new_account_id = {
        let db_guard = db.lock().await;
        match oxide_data::get_account_by_username(db_guard.conn(), &username) {
            Ok(Some(_)) => {
                lines.push(
                    "{red}That username was taken while you were choosing a password. Starting over.{/}"
                        .to_string(),
                );
                flow.state = LoginState::Login(LoginSubstate::Username);
                return lines;
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, "Database error checking existing username during account creation");
                lines.push(format!("{{red}}Database error: {e}{{/}}"));
                return lines;
            }
        }

        match oxide_data::create_account(db_guard.conn(), &username, &hash) {
            Ok(id) => {
                let _ = oxide_data::update_last_login(db_guard.conn(), id);
                id
            }
            Err(e) if oxide_data::is_unique_constraint_error(&e) => {
                lines.push(
                    "{red}That username was taken while you were choosing a password. Starting over.{/}"
                        .to_string(),
                );
                flow.state = LoginState::Login(LoginSubstate::Username);
                return lines;
            }
            Err(e) => {
                tracing::error!(username = %username, error = %e, "Database error creating account");
                lines.push(format!("{{red}}Account creation error: {e}{{/}}"));
                return lines;
            }
        }
    };

    tracing::info!(
        account_id = new_account_id,
        username = %username,
        ip = ?flow.peer_ip,
        "New account created"
    );

    flow.strikes = 0;
    flow.account_id = Some(new_account_id);
    flow.account_access = AccessLevel::Player;
    let safe_user = escape_tags(&username);
    flow.account_username = Some(username.to_string());
    lines.push(format!(
        "{{green}}Account created! Welcome, {safe_user}!{{/}}"
    ));
    if !world_building_ready(templates) {
        lines.push("World building is still in progress — please check back later.".to_string());
        flow.disconnect_requested = true;
        return lines;
    }
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    lines
}

pub async fn handle_change_password_old_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input_pw = input.trim();
    if input_pw.is_empty() {
        lines.push("Password change cancelled.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    if crate::rate_limit::is_login_blocked(flow.peer_ip) {
        lines
            .push("{red}Too many failed attempts. Please wait before trying again.{/}".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => {
            lines.push(
                "{red}Server error: database unavailable.{/} Password change cancelled."
                    .to_string(),
            );
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("{red}Session error.{/} Please log in again.".to_string());
            flow.logout_to_username();
            return lines;
        }
    };

    let password_hash = {
        let db_guard = db.lock().await;
        match oxide_data::get_account_by_id(db_guard.conn(), account_id) {
            Ok(Some(acc)) => acc.password_hash,
            Ok(None) => {
                lines.push("{red}Account not found.{/} Password change cancelled.".to_string());
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
            Err(e) => {
                tracing::error!(account_id, error = %e, "Database error loading account for password change");
                lines.push("{red}Database error.{/} Password change cancelled.".to_string());
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
        }
    };

    let valid =
        match verify_password_guarded(flow.peer_ip, input_pw.to_string(), password_hash).await {
            Ok(v) => v,
            Err(msg) => {
                lines.push(format!("{{red}}{msg}{{/}} Password change cancelled."));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
        };

    if valid {
        flow.strikes = 0;
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::New,
        ));
    } else {
        crate::rate_limit::record_failed_login(flow.peer_ip);
        flow.strikes += 1;
        tracing::warn!(
            target: "security",
            account_id,
            ip = ?flow.peer_ip,
            strikes = flow.strikes,
            "Failed current-password check during password change"
        );
        lines.push("{red}Invalid password.{/} Password change cancelled.".to_string());
        if flow.strikes >= 3 {
            lines.push("{red}Too many failed attempts. Disconnecting.{/}".to_string());
            flow.disconnect_requested = true;
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    }
    lines
}

pub fn handle_change_password_new_state(flow: &mut LoginFlow, input: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let new_pw = input.trim();
    if new_pw.is_empty() {
        lines.push("Password change cancelled.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }
    if new_pw.len() < 8 {
        lines.push("{red}Password must be at least 8 characters. Please try again.{/}".to_string());
        return lines;
    }

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
        ChangePasswordSubstate::Confirm {
            new_password: Arc::from(new_pw),
        },
    ));
    lines
}

pub async fn handle_change_password_confirm_state(
    flow: &mut LoginFlow,
    input: &str,
    new_password: Arc<str>,
    db: Option<&Mutex<oxide_data::Database>>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let confirm = input.trim();
    if confirm.is_empty() {
        lines.push("Password change cancelled.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }
    if confirm != &*new_password {
        lines.push("{red}Passwords do not match. Please enter a new password.{/}".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::New,
        ));
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => {
            lines.push(
                "{red}Server error: database unavailable.{/} Password change cancelled."
                    .to_string(),
            );
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("{red}Session error.{/} Please log in again.".to_string());
            flow.logout_to_username();
            return lines;
        }
    };

    let hash = match hash_password_guarded(flow.peer_ip, new_password.to_string()).await {
        Ok(h) => h,
        Err(msg) => {
            lines.push(format!("{{red}}{msg}{{/}} Password change cancelled."));
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let db_guard = db.lock().await;
    match oxide_data::update_account_password(db_guard.conn(), account_id, &hash) {
        Ok(_) => {
            tracing::info!(account_id, ip = ?flow.peer_ip, "Account password changed");
            lines.push("{green}Password changed successfully.{/}".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        }
        Err(e) => {
            tracing::error!(account_id, error = %e, "Database error updating password");
            lines.push(format!(
                "{{red}}Database error updating password: {e}.{{/}} Password change cancelled."
            ));
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        }
    }
    lines
}

pub async fn handle_character_delete_confirm_state(
    flow: &mut LoginFlow,
    input: &str,
    character_id: i64,
    name: Arc<str>,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &Mutex<oxide_core::World>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let confirmation = input.trim();
    if confirmation.is_empty() || confirmation.eq_ignore_ascii_case("cancel") {
        lines.push("Character deletion cancelled.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    if !confirmation.eq_ignore_ascii_case(&name) {
        let safe_name = escape_tags(&name);
        lines.push(format!(
            "{{yellow}}Name did not match.{{/}} Type '{safe_name}' to confirm deletion, or press Enter to cancel."
        ));
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => {
            lines.push(
                "{red}Server error: database unavailable.{/} Deletion cancelled.".to_string(),
            );
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let w = world.lock().await;
    let db_guard = db.lock().await;
    let account_id = flow.account_id;
    let char_entity_id = account_id.and_then(|aid| {
        oxide_data::get_characters_by_account(db_guard.conn(), aid)
            .ok()
            .and_then(|chars| {
                chars
                    .into_iter()
                    .find(|c| c.id == character_id)
                    .map(|c| c.entity_id)
            })
    });
    if let Some(eid) = char_entity_id {
        let is_online = w
            .query::<(&oxide_core::Player, &oxide_core::DbId)>()
            .iter()
            .any(|(_, db_id)| db_id.0 == eid);
        if is_online {
            lines.push("{red}Cannot delete a character while they are logged in.{/}".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    }

    match oxide_data::delete_character(db_guard.conn(), character_id) {
        Ok(_) => {
            tracing::info!(
                account_id = ?flow.account_id,
                character_id,
                character = %name,
                "Character deleted"
            );
            let safe_name = escape_tags(&name);
            lines.push(format!(
                "Character '{safe_name}' has been permanently deleted."
            ));
        }
        Err(e) => {
            tracing::error!(
                account_id = ?flow.account_id,
                character_id,
                character = %name,
                error = %e,
                "Database error deleting character"
            );
            lines.push(format!(
                "{{red}}Database error deleting character: {e}{{/}}"
            ));
        }
    }

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    lines
}

pub async fn handle_account_delete_confirm_state(
    flow: &mut LoginFlow,
    input: &str,
    db: Option<&Mutex<oxide_data::Database>>,
    world: &Mutex<oxide_core::World>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let input_pw = input.trim();
    if input_pw.is_empty() {
        lines.push("Account deletion cancelled.".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    if crate::rate_limit::is_login_blocked(flow.peer_ip) {
        lines
            .push("{red}Too many failed attempts. Please wait before trying again.{/}".to_string());
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
        return lines;
    }

    let db = match db {
        Some(d) => d,
        None => {
            lines.push(
                "{red}Server error: database unavailable.{/} Deletion cancelled.".to_string(),
            );
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
    };

    let account_id = match flow.account_id {
        Some(id) => id,
        None => {
            lines.push("{red}Session error.{/} Please log in again.".to_string());
            flow.logout_to_username();
            return lines;
        }
    };

    let password_hash = {
        let db_guard = db.lock().await;
        match oxide_data::get_account_by_id(db_guard.conn(), account_id) {
            Ok(Some(acc)) => acc.password_hash,
            Ok(None) => {
                lines.push("{red}Account not found.{/} Deletion cancelled.".to_string());
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
            Err(e) => {
                tracing::error!(account_id, error = %e, "Database error loading account for deletion");
                lines.push("{red}Database error.{/} Deletion cancelled.".to_string());
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
        }
    };

    let valid =
        match verify_password_guarded(flow.peer_ip, input_pw.to_string(), password_hash).await {
            Ok(v) => v,
            Err(msg) => {
                lines.push(format!("{{red}}{msg}{{/}} Deletion cancelled."));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
                return lines;
            }
        };

    if valid {
        let w = world.lock().await;
        let db_guard = db.lock().await;
        let has_online_char = oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .ok()
            .is_some_and(|chars| {
                chars.iter().any(|c| {
                    w.query::<(&oxide_core::Player, &oxide_core::DbId)>()
                        .iter()
                        .any(|(_, db_id)| db_id.0 == c.entity_id)
                })
            });
        if has_online_char {
            lines.push("{red}Cannot delete account while a character is logged in.{/}".to_string());
            flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            return lines;
        }
        match oxide_data::delete_account(db_guard.conn(), account_id) {
            Ok(_) => {
                tracing::info!(account_id, ip = ?flow.peer_ip, "Account permanently deleted");
                flow.logout_to_username();
                lines.push(
                    "Your account and all associated characters have been permanently deleted."
                        .to_string(),
                );
            }
            Err(e) => {
                tracing::error!(account_id, error = %e, "Database error deleting account");
                lines.push(format!(
                    "{{red}}Database error deleting account: {e}.{{/}} Deletion cancelled."
                ));
                flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
            }
        }
    } else {
        crate::rate_limit::record_failed_login(flow.peer_ip);
        flow.strikes += 1;
        tracing::warn!(
            target: "security",
            account_id,
            ip = ?flow.peer_ip,
            strikes = flow.strikes,
            "Failed password check during account deletion"
        );
        lines.push("{red}Invalid password.{/} Account deletion cancelled.".to_string());
        if flow.strikes >= 3 {
            lines.push("{red}Too many failed attempts. Disconnecting.{/}".to_string());
            flow.disconnect_requested = true;
        }
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::List);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login::LoginFlow;
    use crate::login::LoginState;
    use std::sync::Arc;

    fn test_templates() -> TemplateRegistry {
        let mut reg = TemplateRegistry::new();
        reg.races.insert(
            "human".into(),
            oxide_core::templates::RaceTemplate {
                id: "human".into(),
                name: "Human".into(),
                description: "Human".into(),
                attributes: Default::default(),
                allowed_classes: vec![],
                allowed_alignments: vec![],
                racial_abilities: vec![],
                allowed_genders: Default::default(),
                appearance_bounds: Default::default(),
                age_min: None,
                age_default: 20,
                age_max: 100,
                xp_multiplier: 1.0,
                unarmed_attack: None,
                params: Default::default(),
            },
        );
        reg
    }

    #[tokio::test]
    async fn test_handle_change_password_states() {
        let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());

        let hash = oxide_data::hash_password("oldpassword").unwrap();
        let account_id = {
            let db_guard = db.lock().await;
            oxide_data::create_account(db_guard.conn(), "pwchange_user", &hash).unwrap()
        };

        let mut flow = LoginFlow::new();
        flow.account_id = Some(account_id);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::Old,
        ));
        assert!(flow.expects_hidden_input());

        // Wrong password cancels back to list
        let lines = handle_change_password_old_state(&mut flow, "wrongpass", Some(&db)).await;
        assert!(lines.iter().any(|l| l.contains("Invalid password")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );
        assert!(!flow.expects_hidden_input());

        // Blank enter cancels cleanly
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::Old,
        ));
        let lines = handle_change_password_old_state(&mut flow, "", Some(&db)).await;
        assert!(lines.iter().any(|l| l.contains("cancelled")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );

        // Correct old password advances to New
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::Old,
        ));
        let lines = handle_change_password_old_state(&mut flow, "oldpassword", Some(&db)).await;
        assert!(lines.is_empty());
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::New
            ))
        );
        assert!(flow.expects_hidden_input());

        // Short new password retries in place
        let lines = handle_change_password_new_state(&mut flow, "short");
        assert!(
            lines
                .iter()
                .any(|l| l.contains("must be at least 8 characters"))
        );
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::New
            ))
        );
        assert!(flow.expects_hidden_input());

        // Valid new password advances to Confirm
        let lines = handle_change_password_new_state(&mut flow, "newsecretpass");
        assert!(lines.is_empty());
        let new_pw = match &flow.state {
            LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::Confirm { new_password },
            )) => new_password.clone(),
            _ => panic!("Expected ChangePasswordConfirm state"),
        };
        assert_eq!(&*new_pw, "newsecretpass");

        // Mismatch retries in New state
        let lines =
            handle_change_password_confirm_state(&mut flow, "mismatch", new_pw.clone(), Some(&db))
                .await;
        assert!(lines.iter().any(|l| l.contains("do not match")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
                ChangePasswordSubstate::New
            ))
        );
        assert!(flow.expects_hidden_input());

        // Confirm password successfully
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::ChangePassword(
            ChangePasswordSubstate::Confirm {
                new_password: new_pw.clone(),
            },
        ));
        let lines =
            handle_change_password_confirm_state(&mut flow, "newsecretpass", new_pw, Some(&db))
                .await;
        assert!(lines.iter().any(|l| l.contains("changed successfully")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );
        assert!(!flow.expects_hidden_input());

        // Verify password hash updated in DB
        let db_guard = db.lock().await;
        let acc = oxide_data::get_account_by_id(db_guard.conn(), account_id)
            .unwrap()
            .unwrap();
        assert!(oxide_data::verify_password("newsecretpass", &acc.password_hash).unwrap());
    }

    #[tokio::test]
    async fn test_handle_character_delete_confirm_requires_name() {
        let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
        let hash = oxide_data::hash_password("pass").unwrap();
        let (account_id, char_id) = {
            let db_guard = db.lock().await;
            let aid = oxide_data::create_account(db_guard.conn(), "deluser", &hash).unwrap();
            let eid = oxide_data::insert_entity(db_guard.conn(), "player").unwrap();
            let cid = oxide_data::create_character(
                db_guard.conn(),
                &oxide_data::CreateCharacterParams {
                    account_id: aid,
                    name: "DelCharName".into(),
                    race: "human".into(),
                    class: "warrior".into(),
                    entity_id: eid,
                    spawn_key: Some("test:room".into()),
                    current_room_key: None,
                },
            )
            .unwrap();
            (aid, cid)
        };

        let mut flow = LoginFlow::new();
        flow.account_id = Some(account_id);
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterDeleteConfirm {
            character_id: char_id,
            name: Arc::from("DelCharName"),
        });

        let world = tokio::sync::Mutex::new(oxide_core::World::new());

        // Typing 'yes' does NOT delete anymore
        let lines = handle_character_delete_confirm_state(
            &mut flow,
            "yes",
            char_id,
            Arc::from("DelCharName"),
            Some(&db),
            &world,
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("did not match")));
        assert!(matches!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::CharacterDeleteConfirm { .. })
        ));

        // Blank Enter cancels
        let lines = handle_character_delete_confirm_state(
            &mut flow,
            "",
            char_id,
            Arc::from("DelCharName"),
            Some(&db),
            &world,
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("cancelled")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );

        // Exact name (case-insensitive) deletes
        flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterDeleteConfirm {
            character_id: char_id,
            name: Arc::from("DelCharName"),
        });
        let lines = handle_character_delete_confirm_state(
            &mut flow,
            "delcharname",
            char_id,
            Arc::from("DelCharName"),
            Some(&db),
            &world,
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("permanently deleted")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );

        let db_guard = db.lock().await;
        assert!(
            oxide_data::get_character_by_name(db_guard.conn(), "DelCharName")
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_signup_auto_login_and_blank_backout() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
        let templates = test_templates();

        let mut flow = LoginFlow::new();
        flow.state = LoginState::Login(LoginSubstate::AccountCreatePassword {
            username: Arc::from("NewPlayer"),
        });
        assert!(flow.expects_hidden_input());

        // Blank enter backs out cleanly to Username
        let lines = handle_account_create_password_state(&mut flow, "", Arc::from("NewPlayer"));
        assert!(lines.is_empty());
        assert_eq!(flow.state, LoginState::Login(LoginSubstate::Username));
        assert!(!flow.expects_hidden_input());

        // Successful signup auto-logs into CharacterSelect::List
        let lines = handle_account_create_confirm_password_state(
            &mut flow,
            "secretpass1",
            Arc::from("NewPlayer"),
            Arc::from("secretpass1"),
            Some(&db),
            Some(&templates),
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("Account created!")));
        assert!(flow.account_id.is_some());
        assert_eq!(flow.account_username.as_deref(), Some("NewPlayer"));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );
        assert!(!flow.expects_hidden_input());
    }

    #[tokio::test]
    async fn test_apikey_login() {
        let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
        let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
        let templates = test_templates();

        let hash = oxide_data::hash_password("password123").unwrap();
        let account_id = {
            let db_guard = db.lock().await;
            oxide_data::create_account(db_guard.conn(), "apikey_user", &hash).unwrap()
        };
        let api_key = {
            let db_guard = db.lock().await;
            oxide_data::insert_api_key(
                db_guard.conn(),
                "test-key-spade",
                account_id,
                None,
                None,
                &["spade"],
            )
            .unwrap();
            "test-key-spade"
        };

        // 1. Valid @apikey login with world ready
        let mut flow = LoginFlow::new();
        flow.state = LoginState::Login(LoginSubstate::Username);
        let lines = handle_username_state(
            &mut flow,
            &format!("@apikey {api_key}"),
            Some(&db),
            Some(&templates),
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("Welcome")));
        assert!(lines.iter().any(|l| l.contains("API key")));
        assert_eq!(
            flow.state,
            LoginState::CharacterSelect(CharacterSelectSubstate::List)
        );
        assert_eq!(flow.account_id, Some(account_id));

        // 2. Invalid @apikey
        let mut flow = LoginFlow::new();
        flow.state = LoginState::Login(LoginSubstate::Username);
        let lines = handle_username_state(
            &mut flow,
            "@apikey invalid-key",
            Some(&db),
            Some(&templates),
        )
        .await;
        assert!(lines.iter().any(|l| l.contains("Invalid")));
        assert!(matches!(
            flow.state,
            LoginState::Login(LoginSubstate::Username)
        ));

        // 3. Empty @apikey
        let mut flow = LoginFlow::new();
        flow.state = LoginState::Login(LoginSubstate::Username);
        let lines = handle_username_state(&mut flow, "@apikey ", Some(&db), Some(&templates)).await;
        assert!(lines.iter().any(|l| l.contains("Usage")));
    }
}
