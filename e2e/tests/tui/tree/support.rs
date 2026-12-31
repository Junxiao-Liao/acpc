use std::time::{Duration, Instant};

pub use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::{BranchPoint, NewBranch};
pub use acpc_e2e::acpc_world::{AcpcWorld, split_earlier_conversation};
use acpc_e2e::fake_acp_spec::{AttachScript, PromptScript, Scenario, finish, state, text};
use acpc_e2e::orchestration_support::read_jsonl;
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, END, ENTER, ESC, HOME, LEFT, RIGHT, TAB, UP, assert_screen, assert_screen_absent,
    click_text, exit_tui, settle, wait_screen, wait_screen_clear,
};
use acpc_protocol::events::Event;
use serde_json::{Value, json};
pub use uuid::Uuid;

pub const TREE: &str = "acpc › Tree";
pub const COMPOSER: &str = "Type a message";
pub const CONTINUES: &str = "Your next message continues from here · files unchanged";

pub fn event(value: Value) -> Event {
    serde_json::from_value(value).expect("a stored event")
}

pub fn said(update: &Value) -> Event {
    event(json!({"kind": "agent_update", "update": update}))
}

pub fn answer(id: &str, text: &str) -> Event {
    said(
        &json!({"sessionUpdate": "agent_message", "messageId": id, "content": {"type": "text", "text": text}}),
    )
}

pub fn turn(text: &str, steps: Vec<Event>) -> Vec<Event> {
    let turn_id = Uuid::new_v4();
    let asked = event(json!({"kind": "prompt_submitted", "text": text, "turn_id": turn_id}));
    let finished = event(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    [asked].into_iter().chain(steps).chain([finished]).collect()
}

fn first_turn() -> Vec<Event> {
    let decision_id = Uuid::new_v4();
    turn(
        "first question",
        vec![
            said(
                &json!({"sessionUpdate": "agent_thought", "messageId": "thought-1", "content": {"type": "text", "text": "weighing options"}}),
            ),
            answer("answer-1", "first answer"),
            said(
                &json!({"sessionUpdate": "tool_call", "toolCallId": "tool-1", "title": "Read parser.rs", "status": "in_progress"}),
            ),
            said(
                &json!({"sessionUpdate": "tool_call_update", "toolCallId": "tool-1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "needle inside the output"}}]}),
            ),
            event(
                json!({"kind": "permission_requested", "card": {"decision_id": decision_id, "title": "Run the tests", "can_approve": true, "can_deny": true, "can_always_this_session": false}}),
            ),
            event(
                json!({"kind": "permission_resolved", "decision_id": decision_id, "decision": "approve", "answered_by_user": true}),
            ),
            answer("answer-2", "second answer"),
        ],
    )
}

pub struct BranchingConversation {
    pub root: Uuid,
    pub branch: Uuid,
}

const AFTER_THE_TOOL_CALL: i64 = 7;

pub async fn branching_conversation(world: &AcpcWorld) -> anyhow::Result<BranchingConversation> {
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    let cwd = dunce::canonicalize(&world.workspace)?.display().to_string();
    let [root, branch] = [Uuid::new_v4(), Uuid::new_v4()];
    store.create(root, &cwd).await?;
    let bound = event(
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "old", "cwd": cwd}),
    );
    let unfinished = said(
        &json!({"sessionUpdate": "tool_call", "toolCallId": "tool-2", "title": "Edit lexer.rs", "status": "in_progress"}),
    );
    let events = [bound.clone()]
        .into_iter()
        .chain(first_turn())
        .chain(turn(
            "second question",
            vec![answer("answer-3", "third answer"), unfinished],
        ))
        .collect();
    store.append_batch(root, events).await?;
    let point = BranchPoint {
        session: root,
        up_to_seq: AFTER_THE_TOOL_CALL,
    };
    let other = [bound]
        .into_iter()
        .chain(turn(
            "other direction",
            vec![answer("answer-4", "branch answer")],
        ))
        .collect();
    settle(5).await;
    let new = NewBranch {
        id: branch,
        point,
        cwd: &cwd,
    };
    store.create_branch(new, other).await?;
    Ok(BranchingConversation { root, branch })
}

pub fn echo_harness(world: &AcpcWorld) {
    let mut scenario = Scenario::v2().named("main").session("tree-session");
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echoed"), finish()],
    }];
    scenario.attach = Some(AttachScript {
        steps: vec![state("idle"), finish()],
        ..AttachScript::default()
    });
    scenario.repeat_last_prompt = true;
    scenario.record_prompts = true;
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    world.seed_fake_harness("main", &scenario);
}

pub fn sent_texts(world: &AcpcWorld) -> Vec<String> {
    read_jsonl(&world.path("records.jsonl"))
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .collect()
}

pub async fn wait_for_sent_texts(world: &AcpcWorld, count: usize) -> anyhow::Result<Vec<String>> {
    for _ in 0..200 {
        let texts = sent_texts(world);
        if texts.len() >= count {
            return Ok(texts);
        }
        settle(50).await;
    }
    anyhow::bail!("expected {count} prompts: {:?}", sent_texts(world))
}

pub fn spawn_tui(world: &AcpcWorld, size: (u16, u16)) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--continue".into(),
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        world.root.path(),
        size.0,
        size.1,
    )
}

pub async fn type_line(pty: &PtySessionHandle, line: &str) -> anyhow::Result<()> {
    pty.write_str(line)?;
    pty.write(ENTER)?;
    Ok(())
}

pub async fn open_tree(pty: &PtySessionHandle, shown: &str) -> anyhow::Result<()> {
    type_line(pty, "/tree").await?;
    wait_screen(pty, TREE, 5).await?;
    wait_screen(pty, shown, 5).await?;
    wait_until_loaded(pty).await
}

pub async fn wait_until_loaded(pty: &PtySessionHandle) -> anyhow::Result<()> {
    for _ in 0..100 {
        let screen = pty.screen_text();
        let search = screen.lines().nth(2).unwrap_or_default();
        if search.contains("Search") && search.trim_end().ends_with("conversation") {
            return Ok(());
        }
        settle(50).await;
    }
    anyhow::bail!("the tree is still loading:\n{}", pty.screen_text())
}

fn selected_line(pty: &PtySessionHandle) -> Option<String> {
    pty.screen_text()
        .lines()
        .find(|line| line.starts_with("▸ "))
        .map(str::to_owned)
}

pub async fn select_row(pty: &PtySessionHandle, row: &str) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(20);
    pty.write(HOME)?;
    settle(80).await;
    while Instant::now() < deadline {
        let selected = selected_line(pty);
        if selected.as_ref().is_some_and(|line| line.contains(row)) {
            settle(80).await;
            if selected_line(pty) == selected {
                return Ok(());
            }
            continue;
        }
        pty.write(DOWN)?;
        let moved_by = Instant::now() + Duration::from_secs(2);
        while selected_line(pty) == selected && Instant::now() < moved_by {
            settle(20).await;
        }
        if selected_line(pty) == selected {
            pty.write(HOME)?;
            settle(300).await;
        }
    }
    anyhow::bail!("{row:?} was never selected:\n{}", pty.screen_text())
}

pub fn list_rows(pty: &PtySessionHandle) -> Vec<String> {
    pty.screen_text()
        .lines()
        .skip(3)
        .take_while(|line| !line.starts_with('─') && !line.trim().is_empty())
        .map(|line| line.trim_end().to_owned())
        .collect()
}

pub async fn leave(pty: PtySessionHandle) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    anyhow::ensure!(outcome.status.success(), "exited with {:?}", outcome.status);
    Ok(())
}
