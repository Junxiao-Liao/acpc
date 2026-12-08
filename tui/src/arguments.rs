use std::path::PathBuf;

use clap::Parser;
use uuid::Uuid;

#[derive(Parser)]
#[command(version, about)]
pub struct Arguments {
    #[arg(long, required_unless_present = "replay", conflicts_with = "replay")]
    pub registry: Option<PathBuf>,
    #[arg(
        long,
        required_unless_present_any = ["replay", "resume"],
        conflicts_with_all = ["replay", "resume"]
    )]
    pub harness: Option<String>,
    #[arg(long)]
    pub cwd: Option<PathBuf>,
    #[arg(long, conflicts_with = "replay")]
    pub prompt: Option<String>,
    #[arg(
        long,
        requires = "prompt",
        conflicts_with_all = ["replay", "list_native"],
        help = "Use a configured worker harness for automated one-shot delegation"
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
        help = "Authorize automated downstream agent credentials for this one-shot run"
    )]
    pub allow_automated_workers: bool,
    #[arg(
        long,
        conflicts_with_all = ["replay", "prompt", "import_native", "resume"],
        help = "List native sessions as JSONL without opening local history"
    )]
    pub list_native: bool,
    #[arg(
        long,
        conflicts_with_all = ["replay", "resume"],
        help = "Import a listed native session into local acpc event history"
    )]
    pub import_native: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["replay", "list_native", "import_native", "harness"],
        help = "Resume a logical acpc session from its latest native binding"
    )]
    pub resume: Option<Uuid>,
    #[arg(long)]
    pub replay: Option<Uuid>,
    #[arg(long, requires = "replay")]
    pub after_seq: Option<i64>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
}
