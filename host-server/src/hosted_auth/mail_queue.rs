use std::sync::Arc;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use rust_i18n::t;
use tokio::sync::{Mutex, mpsc};

use super::delivery::{Delivery, OtpDelivery};
use super::state::AuthState;
use super::strings::{MAIL_QUEUE_FULL, SIGN_IN_MAIL_NOT_SENT};
use crate::server_log;

const WAITING_MAILS: usize = 1024;
const MAILS_AT_ONCE: usize = 8;
const PAUSES_BEFORE_NEXT_TRY: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];

#[derive(Clone)]
pub(crate) struct MailQueue {
    waiting: mpsc::Sender<OtpDelivery>,
}

impl MailQueue {
    pub(super) fn start(delivery: Delivery, sender: String, state: Arc<Mutex<AuthState>>) -> Self {
        let (waiting, receiver) = mpsc::channel(WAITING_MAILS);
        tokio::spawn(deliver(receiver, delivery, sender, state));
        Self { waiting }
    }

    pub(super) fn add(&self, mail: OtpDelivery) -> Result<(), Box<OtpDelivery>> {
        self.waiting.try_send(mail).map_err(|refused| {
            let mail = refused.into_inner();
            log_unsent(&mail, &t!(MAIL_QUEUE_FULL));
            Box::new(mail)
        })
    }
}

async fn deliver(
    receiver: mpsc::Receiver<OtpDelivery>,
    delivery: Delivery,
    sender: String,
    state: Arc<Mutex<AuthState>>,
) {
    let mails = stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|mail| (mail, receiver))
    });
    mails
        .for_each_concurrent(MAILS_AT_ONCE, |mail| {
            let (delivery, sender, state) = (&delivery, &sender, &state);
            async move {
                if let Err(reason) = send_with_retries(delivery, sender, &mail).await {
                    log_unsent(&mail, &format!("{reason:#}"));
                    state
                        .lock()
                        .await
                        .give_mail_back(&mail.email, mail.handed_over_at);
                }
            }
        })
        .await;
}

async fn send_with_retries(
    delivery: &Delivery,
    sender: &str,
    code: &OtpDelivery,
) -> anyhow::Result<()> {
    let mail = code.mail();
    for pause in PAUSES_BEFORE_NEXT_TRY {
        if delivery.send(sender, &mail).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(pause).await;
    }
    delivery.send(sender, &mail).await
}

fn log_unsent(mail: &OtpDelivery, reason: &str) {
    server_log::write_failure(&t!(SIGN_IN_MAIL_NOT_SENT, address = mail.email), reason);
}
