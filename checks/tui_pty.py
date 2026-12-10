import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


def acpc_binary():
    name = "acpc.exe" if os.name == "nt" else "acpc"
    return ROOT / "target" / "debug" / name


def write_msg(obj):
    try:
        sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def mock_agent():
    role = os.environ.get("ACPC_PTY_ROLE", "single")
    session_id = f"sess-{role}"
    current_model = "model-alpha"
    while True:
        line = sys.stdin.readline()
        if not line:
            break
        msg = json.loads(line)
        method = msg.get("method")
        req_id = msg.get("id")
        params = msg.get("params") or {}
        if method == "initialize":
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "protocolVersion": 2,
                        "info": {"name": "pty-mock", "version": "1.0.0"},
                        "capabilities": {"session": {"systemPrompt": True}},
                    },
                }
            )
        elif method == "session/new":
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "sessionId": session_id,
                        "models": {
                            "currentModelId": current_model,
                            "availableModels": [
                                {"modelId": "model-alpha", "name": "Alpha Fast"},
                                {"modelId": "model-beta", "name": "Beta Deep"},
                            ],
                        },
                        "availableCommands": [
                            {"name": "research", "description": "Deep research run"}
                        ],
                    },
                }
            )
        elif method == "session/set_model":
            current_model = params.get("modelId", current_model)
            write_msg({"jsonrpc": "2.0", "id": req_id, "result": {}})
        elif method == "session/prompt":
            prompt_text = params["prompt"][0]["text"]
            write_msg({"jsonrpc": "2.0", "id": req_id, "result": {}})
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {"sessionUpdate": "state_update", "state": "running"},
                    },
                }
            )
            if role == "lead" and "ACPC WORKER REPORTS:" not in prompt_text:
                reply = 'ACPC_DISPATCH {"actions":[{"action":"spawn","worker":"helper","task":"check pty"}]}'
            elif role == "worker":
                reply = "worker-done: ok"
            else:
                reply = f"echo({current_model}): {prompt_text[:80]}"
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": reply},
                        },
                    },
                }
            )
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "state_update",
                            "state": "idle",
                            "stopReason": "end_turn",
                        },
                    },
                }
            )


def mock_login():
    print("Visit https://auth.example.invalid/device and enter code: ABCD-1234", flush=True)
    time.sleep(0.15)
    print("Authorized", flush=True)


def check_fullscreen_pty(registry_path, cwd, data_dir):
    master_fd, slave_fd = pty.openpty()
    fcntl.ioctl(slave_fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
    proc = subprocess.Popen(
        [
            str(acpc_binary()),
            "--registry",
            str(registry_path),
            "--harness",
            "main",
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
        ],
        stdin=slave_fd,
        stdout=slave_fd,
        stderr=slave_fd,
        close_fds=True,
        env={**os.environ, "TERM": "xterm-256color"},
    )
    os.close(slave_fd)
    collected = bytearray()

    def pump(duration):
        deadline = time.monotonic() + duration
        while time.monotonic() < deadline:
            ready, _, _ = select.select([master_fd], [], [], 0.03)
            if ready:
                try:
                    chunk = os.read(master_fd, 4096)
                    if not chunk:
                        break
                    if b"\x1b[6n" in chunk:
                        os.write(master_fd, b"\x1b[1;1R")
                    collected.extend(chunk)
                except OSError:
                    break

    try:
        pump(0.8)
        os.write(master_fd, b"hello tui\r")
        deadline = time.monotonic() + 5.0
        while time.monotonic() < deadline:
            pump(0.2)
            plain = ANSI_RE.sub("", collected.decode("utf-8", errors="ignore"))
            if "echo(model-alpha)" in plain:
                break
        os.write(master_fd, b"/help\r")
        pump(0.4)
        os.write(master_fd, b"\x1b")
        pump(0.3)
        os.write(master_fd, b"\x03")
        exit_code = proc.wait(timeout=10)
    finally:
        os.close(master_fd)
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)

    text = ANSI_RE.sub("", collected.decode("utf-8", errors="ignore"))
    assert exit_code == 0, f"fullscreen TUI exited with {exit_code}: {text[-400:]}"
    assert "acpc" in text and "Transcript" in text, f"missing TUI chrome in PTY output"
    assert "echo(model-alpha)" in text and "hello tui" in text, f"missing echoed response in PTY output: {text[-400:]}"


def check_plain_features(registry_path, cwd, data_dir):
    proc = subprocess.run(
        [
            str(acpc_binary()),
            "--plain",
            "--registry",
            str(registry_path),
            "--harness",
            "main",
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
        ],
        input="/model\n/model beta\n/model model-beta\n/login\nping model\n/quit\n",
        text=True,
        capture_output=True,
        timeout=20,
        check=False,
    )
    assert proc.returncode == 0, f"plain feature check failed: {proc.stderr}"
    assert "Type a model name or ID" in proc.stderr, f"missing search guidance: {proc.stderr}"
    assert "model-beta" in proc.stderr, f"missing model search match: {proc.stderr}"
    assert "Model: model-beta" in proc.stderr, f"missing model switch: {proc.stderr}"
    assert "https://auth.example.invalid/device" in proc.stderr, f"missing login URL: {proc.stderr}"
    assert "ABCD-1234" in proc.stderr, f"missing login device code: {proc.stderr}"
    assert "echo(model-beta): ping model" in proc.stdout, f"missing updated model response: {proc.stdout}"


def check_interactive_orchestration(registry_path, cwd, data_dir):
    proc = subprocess.run(
        [
            str(acpc_binary()),
            "--plain",
            "--registry",
            str(registry_path),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
        ],
        input="first orchestrated turn\n/quit\n",
        text=True,
        capture_output=True,
        timeout=20,
        check=False,
    )
    assert proc.returncode == 0, f"interactive orchestration failed: {proc.stderr}"
    assert "consumer_subscription" in proc.stderr, f"missing consumer ToS warning: {proc.stderr}"
    assert "ACPC WORKER REPORTS:" in proc.stdout or "worker-done" in proc.stdout, (
        f"missing orchestrated output: {proc.stdout}"
    )


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--mock-agent":
        mock_agent()
        return
    if len(sys.argv) > 1 and sys.argv[1] == "--mock-login":
        mock_login()
        return

    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        workspace = base / "work"
        workspace.mkdir()
        registry = {
            "harnesses": {
                "main": {
                    "transport": "stdio",
                    "command": sys.executable,
                    "args": [str(SCRIPT), "--mock-agent"],
                    "env": {"ACPC_PTY_ROLE": "single"},
                    "login": {
                        "command": sys.executable,
                        "args": [str(SCRIPT), "--mock-login"],
                    },
                },
                "lead": {
                    "transport": "stdio",
                    "command": sys.executable,
                    "args": [str(SCRIPT), "--mock-agent"],
                    "env": {"ACPC_PTY_ROLE": "lead"},
                },
                "worker": {
                    "transport": "stdio",
                    "command": sys.executable,
                    "args": [str(SCRIPT), "--mock-agent"],
                    "env": {"ACPC_PTY_ROLE": "worker"},
                    "consumer_subscription": True,
                },
            }
        }
        registry_path = base / "registry.json"
        registry_path.write_text(json.dumps(registry), encoding="utf-8")

        check_fullscreen_pty(registry_path, workspace, base / "data-pty")
        check_plain_features(registry_path, workspace, base / "data-plain")
        check_interactive_orchestration(registry_path, workspace, base / "data-orch")
        print("tui_pty checks passed")


if __name__ == "__main__":
    main()
