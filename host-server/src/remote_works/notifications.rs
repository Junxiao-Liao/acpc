use acpc_protocol::events::Event;
use uuid::Uuid;

use crate::web_push::WebPushService;

pub(super) fn maybe_push_event(push: &WebPushService, owner: &str, _work_id: Uuid, event: &Event) {
    match event {
        Event::PermissionRequested { card } => {
            push.notify_owner(
                owner,
                "Approval needed in acpc".to_owned(),
                "Open acpc to review this request.".to_owned(),
                format!("acpc-decision-{}", card.decision_id),
            );
        }
        Event::ElicitationRequested { card } => {
            push.notify_owner(
                owner,
                "Input requested in acpc".to_owned(),
                "Open acpc to review this request.".to_owned(),
                format!("acpc-decision-{}", card.decision_id),
            );
        }
        _ => {}
    }
}
