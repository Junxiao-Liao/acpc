import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import uuid

import auth

ROOT = Path(__file__).resolve().parents[1]

AGENT = r'''
import json
import os
import sys
import time

model = "alpha-fast"
target = os.environ.get("MOCK_IMAGE", "unknown")[:12]
message_id = "mock-answer"

def write(message):
    sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
    sys.stdout.flush()

def notify(session, update):
    write({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":update}})

while True:
    line = sys.stdin.readline()
    if not line:
        break
    msg = json.loads(line)
    method = msg.get("method")
    req = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        write({"jsonrpc":"2.0","id":req,"result":{"protocolVersion":2,"info":{"name":"mock-hosted","version":"1"},"capabilities":{"session":{"systemPrompt":True}}}})
    elif method == "session/new":
        try:
            with open(os.path.join(os.path.dirname(__file__), "launches.txt"), "a", encoding="utf-8") as launches:
                launches.write(target + "\n")
        except Exception:
            pass
        write({"jsonrpc":"2.0","id":req,"result":{"sessionId":"mock-session","models":{"currentModelId":model,"availableModels":[{"modelId":"alpha-fast","name":"Alpha"},{"modelId":"beta-deep","name":"Beta"},{"modelId":"tiny","name":"Tiny"}]},"configOptions":[{"id":"thought_level","name":"Effort","category":"thought_level","type":"select","currentValue":"medium","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}})
    elif method == "session/set_model":
        model = params.get("modelId", model)
        write({"jsonrpc":"2.0","id":req,"result":{}})
    elif method == "session/set_config_option":
        config_id = params.get("configId", "")
        try:
            with open(os.path.join(os.path.dirname(__file__), "prompts.jsonl"), "a", encoding="utf-8") as log:
                log.write(json.dumps({"config_write": {"id": config_id, "value": params.get("value")}}, separators=(",", ":")) + "\n")
        except Exception:
            pass
        if config_id == "thought_level":
            write({"jsonrpc":"2.0","id":req,"result":{"configOptions":[{"id":"thought_level","category":"thought_level","type":"select","currentValue":params.get("value","medium"),"options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}})
        else:
            model = params.get("value", model)
            write({"jsonrpc":"2.0","id":req,"result":{"configOptions":[{"id":"model","currentValue":model}]}})
    elif method == "session/prompt":
        session = params.get("sessionId")
        text = (params.get("prompt") or [{}])[0].get("text", "")
        write({"jsonrpc":"2.0","id":req,"result":{}})
        notify(session, {"sessionUpdate":"state_update","state":"running"})
        payload = None
        if text.startswith("Summarize the quoted prior conversation"):
            try:
                compaction = json.loads(text.splitlines()[-1])
            except Exception:
                compaction = {}
            payload = {"message": "summary", "prior_summary": compaction.get("prior_summary")}
        else:
            try:
                payload = json.loads(text.splitlines()[-1])
            except Exception:
                pass
        if payload is None:
            payload = {"message": text}
        try:
            with open(os.path.join(os.path.dirname(__file__), "prompts.jsonl"), "a", encoding="utf-8") as log:
                log.write(json.dumps(payload, separators=(",", ":")) + "\n")
        except Exception:
            pass
        message = payload.get("message", "")
        if message == "fail now":
            raise SystemExit(9)
        if message == "oversized input":
            answer = "oversized"
        elif message == "form please":
            write({"jsonrpc":"2.0","id":"mock-form","method":"elicitation/create","params":{"sessionId":session,"mode":"form","message":"Pick a value","requestedSchema":{"type":"object","properties":{"choice":{"type":"string","oneOf":[{"const":"one","title":"One"}]}},"required":["choice"]}}})
            response = json.loads(sys.stdin.readline())
            if response.get("result", {}).get("action") != "accept":
                answer = "form unresolved"
            else:
                answer = "form accepted"
        elif message == "permission please":
            write({"jsonrpc":"2.0","id":"mock-permission","method":"session/request_permission","params":{"sessionId":session,"toolCall":{"toolCallId":"mock-tool","title":"Use mock tool","kind":"execute","rawInput":{}},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"deny","name":"Deny","kind":"reject_once"}]}})
            response = json.loads(sys.stdin.readline())
            answer = "permission accepted" if response.get("result", {}).get("outcome", {}).get("optionId") == "allow" else "permission denied"
        elif message == "slow answer":
            time.sleep(1.2)
            answer = "slow complete"
        elif message == "slow save":
            for tool_index in range(60):
                notify(session, {"sessionUpdate":"tool_call","toolCallId":"save-tool-" + str(tool_index),"title":"save tool " + ("x" * 16384),"status":"completed"})
            answer = "slow save complete"
        elif message == "fragmented answer":
            message_id = "fragmented"
            notify(session, {"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hidden thought"}})
            notify(session, {"sessionUpdate":"tool_call","toolCallId":"hidden-tool","title":"hidden tool","status":"completed"})
            notify(session, {"sessionUpdate":"agent_message_chunk","messageId":"fragmented","content":{"type":"text","text":"part-one "}})
            time.sleep(0.2)
            notify(session, {"sessionUpdate":"agent_message_chunk","messageId":"fragmented","content":{"type":"text","text":"part-two "}})
            answer = "part-three"
        else:
            history = payload.get("history") or []
            answer = "answer:%s:%s:%s:h%d" % (target, model, message, len(history))
            if message == "tool heavy":
                for tool_index in range(20):
                    notify(session, {"sessionUpdate":"tool_call","toolCallId":"tool-" + str(tool_index),"title":"mock tool","status":"completed"})
        notify(session, {"sessionUpdate":"agent_message_chunk","messageId":message_id,"content":{"type":"text","text":answer}})
        notify(session, {"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"})
'''

PODMAN = r'''
import os
import sys
import tempfile

args = sys.argv[1:]
while args and args[0].startswith("--"):
    args = args[1:]
if not args:
    raise SystemExit(2)
command = args[0]
if command == "info":
    print("true")
    raise SystemExit(0)
if command in ("rm", "ps"):
    raise SystemExit(0)
if command == "image":
    print("sha256:" + "0" * 64)
    raise SystemExit(0)
if command != "run":
    raise SystemExit(2)
entry = args.index("--entrypoint")
executable = args[entry + 1]
image = args[entry + 2]
rest = args[entry + 3:]
if "--cidfile" in args:
    index = args.index("--cidfile")
    with open(args[index + 1], "w", encoding="ascii") as handle:
        handle.write("a" * 64)
mount = None
for arg in args:
    if arg.startswith("--volume="):
        mount = arg.split("=", 1)[1].split(":", 1)[0]
if mount is None:
    mount = tempfile.mkdtemp(prefix="acpc-mock-container-", dir=os.path.dirname(__file__))
os.environ["MOCK_IMAGE"] = image
os.chdir(mount)
os.execv(executable, [executable] + rest)
'''


def digest(byte):
    return "sha256:" + ("%02x" % byte) * 32


def write_fixture(root, *, targets=True, tiny=False):
    podman = root / "mock-podman"
    podman.write_text("#!/usr/bin/env python3\n" + PODMAN, encoding="utf-8")
    podman.chmod(0o755)
    agent = root / "mock_agent.py"
    agent.write_text(AGENT, encoding="utf-8")
    config = {
        "podman": str(podman),
        "image": digest(1),
        "command": sys.executable,
        "args": ["-u", str(agent)],
    }
    if targets:
        alpha_models = {
            "alpha-fast": {"tokenizer": "cl100k_base", "context_tokens": 8192, "reserve_tokens": 1024},
        }
        beta_models = {
            "beta-deep": {"tokenizer": "o200k_base", "context_tokens": 8192, "reserve_tokens": 1024},
        }
        if tiny:
            alpha_models["tiny"] = {"tokenizer": "cl100k_base", "context_tokens": 900, "reserve_tokens": 300}
        config["default_target"] = "alpha"
        config["targets"] = {
            "alpha": {"image": digest(1), "command": sys.executable, "args": ["-u", str(agent)], "default_model": "alpha-fast", "models": alpha_models},
            "beta": {"image": digest(2), "command": sys.executable, "args": ["-u", str(agent)], "default_model": "beta-deep", "models": beta_models},
        }
    path = root / "runtime.json"
    path.write_text(json.dumps(config), encoding="utf-8")
    return path


def post_turn(port, chat, credentials, text, after_seq, request_id=None, timeout=15):
    body = {"text": text, "after_seq": after_seq}
    if request_id:
        body["request_id"] = request_id
    return auth.request(port, "POST", "/api/cloud/chats/" + chat + "/prompts", body, credentials, timeout=timeout)


def events(port, chat, credentials, after=0):
    status, body, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/events?after_seq=" + str(after), headers=credentials)
    assert status == 200, (status, body)
    return body


def current_head(port, chat, credentials):
    status, body, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/history", headers=credentials)
    assert status == 200, (status, body)
    return body["head"]


def answer_text(turn):
    answers = [event.get("update", {}).get("content", {}).get("text") for event in turn if event.get("kind") == "agent_update" and event.get("update", {}).get("sessionUpdate") == "agent_message_chunk"]
    assert answers, turn
    return answers[-1]


def open_sse(port, path, credentials):
    request = urllib.request.Request("http://127.0.0.1:" + str(port) + path, headers={"Host": auth.HOST, **credentials})
    return urllib.request.urlopen(request, timeout=5)


def read_sse(response):
    event = None
    data = []
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        line = response.readline()
        if not line:
            raise AssertionError("SSE closed")
        line = line.decode("utf-8").rstrip("\n")
        if line.startswith("event:"):
            event = line.split(":", 1)[1].strip()
        elif line.startswith("data:"):
            data.append(line.split(":", 1)[1].strip())
        elif line == "":
            if event:
                return event, json.loads("\n".join(data) or "{}")
            event = None
            data = []
    raise AssertionError("timed out waiting for SSE")


def wait_preview_saved(port, chat, credentials, request_id):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        status, body, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + request_id, headers=credentials)
        assert status == 200, (status, body)
        if body.get("status") in ("saved", "failed"):
            return body
        time.sleep(0.05)
    raise AssertionError("attempt did not finish")


def hosted_case(root, config):
    with auth.auth_fixture(catalog=True) as (auth_root, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(config)]
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            foreign = auth.native_auth(port, smtp, "second@example.test")
            status, project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "mock project", "instructions": "be exact", "default_harness": "beta", "default_model": "beta-deep"}, owner)
            assert status == 201, (status, project)
            status, invalid_project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "invalid defaults", "default_harness": "alpha", "default_model": "beta-deep"}, owner)
            assert status == 409, (status, invalid_project)
            status, validation_project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "validation project"}, owner)
            assert status == 201, (status, validation_project)
            status, invalid_patch, _ = auth.request(port, "PATCH", "/api/cloud/projects/" + validation_project["id"], {"default_model": "beta-deep"}, owner)
            assert status == 409, (status, invalid_patch)
            status, valid_patch, _ = auth.request(port, "PATCH", "/api/cloud/projects/" + validation_project["id"], {"default_model": "alpha-fast"}, owner)
            assert status == 200 and valid_patch.get("default_model") == "alpha-fast", (status, valid_patch)
            status, merged_patch, _ = auth.request(port, "PATCH", "/api/cloud/projects/" + validation_project["id"], {"default_harness": "beta"}, owner)
            assert status == 409, (status, merged_patch)
            status, unchanged, _ = auth.request(port, "GET", "/api/cloud/projects", headers=owner)
            assert status == 200 and next(item for item in unchanged if item["id"] == validation_project["id"]).get("default_harness") is None, unchanged

            requested_chat_id = str(uuid.uuid4())
            create_body = {"id": requested_chat_id, "title": "idempotent chat", "project_id": project["id"]}
            status, first_create, _ = auth.request(port, "POST", "/api/cloud/chats", create_body, owner)
            assert status == 201 and first_create["id"] != requested_chat_id, (status, first_create)
            status, retry_create, _ = auth.request(port, "POST", "/api/cloud/chats", create_body, owner)
            assert status == 201 and retry_create["id"] == first_create["id"], (status, retry_create)
            status, mismatched_create, _ = auth.request(port, "POST", "/api/cloud/chats", {**create_body, "title": "different title"}, owner)
            assert status == 409, (status, mismatched_create)
            status, foreign_project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "foreign project"}, foreign)
            assert status == 201, (status, foreign_project)
            foreign_create_body = {"id": requested_chat_id, "title": "idempotent chat", "project_id": foreign_project["id"]}
            status, foreign_create, _ = auth.request(port, "POST", "/api/cloud/chats", foreign_create_body, foreign)
            assert status == 201 and foreign_create["id"] not in (requested_chat_id, first_create["id"]), (status, foreign_create)
            status, foreign_retry, _ = auth.request(port, "POST", "/api/cloud/chats", foreign_create_body, foreign)
            assert status == 201 and foreign_retry["id"] == foreign_create["id"], (status, foreign_retry)
            status, idempotent_list, _ = auth.request(port, "GET", "/api/cloud/chats", headers=owner)
            assert status == 200 and sum(item["id"] == first_create["id"] for item in idempotent_list) == 1, idempotent_list

            status, chat_body, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "mock chat", "project_id": project["id"]}, owner)
            assert status == 201, (status, chat_body)
            chat = chat_body["id"]

            status, targets, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/targets", headers=owner)
            assert status == 200, (status, targets)
            assert sorted(item["harness"] for item in targets["targets"]) == ["alpha", "beta"]
            assert (targets["harness"], targets["model"], targets["source"]) == ("beta", "beta-deep", "project")
            assert auth.request(port, "GET", "/api/cloud/chats/" + chat + "/targets", headers=foreign)[0] == 404
            try:
                before_launches = open(config.parent / "launches.txt", encoding="utf-8").read()
            except FileNotFoundError:
                before_launches = ""
            status, forbidden, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/switch", {"harness": "alpha", "model": "alpha-fast"}, foreign)
            assert status == 404, (status, forbidden)
            try:
                after_launches = open(config.parent / "launches.txt", encoding="utf-8").read()
            except FileNotFoundError:
                after_launches = ""
            assert after_launches == before_launches, "foreign switch probed the runtime"

            status, turn, _ = post_turn(port, chat, owner, "first question", 0)
            assert status == 200, (status, turn)
            assert answer_text(turn).startswith("answer:sha256:02020:beta-deep:first question:h0"), answer_text(turn)
            status, stale, _ = post_turn(port, chat, owner, "stale", 0)
            assert status == 409 and stale == "cloud chat cursor changed", (status, stale)

            status, body, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/switch", {"harness": "beta", "model": "missing"}, owner)
            assert status == 409, (status, body)
            status, targets_after, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/targets", headers=owner)
            assert (targets_after["harness"], targets_after["model"], targets_after["source"]) == ("beta", "beta-deep", "project"), targets_after
            status, switched, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/switch", {"harness": "alpha", "model": "alpha-fast"}, owner)
            assert status == 200, (status, switched)
            status, targets_after, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/targets", headers=owner)
            assert (targets_after["harness"], targets_after["model"], targets_after["source"]) == ("alpha", "alpha-fast", "chat"), targets_after
            assert [item["value"] for item in targets_after.get("effort_options", [])] == ["low", "medium", "high"], targets_after

            status, effort_set, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/effort", {"thought_level": "high"}, owner)
            assert status == 200 and effort_set.get("thought_level") == "high", (status, effort_set)
            assert auth.request(port, "POST", "/api/cloud/chats/" + chat + "/effort", {"thought_level": "high"}, foreign)[0] == 404
            status, targets_effort, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/targets", headers=owner)
            assert targets_effort.get("effort") == "high", targets_effort

            head = current_head(port, chat, owner)
            status, turn, _ = post_turn(port, chat, owner, "tool heavy", head)
            assert status == 200, (status, turn)
            tool_updates = [event.get("update", {}) for event in turn if event.get("update", {}).get("sessionUpdate") == "tool_call"]
            assert len(tool_updates) == 20, tool_updates
            assert len({update.get("toolCallId") for update in tool_updates}) == 20, tool_updates
            assert all(update.get("status") == "completed" for update in tool_updates), tool_updates
            assert len(turn) == 23, turn
            assert answer_text(turn).startswith("answer:sha256:01010:alpha-fast:tool heavy:h2"), answer_text(turn)
            log_entries = [json.loads(line) for line in open(config.parent / "prompts.jsonl", encoding="utf-8") if line.strip()]
            writes = [entry for entry in log_entries if entry.get("config_write", {}).get("id") == "thought_level"]
            assert any(entry["config_write"]["value"] == "high" for entry in writes), log_entries[-6:]

            status, history, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/history", headers=owner)
            assert status == 200, (status, history)
            assert history["version"] == 1 and history["logical_session_id"] == chat and history["head"] == head + len(turn)
            assert history["before"] is None and history["floor"] <= history["head"]
            assert [event["seq"] for event in history["events"]] == list(range(history["floor"], history["head"] + 1))
            status, older, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/history?before=" + str(history["floor"]), headers=owner)
            assert status == 200, (status, older)
            assert older["before"] == history["floor"] and older["head"] == history["floor"] - 1

            fragment_head = current_head(port, chat, owner)
            fragment_id = str(uuid.uuid4())
            fragment_result = {}
            def fragmented_post():
                fragment_result["response"] = post_turn(port, chat, owner, "fragmented answer", fragment_head, request_id=fragment_id, timeout=20)
            fragment_thread = threading.Thread(target=fragmented_post)
            fragment_thread.start()
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                status, attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + fragment_id, headers=owner)
                if status == 200 and attempt.get("status") == "generating":
                    break
                time.sleep(0.03)
            else:
                raise AssertionError("fragmented attempt did not start")
            fragment_view = open_sse(port, "/api/cloud/chats/" + chat + "/preview", owner)
            texts = []
            deadline = time.monotonic() + 6
            while time.monotonic() < deadline:
                event, data = read_sse(fragment_view)
                assert event == "preview"
                if data.get("status") == "generating" and data.get("text"):
                    texts.append(data["text"])
                if any(text.endswith("part-three") for text in texts):
                    break
            fragment_view.close()
            assert texts[-1] == "part-one part-two part-three", texts
            assert all(text.startswith("part-one") for text in texts), texts
            assert all("hidden thought" not in text and "hidden tool" not in text for text in texts), texts
            fragment_thread.join(timeout=15)
            assert not fragment_thread.is_alive(), "fragmented prompt did not finish"
            status, fragmented_turn, _ = fragment_result["response"]
            assert status == 200, (status, fragmented_turn)
            assert answer_text(fragmented_turn) == "part-one part-two part-three", fragmented_turn

            slow_after = current_head(port, chat, owner)
            request_id = str(uuid.uuid4())
            result = {}
            def slow_post():
                result["response"] = post_turn(port, chat, owner, "slow answer", slow_after, request_id=request_id, timeout=20)
            thread = threading.Thread(target=slow_post)
            thread.start()
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                status, attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + request_id, headers=owner)
                if status == 200 and attempt.get("status") in ("starting", "generating"):
                    break
                time.sleep(0.03)
            else:
                raise AssertionError("active attempt did not become visible")
            first_view = open_sse(port, "/api/cloud/chats/" + chat + "/preview", owner)
            second_view = open_sse(port, "/api/cloud/chats/" + chat + "/preview", owner)
            seen = []
            deadline = time.monotonic() + 6
            while time.monotonic() < deadline and "saved" not in seen:
                event, data = read_sse(first_view)
                assert event == "preview"
                seen.append(data.get("status"))
            assert "generating" in seen or "saving" in seen or "saved" in seen, seen
            event, data = read_sse(second_view)
            assert event == "preview" and data.get("request_id") == request_id, data
            first_view.close()
            second_view.close()
            thread.join(timeout=15)
            assert not thread.is_alive(), "slow prompt did not finish"
            status, committed, _ = result["response"]
            assert status == 200, (status, committed)
            final = wait_preview_saved(port, chat, owner, request_id)
            assert final["status"] == "saved" and final.get("turn_id"), final
            expected_head = committed[-1]["seq"]
            assert final.get("head") == expected_head, (final, expected_head)
            status, retried, _ = post_turn(port, chat, owner, "slow answer", slow_after, request_id=request_id)
            assert status == 200 and retried == committed, (status, retried, committed)
            status, retried_attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + request_id, headers=owner)
            assert status == 200 and retried_attempt.get("turn_id") == final.get("turn_id") and retried_attempt.get("head") == expected_head, (retried_attempt, final)
            status, mismatch, _ = post_turn(port, chat, owner, "different", slow_after, request_id=request_id)
            assert status == 409, (status, mismatch)

            immediate_head = current_head(port, chat, owner)
            immediate_result = {}
            def immediate_post():
                immediate_result["response"] = post_turn(port, chat, owner, "slow answer", immediate_head)
            immediate_thread = threading.Thread(target=immediate_post)
            immediate_thread.start()
            immediate_view = open_sse(port, "/api/cloud/chats/" + chat + "/preview", owner)
            deadline = time.monotonic() + 5
            immediate_seen = None
            while time.monotonic() < deadline:
                event, data = read_sse(immediate_view)
                assert event == "preview"
                if data.get("request_id") is None and data.get("status") in ("starting", "compacting", "generating", "saving"):
                    immediate_seen = data
                    break
            immediate_view.close()
            assert immediate_seen and immediate_seen.get("turn_id"), "immediate unkeyed attempt was not visible"
            immediate_thread.join(timeout=15)
            assert not immediate_thread.is_alive(), "immediate attempt did not finish"
            status, immediate, _ = immediate_result["response"]
            assert status == 200, (status, immediate)
            assert immediate[0]["seq"] == immediate_head + 1, immediate

            disconnect_head = current_head(port, chat, owner)
            disconnect_id = str(uuid.uuid4())
            disconnect_body = json.dumps({"text":"slow save","after_seq":disconnect_head,"request_id":disconnect_id}, separators=(",", ":"))
            raw = ("POST /api/cloud/chats/" + chat + "/prompts HTTP/1.1\r\n"
                   "Host: " + auth.HOST + "\r\n"
                   "Authorization: " + owner["Authorization"] + "\r\n"
                   "Content-Type: application/json\r\n"
                   "Content-Length: " + str(len(disconnect_body)) + "\r\n"
                   "Connection: close\r\n\r\n" + disconnect_body).encode("utf-8")
            import socket
            disconnected = socket.create_connection(("127.0.0.1", port), timeout=5)
            save_view = open_sse(port, "/api/cloud/chats/" + chat + "/preview", owner)
            disconnected.sendall(raw)
            deadline = time.monotonic() + 5
            terminal = None
            while time.monotonic() < deadline:
                event, data = read_sse(save_view)
                assert event == "preview"
                if data.get("request_id") == disconnect_id and data.get("status") in ("saving", "saved"):
                    terminal = data.get("status")
                    break
            assert terminal in ("saving", "saved"), "attempt did not reach saving"
            save_view.close()
            disconnected.close()
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                count = len(events(port, chat, owner, disconnect_head))
                assert count in (0, 63), "partial turn became visible: %s" % count
                if count == 63:
                    break
                time.sleep(0.05)
            else:
                raise AssertionError("disconnected caller prevented committed turn")
            disconnected_attempt = wait_preview_saved(port, chat, owner, disconnect_id)
            assert disconnected_attempt["status"] == "saved", disconnected_attempt

            fail_head = current_head(port, chat, owner)
            failed_id = str(uuid.uuid4())
            status, failure, _ = post_turn(port, chat, owner, "fail now", fail_head, request_id=failed_id)
            assert status == 502, (status, failure)
            assert current_head(port, chat, owner) == fail_head, "failed turn partially committed"
            status, attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + failed_id, headers=owner)
            assert status == 200 and attempt["status"] == "failed", (status, attempt)

            research_head = current_head(port, chat, owner)
            research_id = str(uuid.uuid4())
            research_body = {"topic":"mock topic","depth":"standard","after_seq":research_head,"request_id":research_id}
            status, research, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/research", research_body, owner)
            assert status == 200, (status, research)
            assert isinstance(research.get("events"), list) and research.get("evidence", {}).get("topic") == "mock topic", research
            assert current_head(port, chat, owner) == research_head + len(research["events"])
            status, duplicate, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/research", research_body, owner)
            assert status == 200 and duplicate == research, (status, duplicate, research)
            status, conflict, _ = post_turn(port, chat, owner, "prompt key conflict", research_head, request_id=research_id)
            assert status == 409, (status, conflict)
            status, listed, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/research", headers=owner)
            assert status == 200 and any(item.get("topic") == "mock topic" for item in listed), (status, listed)

            owner_live = open_sse(port, "/api/live/changes", owner)
            foreign_live = open_sse(port, "/api/live/changes", foreign)
            event, data = read_sse(owner_live)
            assert event == "live_changed" and data == {}, (event, data)
            event, data = read_sse(foreign_live)
            assert event == "live_changed" and data == {}, (event, data)
            status, created, _ = auth.request(port, "POST", "/api/works", {"title": "forms work"}, owner)
            assert status == 201, (status, created)
            work = created["id"]
            event, data = read_sse(owner_live)
            assert event == "live_changed" and data == {}, (event, data)
            assert select.select([foreign_live.fileno()], [], [], 0.15)[0] == [], "foreign owner received work live notification"
            status, accepted, _ = auth.request(port, "POST", "/api/works/" + work + "/prompts", {"text": "form please"}, owner)
            assert status == 202, (status, accepted)
            deadline = time.monotonic() + 5
            form_id = None
            while time.monotonic() < deadline:
                status, attention, _ = auth.request(port, "GET", "/api/attention", headers=owner)
                assert status == 200, (status, attention)
                forms = [item for item in attention if item.get("kind") == "work" and item.get("id") == work and item.get("type") == "form"]
                if forms:
                    form_id = forms[0]["decision_id"]
                    break
                time.sleep(0.05)
            assert form_id, attention
            event, data = read_sse(owner_live)
            assert event == "live_changed" and data == {}, (event, data)
            status, form, _ = auth.request(port, "GET", "/api/works/" + work + "/forms/" + form_id, headers=owner)
            assert status == 200 and form.get("fields"), (status, form)
            assert auth.request(port, "GET", "/api/works/" + work + "/forms/" + form_id, headers=foreign)[0] == 404
            status, resolved, _ = auth.request(port, "POST", "/api/works/" + work + "/forms/" + form_id, {"action":"accept","content":{"choice":"one"}}, owner)
            assert status == 200 and resolved.get("status") == "resolved", (status, resolved)
            event, data = read_sse(owner_live)
            assert event == "live_changed" and data == {}, (event, data)
            status, closed, _ = auth.request(port, "DELETE", "/api/works/" + work, headers=owner)
            assert status == 204, (status, closed)
            event, data = read_sse(owner_live)
            assert event == "live_changed" and data == {}, (event, data)
            owner_live.close()
            foreign_live.close()

            status, secret, _ = auth.request(port, "POST", "/api/secret-chats", headers=owner)
            assert status == 201 and isinstance(secret.get("expires_at_ms"), int), (status, secret)
            status, secret_status, _ = auth.request(port, "GET", "/api/secret-chats/" + secret["id"] + "/status", headers=owner)
            assert status == 200 and secret_status.get("expires_at_ms") == secret["expires_at_ms"], (status, secret_status)
            secret_base = "/api/secret-chats/" + secret["id"]
            status, controls, _ = auth.request(port, "GET", secret_base + "/controls", headers=owner)
            assert status == 200, (status, controls)
            assert [item["id"] for item in controls.get("models", [])] == ["alpha-fast", "beta-deep", "tiny"], controls
            assert controls.get("current_model") == "alpha-fast", controls
            thought = next((item for item in controls.get("config_options", []) if item.get("category") == "thought_level"), None)
            assert thought is not None and thought["kind"]["current_value"] == "medium", controls
            assert auth.request(port, "GET", secret_base + "/controls", headers=foreign)[0] == 404
            status, searched, _ = auth.request(port, "GET", secret_base + "/models?q=beta", headers=owner)
            assert status == 200 and [item["id"] for item in searched["matches"]] == ["beta-deep"], (status, searched)
            status, model_result, _ = auth.request(port, "POST", secret_base + "/model", {"model_id": "beta-deep"}, owner)
            assert status == 200 and model_result.get("model_id") == "beta-deep", (status, model_result)
            status, effort_result, _ = auth.request(port, "POST", secret_base + "/effort", {"thought_level": "high"}, owner)
            assert status == 200 and effort_result.get("thought_level") == "high", (status, effort_result)
            status, mode_result, _ = auth.request(port, "POST", secret_base + "/mode", {"mode_id": "manual"}, owner)
            assert status == 200 and mode_result.get("mode_id") == "manual", (status, mode_result)
            assert auth.request(port, "POST", secret_base + "/model", {"model_id": "beta-deep"}, foreign)[0] == 404


def capacity_case(root):
    (root / "plain").mkdir(exist_ok=True)
    config = write_fixture(root / "plain", targets=False)
    with auth.auth_fixture(catalog=True) as (_, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(config)]
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "plain project"}, owner)
            assert status == 201, (status, project)
            status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "plain chat", "project_id": project["id"]}, owner)
            assert status == 201, (status, chat)
            status, body, _ = post_turn(port, chat["id"], owner, "hello", 0)
            assert status == 413 and body == "hosted chat capacity is not configured", (status, body)


def compaction_case(root):
    (root / "compact").mkdir(exist_ok=True)
    config = write_fixture(root / "compact", tiny=True)
    with auth.auth_fixture(catalog=True) as (_, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(config)]
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, project, _ = auth.request(port, "POST", "/api/cloud/projects", {"title": "compact project"}, owner)
            assert status == 201, (status, project)
            status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "compact chat", "project_id": project["id"]}, owner)
            assert status == 201, (status, chat)
            chat = chat["id"]
            status, _, _ = auth.request(port, "POST", "/api/cloud/chats/" + chat + "/switch", {"harness": "alpha", "model": "tiny"}, owner)
            assert status == 200, status
            head = 0
            compacted = False
            for index in range(16):
                status, turn, _ = post_turn(port, chat, owner, "compact turn " + str(index) + " " + ("word " * 60), head)
                if status == 413:
                    break
                assert status == 200, (status, turn)
                head += len(turn)
            assert head > 0
            entries = []
            if (config.parent / "prompts.jsonl").exists():
                entries = [json.loads(line) for line in open(config.parent / "prompts.jsonl", encoding="utf-8") if line.strip()]
            conversation_entries = [entry for entry in entries if "conversation_summary" in entry]
            assert conversation_entries, "mock did not capture hosted prompts"
            assert any(entry.get("conversation_summary") for entry in conversation_entries), "compaction summary was not used"
            summarized = sum(1 for entry in entries if entry.get("message") == "summary")
            status, reuse_turn, _ = post_turn(port, chat, owner, "reuse compacted context", head)
            assert status == 200, (status, reuse_turn)
            head += len(reuse_turn)
            entries = [json.loads(line) for line in open(config.parent / "prompts.jsonl", encoding="utf-8") if line.strip()]
            later_summaries = [entry for entry in entries if entry.get("message") == "summary"]
            assert len(later_summaries) == summarized or any(entry.get("prior_summary") for entry in later_summaries[summarized:]), "compaction did not reuse the stored summary"
            assert entries[-1].get("conversation_summary"), "reuse prompt omitted compaction summary"
            status, oversized, _ = post_turn(port, chat, owner, "oversized input " + "x" * 20000, head, timeout=60)
            assert status == 413, (status, oversized)
            assert current_head(port, chat, owner) == head

            status, no_progress, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "no progress chat"}, owner)
            assert status == 201, (status, no_progress)
            no_progress = no_progress["id"]
            status, _, _ = auth.request(port, "POST", "/api/cloud/chats/" + no_progress + "/switch", {"harness": "alpha", "model": "alpha-fast"}, owner)
            assert status == 200, status
            large_history = "large prior turn " + "word " * 3000
            status, large_turn, _ = post_turn(port, no_progress, owner, large_history, 0, timeout=60)
            assert status == 200, (status, large_turn)
            large_head = len(events(port, no_progress, owner))
            status, _, _ = auth.request(port, "POST", "/api/cloud/chats/" + no_progress + "/switch", {"harness": "alpha", "model": "tiny"}, owner)
            assert status == 200, status
            status, compact_failure, _ = post_turn(port, no_progress, owner, "small follow-up", large_head, timeout=60)
            assert status == 413, (status, compact_failure)
            assert len(events(port, no_progress, owner)) == large_head


def index_repair_case(root):
    import sqlite3
    (root / "repair").mkdir(exist_ok=True)
    config = write_fixture(root / "repair")
    with auth.auth_fixture(catalog=True) as (auth_root, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(config)]
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "repair chat"}, owner)
            assert status == 201, (status, chat)
            chat = chat["id"]
            status, turn, _ = post_turn(port, chat, owner, "repair index", 0)
            assert status == 200, (status, turn)
        database = auth_root / "cloud.sqlite3"
        connection = sqlite3.connect(database)
        connection.execute("DELETE FROM chat_turn_index WHERE chat_id = ?", (chat,))
        connection.execute("DELETE FROM chat_turn_bindings WHERE chat_id = ?", (chat,))
        connection.commit()
        connection.close()
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, repaired, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/history", headers=owner)
            assert status == 200 and repaired["events"], (status, repaired)
        connection = sqlite3.connect(database)
        assert connection.execute("SELECT COUNT(*) FROM chat_turn_index WHERE chat_id = ? AND harness IS NULL AND model IS NULL AND native_session_id IS NULL", (chat,)).fetchone()[0] == 1
        connection.execute("UPDATE chat_turn_index SET answer_seq = start_seq WHERE chat_id = ?", (chat,))
        connection.commit()
        connection.close()
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, repaired, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/history", headers=owner)
            assert status == 200 and repaired["events"], (status, repaired)


def crash_attempt_case(root):
    import socket
    (root / "crash").mkdir(exist_ok=True)
    config = write_fixture(root / "crash")
    with auth.auth_fixture(catalog=True) as (_, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(config)]
        request_id = str(uuid.uuid4())
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "crash chat"}, owner)
            assert status == 201, (status, chat)
            chat = chat["id"]
            body = json.dumps({"text":"slow answer","after_seq":0,"request_id":request_id}, separators=(",", ":"))
            raw = ("POST /api/cloud/chats/" + chat + "/prompts HTTP/1.1\r\n"
                   "Host: " + auth.HOST + "\r\n"
                   "Authorization: " + owner["Authorization"] + "\r\n"
                   "Content-Type: application/json\r\n"
                   "Content-Length: " + str(len(body)) + "\r\n"
                   "Connection: close\r\n\r\n" + body).encode("utf-8")
            pending = socket.create_connection(("127.0.0.1", port), timeout=5)
            pending.sendall(raw)
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                status, attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + request_id, headers=owner)
                if status == 200 and attempt.get("status") in ("starting", "generating"):
                    break
                time.sleep(0.03)
            else:
                pending.close()
                raise AssertionError("crash attempt did not start")
            pending.close()
        with auth.running_host(command, environment) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, attempt, _ = auth.request(port, "GET", "/api/cloud/chats/" + chat + "/attempt?request_id=" + request_id, headers=owner)
            assert status == 200 and attempt.get("status") == "unknown", (status, attempt)
            status, retry, _ = post_turn(port, chat, owner, "slow answer", 0, request_id=request_id)
            assert status == 409, (status, retry)
            assert events(port, chat, owner) == []


def main():
    if os.name != "posix" or not sys.platform.startswith("linux"):
        raise AssertionError("hosted runtime mock requires Linux")
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        config = write_fixture(root)
        probe = subprocess.run([str(ROOT / "target" / "debug" / "acpc-host"), "--check-hosted-runtime", str(config)], capture_output=True, text=True, timeout=15)
        assert probe.returncode == 0 and probe.stdout == "Hosted runtime ready\n", probe.stderr
        hosted_case(root, config)
        capacity_case(root)
        compaction_case(root)
        index_repair_case(root)
        crash_attempt_case(root)
    print("hosted runtime mock ok")


if __name__ == "__main__":
    main()
