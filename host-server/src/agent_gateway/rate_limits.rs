use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderMap, StatusCode};
use hyper::body::Bytes;
use serde::Deserialize;
use tokio::sync::Mutex as Turn;
use tokio::time::Instant;

const LONGEST_HOLD: Duration = Duration::from_secs(45);
const LONGEST_PAUSE: Duration = Duration::from_secs(10);
const FIRST_PAUSE: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Allowance {
    origin: String,
    credential: u64,
    model: String,
}

#[derive(Default)]
pub(super) struct RateLimits {
    lines: Mutex<HashMap<Allowance, Arc<Line>>>,
}

#[derive(Default)]
struct Line {
    turn: Turn<()>,
    limit: Mutex<Option<Limit>>,
}

#[derive(Clone, Copy)]
struct Limit {
    ends: Instant,
    refusals: u32,
}

#[derive(Deserialize)]
struct NamedModel {
    model: String,
}

impl Allowance {
    pub(super) fn of(origin: String, credential: &[String], path: &str, body: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        credential.hash(&mut hasher);
        let named = serde_json::from_slice::<NamedModel>(body);
        Self {
            origin,
            credential: hasher.finish(),
            model: named.map_or_else(|_| path.to_owned(), |named| named.model),
        }
    }
}

impl RateLimits {
    pub(super) async fn send_in_turn<Sending>(
        &self,
        allowance: Allowance,
        body: Bytes,
        send: impl Fn(Bytes) -> Sending,
    ) -> Result<reqwest::Response, reqwest::Error>
    where
        Sending: Future<Output = Result<reqwest::Response, reqwest::Error>>,
    {
        let line = self.line(allowance);
        let give_up = Instant::now() + LONGEST_HOLD;
        let mut turn = None;
        loop {
            if turn.is_none() && line.limit().is_some() {
                turn = tokio::time::timeout_at(give_up, line.turn.lock())
                    .await
                    .ok();
            }
            if let Some(limit) = line.limit() {
                tokio::time::sleep_until(limit.ends.min(give_up)).await;
            }
            let answer = send(body.clone()).await?;
            if answer.status() != StatusCode::TOO_MANY_REQUESTS {
                if turn.is_some() {
                    line.change(|_| None);
                }
                return Ok(answer);
            }
            let Some(asked) = pause_asked_for(answer.headers()) else {
                return Ok(answer);
            };
            let ends = line.refused(asked);
            if ends >= give_up {
                return Ok(answer);
            }
        }
    }

    fn line(&self, allowance: Allowance) -> Arc<Line> {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.retain(|_, line| Arc::strong_count(line) > 1 || line.is_still_limited());
        Arc::clone(lines.entry(allowance).or_default())
    }
}

impl Line {
    fn limit(&self) -> Option<Limit> {
        *self.limit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_still_limited(&self) -> bool {
        self.limit()
            .is_some_and(|limit| limit.ends > Instant::now())
    }

    fn change(&self, change: impl FnOnce(Option<Limit>) -> Option<Limit>) {
        let mut limit = self.limit.lock().unwrap_or_else(PoisonError::into_inner);
        *limit = change(*limit);
    }

    fn refused(&self, asked: Duration) -> Instant {
        let now = Instant::now();
        let refusals = self.limit().map_or(0, |limit| limit.refusals);
        let growing = FIRST_PAUSE
            .saturating_mul(1 << refusals.min(8))
            .min(LONGEST_PAUSE);
        let ends = now + asked.max(growing);
        self.change(|earlier| {
            Some(Limit {
                ends: earlier.map_or(ends, |earlier| earlier.ends.max(ends)),
                refusals: refusals + 1,
            })
        });
        ends
    }
}

fn pause_asked_for(headers: &HeaderMap) -> Option<Duration> {
    let seconds = headers.get(RETRY_AFTER)?.to_str().ok()?;
    let seconds: f64 = seconds.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds)
        .ok()
        .filter(|pause| *pause <= LONGEST_HOLD)
}
