use axum::http::StatusCode;
use futures_util::future::join_all;
use tokio_util::task::task_tracker::TaskTrackerToken;

use crate::strings::LOCAL_HOST_SHUTTING_DOWN;
use crate::{ApiError, HostState};

impl HostState {
    pub(crate) fn local_session_operation(&self) -> Result<TaskTrackerToken, ApiError> {
        let operation = self.session_operations.token();
        if self.session_operations.is_closed() {
            return Err(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                LOCAL_HOST_SHUTTING_DOWN,
            ));
        }
        Ok(operation)
    }

    pub async fn stop_local_sessions(&self) {
        self.session_operations.close();
        self.session_operations.wait().await;
        let sessions = std::mem::take(&mut *self.sessions.lock().await);
        join_all(
            sessions
                .into_values()
                .map(|session| async move { session.stop().await }),
        )
        .await;
    }
}
