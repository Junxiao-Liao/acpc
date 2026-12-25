use std::time::Duration;

use similar::{ChangeTag, DiffOp, TextDiff};

const LINES_AROUND_A_CHANGE: usize = 2;
const DIFF_TIME_LIMIT: Duration = Duration::from_millis(100);
const LEFT_OUT: &str = "⋮\n";

pub(super) fn changed_lines(old_text: &str, new_text: &str) -> String {
    let same_line_endings = old_text.contains("\r\n") && new_text.contains("\r\n");
    if same_line_endings {
        return compared(
            &old_text.replace("\r\n", "\n"),
            &new_text.replace("\r\n", "\n"),
        );
    }
    compared(old_text, new_text)
}

fn compared(old_text: &str, new_text: &str) -> String {
    let diff = TextDiff::configure()
        .timeout(DIFF_TIME_LIMIT)
        .diff_lines(old_text, new_text);
    let hunk = |operations: &Vec<DiffOp>| {
        operations
            .iter()
            .flat_map(|operation| diff.iter_changes(operation))
            .map(|change| {
                let mark = match change.tag() {
                    ChangeTag::Delete => '-',
                    ChangeTag::Insert => '+',
                    ChangeTag::Equal => ' ',
                };
                format!("{mark}{}\n", change.value().trim_end_matches('\n'))
            })
            .collect::<String>()
    };
    diff.grouped_ops(LINES_AROUND_A_CHANGE)
        .iter()
        .map(hunk)
        .collect::<Vec<_>>()
        .join(LEFT_OUT)
        .trim_end_matches('\n')
        .to_owned()
}
