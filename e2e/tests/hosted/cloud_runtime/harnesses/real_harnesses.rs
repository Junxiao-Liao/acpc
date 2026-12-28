use std::io::{Read, Write};

use super::super::provider::Chat;
use super::super::support::*;
use super::boot::{FOR_EVERYBODY, wait_for_harness};

const PDF_FILE: &str = "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf";
const LONGEST_DOWNLOAD: Duration = Duration::from_secs(600);

#[tokio::test]
#[ignore = "downloads the real harnesses and needs rootless Podman"]
async fn real_harnesses_are_downloaded_and_name_their_models() -> anyhow::Result<()> {
    let directory = acpc_e2e::temporary_folder()?;
    let folder =
        acpc_e2e::hosted_support::cloud_runtime::private_folder(&directory.path().join("agents"))?;
    let without_key_check = directory.path().join("harness-list.json");
    let provider = |name: &str, origin: &str| json!({"name":name,"origins":[origin]});
    std::fs::write(
        &without_key_check,
        json!({"providers":{
            "openrouter":provider("OpenRouter", "https://openrouter.ai"),
            "gemini":provider("Gemini", "https://generativelanguage.googleapis.com"),
        }})
        .to_string(),
    )?;
    let settings = directory.path().join("agents.json");
    std::fs::write(
        &settings,
        json!({
            "folder":folder,
            "harnesses":["lh","opencode","agy"],
            "harness_list":without_key_check,
        })
        .to_string(),
    )?;
    let fixture = CloudFixture::open(directory.path()).await?;
    let host = fixture.start(&settings).await?;
    let admin = native_login(&host, ADMIN).await?;
    for provider in ["openrouter", "gemini"] {
        let path = format!("{FOR_EVERYBODY}/keys/{provider}");
        let key = json!({"key":"not-a-real-key"});
        let (status, answer) = host
            .api_json(Method::PUT, &path, &admin, Some(&key))
            .await?;
        ensure!(status.is_success(), "{answer}");
    }
    for harness in ["lh", "opencode", "agy"] {
        let ready = wait_for_harness(&host, &admin, harness, LONGEST_DOWNLOAD).await?;
        let models = ready["models"].as_array().map_or(0, Vec::len);
        ensure!(models > 0, "{harness}: {}", ready["failure"]);
    }
    Ok(())
}

fn answer_of_a_model(request: &str) -> String {
    if request.starts_with("GET ") {
        return json!({"object":"list","data":[{"id":"one","object":"model"}]}).to_string();
    }
    let results: Vec<_> = request.split(r#""role":"tool""#).skip(1).collect();
    let call = |id: &str, name: &str, arguments: Value| json!({"index":0,"id":id,"type":"function","function":{"name":name,"arguments":arguments.to_string()}});
    let delta = match results.as_slice() {
        [] => {
            json!({"role":"assistant","tool_calls":[call("search", "web_search", json!({"query":"Rust programming language"}))]})
        }
        [_] => {
            json!({"role":"assistant","tool_calls":[call("read", "web_fetch", json!({"url":PDF_FILE}))]})
        }
        [search, read, ..] => {
            json!({"role":"assistant","content":format!("searched: {search}\nread: {read}")})
        }
    };
    let finish = if results.len() < 2 {
        "tool_calls"
    } else {
        "stop"
    };
    let chunk = |delta: Value, finish: Value| json!({"id":"answer","object":"chat.completion.chunk","created":0,"model":"one","choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        chunk(delta, Value::Null),
        chunk(json!({}), json!(finish))
    )
}

fn answer_request(connection: &mut std::net::TcpStream) -> std::io::Result<()> {
    let mut received = Vec::new();
    let mut buffer = [0; 16384];
    let request = loop {
        let read = connection.read(&mut buffer)?;
        received.extend_from_slice(buffer.get(..read).unwrap_or_default());
        let text = String::from_utf8_lossy(&received);
        let body_length = text.split_once("\r\n\r\n").map(|(head, _)| {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, length)| length.trim().parse::<usize>().ok());
            head.len() + 4 + length.unwrap_or_default()
        });
        if read == 0 || body_length.is_some_and(|length| received.len() >= length) {
            break text.into_owned();
        }
    };
    let answer = answer_of_a_model(&request);
    let kind = if request.starts_with("GET ") {
        "application/json"
    } else {
        "text/event-stream"
    };
    write!(
        connection,
        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
        answer.len()
    )
}

fn start_model() -> anyhow::Result<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}/v1", listener.local_addr()?);
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            if let Err(error) = connection.and_then(|mut one| answer_request(&mut one)) {
                acpc_e2e::failure_details::show("model", &error.to_string());
            }
        }
    });
    Ok(address)
}

#[tokio::test]
#[ignore = "downloads the real lh, asks real search services and needs rootless Podman"]
async fn real_lh_searches_and_reads_with_an_added_provider() -> anyhow::Result<()> {
    let directory = acpc_e2e::temporary_folder()?;
    let folder =
        acpc_e2e::hosted_support::cloud_runtime::private_folder(&directory.path().join("agents"))?;
    let settings = directory.path().join("agents.json");
    std::fs::write(
        &settings,
        json!({"folder":folder,"harnesses":["lh"]}).to_string(),
    )?;
    if let Some(built) = std::env::var_os("ACPC_LH_BIN") {
        let version = folder.join("harnesses/lh/v999.0.0");
        std::fs::create_dir_all(&version)?;
        std::fs::copy(built, version.join("lh"))?;
    }
    let fixture = CloudFixture::open(directory.path()).await?;
    let host = fixture.start(&settings).await?;
    let admin = native_login(&host, ADMIN).await?;
    let deadline = Instant::now() + LONGEST_DOWNLOAD;
    let typed = json!({"name":"Lab","address":start_model()?,"format":"chat-completions"});
    loop {
        let path = format!("{FOR_EVERYBODY}/providers");
        let (status, answer) = host
            .api_json(Method::POST, &path, &admin, Some(&typed))
            .await?;
        if status.is_success() {
            break;
        }
        ensure!(Instant::now() < deadline, "{status} {answer}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let ready = wait_for_harness(&host, &admin, "lh", LONGEST_DOWNLOAD).await?;
    ensure!(ready["models"][0]["id"] == "lab/one", "{ready}");
    let chat = create_chat(&host, &admin, json!({"title":"search"})).await?;
    let chat = Chat {
        host: &host,
        token: &admin,
        id: id_text(&chat)?,
    };
    let answer = chat.answer_to("look it up").await?;
    ensure!(
        answer.contains("searched: ") && answer.contains("\\\"url\\\":\\\"https://"),
        "{answer}"
    );
    ensure!(answer.contains("**Dummy PDF file**"), "{answer}");
    Ok(())
}
