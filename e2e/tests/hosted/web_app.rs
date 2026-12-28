use acpc_e2e::failure_details::ShownAsyncCommand;
use std::path::Path;

use acpc_e2e::deploy_support::{WEB_PAGE, WEB_SCRIPT, write_web_app};
use acpc_e2e::hosted_support::{HostedFixture, HostedHost, NAME, native_auth};
use acpc_e2e::resolve_acpc_host_bin;
use reqwest::header::{CACHE_CONTROL, CONTENT_TYPE, HOST};
use reqwest::{Response, StatusCode};

fn web_app_args(folder: &Path) -> [String; 2] {
    ["--web-app".to_owned(), folder.display().to_string()]
}

async fn get(host: &HostedHost, path: &str) -> anyhow::Result<Response> {
    Ok(host.client.get(host.url(path)).send().await?)
}

fn header(response: &Response, name: impl reqwest::header::AsHeaderName) -> &str {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_server_gives_the_web_app_and_its_api_at_one_address() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let folder = root.path().join("web-app");
    write_web_app(&folder)?;
    let host = fixture.start_with(&web_app_args(&folder)).await?;

    let page = get(&host, "/").await?;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(header(&page, CONTENT_TYPE).starts_with("text/html"));
    assert_eq!(header(&page, CACHE_CONTROL), "no-cache");
    assert_eq!(header(&page, "x-content-type-options"), "nosniff");
    assert_eq!(header(&page, "referrer-policy"), "no-referrer");
    assert!(header(&page, "content-security-policy").contains("frame-ancestors 'none'"));
    assert_eq!(page.text().await?, WEB_PAGE);

    let script = get(&host, "/assets/index-1a2b.js").await?;
    assert_eq!(script.status(), StatusCode::OK);
    assert!(header(&script, CONTENT_TYPE).contains("javascript"));
    assert!(header(&script, CACHE_CONTROL).contains("immutable"));
    assert_eq!(script.text().await?, WEB_SCRIPT);

    let gone = get(&host, "/assets/index-0000.js").await?;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    assert_eq!(header(&gone, CACHE_CONTROL), "no-cache");
    for outside in ["/../hosted-auth.json", "/%2e%2e/hosted-auth.json"] {
        let answer = host.raw_request("GET", outside, &[], None).await?;
        assert_ne!(answer.status, StatusCode::OK, "{outside}");
    }

    let session = get(&host, "/api/auth/session").await?;
    assert_eq!(session.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(header(&session, CACHE_CONTROL), "no-store");
    let token = native_auth(&host, NAME).await?;
    let (status, _) = host
        .api_json(reqwest::Method::GET, "/api/auth/session", &token, None)
        .await?;
    assert_eq!(status, StatusCode::OK);

    let elsewhere = host
        .client
        .get(host.url("/"))
        .header(HOST, "other.example.test")
        .send()
        .await?;
    assert_eq!(elsewhere.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn without_the_web_app_the_server_has_no_pages() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    assert_eq!(get(&host, "/").await?.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn a_folder_without_the_web_app_is_named() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let folder = root.path().join("empty");
    std::fs::create_dir(&folder)?;
    let output = tokio::process::Command::new(resolve_acpc_host_bin())
        .args(["--auth-config", "auth.json"])
        .args(web_app_args(&folder))
        .shown_output()
        .await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    assert!(
        problem.contains(&folder.display().to_string()) && problem.contains("index.html"),
        "{problem}"
    );
    Ok(())
}
