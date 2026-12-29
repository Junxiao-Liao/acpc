use std::collections::HashSet;

use uuid::Uuid;

use super::merge::{ConversationTree, PromptMark, SessionOutline, merge_outlines};
use crate::local_events::branch::BranchPoint;
use crate::local_events::{LocalEventStore, PromptOfConversation, orm};
use crate::research::research_command_line;

pub async fn conversation_tree(
    store: &LocalEventStore,
    shown: BranchPoint,
) -> anyhow::Result<ConversationTree> {
    let mut outlines = Vec::new();
    for row in related_sessions(store, shown.session).await? {
        let session = Uuid::parse_str(&row.logical_session_id)?;
        let prompts = store.prompts_of_conversation(session).await?;
        outlines.push(SessionOutline {
            session,
            parent: row
                .parent_session_id
                .and_then(|parent| Uuid::parse_str(&parent).ok())
                .zip(row.fork_seq),
            head: store.head(session).await?,
            last_activity_ms: row.last_activity_ms,
            prompts: prompts.into_iter().map(prompt_mark).collect(),
        });
    }
    Ok(merge_outlines(outlines, shown))
}

fn prompt_mark(prompt: PromptOfConversation) -> PromptMark {
    PromptMark {
        seq: prompt.seq,
        turn_id: prompt.turn_id,
        text: match &prompt.research {
            Some(request) => research_command_line(request, &prompt.text),
            None => prompt.text,
        },
    }
}

async fn related_sessions(
    store: &LocalEventStore,
    session: Uuid,
) -> anyhow::Result<Vec<orm::SessionRow>> {
    let mut rows: Vec<orm::SessionRow> =
        toasty::stmt::Query::<toasty::stmt::List<orm::SessionRow>>::all()
            .exec(&mut store.db())
            .await?;
    let mut related = HashSet::from([session.to_string()]);
    loop {
        let known = related.len();
        for row in &rows {
            let linked = || std::iter::once(&row.logical_session_id).chain(&row.parent_session_id);
            if linked().any(|id| related.contains(id)) {
                related.extend(linked().cloned());
            }
        }
        if related.len() == known {
            break;
        }
    }
    rows.retain(|row| related.contains(&row.logical_session_id));
    rows.sort_by_key(|row| row.created_at_ms);
    Ok(rows)
}
