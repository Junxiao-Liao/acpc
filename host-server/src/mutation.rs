use std::future::Future;

use axum::http::StatusCode;

use crate::ApiError;

pub(crate) async fn commit<T: Send + 'static>(
    operation: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::spawn(operation).await.map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "request processing failed",
        )
    })?
}
