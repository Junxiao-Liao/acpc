use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::capabilities::HarnessLoginStatus;
use anyhow::{anyhow, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::FutureExt;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::definitions::SignInUse;
use super::state::SignInPlace;
use super::strings::{NOT_INSTALLED, NOT_SIGNED_IN, SIGN_IN_ENDED, SIGN_IN_TOO_SLOW, SIGNED_IN};
use super::work::Job;
use super::{Harnesses, StoredSettings};
use crate::ApiError;
use crate::agent_gateway::{SignIn, Tokens};
use crate::cloud_catalog::server_records::sign_ins::StoredSignIn;
use crate::hosted_runtime::{HarnessSignIn, SignInRun, Target};

const LONGEST_SIGN_IN: Duration = Duration::from_secs(10 * 60);

#[derive(Deserialize, Serialize)]
struct SignInContent {
    files: BTreeMap<String, String>,
    tokens: Tokens,
}

pub(super) struct RunningSignIn {
    status: watch::Receiver<HarnessLoginStatus>,
    answers: mpsc::Sender<String>,
    _until_dropped: DropGuard,
}

struct Attempt {
    harnesses: Harnesses,
    place: SignInPlace,
    definition: SignInUse,
    target: Target,
    gateway: Arc<SignIn>,
    status: watch::Sender<HarnessLoginStatus>,
    answers: mpsc::Receiver<String>,
}

fn belongs_to(place: &SignInPlace) -> String {
    format!("{}\n{}\n{}", place.owner, place.harness, place.sign_in)
}

impl StoredSettings {
    async fn save_sign_in(
        &self,
        place: &SignInPlace,
        files: &BTreeMap<String, Vec<u8>>,
        tokens: Tokens,
    ) -> anyhow::Result<()> {
        let content = SignInContent {
            files: files
                .iter()
                .map(|(path, bytes)| (path.clone(), STANDARD.encode(bytes)))
                .collect(),
            tokens,
        };
        let content = serde_json::to_string(&content)?;
        let stored = StoredSignIn {
            owner: place.owner.clone(),
            harness: place.harness.clone(),
            sign_in: place.sign_in.clone(),
            sealed: self.seal.close(&belongs_to(place), &content)?,
        };
        self.records
            .save_harness_sign_in(stored)
            .await
            .map_err(|error| anyhow!(crate::localized_text(error.1)))
    }

    fn ready(
        &self,
        place: &SignInPlace,
        gateway: Arc<SignIn>,
        files: BTreeMap<String, Vec<u8>>,
    ) -> Arc<HarnessSignIn> {
        let (stored, place, kept) = (self.clone(), place.clone(), files.clone());
        gateway.keep_with(Arc::new(move |tokens| {
            let (stored, place, files) = (stored.clone(), place.clone(), kept.clone());
            async move {
                if let Err(error) = stored.save_sign_in(&place, &files, tokens).await {
                    crate::server_log::write_failure(&t!(NOT_SIGNED_IN), &format!("{error:#}"));
                }
            }
            .boxed()
        }));
        Arc::new(HarnessSignIn { gateway, files })
    }

    pub(super) fn open_sign_in(
        &self,
        stored: &StoredSignIn,
        definition: &SignInUse,
    ) -> Option<(SignInPlace, Arc<HarnessSignIn>)> {
        let place = SignInPlace::new(&stored.owner, &stored.harness, &stored.sign_in);
        let content = self.seal.open(&belongs_to(&place), &stored.sealed)?;
        let content: SignInContent = serde_json::from_str(&content).ok()?;
        let files = content
            .files
            .into_iter()
            .map(|(path, text)| Some((path, STANDARD.decode(text).ok()?)))
            .collect::<Option<_>>()?;
        let gateway = definition.gateway(content.tokens);
        let sign_in = self.ready(&place, gateway, files);
        Some((place, sign_in))
    }
}

impl SignInUse {
    fn gateway(&self, tokens: Tokens) -> Arc<SignIn> {
        SignIn::new(&self.token_address, self.token_is_for.clone(), tokens)
    }

    fn with_home_files(&self, mut files: BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
        let own = self.home_files.iter();
        files.extend(own.map(|(path, text)| (path.clone(), text.clone().into_bytes())));
        files
    }
}

impl Harnesses {
    pub(super) fn sign_in_use(&self, harness: &str, sign_in: &str) -> Option<&SignInUse> {
        let harness = self.list().harnesses.get(harness)?;
        harness.sign_ins.iter().find(|known| known.id == sign_in)
    }

    pub(super) fn start_sign_in(
        &self,
        place: SignInPlace,
        definition: &SignInUse,
    ) -> anyhow::Result<HarnessLoginStatus> {
        let gateway = definition.gateway(Tokens::default());
        let target = self
            .state()
            .target_to_sign_in(self.list(), &place.harness, definition, &gateway)
            .ok_or_else(|| anyhow!(t!(NOT_INSTALLED, harness = place.harness).into_owned()))?;
        let (status, seen) = watch::channel(HarnessLoginStatus::Pending);
        let (answers, given) = mpsc::channel(1);
        let ended = CancellationToken::new();
        let attempt = Attempt {
            harnesses: self.clone(),
            place: place.clone(),
            definition: definition.clone(),
            target,
            gateway,
            status,
            answers: given,
        };
        tokio::spawn(attempt.run(ended.clone()));
        self.state().signing_in.insert(
            place,
            RunningSignIn {
                status: seen,
                answers,
                _until_dropped: ended.drop_guard(),
            },
        );
        Ok(HarnessLoginStatus::Pending)
    }

    pub(super) fn sign_in_status(&self, place: &SignInPlace) -> Option<HarnessLoginStatus> {
        let state = self.state();
        let status = state.signing_in.get(place)?.status.borrow().clone();
        Some(status)
    }

    pub(super) fn answer_sign_in(&self, place: &SignInPlace, text: String) -> Option<()> {
        let state = self.state();
        drop(state.signing_in.get(place)?.answers.try_send(text));
        Some(())
    }

    pub(super) fn end_sign_in(&self, place: &SignInPlace) {
        self.state().signing_in.remove(place);
    }

    pub(super) async fn forget_sign_in(&self, place: &SignInPlace) -> Result<(), ApiError> {
        let records = &self.stored()?.records;
        if let Some(sign_in) = self.change(|state| state.sign_ins.remove(place)) {
            sign_in.gateway.retire();
        }
        records
            .forget_harness_sign_in(&place.owner, &place.harness, &place.sign_in)
            .await
    }
}

impl Attempt {
    async fn run(mut self, ended: CancellationToken) {
        let signing_in = tokio::time::timeout(LONGEST_SIGN_IN, Box::pin(self.sign_in(&ended)));
        let status = match signing_in.await {
            Ok(Ok(())) => HarnessLoginStatus::Succeeded {
                message: t!(SIGNED_IN).into_owned(),
            },
            Ok(Err(error)) => HarnessLoginStatus::Failed {
                message: format!("{error:#}"),
            },
            Err(_) => HarnessLoginStatus::Failed {
                message: t!(SIGN_IN_TOO_SLOW).into_owned(),
            },
        };
        self.status.send_replace(status);
    }

    async fn sign_in(&mut self, ended: &CancellationToken) -> anyhow::Result<()> {
        let harnesses = self.harnesses.clone();
        let waiting = harnesses
            .0
            .places
            .take(&self.place.owner, self.target.memory_mb, |_| {});
        let _memory = ended
            .run_until_cancelled(waiting)
            .await
            .ok_or_else(|| anyhow!(t!(SIGN_IN_ENDED).into_owned()))?;
        let run = SignInRun::start(&harnesses.0.starter, &self.target)?;
        let last = self.follow(&run, ended).await;
        let files = run.end(&self.definition.files).await;
        if let HarnessLoginStatus::Failed { message } = last {
            return Err(anyhow!(message));
        }
        let tokens = self.gateway.tokens();
        ensure!(
            !tokens.is_empty() && files.len() == self.definition.files.len(),
            t!(NOT_SIGNED_IN).into_owned()
        );
        self.save(self.definition.with_home_files(files), tokens)
            .await
    }

    async fn follow(&mut self, run: &SignInRun, ended: &CancellationToken) -> HarnessLoginStatus {
        let mut seen = run.attempt.watch();
        loop {
            let now = seen.borrow_and_update().clone();
            if now.finished() {
                return now;
            }
            self.status.send_replace(now);
            tokio::select! {
                () = ended.cancelled() => {
                    run.attempt.cancel();
                    return HarnessLoginStatus::Failed {
                        message: t!(SIGN_IN_ENDED).into_owned(),
                    };
                }
                Some(answer) = self.answers.recv() => run.attempt.answer(answer),
                changed = seen.changed() => if changed.is_err() {
                    return HarnessLoginStatus::Failed {
                        message: t!(NOT_SIGNED_IN).into_owned(),
                    };
                },
            }
        }
    }

    async fn save(&self, files: BTreeMap<String, Vec<u8>>, tokens: Tokens) -> anyhow::Result<()> {
        let stored = self
            .harnesses
            .stored()
            .map_err(|error| anyhow!(crate::localized_text(error.1)))?;
        stored.save_sign_in(&self.place, &files, tokens).await?;
        let sign_in = stored.ready(&self.place, Arc::clone(&self.gateway), files);
        let before = self
            .harnesses
            .change(|state| state.sign_ins.insert(self.place.clone(), sign_in));
        if let Some(before) = before {
            before.gateway.retire();
        }
        self.harnesses.ask_for(Job::ReadModels {
            harness: self.place.harness.clone(),
            owner: self.place.owner.clone(),
        });
        Ok(())
    }
}
