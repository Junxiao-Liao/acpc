use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

use super::support::*;

const PROVIDER_ADDRESS: &str = "127.0.0.2";

pub(crate) struct Provider {
    pub origin: String,
    pub certificate: PathBuf,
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

pub(crate) async fn start_provider(folder: &std::path::Path) -> anyhow::Result<Provider> {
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

pub(crate) struct Chat<'a> {
    pub host: &'a CloudHost,
    pub token: &'a str,
    pub id: String,
}

impl Chat<'_> {
    pub(crate) async fn answer_to(&self, text: &str) -> anyhow::Result<String> {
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
