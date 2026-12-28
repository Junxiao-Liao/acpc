#![expect(
    clippy::exit,
    clippy::print_stderr,
    clippy::print_stdout,
    reason = "the fixture stands in for the podman command, whose contract is its output streams and exit code"
)]

use std::path::PathBuf;
use std::process::exit;

use serde_json::{Value, json};

const HARNESS: &str = "/opt/harness";
const KNOWN_CONTAINERS: &str = "mock-podman";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    exit(dispatch(&argv));
}

fn dispatch(argv: &[String]) -> i32 {
    let mut rest = argv;
    while let Some((first, tail)) = rest.split_first() {
        if first.starts_with("--") {
            rest = tail;
        } else {
            break;
        }
    }
    let Some((command, args)) = rest.split_first() else {
        eprintln!("mock podman: subcommand missing");
        return 2;
    };
    match command.as_str() {
        "info" => {
            let asks_for_limits = args.iter().any(|arg| arg.contains("CgroupManager"));
            println!(
                "{}",
                if asks_for_limits {
                    "systemd [memory]"
                } else {
                    "true"
                }
            );
            0
        }
        "wait" | "pull" => 0,
        "rm" => remove_container(args),
        "ps" => list_containers(),
        "inspect" => inspect_container(args),
        "image" => {
            println!("sha256:{}", "0".repeat(64));
            0
        }
        "run" => run_container(args),
        other => {
            eprintln!("mock podman: unsupported subcommand {other}");
            2
        }
    }
}

fn known_containers() -> Option<PathBuf> {
    let known = PathBuf::from(std::env::var_os("HOME")?).join(KNOWN_CONTAINERS);
    known.is_dir().then_some(known)
}

fn record_of(name: &str) -> Option<PathBuf> {
    Some(known_containers()?.join(format!("{name}.json")))
}

fn read_record(name: &str) -> Value {
    record_of(name)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

fn remove_container(args: &[String]) -> i32 {
    if let Some(record) = args.last().and_then(|name| record_of(name)) {
        end_process(read_record(name_of(&record)).get("process"));
        let _ = std::fs::remove_file(record.with_extension("oom"));
        let _ = std::fs::remove_file(record);
    }
    0
}

fn name_of(record: &std::path::Path) -> &str {
    let name = record.file_stem();
    name.and_then(|name| name.to_str()).unwrap_or_default()
}

fn end_process(process: Option<&Value>) {
    if let Some(process) = process.and_then(Value::as_u64) {
        for ending in [["pkill", "-P"], ["kill", ""]] {
            let [program, children_of] = ending;
            let options = ["-9", children_of].into_iter().filter(|it| !it.is_empty());
            let _ = std::process::Command::new(program)
                .args(options)
                .arg(process.to_string())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

fn list_containers() -> i32 {
    let entries = known_containers().and_then(|known| std::fs::read_dir(known).ok());
    for entry in entries.into_iter().flatten().flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
            && let Some(name) = path.file_stem().and_then(|name| name.to_str())
        {
            println!("{name} {name}");
        }
    }
    0
}

fn inspect_container(args: &[String]) -> i32 {
    let (Some(format), Some(name)) = (args.get(1), args.last()) else {
        return 2;
    };
    let record = read_record(name);
    if format.contains("OOMKilled") {
        let killed = record_of(name).is_some_and(|path| path.with_extension("oom").exists());
        println!("{killed}");
    } else {
        println!(
            "{}|{}",
            record.get("labels").unwrap_or(&Value::Null),
            record
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default()
        );
    }
    0
}

fn value_after<'a>(args: &'a [String], option: &str) -> Option<&'a String> {
    let place = args.iter().position(|arg| arg == option)?;
    args.get(place + 1)
}

fn remember_container(args: &[String]) -> Option<(String, String)> {
    let record = record_of(value_after(args, "--name")?)?;
    let labels: serde_json::Map<String, Value> = args
        .iter()
        .zip(args.iter().skip(1))
        .filter(|(option, _)| *option == "--label")
        .filter_map(|(_, label)| label.split_once('='))
        .map(|(name, value)| (name.to_owned(), json!(value)))
        .collect();
    let content =
        json!({"labels":labels,"status":"running","process":std::process::id(),"args":args});
    std::fs::write(&record, content.to_string()).ok()?;
    let marker = record.with_extension("oom").display().to_string();
    Some(("MOCK_OUT_OF_MEMORY_MARKER".to_owned(), marker))
}

fn outside_of(args: &[String], path: &str) -> String {
    args.iter()
        .filter_map(|arg| arg.strip_prefix("--volume="))
        .filter_map(|volume| volume.split_once(':'))
        .find_map(|(outside, inside)| {
            let inside = inside.split(':').next()?;
            let rest = path.strip_prefix(inside)?;
            let is_part = rest.is_empty() || (inside == HARNESS && rest.starts_with('/'));
            is_part.then(|| format!("{outside}{rest}"))
        })
        .unwrap_or_else(|| path.to_owned())
}

fn run_container(args: &[String]) -> i32 {
    let Some(entry) = args.iter().position(|arg| arg == "--entrypoint") else {
        eprintln!("mock podman: run without --entrypoint");
        return 2;
    };
    let (Some(executable), Some(image)) = (args.get(entry + 1), args.get(entry + 2)) else {
        eprintln!("mock podman: malformed --entrypoint shape");
        return 2;
    };
    let rest = args.get(entry + 3..).unwrap_or(&[]);
    if let Some(cidfile) = value_after(args, "--cidfile")
        && std::fs::write(cidfile, "a".repeat(64)).is_err()
    {
        eprintln!("mock podman: cidfile write failed");
        return 2;
    }
    let mut environment = Vec::new();
    for token in args.iter().filter_map(|arg| arg.strip_prefix("--env=")) {
        let Some((name, value)) = token.split_once('=') else {
            eprintln!("mock podman: malformed --env token");
            return 2;
        };
        environment.push((name.to_owned(), value.to_owned()));
    }
    environment.push(("MOCK_IMAGE".to_owned(), image.clone()));
    let workspace = args.iter().find(|arg| arg.contains(":/workspace:"));
    let read_only = workspace.is_some_and(|volume| volume.contains(":ro"));
    environment.push(("MOCK_WORKSPACE".to_owned(), outside_of(args, "/workspace")));
    environment.push(("MOCK_HOME".to_owned(), outside_of(args, "/tmp")));
    environment.push(("MOCK_WORKSPACE_READ_ONLY".to_owned(), read_only.to_string()));
    environment.extend(remember_container(args));
    let on_this_machine = |path: &String| outside_of(args, path);
    let rest: Vec<String> = rest.iter().map(on_this_machine).collect();
    replace_process(&on_this_machine(executable), &rest, &environment)
}

#[cfg(unix)]
fn replace_process(executable: &str, args: &[String], environment: &[(String, String)]) -> ! {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(executable);
    command.args(args);
    for (name, value) in environment {
        command.env(name, value);
    }
    let error = command.exec();
    eprintln!("mock podman: exec {executable} failed: {error}");
    exit(2)
}

#[cfg(not(unix))]
fn replace_process(executable: &str, args: &[String], environment: &[(String, String)]) -> ! {
    let mut command = std::process::Command::new(executable);
    command.args(args);
    for (name, value) in environment {
        command.env(name, value);
    }
    match command.status() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("mock podman: spawn {executable} failed: {error}");
            exit(2)
        }
    }
}
