use acpc_core::diagnostics::{Operation, Timed, Timing};
use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;

pub(crate) async fn time_request(request: Request, next: Next) -> Response {
    let timing = Timing::start(Operation::HttpRequest);
    let method = request.method().clone();
    let route = request.extensions().get::<MatchedPath>().cloned();
    let response = next.run(request).await;
    let endpoint = route.map(|route| format!("{method} {}", route.as_str()));
    timing.end(Timed {
        failed: response.status().is_server_error(),
        subject: endpoint.as_deref(),
        session_id: None,
    });
    response
}
