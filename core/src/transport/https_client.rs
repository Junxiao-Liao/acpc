use reqwest::{Certificate, Client, ClientBuilder};
use webpki_root_certs::TLS_SERVER_ROOT_CERTS;

pub fn build_https_client(configured: impl Fn() -> ClientBuilder) -> reqwest::Result<Client> {
    configured().build().or_else(|_| {
        configured()
            .tls_certs_only(built_in_root_certificates()?)
            .build()
    })
}

fn built_in_root_certificates() -> reqwest::Result<Vec<Certificate>> {
    TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|certificate| Certificate::from_der(certificate))
        .collect()
}
