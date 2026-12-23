import contextlib
import http.client
import json
import os
from pathlib import Path
import queue
import re
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

from stdio import process_exists

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def write_all(fd, data):
    view = memoryview(data)
    while view:
        written = os.write(fd, view)
        view = view[written:]


def record(row):
    path = os.environ.get("ACPC_SIDECAR_LOG", "")
    if not path:
        return
    data = (json.dumps(row, separators=(",", ":")) + "\n").encode("utf-8")
    lock_path = path + ".lock"
    lock_fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o666)
    try:
        if os.name == "nt":
            import msvcrt

            msvcrt.locking(lock_fd, msvcrt.LK_LOCK, 1)
            try:
                log_fd = os.open(path, os.O_CREAT | os.O_APPEND | os.O_WRONLY, 0o666)
                try:
                    write_all(log_fd, data)
                finally:
                    os.close(log_fd)
            finally:
                os.lseek(lock_fd, 0, os.SEEK_SET)
                msvcrt.locking(lock_fd, msvcrt.LK_UNLCK, 1)
        else:
            import fcntl

            fcntl.flock(lock_fd, fcntl.LOCK_EX)
            try:
                log_fd = os.open(path, os.O_CREAT | os.O_APPEND | os.O_WRONLY, 0o666)
                try:
                    write_all(log_fd, data)
                finally:
                    os.close(log_fd)
            finally:
                fcntl.flock(lock_fd, fcntl.LOCK_UN)
    finally:
        os.close(lock_fd)


def payload_task(text):
    if "<user_task>" in text and "</user_task>" in text:
        return text.split("<user_task>", 1)[1].split("</user_task>", 1)[0].strip()
    try:
        line = text.strip().splitlines()[-1]
        return json.loads(line).get("task", "")
    except (IndexError, json.JSONDecodeError, AttributeError):
        return text.strip()


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def dispatch(actions):
    return "```acpc-delegate\n" + json.dumps({"actions": actions}, separators=(",", ":")) + "\n```"


def answer_prompt(request_id, session, text):
    notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def permission_request(session):
    return {
        "jsonrpc": "2.0",
        "id": "shared-permission",
        "method": "session/request_permission",
        "params": {
            "sessionId": session,
            "toolCall": {
                "toolCallId": "call-1",
                "kind": "edit",
                "title": "Update notes",
                "rawInput": {"path": "notes.txt"},
                "locations": [{"path": "notes.txt"}],
            },
            "options": [
                {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            ],
        },
    }


def fixture():
    role = os.environ.get("ACPC_SIDECAR_ROLE", "fixture")
    scenario = os.environ.get("ACPC_SIDECAR_SCENARIO", "plain")
    session = "sidecar-session"
    pending_prompt = None
    prompt_count = 0
    while True:
        line = sys.stdin.readline()
        if not line:
            record({"role": role, "kind": "close"})
            return
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        method = message.get("method")
        request_id = message.get("id")
        record({"role": role, "kind": "rx", "method": method})
        params = message.get("params") or {}
        if method == "initialize":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "sidecar-fixture", "version": "0"}, "agentCapabilities": {"loadSession": True, "sessionCapabilities": {}, "mcpCapabilities": {"stdio": False, "http": False}}}})
        elif method == "session/new":
            cwd = params.get("cwd")
            if cwd:
                (Path(cwd) / "fixture-pid").write_text(str(os.getpid()), encoding="utf-8")
            record({"role": role, "kind": "new", "pid": os.getpid()})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
        elif method == "session/load":
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})
        elif method == "session/prompt":
            prompt_count += 1
            text = "".join(part.get("text", "") for part in params.get("prompt", []) if isinstance(part, dict))
            task = payload_task(text)
            record({"role": role, "kind": "prompt", "pid": os.getpid(), "promptCount": prompt_count, "task": task, "text": text})
            if role == "lead":
                if prompt_count == 1:
                    if scenario == "approvals":
                        answer_prompt(request_id, session, dispatch([
                            {"action": "delegate", "label": "alpha", "task": "alpha-task"},
                            {"action": "delegate", "label": "beta", "task": "beta-task"},
                        ]))
                    elif scenario == "stop":
                        answer_prompt(request_id, session, dispatch([{"action": "delegate", "label": "helper", "task": "hold-task"}]))
                    else:
                        answer_prompt(request_id, session, "lead final")
                else:
                    answer_prompt(request_id, session, "lead follow-up final")
            elif role == "worker":
                if scenario == "approvals":
                    pending_prompt = request_id
                    write(permission_request(session))
                elif scenario == "stop" and task == "hold-task":
                    pending_prompt = request_id
                else:
                    answer_prompt(request_id, session, task + " answer")
            else:
                write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "fixture running"}}}})
                pending_prompt = request_id
        elif method == "session/cancel":
            record({"role": role, "kind": "cancel"})
            if pending_prompt is not None:
                write({"jsonrpc": "2.0", "id": pending_prompt, "result": {"stopReason": "cancelled"}})
                pending_prompt = None
        elif method is None and request_id == "shared-permission":
            record({"role": role, "kind": "permission-response", "result": message.get("result")})
            if pending_prompt is not None:
                answer_prompt(pending_prompt, session, "permission answer")
                pending_prompt = None


def host_binary():
    name = "acpc-host.exe" if os.name == "nt" else "acpc-host"
    return ROOT / "target" / "debug" / name


def request(method, url, token, body=None):
    data = None
    headers = {}
    if token is not None:
        headers["Authorization"] = "Bearer " + token
    if body is not None:
        data = json.dumps(body, separators=(",", ":")).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=5) as response:
            payload = response.read()
            if payload:
                return response.status, json.loads(payload)
            return response.status, None
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode("utf-8", errors="replace")


def launch(command, token):
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    lines = queue.Queue()

    def reader():
        lines.put(process.stdout.readline())

    threading.Thread(target=reader, daemon=True).start()
    try:
        process.stdin.write(token + "\n")
        process.stdin.flush()
        line = lines.get(timeout=10)
    except Exception:
        cleanup_host(process)
        raise
    match = re.fullmatch(r"Listening: (http://127\.0\.0\.1:[1-9][0-9]*)\n", line)
    if not match:
        cleanup_host(process)
        raise AssertionError("unexpected listener line: " + line)
    return process, match.group(1)


def wait_for(predicate, description, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = predicate()
        if result:
            return result
        time.sleep(0.1)
    raise AssertionError("timed out waiting for " + description)


def cleanup_host(process):
    if process.poll() is None:
        process.kill()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
    for pipe in (process.stdin, process.stdout, process.stderr):
        try:
            if pipe and not pipe.closed:
                pipe.close()
        except Exception:
            pass


def stop_orchestrated_host(process, log):
    try:
        if process.poll() is None:
            process.stdin.close()
            assert process.wait(timeout=15) == 0, process.returncode
        pids = {row['pid'] for row in read_log(log) if row.get('kind') == 'new'}
        wait_for(lambda: all(not process_exists(pid) for pid in pids), 'all orchestration processes to exit')
    finally:
        cleanup_host(process)


def pid_alive(path):
    if not path.exists():
        return None
    pid = int(path.read_text(encoding="utf-8").strip())
    return pid if process_exists(pid) else None


from local_db import seed_harness


def acpc_binary():
    name = "acpc.exe" if os.name == "nt" else "acpc"
    return ROOT / "target" / "debug" / name


def sidecar_case():
    with tempfile.TemporaryDirectory(prefix="acpc-sidecar-") as temp:
        root = Path(temp)
        workspace_root = root / "workspaces"
        project = workspace_root / "project"
        idle = workspace_root / "idle"
        project.mkdir(parents=True)
        idle.mkdir(parents=True)
        data = root / "data"
        seed_harness(
            acpc_binary(),
            data,
            "fixture",
            sys.executable,
            args=[str(SCRIPT), "--fixture"],
            default=True,
        )
        seed_harness(
            acpc_binary(),
            data,
            "alt",
            sys.executable,
            args=[str(SCRIPT), "--fixture"],
        )
        token = secrets.token_hex(32)
        command = [
            str(host_binary()),
            "--port", "0",
            "--data-dir", str(data),
            "--workspace-root", str(workspace_root),
            "--shutdown-on-stdin-eof",
        ]
        process, base = launch(command, token)
        stream = None
        try:
            wrong = "0" * 64 if token != "0" * 64 else "1" * 64
            status, body = request("GET", base + "/api/sessions", wrong)
            assert status == 401, (status, body)
            status, body = request("GET", base + "/api/sessions", None)
            assert status == 401, (status, body)
            status, body = request("GET", base + "/api/sessions", token)
            assert status == 200 and body == [], (status, body)
            status, reg = request("GET", base + "/api/harnesses/registry", token)
            assert status == 200 and reg == {"synced_at_ms": None, "agents": []}, (status, reg)
            status, probe = request(
                "POST",
                base + "/api/harnesses/probe",
                token,
                {"command": sys.executable, "args": [str(SCRIPT), "--fixture"]},
            )
            assert status == 200 and probe.get("ok") is True and probe.get("protocol_version") == "v1", (status, probe)
            assert probe.get("agent_name") == "sidecar-fixture", probe

            status, created = request("POST", base + "/api/sessions", token, {"harness": "fixture", "workspace": "project"})
            assert status == 201, (status, created)
            active_id = created["id"]
            status, created = request("POST", base + "/api/sessions", token, {"harness": "fixture", "workspace": "idle"})
            assert status == 201, (status, created)
            idle_id = created["id"]
            assert active_id != idle_id

            wait_for(lambda: (project / "fixture-pid").exists() and (idle / "fixture-pid").exists(), "fixture pid files")
            active_pid = int((project / "fixture-pid").read_text(encoding="utf-8").strip())
            idle_pid = int((idle / "fixture-pid").read_text(encoding="utf-8").strip())
            assert active_pid != idle_pid, (active_pid, idle_pid)
            assert process_exists(active_pid), active_pid
            assert process_exists(idle_pid), idle_pid

            session_base = base + "/api/sessions/" + active_id
            status, first_turn = request("POST", session_base + "/prompts", token, {"text": "held turn"})
            assert status == 202, (status, first_turn)

            def chunk_seen():
                status, events = request("GET", session_base + "/events?after_seq=0", token)
                if status != 200:
                    return None
                return events if any(event["kind"] == "agent_update" and event.get("update", {}).get("content", {}).get("text") == "fixture running" for event in events) else None

            wait_for(chunk_seen, "fixture running chunk")
            status, rejected_switch = request("POST", session_base + "/switch", token, {"harness": "alt"})
            assert status == 409, (status, rejected_switch)
            assert int((project / "fixture-pid").read_text(encoding="utf-8").strip()) == active_pid
            status, second_turn = request("POST", session_base + "/prompts", token, {"text": "queued turn"})
            assert status == 202, (status, second_turn)
            assert second_turn["turn_id"] != first_turn["turn_id"], (first_turn, second_turn)

            def queued_seen():
                status, events = request("GET", session_base + "/events?after_seq=0", token)
                if status != 200:
                    return None
                return events if any(event["kind"] == "prompt_queued" and event.get("turn_id") == second_turn["turn_id"] for event in events) else None

            wait_for(queued_seen, "queued prompt ledger entry")

            req = urllib.request.Request(session_base + "/stream?after_seq=0", headers={"Authorization": "Bearer " + token}, method="GET")
            stream = urllib.request.urlopen(req, timeout=5)
            opened = stream.readline()
            assert opened, "stream did not open"

            process.stdin.close()
            assert process.wait(timeout=15) == 0, process.returncode
            wait_for(lambda: not process_exists(active_pid) and not process_exists(idle_pid), "fixture process exits")
            try:
                stream.read()
            except socket.timeout:
                raise AssertionError("open stream did not close with the host")
            except (http.client.IncompleteRead, ConnectionError, OSError):
                pass
            stream.close()
            stream = None
        finally:
            if stream is not None:
                with contextlib.suppress(OSError):
                    stream.close()
            cleanup_host(process)

        manual_token = secrets.token_hex(32)
        manual_command = [
            str(host_binary()),
            "--port", "0",
            "--data-dir", str(data),
            "--workspace-root", str(workspace_root),
        ]
        manual, base = launch(manual_command, manual_token)
        try:
            manual.stdin.close()
            status, sessions = request("GET", base + "/api/sessions", manual_token)
            assert status == 200 and {item['id'] for item in sessions} == {active_id, idle_id}, (status, sessions)
            session_base = base + "/api/sessions/" + active_id
            status, replay = request("GET", session_base + "/events?after_seq=0", manual_token)
            assert status == 200, (status, replay)
            kinds = [(event["kind"], event.get("turn_id")) for event in replay]
            assert ("prompt_cancelled", first_turn["turn_id"]) in kinds, kinds
            discarded = ("queued_prompt_discarded", second_turn["turn_id"]) in kinds
            interrupted = ("prompt_submitted", second_turn["turn_id"]) in kinds and (
                "prompt_cancelled", second_turn["turn_id"]
            ) in kinds
            assert discarded != interrupted, kinds
            assert ("prompt_finished", second_turn["turn_id"]) not in kinds, kinds
            idle_base = base + "/api/sessions/" + idle_id
            status, resumed = request("POST", idle_base + "/resume", manual_token)
            assert status == 201 and resumed == {"id": idle_id}, (status, resumed)
            status, _ = request("DELETE", idle_base, manual_token)
            assert status == 204, status
        finally:
            cleanup_host(manual)


def seed_orchestrated(data, scenario, log):
    for role in ("lead", "worker"):
        seed_harness(
            acpc_binary(),
            data,
            role,
            sys.executable,
            args=[str(SCRIPT), "--fixture"],
            env={
                "ACPC_SIDECAR_ROLE": role,
                "ACPC_SIDECAR_SCENARIO": scenario,
                "ACPC_SIDECAR_LOG": str(log),
            },
            default=(role == "lead"),
        )
    subprocess.run(
        [
            str(acpc_binary()),
            "--data-dir",
            str(data),
            "fusion",
            "set",
            "--mode",
            "2-tier",
            "--lead",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
            "true",
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=20,
    )


def read_log(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


def launch_orch_case(root, scenario):
    workspace_root = root / "workspaces"
    project = workspace_root / "project"
    project.mkdir(parents=True)
    data = root / "data"
    log = root / "fixture.jsonl"
    seed_orchestrated(data, scenario, log)
    token = secrets.token_hex(32)
    command = [
        str(host_binary()),
        "--port", "0",
        "--data-dir", str(data),
        "--workspace-root", str(workspace_root),
        "--shutdown-on-stdin-eof",
    ]
    process, base = launch(command, token)
    return process, base, token, log


def events(base, token, session_id):
    status, body = request("GET", base + "/api/sessions/" + session_id + "/events?after_seq=0", token)
    assert status == 200, (status, body)
    return body


def orchestrated_stop_case():
    with tempfile.TemporaryDirectory(prefix="acpc-orch-stop-") as temp:
        root = Path(temp)
        process, base, token, log = launch_orch_case(root, "stop")
        try:
            status, created = request("POST", base + "/api/sessions", token, {"harness": "lead", "workspace": "project"})
            assert status == 201, (status, created)
            session_id = created["id"]
            session_base = base + "/api/sessions/" + session_id
            status, first_turn = request("POST", session_base + "/prompts", token, {"text": "start worker"})
            assert status == 202, (status, first_turn)
            wait_for(
                lambda: any(row.get("role") == "worker" and row.get("task") == "hold-task" for row in read_log(log)),
                "orchestrated child prompt",
            )
            status, cancelled = request("POST", session_base + "/turns/" + first_turn["turn_id"] + "/cancel", token)
            assert status == 200 and cancelled == {"requested": True}, (status, cancelled)
            status, second_turn = request("POST", session_base + "/prompts", token, {"text": "queued follow-up"})
            assert status == 202, (status, second_turn)

            def finished_follow_up():
                rows = events(base, token, session_id)
                first_cancel = next((index for index, event in enumerate(rows) if event["kind"] == "prompt_cancelled" and event.get("turn_id") == first_turn["turn_id"]), None)
                second_finish = next((index for index, event in enumerate(rows) if event["kind"] == "prompt_finished" and event.get("turn_id") == second_turn["turn_id"]), None)
                if first_cancel is None or second_finish is None:
                    return None
                return rows if first_cancel < second_finish else None

            rows = wait_for(finished_follow_up, "queued follow-up after child cancellation")
            assert not any(event["kind"] == "queued_prompt_discarded" and event.get("turn_id") == second_turn["turn_id"] for event in rows), rows
            wait_for(
                lambda: any(row.get("role") == "worker" and row.get("kind") == "cancel" for row in read_log(log)),
                "orchestrated child cancellation",
            )
            worker_prompt = next(row for row in read_log(log) if row.get("role") == "worker" and row.get("task") == "hold-task")
            wait_for(lambda: not process_exists(worker_prompt["pid"]), "cancelled child shutdown")
        finally:
            stop_orchestrated_host(process, log)


def orchestrated_approvals_case():
    with tempfile.TemporaryDirectory(prefix="acpc-orch-approvals-") as temp:
        root = Path(temp)
        process, base, token, log = launch_orch_case(root, "approvals")
        try:
            status, created = request("POST", base + "/api/sessions", token, {"harness": "lead", "workspace": "project"})
            assert status == 201, (status, created)
            session_id = created["id"]
            session_base = base + "/api/sessions/" + session_id
            status, turn = request("POST", session_base + "/prompts", token, {"text": "approve workers"})
            assert status == 202, (status, turn)

            def two_cards():
                rows = events(base, token, session_id)
                cards = [event["card"] for event in rows if event["kind"] == "permission_requested"]
                return cards if len(cards) == 2 else None

            cards = wait_for(two_cards, "simultaneous child permission cards")
            assert len({card["decision_id"] for card in cards}) == 2, cards
            assert len({card.get("origin") for card in cards}) == 2 and all(card.get("origin") for card in cards), cards
            for card in cards:
                status, resolution = request(
                    "POST",
                    session_base + "/permissions/" + card["decision_id"],
                    token,
                    {"decision": "approve"},
                )
                assert status == 200 and resolution == {"status": "resolved"}, (status, resolution)

            def terminal():
                rows = events(base, token, session_id)
                if any(event["kind"] == "prompt_finished" and event.get("turn_id") == turn["turn_id"] for event in rows):
                    return rows
                return None

            rows = wait_for(terminal, "approved orchestration terminal outcome")
            assert sum(1 for event in rows if event["kind"] == "prompt_finished") == 1, rows
            assert not any(event["kind"] in ("prompt_failed", "prompt_cancelled") for event in rows), rows
            responses = [row for row in read_log(log) if row.get("kind") == "permission-response"]
            assert len(responses) == 2, responses
            assert all(((row.get("result") or {}).get("outcome") or {}).get("optionId") == "once" for row in responses), responses
        finally:
            stop_orchestrated_host(process, log)


def main():
    if "--fixture" in sys.argv:
        fixture()
        return
    sidecar_case()
    orchestrated_stop_case()
    orchestrated_approvals_case()
    print("sidecar ok")


if __name__ == "__main__":
    main()
