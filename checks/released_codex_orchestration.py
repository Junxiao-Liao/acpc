ROOT_TASK = "released root task"
MIDDLE_TASK = "released delegated task"
LEAF_TASK = "released nested task"
LEAF_REPORT = "released leaf report"
MIDDLE_REPORT = "released middle report"
WORKER_ROLE = "You are a bounded worker"
MIDDLE_ROLE = "You implement a bounded part"


def mcp_spawn(worker, task):
    return {"mcp_spawn": {"worker": worker, "task": task}}


def ipc_spawn():
    return {"ipc_spawn": True}


def turns(tier, middle_ipc=False):
    steps = [(('You lead this task', ROOT_TASK), mcp_spawn("coordinator", MIDDLE_TASK))]
    if tier == 3:
        middle_reply = ipc_spawn() if middle_ipc else mcp_spawn("leaf", LEAF_TASK)
        steps.extend([
            ((MIDDLE_ROLE, MIDDLE_TASK), middle_reply),
            ((WORKER_ROLE, LEAF_TASK), LEAF_REPORT),
            ((LEAF_REPORT,), MIDDLE_REPORT),
        ])
    else:
        steps.append(((WORKER_ROLE, MIDDLE_TASK), LEAF_REPORT))
    report = MIDDLE_REPORT if tier == 3 else LEAF_REPORT
    steps.append(((report,), f"released tier {tier} final"))
    return steps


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
