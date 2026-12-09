import json

ROOT_TASK = "released root task"
MIDDLE_TASK = "released delegated task"
LEAF_TASK = "released nested task"
LEAF_REPORT = "released leaf report"
MIDDLE_REPORT = "released middle report"
REPORTS = "ACPC WORKER REPORTS:"


def dispatch(worker, task):
    action = {"action": "spawn", "worker": worker, "task": task}
    return "ACPC_DISPATCH " + json.dumps({"actions": [action]}, separators=(",", ":"))


def turns(tier):
    steps = [(('You lead this task', ROOT_TASK), dispatch("coordinator", MIDDLE_TASK))]
    if tier == 3:
        steps.extend([
            (("You implement a bounded part", MIDDLE_TASK), dispatch("leaf", LEAF_TASK)),
            (("Complete only the bounded task", LEAF_TASK), LEAF_REPORT),
            ((REPORTS, '"worker":"leaf"', '"status":"completed"', LEAF_REPORT), MIDDLE_REPORT),
        ])
    else:
        steps.append((("Complete only the bounded task", MIDDLE_TASK), LEAF_REPORT))
    report = MIDDLE_REPORT if tier == 3 else LEAF_REPORT
    steps.append(((REPORTS, '"worker":"coordinator"', '"status":"completed"', report),
                  f"released tier {tier} final"))
    return steps


def verify(tier, stdout, events):
    assert stdout == f"released tier {tier} final", stdout
    bindings = [event for event in events if event["kind"] == "harness_bound"]
    assert len(bindings) == 1 and bindings[0]["harness_id"] == "lead", bindings
    root = bindings[0]["native_session_id"]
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
