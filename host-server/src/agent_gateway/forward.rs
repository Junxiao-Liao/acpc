use std::convert::Infallible;
use std::error::Error;

use axum::http::header::{
    CONNECTION, CONTENT_LENGTH, HOST, PROXY_AUTHENTICATE, PROXY_AUTHORIZATION, TE, TRAILER,
    TRANSFER_ENCODING, UPGRADE,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use futures_util::TryStreamExt;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, BodyStream, Full, StreamBody};
use hyper::body::{Body as _, Bytes, Frame, Incoming};
use hyper::{Request, Response};
use reqwest::Url;
use rust_i18n::t;

use super::rules::{Question, Refusal, Rules, origin_of};
use super::strings::{NOT_A_PUBLIC_ADDRESS, NOT_REACHED, ONLY_READING, SECRET_FOR_ANOTHER_ADDRESS};

pub(super) type Answer = Response<UnsyncBoxBody<Bytes, reqwest::Error>>;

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
}

impl Clients {
    pub(super) fn new() -> anyhow::Result<Self> {
        let client = || {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
        };
        Ok(Self {
            public: client()
                .dns_resolver(std::sync::Arc::new(super::public_names::PublicNames))
                .build()?,
            trusted: client().build()?,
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
    let headers = passed_on(rules, &url, &parts.headers)?;
    let client = if rules.trusts(&url) {
        &clients.trusted
    } else {
        &clients.public
    };
    let target = match rules.reveal(&url, url.as_str())? {
        Some(revealed) => Url::parse(&revealed).unwrap_or(url),
        None => url,
    };
    let mut outgoing = client.request(parts.method, target).headers(headers);
    if !only_reads {
        let pieces = BodyStream::new(body)
            .try_filter_map(|frame| std::future::ready(Ok(frame.into_data().ok())));
        outgoing = outgoing.body(reqwest::Body::wrap_stream(pieces));
    }
    let answer = outgoing
        .send()
        .await
        .map_err(|error| Failure::NotReached(error.without_url()))?;
    Ok(passed_back(answer))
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
