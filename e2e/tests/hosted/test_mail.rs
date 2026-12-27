use std::path::Path;
use std::process::Output;
use std::time::Duration;

use acpc_e2e::hosted_support::{EMAIL, HostedFixture, SMTP_PASSWORD, SMTP_USER};
use acpc_e2e::resolve_acpc_host_bin;
use serde_json::{Value, json};
use tokio::time::timeout;

const TIME_FOR_ONE_TRY: Duration = Duration::from_secs(4);

async fn send_test_mail(config: &Path, password: &str) -> anyhow::Result<Output> {
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .arg("--auth-config")
        .arg(config)
        .args(["--send-test-mail", EMAIL])
        .env("ACPC_E2E_SIGNING_KEY", "7".repeat(64))
        .env("ACPC_E2E_SMTP_USER", SMTP_USER)
        .env("ACPC_E2E_SMTP_PASSWORD", password)
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .kill_on_drop(true);
    Ok(timeout(TIME_FOR_ONE_TRY, command.output()).await??)
}

async fn assert_not_sent(config: &Path, password: &str, reason: &str) -> anyhow::Result<()> {
    let output = send_test_mail(config, password).await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    assert!(problem.contains(reason), "{reason}: {problem}");
    assert!(!problem.contains(password), "{problem}");
    Ok(())
}

#[tokio::test]
async fn one_command_tells_whether_mail_can_be_sent() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let config = root.path().join("hosted-auth.json");

    let output = send_test_mail(&config, SMTP_PASSWORD).await?;
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains(EMAIL));
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(EMAIL));
    assert!(
        delivery.data.contains("ACPC test mail"),
        "{}",
        delivery.data
    );

    assert_not_sent(&config, "wrong-password", "535").await?;
    fixture.smtp.refuse_next_mail();
    assert_not_sent(&config, SMTP_PASSWORD, "try again later").await?;

    let valid: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    for kind in ["resend", "brevo"] {
        let mut settings = valid.clone();
        settings["delivery"] = json!({"kind":kind,"api_key_env":"ACPC_E2E_SMTP_PASSWORD"});
        std::fs::write(&config, serde_json::to_vec(&settings)?)?;
        assert_not_sent(&config, SMTP_PASSWORD, "test mail not sent: error sending").await?;
    }
    fixture
        .smtp
        .expect_no_delivery(Duration::from_millis(100))
        .await
}
