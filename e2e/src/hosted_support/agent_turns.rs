use std::io::{BufRead, Write};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

pub const HELD_TURN: &str = "held turn ";
pub const WRITE_UNTIL_STOPPED: &str = "write until stopped";
pub const BREAK_IN_THE_MIDDLE: &str = "break in the middle";
pub const HUNDRED_TOOL_CALLS: &str = "hundred tool calls";
pub const LONG_ANSWER: &str = "long answer";
pub const HALF_AN_ANSWER: &str = "half an answer";
pub const FILL_THE_FOLDER: &str = "fill the folder";
pub const FILL_AND_WAIT: &str = "fill and wait";
pub const RESEARCH_QUESTION: &str = "where does the tower stand";
pub const RESEARCH_GOES_ON: &str = "research-goes-on";
pub const RESEARCH_REPORT: &str = "The tower stands in Paris [p1].";

const PASSAGE_SAVED: &str = "\"saved\":1";
const FILE_BYTES: usize = 11 * 1024 * 1024;
const LONGEST_HOLD: Duration = Duration::from_secs(50);

pub struct Turn<'a> {
    pub session: &'a Value,
    pub message: &'a str,
    pub fixture: &'a Path,
}

impl Turn<'_> {
    pub fn play(&self, input: &mut impl BufRead) -> Option<&'static str> {
        if let Some(name) = self.message.strip_prefix(HELD_TURN) {
            wait_for_file(&self.fixture.join(name));
            self.say("held answer");
            return Some("end_turn");
        }
        if self.message.starts_with("Check these statements.") {
            self.say("1 yes");
            return Some("end_turn");
        }
        if self
            .message
            .starts_with("Continue an earlier research run.")
        {
            self.say(&format!("# The tower again\n\n{RESEARCH_REPORT}"));
            return Some("end_turn");
        }
        if self.message.contains(PASSAGE_SAVED) {
            wait_for_file(&self.fixture.join(RESEARCH_GOES_ON));
            self.say(&format!("# The tower\n\n{RESEARCH_REPORT}"));
            return Some("end_turn");
        }
        match self.message {
            RESEARCH_QUESTION => {
                self.save_a_passage();
                Some("end_turn")
            }
            WRITE_UNTIL_STOPPED => {
                self.start_half_an_answer();
                wait_for_cancellation(input);
                Some("cancelled")
            }
            FILL_THE_FOLDER => {
                self.say(if fill_the_folder(FILE_BYTES) {
                    "saved"
                } else {
                    "read only"
                });
                Some("end_turn")
            }
            FILL_AND_WAIT => {
                fill_the_folder(2 * FILE_BYTES);
                wait_for_cancellation(input);
                Some("cancelled")
            }
            BREAK_IN_THE_MIDDLE => {
                self.start_half_an_answer();
                None
            }
            HUNDRED_TOOL_CALLS => {
                (0..100).for_each(|call| self.call_tool(call));
                self.say("hundred done");
                Some("end_turn")
            }
            LONG_ANSWER => {
                for line in 0..1500 {
                    self.say(&format!("line {line} {}\n", "x".repeat(90)));
                }
                Some("end_turn")
            }
            _ => None,
        }
    }

    fn say(&self, text: &str) {
        self.update(&json!({
            "sessionUpdate":"agent_message_chunk",
            "messageId":"long-turn",
            "content":{"type":"text","text":text}
        }));
    }

    fn save_a_passage(&self) {
        let page = "https://example.com/tower";
        let excerpt = "The tower stands in Paris.";
        self.update(&json!({
            "sessionUpdate":"tool_call",
            "toolCallId":"open-page",
            "title":"open the page",
            "kind":"fetch",
            "status":"completed",
            "rawInput":{"url":page},
            "content":[{"type":"content","content":{"type":"text","text":excerpt}}]
        }));
        let actions = json!({"actions":[
            {"action":"set_plan","questions":[{"text":"Where is it?","state":"open"}]},
            {"action":"save_passage","url":page,"title":"The tower","excerpt":excerpt},
        ]});
        self.say(&format!("```acpc-delegate\n{actions}\n```"));
    }

    fn start_half_an_answer(&self) {
        self.update(&json!({
            "sessionUpdate":"tool_call",
            "toolCallId":"open-call",
            "title":"look around",
            "status":"in_progress"
        }));
        self.say(HALF_AN_ANSWER);
    }

    fn call_tool(&self, call: usize) {
        let id = format!("call-{call}");
        self.update(&json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":format!("edit file {call}"),
            "status":"pending",
            "content":[{"type":"diff","path":"notes.txt","oldText":"a","newText":"b"}]
        }));
        for step in 0..5 {
            self.update(&json!({
                "sessionUpdate":"tool_call_content_chunk",
                "toolCallId":id,
                "content":{"type":"text","text":format!("step {step};")}
            }));
        }
        self.update(&json!({
            "sessionUpdate":"tool_call_update",
            "toolCallId":id,
            "title":null,
            "status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":format!("result {call}")}}]
        }));
        self.update(&json!({"sessionUpdate":"usage_update","used":call,"size":1000}));
    }

    fn update(&self, update: &Value) {
        notify(self.session, update);
    }
}

fn fill_the_folder(bytes: usize) -> bool {
    if std::env::var("MOCK_WORKSPACE_READ_ONLY").is_ok_and(|answer| answer == "true") {
        return false;
    }
    let folder = std::env::var_os("MOCK_WORKSPACE").unwrap_or_default();
    std::fs::write(Path::new(&folder).join("notes.bin"), vec![1; bytes]).is_ok()
}

fn wait_for_file(path: &Path) {
    let started = std::time::Instant::now();
    while !path.exists() && started.elapsed() < LONGEST_HOLD {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_cancellation(input: &mut impl BufRead) {
    let mut line = String::new();
    while !line.contains("session/cancel") {
        line.clear();
        if !matches!(input.read_line(&mut line), Ok(read) if read > 0) {
            return;
        }
    }
}

pub fn notify(session: &Value, update: &Value) {
    write(&json!({
        "jsonrpc":"2.0",
        "method":"session/update",
        "params":{"sessionId":session,"update":update}
    }));
}

pub fn write(message: &Value) {
    let Ok(encoded) = serde_json::to_string(message) else {
        return;
    };
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let _ = output.write_all(encoded.as_bytes());
    let _ = output.write_all(b"\n");
    let _ = output.flush();
}
