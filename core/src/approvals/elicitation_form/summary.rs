use super::schema::readable_line;
use super::{
    ElicitationCard, FormChoiceView, FormFieldView, FormView, Map, QuestionPart, ValidatedForm,
    Value, part_of_question,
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
                                format!("{} ({})", choice.title, readable_line(&choice.value))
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
                    part_of: part_of_question(&self.fields, field),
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
            if part_of_question(&self.fields, field).is_some() {
                continue;
            }
            let other_text = self.part_text(field, QuestionPart::OwnAnswer, content);
            let note = self
                .part_text(field, QuestionPart::Note, content)
                .or_else(|| {
                    notes.and_then(|notes| {
                        notes
                            .iter()
                            .find(|entry| entry.key == field.name)
                            .map(|entry| entry.note.clone())
                    })
                });
            let value = content.get(&field.name);
            let Some(answer) = whole_answer(value, other_text.as_deref(), str::to_owned) else {
                continue;
            };
            let label = whole_answer(value, other_text.as_deref(), |value| {
                let choice = field.choices.iter().find(|choice| choice.value == value);
                choice.map_or(value, |choice| &choice.title).to_owned()
            });
            summaries.push(acpc_protocol::elicitation::QuestionAnswerSummary {
                question: field.title.clone().unwrap_or_else(|| field.name.clone()),
                answer_label: label.filter(|label| *label != answer),
                answer,
                note,
            });
        }
        summaries
    }
}

fn whole_answer(
    value: Option<&Value>,
    own_answer: Option<&str>,
    shown: impl Fn(&str) -> String,
) -> Option<String> {
    let chosen = value.map(|value| match value {
        Value::String(text) => shown(text),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(shown)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    });
    match (chosen, own_answer) {
        (Some(chosen), Some(own)) if chosen.trim().is_empty() => Some(own.to_owned()),
        (Some(chosen), Some(own)) => Some(format!("{chosen}, {own}")),
        (chosen, own) => chosen.or_else(|| own.map(str::to_owned)),
    }
}
