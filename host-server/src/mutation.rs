use std::future::Future;

use axum::http::StatusCode;

use crate::ApiError;

pub(crate) async fn commit<T: Send + 'static, E: From<ApiError> + Send + 'static>(
    operation: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Result<T, E> {
    tokio::spawn(operation).await.map_err(|_| {
        E::from(ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "request processing failed",
        ))
    })?
}
