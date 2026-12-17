import json
from pathlib import Path
import re
import shlex
import subprocess
import sys

from released_codex import Provider, prepare, with_provider
from released_codex_orchestration import LEAF_TASK, ROOT_TASK, turns, verify
from released_lh_setup import configure_model
from stdio import session_id_from_stderr


def payload_strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for item in value:
            yield from payload_strings(item)
    elif isinstance(value, dict):
        for item in value.values():
            yield from payload_strings(item)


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


def ipc_spawn_reply(payload_text, call_id):
    match = re.search(r"\bacpc-worker\s+spawn\s+([0-9a-f]{64})\s+", payload_text)
    if not match:
        return None
    command = f"acpc-worker spawn {match.group(1)} leaf {shlex.quote(LEAF_TASK)}"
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


class LhProvider(Provider):
    def write_body(self, body, content_type):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def write_chunks(self, chunks):
        self.write_body(sse_body(chunks), "text/event-stream")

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
        payload_text = "\n".join(payload_strings(payload))
        if "You are a command approval reviewer for a coding agent." in payload_text:
            self.write_body(complete_reply("REVIEW\nneeds user decision"), "application/json")
            return
        index = self.server.requests
        if index >= len(self.server.turns):
            self.server.errors.append(f"unexpected lh POST {self.path} (request {index + 1})")
            self.send_error(400)
            return
        self.server.requests += 1
        needles, reply = self.server.turns[index]
        if not all(needle in payload_text for needle in needles):
            self.server.errors.append(f"lh turn {index + 1} did not receive {needles!r}")
            self.send_error(400)
            return
        if self.server.before_reply is not None and not self.server.before_reply():
            self.server.errors.append("lh provider reply gate timed out")
            self.send_error(503)
            return
        if isinstance(reply, dict) and reply.get("ipc_spawn"):
            chunks = ipc_spawn_reply(payload_text, f"call_fixture_{index}")
            if chunks is None:
                self.server.errors.append(f"lh turn {index + 1} did not expose an acpc-worker token")
                self.send_error(400)
                return
        else:
            chunks = text_reply(reply)
        self.write_chunks(chunks)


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
        all_turns = turns(tier, middle_ipc=(tier == 3))
        lh_indexes = {1} if tier == 2 else {1, 3}
        lh_turns = [turn for index, turn in enumerate(all_turns) if index in lh_indexes]
        codex_turns = [turn for index, turn in enumerate(all_turns) if index not in lh_indexes]

        def with_lh_provider(_, _lh_root, lh_server):
            try:
                with_provider(codex, codex_turns,
                              lambda binary, root, server: run_mixed(binary, root, server, lh, lh_server.server_port, tier))
            except AssertionError:
                if lh_server.errors:
                    print(f"lh provider errors: {lh_server.errors}", file=sys.stderr)
                raise

        with_provider(lh, lh_turns, with_lh_provider, LhProvider)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(strict=True))
