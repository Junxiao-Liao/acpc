use std::process::Stdio;

use acpc_core::private_fs::create_private_dir_all;
use anyhow::ensure;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::process::Command;

use super::programs::{HOST_PROGRAM, Programs};
use super::questions::Question;
use super::services::Services;
use super::settings_files::{RESEND_KEY, SettingsFiles};
use super::strings::{
    ASK_ADDRESS, ASK_ADMIN, ASK_HARNESSES, ASK_MAIL_KEY, ASK_SENDER, ASK_TEST_MAIL, ASK_TUNNEL,
    CHECKING_AGENTS, READY, SENDING_TEST_MAIL, TEST_MAIL_NOT_SENT, TUNNEL_ROUTE,
};
use super::{ServerFolder, ServerSettings, machine, say};
use crate::harnesses::HarnessList;
use crate::hosted_auth::{normalize_email, normalize_origin};

const USUAL_PORT: u16 = 8080;

struct Answers {
    origin: String,
    host: String,
    admin: String,
    sends_test_mail: bool,
}

pub async fn set_up(server: &ServerFolder, port: Option<u16>) -> anyhow::Result<()> {
    machine::check().await?;
    let mut files = SettingsFiles::read(server)?;
    let known = HarnessList::known()?;
    let answers = ask(&mut files, &known)?;
    for folder in [
        server.path().to_owned(),
        server.data(),
        server.agents(),
        server.backups(),
    ] {
        create_private_dir_all(&folder)?;
    }
    files.save(server)?;
    let before = server.settings().await.ok();
    let settings = ServerSettings {
        port: port
            .or_else(|| before.map(|before| before.port))
            .unwrap_or(USUAL_PORT),
        has_tunnel: !files.tunnel_token.is_empty(),
    };
    server.save_settings(settings)?;
    let programs = Programs::in_folder(server.programs())?;
    programs.take_this_program().await?;
    if settings.has_tunnel && !programs.has_tunnel() {
        programs.fetch_tunnel().await?;
    }
    say(&t!(CHECKING_AGENTS));
    let agents = server.agents_config().display().to_string();
    run(server, &files, &["--check-agents-config", &agents]).await?;
    let services = Services::find()?;
    services.install(server, settings).await?;
    services.wait_for_server(settings.port).await?;
    if answers.sends_test_mail {
        send_test_mail(server, &files, &answers.admin).await;
    }
    say(&t!(READY, address = answers.origin, admin = answers.admin));
    if settings.has_tunnel {
        say(&t!(TUNNEL_ROUTE, host = answers.host, port = settings.port));
    }
    Ok(())
}

fn ask(files: &mut SettingsFiles, known: &HarnessList) -> anyhow::Result<Answers> {
    let (origin, host) = Question {
        text: &t!(ASK_ADDRESS),
        usual: files.auth_text("public_origin"),
        is_secret: false,
    }
    .ask(|answer| {
        let host = answer.strip_prefix("https://").unwrap_or(answer);
        normalize_origin(&format!("https://{host}")).ok()
    })?;
    let admin = Question {
        text: &t!(ASK_ADMIN),
        usual: files.auth_text("admin"),
        is_secret: false,
    }
    .ask(normalize_email)?;
    let sender = Question {
        text: &t!(ASK_SENDER),
        usual: files
            .auth_text("sender")
            .or_else(|| Some(format!("codes@{host}"))),
        is_secret: false,
    }
    .ask(normalize_email)?;
    if files.uses_resend() {
        let key = Question {
            text: &t!(ASK_MAIL_KEY),
            usual: files.secrets.get(RESEND_KEY).cloned(),
            is_secret: true,
        }
        .ask(one_word)?;
        files.secrets.insert(RESEND_KEY.to_owned(), key);
    }
    files.tunnel_token = Question {
        text: &t!(ASK_TUNNEL),
        usual: Some(files.tunnel_token.clone()),
        is_secret: true,
    }
    .ask(|answer| {
        if answer.is_empty() {
            Some(String::new())
        } else {
            one_word(answer)
        }
    })?;
    let harnesses = ask_harnesses(files, known)?;
    let sends_test_mail = Question {
        text: &t!(ASK_TEST_MAIL, admin = admin),
        usual: Some("y".to_owned()),
        is_secret: false,
    }
    .ask(|answer| match answer.to_ascii_lowercase().as_str() {
        "y" | "yes" => Some(true),
        "n" | "no" => Some(false),
        _ => None,
    })?;
    files.set_auth("public_origin", json!(origin));
    files.set_auth("admin", json!(admin));
    files.set_auth("sender", json!(sender));
    if let Some(vapid) = files.auth.get_mut("vapid").and_then(Value::as_object_mut) {
        vapid.insert("subject".to_owned(), json!(format!("mailto:{admin}")));
    }
    files.set_agents("harnesses", json!(harnesses));
    Ok(Answers {
        origin,
        host,
        admin,
        sends_test_mail,
    })
}

fn ask_harnesses(files: &SettingsFiles, known: &HarnessList) -> anyhow::Result<Vec<String>> {
    let choice: Vec<String> = known
        .harnesses
        .iter()
        .map(|(id, harness)| format!("{id} {} MB", harness.memory_mb))
        .collect();
    let now: Vec<&str> = files
        .agents
        .get("harnesses")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    Question {
        text: &t!(ASK_HARNESSES, choice = choice.join(", ")),
        usual: Some(now.join(" ")),
        is_secret: false,
    }
    .ask(|answer| {
        let chosen: Vec<String> = answer
            .split([' ', ','])
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        let are_known = chosen
            .iter()
            .all(|name| known.harnesses.contains_key(name) || now.contains(&name.as_str()));
        (!chosen.is_empty() && are_known).then_some(chosen)
    })
}

fn one_word(answer: &str) -> Option<String> {
    let is_word = !answer.is_empty() && answer.bytes().all(|byte| byte.is_ascii_graphic());
    let is_plain = !answer.contains(['"', '\'', '\\', '#']);
    (is_word && is_plain).then(|| answer.to_owned())
}

async fn run(server: &ServerFolder, files: &SettingsFiles, args: &[&str]) -> anyhow::Result<()> {
    let output = Command::new(server.programs().join(HOST_PROGRAM))
        .args(args)
        .envs(&files.secrets)
        .stdin(Stdio::null())
        .output()
        .await?;
    let reason = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), reason.trim().to_owned());
    Ok(())
}

async fn send_test_mail(server: &ServerFolder, files: &SettingsFiles, admin: &str) {
    say(&t!(SENDING_TEST_MAIL, admin = admin));
    let auth = server.auth_config().display().to_string();
    let sent = run(
        server,
        files,
        &["--auth-config", &auth, "--send-test-mail", admin],
    )
    .await;
    if let Err(error) = sent {
        say(&t!(TEST_MAIL_NOT_SENT, reason = format!("{error:#}")));
    }
}
