use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

#[cfg(target_os = "linux")]
use acpc_protocol::events::Event;

#[cfg(target_os = "linux")]
use super::TurnCommitMeta;
use super::{CatalogNotices, CloudCatalog, unavailable};
use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::cloud_catalog::chat_turns::{index, routing};
use crate::cloud_catalog::records::{ChatRecord, ProjectFileRecord, ProjectRecord};

const WAITING_WRITES: usize = 64;

pub(crate) type Reply<Answer> = oneshot::Sender<Result<Answer, ApiError>>;

pub(crate) enum CatalogWrite {
    Record(RecordWrite),
    #[cfg(target_os = "linux")]
    Turn(TurnWrite),
}

pub(crate) enum RecordWrite {
    CreateProject {
        owner: String,
        title: String,
        instructions: String,
        default_harness: Option<String>,
        default_model: Option<String>,
        reply: Reply<ProjectRecord>,
    },
    UpdateProject {
        owner: String,
        project_id: Uuid,
        instructions: Option<String>,
        default_harness: Option<Option<String>>,
        default_model: Option<Option<String>>,
        reply: Reply<ProjectRecord>,
    },
    DeleteProject {
        owner: String,
        project_id: Uuid,
        reply: Reply<()>,
    },
    AddProjectFile {
        owner: String,
        project_id: Uuid,
        name: String,
        content: String,
        reply: Reply<ProjectFileRecord>,
    },
    DeleteProjectFile {
        owner: String,
        project_id: Uuid,
        file_id: Uuid,
        reply: Reply<()>,
    },
    CreateChat {
        owner: String,
        requested_id: Option<Uuid>,
        project_id: Option<Uuid>,
        title: String,
        reply: Reply<ChatRecord>,
    },
    DeleteChat {
        owner: String,
        chat: Uuid,
        reply: Reply<()>,
    },
    RememberEndedSignIn {
        id: Uuid,
        expires_at: i64,
        now: i64,
        reply: Reply<()>,
    },
    ForgetExpiredSignIns {
        now: i64,
        reply: Reply<()>,
    },
    CheckpointLog {
        reply: Reply<()>,
    },
}

#[cfg(target_os = "linux")]
pub(crate) enum TurnWrite {
    SetChatEffort {
        owner: String,
        chat: Uuid,
        effort: String,
        reply: Reply<()>,
    },
    SaveEffortOptions {
        harness: String,
        model: String,
        options: String,
        current: Option<String>,
        reply: Reply<()>,
    },
    SwitchTarget {
        owner: String,
        chat: Uuid,
        harness: String,
        model: String,
        reply: Reply<()>,
    },
    CommitTurn {
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: Vec<Event>,
        meta: Box<TurnCommitMeta>,
        reply: Reply<i64>,
    },
    RepairIndex {
        owner: String,
        chat: Uuid,
        head: i64,
        reply: Reply<()>,
    },
}

pub(crate) struct CatalogWriter {
    db: toasty::Db,
    pub(crate) notices: CatalogNotices,
}

pub(super) fn start_writer(db: toasty::Db, notices: CatalogNotices) -> mpsc::Sender<CatalogWrite> {
    let (writes, received) = mpsc::channel(WAITING_WRITES);
    tokio::spawn(write_in_order(CatalogWriter { db, notices }, received));
    writes
}

async fn write_in_order(writer: CatalogWriter, mut received: mpsc::Receiver<CatalogWrite>) {
    while let Some(write) = received.recv().await {
        writer.perform(write).await;
    }
}

impl CloudCatalog {
    pub(crate) async fn write<Answer>(
        &self,
        write: impl FnOnce(Reply<Answer>) -> CatalogWrite,
    ) -> Result<Answer, ApiError> {
        let (reply, answer) = oneshot::channel();
        drop(self.writes.send(write(reply)).await);
        answer.await.unwrap_or_else(|_| Err(unavailable()))
    }
}

impl CatalogWriter {
    pub(crate) fn db(&self) -> toasty::Db {
        self.db.clone()
    }

    #[cfg(target_os = "linux")]
    async fn perform(&self, write: CatalogWrite) {
        match write {
            CatalogWrite::Record(write) => self.write_record(write).await,
            CatalogWrite::Turn(write) => self.write_turn(write).await,
        }
    }

    #[cfg(not(target_os = "linux"))]
    async fn perform(&self, write: CatalogWrite) {
        let CatalogWrite::Record(write) = write;
        self.write_record(write).await;
    }

    async fn write_record(&self, write: RecordWrite) {
        match write {
            RecordWrite::CreateProject {
                owner,
                title,
                instructions,
                default_harness,
                default_model,
                reply,
            } => drop(
                reply.send(
                    self.create_project(owner, title, instructions, default_harness, default_model)
                        .await,
                ),
            ),
            RecordWrite::UpdateProject {
                owner,
                project_id,
                instructions,
                default_harness,
                default_model,
                reply,
            } => drop(
                reply.send(
                    self.update_project(
                        owner,
                        project_id,
                        instructions,
                        default_harness,
                        default_model,
                    )
                    .await,
                ),
            ),
            RecordWrite::DeleteProject {
                owner,
                project_id,
                reply,
            } => drop(reply.send(self.delete_project(owner, project_id).await)),
            RecordWrite::AddProjectFile {
                owner,
                project_id,
                name,
                content,
                reply,
            } => drop(
                reply.send(
                    self.add_project_file(owner, project_id, name, content)
                        .await,
                ),
            ),
            RecordWrite::DeleteProjectFile {
                owner,
                project_id,
                file_id,
                reply,
            } => drop(reply.send(self.delete_project_file(owner, project_id, file_id).await)),
            RecordWrite::CreateChat {
                owner,
                requested_id,
                project_id,
                title,
                reply,
            } => drop(
                reply.send(
                    self.create_chat(owner, requested_id, project_id, title)
                        .await,
                ),
            ),
            RecordWrite::DeleteChat { owner, chat, reply } => {
                drop(reply.send(self.delete_chat(owner, chat).await));
            }
            RecordWrite::RememberEndedSignIn {
                id,
                expires_at,
                now,
                reply,
            } => drop(reply.send(self.remember_ended_sign_in(id, expires_at, now).await)),
            RecordWrite::ForgetExpiredSignIns { now, reply } => {
                drop(reply.send(self.forget_expired_sign_ins(now).await));
            }
            RecordWrite::CheckpointLog { reply } => {
                drop(reply.send(self.checkpoint_log().await));
            }
        }
    }

    #[cfg(target_os = "linux")]
    async fn write_turn(&self, write: TurnWrite) {
        match write {
            TurnWrite::SetChatEffort {
                owner,
                chat,
                effort,
                reply,
            } => drop(reply.send(self.set_chat_effort(owner, chat, effort).await)),
            TurnWrite::SaveEffortOptions {
                harness,
                model,
                options,
                current,
                reply,
            } => drop(
                reply.send(
                    self.save_effort_options(harness, model, options, current)
                        .await,
                ),
            ),
            TurnWrite::SwitchTarget {
                owner,
                chat,
                harness,
                model,
                reply,
            } => drop(reply.send(routing::write_switch(self, owner, chat, harness, model).await)),
            TurnWrite::CommitTurn {
                owner,
                chat,
                expected_seq,
                events,
                meta,
                reply,
            } => drop(
                reply.send(
                    self.commit_turn(&owner, chat, expected_seq, events, *meta)
                        .await,
                ),
            ),
            TurnWrite::RepairIndex {
                owner,
                chat,
                head,
                reply,
            } => drop(reply.send(index::repair_index(self, &owner, chat, head).await)),
        }
    }
}
