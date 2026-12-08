use acpc_protocol::negotiation::Version;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

#[derive(Clone, PartialEq, serde::Serialize)]
pub(super) struct Cost {
    pub amount: f64,
    pub currency: String,
}

pub(super) struct UsagePatch {
    pub context: ContextUsage,
    pub cost: CostPatch,
}

pub(super) enum CostPatch {
    Unchanged,
    Set(Option<Cost>),
}

impl UsagePatch {
    pub fn parse(update: &Value, version: Version) -> Option<Self> {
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
                let amount = cost.get("amount")?.as_f64()?;
                let currency = cost.get("currency")?.as_str()?;
                if !amount.is_finite()
                    || amount < 0.0
                    || currency.is_empty()
                    || currency.len() > 64
                    || currency.chars().any(char::is_control)
                {
                    return None;
                }
                CostPatch::Set(Some(Cost {
                    amount,
                    currency: currency.to_owned(),
                }))
            }
        };
        Some(Self { context, cost })
    }
}
