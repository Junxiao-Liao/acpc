use acpc_e2e::hosted_support::agent_turns::{FILL_AND_WAIT, FILL_THE_FOLDER};

use super::support::*;

const SERVER: &str = "/api/admin/server";

async fn boot_cloud_with_an_admin() -> anyhow::Result<CloudBoot> {
    let directory = acpc_e2e::temporary_folder()?;
    std::fs::create_dir(directory.path().join("mock-podman"))?;
    let home = directory.path().display().to_string();
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, true, false)?;
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let config = directory.path().join("hosted-auth.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    settings["admin"] = json!(EMAIL);
    std::fs::write(&config, settings.to_string())?;
    let host = fixture.start_with(&runtime, &[("HOME", &home)]).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    Ok(CloudBoot {
        directory,
        runtime_dir,
        runtime,
        fixture,
        host,
        token,
    })
}

async fn limit(boot: &CloudBoot, chat: u64, person: u64) -> anyhow::Result<(StatusCode, Value)> {
    boot.host
        .api_json(
            Method::PUT,
            &format!("{SERVER}/limits"),
            &boot.token,
            Some(&json!({"chat_mb":chat,"person_mb":person,"everybody_mb":1000})),
        )
        .await
}

fn notices(events: &Value) -> Vec<&str> {
    events
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["update"]["sessionUpdate"] == "notice")
        .filter_map(|event| event["update"]["message"].as_str())
        .collect()
}

#[tokio::test]
async fn a_full_chat_keeps_its_files_and_goes_on_without_new_ones() -> anyhow::Result<()> {
    let boot = boot_cloud_with_an_admin().await?;
    let (host, token) = (&boot.host, &boot.token);
    let (status, answer) = limit(&boot, 20, 10).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    let (status, answer) = limit(&boot, 10, 40).await?;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        answer["limits"],
        json!({"chat_mb":10,"person_mb":40,"everybody_mb":1000})
    );

    let chat = id_text(&create_chat(host, token, json!({"title":"full"})).await?)?;
    let ask = |text, after_seq| TurnRequest {
        chat: &chat,
        token,
        text,
        after_seq,
        request_id: None,
        wait: TURN_TIMEOUT,
    };
    let (status, turn) = post_turn(host, ask(FILL_THE_FOLDER, 0)).await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert_eq!(
        (answer_text(&turn)?.as_str(), notices(&turn)),
        ("saved", vec![])
    );
    let head = current_head(host, &chat, token).await?;
    let (status, turn) = post_turn(host, ask(FILL_THE_FOLDER, head)).await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert_eq!(answer_text(&turn)?, "read only");
    assert_eq!(
        notices(&turn),
        [
            "The folder of this chat is read-only, because its files take up 10 MB, the most a chat may have."
        ]
    );
    let file = boot
        .runtime_dir
        .join(format!("agents/workspaces/{chat}/notes.bin"));
    assert!(file.is_file(), "{}", file.display());

    let (status, report) = host.api_json(Method::GET, SERVER, token, None).await?;
    assert_eq!(status, StatusCode::OK, "{report}");
    let person = &report["people"][0];
    assert_eq!(person["email"], EMAIL);
    assert!(
        person["bytes"].as_u64() > Some(11 * 1024 * 1024),
        "{report}"
    );
    assert!(report["disk"]["total"].as_u64() > report["disk"]["used"].as_u64());

    let project = create_project(host, token, json!({"title":"notes"})).await?;
    let files = format!("/api/cloud/projects/{}/files", id_text(&project)?);
    let file = json!({"name":"a.txt","content":"text"});
    let (status, _) = host
        .api_json(Method::POST, &files, token, Some(&file))
        .await?;
    assert_eq!(status, StatusCode::CREATED);
    limit(&boot, 10, 10).await?;
    let (status, refusal) = host
        .api_json(Method::POST, &files, token, Some(&file))
        .await?;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{refusal}");
    assert!(refusal.to_string().contains("10 MB"), "{refusal}");
    Ok(())
}

#[tokio::test]
async fn an_agent_that_writes_too_much_is_stopped_with_the_reason() -> anyhow::Result<()> {
    let boot = boot_cloud_with_an_admin().await?;
    let (host, token) = (&boot.host, &boot.token);
    limit(&boot, 15, 100).await?;
    let chat = id_text(&create_chat(host, token, json!({"title":"busy"})).await?)?;
    let (status, attempt) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: FILL_AND_WAIT,
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{attempt}");
    let reason = attempt["error"].as_str().context("reason")?;
    assert!(
        reason.contains("Its files reached the limit of 15 MB"),
        "{reason}"
    );
    Ok(())
}
