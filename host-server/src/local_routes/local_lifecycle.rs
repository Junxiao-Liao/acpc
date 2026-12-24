use axum::http::StatusCode;
use futures_util::future::join_all;
use tokio::sync::RwLockReadGuard;

use crate::strings::LOCAL_HOST_SHUTTING_DOWN;
use crate::{ApiError, HostState};

impl HostState {
    pub(crate) async fn local_session_operation(
        &self,
    ) -> Result<RwLockReadGuard<'_, bool>, ApiError> {
        let guard = self.local_lifecycle.read().await;
        if *guard {
            return Err(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                LOCAL_HOST_SHUTTING_DOWN,
            ));
        }
        Ok(guard)
    }

    pub async fn stop_local_sessions(&self) {
        *self.local_lifecycle.write().await = true;
        let sessions = std::mem::take(&mut *self.sessions.lock().await);
        join_all(
            sessions
                .into_values()
                .map(|session| async move { session.stop().await }),
        )
        .await;
    }
}
