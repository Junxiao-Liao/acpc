use super::super::support::*;
use super::keys_models_and_updates::{FOR_EVERYBODY, wait_for_harness};

const LONGEST_DOWNLOAD: Duration = Duration::from_secs(600);

#[tokio::test]
#[ignore = "downloads the real harnesses and needs rootless Podman"]
async fn real_harnesses_are_downloaded_and_name_their_models() -> anyhow::Result<()> {
    let directory = acpc_e2e::temporary_folder()?;
    let folder =
        acpc_e2e::hosted_support::cloud_runtime::private_folder(&directory.path().join("agents"))?;
    let without_key_check = directory.path().join("harness-list.json");
    let provider = |name: &str, origin: &str| json!({"name":name,"origins":[origin]});
    std::fs::write(
        &without_key_check,
        json!({"providers":{
            "openrouter":provider("OpenRouter", "https://openrouter.ai"),
            "gemini":provider("Gemini", "https://generativelanguage.googleapis.com"),
        }})
        .to_string(),
    )?;
    let settings = directory.path().join("agents.json");
    std::fs::write(
        &settings,
        json!({
            "folder":folder,
            "harnesses":["lh","opencode","agy"],
            "harness_list":without_key_check,
        })
        .to_string(),
    )?;
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let config = directory.path().join("hosted-auth.json");
    let mut auth: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    auth["admin"] = json!(EMAIL);
    std::fs::write(&config, auth.to_string())?;
    let host = fixture.start(&settings).await?;
    let admin = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    for provider in ["openrouter", "gemini"] {
        let path = format!("{FOR_EVERYBODY}/keys/{provider}");
        let key = json!({"key":"not-a-real-key"});
        let (status, answer) = host
            .api_json(Method::PUT, &path, &admin, Some(&key))
            .await?;
        ensure!(status.is_success(), "{answer}");
    }
    for harness in ["lh", "opencode", "agy"] {
        let ready = wait_for_harness(&host, &admin, harness, LONGEST_DOWNLOAD).await?;
        let models = ready["models"].as_array().map_or(0, Vec::len);
        ensure!(models > 0, "{harness}: {}", ready["failure"]);
    }
    Ok(())
}
