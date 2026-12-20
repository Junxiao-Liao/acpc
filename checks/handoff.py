import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
SECRET = "RAW-SECRET-SENTINEL"


def write(message):
    sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def record(message):
    path = os.environ.get("ACPC_HANDOFF_LOG", "")
    if path:
        with open(path, "a", encoding="utf-8") as log:
            log.write(json.dumps(message, separators=(",", ":")) + "\n")


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


def answer_v1(request_id, session, text):
    notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def answer_v2(request_id, session, text):
    notify(session, {"sessionUpdate": "state_update", "state": "running"})
    write({"jsonrpc": "2.0", "id": request_id, "result": {}})
    notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    notify(session, {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"})


def mock():
    role = os.environ["ACPC_ROLE"]
    sessions = 0
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            if role == "append":
                result = {"protocolVersion": 2, "info": {"name": role, "version": "0"}, "capabilities": {"session": {"systemPrompt": {}}}}
                if os.environ.get("ACPC_HANDOFF_GATE"):
                    result["capabilities"]["session"]["additionalDirectories"] = {}
            else:
                session_capabilities = {"additionalDirectories": {}} if role == "fallback" else {}
                result = {"protocolVersion": 1, "agentInfo": {"name": role, "version": "0"}, "agentCapabilities": {"sessionCapabilities": session_capabilities, "mcpCapabilities": {"stdio": False, "http": False}}}
            write({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            record({"role": role, "kind": "new", "params": params})
            gate = os.environ.get("ACPC_HANDOFF_GATE")
            if gate:
                deadline = time.monotonic() + 8
                while not Path(gate).exists():
                    if time.monotonic() >= deadline:
                        raise AssertionError("timed out waiting for handoff gate")
                    time.sleep(0.02)
            if role == "error":
                write({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "fixture refusal"}})
                continue
            sessions += 1
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": role + "-session"}})
        elif method == "session/prompt":
            text = "".join(part.get("text", "") for part in params.get("prompt", []) if isinstance(part, dict))
            handoff = text.startswith("ACPC HANDOFF:")
            record({"role": role, "kind": "prompt", "sessionId": params.get("sessionId"), "text": text, "handoff": handoff})
            session = params.get("sessionId")
            if role == "summarizer":
                if text.startswith("Summarize the following session handoff data."):
                    answer_v1(request_id, session, "fixture summary")
                else:
                    answer_v1(request_id, session, "target answer")
            elif role == "summarizer_error":
                write({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "summary failure"}})
            elif role == "source":
                if os.environ.get("ACPC_ORCHESTRATED") == "1":
                    if "orchestrated worker report" in text:
                        answer_v1(request_id, session, "source answer")
                    elif "ACPC SUBAGENT OPERATION RESULTS:" in text or "ACPC SUBAGENT JOIN:" in text:
                        handles = re.findall(r'"handle":"([^"]+)"', text)
                        tickets = re.findall(r'"ticket":"([^"]+)"', text)
                        if tickets:
                            block = {"actions": [{"action": "resolve_review", "ticket": tickets[0], "response": {"decision": "allow_once"}}]}
                        elif handles:
                            block = {"actions": [{"action": "await", "handle": handles[0]}]}
                        else:
                            answer_v1(request_id, session, "source answer")
                            continue
                        answer_v1(request_id, session, "```acpc-delegate\n" + json.dumps(block, separators=(",", ":")) + "\n```")
                    else:
                        block = {"actions": [{"action": "spawn", "worker": "alpha", "task": "alpha-task"}]}
                        answer_v1(request_id, session, "```acpc-delegate\n" + json.dumps(block, separators=(",", ":")) + "\n```")
                else:
                    if text == "hello":
                        notify(session, {"sessionUpdate": "tool_call", "status": "failed", "rawInput": {"secret": SECRET}})
                    answer_v1(request_id, session, "source answer")
            elif role == "append":
                answer_v2(request_id, session, "target answer")
            elif role == "worker":
                answer_v1(request_id, session, "orchestrated worker report")
            else:
                answer_v1(request_id, session, "target answer")


def executable():
    return ROOT / "target" / "debug" / "acpc"


from local_db import seed_harness


def seed_handoff_db(data, log, secondary, summarizer=None, orchestrated=False):
    for key, role in (("source", "source"), ("secondary", secondary)):
        env = {"ACPC_ROLE": role, "ACPC_HANDOFF_LOG": str(log)}
        if orchestrated and key == "source":
            env["ACPC_ORCHESTRATED"] = "1"
        seed_harness(
            executable(),
            data,
            key,
            sys.executable,
            args=[str(SCRIPT), "--mock"],
            env=env,
            default=(key == "source"),
        )
    if orchestrated:
        seed_harness(
            executable(),
            data,
            "worker",
            sys.executable,
            args=[str(SCRIPT), "--mock"],
            env={"ACPC_ROLE": "worker", "ACPC_HANDOFF_LOG": str(log)},
        )
    for role in ("summarizer", "summarizer_error"):
        seed_harness(
            executable(),
            data,
            role,
            sys.executable,
            args=[str(SCRIPT), "--mock"],
            env={"ACPC_ROLE": role, "ACPC_HANDOFF_LOG": str(log)},
        )
    subprocess.run(
        [str(executable()), "--data-dir", str(data), "config", "add-dir", "shared"],
        check=True,
        capture_output=True,
        text=True,
        timeout=15,
    )
    if summarizer:
        subprocess.run(
            [
                str(executable()),
                "--data-dir",
                str(data),
                "config",
                "handoff",
                "--summarize-with",
                summarizer,
                "--minimum-events",
                "1",
            ],
            check=True,
            capture_output=True,
            text=True,
            timeout=15,
        )


def run_case(secondary, summarizer=None, orchestrated=False):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        (workspace / "shared").mkdir(parents=True)
        log = root / "fixture.jsonl"
        data = root / "data"
        seed_handoff_db(data, log, secondary, summarizer, orchestrated)
        command = [str(executable()), "--harness", "source", "--cwd", str(workspace), "--data-dir", str(data)]
        input_text = "hello\n/switch secondary\ncontinue\n/quit\n"
        if orchestrated:
            command.extend(["--worker", "worker", "--allow-automated-workers"])
            input_text = "hello\n/switch secondary\n/quit\n"
        completed = subprocess.run(command, input=input_text, capture_output=True, text=True, timeout=30)
        records = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []
        session_id = None
        for line in completed.stderr.splitlines():
            if line.startswith("Session: "):
                session_id = line.removeprefix("Session: ")
        events = []
        if session_id:
            replay = subprocess.run([str(executable()), "--data-dir", str(data), "--replay", session_id], capture_output=True, text=True, timeout=15)
            events = [json.loads(line) for line in replay.stdout.splitlines()]
        return completed, records, events, str((workspace / "shared").resolve())


def assert_positive(secondary, summarizer, expect_summary):
    completed, records, events, shared = run_case(secondary, summarizer)
    if completed.returncode != 0:
        raise AssertionError(f"{secondary} switch failed: {completed.stderr}")
    if "Harness: secondary" not in completed.stderr:
        raise AssertionError(f"switch success missing: {completed.stderr}")
    target_news = [row for row in records if row["role"] == secondary and row["kind"] == "new"]
    if len(target_news) != 1:
        raise AssertionError(f"target new count mismatch: {records}")
    prompts = [row for row in records if row["role"] == secondary and row["kind"] == "prompt"]
    if secondary == "append":
        system = target_news[0]["params"].get("systemPrompt")
        if not system or system.get("mode") != "append":
            raise AssertionError(f"systemPrompt append missing: {target_news[0]}")
        artifact = system["content"][0]["text"]
        if prompts and prompts[0]["handoff"]:
            raise AssertionError("append target received fallback bootstrap prompt")
    else:
        if "systemPrompt" in target_news[0]["params"]:
            raise AssertionError("fallback target unexpectedly received systemPrompt")
        if not prompts or not prompts[0]["handoff"]:
            raise AssertionError(f"fallback bootstrap prompt missing: {prompts}")
        artifact = prompts[0]["text"]
    if "hello" not in artifact or "source answer" not in artifact or SECRET in artifact:
        raise AssertionError("artifact evidence or secret boundary mismatch")
    payload = json.loads(artifact.split("\n", 1)[1])
    expected_evidence = {
        "objective": "hello",
        "recent_user_requests": ["hello"],
        "recent_agent_messages": ["source answer"],
        "open_errors": ["A tool call failed"],
        "workspace_status": None,
        "workspace_diff_summary": None,
        "next_step": "Review the previous objective and workspace status before continuing. Do not assume prior actions succeeded.",
    }
    if payload.get("evidence") != expected_evidence:
        raise AssertionError(f"handoff evidence mismatch: {payload.get('evidence')}")
    if payload.get("summary") != ("fixture summary" if expect_summary else None):
        raise AssertionError(f"handoff summary mismatch: {payload.get('summary')!r}")
    summarizer_news = [row for row in records if row["role"] == summarizer and row["kind"] == "new"]
    summarizer_prompts = [row for row in records if row["role"] == summarizer and row["kind"] == "prompt"]
    if len(summarizer_news) != 1 or len(summarizer_prompts) != 1 or not summarizer_prompts[0]["text"].startswith("Summarize the following session handoff data."):
        raise AssertionError(f"summarizer invocation mismatch: {records}")
    if summarizer_prompts[0]["sessionId"] != summarizer + "-session":
        raise AssertionError("summarizer did not use its distinct session")
    if "source answer" not in summarizer_prompts[0]["text"] or SECRET in summarizer_prompts[0]["text"]:
        raise AssertionError("summarizer received wrong evidence boundary")
    directories = target_news[0]["params"].get("additionalDirectories")
    if secondary == "fallback" and directories != [shared]:
        raise AssertionError(f"fallback additionalDirectories mismatch: {directories}")
    if secondary == "append" and directories is not None:
        raise AssertionError("append target received unadvertised additionalDirectories")
    expected_servers = [] if secondary == "fallback" else None
    if target_news[0]["params"].get("mcpServers") != expected_servers:
        raise AssertionError(f"plain target MCP server boundary mismatch: {target_news[0]['params']!r}")
    if not any(row["sessionId"] == secondary + "-session" and row["text"] == "continue" for row in prompts):
        raise AssertionError(f"continue did not stay on target: {prompts}")
    if events and len({event.get("logical_session_id") for event in events}) != 1:
        raise AssertionError("handoff events crossed logical sessions")
    kinds = [event.get("kind") for event in events]
    if "handoff_compiled" not in kinds or "harness_bound" not in kinds:
        raise AssertionError(f"handoff events missing: {events}")
    handoff_index = kinds.index("handoff_compiled")
    if kinds[handoff_index + 1] != "harness_bound" or events[handoff_index + 1].get("harness_id") != "secondary":
        raise AssertionError(f"atomic handoff binding mismatch: {events}")
    if events[handoff_index].get("summarized") is not expect_summary:
        raise AssertionError(f"persisted summarized flag mismatch: {events[handoff_index]}")
    if not any(event.get("kind") == "prompt_submitted" and event.get("text") == "continue" for event in events):
        raise AssertionError(f"continue prompt missing from canonical replay: {events}")
    if any(event.get("kind") == "prompt_submitted" and str(event.get("text", "")).startswith("ACPC HANDOFF:") for event in events):
        raise AssertionError("bootstrap prompt leaked into canonical prompts")


def assert_orchestrated_positive():
    completed, records, events, _ = run_case("append", None, True)
    if completed.returncode != 0:
        raise AssertionError(f"orchestrated switch failed: {completed.stderr}")
    worker_prompts = [row for row in records if row["role"] == "worker" and row["kind"] == "prompt"]
    worker_text = worker_prompts[0]["text"] if worker_prompts else ""
    if len(worker_prompts) != 1 or not worker_text.startswith("<delegation_instructions>\nYou are a bounded worker.") or not worker_text.endswith("<user_task>\nalpha-task\n</user_task>"):
        raise AssertionError(f"worker delegation mismatch: {records}")
    source_prompts = [row for row in records if row["role"] == "source" and row["kind"] == "prompt"]
    first_source = source_prompts[0]["text"] if source_prompts else ""
    if not first_source.startswith("<delegation_instructions>\nYou are the lead.") or not first_source.endswith("<user_task>\nhello\n</user_task>") or first_source.count("<delegation_instructions>") != 1:
        raise AssertionError(f"lead fallback wrapper mismatch: {first_source}")
    result_prompts = [row for row in source_prompts if "ACPC SUBAGENT OPERATION RESULTS:" in row["text"]]
    if len(source_prompts) < 3 or not result_prompts or not any("orchestrated worker report" in row["text"] for row in result_prompts):
        raise AssertionError(f"fallback result prompt mismatch: {source_prompts}")
    target_news = [row for row in records if row["role"] == "append" and row["kind"] == "new"]
    if len(target_news) != 1:
        raise AssertionError(f"orchestrated target new count mismatch: {records}")
    system = target_news[0]["params"].get("systemPrompt")
    if not system or system.get("mode") != "append":
        raise AssertionError(f"orchestrated handoff systemPrompt missing: {target_news[0]}")
    artifact = system["content"][0]["text"]
    if "acpc-worker spawn" not in artifact or "\nACPC HANDOFF:" not in artifact:
        raise AssertionError(f"orchestrated handoff was not combined with delegation instructions: {artifact}")
    handoff_text = artifact[artifact.index("ACPC HANDOFF:"):]
    payload = json.loads(handoff_text.split("\n", 1)[1])
    messages = (payload.get("evidence") or {}).get("recent_agent_messages") or []
    if "source answer" not in messages or not any(message.startswith("Worker alpha: orchestrated worker report") for message in messages):
        raise AssertionError(f"orchestrated handoff evidence mismatch: {messages}")
    serialized = json.dumps(events)
    if "acpc-delegate" in serialized:
        raise AssertionError(f"raw delegation directive leaked into canonical history: {events}")
    report_index = next((index for index, event in enumerate(events) if event.get("kind") == "orchestration_update" and event.get("update", {}).get("sessionUpdate") == "session_message"), None)
    handoff_index = next((index for index, event in enumerate(events) if event.get("kind") == "handoff_compiled"), None)
    if report_index is None or handoff_index is None or handoff_index < report_index:
        raise AssertionError(f"orchestrated handoff ordering mismatch: {events}")


def assert_negative():
    completed, records, events, _ = run_case("error")
    if completed.returncode != 0:
        raise AssertionError(f"old harness did not survive failed switch: {completed.stderr}")
    if "Switch failed:" not in completed.stderr:
        raise AssertionError(f"switch failure was not reported: {completed.stderr}")
    if completed.stdout.count("source answer") < 2:
        raise AssertionError(f"old harness did not continue: {completed.stdout!r}")
    if any(event.get("kind") == "harness_bound" and event.get("harness_id") == "secondary" for event in events):
        raise AssertionError(f"failed target was bound: {events}")
    if any(event.get("kind") == "handoff_compiled" for event in events):
        raise AssertionError(f"failed target recorded handoff: {events}")


def main():
    if "--mock" in sys.argv:
        mock()
        return
    assert_positive("append", "summarizer", True)
    assert_positive("fallback", "summarizer_error", False)
    assert_orchestrated_positive()
    assert_negative()


if __name__ == "__main__":
    main()
