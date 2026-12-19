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
MARKER = "form-marker-not-secret"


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
    path = os.environ.get("ACPC_ELICIT_LOG", "")
    if path:
        with open(path, "a", encoding="utf-8") as log:
            log.write(message + "\n")


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def schema(valid=True):
    if not valid:
        return {
            "type": "object",
            "properties": {
                "choice": {"type": "string", "enum": ["opt-a"], "oneOf": [{"const": "opt-a", "title": "A"}]}
            },
            "required": ["choice"],
        }
    return {
        "type": "object",
        "title": "Implementation details",
        "properties": {
            "choice": {"type": "string", "enum": ["opt-a", "opt-b"], "default": "opt-a", "title": "Approach"},
            "note": {"type": "string", "minLength": 2, "maxLength": 80, "default": "default-note"},
            "flag": {"type": "boolean", "default": True},
            "count": {"type": "integer", "minimum": 1, "maximum": 5, "default": 3},
        },
        "required": ["choice", "note", "flag", "count"],
    }


def form_request(request_id, session, valid=True):
    return {
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "elicitation/create",
        "params": {
            "sessionId": session,
            "toolCallId": None,
            "_meta": {},
            "mode": "form",
            "message": "Choose ordinary non-secret implementation details",
            "requestedSchema": schema(valid),
        },
    }


def url_request(session):
    return {
        "jsonrpc": "2.0",
        "id": "el-url",
        "method": "elicitation/create",
        "params": {
            "sessionId": session,
            "mode": "url",
            "elicitationId": "external-1",
            "url": "https://example.invalid/authorize",
            "message": "Authorize externally",
        },
    }


def mock():
    behavior = os.environ.get("ACPC_ELICIT_BEHAVIOR", "interactive")
    session = "elicitation-session"
    prompt_request = None
    answered = set()
    valid_sent = False
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        if method == "initialize":
            params = message.get("params") or {}
            elicitation = (params.get("capabilities") or {}).get("elicitation")
            if behavior == "interactive" and elicitation != {"form": {}}:
                diagnostic(f"interactive initialize elicitation mismatch: {elicitation!r}")
            if behavior == "headless" and elicitation is not None:
                diagnostic(f"headless initialize advertised elicitation: {elicitation!r}")
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 2, "info": {"name": "elicitation", "version": "0"}, "capabilities": {"session": {}}}})
        elif method == "session/new":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
        elif method == "session/prompt":
            prompt_request = request_id
            notify(session, {"sessionUpdate": "state_update", "state": "running"})
            write({"jsonrpc": "2.0", "id": prompt_request, "result": {}})
            if behavior == "interactive":
                write(url_request(session))
            else:
                write(form_request("el-headless", session))
        elif method is None:
            if request_id in answered:
                diagnostic(f"duplicate elicitation response {request_id!r}")
                continue
            if behavior == "interactive":
                if request_id == "el-url":
                    answered.add(request_id)
                    error = message.get("error") or {}
                    if error.get("code") != -32602:
                        diagnostic(f"URL mode was not rejected with invalid params: {message}")
                        continue
                    write(form_request("el-bad-schema", session, valid=False))
                elif request_id == "el-bad-schema":
                    answered.add(request_id)
                    error = message.get("error") or {}
                    if error.get("code") != -32602:
                        diagnostic(f"bad schema was not rejected with invalid params: {message}")
                        continue
                    valid_sent = True
                    write(form_request("el-form", session))
                elif request_id == "el-form":
                    answered.add(request_id)
                    result = message.get("result") or {}
                    expected = {"choice": "opt-b", "note": MARKER, "flag": True, "count": 4}
                    if result.get("action") != "accept" or result.get("content") != expected:
                        diagnostic(f"accepted form content mismatch: {message}")
                        continue
                    notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "elicitation finished"}})
                    notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
                elif request_id is not None:
                    diagnostic(f"unexpected response id {request_id!r}")
            elif request_id == "el-headless":
                answered.add(request_id)
                error = message.get("error") or {}
                if error.get("code") != -32601:
                    diagnostic(f"unadvertised form was not rejected as unsupported: {message}")
                    continue
                notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "headless finished"}})
                notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
    if behavior == "interactive" and not valid_sent:
        diagnostic("valid form was never sent")


def executable():
    return ROOT / "target" / "debug" / "acpc"


from local_db import seed_harness


def seed_elicit_db(data, log, behavior):
    seed_harness(
        executable(),
        data,
        "elicit",
        sys.executable,
        args=[str(SCRIPT), "--mock"],
        env={
            "ACPC_ELICIT_LOG": str(log),
            "ACPC_ELICIT_BEHAVIOR": behavior,
        },
        default=True,
    )


def send_line(process, line):
    process.stdin.write((line + "\n").encode("utf-8"))
    process.stdin.flush()


def read_stderr_until(fd, captured, needle):
    deadline = time.monotonic() + 10
    while needle not in bytes(captured):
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


def replay_events(data, stderr):
    session_id = None
    for line in stderr.splitlines():
        if line.startswith("Session: "):
            session_id = line.removeprefix("Session: ")
    if not session_id:
        raise AssertionError(f"logical session ID missing: {stderr}")
    replay = subprocess.run([str(executable()), "--data-dir", str(data), "--replay", session_id], capture_output=True, text=True, timeout=15)
    if replay.returncode != 0:
        raise AssertionError(f"replay failed: {replay.stderr}")
    return [json.loads(line) for line in replay.stdout.splitlines()]


def interactive_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        data = root / "data"
        seed_elicit_db(data, log, "interactive")
        command = [str(executable()), "--harness", "elicit", "--cwd", str(workspace), "--data-dir", str(data)]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured = bytearray()
        send_line(process, "hello")
        read_stderr_until(process.stderr.fileno(), captured, b"Input requested: Choose ordinary non-secret implementation details")
        send_line(process, '/answer {"choice":"wrong","note":"' + MARKER + '","flag":true,"count":4}')
        read_stderr_until(process.stderr.fileno(), captured, b"That answer does not match the requested form; the form is still open.")
        send_line(process, '/answer {"choice":"opt-b","note":"' + MARKER + '","flag":true,"count":4}')
        process.stdin.close()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("elicitation CLI timed out")
        stderr = read_stderr_to_eof(process.stderr.fileno(), captured)
        stdout = process.stdout.read().decode("utf-8")
        if process.returncode != 0:
            raise AssertionError(f"elicitation CLI failed: {stderr}")
        if stdout != "elicitation finished":
            raise AssertionError(f"stdout mismatch: {stdout!r}")
        if "credentials" not in stderr or "choice (string, required" not in stderr or "opt-a" not in stderr:
            raise AssertionError(f"form rendering incomplete: {stderr}")
        if MARKER in stderr:
            raise AssertionError(f"submitted answer was echoed to stderr: {stderr}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))
        events = replay_events(data, stderr)
        forms = [event for event in events if event.get("kind") in ("elicitation_requested", "elicitation_resolved")]
        if [event.get("kind") for event in forms] != ["elicitation_requested", "elicitation_resolved"]:
            raise AssertionError(f"elicitation event sequence mismatch: {events}")
        if forms[1].get("outcome") != "accepted" or forms[0].get("card", {}).get("decision_id") != forms[1].get("decision_id"):
            raise AssertionError(f"elicitation resolution mismatch: {forms}")
        serialized = json.dumps(events, separators=(",", ":"))
        forbidden = ["default-note", "opt-a", "requestedSchema", "Implementation details"]
        leaked = [value for value in forbidden if value in serialized]
        if leaked:
            raise AssertionError(f"form schema material leaked: {leaked}; events={events}")
        resolved = forms[1]
        answers = resolved.get("answers") or []
        choice = next((row for row in answers if row.get("question") == "Approach"), None)
        if not choice or choice.get("answer") != "opt-b":
            raise AssertionError(f"chosen answer missing from persisted resolution: {answers}")
        note = next((row for row in answers if row.get("question") == "note"), None)
        if not note or note.get("answer") != MARKER:
            raise AssertionError(f"note answer missing from persisted resolution: {answers}")


def headless_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        data = root / "data"
        seed_elicit_db(data, log, "headless")
        command = [str(executable()), "--harness", "elicit", "--cwd", str(workspace), "--data-dir", str(data), "--prompt", "hello"]
        completed = subprocess.run(command, capture_output=True, text=True, timeout=15)
        if completed.returncode != 0:
            raise AssertionError(f"headless elicitation failed: {completed.stderr}")
        if completed.stdout != "headless finished":
            raise AssertionError(f"headless stdout mismatch: {completed.stdout!r}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))


def main():
    if "--mock" in sys.argv:
        mock()
        return
    interactive_case()
    headless_case()


if __name__ == "__main__":
    main()
