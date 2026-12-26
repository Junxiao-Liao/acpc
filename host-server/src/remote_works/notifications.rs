#[cfg(target_os = "linux")]
use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use super::history::{OpenDecision, OpenRequest};
use super::strings::{PUSH_APPROVAL_TITLE, PUSH_INPUT_TITLE};
use crate::strings::PUSH_REVIEW_BODY;
use crate::web_push::WebPushService;

#[cfg(target_os = "linux")]
pub(super) fn push_request(push: &WebPushService, owner: &str, event: &Event) {
    match event {
        Event::PermissionRequested { card } => {
            push_with_title(push, owner, card.decision_id, PUSH_APPROVAL_TITLE);
        }
        Event::ElicitationRequested { card } => {
            push_with_title(push, owner, card.decision_id, PUSH_INPUT_TITLE);
        }
        _ => {}
    }
}

pub(super) fn push_decision(push: &WebPushService, owner: &str, decision: &OpenDecision) {
    let title = match decision.request {
        OpenRequest::Permission { .. } => PUSH_APPROVAL_TITLE,
        OpenRequest::Form => PUSH_INPUT_TITLE,
    };
    push_with_title(push, owner, decision.id, title);
}

fn push_with_title(push: &WebPushService, owner: &str, decision_id: Uuid, title: &'static str) {
    push.notify_owner(
        owner,
        t!(title).into_owned(),
        t!(PUSH_REVIEW_BODY).into_owned(),
        decision_id,
    );
}
