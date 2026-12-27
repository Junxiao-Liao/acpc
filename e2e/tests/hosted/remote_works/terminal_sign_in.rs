use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::hosted_support::public_address::PublicAddress;
use acpc_e2e::hosted_support::{EMAIL, HostedFixture, extract_otp};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::resolve_acpc_bin;
use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, UP, exit_tui, settle, wait_screen, wait_screen_clear,
};
use anyhow::Context;
use reqwest::{Method, StatusCode};
use serde_json::Value;

fn spawn_acpc(world: &AcpcWorld, cols: u16, rows: u16) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        resolve_acpc_bin().to_str().context("UTF-8 binary")?,
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
        cols,
        rows,
    )
}

async fn type_line(pty: &PtySessionHandle, text: &str) -> anyhow::Result<()> {
    pty.write_str(text)?;
    settle(100).await;
    pty.write(ENTER)?;
    settle(100).await;
    Ok(())
}

fn assert_shows_saved_sign_in(pty: &PtySessionHandle) {
    let screen = pty.screen_text();
    assert!(
        screen.contains("Reconnect") && screen.contains("••••"),
        "{screen}"
    );
}

#[tokio::test]
async fn the_bridge_screen_signs_in_with_an_email_code_and_remembers_it() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let public = PublicAddress::in_front_of(host.address()).await?;
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));
    let saved_token = world.data_dir.join("bridge_token");

    let pty = spawn_acpc(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/bridge").await?;
    wait_screen(&pty, "Send code", 8).await?;
    type_line(&pty, &public.origin).await?;
    pty.write(DOWN)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Host and email are required.", 8).await?;
    pty.write(UP)?;
    type_line(&pty, EMAIL).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "6 digits from the email", 8).await?;
    let code = extract_otp(&fixture.smtp.next_delivery().await?.data)?;

    let wrong = if code == "000000" { "000001" } else { "000000" };
    type_line(&pty, wrong).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Not signed in: the host refused the code", 8).await?;
    assert!(!saved_token.exists(), "a refused code saved a token");
    pty.write(UP)?;
    pty.write(&[0x7f; 6])?;
    type_line(&pty, &code).await?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["Bridge · "], 8).await?;
    type_line(&pty, "/bridge").await?;
    wait_screen(&pty, "Bridge · connected", 10).await?;
    pty.write(ESC)?;

    let token = std::fs::read_to_string(&saved_token)?.trim().to_owned();
    let (status, session): (_, Value) = host
        .api_json(Method::GET, "/api/auth/session", &token, None)
        .await?;
    assert_eq!((status, &session["email"]), (StatusCode::OK, &EMAIL.into()));
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let again = spawn_acpc(&world, 120, 36)?;
    wait_screen(&again, "Type a message", 10).await?;
    type_line(&again, "/bridge").await?;
    wait_screen(&again, "Bridge · connected", 10).await?;
    assert_shows_saved_sign_in(&again);
    again.write(ESC)?;
    exit_tui(&again).await?;
    assert!(again.wait_exit(8).await?.status.success());
    fixture
        .smtp
        .expect_no_delivery(Duration::from_millis(200))
        .await
}
