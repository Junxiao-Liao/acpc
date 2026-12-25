use acpc_e2e::acpc_world::AcpcWorld;
use serde_json::json;

use super::plain_turns::bridged_plain_session;

#[tokio::test]
async fn an_unknown_tier_never_changes_the_running_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    for refused in [
        json!({"type":"set_model","model_id":"beta","tier":"wroker"}),
        json!({"type":"set_thought_level","thought_level":"high","tier":"wroker"}),
    ] {
        let reply = work.request(refused.clone()).await?;
        assert_eq!(reply["ok"], false, "{refused}: {reply}");
        assert_eq!(
            reply["payload"]["error"], "unknown tier; use lead, middle or worker",
            "{refused}"
        );
    }
    let lead = work
        .request(json!({"type":"set_model","model_id":"beta","tier":"lead"}))
        .await?;
    assert_eq!(lead["payload"]["model"], "beta", "{lead}");
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}
