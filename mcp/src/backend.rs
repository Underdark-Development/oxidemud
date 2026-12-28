//! In-process RPC backend abstraction and per-caller identity scoping.
//!
//! When `OxideMcpServer` is hosted directly inside `oxide-server` via
//! Streamable HTTP (`/mcp`), requests dispatch straight to the server's
//! in-process JSON-RPC handler using this trait.

use std::future::Future;
use std::pin::Pin;

/// Error returned by an [`InProcessRpcBackend`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpRpcError {
    Server(String),
    MethodNotFound(String),
}

impl std::fmt::Display for McpRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Server(m) | Self::MethodNotFound(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for McpRpcError {}

/// Authenticated caller identity forwarded from HTTP auth middleware into
/// in-process MCP tool and resource executions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCaller {
    pub username: String,
    pub access_level: String,
}

/// Boxed future returned by [`InProcessRpcBackend::call`].
pub type RpcFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, McpRpcError>> + Send + 'a>>;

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
    /// invoking `ToolRouter::call`, so all `#[tool]` methods enforce per-caller
    /// RBAC without changing their signatures.
    pub(crate) static CURRENT_MCP_CALLER: Option<McpCaller>;
}

/// Return the currently scoped [`McpCaller`], if any.
pub(crate) fn current_caller() -> Option<McpCaller> {
    CURRENT_MCP_CALLER.try_with(Clone::clone).ok().flatten()
}
