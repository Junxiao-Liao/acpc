use std::io::Write;

use acpc_core::diagnostics::{LogFields, log_error, redact_secrets};
use rust_i18n::t;

use crate::strings::FAILED_BECAUSE;

pub(crate) fn write_failure(failure: &str, reason: &str) {
    log_error("server", failure, reason, &LogFields::new());
    let line = redact_secrets(&t!(FAILED_BECAUSE, failure = failure, reason = reason));
    let _ = writeln!(std::io::stderr(), "{line}");
}
