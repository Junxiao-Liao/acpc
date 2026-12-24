use rust_i18n::t;

use crate::strings::app;

pub(crate) fn validate_export_path(relative: &str) -> anyhow::Result<()> {
    let path = std::path::Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        anyhow::bail!(t!(app::EXPORT_PATH_OUTSIDE_WORKSPACE).to_string());
    }
    Ok(())
}

pub(crate) async fn render_transcript_markdown(
    store: &acpc_core::LocalEventStore,
    logical_session_id: uuid::Uuid,
) -> anyhow::Result<String> {
    use acpc_protocol::events::Event;
    let mut out = t!(app::EXPORT_DOCUMENT_HEADER).into_owned();
    let mut after = 0i64;
    loop {
        let events = store.replay(logical_session_id, after).await?;
        if events.is_empty() {
            break;
        }
        for stored in events {
            after = stored.seq;
            match stored.event {
                Event::PromptSubmitted { text, .. } => {
                    out.push_str(&t!(app::EXPORT_USER_SECTION, text = text.trim()));
                }
                Event::AgentUpdate { update } => {
                    let kind = update
                        .get("sessionUpdate")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if matches!(kind, "agent_message_chunk" | "agent_message")
                        && let Some(text) = update
                            .get("content")
                            .and_then(|content| content.get("text"))
                            .and_then(|value| value.as_str())
                    {
                        out.push_str(text);
                        if kind == "agent_message" {
                            out.push_str("\n\n");
                        }
                    }
                }
                Event::ElicitationResolved {
                    outcome, answers, ..
                } => {
                    if let Some(answers) = answers {
                        out.push_str(&t!(app::EXPORT_QA_SECTION));
                        for answer in &answers {
                            out.push_str(&t!(
                                app::EXPORT_QA_LINE,
                                question = answer.question,
                                answer = answer.answer
                            ));
                            if let Some(note) = &answer.note {
                                out.push_str(&t!(app::EXPORT_QA_NOTE, note = note));
                            }
                            out.push('\n');
                        }
                        out.push('\n');
                    } else {
                        out.push_str(&t!(
                            app::EXPORT_FORM_OUTCOME_SECTION,
                            outcome = format!("{outcome:?}")
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

pub(crate) async fn export_plain_transcript(
    store: &acpc_core::LocalEventStore,
    logical_session_id: uuid::Uuid,
    relative: &str,
) -> anyhow::Result<String> {
    validate_export_path(relative)?;
    let out = render_transcript_markdown(store, logical_session_id).await?;
    crate::export_file::write_bounded_export(std::path::Path::new(relative), &out)?;
    Ok(relative.to_owned())
}
