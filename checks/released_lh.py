import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from stdio import executable_path, session_id_from_stderr


def lines(stdout):
    return [json.loads(line) for line in stdout.splitlines()]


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
        registry = root / "registry.json"
        registry.write_text(json.dumps({"harnesses": {"lh": {
            "transport": "stdio", "command": str(lh), "args": ["acp"], "env": {"HOME": str(home)},
        }}}), encoding="utf-8")

        def acpc(*arguments):
            completed = subprocess.run([str(executable_path()), "--data-dir", str(data), *arguments],
                                       cwd=workspace, env=env, capture_output=True, text=True, timeout=45)
            assert completed.returncode == 0, (arguments, completed.returncode, completed.stdout, completed.stderr)
            return completed

        launch = ["--registry", str(registry), "--harness", "lh", "--cwd", str(workspace)]
        opened = acpc(*launch, "--prompt", "/session")
        logical_id = session_id_from_stderr(opened.stderr)
        assert logical_id is not None, opened.stderr
        first = lines(acpc("--replay", logical_id).stdout)
        bindings = [event for event in first if event["kind"] == "harness_bound"]
        assert len(bindings) == 1 and bindings[0]["harness_id"] == "lh", bindings
        native_id = bindings[0]["native_session_id"]
        assert opened.stdout.startswith(f"session {native_id} ("), opened.stdout
        assert sum(event["kind"] == "prompt_finished" for event in first) == 1, first
        listing = lines(acpc(*launch, "--list-native").stdout)
        assert any(row["sessionId"] == native_id and row["cwd"] == str(workspace) for row in listing), listing

        resumed = acpc("--registry", str(registry), "--resume", logical_id, "--prompt", "/session")
        assert resumed.stdout == opened.stdout, (opened.stdout, resumed.stdout)
        replayed = lines(acpc("--replay", logical_id).stdout)
        assert replayed[:len(first)] == first, replayed
        assert sum(event["kind"] == "harness_bound" for event in replayed) == 1, replayed
        assert sum(event["kind"] == "prompt_finished" for event in replayed) == 2, replayed
        replies = [event["update"] for event in replayed if event["kind"] == "agent_update"
                   and event["update"].get("sessionUpdate") == "agent_message"]
        assert len(replies) == 2 and all(reply["content"][0]["text"] == opened.stdout for reply in replies), replies


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
