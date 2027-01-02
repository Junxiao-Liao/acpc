use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

use super::support::*;

const PROVIDER_ADDRESS: &str = "127.0.0.2";

pub(crate) struct Provider {
    pub origin: String,
    pub certificate: PathBuf,
    token_requests: TokenRequests,
    refusals: Arc<AtomicUsize>,
}

type TokenRequests = Arc<Mutex<Vec<String>>>;

const REFUSALS_OF_A_MOMENT: usize = 2;

impl Provider {
    pub(crate) fn refusals(&self) -> usize {
        self.refusals.load(Ordering::SeqCst)
    }

    pub(crate) fn token_requests(&self) -> Vec<String> {
        self.token_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub(crate) fn real_access_token(number: usize) -> String {
    format!("eyJhbGciOiJub25lIn0.eyJzdWIiOiJ0ZXN0In0.real-signature-{number}")
}

pub(crate) fn real_refresh_token(number: usize) -> String {
    format!("real-refresh-{number}")
}

fn seconds_to_wait(request: &str, refusals: &AtomicUsize) -> Option<u32> {
    if request.starts_with("POST /busy-for-an-hour ") {
        refusals.fetch_add(1, Ordering::SeqCst);
        return Some(3600);
    }
    let is_busy = request.starts_with("POST /busy-for-a-moment ");
    (is_busy && refusals.fetch_add(1, Ordering::SeqCst) < REFUSALS_OF_A_MOMENT).then_some(1)
}

fn token_answer(requests: &TokenRequests, body: &str) -> String {
    let mut requests = requests.lock().unwrap_or_else(PoisonError::into_inner);
    requests.push(body.to_owned());
    let number = requests.len();
    json!({
        "access_token":real_access_token(number),
        "refresh_token":real_refresh_token(number),
        "expires_in":if number == 1 { 60 } else { 3600 },
    })
    .to_string()
}

async fn answer_request(
    stream: TcpStream,
    acceptor: TlsAcceptor,
    token_requests: TokenRequests,
    refusals: Arc<AtomicUsize>,
) -> anyhow::Result<()> {
    let mut stream = acceptor.accept(stream).await?;
    let mut request = vec![0; 16 * 1024];
    let mut length = 0;
    loop {
        let read = stream.read(&mut request[length..]).await?;
        length += read;
        let text = String::from_utf8_lossy(&request[..length]);
        let complete = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            head.starts_with("GET") || body.contains("question") || body.contains("grant_type")
        });
        if read == 0 || complete {
            break;
        }
    }
    let request = String::from_utf8_lossy(&request[..length]).into_owned();
    let head = match seconds_to_wait(&request, &refusals) {
        Some(seconds) => format!("429 Too Many Requests\r\nRetry-After: {seconds}"),
        None => "200 OK".to_owned(),
    };
    let content = match request.split_once("\r\n\r\n") {
        Some((head, body)) if head.starts_with("POST /token ") => {
            token_answer(&token_requests, body)
        }
        _ => request,
    };
    let answer = format!(
        "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",
        content.len()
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
    let token_requests = TokenRequests::default();
    let refusals = Arc::<AtomicUsize>::default();
    let requests = Arc::clone(&token_requests);
    let refused = Arc::clone(&refusals);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer_request(
                stream,
                acceptor.clone(),
                Arc::clone(&requests),
                Arc::clone(&refused),
            ));
        }
    });
    Ok(Provider {
        origin,
        certificate,
        token_requests,
        refusals,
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
