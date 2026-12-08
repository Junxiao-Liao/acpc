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


def mock_harness():
    version = int(os.environ.get("ACPC_MOCK_VERSION", "0"))
    behavior = os.environ.get("ACPC_MOCK_BEHAVIOR", "normal")
    log_path = os.environ.get("ACPC_MOCK_LOG", "")
    require_fixture(version in (1, 2), log_path, "missing mock version")
    require_fixture(
        os.environ.get(CREDENTIAL_NAME) == CREDENTIAL_VALUE,
        log_path,
        "registry credential was not visible inside the child",
    )

    initialize_count = 0
    prompt_seen = False
    while True:
        message = read_message()
        if message is None:
            return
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
                result = {
                    "protocolVersion": 1,
                    "agentInfo": {"name": "mock", "version": "0"},
                    "agentCapabilities": {"sessionCapabilities": {}},
                }
            write_message({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            require_fixture(initialize_count == 1, log_path, "session/new arrived before initialize")
            cwd = params.get("cwd")
            require_fixture(
                isinstance(cwd, str) and os.path.isabs(cwd),
                log_path,
                "session/new cwd was not absolute",
            )
            require_fixture(params.get("mcpServers") == [], log_path, "mcpServers was not empty")
            session_id = "mock-session"
            write_message({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session_id}})
            if version == 2:
                notify_session_update(
                    session_id,
                    {"sessionUpdate": "state_update", "state": "idle"},
                )
        elif method == "session/prompt":
            require_fixture(not prompt_seen, log_path, "prompt was sent more than once")
            prompt_seen = True
            require_fixture(params.get("sessionId") == "mock-session", log_path, "wrong session id")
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
                        "params": {"sessionId": "mock-session"},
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
                    "mock-session",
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
                    "mock-session",
                    {"sessionUpdate": "state_update", "state": "running"},
                )
                write_message({"jsonrpc": "2.0", "id": request_id, "result": {}})
                notify_session_update(
                    "mock-session",
                    {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "echo "},
                    },
                )
                notify_session_update(
                    "mock-session",
                    {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "hello"},
                    },
                )
                notify_session_update(
                    "mock-session",
                    {
                        "sessionUpdate": "state_update",
                        "state": "idle",
                        "stopReason": "end_turn",
                    },
                )
                if behavior == "exit_after_prompt":
                    return


def registry_text(version, behavior, log_path):
    registry = {
        "harnesses": {
            "mock": {
                "transport": "stdio",
                "command": sys.executable,
                "args": [str(SCRIPT), "--mock-harness"],
                "env": {
                    CREDENTIAL_NAME: CREDENTIAL_VALUE,
                    "ACPC_MOCK_VERSION": str(version),
                    "ACPC_MOCK_BEHAVIOR": behavior,
                    "ACPC_MOCK_LOG": str(log_path),
                },
            }
        }
    }
    return json.dumps(registry)


def executable_path():
    suffix = ".exe" if os.name == "nt" else ""
    return ROOT / "target" / "debug" / ("acpc" + suffix)


def run_cli(version, behavior="normal"):
    with tempfile.TemporaryDirectory() as temporary:
        temporary_path = Path(temporary)
        workspace = temporary_path / "workspace"
        workspace.mkdir()
        registry = temporary_path / "registry.json"
        log_path = temporary_path / "fixture.log"
        registry.write_text(registry_text(version, behavior, log_path), encoding="utf-8")
        environment = os.environ.copy()
        environment.pop(CREDENTIAL_NAME, None)
        command = [
            str(executable_path()),
            "--registry",
            str(registry),
            "--harness",
            "mock",
            "--cwd",
            str(workspace),
            "--prompt",
            "hello",
        ]
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            env=environment,
            timeout=15,
        )
        fixture_log = log_path.read_text(encoding="utf-8") if log_path.exists() else ""
        return completed, fixture_log


def main():
    if "--mock-harness" in sys.argv:
        mock_harness()
        return

    require_fixture(CREDENTIAL_NAME not in os.environ, "", "test runner already contains credential key")
    for version, behavior in [(1, "normal"), (2, "normal"), (2, "exit_after_prompt")]:
        completed, fixture_log = run_cli(version, behavior)
        if completed.returncode != 0:
            raise AssertionError(
                f"acpc failed for protocol v{version}/{behavior}: rc={completed.returncode}\n"
                f"stderr={completed.stderr}\nfixture={fixture_log}"
            )
        if completed.stdout != "echo hello":
            raise AssertionError(
                f"unexpected stdout for protocol v{version}/{behavior}: {completed.stdout!r}\nfixture={fixture_log}"
            )

    completed, fixture_log = run_cli(2, "exit_during_prompt")
    if completed.returncode == 0:
        raise AssertionError("acpc unexpectedly succeeded when the child exited during an active prompt")
    if "harness connection closed" not in completed.stderr:
        raise AssertionError(f"exit-during-prompt stderr lacked connection closure: {completed.stderr!r}")
    if fixture_log:
        raise AssertionError(f"exit-during-prompt fixture diagnostic was not empty: {fixture_log}")


if __name__ == "__main__":
    main()
