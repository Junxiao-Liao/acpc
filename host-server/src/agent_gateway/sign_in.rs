use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use super::rules::{Refusal, origin_of};

const TOKEN_FIELDS: [&str; 3] = ["access_token", "refresh_token", "id_token"];
const LEAST_SECONDS_LEFT: u64 = 10 * 60;

pub(crate) type KeepsTokens = Arc<dyn Fn(Tokens) -> BoxFuture<'static, ()> + Send + Sync>;

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct Tokens {
    values: BTreeMap<String, String>,
    placeholders: BTreeMap<String, String>,
    last_answer: Option<LastAnswer>,
}

#[derive(Clone, Deserialize, Serialize)]
struct LastAnswer {
    hidden: Value,
    valid_until: u64,
}

pub(crate) struct SignIn {
    token_address: String,
    origins: BTreeSet<String>,
    tokens: Mutex<Tokens>,
    one_exchange_at_a_time: Semaphore,
    keep: Mutex<Option<KeepsTokens>>,
}

fn belongs_to_a_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

fn start_of_token(text: &str, before: usize) -> usize {
    let bytes = text.as_bytes().get(..before).unwrap_or_default();
    bytes
        .iter()
        .rposition(|byte| !belongs_to_a_token(*byte))
        .map_or(0, |place| place + 1)
}

impl Tokens {
    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn are_mentioned_in(&self, text: &str) -> bool {
        self.values.keys().any(|hidden| text.contains(hidden))
    }

    fn reveal(&self, text: &str) -> String {
        self.values
            .iter()
            .fold(text.to_owned(), |mut text, (hidden, value)| {
                while let Some(place) = text.find(hidden) {
                    let start = start_of_token(&text, place);
                    text.replace_range(start..place + hidden.len(), value);
                }
                text
            })
    }

    fn hide(&mut self, field: &str, value: String) -> String {
        acpc_core::diagnostics::register_secret(&value);
        let placeholder = self
            .placeholders
            .entry(field.to_owned())
            .or_insert_with(|| format!("acpc-hidden-{}", Uuid::new_v4().simple()))
            .clone();
        let shown = match value.rsplit_once('.') {
            Some((claims, _)) if claims.starts_with("ey") && claims.contains('.') => {
                format!("{claims}.{placeholder}")
            }
            _ => placeholder.clone(),
        };
        self.values.insert(placeholder, value);
        shown
    }

    fn hide_answer(&mut self, mut answer: Value) -> Value {
        let mut has_tokens = false;
        for field in TOKEN_FIELDS {
            if let Some(token) = answer.get_mut(field)
                && let Some(value) = token.as_str().map(str::to_owned)
            {
                *token = json!(self.hide(field, value));
                has_tokens = true;
            }
        }
        if has_tokens {
            let lasts = answer.get("expires_in").and_then(Value::as_u64);
            self.last_answer = lasts.map(|lasts| LastAnswer {
                hidden: answer.clone(),
                valid_until: jsonwebtoken::get_current_timestamp() + lasts,
            });
        }
        answer
    }

    fn still_valid(&self) -> Option<Value> {
        let last = self.last_answer.as_ref()?;
        let left = last
            .valid_until
            .checked_sub(jsonwebtoken::get_current_timestamp())
            .filter(|left| *left > LEAST_SECONDS_LEFT)?;
        let mut answer = last.hidden.clone();
        *answer.get_mut("expires_in")? = json!(left);
        Some(answer)
    }
}

impl SignIn {
    pub(crate) fn new(token_address: &str, origins: BTreeSet<String>, tokens: Tokens) -> Arc<Self> {
        for value in tokens.values.values() {
            acpc_core::diagnostics::register_secret(value);
        }
        Arc::new(Self {
            token_address: token_address.to_owned(),
            origins,
            tokens: Mutex::new(tokens),
            one_exchange_at_a_time: Semaphore::new(1),
            keep: Mutex::new(None),
        })
    }

    pub(crate) fn keep_with(&self, keep: KeepsTokens) {
        *self.keeper() = Some(keep);
    }

    pub(crate) fn retire(&self) {
        *self.keeper() = None;
    }

    fn keeper(&self) -> MutexGuard<'_, Option<KeepsTokens>> {
        self.keep.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn tokens(&self) -> Tokens {
        self.locked().clone()
    }

    pub(super) fn gives_tokens_at(&self, url: &Url) -> bool {
        url.as_str() == self.token_address
    }

    pub(super) fn origins(&self) -> &BTreeSet<String> {
        &self.origins
    }

    pub(super) fn reveal(&self, url: &Url, text: &str) -> Result<Option<String>, Refusal> {
        let tokens = self.locked();
        if !tokens.are_mentioned_in(text) {
            return Ok(None);
        }
        if !self.origins.contains(&origin_of(url)) {
            return Err(Refusal::SecretForAnotherAddress);
        }
        Ok(Some(tokens.reveal(text)))
    }

    pub(super) async fn turn_to_exchange(&self) -> Option<SemaphorePermit<'_>> {
        self.one_exchange_at_a_time.acquire().await.ok()
    }

    pub(super) fn known_answer(&self, question: &str) -> Option<Value> {
        let renews = question.contains("refresh_token") && !question.contains("authorization_code");
        renews.then(|| self.locked().still_valid())?
    }

    pub(super) fn revealed_question(&self, question: &str) -> String {
        self.locked().reveal(question)
    }

    pub(super) async fn hide_answer(&self, answer: Value) -> Value {
        let (hidden, tokens) = {
            let mut tokens = self.locked();
            let hidden = tokens.hide_answer(answer);
            (hidden, tokens.clone())
        };
        let keep = self.keeper().clone();
        if let Some(keep) = keep {
            keep(tokens).await;
        }
        hidden
    }

    fn locked(&self) -> MutexGuard<'_, Tokens> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
