use std::{
    io::{self, Read, Write},
    process::{Child, Command, Output, Stdio},
    sync::LazyLock,
    thread::{self, JoinHandle},
    time::Instant,
};

use reqwest::{RequestBuilder, StatusCode};
use tokio::io::{AsyncRead, AsyncReadExt};

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

#[expect(
    clippy::print_stderr,
    reason = "the test runner keeps this text and prints it only for a failed test"
)]
pub fn show(title: &str, text: &str) {
    let seconds = STARTED.elapsed().as_secs_f64();
    eprintln!("[{seconds:.3}s] {title}: {}", text.trim_end());
}

pub fn show_bytes(title: &str, bytes: &[u8]) {
    show(title, &String::from_utf8_lossy(bytes));
}

pub fn follow(title: String, mut stream: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut all = Vec::new();
        let mut chunk = vec![0_u8; 8192];
        while let Ok(count @ 1..) = stream.read(&mut chunk) {
            show_bytes(&title, &chunk[..count]);
            all.extend_from_slice(&chunk[..count]);
        }
        all
    })
}

pub async fn follow_async(title: String, stream: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
    let mut all = Vec::new();
    let Some(mut stream) = stream else {
        return all;
    };
    let mut chunk = vec![0_u8; 8192];
    while let Ok(count @ 1..) = stream.read(&mut chunk).await {
        show_bytes(&title, &chunk[..count]);
        all.extend_from_slice(&chunk[..count]);
    }
    all
}

pub trait ShownCommand {
    fn shown_output(&mut self) -> io::Result<Output>;
    fn shown_output_with_input(&mut self, input: &str) -> io::Result<Output>;
}

impl ShownCommand for Command {
    fn shown_output(&mut self) -> io::Result<Output> {
        show("run", &format!("{self:?}"));
        self.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?
            .shown_wait_with_output()
    }

    fn shown_output_with_input(&mut self, input: &str) -> io::Result<Output> {
        show("run", &format!("{self:?} with the input {input:?}"));
        let mut child = self
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes())?;
        }
        child.shown_wait_with_output()
    }
}

pub trait ShownChild {
    fn shown_wait_with_output(self) -> io::Result<Output>;
}

impl ShownChild for Child {
    fn shown_wait_with_output(mut self) -> io::Result<Output> {
        let id = self.id();
        drop(self.stdin.take());
        let stdout = self
            .stdout
            .take()
            .map(|stream| follow(format!("{id} stdout"), stream));
        let stderr = self
            .stderr
            .take()
            .map(|stream| follow(format!("{id} stderr"), stream));
        let status = self.wait()?;
        let whole = |stream: Option<JoinHandle<Vec<u8>>>| {
            stream.map_or_default(|stream| stream.join().unwrap_or_default())
        };
        let output = Output {
            status,
            stdout: whole(stdout),
            stderr: whole(stderr),
        };
        show(&format!("{id} ended"), &status.to_string());
        Ok(output)
    }
}

pub trait ShownAsyncCommand {
    fn shown_output(&mut self) -> impl Future<Output = io::Result<Output>> + Send;
}

impl ShownAsyncCommand for tokio::process::Command {
    async fn shown_output(&mut self) -> io::Result<Output> {
        show("run", &format!("{:?}", self.as_std()));
        self.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?
            .shown_wait_with_output()
            .await
    }
}

pub trait ShownAsyncChild {
    fn shown_wait_with_output(self) -> impl Future<Output = io::Result<Output>> + Send;
}

impl ShownAsyncChild for tokio::process::Child {
    async fn shown_wait_with_output(mut self) -> io::Result<Output> {
        let id = self.id().unwrap_or_default();
        drop(self.stdin.take());
        let (stdout, stderr) = (self.stdout.take(), self.stderr.take());
        let (status, stdout, stderr) = tokio::join!(
            self.wait(),
            follow_async(format!("{id} stdout"), stdout),
            follow_async(format!("{id} stderr"), stderr)
        );
        let status = status?;
        show(&format!("{id} ended"), &status.to_string());
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }
}

pub async fn shown_answer(request: RequestBuilder) -> anyhow::Result<(StatusCode, String)> {
    let (client, request) = request.build_split();
    let request = request?;
    let asked = format!("{} {}", request.method(), request.url());
    let body = request.body().and_then(reqwest::Body::as_bytes);
    show_bytes(&format!("asked {asked}"), body.unwrap_or_default());
    let response = client.execute(request).await?;
    let status = response.status();
    let text = response.text().await?;
    show(&format!("answer {status} to {asked}"), &text);
    Ok((status, text))
}
