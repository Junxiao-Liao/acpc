use super::support::*;

pub fn json_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => {
            value.as_i64() != Some(0) && value.as_u64() != Some(0) && value.as_f64() != Some(0.0)
        }
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(value)) => !value.is_empty(),
        Some(Value::Object(value)) => !value.is_empty(),
    }
}

async fn wait_for_form_attention(
    host: &CloudHost,
    token: &str,
    work: &str,
) -> anyhow::Result<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut form_id = None;
    let mut last_attention = Value::Null;
    while Instant::now() < deadline {
        let (status, attention) = host
            .api_json(Method::GET, "/api/attention", token, None)
            .await?;
        ensure!(status == StatusCode::OK, "{status} {attention}");
        last_attention = attention.clone();
        if let Some(forms) = attention.as_array().map(|items| {
            items
                .iter()
                .filter(|item| {
                    item.get("kind") == Some(&json!("work"))
                        && item.get("id") == Some(&json!(work))
                        && item.get("type") == Some(&json!("form"))
                })
                .collect::<Vec<_>>()
        }) && let Some(form) = forms.first()
        {
            form_id = form
                .get("decision_id")
                .and_then(Value::as_str)
                .filter(|decision| !decision.is_empty())
                .map(str::to_owned);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    form_id.context(format!("form attention missing: {last_attention}"))
}

#[tokio::test]
async fn cloud_work_form_live_notifications_are_owner_scoped() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let mut owner_live = host.open_sse("/api/live/changes", &token).await?;
    let mut foreign_live = host.open_sse("/api/live/changes", &foreign).await?;
    for reader in [&mut owner_live, &mut foreign_live] {
        let data = expect_sse_data(reader, "live_changed", SSE_WINDOW).await?;
        ensure!(data == json!({}), "{data}");
    }
    let (status, created) = host
        .api_json(
            Method::POST,
            "/api/works",
            &token,
            Some(&json!({"title":"forms work"})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {created}");
    let work = id_text(&created)?;
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    foreign_live
        .expect_idle(Duration::from_millis(150))
        .await
        .context("foreign owner received work live notification")?;
    let (status, accepted) = host
        .api_json(
            Method::POST,
            &format!("/api/works/{work}/prompts"),
            &token,
            Some(&json!({"text":"form please"})),
        )
        .await?;
    ensure!(status == StatusCode::ACCEPTED, "{status} {accepted}");
    let form_id = wait_for_form_attention(host, &token, &work).await?;
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    let form_path = format!("/api/works/{work}/forms/{form_id}");
    let (status, form) = host.api_json(Method::GET, &form_path, &token, None).await?;
    ensure!(
        status == StatusCode::OK && json_truthy(form.get("fields")),
        "{status} {form}"
    );
    let (status, response) = host
        .api_json(Method::GET, &form_path, &foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, resolved) = host
        .api_json(
            Method::POST,
            &form_path,
            &token,
            Some(&json!({"action":"accept","content":{"choice":"one"}})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && resolved.get("status") == Some(&json!("resolved")),
        "{status} {resolved}"
    );
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    let (status, closed) = host
        .api_json(Method::DELETE, &format!("/api/works/{work}"), &token, None)
        .await?;
    ensure!(status == StatusCode::NO_CONTENT, "{status} {closed}");
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    Ok(())
}
