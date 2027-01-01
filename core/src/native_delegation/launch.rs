use std::path::Path;

use acpc_protocol::negotiation;
use rust_i18n::t;
use serde_json::Value;

use super::switches::executable_name;
use super::{LaunchPlace, PreparedLaunch, prepare_launch};
use crate::diagnostics::{LogFields, Operation, Timed, Timing, log_error};
use crate::failure::harness_was_lost;
use crate::peer::Peer;
use crate::registry::Harness;
use crate::strings::native_delegation::SWITCH_REFUSED;
use crate::transport::{WireTransport, connect_stdio};

pub(crate) async fn start_harness(
    harness: &Harness,
    local_cwd: &Path,
    forms: bool,
) -> anyhow::Result<(Peer, Value)> {
    let timing = Timing::start(Operation::HarnessStart);
    let started = connect_harness(harness, local_cwd, forms).await;
    timing.end(Timed {
        subject: Some(&executable_name(&harness.command)),
        ..Timed::ended(&started)
    });
    started
}

async fn connect_harness(
    harness: &Harness,
    local_cwd: &Path,
    forms: bool,
) -> anyhow::Result<(Peer, Value)> {
    let prepared = prepare_launch(
        &harness.command,
        &harness.args,
        &harness.env,
        LaunchPlace::ThisMachine,
    );
    let changed_arguments = prepared.changed_arguments;
    let started = initialize(connect_stdio(&harness.command, prepared, local_cwd)?, forms).await;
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
            )
            .await
        }
        started => started,
    }
}

pub(crate) async fn initialize(
    transport: WireTransport,
    forms: bool,
) -> anyhow::Result<(Peer, Value)> {
    let mut peer = Peer::new(transport);
    match peer
        .call("initialize", negotiation::initialize(forms))
        .await
    {
        Ok(response) => Ok((peer, response)),
        Err(error) => {
            peer.shutdown().await;
            Err(error)
        }
    }
}
