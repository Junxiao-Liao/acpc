use std::time::Duration;

use reqwest::Client;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use super::definitions::KeyCheck;

const LONGEST_ANSWER: Duration = Duration::from_secs(10);
const REFUSALS: [u16; 3] = [400, 401, 403];

pub(super) async fn is_refused(check: &KeyCheck, key: &str) -> bool {
    let Some(headers) = headers(check, key) else {
        return true;
    };
    let Ok(client) = Client::builder().timeout(LONGEST_ANSWER).build() else {
        return false;
    };
    client
        .get(&check.address)
        .headers(headers)
        .send()
        .await
        .is_ok_and(|answer| REFUSALS.contains(&answer.status().as_u16()))
}

fn headers(check: &KeyCheck, key: &str) -> Option<HeaderMap> {
    let mut value = HeaderValue::from_str(&format!("{}{key}", check.before_key)).ok()?;
    value.set_sensitive(true);
    let fixed = check.headers.iter().filter_map(|(name, value)| {
        Some((
            HeaderName::try_from(name).ok()?,
            HeaderValue::from_str(value).ok()?,
        ))
    });
    Some(
        fixed
            .chain([(HeaderName::try_from(&check.header).ok()?, value)])
            .collect(),
    )
}
