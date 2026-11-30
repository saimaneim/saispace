use crate::server::SaiSpaceServer;
use crate::tools::{format_error, format_success};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use saispace_core::models::{ActionKind, EntityKind, RecordActivityInput};
use saispace_core::short_id;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResolveConflictParams {
    pub keep: String,
    pub drop: String,
}

#[tool_router(router = conflict_tool_router, vis = "pub")]
impl SaiSpaceServer {
    #[tool(
        name = "resolve_conflict",
        description = "Settle 2 contradicting memories (ids full or short): drop is archived into keep"
    )]
    async fn resolve_conflict(
        &self,
        Parameters(params): Parameters<ResolveConflictParams>,
    ) -> CallToolResult {
        let (keep, drop) = match (
            self.db.resolve_memory_id(&params.keep).await,
            self.db.resolve_memory_id(&params.drop).await,
        ) {
            (Ok(keep), Ok(drop)) => (keep, drop),
            (Err(err), _) | (_, Err(err)) => return format_error(&err),
        };
        let kept = match self.db.resolve_conflict(keep, drop).await {
            Ok(kept) => kept,
            Err(err) => return format_error(&err),
        };
        self.record(RecordActivityInput {
            project_id: kept.project_id,
            actor: self.actor(),
            action: ActionKind::Update,
            entity: EntityKind::Memory,
            entity_id: Some(drop),
            details: Some(serde_json::json!({ "superseded_by": kept.id, "title": kept.title })),
        })
        .await;
        format_success(&serde_json::json!({
            "kept": short_id(keep),
            "archived": short_id(drop),
        }))
    }
}
