use std::collections::BTreeSet;

use acpc_protocol::orchestration::ToolRights;

use super::boards::{BoardJoined, StartedAssignment, join_board};
use super::database::{LocalEventStore, immediate_transaction};
use super::orm::SubagentToolRightRow;
use super::subagent_assignments::upsert_assignment_record;

const ALLOW: &str = "allow";
const DENY: &str = "deny";

impl LocalEventStore {
    pub(crate) async fn start_subagent_assignments(
        &self,
        assignments: Vec<StartedAssignment>,
    ) -> anyhow::Result<Vec<BoardJoined>> {
        if assignments.is_empty() {
            return Ok(Vec::new());
        }
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let mut joined = Vec::new();
            for StartedAssignment {
                record,
                tool_rights,
                board,
            } in assignments
            {
                upsert_assignment_record(&mut transaction, &record).await?;
                replace_tool_rights(&mut transaction, &record.handle, &tool_rights).await?;
                if let Some(board) = board {
                    let (session_id, handle) = (&record.session_id, &record.handle);
                    joined.extend(join_board(&mut transaction, session_id, handle, &board).await?);
                }
            }
            transaction.commit().await?;
            Ok(joined)
        })
        .await
    }

    pub(crate) async fn load_subagent_tool_rights(
        &self,
        handle: &str,
    ) -> anyhow::Result<ToolRights> {
        let mut db = self.db();
        let rows = SubagentToolRightRow::filter(
            SubagentToolRightRow::fields()
                .handle()
                .eq(handle.to_owned()),
        )
        .exec(&mut db)
        .await?;
        let (allowed, denied): (Vec<_>, Vec<_>) =
            rows.into_iter().partition(|row| row.effect == ALLOW);
        let tools = |rows: Vec<SubagentToolRightRow>| {
            rows.into_iter()
                .map(|row| row.tool)
                .collect::<BTreeSet<_>>()
        };
        Ok(ToolRights {
            allowed: Some(tools(allowed)).filter(|tools| !tools.is_empty()),
            denied: tools(denied),
        })
    }
}

async fn replace_tool_rights(
    executor: &mut dyn toasty::Executor,
    handle: &str,
    rights: &ToolRights,
) -> anyhow::Result<()> {
    SubagentToolRightRow::filter(
        SubagentToolRightRow::fields()
            .handle()
            .eq(handle.to_owned()),
    )
    .delete()
    .exec(&mut *executor)
    .await?;
    let allowed = rights.allowed.iter().flatten().map(|tool| (ALLOW, tool));
    let denied = rights.denied.iter().map(|tool| (DENY, tool));
    for (effect, tool) in allowed.chain(denied) {
        SubagentToolRightRow::create()
            .handle(handle.to_owned())
            .effect(effect.to_owned())
            .tool(tool.clone())
            .exec(&mut *executor)
            .await?;
    }
    Ok(())
}
