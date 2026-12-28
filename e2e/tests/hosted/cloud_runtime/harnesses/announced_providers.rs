use super::super::provider::Chat;
use super::super::support::*;
use super::boot::{Boot, FOR_EVERYBODY, has_models, start_host};

const KEY: &str = "key-for-an-announced-provider";

#[tokio::test]
async fn a_harness_says_itself_which_keys_it_takes() -> anyhow::Result<()> {
    let mut boot = Boot::start_with(|tested| {
        tested["keys"] = json!([]);
        tested["announces_keys"] = json!(true);
    })
    .await?;
    let admin = boot.admin.clone();
    let earlier = boot
        .wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "1.0")
        .await?;
    assert_eq!(earlier["providers"], json!([]), "{earlier}");

    let origin = &boot.provider.origin;
    let plain = json!({
        "id":"plain", "name":"Plain", "variable":"PLAIN_KEY",
        "origins":["http://127.0.0.2:1"], "modelsStartWith":"",
    });
    let maker = json!({
        "id":"maker", "name":"Announced maker", "variable":"FIXTURE_KEY",
        "origins":[origin], "modelsStartWith":"", "keyPage":format!("{origin}/keys"),
    });
    let announced = json!({"acpc/providers":[plain, maker]});
    let folder = boot.directory.path().join("runtime");
    std::fs::write(folder.join("announced.json"), announced.to_string())?;
    boot.maker.publish("2.0");
    boot.host.stop().await?;
    boot.host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;

    let updated = boot
        .wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "2.0")
        .await?;
    let providers = updated["providers"].as_array().context("providers")?;
    assert_eq!(providers.len(), 1, "{updated}");
    assert_eq!(providers[0]["name"], "Announced maker");
    assert_eq!(providers[0]["key_page"], format!("{origin}/keys"));

    boot.save_key(FOR_EVERYBODY, &admin, KEY).await?;
    boot.wait_for(FOR_EVERYBODY, &admin, has_models).await?;
    let chat = create_chat(&boot.host, &admin, json!({"title":"announced"})).await?;
    let chat = Chat {
        host: &boot.host,
        token: &admin,
        id: id_text(&chat)?,
    };
    let sent = chat
        .answer_to(&format!(
            "web request POST {origin}/v1/chat with-key question"
        ))
        .await?;
    assert!(sent.contains(&format!("Bearer {KEY}")), "{sent}");
    let environment = chat.answer_to("show environment").await?;
    assert!(!environment.contains(KEY), "{environment}");
    Ok(())
}
