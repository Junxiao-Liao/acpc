use super::support::*;

fn assert_initial_controls(controls: &Value) -> anyhow::Result<()> {
    let model_items = controls
        .get("models")
        .and_then(Value::as_array)
        .context("secret models missing")?;
    let mut models = Vec::new();
    for item in model_items {
        models.push(
            item.get("id")
                .and_then(Value::as_str)
                .context("secret model id missing")?,
        );
    }
    ensure!(models == ["alpha-fast", "beta-deep", "tiny"], "{controls}");
    ensure!(
        controls.get("current_model") == Some(&json!("alpha-fast")),
        "{controls}"
    );
    let thought = controls
        .get("config_options")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("category") == Some(&json!("thought_level")))
        })
        .context("thought-level control missing")?;
    ensure!(
        thought
            .get("kind")
            .and_then(|kind| kind.get("current_value"))
            == Some(&json!("medium")),
        "{controls}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_secret_chat_controls_are_live_and_owner_scoped() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let (status, secret) = host
        .api_json(Method::POST, "/api/secret-chats", &token, None)
        .await?;
    ensure!(
        status == StatusCode::CREATED
            && secret
                .get("expires_at_ms")
                .and_then(Value::as_i64)
                .is_some(),
        "{status} {secret}"
    );
    let secret_id = id_text(&secret)?;
    let base = format!("/api/secret-chats/{secret_id}");
    let (status, secret_status) = host
        .api_json(Method::GET, &format!("{base}/status"), &token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && secret_status.get("expires_at_ms") == secret.get("expires_at_ms"),
        "{status} {secret_status}"
    );
    let (status, controls) = host
        .api_json(Method::GET, &format!("{base}/controls"), &token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {controls}");
    assert_initial_controls(&controls)?;
    let (status, response) = host
        .api_json(Method::GET, &format!("{base}/controls"), &foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, searched) = host
        .api_json(Method::GET, &format!("{base}/models?q=beta"), &token, None)
        .await?;
    let match_items = searched
        .get("matches")
        .and_then(Value::as_array)
        .context("secret model matches missing")?;
    let mut matches = Vec::new();
    for item in match_items {
        matches.push(
            item.get("id")
                .and_then(Value::as_str)
                .context("secret model match id missing")?,
        );
    }
    ensure!(
        status == StatusCode::OK && matches == ["beta-deep"],
        "{status} {searched}"
    );
    for (suffix, body, key) in [
        ("model", json!({"model_id":"beta-deep"}), "model_id"),
        ("effort", json!({"thought_level":"high"}), "thought_level"),
        ("mode", json!({"mode_id":"manual"}), "mode_id"),
    ] {
        let (status, result) = host
            .api_json(
                Method::POST,
                &format!("{base}/{suffix}"),
                &token,
                Some(&body),
            )
            .await?;
        let expected = body.get(key).cloned().unwrap_or(Value::Null);
        ensure!(
            status == StatusCode::OK && result.get(key) == Some(&expected),
            "{suffix}: {status} {result}"
        );
    }
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("{base}/model"),
            &foreign,
            Some(&json!({"model_id":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    Ok(())
}
