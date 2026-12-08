import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

import auth

ROOT = Path(__file__).resolve().parents[1]
IMAGE_REFERENCE = "docker.io/library/python:3.12-alpine"
SENTINEL = "ACPC_HOST_TEST_SENTINEL"

AGENT_SCRIPT = r'''
import json
import os
from pathlib import Path
import sys


def require(condition):
    if not condition:
        raise SystemExit(2)


require(os.getuid() != 0)
require(os.getcwd() == "/workspace")
Path("workspace-write-probe").write_text("ok", encoding="utf-8")
Path("/tmp/temp-write-probe").write_text("ok", encoding="utf-8")
require("ACPC_HOST_TEST_SENTINEL" not in os.environ)
with open("/proc/net/route", encoding="utf-8") as routes:
    route_lines = routes.read().splitlines()[1:]
require(not any(len(line.split()) > 1 and line.split()[1] == "00000000" for line in route_lines))
require(os.statvfs("/").f_flag & os.ST_RDONLY)


def write(message):
    try:
        sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def notify(session, update):
    write({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}})


while True:
    message = read()
    if message is None:
        break
    method = message.get("method")
    request_id = message.get("id")
    params = message.get("params") or {}
    if method == "initialize":
        write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "hosted-runtime-fixture", "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}}}})
    elif method == "session/new":
        require(params.get("cwd") == "/workspace")
        write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "hosted-runtime-fixture"}})
    elif method == "session/prompt":
        session = params.get("sessionId")
        require(session == "hosted-runtime-fixture")
        notify(session, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "secret fixture answer"}})
        write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
'''


def executable():
    return ROOT / "target" / "debug" / "acpc-host"


def run_podman(args):
    return subprocess.run(["podman"] + args, capture_output=True, text=True, timeout=20)


def hosted_containers():
    result = run_podman(["ps", "-aq", "--filter", "label=io.acpc.role=hosted"])
    if result.returncode != 0:
        raise AssertionError("could not list hosted runtime containers")
    return {line for line in result.stdout.splitlines() if line}


def assert_container_set(expected):
    actual = hosted_containers()
    if actual != expected:
        raise AssertionError("hosted runtime container set changed")


def write_config(path, podman, image, args):
    config = {
        "podman": podman,
        "image": image,
        "command": "/usr/local/bin/python",
        "args": args,
    }
    path.write_text(json.dumps(config), encoding="utf-8")


def run_probe(config):
    environment = os.environ.copy()
    environment[SENTINEL] = "host-only-test-value"
    return subprocess.run([str(executable()), "--check-hosted-runtime", str(config)], capture_output=True, text=True, timeout=30, env=environment)


def secret_events(port, chat_id, credentials, after_seq=0):
    status, body, _ = auth.request(
        port,
        "GET",
        "/api/secret-chats/" + chat_id + "/events?after_seq=" + str(after_seq),
        headers=credentials,
    )
    if status != 200:
        raise AssertionError("secret chat replay failed with status " + str(status))
    return body


def secret_case(root, valid_config, initial_containers):
    with auth.auth_fixture() as (auth_root, smtp, command, environment):
        command = command + ["--secret-chat-runtime", str(valid_config)]
        with auth.running_host(command, environment) as port:
            status, _, _ = auth.request(port, "POST", "/api/secret-chats")
            if status != 401:
                raise AssertionError("unauthenticated secret chat creation did not return 401")
            first = auth.native_auth(port, smtp, "allowed@example.test")
            second = auth.native_auth(port, smtp, "second@example.test")
            status, created, _ = auth.request(port, "POST", "/api/secret-chats", headers=first)
            if status != 201 or not isinstance(created, dict) or not created.get("id"):
                raise AssertionError("secret chat creation failed")
            chat_id = created["id"]
            chat_path = "/api/secret-chats/" + chat_id
            unknown_path = "/api/secret-chats/00000000-0000-0000-0000-000000000000"
            for path, credentials, method in (
                (chat_path + "/events", second, "GET"),
                (chat_path, second, "DELETE"),
                (unknown_path + "/events", first, "GET"),
                (unknown_path, first, "DELETE"),
            ):
                status, _, _ = auth.request(port, method, path, headers=credentials)
                if status != 404:
                    raise AssertionError("foreign or unknown secret chat did not return 404")

            events = secret_events(port, chat_id, first)
            if [event.get("kind") for event in events] != ["session_created", "harness_bound"]:
                raise AssertionError("initial secret chat events mismatch")
            if [event.get("seq") for event in events] != [1, 2]:
                raise AssertionError("initial secret chat sequence mismatch")
            if events[1].get("harness_id") != "hosted" or events[1].get("cwd") != "/workspace":
                raise AssertionError("secret chat harness binding mismatch")

            status, accepted, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "secret fixture prompt"},
                first,
            )
            if status != 202 or not isinstance(accepted, dict) or not accepted.get("turn_id"):
                raise AssertionError("secret chat prompt was not accepted")
            deadline = time.monotonic() + 5
            while True:
                events = secret_events(port, chat_id, first)
                if any(event.get("kind") == "prompt_finished" for event in events):
                    break
                if time.monotonic() >= deadline:
                    raise AssertionError("timed out waiting for secret chat prompt completion")
                time.sleep(0.05)
            sequences = [event.get("seq") for event in events]
            if sequences != list(range(1, len(sequences) + 1)):
                raise AssertionError("secret chat event sequence is not contiguous")
            answers = [
                event
                for event in events
                if event.get("kind") == "agent_update"
                and event.get("update", {}).get("sessionUpdate") == "agent_message_chunk"
            ]
            if len(answers) != 1 or answers[0].get("update", {}).get("content", {}).get("text") != "secret fixture answer":
                raise AssertionError("secret chat canonical answer mismatch")
            replay = secret_events(port, chat_id, first, after_seq=2)
            if [event.get("kind") for event in replay] != [
                "prompt_queued",
                "prompt_submitted",
                "agent_update",
                "prompt_finished",
            ]:
                raise AssertionError("secret chat replay slice mismatch")

            status, _, _ = auth.request(port, "DELETE", chat_path, headers=first)
            if status != 204:
                raise AssertionError("owner secret chat delete did not return 204")
            status, _, _ = auth.request(port, "GET", chat_path + "/events", headers=first)
            if status != 404:
                raise AssertionError("closed secret chat replay did not return 404")
            status, _, _ = auth.request(
                port,
                "POST",
                chat_path + "/prompts",
                {"text": "after close"},
                first,
            )
            if status != 404:
                raise AssertionError("closed secret chat prompt did not return 404")
            if list(root.rglob("events.sqlite3")) or list(root.rglob("session-leases")) or list(auth_root.rglob("events.sqlite3")) or list(auth_root.rglob("session-leases")):
                raise AssertionError("secret chat wrote local event state")
            assert_container_set(initial_containers)
        with auth.running_host(command, environment) as port:
            if auth.request(port, "GET", "/api/auth/session", headers=first)[0] != 401:
                raise AssertionError("old hosted auth token survived restart")
            replacement = auth.native_auth(port, smtp, "allowed@example.test")
            if auth.request(port, "GET", chat_path + "/events", headers=replacement)[0] != 404:
                raise AssertionError("secret chat survived hosted auth restart")
            if auth.request(port, "GET", "/api/sessions", headers=replacement)[0] != 404:
                raise AssertionError("hosted auth unexpectedly exposed local sessions")
            assert_container_set(initial_containers)


def main():
    podman = shutil.which("podman")
    if not podman:
        raise AssertionError("podman is not installed")
    info = run_podman(["info", "--format", "{{.Host.Security.Rootless}}"])
    if info.returncode != 0 or info.stdout.strip() != "true":
        raise AssertionError("rootless Podman is unavailable for the fixture")
    inspect = run_podman(["image", "inspect", IMAGE_REFERENCE, "--format", "{{.Id}}"])
    if inspect.returncode != 0:
        raise AssertionError("fixture image is not available locally")
    image_id = inspect.stdout.strip()
    if not image_id.startswith("sha256:"):
        image_id = "sha256:" + image_id
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", image_id):
        raise AssertionError("fixture image ID is not a pinned sha256 digest")
    initial_containers = hosted_containers()
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        valid_config = root / "runtime.json"
        write_config(valid_config, podman, image_id, ["-u", "-c", AGENT_SCRIPT])
        completed = run_probe(valid_config)
        if completed.returncode != 0 or completed.stdout != "Hosted runtime ready\n":
            raise AssertionError("hosted runtime probe failed: " + completed.stderr)
        assert_container_set(initial_containers)

        false_config = root / "false-runtime.json"
        write_config(false_config, "/usr/bin/false", image_id, ["-u", "-c", AGENT_SCRIPT])
        completed = run_probe(false_config)
        if completed.returncode == 0 or "rootless Podman is unavailable" not in completed.stderr:
            raise AssertionError("non-rootless probe did not fail with the fixed error")
        assert_container_set(initial_containers)

        early_config = root / "early-runtime.json"
        write_config(early_config, podman, image_id, ["-c", "raise SystemExit(9)"])
        completed = run_probe(early_config)
        if completed.returncode == 0:
            raise AssertionError("early-exiting hosted runtime unexpectedly succeeded")
        assert_container_set(initial_containers)
        secret_case(root, valid_config, initial_containers)


if __name__ == "__main__":
    main()
