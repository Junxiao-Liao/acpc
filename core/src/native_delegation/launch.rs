use std::path::Path;
use std::time::Duration;

use acpc_protocol::negotiation;
use rust_i18n::t;
use serde_json::Value;
use tokio::time::timeout;

use super::{LaunchPlace, PreparedLaunch, prepare_launch};
use crate::diagnostics::{LogFields, log_error};
use crate::driver_error::DriverError;
use crate::peer::Peer;
use crate::registry::Harness;
use crate::session_recovery::harness_was_lost;
use crate::strings::harness_probe::INITIALIZE_TIMED_OUT;
use crate::strings::native_delegation::SWITCH_REFUSED;
use crate::transport::{WireTransport, connect_stdio};

pub(crate) async fn start_harness(
    harness: &Harness,
    local_cwd: &Path,
    forms: bool,
    limit: Duration,
) -> anyhow::Result<(Peer, Value)> {
    let prepared = prepare_launch(
        &harness.command,
        &harness.args,
        &harness.env,
        LaunchPlace::ThisMachine,
    );
    let changed_arguments = prepared.changed_arguments;
    let started = initialize(
        connect_stdio(&harness.command, prepared, local_cwd)?,
        forms,
        limit,
    )
    .await;
    match started {
        Err(error) if changed_arguments && harness_was_lost(&error) => {
            log_error(
                "native_delegation",
                "switch_refused",
                t!(
                    SWITCH_REFUSED,
                    command = harness.command,
                    error = format!("{error:#}")
                ),
                &LogFields::new(),
            );
            let configured = PreparedLaunch::as_configured(&harness.args, &harness.env);
            initialize(
                connect_stdio(&harness.command, configured, local_cwd)?,
                forms,
                limit,
            )
            .await
        }
        started => started,
    }
}

pub(crate) async fn initialize(
    transport: WireTransport,
    forms: bool,
    limit: Duration,
) -> anyhow::Result<(Peer, Value)> {
    let mut peer = Peer::new(transport);
    let answer = timeout(
        limit,
        peer.call("initialize", negotiation::initialize(forms)),
    )
    .await
    .unwrap_or_else(|_| {
        let message = t!(INITIALIZE_TIMED_OUT, seconds = limit.as_secs());
        Err(peer.enrich(DriverError::turn_timeout(message)))
    });
    match answer {
        Ok(response) => Ok((peer, response)),
        Err(error) => {
            peer.shutdown().await;
            Err(error)
        }
    }
}
