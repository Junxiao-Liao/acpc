use acpc_core::Session;
use acpc_core::diagnostics::{LogFields, log_failure};
use rust_i18n::t;
use serde_json::json;
use tokio::sync::mpsc;

use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::HOSTED_EFFORTS_NOT_READ;
use crate::hosted_runtime::{AgentStart, HostedRuntime};

const NO_OPTIONS: &str = "[]";

const WAITING_MODELS: usize = 256;

pub(crate) struct ModelToLearn {
    pub runtime: HostedRuntime,
    pub catalog: CloudCatalog,
    pub owner: String,
    pub harness: String,
    pub model: String,
}

#[derive(Clone)]
pub(crate) struct EffortLearner {
    waiting: mpsc::Sender<ModelToLearn>,
}

impl EffortLearner {
    pub(crate) fn start() -> Self {
        let (waiting, received) = mpsc::channel(WAITING_MODELS);
        tokio::spawn(learn_one_at_a_time(received));
        Self { waiting }
    }

    pub(crate) fn learn_in_background(&self, model: ModelToLearn) {
        drop(self.waiting.try_send(model));
    }
}

async fn learn_one_at_a_time(mut received: mpsc::Receiver<ModelToLearn>) {
    while let Some(model) = received.recv().await {
        if let Err(error) = Box::pin(learn(&model)).await {
            log_failure(
                "host",
                &t!(HOSTED_EFFORTS_NOT_READ),
                &t!(HOSTED_EFFORTS_NOT_READ),
                &error,
                LogFields::new(),
            );
        }
    }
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

async fn learn(
    ModelToLearn {
        runtime,
        catalog,
        owner,
        harness,
        model,
    }: &ModelToLearn,
) -> anyhow::Result<()> {
    if matches!(catalog.effort_options(harness, model).await, Ok(Some(_))) {
        return Ok(());
    }
    let offers = runtime.offers_for(owner);
    let Some(target) = offers.targets.get(harness) else {
        return Ok(());
    };
    let _place = runtime.places().take(owner, target.memory_mb, |_| {}).await;
    let session = runtime.start(AgentStart::with_model(target, model)).await?;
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
