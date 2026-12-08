mod config;
mod delivery;
mod routes;
mod smtp;
mod state;
mod token;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

#[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
use tokio::sync::Semaphore;
use tokio::sync::{Mutex, mpsc};

use crate::cloud_catalog::CatalogRoutes;
#[cfg(target_os = "linux")]
use crate::secret_chats::SecretChats;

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
    #[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
    pub(crate) stream_slots: Arc<Semaphore>,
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
            #[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
            stream_slots: Arc::new(Semaphore::new(32)),
            #[cfg(target_os = "linux")]
            secret_chats: None,
        })
    }

    #[cfg(target_os = "linux")]
    pub async fn open_with_secret_chats(path: &Path, runtime_path: &Path) -> anyhow::Result<Self> {
        let mut auth = Self::open(path).await?;
        auth.secret_chats = Some(SecretChats::new(
            crate::hosted_runtime::HostedRuntime::open(runtime_path).await?,
        ));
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

#[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
pub(crate) use routes::{authenticate_session, authenticated_email};
#[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
pub(crate) use state::SessionRecord;

pub fn router(auth: HostedAuth) -> axum::Router {
    routes::router(auth)
}
