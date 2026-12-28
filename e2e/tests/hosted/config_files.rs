use acpc_e2e::failure_details::ShownAsyncCommand;
use std::path::Path;

use acpc_e2e::hosted_support::HostedFixture;
use acpc_e2e::resolve_acpc_host_bin;
use serde_json::{Value, json};

fn changed(valid: &Value, field: &str, value: Value) -> Value {
    let mut config = valid.clone();
    config[field] = value;
    config
}

async fn assert_refused(
    option: &str,
    config: &Path,
    settings: &Value,
    expected: &str,
) -> anyhow::Result<()> {
    std::fs::write(config, serde_json::to_vec(settings)?)?;
    let output = tokio::process::Command::new(resolve_acpc_host_bin())
        .arg(option)
        .arg(config)
        .env_remove("ACPC_E2E_SIGNING_KEY")
        .shown_output()
        .await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    assert!(problem.contains(expected), "{expected}: {problem}");
    assert!(!problem.contains("7061990"), "{problem}");
    Ok(())
}

#[tokio::test]
async fn a_wrong_sign_in_config_names_the_field_and_never_its_value() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let _fixture = HostedFixture::auth(root.path()).await?;
    let config = root.path().join("hosted-auth.json");
    let valid: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    for (field, value, expected) in [
        (
            "admin",
            json!({"name":"no name!","password_hash":valid["admin"]["password_hash"]}),
            "admin.name: a name has up to 64",
        ),
        (
            "admin",
            json!({"name":"anna","password_hash":"7061990"}),
            "admin.password_hash: must be what acpc-host --hash-password prints",
        ),
        (
            "cloud_database",
            Value::Null,
            "signing_key_env: the environment variable named here is not set",
        ),
        (
            "public_origin",
            json!("http://example.test"),
            "public_origin: must be an https address",
        ),
        (
            "signing_key_env",
            json!(7_061_990),
            "signing_key_env: expected a string",
        ),
        ("allowlist", json!([]), "unknown field `allowlist`"),
    ] {
        let settings = changed(&valid, field, value);
        assert_refused("--auth-config", &config, &settings, expected).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_wrong_runtime_config_names_the_field() -> anyhow::Result<()> {
    use acpc_e2e::hosted_support::cloud_runtime::write_runtime_fixture;

    let root = acpc_e2e::temporary_folder()?;
    let config = write_runtime_fixture(root.path(), true, false)?;
    let valid: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    let with_alpha = |field: &str, value: Value| {
        let mut harnesses = valid["own_harnesses"].clone();
        harnesses["alpha"][field] = value;
        harnesses
    };
    let mut models = valid["own_harnesses"]["alpha"]["models"].clone();
    models["alpha-fast"]["reserve_tokens"] = json!(9_000);
    for (field, value, expected) in [
        (
            "folder",
            json!("/"),
            "folder: must be the real absolute path of a folder with mode 700",
        ),
        ("harnesses", json!(["nobody"]), "harness not known: nobody"),
        (
            "own_harnesses",
            with_alpha("image", json!("latest")),
            "own_harnesses.alpha.image: must be sha256:",
        ),
        (
            "own_harnesses",
            with_alpha("args", json!(["x".repeat(40_000), "a\0b"])),
            "own_harnesses.alpha.args[1]: must not contain a NUL character",
        ),
        (
            "default_harness",
            json!("gamma"),
            "default_harness: is not one of the harnesses",
        ),
        (
            "own_harnesses",
            with_alpha("default_model", json!("gone")),
            "own_harnesses.alpha.default_model: is not one of the models",
        ),
        (
            "own_harnesses",
            with_alpha("models", models),
            "own_harnesses.alpha.models.alpha-fast.reserve_tokens: must be smaller than context_tokens",
        ),
    ] {
        let settings = changed(&valid, field, value);
        assert_refused("--check-agents-config", &config, &settings, expected).await?;
    }
    Ok(())
}
