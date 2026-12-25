use acpc_e2e::hosted_support::HostedHost;

use super::hosted_bridge_push_and_projects::snapshot_at_head;
use super::support::*;

const FINISHED_WORKERS: usize = 320;
pub const EVENTS_KEPT_BY_THE_HOST: usize = 4096;
const STATE_LIMIT: usize = 256;

fn worker_update(worker: &str, update: &Value) -> Value {
    json!({"kind":"orchestration_update","session_id":worker,"update":update})
}

fn worker_state(worker: &str, state: &Value) -> Value {
    worker_update(
        worker,
        &json!({
            "sessionUpdate":"subagent_update",
            "sessionId":worker,
            "title":worker,
            "state":state,
        }),
    )
}

pub fn finished_worker(index: usize) -> [Value; 4] {
    let worker = format!("worker-{index}");
    [
        worker_state(&worker, &json!({"state":"running"})),
        worker_update(
            &worker,
            &json!({"sessionUpdate":"current_model_update","currentModelId":"model"}),
        ),
        worker_update(
            &worker,
            &json!({"sessionUpdate":"usage_update","used":1,"size":100}),
        ),
        worker_state(&worker, &json!({"state":"idle","stopReason":"end_turn"})),
    ]
}

pub fn workers_in(snapshot: &Value, kind: &str) -> Vec<String> {
    snapshot["state"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["update"]["sessionUpdate"] == kind)
        .filter_map(|event| event["session_id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_bridge_keeps_working_after_hundreds_of_workers() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (bridge, id) = register_bridge(&host, &token).await?;

    let still_running = worker_state("still-running", &json!({"state":"running"}));
    let filler = worker_update(
        "still-running",
        &json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"."}}),
    );
    let events = std::iter::once(still_running)
        .chain((0..FINISHED_WORKERS).flat_map(finished_worker))
        .chain(std::iter::repeat_n(filler, EVENTS_KEPT_BY_THE_HOST))
        .collect::<Vec<_>>();
    let head = i64::try_from(events.len())?;
    for (seq, mut event) in (1..).zip(events) {
        event["logical_session_id"] = json!(id);
        event["seq"] = json!(seq);
        bridge
            .send_json(&json!({"type":"event","event":event}))
            .await?;
    }

    let snapshot = snapshot_at_head(&host, &token, id, head).await?;
    let state = snapshot["state"].as_array().context("snapshot state")?;
    assert!(state.len() <= STATE_LIMIT, "{} entries", state.len());

    let workers = workers_in(&snapshot, "subagent_update");
    assert!(workers.contains(&"still-running".to_owned()), "{workers:?}");
    assert!(
        workers.contains(&format!("worker-{}", FINISHED_WORKERS - 1)),
        "{workers:?}"
    );
    assert!(!workers.contains(&"worker-0".to_owned()), "{workers:?}");
    for kind in ["usage_update", "current_model_update"] {
        for worker in workers_in(&snapshot, kind) {
            assert!(
                workers.contains(&worker),
                "{kind} of the dropped {worker} was kept"
            );
        }
    }
    Ok(())
}
