//! aster domain: engine and catalog abstractions, notebook model, RBAC, the
//! session and handshake state ports, and the registries that wire plugins
//! together. No UI, HTTP, or database dependencies live here.

/// Stable metadata bootstrap key shared by all writers, including older servers.
pub const METADATA_INIT_LOCK: i64 = 0x4153_5445_524d_4554;

pub mod access;
pub mod audit;
pub mod auth;
pub mod catalog;
pub mod config;
pub mod contract;
pub mod engine;
pub mod error;
pub mod grants;
pub mod health;
pub mod identity;
pub mod llm;
pub mod notebook;
pub mod odcs;
pub mod registry;
pub mod secrets;
pub mod semantic;
pub mod shared_models;
pub mod state;

pub use access::{AccessModel, AccessPolicy};
pub use audit::{AuditEvent, AuditSink, InMemoryAudit};
pub use auth::{authorize, Action, Principal, Role, SharedModelGrant};
pub use catalog::{
    Catalog, CatalogId, ColumnSchema, Namespace, TableDescriptor, TableRef, TableSchema,
};
pub use config::{
    AppConfig, BindingPolicy, CatalogBindingConfig, CatalogConfig, EngineConfig, EngineCredential,
    TrinoDelegationConfig,
};
pub use contract::{for_table, relevant, ContractField, DataContract};
pub use engine::{
    Column, EngineId, EngineIdentity, EngineInfo, EngineToken, QueryEngine, QueryRequest,
    QueryResult,
};
pub use error::{CoreError, Result};
pub use grants::{authorize_engine, Grants, InMemoryGrants};
pub use health::Health;
pub use identity::{
    CurrentIdentity, CurrentIdentityProvider, Identity, IdentityHandshake, IdentityProvider,
};
pub use llm::{InMemoryLlm, LlmConfig, LlmStore};
pub use notebook::{
    Cell, CellKind, InMemoryNotebookOwners, Notebook, NotebookContext, NotebookOwnerChange,
    NotebookOwnerRecord, NotebookOwners, NotebookPrecondition, NotebookSave, NotebookSnapshot,
    NotebookStore,
};
pub use registry::{CatalogRegistry, EngineRegistry};
pub use secrets::{require, EnvSecrets, InMemorySecrets, SecretStore};
pub use semantic::{SemanticFormat, TableModel};
pub use shared_models::{
    AdminSharedModelSummary, EncryptedSharedModel, InMemorySharedModels, SharedModelStore,
};
pub use state::{
    new_sid, HandshakeStore, InMemoryHandshakes, InMemorySessions, InMemoryUserState,
    SessionRecord, SessionRegistry, UserState, WorkingState,
};

pub mod conversation;
pub use conversation::{
    conversation_phrase, ChatMessage, Conversation, ConversationStore, ConversationSummary,
    InMemoryConversations,
};

pub mod exchange;
pub use exchange::{CellResult, ExchangeStore, InMemoryExchanges, NotebookExchange};

pub mod workspace;
pub use workspace::WorkspaceRecovery;

pub mod personal_model_policy;
pub use personal_model_policy::{
    InMemoryPersonalModelPolicy, PersonalModelPolicy, PersonalModelPolicyStore,
};

pub mod skills;

pub mod mcp;
