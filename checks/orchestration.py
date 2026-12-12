import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
SENTINEL = "RAW_TOOL_SENTINEL"
INSTANCE = uuid.uuid4().hex[:12]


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
        with open(path, "a", encoding="utf-8") as log:
            log.write(json.dumps(row, separators=(",", ":")) + "\n")


def diagnostic(message):
    record({"role": os.environ.get("ACPC_ORCH_ROLE", "unknown"), "kind": "diagnostic", "message": message, "instance": INSTANCE})


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def notify_usage(session, used, size, **fields):
    notify(session, {"sessionUpdate": "usage_update", "used": used, "size": size, **fields})


def reported_cost(amount, currency="USD"):
    return {"amount": amount, "currency": currency}


def payload_task(text):
    try:
        line = text.strip().splitlines()[-1]
        return json.loads(line).get("task", "")
    except (IndexError, json.JSONDecodeError, AttributeError):
        return ""


def answer(request_id, session, text, version, split=False, full=False, raw_tool=False):
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "running"})
        write({"jsonrpc": "2.0", "id": request_id, "result": {}})
    if raw_tool:
        notify(session, {"sessionUpdate": "tool_call", "toolCallId": "raw-1", "status": "completed", "rawInput": {"secret": SENTINEL}})
    message_id = "message-" + INSTANCE
    if full and version == 2:
        notify(session, {"sessionUpdate": "agent_message", "messageId": message_id, "content": [{"type": "text", "text": text}]})
    else:
        if split and len(text) > 8:
            first, second = len(text) // 3, 2 * len(text) // 3
            pieces = [text[:first], text[first:second], text[second:]]
        else:
            pieces = [text]
        for piece in pieces:
            notify(session, {"sessionUpdate": "agent_message_chunk", "messageId": message_id, "content": {"type": "text", "text": piece}})
    if version == 2:
        notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})
    else:
        write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def dispatch(actions):
    return "ACPC_DISPATCH " + json.dumps({"actions": actions}, separators=(",", ":"))


def synchronize_workers(task):
    sync = os.environ.get("ACPC_ORCH_SYNC", "")
    if not sync or task not in ("alpha-task", "beta-task"):
        return
    root = Path(sync)
    (root / (task + ".ready")).write_text(INSTANCE, encoding="utf-8")
    deadline = time.monotonic() + 5
    required = [root / "alpha-task.ready", root / "beta-task.ready"]
    while time.monotonic() < deadline:
        if all(path.exists() for path in required):
            return
        time.sleep(0.01)
    diagnostic("worker synchronization deadline passed")


def hold_workers(task):
    gate = os.environ.get("ACPC_ORCH_HOLD", "")
    if not gate or task not in ("alpha-task", "beta-task"):
        return
    path = Path(gate)
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if path.exists():
            return
        time.sleep(0.01)
    diagnostic("worker hold deadline passed")


def lead_answer(prompt_count, scenario):
    if scenario == "tier2":
        if prompt_count == 1:
            return dispatch([
                {"action": "spawn", "worker": "alpha", "task": "alpha-task"},
                {"action": "spawn", "worker": "beta", "task": "beta-task"},
            ])
        if prompt_count == 2:
            return dispatch([
                {"action": "send", "worker": "alpha", "task": "alpha-follow-up"},
                {"action": "cancel", "worker": "beta"},
            ])
        return "final plain answer\u0007"
    if scenario == "tier3":
        if prompt_count == 1:
            return dispatch([{"action": "spawn", "worker": "coordinator", "task": "coordinate-task"}])
        return "tier three final"
    if scenario == "duplicate":
        return dispatch([
            {"action": "spawn", "worker": "alpha", "task": "one"},
            {"action": "spawn", "worker": "alpha", "task": "two"},
        ])
    if scenario == "unknown":
        return dispatch([{"action": "send", "worker": "missing", "task": "unknown task"}])
    if scenario == "duplicate-field":
        return 'ACPC_DISPATCH {"actions":[{"action":"spawn","worker":"alpha","worker":"beta","task":"one"}]}'
    if scenario == "unknown-field":
        return 'ACPC_DISPATCH {"actions":[{"action":"spawn","worker":"alpha","task":"one","command":"rm"}]}'
    return "ordinary final"


def mock():
    role = os.environ.get("ACPC_ORCH_ROLE", "worker")
    record({"role": role, "kind": "start", "instance": INSTANCE})
    scenario = os.environ.get("ACPC_ORCH_SCENARIO", "tier2")
    version = int(os.environ.get("ACPC_ORCH_VERSION", "1"))
    session = role + "-" + INSTANCE
    prompt_count = 0
    while True:
        message = read()
        if message is None:
            record({"role": role, "kind": "close", "instance": INSTANCE})
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            if version == 2:
                result = {"protocolVersion": 2, "info": {"name": role, "version": "0"}, "capabilities": {"session": {}}}
            else:
                result = {"protocolVersion": 1, "agentInfo": {"name": role, "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}}}
            write({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            if params.get("mcpServers") != []:
                diagnostic("session/new MCP servers were not empty")
            record({"role": role, "kind": "new", "instance": INSTANCE, "sessionId": session, "params": params})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
        elif method == "session/prompt":
            prompt_count += 1
            text = "".join(part.get("text", "") for part in params.get("prompt", []) if isinstance(part, dict))
            task = payload_task(text)
            record({"role": role, "kind": "prompt", "instance": INSTANCE, "sessionId": params.get("sessionId"), "promptCount": prompt_count, "task": task, "text": text})
            if role == "lead":
                if scenario == "tier2":
                    notify_usage(session, 100 + prompt_count, 1000, cost=reported_cost(10))
                elif scenario == "tier3":
                    if prompt_count == 1:
                        notify_usage(session, 51, 500, cost=reported_cost(10))
                    else:
                        notify_usage(session, 52, 500)
                answer(request_id, params.get("sessionId"), lead_answer(prompt_count, scenario), version, split=True)
            elif role == "middle":
                if scenario == "tier3":
                    notify_usage(session, 25, 250, cost=reported_cost(2))
                if scenario == "tier3" and prompt_count == 1:
                    answer(request_id, params.get("sessionId"), dispatch([{"action": "spawn", "worker": "worker", "task": "worker-task"}]), version, split=True)
                else:
                    answer(request_id, params.get("sessionId"), "middle final report", version)
            else:
                synchronize_workers(task)
                hold_workers(task)
                if scenario == "tier2":
                    notify_usage(session, 6, 100, cost=reported_cost({"alpha-task": 2, "alpha-follow-up": 3, "beta-task": 4}[task]))
                elif scenario == "tier3":
                    notify_usage(session, 5, 50, cost=reported_cost(1))
                    notify_usage(session, 6, 50)
                    notify_usage(session, 7, 50, cost=reported_cost(1, "EUR"))
                    notify_usage(session, 8, 50, cost=None)
                    notify_usage(session, 9, 50, cost=reported_cost(2))
                if scenario == "tier2" and task == "beta-task":
                    text = 'ACPC_DISPATCH {"actions":[{"action":"spawn","worker":"gamma","task":"nested-task"}]}'
                else:
                    text = task + " answer"
                answer(request_id, params.get("sessionId"), text, version, full=(version == 2 and scenario == "tier3"), raw_tool=True)


def executable():
    return ROOT / "target" / "debug" / "acpc"


def harness_entry(role, version, scenario, log, sync, hold=""):
    return {
        "transport": "stdio",
        "command": sys.executable,
        "args": [str(SCRIPT), "--mock"],
        "env": {
            "ACPC_ORCH_ROLE": role,
            "ACPC_ORCH_VERSION": str(version),
            "ACPC_ORCH_SCENARIO": scenario,
            "ACPC_ORCH_LOG": str(log),
            "ACPC_ORCH_SYNC": str(sync),
            "ACPC_ORCH_HOLD": str(hold),
        },
    }


from local_db import seed_harness


def seed_harnesses(data, log, sync, scenario, versions, hold=""):
    for role, version in versions.items():
        entry = harness_entry(role, version, scenario, log, sync, hold)
        seed_harness(
            executable(),
            data,
            role,
            entry["command"],
            args=entry["args"],
            env=entry["env"],
            default=(role == "lead"),
        )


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


def run_case(root, scenario, versions, extra_args=None, opt_in=True):
    workspace = root / "workspace"
    workspace.mkdir()
    log = root / "fixture.jsonl"
    sync = root / "sync"
    sync.mkdir()
    data = root / "data"
    seed_harnesses(data, log, sync, scenario, versions)
    command = [str(executable()), "--harness", "lead", "--cwd", str(workspace), "--data-dir", str(data), "--prompt", "root task", "--worker", "worker"]
    if "middle" in versions:
        command += ["--middle", "middle"]
    if opt_in:
        command += ["--allow-automated-workers"]
    if extra_args:
        command += extra_args
    completed = subprocess.run(command, capture_output=True, text=True, timeout=30)
    return completed, read_rows(log), replay_events(data, completed.stderr) if (data / "acpc.db").exists() and completed.returncode == 0 else [], log


def assert_no_diagnostics(rows):
    diagnostics = [row for row in rows if row.get("kind") == "diagnostic"]
    if diagnostics:
        raise AssertionError(f"fixture diagnostics: {diagnostics}")


def state_matches(update, state, stop_reason=None):
    snapshot = update.get("state")
    if "stopReason" in update or not isinstance(snapshot, dict) or snapshot.get("state") != state:
        return False
    return stop_reason is None or snapshot.get("stopReason") == stop_reason


def orchestration_events(events):
    return [event for event in events if event.get("kind") == "orchestration_update"]


def usage_of(updates, session_id):
    return [update for scope, update in updates if scope == session_id and update.get("sessionUpdate") == "usage_update"]


def tier2_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        completed, rows, events, _ = run_case(root, "tier2", {"lead": 1, "worker": 1})
        if completed.returncode != 0:
            raise AssertionError(f"tier2 orchestration failed: {completed.stderr}")
        if completed.stdout != "final plain answer":
            raise AssertionError(f"final stdout mismatch: {completed.stdout!r}")
        if "\u0007" in completed.stdout:
            raise AssertionError(f"control bell reached stdout: {completed.stdout!r}")
        if "ACPC_DISPATCH" in completed.stdout or SENTINEL in completed.stdout:
            raise AssertionError(f"directive or raw tool output leaked: {completed.stdout!r}")
        assert_no_diagnostics(rows)
        worker_prompts = [row for row in rows if row.get("role") == "worker" and row.get("kind") == "prompt"]
        alpha = [row for row in worker_prompts if row.get("task") == "alpha-task"]
        follow = [row for row in worker_prompts if row.get("task") == "alpha-follow-up"]
        beta = [row for row in worker_prompts if row.get("task") == "beta-task"]
        if len(alpha) != 1 or len(follow) != 1 or len(beta) != 1:
            raise AssertionError(f"worker prompt counts mismatch: {worker_prompts}")
        if alpha[0]["instance"] != follow[0]["instance"] or alpha[0]["sessionId"] != follow[0]["sessionId"]:
            raise AssertionError(f"send did not reuse the alpha native session: {worker_prompts}")
        if alpha[0]["instance"] == beta[0]["instance"]:
            raise AssertionError("independent workers shared one child process")
        lead_prompts = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "prompt"]
        if len(lead_prompts) != 3 or not lead_prompts[1]["text"].startswith("ACPC WORKER REPORTS:"):
            raise AssertionError(f"lead did not receive reports in the same session: {lead_prompts}")
        report_text = lead_prompts[1]["text"]
        reports = json.loads(report_text[report_text.index("["):])
        if [report.get("worker") for report in reports] != ["alpha", "beta"]:
            raise AssertionError(f"worker report order mismatch: {reports}")
        if len({row.get("sessionId") for row in lead_prompts}) != 1:
            raise AssertionError(f"lead native session changed across rounds: {lead_prompts}")
        if any(SENTINEL in row.get("text", "") for row in lead_prompts):
            raise AssertionError("raw tool sentinel reached a lead report prompt")
        if any(row.get("task") == "nested-task" for row in worker_prompts):
            raise AssertionError("worker directive-like report triggered nested delegation")
        if SENTINEL in json.dumps(events, separators=(",", ":")):
            raise AssertionError("raw tool sentinel was serialized in canonical orchestration events")
        projected = orchestration_events(events)
        updates = [(event.get("session_id"), event.get("update", {})) for event in projected]
        malformed_states = [update for _, update in updates if update.get("sessionUpdate") == "subagent_update" and ("stopReason" in update or not isinstance(update.get("state"), dict))]
        if malformed_states:
            raise AssertionError(f"subagent state is not a nested StateUpdate object: {malformed_states}")
        root_scope = lead_prompts[0]["sessionId"]
        subagents = [update for _, update in updates if update.get("sessionUpdate") == "subagent_update" and state_matches(update, "running")]
        titles = {update.get("title"): update.get("sessionId") for update in subagents}
        if set(titles) != {"alpha", "beta"} or len(set(titles.values())) != 2:
            raise AssertionError(f"child projection ids mismatch: {projected}")
        alpha_id = titles["alpha"]
        beta_id = titles["beta"]
        root_usage = usage_of(updates, root_scope)
        if root_usage[-1] != {"sessionUpdate": "usage_update", "used": 103, "size": 1000, "cost": reported_cost(17)}:
            raise AssertionError(f"tier2 root usage rollup mismatch: {root_usage}")
        alpha_costs = [update.get("cost") for update in usage_of(updates, alpha_id)]
        if alpha_costs != [reported_cost(2), reported_cost(3)]:
            raise AssertionError(f"alpha usage cost sequence mismatch: {alpha_costs}")
        beta_usage = usage_of(updates, beta_id)
        if beta_usage[-1].get("cost") != reported_cost(4):
            raise AssertionError(f"beta final usage cost mismatch: {beta_usage}")
        if not any(update.get("sessionUpdate") == "subagent_update" and update.get("sessionId") == beta_id and state_matches(update, "idle", "cancelled") for _, update in updates):
            raise AssertionError(f"beta cancellation projection missing: {projected}")
        messages = [(scope, update) for scope, update in updates if update.get("sessionUpdate") == "session_message"]
        if not any(scope == root_scope and update.get("senderSessionId") == root_scope and update.get("recipientSessionId") == alpha_id for scope, update in messages):
            raise AssertionError(f"alpha task route missing: {projected}")
        if not any(scope == root_scope and update.get("senderSessionId") == alpha_id and update.get("recipientSessionId") == root_scope for scope, update in messages):
            raise AssertionError(f"alpha report route missing: {projected}")
        first_reference = {}
        for index, (scope, update) in enumerate(updates):
            target = update.get("sessionId") or update.get("recipientSessionId") or update.get("senderSessionId")
            if target in (alpha_id, beta_id) and target not in first_reference:
                first_reference[target] = (index, update)
        for child_id in (alpha_id, beta_id):
            first = first_reference.get(child_id)
            if not first or first[1].get("sessionUpdate") != "subagent_update" or not state_matches(first[1], "running"):
                raise AssertionError(f"child was referenced before its running projection: {projected}")
        final_updates = [update for scope, update in updates if scope == root_scope and update.get("sessionUpdate") == "agent_message_chunk" and "final plain answer" in json.dumps(update)]
        if not final_updates:
            raise AssertionError(f"final scoped root answer missing: {projected}")
        final_text = final_updates[-1].get("content", {}).get("text")
        if final_text != "final plain answer\u0007":
            raise AssertionError(f"canonical final text was incorrectly sanitized: {final_text!r}")
        if not any(scope == root_scope and update.get("sessionUpdate") == "session_message" and "ACPC_DISPATCH" in json.dumps(update) for scope, update in updates):
            raise AssertionError(f"directive-like worker report was not preserved as evidence: {projected}")


def live_projection_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        log = root / "fixture.jsonl"
        sync = root / "sync"
        sync.mkdir()
        gate = sync / "gate"
        data = root / "data"
        seed_harnesses(data, log, sync, "tier2", {"lead": 1, "worker": 1}, gate)
        command = [str(executable()), "--harness", "lead", "--cwd", str(workspace), "--data-dir", str(data), "--prompt", "root task", "--worker", "worker", "--allow-automated-workers"]
        process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
        lines = []
        line_queue = queue.Queue()

        def pump_stderr():
            for line in process.stderr:
                lines.append(line)
                line_queue.put(line)

        pump = threading.Thread(target=pump_stderr, daemon=True)
        pump.start()
        released = False
        try:
            deadline = time.monotonic() + 8
            seen = set()
            while time.monotonic() < deadline and len(seen) < 2:
                try:
                    line = line_queue.get(timeout=0.05)
                except queue.Empty:
                    if process.poll() is not None:
                        raise AssertionError("orchestration exited before live subagent projections")
                    continue
                stripped = line.strip()
                if stripped == "Subagent alpha: running":
                    seen.add("alpha")
                elif stripped == "Subagent beta: running":
                    seen.add("beta")
            if len(seen) != 2:
                raise AssertionError(f"live subagent projections missing before worker release: {''.join(lines)}")
            before_release = "".join(lines)
            if "Subagent alpha: idle" in before_release or "Subagent beta: idle" in before_release:
                raise AssertionError(f"worker completed before the hold gate: {before_release}")
            gate.write_text("release", encoding="utf-8")
            released = True
            returncode = process.wait(timeout=15)
            stdout = process.stdout.read()
            pump.join(2)
            stderr = "".join(lines)
        finally:
            if not released:
                gate.write_text("release", encoding="utf-8")
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            pump.join(2)
        if returncode != 0:
            raise AssertionError(f"live projection orchestration failed: {stderr}")
        if stdout != "final plain answer":
            raise AssertionError(f"live projection stdout mismatch: {stdout!r}")
        assert_no_diagnostics(read_rows(log))


def tier3_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        completed, rows, events, _ = run_case(root, "tier3", {"lead": 2, "middle": 1, "worker": 2})
        if completed.returncode != 0:
            raise AssertionError(f"tier3 orchestration failed: {completed.stderr}")
        if completed.stdout != "tier three final":
            raise AssertionError(f"tier3 stdout mismatch: {completed.stdout!r}")
        assert_no_diagnostics(rows)
        projected = orchestration_events(events)
        updates = [(event.get("session_id"), event.get("update", {})) for event in projected]
        malformed_states = [update for _, update in updates if update.get("sessionUpdate") == "subagent_update" and ("stopReason" in update or not isinstance(update.get("state"), dict))]
        if malformed_states:
            raise AssertionError(f"nested subagent state is not a StateUpdate object: {malformed_states}")
        running = [update for _, update in updates if update.get("sessionUpdate") == "subagent_update" and state_matches(update, "running")]
        coordinator = next((update for update in running if update.get("title") == "coordinator"), None)
        worker = next((update for update in running if update.get("title") == "worker"), None)
        if not coordinator or not worker or coordinator.get("sessionId") == worker.get("sessionId"):
            raise AssertionError(f"tier3 child projections mismatch: {projected}")
        middle_id = coordinator["sessionId"]
        if not any(scope == middle_id and update.get("sessionUpdate") == "subagent_update" and update.get("sessionId") == worker.get("sessionId") and state_matches(update, "running") for scope, update in updates):
            raise AssertionError(f"worker projection was not scoped to middle: {projected}")
        lead_prompts = [row for row in rows if row.get("role") == "lead" and row.get("kind") == "prompt"]
        root_scope = lead_prompts[0]["sessionId"]
        root_usage = usage_of(updates, root_scope)
        if root_usage[-1] != {"sessionUpdate": "usage_update", "used": 52, "size": 500, "cost": reported_cost(14)}:
            raise AssertionError(f"tier3 root usage rollup mismatch: {root_usage}")
        middle_usage = usage_of(updates, middle_id)
        if middle_usage[-1] != {"sessionUpdate": "usage_update", "used": 25, "size": 250, "cost": reported_cost(4)}:
            raise AssertionError(f"tier3 middle usage rollup mismatch: {middle_usage}")
        worker_usage = usage_of(updates, worker["sessionId"])
        worker_sequence = [(update.get("used"), update.get("cost")) for update in worker_usage]
        expected_worker_sequence = [(5, reported_cost(1)), (6, reported_cost(1)), (7, reported_cost(1, "EUR")), (8, None), (9, reported_cost(2))]
        if worker_sequence != expected_worker_sequence or any(update.get("size") != 50 for update in worker_usage):
            raise AssertionError(f"tier3 worker usage sequence mismatch: {worker_usage}")
        root_costs = [update.get("cost") for update in root_usage]
        expected_root_costs = [
            reported_cost(10), None, reported_cost(12), None,
            reported_cost(13), None, reported_cost(14), reported_cost(14),
        ]
        if root_costs != expected_root_costs:
            raise AssertionError(f"tier3 root cost sequence mismatch: {root_costs}")
        messages = [(scope, update) for scope, update in updates if update.get("sessionUpdate") == "session_message"]
        if not any(scope == middle_id and update.get("recipientSessionId") == worker.get("sessionId") for scope, update in messages):
            raise AssertionError(f"middle-to-worker scoped message missing: {projected}")


def negative_opt_in_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        completed, rows, _, log = run_case(root, "tier2", {"lead": 1, "worker": 1}, opt_in=False)
        if completed.returncode == 0 or "allow-automated-workers" not in completed.stderr:
            raise AssertionError(f"missing opt-in did not fail closed: {completed.stderr}")
        if rows or log.exists():
            raise AssertionError("a harness process launched before automated-worker opt-in")


def invalid_batch_case(scenario):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        completed, rows, _, _ = run_case(root, scenario, {"lead": 1, "worker": 1})
        if completed.returncode == 0 or "invalid orchestration directives" not in completed.stderr:
            raise AssertionError(f"{scenario} batch did not fail closed: {completed.stderr}")
        if any(row.get("role") == "worker" for row in rows):
            raise AssertionError(f"{scenario} batch launched a child: {rows}")


def main():
    if "--mock" in sys.argv:
        mock()
        return
    tier2_case()
    live_projection_case()
    tier3_case()
    negative_opt_in_case()
    invalid_batch_case("duplicate")
    invalid_batch_case("unknown")
    invalid_batch_case("duplicate-field")
    invalid_batch_case("unknown-field")


if __name__ == "__main__":
    main()
