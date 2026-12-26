use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::tui_support::{
    DOWN, ENTER, HOME, RIGHT, UP, exit_tui, wait_screen, wait_screen_clear,
};

use super::support::{BRIDGE_SCREEN, open_bridge_screen, seeded_world, spawn_sized_tui};

const TOKEN: &str = "origin-check-token";
const REJECTED: &str = "remote host must use https://";
const END_OF_REJECTED: &str = "on this computer)";

async fn open_remote_host(origin: &str) -> acpc_e2e::acpc_world::Completed {
    AcpcWorld::new()
        .run(&["--remote-host", origin, "--bridge-token", TOKEN], 10)
        .await
}

#[tokio::test]
async fn a_remote_host_that_hides_another_host_never_gets_the_token() {
    for origin in [
        "http://127.0.0.1:80@evil.example.invalid",
        "http://127.0.0.1:80@evil.example.invalid:8080/",
        "http://127.0.0.1:x:y@evil.example.invalid",
        "http://127.0.0.1.evil.example.invalid:80",
        "https://user:secret@acpc.example.invalid",
        "https://acpc.example.invalid/path",
        "https://acpc.example.invalid?next=1",
        "http://acpc.example.invalid",
        "http://localhost.example.invalid:8080",
        "http://192.168.1.20:8080",
        "ftp://127.0.0.1:21",
        "127.0.0.1:80",
        "",
    ] {
        let run = open_remote_host(origin).await;
        assert!(!run.success(), "{origin:?} was accepted: {run:?}");
        assert!(run.stderr.contains(REJECTED), "{origin:?}: {run:?}");
        assert!(run.stdout.is_empty(), "{origin:?}: {run:?}");
    }
}

#[tokio::test]
async fn https_and_loopback_remote_hosts_are_accepted() {
    for (origin, shown) in [
        (
            "https://acpc.example.invalid",
            "https://acpc.example.invalid",
        ),
        (
            "https://ACPC.example.invalid:8443/",
            "https://acpc.example.invalid:8443",
        ),
        (" http://127.0.0.1:4310/ ", "http://127.0.0.1:4310"),
        ("http://localhost:4310", "http://localhost:4310"),
        ("http://[::1]:4310", "http://[::1]:4310"),
    ] {
        let run = open_remote_host(origin).await;
        assert!(run.success(), "{origin:?}: {run:?}");
        assert!(
            run.stdout.contains(&format!("Connected to {shown}\n")),
            "{origin:?}: {run:?}"
        );
    }
}

#[tokio::test]
async fn a_mistyped_host_can_be_corrected_on_the_bridge_screen() -> anyhow::Result<()> {
    let world = seeded_world();
    let saved_token = world.data_dir.join("bridge_token");
    let pty = spawn_sized_tui(&world, &[], 60, 20)?;
    open_bridge_screen(&pty).await?;
    pty.write_str("http://acpc.example.invalid")?;
    pty.write(DOWN)?;
    pty.write_str(TOKEN)?;
    pty.write(DOWN)?;
    pty.write(ENTER)?;
    wait_screen(&pty, END_OF_REJECTED, 8).await?;
    wait_screen(&pty, BRIDGE_SCREEN, 1).await?;
    assert!(!saved_token.exists(), "a refused address saved the token");

    for key in [UP, UP, HOME, RIGHT, RIGHT, RIGHT, RIGHT] {
        pty.write(key)?;
    }
    pty.write_str("s")?;
    for key in [DOWN, DOWN, ENTER] {
        pty.write(key)?;
    }
    wait_screen_clear(&pty, &[BRIDGE_SCREEN], 8).await?;
    wait_screen(&pty, "bridge: ", 8).await?;
    assert_eq!(std::fs::read_to_string(&saved_token)?.trim(), TOKEN);
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
