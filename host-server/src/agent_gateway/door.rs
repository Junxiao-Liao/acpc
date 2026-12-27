use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acpc_core::private_fs::write_private_file;
use axum::http::{Method, StatusCode};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use reqwest::Url;
use rust_i18n::t;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UnixListener;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::certificates::CertificateAuthority;
use super::forward::{Answer, Clients, forward, plain};
use super::rules::Rules;
use super::strings::NOT_AN_ADDRESS;

const SOCKET_NAME: &str = "gateway.sock";
const CERTIFICATE_NAME: &str = "gateway.pem";

pub(crate) struct Gateway {
    authority: CertificateAuthority,
    clients: Clients,
}

pub(crate) struct Door {
    folder: tempfile::TempDir,
    _open: DropGuard,
}

struct Visit {
    gateway: Arc<Gateway>,
    rules: Arc<Rules>,
    closed: CancellationToken,
}

impl Gateway {
    pub(crate) fn new() -> anyhow::Result<Self> {
        Ok(Self {
            authority: CertificateAuthority::create()?,
            clients: Clients::new()?,
        })
    }

    pub(crate) fn open_door(self: &Arc<Self>, rules: Rules) -> anyhow::Result<Door> {
        let folder = tempfile::Builder::new().prefix("acpc-gateway-").tempdir()?;
        write_private_file(
            &folder.path().join(CERTIFICATE_NAME),
            self.authority.pem().as_bytes(),
        )?;
        let listener = UnixListener::bind(folder.path().join(SOCKET_NAME))?;
        let closed = CancellationToken::new();
        let visit = Arc::new(Visit {
            gateway: Arc::clone(self),
            rules: Arc::new(rules),
            closed: closed.clone(),
        });
        tokio::spawn(let_in(listener, visit));
        Ok(Door {
            folder,
            _open: closed.drop_guard(),
        })
    }
}

impl Door {
    pub(crate) fn folder(&self) -> &Path {
        self.folder.path()
    }

    pub(crate) fn socket_in(folder: &Path) -> PathBuf {
        folder.join(SOCKET_NAME)
    }

    pub(crate) fn certificate_in(folder: &Path) -> PathBuf {
        folder.join(CERTIFICATE_NAME)
    }
}

async fn let_in(listener: UnixListener, visit: Arc<Visit>) {
    let accepting = async {
        while let Ok((stream, _)) = listener.accept().await {
            let visit = Arc::clone(&visit);
            tokio::spawn(async move {
                let closed = visit.closed.clone();
                closed.run_until_cancelled(serve_proxy(stream, visit)).await
            });
        }
    };
    visit.closed.run_until_cancelled(accepting).await;
}

async fn serve_proxy(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    visit: Arc<Visit>,
) {
    let service = service_fn(move |request| {
        let visit = Arc::clone(&visit);
        async move { Ok::<_, Infallible>(visit.proxy_request(request).await) }
    });
    let _ = hyper::server::conn::http1::Builder::new()
        .preserve_header_case(true)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
}

impl Visit {
    async fn proxy_request(self: Arc<Self>, request: Request<Incoming>) -> Answer {
        if request.method() == Method::CONNECT {
            return self.open_tunnel(request);
        }
        match Url::parse(&request.uri().to_string()) {
            Ok(url) if url.scheme() == "http" => {
                forward(&self.gateway.clients, &self.rules, url, request).await
            }
            _ => plain(StatusCode::BAD_REQUEST, &t!(NOT_AN_ADDRESS)),
        }
    }

    fn open_tunnel(self: Arc<Self>, mut request: Request<Incoming>) -> Answer {
        let origin = request
            .uri()
            .authority()
            .and_then(|authority| Url::parse(&format!("https://{authority}")).ok());
        let Some(origin) = origin else {
            return plain(StatusCode::BAD_REQUEST, &t!(NOT_AN_ADDRESS));
        };
        let upgrade = hyper::upgrade::on(&mut request);
        let closed = self.closed.clone();
        tokio::spawn(closed.run_until_cancelled_owned(async move {
            if let Ok(tunnel) = upgrade.await {
                let _ = self.serve_tunnel(TokioIo::new(tunnel), origin).await;
            }
        }));
        let mut accepted = plain(StatusCode::OK, "");
        accepted.headers_mut().clear();
        accepted
    }

    async fn serve_tunnel(
        self: Arc<Self>,
        tunnel: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        origin: Url,
    ) -> anyhow::Result<()> {
        let name = origin.host_str().unwrap_or_default();
        let name = name.trim_start_matches('[').trim_end_matches(']');
        let config = self.gateway.authority.server_config(name)?;
        let stream = TlsAcceptor::from(config).accept(tunnel).await?;
        let service = service_fn(move |request: Request<Incoming>| {
            let visit = Arc::clone(&self);
            let url = address_at(&origin, &request);
            async move {
                let answer: Response<_> =
                    forward(&visit.gateway.clients, &visit.rules, url, request).await;
                Ok::<_, Infallible>(answer)
            }
        });
        let _ = Builder::new(TokioExecutor::new())
            .serve_connection(TokioIo::new(stream), service)
            .await;
        Ok(())
    }
}

fn address_at(origin: &Url, request: &Request<Incoming>) -> Url {
    let mut url = origin.clone();
    url.set_path(request.uri().path());
    url.set_query(request.uri().query());
    url
}
