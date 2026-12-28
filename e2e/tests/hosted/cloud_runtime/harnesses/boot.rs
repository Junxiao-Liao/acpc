use super::super::provider::{Provider, start_provider};
use super::super::support::*;
use super::maker::{HarnessMaker, write_settings};

pub(crate) const FOR_EVERYBODY: &str = "/api/admin/harnesses";
pub(crate) const MINE: &str = "/api/my-harnesses";

pub(crate) struct Boot {
    pub directory: TempDir,
    pub maker: HarnessMaker,
    pub provider: Provider,
    pub settings: PathBuf,
    pub fixture: CloudFixture,
    pub host: CloudHost,
    pub admin: String,
    pub friend: String,
}

impl Boot {
    pub(crate) async fn start() -> anyhow::Result<Self> {
        Self::start_with(|_| ()).await
    }

    pub(crate) async fn start_with(change: impl Fn(&mut Value)) -> anyhow::Result<Self> {
        let directory = acpc_e2e::temporary_folder()?;
        let maker = HarnessMaker::start().await?;
        let provider = start_provider(directory.path()).await?;
        let settings = write_settings(&directory.path().join("runtime"), &maker, &provider.origin)?;
        let list = directory.path().join("runtime/harness-list.json");
        let mut known: Value = serde_json::from_slice(&std::fs::read(&list)?)?;
        change(&mut known["harnesses"]["tested"]);
        std::fs::write(&list, known.to_string())?;
        let fixture = CloudFixture::open(directory.path()).await?;
        let host = start_host(&fixture, &settings, &provider).await?;
        let admin = native_login(&host, ADMIN).await?;
        let friend = native_login(&host, SECOND_NAME).await?;
        Ok(Self {
            directory,
            maker,
            provider,
            settings,
            fixture,
            host,
            admin,
            friend,
        })
    }

    pub(crate) async fn ask(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> anyhow::Result<Value> {
        let (status, answer) = self
            .host
            .api_json(method.clone(), path, token, body.as_ref())
            .await?;
        ensure!(status.is_success(), "{method} {path}: {status} {answer}");
        Ok(answer)
    }

    pub(crate) async fn save_key(
        &self,
        scope: &str,
        token: &str,
        key: &str,
    ) -> anyhow::Result<Value> {
        let path = format!("{scope}/keys/maker");
        self.ask(Method::PUT, &path, token, Some(json!({"key":key})))
            .await
    }

    pub(crate) async fn save_rules(
        &self,
        scope: &str,
        token: &str,
        rules: Value,
    ) -> anyhow::Result<Value> {
        let path = format!("{scope}/tested/rules");
        self.ask(Method::PUT, &path, token, Some(json!({"rules":rules})))
            .await
    }

    pub(crate) async fn wait_for(
        &self,
        scope: &str,
        token: &str,
        ready: impl Fn(&Value) -> bool,
    ) -> anyhow::Result<Value> {
        let deadline = Instant::now() + TURN_TIMEOUT;
        loop {
            let settings = self.ask(Method::GET, scope, token, None).await?;
            let harness = &settings["harnesses"][0];
            if harness["work"].is_null() && ready(harness) {
                return Ok(settings);
            }
            ensure!(Instant::now() < deadline, "not ready: {settings}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub(crate) async fn targets(&self, token: &str) -> anyhow::Result<Value> {
        let answer = self
            .ask(Method::GET, "/api/cloud/targets", token, None)
            .await?;
        Ok(answer["targets"].clone())
    }

    pub(crate) fn installed_folders(&self) -> anyhow::Result<BTreeSet<String>> {
        let folder = self
            .directory
            .path()
            .join("runtime/agents/harnesses/tested");
        std::fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

pub(crate) async fn start_host(
    fixture: &CloudFixture,
    settings: &std::path::Path,
    provider: &Provider,
) -> anyhow::Result<CloudHost> {
    let certificate = provider.certificate.display().to_string();
    fixture
        .start_with(settings, &[("SSL_CERT_FILE", certificate.as_str())])
        .await
}

pub(crate) fn has_models(harness: &Value) -> bool {
    harness["models"]
        .as_array()
        .is_some_and(|models| !models.is_empty())
}

pub(crate) async fn wait_for_harness(
    host: &CloudHost,
    token: &str,
    harness: &str,
    longest: Duration,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + longest;
    loop {
        let (_, settings) = host
            .api_json(Method::GET, FOR_EVERYBODY, token, None)
            .await?;
        let found = settings["harnesses"]
            .as_array()
            .and_then(|all| all.iter().find(|known| known["id"] == harness))
            .context("harness missing")?;
        let is_ready = has_models(found) || !found["failure"].is_null();
        if found["work"].is_null() && is_ready {
            return Ok(found.clone());
        }
        ensure!(Instant::now() < deadline, "not ready: {found}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
