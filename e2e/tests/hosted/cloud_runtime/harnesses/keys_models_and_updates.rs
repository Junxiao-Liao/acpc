use super::super::provider::{Chat, Provider, start_provider};
use super::super::support::*;
use super::maker::{HarnessMaker, REFUSED_KEY, write_settings};

const SHARED_KEY: &str = "shared-key-of-everybody";
const OWN_KEY: &str = "own-key-of-the-friend";
pub(crate) const FOR_EVERYBODY: &str = "/api/admin/harnesses";
const MINE: &str = "/api/my-harnesses";

struct Boot {
    directory: TempDir,
    maker: HarnessMaker,
    provider: Provider,
    settings: PathBuf,
    fixture: CloudFixture,
    host: CloudHost,
    admin: String,
    friend: String,
}

impl Boot {
    async fn start() -> anyhow::Result<Self> {
        let directory = acpc_e2e::temporary_folder()?;
        let maker = HarnessMaker::start().await?;
        let provider = start_provider(directory.path()).await?;
        let settings = write_settings(&directory.path().join("runtime"), &maker, &provider.origin)?;
        let mut fixture = CloudFixture::open(directory.path()).await?;
        let config = directory.path().join("hosted-auth.json");
        let mut auth: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
        auth["admin"] = json!(EMAIL);
        std::fs::write(&config, auth.to_string())?;
        let host = start_host(&fixture, &settings, &provider).await?;
        let admin = native_login(&host, &mut fixture.smtp, EMAIL).await?;
        let friend = native_login(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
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

    async fn ask(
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

    async fn save_key(&self, scope: &str, token: &str, key: &str) -> anyhow::Result<Value> {
        let path = format!("{scope}/keys/maker");
        self.ask(Method::PUT, &path, token, Some(json!({"key":key})))
            .await
    }

    async fn save_rules(&self, scope: &str, token: &str, rules: Value) -> anyhow::Result<Value> {
        let path = format!("{scope}/tested/rules");
        self.ask(Method::PUT, &path, token, Some(json!({"rules":rules})))
            .await
    }

    async fn wait_for(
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

    async fn targets(&self, token: &str) -> anyhow::Result<Value> {
        let answer = self
            .ask(Method::GET, "/api/cloud/targets", token, None)
            .await?;
        Ok(answer["targets"].clone())
    }

    fn installed_folders(&self) -> anyhow::Result<BTreeSet<String>> {
        let folder = self
            .directory
            .path()
            .join("runtime/agents/harnesses/tested");
        std::fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

async fn start_host(
    fixture: &CloudFixture,
    settings: &std::path::Path,
    provider: &Provider,
) -> anyhow::Result<CloudHost> {
    let certificate = provider.certificate.display().to_string();
    fixture
        .start_with(settings, &[("SSL_CERT_FILE", certificate.as_str())])
        .await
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

fn has_models(harness: &Value) -> bool {
    harness["models"]
        .as_array()
        .is_some_and(|models| !models.is_empty())
}

#[tokio::test]
async fn shared_and_own_keys_decide_which_models_a_person_sees() -> anyhow::Result<()> {
    let mut boot = Boot::start().await?;
    let (admin, friend) = (boot.admin.clone(), boot.friend.clone());
    let (status, _) = boot
        .host
        .api_json(Method::GET, FOR_EVERYBODY, &friend, None)
        .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    boot.wait_for(FOR_EVERYBODY, &admin, |harness| harness["version"] == "1.0")
        .await?;
    assert_eq!(boot.targets(&friend).await?, json!([]));
    let (status, refusal) = boot
        .host
        .api_json(Method::POST, "/api/secret-chats", &friend, None)
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refusal}");

    let (status, refusal) = boot
        .host
        .api_json(
            Method::PUT,
            &format!("{FOR_EVERYBODY}/keys/maker"),
            &admin,
            Some(&json!({"key":REFUSED_KEY})),
        )
        .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refusal}");
    let saved = boot.save_key(FOR_EVERYBODY, &admin, SHARED_KEY).await?;
    assert_eq!(saved["providers"][0]["has_key"], true);
    assert!(!saved.to_string().contains(SHARED_KEY), "{saved}");
    boot.wait_for(FOR_EVERYBODY, &admin, has_models).await?;
    boot.save_rules(FOR_EVERYBODY, &admin, json!(["tiny", "*-fast"]))
        .await?;
    let shared = json!([{
        "harness":"tested","models":["alpha-fast","tiny"],"default_model":"tiny",
    }]);
    assert_eq!(boot.targets(&friend).await?, shared);

    boot.save_key(MINE, &friend, OWN_KEY).await?;
    boot.save_rules(MINE, &friend, json!(["beta-*"])).await?;
    boot.wait_for(MINE, &friend, has_models).await?;
    assert_eq!(
        boot.targets(&friend).await?,
        json!([{
            "harness":"tested",
            "models":["alpha-fast","beta-deep","tiny"],
            "default_model":"beta-deep",
        }])
    );
    assert_eq!(boot.targets(&admin).await?, shared);
    let seen_by_admin = boot.ask(Method::GET, MINE, &admin, None).await?;
    assert_eq!(seen_by_admin["providers"][0]["has_key"], false);

    for entry in std::fs::read_dir(boot.directory.path())? {
        let path = entry?.path();
        if path.is_file() {
            let stored = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
            assert!(!stored.contains(SHARED_KEY), "{}", path.display());
            assert!(!stored.contains(OWN_KEY), "{}", path.display());
        }
    }
    for (model, key) in [("beta-deep", OWN_KEY), ("tiny", SHARED_KEY)] {
        let chat = create_chat(&boot.host, &friend, json!({"title":model})).await?;
        let id = id_text(&chat)?;
        let choice = json!({"harness":"tested","model":model});
        let path = format!("/api/cloud/chats/{id}/switch");
        boot.ask(Method::POST, &path, &friend, Some(choice)).await?;
        let chat = Chat {
            host: &boot.host,
            token: &friend,
            id,
        };
        let request = format!("web request GET {}/page with-key", boot.provider.origin);
        let answer = chat.answer_to(&request).await?;
        assert!(answer.contains(key), "{model}: {answer}");
        let environment = chat.answer_to("show environment").await?;
        for hidden in [OWN_KEY, SHARED_KEY] {
            assert!(!environment.contains(hidden), "{environment}");
        }
    }

    boot.host.stop().await?;
    boot.host = start_host(&boot.fixture, &boot.settings, &boot.provider).await?;
    assert_eq!(boot.targets(&admin).await?, shared);

    let person = format!("/api/admin/people/{SECOND_EMAIL}");
    boot.ask(Method::DELETE, &person, &admin, None).await?;
    let again = json!({"email":SECOND_EMAIL});
    tokio::time::sleep(Duration::from_millis(1100)).await;
    boot.ask(Method::POST, "/api/admin/people", &admin, Some(again))
        .await?;
    let friend = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let emptied = boot.ask(Method::GET, MINE, &friend, None).await?;
    assert_eq!(emptied["providers"][0]["has_key"], false);
    assert_eq!(emptied["harnesses"][0]["rules"], json!([]));

    let switch = format!("{FOR_EVERYBODY}/tested/switch");
    boot.ask(Method::PUT, &switch, &admin, Some(json!({"is_on":false})))
        .await?;
    assert_eq!(boot.targets(&friend).await?, json!([]));
    boot.ask(Method::PUT, &switch, &admin, Some(json!({"is_on":true})))
        .await?;
    assert_eq!(boot.targets(&friend).await?, shared);
    Ok(())
}

#[tokio::test]
async fn an_update_keeps_the_old_version_until_its_last_chat_ends() -> anyhow::Result<()> {
    let boot = Boot::start().await?;
    let (admin, friend) = (&boot.admin, &boot.friend);
    boot.save_key(FOR_EVERYBODY, admin, SHARED_KEY).await?;
    boot.wait_for(FOR_EVERYBODY, admin, has_models).await?;
    boot.save_rules(FOR_EVERYBODY, admin, json!(["tiny"]))
        .await?;
    let chat = boot
        .ask(Method::POST, "/api/secret-chats", friend, None)
        .await?;
    let chat = format!("/api/secret-chats/{}", id_text(&chat)?);

    boot.maker.publish("2.0");
    boot.ask(
        Method::POST,
        &format!("{FOR_EVERYBODY}/tested/update"),
        admin,
        None,
    )
    .await?;
    boot.wait_for(FOR_EVERYBODY, admin, |harness| harness["version"] == "2.0")
        .await?;
    assert_eq!(
        boot.installed_folders()?,
        BTreeSet::from(["v1.0".to_owned(), "v2.0".to_owned()])
    );
    let (status, _) = boot
        .host
        .api_json(Method::DELETE, &chat, friend, None)
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let deadline = Instant::now() + TURN_TIMEOUT;
    while boot.installed_folders()?.contains("v1.0") {
        ensure!(Instant::now() < deadline, "the old version was kept");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(boot.installed_folders()?.len(), 1);
    Ok(())
}
