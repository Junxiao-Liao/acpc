use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use acpc_e2e::hosted_support::agent_sign_in::SIGN_IN_FILE;
use acpc_e2e::target_binary;
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};

use super::super::support::*;

pub(crate) const REFUSED_KEY: &str = "a-wrong-key";

#[derive(Clone)]
pub(crate) struct HarnessMaker {
    pub origin: String,
    version: Arc<Mutex<String>>,
    archive: Arc<Vec<u8>>,
}

impl HarnessMaker {
    pub(crate) async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let maker = Self {
            origin: format!("http://{}", listener.local_addr()?),
            version: Arc::new(Mutex::new("1.0".to_owned())),
            archive: Arc::new(archive()?),
        };
        let answering = maker.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let maker = answering.clone();
                tokio::spawn(async move { maker.answer(stream).await });
            }
        });
        Ok(maker)
    }

    pub(crate) fn publish(&self, version: &str) {
        version.clone_into(&mut self.version.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn registry(&self) -> Vec<u8> {
        let version = self
            .version
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let download = json!({
            "archive":format!("{}/agent.tar.gz", self.origin),
            "sha256":hex::encode(Sha256::digest(self.archive.as_slice())),
        });
        json!({"agents":[{
            "id":"tested",
            "version":version,
            "distribution":{"binary":{
                format!("linux-{}", std::env::consts::ARCH):download,
            }},
        }]})
        .to_string()
        .into_bytes()
    }

    async fn answer(&self, mut stream: TcpStream) -> anyhow::Result<()> {
        let mut request = vec![0; 16 * 1024];
        let length = stream.read(&mut request).await?;
        let request = String::from_utf8_lossy(&request[..length]).into_owned();
        let (status, body) = if request.starts_with("GET /registry.json") {
            ("200 OK", self.registry())
        } else if request.starts_with("GET /agent.tar.gz") {
            ("200 OK", self.archive.to_vec())
        } else if request.contains(REFUSED_KEY) {
            ("401 Unauthorized", Vec::new())
        } else {
            ("200 OK", Vec::new())
        };
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(&body).await?;
        stream.shutdown().await?;
        Ok(())
    }
}

fn archive() -> anyhow::Result<Vec<u8>> {
    let script = format!(
        "#!/bin/sh\nexec '{}' \"$@\"\n",
        target_binary("hosted_agent").display()
    );
    let mut header = tar::Header::new_gnu();
    header.set_size(script.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    archive.append_data(&mut header, "agent", script.as_bytes())?;
    let mut encoder = archive.into_inner()?;
    encoder.flush()?;
    Ok(encoder.finish()?)
}

pub(crate) fn write_settings(
    folder: &Path,
    maker: &HarnessMaker,
    provider_origin: &str,
) -> anyhow::Result<PathBuf> {
    let settings = write_runtime_fixture(folder, false, false)?;
    let harness_list = folder.join("harness-list.json");
    std::fs::write(
        &harness_list,
        json!({
            "providers":{"maker":{
                "name":"Maker",
                "origins":[provider_origin],
                "check":{
                    "address":format!("{}/key", maker.origin),
                    "header":"authorization",
                    "before_key":"Bearer ",
                },
            }},
            "harnesses":{"tested":{
                "name":"Tested harness",
                "download":{"registry":{
                    "agent":"tested",
                    "address":format!("{}/registry.json", maker.origin),
                }},
                "command":"agent",
                "args":[folder.display().to_string()],
                "memory_mb":64,
                "trusted_origins":[provider_origin],
                "keys":[{
                    "provider":"maker",
                    "variable":"FIXTURE_KEY",
                    "models_start_with":"",
                }],
                "sign_ins":[{
                    "id":"account",
                    "name":"Account",
                    "models_start_with":"",
                    "args":["--sign-in", format!("{provider_origin}/token")],
                    "files":[SIGN_IN_FILE],
                    "token_address":format!("{provider_origin}/token"),
                    "token_is_for":[provider_origin],
                    "takes_answer":true,
                }],
            }},
        })
        .to_string(),
    )?;
    let mut config: Value = serde_json::from_slice(&std::fs::read(&settings)?)?;
    config["harnesses"] = json!(["tested"]);
    config["own_harnesses"] = json!({});
    config["harness_list"] = json!(harness_list);
    std::fs::write(&settings, config.to_string())?;
    Ok(settings)
}
