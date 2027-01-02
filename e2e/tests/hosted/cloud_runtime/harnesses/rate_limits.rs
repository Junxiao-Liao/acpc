use super::super::provider::Chat;
use super::super::support::*;
use super::boot::{Boot, FOR_EVERYBODY, has_models};

#[tokio::test]
async fn chats_that_share_a_key_wait_together_at_its_rate_limit() -> anyhow::Result<()> {
    let boot = Boot::start().await?;
    let admin = &boot.admin;
    boot.save_key(FOR_EVERYBODY, admin, "shared-key").await?;
    boot.wait_for(FOR_EVERYBODY, admin, has_models).await?;
    let new_chat = async |token| {
        let chat = create_chat(&boot.host, token, json!({"title":"limits"})).await?;
        anyhow::Ok(Chat {
            host: &boot.host,
            token,
            id: id_text(&chat)?,
        })
    };
    let (first, second) = (new_chat(admin).await?, new_chat(&boot.friend).await?);
    let ask = |path: &str| {
        let origin = &boot.provider.origin;
        format!("web request POST {origin}/{path} with-key question")
    };
    let busy = ask("busy-for-a-moment");
    let (one, other) = tokio::try_join!(first.answer_to(&busy), second.answer_to(&busy))?;
    for answer in [&one, &other] {
        assert!(
            answer.starts_with("200 POST /busy-for-a-moment"),
            "{answer}"
        );
    }
    let refused_before = boot.provider.refusals();
    assert!(refused_before >= 2);

    let refused = first.answer_to(&ask("busy-for-an-hour")).await?;
    assert!(refused.starts_with("429"), "{refused}");
    assert_eq!(
        boot.provider.refusals(),
        refused_before + 1,
        "the request was sent again"
    );
    Ok(())
}
