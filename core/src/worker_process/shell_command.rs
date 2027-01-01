use anyhow::{anyhow, bail};
use clap::{Args, Parser, Subcommand};
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::strings::{
    BOARD_GIVEN_TWICE, DELEGATE_ACTION_INVALID, DELEGATE_JSON_SHAPE, LABEL_REQUIRES_TASK,
    MALFORMED_DELEGATE_JSON, MALFORMED_RESEARCH_JSON, MALFORMED_REVIEW_JSON,
    RESUME_FLAGS_REQUIRE_JSON, SOCKET_NOT_CONFIGURED, TOKEN_NOT_CONFIGURED, USAGE,
};
use crate::orchestration::{WorkerInvocation, invoke_subagent_once};

#[derive(Parser)]
#[command(name = "acpc-worker")]
struct WorkerCli {
    #[command(subcommand)]
    command: WorkerCommand,
}

#[derive(Subcommand)]
enum WorkerCommand {
    Delegate(DelegateArgs),
    Message(MessageArgs),
    Cancel(CancelArgs),
    #[command(name = "resolve-review", alias = "resolve_review")]
    ResolveReview(ResolveReviewArgs),
    #[command(name = "set-plan", alias = "set_plan")]
    SetPlan(ResearchArgs),
    #[command(name = "save-passage", alias = "save_passage")]
    SavePassage(ResearchArgs),
    Post(PostArgs),
    #[command(name = "read-board", alias = "read_board")]
    ReadBoard(ReadBoardArgs),
}

#[derive(Args)]
struct DelegateArgs {
    #[arg(long)]
    label: Option<String>,
    #[arg(long)]
    task: Option<String>,
    #[arg(long)]
    candidate: Option<String>,
    #[arg(long = "tasks-json")]
    tasks_json: Option<String>,
    #[arg(long = "resume-handle")]
    resume_handle: Option<String>,
    #[arg(long = "timeout-secs")]
    timeout_secs: Option<u64>,
    #[arg(long = "native-resume", hide = true)]
    _native_resume: bool,
    #[arg(long = "no-native-resume", hide = true)]
    _no_native_resume: bool,
    #[arg(long = "allowed-tools", value_delimiter = ',')]
    allowed_tools: Option<Vec<String>>,
    #[arg(long = "denied-tools", value_delimiter = ',')]
    denied_tools: Option<Vec<String>>,
    #[arg(long)]
    board: Option<String>,
    #[arg(long = "stdin")]
    use_stdin: bool,
    #[arg(num_args = 0..)]
    positional: Vec<String>,
}

#[derive(Args)]
struct MessageArgs {
    handle: String,
    message: String,
}

#[derive(Args)]
struct CancelArgs {
    handle: String,
}

#[derive(Args)]
struct ResolveReviewArgs {
    #[arg(long = "stdin")]
    use_stdin: bool,
    ticket: String,
    response_json: Option<String>,
}

#[derive(Args)]
struct ResearchArgs {
    json: String,
}

#[derive(Args)]
struct PostArgs {
    text: String,
    #[arg(long, value_delimiter = ',')]
    to: Option<Vec<String>>,
}

#[derive(Args)]
struct ReadBoardArgs {
    #[arg(long)]
    after: Option<u64>,
}

pub(super) fn is_valid(arguments: &[String]) -> bool {
    let argv = std::iter::once("acpc-worker").chain(arguments.iter().map(String::as_str));
    match WorkerCli::try_parse_from(argv).map(|parsed| parsed.command) {
        Ok(WorkerCommand::Delegate(arguments)) => validate_delegate_arguments(&arguments).is_ok(),
        Ok(
            WorkerCommand::Message(_)
            | WorkerCommand::Cancel(_)
            | WorkerCommand::SetPlan(_)
            | WorkerCommand::SavePassage(_)
            | WorkerCommand::Post(_)
            | WorkerCommand::ReadBoard(_),
        ) => true,
        Ok(WorkerCommand::ResolveReview(arguments)) => {
            arguments.use_stdin != arguments.response_json.is_some()
        }
        Err(_) => false,
    }
}

pub(super) fn control_socket() -> anyhow::Result<String> {
    std::env::var("ACPC_SUBAGENT_SOCK").map_err(|_| anyhow!(t!(SOCKET_NOT_CONFIGURED).to_string()))
}

pub(super) async fn run_shell_command(arguments: &[String]) -> anyhow::Result<()> {
    if std::env::var("ACPC_SUBAGENT_TOKEN").is_err() {
        bail!(t!(TOKEN_NOT_CONFIGURED).to_string());
    }
    let endpoint = control_socket()?;
    let argv = std::iter::once("acpc-worker").chain(arguments.iter().map(String::as_str));
    let parsed = WorkerCli::try_parse_from(argv).map_err(|error| anyhow!(error.to_string()))?;
    let invocation = match parsed.command {
        WorkerCommand::Delegate(arguments) => delegate_invocation(arguments)?,
        WorkerCommand::Message(arguments) => message_invocation(&arguments)?,
        WorkerCommand::Cancel(arguments) => cancel_invocation(&arguments)?,
        WorkerCommand::ResolveReview(arguments) => resolve_review_invocation(arguments)?,
        WorkerCommand::SetPlan(arguments) => research_invocation("set_plan", &arguments)?,
        WorkerCommand::SavePassage(arguments) => research_invocation("save_passage", &arguments)?,
        WorkerCommand::Post(arguments) => post_invocation(arguments)?,
        WorkerCommand::ReadBoard(arguments) => read_board_invocation(&arguments)?,
    };
    match invoke_subagent_once(&endpoint, &invocation).await {
        Ok(result) => {
            let mut stdout = tokio::io::stdout();
            stdout.write_all(format!("{result}\n").as_bytes()).await?;
            stdout.flush().await?;
            Ok(())
        }
        Err(error) => bail!(error.to_string()),
    }
}

fn delegate_invocation(arguments: DelegateArgs) -> anyhow::Result<WorkerInvocation> {
    validate_delegate_arguments(&arguments)?;
    let arguments = delegate_json_value(arguments)?;
    parse_worker_operation("delegate", &arguments)
}

fn validate_delegate_arguments(arguments: &DelegateArgs) -> anyhow::Result<()> {
    let usage = || t!(USAGE).to_string();
    let json_input = arguments.tasks_json.is_some() || arguments.use_stdin;
    if arguments.use_stdin
        && (arguments.task.is_some()
            || arguments.tasks_json.is_some()
            || !arguments.positional.is_empty())
    {
        bail!(usage());
    }
    if arguments.tasks_json.is_some() && arguments.label.is_some() {
        bail!(t!(LABEL_REQUIRES_TASK).to_string());
    }
    if json_input
        && (arguments.candidate.is_some()
            || arguments.resume_handle.is_some()
            || arguments.timeout_secs.is_some()
            || arguments.allowed_tools.is_some()
            || arguments.denied_tools.is_some())
    {
        bail!(t!(RESUME_FLAGS_REQUIRE_JSON).to_string());
    }
    if json_input {
        return Ok(());
    }
    match (
        arguments.task.as_ref(),
        arguments.positional.is_empty(),
        arguments.resume_handle.as_ref(),
    ) {
        (Some(_), true, _) | (None, false, _) | (None, true, Some(_)) => Ok(()),
        _ => bail!(usage()),
    }
}

fn delegate_json_value(arguments: DelegateArgs) -> anyhow::Result<Value> {
    if let Some(raw) = arguments.tasks_json {
        return with_board(delegate_json_arguments(&raw)?, arguments.board);
    }
    if arguments.use_stdin {
        let mut value = delegate_json_arguments(&read_stdin()?)?;
        if let (Some(label), Value::Object(object)) = (arguments.label.as_ref(), &mut value) {
            if object.contains_key("tasks") {
                bail!(t!(LABEL_REQUIRES_TASK).to_string());
            }
            object
                .entry("label".to_owned())
                .or_insert_with(|| Value::String(label.clone()));
        }
        return with_board(value, arguments.board);
    }
    let task = if let Some(task) = arguments.task {
        Some(task)
    } else if !arguments.positional.is_empty() {
        Some(arguments.positional.join(" "))
    } else {
        None
    };
    let mut object = serde_json::Map::new();
    if let Some(label) = arguments.label {
        object.insert("label".to_owned(), Value::String(label));
    }
    if let Some(task) = task {
        object.insert("task".to_owned(), Value::String(task));
    }
    if let Some(candidate) = arguments.candidate {
        object.insert("candidate".to_owned(), Value::String(candidate));
    }
    if let Some(handle) = arguments.resume_handle {
        object.insert("resume_handle".to_owned(), Value::String(handle));
    }
    if let Some(timeout) = arguments.timeout_secs {
        object.insert("timeout_secs".to_owned(), json!(timeout));
    }
    for (name, tools) in [
        ("allowed_tools", arguments.allowed_tools),
        ("denied_tools", arguments.denied_tools),
    ] {
        if let Some(tools) = tools {
            object.insert(name.to_owned(), json!(tools));
        }
    }
    let mut wrapper = serde_json::Map::new();
    if let Some(board) = arguments.board {
        wrapper.insert("board".to_owned(), Value::String(board));
    }
    wrapper.insert(
        "tasks".to_owned(),
        Value::Array(vec![Value::Object(object)]),
    );
    Ok(Value::Object(wrapper))
}

fn with_board(mut value: Value, board: Option<String>) -> anyhow::Result<Value> {
    if let (Some(board), Value::Object(object)) = (board, &mut value)
        && object.insert("board".to_owned(), json!(board)).is_some()
    {
        bail!(t!(BOARD_GIVEN_TWICE).to_string());
    }
    Ok(value)
}

fn message_invocation(arguments: &MessageArgs) -> anyhow::Result<WorkerInvocation> {
    parse_worker_operation(
        "message",
        &json!({"handle": arguments.handle, "message": arguments.message}),
    )
}

fn post_invocation(arguments: PostArgs) -> anyhow::Result<WorkerInvocation> {
    let mut object = serde_json::Map::from_iter([("text".to_owned(), json!(arguments.text))]);
    if let Some(to) = arguments.to {
        object.insert("to".to_owned(), json!(to));
    }
    parse_worker_operation("post", &Value::Object(object))
}

fn read_board_invocation(arguments: &ReadBoardArgs) -> anyhow::Result<WorkerInvocation> {
    let object = arguments
        .after
        .map(|after| ("after".to_owned(), json!(after)))
        .into_iter()
        .collect();
    parse_worker_operation("read_board", &Value::Object(object))
}

fn cancel_invocation(arguments: &CancelArgs) -> anyhow::Result<WorkerInvocation> {
    parse_worker_operation("cancel", &json!({"handle": arguments.handle}))
}

fn resolve_review_invocation(arguments: ResolveReviewArgs) -> anyhow::Result<WorkerInvocation> {
    let usage = || t!(USAGE).to_string();
    let raw = if arguments.use_stdin {
        if arguments.response_json.is_some() {
            bail!(usage());
        }
        read_stdin()?
    } else {
        match arguments.response_json {
            Some(raw) => raw,
            None => bail!(usage()),
        }
    };
    let response = serde_json::from_str::<Value>(&raw)
        .map_err(|_| anyhow!(t!(MALFORMED_REVIEW_JSON).to_string()))?;
    parse_worker_operation(
        "resolve_review",
        &json!({"ticket": arguments.ticket, "response": response}),
    )
}

fn research_invocation(
    operation: &str,
    arguments: &ResearchArgs,
) -> anyhow::Result<WorkerInvocation> {
    let arguments = serde_json::from_str::<Value>(&arguments.json)
        .map_err(|_| anyhow!(t!(MALFORMED_RESEARCH_JSON).to_string()))?;
    parse_worker_operation(operation, &arguments)
}

fn read_stdin() -> anyhow::Result<String> {
    let mut buffer = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer)?;
    Ok(buffer.trim_end().to_owned())
}

fn parse_worker_operation(operation: &str, arguments: &Value) -> anyhow::Result<WorkerInvocation> {
    acpc_protocol::orchestration::parse_delegation_operation(operation, arguments)
        .map(WorkerInvocation::from)
        .map_err(|error| anyhow!(error))
}

fn delegate_json_arguments(raw: &str) -> anyhow::Result<Value> {
    let value = serde_json::from_str::<Value>(raw)
        .map_err(|_| anyhow!(t!(MALFORMED_DELEGATE_JSON).to_string()))?;
    match value {
        Value::Array(tasks) => Ok(json!({"tasks": tasks})),
        Value::Object(mut object) => {
            if let Some(action) = object.remove("action")
                && action.as_str() != Some("delegate")
            {
                bail!(t!(DELEGATE_ACTION_INVALID).to_string());
            }
            Ok(Value::Object(object))
        }
        _ => bail!(t!(DELEGATE_JSON_SHAPE).to_string()),
    }
}
