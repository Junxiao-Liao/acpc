use std::path::PathBuf;

use clap::Parser;
use uuid::Uuid;

#[derive(Parser)]
#[command(version, about)]
pub struct Arguments {
    #[arg(
        long,
        required_unless_present_any = ["replay", "remote_host"],
        conflicts_with_all = ["replay", "remote_host"]
    )]
    pub registry: Option<PathBuf>,
    #[arg(
        long,
        required_unless_present_any = ["replay", "resume", "remote_host"],
        conflicts_with_all = ["replay", "resume", "remote_host"]
    )]
    pub harness: Option<String>,
    #[arg(long)]
    pub cwd: Option<PathBuf>,
    #[arg(long, conflicts_with_all = ["replay", "remote_host"])]
    pub prompt: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["replay", "list_native", "remote_host"],
        help = "Use a configured worker harness for automated delegation"
    )]
    pub worker: Option<String>,
    #[arg(
        long,
        requires = "worker",
        help = "Use a configured middle harness between the lead and worker"
    )]
    pub middle: Option<String>,
    #[arg(
        long,
        requires = "worker",
        help = "Authorize automated downstream agent credentials for delegation"
    )]
    pub allow_automated_workers: bool,
    #[arg(
        long,
        conflicts_with_all = ["replay", "prompt", "import_native", "resume", "remote_host"],
        help = "List native sessions as JSONL without opening local history"
    )]
    pub list_native: bool,
    #[arg(
        long,
        conflicts_with_all = ["replay", "resume", "remote_host"],
        help = "Import a listed native session into local acpc event history"
    )]
    pub import_native: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["replay", "list_native", "import_native", "harness", "remote_host"],
        help = "Resume a logical acpc session from its latest native binding"
    )]
    pub resume: Option<Uuid>,
    #[arg(long, conflicts_with = "remote_host")]
    pub replay: Option<Uuid>,
    #[arg(long, requires = "replay")]
    pub after_seq: Option<i64>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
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
        conflicts_with_all = ["replay", "list_native", "prompt", "remote_host"],
        help = "Expose the live local session to a hosted acpc server as a remote-control work"
    )]
    pub bridge_host: Option<String>,
    #[arg(
        long,
        help = "Bearer JWT for remote-control bridge or hosted cloud access (or set ACPC_BRIDGE_TOKEN)"
    )]
    pub bridge_token: Option<String>,
}
