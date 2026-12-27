use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::orchestration_support::research::{FACT, PAGE, QUESTION};
use acpc_protocol::orchestration::{
    PassageOrigin, QuestionState, ResearchActivityKind, ResearchEndReason, ResearchPart,
    ResearchPassage, ResearchQuestion, ResearchStep, ResearchUpdate,
};

use super::bridge_long_history::{NEWEST_PAGE, finished_worker, workers_in};
use super::hosted_bridge_push_and_projects::{snapshot_at_head, spawn_post, work_event};
use super::support::*;

const WORKERS_OF_A_DEEP_RUN: usize = 24;
const PASSAGES_OF_A_CONTINUED_DEEP_RUN: usize = 240;

async fn sent_to_client(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    path: &str,
    body: Value,
) -> anyhow::Result<Value> {
    let post = spawn_post(host, token, path, body);
    let mut message = bridge.next_message().await?;
    let request_id = message["request_id"].take();
    bridge
        .send_json(&json!({
            "type":"response",
            "request_id":request_id,
            "ok":true,
            "payload":{"turn_id":Uuid::new_v4()},
        }))
        .await?;
    let (status, reply) = post.await??;
    ensure!(status == StatusCode::ACCEPTED, "{status} {reply}");
    Ok(message)
}

#[tokio::test]
async fn only_a_client_that_can_research_is_asked_to() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut older, older_id) =
        register_bridge_that_offers(&host, &token, &["set_mode", "file_search"]).await?;
    let (mut newer, newer_id) =
        register_bridge_that_offers(&host, &token, &["deep_research"]).await?;
    let older_path = format!("/api/works/{older_id}/prompts");
    let newer_path = format!("/api/works/{newer_id}/prompts");
    let research = json!({"text":QUESTION,"research":{"depth":"deep"}});
    let post = |path: String, body: Value| {
        let (host, token) = (&host, &token);
        async move { host.api_json(Method::POST, &path, token, Some(&body)).await }
    };

    let (status, refusal) = post(older_path.clone(), research.clone()).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refusal}");
    assert_eq!(
        refusal,
        "update acpc on that computer to use deep research there"
    );
    for (body, status) in [
        (
            json!({"text":QUESTION,"research":{"depth":"endless"}}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"text":" ","research":{"depth":"deep"}}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let refused = post(newer_path.clone(), body.clone()).await?;
        assert_eq!(refused.0, status, "{body}: {}", refused.1);
    }

    let ordinary = json!({"text":"hello"});
    for (bridge, path) in [(&mut older, &older_path), (&mut newer, &newer_path)] {
        let sent = sent_to_client(&host, &token, bridge, path, ordinary.clone()).await?;
        assert_eq!(
            sent,
            json!({"type":"submit_prompt","request_id":null,"text":"hello"})
        );
    }
    let continued = json!({"depth":"standard","continues":Uuid::new_v4()});
    for (text, research) in [(QUESTION, json!({"depth":"deep"})), ("", continued)] {
        let body = json!({"text":text,"research":research});
        let sent = sent_to_client(&host, &token, &mut newer, &newer_path, body).await?;
        assert_eq!(
            sent,
            json!({"type":"submit_prompt","request_id":null,"text":text,"research":research})
        );
    }
    Ok(())
}

fn passage(id: &str, title: &str) -> ResearchPart {
    ResearchPart::Passage(ResearchPassage {
        id: id.into(),
        url: PAGE.into(),
        title: title.into(),
        excerpt: FACT.into(),
        origin: PassageOrigin::ToolOutput,
    })
}

fn plan(state: QuestionState) -> ResearchPart {
    ResearchPart::Plan {
        questions: vec![ResearchQuestion {
            text: QUESTION.into(),
            state,
        }],
    }
}

fn updates_in_state(snapshot: &Value) -> Vec<Value> {
    snapshot["state"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event.get("update").cloned())
        .collect()
}

#[tokio::test]
async fn a_long_research_keeps_its_plan_and_passages_until_it_ends() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, id) = register_bridge_that_offers(&host, &token, &["deep_research"]).await?;
    let turn_id = Uuid::new_v4();
    let update = |part: ResearchPart| ResearchUpdate { turn_id, part }.to_update();
    let part = |part: ResearchPart| {
        (
            "orchestration_update",
            json!({"session_id":id,"update":update(part)}),
        )
    };
    let step = |step: ResearchStep| ResearchPart::Step { step };
    let mut last = 0;
    let mut send = async |events: Vec<(&str, Value)>| -> anyhow::Result<i64> {
        for (kind, rest) in events {
            last += 1;
            bridge.send_json(&work_event(id, last, kind, &rest)).await?;
        }
        Ok(last)
    };
    let answer =
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"."}});
    let window = vec![("agent_update", json!({"update":answer})); NEWEST_PAGE];

    send(vec![
        (
            "prompt_submitted",
            json!({"turn_id":turn_id,"text":QUESTION,"research":{"depth":"deep"}}),
        ),
        part(step(ResearchStep::Research)),
        part(plan(QuestionState::Open)),
        part(ResearchPart::Activity {
            id: "a1".into(),
            kind: ResearchActivityKind::Page,
            text: PAGE.into(),
            worker: None,
        }),
        part(passage("p1", "First title")),
        part(passage("p2", "Other page")),
        part(passage("p1", "Better title")),
        part(plan(QuestionState::Answered)),
        part(step(ResearchStep::Check)),
    ])
    .await?;
    let head = send(window.clone()).await?;
    let snapshot = snapshot_at_head(&host, &token, id, head).await?;
    let kept = [
        passage("p2", "Other page"),
        passage("p1", "Better title"),
        plan(QuestionState::Answered),
        step(ResearchStep::Check),
    ];
    assert_eq!(updates_in_state(&snapshot), kept.map(update));
    let prompt = &snapshot["state"][0];
    assert_eq!(prompt["research"], json!({"depth":"deep"}), "{prompt}");

    send(vec![
        part(ResearchPart::End {
            reason: ResearchEndReason::Completed,
            message: None,
            searches: 0,
            pages: 1,
            passages: 2,
            elapsed_ms: 1,
        }),
        ("prompt_finished", json!({"turn_id":turn_id})),
    ])
    .await?;
    let head = send(window).await?;
    let snapshot = snapshot_at_head(&host, &token, id, head).await?;
    assert_eq!(snapshot["state"], json!([]));
    Ok(())
}

#[tokio::test]
async fn many_passages_do_not_push_finished_workers_out() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, id) = register_bridge_that_offers(&host, &token, &["deep_research"]).await?;
    let turn_id = Uuid::new_v4();
    let submitted = json!({
        "kind":"prompt_submitted",
        "turn_id":turn_id,
        "text":QUESTION,
        "research":{"depth":"deep"},
    });
    let update = |part: ResearchPart| {
        json!({
            "kind":"orchestration_update",
            "session_id":id,
            "update":ResearchUpdate { turn_id, part }.to_update(),
        })
    };
    let passages = (1..=PASSAGES_OF_A_CONTINUED_DEEP_RUN)
        .map(|number| update(passage(&format!("p{number}"), "The tower")));
    let window = update(ResearchPart::Activity {
        id: "a1".into(),
        kind: ResearchActivityKind::Page,
        text: PAGE.into(),
        worker: None,
    });
    let events: Vec<Value> = std::iter::once(submitted)
        .chain((0..WORKERS_OF_A_DEEP_RUN).flat_map(finished_worker))
        .chain(passages)
        .chain(std::iter::repeat_n(window, NEWEST_PAGE))
        .collect();
    let head = i64::try_from(events.len())?;
    for (seq, mut event) in (1..).zip(events) {
        event["logical_session_id"] = json!(id);
        event["seq"] = json!(seq);
        bridge
            .send_json(&json!({"type":"event","event":event}))
            .await?;
    }

    let snapshot = snapshot_at_head(&host, &token, id, head).await?;
    let kept = updates_in_state(&snapshot)
        .iter()
        .filter(|update| update["part"] == "passage")
        .count();
    assert_eq!(kept, PASSAGES_OF_A_CONTINUED_DEEP_RUN);
    let workers = workers_in(&snapshot, "subagent_update");
    assert_eq!(workers.len(), WORKERS_OF_A_DEEP_RUN, "{workers:?}");
    Ok(())
}
