import json
import re

ROOT_TASK = "released root task"
MIDDLE_TASK = "released delegated task"
LEAF_TASK = "released nested task"
LEAF_REPORT = "released leaf report"
MIDDLE_REPORT = "released middle report"
WORKER_ROLE = "You are a bounded worker"
MIDDLE_ROLE = "You are a middle implementation coordinator."
LEAD_ROLE = "You are the lead."
JOIN_MARKER = "ACPC SUBAGENT JOIN"

HANDLE_PATTERN = re.compile(
    r"handle[^0-9a-f]{0,8}([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})")
TOKEN_PATTERN = re.compile(r"\bacpc-worker\s+spawn\s+([0-9a-f]{64})\s")


def decide(full_text, last_kind, last_text, tier, channel):
    if last_kind == "tool_output":
        if "spawned" in last_text:
            handle = HANDLE_PATTERN.search(last_text)
            if handle is None:
                return ("error", f"spawn output without handle: {last_text[:160]}")
            if channel == "mcp":
                return ("await", handle.group(1))
            token = TOKEN_PATTERN.search(full_text)
            if token is None:
                return ("error", "spawn output but no helper token in conversation")
            return ("bash", f"acpc-worker await {token.group(1)} {handle.group(1)}")
        if "outcome" in last_text or "review" in last_text:
            if MIDDLE_ROLE in full_text and LEAD_ROLE not in full_text:
                return ("text", MIDDLE_REPORT)
            return ("text", f"released tier {tier} final")
        return ("error", f"unexpected tool output: {last_text[:160]}")
    if JOIN_MARKER in last_text:
        return ("error", f"unexpected join nudge in scripted flow: {last_text[:160]}")
    if WORKER_ROLE in full_text:
        return ("text", LEAF_REPORT)
    if MIDDLE_ROLE in full_text:
        if channel == "mcp":
            return ("spawn", "leaf", LEAF_TASK)
        token = TOKEN_PATTERN.search(full_text)
        if token is None:
            return ("error", "middle prompt without helper token")
        import shlex
        return ("bash", f"acpc-worker spawn {token.group(1)} leaf {shlex.quote(LEAF_TASK)}")
    if LEAD_ROLE in full_text:
        return ("spawn", "coordinator", MIDDLE_TASK)
    return ("error", f"unrecognized request: {last_text[:160]}")


def verify(tier, stdout, events):
    assert stdout == f"released tier {tier} final", stdout
    bindings = [event for event in events if event["kind"] == "harness_bound"]
    assert len(bindings) == 1 and bindings[0]["harness_id"] == "lead", bindings
    root = events[0]["logical_session_id"]
    assert bindings[0]["native_session_id"] != root, bindings
    assert sum(event["kind"] == "prompt_finished" for event in events) == 1, events
    projections = [(event["session_id"], event["update"]) for event in events
                   if event["kind"] == "orchestration_update"]
    running = [(scope, update["title"], update["sessionId"]) for scope, update in projections
               if update["sessionUpdate"] == "subagent_update" and update["state"]["state"] == "running"]
    titles = ["coordinator", "leaf"] if tier == 3 else ["coordinator"]
    assert [title for _, title, _ in running] == titles, running
    coordinator = running[0][2]
    assert running[0][0] == root and coordinator != root, running
    edges = [(root, coordinator, MIDDLE_TASK)]
    if tier == 3:
        leaf = running[1][2]
        assert running[1][0] == coordinator and leaf not in {root, coordinator}, running
        edges.extend([(coordinator, leaf, LEAF_TASK), (leaf, coordinator, LEAF_REPORT),
                      (coordinator, root, MIDDLE_REPORT)])
    else:
        edges.append((coordinator, root, LEAF_REPORT))
    actual = [(update["senderSessionId"], update["recipientSessionId"], update["content"][0]["text"])
              for _, update in projections if update["sessionUpdate"] == "session_message"]
    assert actual == edges, actual
