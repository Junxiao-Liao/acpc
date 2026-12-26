use std::path::Path;

use super::support::*;

const SHORT: &str = "The harbour opens at six.";
const ROOM_FOR_REQUEST: usize = (8192 - 1024) / 4 * 3;

async fn ask(host: &CloudHost, token: &str, chat: &str, text: &str) -> anyhow::Result<Value> {
    let (status, turn) = post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text,
            after_seq: current_head(host, chat, token).await?,
            request_id: None,
            wait: LONG_TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {turn}");
    Ok(turn)
}

fn notices(turn: &Value) -> Vec<String> {
    turn.as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event.get("update"))
        .filter(|update| update["sessionUpdate"] == "notice")
        .filter_map(|update| update["message"].as_str().map(str::to_owned))
        .collect()
}

fn last_files(runtime_dir: &Path) -> anyhow::Result<Vec<(String, String)>> {
    let prompts = read_jsonl(&runtime_dir.join("prompts.jsonl"))?;
    let files = prompts
        .iter()
        .rev()
        .find_map(|prompt| prompt["reference_files"].as_array())
        .context("files in the last request")?;
    files
        .iter()
        .map(|file| {
            let text = |field: &str| file[field].as_str().map(str::to_owned).context("a text");
            Ok((text("name")?, text("content")?))
        })
        .collect()
}

#[tokio::test]
async fn large_project_files_are_shortened_for_the_model() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let project = create_project(host, token, json!({"title":"timetables"})).await?;
    let project = id_text(&project)?;
    let chat = create_chat(
        host,
        token,
        json!({"title":"large files","project_id":project}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let files = format!("/api/cloud/projects/{project}/files");
    let add = async |name: &str, content: &str| {
        let body = json!({"name":name,"content":content});
        host.api_json(Method::POST, &files, token, Some(&body))
            .await
    };

    add("short.md", SHORT).await?;
    assert!(notices(&ask(host, token, &chat, "with a short file").await?).is_empty());
    assert_eq!(
        last_files(&boot.runtime_dir)?,
        [("short.md".to_owned(), SHORT.to_owned())]
    );

    let long = "every train of the week ".repeat(9_000);
    let longer = "all stops of the island ".repeat(40_000);
    add("long.txt", &long).await?;
    add("longer.txt", &longer).await?;
    for text in ["with large files", "and once more"] {
        let shown = notices(&ask(host, token, &chat, text).await?);
        let sent = last_files(&boot.runtime_dir)?;
        let [(_, short), (_, first), (_, second)] = sent.as_slice() else {
            anyhow::bail!("three files expected");
        };
        assert_eq!(short, SHORT);
        assert_eq!(first.lines().count(), 2);
        assert!(first.ends_with(" of 210 KB shown]\n"), "{first}");
        assert!(second.ends_with(" of 937 KB shown]\n"), "{second}");
        assert!(first.starts_with("every train") && second.starts_with("all stops"));
        assert!(first.len().abs_diff(second.len()) < 10);
        let words = first.split(' ').count() + second.split(' ').count();
        assert!(
            words < ROOM_FOR_REQUEST && words > ROOM_FOR_REQUEST / 2,
            "{words} words were sent"
        );
        let [notice] = shown.as_slice() else {
            anyhow::bail!("one notice expected: {shown:?}");
        };
        assert!(
            notice.starts_with("The model has room for only a part of these files: long.txt (")
                && notice.contains("longer.txt (")
                && !notice.contains("short.md"),
            "{notice}"
        );
    }
    Ok(())
}
