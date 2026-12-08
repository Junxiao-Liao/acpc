import json
import os
import select
import time
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def diagnostic(message):
    path = os.environ.get("ACPC_APPROVAL_LOG", "")
    if path:
        with open(path, "a", encoding="utf-8") as log:
            log.write(message + "\n")


def tool_call(value):
    return {
        "toolCallId": "call-1",
        "kind": "edit",
        "title": "Update notes",
        "rawInput": {"path": "notes.txt", "value": value},
        "locations": [{"path": "notes.txt"}],
    }


def permission_request(stage, version):
    call = tool_call("one" if stage < 3 else "two")
    options = [
        {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
        {"optionId": "global", "name": "Allow always", "kind": "allow_always"},
        {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
    ]
    if version == 2:
        params = {
            "sessionId": "approval-session",
            "title": "Update notes",
            "subject": {"type": "tool_call", "toolCall": call},
            "options": options,
        }
    else:
        params = {"sessionId": "approval-session", "toolCall": call, "options": options}
    return {
        "jsonrpc": "2.0",
        "id": "permission-" + str(stage),
        "method": "session/request_permission",
        "params": params,
    }


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def mock():
    behavior = os.environ.get("ACPC_APPROVAL_BEHAVIOR", "positive")
    version = int(os.environ.get("ACPC_APPROVAL_VERSION", "1"))
    prompt_request = None
    stage = 0
    answered = set()
    while True:
        message = read()
        if message is None:
            if behavior == "positive" and stage != 3:
                diagnostic("harness input closed before permissions completed")
            return
        method = message.get("method")
        request_id = message.get("id")
        if method == "initialize":
            if version == 2:
                result = {"protocolVersion": 2, "info": {"name": "approvals", "version": "0"}, "capabilities": {"session": {}}}
            else:
                result = {"protocolVersion": 1, "agentInfo": {"name": "approvals", "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}}}
            write({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            if (message.get("params") or {}).get("mcpServers") != []:
                diagnostic("session/new MCP servers were not empty")
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "approval-session"}})
        elif method == "session/prompt":
            prompt_request = request_id
            if version == 2:
                notify("approval-session", {"sessionUpdate": "state_update", "state": "running"})
                write({"jsonrpc": "2.0", "id": prompt_request, "result": {}})
            stage = 1
            write(permission_request(stage, version))
            if behavior == "close":
                return
        elif method is None:
            expected_id = "permission-" + str(stage)
            if request_id != expected_id:
                diagnostic(f"unexpected response id {request_id!r}, expected {expected_id!r}")
                continue
            if request_id in answered:
                diagnostic("duplicate permission response")
                continue
            answered.add(request_id)
            result = message.get("result") or {}
            outcome = result.get("outcome") or {}
            expected_option = "once" if stage < 3 else "deny"
            if outcome.get("outcome") != "selected" or outcome.get("optionId") != expected_option:
                diagnostic(f"permission {stage} outcome mismatch: {outcome}")
                continue
            if stage == 3:
                notify("approval-session", {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "finished"}})
                if version == 2:
                    notify("approval-session", {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
                else:
                    write({"jsonrpc": "2.0", "id": prompt_request, "result": {"stopReason": "end_turn"}})
            else:
                stage += 1
                write(permission_request(stage, version))


def executable():
    return ROOT / "target" / "debug" / "acpc"


def write_registry(path, log, behavior, version):
    document = {
        "harnesses": {
            "approval": {
                "transport": "stdio",
                "command": sys.executable,
                "args": [str(SCRIPT), "--mock"],
                "env": {
                    "ACPC_APPROVAL_LOG": str(log),
                    "ACPC_APPROVAL_BEHAVIOR": behavior,
                    "ACPC_APPROVAL_VERSION": str(version),
                },
            }
        }
    }
    path.write_text(json.dumps(document), encoding="utf-8")


def replay_events(data, completed):
    session_id = None
    for line in completed.stderr.splitlines():
        if line.startswith("Session: "):
            session_id = line.removeprefix("Session: ")
    if not session_id:
        raise AssertionError(f"logical session ID missing: {completed.stderr}")
    replay = subprocess.run([str(executable()), "--data-dir", str(data), "--replay", session_id], capture_output=True, text=True, timeout=15)
    if replay.returncode != 0:
        raise AssertionError(f"replay failed: {replay.stderr}")
    return [json.loads(line) for line in replay.stdout.splitlines()]



def send_line(process, line):
    process.stdin.write((line + "\n").encode("utf-8"))
    process.stdin.flush()


def read_stderr_until(fd, captured, needle, count=1):
    deadline = time.monotonic() + 10
    while bytes(captured).count(needle) < count:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError(f"timed out waiting for {needle!r}; stderr={bytes(captured)!r}")
        ready, _, _ = select.select([fd], [], [], remaining)
        if not ready:
            raise AssertionError(f"timed out waiting for {needle!r}; stderr={bytes(captured)!r}")
        chunk = os.read(fd, 4096)
        if not chunk:
            raise AssertionError(f"stderr closed before {needle!r}: {bytes(captured)!r}")
        captured.extend(chunk)


def read_stderr_to_eof(fd, captured):
    while True:
        chunk = os.read(fd, 4096)
        if not chunk:
            return bytes(captured).decode("utf-8")
        captured.extend(chunk)


def positive(version):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        registry_path = root / "registry.json"
        data = root / "data"
        write_registry(registry_path, log, "positive", version)
        command = [str(executable()), "--registry", str(registry_path), "--harness", "approval", "--cwd", str(workspace), "--data-dir", str(data)]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured_stderr = bytearray()
        send_line(process, "hello")
        read_stderr_until(process.stderr.fileno(), captured_stderr, b"Approval: Update notes", 1)
        send_line(process, "/always-this-session")
        read_stderr_until(process.stderr.fileno(), captured_stderr, b"Approval: Update notes", 2)
        send_line(process, "/deny")
        send_line(process, "/quit")
        process.stdin.close()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("approval CLI timed out")
        stderr = read_stderr_to_eof(process.stderr.fileno(), captured_stderr)
        stdout = process.stdout.read().decode("utf-8")
        class Completed:
            pass
        completed = Completed()
        completed.returncode = process.returncode
        completed.stdout = stdout
        completed.stderr = stderr
        if completed.returncode != 0:
            raise AssertionError(f"approval CLI failed: {completed.stderr}")
        if completed.stdout != "finished":
            raise AssertionError(f"stdout mismatch: {completed.stdout!r}")
        if completed.stderr.count("Approval: Update notes") != 2:
            raise AssertionError(f"rendered approval count mismatch: {completed.stderr}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))
        events = replay_events(data, completed)
        permission_events = [event for event in events if event.get("kind") in ("permission_requested", "permission_resolved")]
        kinds = [event.get("kind") for event in permission_events]
        if kinds != ["permission_requested", "permission_resolved"] * 3:
            raise AssertionError(f"permission event sequence mismatch: {events}")
        decisions = [event.get("decision") for event in permission_events if event.get("kind") == "permission_resolved"]
        if decisions != ["always_this_session", "approve", "deny"]:
            raise AssertionError(f"permission decisions mismatch: {decisions}")
        serialized = json.dumps(permission_events)
        if "rawInput" in serialized or "global" in serialized or "notes.txt" in serialized:
            raise AssertionError(f"raw permission material leaked: {permission_events}")
        cards = [event.get("card") for event in permission_events if event.get("kind") == "permission_requested"]
        if len(cards) != 3 or any(card.get("title") != "Update notes" or not card.get("can_approve") or not card.get("can_always_this_session") for card in cards):
            raise AssertionError(f"permission cards mismatch: {cards}")


def negative():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        registry_path = root / "registry.json"
        data = root / "data"
        write_registry(registry_path, log, "close", 1)
        command = [str(executable()), "--registry", str(registry_path), "--harness", "approval", "--cwd", str(workspace), "--data-dir", str(data)]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        process.stdin.write("hello\n")
        process.stdin.flush()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("CLI did not fail closed after transport loss")
        stdout = process.stdout.read()
        stderr = process.stderr.read()
        if process.returncode == 0:
            raise AssertionError("transport loss unexpectedly succeeded")
        if "harness connection closed" not in stderr:
            raise AssertionError(f"actual transport error missing: {stderr}")
        class Completed:
            pass
        completed = Completed()
        completed.stdout = stdout
        completed.stderr = stderr
        events = replay_events(data, completed)
        permission_events = [event for event in events if event.get("kind") in ("permission_requested", "permission_resolved")]
        if [event.get("kind") for event in permission_events] != ["permission_requested", "permission_resolved"]:
            raise AssertionError(f"transport-loss permission events mismatch: {events}")
        if permission_events[1].get("decision") != "cancel":
            raise AssertionError(f"transport-loss decision mismatch: {permission_events}")


def main():
    if "--mock" in sys.argv:
        mock()
        return
    for version in (1, 2):
        positive(version)
    negative()


if __name__ == "__main__":
    main()
