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
        .output()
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
    let many_and_twice: Vec<String> = (0..300)
        .map(|index| format!("Person{}@example.test", index % 290))
        .collect();
    for (field, value, expected) in [
        (
            "allowlist",
            json!(["one@example.test", "two"]),
            "allowlist[1]: not an e-mail address",
        ),
        (
            "allowlist",
            json!(many_and_twice),
            "signing_key_env: the environment variable named here is not set",
        ),
        ("sender", json!("nobody"), "sender: not an e-mail address"),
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
        (
            "allowed_emails",
            json!([]),
            "unknown field `allowed_emails`",
        ),
    ] {
        let settings = changed(&valid, field, value);
        assert_refused("--auth-config", &config, &settings, expected).await?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_wrong_runtime_config_names_the_field() -> anyhow::Result<()> {
    use acpc_e2e::hosted_support::cloud_runtime::write_runtime_fixture;

    let root = acpc_e2e::temporary_folder()?;
    let config = write_runtime_fixture(root.path(), true, false)?;
    let valid: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    let mut without_model = valid["targets"].clone();
    without_model["beta"]["default_model"] = json!("gone");
    let mut too_small = valid["targets"].clone();
    too_small["alpha"]["models"]["alpha-fast"]["reserve_tokens"] = json!(9_000);
    for (field, value, expected) in [
        ("image", json!("latest"), "image: must be sha256:"),
        (
            "args",
            json!(["x".repeat(40_000), "a\0b"]),
            "args[1]: must not contain a NUL character",
        ),
        (
            "default_target",
            json!("gamma"),
            "default_target: is not one of the targets",
        ),
        (
            "targets",
            without_model,
            "targets.beta.default_model: is not one of the models",
        ),
        (
            "targets",
            too_small,
            "targets.alpha.models.alpha-fast.reserve_tokens: must be smaller than context_tokens",
        ),
    ] {
        let settings = changed(&valid, field, value);
        assert_refused("--check-hosted-runtime", &config, &settings, expected).await?;
    }
    Ok(())
}
