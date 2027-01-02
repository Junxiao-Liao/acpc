use super::support::*;
use acpc_e2e::failure_details::ShownCommand;

pub fn downgrade_scenario() -> Scenario {
    let mut scenario = Scenario::v1()
        .named("approval-mock")
        .session("approval-session");
    scenario.validate_prompt_shape = false;
    scenario.controls.modes = [
        ("default", "Manual"),
        ("acceptEdits", "Allow Edits"),
        ("auto", "Auto"),
        ("bypassPermissions", "Bypass"),
    ]
    .into_iter()
    .map(|(value, name)| FakeOptionSpec {
        value: value.into(),
        name: name.into(),
        description: None,
        group: None,
    })
    .collect();
    scenario.controls.current_mode = "default".into();
    let permission = |id: &str, title: &str, command: &str, expect: &str| {
        Step::Permission(PermissionStep {
            id: id.into(),
            title: title.into(),
            command: Some(command.into()),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some(expect.into()),
            ..PermissionStep::default()
        })
    };
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("hello".into()),
            ack: None,
            steps: vec![
                permission(
                    "permission-1",
                    "Update alpha notes",
                    "update-notes write alpha",
                    "global",
                ),
                Step::Text {
                    text: "stage done".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
        PromptScript {
            expect_text: Some("again".into()),
            ack: None,
            steps: vec![
                permission(
                    "permission-2",
                    "Update beta notes",
                    "update-notes write beta",
                    "once",
                ),
                Step::Text {
                    text: "second stage done".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    scenario
}

fn mode_is_in_force(screen: &str, mode: &str) -> bool {
    let bottom = screen.lines().last().unwrap_or_default();
    bottom.contains(mode) && !bottom.contains(" → ")
}

#[tokio::test]
async fn mode_downgrade_clears_grants() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("approval", &downgrade_scenario());
    {
        let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
        let changed = connection
            .execute(
                "UPDATE local_settings SET approval_mode = 'auto' WHERE id = 1",
                (),
            )
            .await?;
        ensure!(
            changed == 1,
            "local_settings row missing for approval mode seed"
        );
    }

    let pty = PtySession::spawn(
        resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
            "--harness".into(),
            "approval".into(),
        ],
        &[],
        &world.workspace,
    )?;
    wait_until_screen(&pty, "the mode Auto", |screen| {
        mode_is_in_force(screen, "Auto")
    })
    .await?;
    pty.write_str("hello")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Update alpha notes", 8).await?;
    wait_until_early_answers_count().await;
    pty.write(RIGHT)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "stage done", 8).await?;
    for mode in ["Bypass", "Manual"] {
        press_and_wait_until(&pty, SHIFT_TAB, mode, |screen| {
            mode_is_in_force(screen, mode)
        })
        .await?;
    }
    pty.write_str("again")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Update beta notes", 8).await?;
    wait_until_early_answers_count().await;
    pty.write(ENTER)?;
    wait_screen(&pty, "second stage done", 8).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "downgrade PTY exited with {:?}",
        outcome.status
    );

    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    let rows = connection
        .query("SELECT logical_session_id FROM sessions", ())
        .await?;
    let mut session_ids = Vec::new();
    for row in rows {
        session_ids.push(row.get::<String>(0)?);
    }
    drop(connection);
    ensure!(
        session_ids.len() == 1,
        "downgrade session rows mismatch: {session_ids:?}"
    );

    let output = std::process::Command::new(resolve_acpc_bin())
        .arg("--data-dir")
        .arg(&world.data_dir)
        .arg("--replay")
        .arg(&session_ids[0])
        .shown_output()?;
    ensure!(
        output.status.success(),
        "downgrade replay failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let decisions: Vec<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event.get("kind").and_then(Value::as_str) == Some("permission_resolved"))
        .filter_map(|event| {
            event
                .get("decision")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    ensure!(
        decisions == ["always_this_session", "approve"],
        "downgrade decisions mismatch: {decisions:?}"
    );
    Ok(())
}
