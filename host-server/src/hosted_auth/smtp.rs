use std::path::Path;

use anyhow::ensure;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use super::config::{read_secret, read_variable};
use super::delivery::TIME_PER_TRY;
use super::strings::{EMPTY, NOT_A_CERTIFICATE, UNREADABLE, ZERO};
use crate::config_file::invalid;

const CA_CERTIFICATE: &str = "delivery.ca_certificate";

pub(crate) type SmtpDelivery = AsyncSmtpTransport<Tokio1Executor>;

pub(crate) async fn build(
    hostname: &str,
    port: u16,
    username_env: &str,
    password_env: &str,
    ca_certificate: Option<&Path>,
    config_dir: &Path,
) -> anyhow::Result<SmtpDelivery> {
    ensure!(!hostname.is_empty(), invalid("delivery.hostname", EMPTY));
    ensure!(port > 0, invalid("delivery.port", ZERO));
    let username = read_variable("delivery.username_env", username_env)?;
    let password = read_secret("delivery.password_env", password_env)?;
    let mut tls = TlsParameters::builder(hostname.to_owned());
    if let Some(path) = ca_certificate {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            config_dir.join(path)
        };
        let pem = tokio::fs::read(path)
            .await
            .map_err(|_| invalid(CA_CERTIFICATE, UNREADABLE))?;
        let certificate =
            Certificate::from_pem(&pem).map_err(|_| invalid(CA_CERTIFICATE, NOT_A_CERTIFICATE))?;
        tls = tls.add_root_certificate(certificate);
    }
    let tls = tls.build_rustls()?;
    Ok(AsyncSmtpTransport::<Tokio1Executor>::relay(hostname)?
        .port(port)
        .credentials(Credentials::new(username, password))
        .timeout(Some(TIME_PER_TRY))
        .tls(Tls::Wrapper(tls))
        .build())
}

pub(crate) async fn send(
    transport: &SmtpDelivery,
    sender: &str,
    recipient: &str,
    subject: &str,
    text: &str,
) -> anyhow::Result<()> {
    let sender: Mailbox = sender.parse()?;
    let recipient: Mailbox = recipient.parse()?;
    let message = Message::builder()
        .from(sender)
        .to(recipient)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(text.to_owned())?;
    tokio::time::timeout(TIME_PER_TRY, transport.send(message)).await??;
    Ok(())
}
