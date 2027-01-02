use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::fake_acp_runtime::{
    Frame, Shared, StepContext, expand_value_with_vars, expand_with_vars, extract_embedded_json,
    json_pointer,
};
use crate::fake_acp_spec::{ExtractPromptStep, Scenario, Step};
use crate::fake_acp_steps_mcp::{allow_reviews, run_mcp_call, run_mcp_http_probe, run_mcp_request};
use crate::fake_acp_steps_requests::{run_elicit, run_permission};
use crate::fake_acp_steps_updates::{
    send_chunks, send_notice, send_snapshot, send_state, send_text, send_usage,
};
use crate::fake_acp_steps_worker::run_worker_command;
use crate::fake_acp_subagent_update::{extract_subagent_update, with_early_outcomes};
use crate::sqlite::{OutsideAccess, OutsideReader};
use crate::waiting::LONGER_THAN_A_TEST_WAITS;

pub(crate) async fn run_step(
    shared: &Arc<Shared>,
    step: &Step,
    context: &StepContext,
    cancel_baseline: u64,
) {
    match step {
        Step::State { state, stop_reason } => {
            send_state(shared, context, state, stop_reason.as_deref());
        }
        Step::Text { text } => send_text(shared, context, text),
        Step::Chunks { pieces, message_id } => {
            send_chunks(shared, context, pieces, message_id.as_deref());
        }
        Step::Snapshot {
            message_id,
            content,
        } => send_snapshot(shared, context, message_id, content),
        Step::Usage { used, size, cost } => {
            send_usage(shared, context, *used, *size, cost.as_ref());
        }
        Step::Update { update } => shared.notify(&context.session_id, update),
        Step::Notice {
            severity,
            title,
            description,
        } => send_notice(shared, context, severity, title, description.as_deref()),
        Step::Permission(spec) => run_permission(shared, spec, context).await,
        Step::Elicit(spec) => run_elicit(shared, spec, context).await,
        Step::McpCall(spec) => run_mcp_call(shared, spec, context).await,
        Step::AllowReviews => allow_reviews(shared, context).await,
        Step::McpRequest(spec) => run_mcp_request(shared, spec, context).await,
        Step::McpHttpProbe(spec) => run_mcp_http_probe(shared, spec).await,
        Step::WorkerCommand(spec) => run_worker_command(shared, spec, context).await,
        Step::ExtractPrompt(spec) => run_extract_prompt(shared, spec, context),
        Step::ExpectPromptContains { text } => expect_prompt_contains(shared, context, text),
        Step::WriteFile { path, content } => write_file(shared, context, path, content),
        Step::ExitIfFileMissing { path, code } => {
            exit_if_file_missing(shared, context, path, *code).await;
        }
        Step::WaitFile { path, timeout_ms } => {
            wait_for_file(shared, context, path, timeout_ms.unwrap_or(15_000)).await;
        }
        Step::WaitUntilStored {
            database,
            number_query,
        } => wait_until_stored(shared, database, number_query).await,
        Step::TextUntilFile { text, path } => {
            send_text_until_file(shared, context, text, path).await;
        }
        Step::WaitCancel => wait_for_cancel(shared, cancel_baseline).await,
        Step::WaitSteer { count } => wait_for_steer(shared, count.unwrap_or(1) as u64).await,
        Step::Stderr { text } => write_stderr_line(&expand_with_vars(shared, text, context)),
        Step::Delay { ms } => tokio::time::sleep(Duration::from_millis(*ms)).await,
        Step::Record { kind, data } => {
            shared.record(kind, &expand_value_with_vars(shared, data, context));
        }
        Step::StdoutLine { text } => {
            shared.write(Frame::RawLine(expand_with_vars(shared, text, context)));
        }
        Step::LargeUpdate { megabytes } => shared.notify(
            &context.session_id,
            &serde_json::json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "x".repeat(megabytes * 1024 * 1024)},
            }),
        ),
        Step::Exit { code } => shared.request_exit(*code),
        Step::CloseStdout => crate::fake_acp_runtime::close_stdout_now(),
        Step::GoOnWhenEveryAgentReported
        | Step::Finish { .. }
        | Step::Refuse(_)
        | Step::RefuseIfFileMissing { .. } => {}
    }
}

fn expect_prompt_contains(shared: &Shared, context: &StepContext, text: &str) {
    let expected = expand_with_vars(shared, text, context);
    if !context.prompt_text.contains(&expected) {
        shared.violation(format!(
            "prompt missing expected fragment {expected:?}: {:?}",
            context.prompt_text
        ));
    }
}

fn write_file(shared: &Shared, context: &StepContext, path: &str, content: &str) {
    let _ = std::fs::write(
        expand_with_vars(shared, path, context),
        expand_with_vars(shared, content, context),
    );
}

async fn exit_if_file_missing(shared: &Shared, context: &StepContext, path: &str, code: i32) {
    let path = expand_with_vars(shared, path, context);
    if !std::path::Path::new(&path).exists() {
        shared.request_exit(code);
        std::future::pending::<()>().await;
    }
}

async fn wait_for_file(shared: &Shared, context: &StepContext, path: &str, timeout_ms: u64) {
    let path = expand_with_vars(shared, path, context);
    let longest = Duration::from_millis(timeout_ms).max(LONGER_THAN_A_TEST_WAITS);
    let start = std::time::Instant::now();
    while !std::path::Path::new(&path).exists() {
        if start.elapsed() > longest {
            shared.violation(format!("wait file never appeared: {path}"));
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

async fn wait_until_stored(shared: &Shared, database: &str, number_query: &str) {
    let start = std::time::Instant::now();
    loop {
        let stored = stored_number(Path::new(database), number_query);
        if stored.as_ref().is_ok_and(|number| *number > 0) {
            return;
        }
        if start.elapsed() > LONGER_THAN_A_TEST_WAITS {
            shared.violation(format!("never stored: {number_query}: {stored:?}"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn stored_number(database: &Path, number_query: &str) -> anyhow::Result<i64> {
    OutsideReader::open(database, OutsideAccess::ReadOnly)?.number(number_query)
}

async fn send_text_until_file(shared: &Shared, context: &StepContext, text: &str, path: &str) {
    let path = expand_with_vars(shared, path, context);
    let start = std::time::Instant::now();
    while !std::path::Path::new(&path).exists() {
        if start.elapsed() > LONGER_THAN_A_TEST_WAITS {
            shared.violation(format!(
                "the file that ends the text never appeared: {path}"
            ));
            break;
        }
        send_text(shared, context, text);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_for_cancel(shared: &Shared, cancel_baseline: u64) {
    let mut receiver = shared.cancel_watch.subscribe();
    if *receiver.borrow() == cancel_baseline {
        let _ = tokio::time::timeout(LONGER_THAN_A_TEST_WAITS, receiver.changed()).await;
    }
}

async fn wait_for_steer(shared: &Shared, target: u64) {
    let mut receiver = shared.steer_watch.subscribe();
    let wait = async {
        while *receiver.borrow() < target {
            if receiver.changed().await.is_err() {
                return;
            }
        }
    };
    if tokio::time::timeout(LONGER_THAN_A_TEST_WAITS, wait)
        .await
        .is_err()
    {
        shared.violation(format!("session/steer count {target} was not reached"));
    }
}

#[expect(
    clippy::print_stderr,
    reason = "the scenario step simulates harness output on stderr"
)]
pub(crate) fn write_stderr_line(text: &str) {
    eprintln!("{text}");
}

pub(crate) fn store_var(shared: &Shared, name: &str, value: Value) {
    shared
        .vars
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(name.to_owned(), value);
}

pub(crate) fn extract_vars(
    shared: &Shared,
    source: &Value,
    extractions: &[crate::fake_acp_spec::VarExtraction],
    label: &str,
) {
    for extraction in extractions {
        let Some(value) = json_pointer(source, &extraction.pointer) else {
            shared.violation(format!(
                "mcp extraction {} missing for {label}",
                extraction.pointer
            ));
            continue;
        };
        store_var(shared, &extraction.save_as, value.clone());
    }
}

fn run_extract_prompt(shared: &Arc<Shared>, spec: &ExtractPromptStep, context: &StepContext) {
    let Some(payload) = extract_subagent_update(&context.prompt_text)
        .map(|update| with_early_outcomes(shared, update))
        .or_else(|| extract_embedded_json(&context.prompt_text))
    else {
        shared.violation("prompt did not contain an embedded JSON payload");
        return;
    };
    let Some(value) = json_pointer(&payload, &spec.pointer) else {
        shared.violation(format!(
            "prompt extraction {} missing in {payload}",
            spec.pointer
        ));
        return;
    };
    store_var(shared, &spec.save_as, value.clone());
}

impl Scenario {
    pub fn opens_once_file_exists(mut self, gate: &std::path::Path) -> Self {
        self.startup.push(Step::WaitFile {
            path: gate.display().to_string(),
            timeout_ms: None,
        });
        self
    }
}
