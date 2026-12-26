use acpc_core::Session;
use acpc_core::diagnostics::{LogFields, log_error};
use rust_i18n::t;
use serde_json::json;
use tokio::sync::Mutex;

use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::HOSTED_EFFORTS_NOT_READ;
use crate::hosted_runtime::HostedRuntime;

const NO_OPTIONS: &str = "[]";

static LEARNING: Mutex<()> = Mutex::const_new(());

pub(crate) struct ModelToLearn {
    pub owner: String,
    pub harness: String,
    pub model: String,
}

fn options_of(session: &Session) -> Option<(String, Option<String>)> {
    let option = session.controls().thought_level_option()?;
    let choices = option
        .select_options()
        .filter(|options| !options.is_empty())?
        .iter()
        .map(|choice| json!({"value": choice.value, "name": choice.name}))
        .collect::<Vec<_>>();
    let current = option.current_value_str().map(str::to_owned);
    Some((serde_json::to_string(&choices).ok()?, current))
}

pub(crate) async fn capture_effort_options(
    session: &Session,
    catalog: &CloudCatalog,
    harness: &str,
    model: &str,
) {
    if let Some((options, current)) = options_of(session) {
        let _ = catalog
            .save_effort_options(harness, model, &options, current.as_deref())
            .await;
    }
}

pub(crate) fn learn_in_background(
    runtime: HostedRuntime,
    catalog: CloudCatalog,
    model: ModelToLearn,
) {
    drop(tokio::spawn(async move {
        if let Err(error) = Box::pin(learn(&runtime, &catalog, &model)).await {
            let reason = format!("{error:#}");
            log_error(
                "host",
                &t!(HOSTED_EFFORTS_NOT_READ),
                &reason,
                &LogFields::new(),
            );
        }
    }));
}

async fn learn(
    runtime: &HostedRuntime,
    catalog: &CloudCatalog,
    ModelToLearn {
        owner,
        harness,
        model,
    }: &ModelToLearn,
) -> anyhow::Result<()> {
    let _one_at_a_time = LEARNING.lock().await;
    if matches!(catalog.effort_options(harness, model).await, Ok(Some(_))) {
        return Ok(());
    }
    let (_, target) = runtime.target(Some(harness))?;
    let session = runtime.start_target(target, model, None, false).await?;
    let (options, current) = options_of(&session).unwrap_or_else(|| (NO_OPTIONS.to_owned(), None));
    session.shutdown().await;
    if catalog
        .save_effort_options(harness, model, &options, current.as_deref())
        .await
        .is_ok()
    {
        catalog.notify_owner(owner);
    }
    Ok(())
}
