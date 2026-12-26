use tokio::sync::oneshot;

use super::waiting_changes::HarnessChange;

pub(super) struct SwitchRequest {
    pub change: HarnessChange,
    pub reply: oneshot::Sender<anyhow::Result<()>>,
}

pub(super) enum ModelConfigRequestKind {
    SelectModel(String),
    SetThoughtLevel(String),
    SetMode(String),
}

pub(super) struct ModelConfigRequest {
    pub kind: ModelConfigRequestKind,
    pub reply: oneshot::Sender<anyhow::Result<()>>,
}
