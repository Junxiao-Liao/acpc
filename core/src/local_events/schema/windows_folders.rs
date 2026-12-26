pub(super) const SHORTEN_SESSION_FOLDERS: &str =
    r"UPDATE sessions SET cwd = substr(cwd, 5) WHERE cwd LIKE '\\?\_:\%'";

pub(super) const SHORTEN_PROMPT_HISTORY_FOLDERS: &str =
    r"UPDATE prompt_history SET cwd = substr(cwd, 5) WHERE cwd LIKE '\\?\_:\%'";
