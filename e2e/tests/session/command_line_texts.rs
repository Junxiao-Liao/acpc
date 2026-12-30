use acpc_e2e::failure_details::ShownAsyncChild;
use std::process::Stdio;

use acpc_e2e::acpc_world::{AcpcWorld, run_capture, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    FakeVersion, ListPage, NativeSessionSpec, PromptScript, Step, finish, text,
};
use acpc_e2e::process::CliSession;
use acpc_e2e::{resolve_acpc_bin, resolve_acpc_host_bin};
use anyhow::Context;

const ACPC_COMMANDS: &[&[&str]] = &[
    &[],
    &["harness"],
    &["harness", "list"],
    &["harness", "sync"],
    &["harness", "catalog"],
    &["harness", "install"],
    &["harness", "test"],
    &["harness", "add"],
    &["harness", "remove"],
    &["tiers"],
    &["tiers", "show"],
    &["tiers", "set"],
    &["config"],
    &["config", "show"],
    &["config", "handoff"],
    &["config", "add-dir"],
    &["config", "remove-dir"],
    &["config", "clear-dirs"],
    &["config", "storage"],
    &["sessions"],
    &["sessions", "list"],
    &["sessions", "delete"],
    &["update"],
    &["uninstall"],
];

#[tokio::test]
async fn sessions_are_listed_with_their_last_use_harness_and_title() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![Step::Finish { stop_reason: None }],
    }];
    world.seed_fake_harness("main", &scenario);
    let prompted = world.prompt("main", "fix the \u{202e}parser").await;
    assert!(prompted.success(), "{}", prompted.stderr);
    let id = prompted.session_id().expect("session id");

    let listed = world.run(&["sessions"], 15).await;

    let folder = dunce::canonicalize(&world.workspace).expect("workspace");
    assert_eq!(
        listed.stdout,
        format!(
            "{id}\t{}\tjust now\tmain\tfix the parser\n",
            folder.display()
        )
    );
}

#[tokio::test]
async fn sessions_delete_removes_a_session_and_rejects_missing_ids() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = db::open_store(&world.data_dir).await?;
    let keep: uuid::Uuid = "aaaa1111-0000-4000-8000-000000000001".parse()?;
    let remove: uuid::Uuid = "bbbb2222-0000-4000-8000-000000000002".parse()?;
    store.create(keep, "/keep").await?;
    store.create(remove, "/remove").await?;
    drop(store);

    let missing = world.run(&["sessions", "delete", "cccc"], 15).await;
    assert!(!missing.success());
    assert_eq!(missing.stderr, "Error: there is no session cccc\n");

    let missing_uuid = world
        .run(
            &["sessions", "delete", "11111111-2222-4333-8444-555555555555"],
            15,
        )
        .await;
    assert!(!missing_uuid.success());
    assert_eq!(
        missing_uuid.stderr,
        "Error: there is no session 11111111-2222-4333-8444-555555555555\n"
    );

    let deleted = world.run(&["sessions", "delete", "bbbb"], 15).await;
    assert!(deleted.success(), "{}", deleted.stderr);
    assert_eq!(deleted.stdout, format!("Deleted session {remove}\n"));

    let listed = world.run(&["sessions"], 15).await;
    assert!(listed.success(), "{}", listed.stderr);
    assert!(listed.stdout.contains(&keep.to_string()), "{listed:?}");
    assert!(!listed.stdout.contains(&remove.to_string()), "{listed:?}");
    Ok(())
}

#[tokio::test]
async fn config_show_and_remove_dir_manage_saved_settings() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let dir_a = world.path("extra-a");
    let dir_b = world.path("extra-b");
    std::fs::create_dir(&dir_a)?;
    std::fs::create_dir(&dir_b)?;
    let canon_a = dunce::canonicalize(&dir_a)?.display().to_string();
    let canon_b = dunce::canonicalize(&dir_b)?.display().to_string();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));

    let added_a = world
        .run(&["config", "add-dir", &dir_a.display().to_string()], 15)
        .await;
    assert!(added_a.success(), "{}", added_a.stderr);
    let added_b = world
        .run(&["config", "add-dir", &dir_b.display().to_string()], 15)
        .await;
    assert!(added_b.success(), "{}", added_b.stderr);

    let handoff = world
        .run(
            &[
                "config",
                "handoff",
                "--summarize-with",
                "main",
                "--minimum-events",
                "12",
            ],
            15,
        )
        .await;
    assert!(handoff.success(), "{}", handoff.stderr);

    let storage = world
        .run(
            &[
                "config",
                "storage",
                "--max-sessions",
                "50",
                "--max-age-days",
                "30",
                "--max-db-mib",
                "128",
            ],
            15,
        )
        .await;
    assert!(storage.success(), "{}", storage.stderr);

    let shown = world.run(&["config", "show"], 15).await;
    assert!(shown.success(), "{}", shown.stderr);
    assert_eq!(
        shown.stdout,
        format!(
            "Handoff summaries: main (minimum events: 12)\n\
             Extra folders: {canon_a}, {canon_b}\n\
             Sessions kept: 50\n\
             Days kept: 30\n\
             History size in MiB: 128\n"
        )
    );

    let removed = world
        .run(&["config", "remove-dir", &dir_a.display().to_string()], 15)
        .await;
    assert!(removed.success(), "{}", removed.stderr);
    assert_eq!(
        removed.stdout,
        format!("Removed extra folder: {}\n", dir_a.display())
    );

    let missing = world
        .run(&["config", "remove-dir", &dir_a.display().to_string()], 15)
        .await;
    assert!(!missing.success());
    assert_eq!(
        missing.stderr,
        format!("Error: there is no extra folder '{}'\n", dir_a.display())
    );

    let after = world.run(&["config", "show"], 15).await;
    assert!(after.success(), "{}", after.stderr);
    assert!(
        after
            .stdout
            .contains(&format!("Extra folders: {canon_b}\n")),
        "{after:?}"
    );
    assert!(!after.stdout.contains(&canon_a), "{after:?}");
    Ok(())
}

#[tokio::test]
async fn an_unknown_session_is_named_in_the_error() {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));

    let refused = world.run(&["--plain", "-r", "last-week"], 15).await;

    assert!(!refused.success());
    assert_eq!(refused.stderr, "Error: there is no session last-week\n");

    for id in ["last-week", "11111111-2222-4333-8444-555555555555"] {
        let refused = world.run(&["--replay", id], 15).await;
        assert!(!refused.success());
        let reason = format!("there is no session {id}\n");
        assert!(refused.stderr.contains(&reason), "{}", refused.stderr);
    }
}

#[tokio::test]
async fn a_reader_that_stops_ends_a_list_quietly() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.capabilities.list = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("an answer"), finish()],
    }];
    scenario.list_pages = vec![ListPage {
        expect_cursor: None,
        sessions: vec![NativeSessionSpec {
            session_id: "native-one".into(),
            cwd: None,
            title: Some("Saved elsewhere".into()),
        }],
        next_cursor: None,
    }];
    world.seed_fake_harness("main", &scenario);
    let prompted = world.prompt("main", "hello").await;
    let id = prompted.session_id().context("session id")?;
    for arguments in [
        &["sessions"] as &[&str],
        &["harness", "list"],
        &["tiers", "show"],
        &["--replay", &id],
        &["--list-native"],
        &["--prompt", "hello again"],
    ] {
        let whole = world.run_in(arguments, &world.workspace, 15).await;
        assert!(whole.success() && !whole.stdout.is_empty(), "{whole:?}");
        let mut command = world.command();
        command.args(arguments).current_dir(&world.workspace);
        let mut child = command.spawn()?;
        drop(child.stdout.take());
        let ended = child.shown_wait_with_output().await?;
        let errors = String::from_utf8(ended.stderr)?;
        assert!(ended.status.success(), "{arguments:?}: {errors}");
        assert!(!errors.contains("Error"), "{arguments:?}: {errors}");
    }
    Ok(())
}

#[tokio::test]
async fn the_start_of_an_id_names_a_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = db::open_store(&world.data_dir).await?;
    let ids = [
        "aaaa1111-0000-4000-8000-000000000001",
        "aaaa2222-0000-4000-8000-000000000002",
        "bbbb1111-0000-4000-8000-000000000003",
    ];
    for id in ids {
        store.create(id.parse()?, "/somewhere").await?;
    }
    drop(store);
    for name in ["bbbb", "#bbbb1111", "BBBB1111-0000", ids[2]] {
        let found = world.run(&["--replay", name], 15).await;
        assert!(found.success(), "{name}: {}", found.stderr);
        assert!(found.stdout.contains("session_created"), "{}", found.stdout);
    }
    let several = world.run(&["--replay", "aaaa"], 15).await;
    assert!(!several.success());
    for text in ["several sessions begin with aaaa", ids[0], ids[1]] {
        assert!(several.stderr.contains(text), "{}", several.stderr);
    }
    for name in ["cccc", "bbb"] {
        let unknown = world.run(&["--replay", name], 15).await;
        assert!(!unknown.success());
        assert_eq!(
            unknown.stderr,
            format!("Error: there is no session {name}\n")
        );
    }
    for arguments in [
        &["--plain", "-r"] as &[&str],
        &["-p", "go on", "--resume"],
        &["go on", "-r"],
    ] {
        let refused = world.run(arguments, 15).await;
        assert!(!refused.success());
        assert_eq!(refused.stderr, "Error: name a session: acpc -r <session>\n");
    }
    Ok(())
}

#[tokio::test]
async fn a_session_continues_with_the_harness_that_is_named() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for id in ["main", "other"] {
        let mut scenario = standard_scenario(&world, FakeVersion::V2);
        scenario.session_id = format!("{id}-native");
        scenario.repeat_last_prompt = true;
        scenario.prompt_at_most_once = false;
        scenario.prompts = vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![text(format!("answer of {id}")), finish()],
        }];
        world.seed_fake_harness_as(id, &scenario, id == "main");
    }
    let started = world.prompt("main", "first").await;
    let id = started.session_id().context("session id")?;
    let continued = world
        .run_in(
            &["-c", "--harness", "other", "-p", "second"],
            &world.workspace,
            15,
        )
        .await;
    assert!(continued.success(), "{}", continued.stderr);
    assert_eq!(continued.session_id(), Some(id));
    assert_eq!(continued.stdout, "answer of other");
    Ok(())
}

#[tokio::test]
async fn piped_input_belongs_to_the_prompt() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("got: {{prompt_text}}"), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let patch = world.path("change.diff");
    std::fs::write(&patch, "+one line\n")?;
    let mut command = world.command();
    command
        .args(["--prompt", "review this", "--cwd"])
        .arg(&world.workspace)
        .stdin(std::fs::File::open(&patch)?);
    let answered = run_capture(&mut command, 15).await;
    assert!(answered.success(), "{answered:?}");
    assert!(
        answered
            .stdout
            .contains("got: review this\n\n<stdin>\n+one line\n</stdin>"),
        "{answered:?}"
    );

    let mut command = world.command();
    command
        .args(["--prompt", "nothing comes", "--cwd"])
        .arg(&world.workspace);
    let waiting = CliSession::spawn_command(command)?;
    waiting.wait_stderr("going on without it", 1, 8).await?;
    waiting.wait_stdout("got: nothing comes", 1, 8).await?;
    Ok(())
}

#[tokio::test]
async fn permission_options_are_never_silently_without_effect() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let note = "The permission options count only with -p";
    let everything = ["--dangerously-allow-all", "--allow-web"];
    let prompted = world
        .run(&[&everything[..], &["-p", "hello"]].concat(), 15)
        .await;
    assert!(prompted.success(), "{}", prompted.stderr);
    assert!(!prompted.stderr.contains(note), "{}", prompted.stderr);
    let interactive = world.run(&["--plain", "--allow-write"], 15).await;
    assert!(interactive.success(), "{}", interactive.stderr);
    assert!(interactive.stderr.contains(note), "{}", interactive.stderr);
}

#[tokio::test]
async fn every_option_and_command_is_explained_in_the_help() {
    let world = AcpcWorld::new();
    let host = std::iter::once((resolve_acpc_host_bin(), &[] as &[&str]));
    let commands = ACPC_COMMANDS
        .iter()
        .map(|command| (resolve_acpc_bin(), *command))
        .chain(host);
    for (program, command) in commands {
        let mut help = tokio::process::Command::new(program);
        help.args(command)
            .arg("--help")
            .current_dir(&world.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let help = run_capture(&mut help, 15).await;
        assert!(help.success(), "{command:?}: {}", help.stderr);
        let entries = help_entries(&help.stdout);
        assert!(!entries.is_empty(), "{command:?} lists nothing");
        for (name, text) in entries {
            assert!(
                !text.is_empty(),
                "{command:?} does not explain {name}:\n{}",
                help.stdout
            );
        }
    }
}

fn help_entries(help: &str) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut listing = false;
    for line in help.lines() {
        if !line.starts_with(' ') {
            listing = line.ends_with(':') && line != "Examples:";
        } else if listing {
            let indent = line.len() - line.trim_start().len();
            match (indent, line.trim_start().split_once("  ")) {
                (10.., _) => {
                    if let Some((_, text)) = entries.last_mut() {
                        text.push_str(line.trim());
                    }
                }
                (_, Some((name, text))) => entries.push((name.into(), text.trim().into())),
                (_, None) => entries.push((line.trim().into(), String::new())),
            }
        }
    }
    entries
}
