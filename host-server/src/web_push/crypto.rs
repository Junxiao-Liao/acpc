use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit, Nonce};
use anyhow::{anyhow, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::ecdh::diffie_hellman;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::pkcs8::DecodePrivateKey;
use p256::{PublicKey, SecretKey};
use rust_i18n::t;
use serde_json::json;
use sha2::Sha256;

use super::strings::{
    AES_GCM_ENCRYPTION_FAILED, AUTH_SECRET_MUST_BE_16_BYTES, HKDF_CEK_EXPAND_FAILED,
    HKDF_IKM_EXPAND_FAILED, HKDF_NONCE_EXPAND_FAILED, INVALID_AES_KEY, INVALID_AUTH_SECRET,
    INVALID_EPHEMERAL_KEY, INVALID_EPHEMERAL_PUBLIC_KEY, INVALID_P256DH_KEY,
    INVALID_SUBSCRIBER_PUBLIC_KEY, INVALID_VAPID_PKCS8_PRIVATE_KEY, INVALID_VAPID_PRIVATE_KEY,
    INVALID_VAPID_PRIVATE_KEY_ENCODING, INVALID_VAPID_PUBLIC_KEY, RANDOM_GENERATION_FAILED,
    VAPID_PUBLIC_KEY_NOT_UNCOMPRESSED,
};

#[derive(Clone)]
pub(crate) struct VapidKeys {
    pub public_key_b64: String,
    signing_key: SigningKey,
    pub subject: String,
}

pub(crate) struct NewVapidKeys {
    pub public_key: String,
    pub private_key: String,
}

impl NewVapidKeys {
    pub(crate) fn make() -> anyhow::Result<Self> {
        let mut bytes = [0_u8; 32];
        let secret = loop {
            getrandom::fill(&mut bytes)
                .map_err(|_| anyhow!(t!(RANDOM_GENERATION_FAILED).to_string()))?;
            if let Ok(secret) = SecretKey::from_slice(&bytes) {
                break secret;
            }
        };
        let public_key = secret.public_key().to_encoded_point(false);
        Ok(Self {
            public_key: URL_SAFE_NO_PAD.encode(public_key.as_bytes()),
            private_key: hex::encode(secret.to_bytes()),
        })
    }
}

impl VapidKeys {
    pub(crate) fn load(
        public_key_b64: &str,
        private_key_raw: &str,
        subject: String,
    ) -> anyhow::Result<Self> {
        let public_bytes = URL_SAFE_NO_PAD
            .decode(public_key_b64.trim())
            .map_err(|_| anyhow!(t!(INVALID_VAPID_PUBLIC_KEY).to_string()))?;
        ensure!(
            public_bytes.len() == 65 && public_bytes.first() == Some(&0x04),
            t!(VAPID_PUBLIC_KEY_NOT_UNCOMPRESSED).to_string()
        );
        let trimmed = private_key_raw.trim();
        let signing_key = if trimmed.starts_with("-----BEGIN") {
            SigningKey::from_pkcs8_pem(trimmed)
                .map_err(|_| anyhow!(t!(INVALID_VAPID_PKCS8_PRIVATE_KEY).to_string()))?
        } else {
            let bytes =
                if trimmed.len() == 64 && trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    hex::decode(trimmed)
                        .map_err(|_| anyhow!(t!(INVALID_VAPID_PRIVATE_KEY_ENCODING).to_string()))?
                } else {
                    URL_SAFE_NO_PAD
                        .decode(trimmed)
                        .map_err(|_| anyhow!(t!(INVALID_VAPID_PRIVATE_KEY_ENCODING).to_string()))?
                };
            SigningKey::from_slice(&bytes)
                .map_err(|_| anyhow!(t!(INVALID_VAPID_PRIVATE_KEY).to_string()))?
        };
        Ok(Self {
            public_key_b64: public_key_b64.trim().to_owned(),
            signing_key,
            subject,
        })
    }

    pub(crate) fn authorization_header(
        &self,
        audience: &str,
        exp_unix: u64,
    ) -> anyhow::Result<String> {
        let header = URL_SAFE_NO_PAD.encode(r#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = json!({
            "aud": audience,
            "exp": exp_unix,
            "sub": self.subject,
        });
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
        let signing_input = format!("{header}.{payload}");
        let signature: Signature = self.signing_key.sign(signing_input.as_bytes());
        let encoded_sig = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        Ok(format!(
            "vapid t={signing_input}.{encoded_sig}, k={}",
            self.public_key_b64
        ))
    }
}

pub(crate) fn encrypt_aes128gcm(
    plaintext: &[u8],
    subscriber_p256dh_b64: &str,
    subscriber_auth_b64: &str,
) -> anyhow::Result<Vec<u8>> {
    let ua_pub_bytes = URL_SAFE_NO_PAD
        .decode(subscriber_p256dh_b64.trim())
        .map_err(|_| anyhow!(t!(INVALID_P256DH_KEY).to_string()))?;
    let auth_secret = URL_SAFE_NO_PAD
        .decode(subscriber_auth_b64.trim())
        .map_err(|_| anyhow!(t!(INVALID_AUTH_SECRET).to_string()))?;
    ensure!(
        auth_secret.len() == 16,
        t!(AUTH_SECRET_MUST_BE_16_BYTES).to_string()
    );
    let ua_public = PublicKey::from_sec1_bytes(&ua_pub_bytes)
        .map_err(|_| anyhow!(t!(INVALID_SUBSCRIBER_PUBLIC_KEY).to_string()))?;

    let mut ephemeral_bytes = [0u8; 32];
    getrandom::fill(&mut ephemeral_bytes)
        .map_err(|_| anyhow!(t!(RANDOM_GENERATION_FAILED).to_string()))?;
    let ephemeral_secret = SecretKey::from_slice(&ephemeral_bytes)
        .map_err(|_| anyhow!(t!(INVALID_EPHEMERAL_KEY).to_string()))?;
    let as_public_bytes = ephemeral_secret
        .public_key()
        .to_encoded_point(false)
        .as_bytes()
        .to_vec();
    ensure!(
        as_public_bytes.len() == 65,
        t!(INVALID_EPHEMERAL_PUBLIC_KEY).to_string()
    );

    let shared = diffie_hellman(ephemeral_secret.to_nonzero_scalar(), ua_public.as_affine());
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| anyhow!(t!(RANDOM_GENERATION_FAILED).to_string()))?;

    let mut key_info = Vec::with_capacity(14 + ua_pub_bytes.len() + as_public_bytes.len());
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_pub_bytes);
    key_info.extend_from_slice(&as_public_bytes);

    let prk_hkdf = Hkdf::<Sha256>::new(Some(&auth_secret), shared.raw_secret_bytes().as_slice());
    let mut ikm = [0u8; 32];
    prk_hkdf
        .expand(&key_info, &mut ikm)
        .map_err(|_| anyhow!(t!(HKDF_IKM_EXPAND_FAILED).to_string()))?;

    let content_hkdf = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut cek = [0u8; 16];
    content_hkdf
        .expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| anyhow!(t!(HKDF_CEK_EXPAND_FAILED).to_string()))?;
    let mut nonce_bytes = [0u8; 12];
    content_hkdf
        .expand(b"Content-Encoding: nonce\0", &mut nonce_bytes)
        .map_err(|_| anyhow!(t!(HKDF_NONCE_EXPAND_FAILED).to_string()))?;

    let mut padded = Vec::with_capacity(plaintext.len() + 1);
    padded.extend_from_slice(plaintext);
    padded.push(0x02);

    let cipher =
        Aes128Gcm::new_from_slice(&cek).map_err(|_| anyhow!(t!(INVALID_AES_KEY).to_string()))?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), padded.as_slice())
        .map_err(|_| anyhow!(t!(AES_GCM_ENCRYPTION_FAILED).to_string()))?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65u8);
    body.extend_from_slice(&as_public_bytes);
    body.extend_from_slice(&ciphertext);
    Ok(body)
}
