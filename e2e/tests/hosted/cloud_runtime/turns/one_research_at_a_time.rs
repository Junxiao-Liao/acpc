use acpc_e2e::hosted_support::agent_turns::{RESEARCH_GOES_ON, RESEARCH_QUESTION};

use super::super::support::*;

const PAGE: &str = "https://example.com/tower";

async fn ask_for_research(
    host: &CloudHost,
    token: &str,
    path: &str,
    question: Value,
) -> anyhow::Result<Value> {
    let (status, accepted) = host
        .api_json(Method::POST, path, token, Some(&question))
        .await?;
    ensure!(status == StatusCode::ACCEPTED, "{status} {accepted}");
    Ok(accepted)
}

fn report_in(events: &[Value]) -> Option<&str> {
    events.iter().find_map(|event| {
        let update = &event["update"];
        (update["sessionUpdate"] == "agent_message")
            .then(|| update["content"]["text"].as_str())
            .flatten()
    })
}

fn parts(events: &[Value]) -> BTreeSet<&str> {
    events
        .iter()
        .filter(|event| event["update"]["sessionUpdate"] == "research_update")
        .filter_map(|event| event["update"]["part"].as_str())
        .collect()
}

fn assert_report(events: &[Value]) {
    assert_eq!(
        report_in(events),
        Some(
            format!(
                "# The tower\n\nThe tower stands in Paris [1].\n\n## Sources\n\n1. [The tower]({PAGE})"
            )
            .as_str()
        ),
        "{events:#?}"
    );
    let parts = parts(events);
    for part in ["plan", "passage", "report", "end"] {
        assert!(parts.contains(part), "{part}: {parts:?}");
    }
}

#[tokio::test]
async fn chats_research_one_after_another_and_show_what_happens() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let mut chats = Vec::new();
    for title in ["first", "second"] {
        chats.push(id_text(
            &create_chat(host, token, json!({"title":title})).await?,
        )?);
    }
    let [first, second] = chats.as_slice() else {
        anyhow::bail!("two chats expected");
    };
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{first}/preview"), token)
        .await?;
    let requests = [Uuid::new_v4(), Uuid::new_v4()];
    let question = |request: Uuid| {
        json!({
            "text":RESEARCH_QUESTION,
            "after_seq":0,
            "request_id":request,
            "research":{"depth":"standard"},
        })
    };
    ask_for_research(
        host,
        token,
        &format!("/api/cloud/chats/{first}/prompts"),
        question(requests[0]),
    )
    .await?;
    let mut shown = Vec::new();
    while !parts(&shown).contains("passage") {
        let event = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        if let Some(events) = event["events"].as_array() {
            assert_eq!(event["events_start"], shown.len(), "{event}");
            shown.extend(events.iter().cloned());
        }
    }
    assert!(report_in(&shown).is_none(), "{shown:#?}");

    ask_for_research(
        host,
        token,
        &format!("/api/cloud/chats/{second}/prompts"),
        question(requests[1]),
    )
    .await?;
    wait_attempt_visible(host, second, token, requests[1], &["waiting"]).await?;

    std::fs::write(boot.runtime_dir.join(RESEARCH_GOES_ON), "")?;
    for (chat, request) in [(first, requests[0]), (second, requests[1])] {
        let attempt = wait_attempt_finished(host, chat, token, request).await?;
        assert_eq!(attempt["status"], "saved", "{attempt}");
        let saved = events(host, chat, token, 0).await?;
        assert_eq!(saved[0]["research"], json!({"depth":"standard"}));
        assert_report(&saved);
    }

    let head = current_head(host, first, token).await?;
    let request = Uuid::new_v4();
    let saved = events(host, first, token, 0).await?;
    ask_for_research(
        host,
        token,
        &format!("/api/cloud/chats/{first}/prompts"),
        json!({
            "text":"go on",
            "after_seq":head,
            "request_id":request,
            "research":{"depth":"standard","continues":saved[0]["turn_id"]},
        }),
    )
    .await?;
    wait_attempt_finished(host, first, token, request).await?;
    let continued = events(host, first, token, head).await?;
    let report = report_in(&continued).context("no second report")?;
    assert!(report.starts_with("# The tower again\n\nThe tower stands in Paris [1]."));
    Ok(())
}

#[tokio::test]
async fn a_temporary_chat_researches_as_well() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    std::fs::write(boot.runtime_dir.join(RESEARCH_GOES_ON), "")?;
    let (status, chat) = host
        .api_json(Method::POST, "/api/secret-chats", token, None)
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {chat}");
    let path = format!("/api/secret-chats/{}", id_text(&chat)?);
    ask_for_research(
        host,
        token,
        &format!("{path}/prompts"),
        json!({"text":RESEARCH_QUESTION,"research":{"depth":"deep"}}),
    )
    .await?;
    let deadline = Instant::now() + TURN_TIMEOUT;
    loop {
        let (_, events) = host
            .api_json(
                Method::GET,
                &format!("{path}/events?after_seq=0"),
                token,
                None,
            )
            .await?;
        let events = events.as_array().context("events missing")?;
        if events
            .iter()
            .any(|event| event["kind"] == "prompt_finished")
        {
            assert_report(events);
            return Ok(());
        }
        ensure!(Instant::now() < deadline, "{events:#?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
