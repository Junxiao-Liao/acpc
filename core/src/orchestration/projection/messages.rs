pub const REPORT_LIMIT_BYTES: usize = 8 * 1024;
const TRUNCATION_MARKER: &str = "\n[report truncated]";

pub fn complete_lines(report: &str) -> &str {
    match report.strip_suffix(TRUNCATION_MARKER) {
        Some(cut) => cut.rsplit_once('\n').map_or("", |(complete, _)| complete),
        None => report,
    }
}

pub fn bounded_report(text: &str) -> String {
    let sanitized = text
        .chars()
        .filter(|character| !character.is_control() || *character == '\n' || *character == '\t')
        .collect::<String>();
    if sanitized.len() <= REPORT_LIMIT_BYTES {
        return sanitized;
    }
    let limit = REPORT_LIMIT_BYTES.saturating_sub(TRUNCATION_MARKER.len());
    let mut end = limit;
    while !sanitized.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{TRUNCATION_MARKER}", &sanitized[..end])
}
