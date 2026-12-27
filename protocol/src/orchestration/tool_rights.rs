use std::collections::BTreeSet;

const TOOL_KINDS: [&str; 8] = [
    "read", "search", "fetch", "edit", "delete", "move", "execute", "other",
];
const EVERY_TOOL: &str = "all";
const EVERY_MCP_TOOL: &str = "mcp";
const MCP_PREFIX: &str = "mcp__";
const TOOL_NAMES_LIMIT: usize = 64;
const TOOL_NAME_LIMIT_BYTES: usize = 256;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolRights {
    pub allowed: Option<BTreeSet<String>>,
    pub denied: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUse {
    pub kind: String,
    pub mcp_tool: Option<String>,
    pub kind_counts_too: bool,
}

impl ToolUse {
    pub fn name(&self) -> &str {
        self.mcp_tool.as_deref().unwrap_or(&self.kind)
    }

    fn only_changes_the_agent_itself(&self) -> bool {
        self.mcp_tool.is_none() && matches!(self.kind.as_str(), "think" | "switch_mode")
    }
}

impl ToolRights {
    pub fn parse(allowed: Option<&[String]>, denied: Option<&[String]>) -> Result<Self, String> {
        let allowed = allowed
            .map(|names| parse_names("allowed_tools", names))
            .transpose()?;
        if allowed
            .as_ref()
            .is_some_and(|names| names.contains(EVERY_TOOL))
        {
            return Err("leave allowed_tools out to allow all tools".to_owned());
        }
        let denied = denied
            .map(|names| parse_names("denied_tools", names))
            .transpose()?
            .unwrap_or_default();
        Ok(Self { allowed, denied })
    }

    pub fn allow_everything(&self) -> bool {
        self.allowed.is_none() && self.denied.is_empty()
    }

    pub fn permit(&self, tool: &ToolUse) -> bool {
        tool.only_changes_the_agent_itself()
            || (!self.denied.iter().any(|rule| could_be(rule, tool))
                && self.allowed.as_ref().is_none_or(|rules| allow(rules, tool)))
    }

    #[must_use]
    pub fn narrowed_by(&self, other: &Self) -> Self {
        let mut denied: BTreeSet<String> = self.denied.union(&other.denied).cloned().collect();
        let allowed = match (&self.allowed, &other.allowed) {
            (Some(first), Some(second)) => {
                let both = allowed_by_both(first, second);
                if both.is_empty() {
                    denied.insert(EVERY_TOOL.to_owned());
                }
                Some(both).filter(|names| !names.is_empty())
            }
            (first, second) => first.clone().or_else(|| second.clone()),
        };
        Self { allowed, denied }
    }
}

pub fn mcp_tool_name(server: &str, tool: Option<&str>) -> String {
    let server = server.trim().to_ascii_lowercase().replace('_', "-");
    match tool {
        Some(tool) => format!("{MCP_PREFIX}{server}__{tool}"),
        None => format!("{MCP_PREFIX}{server}"),
    }
}

fn allow(rules: &BTreeSet<String>, tool: &ToolUse) -> bool {
    let is_named = |name: &str| rules.iter().any(|rule| covers(rule, name));
    is_named(tool.name()) && (!tool.kind_counts_too || is_named(&tool.kind))
}

fn allowed_by_both(first: &BTreeSet<String>, second: &BTreeSet<String>) -> BTreeSet<String> {
    let inside = |names: &BTreeSet<String>, rules: &BTreeSet<String>| {
        names
            .iter()
            .filter(|name| rules.iter().any(|rule| covers(rule, name)))
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    inside(first, second)
        .union(&inside(second, first))
        .cloned()
        .collect()
}

fn could_be(rule: &str, tool: &ToolUse) -> bool {
    covers(rule, &tool.kind)
        || tool
            .mcp_tool
            .as_deref()
            .is_some_and(|name| covers(rule, name) || covers(name, rule))
}

fn covers(rule: &str, name: &str) -> bool {
    rule == EVERY_TOOL
        || rule == name
        || (rule == EVERY_MCP_TOOL && name.starts_with(MCP_PREFIX))
        || (rule.starts_with(MCP_PREFIX)
            && name
                .strip_prefix(rule)
                .is_some_and(|rest| rest.starts_with("__")))
}

fn parse_names(key: &str, names: &[String]) -> Result<BTreeSet<String>, String> {
    if names.is_empty() || names.len() > TOOL_NAMES_LIMIT {
        return Err(format!(
            "{key} must name between 1 and {TOOL_NAMES_LIMIT} tools; leave it out to allow all tools"
        ));
    }
    names.iter().map(|name| parse_name(key, name)).collect()
}

fn parse_name(key: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    let fits = name.len() <= TOOL_NAME_LIMIT_BYTES && !name.chars().any(char::is_control);
    if let Some(rest) = name.strip_prefix(MCP_PREFIX).filter(|_| fits) {
        match rest.split_once("__") {
            Some((server, tool)) if !server.is_empty() && !tool.is_empty() => {
                return Ok(mcp_tool_name(server, Some(tool)));
            }
            None if !rest.is_empty() => return Ok(mcp_tool_name(rest, None)),
            _ => {}
        }
    }
    let kind = name.to_ascii_lowercase();
    if [EVERY_TOOL, EVERY_MCP_TOOL].contains(&kind.as_str()) || TOOL_KINDS.contains(&kind.as_str())
    {
        return Ok(kind);
    }
    let shown: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(80)
        .collect();
    Err(format!(
        "{key} does not know the tool '{shown}'; use {}, {EVERY_MCP_TOOL}, {MCP_PREFIX}<server> or {MCP_PREFIX}<server>__<tool>",
        TOOL_KINDS.join(", ")
    ))
}
