import json
from pathlib import Path
import subprocess
import sys

from released_codex import Provider, prepare, with_provider
from released_codex_orchestration import ROOT_TASK, turns, verify
from released_lh_setup import configure_model
from stdio import session_id_from_stderr


class LhProvider(Provider):
    def do_POST(self):
        index = self.server.requests
        self.server.requests += 1
        if self.path != "/chat/completions" or index >= len(self.server.turns):
            self.server.errors.append(f"unexpected lh POST {self.path} (request {index + 1})")
            self.send_error(400)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            self.server.errors.append("lh provider received invalid JSON")
            self.send_error(400)
            return
        needles, text = self.server.turns[index]
        users = [item for item in payload.get("messages", []) if item.get("role") == "user"]
        last = users[-1].get("content", "") if users else ""
        if isinstance(last, list):
            last = "".join(block.get("text", "") for block in last if isinstance(block, dict))
        if not isinstance(last, str) or not all(needle in last for needle in needles):
            self.server.errors.append(f"lh turn {index + 1} did not receive {needles!r}")
            self.send_error(400)
            return
        if self.server.before_reply is not None and not self.server.before_reply():
            self.server.errors.append("lh provider reply gate timed out")
            self.send_error(503)
            return
        chunks = [
            {"choices": [{"delta": {"content": text}, "finish_reason": None}]},
            {"choices": [{"delta": {}, "finish_reason": "stop"}],
             "usage": {"prompt_tokens": 10, "completion_tokens": 4}},
        ]
        body = ("".join(f"data: {json.dumps(chunk)}\n\n" for chunk in chunks) + "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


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


def register_lh(lh, root, registry, workspace, env, lh_port):
    install_provider(lh, root, workspace, env, lh_port)
    configure_model(lh, workspace, env)
    payload = json.loads(registry.read_text(encoding="utf-8"))
    payload["harnesses"]["lh"] = {
        "transport": "stdio",
        "command": str(lh),
        "args": ["acp"],
        "env": {"HOME": env["HOME"]},
    }
    registry.write_text(json.dumps(payload), encoding="utf-8")


def run_mixed(codex, root, server, lh, lh_port, tier):
    acpc, events, registry, workspace, _, env = prepare(codex, root, server)
    register_lh(lh, root, registry, workspace, env, lh_port)
    command = ["--registry", str(registry), "--harness", "lead", "--cwd", str(workspace), "--prompt", ROOT_TASK,
               "--worker", "lh" if tier == 2 else "worker", "--allow-automated-workers"]
    if tier == 3:
        command.extend(["--middle", "lh"])
    completed = acpc(*command)
    logical_id = session_id_from_stderr(completed.stderr)
    assert logical_id is not None, completed.stderr
    verify(tier, completed.stdout, events(logical_id))


def check(codex, lh):
    for tier in (2, 3):
        all_turns = turns(tier)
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
