import fcntl
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

import concurrent.futures
import threading

import auth
from host import read_sse_event
from websockets.exceptions import ConnectionClosed, InvalidStatus
from websockets.sync.client import connect

ROOT = Path(__file__).resolve().parents[1]
IMAGE_REFERENCE = "docker.io/library/python:3.12-alpine"
SENTINEL = "ACPC_HOST_TEST_SENTINEL"

AGENT_SCRIPT = r'''
import json
import os
from pathlib import Path
import sys
import time


def require(condition):
    if not condition:
        raise SystemExit(2)


forms_mode = sys.argv[1:] == ["forms"]
require(os.getuid() != 0)
require(os.getcwd() == "/workspace")
Path("workspace-write-probe").write_text("ok", encoding="utf-8")
Path("/tmp/temp-write-probe").write_text("ok", encoding="utf-8")
require("ACPC_HOST_TEST_SENTINEL" not in os.environ)
with open("/proc/net/route", encoding="utf-8") as routes:
    route_lines = routes.read().splitlines()[1:]
require(not any(len(line.split()) > 1 and line.split()[1] == "00000000" for line in route_lines))
require(os.statvfs("/").f_flag & os.ST_RDONLY)


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


while True:
    message = read()
    if message is None:
        break
    method = message.get("method")
    request_id = message.get("id")
    params = message.get("params") or {}
    if method == "initialize":
        if forms_mode:
            require((params.get("capabilities") or {}).get("elicitation") == {"form": {}})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 2, "info": {"name": "hosted-form-fixture", "version": "0"}, "capabilities": {"session": {}}}})
        else:
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "hosted-runtime-fixture", "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}, "mcpCapabilities": {"stdio": False, "http": False}}}})
    elif method == "session/new":
        require(params.get("cwd") == "/workspace")
        write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "hosted-runtime-fixture"}})
    elif method == "session/set_model":
        require(params.get("modelId") == "fixture-model")
        write({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/prompt":
        session = params.get("sessionId")
        require(session == "hosted-runtime-fixture")
        prompt = params.get("prompt") or []
        text = prompt[0].get("text") if prompt and isinstance(prompt[0], dict) else ""
        if forms_mode:
            require(text == "secret form prompt")
            notify(session, {"sessionUpdate": "state_update", "state": "running"})
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})
            write({"jsonrpc": "2.0", "id": "secret-form-fixture", "method": "elicitation/create", "params": {"sessionId": session, "mode": "form", "message": "Choose ordinary details", "requestedSchema": {"type": "object", "properties": {"choice": {"type": "string", "oneOf": [{"const": "wire-value", "title": "Friendly label"}]}, "note": {"type": "string", "minLength": 2}}, "required": ["choice", "note"]}}})
            form_response = read()
            require(isinstance(form_response, dict) and form_response.get("id") == "secret-form-fixture")
            require(form_response.get("result") == {"action": "accept", "content": {"choice": "wire-value", "note": "only-the-agent-sees-this" + "\\" * 2200}})
            notify(session, {"sessionUpdate": "agent_message_chunk", "messageId": "form-answer", "content": {"type": "text", "text": "form follow-up answer"}})
            notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
            continue
        try:
            context = json.loads(text.splitlines()[-1])
        except Exception:
            context = None
        if isinstance(context, dict) and isinstance(context.get("message"), str):
            message_text = context["message"]
            if message_text == "cloud failing test":
                raise SystemExit(9)
            if message_text == "cloud held test":
                Path("/tmp/acpc-turn-ready").touch()
                deadline = time.monotonic() + 50
                while not Path("/tmp/acpc-turn-release").exists():
                    require(time.monotonic() < deadline)
                    time.sleep(0.025)
                answer = "cloud held answer"
            elif message_text == "cloud first test":
                require(not Path("durable-marker").exists())
                Path("durable-marker").write_text("chat-only", encoding="utf-8")
                require(context.get("project_instructions") == "Prefer plain text")
                require(context.get("history") == [])
                answer = "cloud first answer"
            elif message_text == "cloud follow-up test":
                require(Path("durable-marker").read_text(encoding="utf-8") == "chat-only")
                require(context.get("history") == [{"role": "user", "text": "cloud first test"}, {"role": "assistant", "text": "cloud first answer"}])
                answer = "cloud follow-up answer"
            elif message_text == "cloud retry test":
                require(context.get("history") == [{"role": "user", "text": "cloud held test"}, {"role": "assistant", "text": "cloud held answer"}])
                answer = "cloud retry answer"
            else:
                raise SystemExit(2)
        elif text == "secret wait for stop":
            notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "reply started"}})
            cancel = read()
            require(isinstance(cancel, dict) and cancel.get("method") == "session/cancel" and cancel.get("params", {}).get("sessionId") == session)
            write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "cancelled"}})
            continue
        elif text == "secret queued follow-up":
            answer = "queued follow-up delivered"
        else:
            require(text == "secret fixture prompt")
            write({"jsonrpc": "2.0", "id": "fixture-secret-permission", "method": "session/request_permission", "params": {"sessionId": session, "toolCall": {"toolCallId": "secret-tool", "title": "Read fixture", "kind": "read", "rawInput": {"path": "fixture.txt"}}, "options": [{"optionId": "allow-fixture", "name": "Allow once", "kind": "allow_once"}, {"optionId": "reject-fixture", "name": "Reject once", "kind": "reject_once"}]}})
            permission_response = read()
            require(isinstance(permission_response, dict) and permission_response.get("id") == "fixture-secret-permission")
            require(permission_response.get("result") == {"outcome": {"outcome": "selected", "optionId": "allow-fixture"}})
            answer = "secret fixture answer"
        notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": answer}})
        write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
'''


def open_hosted_stream(port, path, credentials, after=None):
    headers = {"Host": auth.HOST}
    headers.update(credentials)
    if after is not None:
        headers["Last-Event-ID"] = str(after)
    request = urllib.request.Request("http://127.0.0.1:" + str(port) + path, headers=headers)
    return urllib.request.urlopen(request, timeout=5)


def open_hosted_ws(port, path, credentials=None, **headers):
    merged = dict(credentials or {})
    merged.update(headers)
    return connect(
        "ws://" + auth.HOST + path,
        sock=socket.create_connection(("127.0.0.1", port), timeout=5),
        additional_headers=merged,
        proxy=None,
        open_timeout=5,
        close_timeout=2,
    )


def rejected_ws(port, path, credentials=None, **headers):
    try:
        websocket = open_hosted_ws(port, path, credentials, **headers)
    except InvalidStatus as error:
        return error.response.status_code
    websocket.close()
    raise AssertionError("websocket unexpectedly upgraded")


def expect_ws_close(websocket, expected, timeout=5):
    try:
        websocket.recv(timeout=timeout)
    except ConnectionClosed as error:
        if error.rcvd is not None and error.rcvd.code == expected:
            return
        raise AssertionError("websocket closed with unexpected code")
    raise AssertionError("websocket did not close")


def read_ws_events(websocket, count):
    return [json.loads(websocket.recv(timeout=5)) for _ in range(count)]


def read_stream_events(response, count):
    events = []
    for _ in range(count):
        fields = read_sse_event(response, time.monotonic() + 5)
        data = fields.get("data")
        if fields.get("event") != "session_event" or int(fields.get("id")) != data.get("seq"):
            raise AssertionError("hosted SSE envelope mismatch")
        events.append(data)
    return events


def executable():
    return ROOT / "target" / "debug" / "acpc-host"


def run_podman(args):
    return subprocess.run(["podman"] + args, capture_output=True, text=True, timeout=20)


def hosted_containers():
    result = run_podman(["ps", "-aq", "--filter", "label=io.acpc.role=hosted"])
    if result.returncode != 0:
        raise AssertionError("could not list hosted runtime containers")
    return {line for line in result.stdout.splitlines() if line}


def assert_container_set(expected):
    actual = hosted_containers()
    if actual != expected:
        raise AssertionError("hosted runtime container set changed")


def write_config(path, podman, image, args, workspace_root=None, cloud_targets=False):
    config = {
        "podman": podman,
        "image": image,
        "command": "/usr/local/bin/python",
        "args": args,
    }
    if cloud_targets:
        config.update(
            default_target="fixture",
            targets={
                "fixture": {
                    "image": image,
                    "command": config["command"],
                    "args": args,
                    "default_model": "fixture-model",
                    "models": {
                        "fixture-model": {
                            "tokenizer": "cl100k_base",
                            "context_tokens": 16384,
                            "reserve_tokens": 2048,
                        }
                    },
                }
            },
        )
    if workspace_root is not None:
        config["workspace_root"] = str(workspace_root)
    path.write_text(json.dumps(config), encoding="utf-8")


def run_probe(config):
    environment = os.environ.copy()
    environment[SENTINEL] = "host-only-test-value"
    return subprocess.run([str(executable()), "--check-hosted-runtime", str(config)], capture_output=True, text=True, timeout=30, env=environment)


def secret_events(port, chat_id, credentials, after_seq=0):
    status, body, _ = auth.request(
        port,
        "GET",
        "/api/secret-chats/" + chat_id + "/events?after_seq=" + str(after_seq),
        headers=credentials,
    )
    if status != 200:
        raise AssertionError("secret chat replay failed with status " + str(status))
    return body


def secret_case(root, valid_config, initial_containers):
    with auth.auth_fixture() as (auth_root, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(valid_config)]
        with auth.running_host(command, environment) as port:
            status, _, _ = auth.request(port, "POST", "/api/secret-chats")
            if status != 401:
                raise AssertionError("unauthenticated secret chat creation did not return 401")
            first = auth.native_auth(port, smtp, "allowed@example.test")
            second = auth.native_auth(port, smtp, "second@example.test")
            status, created, _ = auth.request(port, "POST", "/api/secret-chats", headers=first)
            if status != 201 or not isinstance(created, dict) or not created.get("id"):
                raise AssertionError("secret chat creation failed")
            chat_id = created["id"]
            chat_path = "/api/secret-chats/" + chat_id
            unknown_path = "/api/secret-chats/00000000-0000-0000-0000-000000000000"
            for path, credentials, method in (
                (chat_path + "/events", second, "GET"),
                (chat_path, second, "DELETE"),
                (unknown_path + "/events", first, "GET"),
                (unknown_path, first, "DELETE"),
            ):
                status, _, _ = auth.request(port, method, path, headers=credentials)
                if status != 404:
                    raise AssertionError("foreign or unknown secret chat did not return 404")

            events = secret_events(port, chat_id, first)
            if [event.get("kind") for event in events] != ["session_created", "harness_bound"]:
                raise AssertionError("initial secret chat events mismatch")
            if [event.get("seq") for event in events] != [1, 2]:
                raise AssertionError("initial secret chat sequence mismatch")
            if events[1].get("harness_id") != "hosted" or events[1].get("cwd") != "/workspace":
                raise AssertionError("secret chat harness binding mismatch")

            if auth.request(port, "GET", chat_path + "/stream", headers=second)[0] != 404:
                raise AssertionError("foreign secret stream did not return 404")
            if auth.request(port, "GET", chat_path + "/stream")[0] != 401:
                raise AssertionError("unauthenticated secret stream did not return 401")
            if rejected_ws(port, chat_path + "/ws?after_seq=2") != 401:
                raise AssertionError("unauthenticated secret websocket did not return 401")
            if rejected_ws(port, chat_path + "/ws?after_seq=2", second) != 404:
                raise AssertionError("foreign secret websocket did not return 404")
            if rejected_ws(port, chat_path + "/ws?after_seq=2", first, Origin="https://evil.example.test") != 403:
                raise AssertionError("foreign-origin secret websocket did not return 403")
            response = open_hosted_stream(port, chat_path + "/stream?after_seq=0", first, after=2)
            if response.headers.get("Cache-Control") != "no-store" or not response.headers.get("Content-Type", "").startswith("text/event-stream"):
                raise AssertionError("secret stream response headers mismatch")
            websocket = open_hosted_ws(port, chat_path + "/ws?after_seq=2", first, Origin=auth.PUBLIC_ORIGIN)
            status, accepted, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "secret fixture prompt"},
                first,
            )
            if status != 202 or not isinstance(accepted, dict) or not accepted.get("turn_id"):
                raise AssertionError("secret chat prompt was not accepted")
            delivered = read_stream_events(response, 3)
            if [event.get("kind") for event in delivered] != ["prompt_queued", "prompt_submitted", "permission_requested"]:
                raise AssertionError("secret stream did not surface the permission request")
            decision_id = delivered[2].get("card", {}).get("decision_id")
            if not isinstance(decision_id, str):
                raise AssertionError("secret permission card has no decision id")
            permission_path = chat_path + "/permissions/" + decision_id
            if auth.request(port, "POST", permission_path, {"decision": "approve"})[0] != 401:
                raise AssertionError("unauthenticated permission decision did not return 401")
            if auth.request(port, "POST", permission_path, {"decision": "approve"}, second)[0] != 404:
                raise AssertionError("foreign permission decision did not return 404")
            evil = dict(first)
            evil["Origin"] = "https://evil.example.test"
            if auth.request(port, "POST", permission_path, {"decision": "approve"}, evil)[0] != 403:
                raise AssertionError("foreign-origin permission decision did not return 403")
            barrier = threading.Barrier(2, timeout=5)

            def post_decision():
                barrier.wait()
                return auth.request(port, "POST", permission_path, {"decision": "approve"}, first)

            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                outcomes = list(pool.map(lambda _: post_decision(), range(2)))
            if [status for status, _, _ in outcomes] != [200, 200]:
                raise AssertionError("concurrent permission decisions were not accepted")
            if sorted((body or {}).get("status") for _, body, _ in outcomes) != ["already_resolved", "resolved"]:
                raise AssertionError("concurrent permission decisions did not resolve exactly once")
            delivered += read_stream_events(response, 3)
            if delivered != secret_events(port, chat_id, first, after_seq=2):
                raise AssertionError("secret stream events did not match replay")
            if read_ws_events(websocket, len(delivered)) != delivered:
                raise AssertionError("secret websocket events did not match stream")
            deadline = time.monotonic() + 5
            while True:
                events = secret_events(port, chat_id, first)
                if any(event.get("kind") == "prompt_finished" for event in events):
                    break
                if time.monotonic() >= deadline:
                    raise AssertionError("timed out waiting for secret chat prompt completion")
                time.sleep(0.05)
            sequences = [event.get("seq") for event in events]
            if sequences != list(range(1, len(sequences) + 1)):
                raise AssertionError("secret chat event sequence is not contiguous")
            answers = [
                event
                for event in events
                if event.get("kind") == "agent_update"
                and event.get("update", {}).get("sessionUpdate") == "agent_message_chunk"
            ]
            if len(answers) != 1 or answers[0].get("update", {}).get("content", {}).get("text") != "secret fixture answer":
                raise AssertionError("secret chat canonical answer mismatch")
            replay = secret_events(port, chat_id, first, after_seq=2)
            if [event.get("kind") for event in replay] != [
                "prompt_queued",
                "prompt_submitted",
                "permission_requested",
                "permission_resolved",
                "agent_update",
                "prompt_finished",
            ]:
                raise AssertionError("secret chat replay slice mismatch")

            status, accepted, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "secret wait for stop"},
                first,
            )
            if status != 202 or not isinstance(accepted, dict) or not accepted.get("turn_id"):
                raise AssertionError("secret slow prompt was not accepted")
            slow_turn = accepted["turn_id"]
            started = read_stream_events(response, 3)
            if [event.get("kind") for event in started] != ["prompt_queued", "prompt_submitted", "agent_update"]:
                raise AssertionError("secret slow turn start events mismatch")
            if started[2].get("update", {}).get("content", {}).get("text") != "reply started":
                raise AssertionError("secret slow turn chunk mismatch")
            cancel_active = chat_path + "/turns/" + slow_turn + "/cancel"
            if auth.request(port, "POST", cancel_active, headers=second)[0] != 404:
                raise AssertionError("foreign turn cancellation did not return 404")
            if auth.request(port, "POST", cancel_active)[0] != 401:
                raise AssertionError("unauthenticated turn cancellation did not return 401")
            if auth.request(port, "POST", cancel_active, headers=evil)[0] != 403:
                raise AssertionError("foreign-origin turn cancellation did not return 403")
            status, accepted, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "secret queued follow-up"},
                first,
            )
            if status != 202 or not isinstance(accepted, dict) or not accepted.get("turn_id"):
                raise AssertionError("secret follow-up prompt was not accepted")
            follow_turn = accepted["turn_id"]
            tail = read_stream_events(response, 6)
            if [event.get("kind") for event in tail] != [
                "prompt_queued",
                "prompt_cancel_requested",
                "prompt_cancelled",
                "prompt_submitted",
                "agent_update",
                "prompt_finished",
            ]:
                raise AssertionError("secret cancellation event sequence mismatch")
            if tail[1].get("turn_id") != slow_turn or tail[2].get("turn_id") != slow_turn:
                raise AssertionError("secret cancellation did not track the active turn")
            if tail[5].get("turn_id") != follow_turn:
                raise AssertionError("secret follow-up completion did not track the queued turn")
            if tail[4].get("update", {}).get("content", {}).get("text") != "queued follow-up delivered":
                raise AssertionError("secret follow-up answer mismatch")
            cancel_finished = chat_path + "/turns/" + follow_turn + "/cancel"
            status, body, _ = auth.request(port, "POST", cancel_finished, headers=first)
            if status != 200 or body != {"requested": False}:
                raise AssertionError("finished turn cancellation did not report requested false")
            status, body, _ = auth.request(port, "POST", cancel_active, headers=first)
            if status != 200 or body != {"requested": False}:
                raise AssertionError("already-cancelled turn cancellation did not report requested false")
            status, accepted, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "secret wait for stop"},
                first,
            )
            if status != 202 or not isinstance(accepted, dict) or not accepted.get("turn_id"):
                raise AssertionError("second secret slow prompt was not accepted")
            second_slow = accepted["turn_id"]
            started2 = read_stream_events(response, 3)
            if [event.get("kind") for event in started2] != ["prompt_queued", "prompt_submitted", "agent_update"]:
                raise AssertionError("second secret slow turn start events mismatch")
            cancel_second = chat_path + "/turns/" + second_slow + "/cancel"
            status, body, _ = auth.request(port, "POST", cancel_second, headers=first)
            if status != 200 or body != {"requested": True}:
                raise AssertionError("owner turn cancellation did not report requested true")
            status, body, _ = auth.request(port, "POST", cancel_second, headers=first)
            if status != 200 or body != {"requested": False}:
                raise AssertionError("repeated turn cancellation did not report requested false")
            cancel_events = read_stream_events(response, 2)
            if [event.get("kind") for event in cancel_events] != ["prompt_cancel_requested", "prompt_cancelled"]:
                raise AssertionError("owner cancellation event sequence mismatch")
            if cancel_events[0].get("turn_id") != second_slow or cancel_events[1].get("turn_id") != second_slow:
                raise AssertionError("owner cancellation did not track the second slow turn")
            expected_ws = started + tail + started2 + cancel_events
            if read_ws_events(websocket, len(expected_ws)) != expected_ws:
                raise AssertionError("secret websocket cancellation events did not match stream")

            status, _, _ = auth.request(port, "DELETE", chat_path, headers=first)
            if status != 204:
                raise AssertionError("owner secret chat delete did not return 204")
            if response.readline() != b"":
                raise AssertionError("secret stream did not close with the chat")
            response.close()
            expect_ws_close(websocket, 1000)
            websocket.close()
            status, _, _ = auth.request(port, "GET", chat_path + "/events", headers=first)
            if status != 404:
                raise AssertionError("closed secret chat replay did not return 404")
            if auth.request(port, "POST", permission_path, {"decision": "approve"}, first)[0] != 404:
                raise AssertionError("closed secret chat permission did not return 404")
            if auth.request(port, "POST", cancel_active, headers=first)[0] != 404:
                raise AssertionError("closed secret chat cancellation did not return 404")
            status, _, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "after close"},
                first,
            )
            if status != 404:
                raise AssertionError("closed secret chat prompt did not return 404")
            if list(root.rglob("events.sqlite3")) or list(root.rglob("session-leases")) or list(auth_root.rglob("events.sqlite3")) or list(auth_root.rglob("session-leases")):
                raise AssertionError("secret chat wrote local event state")
            assert_container_set(initial_containers)
        with auth.running_host(command, environment) as port:
            if auth.request(port, "GET", "/api/auth/session", headers=first)[0] != 401:
                raise AssertionError("old hosted auth token survived restart")
            replacement = auth.native_auth(port, smtp, "allowed@example.test")
            if auth.request(port, "GET", chat_path + "/events", headers=replacement)[0] != 404:
                raise AssertionError("secret chat survived hosted auth restart")
            if auth.request(port, "GET", "/api/sessions", headers=replacement)[0] != 404:
                raise AssertionError("hosted auth unexpectedly exposed local sessions")
            assert_container_set(initial_containers)


def form_case(root, forms_config, initial_containers):
    with auth.auth_fixture() as (auth_root, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(forms_config)]
        with auth.running_host(command, environment) as port:
            first = auth.native_auth(port, smtp, "allowed@example.test")
            second = auth.native_auth(port, smtp, "second@example.test")
            status, created, _ = auth.request(port, "POST", "/api/secret-chats", headers=first)
            if status != 201 or not isinstance(created, dict) or not created.get("id"):
                raise AssertionError("form secret chat creation failed")
            chat_id = created["id"]
            chat_path = "/api/secret-chats/" + chat_id
            unknown_form = chat_path + "/forms/00000000-0000-0000-0000-000000000000"
            if auth.request(port, "GET", unknown_form, headers=first)[0] != 404:
                raise AssertionError("pending-free form GET did not return 404")
            if auth.request(port, "GET", unknown_form, headers=second)[0] != 404:
                raise AssertionError("foreign pending-free form GET did not return 404")
            status, body, _ = auth.request(port, "POST", unknown_form, {"action": "accept", "content": {}}, first)
            if status != 200 or body != {"status": "unknown"}:
                raise AssertionError("unknown form decision did not acknowledge unknown")
            note_value = "only-the-agent-sees-this" + "\\" * 2200
            response = open_hosted_stream(port, chat_path + "/stream?after_seq=0", first, after=2)
            status, _, _ = auth.request(port, "POST", chat_path + "/prompts", {"text": "secret form prompt"}, first)
            if status != 202:
                raise AssertionError("form prompt was not accepted")
            opening = read_stream_events(response, 4)
            if [event.get("kind") for event in opening] != ["prompt_queued", "prompt_submitted", "agent_update", "elicitation_requested"]:
                raise AssertionError("form opening event sequence mismatch")
            card = opening[3].get("card") or {}
            decision_id = card.get("decision_id")
            if not isinstance(decision_id, str) or card.get("message") != "Choose ordinary details":
                raise AssertionError("form card mismatch")
            form_path = chat_path + "/forms/" + decision_id
            if auth.request(port, "GET", form_path)[0] != 401:
                raise AssertionError("unauthenticated form GET did not return 401")
            if auth.request(port, "GET", form_path, headers=second)[0] != 404:
                raise AssertionError("foreign form GET did not return 404")
            status, view, _ = auth.request(port, "GET", form_path, headers=first)
            if status != 200 or not isinstance(view, dict):
                raise AssertionError("owner form GET failed")
            fields = {field.get("name"): field for field in view.get("fields", [])}
            if fields.get("choice", {}).get("choices") != [{"value": "wire-value", "label": "Friendly label"}]:
                raise AssertionError("form choice view mismatch")
            note = fields.get("note", {})
            if note.get("kind") != "string" or note.get("required") is not True:
                raise AssertionError("form note view mismatch")
            status, body, _ = auth.request(
                port,
                "POST",
                form_path,
                {"action": "accept", "content": {"choice": "wrong-value", "note": note_value}},
                first,
            )
            if status != 200 or body != {"status": "invalid"}:
                raise AssertionError("invalid form accept was not rejected as invalid")
            if auth.request(port, "GET", form_path, headers=first)[0] != 200:
                raise AssertionError("form did not remain open after invalid decision")
            if auth.request(
                port,
                "POST",
                form_path,
                {"action": "accept", "content": {"choice": "wire-value", "note": note_value}},
                second,
            )[0] != 404:
                raise AssertionError("foreign form POST did not return 404")
            status, body, _ = auth.request(
                port,
                "POST",
                form_path,
                {"action": "accept", "content": {"choice": "wire-value", "note": note_value}},
                first,
            )
            if status != 200 or body != {"status": "resolved"}:
                raise AssertionError("valid form accept did not resolve")
            status, body, _ = auth.request(
                port,
                "POST",
                form_path,
                {"action": "accept", "content": {"choice": "wire-value", "note": note_value}},
                first,
            )
            if status != 200 or body != {"status": "already_resolved"}:
                raise AssertionError("duplicate form accept did not acknowledge already_resolved")
            terminal = read_stream_events(response, 4)
            if [event.get("kind") for event in terminal] != ["elicitation_resolved", "agent_update", "agent_update", "prompt_finished"]:
                raise AssertionError("form terminal event sequence mismatch")
            if terminal[0].get("decision_id") != decision_id or terminal[0].get("outcome") != "accepted":
                raise AssertionError("form resolution outcome mismatch")
            if terminal[1].get("update", {}).get("content", {}).get("text") != "form follow-up answer":
                raise AssertionError("form answer chunk mismatch")
            if auth.request(port, "GET", form_path, headers=first)[0] != 404:
                raise AssertionError("resolved form GET did not return 404")
            replay = secret_events(port, chat_id, first, after_seq=2)
            serialized = json.dumps(replay)
            forbidden = ["Friendly label", "requestedSchema", "minLength", "oneOf"]
            leaked = [value for value in forbidden if value in serialized]
            if leaked:
                raise AssertionError(f"form schema material leaked into canonical replay: {leaked}")
            resolutions = [event for event in replay if event.get("kind") == "elicitation_resolved"]
            if len(resolutions) != 1:
                raise AssertionError(f"canonical replay missing the form resolution: {replay}")
            answers = resolutions[0].get("answers") or []
            choice = next((row for row in answers if row.get("question") == "choice"), None)
            if not choice or choice.get("answer") != "wire-value":
                raise AssertionError(f"chosen answer missing from persisted resolution: {answers}")
            note = next((row for row in answers if row.get("question") == "note"), None)
            if not note or note.get("answer") != note_value:
                raise AssertionError(f"note answer missing from persisted resolution: {answers}")
            response.close()
            status, _, _ = auth.request(port, "DELETE", chat_path, headers=first)
            if status != 204:
                raise AssertionError("form secret chat delete did not return 204")
            if list(root.rglob("events.sqlite3")) or list(root.rglob("session-leases")) or list(auth_root.rglob("events.sqlite3")) or list(auth_root.rglob("session-leases")):
                raise AssertionError("secret form wrote local event state")
            assert_container_set(initial_containers)


def cloud_events(port, chat_id, credentials, after_seq=0):
    status, body, _ = auth.request(
        port,
        "GET",
        "/api/cloud/chats/" + chat_id + "/events?after_seq=" + str(after_seq),
        headers=credentials,
    )
    if status != 200:
        raise AssertionError("cloud chat replay failed with status " + str(status))
    return body


def post_cloud_turn(port, chat_id, credentials, text, after_seq, *, timeout=10):
    return auth.request(
        port,
        "POST",
        "/api/cloud/chats/" + chat_id + "/prompts",
        {"text": text, "after_seq": after_seq},
        credentials,
        timeout=timeout,
    )


def assert_cloud_turn(events, chat_id, first_seq, text, answer):
    if len(events) != 3:
        raise AssertionError("cloud turn did not contain exactly three events")
    if [event.get("kind") for event in events] != ["prompt_submitted", "agent_update", "prompt_finished"]:
        raise AssertionError("cloud turn event kinds mismatch")
    if [event.get("seq") for event in events] != [first_seq, first_seq + 1, first_seq + 2]:
        raise AssertionError("cloud turn event sequence mismatch")
    if any(event.get("logical_session_id") != chat_id for event in events):
        raise AssertionError("cloud turn logical session mismatch")
    turn_id = events[0].get("turn_id")
    if not turn_id or events[2].get("turn_id") != turn_id:
        raise AssertionError("cloud turn id mismatch")
    update = events[1].get("update") or {}
    if events[0].get("text") != text or update.get("messageId") != turn_id or update.get("content", {}).get("text") != answer:
        raise AssertionError("cloud turn canonical content mismatch")


def wait_for_held_turn(initial_containers, pending):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if pending.done():
            raise AssertionError(("held turn returned before gate", pending.result()))
        started = hosted_containers() - initial_containers
        for container in started:
            ready = run_podman(["exec", container, "/usr/local/bin/python", "-c", "from pathlib import Path; raise SystemExit(not Path('/tmp/acpc-turn-ready').is_file())"])
            if ready.returncode == 0:
                return container
        time.sleep(0.05)
    raise AssertionError("timed out waiting for held turn")


def ephemeral_turn_admission_case(valid_config, initial_containers):
    with auth.auth_fixture(catalog=True) as (_, smtp, command, environment):
        with auth.running_host(command + ["--secret-chat-runtime", str(valid_config)], environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            foreign = auth.native_auth(port, smtp, "second@example.test")
            status, project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "temp workspace project", "instructions": "Prefer plain text"}, owner)
            assert status == 201, (status, project)

            def create_chat(title):
                status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": title, "project_id": project["id"]}, owner)
                assert status == 201, (status, chat)
                return chat["id"]

            chat = create_chat("held chat")
            other = create_chat("independent chat")
            with concurrent.futures.ThreadPoolExecutor(max_workers=1) as executor:
                pending = executor.submit(post_cloud_turn, port, chat, owner, "cloud held test", 0, timeout=60)
                container = wait_for_held_turn(initial_containers, pending)
                try:
                    status, busy, _ = post_cloud_turn(port, chat, owner, "cloud first test", 0)
                    assert (status, busy) == (409, "cloud chat turn already running"), (status, busy)
                    status, inaccessible, _ = post_cloud_turn(port, chat, foreign, "cloud first test", 0)
                    assert status == 404, (status, inaccessible)
                    assert cloud_events(port, chat, owner) == []
                    status, independent, _ = post_cloud_turn(port, other, owner, "cloud first test", 0)
                    assert status == 200, (status, independent)
                    assert_cloud_turn(independent, other, 1, "cloud first test", "cloud first answer")
                finally:
                    released = run_podman(["exec", container, "/usr/local/bin/python", "-c", "from pathlib import Path; Path('/tmp/acpc-turn-release').touch()"])
                    assert released.returncode == 0, released.stderr
                status, events, _ = pending.result(timeout=20)
            assert status == 200, (status, events)
            assert_cloud_turn(events, chat, 1, "cloud held test", "cloud held answer")
            assert cloud_events(port, chat, owner) == events
            status, stale, _ = post_cloud_turn(port, chat, owner, "cloud first test", 0)
            assert (status, stale) == (409, "cloud chat cursor changed"), (status, stale)
            status, failure, _ = post_cloud_turn(port, chat, owner, "cloud failing test", 3)
            assert status == 502, (status, failure)
            assert cloud_events(port, chat, owner, after_seq=3) == []
            status, retry, _ = post_cloud_turn(port, chat, owner, "cloud retry test", 3)
            assert status == 200, (status, retry)
            assert_cloud_turn(retry, chat, 4, "cloud retry test", "cloud retry answer")
            assert_container_set(initial_containers)


def durable_case(root, workspace_root, valid_config, initial_containers):
    with auth.auth_fixture(catalog=True) as (auth_root, smtp, command, environment):
        runtime_command = command + ["--secret-chat-runtime", str(valid_config)]
        with auth.running_host(command, environment) as port:
            first = auth.native_auth(port, smtp, "allowed@example.test")
            second = auth.native_auth(port, smtp, "second@example.test")
            status, project, _ = auth.request(
                port,
                "POST",
                "/api/cloud/projects",
                {"title": "cloud project", "instructions": "Prefer plain text"},
                first,
            )
            if status != 201:
                raise AssertionError("cloud project creation failed")
            status, chat, _ = auth.request(
                port,
                "POST",
                "/api/cloud/chats",
                {"title": "cloud chat", "project_id": project["id"]},
                first,
            )
            if status != 201:
                raise AssertionError("cloud chat creation failed")
            chat_id = chat["id"]
            if cloud_events(port, chat_id, first) != []:
                raise AssertionError("new cloud chat replay was not empty")
            unknown = "00000000-0000-0000-0000-000000000000"
            for candidate, credentials in ((chat_id, second), (unknown, first)):
                status, _, _ = auth.request(port, "GET", "/api/cloud/chats/" + candidate + "/events", headers=credentials)
                if status != 404:
                    raise AssertionError("foreign or unknown cloud chat did not return 404")
            status, _, _ = post_cloud_turn(port, chat_id, first, "cloud first test", 0)
            if status != 503:
                raise AssertionError("cloud turn without runtime did not return 503")
        with auth.running_host(runtime_command, environment) as port:
            first = auth.native_auth(port, smtp, "allowed@example.test")
            status, first_events, _ = post_cloud_turn(port, chat_id, first, "cloud first test", 0)
            if status != 200:
                raise AssertionError("first cloud turn failed with status " + str(status))
            assert_cloud_turn(first_events, chat_id, 1, "cloud first test", "cloud first answer")
            status, _, _ = post_cloud_turn(port, chat_id, first, "cloud follow-up test", 0)
            if status != 409:
                raise AssertionError("stale cloud turn did not return 409")
            status, _, _ = post_cloud_turn(port, chat_id, first, "cloud failing test", 3)
            if status != 502:
                raise AssertionError("failing cloud turn did not return 502")
            if cloud_events(port, chat_id, first, after_seq=3) != []:
                raise AssertionError("failed cloud turn was partially committed")
            assert_container_set(initial_containers)
        with auth.running_host(runtime_command, environment) as port:
            first = auth.native_auth(port, smtp, "allowed@example.test")
            second = auth.native_auth(port, smtp, "second@example.test")
            if cloud_events(port, chat_id, first) != first_events:
                raise AssertionError("durable cloud replay did not survive restart")
            status, _, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat_id + "/events", headers=second)
            if status != 404:
                raise AssertionError("foreign cloud chat was accessible after restart")
            response = open_hosted_stream(port, "/api/cloud/chats/" + chat_id + "/stream?after_seq=0", first, after=2)
            if read_stream_events(response, 1) != [first_events[2]]:
                raise AssertionError("cloud stream replay event mismatch")
            websocket = open_hosted_ws(port, "/api/cloud/chats/" + chat_id + "/ws?after_seq=0", first, **{"Last-Event-ID": "2"})
            if read_ws_events(websocket, 1) != [first_events[2]]:
                raise AssertionError("cloud websocket replay event mismatch")
            lock_path = workspace_root / (chat_id + ".lock")
            with open(lock_path, "rb") as held:
                fcntl.flock(held, fcntl.LOCK_EX)
                status, busy, _ = post_cloud_turn(port, chat_id, first, "cloud follow-up test", 3)
                if status != 409 or busy != "hosted chat workspace busy":
                    raise AssertionError("locked cloud workspace did not return the fixed 409")
                fcntl.flock(held, fcntl.LOCK_UN)
            status, follow_events, _ = post_cloud_turn(port, chat_id, first, "cloud follow-up test", 3)
            if status != 200:
                raise AssertionError("follow-up cloud turn failed with status " + str(status))
            assert_cloud_turn(follow_events, chat_id, 4, "cloud follow-up test", "cloud follow-up answer")
            if read_stream_events(response, 3) != follow_events:
                raise AssertionError("cloud stream committed events mismatch")
            if read_ws_events(websocket, 3) != follow_events:
                raise AssertionError("cloud websocket committed events mismatch")
            if cloud_events(port, chat_id, first, after_seq=3) != follow_events:
                raise AssertionError("cloud follow-up replay slice mismatch")
            status, second_project, _ = auth.request(
                port,
                "POST",
                "/api/cloud/projects",
                {"title": "cloud project", "instructions": "Prefer plain text"},
                second,
            )
            if status != 201:
                raise AssertionError("second cloud project creation failed")
            status, second_chat, _ = auth.request(
                port,
                "POST",
                "/api/cloud/chats",
                {"title": "cloud chat", "project_id": second_project["id"]},
                second,
            )
            if status != 201:
                raise AssertionError("second cloud chat creation failed")
            second_chat_id = second_chat["id"]
            sibling = workspace_root / "sibling-fixture"
            sibling.mkdir()
            (sibling / "durable-marker").write_text("chat-only", encoding="utf-8")
            symlink = workspace_root / second_chat_id
            symlink.symlink_to(sibling)
            status, _, _ = post_cloud_turn(port, second_chat_id, second, "cloud first test", 0)
            if status != 503:
                raise AssertionError("symlinked cloud workspace did not return 503")
            if cloud_events(port, second_chat_id, second) != []:
                raise AssertionError("rejected workspace turn was committed")
            symlink.unlink()
            status, second_events, _ = post_cloud_turn(port, second_chat_id, second, "cloud first test", 0)
            if status != 200:
                raise AssertionError("second cloud turn failed with status " + str(status))
            assert_cloud_turn(second_events, second_chat_id, 1, "cloud first test", "cloud first answer")
            first_marker = workspace_root / chat_id / "durable-marker"
            second_marker = workspace_root / second_chat_id / "durable-marker"
            if first_marker.read_text(encoding="utf-8") != "chat-only" or second_marker.read_text(encoding="utf-8") != "chat-only":
                raise AssertionError("cloud workspace markers are not separate per chat")
            status, _, _ = post_cloud_turn(port, chat_id, second, "cloud first test", 0)
            if status != 404:
                raise AssertionError("foreign cloud turn did not return 404")
            readonly = open_hosted_ws(port, "/api/cloud/chats/" + chat_id + "/ws?after_seq=6", first)
            readonly.send("read-only check")
            expect_ws_close(readonly, 1008)
            readonly.close()
            status, _, _ = auth.request(port, "POST", "/api/auth/logout", headers=first)
            if status != 204:
                raise AssertionError("cloud stream test logout failed")
            if response.readline() != b"":
                raise AssertionError("cloud stream did not close after logout")
            response.close()
            expect_ws_close(websocket, 1000)
            websocket.close()
            if auth.request(port, "GET", "/api/cloud/chats/" + chat_id + "/stream", headers=first)[0] != 401:
                raise AssertionError("revoked cloud stream credentials did not return 401")
            if rejected_ws(port, "/api/cloud/chats/" + chat_id + "/ws?after_seq=0", first) != 401:
                raise AssertionError("revoked cloud websocket credentials did not return 401")
            if list(root.rglob("events.sqlite3")) or list(root.rglob("session-leases")) or list(auth_root.rglob("events.sqlite3")) or list(auth_root.rglob("session-leases")):
                raise AssertionError("durable cloud turn wrote local event state")
            assert_container_set(initial_containers)


def main():
    podman = shutil.which("podman")
    if not podman:
        raise AssertionError("podman is not installed")
    info = run_podman(["info", "--format", "{{.Host.Security.Rootless}}"])
    if info.returncode != 0 or info.stdout.strip() != "true":
        raise AssertionError("rootless Podman is unavailable for the fixture")
    inspect = run_podman(["image", "inspect", IMAGE_REFERENCE, "--format", "{{.Id}}"])
    if inspect.returncode != 0:
        raise AssertionError("fixture image is not available locally")
    image_id = inspect.stdout.strip()
    if not image_id.startswith("sha256:"):
        image_id = "sha256:" + image_id
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", image_id):
        raise AssertionError("fixture image ID is not a pinned sha256 digest")
    initial_containers = hosted_containers()
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        valid_config = root / "runtime.json"
        write_config(valid_config, podman, image_id, ["-u", "-c", AGENT_SCRIPT], cloud_targets=True)
        completed = run_probe(valid_config)
        if completed.returncode != 0 or completed.stdout != "Hosted runtime ready\n":
            raise AssertionError("hosted runtime probe failed: " + completed.stderr)
        assert_container_set(initial_containers)

        false_config = root / "false-runtime.json"
        write_config(false_config, "/usr/bin/false", image_id, ["-u", "-c", AGENT_SCRIPT])
        completed = run_probe(false_config)
        if completed.returncode == 0 or "rootless Podman is unavailable" not in completed.stderr:
            raise AssertionError("non-rootless probe did not fail with the fixed error")
        assert_container_set(initial_containers)

        early_config = root / "early-runtime.json"
        write_config(early_config, podman, image_id, ["-c", "raise SystemExit(9)"])
        completed = run_probe(early_config)
        if completed.returncode == 0:
            raise AssertionError("early-exiting hosted runtime unexpectedly succeeded")
        assert_container_set(initial_containers)
        workspace_root = root / "workspaces"
        workspace_root.mkdir()
        workspace_root.chmod(0o700)
        workspace_config = root / "workspace-runtime.json"
        write_config(workspace_config, podman, image_id, ["-u", "-c", AGENT_SCRIPT], workspace_root=workspace_root, cloud_targets=True)
        secret_case(root, workspace_config, initial_containers)
        if any(workspace_root.iterdir()):
            raise AssertionError("secret chats unexpectedly used hosted workspaces")
        durable_case(root, workspace_root, workspace_config, initial_containers)
        ephemeral_turn_admission_case(valid_config, initial_containers)

        forms_config = root / "forms-runtime.json"
        write_config(forms_config, podman, image_id, ["-u", "-c", AGENT_SCRIPT, "forms"])
        form_case(root, forms_config, initial_containers)


if __name__ == "__main__":
    main()
