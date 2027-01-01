use anyhow::anyhow;
use rust_i18n::t;

use super::SampledStack;
use crate::diagnostics::strings::CPU_PROFILE_NOT_AVAILABLE;

pub(super) enum Sampler {}

impl Sampler {
    pub(super) fn start(_samples_per_second: u16) -> anyhow::Result<Self> {
        Err(not_available())
    }

    pub(super) fn finish(self) -> anyhow::Result<Vec<SampledStack>> {
        match self {}
    }
}

pub(super) fn check_available() -> anyhow::Result<()> {
    Err(not_available())
}

pub(super) const fn remove_sampler_files() {}

fn not_available() -> anyhow::Error {
    anyhow!(t!(CPU_PROFILE_NOT_AVAILABLE).into_owned())
}
