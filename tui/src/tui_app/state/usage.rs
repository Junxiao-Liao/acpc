use rust_i18n::t;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::strings::app;

const NEARLY_FULL_PERCENT: u64 = 80;
const SMALLEST_COST_WITH_CENTS_ONLY: f64 = 0.1;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    used: Option<u64>,
    size: Option<u64>,
    cost: Option<Cost>,
}

#[derive(Clone, Debug, PartialEq)]
struct Cost {
    amount: f64,
    currency: String,
    partial: bool,
}

impl Usage {
    pub(crate) fn read(update: &Value) -> Self {
        let number = |name: &str| update.get(name).and_then(Value::as_u64);
        Self {
            used: number("used"),
            size: number("size").filter(|size| *size > 0),
            cost: read_cost(update),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.used.is_none() && self.cost.is_none()
    }

    pub(crate) fn context_label(&self) -> Option<String> {
        match self.context_percent() {
            Some(percent) => Some(t!(app::USAGE_CTX_PERCENT, percent = percent).into_owned()),
            None => self.used_label(),
        }
    }

    pub(crate) fn exact_context_label(&self) -> Option<String> {
        match (self.used, self.size) {
            (Some(used), Some(size)) => {
                Some(t!(app::USAGE_CTX_RATIO, used = used, size = size).into_owned())
            }
            _ => self.used_label(),
        }
    }

    pub(crate) fn cost_label(&self) -> Option<String> {
        self.cost.as_ref().map(Cost::label)
    }

    pub(crate) fn used(&self) -> Option<u64> {
        self.used
    }

    pub(crate) fn total_costs<'a>(usages: impl Iterator<Item = &'a Self>) -> Vec<String> {
        let mut costs = BTreeMap::<&str, Cost>::new();
        let mut any_unknown = false;
        for usage in usages {
            let Some(cost) = &usage.cost else {
                any_unknown |= !usage.is_empty();
                continue;
            };
            let total = costs.entry(&cost.currency).or_insert_with(|| Cost {
                amount: 0.0,
                ..cost.clone()
            });
            total.amount += cost.amount;
            total.partial |= cost.partial;
        }
        costs
            .into_values()
            .map(|cost| Cost {
                partial: cost.partial || any_unknown,
                ..cost
            })
            .map(|cost| cost.label())
            .collect()
    }

    fn used_label(&self) -> Option<String> {
        self.used
            .map(|used| t!(app::USAGE_CTX, used = used).into_owned())
    }

    pub(crate) fn context_is_nearly_full(&self) -> bool {
        self.context_percent()
            .is_some_and(|percent| percent >= NEARLY_FULL_PERCENT)
    }

    fn context_percent(&self) -> Option<u64> {
        let (used, size) = self.used.zip(self.size)?;
        let percent = used.saturating_mul(100).div_ceil(size);
        Some(if used < size {
            percent.min(99)
        } else {
            percent
        })
    }
}

impl Cost {
    fn label(&self) -> String {
        let partial = if self.partial { "~" } else { "" };
        let currency = &self.currency;
        if self.amount >= SMALLEST_COST_WITH_CENTS_ONLY {
            format!("{partial}{:.2} {currency}", self.amount)
        } else {
            format!("{partial}{:.4} {currency}", self.amount)
        }
    }
}

fn read_cost(update: &Value) -> Option<Cost> {
    let cost = update.get("cost")?;
    Some(Cost {
        amount: cost
            .get("amount")
            .and_then(Value::as_f64)
            .filter(|amount| *amount > 0.0)?,
        currency: cost
            .get("currency")
            .and_then(Value::as_str)
            .filter(|currency| !currency.is_empty())
            .unwrap_or("USD")
            .to_owned(),
        partial: update
            .get("partial_cost")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}
