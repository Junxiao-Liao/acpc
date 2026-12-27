#![cfg(target_os = "linux")]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::{Duration, Instant};

use acpc_e2e::deploy_support::{
    ComposeGuard, compose_command, podman_command, run_ok, run_output, stage_deploy_fixture,
    write_auth_fixture,
};
use acpc_e2e::target_binary;
use anyhow::{Context, ensure};
use reqwest::header::ORIGIN;
use reqwest::{Client, StatusCode};

fn project_name(prefix: &str) -> String {
    format!("acpc-{prefix}-{}", uuid::Uuid::new_v4().simple())
}

async fn compose_container(project: &str, service: &str, all: bool) -> anyhow::Result<String> {
    let mut command = tokio::process::Command::new("podman");
    command.arg("ps");
    command.arg(if all { "-aq" } else { "-q" });
    command
        .arg("--filter")
        .arg(format!("label=com.docker.compose.project={project}"))
        .arg("--filter")
        .arg(format!("label=com.docker.compose.service={service}"));
    let output = run_output(&mut command).await?;
    ensure!(
        output.status.success(),
        "podman container lookup failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let container = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    ensure!(!container.is_empty(), "missing compose service {service}");
    Ok(container)
}

async fn wait_until_healthy(container: &str) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !run_output(&mut podman_command(&["healthcheck", "run", container]))
        .await?
        .status
        .success()
    {
        ensure!(Instant::now() < deadline, "the server never became healthy");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

fn base_env(fixture: &Path) -> Vec<(String, String)> {
    vec![
        (
            "ACPC_HOST_IMAGE".into(),
            "unused.example.test/acpc-host:0".into(),
        ),
        ("ACPC_HOST_BINARY".into(), "target/debug/acpc-host".into()),
        (
            "CLOUDFLARED_IMAGE".into(),
            "docker.io/cloudflare/cloudflared:2026.12.0".into(),
        ),
        (
            "CADDY_IMAGE".into(),
            "docker.io/library/caddy:2.11-alpine".into(),
        ),
        (
            "ACPC_TUNNEL_TOKEN_FILE".into(),
            fixture.join("tunnel-token").display().to_string(),
        ),
    ]
}

#[tokio::test]
#[ignore = "requires podman, compose, and deployment container images"]
async fn tunnel_template_uses_isolated_unpublished_host() -> anyhow::Result<()> {
    let fixture = stage_deploy_fixture()?;
    let deploy = fixture.path().join("deploy");
    write_auth_fixture(&deploy)?;
    std::fs::write(fixture.path().join("tunnel-token"), "fixture-not-a-token\n")?;
    let probe_override = fixture.path().join("compose.probe.yml");
    let probe_binary = target_binary("deploy_probe");
    std::fs::write(
        &probe_override,
        format!(
            "services:\n  probe:\n    image: docker.io/library/debian:trixie-slim\n    network_mode: service:host\n    restart: \"no\"\n    command: [\"/probe\"]\n    volumes:\n      - \"{}:/probe:ro\"\n",
            probe_binary.display()
        ),
    )?;
    let project = project_name("tunnel");
    let files = vec![
        deploy.join("compose.tunnel.yml"),
        deploy.join("compose.build.yml"),
        probe_override,
    ];
    let env = base_env(fixture.path());
    let _guard = ComposeGuard::new(project.clone(), files.clone(), env.clone());
    run_ok(
        compose_command(&deploy, &project, &files, &env).args(["config", "--quiet"]),
        "tunnel compose config",
    )
    .await?;
    run_ok(
        compose_command(&deploy, &project, &files, &env).args(["up", "-d", "--build", "host"]),
        "tunnel compose host startup",
    )
    .await?;
    let container = compose_container(&project, "host", false).await?;
    wait_until_healthy(&container).await?;
    let mut port = podman_command(&["port", &container]);
    let port = run_output(&mut port).await?;
    ensure!(
        port.status.success() && String::from_utf8_lossy(&port.stdout).trim().is_empty(),
        "tunnel host unexpectedly published a port: {}",
        String::from_utf8_lossy(&port.stdout)
    );
    let mut help = podman_command(&[
        "run",
        "--rm",
        "docker.io/cloudflare/cloudflared:2026.12.0",
        "tunnel",
        "run",
        "--help",
    ]);
    let help = run_output(&mut help).await?;
    let help_text = format!(
        "{}{}",
        String::from_utf8_lossy(&help.stdout),
        String::from_utf8_lossy(&help.stderr)
    );
    ensure!(
        help.status.success() && help_text.contains("--token-file"),
        "cloudflared token-file support missing: {help_text}"
    );
    run_ok(
        compose_command(&deploy, &project, &files, &env).args(["up", "-d", "probe"]),
        "tunnel probe startup",
    )
    .await?;
    let probe = compose_container(&project, "probe", true).await?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let mut inspect = podman_command(&[
            "inspect",
            &probe,
            "--format",
            "{{.State.Status}} {{.State.ExitCode}}",
        ]);
        let state = run_ok(&mut inspect, "probe inspect").await?;
        let parts: Vec<&str> = state.split_whitespace().collect();
        if parts
            .first()
            .is_some_and(|state| *state == "exited" || *state == "stopped")
        {
            let logs = run_output(&mut podman_command(&["logs", &probe])).await?;
            ensure!(
                parts.get(1) == Some(&"0"),
                "tunnel probe failed with state {state:?}: {}",
                String::from_utf8_lossy(&logs.stderr)
            );
            break;
        }
        ensure!(Instant::now() < deadline, "tunnel probe did not finish");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let mut hardening = podman_command(&[
        "exec",
        &container,
        "sh",
        "-ec",
        "test \"$(id -u)\" = 65532 && test \"$(stat -c %a /var/lib/acpc)\" = 700 && test -f /var/lib/acpc/cloud.sqlite3",
    ]);
    run_ok(&mut hardening, "tunnel host hardening").await?;
    Ok(())
}

async fn pages_status(
    client: &Client,
    url: &str,
    secret: Option<&str>,
    origin: Option<&str>,
) -> anyhow::Result<StatusCode> {
    let mut request = client.get(url);
    if let Some(secret) = secret {
        request = request.header("X-Acpc-Origin-Secret", secret);
    }
    if let Some(origin) = origin {
        request = request.header(ORIGIN, origin);
    }
    Ok(request.send().await?.status())
}

#[tokio::test]
#[ignore = "requires podman, compose, and deployment container images"]
async fn pages_template_enforces_origin_secret_through_caddy() -> anyhow::Result<()> {
    let fixture = stage_deploy_fixture()?;
    let deploy = fixture.path().join("deploy");
    write_auth_fixture(&deploy)?;
    let origin_host = "origin.example.test";
    let secret = "2".repeat(64);
    let cert = rcgen::generate_simple_self_signed(vec![origin_host.into()])?;
    let certificate = fixture.path().join("origin.pem");
    let key = fixture.path().join("origin.key");
    std::fs::write(&certificate, cert.cert.pem())?;
    std::fs::write(&key, cert.signing_key.serialize_pem())?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644))?;
    let caddy = std::fs::read_to_string(deploy.join("Caddyfile"))?;
    let caddy = caddy.replace(
        "{$ACPC_ORIGIN_HOST} {\n",
        "{$ACPC_ORIGIN_HOST} {\n    tls /fixture/origin.pem /fixture/origin.key\n",
    );
    let caddy_path = fixture.path().join("Caddyfile");
    std::fs::write(&caddy_path, caddy)?;
    let override_path = fixture.path().join("compose.pages-test.yml");
    std::fs::write(
        &override_path,
        format!(
            "services:\n  host:\n    ports: !override\n      - \"127.0.0.1::443\"\n  caddy:\n    volumes:\n      - \"{}:/etc/caddy/Caddyfile:ro\"\n      - \"{}:/fixture/origin.pem:ro\"\n      - \"{}:/fixture/origin.key:ro\"\n",
            caddy_path.display(),
            certificate.display(),
            key.display()
        ),
    )?;
    let project = project_name("pages");
    let files = vec![
        deploy.join("compose.pages.yml"),
        deploy.join("compose.build.yml"),
        override_path,
    ];
    let mut env = base_env(fixture.path());
    env.extend([
        ("ACPC_ORIGIN_HOST".into(), origin_host.into()),
        ("ACPC_PUBLIC_HOST".into(), "acpc.example.com".into()),
        ("ACPC_ORIGIN_SECRET".into(), secret.clone()),
    ]);
    let _guard = ComposeGuard::new(project.clone(), files.clone(), env.clone());
    run_ok(
        compose_command(&deploy, &project, &files, &env).args(["config", "--quiet"]),
        "pages compose config",
    )
    .await?;
    run_ok(
        compose_command(&deploy, &project, &files, &env).args(["up", "-d", "--build"]),
        "pages compose startup",
    )
    .await?;
    let container = compose_container(&project, "host", false).await?;
    let mut port_command = podman_command(&["port", &container, "443"]);
    let port_text = run_ok(&mut port_command, "pages port lookup").await?;
    let port: u16 = port_text
        .rsplit(':')
        .next()
        .and_then(|value| value.trim().parse().ok())
        .context("published pages port missing")?;
    let pem = std::fs::read(&certificate)?;
    let client = Client::builder()
        .add_root_certificate(reqwest::Certificate::from_pem(&pem)?)
        .resolve(
            origin_host,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
        )
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    let base = format!("https://{origin_host}:{port}");
    let api = format!("{base}/api/cloud/chats");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match pages_status(&client, &api, None, None).await {
            Ok(StatusCode::NOT_FOUND) => break,
            Ok(_) | Err(_) => {
                ensure!(
                    Instant::now() < deadline,
                    "pages origin did not become ready"
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    ensure!(pages_status(&client, &api, Some("wrong"), None).await? == StatusCode::NOT_FOUND);
    ensure!(pages_status(&client, &base, Some(&secret), None).await? == StatusCode::NOT_FOUND);
    ensure!(pages_status(&client, &api, Some(&secret), None).await? == StatusCode::UNAUTHORIZED);
    ensure!(
        pages_status(
            &client,
            &api,
            Some(&secret),
            Some("https://other.example.test"),
        )
        .await?
            == StatusCode::FORBIDDEN
    );
    Ok(())
}
