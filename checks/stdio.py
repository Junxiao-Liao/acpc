import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
CREDENTIAL_NAME = "ACPC_TEST_CREDENTIAL"
CREDENTIAL_VALUE = "fake-test-credential"


def write_message(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def fail_fixture(log_path, message):
    try:
        with open(log_path, "a", encoding="utf-8") as log:
            log.write(message + "\n")
    except OSError:
        pass
    raise SystemExit(2)


def require_fixture(condition, log_path, message):
    if not condition:
        fail_fixture(log_path, message)


def read_message():
    line = sys.stdin.readline()
    if not line:
        return None
    return json.loads(line)


def notify_session_update(session_id, update):
    write_message(
        {
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": session_id, "update": update},
        }
    )


def resume_marker_seen():
    path = os.environ.get("ACPC_MOCK_RESUME_MARKER", "")
    return bool(path and Path(path).exists())


def mock_harness():
    version = int(os.environ.get("ACPC_MOCK_VERSION", "0"))
    behavior = os.environ.get("ACPC_MOCK_BEHAVIOR", "normal")
    log_path = os.environ.get("ACPC_MOCK_LOG", "")
    pid_path = os.environ.get("ACPC_MOCK_PID", "")
    require_fixture(version in (1, 2), log_path, "missing mock version")
    require_fixture(
        os.environ.get(CREDENTIAL_NAME) == CREDENTIAL_VALUE,
        log_path,
        "registry credential was not visible inside the child",
    )
    if pid_path:
        try:
            Path(pid_path).write_text(str(os.getpid()), encoding="utf-8")
        except OSError:
            pass

    initialize_count = 0
    prompt_seen = False
    list_pages = 0
    import_seen = False
    active_session_id = None
    while True:
        message = read_message()
        if message is None:
            break
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}

        if method == "initialize":
            initialize_count += 1
            require_fixture(initialize_count == 1, log_path, "initialize was sent more than once")
            require_fixture(params.get("protocolVersion") == 2, log_path, "hybrid initialize version missing")
            info = params.get("info")
            require_fixture(isinstance(info, dict), log_path, "v2 info shape missing")
            require_fixture(info.get("name") == "acpc", log_path, "implementation info mismatch")
            require_fixture(isinstance(info.get("version"), str), log_path, "implementation version missing")
            require_fixture(isinstance(params.get("capabilities"), dict), log_path, "v2 capabilities missing")
            require_fixture(params.get("clientInfo") == info, log_path, "legacy client info mismatch")
            require_fixture(
                isinstance(params.get("clientCapabilities"), dict),
                log_path,
                "legacy client capabilities missing",
            )
            if version == 2:
                result = {
                    "protocolVersion": 2,
                    "info": {"name": "mock", "version": "0"},
                    "capabilities": {"session": {}},
                }
            else:
                session_capabilities = {}
                agent_capabilities = {"sessionCapabilities": session_capabilities, "mcpCapabilities": {"stdio": False, "http": False}}
                if behavior == "native_import":
                    session_capabilities["list"] = {}
                if behavior == "native_import" or behavior.startswith("logical_resume"):
                    agent_capabilities["loadSession"] = True
                result = {
                    "protocolVersion": 1,
                    "agentInfo": {"name": "mock", "version": "0"},
                    "agentCapabilities": agent_capabilities,
                }
            write_message({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            require_fixture(
                behavior != "native_import" and not (behavior.startswith("logical_resume") and resume_marker_seen()),
                log_path,
                "session/new was called during native attach",
            )
            require_fixture(initialize_count == 1, log_path, "session/new arrived before initialize")
            cwd = params.get("cwd")
            require_fixture(
                isinstance(cwd, str) and os.path.isabs(cwd),
                log_path,
                "session/new cwd was not absolute",
            )
            servers = params.get("mcpServers")
            require_fixture(
                (version == 1 and servers == []) or (version == 2 and servers is None),
                log_path,
                f"plain session MCP server boundary mismatch: {servers!r}",
            )
            session_id = "mock-session"
            active_session_id = session_id
            write_message({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session_id}})
            if version == 2:
                notify_session_update(
                    session_id,
                    {"sessionUpdate": "state_update", "state": "idle"},
                )
        elif method == "session/list":
            require_fixture(behavior == "native_import", log_path, "session/list reached an unsupported fixture")
            cwd = params.get("cwd")
            require_fixture(
                isinstance(cwd, str) and os.path.isabs(cwd),
                log_path,
                "session/list cwd was not absolute",
            )
            if list_pages == 0:
                require_fixture("cursor" not in params, log_path, "first session/list page included a cursor")
                result = {"sessions": [], "nextCursor": "second"}
            elif list_pages == 1:
                require_fixture(params.get("cursor") == "second", log_path, "second session/list cursor missing")
                result = {
                    "sessions": [
                        {
                            "sessionId": "native-import",
                            "cwd": cwd,
                            "title": "Saved",
                        }
                    ]
                }
            else:
                fail_fixture(log_path, "session/list pagination did not terminate")
            list_pages += 1
            write_message({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method in ("session/load", "session/resume"):
            logical_resume = behavior.startswith("logical_resume")
            require_fixture(
                behavior == "native_import" or logical_resume,
                log_path,
                "native attach reached a normal fixture",
            )
            require_fixture(not import_seen, log_path, "native attach was sent more than once")
            import_seen = True
            if logical_resume:
                require_fixture(resume_marker_seen(), log_path, "logical resume marker was missing")
            expected_session = "mock-session" if logical_resume else "native-import"
            require_fixture(params.get("sessionId") == expected_session, log_path, "wrong native attach session id")
            cwd = params.get("cwd")
            require_fixture(
                isinstance(cwd, str) and os.path.isabs(cwd),
                log_path,
                "native attach cwd was not absolute",
            )
            servers = params.get("mcpServers")
            require_fixture(
                (version == 1 and servers == []) or (version == 2 and servers is None),
                log_path,
                f"plain native attach MCP server boundary mismatch: {servers!r}",
            )
            if version == 1:
                require_fixture(method == "session/load", log_path, "v1 did not use session/load")
                require_fixture("replayFrom" not in params, log_path, "v1 attach included replayFrom")
            else:
                require_fixture(method == "session/resume", log_path, "v2 did not use session/resume")
                if logical_resume:
                    require_fixture("replayFrom" not in params, log_path, "v2 resume included replayFrom")
                else:
                    require_fixture(
                        params.get("replayFrom") == {"type": "start"},
                        log_path,
                        "v2 replayFrom mismatch",
                    )
            active_session_id = expected_session
            if behavior == "native_import" or version == 1:
                notify_session_update(
                    active_session_id,
                    {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "older answer"},
                    },
                )
            if version == 2 and logical_resume:
                state = "running" if behavior == "logical_resume_busy" else "idle"
                notify_session_update(
                    active_session_id,
                    {"sessionUpdate": "state_update", "state": state},
                )
                write_message({"jsonrpc": "2.0", "id": request_id, "result": {}})
            else:
                write_message({"jsonrpc": "2.0", "id": request_id, "result": {}})
                if version == 2:
                    notify_session_update(
                        active_session_id,
                        {"sessionUpdate": "state_update", "state": "idle"},
                    )
        elif method == "session/prompt":
            require_fixture(
                not (behavior == "logical_resume_busy" and resume_marker_seen()),
                log_path,
                "prompt was sent after a busy native session",
            )
            require_fixture(not prompt_seen, log_path, "prompt was sent more than once")
            prompt_seen = True
            require_fixture(active_session_id is not None, log_path, "prompt arrived before a session")
            require_fixture(params.get("sessionId") == active_session_id, log_path, "wrong session id")
            require_fixture(
                params.get("prompt") == [{"type": "text", "text": "hello"}],
                log_path,
                "prompt shape mismatch",
            )
            if behavior == "exit_during_prompt":
                return
            if version == 1:
                permission_id = "permission-request"
                write_message(
                    {
                        "jsonrpc": "2.0",
                        "id": permission_id,
                        "method": "session/request_permission",
                        "params": {"sessionId": active_session_id},
                    }
                )
                decision = read_message()
                require_fixture(isinstance(decision, dict), log_path, "permission decision missing")
                require_fixture(decision.get("id") == permission_id, log_path, "wrong permission id")
                require_fixture(
                    decision.get("result") == {"outcome": {"outcome": "cancelled"}},
                    log_path,
                    "permission did not fail closed as cancelled",
                )
                notify_session_update(
                    active_session_id,
                    {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "echo hello"},
                    },
                )
                write_message(
                    {
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "result": {"stopReason": "end_turn"},
                    }
                )
            else:
                notify_session_update(
                    active_session_id,
                    {"sessionUpdate": "state_update", "state": "running"},
                )
                write_message({"jsonrpc": "2.0", "id": request_id, "result": {}})
                if behavior == "message_snapshots":
                    notify_session_update(active_session_id, {
                        "sessionUpdate": "agent_message",
                        "messageId": "first",
                        "content": [
                            {"type": "text", "text": "stand\x1b"},
                            {"type": "resource_link", "text": "not displayed"},
                            {"type": "text", "text": "alone"},
                        ],
                    })
                    notify_session_update(active_session_id, {
                        "sessionUpdate": "agent_message_chunk",
                        "messageId": "next",
                        "content": {"type": "text", "text": " streamed"},
                    })
                    notify_session_update(active_session_id, {
                        "sessionUpdate": "agent_message",
                        "messageId": "next",
                        "content": [{"type": "text", "text": " streamed"}],
                    })
                else:
                    for text in ("echo ", "hello"):
                        notify_session_update(active_session_id, {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": text},
                        })
                notify_session_update(
                    active_session_id,
                    {
                        "sessionUpdate": "state_update",
                        "state": "idle",
                        "stopReason": "end_turn",
                    },
                )
                if behavior == "exit_after_prompt":
                    return

    if behavior == "native_import" and list_pages == 1:
        fail_fixture(log_path, "session/list pagination incomplete")


def session_id_from_stderr(stderr):
    for line in stderr.splitlines():
        if line.startswith("Session: "):
            return line.removeprefix("Session: ")
    return None


def run_replay(data_dir, session_id, after_seq=None):
    command = [
        str(executable_path()),
        "--data-dir",
        str(data_dir),
        "--replay",
        session_id,
    ]
    if after_seq is not None:
        command.extend(["--after-seq", str(after_seq)])
    return subprocess.run(command, capture_output=True, text=True, timeout=15)


def replay_events(completed):
    return [json.loads(line) for line in completed.stdout.splitlines()]


from local_db import seed_harness


def seed_mock_db(data_dir, version, behavior, log_path, pid_path, resume_marker=None):
    env = {
        CREDENTIAL_NAME: CREDENTIAL_VALUE,
        "ACPC_MOCK_VERSION": str(version),
        "ACPC_MOCK_BEHAVIOR": behavior,
        "ACPC_MOCK_LOG": str(log_path),
        "ACPC_MOCK_PID": str(pid_path),
    }
    if resume_marker is not None:
        env["ACPC_MOCK_RESUME_MARKER"] = str(resume_marker)
    seed_harness(
        executable_path(),
        data_dir,
        "mock",
        sys.executable,
        args=[str(SCRIPT), "--mock-harness"],
        env=env,
        default=True,
    )


def executable_path():
    suffix = ".exe" if os.name == "nt" else ""
    return ROOT / "target" / "debug" / ("acpc" + suffix)


def run_cli(version, behavior="normal", extra_args=None):
    with tempfile.TemporaryDirectory() as temporary:
        temporary_path = Path(temporary)
        workspace = temporary_path / "workspace"
        workspace.mkdir()
        log_path = temporary_path / "fixture.log"
        pid_path = temporary_path / "harness.pid"
        data_dir = temporary_path / "data"
        seed_mock_db(data_dir, version, behavior, log_path, pid_path)
        environment = os.environ.copy()
        environment.pop(CREDENTIAL_NAME, None)
        command = [
            str(executable_path()),
            "--harness",
            "mock",
            "--cwd",
            str(workspace),
            "--data-dir",
            str(data_dir),
        ]
        command.extend(extra_args if extra_args is not None else ["--prompt", "hello"])
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            env=environment,
            timeout=15,
        )
        fixture_log = log_path.read_text(encoding="utf-8") if log_path.exists() else ""
        session_id = session_id_from_stderr(completed.stderr)
        replay = None
        replay_after = None
        if session_id is not None:
            replay = run_replay(data_dir, session_id)
            replay_after = run_replay(data_dir, session_id, 2)
        sessions_out = subprocess.run(
            [str(executable_path()), "--data-dir", str(data_dir), "sessions"],
            capture_output=True,
            text=True,
            timeout=15,
        ).stdout
        has_sessions = "No local sessions yet." not in sessions_out
        return (
            completed,
            fixture_log,
            replay,
            replay_after,
            has_sessions,
            harness_is_closed(pid_path),
        )


def process_exists(pid):
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes

        synchronize = 0x00100000
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
        kernel32.WaitForSingleObject.restype = wintypes.DWORD
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        handle = kernel32.OpenProcess(synchronize, False, pid)
        if not handle:
            error = ctypes.get_last_error()
            if error == 87:  # ERROR_INVALID_PARAMETER: PID is gone.
                return False
            if error == 5:  # ERROR_ACCESS_DENIED.
                return True
            raise ctypes.WinError(error)
        try:
            state = kernel32.WaitForSingleObject(handle, 0)
            if state == 0:  # WAIT_OBJECT_0: the process has exited.
                return False
            if state == 258:  # WAIT_TIMEOUT: the process is still running.
                return True
            raise ctypes.WinError(ctypes.get_last_error())
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def harness_is_closed(pid_path):
    try:
        pid = int(pid_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return False
    return not process_exists(pid)


def validate_replay(replay, replay_after, session_id):
    if replay.returncode != 0:
        raise AssertionError(f"replay failed: rc={replay.returncode}\nstderr={replay.stderr}")
    if replay_after.returncode != 0:
        raise AssertionError(
            f"cursor replay failed: rc={replay_after.returncode}\nstderr={replay_after.stderr}"
        )
    events = replay_events(replay)
    after_events = replay_events(replay_after)
    if after_events != events[2:]:
        raise AssertionError("after-seq replay did not equal events[2:]")
    if [event.get("seq") for event in events] != list(range(1, len(events) + 1)):
        raise AssertionError(f"replay sequence mismatch: {events}")
    if not events or any(event.get("logical_session_id") != session_id for event in events):
        raise AssertionError("replay logical session id mismatch")
    if events[0].get("kind") != "session_created":
        raise AssertionError("first replay event was not session_created")
    if events[1].get("kind") != "harness_bound":
        raise AssertionError("second replay event was not harness_bound")
    if events[1].get("harness_id") != "mock" or events[1].get("native_session_id") != "mock-session":
        raise AssertionError(f"harness binding mismatch: {events[1]}")
    if events[2].get("kind") != "prompt_submitted" or events[2].get("text") != "hello":
        raise AssertionError(f"prompt submission mismatch: {events[2]}")
    if events[-1].get("kind") != "prompt_finished":
        raise AssertionError(f"last replay event was not prompt_finished: {events[-1]}")
    updates = [event for event in events if event.get("kind") == "agent_update"]
    if not updates:
        raise AssertionError("replay contains no agent updates")
    text = "".join(
        (event.get("update", {}).get("content") or {}).get("text", "") for event in updates
    )
    if "echo hello" not in text:
        raise AssertionError(f"replay agent output mismatch: {text!r}")
    return events


def validate_native_import_replay(replay, session_id):
    if replay.returncode != 0:
        raise AssertionError(f"native import replay failed: rc={replay.returncode}\nstderr={replay.stderr}")
    events = replay_events(replay)
    if [event.get("seq") for event in events] != list(range(1, len(events) + 1)):
        raise AssertionError(f"native import sequence mismatch: {events}")
    if not events or any(event.get("logical_session_id") != session_id for event in events):
        raise AssertionError("native import logical session id mismatch")
    if len(events) < 4:
        raise AssertionError(f"native import replay is too short: {events}")
    if events[1].get("kind") != "harness_bound" or events[1].get("native_session_id") != "native-import":
        raise AssertionError(f"native import binding mismatch: {events[1]}")
    if events[2].get("kind") != "agent_update":
        raise AssertionError(f"imported history was not recorded before prompting: {events[2]}")
    if (events[2].get("update", {}).get("content") or {}).get("text") != "older answer":
        raise AssertionError(f"imported history mismatch: {events[2]}")
    if events[3].get("kind") != "prompt_submitted" or events[3].get("text") != "hello":
        raise AssertionError(f"native import prompt order mismatch: {events[3]}")
    if events[-1].get("kind") != "prompt_finished":
        raise AssertionError(f"native import did not finish cleanly: {events[-1]}")
    return events


def validate_native_list(completed, fixture_log, data_dir_existed, harness_closed):
    if completed.returncode != 0:
        raise AssertionError(f"native list failed: rc={completed.returncode}\nstderr={completed.stderr}")
    rows = replay_events(completed)
    if len(rows) != 1:
        raise AssertionError(f"native list row count mismatch: {rows}")
    row = rows[0]
    if row.get("sessionId") != "native-import" or row.get("title") != "Saved":
        raise AssertionError(f"native list row mismatch: {row}")
    if not isinstance(row.get("cwd"), str) or not os.path.isabs(row["cwd"]):
        raise AssertionError(f"native list cwd mismatch: {row}")
    if row.get("updatedAt") is not None:
        raise AssertionError(f"native list updatedAt mismatch: {row}")
    if fixture_log:
        raise AssertionError(f"native list fixture diagnostic was not empty: {fixture_log}")
    if data_dir_existed:
        raise AssertionError("native list created a local session")
    if not harness_closed:
        raise AssertionError("native list harness did not close after disconnect")


def run_logical_command(command, environment):
    return subprocess.run(command, capture_output=True, text=True, env=environment, timeout=15)


def prepare_logical_resume(version, busy=False):
    temporary = tempfile.TemporaryDirectory()
    root = Path(temporary.name)
    workspace = root / "workspace"
    workspace.mkdir()
    log_path = root / "fixture.log"
    pid_path = root / "harness.pid"
    data_dir = root / "data"
    marker = root / "ready-to-resume"
    behavior = "logical_resume_busy" if busy else "logical_resume"
    seed_mock_db(data_dir, version, behavior, log_path, pid_path, marker)
    environment = os.environ.copy()
    environment.pop(CREDENTIAL_NAME, None)
    seed_command = [
        str(executable_path()),
        "--harness",
        "mock",
        "--cwd",
        str(workspace),
        "--data-dir",
        str(data_dir),
        "--prompt",
        "hello",
    ]
    seed = run_logical_command(seed_command, environment)
    if seed.returncode != 0:
        temporary.cleanup()
        raise AssertionError(f"logical resume seed failed: rc={seed.returncode}\nstderr={seed.stderr}")
    session_id = session_id_from_stderr(seed.stderr)
    if session_id is None:
        temporary.cleanup()
        raise AssertionError(f"logical resume seed did not print a session id: {seed.stderr!r}")
    initial_replay = run_replay(data_dir, session_id)
    if initial_replay.returncode != 0:
        temporary.cleanup()
        raise AssertionError(f"logical resume initial replay failed: {initial_replay.stderr}")
    initial_events = replay_events(initial_replay)
    marker.touch()
    return temporary, root, log_path, data_dir, environment, session_id, initial_events


def logical_resume_case(version, busy=False):
    temporary, _, log_path, data_dir, environment, session_id, initial_events = prepare_logical_resume(version, busy)
    with temporary:
        command = [
            str(executable_path()),
            "--resume",
            session_id,
            "--data-dir",
            str(data_dir),
            "--prompt",
            "hello",
        ]
        completed = run_logical_command(command, environment)
        fixture_log = log_path.read_text(encoding="utf-8") if log_path.exists() else ""
        replay = run_replay(data_dir, session_id)
        if replay.returncode != 0:
            raise AssertionError(f"logical resume replay failed: {replay.stderr}")
        events = replay_events(replay)
        if busy:
            if completed.returncode == 0:
                raise AssertionError("busy logical resume unexpectedly succeeded")
            if "native session is not idle" not in completed.stderr:
                raise AssertionError(f"busy logical resume diagnostic mismatch: {completed.stderr!r}")
            if fixture_log:
                raise AssertionError(f"busy logical resume fixture diagnostic was not empty: {fixture_log}")
            if events != initial_events:
                raise AssertionError("busy logical resume changed canonical history")
            return
        if completed.returncode != 0:
            raise AssertionError(
                f"logical resume failed for v{version}: rc={completed.returncode}\n"
                f"stderr={completed.stderr}\nfixture={fixture_log}"
            )
        if fixture_log:
            raise AssertionError(f"logical resume fixture diagnostic was not empty: {fixture_log}")
        if completed.stdout != "echo hello" or "older answer" in completed.stdout:
            raise AssertionError(f"logical resume stdout mismatch: {completed.stdout!r}")
        if session_id_from_stderr(completed.stderr) != session_id:
            raise AssertionError(f"logical resume printed a different session id: {completed.stderr!r}")
        cutover = len(initial_events)
        if events[:cutover] != initial_events:
            raise AssertionError("logical resume rewrote canonical history before the cutover")
        suffix = events[cutover:]
        if not suffix or suffix[0].get("kind") != "prompt_submitted":
            raise AssertionError(f"logical resume suffix did not start with the new prompt: {suffix}")
        cursor = run_replay(data_dir, session_id, cutover)
        if cursor.returncode != 0 or replay_events(cursor) != suffix:
            raise AssertionError("logical resume cursor replay did not equal the resume suffix")
        if sum(event.get("kind") == "session_created" for event in events) != 1:
            raise AssertionError("logical resume duplicated session_created")
        bindings = [event for event in events if event.get("kind") == "harness_bound"]
        if len(bindings) != 1:
            raise AssertionError(f"logical resume duplicated harness bindings: {bindings}")
        if not isinstance(bindings[0].get("cwd"), str) or not os.path.isabs(bindings[0]["cwd"]):
            raise AssertionError(f"harness binding did not persist its workspace: {bindings[0]}")
        historical = "".join(
            (event.get("update", {}).get("content") or {}).get("text", "")
            for event in events
            if event.get("kind") == "agent_update"
        )
        if "older answer" in historical:
            raise AssertionError("historical native attach output was persisted")
        if "echo hello" not in historical:
            raise AssertionError("resumed prompt output was not persisted")


def logical_resume_workspace_case():
    temporary, root, _, data_dir, environment, session_id, initial_events = prepare_logical_resume(1)
    with temporary:
        other = root / "other"
        other.mkdir()
        command = [
            str(executable_path()),
            "--resume",
            session_id,
            "--cwd",
            str(other),
            "--data-dir",
            str(data_dir),
            "--prompt",
            "hello",
        ]
        completed = run_logical_command(command, environment)
        if completed.returncode == 0:
            raise AssertionError("workspace-mismatched logical resume unexpectedly succeeded")
        if "registered harness workspace does not match stored binding" not in completed.stderr:
            raise AssertionError(f"workspace mismatch diagnostic mismatch: {completed.stderr!r}")
        replay = run_replay(data_dir, session_id)
        if replay.returncode != 0 or replay_events(replay) != initial_events:
            raise AssertionError("workspace-mismatched logical resume changed canonical history")


def main():
    if "--mock-harness" in sys.argv:
        mock_harness()
        return

    require_fixture(CREDENTIAL_NAME not in os.environ, "", "test runner already contains credential key")
    for version, behavior in [(1, "normal"), (2, "normal"), (2, "exit_after_prompt")]:
        completed, fixture_log, replay, replay_after, data_dir_existed, harness_closed = run_cli(version, behavior)
        if completed.returncode != 0:
            raise AssertionError(
                f"acpc failed for protocol v{version}/{behavior}: rc={completed.returncode}\n"
                f"stderr={completed.stderr}\nfixture={fixture_log}"
            )
        if completed.stdout != "echo hello":
            raise AssertionError(
                f"unexpected stdout for protocol v{version}/{behavior}: {completed.stdout!r}\nfixture={fixture_log}"
            )
        if not data_dir_existed or not harness_closed:
            raise AssertionError(f"v{version}/{behavior}: local storage={data_dir_existed}, harness closed={harness_closed}")
        session_id = session_id_from_stderr(completed.stderr)
        if session_id is None:
            raise AssertionError(f"successful run did not print a session id: {completed.stderr!r}")
        if replay is None or replay_after is None:
            raise AssertionError("successful run did not produce replay output")
        validate_replay(replay, replay_after, session_id)

    completed, fixture_log, _, _, _, harness_closed = run_cli(2, "message_snapshots")
    if completed.returncode != 0 or completed.stdout != "standalone streamed" or fixture_log or not harness_closed:
        raise AssertionError(f"v2 message snapshots: {completed.stdout!r} {completed.stderr!r} {fixture_log!r}")

    for version in (1, 2):
        completed, fixture_log, _, _, data_dir_existed, harness_closed = run_cli(
            version, "native_import", ["--list-native"]
        )
        validate_native_list(completed, fixture_log, data_dir_existed, harness_closed)

        completed, fixture_log, replay, _, data_dir_existed, harness_closed = run_cli(
            version,
            "native_import",
            ["--import-native", "native-import", "--prompt", "hello"],
        )
        if completed.returncode != 0:
            raise AssertionError(
                f"native import failed for v{version}: rc={completed.returncode}\n"
                f"stderr={completed.stderr}\nfixture={fixture_log}"
            )
        if completed.stdout != "echo hello":
            raise AssertionError(f"native import stdout mismatch for v{version}: {completed.stdout!r}")
        if fixture_log:
            raise AssertionError(f"native import fixture diagnostic was not empty: {fixture_log}")
        if not data_dir_existed or not harness_closed:
            raise AssertionError("native import did not use local storage or close its harness")
        session_id = session_id_from_stderr(completed.stderr)
        if session_id is None or replay is None:
            raise AssertionError("native import did not produce a replayable logical session")
        validate_native_import_replay(replay, session_id)

    completed, fixture_log, _, _, data_dir_existed, harness_closed = run_cli(
        1, "normal", ["--list-native"]
    )
    if completed.returncode == 0:
        raise AssertionError("unsupported native list unexpectedly succeeded")
    if "agent does not support native session listing" not in completed.stderr:
        raise AssertionError(f"unsupported native list diagnostic mismatch: {completed.stderr!r}")
    if fixture_log:
        raise AssertionError(f"unsupported native list fixture diagnostic was not empty: {fixture_log}")
    if data_dir_existed:
        raise AssertionError("unsupported native list opened the local event store")
    if not harness_closed:
        raise AssertionError("unsupported native list harness did not close after disconnect")

    for version in (1, 2):
        logical_resume_case(version)
    logical_resume_case(2, busy=True)
    logical_resume_workspace_case()

    completed, fixture_log, replay, _, _, _ = run_cli(2, "exit_during_prompt")
    if completed.returncode == 0:
        raise AssertionError("acpc unexpectedly succeeded when the child exited during an active prompt")
    if "harness connection closed" not in completed.stderr:
        raise AssertionError(f"exit-during-prompt stderr lacked connection closure: {completed.stderr!r}")
    if fixture_log:
        raise AssertionError(f"exit-during-prompt fixture diagnostic was not empty: {fixture_log}")
    if replay is not None:
        if replay.returncode != 0:
            raise AssertionError(f"exit-during-prompt replay failed: {replay.stderr}")
        events = replay_events(replay)
        if not events or events[-1].get("kind") != "prompt_failed":
            raise AssertionError(f"exit-during-prompt replay did not end in prompt_failed: {events}")

    with tempfile.TemporaryDirectory() as temporary:
        data_dir = Path(temporary) / "data"
        unknown = "00000000-0000-0000-0000-000000000000"
        unknown_completed = run_replay(data_dir, unknown)
        if unknown_completed.returncode == 0:
            raise AssertionError("unknown replay session unexpectedly succeeded")
        negative_completed = run_replay(data_dir, unknown, -1)
        if negative_completed.returncode == 0:
            raise AssertionError("negative replay cursor unexpectedly succeeded")


if __name__ == "__main__":
    main()
