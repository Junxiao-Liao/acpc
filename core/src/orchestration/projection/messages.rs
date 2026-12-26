use super::answer_text::OMISSION_MARKER;

pub const REPORT_LIMIT_BYTES: usize = 32 * 1024;
const TRUNCATION_MARKER: &str = "\n[report truncated]";

pub fn complete_lines(report: &str) -> &str {
    let from_a_whole_line = match report.strip_prefix(OMISSION_MARKER) {
        Some(cut) => cut
            .trim_start_matches('\n')
            .split_once('\n')
            .map_or("", |(_, complete)| complete),
        None => report,
    };
    match from_a_whole_line.strip_suffix(TRUNCATION_MARKER) {
        Some(cut) => cut.rsplit_once('\n').map_or("", |(complete, _)| complete),
        None => from_a_whole_line,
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
