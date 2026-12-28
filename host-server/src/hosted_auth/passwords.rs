use std::sync::Arc;

use anyhow::anyhow;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use tokio::sync::Semaphore;

pub(crate) const SHORTEST_PASSWORD: usize = 10;
const LONGEST_PASSWORD_BYTES: usize = 1024;
const MEMORY_KIB: u32 = 19 * 1024;
const ROUNDS: u32 = 2;
const CHECKS_AT_ONCE: usize = 2;

pub(crate) fn is_long_enough(password: &str) -> bool {
    password.chars().count() >= SHORTEST_PASSWORD && password.len() <= LONGEST_PASSWORD_BYTES
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let cost = Params::new(MEMORY_KIB, ROUNDS, 1, None).map_err(|error| anyhow!("{error}"))?;
    let salt = SaltString::generate(&mut OsRng);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, cost)
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| anyhow!("{error}"))
}

pub(super) fn is_password_hash(text: &str) -> bool {
    PasswordHash::new(text).is_ok_and(|hash| hash.hash.is_some())
}

fn matches(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

#[derive(Clone)]
pub(crate) struct Passwords {
    turns: Arc<Semaphore>,
    hash_of_nobody: Arc<str>,
}

impl Passwords {
    pub(super) fn new() -> anyhow::Result<Self> {
        Ok(Self {
            turns: Arc::new(Semaphore::new(CHECKS_AT_ONCE)),
            hash_of_nobody: Arc::from(hash_password("nobody")?),
        })
    }

    pub(super) async fn is_right(
        &self,
        hash: Option<String>,
        password: String,
    ) -> anyhow::Result<bool> {
        if password.len() > LONGEST_PASSWORD_BYTES {
            return Ok(false);
        }
        let nobody = Arc::clone(&self.hash_of_nobody);
        self.work(move || match hash {
            Some(hash) => matches(&hash, &password),
            None => {
                let _ = matches(&nobody, &password);
                false
            }
        })
        .await
    }

    pub(crate) async fn hash(&self, password: String) -> anyhow::Result<String> {
        self.work(move || hash_password(&password)).await?
    }

    async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> anyhow::Result<T> {
        let _turn = self.turns.acquire().await?;
        Ok(tokio::task::spawn_blocking(work).await?)
    }
}
