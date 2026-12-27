mod people;
mod strings;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get};

use self::strings::ADMIN_ONLY;
use crate::ApiError;
use crate::hosted_auth::{HostedAuth, authenticated_email};

pub(crate) fn router(auth: &HostedAuth) -> Router<HostedAuth> {
    harness_routes(Router::new())
        .route("/api/admin/people", get(people::list).post(people::add))
        .route("/api/admin/people/{email}", delete(people::remove))
        .route_layer(middleware::from_fn_with_state(auth.clone(), admin_only))
}

async fn admin_only(
    State(auth): State<HostedAuth>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let email = authenticated_email(&auth, request.headers()).await?;
    if !auth.people.is_admin(&email) {
        return Err(ApiError(StatusCode::FORBIDDEN, ADMIN_ONLY));
    }
    Ok(next.run(request).await)
}

#[cfg(target_os = "linux")]
fn harness_routes(router: Router<HostedAuth>) -> Router<HostedAuth> {
    use crate::harnesses::{self, Scope};
    router.nest("/api/admin/harnesses", harnesses::router(Scope::Everybody))
}

#[cfg(not(target_os = "linux"))]
fn harness_routes(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
}
