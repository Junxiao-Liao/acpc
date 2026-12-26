use super::support::*;

async fn post_turns_until_capacity(
    host: &CloudHost,
    chat: &str,
    token: &str,
) -> anyhow::Result<i64> {
    let mut head = 0;
    for index in 0..16 {
        let text = format!("compact turn {index} {}", "word ".repeat(60));
        let (status, turn) = post_turn(
            host,
            TurnRequest {
                chat,
                token,
                text: &text,
                after_seq: head,
                request_id: None,
                wait: TURN_TIMEOUT,
            },
        )
        .await?;
        if turn["head"] == head {
            break;
        }
        ensure!(status == StatusCode::OK, "{status} {turn}");
        head += turn_len(&turn);
    }
    ensure!(head > 0, "no compaction turn committed");
    Ok(head)
}

fn assert_summary_reached_a_prompt(entries: &[Value]) -> anyhow::Result<()> {
    let conversation_entries: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("conversation_summary").is_some())
        .collect();
    ensure!(
        !conversation_entries.is_empty(),
        "mock did not capture hosted prompts"
    );
    ensure!(
        conversation_entries.iter().any(|entry| {
            entry
                .get("conversation_summary")
                .and_then(Value::as_str)
                .is_some_and(|summary| !summary.is_empty())
        }),
        "compaction summary was not used"
    );
    Ok(())
}

async fn drive_compaction_reuse(
    host: &CloudHost,
    chat: &str,
    token: &str,
    runtime_dir: &std::path::Path,
) -> anyhow::Result<i64> {
    let mut head = post_turns_until_capacity(host, chat, token).await?;
    let entries = read_jsonl(&runtime_dir.join("prompts.jsonl"))?;
    assert_summary_reached_a_prompt(&entries)?;
    let summarized = entries
        .iter()
        .filter(|entry| entry.get("message") == Some(&json!("summary")))
        .count();
    let (status, reuse_turn) = post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text: "reuse compacted context",
            after_seq: head,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {reuse_turn}");
    head += turn_len(&reuse_turn);
    let entries = read_jsonl(&runtime_dir.join("prompts.jsonl"))?;
    let later_summaries: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("message") == Some(&json!("summary")))
        .collect();
    ensure!(
        later_summaries.len() == summarized
            || later_summaries.iter().skip(summarized).any(|entry| {
                entry
                    .get("prior_summary")
                    .and_then(Value::as_str)
                    .is_some_and(|summary| !summary.is_empty())
            }),
        "compaction did not reuse the stored summary: {entries:?}"
    );
    ensure!(
        entries
            .last()
            .and_then(|entry| entry.get("conversation_summary"))
            .and_then(Value::as_str)
            .is_some_and(|summary| !summary.is_empty()),
        "reuse prompt omitted compaction summary: {entries:?}"
    );
    let summaries_after_reuse = later_summaries.len();
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"beta","model":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let (status, cross_turn) = post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text: "cross harness compacted context",
            after_seq: head,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {cross_turn}");
    head += turn_len(&cross_turn);
    let entries = read_jsonl(&runtime_dir.join("prompts.jsonl"))?;
    let cross_summaries = entries
        .iter()
        .filter(|entry| entry.get("message") == Some(&json!("summary")))
        .count();
    ensure!(
        cross_summaries == summaries_after_reuse,
        "harness/model switch invalidated the cached summary: {entries:?}"
    );
    ensure!(
        entries
            .last()
            .and_then(|entry| entry.get("conversation_summary"))
            .and_then(Value::as_str)
            .is_some_and(|summary| !summary.is_empty()),
        "cross-harness prompt omitted the cached summary: {entries:?}"
    );
    Ok(head)
}

async fn assert_oversized_rejected(
    host: &CloudHost,
    chat: &str,
    token: &str,
    head: i64,
) -> anyhow::Result<()> {
    let oversized_text = format!("oversized input {}", "x".repeat(20_000));
    let (status, oversized) = post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text: &oversized_text,
            after_seq: head,
            request_id: None,
            wait: LONG_TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY
            && oversized["error"] == "this message is too long for the model"
            && oversized["prompt"] == oversized_text,
        "{status} {oversized}"
    );
    ensure!(
        current_head(host, chat, token).await? == head,
        "oversized input committed"
    );
    Ok(())
}

async fn assert_failed_compaction_atomic(host: &CloudHost, token: &str) -> anyhow::Result<()> {
    let no_progress = create_chat(host, token, json!({"title":"no progress chat"})).await?;
    let no_progress = id_text(&no_progress)?;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{no_progress}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let large_history = format!("large prior turn {}", "word ".repeat(3000));
    let (status, large_turn) = post_turn(
        host,
        TurnRequest {
            chat: &no_progress,
            token,
            text: &large_history,
            after_seq: 0,
            request_id: None,
            wait: LONG_TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {large_turn}");
    let large_head = events(host, &no_progress, token, 0).await?.len() as i64;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{no_progress}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"tiny"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let (status, compact_failure) = post_turn(
        host,
        TurnRequest {
            chat: &no_progress,
            token,
            text: "small follow-up",
            after_seq: large_head,
            request_id: None,
            wait: LONG_TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY && compact_failure["head"] == large_head,
        "{status} {compact_failure}"
    );
    ensure!(
        events(host, &no_progress, token, 0).await?.len() as i64 == large_head,
        "failed compaction partially committed"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_compaction_reuses_summaries_and_enforces_capacity() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, true).await?;
    let host = &boot.host;
    let token = &boot.token;
    let project = create_project(host, token, json!({"title":"compact project"})).await?;
    let chat = create_chat(
        host,
        token,
        json!({"title":"compact chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"tiny"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let head = drive_compaction_reuse(host, &chat, token, &boot.runtime_dir).await?;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"tiny"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    assert_oversized_rejected(host, &chat, token, head).await?;
    assert_failed_compaction_atomic(host, token).await?;
    Ok(())
}
