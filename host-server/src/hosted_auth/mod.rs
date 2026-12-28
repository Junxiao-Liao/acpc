mod accounts;
mod attempts;
mod config;
mod names;
mod open_streams;
mod passwords;
mod people;
mod routes;
mod sign_ins;
mod state;
mod strings;
mod token;
mod visitor;

use std::path::Path;
use std::sync::Arc;

use rust_i18n::t;
use tokio::sync::Mutex;

use crate::cloud_catalog::CatalogRoutes;
use crate::hosted_runtime::HostedRuntime;
use crate::remote_works::RemoteWorks;
use crate::secret_chats::SecretChats;
use crate::server_log;
use crate::server_space::ServerSpace;
use crate::web_app::WebApp;
use crate::web_push::WebPushService;

use self::open_streams::OpenStreams;
use self::passwords::Passwords;
use self::people::People;
use self::sign_ins::SignIns;
use self::state::AuthState;
use self::strings::{LOG_STARTED, LOG_STOPPED};
pub(crate) use config::normalize_origin;

#[derive(Clone)]
pub struct HostedAuth {
    pub(crate) state: Arc<Mutex<AuthState>>,
    pub(crate) people: People,
    pub(crate) signing_key: Arc<[u8; 32]>,
    pub(crate) passwords: Passwords,
    pub(crate) public_origin: Arc<str>,
    pub(crate) authority: Arc<str>,
    pub(crate) catalog: CatalogRoutes,
    pub(crate) open_streams: OpenStreams,
    pub(crate) remote_works: RemoteWorks,
    pub(crate) web_push: Option<WebPushService>,
    pub(crate) runtime: Option<HostedRuntime>,
    pub(crate) space: ServerSpace,
    pub(crate) secret_chats: Option<SecretChats>,
}

impl HostedAuth {
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        let parts = open_parts(path).await?;
        let space =
            ServerSpace::open(parts.catalog.server_records().ok(), parts.catalog.folder()).await?;
        Ok(Self {
            space,
            state: parts.state,
            people: parts.people,
            signing_key: parts.signing_key,
            passwords: parts.passwords,
            public_origin: parts.public_origin,
            authority: parts.authority,
            catalog: parts.catalog,
            open_streams: parts.open_streams,
            remote_works: parts.remote_works,
            web_push: parts.web_push,
            runtime: None,
            secret_chats: None,
        })
    }

    pub fn tell_started(&self) {
        if let Ok(records) = self.catalog.server_records() {
            server_log::keep_in(records);
        }
        server_log::write_event(&t!(LOG_STARTED, version = env!("CARGO_PKG_VERSION")));
    }

    pub async fn shutdown(&self) {
        self.catalog.shutdown().await;
        self.remote_works.stop_all().await;
        if let Some(secret_chats) = &self.secret_chats {
            secret_chats.stop_all().await;
        }
        server_log::write_event(&t!(LOG_STOPPED));
        server_log::finish_writing().await;
    }

    pub fn back_up_daily(&self, server: crate::server_folder::ServerFolder) {
        self.space.count_backups_in(server.backups());
        if let Ok(records) = self.catalog.server_records() {
            tokio::spawn(crate::server_folder::back_up_daily(server, records));
        }
    }

    pub(crate) async fn end_everything_of(&self, name: &str) {
        self.state.lock().await.end_all_of(name);
        self.catalog.stop_turns_of(name);
        self.end_secret_chats_of(name.to_owned());
    }

    pub(crate) async fn forget_harness_settings_of(
        &self,
        name: &str,
    ) -> Result<(), crate::ApiError> {
        match &self.runtime {
            Some(runtime) => runtime.harnesses().forget_person(name).await,
            None => Ok(()),
        }
    }

    pub(crate) fn end_secret_chats_of(&self, owner: String) {
        if let Some(secret_chats) = self.secret_chats.clone() {
            tokio::spawn(async move { secret_chats.end_all_of(&owner).await });
        }
    }

    pub async fn open_with_secret_chats(path: &Path, runtime_path: &Path) -> anyhow::Result<Self> {
        let mut auth = Self::open(path).await?;
        let stored = match auth.catalog.server_records() {
            Ok(records) => Some(crate::harnesses::StoredSettings::new(
                records,
                &auth.signing_key,
            )?),
            Err(_) => None,
        };
        let opening =
            crate::hosted_runtime::HostedRuntime::open(runtime_path, stored, auth.space.clone());
        let runtime = Box::pin(opening).await?;
        sweep_cloud_orphans(&runtime, &auth.catalog).await;
        auth.secret_chats = Some(SecretChats::new(runtime.clone(), auth.web_push.clone()));
        auth.runtime = Some(runtime);
        auth.catalog.go_on_waiting(&auth).await?;
        Ok(auth)
    }
}

struct AuthParts {
    state: Arc<Mutex<AuthState>>,
    people: People,
    signing_key: Arc<[u8; 32]>,
    passwords: Passwords,
    public_origin: Arc<str>,
    authority: Arc<str>,
    catalog: CatalogRoutes,
    open_streams: OpenStreams,
    remote_works: RemoteWorks,
    web_push: Option<WebPushService>,
}

async fn open_parts(path: &Path) -> anyhow::Result<AuthParts> {
    let settings = config::load(path).await?;
    let catalog = CatalogRoutes::open(settings.cloud_database.as_deref()).await?;
    let accounts = catalog
        .accounts(&settings.admin, settings.admin_password_hash)
        .await?;
    let people = People::new(&settings.admin, accounts);
    let ended = catalog
        .ended_sign_ins(jsonwebtoken::get_current_timestamp())
        .await?;
    let state = Arc::new(Mutex::new(AuthState::new(SignIns::with_ended(ended))));
    Ok(AuthParts {
        state,
        people,
        signing_key: Arc::new(settings.signing_key),
        passwords: Passwords::new()?,
        public_origin: Arc::from(settings.public_origin),
        authority: Arc::from(settings.authority),
        catalog,
        open_streams: OpenStreams::default(),
        remote_works: RemoteWorks::default(),
        web_push: settings.web_push,
    })
}

async fn sweep_cloud_orphans(runtime: &HostedRuntime, catalog: &CatalogRoutes) {
    if let Some(chat_ids) = catalog.all_chat_ids().await {
        runtime.sweep_workspace_orphans(&chat_ids).await;
    }
}

pub(crate) use names::normalize_name;
pub(crate) use open_streams::OpenStream;
pub use passwords::hash_password;
pub(crate) use passwords::{SHORTEST_PASSWORD, is_long_enough};
pub(crate) use people::Account;
pub(crate) use routes::{authenticate_session, authenticated_name};
pub(crate) use state::SessionRecord;

pub fn router(auth: HostedAuth, web_app: Option<WebApp>) -> axum::Router {
    routes::router(auth, web_app)
}
