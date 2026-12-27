use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::anyhow;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hkdf::Hkdf;
use rust_i18n::t;
use sha2::Sha256;

use super::strings::SECRET_NOT_SEALED;

const PURPOSE: &[u8] = b"acpc-stored-secrets-v1";
const NONCE_BYTES: usize = 12;

#[derive(Clone)]
pub(crate) struct Seal(Aes256Gcm);

impl Seal {
    pub(crate) fn new(signing_key: &[u8; 32]) -> anyhow::Result<Self> {
        let mut key = [0_u8; 32];
        Hkdf::<Sha256>::new(None, signing_key)
            .expand(PURPOSE, &mut key)
            .map_err(|_| not_sealed())?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| not_sealed())?;
        Ok(Self(cipher))
    }

    pub(super) fn close(&self, belongs_to: &str, secret: &str) -> anyhow::Result<String> {
        let mut nonce = [0_u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|_| not_sealed())?;
        let sealed = self
            .0
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: secret.as_bytes(),
                    aad: belongs_to.as_bytes(),
                },
            )
            .map_err(|_| not_sealed())?;
        Ok(STANDARD.encode([nonce.as_slice(), &sealed].concat()))
    }

    pub(super) fn open(&self, belongs_to: &str, sealed: &str) -> Option<String> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, sealed) = bytes.split_at_checked(NONCE_BYTES)?;
        let secret = self
            .0
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: belongs_to.as_bytes(),
                },
            )
            .ok()?;
        String::from_utf8(secret).ok()
    }
}

fn not_sealed() -> anyhow::Error {
    anyhow!(t!(SECRET_NOT_SEALED).into_owned())
}
