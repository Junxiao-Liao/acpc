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
use serde_json::json;
use sha2::Sha256;

#[derive(Clone)]
pub(crate) struct VapidKeys {
    pub public_key_b64: String,
    signing_key: SigningKey,
    pub subject: String,
}

impl VapidKeys {
    pub(crate) fn load(
        public_key_b64: String,
        private_key_raw: &str,
        subject: String,
    ) -> anyhow::Result<Self> {
        let public_bytes = URL_SAFE_NO_PAD
            .decode(public_key_b64.trim())
            .map_err(|_| anyhow!("invalid VAPID public key"))?;
        ensure!(
            public_bytes.len() == 65 && public_bytes[0] == 0x04,
            "VAPID public key must be an uncompressed P-256 point"
        );
        let trimmed = private_key_raw.trim();
        let signing_key = if trimmed.starts_with("-----BEGIN") {
            SigningKey::from_pkcs8_pem(trimmed)
                .map_err(|_| anyhow!("invalid VAPID PKCS8 private key"))?
        } else {
            let bytes = if trimmed.len() == 64
                && trimmed.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                hex::decode(trimmed).map_err(|_| anyhow!("invalid VAPID private key encoding"))?
            } else {
                URL_SAFE_NO_PAD
                    .decode(trimmed)
                    .map_err(|_| anyhow!("invalid VAPID private key encoding"))?
            };
            SigningKey::from_slice(&bytes).map_err(|_| anyhow!("invalid VAPID private key"))?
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
        .map_err(|_| anyhow!("invalid p256dh key"))?;
    let auth_secret = URL_SAFE_NO_PAD
        .decode(subscriber_auth_b64.trim())
        .map_err(|_| anyhow!("invalid auth secret"))?;
    ensure!(auth_secret.len() == 16, "auth secret must be 16 bytes");
    let ua_public = PublicKey::from_sec1_bytes(&ua_pub_bytes)
        .map_err(|_| anyhow!("invalid subscriber public key"))?;

    let mut ephemeral_bytes = [0u8; 32];
    getrandom::fill(&mut ephemeral_bytes).map_err(|_| anyhow!("random generation failed"))?;
    let ephemeral_secret =
        SecretKey::from_slice(&ephemeral_bytes).map_err(|_| anyhow!("invalid ephemeral key"))?;
    let as_public_bytes = ephemeral_secret
        .public_key()
        .to_encoded_point(false)
        .as_bytes()
        .to_vec();
    ensure!(as_public_bytes.len() == 65, "invalid ephemeral public key");

    let shared = diffie_hellman(ephemeral_secret.to_nonzero_scalar(), ua_public.as_affine());
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| anyhow!("random generation failed"))?;

    let mut key_info = Vec::with_capacity(14 + ua_pub_bytes.len() + as_public_bytes.len());
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_pub_bytes);
    key_info.extend_from_slice(&as_public_bytes);

    let prk_hkdf = Hkdf::<Sha256>::new(Some(&auth_secret), shared.raw_secret_bytes().as_slice());
    let mut ikm = [0u8; 32];
    prk_hkdf
        .expand(&key_info, &mut ikm)
        .map_err(|_| anyhow!("hkdf ikm expand failed"))?;

    let content_hkdf = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut cek = [0u8; 16];
    content_hkdf
        .expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| anyhow!("hkdf cek expand failed"))?;
    let mut nonce_bytes = [0u8; 12];
    content_hkdf
        .expand(b"Content-Encoding: nonce\0", &mut nonce_bytes)
        .map_err(|_| anyhow!("hkdf nonce expand failed"))?;

    let mut padded = Vec::with_capacity(plaintext.len() + 1);
    padded.extend_from_slice(plaintext);
    padded.push(0x02);

    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| anyhow!("invalid aes key"))?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), padded.as_slice())
        .map_err(|_| anyhow!("aes-gcm encryption failed"))?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65u8);
    body.extend_from_slice(&as_public_bytes);
    body.extend_from_slice(&ciphertext);
    Ok(body)
}
