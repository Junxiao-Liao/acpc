use acpc_e2e::acpc_world::AcpcWorld;

const TOKEN: &str = "origin-check-token";
const REJECTED: &str = "remote host must use https://";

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
    ] {
        let run = open_remote_host(origin).await;
        assert!(run.success(), "{origin:?}: {run:?}");
        assert!(
            run.stdout.contains(&format!("Connected to {shown}\n")),
            "{origin:?}: {run:?}"
        );
    }
}
