use acpc_e2e::hosted_support::agent_sign_in::CODE_FROM_THE_PAGE;

use super::super::provider::{Chat, real_access_token, real_refresh_token};
use super::super::support::*;
use super::boot::{Boot, FOR_EVERYBODY, MINE, has_models, start_host};

const SIGN_IN: &str = "tested/sign-ins/account";

async fn wait_for_sign_in(
    boot: &Boot,
    scope: &str,
    token: &str,
    state: &str,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + TURN_TIMEOUT;
    let path = format!("{scope}/{SIGN_IN}/attempt");
    loop {
        let status = boot.ask(Method::GET, &path, token, None).await?;
        if status["state"] == state {
            return Ok(status);
        }
        ensure!(Instant::now() < deadline, "not {state}: {status}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn sign_in(boot: &Boot, scope: &str, token: &str) -> anyhow::Result<()> {
    let attempt = format!("{scope}/{SIGN_IN}/attempt");
    boot.ask(Method::POST, &attempt, token, None).await?;
    let waiting = wait_for_sign_in(boot, scope, token, "awaiting_user").await?;
    assert_eq!(waiting["url"], "https://sign-in.example.com/start?state=1");
    let answer = format!("{scope}/{SIGN_IN}/answer");
    let code = json!({"text":CODE_FROM_THE_PAGE});
    boot.ask(Method::POST, &answer, token, Some(code)).await?;
    wait_for_sign_in(boot, scope, token, "succeeded").await?;
    boot.wait_for(scope, token, has_models).await?;
    Ok(())
}

async fn new_chat<'a>(boot: &'a Boot, token: &'a str) -> anyhow::Result<Chat<'a>> {
    let chat = create_chat(&boot.host, token, json!({"title":"Signed in"})).await?;
    let id = id_text(&chat)?;
    let choice = json!({"harness":"tested","model":"tiny"});
    let path = format!("/api/cloud/chats/{id}/switch");
    boot.ask(Method::POST, &path, token, Some(choice)).await?;
    Ok(Chat {
        host: &boot.host,
        token,
        id,
    })
}

fn assert_no_real_token(text: &str) {
    assert!(!text.contains("real-"), "a real token is shown");
}

#[tokio::test]
async fn a_shared_sign_in_works_without_showing_its_tokens() -> anyhow::Result<()> {
    let mut boot = Boot::start().await?;
    let (admin, friend) = (boot.admin.clone(), boot.friend.clone());
    boot.wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "1.0")
        .await?;
    sign_in(&boot, FOR_EVERYBODY, &admin).await?;
    boot.save_rules(FOR_EVERYBODY, &admin, json!(["tiny"]))
        .await?;
    for entry in std::fs::read_dir(boot.directory.path())? {
        let path = entry?.path();
        if path.is_file() {
            assert_no_real_token(&String::from_utf8_lossy(&std::fs::read(&path)?));
        }
    }
    let settings = boot.ask(Method::GET, MINE, &friend, None).await?;
    let shown = &settings["harnesses"][0]["sign_ins"][0];
    assert_eq!(shown["is_shared"], true, "{settings}");
    assert_eq!(shown["is_signed_in"], false, "{settings}");

    let page = format!("web request GET {}/page with-sign-in", boot.provider.origin);
    {
        let chat = new_chat(&boot, &friend).await?;
        assert_no_real_token(&chat.answer_to("show sign-in").await?);
        assert_no_real_token(&chat.answer_to("show environment").await?);
        let answer = chat.answer_to(&page).await?;
        assert!(answer.contains(&real_access_token(1)), "{answer}");
        let refused = chat
            .answer_to("web request GET https://example.com/ with-sign-in")
            .await?;
        assert!(refused.contains("not for https://example.com"), "{refused}");

        let other = new_chat(&boot, &admin).await?;
        assert_no_real_token(&chat.answer_to("renew sign-in").await?);
        assert_no_real_token(&other.answer_to("renew sign-in").await?);
        let asked = boot.provider.token_requests();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[0].contains(CODE_FROM_THE_PAGE), "{asked:?}");
        assert!(asked[1].contains(&real_refresh_token(1)), "{asked:?}");
        for chat in [&chat, &other] {
            let answer = chat.answer_to(&page).await?;
            assert!(answer.contains(&real_access_token(2)), "{answer}");
        }
    }

    boot.host.stop().await?;
    boot.host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;
    let answer = new_chat(&boot, &friend).await?.answer_to(&page).await?;
    assert!(answer.contains(&real_access_token(2)), "{answer}");

    let signed_in = format!("{FOR_EVERYBODY}/{SIGN_IN}");
    boot.ask(Method::DELETE, &signed_in, &admin, None).await?;
    assert_eq!(boot.targets(&friend).await?, json!([]));
    Ok(())
}

#[tokio::test]
async fn an_own_sign_in_is_for_one_person_and_can_be_cancelled() -> anyhow::Result<()> {
    let mut boot = Boot::start().await?;
    let (admin, friend) = (boot.admin.clone(), boot.friend.clone());
    boot.wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "1.0")
        .await?;
    let attempt = format!("{MINE}/{SIGN_IN}/attempt");
    boot.ask(Method::POST, &attempt, &friend, None).await?;
    wait_for_sign_in(&boot, MINE, &friend, "awaiting_user").await?;
    let look = |token| boot.host.api_json(Method::GET, &attempt, token, None);
    assert_eq!(look(&admin).await?.0, StatusCode::NOT_FOUND);
    let (status, _) = boot
        .host
        .api_json(Method::DELETE, &attempt, &friend, None)
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(look(&friend).await?.0, StatusCode::NOT_FOUND);
    assert_eq!(boot.provider.token_requests().len(), 0);

    sign_in(&boot, MINE, &friend).await?;
    assert_ne!(boot.targets(&friend).await?, json!([]));
    assert_eq!(boot.targets(&admin).await?, json!([]));

    let person = format!("/api/admin/people/{SECOND_EMAIL}");
    boot.ask(Method::DELETE, &person, &admin, None).await?;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let again = json!({"email":SECOND_EMAIL});
    boot.ask(Method::POST, "/api/admin/people", &admin, Some(again))
        .await?;
    let friend = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let emptied = boot.ask(Method::GET, MINE, &friend, None).await?;
    let sign_in = &emptied["harnesses"][0]["sign_ins"][0];
    assert_eq!(sign_in["is_signed_in"], false, "{emptied}");
    Ok(())
}
