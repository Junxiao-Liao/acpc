use std::time::{Duration, Instant};

pub use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::{BranchPoint, NewBranch};
pub use acpc_e2e::acpc_world::{AcpcWorld, split_earlier_conversation};
use acpc_e2e::fake_acp_spec::{AttachScript, PromptScript, Scenario, finish, state, text};
use acpc_e2e::orchestration_support::read_jsonl;
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, END, ENTER, ESC, HOME, LEFT, RIGHT, TAB, UP, assert_screen, assert_screen_absent,
    click_text, exit_tui, press_and_wait_until, type_into_composer, wait_screen, wait_screen_clear,
    wait_until_screen,
};
use acpc_e2e::waiting::wait_until;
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
    let root_saved = Instant::now();
    wait_until("a later time for the branch", async || {
        anyhow::ensure!(root_saved.elapsed() >= Duration::from_millis(5));
        Ok(())
    })
    .await?;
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
    wait_until(&format!("{count} sent prompts"), async || {
        let texts = sent_texts(world);
        anyhow::ensure!(texts.len() >= count, "{texts:?}");
        Ok(texts)
    })
    .await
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
    wait_screen_clear(pty, &["Opening the session"], 15).await?;
    type_line(pty, "/tree").await?;
    wait_screen(pty, TREE, 5).await?;
    wait_screen(pty, shown, 5).await?;
    wait_until_loaded(pty).await
}

pub async fn wait_until_loaded(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_until_screen(pty, "the loaded tree", |screen| {
        let search = screen.lines().nth(2).unwrap_or_default();
        search.contains("Search") && search.trim_end().ends_with("conversation")
    })
    .await?;
    Ok(())
}

fn selected_line(screen: &str) -> Option<&str> {
    screen.lines().find(|line| line.starts_with("▸ "))
}

pub async fn select_row(pty: &PtySessionHandle, row: &str) -> anyhow::Result<()> {
    pty.write(HOME)?;
    let mut screen = wait_until_screen(pty, "the first row selected", |screen| {
        let first = screen.lines().nth(3);
        first.is_some() && selected_line(screen) == first
    })
    .await?;
    while !selected_line(&screen).is_some_and(|line| line.contains(row)) {
        let before = screen;
        screen = press_and_wait_until(pty, DOWN, &format!("a row below, towards {row:?}"), |now| {
            selected_line(now).is_some() && selected_line(now) != selected_line(&before)
        })
        .await?;
    }
    Ok(())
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
