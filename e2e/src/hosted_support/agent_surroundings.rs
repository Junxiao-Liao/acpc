use serde_json::{Value, json};

use super::agent_sign_in;

pub fn models_of_own_providers() -> Vec<Value> {
    let providers = std::env::var("FIXTURE_PROVIDERS").unwrap_or_default();
    serde_json::from_str::<Vec<Value>>(&providers)
        .unwrap_or_default()
        .iter()
        .filter_map(|provider| provider.get("id").and_then(Value::as_str))
        .map(|id| json!({"modelId":format!("{id}/one"),"name":format!("{id} one")}))
        .collect()
}

pub fn shown_environment() -> String {
    std::env::vars()
        .map(|(name, value)| format!("{name}={value}\n"))
        .collect()
}

pub fn web_request(request: &str) -> String {
    let answer = async {
        let mut words = request.split_whitespace();
        let method = words.next().unwrap_or("GET").parse()?;
        let key = std::env::var("FIXTURE_KEY").unwrap_or_default();
        let mut outgoing =
            agent_sign_in::client()?.request(method, words.next().unwrap_or_default());
        for word in words {
            outgoing = match word {
                "with-key" => outgoing.bearer_auth(&key),
                "with-sign-in" => outgoing.bearer_auth(agent_sign_in::saved_token("access_token")),
                other => match other.strip_prefix("with-key-of:") {
                    Some(variable) => {
                        outgoing.bearer_auth(std::env::var(variable).unwrap_or_default())
                    }
                    None => outgoing.body(other.to_owned()),
                },
            };
        }
        let answer = outgoing.send().await?;
        anyhow::Ok(format!(
            "{} {}",
            answer.status().as_u16(),
            answer.text().await?
        ))
    };
    finished(answer)
}

pub fn finished(answer: impl Future<Output = anyhow::Result<String>>) -> String {
    wait_for(answer).unwrap_or_else(|error| format!("failed: {error:#}"))
}

pub fn wait_for<T>(work: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}
