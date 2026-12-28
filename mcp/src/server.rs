use std::path::PathBuf;
use std::sync::Arc;

use crate::backend::{InProcessRpcBackend, McpCaller};
use crate::params::*;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
    GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult,
    ListResourceTemplatesResult, ListResourcesResult, PaginatedRequestParams, Prompt,
    PromptArgument, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, ResourceTemplate, Role, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, tool, tool_handler, tool_router};
#[cfg(feature = "transport-io")]
use rmcp::{ServiceExt, transport::stdio};

fn to_tool_result(text: String) -> CallToolResult {
    let is_err = text.starts_with("Error:")
        || text.starts_with("Error ")
        || text.starts_with("Failed to ")
        || text.starts_with("Offline mode:");
    let content = vec![ContentBlock::text(text)];
    if is_err {
        CallToolResult::error(content)
    } else {
        CallToolResult::success(content)
    }
}

#[derive(Clone)]
pub struct OxideMcpServer {
    content_path: PathBuf,
    api_url: Option<String>,
    api_key: Option<String>,
    in_process: Option<Arc<dyn InProcessRpcBackend>>,
    rpc_pool: crate::context::RpcPool,
    snapshot_cache: crate::store::SnapshotCache,
    tool_router: ToolRouter<Self>,
}

impl OxideMcpServer {
    pub fn new(content_path: PathBuf, api_url: Option<String>, api_key: Option<String>) -> Self {
        OxideMcpServer {
            content_path,
            api_url,
            api_key,
            in_process: None,
            rpc_pool: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            snapshot_cache: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            tool_router: Self::tool_router(),
        }
    }

    /// Build a server instance backed directly by an in-process RPC dispatcher
    /// (used when hosted inside `oxide-server` at `/mcp` via Streamable HTTP).
    pub fn new_in_process(content_path: PathBuf, backend: Arc<dyn InProcessRpcBackend>) -> Self {
        OxideMcpServer {
            content_path,
            api_url: None,
            api_key: None,
            in_process: Some(backend),
            rpc_pool: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            snapshot_cache: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            tool_router: Self::tool_router(),
        }
    }

    fn handler_context(&self) -> crate::context::HandlerContext<'_> {
        let mut ctx = crate::context::HandlerContext::new(
            &self.content_path,
            &self.api_url,
            &self.api_key,
            &self.rpc_pool,
        )
        .with_snapshot_cache(&self.snapshot_cache);
        if let Some(ref backend) = self.in_process {
            ctx = ctx.with_in_process(backend);
        }
        ctx
    }

    #[cfg(feature = "transport-io")]
    pub async fn run(self) -> anyhow::Result<()> {
        let service = self.serve(stdio()).await?;
        service.waiting().await?;
        Ok(())
    }
}

#[cfg(feature = "http-server")]
fn extract_caller(context: &RequestContext<RoleServer>) -> Option<McpCaller> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<McpCaller>())
        .cloned()
}

#[cfg(not(feature = "http-server"))]
fn extract_caller(_context: &RequestContext<RoleServer>) -> Option<McpCaller> {
    None
}

#[tool_router]
impl OxideMcpServer {
    #[tool(
        description = "List all areas",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_areas(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::list_areas(&ctx).await)
    }
    #[tool(
        description = "Get area details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_area(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::get_area(&ctx, params).await)
    }
    #[tool(
        description = "Create a new area",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_area(&self, params: Parameters<CreateAreaParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::create_area(&ctx, params).await)
    }
    #[tool(
        description = "Delete an area and its file",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_area(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::delete_area(&ctx, params).await)
    }
    #[tool(
        description = "List rooms in an area",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_rooms(&self, params: Parameters<AreaIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::list_rooms(&ctx, params).await)
    }
    #[tool(
        description = "Get room details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_room(&self, params: Parameters<RoomIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::get_room(&ctx, params).await)
    }
    #[tool(
        description = "Create a new room in an area",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_room(&self, params: Parameters<CreateRoomParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::create_room(&ctx, params).await)
    }
    #[tool(
        description = "Delete a room from an area",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_room(&self, params: Parameters<DeleteRoomParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::delete_room(&ctx, params).await)
    }
    #[tool(
        description = "Link two rooms together by adding an exit",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn link_rooms(&self, params: Parameters<LinkRoomsParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::link_rooms(&ctx, params).await)
    }
    #[tool(
        description = "Add a portal (keyword-based exit) to a room",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_portal(&self, params: Parameters<AddPortalParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::add_portal(&ctx, params).await)
    }
    #[tool(
        description = "Remove a portal from a room by keyword",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn remove_portal(&self, params: Parameters<RemovePortalParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::remove_portal(&ctx, params).await)
    }
    #[tool(
        description = "Update a room's fields inline",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_room(&self, params: Parameters<UpdateRoomFieldsParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::update_room(&ctx, params).await)
    }
    #[tool(
        description = "Update fields on any template type except rooms (use update_room for rooms)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_template(&self, params: Parameters<UpdateFieldsParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::areas::update_template(&ctx, params).await)
    }
    #[tool(
        description = "List all mob templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_mobs(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_mobs(&ctx).await)
    }
    #[tool(
        description = "Get mob template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_mob(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_mob(&ctx, params).await)
    }
    #[tool(
        description = "Create a new mob template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_mob(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_mob(&ctx, params).await)
    }
    #[tool(
        description = "Delete a mob template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_mob(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_mob(&ctx, params).await)
    }
    #[tool(
        description = "List all item templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_items(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_items(&ctx).await)
    }
    #[tool(
        description = "Get item template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_item(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_item(&ctx, params).await)
    }
    #[tool(
        description = "Create a new item template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_item(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_item(&ctx, params).await)
    }
    #[tool(
        description = "Delete an item template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_item(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_item(&ctx, params).await)
    }
    #[tool(
        description = "List all quest templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_quests(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_quests(&ctx).await)
    }
    #[tool(
        description = "Get quest template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_quest(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_quest(&ctx, params).await)
    }
    #[tool(
        description = "Create a new quest template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_quest(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_quest(&ctx, params).await)
    }
    #[tool(
        description = "Delete a quest template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_quest(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_quest(&ctx, params).await)
    }
    #[tool(
        description = "List all faction templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_factions(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_factions(&ctx).await)
    }
    #[tool(
        description = "Get faction template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_faction(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_faction(&ctx, params).await)
    }
    #[tool(
        description = "Create a new faction template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_faction(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_faction(&ctx, params).await)
    }
    #[tool(
        description = "Delete a faction template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_faction(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_faction(&ctx, params).await)
    }
    #[tool(
        description = "List all recipe templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_recipes(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_recipes(&ctx).await)
    }
    #[tool(
        description = "Get recipe template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_recipe(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_recipe(&ctx, params).await)
    }
    #[tool(
        description = "Create a new recipe template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_recipe(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_recipe(&ctx, params).await)
    }
    #[tool(
        description = "Delete a recipe template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_recipe(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_recipe(&ctx, params).await)
    }
    #[tool(
        description = "List all shop templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_shops(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_shops(&ctx).await)
    }
    #[tool(
        description = "Get shop template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_shop(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_shop(&ctx, params).await)
    }
    #[tool(
        description = "Create a new shop template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_shop(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_shop(&ctx, params).await)
    }
    #[tool(
        description = "Delete a shop template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_shop(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_shop(&ctx, params).await)
    }
    #[tool(
        description = "List all deity templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_deities(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_deities(&ctx).await)
    }
    #[tool(
        description = "Get deity template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_deity(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_deity(&ctx, params).await)
    }
    #[tool(
        description = "Create a new deity template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_deity(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_deity(&ctx, params).await)
    }
    #[tool(
        description = "Delete a deity template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_deity(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_deity(&ctx, params).await)
    }
    #[tool(
        description = "List all stance templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_stances(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_stances(&ctx).await)
    }
    #[tool(
        description = "Get stance template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_stance(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_stance(&ctx, params).await)
    }
    #[tool(
        description = "Create a new stance template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_stance(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_stance(&ctx, params).await)
    }
    #[tool(
        description = "Delete a stance template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_stance(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_stance(&ctx, params).await)
    }
    #[tool(
        description = "List all item set templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_sets(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_sets(&ctx).await)
    }
    #[tool(
        description = "Get item set template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_set(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_set(&ctx, params).await)
    }
    #[tool(
        description = "Create a new item set template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_set(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_set(&ctx, params).await)
    }
    #[tool(
        description = "Delete an item set template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_set(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_set(&ctx, params).await)
    }
    #[tool(
        description = "List all affix templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_affixes(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_affixes(&ctx).await)
    }
    #[tool(
        description = "Get affix template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_affix(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_affix(&ctx, params).await)
    }
    #[tool(
        description = "Create a new affix template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_affix(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_affix(&ctx, params).await)
    }
    #[tool(
        description = "Delete an affix template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_affix(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_affix(&ctx, params).await)
    }
    #[tool(
        description = "List all passive templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_passives(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_passives(&ctx).await)
    }
    #[tool(
        description = "Get passive template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_passive(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_passive(&ctx, params).await)
    }
    #[tool(
        description = "Create a new passive template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_passive(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_passive(&ctx, params).await)
    }
    #[tool(
        description = "Delete a passive template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_passive(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_passive(&ctx, params).await)
    }
    #[tool(
        description = "List all skill templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_skills(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_skills(&ctx).await)
    }
    #[tool(
        description = "Get skill template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_skill(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_skill(&ctx, params).await)
    }
    #[tool(
        description = "Create a new skill template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_skill(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_skill(&ctx, params).await)
    }
    #[tool(
        description = "Delete a skill template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_skill(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_skill(&ctx, params).await)
    }
    #[tool(
        description = "List all ROM 2.4 skill/spell group templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_skill_groups(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_skill_groups(&ctx).await)
    }
    #[tool(
        description = "Get skill/spell group template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_skill_group(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_skill_group(&ctx, params).await)
    }
    #[tool(
        description = "Create a new skill/spell group template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_skill_group(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_skill_group(&ctx, params).await)
    }
    #[tool(
        description = "Delete a skill/spell group template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_skill_group(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_skill_group(&ctx, params).await)
    }
    #[tool(
        description = "List all race templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_races(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_races(&ctx).await)
    }
    #[tool(
        description = "Get race template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_race(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_race(&ctx, params).await)
    }
    #[tool(
        description = "Create a new race template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_race(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_race(&ctx, params).await)
    }
    #[tool(
        description = "Delete a race template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_race(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_race(&ctx, params).await)
    }
    #[tool(
        description = "List all class templates",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_classes(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::list_classes(&ctx).await)
    }
    #[tool(
        description = "Get class template details",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_class(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::get_class(&ctx, params).await)
    }
    #[tool(
        description = "Create a new class template",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_class(&self, params: Parameters<CreateEntityParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::create_class(&ctx, params).await)
    }
    #[tool(
        description = "Delete a class template",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_class(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::entities::delete_class(&ctx, params).await)
    }
    #[tool(
        description = "List all social emotes configured in socials.toml",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_socials(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::list_socials(&ctx).await)
    }
    #[tool(
        description = "Get social emote details from socials.toml",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_social(&self, params: Parameters<IdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::get_social(&ctx, params).await)
    }
    #[tool(
        description = "Create a new social emote in socials.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_social(&self, params: Parameters<SocialUpsertParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::create_social(&ctx, params).await)
    }
    #[tool(
        description = "Update an existing social emote in socials.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_social(&self, params: Parameters<SocialUpsertParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::update_social(&ctx, params).await)
    }
    #[tool(
        description = "Delete a social emote from socials.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_social(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::delete_social(&ctx, params).await)
    }
    #[tool(
        description = "Get weather conditions, seasons, and zones from weather.toml",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_weather(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::get_weather(&ctx).await)
    }
    #[tool(
        description = "Create or update a weather condition in weather.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_weather_condition(
        &self,
        params: Parameters<UpdateWeatherConditionParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::update_weather_condition(&ctx, params).await)
    }
    #[tool(
        description = "Delete a weather condition from weather.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_weather_condition(&self, params: Parameters<DeleteIdParam>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::delete_weather_condition(&ctx, params).await)
    }
    #[tool(
        description = "Get configured reserved character names and staff prefixes from reserved_names.toml",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_reserved_names(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::get_reserved_names(&ctx).await)
    }
    #[tool(
        description = "Update reserved character name lists (system, imm_only, blocked_prefixes, creatures, custom) in reserved_names.toml",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_reserved_names(
        &self,
        params: Parameters<UpdateReservedNamesParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::update_reserved_names(&ctx, params).await)
    }
    #[tool(
        description = "Get active gameplay rules from rules.toml (or built-in defaults if absent)",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_game_rules(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::get_game_rules(&ctx).await)
    }
    #[tool(
        description = "Update gameplay rules in rules.toml while preserving above-line comments. Validates rules before saving; staged changes require a server restart.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn update_game_rules(&self, params: Parameters<UpdateGameRulesParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::world_config::update_game_rules(&ctx, params).await)
    }
    #[tool(
        description = "Get template content as TOML for any type",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_template_raw(&self, params: Parameters<GetTemplateRawParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::get_template_raw(&ctx, params).await)
    }
    #[tool(
        description = "Validate all templates for cross-reference errors",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::validate(&ctx).await)
    }
    #[tool(
        description = "Get content statistics summary",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_stats(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::get_stats(&ctx).await)
    }
    #[tool(
        description = "Fuzzy search all template names and descriptions",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search(&self, params: Parameters<SearchParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::search(&ctx, params).await)
    }
    #[tool(
        description = "Show staged content diff, revision, and restart status (Online Only)",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn content_status(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::content_status(&ctx).await)
    }
    #[tool(
        description = "Validate and promote staged content changes to live (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn content_commit(&self, params: Parameters<ContentCommitParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::content_commit(&ctx, params).await)
    }
    #[tool(
        description = "Discard all uncommitted staged content changes (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn content_discard(&self, params: Parameters<ContentDiscardParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::tools::content_discard(&ctx, params).await)
    }
    #[tool(
        description = "Simulate loot drops from a mob template",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_loot(&self, params: Parameters<SimulateLootParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_loot(&ctx, params).await)
    }
    #[tool(
        description = "Simulate combat rounds between two characters (based on templates)",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_combat(&self, params: Parameters<SimulateCombatParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_combat(&ctx, params).await)
    }
    #[tool(
        description = "Simulate character progression stats level-by-level",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_progression(
        &self,
        params: Parameters<SimulateProgressionParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_progression(&ctx, params).await)
    }
    #[tool(
        description = "Simulate a gear loadout on a mock character and show final stats",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_gear_loadout(
        &self,
        params: Parameters<SimulateGearLoadoutParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_gear_loadout(&ctx, params).await)
    }
    #[tool(
        description = "Simulate AI random wander paths and room visit frequencies",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_ai_wander(
        &self,
        params: Parameters<SimulateAiWanderParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_ai_wander(&ctx, params).await)
    }
    #[tool(
        description = "Simulate shop buying/selling transaction pricing across reputation levels",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_shop_transaction(
        &self,
        params: Parameters<SimulateShopTransactionParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_shop_transaction(&ctx, params).await)
    }
    #[tool(
        description = "Validate skill prerequisites for circular dependency loops",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate_content_dag(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::validate_content_dag(&ctx).await)
    }
    #[tool(
        description = "Simulate recipe crafting outcomes based on character stats",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_crafting(
        &self,
        params: Parameters<SimulateCraftingParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_crafting(&ctx, params).await)
    }
    #[tool(
        description = "Simulate casting spells or using active abilities",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_skill_use(
        &self,
        params: Parameters<SimulateSkillUseParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_skill_use(&ctx, params).await)
    }
    #[tool(
        description = "Simulate adoption constraints and prayer buff effects for a deity",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_prayer(&self, params: Parameters<SimulatePrayerParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_prayer(&ctx, params).await)
    }
    #[tool(
        description = "Check if a character satisfies requirements for a prestige class",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_prestige_eligibility(
        &self,
        params: Parameters<SimulatePrestigeParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(
            crate::handlers::simulation::simulate_prestige_eligibility(&ctx, params).await,
        )
    }
    #[tool(
        description = "Evaluate stat and AC modifiers applied to a group based on party layout and formation",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_group_formation(
        &self,
        params: Parameters<SimulateGroupParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_group_formation(&ctx, params).await)
    }
    #[tool(
        description = "Calculate XP loss penalties, corpse decay, and ghost parameters when a player dies",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_death_penalty(
        &self,
        params: Parameters<SimulateDeathParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_death_penalty(&ctx, params).await)
    }
    #[tool(
        description = "Simulate character creation against the content registry",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn simulate_character_creation(
        &self,
        params: Parameters<SimulateCharacterCreationParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::simulation::simulate_character_creation(&ctx, params).await)
    }
    #[tool(
        description = "List all currently connected players in the MUD (Online Only)",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_connected_players(&self) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::list_connected_players(&ctx).await)
    }
    #[tool(
        description = "Put an item from a template into a player's inventory (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_put_item(&self, params: Parameters<PutItemParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_put_item(&ctx, params).await)
    }
    #[tool(
        description = "Teleport a player to a specific room by its key (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_teleport(&self, params: Parameters<TeleportParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_teleport(&ctx, params).await)
    }
    #[tool(
        description = "Force a player to execute a command as if they typed it (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_force_command(&self, params: Parameters<ForceCommandParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_force_command(&ctx, params).await)
    }
    #[tool(
        description = "Disconnect (kick) an online player from the server with an optional message (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_kick(&self, params: Parameters<KickParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_kick(&ctx, params).await)
    }
    #[tool(
        description = "Set character attributes, pools, level, or XP (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_set_stat(&self, params: Parameters<SetStatParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_set_stat(&ctx, params).await)
    }
    #[tool(
        description = "Spawn an NPC from a template into a specific room (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_load_mob(&self, params: Parameters<LoadMobParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_load_mob(&ctx, params).await)
    }
    #[tool(
        description = "Spawn an item from a template into a specific room (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_load_item(&self, params: Parameters<LoadItemParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_load_item(&ctx, params).await)
    }
    #[tool(
        description = "Broadcast a global echo message to all players (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_gecho(&self, params: Parameters<GechoParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_gecho(&ctx, params).await)
    }
    #[tool(
        description = "Advance a player to a specific level (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_advance(&self, params: Parameters<AdvanceParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_advance(&ctx, params).await)
    }
    #[tool(
        description = "Inspect ECS stats and components of a target character or NPC (Online Only)",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_stat(&self, params: Parameters<StatParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_stat(&ctx, params).await)
    }
    #[tool(
        description = "Fully heal a target's HP, mana, and stamina (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_heal(&self, params: Parameters<HealParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_heal(&ctx, params).await)
    }
    #[tool(
        description = "Deal direct damage to a target entity (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_damage(&self, params: Parameters<DamageParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_damage(&ctx, params).await)
    }
    #[tool(
        description = "Instantly kill a target entity (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_kill(&self, params: Parameters<KillParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_kill(&ctx, params).await)
    }
    #[tool(
        description = "Revive a dead or ghost target entity (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_revive(&self, params: Parameters<ReviveParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_revive(&ctx, params).await)
    }
    #[tool(
        description = "Set character alignment (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_set_alignment(&self, params: Parameters<SetAlignmentParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_set_alignment(&ctx, params).await)
    }
    #[tool(
        description = "Adjust character faction standing (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_set_faction(&self, params: Parameters<SetFactionParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_set_faction(&ctx, params).await)
    }
    #[tool(
        description = "Purge all NPCs from a room (Online Only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_purge_room(&self, params: Parameters<PurgeRoomParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_purge_room(&ctx, params).await)
    }
    #[tool(
        description = "Initiate a graceful server shutdown, optionally delayed (Admin only)",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = false
        )
    )]
    async fn imm_shutdown(&self, params: Parameters<ShutdownParams>) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_shutdown(&ctx, params).await)
    }
    #[tool(
        description = "Cancel a scheduled graceful server shutdown (Admin only)",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn imm_cancel_shutdown(
        &self,
        params: Parameters<CancelShutdownParams>,
    ) -> CallToolResult {
        let ctx = self.handler_context();
        to_tool_result(crate::handlers::immortal::imm_cancel_shutdown(&ctx, params).await)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for OxideMcpServer {
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let caller = extract_caller(&context);
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        crate::backend::CURRENT_MCP_CALLER
            .scope(caller, self.tool_router.call(tcc))
            .await
    }

    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();

        ServerConfig::new(capabilities)
            .with_server_info(Implementation::from_build_env())
            .with_instructions(
                "OxideMUD MCP Server: inspect, create, validate, and simulate OxideMUD game content.\n\
                 - Modes: Remote Streamable HTTP (`/mcp`) runs directly inside `oxide-server` with Bearer API key auth and per-caller RBAC. Offline CLI (`oxide-mcp`) edits local content/ TOML files (restart server to pick up local edits). Legacy `--ws` connects over /ws/rpc (`content.snapshot` + `boot_id`/`revision` caching). Online edits stage in `.staging/` without affecting live players; builders explore uncommitted edits in-game via `@preview enter|reload|exit`.\n\
                 - Publishing (Online): Call `content_status` to inspect staged changes, `validate` + `validate_content_dag` to verify integrity, then `content_commit` with `confirm: true` (`HotSafe` changes apply live; `RestartRequired` structural/delete changes require Admin, promote to disk, and mark `pending_restart`). Use `content_discard` (`confirm: true`) to revert staged changes.\n\
                 - Safety: `create_*` refuses to overwrite existing IDs; destructive ops (`delete_*`, `content_commit`, `content_discard`, `imm_force_command`, `imm_kick`, `imm_kill`, `imm_purge_room`, `imm_shutdown`, `imm_cancel_shutdown`) require explicit confirmation. In Online Mode, simulations run server-side against merged `committed + .staging/` content; in Offline Mode they run locally.",
            )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let items = [
            (
                "oxide://stats",
                "stats",
                "Content Statistics",
                "Template counts across all content categories",
                "text/plain",
            ),
            (
                "oxide://validation",
                "validation",
                "Template Validation Report",
                "Cross-reference and TOML parse validation report",
                "text/plain",
            ),
            (
                "oxide://staging/status",
                "staging_status",
                "Staging Status",
                "Uncommitted .staging/ diff, revision, commit classification, and pending_restart status",
                "application/json",
            ),
            (
                "oxide://weather",
                "weather",
                "Weather Configuration",
                "Configured weather conditions, seasons, and zones from weather.toml",
                "text/plain",
            ),
            (
                "oxide://socials",
                "socials",
                "Social Emotes",
                "Configured social emotes from socials.toml",
                "text/plain",
            ),
        ];

        let resources = items
            .into_iter()
            .map(|(uri, name, title, desc, mime)| {
                Resource::new(uri, name)
                    .with_title(title)
                    .with_description(desc)
                    .with_mime_type(mime)
            })
            .collect();

        Ok(ListResourcesResult {
            resources,
            ..Default::default()
        })
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        let templates = [
            (
                "oxide://areas/{area_id}",
                "area_details",
                "Area Details",
                "Metadata, spawns, and rooms list for a single area",
                "text/plain",
            ),
            (
                "oxide://rooms/{area_id}/{room_id}",
                "room_details",
                "Room Details",
                "Room description, exits, portals, and spawns",
                "text/plain",
            ),
            (
                "oxide://templates/{category}/{id}",
                "template_raw_toml",
                "Raw Template TOML",
                "Raw TOML source for any template category and ID",
                "application/toml",
            ),
        ];

        let resource_templates = templates
            .into_iter()
            .map(|(uri_template, name, title, desc, mime)| {
                ResourceTemplate::new(uri_template, name)
                    .with_title(title)
                    .with_description(desc)
                    .with_mime_type(mime)
            })
            .collect();

        Ok(ListResourceTemplatesResult {
            resource_templates,
            ..Default::default()
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let caller = extract_caller(&context);
        crate::backend::CURRENT_MCP_CALLER
            .scope(caller, async move {
                let ctx = self.handler_context();
                read_resource_by_uri(&ctx, &request.uri)
                    .await
                    .map(Into::into)
            })
            .await
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let prompts = vec![
            Prompt::new(
                "design_area",
                Some(
                    "Step-by-step workflow to design, build, validate, and simulate a new area cleanly.",
                ),
                Some(vec![
                    PromptArgument::new("theme")
                        .with_description(
                            "Narrative theme or setting for the area (e.g. 'sunken dwarven forge')",
                        )
                        .with_required(true),
                    PromptArgument::new("level_range")
                        .with_description("Target character level range (e.g. '10-15')")
                        .with_required(false),
                ]),
            ),
            Prompt::new(
                "balance_encounter",
                Some(
                    "Analyze and tune a mob's combat balance and loot tables using real oxide-core simulators.",
                ),
                Some(vec![
                    PromptArgument::new("mob_id")
                        .with_description("Mob template ID to evaluate and tune")
                        .with_required(true),
                    PromptArgument::new("player_level")
                        .with_description(
                            "Target player level for encounter simulation (default 1)",
                        )
                        .with_required(false),
                ]),
            ),
            Prompt::new(
                "review_staged_changes",
                Some(
                    "Inspect pending .staging/ changes, run full validation, and decide on HotSafe vs RestartRequired commit.",
                ),
                Some(vec![]),
            ),
        ];

        Ok(ListPromptsResult {
            prompts,
            ..Default::default()
        })
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        render_prompt_by_name(&request.name, request.arguments).map(Into::into)
    }
}

async fn read_resource_by_uri(
    ctx: &crate::context::HandlerContext<'_>,
    uri: &str,
) -> Result<ReadResourceResult, ErrorData> {
    let (text, mime): (String, &str) = match uri {
        "oxide://stats" => (crate::handlers::tools::get_stats(ctx).await, "text/plain"),
        "oxide://validation" => (crate::handlers::tools::validate(ctx).await, "text/plain"),
        "oxide://staging/status" => {
            let body = if ctx.has_creds() {
                let s = crate::handlers::tools::content_status(ctx).await;
                if s.starts_with("Error:")
                    || s.starts_with("Error ")
                    || s.starts_with("Offline mode:")
                {
                    return Err(ErrorData::internal_error(s, None));
                }
                s
            } else {
                serde_json::json!({
                    "mode": "offline",
                    "dirty": false,
                    "message": "Staging status is only active in online mode; offline edits modify local content/ files directly."
                })
                .to_string()
            };
            (body, "application/json")
        }
        "oxide://weather" => (
            crate::handlers::world_config::get_weather(ctx).await,
            "text/plain",
        ),
        "oxide://socials" => (
            crate::handlers::world_config::list_socials(ctx).await,
            "text/plain",
        ),
        _ if uri.starts_with("oxide://areas/") => {
            let area_id = uri.trim_start_matches("oxide://areas/");
            if area_id.is_empty() || area_id.contains('/') {
                return Err(ErrorData::resource_not_found(
                    format!("Invalid area resource URI: {uri}"),
                    None,
                ));
            }
            let out = crate::handlers::areas::get_area(
                ctx,
                Parameters(IdParam {
                    id: area_id.to_string(),
                }),
            )
            .await;
            if out.starts_with("Error:") {
                return Err(ErrorData::resource_not_found(out, None));
            }
            (out, "text/plain")
        }
        _ if uri.starts_with("oxide://rooms/") => {
            let rest = uri.trim_start_matches("oxide://rooms/");
            let Some((area_id, room_id)) = rest.split_once('/') else {
                return Err(ErrorData::resource_not_found(
                    format!(
                        "Invalid room resource URI (expected oxide://rooms/{{area_id}}/{{room_id}}): {uri}"
                    ),
                    None,
                ));
            };
            if area_id.is_empty() || room_id.is_empty() || room_id.contains('/') {
                return Err(ErrorData::resource_not_found(
                    format!("Invalid room resource URI: {uri}"),
                    None,
                ));
            }
            let out = crate::handlers::areas::get_room(
                ctx,
                Parameters(RoomIdParam {
                    area_id: area_id.to_string(),
                    room_id: room_id.to_string(),
                }),
            )
            .await;
            if out.starts_with("Error:") {
                return Err(ErrorData::resource_not_found(out, None));
            }
            (out, "text/plain")
        }
        _ if uri.starts_with("oxide://templates/") => {
            let rest = uri.trim_start_matches("oxide://templates/");
            let Some((category, id)) = rest.split_once('/') else {
                return Err(ErrorData::resource_not_found(
                    format!(
                        "Invalid template resource URI (expected oxide://templates/{{category}}/{{id}}): {uri}"
                    ),
                    None,
                ));
            };
            if category.is_empty() || id.is_empty() || id.contains('/') {
                return Err(ErrorData::resource_not_found(
                    format!("Invalid template resource URI: {uri}"),
                    None,
                ));
            }
            let out = crate::handlers::tools::get_template_raw(
                ctx,
                Parameters(GetTemplateRawParams {
                    category: category.to_string(),
                    id: id.to_string(),
                }),
            )
            .await;
            if out.starts_with("Error:") {
                return Err(ErrorData::resource_not_found(out, None));
            }
            (out, "application/toml")
        }
        _ => {
            return Err(ErrorData::resource_not_found(
                format!("Unknown resource URI: {uri}"),
                None,
            ));
        }
    };

    Ok(ReadResourceResult::new(vec![
        ResourceContents::text(text, uri).with_mime_type(mime),
    ]))
}

fn render_prompt_by_name(
    name: &str,
    arguments: Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<GetPromptResult, ErrorData> {
    let args = arguments.unwrap_or_default();
    let arg_str = |key: &str| args.get(key).and_then(|v| v.as_str()).unwrap_or("");

    match name {
        "design_area" => {
            let theme = arg_str("theme");
            if theme.is_empty() {
                return Err(ErrorData::invalid_params(
                    "Prompt 'design_area' requires a non-empty 'theme' argument.",
                    None,
                ));
            }
            let level_range = match arg_str("level_range") {
                "" => "appropriate to existing progression".to_string(),
                r => r.to_string(),
            };
            let prompt_text = format!(
                "Design a new OxideMUD area with theme '{theme}' (target level range: {level_range}).\n\
                 Follow this workflow:\n\
                 1. Read `oxide://stats` and `list_areas` / `list_items` / `list_mobs` to align IDs, loot tiers, and exits with existing content.\n\
                 2. Call `create_area`, then `create_room` and `link_rooms` (use `create_mob` / `create_item` for custom encounters). Note: edits in online mode stay in `.staging/` isolated from live players.\n\
                 3. Run `validate`, `validate_content_dag`, `simulate_combat`, and `simulate_loot` (real `oxide-core` systems) to verify pacing and drops.\n\
                 4. Call `content_status` to summarize staged additions/classification before asking whether to run `content_commit` or inspect in `@preview enter`."
            );
            Ok(
                GetPromptResult::new(vec![PromptMessage::new_text(Role::User, prompt_text)])
                    .with_description(
                        "Workflow to design, validate, and simulate a new OxideMUD area",
                    ),
            )
        }
        "balance_encounter" => {
            let mob_id = arg_str("mob_id");
            if mob_id.is_empty() {
                return Err(ErrorData::invalid_params(
                    "Prompt 'balance_encounter' requires a non-empty 'mob_id' argument.",
                    None,
                ));
            }
            let lvl = match arg_str("player_level") {
                "" => "5",
                v => v,
            };
            let prompt_text = format!(
                "Evaluate encounter balance for mob '{mob_id}' against a level-{lvl} character:\n\
                 1. Call `get_mob` for '{mob_id}' (and `get_template_raw` if needed).\n\
                 2. Run `simulate_combat` and `simulate_loot` (and `simulate_death_penalty` for worst-case stakes).\n\
                 3. Compare TTK, win rate, damage per round, and drop rates; propose or stage adjustments with `update_template` without over-tuning.\n\
                 4. Re-run `validate` and `simulate_combat` to verify the tuned encounter."
            );
            Ok(
                GetPromptResult::new(vec![PromptMessage::new_text(Role::User, prompt_text)])
                    .with_description(
                        "Workflow to balance an encounter using real game simulators",
                    ),
            )
        }
        "review_staged_changes" => {
            let prompt_text = "Review all currently staged OxideMUD content changes:\n\
                 1. Call `content_status` to inspect added, modified, and deleted files plus `classification` (`hot_safe` vs `restart_required`) and `pending_restart`.\n\
                 2. Run `validate` and `validate_content_dag` to confirm 0 parse, cross-reference, or DAG errors.\n\
                 3. Summarize the changes clearly for the admin/immortal, highlighting whether `content_commit` will apply live (`hot_safe`) or require Admin + restart (`restart_required`), and ask before committing or discarding.";
            Ok(
                GetPromptResult::new(vec![PromptMessage::new_text(Role::User, prompt_text)])
                    .with_description(
                        "Checklist for reviewing and safely committing .staging/ edits",
                    ),
            )
        }
        other => Err(ErrorData::invalid_params(
            format!("Unknown prompt: {other}"),
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_server_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(dir.join("areas/vale/rooms")).unwrap();
        fs::write(
            dir.join("areas/vale/area.toml"),
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"Valley\"\n[[spawns]]\nroom = \"square\"\nlabel = \"Square\"\ndescription = \"Start\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("areas/vale/rooms/square.toml"),
            "id = \"square\"\narea = \"vale\"\nname = \"Town Square\"\ndescription = \"Stone square\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("socials.toml"),
            "format_version = 1\n\n[wave]\nname = \"wave\"\nchar_no_target = \"You wave.\"\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn server_info_advertises_tools_resources_prompts_and_instructions() {
        let dir = PathBuf::from(".");
        let srv = OxideMcpServer::new(dir, None, None);
        let info = srv.get_info();
        assert!(info.capabilities.tools.is_some());
        assert!(info.capabilities.resources.is_some());
        assert!(info.capabilities.prompts.is_some());
        let instr = info.instructions.expect("server instructions set");
        assert!(instr.contains("content_commit"));
        assert!(instr.contains("@preview"));

        // Spot check tool annotations
        let delete_area_tool = srv.tool_router.get("delete_area").expect("delete_area");
        assert_eq!(
            delete_area_tool
                .annotations
                .as_ref()
                .and_then(|a| a.destructive_hint),
            Some(true)
        );
        let get_stats_tool = srv.tool_router.get("get_stats").expect("get_stats");
        assert_eq!(
            get_stats_tool
                .annotations
                .as_ref()
                .and_then(|a| a.read_only_hint),
            Some(true)
        );
        assert!(srv.tool_router.get("imm_kick").is_some());
        assert!(srv.tool_router.get("create_social").is_some());
        assert!(srv.tool_router.get("update_weather_condition").is_some());
    }

    #[tokio::test]
    async fn imm_kick_requires_confirm() {
        let dir = PathBuf::from(".");
        let srv = OxideMcpServer::new(
            dir,
            Some("ws://127.0.0.1:1/ws/rpc".into()),
            Some("valid-key-123".into()),
        );
        let ctx = srv.handler_context();
        let res = crate::handlers::immortal::imm_kick(
            &ctx,
            Parameters(KickParams {
                player_name: "Bob".into(),
                message: None,
                confirm: false,
            }),
        )
        .await;
        assert!(res.starts_with("Error:"), "got: {res}");
        assert!(res.contains("confirm"));
    }

    #[tokio::test]
    async fn server_reads_resources_and_prompts_without_transport() {
        let dir = temp_dir("resources_prompts");
        let srv = OxideMcpServer::new(dir.clone(), None, None);
        let ctx = srv.handler_context();

        let stats = read_resource_by_uri(&ctx, "oxide://stats").await.unwrap();
        assert_eq!(stats.contents.len(), 1);
        let area = read_resource_by_uri(&ctx, "oxide://areas/vale")
            .await
            .unwrap();
        assert_eq!(area.contents.len(), 1);
        let room = read_resource_by_uri(&ctx, "oxide://rooms/vale/square")
            .await
            .unwrap();
        assert_eq!(room.contents.len(), 1);
        let staging = read_resource_by_uri(&ctx, "oxide://staging/status")
            .await
            .unwrap();
        assert_eq!(staging.contents.len(), 1);
        assert!(read_resource_by_uri(&ctx, "oxide://unknown").await.is_err());

        let mut args = serde_json::Map::new();
        args.insert(
            "theme".into(),
            serde_json::Value::String("frozen keep".into()),
        );
        let prompt = render_prompt_by_name("design_area", Some(args)).unwrap();
        assert_eq!(prompt.messages.len(), 1);
        assert!(render_prompt_by_name("design_area", None).is_err());
        assert!(render_prompt_by_name("review_staged_changes", None).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }
}
