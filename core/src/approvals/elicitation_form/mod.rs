use std::collections::HashSet;

use acpc_protocol::elicitation::ElicitationCard;
use rust_i18n::t;
use serde::Serialize;
use serde_json::{Map, Value};

use super::strings::{
    ANSWER_TOO_LONG, FIELD_INVALID, FIELD_NOT_NULL, MISSING_REQUIRED_FIELD, UNKNOWN_FIELD,
};
use crate::approvals::question_parts::{
    PartOfQuestion, QuestionPart, field_for_part, non_empty_string, part_of_question,
};

const MAX_SCHEMA_BYTES: usize = 256 * 1024;
const MAX_PROPERTIES: usize = 256;
const MAX_OPTIONS: usize = 1_000;
const MAX_FIELD_NAME_BYTES: usize = 256;
const MAX_TEXT_CHARACTERS: usize = 4_000;
const MAX_SAFE_BINARY64_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Serialize)]
pub struct FormView {
    pub card: ElicitationCard,
    pub fields: Vec<FormFieldView>,
}

#[derive(Clone, Serialize)]
pub struct FormFieldView {
    pub name: String,
    pub kind: &'static str,
    pub required: bool,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub options: Vec<String>,
    pub choices: Vec<FormChoiceView>,
    pub default: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_of: Option<PartOfQuestion>,
}

#[derive(Clone, Serialize)]
pub struct FormChoiceView {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub(crate) struct ValidatedForm {
    pub message: String,
    pub schema: Value,
    fields: Vec<FormField>,
}

pub(super) struct FormField {
    pub(super) name: String,
    pub(super) kind: FieldKind,
    pub(super) required: bool,
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) choices: Vec<Choice>,
    pub(super) default: Option<Value>,
    pub(super) string_minimum: Option<usize>,
    pub(super) string_maximum: Option<usize>,
    pub(super) number_minimum: Option<f64>,
    pub(super) number_maximum: Option<f64>,
    pub(super) items_minimum: Option<usize>,
    pub(super) items_maximum: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldKind {
    String,
    Integer,
    Number,
    Boolean,
    Array,
}

pub(super) struct Choice {
    value: String,
    title: String,
    description: Option<String>,
}

mod schema;
pub(crate) use schema::readable_line;
mod summary;
mod validate;
pub use validate::answer_too_long;
