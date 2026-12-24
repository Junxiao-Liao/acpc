use anyhow::ensure;
use rust_i18n::t;

use crate::strings::app;

const MAX_EXPORT_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn write_bounded_export(path: &std::path::Path, contents: &str) -> anyhow::Result<()> {
    ensure!(
        contents.len() <= MAX_EXPORT_BYTES,
        t!(app::EXPORT_TOO_LARGE, max = MAX_EXPORT_BYTES).to_string()
    );
    std::fs::write(path, contents)?;
    Ok(())
}
