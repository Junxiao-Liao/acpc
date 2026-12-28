use super::super::provider::Chat;
use super::super::support::*;
use super::boot::{Boot, FOR_EVERYBODY, MINE, has_models, start_host};

const KEY: &str = "key-for-an-added-service";
const FIRST_KEY: &str = "key-for-the-shared-maker";

async fn start_with_services() -> anyhow::Result<Boot> {
    let boot = Boot::start_with(|tested| tested["announces_keys"] = json!(true)).await?;
    let origin = &boot.provider.origin;
    let search = |id: &str, name: &str, more: Value| {
        let mut search = json!({
            "id":id, "name":name, "switchVariable":"FIXTURE_EXTENSIONS", "extensions":[id],
            "origins":[], "addressVariables":[], "keyVariables":[],
        });
        for (field, value) in more.as_object().into_iter().flatten() {
            search[field] = value.clone();
        }
        search
    };
    let announced = json!({
        "acpc/ownProviders":{"variable":"FIXTURE_PROVIDERS","formats":["responses","messages"]},
        "acpc/webServices":[
            search("free", "Free", json!({})),
            search("own_server", "Own server", json!({"addressVariables":["SEARCH_ADDRESS"]})),
            search("paid", "Paid", json!({
                "extensions":["paid", "paid_pages"], "keyVariables":["SEARCH_KEY", "PAGES_KEY"], "origins":[origin], "keyPage":format!("{origin}/keys"),
            })),
        ],
    });
    let folder = boot.directory.path().join("runtime");
    std::fs::write(folder.join("announced.json"), announced.to_string())?;
    boot.maker.publish("2.0");
    boot.host.stop().await?;
    let host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;
    let boot = Boot { host, ..boot };
    let update = format!("{FOR_EVERYBODY}/tested/update");
    boot.ask(Method::POST, &update, &boot.admin, None).await?;
    boot.save_key(FOR_EVERYBODY, &boot.admin, FIRST_KEY).await?;
    boot.wait_for(FOR_EVERYBODY, &boot.admin, |harness| {
        harness["version"] == "2.0" && has_models(harness)
    })
    .await?;
    Ok(boot)
}

async fn start_chat<'a>(boot: &'a Boot, token: &'a str) -> anyhow::Result<Chat<'a>> {
    let chat = create_chat(&boot.host, token, json!({"title":"services"})).await?;
    Ok(Chat {
        host: &boot.host,
        token,
        id: id_text(&chat)?,
    })
}

async fn choose_model(chat: &Chat<'_>, model: &str) -> anyhow::Result<()> {
    let (status, answer) = chat
        .host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{}/switch", chat.id),
            chat.token,
            Some(&json!({"harness":"tested","model":model})),
        )
        .await?;
    ensure!(status.is_success(), "{model}: {status} {answer}");
    Ok(())
}

fn models_of(settings: &Value, provider: &str) -> Value {
    settings["own_providers"]
        .as_array()
        .and_then(|all| all.iter().find(|own| own["id"] == provider))
        .map_or(Value::Null, |own| own["models"].clone())
}

async fn wait_for_models(
    boot: &Boot,
    scope: &str,
    token: &str,
    provider: &str,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + TURN_TIMEOUT;
    loop {
        let settings = boot.ask(Method::GET, scope, token, None).await?;
        if models_of(&settings, provider) == 1 {
            return Ok(settings);
        }
        ensure!(Instant::now() < deadline, "no models: {settings}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn the_agent_gets_every_web_search_that_is_on_but_never_a_key() -> anyhow::Result<()> {
    let boot = start_with_services().await?;
    let (admin, friend) = (boot.admin.as_str(), boot.friend.as_str());
    let path = |search: &str| format!("{FOR_EVERYBODY}/web-services/{search}");

    let chat = start_chat(&boot, friend).await?;
    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains("FIXTURE_EXTENSIONS=free\n"),
        "{environment}"
    );

    for (search, typed) in [
        ("paid", json!({})),
        ("own_server", json!({"address":"not an address"})),
        (
            "own_server",
            json!({"address":"http://name:word@127.0.0.1"}),
        ),
    ] {
        let (status, answer) = boot
            .host
            .api_json(Method::PUT, &path(search), admin, Some(&typed))
            .await?;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{search}: {answer}");
    }
    let (status, answer) = boot
        .host
        .api_json(
            Method::PUT,
            &path("paid"),
            friend,
            Some(&json!({"key":KEY})),
        )
        .await?;
    assert!(status.is_client_error(), "{status} {answer}");

    boot.ask(Method::PUT, &path("paid"), admin, Some(json!({"key":KEY})))
        .await?;
    let server = json!({"address":"http://127.0.0.1:8080/"});
    let settings = boot
        .ask(Method::PUT, &path("own_server"), admin, Some(server))
        .await?;
    assert!(!settings.to_string().contains(KEY), "{settings}");
    let searches = settings["web_services"].as_array().context("searches")?;
    assert!(
        searches.len() == 3 && searches.iter().all(|search| search["is_on"] == true),
        "{settings}"
    );
    let mine = boot.ask(Method::GET, MINE, friend, None).await?;
    assert_eq!(mine["web_services"], json!([]), "{mine}");

    let chat = start_chat(&boot, friend).await?;
    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains("FIXTURE_EXTENSIONS=free,own_server,paid,paid_pages\n")
            && environment.contains("SEARCH_ADDRESS=http://acpc-server.internal:8080\n")
            && !environment.contains(KEY),
        "{environment}"
    );
    let origin = &boot.provider.origin;
    let request = format!("web request POST {origin}/v1/search with-key-of:SEARCH_KEY question");
    let sent = chat.answer_to(&request).await?;
    assert!(sent.contains(&format!("Bearer {KEY}")), "{sent}");

    let settings = boot.ask(Method::DELETE, &path("paid"), admin, None).await?;
    let paid = settings["web_services"]
        .as_array()
        .and_then(|all| all.iter().find(|search| search["id"] == "paid"))
        .context("paid")?;
    assert_eq!(paid["is_on"], false, "{settings}");
    let chat = start_chat(&boot, friend).await?;
    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains("FIXTURE_EXTENSIONS=free,own_server\n"),
        "{environment}"
    );
    Ok(())
}

#[tokio::test]
async fn the_admin_adds_a_provider_for_everybody() -> anyhow::Result<()> {
    let mut boot = start_with_services().await?;
    let (admin, friend) = (boot.admin.clone(), boot.friend.clone());
    let origin = boot.provider.origin.clone();
    let typed = json!({
        "name":"Our Lab", "address":format!("{origin}/v1/"), "format":"responses", "key":KEY,
    });
    let path = format!("{FOR_EVERYBODY}/providers");
    boot.ask(Method::POST, &path, &admin, Some(typed)).await?;
    let settings = wait_for_models(&boot, FOR_EVERYBODY, &admin, "our-lab").await?;
    assert!(!settings.to_string().contains(KEY), "{settings}");
    let own = &settings["own_providers"][0];
    assert_eq!(own["address"], format!("{origin}/v1"), "{settings}");
    assert_eq!(own["has_key"], true, "{settings}");

    let mine = boot.ask(Method::GET, MINE, &friend, None).await?;
    assert_eq!(mine["own_providers"][0]["name"], "Our Lab", "{mine}");
    assert_eq!(mine["own_providers"][0]["address"], Value::Null, "{mine}");

    boot.host.stop().await?;
    boot.host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;
    wait_for_models(&boot, FOR_EVERYBODY, &admin, "our-lab").await?;

    let chat = start_chat(&boot, &friend).await?;
    choose_model(&chat, "our-lab/one").await?;
    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains(r#""id":"our-lab""#)
            && environment.contains(&format!(r#""baseUrl":"{origin}/v1""#))
            && !environment.contains(KEY),
        "{environment}"
    );
    let request =
        format!("web request POST {origin}/v1/chat with-key-of:OWN_PROVIDER_OUR_LAB question");
    let sent = chat.answer_to(&request).await?;
    assert!(sent.contains(&format!("Bearer {KEY}")), "{sent}");

    let path = format!("{FOR_EVERYBODY}/providers/our-lab");
    let moved = json!({"name":"Our Lab","address":"http://127.0.0.3:1/v1","format":"messages"});
    let settings = boot.ask(Method::PUT, &path, &admin, Some(moved)).await?;
    let own = &settings["own_providers"][0];
    assert_eq!(own["has_key"], false, "the key moved along: {settings}");
    let settings = boot.ask(Method::DELETE, &path, &admin, None).await?;
    assert_eq!(settings["own_providers"], json!([]), "{settings}");
    Ok(())
}

#[tokio::test]
async fn a_provider_of_a_person_stays_with_them_and_on_the_internet() -> anyhow::Result<()> {
    let boot = start_with_services().await?;
    let (admin, friend) = (boot.admin.as_str(), boot.friend.as_str());
    let typed =
        |address: &str| json!({"name":"Lab","address":address,"format":"responses","key":KEY});
    let path = format!("{MINE}/providers");
    let unknown_format =
        json!({"name":"Lab","address":"https://models.example.test","format":"other"});
    for refused in [
        typed("http://models.example.test/v1"),
        typed("https://models.example.test/v1?key=1"),
        unknown_format,
    ] {
        let (status, answer) = boot
            .host
            .api_json(Method::POST, &path, friend, Some(&refused))
            .await?;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {answer}");
    }
    let private = "https://127.0.0.3:1";
    boot.ask(Method::POST, &path, friend, Some(typed(private)))
        .await?;
    wait_for_models(&boot, MINE, friend, "my-lab").await?;
    let shared = boot.ask(Method::GET, FOR_EVERYBODY, admin, None).await?;
    assert_eq!(shared["own_providers"], json!([]), "{shared}");
    let others = boot.ask(Method::GET, MINE, admin, None).await?;
    assert_eq!(others["own_providers"], json!([]), "{others}");

    let request = format!("web request POST {private}/v1 with-key-of:OWN_PROVIDER_MY_LAB question");
    let chat = start_chat(&boot, friend).await?;
    choose_model(&chat, "my-lab/one").await?;
    let blocked = chat.answer_to(&request).await?;
    assert!(blocked.starts_with("403 "), "{blocked}");

    let shared_path = format!("{FOR_EVERYBODY}/providers");
    boot.ask(Method::POST, &shared_path, admin, Some(typed(private)))
        .await?;
    wait_for_models(&boot, FOR_EVERYBODY, admin, "lab").await?;
    let request = format!("web request POST {private}/v1 with-key-of:OWN_PROVIDER_LAB question");
    let chat = start_chat(&boot, admin).await?;
    choose_model(&chat, "lab/one").await?;
    let tried = chat.answer_to(&request).await?;
    assert!(
        !tried.starts_with("403 "),
        "an address of the admin was blocked: {tried}"
    );
    Ok(())
}
