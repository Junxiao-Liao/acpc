use serde::Serialize;
use serde_json::{Map, Value};

use crate::approvals::elicitation_form::{FieldKind, FormField};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionPart {
    OwnAnswer,
    Note,
}

#[derive(Clone, Serialize)]
pub struct PartOfQuestion {
    pub question: String,
    pub part: QuestionPart,
}

impl QuestionPart {
    const ALL: [Self; 2] = [Self::OwnAnswer, Self::Note];

    fn field_names(self, question: &str) -> Vec<String> {
        let suffixes: &[&str] = match self {
            Self::OwnAnswer => &["other", "custom"],
            Self::Note => &["note"],
        };
        suffixes
            .iter()
            .map(|suffix| match question {
                "answer" => (*suffix).to_owned(),
                _ => format!("{question}_{suffix}"),
            })
            .collect()
    }

    fn fits(self, question: &FormField) -> bool {
        self == Self::Note || !question.choices.is_empty()
    }
}

pub(super) fn field_for_part<'a>(
    fields: &'a [FormField],
    question: &FormField,
    part: QuestionPart,
) -> Option<&'a FormField> {
    let names = part.field_names(&question.name);
    let is_optional_text = |field: &FormField| {
        !field.required && matches!(field.kind, FieldKind::String) && field.choices.is_empty()
    };
    fields.iter().find(|field| {
        part.fits(question)
            && field.name != question.name
            && names.contains(&field.name)
            && is_optional_text(field)
    })
}

pub(super) fn part_of_question(fields: &[FormField], field: &FormField) -> Option<PartOfQuestion> {
    fields.iter().find_map(|question| {
        QuestionPart::ALL
            .into_iter()
            .find(|part| {
                field_for_part(fields, question, *part)
                    .is_some_and(|found| found.name == field.name)
            })
            .map(|part| PartOfQuestion {
                question: question.name.clone(),
                part,
            })
    })
}

pub(super) fn non_empty_string(content: &Map<String, Value>, key: &str) -> Option<String> {
    content
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
