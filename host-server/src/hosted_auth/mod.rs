mod attempts;
mod config;
mod delivery;
mod mail_allowance;
mod mail_queue;
mod open_codes;
mod open_streams;
mod people;
mod routes;
mod sign_ins;
mod smtp;
mod state;
mod strings;
mod test_mail;
mod token;
mod visitor;

use std::path::Path;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::cloud_catalog::CatalogRoutes;
#[cfg(target_os = "linux")]
use crate::hosted_runtime::HostedRuntime;
use crate::remote_works::RemoteWorks;
#[cfg(target_os = "linux")]
use crate::secret_chats::SecretChats;
#[cfg(target_os = "linux")]
use crate::server_space::ServerSpace;
use crate::web_app::WebApp;
use crate::web_push::WebPushService;

use self::mail_queue::MailQueue;
use self::open_streams::OpenStreams;
use self::people::People;
use self::sign_ins::SignIns;
use self::state::AuthState;
#[cfg(target_os = "linux")]
pub(crate) use config::normalize_origin;

#[derive(Clone)]
pub struct HostedAuth {
    pub(crate) state: Arc<Mutex<AuthState>>,
    pub(crate) people: People,
    pub(crate) signing_key: Arc<[u8; 32]>,
    pub(crate) otp_key: Arc<[u8; 32]>,
    pub(crate) mails: MailQueue,
    pub(crate) public_origin: Arc<str>,
    pub(crate) authority: Arc<str>,
    pub(crate) catalog: CatalogRoutes,
    pub(crate) open_streams: OpenStreams,
    pub(crate) remote_works: RemoteWorks,
    pub(crate) web_push: Option<WebPushService>,
    #[cfg(target_os = "linux")]
    pub(crate) runtime: Option<HostedRuntime>,
    #[cfg(target_os = "linux")]
    pub(crate) space: ServerSpace,
    #[cfg(target_os = "linux")]
    pub(crate) secret_chats: Option<SecretChats>,
}

impl HostedAuth {
    #[cfg(target_os = "linux")]
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        let parts = open_parts(path).await?;
        let space =
            ServerSpace::open(parts.catalog.server_records().ok(), parts.catalog.folder()).await?;
        Ok(Self {
            space,
            state: parts.state,
            people: parts.people,
            signing_key: parts.signing_key,
            otp_key: parts.otp_key,
            mails: parts.mails,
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

    #[cfg(not(target_os = "linux"))]
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        let parts = open_parts(path).await?;
        Ok(Self {
            state: parts.state,
            people: parts.people,
            signing_key: parts.signing_key,
            otp_key: parts.otp_key,
            mails: parts.mails,
            public_origin: parts.public_origin,
            authority: parts.authority,
            catalog: parts.catalog,
            open_streams: parts.open_streams,
            remote_works: parts.remote_works,
            web_push: parts.web_push,
        })
    }

    #[cfg(target_os = "linux")]
    pub async fn shutdown(&self) {
        self.catalog.shutdown().await;
        self.remote_works.stop_all().await;
        if let Some(secret_chats) = &self.secret_chats {
            secret_chats.stop_all().await;
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub async fn shutdown(&self) {
        self.catalog.shutdown().await;
        self.remote_works.stop_all().await;
    }

    #[cfg(target_os = "linux")]
    pub fn back_up_daily(&self, server: crate::server_folder::ServerFolder) {
        self.space.count_backups_in(server.backups());
        if let Ok(records) = self.catalog.server_records() {
            tokio::spawn(crate::server_folder::back_up_daily(server, records));
        }
    }

    pub(crate) async fn end_everything_of(&self, email: &str) {
        self.state.lock().await.end_all_of(email);
        self.catalog.stop_turns_of(email);
        self.end_secret_chats_of(email.to_owned());
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn forget_harness_settings_of(
        &self,
        email: &str,
    ) -> Result<(), crate::ApiError> {
        match &self.runtime {
            Some(runtime) => runtime.harnesses().forget_person(email).await,
            None => Ok(()),
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) async fn forget_harness_settings_of(&self, _: &str) -> Result<(), crate::ApiError> {
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn end_secret_chats_of(&self, owner: String) {
        if let Some(secret_chats) = self.secret_chats.clone() {
            tokio::spawn(async move { secret_chats.end_all_of(&owner).await });
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn end_secret_chats_of(&self, _owner: String) {}

    #[cfg(target_os = "linux")]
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
    otp_key: Arc<[u8; 32]>,
    mails: MailQueue,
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
    let people = match &settings.admin {
        Some(admin) => People::managed_by(admin, catalog.people(&settings.allowlist).await?),
        None => People::from_settings(settings.allowlist),
    };
    let otp_key = token::derive_otp_key(&settings.signing_key)?;
    let ended = catalog
        .ended_sign_ins(jsonwebtoken::get_current_timestamp())
        .await?;
    let state = Arc::new(Mutex::new(AuthState::new(SignIns::with_ended(ended))));
    let mails = MailQueue::start(settings.delivery, settings.sender, Arc::clone(&state));
    Ok(AuthParts {
        state,
        people,
        signing_key: Arc::new(settings.signing_key),
        otp_key: Arc::new(otp_key),
        mails,
        public_origin: Arc::from(settings.public_origin),
        authority: Arc::from(settings.authority),
        catalog,
        open_streams: OpenStreams::default(),
        remote_works: RemoteWorks::default(),
        web_push: settings.web_push,
    })
}

#[cfg(target_os = "linux")]
async fn sweep_cloud_orphans(runtime: &HostedRuntime, catalog: &CatalogRoutes) {
    if let Some(chat_ids) = catalog.all_chat_ids().await {
        runtime.sweep_workspace_orphans(&chat_ids).await;
    }
}

pub(crate) use config::normalize_email;
pub(crate) use open_streams::OpenStream;
pub(crate) use routes::{authenticate_session, authenticated_email};
pub(crate) use state::SessionRecord;
pub use test_mail::send_test_mail;

pub fn router(auth: HostedAuth, web_app: Option<WebApp>) -> axum::Router {
    routes::router(auth, web_app)
}
