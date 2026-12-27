use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair, KeyUsagePurpose,
};
use rustls::ServerConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

const REMEMBERED_NAMES: usize = 1024;
const AUTHORITY_NAME: &str = "acpc agent gateway";

pub(crate) struct CertificateAuthority {
    issuer: CertifiedIssuer<'static, KeyPair>,
    server_key: KeyPair,
    remembered: Mutex<HashMap<String, Arc<ServerConfig>>>,
}

impl CertificateAuthority {
    pub(crate) fn create() -> anyhow::Result<Self> {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, AUTHORITY_NAME);
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        Ok(Self {
            issuer: CertifiedIssuer::self_signed(params, KeyPair::generate()?)?,
            server_key: KeyPair::generate()?,
            remembered: Mutex::default(),
        })
    }

    pub(crate) fn pem(&self) -> String {
        self.issuer.pem()
    }

    pub(super) fn server_config(&self, name: &str) -> anyhow::Result<Arc<ServerConfig>> {
        let mut remembered = self
            .remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(config) = remembered.get(name) {
            return Ok(Arc::clone(config));
        }
        let config = Arc::new(self.new_server_config(name)?);
        if remembered.len() >= REMEMBERED_NAMES {
            remembered.clear();
        }
        remembered.insert(name.to_owned(), Arc::clone(&config));
        Ok(config)
    }

    fn new_server_config(&self, name: &str) -> anyhow::Result<ServerConfig> {
        let params = CertificateParams::new(vec![name.to_owned()])?;
        let certificate = params.signed_by(&self.server_key, &self.issuer)?;
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.server_key.serialize_der()));
        let mut config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], key)?;
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(config)
    }
}
