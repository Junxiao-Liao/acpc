use std::path::Path;
use std::time::Duration;

use anyhow::bail;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::config::{DeliveryConfig, read_secret};
use super::open_codes::CODE_LIFETIME;
use super::smtp;
use super::strings::{MAIL_SERVICE_ANSWERED, SIGN_IN_BODY, SIGN_IN_SUBJECT};

pub(super) const TIME_PER_TRY: Duration = Duration::from_secs(30);
const LONGEST_EXPLANATION: usize = 500;

pub(crate) struct OtpDelivery {
    pub email: String,
    pub code: String,
    pub handed_over_at: Instant,
}

pub(crate) struct Mail {
    pub recipient: String,
    pub subject: String,
    pub text: String,
}

impl OtpDelivery {
    pub(super) fn mail(&self) -> Mail {
        let minutes = CODE_LIFETIME.as_secs() / 60;
        Mail {
            recipient: self.email.clone(),
            subject: t!(SIGN_IN_SUBJECT).into_owned(),
            text: t!(SIGN_IN_BODY, code = self.code, minutes = minutes).into_owned(),
        }
    }
}

pub(crate) enum Delivery {
    Resend {
        client: reqwest::Client,
        api_key: String,
    },
    Brevo {
        client: reqwest::Client,
        api_key: String,
    },
    Smtp(smtp::SmtpDelivery),
}

pub(crate) async fn build(config: &DeliveryConfig, config_dir: &Path) -> anyhow::Result<Delivery> {
    match config {
        DeliveryConfig::Resend { api_key_env } => Ok(Delivery::Resend {
            client: fixed_client()?,
            api_key: read_secret("delivery.api_key_env", api_key_env)?,
        }),
        DeliveryConfig::Brevo { api_key_env } => Ok(Delivery::Brevo {
            client: fixed_client()?,
            api_key: read_secret("delivery.api_key_env", api_key_env)?,
        }),
        DeliveryConfig::Smtp {
            hostname,
            port,
            username_env,
            password_env,
            ca_certificate,
        } => Ok(Delivery::Smtp(
            smtp::build(
                hostname,
                *port,
                username_env,
                password_env,
                ca_certificate.as_deref(),
                config_dir,
            )
            .await?,
        )),
    }
}

impl Delivery {
    pub(crate) async fn send(&self, sender: &str, mail: &Mail) -> anyhow::Result<()> {
        let Mail {
            recipient,
            subject,
            text,
        } = mail;
        match self {
            Self::Resend { client, api_key } => {
                let request = client
                    .post("https://api.resend.com/emails")
                    .bearer_auth(api_key);
                let mail = json!({
                    "from": sender,
                    "to": [recipient],
                    "subject": subject,
                    "text": text,
                });
                hand_over(request, &mail).await
            }
            Self::Brevo { client, api_key } => {
                let request = client
                    .post("https://api.brevo.com/v3/smtp/email")
                    .header("api-key", api_key.as_str());
                let mail = json!({
                    "sender": {"email": sender},
                    "to": [{"email": recipient}],
                    "subject": subject,
                    "textContent": text,
                });
                hand_over(request, &mail).await
            }
            Self::Smtp(transport) => smtp::send(transport, sender, recipient, subject, text).await,
        }
    }
}

async fn hand_over(request: reqwest::RequestBuilder, mail: &Value) -> anyhow::Result<()> {
    let response = request
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(serde_json::to_string(mail)?)
        .send()
        .await?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let explanation = response.text().await.unwrap_or_default();
    let explanation = explanation.split_whitespace().collect::<Vec<_>>().join(" ");
    let answered = t!(MAIL_SERVICE_ANSWERED, status = status);
    if explanation.is_empty() {
        bail!("{answered}");
    }
    let explanation = explanation
        .chars()
        .take(LONGEST_EXPLANATION)
        .collect::<String>();
    bail!("{answered}: {explanation}")
}

fn fixed_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIME_PER_TRY)
        .build()?)
}
