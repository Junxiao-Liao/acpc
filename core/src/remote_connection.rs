use std::sync::Arc;

use anyhow::anyhow;
use reqwest::Url;
use reqwest::cookie::Jar;

use crate::remote_endpoint::validate_endpoint;
use crate::remote_http::connect_http;
use crate::remote_websocket::connect_websocket;
use crate::transport::WireTransport;

#[derive(Clone)]
pub(crate) struct RemoteConnection {
    endpoint: Url,
    bearer_token: Option<String>,
    cookies: Arc<Jar>,
}

impl RemoteConnection {
    pub(crate) fn new(endpoint: &str, bearer_token: Option<&str>) -> anyhow::Result<Self> {
        Ok(Self {
            endpoint: validate_endpoint(endpoint)?,
            bearer_token: bearer_token.map(str::to_owned),
            cookies: Arc::new(Jar::default()),
        })
    }

    pub(crate) async fn connect(&self) -> anyhow::Result<WireTransport> {
        let endpoint = self.endpoint.clone();
        let token = self.bearer_token.as_deref();
        let cookies = Arc::clone(&self.cookies);
        let mut wire = match endpoint.scheme() {
            "http" | "https" => connect_http(endpoint, token, cookies),
            "ws" | "wss" => connect_websocket(endpoint, token, cookies).await,
            _ => Err(anyhow!("unsupported ACP endpoint scheme")),
        }?;
        wire.remote = Some(self.clone());
        Ok(wire)
    }
}
