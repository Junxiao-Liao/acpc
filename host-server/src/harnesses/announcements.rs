use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::accepted_keys::AnnouncedProvider;
use super::added_services::own_providers::HowToAddProviders;
use super::added_services::web_services::AnnouncedWebService;

const PROVIDERS: &str = "acpc/providers";
const OWN_PROVIDERS: &str = "acpc/ownProviders";
const WEB_SERVICES: &str = "acpc/webServices";

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Announcements {
    pub(super) providers: Vec<AnnouncedProvider>,
    pub(super) own_providers: Option<HowToAddProviders>,
    pub(super) web_services: Vec<AnnouncedWebService>,
}

impl Announcements {
    pub(super) fn read<'a>(announced: impl Fn(&str) -> Option<&'a Value>) -> Self {
        Self {
            providers: announced(PROVIDERS).map_or_default(AnnouncedProvider::read_all),
            own_providers: announced(OWN_PROVIDERS)
                .and_then(|how| HowToAddProviders::deserialize(how).ok()),
            web_services: announced(WEB_SERVICES).map_or_default(AnnouncedWebService::read_all),
        }
    }
}
