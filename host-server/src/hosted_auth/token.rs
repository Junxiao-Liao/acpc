use anyhow::anyhow;
use hmac::{Hmac, Mac};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::strings::INVALID_SIGNING_KEY;
use crate::hosted_auth::state::SessionRecord;

pub(crate) const SESSION_LIFETIME_SECONDS: u64 = 30 * 24 * 60 * 60;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Claims {
    pub sub: String,
    pub jti: Uuid,
    pub iat: u64,
    pub exp: u64,
    pub iss: String,
    pub aud: String,
}

pub(crate) fn derive_otp_key(signing_key: &[u8; 32]) -> anyhow::Result<[u8; 32]> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(signing_key)
        .map_err(|_| anyhow!(t!(INVALID_SIGNING_KEY).to_string()))?;
    mac.update(b"acpc-otp-key-v1");
    let output = mac.finalize().into_bytes();
    let mut key = [0_u8; 32];
    key.copy_from_slice(&output);
    Ok(key)
}

pub(crate) fn otp_digest(otp_key: &[u8; 32], email: &str, code: &str) -> anyhow::Result<[u8; 32]> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(otp_key)
        .map_err(|_| anyhow!(t!(INVALID_SIGNING_KEY).to_string()))?;
    mac.update(b"acpc-otp-v1\0");
    mac.update(email.as_bytes());
    mac.update(b"\0");
    mac.update(code.as_bytes());
    let output = mac.finalize().into_bytes();
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(&output);
    Ok(digest)
}

pub(crate) fn otp_matches(
    otp_key: &[u8; 32],
    email: &str,
    code: &str,
    expected: &[u8; 32],
) -> bool {
    let Ok(candidate) = otp_digest(otp_key, email, code) else {
        return false;
    };
    bool::from(candidate.as_slice().ct_eq(expected.as_slice()))
}

pub(crate) fn sign_session(
    signing_key: &[u8; 32],
    email: &str,
) -> anyhow::Result<(String, SessionRecord)> {
    let now = jsonwebtoken::get_current_timestamp();
    let record = SessionRecord {
        subject: email.to_owned(),
        jti: Uuid::new_v4(),
        expires_at: now + SESSION_LIFETIME_SECONDS,
    };
    let claims = Claims {
        sub: record.subject.clone(),
        jti: record.jti,
        iat: now,
        exp: record.expires_at,
        iss: "acpc-host".to_owned(),
        aud: "acpc-clients".to_owned(),
    };
    let token = jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(signing_key),
    )?;
    Ok((token, record))
}

pub(crate) fn decode_session(signing_key: &[u8; 32], token: &str) -> anyhow::Result<SessionRecord> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.set_issuer(&["acpc-host"]);
    validation.set_audience(&["acpc-clients"]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let decoded =
        jsonwebtoken::decode::<Claims>(token, &DecodingKey::from_secret(signing_key), &validation)?;
    Ok(SessionRecord {
        subject: decoded.claims.sub,
        jti: decoded.claims.jti,
        expires_at: decoded.claims.exp,
    })
}
