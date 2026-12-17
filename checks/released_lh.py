import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

from local_db import seed_harness
from released_lh_setup import (
    ALPHA_MODEL,
    BETA_MODEL,
    EXPECTED_MODELS,
    catalog_server,
    configure_model,
    install_catalog_providers,
    probe_released_lh_catalog,
)
from stdio import executable_path, session_id_from_stderr


def lines(stdout):
    return [json.loads(line) for line in stdout.splitlines()]


class PipeCapture:
    def __init__(self, pipe):
        self.data = bytearray()
        self.eof = False
        self.condition = threading.Condition()
        self.thread = threading.Thread(target=self.read, args=(pipe,), daemon=True)
        self.thread.start()

    def read(self, pipe):
        while True:
            try:
                chunk = os.read(pipe.fileno(), 4096)
            except (OSError, ValueError):
                chunk = b""
            if not chunk:
                with self.condition:
                    self.eof = True
                    self.condition.notify_all()
                return
            with self.condition:
                self.data.extend(chunk)
                self.condition.notify_all()

    def mark(self):
        with self.condition:
            return len(self.data)

    def wait(self, needle, start=0, timeout=12):
        encoded = needle.encode()
        deadline = time.monotonic() + timeout
        with self.condition:
            ready = self.condition.wait_for(
                lambda: bytes(self.data[start:]).find(encoded) >= 0 or self.eof,
                max(0.0, deadline - time.monotonic()),
            )
            text = bytes(self.data[start:]).decode("utf-8", errors="replace")
            if not ready or needle not in text:
                raise AssertionError(f"timed out waiting for {needle!r}: {text!r}")
            return text

    def text(self):
        with self.condition:
            return bytes(self.data).decode("utf-8", errors="replace")


class PlainSession:
    def __init__(self, workspace, data, env):
        command = [str(executable_path()), "--plain", "--harness", "lh", "--cwd", str(workspace),
                   "--data-dir", str(data)]
        self.process = subprocess.Popen(command, cwd=workspace, env=env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        self.stdout = PipeCapture(self.process.stdout)
        self.stderr = PipeCapture(self.process.stderr)
        self.stderr.wait("Session: ")

    def send(self, line):
        self.process.stdin.write((line + "\n").encode())
        self.process.stdin.flush()

    def finish(self):
        deadline = time.monotonic() + 12
        while True:
            self.send("/quit")
            try:
                return self.process.wait(timeout=1)
            except subprocess.TimeoutExpired:
                if time.monotonic() >= deadline:
                    self.process.kill()
                    self.process.wait(timeout=5)
                    raise AssertionError(f"plain session did not exit: {self.stderr.text()}")


def send_command_until(session, line, needle, timeout=12):
    deadline = time.monotonic() + timeout
    last_error = None
    while time.monotonic() < deadline:
        mark = session.stderr.mark()
        session.send(line)
        try:
            return session.stderr.wait(needle, mark, 1.5)
        except AssertionError as error:
            last_error = error
            time.sleep(0.1)
    raise AssertionError(f"command {line!r} did not reach {needle!r}: {last_error}")


def assert_completion(server, index, path, model, effort):
    with server.lock:
        requests = list(server.completion_requests)
    if len(requests) <= index:
        raise AssertionError(f"missing provider completion {index}: {requests!r}")
    request = requests[index]
    payload = request["payload"]
    if request["path"] != path or payload.get("model") != model or payload.get("reasoning_effort") != effort:
        raise AssertionError(f"provider completion mismatch: {request!r}")


def exercise_acpc_model_effort(lh, workspace, data, env, server):
    session = PlainSession(workspace, data, env)
    mark = session.stderr.mark()
    session.send("/model")
    listing = session.stderr.wait(BETA_MODEL, mark)
    missing = [model for model in sorted(EXPECTED_MODELS) if model not in listing]
    if missing:
        raise AssertionError(f"plain /model did not expose the full lh catalog: {missing!r}\n{listing}")

    mark = session.stderr.mark()
    session.send("/effort low")
    session.stderr.wait("Effort: low", mark)

    mark = session.stderr.mark()
    session.send(f"/model {BETA_MODEL}")
    session.stderr.wait(f"Model: {BETA_MODEL}", mark)
    mark = session.stderr.mark()
    session.send("/effort high")
    session.stderr.wait("Effort: high", mark)
    mark = session.stdout.mark()
    session.send("ping beta")
    session.stdout.wait("fixture beta gpt-5-fixture reply", mark)

    send_command_until(session, f"/model {ALPHA_MODEL}", f"Model: {ALPHA_MODEL}")
    mark = session.stdout.mark()
    session.send("ping alpha")
    session.stdout.wait("fixture alpha fixture-reasoner reply", mark)

    if session.finish() != 0:
        raise AssertionError(f"first plain session failed: {session.stderr.text()}")
    assert_completion(server, 0, "/beta/chat/completions", "gpt-5-fixture", "high")
    assert_completion(server, 1, "/alpha/chat/completions", "fixture-reasoner", "low")

    connection = sqlite3.connect(data / "acpc.db")
    rows = dict(connection.execute("SELECT model_id, thought_level FROM harness_model_effort WHERE harness_id = 'lh'").fetchall())
    connection.close()
    if rows.get(ALPHA_MODEL) != "low" or rows.get(BETA_MODEL) != "high":
        raise AssertionError(f"remembered effort rows mismatch: {rows!r}")

    restarted = PlainSession(workspace, data, env)
    mark = restarted.stdout.mark()
    restarted.send("restart alpha")
    restarted.stdout.wait("fixture alpha fixture-reasoner reply", mark)
    if restarted.finish() != 0:
        raise AssertionError(f"restarted plain session failed: {restarted.stderr.text()}")
    assert_completion(server, 2, "/alpha/chat/completions", "fixture-reasoner", "low")
    with server.lock:
        count = len(server.completion_requests)
    if count != 3:
        raise AssertionError(f"unexpected provider completion count: {count}")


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
        with catalog_server() as server:
            install_catalog_providers(lh, root, workspace, env, server.server_port)
            configure_model(lh, workspace, env, ALPHA_MODEL)
            probe_released_lh_catalog(lh, workspace, env)
            seed_harness(executable_path(), data, "lh", lh, args=["acp"], env={"HOME": str(home)}, default=True)

            def acpc(*arguments):
                completed = subprocess.run([str(executable_path()), "--data-dir", str(data), *arguments],
                                           cwd=workspace, env=env, capture_output=True, text=True, timeout=45)
                assert completed.returncode == 0, (arguments, completed.returncode, completed.stdout, completed.stderr)
                return completed

            launch = ["--harness", "lh", "--cwd", str(workspace)]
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

            resumed = acpc("--resume", logical_id, "--prompt", "/session")
            assert resumed.stdout == opened.stdout, (opened.stdout, resumed.stdout)
            replayed = lines(acpc("--replay", logical_id).stdout)
            assert replayed[:len(first)] == first, replayed
            assert sum(event["kind"] == "harness_bound" for event in replayed) == 1, replayed
            assert sum(event["kind"] == "prompt_finished" for event in replayed) == 2, replayed
            replies = [event["update"] for event in replayed if event["kind"] == "agent_update"
                       and event["update"].get("sessionUpdate") == "agent_message"]
            assert len(replies) == 2 and all(reply["content"][0]["text"] == opened.stdout for reply in replies), replies

            exercise_acpc_model_effort(lh, workspace, data, env, server)
            if server.errors:
                raise AssertionError(f"catalog provider errors: {server.errors!r}")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
