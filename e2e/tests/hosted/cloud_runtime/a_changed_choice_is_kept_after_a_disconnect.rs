use super::support::*;

async fn wait_for_slow_change(boot: &CloudBoot, value: &str) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if read_text_or_empty(&boot.runtime_dir.join("slow-changes.txt"))
            .lines()
            .any(|chosen| chosen == value)
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    anyhow::bail!("the agent was not asked for {value}")
}

async fn listed_controls(boot: &CloudBoot, work: &str) -> anyhow::Result<String> {
    let (status, works) = boot
        .host
        .api_json(Method::GET, "/api/works", &boot.token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {works}");
    works
        .as_array()
        .and_then(|works| works.iter().find(|entry| entry["id"] == json!(work)))
        .map(|entry| entry["controls"].to_string())
        .context("the work is not listed")
}

#[tokio::test]
async fn a_changed_choice_is_kept_after_a_disconnect() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (status, created) = boot
        .host
        .api_json(
            Method::POST,
            "/api/works",
            &boot.token,
            Some(&json!({"title":"left work"})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {created}");
    let work = id_text(&created)?;
    std::fs::write(boot.runtime_dir.join("slow-changes.txt"), "")?;
    for (control, body, chosen, shown) in [
        (
            "model",
            json!({"model_id":"beta-deep"}),
            "beta-deep",
            r#""current_model":"beta-deep""#,
        ),
        (
            "effort",
            json!({"thought_level":"high"}),
            "high",
            r#""current_value":"high""#,
        ),
    ] {
        let body = body.to_string();
        let mut client = tokio::net::TcpStream::connect(boot.host.address()).await?;
        client
            .write_all(
                format!(
                    "POST /api/works/{work}/{control} HTTP/1.1\r\nHost: acpc.example.test\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    boot.token,
                    body.len()
                )
                .as_bytes(),
            )
            .await?;
        wait_for_slow_change(&boot, chosen).await?;
        drop(client);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut listed = listed_controls(&boot, &work).await?;
        while !listed.contains(shown) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
            listed = listed_controls(&boot, &work).await?;
        }
        ensure!(listed.contains(shown), "{control}: {listed}");
    }
    Ok(())
}
