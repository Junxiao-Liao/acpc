use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use super::strings::{PUSH_APPROVAL_TITLE, PUSH_INPUT_TITLE};
use crate::strings::PUSH_REVIEW_BODY;
use crate::web_push::WebPushService;

pub(super) fn maybe_push_event(push: &WebPushService, owner: &str, _work_id: Uuid, event: &Event) {
    match event {
        Event::PermissionRequested { card } => {
            push.notify_owner(
                owner,
                t!(PUSH_APPROVAL_TITLE).into_owned(),
                t!(PUSH_REVIEW_BODY).into_owned(),
                format!("acpc-decision-{}", card.decision_id),
            );
        }
        Event::ElicitationRequested { card } => {
            push.notify_owner(
                owner,
                t!(PUSH_INPUT_TITLE).into_owned(),
                t!(PUSH_REVIEW_BODY).into_owned(),
                format!("acpc-decision-{}", card.decision_id),
            );
        }
        _ => {}
    }
}
