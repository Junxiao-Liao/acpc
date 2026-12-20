import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve()
SCRIPT = ROOT
sys.path.insert(0, str(ROOT.parent))
REPO = ROOT.parents[1]

from local_db import seed_harness


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def executable():
    return REPO / "target" / "debug" / "acpc"


def mock():
    behavior = os.environ.get("ACPC_DIAG_BEHAVIOR", "clean")
    if behavior == "crash":
        sys.stderr.write("diagnostic startup failure detail\n")
        sys.stderr.write("authorization bearer diagtoksecret987654321\n")
        sys.stderr.flush()
        os._exit(1)
    if behavior == "close_output_crash":
        sys.stderr.write("diagnostic startup failure detail\n")
        sys.stderr.write("authorization bearer diagtoksecret987654321\n")
        sys.stderr.flush()
        os.close(1)
        time.sleep(5)
        os._exit(1)
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            result = {
                "protocolVersion": 1,
                "agentInfo": {"name": "diag", "version": "0"},
                "agentCapabilities": {"sessionCapabilities": {}, "mcpCapabilities": {"stdio": False, "http": False}},
            }
            write({"jsonrpc": "2.0", "id": request_id, "result": result})
        elif method == "session/new":
            if behavior == "rpc_error":
                sys.stderr.write("diag session setup failure bearer diagtoksecret987654321\n")
                sys.stderr.flush()
                write({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {
                        "code": -32602,
                        "message": "Invalid params",
                        "data": {"detail": "diag failure detail", "authorization": "bearer diagtoksecret987654321"},
                    },
                })
            else:
                write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "diag-session"}})
        elif method == "session/prompt":
            session = params.get("sessionId")
            write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "clean answer"}}}})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def seed_mock(data, behavior, harness_id="diag"):
    seed_harness(
        executable(),
        data,
        harness_id,
        sys.executable,
        args=[str(SCRIPT), "--mock"],
        env={"ACPC_DIAG_BEHAVIOR": behavior},
        default=True,
    )


def run_prompt(data, workspace, extra=None, timeout=30, env_extra=None):
    command = [
        str(executable()),
        "--harness", "diag",
        "--cwd", str(workspace),
        "--data-dir", str(data),
        "--prompt", "diag task",
    ] + (extra or [])
    env = dict(os.environ)
    env.update(env_extra or {})
    return subprocess.run(command, capture_output=True, text=True, timeout=timeout, env=env)


def log_files(data):
    logs = data / "logs"
    if not logs.exists():
        return {}
    return {path.name: path for path in logs.iterdir()}


def read_jsonl(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def clean_case(root):
    workspace = root / "workspace-clean"
    workspace.mkdir()
    data = root / "data-clean"
    seed_mock(data, "clean")
    completed = run_prompt(data, workspace)
    if completed.returncode != 0 or "clean answer" not in completed.stdout:
        raise AssertionError(f"clean run failed: rc={completed.returncode} stderr={completed.stderr}")
    files = log_files(data)
    if files:
        raise AssertionError(f"clean run produced diagnostic log files: {sorted(files)}")
    print("D1 clean run produces zero log files: ok")


def crash_case(root, behavior="crash", suffix="crash", success="D2 crash stderr captured into failure report and errors.jsonl: ok"):
    workspace = root / f"workspace-{suffix}"
    workspace.mkdir()
    data = root / f"data-{suffix}"
    seed_mock(data, behavior)
    completed = run_prompt(data, workspace)
    if completed.returncode == 0:
        raise AssertionError(f"crashing harness unexpectedly succeeded: {completed.stdout}")
    surface = completed.stderr + completed.stdout
    if "diagnostic startup failure detail" not in surface:
        raise AssertionError(f"stderr tail missing from failure surface: {surface!r}")
    if "diagtoksecret987654321" in surface:
        raise AssertionError(f"bearer token leaked into failure surface: {surface!r}")
    files = log_files(data)
    errors = files.get("errors.jsonl")
    if not errors:
        raise AssertionError(f"errors.jsonl missing after harness crash: {sorted(files)}")
    entries = read_jsonl(errors)
    rendered = errors.read_text(encoding="utf-8")
    if "diagnostic startup failure detail" not in rendered:
        raise AssertionError(f"stderr tail missing from errors.jsonl: {rendered!r}")
    if "diagtoksecret987654321" in rendered:
        raise AssertionError(f"bearer token leaked into errors.jsonl: {rendered!r}")
    if not any(entry.get("level") == "error" and entry.get("component") for entry in entries):
        raise AssertionError(f"structured error entries missing: {entries}")
    print(success)


def output_close_crash_case(root):
    crash_case(
        root,
        behavior="close_output_crash",
        suffix="output-close-crash",
        success="D2 output-close harness crash captured into errors.jsonl: ok",
    )


def rpc_error_case(root):
    workspace = root / "workspace-rpc"
    workspace.mkdir()
    data = root / "data-rpc"
    seed_mock(data, "rpc_error")
    completed = run_prompt(data, workspace)
    if completed.returncode == 0:
        raise AssertionError(f"rpc error harness unexpectedly succeeded: {completed.stdout}")
    surface = completed.stderr + completed.stdout
    if "diag failure detail" not in surface:
        raise AssertionError(f"error.data missing from failure surface: {surface!r}")
    if "diag session setup failure" not in surface:
        raise AssertionError(f"stderr tail missing from rpc failure surface: {surface!r}")
    files = log_files(data)
    errors = files.get("errors.jsonl")
    if not errors:
        raise AssertionError(f"errors.jsonl missing after rpc failure: {sorted(files)}")
    rendered = errors.read_text(encoding="utf-8")
    entries = read_jsonl(errors)
    rpc_entries = [entry for entry in entries if entry.get("event") == "rpc_error"]
    if not rpc_entries:
        raise AssertionError(f"rpc_error entries missing: {entries}")
    detail = json.dumps(rpc_entries[0].get("details"))
    if "-32602" not in detail and "data" not in detail:
        raise AssertionError(f"rpc error details incomplete: {rpc_entries}")
    if "diag failure detail" not in detail:
        raise AssertionError(f"error.data missing from rpc_error log entry: {rpc_entries}")
    if "diagtoksecret987654321" in rendered:
        raise AssertionError(f"bearer token leaked into errors.jsonl: {rendered!r}")
    print("D2 rpc error.data and redacted stderr tail logged: ok")


def trace_case(root):
    workspace = root / "workspace-trace"
    workspace.mkdir()
    data = root / "data-trace"
    seed_mock(data, "clean")
    log_file = root / "verbose.jsonl"
    completed = run_prompt(data, workspace, extra=["--trace-acp", "--log-file", str(log_file)])
    if completed.returncode != 0 or "clean answer" not in completed.stdout:
        raise AssertionError(f"trace run failed: rc={completed.returncode} stderr={completed.stderr}")
    files = log_files(data)
    wire = [name for name in files if name.startswith("acp-wire-")]
    if not wire:
        raise AssertionError(f"wire trace file missing: {sorted(files)}")
    wire_text = files[wire[0]].read_text(encoding="utf-8")
    frames = read_jsonl(files[wire[0]])
    methods = [json.dumps(frame.get("frame")) for frame in frames]
    if not any("session/new" in frame for frame in methods):
        raise AssertionError(f"session/new frame missing from wire trace: {wire_text[:2000]}")
    if not any("session/prompt" in frame for frame in methods):
        raise AssertionError(f"session/prompt frame missing from wire trace: {wire_text[:2000]}")
    if not any(frame.get("direction") == "out" for frame in frames) or not any(frame.get("direction") == "in" for frame in frames):
        raise AssertionError(f"wire directions incomplete: {wire_text[:2000]}")
    print("D3 --trace-acp writes ACP wire frames: ok")


def delegation_trace_case(root):
    import orchestration

    workspace = root / "workspace-mcp"
    workspace.mkdir()
    fixture_log = root / "fixture.jsonl"
    sync = root / "sync-mcp"
    sync.mkdir()
    data = root / "data-mcp"
    orchestration.seed_harnesses(data, fixture_log, sync, "standard", {"lead": 2, "worker": 1}, "mcp_http")
    verbose = root / "verbose.jsonl"
    command = [
        str(executable()),
        "--harness", "lead",
        "--cwd", str(workspace),
        "--data-dir", str(data),
        "--prompt", "root task",
        "--worker", "worker",
        "--allow-automated-workers",
        "--log-file", str(verbose),
        "--trace-acp",
    ]
    completed = subprocess.run(command, capture_output=True, text=True, timeout=60)
    if completed.returncode != 0:
        raise AssertionError(f"MCP delegation run failed: rc={completed.returncode} stderr={completed.stderr[-2000:]}")
    if completed.stdout != "final plain answer":
        raise AssertionError(f"MCP delegation stdout mismatch: {completed.stdout!r}")
    if not verbose.exists():
        raise AssertionError("verbose log file was not created")
    verbose_entries = read_jsonl(verbose)
    events = {(entry.get("component"), entry.get("event")) for entry in verbose_entries}
    expected = {
        ("mcp_bridge", "server_started"),
        ("mcp_bridge", "initialize"),
        ("mcp_bridge", "tool_call"),
        ("orchestration", "subagent_invoke"),
        ("orchestration", "worker_spawned"),
        ("orchestration", "worker_finished"),
    }
    missing = expected - events
    if missing:
        raise AssertionError(f"lifecycle events missing from verbose log: {sorted(missing)}")
    files = log_files(data)
    wire = [name for name in files if name.startswith("acp-wire-")]
    if not wire:
        raise AssertionError(f"wire trace files missing: {sorted(files)}")
    combined = verbose.read_text(encoding="utf-8")
    session_new_frames = []
    for name in wire:
        text = files[name].read_text(encoding="utf-8")
        combined += text
        for frame in read_jsonl(files[name]):
            params = ((frame.get("frame") or {}).get("params") or {})
            servers = params.get("mcpServers")
            if (frame.get("frame") or {}).get("method") == "session/new" and isinstance(servers, list) and servers:
                session_new_frames.append(frame)
    if not session_new_frames:
        raise AssertionError("no session/new frame with a non-empty mcpServers found in wire traces")
    leaked = re.findall(r"[Bb]earer\s+([0-9A-Za-z._=+/\-]{8,})", combined)
    if leaked:
        raise AssertionError(f"bearer tokens leaked into logs: {leaked[:3]}")
    redacted_frame = json.dumps(session_new_frames[0])
    if "[redacted]" not in redacted_frame:
        raise AssertionError(f"session/new wire frame lacks redaction markers: {redacted_frame[:1500]}")
    print("D3 HTTP MCP delegation wire trace with redaction: ok")


def rotation_case(root):
    workspace = root / "workspace-rotate"
    workspace.mkdir()
    data = root / "data-rotate"
    seed_mock(data, "crash")
    env = {"ACPC_LOG_MAX_BYTES": "1024"}
    for _ in range(3):
        run_prompt(data, workspace, env_extra=env)
    files = log_files(data)
    errors = files.get("errors.jsonl")
    if not errors:
        raise AssertionError("errors.jsonl missing after repeated crashes")
    rotated = [name for name in files if name.startswith("errors.") and name.endswith(".jsonl")]
    if not rotated:
        raise AssertionError(f"rotation did not produce backups: {sorted(files)}")
    if errors.stat().st_size > 1024 * 2:
        raise AssertionError(f"active error log exceeds the configured cap: {errors.stat().st_size}")
    mode = stat.S_IMODE(errors.stat().st_mode)
    if mode != 0o600:
        raise AssertionError(f"errors.jsonl permissions are {oct(mode)}, expected 0o600")
    dir_mode = stat.S_IMODE((data / "logs").stat().st_mode)
    if dir_mode != 0o700:
        raise AssertionError(f"logs directory permissions are {oct(dir_mode)}, expected 0o700")
    print("D4 rotation and permissions: ok")


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--mock":
        mock()
        return
    build = subprocess.run(
        ["cargo", "build", "-p", "acpc"],
        cwd=REPO,
        capture_output=True,
        text=True,
        timeout=600,
    )
    if build.returncode != 0:
        raise AssertionError(f"acpc build failed: {build.stderr[-2000:]}")
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        clean_case(root)
        crash_case(root)
        output_close_crash_case(root)
        rpc_error_case(root)
        trace_case(root)
        delegation_trace_case(root)
        rotation_case(root)
    print("diagnostics checks passed")


if __name__ == "__main__":
    main()
