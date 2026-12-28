use std::collections::BTreeMap;

use acpc_core::{ConcurrencyLimit, TierCandidate};
use anyhow::{Context, bail};
use rust_i18n::t;

use super::tiers_cmd::non_empty;
use crate::strings::cli;

const CANDIDATE_FIELDS: &[&str] = &["harness", "model", "effort", "intelligence", "note"];
const NOTE_AT_THE_END: &str = ",note=";
const LIMIT_FIELDS: &[&str] = &["harness", "model", "max"];

#[derive(Clone, Debug)]
pub(crate) struct LimitChange {
    pub harness_id: String,
    pub model_id: Option<String>,
    pub max_concurrent: Option<u32>,
}

impl LimitChange {
    pub(crate) fn apply(self, limits: &mut Vec<ConcurrencyLimit>) {
        limits
            .retain(|limit| limit.harness_id != self.harness_id || limit.model_id != self.model_id);
        limits.extend(self.max_concurrent.map(|max_concurrent| ConcurrencyLimit {
            harness_id: self.harness_id,
            model_id: self.model_id,
            max_concurrent,
        }));
    }
}

pub(super) fn parse_candidate(text: &str) -> anyhow::Result<TierCandidate> {
    let (text, note) = split_off_note(text);
    let mut fields = parse_fields(text, CANDIDATE_FIELDS)?;
    let candidate = TierCandidate::new(required(&mut fields, "harness")?)
        .with_model(fields.remove("model").and_then(non_empty))
        .with_effort(fields.remove("effort").and_then(non_empty));
    let intelligence = match fields.remove("intelligence") {
        Some(value) => value
            .parse()
            .with_context(|| t!(cli::TIER_NUMBER_EXPECTED, field = "intelligence").into_owned())?,
        None => candidate.intelligence,
    };
    Ok(TierCandidate {
        intelligence,
        note: note.or_else(|| fields.remove("note")).and_then(non_empty),
        ..candidate
    })
}

fn split_off_note(text: &str) -> (&str, Option<&str>) {
    text.split_once(NOTE_AT_THE_END)
        .map_or((text, None), |(fields, note)| (fields, Some(note)))
}

pub(super) fn parse_limit(text: &str) -> anyhow::Result<LimitChange> {
    let mut fields = parse_fields(text, LIMIT_FIELDS)?;
    let harness_id = required(&mut fields, "harness")?.to_owned();
    let model_id = fields.remove("model").and_then(non_empty);
    let max_concurrent = match required(&mut fields, "max")? {
        "none" => None,
        value => Some(
            value
                .parse()
                .with_context(|| t!(cli::TIER_NUMBER_EXPECTED, field = "max").into_owned())?,
        ),
    };
    Ok(LimitChange {
        harness_id,
        model_id,
        max_concurrent,
    })
}

fn required<'a>(fields: &mut BTreeMap<&str, &'a str>, name: &str) -> anyhow::Result<&'a str> {
    fields
        .remove(name)
        .filter(|value| !value.is_empty())
        .with_context(|| t!(cli::TIER_FIELD_MISSING, field = name).into_owned())
}

fn parse_fields<'a>(text: &'a str, known: &[&str]) -> anyhow::Result<BTreeMap<&'a str, &'a str>> {
    let mut fields = BTreeMap::new();
    for part in split_outside_brackets(text) {
        let Some((name, value)) = part.split_once('=') else {
            bail!(t!(cli::TIER_FIELD_WITHOUT_VALUE, part = part).to_string());
        };
        let name = name.trim();
        if !known.contains(&name) {
            bail!(
                t!(
                    cli::TIER_FIELD_UNKNOWN,
                    field = name,
                    known = known.join(", ")
                )
                .to_string()
            );
        }
        if fields.insert(name, value.trim()).is_some() {
            bail!(t!(cli::TIER_FIELD_REPEATED, field = name).to_string());
        }
    }
    Ok(fields)
}

fn split_outside_brackets(text: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0_usize;
    text.split(move |character| {
        match character {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        character == ',' && depth == 0
    })
}
