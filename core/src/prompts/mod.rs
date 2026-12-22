pub(crate) const HANDOFF_PREFIX: &str = include_str!("../../prompts/handoff/handoff_prefix.md");
pub(crate) const SUMMARIZE_PREFIX: &str = include_str!("../../prompts/handoff/summarize_prefix.md");
pub(crate) const HANDOFF_NEXT_STEP: &str = include_str!("../../prompts/handoff/next_step.md");
pub(crate) const HANDOFF_REPLAY_HEADER: &str =
    include_str!("../../prompts/handoff/replay_header.md");

pub fn render(
    source: &'static str,
    template: &str,
    values: &[(&str, &str)],
) -> anyhow::Result<String> {
    for (key, _) in values {
        if key.trim().is_empty() {
            anyhow::bail!("prompt template {source} has an empty substitution key");
        }
    }
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        rendered.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            anyhow::bail!("prompt template {source} contains an unclosed placeholder");
        };
        let placeholder = &after[..end];
        let Some((_, value)) = values.iter().find(|(key, _)| *key == placeholder) else {
            anyhow::bail!("prompt template {source} contains an unknown or unrendered placeholder");
        };
        rendered.push_str(value);
        rest = &after[end + 2..];
    }
    rendered.push_str(rest);
    Ok(rendered)
}

pub fn render_static(source: &'static str, template: &str) -> anyhow::Result<String> {
    render(source, template, &[])
}
