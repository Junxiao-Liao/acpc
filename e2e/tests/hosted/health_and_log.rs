use std::path::Path;
use std::process::Output;

use acpc_e2e::hosted_support::{EMAIL, HOSTNAME, HostedFixture, SMTP_PASSWORD, otp_request};
use acpc_e2e::resolve_acpc_host_bin;
use reqwest::StatusCode;
use reqwest::header::HOST;
use serde_json::Value;

async fn check_health(port: u16) -> anyhow::Result<Output> {
    Ok(tokio::process::Command::new(resolve_acpc_host_bin())
        .args(["--check-health", &port.to_string()])
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .output()
        .await?)
}

fn log_entries(path: &Path) -> anyhow::Result<Vec<Value>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect()
}

#[tokio::test]
async fn anyone_can_ask_whether_the_server_is_up() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    for hostname in [HOSTNAME, "127.0.0.1"] {
        let answer = host
            .client
            .get(host.url("/healthz"))
            .header(HOST, hostname)
            .send()
            .await?;
        assert_eq!(answer.status(), StatusCode::OK, "{hostname}");
        assert_eq!(answer.text().await?, "ok");
    }

    let port = host.address().port();
    let checked = check_health(port).await?;
    assert!(checked.status.success(), "{checked:?}");
    host.stop().await?;
    let checked = check_health(port).await?;
    let problem = String::from_utf8_lossy(&checked.stderr);
    assert!(!checked.status.success(), "{problem}");
    assert!(problem.contains("no server answers at"), "{problem}");
    Ok(())
}

#[tokio::test]
async fn the_log_file_tells_what_the_server_did() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let log = root.path().join("server.jsonl");
    let host = fixture
        .start_with(&["--log-file".to_owned(), log.display().to_string()])
        .await?;
    for _ in 0..3 {
        fixture.smtp.refuse_next_mail();
    }
    otp_request(&host, EMAIL, &[]).await?;
    let mut unsent = None;
    for _ in 0..450 {
        unsent = log_entries(&log)?
            .into_iter()
            .find(|entry| entry["level"] == "error");
        if unsent.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let unsent = unsent.expect("the mail that was not sent is in the log");
    assert!(
        unsent["event"]
            .as_str()
            .is_some_and(|event| event.contains(EMAIL))
    );
    host.stop_as_an_operator().await?;
    let events = log_entries(&log)?
        .iter()
        .map(|entry| entry["event"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(events.first().map(String::as_str), Some("listening"));
    if cfg!(unix) {
        assert_eq!(events.last().map(String::as_str), Some("stopped"));
    }
    assert!(!std::fs::read_to_string(&log)?.contains(SMTP_PASSWORD));
    Ok(())
}

#[tokio::test]
async fn a_log_file_that_cannot_be_written_is_named() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let output = tokio::process::Command::new(resolve_acpc_host_bin())
        .args(["--auth-config", "auth.json", "--log-file"])
        .arg(root.path())
        .output()
        .await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    assert!(
        problem.contains(&root.path().display().to_string()) && problem.contains("log file"),
        "{problem}"
    );
    Ok(())
}
