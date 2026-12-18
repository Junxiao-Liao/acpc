import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

from released_codex_orchestration import ROOT_TASK, decide, verify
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


def function_call_stream(index, worker, task):
    response_id = f"resp_fixture_{index}"
    arguments = json.dumps({"worker": worker, "task": task}, separators=(",", ":"))
    events = [
        {"type": "response.created", "response": {"id": response_id}},
        {"type": "response.output_item.done", "item": {
            "type": "function_call",
            "call_id": f"call_fixture_{index}",
            "namespace": "mcp__acpc_subagents",
            "name": "spawn_subagent",
            "arguments": arguments,
        }},
        {"type": "response.completed", "response": {"id": response_id, "usage": {
            "input_tokens": 0, "input_tokens_details": None, "output_tokens": 0,
            "output_tokens_details": None, "total_tokens": 0,
        }}},
    ]
    return "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events).encode()


def reply_stream(index, reply):
    if isinstance(reply, dict) and "mcp_spawn" in reply:
        spawn = reply["mcp_spawn"]
        return function_call_stream(index, spawn["worker"], spawn["task"])
    return response_stream(index, reply)


def payload_strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for item in value:
            yield from payload_strings(item)
    elif isinstance(value, dict):
        for item in value.values():
            yield from payload_strings(item)


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.errors.append(f"unexpected GET {self.path}")
        self.send_error(400)

    def do_POST(self):
        index = self.server.requests
        self.server.requests += 1
        if self.path != "/v1/responses" or index >= len(self.server.turns):
            self.server.errors.append(f"unexpected POST {self.path} (request {index + 1})")
            self.send_error(400)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            self.server.errors.append("provider received invalid JSON")
            self.send_error(400)
            return
        needles, reply = self.server.turns[index]
        haystack = "\n".join(payload_strings(payload))
        if not all(needle in haystack for needle in needles):
            self.server.errors.append(f"provider turn {index + 1} did not receive {needles!r}")
            self.send_error(400)
            return
        if self.server.before_reply is not None and not self.server.before_reply():
            self.server.errors.append("provider reply gate timed out")
            self.send_error(503)
            return
        body = reply_stream(index, reply)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def mcp_call_stream(index, name, arguments):
    response_id = f"resp_fixture_{index}"
    encoded = json.dumps(arguments, separators=(",", ":"))
    events = [
        {"type": "response.created", "response": {"id": response_id}},
        {"type": "response.output_item.done", "item": {
            "type": "function_call",
            "call_id": f"call_fixture_{index}",
            "namespace": "mcp__acpc_subagents",
            "name": name,
            "arguments": encoded,
        }},
        {"type": "response.completed", "response": {"id": response_id, "usage": {
            "input_tokens": 0, "input_tokens_details": None, "output_tokens": 0,
            "output_tokens_details": None, "total_tokens": 0,
        }}},
    ]
    return "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events).encode()


class MachineProvider(Provider):
    def do_POST(self):
        if self.path != "/v1/responses":
            self.server.errors.append(f"unexpected POST {self.path}")
            self.send_error(400)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            self.server.errors.append("provider received invalid JSON")
            self.send_error(400)
            return
        index = self.server.requests
        self.server.requests += 1
        inputs = payload.get("input", [])
        last = inputs[-1] if inputs else {}
        full_text = "\n".join(payload_strings(payload))
        if last.get("type") == "function_call_output":
            last_kind = "tool_output"
            last_text = str(last.get("output", ""))
        else:
            last_kind = "message"
            last_text = str(last.get("content", ""))
        decision = decide(full_text, last_kind, last_text, self.server.tier, "mcp")
        kind = decision[0]
        if kind == "error":
            self.server.errors.append(f"machine request {index + 1}: {decision[1]}")
            self.send_error(400)
            return
        if kind == "spawn":
            body = mcp_call_stream(index, "spawn_subagent", {"worker": decision[1], "task": decision[2]})
        elif kind == "await":
            body = mcp_call_stream(index, "await_subagent", {"handle": decision[1]})
        elif kind == "text":
            body = response_stream(index, decision[1])
        else:
            self.server.errors.append(f"machine request {index + 1}: unsupported decision {kind}")
            self.send_error(400)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def prepare(codex, root, server):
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
    from local_db import seed_harness
    for name in ("codex", "lead", "middle", "worker"):
        seed_harness(
            executable_path(),
            data,
            name,
            codex,
            args=[],
            env={"HOME": str(home), "CODEX_HOME": str(codex_home)},
            default=(name == "codex"),
        )

    def acpc(*arguments):
        completed = subprocess.run([str(executable_path()), "--data-dir", str(data), *arguments],
                                   cwd=workspace, env=env, capture_output=True, text=True, timeout=45)
        assert completed.returncode == 0, (arguments, completed.stdout, completed.stderr, server.errors)
        return completed

    def events(logical_id):
        return [json.loads(line) for line in acpc("--replay", logical_id).stdout.splitlines()]

    return acpc, events, workspace, data, env


def run_acpc(codex, root, server):
    acpc, events, workspace, _, _ = prepare(codex, root, server)
    launch = ["--harness", "codex", "--cwd", str(workspace)]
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
    resumed = acpc("--resume", logical_id, "--prompt", second_prompt)
    assert resumed.stdout == second_reply, resumed.stdout
    replayed = events(logical_id)
    assert replayed[:len(first)] == first, replayed
    assert sum(event["kind"] == "harness_bound" for event in replayed) == 1, replayed
    assert sum(event["kind"] == "prompt_finished" for event in replayed) == 2, replayed
    chunks = [event["update"]["content"]["text"] for event in replayed if event["kind"] == "agent_update"
              and event["update"].get("sessionUpdate") == "agent_message_chunk"]
    assert "".join(chunks) == first_reply + second_reply, chunks


def run_orchestration(codex, root, server, tier):
    acpc, events, workspace, _, _ = prepare(codex, root, server)
    command = ["--harness", "lead", "--cwd", str(workspace),
               "--prompt", ROOT_TASK, "--worker", "worker", "--allow-automated-workers"]
    if tier == 3:
        command.extend(["--middle", "middle"])
    completed = acpc(*command)
    logical_id = session_id_from_stderr(completed.stderr)
    assert logical_id is not None, completed.stderr
    verify(tier, completed.stdout, events(logical_id))


def with_provider(codex, script, scenario, handler=Provider):
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        server.turns = script
        server.before_reply = None
        server.requests = 0
        server.errors = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            scenario(codex, Path(temp).resolve(), server)
        finally:
            server.shutdown()
            thread.join(timeout=5)
        if script:
            assert server.requests == len(script), (server.requests, server.errors)
        assert not server.errors, server.errors


def check(codex):
    with_provider(codex, [((prompt,), reply) for prompt, reply in TURNS], run_acpc)
    for tier in (2, 3):
        def scenario(binary, root, server, tier=tier):
            server.tier = tier
            run_orchestration(binary, root, server, tier)
        with_provider(codex, (), scenario, MachineProvider)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
