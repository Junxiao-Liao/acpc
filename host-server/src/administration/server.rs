use std::path::Path;
use std::time::SystemTime;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Json, State};
use serde::Serialize;
use sysinfo::System;

use crate::DetailedError;
use crate::extract::json_body;
use crate::hosted_auth::HostedAuth;
use crate::mutation::commit;
use crate::server_space::SpaceLimits;

#[derive(Serialize)]
pub(super) struct ServerReport {
    version: &'static str,
    memory: Amount,
    disk: Amount,
    parts: Vec<Part>,
    last_backup_at: Option<u64>,
    limits: SpaceLimits,
    people: Vec<PersonSpace>,
}

#[derive(Serialize)]
struct Amount {
    used: u64,
    total: u64,
}

#[derive(Serialize)]
struct Part {
    name: &'static str,
    bytes: u64,
}

#[derive(Serialize)]
struct PersonSpace {
    email: String,
    bytes: u64,
}

fn memory() -> Amount {
    let mut system = System::new();
    system.refresh_memory();
    Amount {
        used: system.used_memory(),
        total: system.total_memory(),
    }
}

fn last_backup(folder: &Path) -> Option<u64> {
    let made = crate::server_folder::newest_backup(folder)?;
    let since_1970 = made.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(since_1970.as_secs())
}

async fn report(auth: &HostedAuth) -> Result<Json<ServerReport>, DetailedError> {
    let space = auth.space.report().await?;
    let mut people: Vec<_> = space
        .people
        .into_iter()
        .map(|(email, bytes)| PersonSpace { email, bytes })
        .collect();
    people.sort_by_key(|person| std::cmp::Reverse(person.bytes));
    Ok(Json(ServerReport {
        version: env!("CARGO_PKG_VERSION"),
        memory: memory(),
        disk: Amount {
            used: space.disk.total.saturating_sub(space.disk.free),
            total: space.disk.total,
        },
        parts: space
            .parts
            .into_iter()
            .map(|(name, bytes)| Part { name, bytes })
            .collect(),
        last_backup_at: auth.space.backups().and_then(last_backup),
        limits: space.limits,
        people,
    }))
}

pub(super) async fn show(
    State(auth): State<HostedAuth>,
) -> Result<Json<ServerReport>, DetailedError> {
    report(&auth).await
}

pub(super) async fn change_limits(
    State(auth): State<HostedAuth>,
    body: Result<Json<SpaceLimits>, JsonRejection>,
) -> Result<Json<ServerReport>, DetailedError> {
    let limits = json_body(body)?;
    commit(async move {
        auth.space.change_limits(limits).await?;
        report(&auth).await
    })
    .await
}
