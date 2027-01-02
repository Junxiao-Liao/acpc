use std::path::PathBuf;

use clap::Args;
use rust_i18n::t;

use super::arguments::{Arguments, CliCommand, SessionArguments};
use crate::strings::cli;

pub(crate) const CHOOSE_FROM_LIST: &str = "pick";

#[derive(Args)]
pub(crate) struct ResumeArguments {
    #[arg(value_name = "SESSION", default_value = CHOOSE_FROM_LIST, hide_default_value = true, help = t!(cli::HELP_RESUME_SESSION).into_owned())]
    pub session: String,

    #[arg(long, value_name = "HARNESS", help = t!(cli::HELP_HARNESS).into_owned())]
    pub harness: Option<String>,

    #[arg(short = 'm', long, value_name = "MODEL", help = t!(cli::HELP_MODEL).into_owned())]
    pub model: Option<String>,

    #[arg(short = 'C', long, value_name = "FOLDER", help = t!(cli::HELP_CWD).into_owned())]
    pub cwd: Option<PathBuf>,

    #[arg(long, help = t!(cli::HELP_PLAIN).into_owned())]
    pub plain: bool,
}

impl Arguments {
    pub(crate) fn with_resume_command_as_option(mut self) -> Self {
        match self.command.take() {
            Some(CliCommand::Resume(resume)) => {
                self.session = SessionArguments {
                    harness: resume.harness.or(self.session.harness),
                    model: resume.model.or(self.session.model),
                    cwd: resume.cwd.or(self.session.cwd),
                    continue_latest: false,
                    resume: Some(resume.session),
                    plain: resume.plain || self.session.plain,
                };
            }
            other => self.command = other,
        }
        self
    }
}
