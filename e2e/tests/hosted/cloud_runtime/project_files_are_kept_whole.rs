use super::support::*;

const ANY_NAMES: [&str; 3] = [
    "docs/../plan.md",
    "Angebot (final) - Müller & Co.pdf.txt",
    "..\\notes",
];

async fn add_file(
    host: &CloudHost,
    token: &str,
    files: &str,
    name: &str,
    content: &str,
) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(
        Method::POST,
        files,
        token,
        Some(&json!({"name":name,"content":content})),
    )
    .await
}

#[tokio::test]
async fn a_project_keeps_long_texts_and_every_file() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let instructions = "Höflich antworten.\r\n".repeat(1_100);
    let title = "Ä".repeat(1_000);
    let project = create_project(
        host,
        token,
        json!({"title":title,"instructions":instructions}),
    )
    .await?;
    assert_eq!(project["title"], json!(title));
    assert_eq!(project["instructions"], json!(instructions));

    let files = format!("/api/cloud/projects/{}/files", id_text(&project)?);
    for number in 0..30 {
        let name = format!("note {number}");
        let (status, added) = add_file(host, token, &files, &name, "a short note").await?;
        assert_eq!(status, StatusCode::CREATED, "{added}");
    }
    for name in ANY_NAMES {
        let (status, added) = add_file(host, token, &files, name, "a short note").await?;
        assert_eq!(
            (status, &added["name"]),
            (StatusCode::CREATED, &json!(name))
        );
    }
    let long = "Übergänge am Hafen\u{c}\n".repeat(45_000);
    let (status, added) = add_file(host, token, &files, "long.txt", &long).await?;
    assert_eq!(status, StatusCode::CREATED);
    let file = format!("{files}/{}", id_text(&added)?);
    let (status, whole) = host.api_json(Method::GET, &file, token, None).await?;
    assert_eq!(status, StatusCode::OK);
    assert!(whole["content"] == json!(long), "the long file was changed");

    let (_, listed) = host.api_json(Method::GET, &files, token, None).await?;
    let listed = listed.as_array().context("files")?;
    assert_eq!(listed.len(), 34);
    assert!(listed.iter().all(|file| file.get("content").is_none()));
    let oldest = listed.last().context("oldest file")?;
    assert_eq!(oldest["name"], json!("note 0"));
    let oldest = format!("{files}/{}", id_text(oldest)?);
    let (status, _) = host.api_json(Method::DELETE, &oldest, token, None).await?;
    assert_eq!(status, StatusCode::NO_CONTENT);

    for (content, refused, reason) in [
        (
            "x".repeat(1024 * 1024 + 1),
            StatusCode::PAYLOAD_TOO_LARGE,
            "the file is larger than 1 MB",
        ),
        (
            "\0\u{1}".to_owned(),
            StatusCode::BAD_REQUEST,
            "this is not a text",
        ),
        (
            " \n".to_owned(),
            StatusCode::BAD_REQUEST,
            "the file is empty",
        ),
    ] {
        let answer = add_file(host, token, &files, "refused", &content).await?;
        assert_eq!(answer, (refused, json!(reason)));
    }

    let other = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let (status, _) = boot.host.api_json(Method::GET, &file, &other, None).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}
