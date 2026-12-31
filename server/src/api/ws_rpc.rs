use axum::{
    extract::{
        Extension,
        ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade},
    },
    http::StatusCode,
    response::Response,
};

use super::*;
use oxide_ws_rpc::{Request as RpcRequest, Response as RpcResponse, RpcErrorBody};

/// JSON-RPC 2.0 error codes.
/// Standard codes per spec: parse -32700, invalid params -32602, method not
/// found -32601, internal -32603.
/// App-specific (custom range 32xxx, with method prefix codes):
pub(super) const ERR_PARSE: i64 = -32700;
pub(super) const ERR_INVALID_PARAMS: i64 = -32602;
pub(super) const ERR_METHOD_NOT_FOUND: i64 = -32601;
pub(super) const ERR_INTERNAL: i64 = -32603;
pub(super) const ERR_FORBIDDEN: i64 = -32001;
pub(super) const ERR_CONTENT_VALIDATION: i64 = -32002;
pub(super) const ERR_CONTENT_NOT_CONFIGURED: i64 = -32003;
pub(super) const ERR_CONFIRM_REQUIRED: i64 = -32004;
pub(super) const ERR_SIM_BUSY: i64 = -32005;
pub(super) const ERR_SIM_TIMEOUT: i64 = -32006;

/// Upper bound (bytes) on a single `content.write` `content` string. Content
/// templates/scripts are far smaller; this caps per-message memory/disk use
/// from a hostile or buggy client without touching valid writes.
pub(super) const MAX_CONTENT_BYTES: usize = 1024 * 1024;
/// Upper bound on the number of path components in a content-relative `path`.
pub(super) const MAX_PATH_DEPTH: usize = 32;
/// Upper bound on the total length (chars) of a content-relative `path`.
pub(super) const MAX_PATH_LEN: usize = 512;

/// JSON-RPC 2.0-over-WebSocket dispatcher at `/ws/rpc`.
///
/// The identity is attached by `auth_middleware` as an `AuthedUser` extension,
/// so per-method RBAC is enforced here (immortal-gated writes vs. read-only
/// queries available to any `mcp`-scoped API key).
pub(super) async fn ws_rpc_handler(
    ws: WebSocketUpgrade,
    Extension(user): Extension<AuthedUser>,
    Extension(shutdown_ct): Extension<tokio_util::sync::CancellationToken>,
) -> Response {
    let max_msg_size = crate::config::get()
        .websocket
        .max_message_size_bytes
        .max(MAX_CONTENT_BYTES + 65_536);
    ws.max_message_size(max_msg_size)
        .on_upgrade(move |socket: WebSocket| async move {
            let username = user.username.clone();
            tracing::info!(
                "New JSON-RPC WebSocket session established (user: {})",
                username
            );
            dispatch_loop(socket, user, shutdown_ct).await;
            tracing::info!(user = %username, "JSON-RPC WebSocket session closed");
        })
}

const MAX_CONCURRENT_RPC_PER_CONN: usize = 16;

async fn dispatch_loop(
    mut socket: WebSocket,
    user: AuthedUser,
    shutdown_ct: tokio_util::sync::CancellationToken,
) {
    let ping_secs = crate::config::websocket_ping_interval_secs().max(1);
    let period = std::time::Duration::from_secs(ping_secs);
    let mut ping_interval = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let (resp_tx, mut resp_rx) = tokio::sync::mpsc::channel::<String>(MAX_CONCURRENT_RPC_PER_CONN);
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_RPC_PER_CONN));

    loop {
        tokio::select! {
            _ = shutdown_ct.cancelled() => {
                let _ = tokio::time::timeout(
                    std::time::Duration::from_millis(100),
                    socket.send(AxumWsMessage::Close(None)),
                )
                .await;
                break;
            }
            Some(out) = resp_rx.recv() => {
                if !matches!(
                    tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        socket.send(AxumWsMessage::Text(out.into())),
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(AxumWsMessage::Text(text))) => {
                        match serde_json::from_str::<RpcRequest>(&text) {
                            Ok(req) => {
                                let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                                    tracing::warn!(
                                        user = %user.username,
                                        method = %req.method,
                                        "Rejected RPC request: concurrent request limit reached"
                                    );
                                    let busy = rpc_response_error(
                                        req.id,
                                        rpc_error(
                                            ERR_INTERNAL,
                                            "server busy: too many concurrent RPC requests",
                                            None,
                                        ),
                                    );
                                    if let Ok(out) = serde_json::to_string(&busy)
                                        && !matches!(
                                            tokio::time::timeout(
                                                std::time::Duration::from_secs(10),
                                                socket.send(AxumWsMessage::Text(out.into())),
                                            )
                                            .await,
                                            Ok(Ok(()))
                                        )
                                    {
                                        break;
                                    }
                                    continue;
                                };
                                let tx = resp_tx.clone();
                                let user_clone = user.clone();
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    let response = handle_request(&req, &user_clone).await;
                                    if let Ok(out) = serde_json::to_string(&response) {
                                        let _ = tx.send(out).await;
                                    }
                                });
                            }
                            Err(_) => {
                                tracing::warn!(
                                    user = %user.username,
                                    "Malformed JSON-RPC frame received"
                                );
                                let response = build_parse_error_response();
                                if let Ok(out) = serde_json::to_string(&response)
                                    && !matches!(
                                        tokio::time::timeout(
                                            std::time::Duration::from_secs(10),
                                            socket.send(AxumWsMessage::Text(out.into())),
                                        )
                                        .await,
                                        Ok(Ok(()))
                                    )
                                {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(_)) => continue, // ping/pong/binary frames are ignored
                    Some(Err(_)) | None => break,
                }
            }
            _ = ping_interval.tick() => {
                if !matches!(
                    tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        socket.send(AxumWsMessage::Ping(Vec::new().into())),
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        }
    }
}

/// Build the JSON-RPC parse-error response (`-32700`) for a malformed /
/// non-Request inbound frame. JSON-RPC 2.0 wants `id: null` for parse errors,
/// but our `Response.id` is a `u64`; we use `0` as that sentinel (documented
/// simplification). Factored out so the parse-error path is unit-testable
/// without constructing an axum `WebSocket`.
pub(super) fn build_parse_error_response() -> RpcResponse {
    RpcResponse {
        jsonrpc: "2.0".to_string(),
        id: 0,
        result: None,
        error: Some(RpcErrorBody {
            code: ERR_PARSE,
            message: "parse error".to_string(),
            data: None,
        }),
    }
}

/// Dispatch a single parsed request, applying per-method RBAC, and build the
/// JSON-RPC response.
pub(super) async fn handle_request(req: &RpcRequest, user: &AuthedUser) -> RpcResponse {
    let outcome = match req.method.as_str() {
        "ping" => Ok(serde_json::json!("pong")),
        "players.list" => players_list_method(user).await,
        "player.state" => player_state_method(user, req.params.clone()).await,
        "content.list" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else {
                content_list_method(user, req).await
            }
        }
        "content.read" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else {
                content_read_method(user, req).await
            }
        }
        "content.write" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else {
                content_write_method(user, req).await
            }
        }
        "content.delete" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else if let Err(e) = require_confirm(&req.params) {
                Err(e)
            } else {
                content_delete_method(user, req).await
            }
        }
        "content.delete_batch" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else if let Err(e) = require_confirm(&req.params) {
                Err(e)
            } else {
                content_delete_batch_method(user, req).await
            }
        }
        "content.rename_area" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else if let Err(e) = require_confirm(&req.params) {
                Err(e)
            } else {
                content_rename_area_method(user, req).await
            }
        }
        "content.snapshot" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else {
                content_snapshot_method(user, req).await
            }
        }
        "content.status" | "content.diff" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else {
                content_status_method(user, req).await
            }
        }
        "content.commit" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else if let Err(e) = require_confirm(&req.params) {
                Err(e)
            } else {
                tracing::info!(
                    target: "audit",
                    user = %user.username,
                    method = "content.commit",
                    "RPC content.commit invoked"
                );
                content_commit_method(user, req).await
            }
        }
        "content.discard" => {
            if let Err(e) = require_immortal(user) {
                Err(e)
            } else if let Err(e) = require_confirm(&req.params) {
                Err(e)
            } else {
                tracing::info!(
                    target: "audit",
                    user = %user.username,
                    method = "content.discard",
                    "RPC content.discard invoked"
                );
                content_discard_method(user, req).await
            }
        }
        _ => {
            if let Some(op) = req.method.strip_prefix("imm.") {
                // Shutdown ops are admin-only; all other imm.* methods require
                // immortal+ access. The core fn enforces this as well (defense in
                // depth).
                if matches!(op, "shutdown" | "cancel_shutdown") {
                    if let Err(e) = require_admin(user) {
                        return rpc_response_error(req.id, e);
                    }
                } else if let Err(e) = require_immortal(user) {
                    return rpc_response_error(req.id, e);
                }
                // Destructive ops additionally require `confirm: true`
                // (the core fns also enforce this — defense in depth).
                let params = req.params.clone();
                if matches!(
                    op,
                    "force_command"
                        | "kick"
                        | "kill"
                        | "purge_room"
                        | "shutdown"
                        | "cancel_shutdown"
                ) && let Err(e) = require_confirm(&params)
                {
                    return rpc_response_error(req.id, e);
                }
                imm_dispatch(op, params, user).await
            } else if let Some(op) = req.method.strip_prefix("simulate.") {
                if let Err(e) = require_builder(user) {
                    return rpc_response_error(req.id, e);
                }
                sim_rpc::sim_dispatch(user, op, req.params.clone()).await
            } else {
                Err(RpcErrorBody {
                    code: ERR_METHOD_NOT_FOUND,
                    message: format!("method not found: {}", req.method),
                    data: None,
                })
            }
        }
    };

    match outcome {
        Ok(value) => RpcResponse {
            jsonrpc: "2.0".to_string(),
            id: req.id,
            result: Some(value),
            error: None,
        },
        Err(e) => rpc_response_error(req.id, e),
    }
}

fn rpc_response_error(id: u64, e: RpcErrorBody) -> RpcResponse {
    RpcResponse {
        jsonrpc: "2.0".to_string(),
        id,
        result: None,
        error: Some(e),
    }
}

pub(super) fn rpc_error(
    code: i64,
    message: impl Into<String>,
    data: Option<serde_json::Value>,
) -> RpcErrorBody {
    RpcErrorBody {
        code,
        message: message.into(),
        data,
    }
}

/// Require builder-level access (builder, immortal, god, or admin) for
/// server-side content simulations.
pub(super) fn require_builder(user: &AuthedUser) -> Result<(), RpcErrorBody> {
    let allowed = matches!(
        user.access_level.to_lowercase().as_str(),
        "builder" | "immortal" | "god" | "admin"
    );
    if allowed {
        Ok(())
    } else {
        tracing::warn!(
            target: "security",
            user = %user.username,
            access_level = %user.access_level,
            required = "builder",
            "Rejected unauthorized RPC call"
        );
        Err(rpc_error(
            ERR_FORBIDDEN,
            "forbidden: requires builder access",
            None,
        ))
    }
}

/// Require immortal-level access for writes and imm methods.
pub(super) fn require_immortal(user: &AuthedUser) -> Result<(), RpcErrorBody> {
    let allowed = matches!(
        user.access_level.to_lowercase().as_str(),
        "immortal" | "god" | "admin"
    );
    if allowed {
        Ok(())
    } else {
        tracing::warn!(
            target: "security",
            user = %user.username,
            access_level = %user.access_level,
            required = "immortal",
            "Rejected unauthorized RPC call"
        );
        Err(rpc_error(
            ERR_FORBIDDEN,
            "forbidden: requires immortal access",
            None,
        ))
    }
}

/// Require admin-level access for the most destructive operations. Admin is an
/// explicit exact match — immortal and god accounts do not qualify.
pub(super) fn require_admin(user: &AuthedUser) -> Result<(), RpcErrorBody> {
    if user.access_level.eq_ignore_ascii_case("admin") {
        Ok(())
    } else {
        tracing::warn!(
            target: "security",
            user = %user.username,
            access_level = %user.access_level,
            required = "admin",
            "Rejected unauthorized RPC call"
        );
        Err(rpc_error(
            ERR_FORBIDDEN,
            "forbidden: requires admin access",
            None,
        ))
    }
}

/// Dispatch an `imm.<op>` method to the shared REST core logic. The core fns
/// were refactored to take typed params and return a raw JSON value, so both
/// the HTTP handlers and this dispatcher reuse the same implementation.
async fn imm_dispatch(
    op: &str,
    params: Option<serde_json::Value>,
    user: &AuthedUser,
) -> Result<serde_json::Value, RpcErrorBody> {
    macro_rules! dispatch {
        ($op:literal, $t:ty, $core:ident) => {
            if op == $op {
                let p: $t =
                    serde_json::from_value(params.clone().unwrap_or(serde_json::Value::Null))
                        .map_err(|e| {
                            rpc_error(ERR_INVALID_PARAMS, format!("invalid params: {e}"), None)
                        })?;
                return $core(p, user)
                    .await
                    .map_err(|(sc, m)| rpc_status_error(sc, m));
            }
        };
    }

    dispatch!("put_item", PutItemParams, imm_put_item_core);
    dispatch!("teleport", TeleportParams, imm_teleport_core);
    dispatch!("force_command", ForceCommandParams, imm_force_command_core);
    dispatch!("kick", KickParams, imm_kick_core);
    dispatch!("set_stat", SetStatParams, imm_set_stat_core);
    dispatch!("load_mob", LoadMobParams, imm_load_mob_core);
    dispatch!("load_item", LoadItemParams, imm_load_item_core);
    dispatch!("gecho", GechoParams, imm_gecho_core);
    dispatch!("advance", AdvanceParams, imm_advance_core);
    dispatch!("stat", StatParams, imm_stat_core);
    dispatch!("heal", HealParams, imm_heal_core);
    dispatch!("damage", DamageParams, imm_damage_core);
    dispatch!("kill", KillParams, imm_kill_core);
    dispatch!("revive", ReviveParams, imm_revive_core);
    dispatch!("set_alignment", SetAlignmentParams, imm_set_alignment_core);
    dispatch!("set_faction", SetFactionParams, imm_set_faction_core);
    dispatch!("purge_room", PurgeRoomParams, imm_purge_room_core);

    // `imm.shutdown` / `imm.cancel_shutdown` pass the authenticated user through
    // to the core fn so it can enforce admin-only access on both REST and WS-RPC surfaces.
    if op == "shutdown" {
        let p: ShutdownParams =
            serde_json::from_value(params.clone().unwrap_or(serde_json::Value::Null))
                .map_err(|e| rpc_error(ERR_INVALID_PARAMS, format!("invalid params: {e}"), None))?;
        return imm_shutdown_core(p, user)
            .await
            .map_err(|(sc, m)| rpc_status_error(sc, m));
    }
    if op == "cancel_shutdown" {
        let p: CancelShutdownParams =
            serde_json::from_value(params.clone().unwrap_or(serde_json::Value::Null))
                .map_err(|e| rpc_error(ERR_INVALID_PARAMS, format!("invalid params: {e}"), None))?;
        return imm_cancel_shutdown_core(p, user)
            .await
            .map_err(|(sc, m)| rpc_status_error(sc, m));
    }

    Err(rpc_error(
        ERR_METHOD_NOT_FOUND,
        format!("method not found: imm.{op}"),
        None,
    ))
}

pub(super) fn rpc_status_error(code: StatusCode, msg: String) -> RpcErrorBody {
    let rpc_code = match code {
        StatusCode::BAD_REQUEST => ERR_INVALID_PARAMS,
        StatusCode::FORBIDDEN => ERR_FORBIDDEN,
        StatusCode::NOT_FOUND => ERR_INVALID_PARAMS,
        StatusCode::CONFLICT => ERR_INVALID_PARAMS,
        StatusCode::INTERNAL_SERVER_ERROR => ERR_INTERNAL,
        _ => ERR_INTERNAL,
    };
    rpc_error(rpc_code, msg, None)
}

/// `players.list` — mirrors REST `list_players`, filtering Wizin via core policy.
async fn players_list_method(user: &AuthedUser) -> Result<serde_json::Value, RpcErrorBody> {
    let observer_access = access_level_from_str(&user.access_level);
    list_players_filtered(observer_access)
        .await
        .map(|j| j.0)
        .map_err(|e| {
            rpc_error(
                ERR_INTERNAL,
                "failed to list players",
                Some(serde_json::json!({ "status": e.as_u16() })),
            )
        })
}

/// `player.state` — mirrors REST `get_character_state` with RBAC/self-only check.
async fn player_state_method(
    user: &AuthedUser,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, RpcErrorBody> {
    let name = params
        .as_ref()
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            rpc_error(
                ERR_INVALID_PARAMS,
                "invalid params: missing string 'name'",
                None,
            )
        })?;
    get_character_state_for_user(user, &name)
        .await
        .map_err(|(sc, m)| rpc_status_error(sc, m))
}

/// Destructive imm ops must carry `confirm: true` in params per JSON-RPC.
pub(super) fn require_confirm(params: &Option<serde_json::Value>) -> Result<(), RpcErrorBody> {
    let ok = params
        .as_ref()
        .and_then(|p| p.get("confirm"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err(rpc_error(
            ERR_CONFIRM_REQUIRED,
            "confirmation required: set 'confirm' to true",
            None,
        ))
    }
}
