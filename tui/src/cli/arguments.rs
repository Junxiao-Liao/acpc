use std::path::PathBuf;

use acpc_core::TierCandidate;
use clap::{Args, Parser, Subcommand};
use rust_i18n::t;

use super::resume_arguments::{CHOOSE_FROM_LIST, ResumeArguments};
use super::tier_arguments::{LimitChange, parse_candidate, parse_limit};
use crate::strings::cli;

#[derive(Parser)]
#[command(
    name = "acpc",
    version,
    about = t!(cli::ABOUT).into_owned(),
    after_help = format!("{}\n\n{}", t!(cli::CANDIDATE_FIELDS), t!(cli::EXAMPLES))
)]
pub(crate) struct Arguments {
    #[command(subcommand)]
    pub command: Option<CliCommand>,

    #[arg(value_name = "PROMPT", help = t!(cli::HELP_POSITIONAL_PROMPT).into_owned())]
    pub positional_prompt: Option<String>,

    #[arg(
        short = 'p',
        long = "prompt",
        value_name = "PROMPT",
        conflicts_with_all = ["replay", "remote_host"],
        help = t!(cli::HELP_PROMPT).into_owned()
    )]
    pub prompt: Option<String>,

    #[command(flatten, next_help_heading = t!(cli::GROUP_SESSION).into_owned())]
    pub session: SessionArguments,

    #[command(flatten, next_help_heading = t!(cli::GROUP_PERMISSIONS).into_owned())]
    pub permissions: PermissionArguments,

    #[command(flatten, next_help_heading = t!(cli::GROUP_TIERS).into_owned())]
    pub tiers: SessionTierArguments,

    #[command(flatten, next_help_heading = t!(cli::GROUP_HOSTED).into_owned())]
    pub hosted: HostedArguments,

    #[command(flatten, next_help_heading = t!(cli::GROUP_DATA).into_owned())]
    pub data: DataArguments,
}

#[derive(Args)]
pub(crate) struct SessionArguments {
    #[arg(
        long,
        value_name = "HARNESS",
        conflicts_with_all = ["replay", "remote_host"],
        help = t!(cli::HELP_HARNESS).into_owned()
    )]
    pub harness: Option<String>,

    #[arg(short = 'm', long, value_name = "MODEL", help = t!(cli::HELP_MODEL).into_owned())]
    pub model: Option<String>,

    #[arg(short = 'C', long, value_name = "FOLDER", help = t!(cli::HELP_CWD).into_owned())]
    pub cwd: Option<PathBuf>,

    #[arg(
        short = 'c',
        long = "continue",
        conflicts_with_all = ["replay", "list_native", "resume", "remote_host"],
        help = t!(cli::HELP_CONTINUE).into_owned()
    )]
    pub continue_latest: bool,

    #[arg(
        short = 'r',
        long = "resume",
        value_name = "SESSION",
        num_args = 0..=1,
        default_missing_value = CHOOSE_FROM_LIST,
        conflicts_with_all = ["replay", "list_native", "remote_host"],
        help = t!(cli::HELP_RESUME).into_owned()
    )]
    pub resume: Option<String>,

    #[arg(long, help = t!(cli::HELP_PLAIN).into_owned())]
    pub plain: bool,
}

#[derive(Args)]
pub(crate) struct PermissionArguments {
    #[arg(long, help = t!(cli::HELP_ALLOW_WRITE).into_owned())]
    pub allow_write: bool,

    #[arg(long, help = t!(cli::HELP_ALLOW_WEB).into_owned())]
    pub allow_web: bool,

    #[arg(long, value_name = "PROGRAM", help = t!(cli::HELP_ALLOW_EXEC).into_owned())]
    pub allow_exec: Vec<String>,

    #[arg(long, help = t!(cli::HELP_DANGEROUSLY_ALLOW_ALL).into_owned())]
    pub dangerously_allow_all: bool,
}

impl PermissionArguments {
    pub(crate) fn allow_something(&self) -> bool {
        self.allow_write
            || self.allow_web
            || self.dangerously_allow_all
            || !self.allow_exec.is_empty()
    }
}

#[derive(Args)]
pub(crate) struct HostedArguments {
    #[arg(long, value_name = "URL", help = t!(cli::HELP_REMOTE_HOST).into_owned())]
    pub remote_host: Option<String>,

    #[arg(
        long = "remote-control",
        alias = "bridge-host",
        value_name = "URL",
        conflicts_with_all = ["replay", "list_native", "prompt", "positional_prompt", "remote_host"],
        help = t!(cli::HELP_REMOTE_CONTROL).into_owned()
    )]
    pub bridge_host: Option<String>,

    #[arg(
        long = "remote-control-token",
        alias = "bridge-token",
        value_name = "TOKEN",
        help = t!(cli::HELP_REMOTE_CONTROL_TOKEN).into_owned()
    )]
    pub bridge_token: Option<String>,
}

#[derive(Args)]
pub(crate) struct DataArguments {
    #[arg(
        long,
        value_name = "SESSION",
        conflicts_with = "remote_host",
        help = t!(cli::HELP_REPLAY).into_owned()
    )]
    pub replay: Option<String>,

    #[arg(
        long,
        value_name = "NUMBER",
        requires = "replay",
        help = t!(cli::HELP_AFTER_SEQ).into_owned()
    )]
    pub after_seq: Option<i64>,

    #[arg(
        long,
        conflicts_with_all = ["replay", "prompt", "positional_prompt", "resume", "continue_latest", "remote_host"],
        help = t!(cli::HELP_LIST_NATIVE).into_owned()
    )]
    pub list_native: bool,

    #[arg(
        long,
        global = true,
        value_name = "FOLDER",
        help = t!(cli::HELP_DATA_DIR).into_owned()
    )]
    pub data_dir: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        value_name = "FILE",
        help = t!(cli::HELP_LOG_FILE).into_owned()
    )]
    pub log_file: Option<PathBuf>,

    #[arg(long, global = true, help = t!(cli::HELP_TRACE_ACP).into_owned())]
    pub trace_acp: bool,
}

#[derive(Args)]
pub(crate) struct SessionTierArguments {
    #[arg(
        long,
        value_name = "HARNESS",
        group = "any_worker",
        conflicts_with_all = ["replay", "list_native", "remote_host"],
        help = t!(cli::HELP_WORKER).into_owned()
    )]
    pub worker: Option<String>,

    #[arg(
        long,
        value_name = "MODEL",
        requires = "worker",
        help = t!(cli::HELP_WORKER_MODEL).into_owned()
    )]
    pub worker_model: Option<String>,

    #[arg(
        long,
        group = "any_worker",
        value_name = "FIELDS",
        value_parser = parse_candidate,
        conflicts_with_all = ["replay", "list_native", "remote_host"],
        help = t!(cli::HELP_WORKER_CANDIDATE).into_owned()
    )]
    pub worker_candidate: Vec<TierCandidate>,

    #[arg(
        long,
        value_name = "HARNESS",
        requires = "any_worker",
        help = t!(cli::HELP_MIDDLE).into_owned()
    )]
    pub middle: Option<String>,

    #[arg(
        long,
        value_name = "MODEL",
        requires = "middle",
        help = t!(cli::HELP_MIDDLE_MODEL).into_owned()
    )]
    pub middle_model: Option<String>,

    #[arg(
        long,
        requires = "any_worker",
        conflicts_with = "middle",
        value_name = "FIELDS",
        value_parser = parse_candidate,
        help = t!(cli::HELP_MIDDLE_CANDIDATE).into_owned()
    )]
    pub middle_candidate: Vec<TierCandidate>,

    #[arg(long, hide = true)]
    pub allow_automated_workers: bool,

    #[arg(
        long,
        value_name = "POLICY",
        requires = "any_worker",
        help = t!(cli::HELP_DELEGATION_POLICY).into_owned()
    )]
    pub delegation_policy: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum CliCommand {
    #[command(about = t!(cli::ABOUT_HARNESS).into_owned())]
    Harness {
        #[command(subcommand)]
        action: HarnessCommand,
    },
    #[command(visible_alias = "fusion", about = t!(cli::ABOUT_TIERS).into_owned())]
    Tiers {
        #[command(subcommand)]
        action: TiersCommand,
    },
    #[command(about = t!(cli::ABOUT_CONFIG).into_owned())]
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
    #[command(about = t!(cli::HELP_RESUME).into_owned())]
    Resume(ResumeArguments),
    #[command(about = t!(cli::ABOUT_SESSIONS).into_owned())]
    Sessions {
        #[command(subcommand)]
        action: Option<SessionsCommand>,
    },
    #[command(about = t!(cli::ABOUT_UPDATE).into_owned())]
    Update {
        #[arg(long, value_name = "TAG", help = t!(cli::HELP_UPDATE_VERSION).into_owned())]
        version: Option<String>,
        #[arg(long, help = t!(cli::HELP_UPDATE_CHECK).into_owned())]
        check: bool,
        #[arg(long, help = t!(cli::HELP_UPDATE_FORCE).into_owned())]
        force: bool,
    },
    #[command(about = t!(cli::ABOUT_UNINSTALL).into_owned())]
    Uninstall {
        #[arg(
            long,
            help = t!(cli::HELP_UNINSTALL_PURGE).into_owned()
        )]
        purge: bool,
        #[arg(short = 'y', long, help = t!(cli::HELP_UNINSTALL_YES).into_owned())]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum HarnessCommand {
    #[command(about = t!(cli::ABOUT_HARNESS_LIST).into_owned())]
    List,
    #[command(about = t!(cli::ABOUT_HARNESS_SYNC).into_owned())]
    Sync,
    #[command(about = t!(cli::ABOUT_HARNESS_CATALOG).into_owned())]
    Catalog,
    #[command(about = t!(cli::ABOUT_HARNESS_INSTALL).into_owned())]
    Install(InstallHarnessArguments),
    #[command(about = t!(cli::ABOUT_HARNESS_TEST).into_owned())]
    Test {
        #[arg(value_name = "HARNESS", help = t!(cli::HELP_CONFIGURED_HARNESS).into_owned())]
        id: String,
    },
    #[command(about = t!(cli::ABOUT_HARNESS_ADD).into_owned())]
    Add(AddHarnessArguments),
    #[command(about = t!(cli::ABOUT_HARNESS_REMOVE).into_owned())]
    Remove {
        #[arg(value_name = "HARNESS", help = t!(cli::HELP_CONFIGURED_HARNESS).into_owned())]
        id: String,
    },
}

#[derive(Args)]
pub(crate) struct InstallHarnessArguments {
    #[arg(value_name = "AGENT", help = t!(cli::HELP_INSTALL_ID).into_owned())]
    pub id: String,
    #[arg(
        long,
        help = t!(cli::HELP_INSTALL_CONSENT_RUNNER).into_owned()
    )]
    pub consent_runner: bool,
    #[arg(long, help = t!(cli::HELP_ADD_CONSUMER_SUBSCRIPTION).into_owned())]
    pub consumer_subscription: bool,
    #[arg(short = 'm', long, value_name = "MODEL", help = t!(cli::HELP_ADD_MODEL).into_owned())]
    pub model: Option<String>,
    #[arg(long, help = t!(cli::HELP_ADD_DEFAULT).into_owned())]
    pub default: bool,
}

#[derive(Args)]
pub(crate) struct AddHarnessArguments {
    #[arg(value_name = "NAME", help = t!(cli::HELP_ADD_ID).into_owned())]
    pub id: String,
    #[arg(value_name = "PROGRAM", help = t!(cli::HELP_ADD_COMMAND).into_owned())]
    pub command: String,
    #[arg(
        long = "arg",
        value_name = "ARGUMENT",
        allow_hyphen_values = true,
        help = t!(cli::HELP_ADD_ARG).into_owned()
    )]
    pub args: Vec<String>,
    #[arg(
        long = "env",
        value_name = "KEY=VALUE",
        help = t!(cli::HELP_ADD_ENV).into_owned()
    )]
    pub env: Vec<String>,
    #[arg(long, value_name = "PROGRAM", help = t!(cli::HELP_ADD_LOGIN_COMMAND).into_owned())]
    pub login_command: Option<String>,
    #[arg(
        long = "login-arg",
        value_name = "ARGUMENT",
        allow_hyphen_values = true,
        help = t!(cli::HELP_ADD_LOGIN_ARGS).into_owned()
    )]
    pub login_args: Vec<String>,
    #[arg(long, help = t!(cli::HELP_ADD_CONSUMER_SUBSCRIPTION).into_owned())]
    pub consumer_subscription: bool,
    #[arg(short = 'm', long, value_name = "MODEL", help = t!(cli::HELP_ADD_MODEL).into_owned())]
    pub model: Option<String>,
    #[arg(long, help = t!(cli::HELP_ADD_DEFAULT).into_owned())]
    pub default: bool,
}

#[derive(Subcommand)]
pub(crate) enum TiersCommand {
    #[command(about = t!(cli::ABOUT_TIERS_SHOW).into_owned())]
    Show,
    #[command(about = t!(cli::ABOUT_TIERS_SET).into_owned(), after_help = t!(cli::TIER_FIELDS).into_owned())]
    Set(Box<SetTiersArguments>),
}

#[derive(Args)]
pub(crate) struct SetTiersArguments {
    #[arg(long, value_name = "1-tier|2-tier|3-tier", help = t!(cli::HELP_TIERS_MODE).into_owned())]
    pub mode: Option<String>,
    #[arg(long, value_name = "HARNESS", help = t!(cli::HELP_TIERS_LEAD).into_owned())]
    pub lead: Option<String>,
    #[arg(long, value_name = "MODEL", help = t!(cli::HELP_MODEL).into_owned())]
    pub lead_model: Option<String>,
    #[arg(long, value_name = "HARNESS", help = t!(cli::HELP_MIDDLE).into_owned())]
    pub middle: Option<String>,
    #[arg(long, value_name = "MODEL", help = t!(cli::HELP_MIDDLE_MODEL).into_owned())]
    pub middle_model: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["middle", "middle_model"],
        value_name = "FIELDS",
        value_parser = parse_candidate,
        help = t!(cli::HELP_MIDDLE_CANDIDATE).into_owned()
    )]
    pub middle_candidate: Vec<TierCandidate>,
    #[arg(long, value_name = "HARNESS", help = t!(cli::HELP_WORKER).into_owned())]
    pub worker: Option<String>,
    #[arg(long, value_name = "MODEL", help = t!(cli::HELP_WORKER_MODEL).into_owned())]
    pub worker_model: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["worker", "worker_model"],
        value_name = "FIELDS",
        value_parser = parse_candidate,
        help = t!(cli::HELP_WORKER_CANDIDATE).into_owned()
    )]
    pub worker_candidate: Vec<TierCandidate>,
    #[arg(
        long,
        value_name = "FIELDS",
        value_parser = parse_limit,
        help = t!(cli::HELP_TIERS_LIMIT).into_owned()
    )]
    pub limit: Vec<LimitChange>,
    #[arg(long, value_name = "true|false", hide_possible_values = true, help = t!(cli::HELP_ALLOW_AUTOMATED_WORKERS).into_owned())]
    pub allow_automated_workers: Option<bool>,
    #[arg(long, value_name = "POLICY", help = t!(cli::HELP_DELEGATION_POLICY).into_owned())]
    pub delegation_policy: Option<String>,
    #[arg(long, value_name = "SECONDS", help = t!(cli::HELP_TIERS_DELEGATION_TIMEOUT).into_owned())]
    pub delegation_timeout_secs: Option<u64>,
    #[arg(long, value_name = "true|false", hide_possible_values = true, help = t!(cli::HELP_TIERS_INCLUDE_SESSION_BRIEF).into_owned())]
    pub include_session_brief: Option<bool>,
}

#[derive(Subcommand)]
pub(crate) enum SessionsCommand {
    #[command(about = t!(cli::ABOUT_SESSIONS_LIST).into_owned())]
    List,
    #[command(about = t!(cli::ABOUT_SESSIONS_DELETE).into_owned())]
    Delete {
        #[arg(value_name = "SESSION", help = t!(cli::HELP_SESSIONS_DELETE_ID).into_owned())]
        id: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum ConfigCommand {
    #[command(about = t!(cli::ABOUT_CONFIG_SHOW).into_owned())]
    Show,
    #[command(about = t!(cli::ABOUT_CONFIG_HANDOFF).into_owned())]
    Handoff {
        #[arg(
            long, value_name = "HARNESS",
            help = t!(cli::HELP_HANDOFF_SUMMARIZE_WITH).into_owned()
        )]
        summarize_with: Option<String>,
        #[arg(
            long, value_name = "NUMBER",
            default_value_t = 0,
            help = t!(cli::HELP_HANDOFF_MINIMUM_EVENTS).into_owned()
        )]
        minimum_events: u64,
        #[arg(long, help = t!(cli::HELP_HANDOFF_CLEAR).into_owned())]
        clear: bool,
    },
    #[command(about = t!(cli::ABOUT_CONFIG_ADD_DIR).into_owned())]
    AddDir {
        #[arg(value_name = "FOLDER", help = t!(cli::HELP_ADD_DIR_PATH).into_owned())]
        path: String,
    },
    #[command(about = t!(cli::ABOUT_CONFIG_REMOVE_DIR).into_owned())]
    RemoveDir {
        #[arg(value_name = "FOLDER", help = t!(cli::HELP_REMOVE_DIR_PATH).into_owned())]
        path: String,
    },
    #[command(about = t!(cli::ABOUT_CONFIG_CLEAR_DIRS).into_owned())]
    ClearDirs,
    #[command(about = t!(cli::ABOUT_CONFIG_STORAGE).into_owned())]
    Storage(HistoryLimitArguments),
}

#[derive(Args)]
pub(crate) struct HistoryLimitArguments {
    #[arg(long, value_name = "COUNT", help = t!(cli::HELP_STORAGE_MAX_SESSIONS).into_owned())]
    pub max_sessions: Option<u64>,
    #[arg(long, value_name = "DAYS", help = t!(cli::HELP_STORAGE_MAX_AGE_DAYS).into_owned())]
    pub max_age_days: Option<u64>,
    #[arg(long, value_name = "MIB", help = t!(cli::HELP_STORAGE_MAX_DB_MIB).into_owned())]
    pub max_db_mib: Option<u64>,
}
