use std::convert::Infallible;
use std::error::Error;

use acpc_core::transport::build_https_client;
use axum::http::header::{
    ACCEPT_ENCODING, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST, PROXY_AUTHENTICATE,
    PROXY_AUTHORIZATION, TE, TRAILER, TRANSFER_ENCODING, UPGRADE,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use futures_util::TryStreamExt;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, BodyStream, Collected, Full, Limited, StreamBody};
use hyper::body::{Body as _, Bytes, Frame, Incoming};
use hyper::{Request, Response};
use reqwest::Url;
use rust_i18n::t;

use super::rate_limits::{Allowance, RateLimits};
use super::rules::{Question, Refusal, Rules, origin_of};
use super::sign_in::SignIn;
use super::strings::{
    NOT_A_PUBLIC_ADDRESS, NOT_A_TOKEN_REQUEST, NOT_REACHED, ONLY_READING,
    SECRET_FOR_ANOTHER_ADDRESS,
};
use super::this_server;

pub(super) type Answer = Response<UnsyncBoxBody<Bytes, reqwest::Error>>;

const LONGEST_TOKEN_REQUEST: usize = 256 * 1024;
const LONGEST_REPEATABLE_REQUEST: u64 = 16 * 1024 * 1024;

const BETWEEN_NEIGHBOURS_ONLY: [HeaderName; 8] = [
    CONNECTION,
    PROXY_AUTHENTICATE,
    PROXY_AUTHORIZATION,
    TE,
    TRAILER,
    TRANSFER_ENCODING,
    UPGRADE,
    HeaderName::from_static("proxy-connection"),
];

pub(super) struct Clients {
    public: reqwest::Client,
    trusted: reqwest::Client,
    rate_limits: RateLimits,
}

impl Clients {
    pub(super) fn new() -> anyhow::Result<Self> {
        let client = || {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
        };
        Ok(Self {
            public: build_https_client(|| {
                client().dns_resolver(std::sync::Arc::new(super::public_names::PublicNames))
            })?,
            trusted: build_https_client(|| {
                client()
                    .resolve_to_addrs(this_server::NAME_IN_CONTAINERS, &this_server::addresses())
            })?,
            rate_limits: RateLimits::default(),
        })
    }
}

pub(super) async fn forward(
    clients: &Clients,
    rules: &Rules,
    url: Url,
    request: Request<Incoming>,
) -> Answer {
    let origin = origin_of(&url);
    match send(clients, rules, url, request).await {
        Ok(answer) => answer,
        Err(Failure::Refused(refusal)) => refused(refusal, &origin),
        Err(Failure::NotReached(error)) if innermost(&error) == t!(NOT_A_PUBLIC_ADDRESS) => {
            refused(Refusal::NotPublic, &origin)
        }
        Err(Failure::NotReached(error)) => plain(
            StatusCode::BAD_GATEWAY,
            &t!(NOT_REACHED, origin = origin, reason = innermost(&error)),
        ),
    }
}

enum Failure {
    Refused(Refusal),
    NotReached(reqwest::Error),
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

async fn send(
    clients: &Clients,
    rules: &Rules,
    url: Url,
    request: Request<Incoming>,
) -> Result<Answer, Failure> {
    let (parts, body) = request.into_parts();
    let only_reads = matches!(parts.method, Method::GET | Method::HEAD) && body.is_end_stream();
    rules.check(&Question {
        url: &url,
        only_reads,
    })?;
    let mut headers = passed_on(rules, &url, &parts.headers)?;
    let client = if rules.trusts(&url) {
        &clients.trusted
    } else {
        &clients.public
    };
    if parts.method == Method::POST
        && let Some(sign_in) = rules.token_service(&url)
    {
        headers.remove(CONTENT_LENGTH);
        headers.remove(ACCEPT_ENCODING);
        let asking = client.post(url).headers(headers);
        return exchange_tokens(sign_in, asking, body).await;
    }
    let target = match rules.reveal(&url, url.as_str())? {
        Some(revealed) => Url::parse(&revealed).unwrap_or(url),
        None => url,
    };
    let not_reached = |error: reqwest::Error| Failure::NotReached(error.without_url());
    let credential = revealed_values(&parts.headers, &headers);
    let is_repeatable = parts.method == Method::POST
        && !credential.is_empty()
        && length_of(&headers).is_some_and(|length| length <= LONGEST_REPEATABLE_REQUEST);
    if is_repeatable {
        let Ok(body) = body.collect().await.map(Collected::to_bytes) else {
            return Ok(plain(StatusCode::BAD_REQUEST, ""));
        };
        let allowance = Allowance::of(origin_of(&target), &credential, target.path(), &body);
        let send = |body: Bytes| {
            client
                .post(target.clone())
                .headers(headers.clone())
                .body(body)
                .send()
        };
        let answer = clients
            .rate_limits
            .send_in_turn(allowance, body, send)
            .await;
        return answer.map(passed_back).map_err(not_reached);
    }
    let mut outgoing = client.request(parts.method, target).headers(headers);
    if !only_reads {
        let pieces = BodyStream::new(body)
            .try_filter_map(|frame| std::future::ready(Ok(frame.into_data().ok())));
        outgoing = outgoing.body(reqwest::Body::wrap_stream(pieces));
    }
    let answer = outgoing.send().await.map_err(not_reached)?;
    Ok(passed_back(answer))
}

async fn exchange_tokens(
    sign_in: &SignIn,
    asking: reqwest::RequestBuilder,
    body: Incoming,
) -> Result<Answer, Failure> {
    let unreadable = || plain(StatusCode::BAD_REQUEST, &t!(NOT_A_TOKEN_REQUEST));
    let Ok(question) = Limited::new(body, LONGEST_TOKEN_REQUEST).collect().await else {
        return Ok(unreadable());
    };
    let Ok(question) = String::from_utf8(question.to_bytes().to_vec()) else {
        return Ok(unreadable());
    };
    let _turn = sign_in.turn_to_exchange().await;
    if let Some(known) = sign_in.known_answer(&question) {
        return Ok(json_answer(StatusCode::OK, &known));
    }
    let not_reached = |error: reqwest::Error| Failure::NotReached(error.without_url());
    let answer = asking
        .body(sign_in.revealed_question(&question))
        .send()
        .await
        .map_err(not_reached)?;
    let status = answer.status();
    let text = answer.text().await.map_err(not_reached)?;
    match serde_json::from_str(&text) {
        Ok(answer) => Ok(json_answer(status, &sign_in.hide_answer(answer).await)),
        Err(_) => Ok(plain(status, "")),
    }
}

fn json_answer(status: StatusCode, answer: &serde_json::Value) -> Answer {
    let mut response = plain(status, &answer.to_string());
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

fn passed_on(rules: &Rules, url: &Url, headers: &HeaderMap) -> Result<HeaderMap, Refusal> {
    headers
        .iter()
        .filter(|(name, _)| **name != HOST && !BETWEEN_NEIGHBOURS_ONLY.contains(name))
        .map(|(name, value)| {
            let revealed = match value.to_str() {
                Ok(text) => rules.reveal(url, text)?,
                Err(_) => None,
            };
            let value = revealed
                .and_then(|text| HeaderValue::from_str(&text).ok())
                .unwrap_or_else(|| value.clone());
            Ok((name.clone(), value))
        })
        .collect()
}

fn revealed_values(asked: &HeaderMap, sent: &HeaderMap) -> Vec<String> {
    sent.iter()
        .filter(|(name, value)| !asked.get_all(*name).iter().any(|before| before == *value))
        .map(|(_, value)| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .collect()
}

fn length_of(headers: &HeaderMap) -> Option<u64> {
    headers.get(CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

fn passed_back(answer: reqwest::Response) -> Answer {
    let status = answer.status();
    let headers = answer
        .headers()
        .iter()
        .filter(|(name, _)| !BETWEEN_NEIGHBOURS_ONLY.contains(name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let body = StreamBody::new(answer.bytes_stream().map_ok(Frame::data)).boxed_unsync();
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn refused(refusal: Refusal, origin: &str) -> Answer {
    let reason = match refusal {
        Refusal::NotPublic => t!(NOT_A_PUBLIC_ADDRESS),
        Refusal::OnlyReading => t!(ONLY_READING, origin = origin),
        Refusal::SecretForAnotherAddress => t!(SECRET_FOR_ANOTHER_ADDRESS, origin = origin),
    };
    plain(StatusCode::FORBIDDEN, &reason)
}

pub(super) fn plain(status: StatusCode, text: &str) -> Answer {
    let body = Full::new(Bytes::from(text.to_owned()))
        .map_err(|never: Infallible| match never {})
        .boxed_unsync();
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from(text.len()));
    response
}

fn innermost(error: &reqwest::Error) -> String {
    let mut cause: &dyn Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
