use acpc_core::approvals::DecisionBroker;
use acpc_core::approvals::posture::HeadlessPosture;
use acpc_core::orchestration::DIRECTORY_ELSEWHERE;
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approval_mode::ApprovalPolicy;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::store::unavailable;

pub(super) async fn notes_in_memory(chat: Uuid) -> Result<LocalEventStore, ApiError> {
    let failed = |_| unavailable();
    let store = LocalEventStore::open_ephemeral().await.map_err(failed)?;
    store
        .create(chat, DIRECTORY_ELSEWHERE)
        .await
        .map_err(failed)?;
    Ok(store)
}

pub(super) async fn allows_everything(store: LocalEventStore, chat: Uuid) -> DecisionBroker {
    let broker = DecisionBroker::new(store, chat).with_posture(HeadlessPosture {
        allow_all: true,
        ..HeadlessPosture::default()
    });
    broker.set_policy(ApprovalPolicy::Bypass).await;
    broker
}

pub(super) async fn let_run_without_asking(session: &mut Session) {
    let freest = ApprovalPolicy::Bypass.as_str();
    drop(session.set_mode_or_manual_fallback(freest).await);
}
