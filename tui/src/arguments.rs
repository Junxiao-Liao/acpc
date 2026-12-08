use std::path::PathBuf;

use clap::Parser;
use uuid::Uuid;

#[derive(Parser)]
#[command(version, about)]
pub struct Arguments {
    #[arg(long, required_unless_present = "replay", conflicts_with = "replay")]
    pub registry: Option<PathBuf>,
    #[arg(long, required_unless_present = "replay", conflicts_with = "replay")]
    pub harness: Option<String>,
    #[arg(long, default_value = ".")]
    pub cwd: PathBuf,
    #[arg(long, conflicts_with = "replay")]
    pub prompt: Option<String>,
    #[arg(long)]
    pub replay: Option<Uuid>,
    #[arg(long, requires = "replay")]
    pub after_seq: Option<i64>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
}
