use acpc_core::LocalEventStore;
use rust_i18n::t;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::board_state::StoredBoard;
use super::board_summary::member_name;
use crate::strings::boards as strings;
use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::session_ops::SessionBgResult;
use crate::tui_app::state::ToastKind;

pub(crate) fn spawn_load_boards(
    store: LocalEventStore,
    session: Uuid,
    results: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let boards = stored_boards(&store, session)
            .await
            .map_err(|error| format!("{error:#}"));
        let _ = results.send(SessionBgResult::Boards { session, boards });
    });
}

async fn stored_boards(store: &LocalEventStore, session: Uuid) -> anyhow::Result<Vec<StoredBoard>> {
    let mut boards = Vec::new();
    for board in store.boards(session).await? {
        let mut posts = Vec::new();
        let mut after = 0;
        while let Some(page) = store.read_board(session, &board.name, after).await? {
            let Some(last) = page.posts.last() else {
                break;
            };
            after = last.number;
            posts.extend(page.posts);
            if page.more == 0 {
                break;
            }
        }
        boards.push(StoredBoard {
            name: board.name,
            members: board.members,
            posts,
        });
    }
    Ok(boards)
}

pub(crate) async fn post_to_board(ctx: &mut IdleActionContext<'_>, name: String) {
    let Some(active) = ctx.active.as_ref() else {
        let message = t!(strings::SESSION_NOT_RUNNING);
        return ctx.state.set_toast(message, ToastKind::Error);
    };
    let Some(board) = ctx.state.streaming.boards.get_mut(&name) else {
        return;
    };
    let text = board.draft.message.expanded_text();
    let to = board.draft.to.iter().cloned().collect();
    match active.live.post_to_board(&name, text, to).await {
        Ok(posted) => {
            board.draft.message.clear();
            let not_working: Vec<String> = posted
                .finished
                .iter()
                .map(|member| member_name(ctx.state, member))
                .collect();
            if !not_working.is_empty() {
                let names = not_working.join(", ");
                ctx.state
                    .set_toast(t!(strings::STAYS_ON_BOARD, names = names), ToastKind::Info);
            }
        }
        Err(error) => ctx
            .state
            .set_toast(error.to_string(), ToastKind::RefusedInput),
    }
}
