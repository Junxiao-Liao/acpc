use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{AttachScript, FakeVersion, Step, finish, text};
use acpc_e2e::interactive::{InteractiveRun, wait_for_file};
use anyhow::Context;
use serde_json::{Value, json};

use super::*;
use crate::candidates::support::{limit, save_limits};

const PUSHED: &str = "port is 4000";

#[derive(Clone, Copy, Debug)]
enum Steering {
    NotOffered,
    Refused,
    Accepted,
}

fn stopped() -> Vec<Step> {
    vec![
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]
}

fn attachable() -> Option<AttachScript> {
    Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    })
}

fn both_members() -> Step {
    call(
        "delegate",
        json!({"tasks":[member("alpha"), member("beta")]}),
        "delegated",
    )
}

fn post_to_beta() -> Step {
    call("post", json!({"text":PUSHED,"to":["beta"]}), "pushed")
}

async fn read_after_a_cancelled_run(steering: Steering) -> Vec<Value> {
    let world = AcpcWorld::new();
    let [started, posted, resumed] = signals(&world, ["started", "posted", "resumed"]);
    let mut lead = lead(
        &world,
        vec![
            both_members(),
            wait(&posted),
            call("cancel_subagent", json!({"handle":"beta"}), "cancelled"),
            finish(),
        ],
    );
    lead.prompts.insert(
        1,
        script(vec![
            call(
                "delegate",
                json!({"tasks":[{"task":"go on","resume_handle":"beta"}]}),
                "resumed",
            ),
            finish(),
        ]),
    );
    let mut alpha = vec![wait(&started), post_to_beta()];
    if matches!(steering, Steering::Accepted) {
        alpha.push(wait_until_received(&world, "beta"));
    }
    alpha.extend([
        mark(&posted),
        wait(&resumed),
        text("alpha is done"),
        finish(),
    ]);
    let mut beta = vec![mark(&started)];
    beta.extend(stopped());
    let mut worker = workers(
        &world,
        FakeVersion::V2,
        vec![("alpha", vec![script(alpha)]), ("beta", vec![script(beta)])],
    );
    worker.prompts = vec![script(vec![
        call("read_board", json!({}), "news"),
        call("read_board", json!({}), "nothing_new"),
        mark(&resumed),
        text("beta is done"),
        finish(),
    ])];
    worker.attach = attachable();
    worker.capabilities.mid_turn_steer = !matches!(steering, Steering::NotOffered);
    worker.steer.accept = matches!(steering, Steering::Accepted);
    run(&world, &lead, &worker, "share it").await;
    records(&world, "worker")
}

#[tokio::test]
async fn a_pushed_post_that_a_stopped_worker_never_got_is_unread_when_it_goes_on() {
    for (steering, unread) in [
        (Steering::NotOffered, true),
        (Steering::Refused, true),
        (Steering::Accepted, false),
    ] {
        let rows = read_after_a_cancelled_run(steering).await;
        assert_eq!(
            json_answer(&rows, "pushed"),
            json!({"number":1,"pushed":["beta"]}),
            "{steering:?}"
        );
        let news = json_answer(&rows, "news");
        let texts: Vec<_> = news["posts"]
            .as_array()
            .map_or_default(|posts| posts.iter().map(|post| post["text"].clone()).collect());
        let expected = if unread { vec![json!(PUSHED)] } else { vec![] };
        assert_eq!(texts, expected, "{steering:?}: {news}");
        assert!(
            json_answer(&rows, "nothing_new")["posts"].is_null(),
            "{steering:?}: {rows:#?}"
        );
    }
}

#[tokio::test]
async fn a_waiting_post_that_was_read_on_the_board_does_not_arrive_again() {
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let alpha = script(vec![
        wait(&started),
        post_to_beta(),
        mark(&posted),
        text("alpha is done"),
        finish(),
    ]);
    let beta = script(vec![
        mark(&started),
        wait(&posted),
        call("read_board", json!({}), "news"),
        call("read_board", json!({}), "nothing_new"),
        text("beta is done"),
        finish(),
    ]);
    let worker = workers(
        &world,
        FakeVersion::V1,
        vec![("alpha", vec![alpha]), ("beta", vec![beta])],
    );
    let lead = lead(&world, vec![both_members(), finish()]);
    run(&world, &lead, &worker, "share it").await;
    let rows = records(&world, "worker");
    assert_eq!(json_answer(&rows, "news")["posts"][0]["text"], PUSHED);
    assert!(json_answer(&rows, "nothing_new")["posts"].is_null());
    assert_eq!(prompts(&rows).len(), 2, "{:#?}", prompts(&rows));
}

#[tokio::test]
async fn a_post_to_a_queued_worker_comes_once_with_its_task() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let alpha = script(vec![post_to_beta(), text("alpha is done"), finish()]);
    let beta = script(vec![
        Step::ExpectPromptContains {
            text: PUSHED.into(),
        },
        call("read_board", json!({}), "nothing_new"),
        text("beta is done"),
        finish(),
    ]);
    let mut worker = workers(
        &world,
        FakeVersion::V1,
        vec![("alpha", vec![alpha.clone()]), ("beta", vec![beta.clone()])],
    );
    worker.prompts = vec![beta];
    let lead = lead(&world, vec![both_members(), finish()]);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    run(&world, &lead, &worker, "share it").await;
    let rows = records(&world, "worker");
    assert_eq!(
        json_answer(&rows, "pushed"),
        json!({"number":1,"pushed":["beta"]})
    );
    assert!(json_answer(&rows, "nothing_new")["posts"].is_null());
    let told = prompts(&rows);
    let times = told.iter().filter(|told| told.contains(PUSHED)).count();
    assert_eq!((told.len(), times), (2, 1), "{told:#?}");
    Ok(())
}

#[tokio::test]
async fn a_post_that_waited_when_acpc_was_killed_is_unread_afterwards() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let mut lead = lead(&world, vec![both_members(), finish()]);
    lead.attach = attachable();
    let mut alpha = vec![wait(&started), post_to_beta(), mark(&posted)];
    alpha.extend(stopped());
    let mut beta = vec![mark(&started)];
    beta.extend(stopped());
    let mut worker = workers(
        &world,
        FakeVersion::V2,
        vec![("alpha", vec![script(alpha)]), ("beta", vec![script(beta)])],
    );
    worker.attach = attachable();
    worker.prompts = vec![script(vec![
        call("read_board", json!({}), "news"),
        text("beta is done"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--harness", "lead", "--prompt", "share it"])
        .args(WITH_WORKERS);
    let mut killed = InteractiveRun::spawn(command)?;
    wait_for_file(&posted, 20).await?;
    killed.kill().await;
    let told = killed.stderr_text();
    let session = told
        .lines()
        .find_map(|line| line.strip_prefix("Session: "))
        .with_context(|| format!("no session in {told}"))?;
    lead.prompts[0] = script(vec![
        call(
            "delegate",
            json!({"tasks":[{"task":"go on","resume_handle":"beta"}]}),
            "resumed",
        ),
        finish(),
    ]);
    world.seed_fake_harness_as("lead", &lead, true);
    let mut args = vec!["--resume", session, "--prompt", "go on"];
    args.extend(WITH_WORKERS);
    let resumed = world.run(&args, 30).await;
    assert!(resumed.success(), "{resumed:?}");
    let news = json_answer(&records(&world, "worker"), "news");
    assert_eq!(news["posts"][0]["text"], PUSHED, "{news}");
    Ok(())
}

#[tokio::test]
async fn a_pushed_post_says_how_many_others_are_unread() -> anyhow::Result<()> {
    for steered in [false, true] {
        let world = AcpcWorld::new();
        let [started, posted] = signals(&world, ["started", "posted"]);
        let texts = world.path("steered");
        let alpha = script(vec![
            wait(&started),
            call("post", json!({"text":"config is in etc"}), "first"),
            call("post", json!({"text":"logs are in var"}), "second"),
            post_to_beta(),
            mark(&posted),
            text("alpha is done"),
            finish(),
        ]);
        let wait_for_post = if steered {
            Step::WaitSteer { count: Some(1) }
        } else {
            wait(&posted)
        };
        let read = [
            call("read_board", json!({}), "news"),
            text("beta is done"),
            finish(),
        ];
        let mut first = vec![mark(&started), wait_for_post];
        let mut beta = Vec::new();
        if steered {
            first.push(wait_until_received(&world, "beta"));
            first.extend(read);
        } else {
            first.push(finish());
            beta.push(script(read.to_vec()));
        }
        beta.insert(0, script(first));
        let mut worker = workers(
            &world,
            FakeVersion::V2,
            vec![("alpha", vec![alpha]), ("beta", beta)],
        );
        worker.capabilities.mid_turn_steer = steered;
        worker.steer.accept = true;
        worker.steer.texts_file = Some(texts.display().to_string());
        let lead = lead(&world, vec![both_members(), finish()]);
        run(&world, &lead, &worker, "share it").await;
        let rows = records(&world, "worker");
        let told = if steered {
            std::fs::read_to_string(&texts).context("nothing was steered")?
        } else {
            prompts(&rows).join("\n")
        };
        assert!(told.contains(PUSHED), "{told}");
        assert!(told.contains(r#""unread":2"#), "{told}");
        let news = json_answer(&rows, "news");
        assert_eq!(news["posts"].as_array().map(Vec::len), Some(2), "{news}");
    }
    Ok(())
}
