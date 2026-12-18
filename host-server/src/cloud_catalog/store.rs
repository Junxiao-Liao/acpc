use std::path::Path;
use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use axum::http::StatusCode;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

mod controls;

use super::changes::CatalogChanges;
use super::page::CatalogPage;
use super::records::{ChatRecord, ResearchEvidenceRecord};
use crate::ApiError;

pub(crate) use super::store_helpers::stale_cursor;
pub(super) use super::store_helpers::{now_ms, optional_text, unavailable};

#[derive(Clone)]
pub(super) struct CloudCatalog {
    database: turso::Database,
    pub(super) writer: Arc<Mutex<()>>,
    changes: watch::Sender<()>,
    pub(super) catalog_changes: CatalogChanges,
}

pub(super) async fn open(path: &Path) -> anyhow::Result<CloudCatalog> {
    super::path::validate(path)?;
    let text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("invalid cloud catalog path"))?;
    let database = turso::Builder::new_local(text).build().await?;
    let catalog = CloudCatalog {
        database,
        writer: Arc::new(Mutex::new(())),
        changes: watch::channel(()).0,
        catalog_changes: CatalogChanges::default(),
    };
    let connection = catalog.connection().await?;
    connection
        .execute_batch(include_str!("../cloud_catalog.sql"))
        .await?;
    connection
        .execute_batch(include_str!("0001_chat_events.sql"))
        .await?;
    connection
        .execute_batch(include_str!("0002_project_extensions.sql"))
        .await?;
    connection
        .execute_batch(include_str!("0003_hosted_turns.sql"))
        .await?;
    connection
        .execute_batch(include_str!("0004_hosted_controls.sql"))
        .await?;
    ensure_column(
        &connection,
        "chat_context_summaries",
        "summary_version",
        "INTEGER NOT NULL DEFAULT 2",
    )
    .await?;
    ensure_column(&connection, "chat_prompt_attempts", "evidence_id", "TEXT").await?;
    ensure_column(
        &connection,
        "chat_turn_index",
        "index_version",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    Ok(catalog)
}

async fn ensure_column(
    connection: &turso::Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> anyhow::Result<()> {
    let mut rows = connection
        .query(&format!("PRAGMA table_info({table})"), turso::params![])
        .await?;
    while let Some(row) = rows.next().await? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(());
        }
    }
    connection
        .execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            turso::params![],
        )
        .await?;
    Ok(())
}

#[derive(Clone)]
pub(super) struct TurnCommitMeta {
    pub turn_id: Uuid,
    pub harness: String,
    pub model: String,
    pub native_session_id: String,
    pub request_id: Option<Uuid>,
    pub research_evidence: Option<ResearchEvidenceRecord>,
    pub summary: Option<SummaryCommit>,
}

#[derive(Clone)]
pub(super) struct SummaryCommit {
    pub covered_seq: i64,
    pub revision_hash: String,
    pub summary: String,
}

impl CloudCatalog {
    pub(super) fn watch(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub(super) fn watch_catalog(&self, owner: &str) -> watch::Receiver<()> {
        self.catalog_changes.watch(owner)
    }

    pub(super) fn notify_owner(&self, owner: &str) {
        self.changes.send_replace(());
        self.catalog_changes.notify(owner);
    }

    pub(super) async fn connection(&self) -> anyhow::Result<turso::Connection> {
        let connection = self.database.connect()?;
        connection.execute_batch("PRAGMA foreign_keys = ON").await?;
        Ok(connection)
    }

    pub(super) async fn replay(
        &self,
        owner: &str,
        chat: Uuid,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        chat_instructions(&connection, owner.to_owned(), chat_key.clone()).await?;
        super::store_helpers::read_events(
            connection,
            chat,
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq > ?3 ORDER BY seq LIMIT 96",
            turso::params![owner.to_owned(), chat_key, after_seq],
        )
        .await
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn chat_exists(&self, owner: &str, chat: Uuid) -> Result<(), ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT 1 FROM chats WHERE owner = ?1 AND id = ?2",
                turso::params![owner.to_owned(), chat.to_string()],
            )
            .await
            .map_err(|_| unavailable())?;
        if rows.next().await.map_err(|_| unavailable())?.is_none() {
            return Err(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn validate_turn_admission(
        &self,
        owner: &str,
        chat: Uuid,
        expected_seq: i64,
    ) -> Result<(), ApiError> {
        let connection = catalog_connection(self.database.clone())
            .await
            .map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        let mut rows = connection
            .query(
                "SELECT COALESCE((SELECT MAX(seq) FROM chat_events WHERE owner = c.owner AND chat_id = c.id), 0) FROM chats c WHERE c.owner = ?1 AND c.id = ?2",
                turso::params![owner.to_owned(), chat_key],
            )
            .await
            .map_err(|_| unavailable())?;
        let head: i64 = rows
            .next()
            .await
            .map_err(|_| unavailable())?
            .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?
            .get(0)
            .map_err(|_| unavailable())?;
        if head != expected_seq {
            return Err(stale_cursor());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn commit_turn(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: Vec<Event>,
        meta: TurnCommitMeta,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let _guard = self.writer.lock_owned().await;
        let changes = self.changes.clone();
        let owner_changes = owner.clone();
        let connection = catalog_connection(self.database)
            .await
            .map_err(|_| unavailable())?;
        let committed = commit_events(connection, owner, chat, expected_seq, events, meta).await?;
        changes.send_replace(());
        self.catalog_changes.notify(&owner_changes);
        Ok(committed)
    }

    pub(super) async fn list_research_evidence(
        &self,
        owner: String,
        chat_id: Uuid,
    ) -> Result<Vec<ResearchEvidenceRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let chat_key = chat_id.to_string();
        chat_instructions(&connection, owner.clone(), chat_key.clone()).await?;
        let mut rows = connection
            .query(
                "SELECT id, depth, topic, summary, created_at_ms FROM chat_research_evidence WHERE owner = ?1 AND chat_id = ?2 ORDER BY created_at_ms DESC, id DESC LIMIT 32",
                turso::params![owner.to_owned(), chat_key],
            )
            .await
            .map_err(|_| unavailable())?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            items.push(ResearchEvidenceRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                chat_id,
                depth: row.get(1).map_err(|_| unavailable())?,
                topic: row.get(2).map_err(|_| unavailable())?,
                summary: row.get(3).map_err(|_| unavailable())?,
                created_at_ms: row.get(4).map_err(|_| unavailable())?,
            });
        }
        Ok(items)
    }

    pub(super) async fn create_chat(
        &self,
        owner: String,
        requested_id: Option<Uuid>,
        project_id: Option<Uuid>,
        title: String,
    ) -> Result<ChatRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let mut connection = self.connection().await.map_err(|_| unavailable())?;
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await.map_err(|_| unavailable())?;
        let project_text = project_id.map(|id| id.to_string());
        if let Some(project) = &project_text {
            ensure_project_exists(&transaction, &owner, project).await?;
        }
        if let Some(requested) = requested_id {
            let mut rows = transaction
                .query(
                    "SELECT c.id, c.project_id, c.title, c.created_at_ms FROM chat_creation_requests r JOIN chats c ON c.owner = r.owner AND c.id = r.chat_id WHERE r.owner = ?1 AND r.request_id = ?2",
                    turso::params![owner.clone(), requested.to_string()],
                )
                .await
                .map_err(|_| unavailable())?;
            if let Some(row) = rows.next().await.map_err(|_| unavailable())? {
                let id: String = row.get(0).map_err(|_| unavailable())?;
                let existing_project = optional_text(&row, 1)?;
                let existing_title: String = row.get(2).map_err(|_| unavailable())?;
                if existing_project != project_text || existing_title != title {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        "chat creation request was already used with different input",
                    ));
                }
                let record = ChatRecord {
                    id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                    project_id: existing_project
                        .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                        .transpose()?,
                    title: existing_title,
                    created_at_ms: row.get(3).map_err(|_| unavailable())?,
                };
                drop(rows);
                transaction.commit().await.map_err(|_| unavailable())?;
                return Ok(record);
            }
            drop(rows);
        }
        let record = ChatRecord {
            id: Uuid::new_v4(),
            project_id,
            title,
            created_at_ms: now_ms(),
        };
        transaction
            .execute(
                "INSERT INTO chats (owner, id, project_id, title, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                turso::params![
                    owner.clone(),
                    record.id.to_string(),
                    project_text,
                    record.title.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        if let Some(requested) = requested_id {
            transaction
                .execute(
                    "INSERT INTO chat_creation_requests (owner, request_id, chat_id) VALUES (?1, ?2, ?3)",
                    turso::params![owner.clone(), requested.to_string(), record.id.to_string()],
                )
                .await
                .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn list_chats(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ChatRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = match page.project_id {
            Some(project) => connection
                .query(
                    "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND project_id = ?5 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
                    turso::params![
                        owner,
                        page.created_at_ms,
                        page.id,
                        page.limit,
                        project.to_string()
                    ],
                )
                .await
                .map_err(|_| unavailable())?,
            None => connection
                .query(
                    "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
                    turso::params![owner, page.created_at_ms, page.id, page.limit],
                )
                .await
                .map_err(|_| unavailable())?,
        };
        let mut chats = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            let project = optional_text(&row, 1)?;
            chats.push(ChatRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                project_id: project
                    .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                    .transpose()?,
                title: row.get(2).map_err(|_| unavailable())?,
                created_at_ms: row.get(3).map_err(|_| unavailable())?,
            });
        }
        Ok(chats)
    }
}

fn commit_events(
    mut connection: turso::Connection,
    owner: String,
    chat: Uuid,
    expected_seq: i64,
    events: Vec<Event>,
    meta: TurnCommitMeta,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<SessionEvent>, ApiError>> + Send>>
{
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await.map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        chat_instructions(&transaction, owner.clone(), chat_key.clone()).await?;
        let current_seq: i64 = transaction
            .query(
                "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
                turso::params![owner.clone(), chat_key.clone()],
            )
            .await
            .map_err(|_| unavailable())?
            .next()
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?
            .get(0)
            .map_err(|_| unavailable())?;
        if current_seq != expected_seq {
            return Err(stale_cursor());
        }
        let mut committed = Vec::with_capacity(events.len());
        for (offset, event) in (1..).zip(events) {
            let seq = current_seq.checked_add(offset).ok_or_else(unavailable)?;
            let payload = serde_json::to_string(&event).map_err(|_| unavailable())?;
            transaction
                .execute(
                    "INSERT INTO chat_events (owner, chat_id, seq, payload) VALUES (?1, ?2, ?3, ?4)",
                    turso::params![owner.clone(), chat_key.clone(), seq, payload],
                )
                .await
                .map_err(|_| unavailable())?;
            committed.push(SessionEvent {
                logical_session_id: chat,
                seq,
                event,
            });
        }
        let start_seq = committed
            .first()
            .map(|event| event.seq)
            .unwrap_or(current_seq);
        let end_seq = committed
            .last()
            .map(|event| event.seq)
            .unwrap_or(current_seq);
        let answer_seq = committed
            .iter()
            .rev()
            .find(|event| {
                matches!(&event.event, Event::AgentUpdate { update } if matches!(
                    update.get("sessionUpdate").and_then(serde_json::Value::as_str),
                    Some("agent_message" | "agent_message_chunk")
                ) && update.pointer("/content/text").is_some())
            })
            .map(|event| event.seq)
            .unwrap_or(end_seq);
        let mut rows = transaction
            .query(
                "SELECT index_hash FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
                turso::params![owner.clone(), chat_key.clone()],
            )
            .await
            .map_err(|_| unavailable())?;
        let previous_hash = match rows.next().await.map_err(|_| unavailable())? {
            Some(row) => row.get(0).map_err(|_| unavailable())?,
            None if current_seq == 0 => String::new(),
            None => return Err(unavailable()),
        };
        drop(rows);
        let index_hash = crate::cloud_catalog::chat_turns::derived::index_row_hash(
            &previous_hash,
            &meta.turn_id.to_string(),
            (start_seq, end_seq, answer_seq),
            Some(&meta.harness),
            Some(&meta.model),
            Some(&meta.native_session_id),
        );
        transaction
            .execute(
                "INSERT INTO chat_turn_index (owner, chat_id, turn_id, start_seq, end_seq, answer_seq, harness, model, native_session_id, index_version) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 2)",
                turso::params![
                    owner.clone(),
                    chat_key.clone(),
                    meta.turn_id.to_string(),
                    start_seq,
                    end_seq,
                    answer_seq,
                    meta.harness.clone(),
                    meta.model.clone(),
                    meta.native_session_id.clone()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        transaction
            .execute(
                "INSERT INTO chat_turn_index_state (owner, chat_id, head, index_hash, index_version) VALUES (?1, ?2, ?3, ?4, 2) ON CONFLICT(owner, chat_id) DO UPDATE SET head = excluded.head, index_hash = excluded.index_hash, index_version = excluded.index_version",
                turso::params![owner.clone(), chat_key.clone(), end_seq, index_hash],
            )
            .await
            .map_err(|_| unavailable())?;
        transaction
            .execute(
                "INSERT INTO chat_turn_bindings (owner, chat_id, seq, harness, model, native_session_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                turso::params![
                    owner.clone(),
                    chat_key.clone(),
                    start_seq,
                    meta.harness.clone(),
                    meta.model.clone(),
                    meta.native_session_id.clone()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        if let Some(evidence) = &meta.research_evidence {
            transaction
                .execute(
                    "INSERT INTO chat_research_evidence (owner, chat_id, id, depth, topic, summary, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    turso::params![
                        owner.clone(),
                        chat_key.clone(),
                        evidence.id.to_string(),
                        evidence.depth.clone(),
                        evidence.topic.clone(),
                        evidence.summary.clone(),
                        evidence.created_at_ms
                    ],
                )
                .await
                .map_err(|_| unavailable())?;
        }
        if let Some(summary) = &meta.summary {
            transaction
                .execute(
                    "INSERT INTO chat_context_summaries (owner, chat_id, covered_seq, harness, model, revision_hash, summary_version, summary, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 2, ?7, ?8)
                     ON CONFLICT(owner, chat_id) DO UPDATE SET covered_seq=excluded.covered_seq,harness=excluded.harness,model=excluded.model,revision_hash=excluded.revision_hash,summary_version=excluded.summary_version,summary=excluded.summary,updated_at_ms=excluded.updated_at_ms",
                    turso::params![
                        owner.clone(),
                        chat_key.clone(),
                        summary.covered_seq,
                        meta.harness.clone(),
                        meta.model.clone(),
                        summary.revision_hash.clone(),
                        summary.summary.clone(),
                        now_ms()
                    ],
                )
                .await
                .map_err(|_| unavailable())?;
        }
        if let Some(request_id) = meta.request_id {
            let answer_text = committed.iter().rev().find_map(|event| match &event.event {
                Event::AgentUpdate { update }
                    if matches!(
                        update
                            .get("sessionUpdate")
                            .and_then(serde_json::Value::as_str),
                        Some("agent_message" | "agent_message_chunk")
                    ) =>
                {
                    update
                        .pointer("/content/text")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                }
                _ => None,
            });
            let updated = transaction
                .execute(
                    "UPDATE chat_prompt_attempts SET status = 'saved', turn_id = ?4, head = ?6, text = ?7, error = NULL, updated_at_ms = ?5 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status = 'starting'",
                    turso::params![
                        owner.clone(),
                        chat_key.clone(),
                        request_id.to_string(),
                        meta.turn_id.to_string(),
                        now_ms(),
                        end_seq,
                        answer_text
                    ],
                )
                .await
                .map_err(|_| unavailable())?;
            if updated != 1 {
                return Err(unavailable());
            }
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        Ok(committed)
    })
}

pub(super) async fn ensure_project_exists(
    connection: &turso::Connection,
    owner: &str,
    project_key: &str,
) -> Result<(), ApiError> {
    let mut rows = connection
        .query(
            "SELECT 1 FROM chat_projects WHERE owner = ?1 AND id = ?2",
            turso::params![owner.to_owned(), project_key.to_owned()],
        )
        .await
        .map_err(|_| unavailable())?;
    if rows.next().await.map_err(|_| unavailable())?.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "cloud project not found"));
    }
    Ok(())
}

async fn catalog_connection(database: turso::Database) -> anyhow::Result<turso::Connection> {
    let connection = database.connect()?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON".to_owned())
        .await?;
    Ok(connection)
}

async fn chat_instructions(
    connection: &turso::Connection,
    owner: String,
    chat: String,
) -> Result<String, ApiError> {
    let (instructions, _) =
        super::store_helpers::chat_project_context(connection, owner, chat).await?;
    Ok(instructions)
}
