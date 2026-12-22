use std::future::Future;

use axum::http::StatusCode;

use crate::ApiError;
use crate::strings::REQUEST_PROCESSING_FAILED;

pub(crate) async fn commit<T: Send + 'static, E: From<ApiError> + Send + 'static>(
    operation: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Result<T, E> {
    tokio::spawn(operation).await.map_err(|_| {
        E::from(ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            REQUEST_PROCESSING_FAILED,
        ))
    })?
}
