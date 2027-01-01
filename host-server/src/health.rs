use std::net::Ipv4Addr;
use std::time::Duration;

use acpc_core::transport::build_https_client;
use anyhow::{Context, ensure};
use axum::Router;
use axum::http::{StatusCode, header::CACHE_CONTROL};
use axum::routing::get;
use rust_i18n::t;

use crate::strings::{HEALTH_ANSWER, HEALTH_NO_ANSWER};

const HEALTH_PATH: &str = "/healthz";
const ANSWER_LIMIT: Duration = Duration::from_secs(4);

pub(crate) fn router() -> Router {
    Router::new().route(
        HEALTH_PATH,
        get(|| async { ([(CACHE_CONTROL, "no-store")], "ok") }),
    )
}

pub async fn check(port: u16) -> anyhow::Result<()> {
    let address = format!("http://{}:{port}{HEALTH_PATH}", Ipv4Addr::LOCALHOST);
    let client =
        build_https_client(|| reqwest::Client::builder().no_proxy().timeout(ANSWER_LIMIT))?;
    let answer = client
        .get(&address)
        .send()
        .await
        .with_context(|| t!(HEALTH_NO_ANSWER, address = address).into_owned())?;
    let status = answer.status();
    ensure!(
        status == StatusCode::OK,
        t!(HEALTH_ANSWER, address = address, status = status).to_string()
    );
    Ok(())
}
