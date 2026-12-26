use super::support::*;

pub fn conversation_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![
        echo_prompt_script(),
        PromptScript {
            expect_text: Some("code sample".into()),
            ack: None,
            steps: vec![
                text("here is code:\n```python\nprint('hello')\n```\ndone"),
                finish(),
            ],
        },
        echo_prompt_script(),
    ];
    scenario.repeat_last_prompt = true;
    scenario
}

pub async fn session_lineage(data_dir: &Path) -> anyhow::Result<Vec<SessionLineageRow>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT logical_session_id, parent_session_id, fork_seq FROM sessions ORDER BY created_at_ms",
            (),
        )
        .await?;
    let mut lineage = Vec::new();
    while let Some(row) = rows.next().await? {
        lineage.push(SessionLineageRow {
            logical_session_id: row.get::<String>(0)?,
            parent_session_id: row.get::<Option<String>>(1)?,
            fork_seq: row.get::<Option<i64>>(2)?,
        });
    }
    Ok(lineage)
}

fn assert_export_is_complete(workspace: &Path) -> anyhow::Result<()> {
    let mut exports = std::fs::read_dir(workspace)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("acpc-session-") && name.ends_with(".md"))
        })
        .collect::<Vec<_>>();
    exports.sort();
    anyhow::ensure!(
        !exports.is_empty(),
        "/export wrote no file in {}",
        workspace.display()
    );
    let content = std::fs::read_to_string(&exports[0])?;
    anyhow::ensure!(
        content.contains("turn one") && content.contains("echo(model-alpha): turn three"),
        "export content incomplete:\n{}",
        content.chars().take(400).collect::<String>()
    );
    anyhow::ensure!(
        content.contains("print('hello')"),
        "export missing tool/code content:\n{}",
        content.chars().take(400).collect::<String>()
    );

    Ok(())
}

fn assert_forks_descend_from_root(lineage: &[SessionLineageRow]) -> anyhow::Result<()> {
    let forks: Vec<&SessionLineageRow> = lineage
        .iter()
        .filter(|row| row.parent_session_id.is_some())
        .collect();
    anyhow::ensure!(
        forks.len() >= 2,
        "expected at least two forked sessions, got {lineage:?}"
    );
    let roots: Vec<&str> = lineage
        .iter()
        .filter(|row| row.parent_session_id.is_none())
        .map(|row| row.logical_session_id.as_str())
        .collect();
    let rewind_fork = forks[0];
    let head_fork = forks[1];
    let rewind_parent = rewind_fork.parent_session_id.as_deref().unwrap_or_default();
    anyhow::ensure!(
        roots.contains(&rewind_parent),
        "rewind fork parent is not the root session: {lineage:?}"
    );
    anyhow::ensure!(
        head_fork.parent_session_id.as_deref() == Some(rewind_fork.logical_session_id.as_str()),
        "head fork should descend from the rewound session: {lineage:?}"
    );
    anyhow::ensure!(
        rewind_fork.fork_seq.is_some() && head_fork.fork_seq.is_some(),
        "fork rows missing fork_seq linkage: {lineage:?}"
    );
    Ok(())
}

#[tokio::test]
async fn conversation_commands() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = conversation_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "turn one").await?;
    wait_screen(&pty, "echo(model-alpha): turn one", 8).await?;
    type_line(&pty, "code sample").await?;
    wait_screen(&pty, "here is code", 8).await?;
    type_line(&pty, "turn three").await?;
    wait_screen(&pty, "echo(model-alpha): turn three", 8).await?;

    type_line(&pty, "/copy").await?;
    wait_screen(&pty, "Copied answer · ", 5).await?;
    type_line(&pty, "/copy code").await?;
    wait_screen(&pty, "Copied code · ", 5).await?;
    type_line(&pty, "/copy all").await?;
    wait_screen(&pty, "Copied conversation · ", 5).await?;

    type_line(&pty, "/export").await?;
    wait_screen(&pty, "Exported to ", 5).await?;

    type_line(&pty, "/tree").await?;
    wait_screen(&pty, "Conversation tree", 5).await?;
    for turn in ["1  turn one", "2  code sample", "3  turn three"] {
        assert_screen(&pty, turn);
    }
    std::fs::write(world.workspace.join("rewind-marker.txt"), "untouched")?;
    pty.write(b"\x1b[H")?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Continue from turn 1", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter continue from here", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Continue from turn 1", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, ", a copy of the previous one", 6).await?;
    settle(800).await;
    anyhow::ensure!(
        std::fs::read_to_string(world.workspace.join("rewind-marker.txt"))? == "untouched",
        "rewind modified workspace files"
    );
    assert_screen(&pty, "turn one");
    assert_screen_absent(&pty, "turn three");

    type_line(&pty, "branch alpha").await?;
    wait_screen(&pty, "echo(model-alpha): branch alpha", 8).await?;
    settle(300).await;

    type_line(&pty, "/tree").await?;
    wait_screen(&pty, "1 branch", 5).await?;
    assert_screen(&pty, "branch alpha");
    close_overlay_with_esc(&pty, "Conversation tree").await?;

    type_line(&pty, "/fork").await?;
    wait_screen(&pty, ", a copy of the previous one", 6).await?;
    settle(800).await;
    assert_screen(&pty, "turn one");
    assert_screen(&pty, "echo(model-alpha): branch alpha");

    type_line(&pty, "/resume").await?;
    wait_screen(&pty, "Fork at turn 2 · turn one", 5).await?;
    assert_screen(&pty, "Fork at turn 1 · turn one");
    close_overlay_with_esc(&pty, "Sessions").await?;
    exit_success(pty, "conversation commands TUI").await?;

    assert_export_is_complete(&world.workspace)?;
    let lineage = session_lineage(&world.data_dir).await?;
    assert_forks_descend_from_root(&lineage)?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_fork_hands_the_conversation_to_a_harness_without_a_system_prompt() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let records = world.path("prompts.jsonl");
    let mut scenario = generic_echo_scenario(&world);
    scenario.capabilities.system_prompt = false;
    scenario.record_prompts = true;
    scenario.records_file = Some(records.display().to_string());
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "turn one").await?;
    wait_screen(&pty, "echo(model-alpha): turn one", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    type_line(&pty, "/fork").await?;
    wait_screen(&pty, ", a copy of the previous one", 8).await?;
    type_line(&pty, "turn two").await?;
    wait_screen(&pty, "turn two", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    exit_success(pty, "fork without a system prompt TUI").await?;

    let prompts: Vec<String> = acpc_e2e::orchestration_support::read_jsonl(&records)
        .iter()
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .collect();
    let [first, handed_over, second] = prompts.as_slice() else {
        anyhow::bail!("unexpected prompts: {prompts:?}");
    };
    assert_eq!((first.as_str(), second.as_str()), ("turn one", "turn two"));
    anyhow::ensure!(
        handed_over.contains("echo(model-alpha): turn one"),
        "the fork does not know the conversation: {handed_over}"
    );
    world.assert_clean_fixture();
    Ok(())
}
