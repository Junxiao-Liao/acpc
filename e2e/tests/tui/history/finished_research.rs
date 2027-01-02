use super::support::*;

const QUESTION: &str = "how tall is the tower";
const PAGE: &str = "https://example.com/tower";
const FACT: &str = "The tower is 330 metres tall.";

fn researching_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = resume_scenario(world);
    scenario.capabilities.system_prompt = true;
    let passage = json!({"action":"save_passage","url":PAGE,"title":"The tower","excerpt":FACT});
    let script = |steps| PromptScript {
        steps,
        ..PromptScript::default()
    };
    scenario.prompts = vec![
        script(vec![
            Step::Update {
                update: json!({
                    "sessionUpdate":"tool_call_update",
                    "toolCallId":"open",
                    "title":"Fetch",
                    "kind":"fetch",
                    "status":"completed",
                    "rawInput":{"url":PAGE},
                    "content":[{"type":"content","content":{"type":"text","text":FACT}}],
                }),
            },
            text(format!("```acpc-delegate\n{passage}\n```")),
            finish(),
        ]),
        script(vec![text("It is 330 metres tall [p1]."), finish()]),
    ];
    scenario
}

fn exported(workspace: &Path) -> anyhow::Result<String> {
    let path = std::fs::read_dir(workspace)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "md"))
        .expect("exported file");
    Ok(std::fs::read_to_string(path)?)
}

#[tokio::test]
async fn a_report_can_be_read_exported_and_forked_later() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &researching_scenario(&world));
    let completed = world
        .prompt_extra(
            "main",
            "/deep-research how tall is the tower",
            &["--allow-web"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "It is 330 metres tall [1].", 10).await?;
    for part in [
        QUESTION,
        "1 of 1 citations not checked",
        "Enter opens the report",
    ] {
        assert_screen(&pty, part);
    }
    assert_screen_absent(&pty, "/deep-research");

    pty.write(b"/export")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Exported to ", 5).await?;
    let file = exported(&world.workspace)?;
    for part in [
        QUESTION,
        "It is 330 metres tall [1].",
        "1. [The tower](https://example.com/tower)",
    ] {
        assert!(file.contains(part), "{part}: {file}");
    }

    pty.write(b"/fork")?;
    pty.write(ENTER)?;
    wait_screen(&pty, ", a copy of the previous one", 6).await?;
    type_into_composer(&pty, "a later text").await?;
    assert_screen(&pty, "It is 330 metres tall [1].");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
