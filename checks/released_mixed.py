import json
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import subprocess
import sys

from released_codex import MachineProvider, payload_strings, prepare, with_provider
from released_codex_orchestration import ROOT_TASK, decide, verify
from released_lh_setup import configure_model
from stdio import session_id_from_stderr


def sse_body(chunks):
    return ("".join(f"data: {json.dumps(chunk)}\n\n" for chunk in chunks) + "data: [DONE]\n\n").encode()


def text_reply(text):
    return [
        {"choices": [{"delta": {"content": text}, "finish_reason": None}]},
        {"choices": [{"delta": {}, "finish_reason": "stop"}],
         "usage": {"prompt_tokens": 10, "completion_tokens": 4}},
    ]


def complete_reply(text):
    return json.dumps({
        "choices": [{
            "message": {"role": "assistant", "content": text},
            "finish_reason": "stop",
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 4},
    }).encode()


def bash_reply(command, call_id):
    arguments = json.dumps({"command": command}, separators=(",", ":"))
    return [{
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": call_id,
                    "type": "function",
                    "function": {"name": "bash", "arguments": arguments},
                }],
            },
            "finish_reason": "tool_calls",
        }],
        "usage": {"prompt_tokens": 11, "completion_tokens": 5},
    }]


class LhMachineProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def write_body(self, body, content_type):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def write_chunks(self, chunks):
        self.write_body(sse_body(chunks), "text/event-stream")

    def do_GET(self):
        self.server.errors.append(f"unexpected lh GET {self.path}")
        self.send_error(400)

    def do_POST(self):
        if self.path != "/chat/completions":
            self.server.errors.append(f"unexpected lh POST {self.path}")
            self.send_error(400)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            self.server.errors.append("lh provider received invalid JSON")
            self.send_error(400)
            return
        full_text = "\n".join(payload_strings(payload))
        if "You are a command approval reviewer for a coding agent." in full_text:
            self.write_body(complete_reply("REVIEW\nneeds user decision"), "application/json")
            return
        index = self.server.requests
        self.server.requests += 1
        messages = payload.get("messages", [])
        last = messages[-1] if messages else {}
        if last.get("role") == "tool":
            last_kind = "tool_output"
            last_text = str(last.get("content", ""))
        else:
            last_kind = "message"
            last_text = str(last.get("content", ""))
        decision = decide(full_text, last_kind, last_text, self.server.tier, "bash")
        kind = decision[0]
        if kind == "error":
            self.server.errors.append(f"lh machine request {index + 1}: {decision[1]}")
            self.send_error(400)
            return
        if kind == "text":
            self.write_chunks(text_reply(decision[1]))
        elif kind == "bash":
            self.write_chunks(bash_reply(decision[1], f"call_fixture_{index}"))
        else:
            self.server.errors.append(f"lh machine request {index + 1}: unsupported decision {kind}")
            self.send_error(400)


def install_provider(lh, root, workspace, env, port):
    extension = root / "fixture-provider"
    extension.mkdir()
    (extension / "main.lua").write_text("", encoding="ascii")
    (extension / "extension.toml").write_text(f'''name = "acpcfixture"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "acpcfixture"
base_url = "http://127.0.0.1:{port}"
format = "chat-completions"

[provider.auth]
kind = "none"

[[provider.models]]
id = "fixture-model"
context_window = 32768
input_image = false
''', encoding="ascii")
    completed = subprocess.run([str(lh), "install", str(extension)], cwd=workspace, env=env,
                               capture_output=True, text=True, timeout=20)
    assert completed.returncode == 0, (completed.returncode, completed.stdout, completed.stderr)


def register_lh(lh, root, data, workspace, env, lh_port):
    from local_db import seed_harness
    from stdio import executable_path

    install_provider(lh, root, workspace, env, lh_port)
    configure_model(lh, workspace, env)
    seed_harness(executable_path(), data, "lh", lh, args=["acp"], env={"HOME": env["HOME"]})


def run_mixed(codex, root, server, lh, lh_port, tier):
    acpc, events, workspace, data, env = prepare(codex, root, server)
    register_lh(lh, root, data, workspace, env, lh_port)
    command = ["--harness", "lead", "--cwd", str(workspace), "--prompt", ROOT_TASK,
               "--worker", "lh" if tier == 2 else "worker", "--allow-automated-workers"]
    if tier == 3:
        command.extend(["--middle", "lh"])
    completed = acpc(*command)
    logical_id = session_id_from_stderr(completed.stderr)
    assert logical_id is not None, completed.stderr
    verify(tier, completed.stdout, events(logical_id))


def check(codex, lh):
    for tier in (2, 3):
        def with_lh_provider(_, _lh_root, lh_server, tier=tier):
            lh_server.tier = tier
            try:
                def scenario(binary, root, server):
                    server.tier = tier
                    run_mixed(binary, root, server, lh, lh_server.server_port, tier)
                with_provider(codex, (), scenario, MachineProvider)
            except AssertionError:
                if lh_server.errors:
                    print(f"lh provider errors: {lh_server.errors}", file=sys.stderr)
                raise

        with_provider(lh, (), with_lh_provider, LhMachineProvider)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(strict=True))
