//! In-process RPC backend abstraction and per-caller identity scoping.
//!
//! When `OxideMcpServer` is hosted directly inside `oxide-server` via
//! Streamable HTTP (`/mcp`), requests dispatch straight to the server's
//! in-process JSON-RPC handler using this trait instead of opening a
//! loopback WebSocket.

use std::future::Future;
use std::pin::Pin;

use oxide_ws_rpc::RpcError;

/// Authenticated caller identity forwarded from HTTP auth middleware into
/// in-process MCP tool and resource executions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCaller {
    pub username: String,
    pub access_level: String,
}

/// Boxed future returned by [`InProcessRpcBackend::call`].
pub type RpcFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, RpcError>> + Send + 'a>>;

/// In-process JSON-RPC dispatcher implemented by `oxide-server`.
pub trait InProcessRpcBackend: Send + Sync {
    fn call<'a>(
        &'a self,
        caller: &'a McpCaller,
        method: &'a str,
        params: serde_json::Value,
    ) -> RpcFuture<'a>;
}

tokio::task_local! {
    /// Per-task authenticated caller bound by `ServerHandler::call_tool` before
    /// invoking `ToolRouter::call`, so all 120 `#[tool]` methods enforce
    /// per-caller RBAC without changing their signatures.
    pub(crate) static CURRENT_MCP_CALLER: Option<McpCaller>;
}

/// Return the currently scoped [`McpCaller`], if any.
pub(crate) fn current_caller() -> Option<McpCaller> {
    CURRENT_MCP_CALLER.try_with(Clone::clone).ok().flatten()
}
