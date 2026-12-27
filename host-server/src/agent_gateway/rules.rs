use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;

use acpc_core::approvals::public_addresses::is_public_address;
use reqwest::Url;

use super::sign_in::SignIn;

pub(crate) struct HiddenSecret {
    pub placeholder: String,
    pub value: String,
    pub origins: BTreeSet<String>,
}

#[derive(Default)]
pub(crate) struct Rules {
    pub secrets: Vec<HiddenSecret>,
    pub may_send_to: BTreeSet<String>,
    pub trusted_origins: BTreeSet<String>,
    pub sign_ins: Vec<Arc<SignIn>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    NotPublic,
    OnlyReading,
    SecretForAnotherAddress,
}

pub(super) struct Question<'a> {
    pub url: &'a Url,
    pub only_reads: bool,
}

impl Rules {
    pub(super) fn trusts(&self, url: &Url) -> bool {
        self.trusted_origins.contains(&origin_of(url))
    }

    pub(super) fn check(&self, question: &Question<'_>) -> Result<(), Refusal> {
        let origin = origin_of(question.url);
        if !self.trusted_origins.contains(&origin) && names_private_address(question.url) {
            return Err(Refusal::NotPublic);
        }
        if question.only_reads
            || self.may_send_to.contains(&origin)
            || self.token_service(question.url).is_some()
        {
            Ok(())
        } else {
            Err(Refusal::OnlyReading)
        }
    }

    pub(super) fn token_service(&self, url: &Url) -> Option<&SignIn> {
        self.sign_ins
            .iter()
            .find(|sign_in| sign_in.gives_tokens_at(url))
            .map(AsRef::as_ref)
    }

    pub(super) fn reveal(&self, url: &Url, text: &str) -> Result<Option<String>, Refusal> {
        for sign_in in &self.sign_ins {
            if let Some(revealed) = sign_in.reveal(url, text)? {
                return Ok(Some(revealed));
            }
        }
        let mentioned: Vec<_> = self
            .secrets
            .iter()
            .filter(|secret| text.contains(&secret.placeholder))
            .collect();
        if mentioned.is_empty() {
            return Ok(None);
        }
        let origin = origin_of(url);
        if mentioned
            .iter()
            .any(|secret| !secret.origins.contains(&origin))
        {
            return Err(Refusal::SecretForAnotherAddress);
        }
        Ok(Some(
            mentioned.iter().fold(text.to_owned(), |text, secret| {
                text.replace(&secret.placeholder, &secret.value)
            }),
        ))
    }
}

pub(super) fn origin_of(url: &Url) -> String {
    url.origin().ascii_serialization()
}

fn names_private_address(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>()
        .is_ok_and(|address| !is_public_address(address))
}
