use std::io::BufRead;
use std::path::PathBuf;

use anyhow::Context;
use serde_json::{Value, json};

pub const SIGN_IN_FILE: &str = "sign-in.json";
pub const CODE_FROM_THE_PAGE: &str = "code-from-the-page";

fn file() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("MOCK_HOME").context("home folder")?;
    Ok(PathBuf::from(home).join(SIGN_IN_FILE))
}

pub fn saved() -> anyhow::Result<Value> {
    Ok(serde_json::from_slice(&std::fs::read(file()?)?)?)
}

pub fn saved_token(name: &str) -> String {
    saved()
        .ok()
        .and_then(|saved| Some(saved.get(name)?.as_str()?.to_owned()))
        .unwrap_or_default()
}

pub fn client() -> anyhow::Result<reqwest::Client> {
    let trusted = std::fs::read(std::env::var("SSL_CERT_FILE")?)?;
    Ok(reqwest::Client::builder()
        .add_root_certificate(reqwest::Certificate::from_pem(&trusted)?)
        .build()?)
}

async fn ask(address: &str, body: String) -> anyhow::Result<Value> {
    let answer = client()?.post(address).body(body).send().await?;
    let status = answer.status();
    let text = answer.text().await?;
    anyhow::ensure!(status.is_success(), "{status} {text}");
    Ok(serde_json::from_str(&text)?)
}

pub async fn sign_in(
    address: &str,
    input: &mut impl BufRead,
    show: impl Fn(&str),
) -> anyhow::Result<()> {
    show("Open https://sign-in.example.com/start?state=1 to sign in");
    show("Then paste the code:");
    let mut code = String::new();
    input.read_line(&mut code)?;
    let mut answer = ask(
        address,
        format!("code={}&grant_type=authorization_code", code.trim()),
    )
    .await?;
    if let Some(answer) = answer.as_object_mut() {
        answer.insert("address".to_owned(), json!(address));
    }
    std::fs::write(file()?, answer.to_string())?;
    Ok(())
}

pub async fn renew() -> anyhow::Result<String> {
    let body = format!(
        "refresh_token={}&grant_type=refresh_token",
        saved_token("refresh_token")
    );
    Ok(ask(&saved_token("address"), body).await?.to_string())
}
