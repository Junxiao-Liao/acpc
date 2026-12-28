use std::net::{Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use acpc_e2e::hosted_support::{
    EMAIL, SMTP_PASSWORD, SMTP_USER, SmtpServer, extract_otp, raw_request_at,
};
use acpc_e2e::resolve_acpc_host_bin;
use anyhow::{Context, ensure};
use reqwest::StatusCode;
use serde_json::{Value, json};

use super::fake_machine::{BROKEN, FakeMachine};

const HOST: &str = "acpc.example.test";
const MAIL_KEY: &str = "made-up-mail-key";
const TUNNEL_TOKEN: &str = "made-up-tunnel-token";
const KEEP_EVERYTHING: [&str; 6] = ["", "", "", "", "", ""];

fn succeeded(output: &Output) -> anyhow::Result<String> {
    let (said, problem) = (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr),
    );
    ensure!(output.status.success(), "{said}\n{problem}");
    Ok(said)
}

fn read_json(path: &Path) -> anyhow::Result<Value> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

fn free_port() -> anyhow::Result<u16> {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}

fn backups(server: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut backups: Vec<_> = std::fs::read_dir(server.join("backups"))?
        .map(|entry| Ok(entry?.path()))
        .collect::<std::io::Result<_>>()?;
    backups.retain(|path| path.extension().is_some_and(|ending| ending == "gz"));
    backups.sort();
    Ok(backups)
}

async fn page(port: u16) -> anyhow::Result<String> {
    let answer = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/"))
        .header("Host", HOST)
        .send()
        .await?;
    Ok(answer.text().await?)
}

async fn server_report(port: u16, smtp: &mut SmtpServer) -> anyhow::Result<Value> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let headers = [("Host", HOST), ("X-ACPC-Client", "native")];
    let ask = async |path: &str, body: Value| {
        raw_request_at(address, "POST", path, &headers, Some(&body)).await
    };
    let asked = ask("/api/auth/otp/request", json!({"email":EMAIL})).await?;
    ensure!(asked.status == StatusCode::ACCEPTED, "{:?}", asked.body);
    let code = extract_otp(&smtp.next_delivery().await?.data)?;
    let verified = ask("/api/auth/otp/verify", json!({"email":EMAIL,"code":code})).await?;
    let token = verified.body.context("an answer")?["token"].clone();
    let bearer = format!("Bearer {}", token.as_str().context("a token")?);
    let headers = [("Host", HOST), ("Authorization", bearer.as_str())];
    let report = raw_request_at(address, "GET", "/api/admin/server", &headers, None).await?;
    report.body.context("a report")
}

fn send_mail_over(smtp: &SmtpServer, server: &Path) -> anyhow::Result<()> {
    let auth = server.join("auth.json");
    let mut settings = read_json(&auth)?;
    settings["delivery"] = json!({
        "kind":"smtp",
        "hostname":"localhost",
        "port":smtp.port,
        "username_env":"MAIL_USER",
        "password_env":"MAIL_PASSWORD",
        "ca_certificate":smtp.certificate,
    });
    std::fs::write(&auth, settings.to_string())?;
    let secrets = server.join("secrets.env");
    let text = std::fs::read_to_string(&secrets)?;
    let more = format!("MAIL_USER={SMTP_USER}\nMAIL_PASSWORD={SMTP_PASSWORD}\n");
    Ok(std::fs::write(&secrets, text + &more)?)
}

#[tokio::test]
async fn a_server_is_set_up_updated_and_restored() -> anyhow::Result<()> {
    let machine = FakeMachine::start().await?;
    let mut smtp = SmtpServer::start(machine.home()).await?;
    let (first, server) = (resolve_acpc_host_bin(), machine.server());
    let port = free_port()?;
    let port_text = port.to_string();
    let set_up = ["--setup", "--port", port_text.as_str()];

    let refused = machine.run(&first, &set_up, &[]).await?;
    let problem = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!refused.status.success());
    assert!(
        problem.contains("sudo loginctl enable-linger tester"),
        "{problem}"
    );
    machine.stay_after_sign_out(true)?;

    let answers = [
        "not an address",
        HOST,
        EMAIL,
        "",
        MAIL_KEY,
        TUNNEL_TOKEN,
        "lh, unknown",
        "lh opencode",
        "n",
    ];
    let said = succeeded(&machine.run(&first, &set_up, &answers).await?)?;
    assert!(said.contains(&format!("http://127.0.0.1:{port}")), "{said}");
    assert!(!said.contains(MAIL_KEY) && !said.contains(TUNNEL_TOKEN));
    let auth = read_json(&server.join("auth.json"))?;
    assert_eq!(auth["public_origin"], format!("https://{HOST}"));
    assert_eq!(auth["sender"], format!("codes@{HOST}"));
    let agents = read_json(&server.join("agents.json"))?;
    assert_eq!(agents["harnesses"], json!(["lh", "opencode"]));
    for name in ["secrets.env", "tunnel-token", "auth.json"] {
        let mode = std::fs::metadata(server.join(name))?.permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
    assert!(page(port).await?.contains("web app"));

    let secrets = std::fs::read_to_string(server.join("secrets.env"))?;
    send_mail_over(&smtp, &server)?;
    let program = server.join("programs/acpc-host");
    let again = machine
        .run(&program, &["--setup"], &KEEP_EVERYTHING)
        .await?;
    succeeded(&again)?;
    let test_mail = smtp.next_delivery().await?;
    assert_eq!(test_mail.recipient.as_deref(), Some(EMAIL));
    let kept = std::fs::read_to_string(server.join("secrets.env"))?;
    assert!(secrets.lines().all(|line| kept.contains(line)));

    let report = server_report(port, &mut smtp).await?;
    assert!(report["last_backup_at"].as_u64() > Some(0), "{report}");
    let parts = report["parts"].as_array().context("parts")?;
    assert!(
        parts.iter().any(|part| part["name"] == "backups"),
        "{report}"
    );

    let updated = machine.run(&program, &["--update"], &[]).await?;
    assert!(succeeded(&updated)?.contains("Updated to 9.9.8"));
    assert!(page(port).await?.contains("web app 9.9.8"));
    assert!(!server.join("programs-before").exists());

    machine.publish(BROKEN);

    let settings = std::fs::read(server.join("agents.json"))?;
    let undone = machine.run(&program, &["--update"], &[]).await?;
    let problem = String::from_utf8_lossy(&undone.stderr).into_owned();
    assert!(!undone.status.success());
    assert!(problem.contains(BROKEN), "{problem}");
    assert!(page(port).await?.contains("web app 9.9.8"));

    let backup = backups(&server)?.pop().context("a backup")?;
    let mode = std::fs::metadata(&backup)?.permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    std::fs::write(server.join("agents.json"), "{}")?;
    let backup = backup.display().to_string();
    let restored = machine.run(&program, &["--restore", &backup], &[]).await?;
    assert!(succeeded(&restored)?.contains("Kept what was there"));
    assert_eq!(std::fs::read(server.join("agents.json"))?, settings);
    server_report(port, &mut smtp).await?;

    std::fs::remove_dir_all(server.join("data"))?;
    let restored = machine.run(&program, &["--restore", &backup], &[]).await?;
    assert!(!succeeded(&restored)?.contains("Kept what was there"));
    server_report(port, &mut smtp).await?;
    Ok(())
}
