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


def fixture():
    pending_prompt = None
    while True:
        line = sys.stdin.readline()
        if not line:
            return
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "sidecar-fixture", "version": "0"}, "agentCapabilities": {"loadSession": True, "sessionCapabilities": {}}}})
        elif method == "session/new":
            cwd = params.get("cwd")
            if cwd:
                (Path(cwd) / "fixture-pid").write_text(str(os.getpid()), encoding="utf-8")
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "sidecar-session"}})
        elif method == "session/load":
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})
        elif method == "session/prompt":
            session = params.get("sessionId")
            write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "fixture running"}}}})
            pending_prompt = request_id
        elif method == "session/cancel":
            if pending_prompt is not None:
                write({"jsonrpc": "2.0", "id": pending_prompt, "result": {"stopReason": "cancelled"}})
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


def wait_for(predicate, description, timeout=10):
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
            assert ("queued_prompt_discarded", second_turn["turn_id"]) in kinds, kinds
            idle_base = base + "/api/sessions/" + idle_id
            status, resumed = request("POST", idle_base + "/resume", manual_token)
            assert status == 201 and resumed == {"id": idle_id}, (status, resumed)
            status, _ = request("DELETE", idle_base, manual_token)
            assert status == 204, status
        finally:
            cleanup_host(manual)


def main():
    if "--fixture" in sys.argv:
        fixture()
        return
    sidecar_case()
    print("sidecar ok")


if __name__ == "__main__":
    main()
