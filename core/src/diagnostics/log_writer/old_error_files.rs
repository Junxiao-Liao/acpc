use std::path::Path;
use std::time::{Duration, SystemTime};

const OLD_ERROR_FILES: [&str; 3] = ["errors.jsonl", "errors.1.jsonl", "errors.2.jsonl"];
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub(super) fn remove_old_error_files(logs_dir: &Path) {
    let now = SystemTime::now();
    OLD_ERROR_FILES
        .iter()
        .map(|name| logs_dir.join(name))
        .filter(|file| {
            std::fs::metadata(file)
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|changed| now.duration_since(changed).is_ok_and(|age| age >= KEPT_FOR))
        })
        .for_each(|file| drop(std::fs::remove_file(file)));
}
