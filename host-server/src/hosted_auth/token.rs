use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hosted_auth::state::SessionRecord;

pub(crate) const SESSION_LIFETIME_SECONDS: u64 = 30 * 24 * 60 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Claims {
    pub sub: String,
    pub jti: Uuid,
    pub password: String,
    pub iat: u64,
    pub exp: u64,
    pub iss: String,
    pub aud: String,
}

pub(crate) fn sign_session(
    signing_key: &[u8; 32],
    name: &str,
    password: String,
) -> anyhow::Result<String> {
    let now = jsonwebtoken::get_current_timestamp();
    let claims = Claims {
        sub: name.to_owned(),
        jti: Uuid::new_v4(),
        password,
        iat: now,
        exp: now + SESSION_LIFETIME_SECONDS,
        iss: "acpc-host".to_owned(),
        aud: "acpc-clients".to_owned(),
    };
    Ok(jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(signing_key)?,
    )?)
}

pub(crate) fn decode_session(signing_key: &[u8; 32], token: &str) -> anyhow::Result<SessionRecord> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.set_issuer(&["acpc-host"]);
    validation.set_audience(&["acpc-clients"]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let decoded = jsonwebtoken::decode::<Claims>(
        token,
        &DecodingKey::from_secret(signing_key)?,
        &validation,
    )?;
    Ok(SessionRecord {
        subject: decoded.claims.sub,
        jti: decoded.claims.jti,
        password: decoded.claims.password,
        expires_at: decoded.claims.exp,
    })
}
