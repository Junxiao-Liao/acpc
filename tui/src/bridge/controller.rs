pub(crate) fn bridge_tier(tier: Option<String>) -> Option<acpc_protocol::orchestration::Tier> {
    let parsed = tier
        .as_deref()
        .and_then(acpc_protocol::orchestration::Tier::parse)?;
    (parsed != acpc_protocol::orchestration::Tier::Lead).then_some(parsed)
}
