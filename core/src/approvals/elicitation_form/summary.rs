use super::schema::sanitize_bounded;
use super::{
    ElicitationCard, FormChoiceView, FormFieldView, FormView, Map, ValidatedForm, Value,
    is_companion_field, matching_companion, non_empty_string,
};

impl ValidatedForm {
    pub(crate) fn view(&self, card: ElicitationCard) -> FormView {
        FormView {
            card,
            fields: self
                .fields
                .iter()
                .map(|field| FormFieldView {
                    name: field.name.clone(),
                    kind: field.kind.name(),
                    required: field.required,
                    title: field.title.clone(),
                    description: field.description.clone(),
                    options: field
                        .choices
                        .iter()
                        .map(|choice| {
                            if choice.title.as_str() == choice.value.as_str() {
                                choice.title.clone()
                            } else {
                                format!(
                                    "{} ({})",
                                    choice.title,
                                    sanitize_bounded(&choice.value, 160)
                                )
                            }
                        })
                        .collect(),
                    choices: field
                        .choices
                        .iter()
                        .map(|choice| FormChoiceView {
                            value: choice.value.clone(),
                            label: choice.title.clone(),
                            description: choice.description.clone(),
                        })
                        .collect(),
                    default: field.default.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn answer_summaries(
        &self,
        content: &Map<String, Value>,
        notes: Option<&[acpc_protocol::elicitation::FormNote]>,
    ) -> Vec<acpc_protocol::elicitation::QuestionAnswerSummary> {
        let mut summaries = Vec::new();
        for field in &self.fields {
            if is_companion_field(&self.fields, &field.name) {
                continue;
            }
            let other_text = matching_companion(&self.fields, &field.name, true)
                .and_then(|companion| non_empty_string(content, &companion.name));
            let note = matching_companion(&self.fields, &field.name, false)
                .and_then(|companion| non_empty_string(content, &companion.name))
                .or_else(|| {
                    notes.and_then(|notes| {
                        notes
                            .iter()
                            .find(|entry| entry.key == field.name)
                            .map(|entry| entry.note.clone())
                    })
                });
            let base_answer = content.get(&field.name).map(|value| match value {
                Value::String(text) => text.clone(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                other => serde_json::to_string(other).unwrap_or_default(),
            });
            let answer = match (base_answer, other_text) {
                (Some(base), Some(other)) if base.trim().is_empty() => Some(other),
                (Some(base), Some(other)) => Some(format!("{base}, {other}")),
                (Some(base), None) => Some(base),
                (None, Some(other)) => Some(other),
                (None, None) => None,
            };
            let Some(answer) = answer else {
                continue;
            };
            summaries.push(acpc_protocol::elicitation::QuestionAnswerSummary {
                question: field.title.clone().unwrap_or_else(|| field.name.clone()),
                answer,
                note,
            });
        }
        summaries
    }
}
