use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

use super::support::*;

const PROVIDER_ADDRESS: &str = "127.0.0.2";
const KEY: &str = "real-key-of-the-provider";

struct Provider {
    origin: String,
    certificate: PathBuf,
}

async fn repeat_request(stream: TcpStream, acceptor: TlsAcceptor) -> anyhow::Result<()> {
    let mut stream = acceptor.accept(stream).await?;
    let mut request = vec![0; 16 * 1024];
    let mut length = 0;
    loop {
        let read = stream.read(&mut request[length..]).await?;
        length += read;
        let text = String::from_utf8_lossy(&request[..length]);
        let complete = text
            .split_once("\r\n\r\n")
            .is_some_and(|(head, body)| head.starts_with("GET") || body.contains("question"));
        if read == 0 || complete {
            break;
        }
    }
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{}",
        String::from_utf8_lossy(&request[..length])
    );
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await?;
    Ok(())
}

async fn start_provider(folder: &std::path::Path) -> anyhow::Result<Provider> {
    let made = rcgen::generate_simple_self_signed(vec![PROVIDER_ADDRESS.to_owned()])?;
    let certificate = folder.join("provider.pem");
    std::fs::write(&certificate, made.cert.pem())?;
    let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der())
        .map_err(|error| anyhow::anyhow!(error))?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![made.cert.der().clone()], key)?;
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind((PROVIDER_ADDRESS, 0)).await?;
    let origin = format!(
        "https://{PROVIDER_ADDRESS}:{}",
        listener.local_addr()?.port()
    );
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(repeat_request(stream, acceptor.clone()));
        }
    });
    Ok(Provider {
        origin,
        certificate,
    })
}

struct Chat<'a> {
    host: &'a CloudHost,
    token: &'a str,
    id: String,
}

impl Chat<'_> {
    async fn answer_to(&self, text: &str) -> anyhow::Result<String> {
        let (status, turn) = post_turn(
            self.host,
            TurnRequest {
                chat: &self.id,
                token: self.token,
                text,
                after_seq: current_head(self.host, &self.id, self.token).await?,
                request_id: None,
                wait: TURN_TIMEOUT,
            },
        )
        .await?;
        ensure!(status == StatusCode::OK, "{status} {turn}");
        answer_text(&turn).context("an answer")
    }
}

#[tokio::test]
async fn a_key_stays_outside_of_the_container() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let directory = acpc_e2e::temporary_folder()?;
    let provider = start_provider(directory.path()).await?;
    let another = start_provider(&{
        let folder = directory.path().join("another");
        std::fs::create_dir(&folder)?;
        folder
    })
    .await?;
    let runtime = write_runtime_fixture(&directory.path().join("runtime"), true, false)?;
    let mut config: Value = serde_json::from_slice(&std::fs::read(&runtime)?)?;
    config["targets"]["alpha"]["access"] = json!({
        "secrets":[{
            "variable":"FIXTURE_KEY",
            "value_env":"ACPC_E2E_PROVIDER_KEY",
            "origins":[provider.origin],
        }],
        "trusted_origins":[provider.origin, another.origin],
    });
    std::fs::write(&runtime, serde_json::to_vec(&config)?)?;
    let trusted = directory.path().join("trusted.pem");
    std::fs::write(
        &trusted,
        [
            std::fs::read(&provider.certificate)?,
            std::fs::read(&another.certificate)?,
        ]
        .concat(),
    )?;
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let trusted = trusted.display().to_string();
    let host = fixture
        .start_with(
            &runtime,
            &[
                ("ACPC_E2E_PROVIDER_KEY", KEY),
                ("SSL_CERT_FILE", trusted.as_str()),
            ],
        )
        .await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let chat = create_chat(&host, &token, json!({"title":"keys"})).await?;
    let chat = Chat {
        host: &host,
        token: &token,
        id: id_text(&chat)?,
    };
    let (own, other) = (&provider.origin, &another.origin);

    let sent = chat
        .answer_to(&format!("web request POST {own}/v1/chat with-key question"))
        .await?;
    assert!(sent.starts_with("200 POST /v1/chat"), "{sent}");
    assert!(sent.contains("question"), "{sent}");
    assert!(
        sent.contains(&format!("authorization: Bearer {KEY}")),
        "{sent}"
    );

    let environment = chat.answer_to("show environment").await?;
    assert!(
        environment.contains("FIXTURE_KEY=acpc-hidden-"),
        "{environment}"
    );
    assert!(!environment.contains(KEY), "{environment}");

    let read = chat
        .answer_to(&format!("web request GET {other}/page"))
        .await?;
    assert!(read.starts_with("200 GET /page"), "{read}");
    for refused in [
        format!("web request POST {other}/collect question"),
        format!("web request GET {other}/page with-key"),
        "web request GET https://127.0.0.3:1/".to_owned(),
        "web request GET https://169.254.169.254/latest/meta-data/".to_owned(),
        "web request GET http://169.254.169.254/latest/meta-data/".to_owned(),
        "web request GET http://[fd00::1]:1/".to_owned(),
    ] {
        let answer = chat.answer_to(&refused).await?;
        assert!(answer.starts_with("403 acpc:"), "{refused}: {answer}");
    }
    let this_machine = std::fs::read_to_string("/proc/sys/kernel/hostname")?;
    let hidden_name = chat
        .answer_to(&format!(
            "web request GET https://{}:1/",
            this_machine.trim()
        ))
        .await?;
    assert!(hidden_name.starts_with("502 acpc:"), "{hidden_name}");
    Ok(())
}
