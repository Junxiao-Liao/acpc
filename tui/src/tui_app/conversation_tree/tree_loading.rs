use std::sync::Arc;
use std::time::{Duration, Instant};

use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::BranchPoint;
use acpc_core::local_events::conversation_tree::{
    ConversationTree, LeadEntry, conversation_tree, part_entries,
};
use rust_i18n::t;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::tree_view::TreeView;
use crate::strings::overlays;
use crate::tui_app::background::BgResult;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};

const ENTRIES_ARRIVE_EVERY: Duration = Duration::from_millis(50);

pub(crate) enum TreeProgress {
    Parts(ConversationTree),
    Entries(Vec<(usize, Vec<LeadEntry>)>),
    Finished,
    Failed(String),
}

pub(crate) fn open_tree(
    store: &LocalEventStore,
    results: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
) {
    let Some(shown) = state.session.stored_conversation() else {
        state.set_toast(t!(overlays::NO_TURNS), ToastKind::Info);
        return;
    };
    let request = Uuid::new_v4();
    let closed = CancellationToken::new();
    spawn_loading(
        store.clone(),
        shown,
        request,
        closed.clone(),
        results.clone(),
    );
    let view = TreeView::loading(request, Arc::new(closed.drop_guard()));
    state.overlay.overlay = Some(Overlay::Tree(Box::new(view)));
}

fn spawn_loading(
    store: LocalEventStore,
    shown: BranchPoint,
    request: Uuid,
    closed: CancellationToken,
    results: mpsc::UnboundedSender<BgResult>,
) {
    let send = move |progress| {
        let _ = results.send(BgResult::Tree { request, progress });
    };
    tokio::spawn(async move {
        let loading = load(&store, shown, &send);
        match closed.run_until_cancelled(loading).await {
            Some(Ok(())) => send(TreeProgress::Finished),
            Some(Err(error)) => send(TreeProgress::Failed(format!("{error:#}"))),
            None => {}
        }
    });
}

async fn load(
    store: &LocalEventStore,
    shown: BranchPoint,
    send: &impl Fn(TreeProgress),
) -> anyhow::Result<()> {
    let tree = conversation_tree(store, shown).await?;
    let order = shown_branch_first(&tree);
    send(TreeProgress::Parts(tree.clone()));
    let mut loaded = Vec::new();
    let mut sent_at = Instant::now();
    for index in order {
        if let Some(part) = tree.parts.get(index) {
            loaded.push((index, part_entries(store, part).await?));
        }
        if sent_at.elapsed() > ENTRIES_ARRIVE_EVERY {
            send(TreeProgress::Entries(std::mem::take(&mut loaded)));
            sent_at = Instant::now();
        }
    }
    send(TreeProgress::Entries(loaded));
    Ok(())
}

fn shown_branch_first(tree: &ConversationTree) -> Vec<usize> {
    let parent_of = |index: &usize| {
        let parent = tree.parts.get(*index)?.parent?;
        Some(parent.part)
    };
    let shown: Vec<usize> =
        std::iter::successors(tree.shown.map(|shown| shown.part), parent_of).collect();
    let others = (0..tree.parts.len())
        .rev()
        .filter(|index| !shown.contains(index));
    shown.iter().copied().chain(others).collect()
}

pub(crate) fn apply_tree_progress(state: &mut TuiState, request: Uuid, progress: TreeProgress) {
    let Some(Overlay::Tree(view)) = state.overlay.overlay.as_mut() else {
        return;
    };
    if view.request != request {
        return;
    }
    match progress {
        TreeProgress::Parts(tree) if tree.parts.is_empty() => {
            state.overlay.overlay = None;
            state.set_toast(t!(overlays::NO_TURNS), ToastKind::Info);
        }
        TreeProgress::Parts(tree) => view.show_parts(tree),
        TreeProgress::Entries(entries) => view.add_entries(entries),
        TreeProgress::Finished => view.is_loading = false,
        TreeProgress::Failed(error) => {
            view.is_loading = false;
            state
                .overlay
                .overlay
                .take_if(|overlay| matches!(overlay, Overlay::Tree(view) if view.nodes.is_empty()));
            state.set_toast(
                t!(overlays::TREE_UNAVAILABLE, error = error),
                ToastKind::Error,
            );
        }
    }
}
