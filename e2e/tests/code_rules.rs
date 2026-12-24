#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a panic is how a rule check reports an unreadable repository"
)]

mod static_rules;

#[test]
fn repository_static_rules_hold() {
    let root = static_rules::workspace_root();
    let violations = static_rules::repository_static_rule_violations(&root);
    assert!(
        violations.is_empty(),
        "code rule violations:\n{}",
        violations.join("\n")
    );
}
