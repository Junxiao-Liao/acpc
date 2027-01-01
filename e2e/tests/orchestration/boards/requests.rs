use std::collections::BTreeSet;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::{open_store, scalar_count};
use acpc_e2e::fake_acp_spec::{AttachScript, FakeVersion, PromptScript, finish, text};
use anyhow::Context;
use serde_json::{Value, json};
use uuid::Uuid;

use super::*;

const IN_PLAIN_WORDS: &str = "find the port with a swarm";

fn assignment(name: &str) -> Value {
    json!({"label":name,"task":format!("{name} task")})
}

fn both() -> Value {
    json!([assignment("alpha"), assignment("beta")])
}

fn quick(name: &str) -> (&str, Vec<PromptScript>) {
    (name, vec![script(vec![text("done"), finish()])])
}

async fn events_of(prompt: &str, arguments: Value) -> anyhow::Result<Vec<Value>> {
    let world = AcpcWorld::new();
    let first = vec![call("delegate", arguments, "delegated"), finish()];
    let alpha = script(vec![
        call("post", json!({"text":"port is 4000"}), "posted"),
        text("done"),
        finish(),
    ]);
    let scripts = vec![("alpha", vec![alpha]), quick("beta")];
    let worker = workers(&world, FakeVersion::V1, scripts);
    let completed = run(&world, &lead(&world, first), &worker, prompt).await;
    let session = completed.session_id().context("session id")?;
    Ok(world.replay_events(&session, None).await)
}

fn board_updates(events: &[Value]) -> Vec<Value> {
    events
        .iter()
        .map(|event| event["update"].clone())
        .filter(|update| update["sessionUpdate"] == "board_update")
        .map(|mut update| {
            if let Some(fields) = update.as_object_mut() {
                fields.remove("posted_at_ms");
            }
            update
        })
        .collect()
}

fn kinds(events: &[Value]) -> BTreeSet<String> {
    events
        .iter()
        .map(|event| format!("{} {}", event["kind"], event["update"]["sessionUpdate"]))
        .collect()
}

#[tokio::test]
async fn a_plain_request_and_the_command_leave_the_same_events() -> anyhow::Result<()> {
    let typed = events_of("/swarm find the port", json!({"tasks":both()})).await?;
    let asked = events_of(IN_PLAIN_WORDS, json!({"tasks":both(),"board":"swarm"})).await?;
    let updates = board_updates(&asked);
    assert_eq!(updates, board_updates(&typed));
    assert_eq!(kinds(&asked), kinds(&typed));
    let parts: Vec<_> = updates.iter().map(|update| &update["part"]).collect();
    assert_eq!(parts, ["opened", "joined", "joined", "post"], "{asked:#?}");
    Ok(())
}

#[tokio::test]
async fn a_board_beside_the_tasks_holds_for_all_that_name_no_other() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut gamma = assignment("gamma");
    gamma["board"] = json!("other");
    let tasks = json!([assignment("alpha"), assignment("beta"), gamma]);
    let wrong_name =
        "board must be a non-empty name of at most 32 bytes without control characters";
    let wrong = [
        (json!({"tasks":both(),"board":""}), wrong_name),
        (json!({"tasks":both(),"board":"x".repeat(33)}), wrong_name),
        (
            json!({"tasks":both(),"board":5}),
            "delegate key 'board' must be a string",
        ),
        (
            json!({"tasks":both(),"board":BOARD,"timeout_secs":5}),
            "move timeout_secs into 'tasks[]'",
        ),
    ];
    let mut first: Vec<_> = wrong
        .iter()
        .enumerate()
        .map(|(index, (arguments, _))| {
            call("delegate", arguments.clone(), &format!("wrong-{index}"))
        })
        .collect();
    first.extend([
        call(
            "delegate",
            json!({"tasks":tasks,"board":BOARD}),
            "delegated",
        ),
        finish(),
    ]);
    let scripts = ["alpha", "beta", "gamma"].map(quick).to_vec();
    let worker = workers(&world, FakeVersion::V1, scripts);
    let completed = run(&world, &lead(&world, first), &worker, IN_PLAIN_WORDS).await;
    let rows = records(&world, "lead");
    for (index, (_, reason)) in wrong.iter().enumerate() {
        let refusal = rows
            .iter()
            .find(|row| row["kind"] == format!("wrong-{index}"))
            .context("recorded refusal")?
            .to_string();
        assert!(refusal.contains(reason), "{refusal}");
    }
    let boards = boards_of(&world, &completed).await?;
    assert_eq!(
        boards,
        [
            ("facts".to_owned(), names(&["lead", "alpha", "beta"])),
            ("other".to_owned(), names(&["lead", "gamma"])),
        ]
    );
    Ok(())
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

async fn boards_of(
    world: &AcpcWorld,
    completed: &Completed,
) -> anyhow::Result<Vec<(String, Vec<String>)>> {
    let session = completed.session_id().context("session id")?;
    let store = open_store(&world.data_dir).await?;
    let mut boards: Vec<_> = store
        .boards(Uuid::parse_str(&session)?)
        .await?
        .into_iter()
        .map(|board| (board.name, board.members))
        .collect();
    boards.sort();
    Ok(boards)
}

#[tokio::test]
async fn a_later_request_continues_the_swarm_on_its_board() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let first = vec![
        call(
            "delegate",
            json!({"tasks":[assignment("alpha")]}),
            "delegated",
        ),
        finish(),
    ];
    let mut lead = lead(&world, first);
    let mut worker = workers(&world, FakeVersion::V1, vec![quick("alpha")]);
    for scenario in [&mut lead, &mut worker] {
        scenario.capabilities.load = true;
        scenario.attach = Some(AttachScript {
            steps: vec![finish()],
            ..AttachScript::default()
        });
    }
    let completed = run(&world, &lead, &worker, "/swarm find the port").await;
    let session = completed.session_id().context("session id")?;

    let again = |prompt: &'static str, tasks: Value, board: Option<&str>| {
        let mut arguments = json!({"tasks":tasks});
        if let Some(board) = board {
            arguments["board"] = json!(board);
        }
        (prompt, arguments)
    };
    let resumed = |handle: &str| json!({"resume_handle":handle,"task":"go on"});
    let turns = [
        again("one more alone", json!([assignment("solo")]), None),
        again(
            "let them continue as a swarm",
            json!([resumed("alpha"), resumed("solo"), assignment("beta")]),
            Some("swarm"),
        ),
    ];
    for (prompt, arguments) in turns {
        lead.prompts = vec![
            script(vec![call("delegate", arguments, "again"), finish()]),
            script(vec![text("all done"), finish()]),
        ];
        world.seed_fake_harness_as("lead", &lead, true);
        world.seed_fake_harness_as("worker", &worker, false);
        let mut args = vec!["--resume", session.as_str(), "--prompt", prompt];
        args.extend(WITH_WORKERS);
        let continued = world.run(&args, 30).await;
        assert!(continued.success(), "{continued:?}");
        assert_logs_clean(&["lead", "worker"].map(|role| role_paths(&world, role).0));
    }
    assert_eq!(
        boards_of(&world, &completed).await?,
        [(
            "swarm".to_owned(),
            names(&["lead", "alpha", "beta", "solo"])
        )]
    );
    let events = world.replay_events(&session, None).await;
    let updates = board_updates(&events);
    let joined: Vec<_> = updates
        .iter()
        .map(|update| (&update["part"], &update["member"]))
        .collect();
    assert_eq!(
        json!(joined),
        json!([
            ["opened", null],
            ["joined", "alpha"],
            ["joined", "solo"],
            ["joined", "beta"]
        ])
    );
    Ok(())
}

#[tokio::test]
async fn helpers_of_a_member_join_its_board_and_only_the_lead_names_one() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let first = vec![
        call(
            "delegate",
            json!({"tasks":[{"label":"middle","task":"middle task","board":BOARD}]}),
            "delegated",
        ),
        finish(),
    ];
    let (mut middle, log, _) =
        orchestration_capability_scenario(&world, "middle", FakeVersion::V1, true, true, false);
    middle.prompts = vec![
        script(vec![
            refused(
                "delegate",
                json!({"tasks":[member("alpha")]}),
                "names_a_board",
            ),
            call(
                "delegate",
                json!({"tasks":[assignment("alpha")]}),
                "delegated",
            ),
            finish(),
        ]),
        script(vec![text("middle is done"), finish()]),
    ];
    let worker = workers(&world, FakeVersion::V1, vec![quick("alpha")]);
    world.seed_fake_harness_as("lead", &lead(&world, first), true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut tiers = vec!["--middle", "middle"];
    tiers.extend(WITH_WORKERS);
    let completed = world.prompt_extra("lead", IN_PLAIN_WORDS, &tiers).await;
    assert!(completed.success(), "{completed:?}");
    assert_logs_clean(&[log]);
    let refusal = answer(&records(&world, "middle"), "names_a_board");
    assert!(
        refusal.contains("boards are not available here; omit 'board'"),
        "{refusal}"
    );
    let boards = boards_of(&world, &completed).await?;
    assert_eq!(boards.len(), 1, "{boards:?}");
    assert_eq!(boards[0].1.len(), 3, "{boards:?}");
    Ok(())
}

#[tokio::test]
async fn with_one_tier_a_plain_request_stays_an_ordinary_prompt() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut only, log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, false, true, true);
    only.prompts = vec![script(vec![text("done"), finish()])];
    world.seed_fake_harness_as("lead", &only, true);
    let completed = world.prompt("lead", IN_PLAIN_WORDS).await;
    assert!(completed.success(), "{completed:?}");
    assert_logs_clean(&[log]);
    let rows = records(&world, "lead");
    assert_eq!(prompts(&rows), [IN_PLAIN_WORDS]);
    let session = rows.iter().find(|row| row["kind"] == "session_new");
    let servers = session.context("session/new record")?["mcp_servers"].clone();
    assert_eq!(servers, json!([]));
    let boards = scalar_count(&world.data_dir, "SELECT COUNT(*) FROM boards").await?;
    assert_eq!(boards, 0);
    Ok(())
}
