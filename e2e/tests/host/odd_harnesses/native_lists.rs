use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl};
use acpc_e2e::fake_acp_spec::{ListPage, NativeSessionSpec, Scenario};

fn page(expected: Option<&str>, ids: &[&str], next: &str) -> ListPage {
    ListPage {
        expect_cursor: expected.map(str::to_owned),
        sessions: ids
            .iter()
            .map(|id| NativeSessionSpec {
                session_id: (*id).to_owned(),
                cwd: (*id == "homeless").then(|| "somewhere".to_owned()),
                title: None,
            })
            .collect(),
        next_cursor: Some(next.to_owned()),
    }
}

async fn listed(pages: Vec<ListPage>) -> (Vec<String>, String) {
    let world = AcpcWorld::new();
    let mut scenario = Scenario::v1();
    scenario.capabilities.list = true;
    scenario.list_pages = pages;
    world.seed_fake_harness("odd", &scenario);
    let completed = world.run(&["--harness", "odd", "--list-native"], 15).await;
    assert!(completed.success(), "{completed:?}");
    let ids = parse_jsonl(&completed.stdout)
        .iter()
        .filter_map(|row| row["sessionId"].as_str().map(str::to_owned))
        .collect();
    (ids, completed.stderr)
}

#[tokio::test]
async fn a_faulty_native_list_shows_what_can_be_used() {
    let pages = vec![
        page(None, &["first", "", "homeless"], "more"),
        page(Some("more"), &["second"], "more"),
    ];
    let (ids, stderr) = listed(pages).await;
    assert_eq!(ids, ["first", "second"]);
    assert_eq!(
        stderr,
        "Left out without an ID or a folder: 2\nThe list ends here: the harness repeats itself\n"
    );
}

#[tokio::test]
async fn an_empty_cursor_ends_a_native_list() {
    let (ids, stderr) = listed(vec![page(None, &["only"], "")]).await;
    assert_eq!(ids, ["only"]);
    assert_eq!(stderr, "");
}
