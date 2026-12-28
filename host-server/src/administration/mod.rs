mod log;
mod people;
mod server;
mod strings;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, put};

use self::strings::ADMIN_ONLY;
use crate::ApiError;
use crate::hosted_auth::{HostedAuth, authenticated_name};

pub(crate) fn router(auth: &HostedAuth) -> Router<HostedAuth> {
    linux_routes(Router::new())
        .route("/api/admin/people", get(people::list).post(people::add))
        .route("/api/admin/people/{name}", delete(people::remove))
        .route(
            "/api/admin/people/{name}/password",
            put(people::set_password),
        )
        .route("/api/admin/log", get(log::show))
        .route_layer(middleware::from_fn_with_state(auth.clone(), admin_only))
}

async fn admin_only(
    State(auth): State<HostedAuth>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let name = authenticated_name(&auth, request.headers()).await?;
    if !auth.people.is_admin(&name) {
        return Err(ApiError(StatusCode::FORBIDDEN, ADMIN_ONLY));
    }
    Ok(next.run(request).await)
}

fn linux_routes(router: Router<HostedAuth>) -> Router<HostedAuth> {
    use crate::harnesses::{self, Scope};
    router
        .nest("/api/admin/harnesses", harnesses::router(Scope::Everybody))
        .route("/api/admin/server", get(server::show))
        .route("/api/admin/server/limits", put(server::change_limits))
}
