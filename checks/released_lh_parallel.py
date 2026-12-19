import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from local_db import seed_harness
from orchestration import executable, harness_entry, logical_session_id, read_rows
from released_lh_setup import (
    ALPHA_MODEL,
    catalog_server,
    configure_model,
    install_catalog_providers,
)


def check(lh):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary).resolve()
        home = root / "home"
        home.mkdir()
        workspace = root / "workspace"
        workspace.mkdir()
        env = {"PATH": os.environ["PATH"], "HOME": str(home)}
        subprocess.run(["git", "init", "-q"], cwd=workspace, env=env, check=True)
        data = root / "data"
        log = root / "fixture.jsonl"
        sync = root / "sync"
        sync.mkdir()
        with catalog_server() as server:
            install_catalog_providers(lh, root, workspace, env, server.server_port)
            configure_model(lh, workspace, env, ALPHA_MODEL)

            lead = harness_entry("lead", 2, "mcp_http", "lh_parallel", log, sync)
            seed_harness(
                executable(),
                data,
                "lead",
                lead["command"],
                args=lead["args"],
                env=lead["env"],
                default=True,
            )
            seed_harness(
                executable(),
                data,
                "worker",
                str(lh),
                args=["acp"],
                env={"HOME": str(home)},
            )

            command = [
                str(executable()), "--harness", "lead", "--cwd", str(workspace),
                "--data-dir", str(data), "--prompt", "root task",
                "--worker", "worker", "--allow-automated-workers",
            ]
            completed = subprocess.run(command, capture_output=True, text=True, timeout=120, env=env)
            if completed.returncode != 0:
                raise AssertionError(f"lh parallel orchestration failed: {completed.stderr}")
            if completed.stdout != "parallel final":
                raise AssertionError(f"lh parallel stdout mismatch: {completed.stdout!r}; stderr={completed.stderr}")
            for stream_name, stream in (("stdout", completed.stdout), ("stderr", completed.stderr)):
                for code in ("-32602", "-32603"):
                    if code in stream:
                        raise AssertionError(f"rpc error {code} present in {stream_name}: {stream}")

            rows = read_rows(log)
            result = next((row for row in rows if row.get("kind") == "lh_parallel"), None)
            if not result:
                raise AssertionError(f"lh_parallel probe missing: {rows}")
            for worker in ("alpha", "beta"):
                if result[f"{worker}_error"] or result[f"{worker}_await_error"]:
                    raise AssertionError(f"{worker} worker errored: {result}")
                if not result[f"{worker}_handle"]:
                    raise AssertionError(f"{worker} worker handle missing: {result}")
                if "fixture alpha fixture-reasoner reply" not in (result[f"{worker}_result"] or ""):
                    raise AssertionError(f"{worker} worker result missing fixture reply: {result}")

            with server.lock:
                completions = list(server.completion_requests)
            if len(completions) < 2:
                raise AssertionError(f"expected parallel provider completions, got {completions!r}")
            if server.errors:
                raise AssertionError(f"catalog provider errors: {server.errors!r}")

            session_id = logical_session_id(completed.stderr)
            replay = subprocess.run(
                [str(executable()), "--data-dir", str(data), "--replay", session_id],
                capture_output=True, text=True, timeout=20, env=env,
            )
            if replay.returncode != 0:
                raise AssertionError(f"replay failed: {replay.stderr}")
            events = [json.loads(line) for line in replay.stdout.splitlines()]
            updates = [
                event.get("update", {})
                for event in events
                if event.get("kind") == "orchestration_update"
                and event.get("update", {}).get("sessionUpdate") == "subagent_update"
            ]
            for title in ("alpha", "beta"):
                finished = [
                    update for update in updates
                    if update.get("title") == title
                    and (update.get("state") or {}).get("state") == "idle"
                    and (update.get("state") or {}).get("stopReason") == "completed"
                ]
                if not finished:
                    raise AssertionError(f"{title} worker completion projection missing: {events}")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
