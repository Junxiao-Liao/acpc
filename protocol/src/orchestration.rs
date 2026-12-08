use serde::Deserialize;

pub const DISPATCH_PREFIX: &str = "ACPC_DISPATCH ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeadOutput {
    Final,
    Dispatch(DispatchBatch),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchBatch {
    pub actions: Vec<DispatchAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum DispatchAction {
    Spawn { worker: String, task: String },
    Send { worker: String, task: String },
    Cancel { worker: String },
}

pub fn parse_directives(text: &str) -> anyhow::Result<LeadOutput> {
    let trimmed = text.trim();
    let Some(encoded) = trimmed.strip_prefix(DISPATCH_PREFIX) else {
        return Ok(LeadOutput::Final);
    };
    let batch: DispatchBatch = serde_json::from_str(encoded)
        .map_err(|_| anyhow::anyhow!("invalid orchestration directives"))?;
    validate_batch(&batch)?;
    Ok(LeadOutput::Dispatch(batch))
}

fn validate_batch(batch: &DispatchBatch) -> anyhow::Result<()> {
    use anyhow::ensure;
    ensure!(
        !batch.actions.is_empty() && batch.actions.len() <= 4,
        "invalid orchestration directives"
    );
    let mut workers = std::collections::HashSet::new();
    for action in &batch.actions {
        let (worker, task) = match action {
            DispatchAction::Spawn { worker, task } | DispatchAction::Send { worker, task } => {
                (worker, Some(task))
            }
            DispatchAction::Cancel { worker } => (worker, None),
        };
        ensure!(valid_worker(worker), "invalid orchestration directives");
        ensure!(
            workers.insert(worker.as_str()),
            "invalid orchestration directives"
        );
        if let Some(task) = task {
            ensure!(
                !task.trim().is_empty() && task.len() <= 4096,
                "invalid orchestration directives"
            );
        }
    }
    Ok(())
}

fn valid_worker(worker: &str) -> bool {
    !worker.is_empty()
        && worker.len() <= 32
        && worker
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
