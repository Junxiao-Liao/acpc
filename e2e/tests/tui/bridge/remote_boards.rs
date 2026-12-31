use acpc_e2e::bridge_host::FakeBridgeHost;

use crate::boards::support::*;

#[tokio::test]
async fn a_remote_page_reads_the_board_and_posts_to_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let alpha = vec![
        post("the port is 4000", &[]),
        wait_file(&world.path("alpha-ends")),
        text("alpha report"),
        finish(),
    ];
    seed_swarm(&world, vec![("alpha", alpha)]);
    let host = FakeBridgeHost::bind().await?;
    let remote = ["--remote-control", &host.origin];
    let options = [&WITH_WORKERS[..], &remote, &["--remote-control-token", "t"]].concat();
    let pty = open_tui(&world, (120, 36), &options).await?;
    let mut work = host.register_work().await?;
    let offered = &work.registration["capabilities"];
    assert!(
        offered
            .as_array()
            .is_some_and(|all| all.contains(&json!("swarm"))),
        "{offered}"
    );

    let refused = work
        .request(json!({"type":"submit_prompt","text":"/swarm"}))
        .await?;
    assert_eq!(refused["ok"], false, "{refused}");
    let sent = work
        .request(json!({"type":"submit_prompt","text":"/swarm find the port"}))
        .await?;
    assert_eq!(sent["ok"], true, "{sent}");
    work.wait_for("the first post", |message| {
        message["event"]["update"]["text"] == "the port is 4000"
    })
    .await?;
    let listed = work.request(json!({"type":"list_boards"})).await?;
    assert_eq!(listed["payload"][0]["name"], "swarm", "{listed}");
    let asked = json!({"type":"post_to_board","board":"swarm","text":"use port 5000"});
    let posted = work.request(asked).await?;
    assert_eq!(posted["payload"]["number"], 2, "{posted}");
    wait_screen(&pty, "2 posts", 10).await?;
    let read = work
        .request(json!({"type":"read_board","board":"swarm","after":1}))
        .await?;
    assert_eq!(read["payload"]["posts"][0]["from"], "user", "{read}");
    signal(&world, "alpha-ends")?;
    close(&world, pty).await
}
