use super::provider::{Chat, start_provider};
use super::support::*;

const KEY: &str = "real-key-of-the-provider";

#[tokio::test]
async fn a_key_stays_outside_of_the_container() -> anyhow::Result<()> {
    let directory = acpc_e2e::temporary_folder()?;
    let provider = start_provider(directory.path()).await?;
    let another = start_provider(&{
        let folder = directory.path().join("another");
        std::fs::create_dir(&folder)?;
        folder
    })
    .await?;
    let runtime = write_runtime_fixture(&directory.path().join("runtime"), true, false)?;
    let mut config: Value = serde_json::from_slice(&std::fs::read(&runtime)?)?;
    config["own_harnesses"]["alpha"]["access"] = json!({
        "secrets":[{
            "variable":"FIXTURE_KEY",
            "value_env":"ACPC_E2E_PROVIDER_KEY",
            "origins":[provider.origin],
        }],
        "trusted_origins":[provider.origin, another.origin],
    });
    std::fs::write(&runtime, serde_json::to_vec(&config)?)?;
    let trusted = directory.path().join("trusted.pem");
    std::fs::write(
        &trusted,
        [
            std::fs::read(&provider.certificate)?,
            std::fs::read(&another.certificate)?,
        ]
        .concat(),
    )?;
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let trusted = trusted.display().to_string();
    let host = fixture
        .start_with(
            &runtime,
            &[
                ("ACPC_E2E_PROVIDER_KEY", KEY),
                ("SSL_CERT_FILE", trusted.as_str()),
            ],
        )
        .await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let chat = create_chat(&host, &token, json!({"title":"keys"})).await?;
    let chat = Chat {
        host: &host,
        token: &token,
        id: id_text(&chat)?,
    };
    let (own, other) = (&provider.origin, &another.origin);

    let sent = chat
        .answer_to(&format!("web request POST {own}/v1/chat with-key question"))
        .await?;
    assert!(sent.starts_with("200 POST /v1/chat"), "{sent}");
    assert!(sent.contains("question"), "{sent}");
    assert!(
        sent.contains(&format!("authorization: Bearer {KEY}")),
        "{sent}"
    );

    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains("FIXTURE_KEY=acpc-hidden-"),
        "{environment}"
    );
    assert!(!environment.contains(KEY), "{environment}");

    let read = chat
        .answer_to(&format!("web request GET {other}/page"))
        .await?;
    assert!(read.starts_with("200 GET /page"), "{read}");
    for refused in [
        format!("web request POST {other}/collect question"),
        format!("web request GET {other}/page with-key"),
        "web request GET https://127.0.0.3:1/".to_owned(),
        "web request GET https://169.254.169.254/latest/meta-data/".to_owned(),
        "web request GET http://169.254.169.254/latest/meta-data/".to_owned(),
        "web request GET http://[fd00::1]:1/".to_owned(),
    ] {
        let answer = chat.answer_to(&refused).await?;
        assert!(answer.starts_with("403 acpc:"), "{refused}: {answer}");
    }
    let this_machine = std::fs::read_to_string("/proc/sys/kernel/hostname")?;
    let hidden_name = chat
        .answer_to(&format!(
            "web request GET https://{}:1/",
            this_machine.trim()
        ))
        .await?;
    assert!(hidden_name.starts_with("403 acpc:"), "{hidden_name}");
    Ok(())
}
