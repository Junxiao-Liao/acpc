use std::collections::BTreeMap;

use serde_json::json;

use crate::orchestration::projection::{OrchestrationUpdate, scoped};
use crate::orchestration::usage_update::{ContextUsage, Cost, CostPatch, UsagePatch};

const MAX_USAGE_SESSIONS: usize = 256;

pub(crate) struct UsageRollup {
    sessions: BTreeMap<String, Usage>,
}

#[derive(Default)]
struct Usage {
    parent: Option<String>,
    children: Vec<String>,
    context: Option<ContextUsage>,
    native_cost: Option<Cost>,
    inherited_costs: BTreeMap<String, f64>,
    inherited_missing_cost: bool,
    last_projected: Option<(ContextUsage, Option<Cost>, bool)>,
    worker_name: Option<String>,
    tier: Option<String>,
    spawn_seq: u64,
}

impl UsageRollup {
    pub(crate) fn new(root_id: String) -> Self {
        Self {
            sessions: BTreeMap::from([(root_id, Usage::default())]),
        }
    }

    pub(crate) fn has_root(&self, root_id: &str) -> bool {
        self.sessions.contains_key(root_id)
            && self
                .sessions
                .get(root_id)
                .is_some_and(|session| session.parent.is_none())
    }

    pub(crate) fn register_child(
        &mut self,
        parent_id: &str,
        child_id: &str,
        worker_name: Option<String>,
        tier: Option<String>,
        spawn_seq: u64,
    ) -> Vec<OrchestrationUpdate> {
        if self.sessions.contains_key(child_id) {
            return Vec::new();
        }
        if self.sessions.len() >= MAX_USAGE_SESSIONS {
            if let Some(parent) = self.sessions.get_mut(parent_id) {
                parent.inherited_missing_cost = true;
            }
            return self.project_ancestors(parent_id);
        }
        let Some(parent) = self.sessions.get_mut(parent_id) else {
            return Vec::new();
        };
        parent.children.push(child_id.to_owned());
        self.sessions.insert(
            child_id.to_owned(),
            Usage {
                parent: Some(parent_id.to_owned()),
                worker_name,
                tier,
                spawn_seq,
                ..Usage::default()
            },
        );
        self.project_ancestors(parent_id)
    }

    pub(crate) fn apply(
        &mut self,
        session_id: &str,
        patch: UsagePatch,
    ) -> Vec<OrchestrationUpdate> {
        let Some(session) = self.sessions.get_mut(session_id) else {
            return Vec::new();
        };
        session.context = Some(patch.context);
        if let CostPatch::Set(cost) = patch.cost {
            session.native_cost = cost;
        }
        self.project_ancestors(session_id)
    }

    pub(crate) fn close_child(&mut self, child_id: &str) -> Vec<OrchestrationUpdate> {
        let Some(parent_id) = self
            .sessions
            .get(child_id)
            .and_then(|session| session.parent.clone())
        else {
            return Vec::new();
        };
        let mut totals = BTreeMap::new();
        let mut missing = false;
        self.accumulate_costs(child_id, &mut totals, &mut missing);
        let descendants = self.descendants(child_id);
        if let Some(parent) = self.sessions.get_mut(&parent_id) {
            parent.children.retain(|child| child != child_id);
            for (currency, amount) in totals {
                *parent.inherited_costs.entry(currency).or_insert(0.0) += amount;
            }
            parent.inherited_missing_cost |= missing;
        }
        self.sessions.remove(child_id);
        for descendant in descendants {
            self.sessions.remove(&descendant);
        }
        self.project_ancestors(&parent_id)
    }

    fn descendants(&self, session_id: &str) -> Vec<String> {
        let mut descendants = Vec::new();
        let mut pending = self
            .sessions
            .get(session_id)
            .map_or_default(|session| session.children.clone());
        while let Some(child) = pending.pop() {
            if let Some(session) = self.sessions.get(&child) {
                pending.extend(session.children.iter().cloned());
            }
            descendants.push(child);
        }
        descendants
    }

    fn usage_enrichment(&self, session_id: &str) -> (String, String, Option<String>, u64) {
        let Some(session) = self.sessions.get(session_id) else {
            return (session_id.to_owned(), "lead".to_owned(), None, 0);
        };
        (
            session
                .parent
                .clone()
                .unwrap_or_else(|| session_id.to_owned()),
            session.tier.clone().unwrap_or_else(|| "lead".to_owned()),
            session.worker_name.clone(),
            session.spawn_seq,
        )
    }

    fn project_ancestors(&mut self, session_id: &str) -> Vec<OrchestrationUpdate> {
        let mut projected = Vec::new();
        let mut id = Some(session_id.to_owned());
        while let Some(current) = id.take() {
            let snapshot = self
                .sessions
                .get(&current)
                .and_then(|session| session.context)
                .map(|context| {
                    let (cost, partial_cost) = self.tree_cost(&current);
                    (context, cost, partial_cost)
                });
            let enrichment = self.usage_enrichment(&current);
            let Some(session) = self.sessions.get_mut(&current) else {
                break;
            };
            id.clone_from(&session.parent);
            if let Some((context, cost, partial_cost)) = snapshot
                && session.last_projected.as_ref() != Some(&(context, cost.clone(), partial_cost))
            {
                let (parent, tier, worker_name, spawn_seq) = enrichment;
                let mut update = serde_json::Map::new();
                update.insert("sessionUpdate".to_owned(), json!("usage_update"));
                update.insert("used".to_owned(), json!(context.used));
                update.insert("size".to_owned(), json!(context.size));
                update.insert("cost".to_owned(), json!(cost));
                update.insert("partial_cost".to_owned(), json!(partial_cost));
                update.insert("parent_session_id".to_owned(), json!(parent));
                update.insert("tier".to_owned(), json!(tier));
                if let Some(worker_name) = worker_name {
                    update.insert("worker_name".to_owned(), json!(worker_name));
                }
                if spawn_seq != 0 {
                    update.insert("spawn_seq".to_owned(), json!(spawn_seq));
                }
                projected.push(scoped(&current, serde_json::Value::Object(update)));
                session.last_projected = Some((context, cost, partial_cost));
            }
        }
        projected
    }

    fn tree_cost(&self, session_id: &str) -> (Option<Cost>, bool) {
        let mut totals = BTreeMap::<String, f64>::new();
        let mut missing = false;
        self.accumulate_costs(session_id, &mut totals, &mut missing);
        if totals.is_empty() {
            return (None, missing);
        }
        let native_currency = self
            .sessions
            .get(session_id)
            .and_then(|session| session.native_cost.as_ref())
            .map(|cost| cost.currency.clone());
        let Some(currency) = native_currency
            .filter(|currency| totals.contains_key(currency))
            .or_else(|| totals.keys().next().cloned())
        else {
            return (None, true);
        };
        let mut amount = totals.get(&currency).copied().unwrap_or(0.0);
        let mixed_currency = totals
            .iter()
            .any(|(candidate, value)| candidate != &currency && *value != 0.0);
        if !amount.is_finite() {
            return (None, true);
        }
        amount = amount.max(0.0);
        (Some(Cost { amount, currency }), missing || mixed_currency)
    }

    fn accumulate_costs(
        &self,
        session_id: &str,
        totals: &mut BTreeMap<String, f64>,
        missing: &mut bool,
    ) {
        let Some(session) = self.sessions.get(session_id) else {
            *missing = true;
            return;
        };
        for (currency, amount) in &session.inherited_costs {
            *totals.entry(currency.clone()).or_insert(0.0) += amount;
        }
        *missing |= session.inherited_missing_cost;
        if let Some(cost) = &session.native_cost {
            *totals.entry(cost.currency.clone()).or_insert(0.0) += cost.amount;
        } else {
            *missing = true;
        }
        for child in &session.children {
            self.accumulate_costs(child, totals, missing);
        }
    }
}
