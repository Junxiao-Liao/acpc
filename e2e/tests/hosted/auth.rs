use std::sync::Arc;
use std::time::Duration;

use acpc_e2e::hosted_support::{
    CAPPED_EMAIL, EMAIL, HostedFixture, HostedHost, ORIGIN, RACE_EMAIL, SECOND_EMAIL, SMTP_USER,
    extract_otp, native_auth, otp_request, otp_verify, raw_request_at,
};
use anyhow::{Context, ensure};
use reqwest::StatusCode;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::Barrier;

const BROWSER: &[(&str, &str)] = &[("Origin", ORIGIN)];
const BROWSER_NATIVE: &[(&str, &str)] = &[("Origin", ORIGIN), ("X-ACPC-Client", "native")];
const NATIVE: &[(&str, &str)] = &[("X-ACPC-Client", "native")];
const THIRTY_DAYS_IN_SECONDS: u64 = 2_592_000;

async fn boot(root: &TempDir) -> anyhow::Result<(HostedFixture, HostedHost)> {
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    Ok((fixture, host))
}

fn wrong_code(code: &str) -> &'static str {
    if code == "000000" { "000001" } else { "000000" }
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

async fn request_and_code(
    host: &HostedHost,
    fixture: &mut HostedFixture,
    email: &str,
    headers: &[(&str, &str)],
) -> anyhow::Result<String> {
    otp_request(host, email, headers).await?;
    let delivery = fixture.smtp.next_delivery().await?;
    ensure!(
        delivery.recipient.as_deref() == Some(email),
        "unexpected SMTP recipient {:?}",
        delivery.recipient
    );
    extract_otp(&delivery.data)
}

#[tokio::test]
async fn otp_request_normalizes_email_and_hides_unknown_recipients() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    otp_request(&host, " Allowed@Example.TEST ", BROWSER).await?;
    otp_request(&host, "unknown@example.test", BROWSER).await?;
    otp_request(&host, "not-an-email", BROWSER).await?;
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(EMAIL));
    assert_eq!(delivery.authenticated.as_deref(), Some(SMTP_USER));
    extract_otp(&delivery.data)?;
    assert!(delivery.data.contains("15 minutes"), "{}", delivery.data);
    fixture
        .smtp
        .expect_no_delivery(Duration::from_secs(1))
        .await?;
    Ok(())
}

#[tokio::test]
async fn four_quick_requests_use_one_mail_and_tell_every_address_the_same_wait()
-> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    for email in [EMAIL, "unknown@example.test"] {
        assert_eq!(otp_request(&host, email, BROWSER).await?, 60, "{email}");
        for _ in 0..3 {
            let wait = otp_request(&host, email, BROWSER).await?;
            assert!((50..=60).contains(&wait), "{email}: {wait}");
        }
    }
    for mail in 1..=3 {
        let code = extract_otp(&fixture.smtp.next_delivery().await?.data)?;
        let verified = otp_verify(&host, EMAIL, &code, BROWSER).await?;
        assert_eq!(verified.status, StatusCode::OK, "mail {mail}");
        let wait = otp_request(&host, EMAIL, BROWSER).await?;
        assert_eq!(wait > 60, mail >= 2, "mail {mail}: {wait}");
    }
    fixture
        .smtp
        .expect_no_delivery(Duration::from_secs(1))
        .await?;
    Ok(())
}

#[tokio::test]
async fn a_second_device_gets_its_code_right_after_a_sign_in() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    for headers in [NATIVE, BROWSER] {
        let code = request_and_code(&host, &mut fixture, EMAIL, headers).await?;
        let verified = otp_verify(&host, EMAIL, &code, headers).await?;
        assert_eq!(verified.status, StatusCode::OK);
    }
    Ok(())
}

#[tokio::test]
async fn wrong_code_rejected_then_correct_code_accepted_with_cookie() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    let code = request_and_code(&host, &mut fixture, EMAIL, BROWSER).await?;
    let wrong = otp_verify(&host, EMAIL, wrong_code(&code), BROWSER).await?;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let verified = otp_verify(&host, EMAIL, &code, BROWSER_NATIVE).await?;
    assert_eq!(verified.status, StatusCode::OK);
    assert_eq!(verified.body, Some(json!({"email":EMAIL})));
    let cookie = verified.header("set-cookie").unwrap_or("");
    assert_cookie_flags(cookie, THIRTY_DAYS_IN_SECONDS);
    Ok(())
}

#[tokio::test]
async fn verify_code_is_single_use() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    let code = request_and_code(&host, &mut fixture, EMAIL, BROWSER).await?;
    let first = otp_verify(&host, EMAIL, &code, BROWSER).await?;
    assert_eq!(first.status, StatusCode::OK);
    let reused = otp_verify(&host, EMAIL, &code, BROWSER).await?;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn cookie_session_conflict_and_logout_flow() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    let code = request_and_code(&host, &mut fixture, EMAIL, BROWSER).await?;
    let verified = otp_verify(&host, EMAIL, &code, BROWSER_NATIVE).await?;
    assert_eq!(verified.status, StatusCode::OK);
    let cookie = verified.header("set-cookie").unwrap_or("").to_owned();
    assert_cookie_flags(&cookie, THIRTY_DAYS_IN_SECONDS);
    let value = cookie_value(&cookie).to_owned();
    let cookie_header = format!("__Host-acpc={value}");
    let session_headers: Vec<(&str, &str)> =
        vec![("Cookie", cookie_header.as_str()), ("Origin", ORIGIN)];
    let session = host
        .raw_request("GET", "/api/auth/session", &session_headers, None)
        .await?;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body, Some(json!({"email":EMAIL})));
    let mut conflicting = session_headers.clone();
    conflicting.push(("Authorization", "Bearer invalid"));
    let conflict = host
        .raw_request("GET", "/api/auth/session", &conflicting, None)
        .await?;
    assert_eq!(conflict.status, StatusCode::UNAUTHORIZED);
    let logout = host
        .raw_request("POST", "/api/auth/logout", &session_headers, None)
        .await?;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert_cookie_flags(logout.header("set-cookie").unwrap_or(""), 0);
    let revoked = host
        .raw_request("GET", "/api/auth/session", &session_headers, None)
        .await?;
    assert_eq!(revoked.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn native_verify_issues_bearer_token() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    otp_request(&host, SECOND_EMAIL, &[]).await?;
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(SECOND_EMAIL));
    let code = extract_otp(&delivery.data)?;
    let verified = otp_verify(&host, SECOND_EMAIL, &code, NATIVE).await?;
    assert_eq!(verified.status, StatusCode::OK);
    let body = verified.body.clone().context("missing verify body")?;
    assert_eq!(body["email"], json!(SECOND_EMAIL));
    let token = body["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .context("missing native session token")?
        .to_owned();
    assert_cookie_flags(
        verified.header("set-cookie").unwrap_or(""),
        THIRTY_DAYS_IN_SECONDS,
    );
    let bearer = format!("Bearer {token}");
    let session = host
        .raw_request(
            "GET",
            "/api/auth/session",
            &[("Authorization", bearer.as_str())],
            None,
        )
        .await?;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body, Some(json!({"email":SECOND_EMAIL})));
    Ok(())
}

#[tokio::test]
async fn concurrent_verify_has_single_winner() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    otp_request(&host, RACE_EMAIL, &[]).await?;
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(RACE_EMAIL));
    let code = extract_otp(&delivery.data)?;
    let barrier = Arc::new(Barrier::new(3));
    let address = host.address();
    let mut handles = Vec::new();
    for _ in 0..2 {
        let barrier = Arc::clone(&barrier);
        let code = code.clone();
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            let body = json!({"email":RACE_EMAIL,"code":code});
            raw_request_at(
                address,
                "POST",
                "/api/auth/otp/verify",
                BROWSER,
                Some(&body),
            )
            .await
        }));
    }
    barrier.wait().await;
    let mut outcomes = Vec::new();
    for handle in handles {
        outcomes.push(handle.await??);
    }
    assert_eq!(outcomes.len(), 2);
    let successes = outcomes
        .iter()
        .filter(|outcome| outcome.status == StatusCode::OK)
        .count();
    let rejections = outcomes
        .iter()
        .filter(|outcome| outcome.status == StatusCode::UNAUTHORIZED)
        .count();
    assert_eq!(successes, 1, "{outcomes:?}");
    assert_eq!(rejections, 1, "{outcomes:?}");
    Ok(())
}

#[tokio::test]
async fn verify_attempts_are_capped_after_five_failures() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    let code = request_and_code(&host, &mut fixture, CAPPED_EMAIL, &[]).await?;
    let wrong = wrong_code(&code);
    for _ in 0..5 {
        let attempt = otp_verify(&host, CAPPED_EMAIL, wrong, BROWSER).await?;
        assert_eq!(attempt.status, StatusCode::UNAUTHORIZED);
    }
    let correct = otp_verify(&host, CAPPED_EMAIL, &code, BROWSER).await?;
    assert_eq!(correct.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn invalid_origin_and_host_are_prevalidated() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (_fixture, host) = boot(&root).await?;
    let prevalidate = host
        .raw_request(
            "POST",
            "/api/auth/otp/request",
            &[("Origin", "https://invalid.test")],
            Some(&json!({"email":SECOND_EMAIL})),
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
async fn smtp_recipients_stay_within_allowlist() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    otp_request(&host, "unknown@example.test", BROWSER).await?;
    otp_request(&host, "not-an-email", BROWSER).await?;
    for email in [EMAIL, SECOND_EMAIL, RACE_EMAIL, CAPPED_EMAIL] {
        otp_request(&host, email, &[]).await?;
    }
    let mut deliveries = Vec::new();
    for _ in 0..4 {
        deliveries.push(fixture.smtp.next_delivery().await?);
    }
    fixture
        .smtp
        .expect_no_delivery(Duration::from_secs(1))
        .await?;
    deliveries.extend(fixture.smtp.drain());
    let mut expected = [EMAIL, SECOND_EMAIL, RACE_EMAIL, CAPPED_EMAIL];
    assert_eq!(deliveries.len(), 4, "{deliveries:?}");
    let mut recipients: Vec<&str> = deliveries
        .iter()
        .map(|delivery| delivery.recipient.as_deref().unwrap_or(""))
        .collect();
    recipients.sort_unstable();
    expected.sort_unstable();
    assert_eq!(recipients, expected, "{deliveries:?}");
    for delivery in &deliveries {
        assert_eq!(delivery.authenticated.as_deref(), Some(SMTP_USER));
    }
    Ok(())
}

#[tokio::test]
async fn host_writes_nothing_unexpected_into_data_root() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot(&root).await?;
    let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let bearer = format!("Bearer {token}");
    let session = host
        .raw_request(
            "GET",
            "/api/auth/session",
            &[("Authorization", bearer.as_str())],
            None,
        )
        .await?;
    assert_eq!(session.status, StatusCode::OK);
    let expected = ["fixture-smtp.pem", "hosted-auth.json"];
    let mut unexpected = Vec::new();
    for entry in std::fs::read_dir(root.path())? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if !expected.contains(&name.as_str()) {
            unexpected.push(name);
        }
    }
    assert!(
        unexpected.is_empty(),
        "unexpected data root files: {unexpected:?}"
    );
    Ok(())
}
