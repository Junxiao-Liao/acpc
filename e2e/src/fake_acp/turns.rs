use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use crate::fake_acp_controls::session_result_fields;
use crate::fake_acp_runtime::{Shared, StepContext, extract_task};
use crate::fake_acp_spec::{FakeVersion, PromptScript, RpcErrorSpec, Step, finish};
use crate::fake_acp_subagent_update::{forget_early_outcomes, keep_early_outcomes};

pub(crate) fn handle_steer(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let count = shared.steer_count.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(path) = shared.scenario.steer.count_file.as_deref() {
        let _ = std::fs::write(path, count.to_string());
    }
    if shared.scenario.steer.validate_session_params {
        let active = shared
            .active_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(active) = active
            && params.get("sessionId").and_then(Value::as_str) != Some(active.as_str())
        {
            shared.violation("session/steer session id mismatch");
        }
    }
    let text = prompt_text(params);
    if let Some(path) = shared.scenario.steer.texts_file.as_deref()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{text}");
    }
    let _ = shared.steer_watch.send_replace(count as u64);
    let Some(id) = id else {
        return;
    };
    let accepted = shared.scenario.steer.accept;
    let response = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {"accepted": accepted, "mode": if accepted { "steered" } else { "idle" }},
    });
    let delay = std::time::Duration::from_millis(shared.scenario.steer.response_delay_ms);
    if delay.is_zero() {
        shared.send(response);
        return;
    }
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        shared.send(response);
    });
}

pub(crate) fn handle_cancel(shared: &Arc<Shared>, id: Option<&Value>, params: &Value) {
    if shared.scenario.cancel.validate_notification && id.is_some() {
        shared.violation("session/cancel was a request rather than a notification");
    }
    let count = shared.cancel_count.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(path) = shared.scenario.cancel.count_file.as_deref() {
        let _ = std::fs::write(path, count.to_string());
    }
    if shared.scenario.cancel.expect_prompt_count > 0 {
        let prompts = shared.prompt_count.load(Ordering::SeqCst);
        if prompts != shared.scenario.cancel.expect_prompt_count {
            shared.violation("session/cancel arrived outside the first turn");
        }
    }
    if shared.scenario.cancel.validate_session_params {
        let active = shared
            .active_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(active) = active {
            let expected = json!({"sessionId": active});
            if *params != expected {
                shared.violation(format!("session/cancel params mismatch: {params}"));
            }
        }
    }
    let _ = shared.cancel_watch.send_replace(count as u64);
}

pub(crate) enum AttachOutcome {
    Respond(Option<Value>),
    Prompt {
        request_id: Option<Value>,
        version: FakeVersion,
    },
}

fn prompt_text(params: &Value) -> String {
    params
        .get("prompt")
        .and_then(Value::as_array)
        .map_or_default(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
}

fn count_prompt(shared: &Shared) -> usize {
    if shared.scenario.validate_turn_serial && shared.in_flight.fetch_add(1, Ordering::SeqCst) > 0 {
        shared.violation("subsequent prompt arrived before the prior turn finished");
    }
    let count = shared.prompt_count.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(path) = shared.scenario.prompt_count_file.as_deref() {
        let _ = std::fs::write(path, count.to_string());
    }
    if shared.scenario.prompt_at_most_once && count > 1 {
        shared.violation("prompt was sent more than once");
    }
    count
}

fn validate_prompt_shape(shared: &Shared, params: &Value) {
    let shape_valid = params
        .get("prompt")
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts.iter().all(|part| {
                part.get("type").and_then(Value::as_str) == Some("text")
                    && part.get("text").is_some_and(Value::is_string)
            })
        });
    if !shape_valid {
        shared.violation("prompt shape mismatch");
    }
}

fn prompt_script(shared: &Shared, count: usize, text: &str) -> Option<PromptScript> {
    let task = shared.task.get_or_init(|| extract_task(text));
    let scripts = shared
        .scenario
        .prompts_by_task
        .get(task)
        .unwrap_or(&shared.scenario.prompts);
    scripts
        .get(count - 1 - shared.early_updates.load(Ordering::SeqCst))
        .or_else(|| {
            shared
                .scenario
                .repeat_last_prompt
                .then(|| scripts.last())
                .flatten()
        })
        .cloned()
}

fn validate_prompt_target(shared: &Shared, script: &PromptScript, text: &str, session: &str) {
    if let Some(expected) = script.expect_text.as_deref()
        && text != expected
    {
        shared.violation(format!("prompt text mismatch: {text:?} != {expected:?}"));
    }
    if let Some(active) = shared
        .active_session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        && !session.is_empty()
        && session != active
    {
        shared.violation("wrong session id");
    }
}

fn reject_prompt(shared: &Shared, id: Option<Value>, error: &RpcErrorSpec) {
    if shared.scenario.validate_turn_serial {
        shared.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
    if let Some(id) = id {
        let mut frame = json!({"code": error.code, "message": error.message});
        if let Some(data) = &error.data {
            frame["data"] = data.clone();
        }
        shared.send(json!({"jsonrpc": "2.0", "id": id, "error": frame}));
    }
}

fn acknowledge_prompt(shared: &Shared, id: Option<&Value>, session: &str) {
    shared.notify(
        session,
        &json!({"sessionUpdate": "state_update", "state": "running"}),
    );
    if let Some(id) = id {
        shared.send(json!({"jsonrpc": "2.0", "id": id, "result": {}}));
    }
}

pub(crate) fn handle_prompt(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let count = count_prompt(shared);
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let prompt_text = prompt_text(params);
    if shared.scenario.record_prompts {
        shared.record(
            "prompt",
            &json!({"count": count, "text": prompt_text, "session_id": session, "pid": std::process::id()}),
        );
    }
    if shared.scenario.validate_prompt_shape {
        validate_prompt_shape(shared, params);
    }
    let script = prompt_script(shared, count, &prompt_text).unwrap_or_else(|| {
        shared.violation(format!("unexpected prompt {count}"));
        PromptScript {
            steps: vec![finish()],
            ..PromptScript::default()
        }
    });
    validate_prompt_target(shared, &script, &prompt_text, &session);
    if let Some(error) = &shared.scenario.prompt_error {
        reject_prompt(shared, id, error);
        return;
    }
    let cancel_baseline = *shared.cancel_watch.borrow();
    let version = shared.scenario.version;
    if script.ack.unwrap_or(version == FakeVersion::V2) && version == FakeVersion::V2 {
        acknowledge_prompt(shared, id.as_ref(), &session);
    }
    let context = StepContext {
        task: extract_task(&prompt_text),
        prompt_text,
        session_id: session,
        cwd: std::env::current_dir().map_or_default(|path| path.display().to_string()),
        model: crate::fake_acp_runtime::current_model(shared),
    };
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        run_steps(
            Arc::clone(&shared),
            script.steps,
            context,
            AttachOutcome::Prompt {
                request_id: id,
                version,
            },
            cancel_baseline,
        )
        .await;
    });
}

pub(crate) async fn run_steps(
    shared: Arc<Shared>,
    steps: Vec<Step>,
    context: StepContext,
    outcome: AttachOutcome,
    cancel_baseline: u64,
) {
    let reads_early_outcomes = steps
        .iter()
        .any(|step| matches!(step, Step::GoOnWhenEveryAgentReported));
    for step in steps {
        if matches!(step, Step::GoOnWhenEveryAgentReported)
            && keep_early_outcomes(&shared, &context.prompt_text)
        {
            finish_turn(&shared, &outcome, &context, &finish());
            return;
        } else if matches!(step, Step::Finish { .. }) {
            if reads_early_outcomes {
                forget_early_outcomes(&shared);
            }
            finish_turn(&shared, &outcome, &context, &step);
        } else if let (Step::Refuse(error), AttachOutcome::Prompt { request_id, .. }) =
            (&step, &outcome)
        {
            reject_prompt(&shared, request_id.clone(), error);
        } else if let (
            Step::RefuseIfFileMissing { path, error },
            AttachOutcome::Prompt { request_id, .. },
        ) = (&step, &outcome)
        {
            if !std::path::Path::new(path).exists() {
                reject_prompt(&shared, request_id.clone(), error);
                return;
            }
        } else {
            crate::fake_acp_steps::run_step(&shared, &step, &context, cancel_baseline).await;
        }
    }
}

fn finish_turn(shared: &Shared, outcome: &AttachOutcome, context: &StepContext, step: &Step) {
    let stop_reason = match step {
        Step::Finish { stop_reason } => stop_reason.clone().unwrap_or_else(|| "end_turn".into()),
        _ => "end_turn".into(),
    };
    if shared.scenario.validate_turn_serial && matches!(outcome, AttachOutcome::Prompt { .. }) {
        shared.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
    match outcome {
        AttachOutcome::Respond(id) => {
            if let Some(id) = id {
                shared.send(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": session_result_fields(shared),
                }));
            }
        }
        AttachOutcome::Prompt {
            request_id,
            version,
        } => match version {
            FakeVersion::V1 => {
                if let Some(id) = request_id {
                    shared.send(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"stopReason": stop_reason},
                    }));
                }
            }
            FakeVersion::V2 => {
                shared.notify(
                    &context.session_id,
                    &json!({"sessionUpdate": "state_update", "state": "idle", "stopReason": stop_reason}),
                );
            }
        },
    }
}
