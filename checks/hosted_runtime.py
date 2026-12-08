import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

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


if __name__ == "__main__":
    main()
