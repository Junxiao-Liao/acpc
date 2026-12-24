mod config;
mod delivery;
mod routes;
mod smtp;
mod state;
mod strings;
mod token;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use tokio::sync::{Mutex, Semaphore, mpsc};

use crate::cloud_catalog::CatalogRoutes;
#[cfg(target_os = "linux")]
use crate::hosted_runtime::HostedRuntime;
use crate::remote_works::RemoteWorks;
#[cfg(target_os = "linux")]
use crate::secret_chats::SecretChats;
use crate::web_push::WebPushService;

use self::delivery::OtpDelivery;
use self::state::AuthState;

#[derive(Clone)]
pub struct HostedAuth {
    pub(crate) state: Arc<Mutex<AuthState>>,
    pub(crate) allowlist: Arc<BTreeSet<String>>,
    pub(crate) signing_key: Arc<[u8; 32]>,
    pub(crate) otp_key: Arc<[u8; 32]>,
    pub(crate) queue: mpsc::Sender<OtpDelivery>,
    pub(crate) public_origin: Arc<str>,
    pub(crate) authority: Arc<str>,
    catalog: CatalogRoutes,
    pub(crate) stream_slots: Arc<Semaphore>,
    pub(crate) remote_works: RemoteWorks,
    pub(crate) web_push: Option<WebPushService>,
    #[cfg(target_os = "linux")]
    pub(crate) runtime: Option<HostedRuntime>,
    #[cfg(target_os = "linux")]
    pub(crate) secret_chats: Option<SecretChats>,
}

impl HostedAuth {
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        let settings = config::load(path).await?;
        let catalog = CatalogRoutes::open(settings.cloud_database.as_deref()).await?;
        let otp_key = token::derive_otp_key(&settings.signing_key)?;
        let (queue, receiver) = mpsc::channel(32);
        tokio::spawn(deliver(
            receiver,
            settings.delivery,
            settings.sender.clone(),
        ));
        Ok(Self {
            state: Arc::new(Mutex::new(AuthState::default())),
            allowlist: Arc::new(settings.allowlist),
            signing_key: Arc::new(settings.signing_key),
            otp_key: Arc::new(otp_key),
            queue,
            public_origin: Arc::from(settings.public_origin),
            authority: Arc::from(settings.authority),
            catalog,
            stream_slots: Arc::new(Semaphore::new(32)),
            remote_works: RemoteWorks::default(),
            web_push: settings.web_push,
            #[cfg(target_os = "linux")]
            runtime: None,
            #[cfg(target_os = "linux")]
            secret_chats: None,
        })
    }

    pub async fn shutdown(&self) {
        self.catalog.shutdown().await;
        self.remote_works.stop_all().await;
        #[cfg(target_os = "linux")]
        if let Some(secret_chats) = &self.secret_chats {
            secret_chats.stop_all().await;
        }
    }

    #[cfg(target_os = "linux")]
    pub async fn open_with_secret_chats(path: &Path, runtime_path: &Path) -> anyhow::Result<Self> {
        let mut auth = Self::open(path).await?;
        let runtime = crate::hosted_runtime::HostedRuntime::open(runtime_path).await?;
        #[cfg(feature = "cloud-catalog")]
        if let Some(chat_ids) = auth.catalog.all_chat_ids().await {
            runtime.sweep_workspace_orphans(&chat_ids).await;
        }
        auth.secret_chats = Some(SecretChats::new(runtime.clone(), auth.web_push.clone()));
        auth.runtime = Some(runtime);
        Ok(auth)
    }
}

async fn deliver(
    mut receiver: mpsc::Receiver<OtpDelivery>,
    delivery: delivery::Delivery,
    sender: String,
) {
    while let Some(message) = receiver.recv().await {
        let _ = delivery.send(&sender, &message).await;
    }
}

pub(crate) use routes::{authenticate_session, authenticated_email};
pub(crate) use state::SessionRecord;

pub fn router(auth: HostedAuth) -> axum::Router {
    routes::router(auth)
}
