use std::time::Duration;

use acpc_e2e::host_client::{HostClient, HostResponse, launch_host};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::orchestration_support::research::*;
use acpc_e2e::process::CliSession;
use acpc_e2e::process_control::process_alive;
use anyhow::Context;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

const ADDED: &str = "Only count the tower itself";
const CONTINUE_WITH: &str = "<user_task>Count the antenna too</user_task>";

struct ResearchHost {
    process: CliSession,
    client: HostClient,
    session: String,
}

impl ResearchHost {
    async fn start(world: &AcpcWorld, agent: &Scenario) -> anyhow::Result<Self> {
        world.seed_fake_harness_as("lead", agent, true);
        let (process, client, _) = launch_host(world, true).await?;
        let created = client
            .create_session(json!({"harness":"lead","workspace":"."}))
            .await?;
        assert_eq!(created.status, 201, "{created:?}");
        let session = created.body["id"]
            .as_str()
            .context("session id")?
            .to_owned();
        Ok(Self {
            process,
            client,
            session,
        })
    }

    fn path(&self, rest: &str) -> String {
        format!("/api/sessions/{}/{rest}", self.session)
    }

    async fn send(&self, body: Value) -> anyhow::Result<HostResponse> {
        self.client.post_json(&self.path("prompts"), body).await
    }

    async fn start_turn(&self, body: Value) -> anyhow::Result<String> {
        let accepted = self.send(body).await?;
        assert_eq!(accepted.status, 202, "{accepted:?}");
        let turn = accepted.body["turn_id"].as_str().context("turn id")?;
        Ok(turn.to_owned())
    }

    async fn events(&self) -> anyhow::Result<Vec<Value>> {
        let mut events: Vec<Value> = Vec::new();
        loop {
            let after = events.last().and_then(|event| event["seq"].as_i64());
            let page = self.client.events(&self.session, after.or(Some(0))).await?;
            assert_eq!(page.status, 200, "{page:?}");
            let page = page.body.as_array().context("event list")?;
            if page.is_empty() {
                return Ok(events);
            }
            events.extend(page.iter().cloned());
        }
    }

    async fn wait_event(&self, kind: &str, turn: &str) -> anyhow::Result<Vec<Value>> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let events = self.events().await?;
            if events
                .iter()
                .any(|event| event["kind"] == kind && event["turn_id"] == turn)
            {
                return Ok(events);
            }
            anyhow::ensure!(Instant::now() < deadline, "no {kind}: {events:#?}");
            sleep(Duration::from_millis(50)).await;
        }
    }

    async fn wait_card(&self) -> anyhow::Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let cards = self.client.get(&self.path("decisions")).await?;
            assert_eq!(cards.status, 200, "{cards:?}");
            if let Some(pending) = cards.body.get(0) {
                return Ok(pending["card"].clone());
            }
            anyhow::ensure!(Instant::now() < deadline, "nobody asked");
            sleep(Duration::from_millis(50)).await;
        }
    }
}

fn prompt_of<'a>(events: &'a [Value], turn: &str) -> &'a Value {
    events
        .iter()
        .find(|event| event["kind"] == "prompt_submitted" && event["turn_id"] == turn)
        .expect("submitted prompt")
}

fn prompts(world: &AcpcWorld) -> Vec<Value> {
    records(world, "lead")
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .collect()
}

async fn assert_no_harness_left(world: &AcpcWorld) -> anyhow::Result<()> {
    let pids: Vec<u32> = prompts(world)
        .iter()
        .filter_map(|row| u32::try_from(row["pid"].as_u64()?).ok())
        .collect();
    assert!(!pids.is_empty());
    timeout(Duration::from_secs(5), async {
        while pids.iter().copied().any(process_alive) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("a harness of the research is still running")
}

#[tokio::test]
async fn a_session_of_the_host_researches_and_goes_on_from_a_run() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = attachable(&world);
    checker(&mut agent, "1 yes");
    let saved = world.path("saved");
    research_lead(
        &mut agent,
        vec![script(vec![
            set_plan("open"),
            asks_for_page("page", PAGE, true),
            asks_for_page("other-page", "https://example.org/height", true),
            page_opened("open", PAGE, FACT),
            save(PAGE, FACT),
            mark(&saved),
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ])],
    );
    let written = script(vec![publish("It is 330 metres tall [p1]."), finish()]);
    agent
        .prompts_by_task
        .insert(task_of_continued_run(&[ADDED]), vec![written]);
    let host = ResearchHost::start(&world, &agent).await?;

    let first = host
        .start_turn(json!({"text":QUESTION,"research":{"depth":"standard"}}))
        .await?;
    let card = host.wait_card().await?;
    assert_eq!(card["web_for_research"], true, "{card}");
    let id = card["decision_id"].as_str().context("decision id")?;
    let allowed = host
        .client
        .post_json(
            &host.path(&format!("permissions/{id}")),
            json!({"decision":"always_this_session"}),
        )
        .await?;
    assert_eq!(allowed.body["status"], "resolved", "{allowed:?}");
    wait_for_file(&saved, 20).await?;
    host.start_turn(json!({"text":ADDED})).await?;
    host.wait_event("prompt_submitted", &first).await?;
    let stopped = host.client.cancel_turn(&host.session, &first).await?;
    assert_eq!(stopped.body["requested"], true, "{stopped:?}");
    let events = host.wait_event("prompt_cancelled", &first).await?;
    assert_eq!(parts(&events, "end")[0]["reason"], "stopped");
    assert_eq!(
        prompt_of(&events, &first)["research"],
        json!({"depth":"standard"})
    );

    let second = host
        .start_turn(json!({"text":"","research":{"depth":"deep","continues":first}}))
        .await?;
    let events = host.wait_event("prompt_finished", &second).await?;
    let prompt = prompt_of(&events, &second);
    assert_eq!(prompt["text"], QUESTION);
    assert_eq!(
        prompt["research"],
        json!({"depth":"deep","continues":first})
    );
    let added: Vec<_> = events
        .iter()
        .filter(|event| event["steered"] == true)
        .map(|event| (&event["text"], &event["turn_id"]))
        .collect();
    assert_eq!(added, [(&json!(ADDED), &json!(first))]);
    assert_eq!(citations(&events)[0]["state"], "supported");
    let report = events
        .iter()
        .find(|event| event["update"]["messageId"] == format!("research-{second}"))
        .context("report")?;
    let text = report["update"]["content"]["text"].as_str().unwrap_or("");
    assert!(text.contains("It is 330 metres tall [1]."), "{text}");

    let next = host.start_turn(json!({"text":"what comes next"})).await?;
    host.wait_event("prompt_finished", &next).await?;
    let asked = prompts(&world);
    let told = asked.last().context("prompt")?["text"].to_string();
    assert!(
        told.contains("<report>") && told.contains("what comes next"),
        "{told}"
    );
    let outcome = host.process.wait_exit(15).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    Ok(())
}

#[tokio::test]
async fn a_request_that_cannot_be_researched_starts_nothing() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let agent = harness(&world, "lead");
    let host = ResearchHost::start(&world, &agent).await?;
    let ordinary = host
        .start_turn(json!({"text":"hello","research":null}))
        .await?;
    host.wait_event("prompt_finished", &ordinary).await?;

    let refused = [
        (400, QUESTION, json!({"depth":"endless"})),
        (400, QUESTION, json!({})),
        (400, QUESTION, json!(true)),
        (400, QUESTION, json!({"depth":"deep","continues":"last"})),
        (409, "", json!({"depth":"standard"})),
        (409, "", json!({"depth":"deep","continues":ordinary})),
        (
            409,
            QUESTION,
            json!({"depth":"deep","continues":Uuid::new_v4()}),
        ),
    ];
    for (status, text, research) in refused {
        let answer = host.send(json!({"text":text,"research":research})).await?;
        assert_eq!(answer.status, status, "{research}: {answer:?}");
    }
    let sent: Vec<_> = host
        .events()
        .await?
        .into_iter()
        .filter(|event| event["kind"] == "prompt_queued" || event["kind"] == "prompt_submitted")
        .collect();
    assert_eq!(sent.len(), 2, "{sent:#?}");
    assert!(sent.iter().all(|event| event.get("research").is_none()));
    Ok(())
}

#[tokio::test]
async fn a_research_goes_on_after_its_host_was_closed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = attachable(&world);
    let working = world.path("working");
    research_lead(
        &mut agent,
        vec![script(vec![
            page_opened("open", PAGE, FACT),
            save(PAGE, FACT),
            delegate(WORKER_QUESTION),
            finish(),
        ])],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![script(vec![
            mark(&working),
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ])],
    );
    agent.prompts_by_task.insert(
        "Count the antenna too".into(),
        vec![script(vec![
            publish("It is 330 metres tall [p1]."),
            finish(),
        ])],
    );
    let host = ResearchHost::start(&world, &agent).await?;
    let first = host
        .start_turn(json!({"text":QUESTION,"research":{"depth":"standard"}}))
        .await?;
    wait_for_file(&working, 20).await?;
    let outcome = host.process.wait_exit(15).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_no_harness_left(&world).await?;

    let (process, client, _) = launch_host(&world, true).await?;
    let host = ResearchHost {
        process,
        client,
        session: host.session,
    };
    let resumed = host
        .client
        .post_json(&host.path("resume"), json!({}))
        .await?;
    assert_eq!(resumed.status, 201, "{resumed:?}");
    let second = host
        .start_turn(json!({"text":CONTINUE_WITH,"research":{"depth":"standard","continues":first}}))
        .await?;
    let events = host.wait_event("prompt_finished", &second).await?;
    assert_eq!(parts(&events, "end")[0]["reason"], "stopped");
    assert_eq!(citations(&events)[0]["passage"], "p1");
    let outcome = host.process.wait_exit(15).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_no_harness_left(&world).await?;
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    Ok(())
}
