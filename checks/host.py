import json
import os
import select
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

from websockets.exceptions import ConnectionClosedError, InvalidStatus
from websockets.sync.client import connect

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


def log_entry(entry):
    path = os.environ.get("ACPC_HOST_FIXTURE_LOG", "")
    if path:
        with open(path, "a", encoding="utf-8") as log:
            log.write(json.dumps(entry, separators=(",", ":")) + "\n")


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def permission_request(session):
    return {
        "jsonrpc": "2.0",
        "id": "permission-1",
        "method": "session/request_permission",
        "params": {
            "sessionId": session,
            "toolCall": {
                "toolCallId": "call-1",
                "kind": "edit",
                "title": "Update notes",
                "rawInput": {"path": "notes.txt"},
            },
            "options": [
                {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            ],
        },
    }


def finish_prompt(session, prompt_id, text, count):
    log_entry({"kind": "finish", "count": count})
    notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    write({"jsonrpc": "2.0", "id": prompt_id, "result": {"stopReason": "end_turn"}})


def config_options(effort):
    return [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "fixture-model",
            "options": [
                {
                    "group": "fixture-provider",
                    "name": "Fixture Provider",
                    "options": [{"value": "fixture-model", "name": "Fixture Model"}],
                }
            ],
        },
        {
            "id": "thought_level",
            "name": "Reasoning effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": effort,
            "options": [
                {"value": "low", "name": "low"},
                {"value": "medium", "name": "medium"},
                {"value": "high", "name": "high"},
            ],
        },
        {"id": "brave_mode", "name": "Brave mode", "type": "boolean", "currentValue": False},
    ]


def mock():
    session = "host-session"
    effort = "low"
    prompts = 0
    pending_first = None
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        if method == "initialize":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "host-fixture", "version": "0"}, "agentCapabilities": {"loadSession": True, "sessionCapabilities": {}, "mcpCapabilities": {"stdio": False, "http": False}}}})
        elif method == "session/new":
            params = message.get("params") or {}
            log_entry({"kind": "session_new", "workspace": params.get("cwd")})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session, "configOptions": config_options(effort)}})
        elif method == "session/set_config_option":
            params = message.get("params") or {}
            config_id = params.get("configId")
            value = params.get("value")
            log_entry({"kind": "set_config", "config": config_id, "value": value})
            if config_id == "thought_level":
                effort = value
            notify(session, {"sessionUpdate": "config_option_update", "configOptions": config_options(effort)})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"configOptions": config_options(effort)}})
        elif method == "session/set_model":
            params = message.get("params") or {}
            log_entry({"kind": "set_model", "model": params.get("modelId")})
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})
        elif method == "session/load":
            params = message.get("params") or {}
            log_entry({"kind": "session_load", "workspace": params.get("cwd"), "session": params.get("sessionId")})
            notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "historical marker"}})
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})
        elif method == "session/prompt":
            prompts += 1
            params = message.get("params") or {}
            text = ""
            for part in params.get("prompt") or []:
                if part.get("type") == "text":
                    text += part.get("text") or ""
            log_entry({"kind": "prompt", "count": prompts, "text": text})
            if prompts == 1:
                pending_first = request_id
                write(permission_request(session))
            else:
                finish_prompt(session, request_id, "finished " + str(prompts), prompts)
        elif method is None and request_id == "permission-1":
            result = message.get("result") or {}
            log_entry({"kind": "permission_response", "result": result})
            if pending_first is not None:
                finish_prompt(session, pending_first, "first finished", 1)
                pending_first = None


def executable():
    return ROOT / "target" / "debug" / "acpc-host"


from local_db import seed_harness


def acpc_executable():
    return ROOT / "target" / "debug" / "acpc"


def seed_fixture_db(data, log):
    seed_harness(
        acpc_executable(),
        data,
        "fixture",
        sys.executable,
        args=[str(SCRIPT), "--mock"],
        env={"ACPC_HOST_FIXTURE_LOG": str(log)},
        default=True,
    )


def read_log(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


def http_request(method, url, token, body=None, headers=None):
    data = None
    request_headers = {"Authorization": "Bearer " + token}
    if body is not None:
        data = json.dumps(body, separators=(",", ":")).encode("utf-8")
        request_headers["Content-Type"] = "application/json"
    if headers:
        request_headers.update(headers)
    request = urllib.request.Request(url, data=data, headers=request_headers, method=method)
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            payload = response.read()
            if payload:
                return response.status, json.loads(payload)
            return response.status, None
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode("utf-8", errors="replace")


def open_stream(url, token, headers=None):
    request_headers = {"Authorization": "Bearer " + token}
    if headers:
        request_headers.update(headers)
    request = urllib.request.Request(url, headers=request_headers, method="GET")
    return urllib.request.urlopen(request, timeout=10)


def read_sse_event(response, deadline):
    fields = {}
    data = []
    while time.monotonic() < deadline:
        try:
            raw = response.readline()
        except socket.timeout:
            continue
        if not raw:
            raise AssertionError("SSE stream closed")
        line = raw.decode("utf-8").rstrip("\r\n")
        if line == "":
            if data:
                fields["data"] = json.loads("".join(data))
                return fields
            fields = {}
            data = []
            continue
        if line.startswith(":"):
            continue
        field, _, value = line.partition(":")
        if value.startswith(" "):
            value = value[1:]
        if field == "data":
            data.append(value)
        else:
            fields[field] = value
    raise AssertionError("timed out waiting for SSE event")


def read_sse_until(response, predicate, description, timeout=10):
    deadline = time.monotonic() + timeout
    events = []
    while not predicate(events):
        events.append(read_sse_event(response, deadline))
    if not events:
        raise AssertionError("no SSE events while waiting for " + description)
    return events


def assert_contiguous_sse(events, first_id):
    ids = [int(event["id"]) for event in events]
    assert ids == list(range(first_id, first_id + len(ids))), ids


def read_ws_until(websocket, predicate, description, timeout=10):
    deadline = time.monotonic() + timeout
    events = []
    while not predicate(events):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError("timed out waiting for " + description)
        try:
            events.append(json.loads(websocket.recv(timeout=remaining)))
        except TimeoutError as error:
            raise AssertionError("timed out waiting for " + description) from error
    if not events:
        raise AssertionError("no WebSocket events while waiting for " + description)
    return events


def assert_contiguous_events(events, first_seq):
    ids = [event["seq"] for event in events]
    assert len(ids) == len(set(ids)), ids
    assert ids == list(range(first_seq, first_seq + len(ids))), ids


def open_websocket(url, token):
    return connect(
        url,
        additional_headers={"Authorization": f"Bearer {token}"},
        open_timeout=8,
        close_timeout=2,
        proxy=None,
    )


def wait_for(predicate, description, timeout=10):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.05)
    raise AssertionError("timed out waiting for " + description)


def read_stdout_line(process):
    deadline = time.monotonic() + 10
    fd = process.stdout.fileno()
    while time.monotonic() < deadline:
        ready, _, _ = select.select([fd], [], [], deadline - time.monotonic())
        if not ready:
            break
        return process.stdout.readline().decode("utf-8")
    raise AssertionError("timed out waiting for host listener line")


def host_case():
    preserve = os.environ.get("ACPC_HOST_PRESERVE", "")
    if preserve:
        temporary = preserve
        Path(temporary).mkdir(parents=True, exist_ok=True)
    ctx = tempfile.TemporaryDirectory() if not preserve else None
    if ctx is not None:
        temporary = ctx.name
    try:
        host_case_inner(temporary)
    finally:
        if ctx is not None:
            ctx.cleanup()


def host_case_inner(temporary):
    if True:
        root = Path(temporary)
        workspace_root = root / "workspaces"
        workspace = workspace_root / "project"
        workspace.mkdir(parents=True)
        outside = root / "outside"
        outside.mkdir()
        escape_link = workspace_root / "escape-link"
        escape_link.symlink_to(outside, target_is_directory=True)
        data = root / "data"
        log = root / "fixture.log"
        seed_fixture_db(data, log)
        with sqlite3.connect(data / "acpc.db") as db:
            db.execute(
                "INSERT INTO harness_model_effort (harness_id, model_id, thought_level, updated_at_ms) VALUES (?, ?, ?, ?)",
                ("fixture", "fixture-model", "high", 1),
            )
        token = os.urandom(32).hex()
        command = [
            str(executable()),
            "--data-dir",
            str(data),
            "--workspace-root",
            str(workspace_root),
            "--port",
            "0",
        ]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        session_id = None
        stream = None
        reconnected = None
        try:
            process.stdin.write((token + "\n").encode("utf-8"))
            process.stdin.flush()
            line = read_stdout_line(process)
            prefix = "Listening: http://127.0.0.1:"
            if not line.startswith(prefix):
                raise AssertionError("unexpected listener line: " + line)
            port = int(line.strip().removeprefix(prefix))
            base = "http://127.0.0.1:" + str(port)
            create_body = {"harness": "fixture", "workspace": "project"}
            wrong_token = "0" * 64 if token != "0" * 64 else "1" * 64

            status, body = http_request("POST", base + "/api/sessions", wrong_token, create_body)
            assert status == 401, (status, body)
            status, body = http_request("GET", base + "/api/sessions", wrong_token)
            assert status == 401, (status, body)
            status, body = http_request("GET", base + "/api/harnesses", wrong_token)
            assert status == 401, (status, body)
            status, body = http_request("GET", base + "/api/sessions", token)
            assert status == 200 and body == [], (status, body)
            status, body = http_request("GET", base + "/api/harnesses", token)
            assert status == 200 and [item["id"] for item in body] == ["fixture"], (status, body)
            handoff_script = ROOT / "checks" / "handoff.py"
            handoff_log = root / "handoff-fixture.log"
            for harness_id, role in (("switch-target", "append"), ("switch-error", "error")):
                env = {"ACPC_ROLE": role, "ACPC_HANDOFF_LOG": str(handoff_log)}
                if role == "append":
                    env["ACPC_HANDOFF_GATE"] = str(root / "release-handoff")
                status, _ = http_request(
                    "PUT",
                    base + "/api/harnesses/" + harness_id,
                    token,
                    {
                        "command": sys.executable,
                        "args": [str(handoff_script), "--mock"],
                        "env": env,
                        "login": None,
                        "consumer_subscription": False,
                    },
                )
                assert status == 204, status
            status, settings = http_request("GET", base + "/api/settings", token)
            assert status == 200 and settings["tier_mode"] == "solo", (status, settings)
            status, targets = http_request("GET", base + "/api/tier-targets", token)
            assert status == 200, (status, targets)
            by_tier = {target["tier"]: target for target in targets["targets"]}
            assert by_tier["lead"]["active"] is True and by_tier["lead"]["harness_id"] == "fixture", targets
            assert by_tier["middle"]["active"] is False and by_tier["worker"]["active"] is False, targets
            assert by_tier["lead"]["model_id"] is None and by_tier["lead"]["revision"] == 0, targets

            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "worker", "harness_id": "fixture", "model_id": "fixture-model"},
            )
            assert status == 409, (status, body)
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "wrong", "model_id": "fixture-model"},
            )
            assert status == 409, (status, body)
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "fixture"},
            )
            assert status == 400, (status, body)
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "fixture", "model_id": "fixture-model"},
            )
            assert status == 200 and body["model_id"] == "fixture-model" and body["revision"] > 0, (status, body)
            revision = body["revision"]
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "fixture", "model_id": "other-model", "expected_revision": revision + 99},
            )
            assert status == 409, (status, body)
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "fixture", "thought_level": "low", "expected_revision": revision},
            )
            assert status == 200 and body["effort"] == "low", (status, body)
            status, targets = http_request("GET", base + "/api/tier-targets", token)
            lead = next(target for target in targets["targets"] if target["tier"] == "lead")
            assert lead["model_id"] == "fixture-model" and lead["effort"] == "low", lead
            assert lead["effective_model"] == "fixture-model" and lead["effective_effort"] == "low", lead
            status, body = http_request(
                "POST",
                base + "/api/tier-preferences",
                token,
                {"tier": "lead", "harness_id": "fixture", "model_id": "fixture-model"},
            )
            assert status == 200, (status, body)
            status, body = http_request("POST", base + "/api/sessions", token, create_body, {"Origin": "https://invalid.test"})
            assert status == 403, (status, body)
            status, body = http_request("POST", base + "/api/sessions", token, create_body, {"Host": "localhost:" + str(port)})
            assert status == 400, (status, body)
            status, body = http_request("POST", base + "/api/sessions", token, {"harness": "fixture", "workspace": "../outside"})
            assert status == 400, (status, body)
            status, body = http_request("POST", base + "/api/sessions", token, {"harness": "fixture", "workspace": "escape-link"})
            assert status == 400, (status, body)
            assert read_log(log) == [], read_log(log)

            status, body = http_request("POST", base + "/api/sessions", token, create_body)
            assert status == 201, (status, body)
            session_id = body["id"]
            session_base = base + "/api/sessions/" + session_id
            launch_entries = read_log(log)
            assert any(
                entry.get("kind") == "set_config" and entry.get("config") == "model" and entry.get("value") == "fixture-model"
                for entry in launch_entries
            ), launch_entries
            assert any(
                entry.get("kind") == "set_config" and entry.get("config") == "thought_level" and entry.get("value") == "low"
                for entry in launch_entries
            ), launch_entries
            status, listed = http_request("GET", base + "/api/sessions", token)
            assert status == 200 and len(listed) == 1, (status, listed)
            assert listed[0]["id"] == session_id, listed
            assert listed[0]["cwd"] == str(workspace.resolve()), listed
            assert isinstance(listed[0]["created_at_ms"], int) and listed[0]["created_at_ms"] > 0, listed

            status, controls = http_request("GET", session_base + "/controls", token)
            assert status == 200, (status, controls)
            config = controls.get("config_options") or []
            thought = next((item for item in config if item.get("category") == "thought_level"), None)
            boolean = next((item for item in config if item.get("id") == "brave_mode"), None)
            assert thought is not None and thought["kind"]["current_value"] == "low", controls
            assert boolean is not None and boolean["kind"] == {"type": "boolean", "current_value": False}, controls

            stream = open_stream(session_base + "/stream?after_seq=0", token)
            initial = read_sse_until(stream, lambda events: len(events) >= 2, "initial session events")
            assert initial[0]["event"] == "session_event" and initial[0]["data"]["kind"] == "session_created", initial
            assert initial[1]["data"]["kind"] == "harness_bound", initial
            stream_events = list(initial)
            assert_contiguous_sse(stream_events, 1)

            status, first_turn = http_request("POST", session_base + "/prompts", token, {"text": "first prompt"})
            assert status == 202, (status, first_turn)

            def permission_seen(events):
                return any(event["data"]["kind"] == "permission_requested" for event in events)

            permission_events = read_sse_until(stream, permission_seen, "permission request")
            stream_events.extend(permission_events)
            permission = next(event["data"] for event in permission_events if event["data"]["kind"] == "permission_requested")
            decision_id = permission["card"]["decision_id"]
            decision_url = session_base + "/permissions/" + decision_id

            status, busy_switch = http_request("POST", session_base + "/switch", token, {"harness": "switch-target"})
            assert status == 409, (status, busy_switch)

            status, cards = http_request("GET", session_base + "/decisions", token)
            assert status == 200, (status, cards)
            assert len(cards) == 1 and cards[0]["type"] == "permission" and cards[0]["card"]["decision_id"] == decision_id, cards

            barrier = threading.Barrier(2)
            outcomes = [None, None]

            def decide(index):
                barrier.wait()
                outcomes[index] = http_request("POST", decision_url, token, {"decision": "approve"})

            threads = [threading.Thread(target=decide, args=(index,)) for index in range(2)]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join(10)
            assert all(not thread.is_alive() for thread in threads)
            assert all(outcome is not None and outcome[0] == 200 for outcome in outcomes), outcomes
            statuses = sorted((outcome[1]["status"] for outcome in outcomes), reverse=True)
            assert statuses == ["resolved", "already_resolved"], outcomes

            def first_finished(events):
                return any(
                    event["data"]["kind"] == "prompt_finished" and event["data"].get("turn_id") == first_turn["turn_id"]
                    for event in events
                )

            first_completion = read_sse_until(stream, first_finished, "first prompt completion", 15)
            stream_events.extend(first_completion)
            assert_contiguous_sse(stream_events, 1)

            status, second_turn = http_request("POST", session_base + "/prompts", token, {"text": "second prompt"})
            assert status == 202, (status, second_turn)
            assert first_turn["turn_id"] != second_turn["turn_id"]

            def second_finished(events):
                return any(
                    event["data"]["kind"] == "prompt_finished" and event["data"].get("turn_id") == second_turn["turn_id"]
                    for event in events
                )

            completion_events = read_sse_until(stream, second_finished, "second prompt completion", 15)
            stream_events.extend(completion_events)
            assert_contiguous_sse(stream_events, 1)

            entries = wait_for(
                lambda: read_log(log)
                if len([entry for entry in read_log(log) if entry["kind"] == "finish" and entry["count"] == 2]) == 1
                else None,
                "second native completion",
            )
            prompts = [entry for entry in entries if entry["kind"] == "prompt"]
            permission_responses = [entry for entry in entries if entry["kind"] == "permission_response"]
            session_new = [entry for entry in entries if entry["kind"] == "session_new"]
            assert entries[0]["kind"] == "session_new", entries
            config_sets = [entry for entry in entries if entry["kind"] == "set_config"]
            assert [entry["config"] for entry in config_sets[:2]] == ["model", "thought_level"], entries
            assert config_sets[0]["value"] == "fixture-model" and config_sets[1]["value"] == "low", entries
            first_prompt_index = next(index for index, entry in enumerate(entries) if entry["kind"] == "prompt" and entry["count"] == 1)
            assert entries.index(config_sets[1]) < first_prompt_index, entries
            assert len(session_new) == 1 and session_new[0]["workspace"] == os.path.realpath(workspace), session_new
            assert len(permission_responses) == 1, permission_responses
            assert len(prompts) == 2, prompts
            assert [entry["count"] for entry in prompts] == [1, 2], prompts
            assert [entry["text"] for entry in prompts] == ["first prompt", "second prompt"], prompts
            first_finish = next(index for index, entry in enumerate(entries) if entry["kind"] == "finish" and entry["count"] == 1)
            second_prompt = next(index for index, entry in enumerate(entries) if entry["kind"] == "prompt" and entry["count"] == 2)
            assert first_finish < second_prompt, entries

            status, effort_result = http_request("POST", session_base + "/effort", token, {"thought_level": "medium"})
            assert status == 200 and effort_result == {"thought_level": "medium"}, (status, effort_result)
            status, controls = http_request("GET", session_base + "/controls", token)
            assert status == 200, (status, controls)
            thought = next((item for item in controls.get("config_options") or [] if item.get("category") == "thought_level"), None)
            assert thought is not None and thought["kind"]["current_value"] == "medium", controls
            status, page = http_request("GET", session_base + "/events?after_seq=0", token)
            assert status == 200, (status, page)
            stream_payloads = [event["data"] for event in stream_events]
            assert page == stream_payloads, (page, stream_payloads)
            sequences = [event["seq"] for event in page]
            assert sequences == list(range(1, len(page) + 1)), sequences

            stream.close()
            stream = None
            reconnected = open_stream(session_base + "/stream", token, {"Last-Event-ID": "2"})
            expected_suffix = page[2:]

            def suffix_complete(events):
                return len(events) >= len(expected_suffix)

            suffix = read_sse_until(reconnected, suffix_complete, "reconnect replay suffix")
            assert_contiguous_sse(suffix, 3)
            assert [event["data"] for event in suffix] == expected_suffix, (suffix, expected_suffix)
            reconnected.close()
            reconnected = None

            websocket_base = "ws://127.0.0.1:" + str(port) + "/api/sessions/" + session_id + "/ws"
            try:
                unauthorized = connect(websocket_base + "?after_seq=2", open_timeout=8, close_timeout=2, proxy=None)
            except InvalidStatus as error:
                assert error.response.status_code == 401, error.response.status_code
            else:
                unauthorized.close()
                raise AssertionError("unauthorized WebSocket upgrade accepted")

            with open_websocket(websocket_base + "?after_seq=2", token) as websocket:
                websocket_suffix = read_ws_until(
                    websocket,
                    lambda events: len(events) >= len(expected_suffix),
                    "WebSocket replay suffix",
                )
                assert_contiguous_events(websocket_suffix, 3)
                assert websocket_suffix == expected_suffix, (websocket_suffix, expected_suffix)
                websocket.send("write attempt")
                try:
                    websocket.recv(timeout=10)
                except ConnectionClosedError as error:
                    assert error.rcvd is not None and error.rcvd.code == 1008, error
                else:
                    raise AssertionError("WebSocket application input did not close the stream")

            status, replay_after_socket = http_request("GET", session_base + "/events?after_seq=0", token)
            assert status == 200 and replay_after_socket == page, (status, replay_after_socket, page)

            all_events = page
            assert len([event for event in all_events if event["kind"] == "permission_resolved"]) == 1, all_events
            submitted = next(index for index, event in enumerate(all_events) if event["kind"] == "prompt_submitted" and event.get("turn_id") == first_turn["turn_id"])
            second_queued = next(index for index, event in enumerate(all_events) if event["kind"] == "prompt_queued" and event["turn_id"] == second_turn["turn_id"])
            resolved = next(index for index, event in enumerate(all_events) if event["kind"] == "permission_resolved")
            assert submitted < resolved < second_queued, all_events

            live_cursor = page[-1]["seq"]
            with open_websocket(websocket_base + "?after_seq=" + str(live_cursor), token) as websocket:
                status, final_turn = http_request("POST", session_base + "/prompts", token, {"text": "final prompt"})
                assert status == 202, (status, final_turn)

                def final_finished(events):
                    return any(
                        event["kind"] == "prompt_finished" and event.get("turn_id") == final_turn["turn_id"]
                        for event in events
                    )

                live_events = read_ws_until(websocket, final_finished, "live WebSocket prompt completion")
                assert_contiguous_events(live_events, live_cursor + 1)
                status, live_suffix = http_request(
                    "GET",
                    session_base + "/events?after_seq=" + str(live_cursor),
                    token,
                )
                assert status == 200, (status, live_suffix)
                assert live_events == live_suffix, (live_events, live_suffix)
                page = page + live_suffix

            status, duplicate_resume = http_request("POST", session_base + "/resume", token)
            assert status == 409, (status, duplicate_resume)
            collision = subprocess.run(
                [
                    str(ROOT / "target" / "debug" / "acpc"),
                    "--data-dir",
                    str(data),
                    "--resume",
                    session_id,
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=10,
            )
            assert collision.returncode != 0
            assert "logical session is active in another client" in collision.stderr.decode("utf-8", errors="replace")
            assert [entry["kind"] for entry in read_log(log)].count("session_load") == 0, read_log(log)

            status, _ = http_request("DELETE", session_base, token)
            assert status == 204, status
            status, replay = http_request("GET", session_base + "/events?after_seq=0", token)
            assert status == 200 and replay == page, (status, replay, page)
            status, resumed = http_request("POST", session_base + "/resume", token)
            assert status == 201 and resumed == {"id": session_id}, (status, resumed)
            status, duplicate_resumed = http_request("POST", session_base + "/resume", token)
            assert status == 409, (status, duplicate_resumed)
            status, replay_after_resume = http_request("GET", session_base + "/events?after_seq=0", token)
            assert status == 200 and replay_after_resume == page, (status, replay_after_resume, page)
            kinds = [entry["kind"] for entry in read_log(log)]
            assert kinds.count("session_new") == 1 and kinds.count("session_load") == 1, read_log(log)
            status, _ = http_request("DELETE", session_base, token)
            assert status == 204, status
            status, listed_after_delete = http_request("GET", base + "/api/sessions", token)
            assert status == 200 and len(listed_after_delete) == 1, (status, listed_after_delete)
            assert listed_after_delete[0]["id"] == session_id, listed_after_delete
            assert listed_after_delete[0]["cwd"] == str(workspace.resolve()), listed_after_delete
            status, resumed_for_switch = http_request("POST", session_base + "/resume", token)
            assert status == 201 and resumed_for_switch == {"id": session_id}, (status, resumed_for_switch)
            from host_switch import check_switch

            check_switch(session_base, token, workspace, root, log, page)
            session_id = None
        finally:
            if session_id is not None:
                try:
                    if "base" in locals():
                        http_request("DELETE", base + "/api/sessions/" + session_id, token)
                except Exception:
                    pass
            for response in (stream, reconnected):
                if response is not None:
                    try:
                        response.close()
                    except Exception:
                        pass
            if process.poll() is None:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                    process.wait(timeout=5)
                except Exception:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except Exception:
                        pass
                    process.wait(timeout=5)
            stderr = process.stderr.read().decode("utf-8", errors="replace") if process.stderr else ""
            if process.returncode not in (0, -signal.SIGTERM, -signal.SIGKILL, None):
                raise AssertionError("host failed: " + stderr)
        log.unlink(missing_ok=True)
        restarted = subprocess.run(
            [
                str(acpc_executable()),
                "--data-dir",
                str(data),
                "--harness",
                "fixture",
                "--cwd",
                str(workspace),
                "--prompt",
                "restart check",
            ],
            capture_output=True,
            text=True,
            timeout=20,
        )
        assert restarted.returncode == 0, (restarted.returncode, restarted.stdout, restarted.stderr)
        entries = read_log(log)
        thought_updates = [
            entry for entry in entries
            if entry["kind"] == "set_config" and entry["config"] == "thought_level"
        ]
        assert len(thought_updates) == 1 and thought_updates[0]["value"] == "medium", entries
        first_prompt_index = next(index for index, entry in enumerate(entries) if entry["kind"] == "prompt")
        assert entries.index(thought_updates[0]) < first_prompt_index, entries


def main():
    if "--mock" in sys.argv:
        mock()
        return
    host_case()
    print("host ok")


if __name__ == "__main__":
    main()
