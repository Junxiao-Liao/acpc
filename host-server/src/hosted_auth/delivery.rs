use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::config::DeliveryConfig;
use super::smtp;

pub(crate) struct OtpDelivery {
    pub email: String,
    pub code: String,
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
            api_key: read_secret(api_key_env)?,
        }),
        DeliveryConfig::Brevo { api_key_env } => Ok(Delivery::Brevo {
            client: fixed_client()?,
            api_key: read_secret(api_key_env)?,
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
    pub(crate) async fn send(&self, sender: &str, delivery: &OtpDelivery) -> anyhow::Result<()> {
        let subject = "ACPC sign-in code";
        let text = format!(
            "Your ACPC sign-in code is {}.\n\nIt expires in five minutes.",
            delivery.code
        );
        match self {
            Self::Resend { client, api_key } => {
                let body = json!({
                    "from": sender,
                    "to": [&delivery.email],
                    "subject": subject,
                    "text": text,
                });
                let response = client
                    .post("https://api.resend.com/emails")
                    .bearer_auth(api_key)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(serde_json::to_string(&body)?)
                    .send()
                    .await?;
                anyhow::ensure!(response.status().is_success(), "delivery failed");
                Ok(())
            }
            Self::Brevo { client, api_key } => {
                let body = json!({
                    "sender": {"email": sender},
                    "to": [{"email": &delivery.email}],
                    "subject": subject,
                    "textContent": text,
                });
                let response = client
                    .post("https://api.brevo.com/v3/smtp/email")
                    .header("api-key", api_key.as_str())
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(serde_json::to_string(&body)?)
                    .send()
                    .await?;
                anyhow::ensure!(response.status().is_success(), "delivery failed");
                Ok(())
            }
            Self::Smtp(transport) => {
                smtp::send(transport, sender, &delivery.email, subject, &text).await
            }
        }
    }
}

fn fixed_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()?)
}

fn read_secret(environment_name: &str) -> anyhow::Result<String> {
    let value = std::env::var(environment_name)
        .map_err(|_| anyhow::anyhow!("invalid delivery configuration"))?;
    anyhow::ensure!(!value.is_empty(), "invalid delivery configuration");
    Ok(value)
}
