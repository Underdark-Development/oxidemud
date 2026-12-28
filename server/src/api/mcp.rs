//! Embedded stateless Streamable HTTP MCP endpoint (`/mcp`).
//!
//! Hosts [`oxide_mcp::OxideMcpServer`] directly inside `oxide-server` on the
//! existing Axum API listener. Tool and resource RPC calls execute in-process
//! against [`super::ws_rpc::handle_request`] with the authenticated caller's
//! [`AuthedUser`], reusing every RBAC, Wizin visibility, `confirm: true`,
//! staging, simulation concurrency, and OOM guard.

use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use oxide_mcp::{InProcessRpcBackend, McpCaller, McpRpcError, OxideMcpServer, RpcFuture};
use oxide_ws_rpc::Request as RpcRequest;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use tokio_util::sync::CancellationToken;

use super::AuthedUser;
use super::ws_rpc::{ERR_METHOD_NOT_FOUND, handle_request};

/// In-process backend that routes MCP RPC calls straight into `ws_rpc::handle_request`.
#[derive(Clone, Default)]
struct ServerRpcBackend;

impl InProcessRpcBackend for ServerRpcBackend {
    fn call<'a>(
        &'a self,
        caller: &'a McpCaller,
        method: &'a str,
        params: serde_json::Value,
    ) -> RpcFuture<'a> {
        let user = AuthedUser {
            username: caller.username.clone(),
            access_level: caller.access_level.clone(),
        };
        let req = RpcRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: method.to_string(),
            params: Some(params),
        };
        Box::pin(async move {
            let resp = handle_request(&req, &user).await;
            if let Some(err) = resp.error {
                if err.code == ERR_METHOD_NOT_FOUND {
                    Err(McpRpcError::MethodNotFound(err.message))
                } else {
                    Err(McpRpcError::Server(err.message))
                }
            } else {
                Ok(resp.result.unwrap_or(serde_json::Value::Null))
            }
        })
    }
}

/// Shared Axum state holding the stateless `StreamableHttpService`.
#[derive(Clone)]
pub(super) struct McpState {
    service: StreamableHttpService<OxideMcpServer, LocalSessionManager>,
}

/// Build the stateless Streamable HTTP MCP service once at startup so the
/// 120-tool JSON schema router is constructed once and cloned per request.
pub(super) fn build_mcp_service(
    content_path: PathBuf,
    allowed_hosts: Vec<String>,
    max_body_bytes: usize,
    cancellation_token: CancellationToken,
) -> McpState {
    let prototype = OxideMcpServer::new_in_process(content_path, Arc::new(ServerRpcBackend));
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .with_allowed_hosts(allowed_hosts)
        .with_max_request_body_bytes(max_body_bytes)
        .with_cancellation_token(cancellation_token);
    let service = StreamableHttpService::new(
        move || Ok(prototype.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    McpState { service }
}

/// Axum handler mounted at `/mcp` behind `auth_middleware`.
pub(super) async fn mcp_http_handler(State(state): State<McpState>, mut req: Request) -> Response {
    let Some(user) = req.extensions().get::<AuthedUser>().cloned() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    req.extensions_mut().insert(McpCaller {
        username: user.username,
        access_level: user.access_level,
    });
    let resp = state.service.handle(req).await;
    resp.map(Body::new)
}
