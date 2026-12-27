use anyhow::anyhow;
use rust_i18n::t;

use super::backups::{back_up, put_back};
use super::programs::{Exchange, Programs};
use super::services::{SERVER, Services, TUNNEL};
use super::strings::{ALREADY_NEWEST, BACKED_UP, UPDATE_UNDONE, UPDATED};
use super::{ServerFolder, ServerSettings, say};
use crate::cloud_catalog::server_records::ServerRecords;

pub async fn update(server: &ServerFolder) -> anyhow::Result<()> {
    let settings = server.settings().await?;
    let exchange = Exchange::prepare(server)?;
    let programs = Programs::in_folder(exchange.next.clone())?;
    let version = programs.newest_version().await?;
    if version == env!("CARGO_PKG_VERSION") {
        std::fs::remove_dir_all(&exchange.next)?;
        say(&t!(ALREADY_NEWEST, version = version));
        return Ok(());
    }
    programs.fetch_host(&version).await?;
    if settings.has_tunnel {
        programs.fetch_tunnel().await?;
    }
    let services = Services::find()?;
    services.stop(SERVER).await?;
    let backup = match ServerRecords::of_database(&server.database()).await {
        Ok(records) => back_up(server, &records).await,
        Err(error) => Err(error),
    };
    let backup = match backup {
        Ok(backup) => backup,
        Err(error) => {
            services.start(SERVER).await?;
            return Err(error);
        }
    };
    say(&t!(BACKED_UP, path = backup.display()));
    exchange.swap()?;
    if let Err(error) = start(&services, settings).await {
        services.stop(SERVER).await?;
        exchange.swap_back()?;
        put_back(server, &backup).await?;
        start(&services, settings).await?;
        let reason = format!("{error:#}");
        return Err(anyhow!(
            t!(UPDATE_UNDONE, version = version, reason = reason).into_owned()
        ));
    }
    exchange.finish()?;
    say(&t!(UPDATED, version = version));
    Ok(())
}

async fn start(services: &Services, settings: ServerSettings) -> anyhow::Result<()> {
    services.start(SERVER).await?;
    services.wait_for_server(settings.port).await?;
    if settings.has_tunnel {
        services.start(TUNNEL).await?;
    }
    Ok(())
}
