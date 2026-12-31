use axum::{
    Router,
    extract::{ConnectInfo, DefaultBodyLimit, Request},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{any, get, post},
};
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing;

use crate::config::ApiConfig;

mod content_rpc;
mod mcp;
mod rest;
mod sim_rpc;
pub mod staging;
mod ws_rpc;
mod ws_spade;

#[cfg(test)]
mod tests;

use content_rpc::{
    content_commit_method, content_delete_batch_method, content_delete_method,
    content_discard_method, content_list_method, content_read_method, content_rename_area_method,
    content_snapshot_method, content_status_method, content_write_method,
};
#[cfg(test)]
use content_rpc::{
    delete_content_sync, list_content_sync, read_content_sync, resolve_content_path,
    validate_content_write_bounds, write_content_sync,
};
#[cfg(test)]
use rest::load_player_data_from_db;
use rest::{
    access_level_from_str, get_character_state, get_character_state_for_user, imm_advance,
    imm_advance_core, imm_cancel_shutdown_core, imm_damage, imm_damage_core, imm_force_command,
    imm_force_command_core, imm_gecho, imm_gecho_core, imm_heal, imm_heal_core, imm_kick,
    imm_kick_core, imm_kill, imm_kill_core, imm_load_item, imm_load_item_core, imm_load_mob,
    imm_load_mob_core, imm_purge_room, imm_purge_room_core, imm_put_item, imm_put_item_core,
    imm_revive, imm_revive_core, imm_set_alignment, imm_set_alignment_core, imm_set_faction,
    imm_set_faction_core, imm_set_stat, imm_set_stat_core, imm_shutdown, imm_shutdown_core,
    imm_stat, imm_stat_core, imm_teleport, imm_teleport_core, list_players_filtered,
    list_players_for_user,
};
#[cfg(test)]
use sim_rpc::{MAX_CONCURRENT_SIMS, SIM_SEMAPHORE};
#[cfg(test)]
use ws_rpc::{
    ERR_CONFIRM_REQUIRED, ERR_FORBIDDEN, ERR_METHOD_NOT_FOUND, ERR_PARSE,
    build_parse_error_response, handle_request,
};
use ws_rpc::{
    ERR_CONTENT_NOT_CONFIGURED, ERR_CONTENT_VALIDATION, ERR_INTERNAL, ERR_INVALID_PARAMS,
    ERR_SIM_BUSY, MAX_CONTENT_BYTES, MAX_PATH_DEPTH, MAX_PATH_LEN, require_admin, rpc_error,
    ws_rpc_handler,
};
use ws_spade::ws_spade_handler;

#[derive(Debug, serde::Deserialize)]
struct PutItemParams {
    player_name: String,
    item_template_id: String,
    count: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
struct TeleportParams {
    player_name: String,
    room_key: String,
}

#[derive(Debug, serde::Deserialize)]
struct ForceCommandParams {
    player_name: String,
    command: String,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, serde::Deserialize)]
struct KickParams {
    player_name: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, serde::Deserialize)]
struct SetStatParams {
    player_name: String,
    strength: Option<u8>,
    dexterity: Option<u8>,
    intelligence: Option<u8>,
    wisdom: Option<u8>,
    constitution: Option<u8>,
    charisma: Option<u8>,
    hp: Option<i32>,
    mana: Option<u16>,
    stamina: Option<u16>,
    level: Option<u8>,
    xp: Option<u64>,
}

#[derive(Debug, serde::Deserialize)]
struct LoadMobParams {
    room_key: String,
    mob_template_id: String,
}

#[derive(Debug, serde::Deserialize)]
struct LoadItemParams {
    room_key: String,
    item_template_id: String,
    count: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
struct GechoParams {
    message: String,
}

#[derive(Debug, serde::Deserialize)]
struct AdvanceParams {
    player_name: String,
    target_level: u8,
}

#[derive(Debug, serde::Deserialize)]
struct StatParams {
    target_name: String,
}

#[derive(Debug, serde::Deserialize)]
struct HealParams {
    target_name: String,
}

#[derive(Debug, serde::Deserialize)]
struct DamageParams {
    target_name: String,
    amount: i32,
}

#[derive(Debug, serde::Deserialize)]
struct KillParams {
    target_name: String,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, serde::Deserialize)]
struct ReviveParams {
    target_name: String,
}

#[derive(Debug, serde::Deserialize)]
struct SetAlignmentParams {
    player_name: String,
    alignment: String,
}

#[derive(Debug, serde::Deserialize)]
struct SetFactionParams {
    player_name: String,
    faction_id: String,
    standing: i32,
}

#[derive(Debug, serde::Deserialize)]
struct PurgeRoomParams {
    room_key: String,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, serde::Deserialize)]
struct ShutdownParams {
    #[serde(default)]
    confirm: bool,
    delay_mins: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
struct CancelShutdownParams {
    #[serde(default)]
    confirm: bool,
}

/// Authenticated identity attached to requests by `auth_middleware` so
/// WebSocket handlers can enforce per-method RBAC.
#[derive(Clone)]
struct AuthedUser {
    username: String,
    access_level: String,
}

pub async fn start_api_server(
    config: ApiConfig,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if !config.enabled {
        return Ok(());
    }

    let bind_addr = config.bind_addr.clone();
    let addr: SocketAddr = bind_addr.parse()?;

    // Check TLS & loopback security rules
    let ip = addr.ip();
    let allow_insecure = config.tls.allow_insecure_http.unwrap_or(false);
    let has_tls_config = config.tls.cert_path.is_some()
        || config.tls.acme_domain.is_some()
        || config.tls.auto_dev_cert.unwrap_or(false);

    if !ip.is_loopback() && !allow_insecure {
        if has_tls_config {
            return Err(
                "Security Error: Native TLS serving is not yet enabled on the API listener; \
                 bind to 127.0.0.1 behind a TLS-terminating reverse proxy or set \
                 allow_insecure_http = true if running behind a trusted internal proxy."
                    .into(),
            );
        }
        return Err(
            "Security Error: Plain HTTP/WS is disabled on non-loopback interfaces without TLS configuration or explicit allow_insecure_http setting.".into(),
        );
    }

    if !ip.is_loopback() && !has_tls_config {
        tracing::warn!(
            "API server bound to a public interface ({}) with allow_insecure_http=true. \
             It is highly recommended to enable TLS or run behind a TLS-terminating reverse proxy.",
            bind_addr
        );
    }

    let allowed_hosts = crate::config::get().mcp_allowed_hosts();
    let mcp_ct = CancellationToken::new();
    let mcp_enabled = config.mcp.enabled;
    let app = build_api_router(&config, allowed_hosts, mcp_ct.clone());

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    if mcp_enabled {
        tracing::info!(
            "REST API, WebSocket & Streamable HTTP MCP (/mcp) server listening on {}",
            bind_addr
        );
    } else {
        tracing::info!(
            "REST API & WebSocket server listening on {} (/mcp disabled)",
            bind_addr
        );
    }

    let graceful = async move {
        let _ = shutdown_rx.changed().await;
        mcp_ct.cancel();
        tracing::info!("REST API & WebSocket server shutting down gracefully");
    };

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(graceful)
    .await?;

    Ok(())
}

/// Build the Axum router for REST, WebSocket, and embedded Streamable HTTP MCP
/// routes. Shared between `start_api_server` and API integration tests.
pub(super) fn build_api_router(
    config: &ApiConfig,
    allowed_hosts: Vec<String>,
    mcp_ct: CancellationToken,
) -> Router {
    let rest_routes = Router::new()
        .route("/api/players", get(list_players_for_user))
        .route("/api/character/{name}", get(get_character_state))
        .route("/api/imm/put_item", post(imm_put_item))
        .route("/api/imm/teleport", post(imm_teleport))
        .route("/api/imm/force_command", post(imm_force_command))
        .route("/api/imm/kick", post(imm_kick))
        .route("/api/imm/set_stat", post(imm_set_stat))
        .route("/api/imm/load_mob", post(imm_load_mob))
        .route("/api/imm/load_item", post(imm_load_item))
        .route("/api/imm/gecho", post(imm_gecho))
        .route("/api/imm/advance", post(imm_advance))
        .route("/api/imm/stat", post(imm_stat))
        .route("/api/imm/heal", post(imm_heal))
        .route("/api/imm/damage", post(imm_damage))
        .route("/api/imm/kill", post(imm_kill))
        .route("/api/imm/revive", post(imm_revive))
        .route("/api/imm/set_alignment", post(imm_set_alignment))
        .route("/api/imm/set_faction", post(imm_set_faction))
        .route("/api/imm/purge_room", post(imm_purge_room))
        .route("/api/imm/shutdown", post(imm_shutdown))
        .layer(DefaultBodyLimit::max(64 * 1024));

    let mut app = Router::new()
        .route("/ws/spade", get(ws_spade_handler))
        .route("/ws/rpc", get(ws_rpc_handler))
        .merge(rest_routes);

    if config.mcp.enabled {
        let content_path = crate::get_content_path().unwrap_or_else(|| PathBuf::from("content"));
        let mcp_state = mcp::build_mcp_service(
            content_path,
            allowed_hosts,
            config.mcp.max_body_bytes,
            mcp_ct.clone(),
        );
        let mcp_routes = Router::new()
            .route("/mcp", any(mcp::mcp_http_handler))
            .with_state(mcp_state)
            .layer(DefaultBodyLimit::max(config.mcp.max_body_bytes));
        app = app.merge(mcp_routes);
    }

    let trusted_proxies = std::sync::Arc::new(config.trusted_proxies.clone());

    app.layer(axum::Extension(mcp_ct))
        .layer(axum::Extension(trusted_proxies))
        .layer(middleware::from_fn(auth_middleware))
}

fn ip_matches_entry(ip: std::net::IpAddr, entry: &str) -> bool {
    let entry = entry.trim();
    if entry.is_empty() {
        return false;
    }
    if let Some((net_str, prefix_str)) = entry.split_once('/') {
        let Ok(net) = net_str.trim().parse::<std::net::IpAddr>() else {
            return false;
        };
        let Ok(prefix) = prefix_str.trim().parse::<u8>() else {
            return false;
        };
        match (ip, net) {
            (std::net::IpAddr::V4(addr), std::net::IpAddr::V4(base)) if prefix <= 32 => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                (u32::from(addr) & mask) == (u32::from(base) & mask)
            }
            (std::net::IpAddr::V6(addr), std::net::IpAddr::V6(base)) if prefix <= 128 => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                (u128::from(addr) & mask) == (u128::from(base) & mask)
            }
            _ => false,
        }
    } else {
        entry
            .parse::<std::net::IpAddr>()
            .is_ok_and(|trusted_ip| trusted_ip == ip)
    }
}

pub(super) fn is_trusted_proxy(ip: std::net::IpAddr, trusted_proxies: &[String]) -> bool {
    trusted_proxies
        .iter()
        .any(|entry| ip_matches_entry(ip, entry))
}

/// Resolve the client IP for rate limiting. Forwarded headers (`CF-Connecting-IP`
/// or `X-Forwarded-For`) are only honored when the direct TCP peer matches
/// `[api] trusted_proxies`; otherwise the peer IP is returned unchanged.
pub(super) fn resolve_client_ip(
    peer_ip: Option<std::net::IpAddr>,
    headers: &HeaderMap,
    trusted_proxies: &[String],
) -> Option<std::net::IpAddr> {
    let peer = peer_ip?;
    if !is_trusted_proxy(peer, trusted_proxies) {
        return Some(peer);
    }
    if let Some(cf_ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<std::net::IpAddr>().ok())
    {
        return Some(cf_ip);
    }
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        for part in xff.rsplit(',') {
            if let Ok(addr) = part.trim().parse::<std::net::IpAddr>()
                && !is_trusted_proxy(addr, trusted_proxies)
            {
                return Some(addr);
            }
        }
    }
    Some(peer)
}

async fn auth_middleware(
    headers: HeaderMap,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let raw_peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    let trusted_proxies = request
        .extensions()
        .get::<std::sync::Arc<Vec<String>>>()
        .cloned();
    let peer_ip = match trusted_proxies.as_deref() {
        Some(list) => resolve_client_ip(raw_peer_ip, &headers, list),
        None => raw_peer_ip,
    };

    let path = request.uri().path().to_string();

    if crate::rate_limit::is_api_auth_blocked(peer_ip) {
        tracing::warn!(
            target: "security",
            ip = ?peer_ip,
            path = %path,
            "Rejected API request: IP in auth cooldown"
        );
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }

    let auth_header = headers
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| {
            crate::rate_limit::record_api_auth_failure(peer_ip);
            tracing::warn!(
                target: "security",
                ip = ?peer_ip,
                path = %path,
                reason = "missing_header",
                "API authentication failed"
            );
            StatusCode::UNAUTHORIZED
        })?;

    if !auth_header.starts_with("Bearer ") {
        crate::rate_limit::record_api_auth_failure(peer_ip);
        tracing::warn!(
            target: "security",
            ip = ?peer_ip,
            path = %path,
            reason = "invalid_scheme",
            "API authentication failed"
        );
        return Err(StatusCode::UNAUTHORIZED);
    }

    let token = &auth_header["Bearer ".len()..];

    // Ensure it's a valid UUID format before querying the DB to prevent injection / useless lookups
    if uuid::Uuid::parse_str(token).is_err() {
        crate::rate_limit::record_api_auth_failure(peer_ip);
        tracing::warn!(
            target: "security",
            ip = ?peer_ip,
            path = %path,
            reason = "invalid_token_format",
            "API authentication failed"
        );
        return Err(StatusCode::UNAUTHORIZED);
    }

    let required_scopes: &[&str] = if path == "/ws/spade" {
        &["spade"]
    } else {
        &["mcp", "spade"]
    };

    let db_lock = crate::get_db().ok_or_else(|| {
        tracing::error!(path = %path, "API auth failed: database unavailable");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let (_account_id, username, access_level) = {
        let db = db_lock.lock().await;
        match oxide_data::validate_api_key_any_scope(db.conn(), token, required_scopes) {
            Ok(Some(info)) => info,
            Ok(None) => {
                crate::rate_limit::record_api_auth_failure(peer_ip);
                tracing::warn!(
                    target: "security",
                    ip = ?peer_ip,
                    path = %path,
                    reason = "invalid_or_unscoped_key",
                    "API authentication failed"
                );
                return Err(StatusCode::UNAUTHORIZED);
            }
            Err(e) => {
                tracing::error!(error = %e, path = %path, "Database error validating API key");
                return Err(StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    };

    // Log the request with username (masking key)
    let method = request.method().clone();
    tracing::debug!(
        "Received REST API call: {} {} (user: {})",
        method,
        path,
        username
    );

    // RBAC: Check access level for IMM routes
    if path.starts_with("/api/imm/") {
        let allowed = matches!(
            access_level.to_lowercase().as_str(),
            "immortal" | "god" | "admin"
        );
        if !allowed {
            tracing::warn!(
                target: "security",
                "Unauthorized IMM API access attempt by user '{}' (access level: {}) to path '{}'",
                username,
                access_level,
                path
            );
            return Err(StatusCode::FORBIDDEN);
        }
    }

    // Attach the authenticated identity so WebSocket handlers can enforce
    // per-method RBAC (e.g. /ws/rpc).
    request.extensions_mut().insert(AuthedUser {
        username: username.clone(),
        access_level: access_level.clone(),
    });

    Ok(next.run(request).await)
}
