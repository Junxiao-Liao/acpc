use acpc_e2e::hosted_support::agent_turns::{BREAK_IN_THE_MIDDLE, HALF_AN_ANSWER};

use super::super::support::*;

#[tokio::test]
async fn a_failed_turn_is_kept() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"failure chat"})).await?;
    let chat = id_text(&chat)?;
    let ask = |text, after_seq| TurnRequest {
        chat: &chat,
        token,
        text,
        after_seq,
        request_id: None,
        wait: TURN_TIMEOUT,
    };
    let (status, attempt) = post_turn(host, ask(BREAK_IN_THE_MIDDLE, 0)).await?;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{attempt}");
    assert_eq!(attempt["status"], "failed", "{attempt}");
    let reason = attempt["error"].as_str().context("reason")?;
    assert!(reason.contains("exited with code 9"), "{reason}");
    let saved = events(host, &chat, token, 0).await?;
    let [prompt, call, answer, end] = saved.as_slice() else {
        anyhow::bail!("{saved:?}");
    };
    assert_eq!(prompt["text"], BREAK_IN_THE_MIDDLE);
    assert_eq!(call["update"]["title"], "look around");
    assert_eq!(answer["update"]["content"]["text"], HALF_AN_ANSWER);
    assert_eq!(
        (&end["kind"], &end["reason"]),
        (&json!("prompt_failed"), &attempt["error"])
    );
    assert_eq!(attempt["head"], end["seq"]);

    let (status, attempt) = post_turn(host, ask("fail now", 4)).await?;
    assert_eq!(
        (status, &attempt["head"]),
        (StatusCode::BAD_GATEWAY, &json!(6)),
        "{attempt}"
    );
    let (status, turn) = post_turn(host, ask("go on", 6)).await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    let prompts = read_jsonl(&boot.runtime_dir.join("prompts.jsonl"))?;
    assert_eq!(
        prompts.last().context("no prompt")?["history"],
        json!([
            {"role":"user","text":BREAK_IN_THE_MIDDLE},
            {"role":"assistant","text":HALF_AN_ANSWER,"incomplete":true},
            {"role":"user","text":"fail now"},
            {"role":"assistant","text":"","incomplete":true},
        ])
    );
    Ok(())
}
