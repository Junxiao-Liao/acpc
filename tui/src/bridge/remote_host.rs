use std::io::{self, BufRead, IsTerminal};
use std::time::Duration;

use anyhow::{anyhow, ensure};
use reqwest::{Client, RequestBuilder};
use rust_i18n::t;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::sleep;
use url::{Host, Url};
use uuid::Uuid;

use crate::cli::terminal_output::{write_stderr_line, write_stdout_line, write_stdout_text};
use crate::strings::bridge;

#[derive(Deserialize)]
struct VerifyResponse {
    email: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct ProjectItem {
    id: Uuid,
    title: String,
}

#[derive(Deserialize)]
struct ChatItem {
    id: Uuid,
    project_id: Option<Uuid>,
    title: String,
}

const ACTIVE: &[&str] = &["starting", "compacting", "generating", "saving"];
const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(500);

enum CloudCommand<'a> {
    ListProjects,
    ListChats,
    CreateProject { title: &'a str },
    CreateChat { title: &'a str },
    OpenChat { chat_id: &'a str },
    SendPrompt { text: &'a str },
}

#[derive(Deserialize)]
struct Attempt {
    request_id: Uuid,
    status: String,
    #[serde(default)]
    head: i64,
    error: Option<String>,
}

struct OpenChat {
    id: Uuid,
    last_seq: i64,
}

struct CloudHost {
    client: Client,
    origin: String,
    token: String,
}

pub(crate) async fn run_remote_cloud(
    origin: &str,
    existing_token: Option<String>,
) -> anyhow::Result<()> {
    let origin = validate_origin(origin)?;
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()?;
    let token = match existing_token {
        Some(token) if !token.trim().is_empty() => token,
        _ => sign_in_otp(&client, &origin).await?,
    };
    let host = CloudHost {
        client,
        origin,
        token,
    };
    write_stdout_line(&t!(bridge::CLOUD_CONNECTED, origin = host.origin))?;
    let end_key = if cfg!(windows) {
        t!(bridge::CLOUD_END_KEY_ON_WINDOWS)
    } else {
        t!(bridge::CLOUD_END_KEY)
    };
    write_stdout_line(&t!(bridge::CLOUD_COMMANDS_HINT, end_key = end_key))?;
    let mut active_chat = None;
    let stdin = io::stdin();
    let someone_is_typing = stdin.is_terminal();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let command = parse_cloud_command(trimmed);
            if let Err(error) = run_cloud_command(&host, &mut active_chat, command).await {
                if !someone_is_typing || error.is::<io::Error>() {
                    return Err(error);
                }
                write_stderr_line(&t!(bridge::CLOUD_COMMAND_FAILED, error = error));
            }
        }
    }
    Ok(())
}

fn parse_cloud_command(line: &str) -> CloudCommand<'_> {
    if line == "/projects" {
        CloudCommand::ListProjects
    } else if line == "/chats" {
        CloudCommand::ListChats
    } else if let Some(title) = line.strip_prefix("/new-project ") {
        CloudCommand::CreateProject {
            title: title.trim(),
        }
    } else if let Some(title) = line.strip_prefix("/new-chat ") {
        CloudCommand::CreateChat {
            title: title.trim(),
        }
    } else if let Some(chat_id) = line.strip_prefix("/open ") {
        CloudCommand::OpenChat {
            chat_id: chat_id.trim(),
        }
    } else {
        CloudCommand::SendPrompt { text: line }
    }
}

async fn run_cloud_command(
    host: &CloudHost,
    active_chat: &mut Option<OpenChat>,
    command: CloudCommand<'_>,
) -> anyhow::Result<()> {
    match command {
        CloudCommand::ListProjects => host.list_projects().await,
        CloudCommand::ListChats => host.list_chats().await,
        CloudCommand::CreateProject { title } => host.create_project(title).await,
        CloudCommand::CreateChat { title } => {
            *active_chat = Some(host.create_chat(title).await?);
            Ok(())
        }
        CloudCommand::OpenChat { chat_id } => {
            *active_chat = Some(host.open_chat(chat_id).await?);
            Ok(())
        }
        CloudCommand::SendPrompt { text } => match active_chat {
            Some(chat) => host.send_prompt(chat, text).await,
            None => {
                write_stderr_line(&t!(bridge::CLOUD_OPEN_CHAT_FIRST));
                Ok(())
            }
        },
    }
}

impl CloudHost {
    async fn list_projects(&self) -> anyhow::Result<()> {
        let projects: Vec<ProjectItem> = self.get("/api/cloud/projects").await?;
        for project in projects {
            write_stdout_line(&t!(
                bridge::CLOUD_PROJECT_LINE,
                id = project.id,
                title = project.title
            ))?;
        }
        Ok(())
    }

    async fn list_chats(&self) -> anyhow::Result<()> {
        let chats: Vec<ChatItem> = self.get("/api/cloud/chats").await?;
        for chat in chats {
            let project = chat
                .project_id
                .map_or_default(|id| t!(bridge::CLOUD_PROJECT_SUFFIX, id = id).into_owned());
            write_stdout_line(&t!(
                bridge::CLOUD_CHAT_LINE,
                id = chat.id,
                title = chat.title,
                project = project
            ))?;
        }
        Ok(())
    }

    async fn create_project(&self, title: &str) -> anyhow::Result<()> {
        let body = json!({"title":title,"instructions":""});
        let created: ProjectItem = self.post("/api/cloud/projects", &body).await?;
        write_stdout_line(&t!(
            bridge::CLOUD_PROJECT_CREATED,
            id = created.id,
            title = created.title
        ))?;
        Ok(())
    }

    async fn create_chat(&self, title: &str) -> anyhow::Result<OpenChat> {
        let body = json!({"title":title,"project_id":null});
        let created: ChatItem = self.post("/api/cloud/chats", &body).await?;
        write_stdout_line(&t!(
            bridge::CLOUD_CHAT_CREATED,
            id = created.id,
            title = created.title
        ))?;
        Ok(OpenChat {
            id: created.id,
            last_seq: 0,
        })
    }

    async fn open_chat(&self, chat_id: &str) -> anyhow::Result<OpenChat> {
        let id = Uuid::parse_str(chat_id)?;
        let mut chat = OpenChat { id, last_seq: 0 };
        self.show_new_events(&mut chat).await?;
        write_stdout_line(&t!(bridge::CLOUD_CHAT_OPENED, id = chat.id))?;
        Ok(chat)
    }

    async fn send_prompt(&self, chat: &mut OpenChat, text: &str) -> anyhow::Result<()> {
        let path = format!("/api/cloud/chats/{}/prompts", chat.id);
        let body = json!({"text":text,"after_seq":chat.last_seq});
        let accepted: Attempt = self.post(&path, &body).await?;
        let ended = self.follow(chat.id, accepted).await?;
        if ended.head > chat.last_seq {
            return self.show_new_events(chat).await;
        }
        Err(anyhow!(ended.error.unwrap_or(ended.status)))
    }

    async fn show_new_events(&self, chat: &mut OpenChat) -> anyhow::Result<()> {
        loop {
            let path = format!(
                "/api/cloud/chats/{}/events?after_seq={}",
                chat.id, chat.last_seq
            );
            let events: Vec<Value> = self.get(&path).await?;
            if events.is_empty() {
                return Ok(());
            }
            show_cloud_events(chat, &events)?;
        }
    }

    async fn follow(&self, chat: Uuid, mut attempt: Attempt) -> anyhow::Result<Attempt> {
        let path = format!(
            "/api/cloud/chats/{chat}/attempt?request_id={}",
            attempt.request_id
        );
        while ACTIVE.contains(&attempt.status.as_str()) {
            sleep(TIME_BETWEEN_LOOKS).await;
            match self.get(&path).await {
                Ok(now) => attempt = now,
                Err(error) if is_connection_lost(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(attempt)
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let url = format!("{}{path}", self.origin);
        read_cloud_response(self.client.get(url).bearer_auth(&self.token)).await
    }

    async fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> anyhow::Result<T> {
        let url = format!("{}{path}", self.origin);
        read_cloud_response(self.client.post(url).bearer_auth(&self.token).json(body)).await
    }
}

fn is_connection_lost(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .is_some_and(|error| !error.is_decode())
}

async fn read_cloud_response<T: DeserializeOwned>(request: RequestBuilder) -> anyhow::Result<T> {
    let response = request.send().await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_REQUEST_FAILED, status = response.status()).to_string()
    );
    Ok(response.json().await?)
}

pub(crate) fn validate_origin(origin: &str) -> anyhow::Result<String> {
    Url::parse(origin.trim())
        .ok()
        .filter(is_trusted_origin)
        .map(|url| url.origin().ascii_serialization())
        .ok_or_else(|| anyhow!(t!(bridge::CLOUD_INVALID_REMOTE_HOST).to_string()))
}

fn is_trusted_origin(url: &Url) -> bool {
    let protected = match url.scheme() {
        "https" => url.host().is_some(),
        "http" => match url.host() {
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            Some(Host::Domain(name)) => name == "localhost",
            None => false,
        },
        _ => false,
    };
    let origin_only = url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    protected && origin_only
}

async fn sign_in_otp(client: &Client, origin: &str) -> anyhow::Result<String> {
    let email = ask_for_line(&t!(bridge::CLOUD_EMAIL_PROMPT))?;
    ensure!(
        !email.is_empty(),
        t!(bridge::CLOUD_EMAIL_REQUIRED).to_string()
    );
    let response = client
        .post(format!("{origin}/api/auth/otp/request"))
        .json(&json!({"email":email}))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_OTP_REQUEST_FAILED, status = response.status()).to_string()
    );
    let code = ask_for_line(&t!(bridge::CLOUD_CODE_PROMPT))?;
    let response = client
        .post(format!("{origin}/api/auth/otp/verify"))
        .header("x-acpc-client", "native")
        .json(&json!({"email":email,"code":code}))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_OTP_VERIFY_FAILED, status = response.status()).to_string()
    );
    let verified: VerifyResponse = response.json().await?;
    write_stderr_line(&t!(bridge::CLOUD_SIGNED_IN, email = verified.email));
    verified
        .token
        .ok_or_else(|| anyhow!(t!(bridge::CLOUD_NO_NATIVE_JWT).to_string()))
}

fn ask_for_line(prompt: &str) -> io::Result<String> {
    write_stdout_text(prompt)?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(answer.trim().to_owned())
}

fn show_cloud_events(chat: &mut OpenChat, events: &[Value]) -> io::Result<()> {
    for event in events {
        if let Some(seq) = event.get("seq").and_then(Value::as_i64) {
            chat.last_seq = chat.last_seq.max(seq);
        }
        print_cloud_event(event)?;
    }
    Ok(())
}

fn print_cloud_event(event: &Value) -> io::Result<()> {
    match event.get("kind").and_then(Value::as_str) {
        Some("prompt_submitted") => match event.get("text").and_then(Value::as_str) {
            Some(text) => write_stdout_line(format!("> {text}")),
            None => Ok(()),
        },
        Some("agent_update") => match agent_update_text(event) {
            Some(text) => write_stdout_line(text),
            None => Ok(()),
        },
        Some("prompt_failed") => {
            let reason = event.get("reason").and_then(Value::as_str);
            write_stderr_line(&t!(
                bridge::CLOUD_COMMAND_FAILED,
                error = reason.unwrap_or_default()
            ));
            Ok(())
        }
        Some("prompt_cancelled") => write_stdout_line(&t!(bridge::CLOUD_REPLY_STOPPED)),
        _ => Ok(()),
    }
}

fn agent_update_text(event: &Value) -> Option<&str> {
    event.get("update")?.get("content")?.get("text")?.as_str()
}
