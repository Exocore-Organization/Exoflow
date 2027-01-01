//! ExoFlow's Rust SDK, ported from the audited `@exocore/sdk` source.

pub mod api;
pub mod config;
pub mod error;
pub mod gateway;
pub mod mcp;
pub mod providers;
pub mod questions;
pub mod terminal_fox;
pub mod terminal_theme;
pub mod token;
pub mod tools;
pub mod turn;
pub mod usage;

pub use api::{
    ApiConfig, ExocodeApi, OpenAIRequest, OpenAiRequest, ToolDefinition, load_api_config,
    loadApiConfig,
};
pub use config::{
    ModelCatalog, ModelSource, allowed_exocore_models, get_base_url, get_exocore_models,
    get_model_catalog, get_models, getBaseUrl, getModels, load_apis, load_username, loadApis,
    loadUsername, onboard_username, onboardUsername, save_username, saveUsername,
};
pub use error::{Result, SdkError};
pub use gateway::{GatewayOptions, GatewayStream, chat_stream, chatStream};
pub use mcp::{MCPManager, McpManager, McpServerConfig, mcp_manager, mcpManager};
pub use terminal_fox::render_fox_sprite_lines;
pub use terminal_theme::{BrandColors, resolve_terminal_brand_colors};
pub use token::{TokenCounter, TokenUpdate, token_counter, tokenCounter};
pub use tools::{
    Tool, ToolContext, ToolDefinition as RegisteredToolDefinition, execute_tool_by_name,
    executeToolByName, get_registered_tools, get_tool, get_tool_definitions, getToolDefinitions,
    register_tool,
};

/// The source package uses this exported spelling. Keep an alias for callers
/// that are migrating from its TypeScript SDK.
#[allow(non_camel_case_types)]
pub type ExocodeAPI = ExocodeApi;
