use std::collections::BTreeSet;

use acpc_protocol::orchestration::ToolRights;

use super::database::{LocalEventStore, immediate_transaction};
use super::orm::SubagentToolRightRow;
use super::subagent_assignments::{SubagentAssignmentRecord, upsert_assignment_record};

const ALLOW: &str = "allow";
const DENY: &str = "deny";

impl LocalEventStore {
    pub(crate) async fn start_subagent_assignments(
        &self,
        assignments: Vec<(SubagentAssignmentRecord, ToolRights)>,
    ) -> anyhow::Result<()> {
        if assignments.is_empty() {
            return Ok(());
        }
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            for (record, rights) in assignments {
                upsert_assignment_record(&mut transaction, &record).await?;
                replace_tool_rights(&mut transaction, &record.handle, &rights).await?;
            }
            transaction.commit().await?;
            Ok(())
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
