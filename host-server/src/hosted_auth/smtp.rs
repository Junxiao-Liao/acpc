use std::path::Path;
use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rust_i18n::t;

use super::strings::{INVALID_SMTP_CA_CERTIFICATE, INVALID_SMTP_CONFIGURATION};

pub(crate) type SmtpDelivery = AsyncSmtpTransport<Tokio1Executor>;

pub(crate) async fn build(
    hostname: &str,
    port: u16,
    username_env: &str,
    password_env: &str,
    ca_certificate: Option<&Path>,
    config_dir: &Path,
) -> anyhow::Result<SmtpDelivery> {
    anyhow::ensure!(
        !hostname.is_empty() && port > 0,
        t!(INVALID_SMTP_CONFIGURATION).to_string()
    );
    let username = read_secret(username_env)?;
    let password = read_secret(password_env)?;
    let mut tls = TlsParameters::builder(hostname.to_owned());
    if let Some(path) = ca_certificate {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            config_dir.join(path)
        };
        let pem = tokio::fs::read(path).await?;
        let certificate = Certificate::from_pem(&pem)
            .map_err(|_| anyhow::anyhow!(t!(INVALID_SMTP_CA_CERTIFICATE).to_string()))?;
        tls = tls.add_root_certificate(certificate);
    }
    let tls = tls.build_rustls()?;
    Ok(AsyncSmtpTransport::<Tokio1Executor>::relay(hostname)?
        .port(port)
        .credentials(Credentials::new(username, password))
        .timeout(Some(Duration::from_secs(10)))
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
    tokio::time::timeout(Duration::from_secs(10), transport.send(message)).await??;
    Ok(())
}

fn read_secret(environment_name: &str) -> anyhow::Result<String> {
    let value = std::env::var(environment_name)
        .map_err(|_| anyhow::anyhow!(t!(INVALID_SMTP_CONFIGURATION).to_string()))?;
    anyhow::ensure!(
        !value.is_empty(),
        t!(INVALID_SMTP_CONFIGURATION).to_string()
    );
    Ok(value)
}
