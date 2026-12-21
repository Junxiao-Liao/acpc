import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import threading
import time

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
    path = os.environ.get("ACPC_TURN_LOG", "")
    if path:
        with open(path, "a", encoding="utf-8") as log:
            log.write(message + "\n")


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def watch_release(path):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if Path(path).exists():
            os._exit(0)
        time.sleep(0.01)


def mock():
    version = int(os.environ.get("ACPC_TURN_VERSION", "1"))
    behavior = os.environ.get("ACPC_TURN_BEHAVIOR", "cancel")
    prompt_count = 0
    cancel_count = 0
    cancel_confirmed = False
    first_prompt_id = None
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            if version == 2:
                result = {"protocolVersion": 2, "info": {"name": "turns", "version": "0"}, "capabilities": {"session": {}}}
            else:
                result = {"protocolVersion": 1, "agentInfo": {"name": "turns", "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}, "mcpCapabilities": {"stdio": False, "http": False}}}
            write({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "turn-session"}})
        elif method == "session/prompt":
            prompt_count += 1
            prompt_count_path = os.environ.get("ACPC_TURN_PROMPT_COUNT", "")
            if prompt_count_path:
                Path(prompt_count_path).write_text(str(prompt_count), encoding="utf-8")
            prompt = params.get("prompt")
            if prompt_count == 1:
                if params.get("sessionId") != "turn-session" or prompt != [{"type": "text", "text": "first"}]:
                    diagnostic(f"first prompt mismatch: {params}")
                first_prompt_id = request_id
                marker = os.environ.get("ACPC_TURN_MARKER", "")
                if marker:
                    Path(marker).write_text("dispatched", encoding="utf-8")
                if behavior == "close":
                    release = os.environ.get("ACPC_TURN_RELEASE", "")
                    threading.Thread(target=watch_release, args=(release,), daemon=True).start()
                if version == 2:
                    notify("turn-session", {"sessionUpdate": "state_update", "state": "running"})
                    write({"jsonrpc": "2.0", "id": request_id, "result": {}})
            elif prompt_count >= 2:
                if not cancel_confirmed:
                    diagnostic("subsequent prompt arrived before cancellation confirmation")
                text = "".join(part.get("text", "") for part in prompt or [] if isinstance(part, dict))
                if behavior == "cancel" and (prompt_count != 2 or params.get("sessionId") != "turn-session" or text != "second"):
                    diagnostic(f"second prompt mismatch: {params}")
                answer = "second answer" if behavior == "cancel" else "echo " + text
                if version == 2:
                    notify("turn-session", {"sessionUpdate": "state_update", "state": "running"})
                    write({"jsonrpc": "2.0", "id": request_id, "result": {}})
                    notify("turn-session", {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": answer}})
                    notify("turn-session", {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
                else:
                    notify("turn-session", {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": answer}})
                    write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
        elif method == "session/cancel":
            cancel_count += 1
            count_path = os.environ.get("ACPC_TURN_CANCEL_COUNT", "")
            if count_path:
                Path(count_path).write_text(str(cancel_count), encoding="utf-8")
            if "id" in message:
                diagnostic("session/cancel was a request rather than a notification")
            if params != {"sessionId": "turn-session"}:
                diagnostic(f"session/cancel params mismatch: {params}")
            if prompt_count != 1 or first_prompt_id is None:
                diagnostic("session/cancel arrived outside the first turn")
            if version == 2:
                notify("turn-session", {"sessionUpdate": "state_update", "state": "idle", "stopReason": "cancelled"})
            else:
                write({"jsonrpc": "2.0", "id": first_prompt_id, "result": {"stopReason": "cancelled"}})
            cancel_confirmed = True


def executable():
    return ROOT / "target" / "debug" / "acpc"


from local_db import seed_harness


def seed_turns_db(data, log, marker, count_path, version, behavior="cancel", release=None, prompt_count=None):
    seed_harness(
        executable(),
        data,
        "turns",
        sys.executable,
        args=[str(SCRIPT), "--mock"],
        env={
            "ACPC_TURN_VERSION": str(version),
            "ACPC_TURN_LOG": str(log),
            "ACPC_TURN_MARKER": str(marker),
            "ACPC_TURN_CANCEL_COUNT": str(count_path),
            "ACPC_TURN_BEHAVIOR": behavior,
            "ACPC_TURN_RELEASE": str(release or ""),
            "ACPC_TURN_PROMPT_COUNT": str(prompt_count or ""),
        },
        default=True,
    )


def wait_for_marker(path):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        if path.exists():
            return
        time.sleep(0.02)
    raise AssertionError("first prompt was not dispatched")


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


def read_stderr_count(fd, captured, needle, count):
    deadline = time.monotonic() + 10
    while bytes(captured).count(needle) < count:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError(f"timed out waiting for {needle!r}: {bytes(captured)!r}")
        ready, _, _ = select.select([fd], [], [], remaining)
        if not ready:
            raise AssertionError(f"timed out waiting for {needle!r}: {bytes(captured)!r}")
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


def cancel_case(version):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        marker = root / "first-dispatched"
        count_path = root / "cancel-count"
        data = root / "data"
        seed_turns_db(data, log, marker, count_path, version)
        command = [str(executable()), "--harness", "turns", "--cwd", str(workspace), "--data-dir", str(data)]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured_stderr = bytearray()
        process.stdin.write(b"first\n")
        process.stdin.flush()
        wait_for_marker(marker)
        process.stdin.write(b"second\n")
        process.stdin.flush()
        read_stderr_count(process.stderr.fileno(), captured_stderr, b"Prompt queued", 2)
        process.send_signal(signal.SIGINT)
        process.stdin.close()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("queued cancellation run timed out")
        stdout = process.stdout.read().decode("utf-8")
        stderr = read_stderr_to_eof(process.stderr.fileno(), captured_stderr)
        if process.returncode != 0:
            raise AssertionError(f"queued cancellation failed: rc={process.returncode}\nstderr={stderr}")
        if stdout != "second answer":
            raise AssertionError(f"queued cancellation stdout mismatch: {stdout!r}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))
        if not count_path.exists() or count_path.read_text(encoding="utf-8") != "1":
            raise AssertionError("session/cancel was not sent exactly once")
        events = replay_events(data, stderr)
        turn_events = [event for event in events if event.get("kind") not in ("session_created", "harness_bound", "agent_update")]
        kinds = [event.get("kind") for event in turn_events]
        expected = [
            "prompt_queued",
            "prompt_submitted",
            "prompt_queued",
            "prompt_cancel_requested",
            "prompt_cancelled",
            "prompt_submitted",
            "prompt_finished",
        ]
        if kinds != expected:
            raise AssertionError(f"turn event order mismatch: {events}")
        first = turn_events[0].get("turn_id")
        second = turn_events[2].get("turn_id")
        if not first or not second or first == second:
            raise AssertionError(f"turn ids are not stable and distinct: {turn_events}")
        expected_ids = [first, first, second, first, first, second, second]
        actual_ids = [event.get("turn_id") for event in turn_events]
        if actual_ids != expected_ids:
            raise AssertionError(f"turn id sequence mismatch: {turn_events}")
        if turn_events[0].get("text") != "first" or turn_events[2].get("text") != "second":
            raise AssertionError(f"queued turn text mismatch: {turn_events}")
        if any(event.get("kind") == "queued_prompt_discarded" for event in events):
            raise AssertionError(f"ordinary queued turn was discarded: {events}")


def capacity_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        marker = root / "first-dispatched"
        count_path = root / "cancel-count"
        data = root / "data"
        seed_turns_db(data, log, marker, count_path, 1, "capacity")
        command = [str(executable()), "--harness", "turns", "--cwd", str(workspace), "--data-dir", str(data)]
        lines = ["queued-" + str(index) for index in range(1, 18)]
        payload = "\n".join(lines) + "\n"
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured_stderr = bytearray()
        process.stdin.write(("first\n" + payload).encode("utf-8"))
        process.stdin.flush()
        read_stderr_count(process.stderr.fileno(), captured_stderr, b"Prompt not queued:", 1)
        process.send_signal(signal.SIGINT)
        process.stdin.close()
        try:
            process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("capacity run timed out")
        completed_stdout = process.stdout.read().decode("utf-8")
        completed_stderr = read_stderr_to_eof(process.stderr.fileno(), captured_stderr)

        class Completed:
            pass
        completed = Completed()
        completed.returncode = process.returncode
        completed.stdout = completed_stdout
        completed.stderr = completed_stderr
        if completed.returncode != 0:
            raise AssertionError(f"capacity run failed: {completed.stderr}")
        if "Prompt not queued: queued prompt limit reached" not in completed.stderr:
            raise AssertionError(f"overcapacity rejection missing: {completed.stderr}")
        if completed.stderr.count("Prompt not queued:") != 1:
            raise AssertionError(f"unexpected prompt rejection count: {completed.stderr}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))
        if not count_path.exists() or count_path.read_text(encoding="utf-8") != "1":
            raise AssertionError("active turn cancellation was not confirmed after overcapacity input")
        events = replay_events(data, completed.stderr)
        kinds = [event.get("kind") for event in events]
        counts = {kind: kinds.count(kind) for kind in set(kinds)}
        expected = {
            "session_created": 1,
            "harness_bound": 1,
            "prompt_queued": 17,
            "prompt_submitted": 17,
            "prompt_cancel_requested": 1,
            "prompt_cancelled": 1,
            "prompt_finished": 16,
        }
        for kind, count in expected.items():
            if counts.get(kind, 0) != count:
                raise AssertionError(f"{kind} count mismatch: {counts} events={events}")
        if counts.get("queued_prompt_discarded"):
            raise AssertionError(f"waiting prompts were discarded: {events}")


def discard_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.log"
        marker = root / "first-dispatched"
        count_path = root / "cancel-count"
        prompt_count = root / "prompt-count"
        release = root / "close-now"
        data = root / "data"
        seed_turns_db(data, log, marker, count_path, 1, "close", release, prompt_count)
        command = [str(executable()), "--harness", "turns", "--cwd", str(workspace), "--data-dir", str(data)]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured_stderr = bytearray()
        process.stdin.write(b"first\n")
        process.stdin.flush()
        wait_for_marker(marker)
        process.stdin.write(b"second\n")
        process.stdin.flush()
        read_stderr_count(process.stderr.fileno(), captured_stderr, b"Prompt queued", 2)
        release.touch()
        process.stdin.close()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill()
            raise AssertionError("transport-loss queue run timed out")
        stderr = read_stderr_to_eof(process.stderr.fileno(), captured_stderr)
        if process.returncode == 0:
            raise AssertionError("transport-loss queue run unexpectedly succeeded")
        if "harness connection closed" not in stderr:
            raise AssertionError(f"transport-loss error missing: {stderr}")
        if log.exists() and log.read_text(encoding="utf-8"):
            raise AssertionError(log.read_text(encoding="utf-8"))
        if not prompt_count.exists() or prompt_count.read_text(encoding="utf-8") != "1":
            raise AssertionError("waiting prompt was dispatched after transport loss")
        events = replay_events(data, stderr)
        turn_events = [event for event in events if event.get("kind") not in ("session_created", "harness_bound", "agent_update")]
        kinds = [event.get("kind") for event in turn_events]
        expected = [
            "prompt_queued",
            "prompt_submitted",
            "prompt_queued",
            "prompt_failed",
            "queued_prompt_discarded",
        ]
        if kinds != expected:
            raise AssertionError(f"transport-loss queue event order mismatch: {events}")
        if turn_events[2].get("turn_id") != turn_events[4].get("turn_id"):
            raise AssertionError(f"discarded turn id mismatch: {turn_events}")


def main():
    if "--mock" in sys.argv:
        mock()
        return
    for version in (1, 2):
        cancel_case(version)
    capacity_case()
    discard_case()


if __name__ == "__main__":
    main()
