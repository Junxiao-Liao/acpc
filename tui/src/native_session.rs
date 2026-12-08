use acpc_core::{NativeConnection, Session};
use acpc_protocol::native_sessions::NativeSession;
use serde_json::Value;

pub async fn select_session(
    mut connection: NativeConnection,
    cwd: &str,
    import: Option<&str>,
) -> anyhow::Result<(Session, Vec<Value>)> {
    let Some(native_id) = import else {
        return connection
            .new_session(cwd)
            .await
            .map(|session| (session, Vec::new()));
    };
    if native_id.is_empty() {
        connection.shutdown().await;
        anyhow::bail!("native session id must not be empty");
    }
    let sessions = match connection.list_sessions(cwd).await {
        Ok(sessions) => sessions,
        Err(error) => {
            connection.shutdown().await;
            return Err(error);
        }
    };
    if !sessions
        .iter()
        .any(|session| session.session_id == native_id)
    {
        connection.shutdown().await;
        anyhow::bail!("native session is not listed for this workspace");
    }
    connection.import_session(cwd, native_id).await
}

pub fn write_native_list(sessions: &[NativeSession]) -> anyhow::Result<()> {
    for session in sessions {
        println!("{}", serde_json::to_string(session)?);
    }
    Ok(())
}
