use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
pub struct Arguments {
    #[arg(long)]
    pub registry: PathBuf,
    #[arg(long)]
    pub harness: String,
    #[arg(long, default_value = ".")]
    pub cwd: PathBuf,
    #[arg(long)]
    pub prompt: Option<String>,
}
