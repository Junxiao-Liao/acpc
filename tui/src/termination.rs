#[cfg(unix)]
pub(crate) async fn termination_requested() {
    use tokio::signal::unix::{SignalKind, signal};

    let arrival = async |kind: SignalKind| match signal(kind) {
        Ok(mut arrivals) => {
            arrivals.recv().await;
        }
        Err(_) => std::future::pending().await,
    };
    tokio::select! {
        () = arrival(SignalKind::terminate()) => {}
        () = arrival(SignalKind::hangup()) => {}
    }
}

#[cfg(windows)]
pub(crate) async fn termination_requested() {
    use tokio::signal::windows::{ctrl_close, ctrl_shutdown};

    let (Ok(mut closed_window), Ok(mut shutdown)) = (ctrl_close(), ctrl_shutdown()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = closed_window.recv() => {}
        _ = shutdown.recv() => {}
    }
}
