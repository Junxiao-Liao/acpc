use axum::http::StatusCode;
use rust_i18n::t;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::budget;
use crate::cloud_catalog::strings::{HOSTED_FILES_SHORTENED, HOSTED_PROMPT_TEMPLATE_INVALID};
use crate::hosted_runtime::ModelBudget;

const SHORTENED_FILE: &str = include_str!("../../../prompts/cloud/shortened_file.md");
const MOST_BYTES_PER_TOKEN: usize = 8;
const KILOBYTE: usize = 1024;

pub(super) type Note = (String, String);

pub(super) struct FittedNotes {
    pub notes: Vec<Note>,
    pub notice: Option<String>,
}

pub(super) fn may_fit_whole(model_budget: &ModelBudget, notes: &[Note]) -> bool {
    all_bytes(notes) <= budget::token_room(model_budget).saturating_mul(MOST_BYTES_PER_TOKEN)
}

fn all_bytes(notes: &[Note]) -> usize {
    notes.iter().map(|(_, content)| content.len()).sum()
}

pub(super) async fn fit_notes(
    model_budget: &ModelBudget,
    notes: &[Note],
    request_with: impl Fn(&[Note]) -> Result<String, ApiError>,
) -> Result<FittedNotes, ApiError> {
    let without_notes = budget::count_tokens(model_budget, &request_with(&[])?).await?;
    let tokens_for_request = budget::token_room(model_budget) / 4 * 3;
    let tokens_for_notes = tokens_for_request.saturating_sub(without_notes);
    let mut bytes = tokens_for_notes
        .saturating_mul(MOST_BYTES_PER_TOKEN)
        .min(all_bytes(notes));
    loop {
        let fitted = shortened_to(notes, bytes)?;
        if bytes == 0 {
            return Ok(fitted);
        }
        let tokens = budget::count_tokens(model_budget, &request_with(&fitted.notes)?).await?;
        if tokens <= tokens_for_request {
            return Ok(fitted);
        }
        let used = tokens.saturating_sub(without_notes).max(1);
        bytes = bytes.saturating_mul(tokens_for_notes) / used / 20 * 19;
    }
}

fn shortened_to(notes: &[Note], bytes: usize) -> Result<FittedNotes, ApiError> {
    let longest = longest_part(notes.iter().map(|(_, content)| content.len()), bytes);
    let mut fitted = Vec::with_capacity(notes.len());
    let mut shortened = Vec::new();
    for (name, content) in notes {
        if content.len() <= longest {
            fitted.push((name.clone(), content.clone()));
            continue;
        }
        let kept = beginning_of(content, longest);
        let shown = shown_part(kept.len(), content.len());
        fitted.push((name.clone(), with_mark(kept, &shown)?));
        shortened.push(format!("{name} ({shown})"));
    }
    Ok(FittedNotes {
        notes: fitted,
        notice: (!shortened.is_empty())
            .then(|| t!(HOSTED_FILES_SHORTENED, files = shortened.join(", ")).into_owned()),
    })
}

fn longest_part(lengths: impl Iterator<Item = usize>, bytes: usize) -> usize {
    let mut lengths: Vec<_> = lengths.collect();
    lengths.sort_unstable();
    let mut left = bytes;
    for (index, length) in lengths.iter().enumerate() {
        let even_share = left / (lengths.len() - index);
        if *length > even_share {
            return even_share;
        }
        left -= length;
    }
    usize::MAX
}

fn beginning_of(content: &str, longest: usize) -> &str {
    let end = (0..=longest)
        .rev()
        .find(|end| content.is_char_boundary(*end))
        .unwrap_or_default();
    content.get(..end).unwrap_or_default()
}

fn shown_part(kept: usize, whole: usize) -> String {
    if whole < 10 * KILOBYTE {
        format!("{kept} of {whole} bytes")
    } else {
        format!("{} of {} KB", kept / KILOBYTE, whole / KILOBYTE)
    }
}

fn with_mark(kept: &str, shown: &str) -> Result<String, ApiError> {
    acpc_core::prompts::render(
        "cloud/shortened_file.md",
        SHORTENED_FILE,
        &[("content", kept), ("shown", shown)],
    )
    .map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            HOSTED_PROMPT_TEMPLATE_INVALID,
        )
    })
}
