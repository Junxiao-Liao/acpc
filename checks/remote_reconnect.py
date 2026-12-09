import json
from http import HTTPStatus
from pathlib import Path
import subprocess
import tempfile
import threading

from websockets.sync.server import serve

from remote import AUTHORIZATION, REMOTE_CWD, SESSION_ID, TOKEN, executable_path, response, session_update


class Fixture:
    def __init__(self, idle):
        self.idle = idle
        self.upgrades = 0
        self.requests = []
        self.errors = []

    def process_request(self, socket, request):
        self.upgrades += 1
        if request.headers.get("Authorization") != AUTHORIZATION:
            self.errors.append("upgrade lost authorization")
        expected_cookie = "affinity=fixture" if self.upgrades > 1 else None
        if request.headers.get("Cookie") != expected_cookie:
            self.errors.append("unexpected upgrade affinity")
        if self.idle and self.upgrades == 2:
            return socket.respond(HTTPStatus.SERVICE_UNAVAILABLE, "retry\n")
        return None

    def process_response(self, _socket, _request, outgoing):
        if outgoing.status_code == 101:
            outgoing.headers["Set-Cookie"] = "affinity=fixture; Path=/acp"
        return outgoing

    def handle(self, socket):
        for raw in socket:
            request = json.loads(raw)
            method = request["method"]
            params = request["params"]
            self.requests.append(method)
            if method == "initialize":
                result = {
                    "protocolVersion": 1,
                    "agentInfo": {"name": "reconnect-fixture", "version": "0"},
                    "agentCapabilities": {"loadSession": True},
                }
            elif method == "session/new":
                result = {"sessionId": SESSION_ID}
            elif method == "session/load":
                if params.get("sessionId") != SESSION_ID or params.get("cwd") != REMOTE_CWD:
                    self.errors.append("native binding changed on reconnect")
                result = {}
            elif method == "session/prompt":
                if params.get("sessionId") != SESSION_ID:
                    self.errors.append("prompt used a different native session")
                text = params["prompt"][0]["text"]
                self.requests.append(text)
                if not self.idle:
                    socket.close()
                    return
                socket.send(json.dumps(session_update({
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text + "\n"},
                })))
                result = {"stopReason": "end_turn"}
            else:
                self.errors.append(f"unexpected request: {method}")
                return
            socket.send(json.dumps(response(request, result)))
            if method == "session/prompt" and text == "first":
                socket.close()
                return


def run_cli(port, root, idle):
    registry = root / "registry.json"
    registry.write_text(json.dumps({"harnesses": {"fixture": {
        "transport": "remote",
        "endpoint": f"ws://127.0.0.1:{port}/acp",
        "cwd": REMOTE_CWD,
        "bearer_token": TOKEN,
    }}}), encoding="utf-8")
    stderr = []
    reconnected = threading.Event()
    data_args = ["--data-dir", str(root / "data")]
    command = [str(executable_path()), "--registry", str(registry), "--harness", "fixture", *data_args]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True) as client:
        def read_stderr():
            for line in client.stderr:
                stderr.append(line.rstrip())
                if line.rstrip() == "Remote harness reconnected":
                    reconnected.set()

        reader = threading.Thread(target=read_stderr, daemon=True)
        reader.start()
        try:
            client.stdin.write("first\n")
            client.stdin.flush()
            if idle:
                assert reconnected.wait(15), stderr
                client.stdin.write("second\n/quit\n")
                client.stdin.flush()
            status = client.wait(timeout=15)
            stdout = client.stdout.read()
        finally:
            if client.poll() is None:
                client.kill()
                client.wait(timeout=5)
            reader.join(timeout=5)

    assert not any(TOKEN in line for line in stderr), "stderr exposed the remote credential"
    session_id = next(line.removeprefix("Session: ") for line in stderr if line.startswith("Session: "))
    replay = subprocess.run([str(executable_path()), "--replay", session_id, *data_args],
                            check=True, capture_output=True, text=True, timeout=10)
    events = [json.loads(line) for line in replay.stdout.splitlines()]
    bindings = [event["native_session_id"] for event in events if event["kind"] == "harness_bound"]
    submitted = [event["text"] for event in events if event["kind"] == "prompt_submitted"]
    terminal = [event["kind"] for event in events if event["kind"] in {"prompt_finished", "prompt_failed"}]
    assert bindings == [SESSION_ID], bindings
    if idle:
        assert status == 0 and stdout == "first\nsecond\n", (status, stdout, stderr)
        assert submitted == ["first", "second"], submitted
        assert terminal == ["prompt_finished", "prompt_finished"], terminal
    else:
        assert status != 0 and not reconnected.is_set(), (status, stderr)
        assert submitted == ["first"], submitted
        assert terminal == ["prompt_failed"], terminal


def check(idle):
    fixture = Fixture(idle)
    with tempfile.TemporaryDirectory() as temporary, serve(
        fixture.handle, "127.0.0.1", 0, process_request=fixture.process_request,
        process_response=fixture.process_response,
    ) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            run_cli(server.socket.getsockname()[1], Path(temporary), idle)
        finally:
            server.shutdown()
            thread.join(timeout=5)
    assert not fixture.errors, fixture.errors
    expected = ["initialize", "session/new", "session/prompt", "first"]
    if idle:
        expected.extend(["initialize", "session/load", "session/prompt", "second"])
    assert fixture.requests == expected, fixture.requests
    assert fixture.upgrades == (3 if idle else 1), fixture.upgrades


if __name__ == "__main__":
    check(idle=True)
    check(idle=False)
