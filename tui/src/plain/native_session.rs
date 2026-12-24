use acpc_core::orchestration::SessionDelegation;
use acpc_core::{NativeConnection, Session};
use acpc_protocol::native_sessions::NativeSession;

pub(crate) async fn select_session(
    connection: NativeConnection,
    cwd: &str,
    delegation: Option<SessionDelegation>,
) -> anyhow::Result<Session> {
    match delegation {
        Some(delegation) => {
            connection
                .new_session_with_delegation(cwd, delegation)
                .await
        }
        None => connection.new_session(cwd).await,
    }
}

pub(crate) fn write_native_list(sessions: &[NativeSession]) -> anyhow::Result<()> {
    for session in sessions {
        println!("{}", serde_json::to_string(session)?);
    }
    Ok(())
}
