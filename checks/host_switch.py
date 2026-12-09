import uuid
from concurrent.futures import ThreadPoolExecutor

from host import http_request, open_stream, read_log, read_sse_until, wait_for


def replay(session_base, token):
    status, page = http_request("GET", session_base + "/events?after_seq=0", token)
    assert status == 200, (status, page)
    return page


def await_finish(session_base, token, turn_id, description):
    def finished():
        page = replay(session_base, token)
        if any(event["kind"] == "prompt_finished" and event.get("turn_id") == turn_id for event in page):
            return page
        return None

    return wait_for(finished, description)


def check_switch(session_base, token, workspace, root, source_log, page):
    switch_url = session_base + "/switch"
    target_body = {"harness": "switch-target"}

    wrong_token = "0" * 64 if token != "0" * 64 else "1" * 64
    status, body = http_request("POST", switch_url, wrong_token, target_body)
    assert status == 401, (status, body)
    status, body = http_request("POST", switch_url, token, target_body, {"Origin": "https://invalid.test"})
    assert status == 403, (status, body)
    unknown_base = session_base.rsplit("/", 1)[0] + "/" + str(uuid.uuid4())
    status, body = http_request("POST", unknown_base + "/switch", token, target_body)
    assert status == 404, (status, body)
    status, body = http_request("POST", switch_url, token, {"harness": "remote-dummy"})
    assert status == 400, (status, body)
    status, body = http_request("POST", switch_url, token, {"harness": "missing-target"})
    assert status == 400, (status, body)
    status, body = http_request("POST", switch_url, token, {"harness": "switch-target", "extra": True})
    assert status == 400, (status, body)
    status, body = http_request("POST", switch_url, token, {"harness": "fixture"})
    assert status == 409, (status, body)
    status, body = http_request("POST", switch_url, token, {"harness": "switch-error"})
    assert status == 409, (status, body)
    assert replay(session_base, token) == page, "negative probes changed events"
    handoff_log = root / "handoff-fixture.log"
    assert not handoff_log.exists() or not [row for row in read_log(handoff_log) if row.get("kind") == "new" and row.get("role") == "append"], read_log(handoff_log)

    status, source_prompt = http_request("POST", session_base + "/prompts", token, {"text": "post-resume prompt"})
    assert status == 202, (status, source_prompt)

    def decision_ready():
        status, cards = http_request("GET", session_base + "/decisions", token)
        if status == 200 and cards:
            return cards[0]
        return None

    card = wait_for(decision_ready, "resumed permission request")
    assert card["type"] == "permission", card
    status, outcome = http_request("POST", session_base + "/permissions/" + card["card"]["decision_id"], token, {"decision": "approve"})
    assert status == 200 and outcome["status"] == "resolved", (status, outcome)
    page = await_finish(session_base, token, source_prompt["turn_id"], "resumed source prompt completion")
    source_entries = read_log(source_log)
    source_prompts = [entry for entry in source_entries if entry["kind"] == "prompt"]
    baseline_source_prompts = len(source_prompts)

    last_seq = page[-1]["seq"]
    with open_stream(session_base + "/stream?after_seq=" + str(last_seq), token) as stream, ThreadPoolExecutor(max_workers=1) as executor:
        pending_switch = executor.submit(http_request, "POST", switch_url, token, target_body)
        try:
            wait_for(
                lambda: any(row.get("role") == "append" and row.get("kind") == "new" for row in read_log(handoff_log)),
                "held target session launch",
                timeout=5,
            )
            status, rejected = http_request("POST", session_base + "/prompts", token, {"text": "must not be queued during switch"})
            assert status == 409, (status, rejected)
            assert replay(session_base, token) == page, "events recorded while switch was held"
        finally:
            (root / "release-handoff").touch()
        status, switched = pending_switch.result(timeout=12)
        assert status == 200 and switched == {"harness": "switch-target"}, (status, switched)

        def bound(events):
            return len(events) >= 2

        handoff_events = read_sse_until(stream, bound, "harness switch events", 15)
    assert len(handoff_events) == 2, handoff_events
    ids = [int(event["id"]) for event in handoff_events]
    assert ids == [last_seq + 1, last_seq + 2], ids
    compiled, binding = (event["data"] for event in handoff_events)
    assert compiled["kind"] == "handoff_compiled", compiled
    assert compiled["from_harness"] == "fixture" and compiled["to_harness"] == "switch-target", compiled
    assert compiled["summarized"] is False, compiled
    assert binding["kind"] == "harness_bound", binding
    assert binding["harness_id"] == "switch-target", binding
    assert binding["native_session_id"] == "append-session", binding
    assert binding["cwd"] == str(workspace.resolve()), binding
    logical_id = session_base.rsplit("/", 1)[-1]
    assert compiled["logical_session_id"] == logical_id, compiled
    assert binding["logical_session_id"] == logical_id, binding

    status, suffix = http_request("GET", session_base + "/events?after_seq=" + str(last_seq), token)
    assert status == 200, (status, suffix)
    assert [event["kind"] for event in suffix] == ["handoff_compiled", "harness_bound"], suffix
    assert [event["seq"] for event in suffix] == [last_seq + 1, last_seq + 2], suffix
    assert suffix == [compiled, binding], (suffix, compiled, binding)

    status, target_turn = http_request("POST", session_base + "/prompts", token, {"text": "after switch"})
    assert status == 202, (status, target_turn)
    page = await_finish(session_base, token, target_turn["turn_id"], "post-switch prompt completion")

    records = read_log(handoff_log)
    target_news = [row for row in records if row.get("role") == "append" and row.get("kind") == "new"]
    assert len(target_news) == 1, records
    params = target_news[0]["params"]
    system = params.get("systemPrompt")
    assert system and system.get("mode") == "append", target_news[0]
    artifact = "".join(part.get("text", "") for part in system.get("content", []) if isinstance(part, dict))
    assert "final prompt" in artifact and "post-resume prompt" in artifact, artifact
    assert "additionalDirectories" not in params or not params["additionalDirectories"], params
    assert params.get("cwd") == str(workspace.resolve()), params
    target_prompts = [row for row in records if row.get("role") == "append" and row.get("kind") == "prompt"]
    assert [row["text"] for row in target_prompts] == ["after switch"], target_prompts
    assert all(not row["handoff"] for row in target_prompts), target_prompts
    assert all(row["sessionId"] == "append-session" for row in target_prompts), target_prompts

    source_entries = read_log(source_log)
    source_prompts = [entry for entry in source_entries if entry["kind"] == "prompt"]
    assert len(source_prompts) == baseline_source_prompts, source_entries

    status, _ = http_request("DELETE", session_base, token)
    assert status == 204, status
