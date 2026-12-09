import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

from stdio import executable_path, session_id_from_stderr

TURNS = (
    ("acpc fixture first prompt", "first fixture reply"),
    ("acpc fixture resumed prompt", "second fixture reply"),
)


def response_stream(index, text):
    response_id = f"resp_fixture_{index}"
    item = {"type": "message", "role": "assistant", "id": f"msg_fixture_{index}"}
    events = [
        {"type": "response.created", "response": {"id": response_id}},
        {"type": "response.output_item.added", "item": {**item, "content": []}},
        {"type": "response.output_text.delta", "delta": text, "item_id": item["id"],
         "output_index": 0, "content_index": 0},
        {"type": "response.output_item.done", "item": {
            **item, "content": [{"type": "output_text", "text": text}],
        }},
        {"type": "response.completed", "response": {"id": response_id, "usage": {
            "input_tokens": 0, "input_tokens_details": None, "output_tokens": 0,
            "output_tokens_details": None, "total_tokens": 0,
        }}},
    ]
    return "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events).encode()


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.errors.append(f"unexpected GET {self.path}")
        self.send_error(400)

    def do_POST(self):
        index = self.server.requests
        self.server.requests += 1
        if self.path != "/v1/responses" or index >= len(TURNS):
            self.server.errors.append(f"unexpected POST {self.path} (request {index + 1})")
            self.send_error(400)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            self.server.errors.append("provider received invalid JSON")
            self.send_error(400)
            return
        prompt, reply = TURNS[index]
        if not any(block.get("type") == "input_text" and block.get("text") == prompt
                   for item in payload.get("input", []) if item.get("role") == "user"
                   for block in item.get("content", [])):
            self.server.errors.append(f"provider did not receive expected prompt {prompt!r}")
            self.send_error(400)
            return
        body = response_stream(index, reply)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def run_acpc(codex, root, server):
    home = root / "home"
    home.mkdir()
    codex_home = root / "codex"
    codex_home.mkdir()
    workspace = root / "workspace"
    workspace.mkdir()
    (codex_home / "config.toml").write_text(f'''model = "gpt-5.4"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "read-only"
web_search = "disabled"
check_for_update_on_startup = false

[analytics]
enabled = false

[model_providers.fixture]
name = "Fixture"
base_url = "http://127.0.0.1:{server.server_port}/v1"
wire_api = "responses"
''', encoding="utf-8")
    env = {"PATH": os.environ["PATH"], "HOME": str(home)}
    subprocess.run(["git", "init", "-q"], cwd=workspace, env=env, check=True)
    data = root / "data"
    registry = root / "registry.json"
    registry.write_text(json.dumps({"harnesses": {"codex": {
        "transport": "stdio", "command": str(codex), "args": [],
        "env": {"HOME": str(home), "CODEX_HOME": str(codex_home)},
    }}}), encoding="utf-8")

    def acpc(*arguments):
        completed = subprocess.run([str(executable_path()), "--data-dir", str(data), *arguments],
                                   cwd=workspace, env=env, capture_output=True, text=True, timeout=45)
        assert completed.returncode == 0, (arguments, completed.stdout, completed.stderr, server.errors)
        return completed

    def events(logical_id):
        return [json.loads(line) for line in acpc("--replay", logical_id).stdout.splitlines()]

    launch = ["--registry", str(registry), "--harness", "codex", "--cwd", str(workspace)]
    first_prompt, first_reply = TURNS[0]
    opened = acpc(*launch, "--prompt", first_prompt)
    assert opened.stdout == first_reply, opened.stdout
    logical_id = session_id_from_stderr(opened.stderr)
    assert logical_id is not None, opened.stderr
    first = events(logical_id)
    bindings = [event for event in first if event["kind"] == "harness_bound"]
    assert len(bindings) == 1 and bindings[0]["harness_id"] == "codex", bindings
    assert sum(event["kind"] == "prompt_finished" for event in first) == 1, first
    native_id = bindings[0]["native_session_id"]
    listing = [json.loads(line) for line in acpc(*launch, "--list-native").stdout.splitlines()]
    assert any(row["sessionId"] == native_id and row["cwd"] == str(workspace) for row in listing), listing

    second_prompt, second_reply = TURNS[1]
    resumed = acpc("--registry", str(registry), "--resume", logical_id, "--prompt", second_prompt)
    assert resumed.stdout == second_reply, resumed.stdout
    replayed = events(logical_id)
    assert replayed[:len(first)] == first, replayed
    assert sum(event["kind"] == "harness_bound" for event in replayed) == 1, replayed
    assert sum(event["kind"] == "prompt_finished" for event in replayed) == 2, replayed
    chunks = [event["update"]["content"]["text"] for event in replayed if event["kind"] == "agent_update"
              and event["update"].get("sessionUpdate") == "agent_message_chunk"]
    assert "".join(chunks) == first_reply + second_reply, chunks


def check(codex):
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        server.requests = 0
        server.errors = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            run_acpc(codex, Path(temp).resolve(), server)
        finally:
            server.shutdown()
            thread.join(timeout=5)
        assert server.requests == len(TURNS) and not server.errors, (server.requests, server.errors)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
