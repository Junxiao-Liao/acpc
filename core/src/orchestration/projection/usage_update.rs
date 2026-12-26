use acpc_protocol::negotiation::Version;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

impl ContextUsage {
    pub(crate) fn needs_compaction(self) -> bool {
        self.fills_percent(85)
    }

    pub(crate) fn has_room_again(self) -> bool {
        !self.fills_percent(75)
    }

    pub(crate) fn nearly_full(self) -> bool {
        self.fills_percent(95)
    }

    fn fills_percent(self, percent: u64) -> bool {
        self.size > 0 && self.used.saturating_mul(100) >= self.size.saturating_mul(percent)
    }
}

#[derive(Clone, PartialEq, serde::Serialize)]
pub(crate) struct Cost {
    pub amount: f64,
    pub currency: String,
}

pub(crate) struct UsagePatch {
    pub context: ContextUsage,
    pub cost: CostPatch,
}

pub(crate) enum CostPatch {
    Unchanged,
    Set(Option<Cost>),
}

impl UsagePatch {
    pub(crate) fn parse(update: &Value, version: Version) -> Option<Self> {
        if update.get("sessionUpdate")?.as_str()? != "usage_update" {
            return None;
        }
        let context = ContextUsage {
            used: update.get("used")?.as_u64()?,
            size: update.get("size")?.as_u64()?,
        };
        let cost = match update.get("cost") {
            None if version == Version::V2 => CostPatch::Unchanged,
            None | Some(Value::Null) => CostPatch::Set(None),
            Some(cost) => {
                let amount = cost.get("amount").and_then(Value::as_f64);
                let currency = cost.get("currency").and_then(Value::as_str);
                match (amount, currency) {
                    (Some(amount), Some(currency))
                        if amount.is_finite()
                            && amount >= 0.0
                            && !currency.is_empty()
                            && currency.len() <= 64
                            && !currency.chars().any(char::is_control) =>
                    {
                        CostPatch::Set(Some(Cost {
                            amount,
                            currency: currency.to_owned(),
                        }))
                    }
                    _ => CostPatch::Unchanged,
                }
            }
        };
        Some(Self { context, cost })
    }
}
