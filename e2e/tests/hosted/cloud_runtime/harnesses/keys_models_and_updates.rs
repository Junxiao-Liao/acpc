use super::super::provider::Chat;
use super::super::support::*;
use super::boot::{Boot, FOR_EVERYBODY, MINE, has_models, start_host};
use super::maker::REFUSED_KEY;

const SHARED_KEY: &str = "shared-key-of-everybody";
const OWN_KEY: &str = "own-key-of-the-friend";

#[tokio::test]
async fn shared_and_own_keys_decide_which_models_a_person_sees() -> anyhow::Result<()> {
    let mut boot = Boot::start().await?;
    let (admin, friend) = (boot.admin.clone(), boot.friend.clone());
    let (status, _) = boot
        .host
        .api_json(Method::GET, FOR_EVERYBODY, &friend, None)
        .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    boot.wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "1.0")
        .await?;
    assert_eq!(boot.targets(&friend).await?, json!([]));
    let (status, refusal) = boot
        .host
        .api_json(Method::POST, "/api/secret-chats", &friend, None)
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refusal}");

    let (status, refusal) = boot
        .host
        .api_json(
            Method::PUT,
            &format!("{FOR_EVERYBODY}/keys/maker"),
            &admin,
            Some(&json!({"key":REFUSED_KEY})),
        )
        .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refusal}");
    let saved = boot.save_key(FOR_EVERYBODY, &admin, SHARED_KEY).await?;
    assert_eq!(saved["providers"][0]["has_key"], true);
    assert!(!saved.to_string().contains(SHARED_KEY), "{saved}");
    boot.wait_for(FOR_EVERYBODY, &admin, has_models).await?;
    let without_rules = boot.targets(&friend).await?;
    assert_eq!(without_rules[0]["default_model"], "alpha-fast");
    boot.save_rules(FOR_EVERYBODY, &admin, json!(["tiny", "*-fast"]))
        .await?;
    let shared = json!([{
        "harness":"tested","models":["alpha-fast","tiny"],"default_model":"tiny",
    }]);
    assert_eq!(boot.targets(&friend).await?, shared);

    boot.save_key(MINE, &friend, OWN_KEY).await?;
    boot.save_rules(MINE, &friend, json!(["beta-*"])).await?;
    boot.wait_for(MINE, &friend, has_models).await?;
    assert_eq!(
        boot.targets(&friend).await?,
        json!([{
            "harness":"tested",
            "models":["alpha-fast","beta-deep","tiny"],
            "default_model":"beta-deep",
        }])
    );
    assert_eq!(boot.targets(&admin).await?, shared);
    let seen_by_admin = boot.ask(Method::GET, MINE, &admin, None).await?;
    assert_eq!(seen_by_admin["providers"][0]["has_key"], false);

    for entry in std::fs::read_dir(boot.directory.path())? {
        let path = entry?.path();
        if path.is_file() {
            let stored = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
            assert!(!stored.contains(SHARED_KEY), "{}", path.display());
            assert!(!stored.contains(OWN_KEY), "{}", path.display());
        }
    }
    for (model, key) in [("beta-deep", OWN_KEY), ("tiny", SHARED_KEY)] {
        let chat = create_chat(&boot.host, &friend, json!({"title":model})).await?;
        let id = id_text(&chat)?;
        let choice = json!({"harness":"tested","model":model});
        let path = format!("/api/cloud/chats/{id}/switch");
        boot.ask(Method::POST, &path, &friend, Some(choice)).await?;
        let chat = Chat {
            host: &boot.host,
            token: &friend,
            id,
        };
        let request = format!("web request GET {}/page with-key", boot.provider.origin);
        let answer = chat.answer_to(&request).await?;
        assert!(answer.contains(key), "{model}: {answer}");
        let environment = chat.answer_to("show environment").await?;
        for hidden in [OWN_KEY, SHARED_KEY] {
            assert!(!environment.contains(hidden), "{environment}");
        }
    }

    boot.host.stop().await?;
    boot.host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;
    assert_eq!(boot.targets(&admin).await?, shared);

    let person = format!("/api/admin/people/{SECOND_EMAIL}");
    boot.ask(Method::DELETE, &person, &admin, None).await?;
    let again = json!({"email":SECOND_EMAIL});
    tokio::time::sleep(Duration::from_millis(1100)).await;
    boot.ask(Method::POST, "/api/admin/people", &admin, Some(again))
        .await?;
    let friend = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let emptied = boot.ask(Method::GET, MINE, &friend, None).await?;
    assert_eq!(emptied["providers"][0]["has_key"], false);
    assert_eq!(emptied["harnesses"][0]["rules"], json!([]));

    let switch = format!("{FOR_EVERYBODY}/tested/switch");
    boot.ask(Method::PUT, &switch, &admin, Some(json!({"is_on":false})))
        .await?;
    assert_eq!(boot.targets(&friend).await?, json!([]));
    boot.ask(Method::PUT, &switch, &admin, Some(json!({"is_on":true})))
        .await?;
    assert_eq!(boot.targets(&friend).await?, shared);
    Ok(())
}

#[tokio::test]
async fn an_update_keeps_the_old_version_until_its_last_chat_ends() -> anyhow::Result<()> {
    let boot = Boot::start().await?;
    let (admin, friend) = (&boot.admin, &boot.friend);
    boot.save_key(FOR_EVERYBODY, admin, SHARED_KEY).await?;
    boot.wait_for(FOR_EVERYBODY, admin, has_models).await?;
    boot.save_rules(FOR_EVERYBODY, admin, json!(["tiny"]))
        .await?;
    let chat = boot
        .ask(Method::POST, "/api/secret-chats", friend, None)
        .await?;
    let chat = format!("/api/secret-chats/{}", id_text(&chat)?);

    boot.maker.publish("2.0");
    boot.ask(
        Method::POST,
        &format!("{FOR_EVERYBODY}/tested/update"),
        admin,
        None,
    )
    .await?;
    boot.wait_for(FOR_EVERYBODY, admin, |harness| harness["version"] == "2.0")
        .await?;
    assert_eq!(
        boot.installed_folders()?,
        BTreeSet::from(["v1.0".to_owned(), "v2.0".to_owned()])
    );
    let (status, _) = boot
        .host
        .api_json(Method::DELETE, &chat, friend, None)
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let deadline = Instant::now() + TURN_TIMEOUT;
    while boot.installed_folders()?.contains("v1.0") {
        ensure!(Instant::now() < deadline, "the old version was kept");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(boot.installed_folders()?.len(), 1);
    Ok(())
}
