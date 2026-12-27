use std::path::Path;

use anyhow::anyhow;
use rust_i18n::t;

use super::config::{self, normalize_email};
use super::delivery::Mail;
use super::strings::{
    FAILED_TO_SEND_TEST_MAIL, NOT_AN_EMAIL_ADDRESS, TEST_MAIL_BODY, TEST_MAIL_SENT,
    TEST_MAIL_SUBJECT,
};
use crate::config_file::invalid;

pub async fn send_test_mail(auth_config: &Path, recipient: &str) -> anyhow::Result<String> {
    let recipient =
        normalize_email(recipient).ok_or_else(|| invalid(recipient, NOT_AN_EMAIL_ADDRESS))?;
    let settings = config::load(auth_config).await?;
    let mail = Mail {
        recipient,
        subject: t!(TEST_MAIL_SUBJECT).into_owned(),
        text: t!(TEST_MAIL_BODY, origin = settings.public_origin).into_owned(),
    };
    settings
        .delivery
        .send(&settings.sender, &mail)
        .await
        .map_err(|error| {
            let reason = format!("{error:#}");
            anyhow!(t!(FAILED_TO_SEND_TEST_MAIL, reason = reason).into_owned())
        })?;
    Ok(t!(
        TEST_MAIL_SENT,
        recipient = mail.recipient,
        sender = settings.sender
    )
    .into_owned())
}
