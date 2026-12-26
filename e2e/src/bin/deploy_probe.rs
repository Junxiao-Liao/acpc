use std::time::{Duration, Instant};

use anyhow::ensure;
use reqwest::header::{HOST, ORIGIN};
use reqwest::{Client, StatusCode};

async fn status(client: &Client, host: &str, origin: Option<&str>) -> anyhow::Result<StatusCode> {
    let mut request = client
        .get("http://127.0.0.1:8080/api/cloud/chats")
        .header(HOST, host);
    if let Some(origin) = origin {
        request = request.header(ORIGIN, origin);
    }
    let response = request.send().await?;
    Ok(response.status())
}

async fn probe() -> anyhow::Result<()> {
    let client = Client::builder()
        .no_proxy()
        .tls_certs_only([])
        .timeout(Duration::from_secs(5))
        .build()?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let statuses = loop {
        let attempt = async {
            Ok::<_, anyhow::Error>([
                status(&client, "acpc.example.com", None).await?,
                status(
                    &client,
                    "acpc.example.com",
                    Some("https://other.example.com"),
                )
                .await?,
                status(&client, "other.example.com", None).await?,
            ])
        };
        match attempt.await {
            Ok(statuses) => break statuses,
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(error);
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    };
    ensure!(statuses[0] == StatusCode::UNAUTHORIZED, "{statuses:?}");
    ensure!(statuses[1] == StatusCode::FORBIDDEN, "{statuses:?}");
    ensure!(statuses[2] == StatusCode::BAD_REQUEST, "{statuses:?}");
    Ok(())
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    probe().await
}
