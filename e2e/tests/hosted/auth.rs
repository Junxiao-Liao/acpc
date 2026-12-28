use acpc_e2e::hosted_support::{
    ADMIN, HostedFixture, HostedHost, NAME, ORIGIN, PASSWORD, RawResponse, SECOND_NAME,
    native_auth, post_sign_in,
};
use anyhow::Context;
use reqwest::{Method, StatusCode};
use serde_json::json;
use tempfile::TempDir;

const BROWSER: &[(&str, &str)] = &[("Origin", ORIGIN)];
const BROWSER_NATIVE: &[(&str, &str)] = &[("Origin", ORIGIN), ("X-ACPC-Client", "native")];
const NATIVE: &[(&str, &str)] = &[("X-ACPC-Client", "native")];
const THIRTY_DAYS_IN_SECONDS: u64 = 2_592_000;
const NEW_PASSWORD: &str = "another-long-password";

async fn boot(root: &TempDir) -> anyhow::Result<(HostedFixture, HostedHost)> {
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    native_auth(&host, NAME).await?;
    Ok((fixture, host))
}

fn assert_cookie_flags(cookie: &str, max_age: u64) {
    assert!(cookie.starts_with("__Host-acpc="), "{cookie}");
    let parts: Vec<&str> = cookie.split(';').map(str::trim).collect();
    for expected in ["Path=/", "Secure", "HttpOnly", "SameSite=Lax"] {
        assert!(parts.contains(&expected), "{cookie} missing {expected}");
    }
    let max_age = format!("Max-Age={max_age}");
    assert!(
        parts.contains(&max_age.as_str()),
        "{cookie} missing {max_age}"
    );
}

fn cookie_value(cookie: &str) -> &str {
    cookie
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('=').map(|(_, value)| value))
        .unwrap_or("")
}

async fn session_status(host: &HostedHost, token: &str) -> anyhow::Result<StatusCode> {
    let session = host.api_json(Method::GET, "/api/auth/session", token, None);
    Ok(session.await?.0)
}

fn token_in(answer: &RawResponse) -> anyhow::Result<String> {
    let body = answer.body.as_ref().context("an answer")?;
    Ok(body["token"].as_str().context("a token")?.to_owned())
}

#[tokio::test]
async fn a_browser_signs_in_with_name_and_password_and_gets_a_cookie() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    let wrong = post_sign_in(&host, NAME, "not-the-password", BROWSER).await?;
    let unknown = post_sign_in(&host, "nobody", PASSWORD, BROWSER).await?;
    let nonsense = post_sign_in(&host, "no name!", PASSWORD, BROWSER).await?;
    for refused in [&wrong, &unknown, &nonsense] {
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert_eq!(refused.body, wrong.body);
        assert!(refused.header("set-cookie").is_none());
    }
    let signed_in = post_sign_in(&host, " Allowed ", PASSWORD, BROWSER_NATIVE).await?;
    assert_eq!(signed_in.status, StatusCode::OK);
    assert_eq!(signed_in.body, Some(json!({"name":NAME})));
    let cookie = signed_in.header("set-cookie").unwrap_or("").to_owned();
    assert_cookie_flags(&cookie, THIRTY_DAYS_IN_SECONDS);

    let cookie_header = format!("__Host-acpc={}", cookie_value(&cookie));
    let session_headers = [("Cookie", cookie_header.as_str()), ("Origin", ORIGIN)];
    let ask = async |method: &str, path: &str, headers: &[(&str, &str)]| {
        host.raw_request(method, path, headers, None).await
    };
    let session = ask("GET", "/api/auth/session", &session_headers).await?;
    assert_eq!(session.body, Some(json!({"name":NAME})));
    let [cookie_part, origin_part] = session_headers;
    let conflicting = [
        cookie_part,
        origin_part,
        ("Authorization", "Bearer invalid"),
    ];
    let conflict = ask("GET", "/api/auth/session", &conflicting).await?;
    assert_eq!(conflict.status, StatusCode::UNAUTHORIZED);
    let logout = ask("POST", "/api/auth/logout", &session_headers).await?;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert_cookie_flags(logout.header("set-cookie").unwrap_or(""), 0);
    let ended = ask("GET", "/api/auth/session", &session_headers).await?;
    assert_eq!(ended.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_new_password_ends_every_other_sign_in() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (fixture, host) = boot(&root).await?;
    let other = native_auth(&host, NAME).await?;
    let bystander = native_auth(&host, SECOND_NAME).await?;
    let this = native_auth(&host, NAME).await?;
    let bearer = format!("Bearer {this}");
    let headers = [
        ("Authorization", bearer.as_str()),
        ("X-ACPC-Client", "native"),
    ];
    let change = async |current: &str, new: &str| {
        let body = json!({"current":current,"new":new});
        host.raw_request("POST", "/api/auth/password", &headers, Some(&body))
            .await
    };
    let wrong = change("not-the-password", NEW_PASSWORD).await?;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(
        change(PASSWORD, "short").await?.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(session_status(&host, &this).await?, StatusCode::OK);

    let changed = change(PASSWORD, NEW_PASSWORD).await?;
    assert_eq!(changed.status, StatusCode::OK);
    let renewed = token_in(&changed)?;
    let expected = [
        (&renewed, StatusCode::OK),
        (&bystander, StatusCode::OK),
        (&this, StatusCode::UNAUTHORIZED),
        (&other, StatusCode::UNAUTHORIZED),
    ];
    for (token, status) in expected {
        assert_eq!(session_status(&host, token).await?, status);
    }
    let old = post_sign_in(&host, NAME, PASSWORD, NATIVE).await?;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(session_status(&host, &renewed).await?, StatusCode::OK);
    let new = post_sign_in(&host, NAME, NEW_PASSWORD, NATIVE).await?;
    assert_eq!(new.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn guessing_the_password_of_one_name_is_stopped() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    for _ in 0..20 {
        let refused = post_sign_in(&host, NAME, "not-the-password", BROWSER).await?;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    }
    let stopped = post_sign_in(&host, NAME, PASSWORD, BROWSER).await?;
    assert_eq!(stopped.status, StatusCode::TOO_MANY_REQUESTS);
    let admin = post_sign_in(&host, ADMIN, PASSWORD, BROWSER).await?;
    assert_eq!(admin.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn invalid_origin_and_host_are_prevalidated() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    let prevalidate = host
        .raw_request(
            "POST",
            "/api/auth/sign-in",
            &[("Origin", "https://invalid.test")],
            Some(&json!({"name":NAME,"password":PASSWORD})),
        )
        .await?;
    assert_eq!(prevalidate.status, StatusCode::FORBIDDEN);
    let hostile_host = format!("localhost:{}", host.address().port());
    let hostile = host
        .raw_request(
            "GET",
            "/api/auth/session",
            &[("Host", hostile_host.as_str())],
            None,
        )
        .await?;
    assert_eq!(hostile.status, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn unauthenticated_sessions_endpoint_is_not_found() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    let response = host
        .raw_request(
            "POST",
            "/api/sessions",
            &[],
            Some(&json!({"harness":"none","workspace":"."})),
        )
        .await?;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn no_password_is_written_in_readable_form() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    host.stop_as_an_operator().await?;
    for entry in std::fs::read_dir(root.path())? {
        let path = entry?.path();
        if path.is_file() {
            let text = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
            assert!(!text.contains(PASSWORD), "{}", path.display());
        }
    }
    Ok(())
}
