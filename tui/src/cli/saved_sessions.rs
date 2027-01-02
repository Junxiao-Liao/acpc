use std::io::{IsTerminal, Write};

use acpc_core::LocalEventStore;
use acpc_protocol::local_sessions::LocalSessionSummary;
use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use uuid::Uuid;

use super::terminal_output::{table_lines, write_stderr_line};
use crate::strings::cli;
use crate::time_ago::time_ago;

const SHORTEST_ID: usize = 4;

pub(crate) async fn find_session(store: &LocalEventStore, name: &str) -> anyhow::Result<Uuid> {
    if let Ok(id) = Uuid::parse_str(name) {
        return Ok(id);
    }
    let start = name.trim_start_matches('#').to_ascii_lowercase();
    let unknown = || anyhow!(t!(cli::UNKNOWN_LOGICAL_SESSION, id = name).into_owned());
    ensure!(start.len() >= SHORTEST_ID, unknown());
    let matching = store
        .recent_sessions()
        .await?
        .into_iter()
        .filter(|session| session.id.to_string().starts_with(&start))
        .collect::<Vec<_>>();
    match matching.as_slice() {
        [] => Err(unknown()),
        [only] => Ok(only.id),
        several => {
            let rows = several
                .iter()
                .map(|session| description(session.id.to_string(), session))
                .collect::<Vec<_>>();
            let sessions = table_lines(&rows, true).join("\n");
            bail!(t!(cli::SEVERAL_SESSIONS, id = name, sessions = sessions).into_owned())
        }
    }
}

pub(crate) async fn choose_session(store: &LocalEventStore) -> anyhow::Result<Option<Uuid>> {
    ensure!(
        std::io::stdin().is_terminal(),
        t!(cli::NAME_A_SESSION).into_owned()
    );
    let sessions = store.recent_sessions().await?;
    ensure!(!sessions.is_empty(), t!(cli::SESSIONS_NONE).into_owned());
    let rows = sessions
        .iter()
        .enumerate()
        .map(|(index, session)| description((index + 1).to_string(), session))
        .rev()
        .collect::<Vec<_>>();
    table_lines(&rows, true).iter().for_each(write_stderr_line);
    loop {
        let Some(answer) = ask(&t!(cli::CHOOSE_SESSION)).await? else {
            return Ok(None);
        };
        let numbered = answer
            .parse::<usize>()
            .ok()
            .and_then(|number| sessions.get(number.checked_sub(1)?));
        if let Some(session) = numbered {
            return Ok(Some(session.id));
        }
        match find_session(store, &answer).await {
            Ok(id) => return Ok(Some(id)),
            Err(error) => write_stderr_line(error),
        }
    }
}

async fn ask(question: &str) -> anyhow::Result<Option<String>> {
    let question = question.to_owned();
    let answer = tokio::task::spawn_blocking(move || {
        let mut stderr = std::io::stderr().lock();
        write!(stderr, "{question} ")?;
        stderr.flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        std::io::Result::Ok(answer)
    })
    .await??;
    let answer = answer.trim();
    Ok((!answer.is_empty()).then(|| answer.to_owned()))
}

fn description(name: String, session: &LocalSessionSummary) -> [String; 4] {
    [
        name,
        time_ago(session.last_activity_ms),
        session.cwd.clone(),
        session.title.clone().unwrap_or_default(),
    ]
}

pub(crate) async fn tell_how_to_resume(store: &LocalEventStore, id: Uuid) {
    if matches!(store.latest_turn_start(id).await, Ok(Some(_))) {
        write_stderr_line(t!(cli::RESUME_HINT, id = id));
    }
}
