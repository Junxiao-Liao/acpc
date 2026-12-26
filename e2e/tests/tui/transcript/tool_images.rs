use super::support::*;
use acpc_e2e::tui_support::exit_tui;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use std::path::PathBuf;
use url::Url;

const PICTURE_BYTES: &[u8] = b"the bytes of a picture that only a viewer reads";

fn look(id: &str, status: &str, content: &Value) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": id,
            "status": status,
            "content": content,
        }),
    }
}

fn picture(more: &Value) -> Value {
    let mut image = json!({
        "type": "image",
        "mimeType": "image/png",
        "data": STANDARD.encode(PICTURE_BYTES),
    });
    if let (Some(image), Some(more)) = (image.as_object_mut(), more.as_object()) {
        image.extend(more.clone());
    }
    json!({"type": "content", "content": image})
}

fn scenario_with_pictures(world: &AcpcWorld, own_file: &Path) -> anyhow::Result<Scenario> {
    let own_uri = Url::from_file_path(own_file)
        .map_err(|()| anyhow::anyhow!("no address for {}", own_file.display()))?;
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("look".into()),
        ack: None,
        steps: vec![
            look(
                "own-file",
                "completed",
                &json!([picture(
                    &json!({"uri": own_uri.as_str(), "_meta": {"width": 1200, "height": 800}})
                )]),
            ),
            look(
                "only-data",
                "completed",
                &json!([
                    picture(&json!({})),
                    picture(&json!({})),
                    {"type": "content", "content": {"type": "text", "text": "CAPTION_OF_PICTURE"}},
                ]),
            ),
            look(
                "not-a-picture",
                "completed",
                &json!([
                    picture(&json!({"mimeType": "image/svg+xml"})),
                    picture(&json!({"data": "%%%"})),
                ]),
            ),
            text("looked at all"),
            finish(),
        ],
    }];
    Ok(scenario)
}

fn saved_picture(screen: &str) -> Option<PathBuf> {
    let joined: String = screen
        .lines()
        .map(|line| line.trim().trim_start_matches('│').trim())
        .collect();
    let end = joined.find("acpc-images-")?;
    let start = joined.get(..end)?.rfind(" · ")? + " · ".len();
    let path = joined.get(start..)?;
    let length = path.find(".png")? + ".png".len();
    path.get(..length).map(PathBuf::from)
}

#[tokio::test]
async fn pictures_of_a_tool_are_shown_as_files_to_open() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let own_file = world.path("own-shot.png");
    std::fs::write(&own_file, PICTURE_BYTES)?;
    world.seed_fake_harness("main", &scenario_with_pictures(&world, &own_file)?);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "look").await?;
    wait_screen(&pty, "looked at all", 8).await?;

    let screen = pty.screen_text();
    assert_screen(&pty, "✓ own-file");
    assert_screen(
        &pty,
        &format!("image/png · 1200×800 · {}", own_file.display()),
    );
    assert_eq!(screen.matches("image/png").count(), 2, "{screen}");
    let saved = saved_picture(&screen).ok_or_else(|| anyhow::anyhow!("no file:\n{screen}"))?;
    assert_eq!(std::fs::read(&saved)?, PICTURE_BYTES);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&saved)?.permissions().mode() & 0o777,
            0o600
        );
    }

    pty.write(CTRL_O)?;
    wait_screen(&pty, "CAPTION_OF_PICTURE", 5).await?;
    let encoded = STANDARD.encode(PICTURE_BYTES);
    for hidden in [encoded.get(..12).unwrap_or_default(), "%%%", "svg"] {
        assert_screen_absent(&pty, hidden);
    }
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    assert!(!saved.exists(), "{} was left behind", saved.display());
    assert!(own_file.exists(), "the file of the agent was deleted");
    Ok(())
}
