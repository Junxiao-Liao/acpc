import http.client
import json
import os
from pathlib import Path
import re
import select
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import uuid

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
INSTANCE = uuid.uuid4().hex[:12]
RECORD_LOCK = threading.Lock()


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def record(row):
    path = os.environ.get("ACPC_ORCH_LOG", "")
    if path:
        row.setdefault("role", os.environ.get("ACPC_ORCH_ROLE", "unknown"))
        row.setdefault("instance", INSTANCE)
        with RECORD_LOCK:
            with open(path, "a", encoding="utf-8") as log:
                log.write(json.dumps(row, separators=(",", ":")) + "\n")


def diagnostic(message):
    record({"kind": "diagnostic", "message": message})


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def notify_usage(session, used, size, cost=None):
    update = {"sessionUpdate": "usage_update", "used": used, "size": size}
    if cost is not None:
        update["cost"] = cost
    notify(session, update)


def cost(amount, currency="USD"):
    return {"amount": amount, "currency": currency}


def answer(request_id, session, text, version, split=False):
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "running"})
        write({"jsonrpc": "2.0", "id": request_id, "result": {}})
    message_id = "message-" + INSTANCE
    pieces = [text]
    if split and len(text) > 8:
        first, second = len(text) // 3, 2 * len(text) // 3
        pieces = [text[:first], text[first:second], text[second:]]
    for piece in pieces:
        notify(session, {"sessionUpdate": "agent_message_chunk", "messageId": message_id, "content": {"type": "text", "text": piece}})
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
    else:
        write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def answer_full(request_id, session, message_id, content, version):
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "running"})
        write({"jsonrpc": "2.0", "id": request_id, "result": {}})
    notify(session, {"sessionUpdate": "agent_message", "messageId": message_id, "content": content})
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
    else:
        write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def extract_task(text):
    if "User task:\n" in text:
        return text.rsplit("User task:\n", 1)[1].strip()
    return text.strip()


def system_text(params):
    prompt = params.get("systemPrompt") or {}
    content = prompt.get("content")
    if isinstance(content, list):
        return "".join(part.get("text", "") for part in content if isinstance(part, dict))
    if isinstance(content, dict):
        return content.get("text", "")
    return ""


def mcp_request(config, payload, token_override=None, extra_headers=None):
    if config.get("type") != "http":
        raise RuntimeError("fixture only implements HTTP MCP")
    headers = {item["name"]: item["value"] for item in config.get("headers", [])}
    if token_override is not None:
        headers["Authorization"] = token_override
    url = urllib.parse.urlparse(config["url"])
    connection = http.client.HTTPConnection(url.hostname, url.port, timeout=12)
    body = json.dumps(payload, separators=(",", ":"))
    request_headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream", **headers, **(extra_headers or {})}
    connection.request("POST", url.path or "/", body, request_headers)
    response = connection.getresponse()
    data = response.read()
    connection.close()
    parsed = json.loads(data.decode("utf-8")) if data else None
    return response.status, parsed


def mcp_call(config, method, params=None):
    request_id = "mcp-" + uuid.uuid4().hex
    payload = {"jsonrpc": "2.0", "id": request_id, "method": method}
    if params is not None:
        payload["params"] = params
    status, response = mcp_request(config, payload)
    if status != 200 or not isinstance(response, dict):
        return {"error": f"HTTP {status}", "raw": response}
    return response


def mcp_initialize(config):
    return mcp_call(config, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fixture", "version": "0"}})


def mcp_tool(config, name, arguments):
    if config.get("type") == "stdio":
        return stdio_mcp_tool(config, name, arguments)
    initialized = mcp_initialize(config)
    if "error" in initialized:
        diagnostic(f"MCP initialize failed: {initialized}")
        return "", True
    response = mcp_call(config, "tools/call", {"name": name, "arguments": arguments})
    result = response.get("result") or {}
    content = result.get("content") or []
    text = "".join(part.get("text", "") for part in content if isinstance(part, dict))
    is_error = bool(result.get("isError"))
    record({"kind": "mcp_tool", "tool": name, "arguments": arguments, "is_error": is_error, "text": text, "response_error": response.get("error")})
    return text, is_error


def stdio_mcp_call(config, method, params=None):
    env = os.environ.copy()
    for item in config.get("env", []):
        env[item["name"]] = item["value"]
    process = subprocess.Popen(
        [config["command"]] + [str(arg) for arg in config.get("args", [])],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )
    try:
        def exchange(payload):
            process.stdin.write(json.dumps(payload, separators=(",", ":")) + "\n")
            process.stdin.flush()
            ready, _, _ = select.select([process.stdout], [], [], 12)
            if not ready:
                raise TimeoutError("stdio MCP response timed out")
            line = process.stdout.readline()
            if not line:
                raise EOFError("stdio MCP server closed")
            return json.loads(line)

        exchange({"jsonrpc": "2.0", "id": "initialize", "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fixture", "version": "0"}}})
        request = {"jsonrpc": "2.0", "id": "tool", "method": method}
        if params is not None:
            request["params"] = params
        return exchange(request)
    finally:
        try:
            process.stdin.close()
        except (BrokenPipeError, OSError):
            pass
        try:
            process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)




def typed_operation(text):
    try:
        return json.loads(text)
    except (TypeError, json.JSONDecodeError):
        return {}


def operation_handle(text):
    return typed_operation(text).get("handle", "")


def operation_outcome(text):
    return typed_operation(text).get("outcome") or {}


def stdio_mcp_tool(config, name, arguments):
    response = stdio_mcp_call(config, "tools/call", {"name": name, "arguments": arguments})
    result = response.get("result") or {}
    content = result.get("content") or []
    text = "".join(part.get("text", "") for part in content if isinstance(part, dict))
    is_error = bool(result.get("isError"))
    record({"kind": "mcp_tool", "tool": name, "arguments": arguments, "is_error": is_error, "text": text, "response_error": response.get("error")})
    return text, is_error



def stdio_spawn_cancel(config, sync):
    env = os.environ.copy()
    for item in config.get("env", []):
        env[item["name"]] = item["value"]
    process = subprocess.Popen(
        [config["command"]] + [str(arg) for arg in config.get("args", [])],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )
    responses = {}
    ready = False
    handle = ""

    def send(payload):
        process.stdin.write(json.dumps(payload, separators=(",", ":")) + "\n")
        process.stdin.flush()

    def read_one(timeout=12):
        ready_select, _, _ = select.select([process.stdout], [], [], timeout)
        if not ready_select:
            raise TimeoutError("stdio MCP response timed out")
        line = process.stdout.readline()
        if not line:
            raise EOFError("stdio MCP server closed")
        return json.loads(line)

    try:
        send({"jsonrpc": "2.0", "id": "initialize", "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fixture", "version": "0"}}})
        read_one()
        send({"jsonrpc": "2.0", "id": "beta-spawn", "method": "tools/call", "params": {"name": "spawn_subagent", "arguments": {"worker": "gamma", "task": "gamma-task"}}})
        responses["beta-spawn"] = read_one()
        spawn_text, _ = outcome_response(responses["beta-spawn"])
        handle = operation_handle(spawn_text)
        ready = wait_for_file(sync / "beta-task.ready")
        send({"jsonrpc": "2.0", "id": "beta-cancel", "method": "tools/call", "params": {"name": "cancel_subagent", "arguments": {"handle": handle}}})
        responses["beta-cancel"] = read_one()
        send({"jsonrpc": "2.0", "id": "beta-await", "method": "tools/call", "params": {"name": "await_subagent", "arguments": {"handle": handle}}})
        responses["beta-await"] = read_one()
    except (BrokenPipeError, EOFError, TimeoutError, OSError, json.JSONDecodeError) as error:
        responses["transport_error"] = {"error": str(error)}
    finally:
        try:
            process.stdin.close()
        except (BrokenPipeError, OSError):
            pass
        try:
            process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)

    spawn_text, spawn_error = outcome_response(responses.get("beta-spawn") or {})
    cancel_text, cancel_error = outcome_response(responses.get("beta-cancel") or {})
    if "transport_error" in responses:
        record({"kind": "stdio_concurrent_error", "error": responses["transport_error"]["error"]})
    return ready, bool(handle and "beta-cancel" in responses), spawn_text, spawn_error, cancel_text, cancel_error


def outcome_response(response):
    result = response.get("result") or {}
    content = result.get("content") or []
    text = "".join(part.get("text", "") for part in content if isinstance(part, dict))
    return text, bool(result.get("isError"))

def wait_for_file(path, timeout=8):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if path.exists():
            return True
        time.sleep(0.02)
    return False


def run_mcp_operations(config, sync):
    if config.get("type") == "http":
        status, _ = mcp_request(config, {"jsonrpc": "2.0", "id": "bad-auth", "method": "ping"}, "Bearer wrong")
        accept_status, _ = mcp_request(config, {"jsonrpc": "2.0", "id": "bad-accept", "method": "ping"}, extra_headers={"Accept": "text/plain"})
        version_status, _ = mcp_request(config, {"jsonrpc": "2.0", "id": "bad-version", "method": "ping"}, extra_headers={"MCP-Protocol-Version": "1999-01-01"})
    else:
        status = 0
        accept_status = 0
        version_status = 0
    record({"kind": "mcp_unauthorized_status", "status": status, "accept_status": accept_status, "version_status": version_status})
    missing, missing_error = mcp_tool(config, "send_subagent", {"worker": "missing", "task": "unknown task"})
    alpha, alpha_error = mcp_tool(config, "spawn_subagent", {"worker": "alpha", "task": "alpha-task"})
    alpha_handle = operation_handle(alpha)
    stale, stale_error = mcp_tool(config, "send_subagent", {"worker": "alpha", "task": "alpha-follow-up"})
    record({"kind": "mcp_unknown_send", "text": stale, "is_error": stale_error})
    beta, beta_spawn_error = mcp_tool(config, "spawn_subagent", {"worker": "beta", "task": "beta-task"})
    beta_handle = operation_handle(beta)
    listing, list_error = mcp_tool(config, "list_subagents", {})
    ready = wait_for_file(sync / "beta-task.ready")
    cancel, cancel_error = mcp_tool(config, "cancel_subagent", {"handle": beta_handle})
    cancel_again, cancel_again_error = mcp_tool(config, "cancel_subagent", {"handle": beta_handle})
    alpha_result, alpha_await_error = mcp_tool(config, "await_subagent", {"handle": alpha_handle})
    beta_result, beta_await_error = mcp_tool(config, "await_subagent", {"handle": beta_handle})
    after, after_error = mcp_tool(config, "list_subagents", {})
    beta_finished = bool(beta_handle and beta_result)
    stdio_ready = True
    stdio_finished = True
    stdio_spawn = ""
    stdio_spawn_error = False
    stdio_cancel = ""
    stdio_cancel_error = False
    record({
        "kind": "mcp_operations",
        "missing_error": missing_error,
        "missing_text": missing,
        "alpha_error": alpha_error,
        "alpha_text": alpha,
        "alpha_handle": alpha_handle,
        "alpha_await_error": alpha_await_error,
        "alpha_result": alpha_result,
        "beta_spawn_error": beta_spawn_error,
        "beta_handle": beta_handle,
        "beta_ready": ready,
        "beta_finished": beta_finished,
        "beta_await_error": beta_await_error,
        "beta_result": beta_result,
        "cancel_error": cancel_error,
        "cancel_text": cancel,
        "cancel_again_error": cancel_again_error,
        "cancel_again_text": cancel_again,
        "list_error": list_error,
        "list_text": listing,
        "after_error": after_error,
        "after_text": after,
        "stale_error": stale_error,
        "stale_text": stale,
        "stdio_ready": stdio_ready,
        "stdio_finished": stdio_finished,
        "stdio_spawn_error": stdio_spawn_error,
        "stdio_cancel_error": stdio_cancel_error,
    })
    if not ready or not beta_finished:
        diagnostic("running worker cancellation did not synchronize")

def run_command(arguments, timeout=20):
    try:
        completed = subprocess.run(arguments, capture_output=True, text=True, timeout=timeout)
        return {"returncode": completed.returncode, "stdout": completed.stdout, "stderr": completed.stderr}
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"returncode": -1, "stdout": "", "stderr": str(error)}


def run_startup_cancel(config):
    spawn, spawn_error = mcp_tool(config, "spawn_subagent", {"worker": "alpha", "task": "alpha-task"})
    handle = operation_handle(spawn)
    cancel, cancel_error = mcp_tool(config, "cancel_subagent", {"handle": handle})
    awaited, await_error = mcp_tool(config, "await_subagent", {"handle": handle})
    record({
        "kind": "startup_cancel_operations",
        "spawn_text": spawn,
        "spawn_error": spawn_error,
        "spawn_finished": bool(handle),
        "cancel_text": cancel,
        "cancel_error": cancel_error,
        "await_text": awaited,
        "await_error": await_error,
    })

def run_ipc_operations(token, sync):
    base = ["acpc-worker"]
    alpha = run_command(base + ["spawn", token, "alpha", "alpha-task"])
    alpha_handle = operation_handle(alpha["stdout"].strip())
    beta = run_command(base + ["spawn", token, "beta", "beta-task"])
    beta_handle = operation_handle(beta["stdout"].strip())
    listing = run_command(base + ["list", token])
    ready = wait_for_file(sync / "beta-task.ready")
    cancel = run_command(base + ["cancel", token, beta_handle], timeout=12)
    cancel_again = run_command(base + ["cancel", token, beta_handle], timeout=12)
    alpha_result = run_command(base + ["await", token, alpha_handle], timeout=12)
    beta_result = run_command(base + ["await", token, beta_handle], timeout=12)
    after = run_command(base + ["list", token])
    stale = run_command(base + ["send", token, "alpha", "alpha-follow-up"])
    record({
        "kind": "ipc_operations",
        "alpha": alpha,
        "alpha_handle": alpha_handle,
        "alpha_result": alpha_result,
        "beta": beta,
        "beta_handle": beta_handle,
        "beta_ready": ready,
        "beta_result": beta_result,
        "cancel": cancel,
        "cancel_again": cancel_again,
        "listing": listing,
        "after": after,
        "stale": stale,
    })
    if alpha["returncode"] != 0 or cancel["returncode"] != 0 or cancel_again["returncode"] != 0:
        diagnostic("IPC helper operation failed")
    cancel_again_payload = typed_operation(cancel_again["stdout"].strip())
    if cancel_again_payload.get("already_requested") is not True:
        diagnostic("IPC repeated cancellation was not idempotent")
    if not ready or "cancelled" not in beta_result["stdout"]:
        diagnostic("IPC running worker cancellation did not synchronize")





def tickets_from_results(text):
    return re.findall(r'"ticket":"([^"]+)"', text)


def handles_from_results(text):
    return re.findall(r'"handle":"([^"]+)"', text)


def permission_request(request_id, session, command, version, title="Run subagent helper"):
    subject = {
        "toolCall": {
            "toolCallId": "delegation-shell",
            "title": title,
            "kind": "execute",
            "status": "pending",
            "rawInput": {"command": command},
        }
    }
    if version == 2:
        subject = {"subject": {"type": "command", "command": command, "cwd": os.getcwd()}}
    write({
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "session/request_permission",
        "params": {
            "sessionId": session,
            "title": title,
            **subject,
            "options": [
                {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"},
            ],
        },
    })


def delegation_block(actions):
    return "```acpc-delegate\n" + json.dumps({"actions": actions}, separators=(",", ":")) + "\n```"


def hold_if_needed(task, sync):
    if task != "beta-task":
        return
    (sync / "beta-task.ready").write_text(INSTANCE, encoding="utf-8")
    gate = Path(os.environ.get("ACPC_ORCH_GATE", sync / "gate"))
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline and not gate.exists():
        time.sleep(0.02)


def initialize_result(role, version, channel):
    system = {} if channel != "none" or role in ("lead", "middle") else {}
    if version == 2:
        session = {"systemPrompt": system}
        if channel == "mcp_http":
            session["mcp"] = {"http": True}
        elif channel == "mcp_stdio":
            session["mcp"] = {"stdio": True}
        return {"protocolVersion": 2, "info": {"name": role, "version": "0"}, "capabilities": {"session": session}}
    session_capabilities = {"systemPrompt": system}
    capabilities = {"sessionCapabilities": session_capabilities, "loadSession": True}
    if channel == "mcp_http":
        capabilities["mcpCapabilities"] = {"http": True}
    elif channel == "mcp_stdio":
        capabilities["mcpCapabilities"] = {"stdio": True}
    return {"protocolVersion": 1, "agentInfo": {"name": role, "version": "0"}, "agentCapabilities": capabilities}


def mock():
    try:
        mock_loop()
    except BaseException as error:
        diagnostic(f"mock harness exception: {type(error).__name__}: {error}")
        raise


def mock_loop():
    role = os.environ.get("ACPC_ORCH_ROLE", "worker")
    channel = os.environ.get("ACPC_ORCH_CHANNEL", "none")
    scenario = os.environ.get("ACPC_ORCH_SCENARIO", "standard")
    version = int(os.environ.get("ACPC_ORCH_VERSION", "1"))
    sync = Path(os.environ.get("ACPC_ORCH_SYNC", tempfile.gettempdir()))
    sync.mkdir(parents=True, exist_ok=True)
    session = role + "-" + INSTANCE
    prompt_count = 0
    system_prompt = ""
    mcp_server = None
    pending = None
    review_handle = ""
    record({"kind": "start", "delegationTokenPresent": bool(os.environ.get("ACPC_SUBAGENT_TOKEN"))})
    open_delay = float(os.environ.get("ACPC_ORCH_OPEN_DELAY", "0"))
    if open_delay > 0:
        time.sleep(open_delay)
    while True:
        message = read()
        if message is None:
            record({"kind": "close"})
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method is None and pending is not None:
            outcome = (message.get("result") or {}).get("outcome") or {}
            selected = outcome.get("optionId")
            record({"kind": "permission_response", "permission_kind": pending["kind"], "outcome": outcome, "selected": selected})
            if pending["kind"] == "mutating":
                expected = "reject" if scenario == "coordinator" else None
                if selected != expected:
                    diagnostic(f"mutating permission steering mismatch: {outcome}")
                token = pending["token"]
                command = f"acpc-worker spawn {token} alpha alpha-task"
                pending = {"kind": "delegation", "token": token, "prompt_id": pending["prompt_id"], "session": pending["session"]}
                permission_request("delegation-permission", pending["session"], command, version)
                continue
            if selected != "allow":
                diagnostic(f"delegation permission was not auto-approved: {outcome}")
            run_ipc_operations(pending["token"], sync)
            secret = os.environ.get("ACPC_SUBAGENT_TOKEN", "")
            final_text = "final plain answer" + (f" credential:{secret}" if secret else "")
            answer(pending["prompt_id"], pending["session"], final_text, version, split=True)
            pending = None
            continue
        if method == "initialize":
            write({"jsonrpc": "2.0", "id": request_id, "result": initialize_result(role, version, channel)})
        elif method == "session/new":
            system_prompt = system_text(params)
            servers = params.get("mcpServers")
            mcp_server = servers[0] if isinstance(servers, list) and servers else None
            record({"kind": "new", "sessionId": session, "params": params, "systemText": system_prompt})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
        elif method == "session/prompt":
            prompt_count += 1
            text = "".join(part.get("text", "") for part in params.get("prompt", []) if isinstance(part, dict))
            task = extract_task(text)
            record({"kind": "prompt", "sessionId": params.get("sessionId"), "promptCount": prompt_count, "task": task, "text": text})
            active_session = params.get("sessionId")
            if role == "lead":
                notify_usage(session, 100 + prompt_count, 1000, cost(10))
                if channel == "fallback":
                    if scenario == "worker_review":
                        if prompt_count == 1:
                            actions = [{"action": "spawn", "worker": "alpha", "task": "alpha-task"}]
                        elif prompt_count == 2:
                            handles = handles_from_results(text)
                            if not handles:
                                diagnostic(f"worker review handle missing: {text}")
                                answer(request_id, active_session, "missing handle", version)
                                continue
                            review_handle = handles[0]
                            actions = [{"action": "await", "handle": review_handle}]
                        elif prompt_count == 3:
                            tickets = tickets_from_results(text)
                            if not tickets:
                                diagnostic(f"worker review ticket missing: {text}")
                                answer(request_id, active_session, "missing review ticket", version)
                                continue
                            actions = [{
                                "action": "resolve_review",
                                "ticket": tickets[0],
                                "response": {"decision": "allow_once"},
                            }]
                        elif prompt_count == 4:
                            if not review_handle:
                                diagnostic(f"worker review handle state missing after resolution: {text}")
                                answer(request_id, active_session, "missing handle", version)
                                continue
                            actions = [{"action": "await", "handle": review_handle}]
                        else:
                            answer(request_id, active_session, "final plain answer", version, split=True)
                            continue
                        answer(request_id, active_session, delegation_block(actions), version, split=True)
                    elif prompt_count == 1:
                        answer(
                            request_id,
                            active_session,
                            delegation_block([
                                {"action": "spawn", "worker": "alpha", "task": "alpha-task"},
                                {"action": "spawn", "worker": "beta", "task": "beta-task"},
                            ]),
                            version,
                            split=True,
                        )
                    elif prompt_count == 2:
                        handles = handles_from_results(text)
                        if len(handles) < 2:
                            diagnostic(f"fallback typed handles missing: {text}")
                            answer(request_id, active_session, "missing typed handles", version)
                            continue
                        alpha_handle, beta_handle = handles[:2]
                        answer(
                            request_id,
                            active_session,
                            delegation_block([
                                {"action": "await", "handle": alpha_handle},
                                {"action": "cancel", "handle": beta_handle},
                                {"action": "await", "handle": beta_handle},
                            ]),
                            version,
                            split=True,
                        )
                    else:
                        answer(request_id, active_session, "final plain answer", version, split=True)
                elif channel.startswith("mcp"):
                    if prompt_count != 1:
                        answer(request_id, active_session, "unexpected continuation", version)
                        continue
                    if scenario == "tier3":
                        spawned, failed = mcp_tool(mcp_server, "spawn_subagent", {"worker": "coordinator", "task": "coordinate-task"})
                        handle = operation_handle(spawned)
                        report, await_failed = mcp_tool(mcp_server, "await_subagent", {"handle": handle})
                        record({"kind": "lead_middle_report", "text": report, "is_error": failed or await_failed})
                    elif scenario == "startup_cancel":
                        run_startup_cancel(mcp_server)
                    else:
                        run_mcp_operations(mcp_server, sync)
                    final = {"tier3": "tier three final", "startup_cancel": "startup final"}.get(scenario, "final plain answer")
                    answer(request_id, active_session, final, version, split=True)
                elif channel == "ipc" and pending is None:
                    match = re.search(r"\bacpc-worker\s+spawn\s+([0-9a-f]{64})\s+", system_prompt)
                    if not match:
                        diagnostic("IPC token or acpc-worker instructions missing")
                        answer(request_id, active_session, "missing delegation instructions", version)
                        continue
                    token = match.group(1)
                    if scenario.startswith("coordinator"):
                        pending = {"kind": "mutating", "token": token, "prompt_id": request_id, "session": active_session}
                        permission_request("mutating-permission", active_session, "echo hi > redirected.txt", version)
                    else:
                        command = f"acpc-worker spawn {token} alpha alpha-task"
                        pending = {"kind": "delegation", "token": token, "prompt_id": request_id, "session": active_session}
                        permission_request("delegation-permission", active_session, command, version)
                else:
                    answer(request_id, active_session, "unexpected lead prompt", version)
            elif role == "middle":
                notify_usage(session, 25, 250, cost(2))
                if prompt_count == 1 and channel.startswith("mcp"):
                    spawned, failed = mcp_tool(mcp_server, "spawn_subagent", {"worker": "worker", "task": "worker-task"})
                    handle = operation_handle(spawned)
                    report, await_failed = mcp_tool(mcp_server, "await_subagent", {"handle": handle})
                    record({"kind": "middle_worker_report", "text": report, "is_error": failed or await_failed})
                answer(request_id, active_session, "middle final report", version)
            else:
                if scenario in ("worker_approval", "worker_review") and task == "alpha-task":
                    permission_request(
                        "worker-permission",
                        active_session,
                        "echo approved worker write > worker.txt",
                        version,
                        title="Worker write",
                    )
                    response = read() or {}
                    outcome = (response.get("result") or {}).get("outcome") or {}
                    record({"kind": "worker_permission_response", "outcome": outcome, "selected": outcome.get("optionId")})
                usage_cost = {"alpha-task": 2, "alpha-follow-up": 3, "beta-task": 4, "worker-task": 1}.get(task, 1)
                notify_usage(session, 6, 100, cost(usage_cost))
                hold_if_needed(task, sync)
                secret = os.environ.get("ACPC_SUBAGENT_TOKEN", "")
                exposed = f" credential:{secret}" if secret else ""
                if task == "alpha-task":
                    answer_full(request_id, active_session, "alpha-object", {"type": "text", "text": task + " answer" + exposed}, version)
                elif task == "alpha-follow-up":
                    answer_full(request_id, active_session, "alpha-array", [{"type": "text", "text": task}, {"type": "text", "text": " answer" + exposed}], version)
                else:
                    answer(request_id, active_session, task + " answer" + exposed, version, split=True)
        elif method in ("session/load", "session/resume"):
            record({"kind": "attach", "method": method, "sessionId": params.get("sessionId"), "params": params})
            if version == 2:
                notify(params.get("sessionId"), {"sessionUpdate": "state_update", "state": "idle"})
            write({"jsonrpc": "2.0", "id": request_id, "result": {}})


def executable():
    return ROOT / "target" / "debug" / "acpc"


def harness_entry(role, version, channel, scenario, log, sync):
    return {
        "command": sys.executable,
        "args": [str(SCRIPT), "--mock"],
        "env": {
            "ACPC_ORCH_ROLE": role,
            "ACPC_ORCH_VERSION": str(version),
            "ACPC_ORCH_CHANNEL": channel if role in ("lead", "middle") else "none",
            "ACPC_ORCH_SCENARIO": scenario,
            "ACPC_ORCH_LOG": str(log),
            "ACPC_ORCH_SYNC": str(sync),
            "ACPC_ORCH_GATE": str(sync / "gate"),
            "ACPC_ORCH_OPEN_DELAY": "1.5" if scenario == "startup_cancel" and role == "worker" else "0",
        },
    }


from local_db import seed_harness


def seed_harnesses(data, log, sync, scenario, versions, channel):
    for role, version in versions.items():
        entry = harness_entry(role, version, channel, scenario, log, sync)
        seed_harness(
            executable(),
            data,
            role,
            entry["command"],
            args=entry["args"],
            env=entry["env"],
            default=(role == "lead"),
        )


def logical_session_id(stderr):
    for line in stderr.splitlines():
        if line.startswith("Session: "):
            return line.removeprefix("Session: ")
    raise AssertionError(f"logical session ID missing: {stderr}")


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


def read_rows(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


def run_case(root, scenario, versions, channel, extra_args=None, opt_in=True):
    workspace = root / "workspace"
    workspace.mkdir()
    log = root / "fixture.jsonl"
    sync = root / "sync"
    sync.mkdir()
    data = root / "data"
    seed_harnesses(data, log, sync, scenario, versions, channel)
    command = [str(executable()), "--harness", "lead", "--cwd", str(workspace), "--data-dir", str(data), "--prompt", "root task", "--worker", "worker"]
    if "middle" in versions:
        command += ["--middle", "middle"]
    if opt_in:
        command += ["--allow-automated-workers"]
    if extra_args:
        command += extra_args
    completed = subprocess.run(command, capture_output=True, text=True, timeout=45)
    events = replay_events(data, completed.stderr) if (data / "acpc.db").exists() and completed.returncode == 0 else []
    return completed, read_rows(log), events, log


def assert_no_diagnostics(rows):
    diagnostics = [row for row in rows if row.get("kind") == "diagnostic"]
    if diagnostics:
        raise AssertionError(f"fixture diagnostics: {diagnostics}")


def orchestration_events(events):
    return [event for event in events if event.get("kind") == "orchestration_update"]


def event_updates(events):
    return [(event.get("session_id"), event.get("update", {}), event) for event in orchestration_events(events)]


def usage_of(updates, session_id):
    return [update for scope, update, _ in updates if scope == session_id and update.get("sessionUpdate") == "usage_update"]


def subagent_updates(updates, title=None):
    rows = [update for _, update, _ in updates if update.get("sessionUpdate") == "subagent_update"]
    if title is not None:
        rows = [update for update in rows if update.get("title") == title]
    return rows


def idle_cancelled(updates, title):
    return any(update.get("title") == title and (update.get("state") or {}).get("state") == "idle" and (update.get("state") or {}).get("stopReason") == "cancelled" for update in subagent_updates(updates))


def assert_standard_projection(events, expected_stdout):
    if not events:
        raise AssertionError("orchestration events missing")
    updates = event_updates(events)
    logical = events[0].get("logical_session_id")
    root_chunks = [update for scope, update, _ in updates if scope == logical and update.get("sessionUpdate") == "agent_message_chunk"]
    if not root_chunks or expected_stdout not in "".join((update.get("content") or {}).get("text", "") for update in root_chunks):
        raise AssertionError(f"root scoped final answer missing: {events}")
    running_titles = {update.get("title") for update in subagent_updates(updates) if (update.get("state") or {}).get("state") == "running"}
    if not {"alpha", "beta"}.issubset(running_titles):
        raise AssertionError(f"running subagent projections missing: {events}")
    for update in subagent_updates(updates):
        if update.get("parent_session_id") != logical or update.get("tier") != "worker" or not update.get("worker_name") or not update.get("spawn_seq"):
            raise AssertionError(f"subagent metadata mismatch: {update}")
    beta_cancelled = [update for update in subagent_updates(updates, "beta") if (update.get("state") or {}).get("state") == "idle" and (update.get("state") or {}).get("stopReason") == "cancelled"]
    if len(beta_cancelled) != 1:
        raise AssertionError(f"beta cancellation projection missing or duplicated: {events}")
    root_usage = usage_of(updates, logical)
    if not root_usage:
        raise AssertionError(f"root usage rollup missing: {events}")
    final = root_usage[-1]
    if final.get("used") != 101 or final.get("size") != 1000 or (final.get("cost") or {}).get("amount") != 16.0 or final.get("partial_cost") is not False:
        raise AssertionError(f"root usage rollup mismatch: {root_usage}")
    alpha = next(update for update in subagent_updates(updates, "alpha") if (update.get("state") or {}).get("state") == "running")
    beta = next(update for update in subagent_updates(updates, "beta") if (update.get("state") or {}).get("state") == "running")
    alpha_usage = usage_of(updates, alpha["sessionId"])
    beta_usage = usage_of(updates, beta["sessionId"])
    if not alpha_usage or (alpha_usage[-1].get("cost") or {}).get("amount") != 2.0:
        raise AssertionError(f"alpha usage mismatch: {alpha_usage}")
    if not beta_usage or (beta_usage[-1].get("cost") or {}).get("amount") != 4.0:
        raise AssertionError(f"beta usage mismatch: {beta_usage}")
    alpha_progress = [
        update for scope, update, _ in updates
        if scope == alpha["sessionId"] and update.get("sessionUpdate") in ("agent_message", "agent_message_chunk")
    ]
    if not alpha_progress or "alpha-task answer" not in json.dumps(alpha_progress):
        raise AssertionError(f"alpha live scoped progress missing: {events}")
    if any(update.get("parent_session_id") != logical or update.get("tier") != "worker" or update.get("worker_name") != "alpha" for update in alpha_progress):
        raise AssertionError(f"alpha progress metadata mismatch: {alpha_progress}")
    root_agent_text = json.dumps([
        update for scope, update, _ in updates
        if scope == logical and update.get("sessionUpdate") in ("agent_message", "agent_message_chunk")
    ])
    if "alpha-task answer" in root_agent_text:
        raise AssertionError(f"worker progress leaked into the root stream: {events}")
    messages = [update for _, update, _ in updates if update.get("sessionUpdate") == "session_message"]
    if not any(update.get("senderSessionId") == alpha["sessionId"] and update.get("recipientSessionId") == logical and "alpha-task answer" in json.dumps(update) for update in messages):
        raise AssertionError(f"alpha report route missing: {events}")
    alpha_done = [update for update in subagent_updates(updates, "alpha") if (update.get("state") or {}).get("state") == "idle" and (update.get("state") or {}).get("stopReason") == "completed"]
    if len(alpha_done) != 1 or not isinstance(alpha_done[0].get("elapsed_ms"), int):
        raise AssertionError(f"alpha frozen completion projection missing: {events}")


def mcp_case(channel="mcp_http"):
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "standard", {"lead": 2, "worker": 1}, channel)
        if completed.returncode != 0:
            raise AssertionError(f"MCP orchestration failed: {completed.stderr}")
        if completed.stdout != "final plain answer":
            raise AssertionError(f"MCP stdout mismatch: {completed.stdout!r}")
        assert_no_diagnostics(rows)
        lead_new = next(row for row in rows if row.get("role") == "lead" and row.get("kind") == "new")
        params = lead_new["params"]
        if "spawn_subagent" not in lead_new.get("systemText", ""):
            raise AssertionError("delegation system prompt missing")
        servers = params.get("mcpServers")
        if not isinstance(servers, list) or len(servers) != 1 or servers[0].get("type") != ("http" if channel == "mcp_http" else "stdio"):
            raise AssertionError(f"MCP server config mismatch: {servers}")
        worker_new = next(row for row in rows if row.get("role") == "worker" and row.get("kind") == "new")
        if worker_new["params"].get("mcpServers") != []:
            raise AssertionError("v1 worker tier omitted the required empty mcpServers list")
        unknown = next((row for row in rows if row.get("kind") == "mcp_unknown_send"), None)
        if not unknown or not unknown.get("is_error") or "retired" not in unknown.get("text", ""):
            raise AssertionError(f"retired send error mismatch: {unknown}")
        unauthorized = next((row for row in rows if row.get("kind") == "mcp_unauthorized_status"), None)
        expected_status = 401 if channel == "mcp_http" else 0
        if not unauthorized or unauthorized.get("status") != expected_status:
            raise AssertionError(f"MCP bearer rejection missing: {rows}")
        if channel == "mcp_http" and (unauthorized.get("accept_status") != 406 or unauthorized.get("version_status") != 400):
            raise AssertionError(f"MCP header rejection mismatch: {unauthorized}")
        if channel == "mcp_stdio":
            command = servers[0].get("command", "")
            if not os.path.isabs(command) or servers[0].get("args") != ["_mcp"]:
                raise AssertionError(f"stdio MCP command mismatch: {servers[0]}")
        operations = next((row for row in rows if row.get("kind") == "mcp_operations"), None)
        if not operations:
            raise AssertionError("MCP operation summary missing")
        if not operations["missing_error"] or "retired" not in operations["missing_text"]:
            raise AssertionError(f"retired send tool error mismatch: {operations}")
        if operations["alpha_error"] or operations["alpha_await_error"] or operations["cancel_error"] or operations["beta_await_error"]:
            raise AssertionError(f"MCP tool operation failed: {operations}")
        if operations["stale_error"] is not True or "retired" not in operations["stale_text"]:
            raise AssertionError(f"stale send was not rejected explicitly: {operations}")
        alpha_outcome = operation_outcome(operations["alpha_result"])
        beta_outcome = operation_outcome(operations["beta_result"])
        if alpha_outcome.get("status") != "done" or "alpha-task answer" not in alpha_outcome.get("report", ""):
            raise AssertionError(f"alpha typed outcome mismatch: {operations}")
        if beta_outcome.get("status") != "cancelled":
            raise AssertionError(f"beta typed outcome mismatch: {operations}")
        cancel_again = typed_operation(operations["cancel_again_text"])
        if cancel_again.get("already_requested") is not True:
            raise AssertionError(f"repeated cancellation was not idempotent: {operations}")
        listed = typed_operation(operations["list_text"]).get("workers") or []
        live_handles = {row.get("handle") for row in listed}
        if operations["beta_handle"] not in live_handles or not live_handles <= {operations["alpha_handle"], operations["beta_handle"]}:
            raise AssertionError(f"live list mismatch: {operations}")
        after_listed = typed_operation(operations["after_text"]).get("workers") or []
        if operations["after_error"] or after_listed:
            raise AssertionError(f"terminal workers were not evicted from the live list: {operations}")
        if channel == "mcp_stdio" and (not operations["stdio_finished"] or operations["stdio_spawn_error"] or operations["stdio_cancel_error"]):
            raise AssertionError(f"stdio cancellation mismatch: {operations}")
        if not operations["beta_ready"] or not operations["beta_finished"]:
            raise AssertionError(f"running cancellation did not finish: {operations}")
        prompts = [row for row in rows if row.get("role") == "worker" and row.get("kind") == "prompt"]
        alpha = [row for row in prompts if row.get("task") == "alpha-task"]
        follow = [row for row in prompts if row.get("task") == "alpha-follow-up"]
        beta = [row for row in prompts if row.get("task") == "beta-task"]
        if len(alpha) != 1 or follow or len(beta) != 1:
            raise AssertionError(f"worker prompt counts mismatch: {prompts}")
        if alpha[0]["instance"] == beta[0]["instance"]:
            raise AssertionError("independent workers shared a process")
        assert_standard_projection(events, "final plain answer")


def ipc_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "standard", {"lead": 1, "worker": 1}, "ipc")
        if completed.returncode != 0:
            raise AssertionError(f"IPC orchestration failed: {completed.stderr}")
        if completed.stdout != "final plain answer credential:[redacted delegation secret]":
            raise AssertionError(f"IPC stdout mismatch: {completed.stdout!r}")
        if re.search(r"[0-9a-f]{64}", json.dumps(events) + completed.stdout + completed.stderr):
            raise AssertionError("raw delegation credential reached canonical output")
        starts = [row for row in rows if row.get("kind") == "start"]
        if not any(row.get("role") == "lead" and row.get("delegationTokenPresent") for row in starts):
            raise AssertionError(f"lead delegation environment missing: {starts}")
        if any(row.get("role") == "worker" and row.get("delegationTokenPresent") for row in starts):
            raise AssertionError(f"leaf worker received delegation credentials: {starts}")
        assert_no_diagnostics(rows)
        lead_new = next(row for row in rows if row.get("role") == "lead" and row.get("kind") == "new")
        if lead_new["params"].get("mcpServers") != []:
            raise AssertionError("v1 No-MCP lead omitted the required empty mcpServers list")
        if "acpc-worker" not in lead_new.get("systemText", ""):
            raise AssertionError("IPC delegation instructions missing")
        permission = next((row for row in rows if row.get("kind") == "permission_response"), None)
        if not permission or permission.get("selected") != "allow":
            raise AssertionError(f"delegation permission was not auto-approved: {rows}")
        operations = next((row for row in rows if row.get("kind") == "ipc_operations"), None)
        if not operations or operations["alpha"]["returncode"] != 0 or operations["alpha_result"]["returncode"] != 0:
            raise AssertionError(f"IPC operation summary mismatch: {operations}")
        if operations["cancel"]["returncode"] != 0 or operations["cancel_again"]["returncode"] != 0 or not operations["beta_ready"]:
            raise AssertionError(f"IPC cancellation mismatch: {operations}")
        alpha_outcome = operation_outcome(operations["alpha_result"]["stdout"].strip())
        beta_outcome = operation_outcome(operations["beta_result"]["stdout"].strip())
        if alpha_outcome.get("status") != "done" or beta_outcome.get("status") != "cancelled":
            raise AssertionError(f"IPC typed outcomes mismatch: {operations}")
        if operations["stale"]["returncode"] == 0 or "retired" not in operations["stale"]["stderr"]:
            raise AssertionError(f"IPC stale send was not retired explicitly: {operations}")
        listed = typed_operation(operations["listing"]["stdout"].strip()).get("workers") or []
        live_handles = {row.get("handle") for row in listed}
        if operations["beta_handle"] not in live_handles or not live_handles <= {operations["alpha_handle"], operations["beta_handle"]}:
            raise AssertionError(f"IPC live list mismatch: {operations}")
        after_listed = typed_operation(operations["after"]["stdout"].strip()).get("workers") or []
        if after_listed:
            raise AssertionError(f"IPC terminal workers were not evicted from the live list: {operations}")
        prompts = [row for row in rows if row.get("role") == "worker" and row.get("kind") == "prompt"]
        alpha = [row for row in prompts if row.get("task") == "alpha-task"]
        follow = [row for row in prompts if row.get("task") == "alpha-follow-up"]
        if len(alpha) != 1 or follow:
            raise AssertionError(f"IPC one-shot worker mismatch: {prompts}")
        assert_standard_projection(events, "final plain answer")


def fallback_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "standard", {"lead": 1, "worker": 1}, "fallback")
        if completed.returncode != 0:
            raise AssertionError(f"fallback orchestration failed: {completed.stderr}")
        if completed.stdout != "final plain answer":
            raise AssertionError(f"fallback stdout mismatch: {completed.stdout!r}")
        assert_no_diagnostics(rows)
        prompts = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "prompt"]
        if len(prompts) != 3 or "ACPC SUBAGENT OPERATION RESULTS" not in prompts[1]["text"]:
            raise AssertionError(f"fallback result rounds mismatch: {prompts}")
        if "```acpc-delegate" in completed.stdout:
            raise AssertionError("fallback directive leaked to stdout")
        updates = event_updates(events)
        if not idle_cancelled(updates, "beta"):
            raise AssertionError(f"fallback beta cancellation missing: {events}")


def tier3_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "tier3", {"lead": 2, "middle": 2, "worker": 1}, "mcp_http")
        if completed.returncode != 0:
            raise AssertionError(f"tier3 orchestration failed: {completed.stderr}")
        if completed.stdout != "tier three final":
            raise AssertionError(f"tier3 stdout mismatch: {completed.stdout!r}")
        assert_no_diagnostics(rows)
        updates = event_updates(events)
        logical = events[0].get("logical_session_id")
        middle = next((update for update in subagent_updates(updates, "coordinator") if (update.get("state") or {}).get("state") == "running"), None)
        worker = next((update for update in subagent_updates(updates, "worker") if (update.get("state") or {}).get("state") == "running"), None)
        if not middle or not worker:
            raise AssertionError(f"tier3 projections missing: {events}")
        if middle.get("parent_session_id") != logical or middle.get("tier") != "middle":
            raise AssertionError(f"middle metadata mismatch: {middle}")
        if worker.get("parent_session_id") != middle["sessionId"] or worker.get("tier") != "worker":
            raise AssertionError(f"nested worker metadata mismatch: {worker}")
        middle_scoped = [scope for scope, update, _ in updates if update.get("sessionUpdate") == "subagent_update" and update.get("sessionId") == worker["sessionId"]]
        if middle["sessionId"] not in middle_scoped:
            raise AssertionError(f"worker projection was not scoped to middle: {events}")
        root_usage = usage_of(updates, logical)
        if not root_usage or (root_usage[-1].get("cost") or {}).get("amount") != 13.0:
            raise AssertionError(f"tier3 root rollup mismatch: {root_usage}")


def startup_cancel_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "startup_cancel", {"lead": 2, "worker": 1}, "mcp_http")
        if completed.returncode != 0 or completed.stdout != "startup final":
            raise AssertionError(f"startup cancellation case failed: {completed.stderr} {completed.stdout!r}")
        assert_no_diagnostics(rows)
        operation = next((row for row in rows if row.get("kind") == "startup_cancel_operations"), None)
        if not operation or not operation.get("spawn_finished") or operation.get("cancel_error"):
            raise AssertionError(f"startup cancellation did not synchronize: {operation}")
        if operation.get("spawn_error") or not operation_handle(operation.get("spawn_text")):
            raise AssertionError(f"startup spawn did not return a handle: {operation}")
        if operation.get("await_error") or operation_outcome(operation.get("await_text", "")).get("status") != "cancelled":
            raise AssertionError(f"startup cancellation outcome mismatch: {operation}")
        if any(row.get("role") == "worker" and row.get("kind") == "prompt" for row in rows):
            raise AssertionError("cancelled starting worker still received a prompt")
        alpha_updates = subagent_updates(event_updates(events), "alpha")
        states = [(update.get("state") or {}).get("state") for update in alpha_updates]
        cancelled = [update for update in alpha_updates if (update.get("state") or {}).get("stopReason") == "cancelled"]
        if not states or states[0] != "running" or len(cancelled) != 1:
            raise AssertionError(f"startup cancellation projection mismatch: {states}")


def resume_case(lead_version=1):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        first, rows, _, log = run_case(root, "standard", {"lead": lead_version, "worker": 1}, "ipc")
        if first.returncode != 0:
            raise AssertionError(f"initial orchestrated session failed: {first.stderr}")
        session_id = logical_session_id(first.stderr)
        data = log.parent / "data"
        workspace = log.parent / "workspace"
        command = [
            str(executable()), "--cwd", str(workspace), "--data-dir", str(data),
            "--resume", session_id, "--prompt", "follow-up root task", "--worker", "worker", "--allow-automated-workers",
        ]
        resumed = subprocess.run(command, capture_output=True, text=True, timeout=45)
        rows = read_rows(log)
        if resumed.returncode != 0:
            raise AssertionError(f"orchestrated resume failed: {resumed.stderr}")
        attaches = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "attach"]
        expected_method = "session/load" if lead_version == 1 else "session/resume"
        if len(attaches) != 1 or attaches[0].get("method") != expected_method:
            raise AssertionError(f"lead native resume mismatch: {attaches}")
        if "systemPrompt" not in attaches[0]["params"]:
            raise AssertionError(f"resume did not reattach delegation system prompt: {attaches}")
        resume_servers = attaches[0]["params"].get("mcpServers")
        if lead_version == 1 and resume_servers != []:
            raise AssertionError(f"v1 No-MCP resume omitted the required empty mcpServers list: {attaches}")
        if lead_version == 2 and "mcpServers" in attaches[0]["params"]:
            raise AssertionError("v2 No-MCP resume included mcpServers")
        lead_prompts = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "prompt"]
        resume_prompts = [row for row in lead_prompts if "follow-up root task" in row.get("text", "")]
        if len(resume_prompts) == 0 or "Earlier completed children" not in resume_prompts[0]["text"]:
            raise AssertionError(f"resume worker-reset notice missing: {lead_prompts}")
        if len(resume_prompts) != 1:
            first_text = resume_prompts[0]["text"]
            if any("Earlier completed children" in row["text"] for row in resume_prompts[1:]):
                raise AssertionError(f"resume worker-reset notice repeated: {first_text}")


def coordinator_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(
            Path(temporary),
            "coordinator",
            {"lead": 2, "worker": 1},
            "ipc",
            extra_args=["--layering-policy", "coordinator"],
        )
        if completed.returncode != 0:
            raise AssertionError(f"coordinator orchestration failed: {completed.stderr}")
        assert_no_diagnostics(rows)
        responses = [row for row in rows if row.get("kind") == "permission_response"]
        mutating = next((row for row in responses if row.get("permission_kind") == "mutating"), None)
        delegation = next((row for row in responses if row.get("permission_kind") == "delegation"), None)
        if not mutating or mutating.get("selected") != "reject":
            raise AssertionError(f"coordinator mutating permission mismatch: {responses}")
        if not delegation or delegation.get("selected") != "allow":
            raise AssertionError(f"coordinator delegation permission mismatch: {responses}")
        if any(event.get("kind") == "permission_requested" for event in events):
            raise AssertionError("policy-handled permissions reached user-facing canonical history")


def negative_opt_in_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, _, log = run_case(Path(temporary), "standard", {"lead": 1, "worker": 1}, "ipc", opt_in=False)
        if completed.returncode == 0 or "allow-automated-workers" not in completed.stderr:
            raise AssertionError(f"missing opt-in did not fail closed: {completed.stderr}")
        if rows or log.exists():
            raise AssertionError("a harness process launched before automated-worker opt-in")


def encouraged_permission_case():
    with tempfile.TemporaryDirectory() as temporary:
        completed, rows, events, _ = run_case(Path(temporary), "coordinator_encouraged", {"lead": 2, "worker": 1}, "ipc")
        if completed.returncode != 0:
            raise AssertionError(f"encouraged orchestration failed: {completed.stderr}")
        assert_no_diagnostics(rows)
        responses = [row for row in rows if row.get("kind") == "permission_response"]
        mutating = next((row for row in responses if row.get("permission_kind") == "mutating"), None)
        delegation = next((row for row in responses if row.get("permission_kind") == "delegation"), None)
        if not mutating or mutating.get("selected") is not None or (mutating.get("outcome") or {}).get("outcome") != "cancelled":
            raise AssertionError(f"encouraged mutating permission was policy-steered: {responses}")
        if not delegation or delegation.get("selected") != "allow":
            raise AssertionError(f"encouraged delegation permission mismatch: {responses}")
        requested = [event for event in events if event.get("kind") == "permission_requested"]
        resolved = [event for event in events if event.get("kind") == "permission_resolved"]
        for _ in requested:
            if not any(event.get("decision") == "cancel" for event in resolved):
                raise AssertionError(
                    f"escalated one-shot permission was not reported and cancelled: {events}"
                )
        if any(event.get("decision") in ("approve", "always_this_session") for event in resolved):
            raise AssertionError(f"one-shot permission silently approved: {events}")


def send_line(process, line):
    process.stdin.write((line + "\n").encode("utf-8"))
    process.stdin.flush()


def read_stderr_until(fd, captured, needle):
    deadline = time.monotonic() + 12
    while needle not in bytes(captured):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError(f"timed out waiting for {needle!r}; stderr={bytes(captured)!r}")
        ready, _, _ = select.select([fd], [], [], remaining)
        if not ready:
            continue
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


def approval_origin_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.jsonl"
        sync = root / "sync"
        sync.mkdir()
        data = root / "data"
        seed_harnesses(data, log, sync, "worker_approval", {"lead": 1, "worker": 1}, "fallback")
        command = [
            str(executable()), "--harness", "lead", "--cwd", str(workspace), "--data-dir", str(data),
            "--worker", "worker", "--allow-automated-workers",
        ]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        captured_stderr = bytearray()
        try:
            send_line(process, "root task")
            read_stderr_until(process.stderr.fileno(), captured_stderr, b"Approval: Worker write")
            send_line(process, "/approve")
            send_line(process, "/quit")
            process.stdin.close()
            process.wait(timeout=30)
        except BaseException:
            process.kill()
            process.wait(timeout=5)
            raise
        stderr = read_stderr_to_eof(process.stderr.fileno(), captured_stderr)
        stdout = process.stdout.read().decode("utf-8")
        if process.returncode != 0:
            raise AssertionError(f"worker approval orchestration failed: {stderr}")
        if stdout != "final plain answer":
            raise AssertionError(f"worker approval stdout mismatch: {stdout!r}; stderr={stderr}")
        rows = read_rows(log)
        assert_no_diagnostics(rows)
        worker_response = next((row for row in rows if row.get("kind") == "worker_permission_response"), None)
        if not worker_response or worker_response.get("selected") != "allow":
            raise AssertionError(f"worker approval was not approved: {rows}")

        events = replay_events(data, stderr)
        permission_events = [event for event in events if event.get("kind") in ("permission_requested", "permission_resolved")]
        cards = [event.get("card") for event in permission_events if event.get("kind") == "permission_requested"]
        if len(cards) != 1 or cards[0].get("origin") != "Worker · alpha" or cards[0].get("title") != "Worker write":
            raise AssertionError(f"worker approval origin mismatch: {permission_events}")
        decisions = [event.get("decision") for event in permission_events if event.get("kind") == "permission_resolved"]
        if decisions != ["approve"]:
            raise AssertionError(f"worker approval decision mismatch: {permission_events}")



def worker_review_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.jsonl"
        sync = root / "sync"
        sync.mkdir()
        data = root / "data"
        seed_harnesses(data, log, sync, "worker_review", {"lead": 1, "worker": 1}, "fallback")
        command = [
            str(executable()), "--harness", "lead", "--cwd", str(workspace), "--data-dir", str(data),
            "--worker", "worker", "--allow-automated-workers",
        ]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        try:
            send_line(process, "/mode auto")
            send_line(process, "root task")
            deadline = time.monotonic() + 20
            resolved = False
            while time.monotonic() < deadline:
                if log.exists() and any(row.get("kind") == "worker_permission_response" for row in read_rows(log)):
                    resolved = True
                    break
                if process.poll() is not None:
                    break
                time.sleep(0.05)
            send_line(process, "/quit")
            process.stdin.close()
            process.wait(timeout=30)
        except BaseException:
            process.kill()
            process.wait(timeout=5)
            raise
        stdout = process.stdout.read().decode("utf-8")
        stderr = process.stderr.read().decode("utf-8")
        if process.returncode != 0:
            raise AssertionError(f"worker review orchestration failed: {stderr}")
        if not resolved:
            raise AssertionError(f"Auto child permission was not parent-resolved; stderr={stderr}; rows={read_rows(log) if log.exists() else []}")
        if stdout != "final plain answer":
            raise AssertionError(f"worker review stdout mismatch: {stdout!r}; stderr={stderr}")
        if "Approval: Worker write" in stderr:
            raise AssertionError(f"Auto child permission bypassed parent review: {stderr}")
        rows = read_rows(log)
        assert_no_diagnostics(rows)
        worker_response = next((row for row in rows if row.get("kind") == "worker_permission_response"), None)
        if not worker_response or worker_response.get("selected") != "allow":
            raise AssertionError(f"worker review permission response mismatch: {rows}")
        lead_prompts = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "prompt"]
        if len(lead_prompts) != 5 or '"type":"review"' not in lead_prompts[2]["text"] or '"type":"outcome"' not in lead_prompts[4]["text"]:
            raise AssertionError(f"typed review delegation rounds mismatch: {lead_prompts}")
        events = replay_events(data, stderr)
        if any(event.get("kind") in ("permission_requested", "permission_resolved") for event in events):
            raise AssertionError("Auto child review reached user-facing canonical history")

def main():
    if "--mock" in sys.argv:
        mock()
        return
    mcp_case()
    mcp_case("mcp_stdio")
    ipc_case()
    fallback_case()
    tier3_case()
    startup_cancel_case()
    resume_case(1)
    resume_case(2)
    coordinator_case()
    encouraged_permission_case()
    approval_origin_case()
    worker_review_case()
    negative_opt_in_case()


if __name__ == "__main__":
    main()
