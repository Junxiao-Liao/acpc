use std::pin::Pin;

use acpc_protocol::negotiation::Version;
use serde_json::Value;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::approvals::elicitation_form::ValidatedForm;

pub(crate) struct RoutedPermissionReview {
    pub rpc_id: Value,
    pub scope: Uuid,
    pub actor: String,
    pub title: String,
    pub detail: String,
    pub allow_once: Option<String>,
    pub reject_once: Option<String>,
    pub params: Value,
    pub version: Version,
}

pub(crate) struct RoutedFormReview {
    pub rpc_id: Value,
    pub scope: Uuid,
    pub actor: String,
    pub title: String,
    pub detail: String,
    pub schema: ValidatedForm,
    pub params: Value,
    pub native_id: String,
}

pub(crate) type ReviewOpenFuture<'a> = Pin<
    Box<dyn std::future::Future<Output = Result<oneshot::Receiver<Value>, String>> + Send + 'a>,
>;
pub(crate) type ReviewCancelFuture<'a> =
    Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>>;

pub(crate) trait DecisionReviewRouter: Send + Sync {
    fn open_permission_review<'a>(&'a self, review: RoutedPermissionReview)
    -> ReviewOpenFuture<'a>;
    fn open_form_review<'a>(&'a self, review: RoutedFormReview) -> ReviewOpenFuture<'a>;
    fn cancel_rpc_review<'a>(&'a self, rpc_id: &'a Value) -> ReviewCancelFuture<'a>;
}
