use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::hosted_support::public_address::PublicAddress;
use acpc_e2e::hosted_support::{HostedFixture, NAME, PASSWORD, native_auth};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::resolve_acpc_bin;
use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, UP, exit_tui, press_and_wait_for_text, press_and_wait_until_gone,
    wait_screen,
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
    type_and_enter(pty, text, &text[text.len().saturating_sub(20)..]).await
}

async fn type_password(pty: &PtySessionHandle, password: &str) -> anyhow::Result<()> {
    type_and_enter(pty, password, &"•".repeat(password.len())).await
}

async fn type_and_enter(pty: &PtySessionHandle, text: &str, shown: &str) -> anyhow::Result<()> {
    press_and_wait_for_text(pty, text.as_bytes(), shown).await?;
    pty.write(ENTER)
}

#[tokio::test]
async fn the_remote_control_screen_signs_in_and_remembers_it() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    native_auth(&host, NAME).await?;
    let public = PublicAddress::in_front_of(host.address()).await?;
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));
    let saved_token = world.data_dir.join("bridge_token");

    let pty = spawn_acpc(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/rc").await?;
    wait_screen(&pty, "[Sign in]", 8).await?;
    type_line(&pty, &format!("{}/#/sessions", public.origin)).await?;
    pty.write(DOWN)?;
    pty.write(DOWN)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Web address, name and password are required.", 8).await?;
    type_line(&pty, NAME).await?;
    type_password(&pty, "a wrong password").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Not signed in: the name or the password is wrong", 8).await?;
    assert!(!saved_token.exists(), "a refused password saved a token");
    assert!(!pty.screen_text().contains("a wrong password"));
    pty.write(UP)?;
    press_and_wait_until_gone(&pty, &[0x7f; 16], "•").await?;
    type_password(&pty, PASSWORD).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote control · connected", 10).await?;
    wait_screen(&pty, "/#/session/", 5).await?;
    wait_screen(&pty, "Copy link", 5).await?;

    let token = std::fs::read_to_string(&saved_token)?.trim().to_owned();
    let (status, session): (_, Value) = host
        .api_json(Method::GET, "/api/auth/session", &token, None)
        .await?;
    assert_eq!((status, &session["name"]), (StatusCode::OK, &NAME.into()));
    pty.write(RIGHT)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote control stopped", 5).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let again = spawn_acpc(&world, 120, 36)?;
    wait_screen(&again, "Type a message", 10).await?;
    type_line(&again, "/remote-control").await?;
    wait_screen(&again, "Remote control · off", 10).await?;
    wait_screen(&again, &public.origin, 5).await?;
    wait_screen(&again, NAME, 5).await?;
    again.write(ENTER)?;
    wait_screen(&again, "Remote control · connected", 10).await?;
    again.write(ESC)?;
    exit_tui(&again).await?;
    assert!(again.wait_exit(8).await?.status.success());
    Ok(())
}
