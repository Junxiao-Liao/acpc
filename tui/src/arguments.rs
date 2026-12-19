use std::path::PathBuf;

use clap::{Parser, Subcommand};
use uuid::Uuid;

const EXAMPLES: &str = "\
Examples:
  acpc                                   Start interactive TUI (or first-run setup)
  acpc \"explain this repository\"         Run a one-shot prompt and exit
  acpc -c                                Continue the latest session in this workspace
  acpc -r                                Pick and resume a previous local session
  acpc harness sync                      Sync the official ACP Registry catalog
  acpc harness test <id>                 Verify a harness with an ACP handshake
  acpc fusion set --mode 2-tier --lead claude --worker codex --allow-automated-workers true
  acpc update                            Update acpc in place from GitHub Releases
  acpc uninstall                         Remove the installed acpc binary";

#[derive(Parser)]
#[command(
    name = "acpc",
    version,
    about = "Local ACP multi-harness client and 1/2/3-tier orchestrator",
    after_help = EXAMPLES
)]
pub struct Arguments {
    #[command(subcommand)]
    pub command: Option<CliCommand>,

    #[arg(value_name = "PROMPT", help = "Run a one-shot prompt and exit")]
    pub positional_prompt: Option<String>,

    #[arg(
        short = 'p',
        long = "prompt",
        conflicts_with_all = ["replay", "remote_host"],
        help = "Run a one-shot prompt non-interactively and exit"
    )]
    pub prompt: Option<String>,

    #[arg(
        long,
        conflicts_with_all = ["replay", "resume", "continue_latest", "remote_host"],
        help = "Override the configured default lead harness ID"
    )]
    pub harness: Option<String>,

    #[arg(short = 'm', long, help = "Override the model ID for the lead harness")]
    pub model: Option<String>,

    #[arg(
        short = 'C',
        long,
        help = "Working directory for the session (defaults to current directory)"
    )]
    pub cwd: Option<PathBuf>,

    #[arg(
        long,
        conflicts_with_all = ["replay", "list_native", "remote_host"],
        help = "Use a configured worker harness for automated delegation"
    )]
    pub worker: Option<String>,

    #[arg(
        long,
        requires = "worker",
        help = "Override the model ID for the worker harness"
    )]
    pub worker_model: Option<String>,

    #[arg(
        long,
        requires = "worker",
        help = "Use a configured middle harness between the lead and worker"
    )]
    pub middle: Option<String>,

    #[arg(
        long,
        requires = "middle",
        help = "Override the model ID for the middle harness"
    )]
    pub middle_model: Option<String>,

    #[arg(
        long,
        help = "Authorize automated downstream agent credentials for delegation"
    )]
    pub allow_automated_workers: bool,

    #[arg(
        long,
        help = "Non-interactive runs: auto-approve writes whose targets stay inside the workspace"
    )]
    pub allow_write: bool,

    #[arg(
        long,
        value_name = "EXECUTABLE[:SUB1,SUB2]",
        help = "Non-interactive runs: auto-approve matching shell commands (repeatable; shell operators never match)"
    )]
    pub allow_exec: Vec<String>,

    #[arg(
        long,
        conflicts_with_all = ["allow_write", "allow_exec"],
        help = "Non-interactive runs: approve every permission request without scoping (dangerous)"
    )]
    pub dangerously_allow_all: bool,
    #[arg(
        long,
        requires = "worker",
        help = "Delegation layering policy: encouraged or coordinator"
    )]
    pub layering_policy: Option<String>,

    #[arg(
        long,
        conflicts_with_all = ["replay", "prompt", "positional_prompt", "import_native", "resume", "continue_latest", "remote_host"],
        help = "List native sessions as JSONL without opening local history"
    )]
    pub list_native: bool,

    #[arg(
        long,
        conflicts_with_all = ["replay", "resume", "continue_latest", "remote_host"],
        help = "Import a listed native session into local acpc event history"
    )]
    pub import_native: Option<String>,

    #[arg(
        short = 'c',
        long = "continue",
        conflicts_with_all = ["replay", "list_native", "import_native", "resume", "remote_host"],
        help = "Continue the most recent session for the current workspace"
    )]
    pub continue_latest: bool,

    #[arg(
        short = 'r',
        long = "resume",
        num_args = 0..=1,
        default_missing_value = "pick",
        conflicts_with_all = ["replay", "list_native", "import_native", "remote_host"],
        help = "Resume a logical session by UUID, or pick interactively when omitted"
    )]
    pub resume: Option<String>,

    #[arg(
        long,
        conflicts_with = "remote_host",
        help = "Print stored canonical events for a logical session UUID as JSONL"
    )]
    pub replay: Option<Uuid>,

    #[arg(
        long,
        requires = "replay",
        help = "Start replaying events strictly after this sequence number"
    )]
    pub after_seq: Option<i64>,

    #[arg(
        long,
        global = true,
        help = "Override the local acpc Turso data directory"
    )]
    pub data_dir: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help = "Write verbose structured diagnostic logs to this file (or set ACPC_LOG=error|warn|info|debug|trace)"
    )]
    pub log_file: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        help = "Trace raw redacted ACP wire frames into <data-dir>/logs/acp-wire-<session-id>.jsonl (or set ACPC_LOG_ACP=1)"
    )]
    pub trace_acp: bool,

    #[arg(
        long,
        help = "Force line-oriented terminal mode instead of full-screen TUI"
    )]
    pub plain: bool,

    #[arg(
        long,
        help = "Connect to a hosted acpc server to open cloud Projects and Chats"
    )]
    pub remote_host: Option<String>,

    #[arg(
        long,
        conflicts_with_all = ["replay", "list_native", "prompt", "positional_prompt", "remote_host"],
        help = "Expose the live local session to a hosted acpc server as a remote-control work"
    )]
    pub bridge_host: Option<String>,

    #[arg(
        long,
        help = "Bearer JWT for remote-control bridge or hosted cloud access (or set ACPC_BRIDGE_TOKEN)"
    )]
    pub bridge_token: Option<String>,
}

#[derive(Subcommand)]
pub enum CliCommand {
    #[command(about = "Manage configured local ACP harnesses")]
    Harness {
        #[command(subcommand)]
        action: HarnessCommand,
    },
    #[command(about = "Inspect or configure 1/2/3-tier defaults")]
    Fusion {
        #[command(subcommand)]
        action: FusionCommand,
    },
    #[command(about = "Configure handoff policy and workspace directories")]
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
    #[command(about = "List recent local sessions")]
    Sessions,
    #[command(about = "Update the acpc binary in place from GitHub Releases")]
    Update {
        #[arg(long, help = "Install a specific release tag instead of latest")]
        version: Option<String>,
        #[arg(long, help = "Check for a newer release without modifying the binary")]
        check: bool,
        #[arg(long, help = "Reinstall even if already on the resolved version")]
        force: bool,
    },
    #[command(about = "Remove the installed acpc binary (use --purge to also delete local data)")]
    Uninstall {
        #[arg(
            long,
            help = "Also remove local acpc data (acpc.db) and installer PATH entries"
        )]
        purge: bool,
        #[arg(short = 'y', long, help = "Skip interactive confirmation prompt")]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum HarnessCommand {
    #[command(about = "List configured local ACP harnesses")]
    List,
    #[command(about = "Fetch the official ACP Registry and cache it locally")]
    Sync,
    #[command(about = "Show cached ACP Registry entries resolved against local PATH")]
    Catalog,
    #[command(about = "Add a harness from the cached ACP Registry (local PATH first)")]
    Install {
        #[arg(help = "Agent ID from the synced ACP Registry")]
        id: String,
        #[arg(
            long,
            help = "Explicitly consent to running an npx/uvx package runner when no local binary is on PATH"
        )]
        consent_runner: bool,
        #[arg(long, help = "Mark harness as a consumer-subscription CLI")]
        consumer_subscription: bool,
        #[arg(short = 'm', long, help = "Default ACP model ID for this harness")]
        model: Option<String>,
        #[arg(long, help = "Set this harness as the default lead harness")]
        default: bool,
    },
    #[command(about = "Test a configured harness with an ACP initialize handshake")]
    Test {
        #[arg(help = "Configured harness ID to probe")]
        id: String,
    },
    #[command(about = "Add or update a custom local stdio ACP harness")]
    Add {
        #[arg(help = "Unique identifier for this harness (e.g. lh, codex)")]
        id: String,
        #[arg(help = "Executable path or binary name on PATH")]
        command: String,
        #[arg(
            long = "arg",
            allow_hyphen_values = true,
            help = "Argument passed to the command (repeatable)"
        )]
        args: Vec<String>,
        #[arg(
            long = "env",
            value_name = "KEY=VALUE",
            help = "Environment variable for this harness (repeatable)"
        )]
        env: Vec<String>,
        #[arg(long, help = "Optional login executable for /login flows")]
        login_command: Option<String>,
        #[arg(
            long = "login-arg",
            allow_hyphen_values = true,
            help = "Argument for login command (repeatable)"
        )]
        login_args: Vec<String>,
        #[arg(long, help = "Mark harness as a consumer-subscription CLI")]
        consumer_subscription: bool,
        #[arg(short = 'm', long, help = "Default ACP model ID for this harness")]
        model: Option<String>,
        #[arg(long, help = "Set this harness as the default lead harness")]
        default: bool,
    },
    #[command(about = "Remove a configured harness from the local database")]
    Remove {
        #[arg(help = "Configured harness ID to remove")]
        id: String,
    },
}

#[derive(Subcommand)]
pub enum FusionCommand {
    #[command(about = "Show the current 1/2/3-tier Fusion configuration")]
    Show,
    #[command(about = "Update saved 1/2/3-tier Fusion defaults")]
    Set {
        #[arg(long, help = "Orchestration topology: solo, 2-tier, or 3-tier")]
        mode: Option<String>,
        #[arg(long, help = "Lead harness ID")]
        lead: Option<String>,
        #[arg(long, help = "Optional ACP model ID for the lead harness")]
        lead_model: Option<String>,
        #[arg(long, help = "Middle harness ID (for 3-tier mode)")]
        middle: Option<String>,
        #[arg(long, help = "Optional ACP model ID for the middle harness")]
        middle_model: Option<String>,
        #[arg(long, help = "Worker harness ID (for 2-tier and 3-tier modes)")]
        worker: Option<String>,
        #[arg(long, help = "Optional ACP model ID for the worker harness")]
        worker_model: Option<String>,
        #[arg(long, help = "Authorize automated downstream workers (true or false)")]
        allow_automated_workers: Option<bool>,
        #[arg(long, help = "Delegation layering policy: encouraged or coordinator")]
        layering_policy: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum ConfigCommand {
    #[command(about = "Configure optional LLM handoff summarization when switching harnesses")]
    Handoff {
        #[arg(
            long,
            help = "Harness ID used to summarize long histories during /switch"
        )]
        summarize_with: Option<String>,
        #[arg(
            long,
            default_value_t = 0,
            help = "Minimum event count before LLM summarization runs"
        )]
        minimum_events: u64,
        #[arg(long, help = "Clear handoff summarization policy")]
        clear: bool,
    },
    #[command(about = "Add an extra workspace directory passed to ACP sessions")]
    AddDir {
        #[arg(help = "Directory path to include alongside the session cwd")]
        path: String,
    },
    #[command(about = "Clear all configured additional workspace directories")]
    ClearDirs,
}
