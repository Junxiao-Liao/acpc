use std::collections::BTreeMap;

use serde_json::json;

use crate::orchestration::projection::{OrchestrationUpdate, scoped};
use crate::orchestration::usage_update::{ContextUsage, Cost, CostPatch, UsagePatch};

pub(super) struct UsageRollup {
    sessions: BTreeMap<String, Usage>,
}

#[derive(Default)]
struct Usage {
    parent: Option<String>,
    children: Vec<String>,
    context: Option<ContextUsage>,
    native_cost: Option<Cost>,
    last_projected: Option<(ContextUsage, Option<Cost>)>,
}

impl UsageRollup {
    pub fn new(root_id: String) -> Self {
        Self {
            sessions: BTreeMap::from([(root_id, Usage::default())]),
        }
    }

    pub fn register_child(&mut self, parent_id: &str, child_id: &str) -> Vec<OrchestrationUpdate> {
        if self.sessions.contains_key(child_id) {
            return Vec::new();
        }
        let Some(parent) = self.sessions.get_mut(parent_id) else {
            return Vec::new();
        };
        parent.children.push(child_id.to_owned());
        self.sessions.insert(
            child_id.to_owned(),
            Usage {
                parent: Some(parent_id.to_owned()),
                ..Usage::default()
            },
        );
        self.project_ancestors(parent_id)
    }

    pub fn apply(&mut self, session_id: &str, patch: UsagePatch) -> Vec<OrchestrationUpdate> {
        let Some(session) = self.sessions.get_mut(session_id) else {
            return Vec::new();
        };
        session.context = Some(patch.context);
        if let CostPatch::Set(cost) = patch.cost {
            session.native_cost = cost;
        }
        self.project_ancestors(session_id)
    }

    fn project_ancestors(&mut self, session_id: &str) -> Vec<OrchestrationUpdate> {
        let mut projected = Vec::new();
        let mut id = Some(session_id.to_owned());
        while let Some(current) = id {
            let snapshot = self.sessions[&current]
                .context
                .map(|context| (context, self.tree_cost(&current)));
            let session = self.sessions.get_mut(&current).expect("registered session");
            id = session.parent.clone();
            if let Some((context, cost)) = snapshot
                && session.last_projected.as_ref() != Some(&(context, cost.clone()))
            {
                projected.push(scoped(
                    &current,
                    json!({
                        "sessionUpdate": "usage_update",
                        "used": context.used,
                        "size": context.size,
                        "cost": cost,
                    }),
                ));
                session.last_projected = Some((context, cost));
            }
        }
        projected
    }

    fn tree_cost(&self, session_id: &str) -> Option<Cost> {
        let session = &self.sessions[session_id];
        let mut total = session.native_cost.clone()?;
        for child_id in &session.children {
            let child = self.tree_cost(child_id)?;
            if total.currency != child.currency {
                return None;
            }
            total.amount += child.amount;
            if !total.amount.is_finite() {
                return None;
            }
        }
        Some(total)
    }
}
