use super::{
    Arc, EncodedEvent, Event, LocalEventStore, LocalSessionSummary, SessionEvent, SessionLease,
    StoredBinding, Uuid, absolute_wire_path, anyhow, bail, ensure, immediate_transaction,
    insert_events, now_ms, orm, session_exists, session_lease,
};
use crate::local_events::lineage::turns_in_forks;
use crate::strings::saved_sessions::FORKED_TITLE;
use rust_i18n::t;

const TITLE_CHARACTERS: usize = 200;

impl LocalEventStore {
    pub async fn try_claim(&self, id: Uuid) -> anyhow::Result<Option<SessionLease>> {
        self.try_claim_inner(id, true).await
    }

    pub(crate) async fn try_claim_for_removal(
        &self,
        id: Uuid,
    ) -> anyhow::Result<Option<SessionLease>> {
        self.try_claim_inner(id, false).await
    }

    async fn try_claim_inner(
        &self,
        id: Uuid,
        reconcile: bool,
    ) -> anyhow::Result<Option<SessionLease>> {
        let root = self
            .data_dir
            .clone()
            .ok_or_else(|| anyhow!("ephemeral stores do not use file leases"))?;
        let owners = Arc::clone(&self.lease_owners);
        let lease =
            tokio::task::spawn_blocking(move || session_lease::try_claim(&root, id, owners))
                .await
                .map_err(|_| anyhow!("session lease task failed"))??;
        if reconcile && lease.is_some() {
            self.reconcile_claimed(id).await?;
        }
        Ok(lease)
    }

    pub async fn create(
        &self,
        logical_session_id: Uuid,
        cwd: &str,
    ) -> anyhow::Result<SessionEvent> {
        let cwd = cwd.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let key = logical_session_id.to_string();
            let now = now_ms()?;
            orm::SessionRow::create()
                .logical_session_id(key.clone())
                .cwd(cwd)
                .created_at_ms(now)
                .last_activity_ms(now)
                .parent_session_id(None::<String>)
                .fork_seq(None::<i64>)
                .title(None::<String>)
                .exec(&mut transaction)
                .await?;
            let created = [EncodedEvent::new(Event::SessionCreated)?];
            insert_events(&mut transaction, &key, 1, &created).await?;
            transaction.commit().await?;
            Ok(SessionEvent {
                logical_session_id,
                seq: 1,
                event: Event::SessionCreated,
            })
        })
        .await
    }

    pub async fn latest_binding(&self, logical_session_id: Uuid) -> anyhow::Result<StoredBinding> {
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        let Some(session) = orm::SessionRow::filter_by_logical_session_id(&key)
            .first()
            .exec(&mut db)
            .await?
        else {
            bail!("unknown logical session");
        };
        let original_cwd = session.cwd;
        let binding = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(
                    orm::SessionEventRow::fields()
                        .kind()
                        .eq("harness_bound".to_owned()),
                ),
        )
        .order_by(orm::SessionEventRow::fields().seq().desc())
        .first()
        .exec(&mut db)
        .await?;
        let Some(binding_row) = binding else {
            bail!("stored harness binding is missing");
        };
        let seq = binding_row.seq;
        let event: Event = serde_json::from_str(&binding_row.payload)
            .map_err(|_| anyhow!("stored harness binding is invalid"))?;
        let Event::HarnessBound {
            harness_id,
            native_session_id,
            cwd,
            ..
        } = event
        else {
            bail!("stored harness binding is invalid");
        };
        let cwd = match cwd {
            Some(cwd) => cwd,
            None if seq == 2 => original_cwd,
            None => bail!("stored harness binding has no workspace"),
        };
        ensure!(
            !harness_id.is_empty() && !native_session_id.is_empty(),
            "stored harness binding is invalid"
        );
        ensure!(
            absolute_wire_path(&cwd),
            "stored harness binding has no workspace"
        );
        Ok(StoredBinding {
            harness_id,
            native_session_id,
            cwd,
        })
    }

    pub async fn exists(&self, logical_session_id: Uuid) -> anyhow::Result<bool> {
        let mut db = self.db.clone();
        session_exists(&mut db, &logical_session_id.to_string()).await
    }

    pub async fn recent_sessions(&self) -> anyhow::Result<Vec<LocalSessionSummary>> {
        let forks = turns_in_forks(self).await?;
        let mut db = self.db.clone();
        let rows = toasty::sql::query(include_str!("../recent_sessions.sql"))
            .exec(&mut db)
            .await?;
        let mut sessions = Vec::new();
        for row in &rows {
            let field = |index: usize| {
                let record = row.as_record()?;
                record.fields.get(index)
            };
            let id = crate::db::value_as_string(
                field(0).ok_or_else(|| anyhow!("session row is missing its id"))?,
            )
            .ok_or_else(|| anyhow!("session id is not text"))?;
            let cwd = crate::db::value_as_string(
                field(1).ok_or_else(|| anyhow!("session row is missing its cwd"))?,
            )
            .ok_or_else(|| anyhow!("session cwd is not text"))?;
            let timestamp = |index: usize| {
                crate::db::value_as_i64(
                    field(index).ok_or_else(|| anyhow!("session row is missing its timestamp"))?,
                )
                .ok_or_else(|| anyhow!("session timestamp is not an integer"))
            };
            let created_at_ms = timestamp(2)?;
            let last_activity_ms = timestamp(3)?;
            let title = field(4)
                .and_then(crate::db::value_as_string)
                .and_then(|first_prompt| title_of(&first_prompt));
            let binding_payload = field(5).and_then(crate::db::value_as_string);
            let harness = binding_payload.and_then(|payload| {
                let event = serde_json::from_str::<Event>(&payload).ok()?;
                match event {
                    Event::HarnessBound { harness_id, .. } => Some(harness_id),
                    _ => None,
                }
            });
            sessions.push(LocalSessionSummary {
                id: Uuid::parse_str(&id)?,
                cwd,
                created_at_ms,
                last_activity_ms,
                title: match (title, forks.get(&id)) {
                    (Some(title), Some(turn)) => {
                        Some(t!(FORKED_TITLE, turn = turn, title = title).into_owned())
                    }
                    (title, _) => title,
                },
                harness,
            });
        }
        Ok(sessions)
    }

    pub async fn latest_session_for_cwd(&self, cwd: &str) -> anyhow::Result<Option<Uuid>> {
        let mut db = self.db.clone();
        let row = orm::SessionRow::filter(orm::SessionRow::fields().cwd().eq(cwd.to_owned()))
            .order_by((
                orm::SessionRow::fields().last_activity_ms().desc(),
                orm::SessionRow::fields().created_at_ms().desc(),
                orm::SessionRow::fields().logical_session_id().desc(),
            ))
            .first()
            .exec(&mut db)
            .await?;
        row.map(|row| Uuid::parse_str(&row.logical_session_id).map_err(Into::into))
            .transpose()
    }
}

fn title_of(first_prompt: &str) -> Option<String> {
    let line = first_prompt.split('\n').next().unwrap_or_default().trim();
    if line.is_empty() {
        return None;
    }
    let Some((end, _)) = line.char_indices().nth(TITLE_CHARACTERS) else {
        return Some(line.to_owned());
    };
    let start = line.get(..end).unwrap_or(line);
    let words = start
        .rsplit_once(char::is_whitespace)
        .map_or(start, |(words, _)| words);
    Some(format!("{}…", words.trim_end()))
}
