use rust_i18n::t;

use crate::orchestration::strings::{
    BOARD_NOT_MEMBERS, BOARD_POST_FAILED, BOARD_POST_TEXT_REFUSED, NO_SUCH_BOARD,
};

pub(crate) enum PostRefused {
    Text(String),
    UnknownBoard(String),
    NotMembers { unknown: String, members: String },
    Storage,
}

impl PostRefused {
    pub(crate) fn for_agents(&self) -> String {
        match self {
            Self::Text(reason) => reason.clone(),
            Self::UnknownBoard(board) => format!("unknown board '{board}'"),
            Self::NotMembers { unknown, members } => {
                format!("'to' names no other member: {unknown}; members: {members}")
            }
            Self::Storage => "the board could not be reached".to_owned(),
        }
    }

    pub(crate) fn for_people(&self) -> String {
        match self {
            Self::Text(_) => t!(
                BOARD_POST_TEXT_REFUSED,
                limit = acpc_protocol::orchestration::BOARD_POST_LIMIT_BYTES
            ),
            Self::UnknownBoard(board) => t!(NO_SUCH_BOARD, board = board),
            Self::NotMembers { unknown, .. } => t!(BOARD_NOT_MEMBERS, names = unknown),
            Self::Storage => t!(BOARD_POST_FAILED),
        }
        .into_owned()
    }
}

pub(super) fn storage_failed(error: &anyhow::Error) -> PostRefused {
    crate::diagnostics::log_error(
        "orchestration",
        "board_storage_failed",
        format!("{error:#}"),
        &crate::diagnostics::LogFields::new(),
    );
    PostRefused::Storage
}
