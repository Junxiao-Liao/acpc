use acpc_e2e::hosted_support::agent_turns::HUNDRED_TOOL_CALLS;

use super::super::support::*;

#[tokio::test]
async fn all_tool_calls_are_kept() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"many steps"})).await?;
    let (status, turn) = post_turn(
        host,
        TurnRequest {
            chat: &id_text(&chat)?,
            token,
            text: HUNDRED_TOOL_CALLS,
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    let updates: Vec<&Value> = turn
        .as_array()
        .context("events")?
        .iter()
        .filter_map(|event| event.get("update"))
        .collect();
    let (calls, others): (Vec<&Value>, Vec<&Value>) = updates
        .into_iter()
        .partition(|update| update["sessionUpdate"] == "tool_call");
    assert_eq!(calls.len(), 100);
    for (number, call) in calls.into_iter().enumerate() {
        assert_eq!(
            call,
            &json!({
                "sessionUpdate":"tool_call",
                "toolCallId":format!("call-{number}"),
                "title":format!("edit file {number}"),
                "status":"completed",
                "content":[
                    {"type":"diff","path":"notes.txt","oldText":"a","newText":"b"},
                    {"type":"content","content":{"type":"text","text":format!("result {number}")}},
                ]
            })
        );
    }
    let kinds: Vec<_> = others
        .iter()
        .map(|update| (&update["sessionUpdate"], &update["used"]))
        .collect();
    assert_eq!(
        kinds,
        [
            (&json!("usage_update"), &json!(99)),
            (&json!("agent_message_chunk"), &Value::Null)
        ]
    );
    Ok(())
}
