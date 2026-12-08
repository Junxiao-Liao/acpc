import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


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


def serve():
    marker = os.environ.get("ACPC_FIXTURE_MARKER")
    if marker:
        Path(marker).write_text(json.dumps({
            "argv": sys.argv[1:],
            "catalog_value": os.environ.get("CATALOG_VALUE"),
            "override": os.environ.get("OVERRIDE"),
        }), encoding="utf-8")
    rewrite_path = os.environ.get("ACPC_REWRITE_PATH")
    rewrite_text = os.environ.get("ACPC_REWRITE_TEXT")
    role = os.environ.get("ACPC_ROLE", "agent")
    rewritten = False
    while True:
        message = read()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method == "initialize":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "registry-fixture", "version": "0"}, "agentCapabilities": {"sessionCapabilities": {}}}})
        elif method == "session/new":
            write({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": role + "-session"}})
        elif method == "session/prompt":
            if rewrite_path and rewrite_text is not None and not rewritten:
                Path(rewrite_path).write_text(rewrite_text, encoding="utf-8")
                rewritten = True
            text = "".join(part.get("text", "") for part in params.get("prompt", []) if isinstance(part, dict))
            answer = "echo " + text if role == "agent" else role + " answer"
            notify(params.get("sessionId"), {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": answer}})
            write({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def executable():
    return ROOT / "target" / "debug" / "acpc"


def executable_copy(path):
    path.write_text("#!" + sys.executable + "\n" + SCRIPT.read_text(encoding="utf-8"), encoding="utf-8")
    path.chmod(0o700)


def platform_key():
    machine = platform.machine().lower()
    arch = "aarch64" if machine in ("aarch64", "arm64") else "x86_64"
    return "linux-" + arch


def catalog_document(kind, package="fixture-acp", binary_cmd="./agent", version="1.2.3"):
    distribution = {}
    if kind in ("npx", "uvx"):
        distribution[kind] = {"package": package, "args": ["--catalog-arg"], "env": {"CATALOG_VALUE": "catalog", "OVERRIDE": "catalog"}}
    else:
        distribution["binary"] = {platform_key(): {"cmd": binary_cmd, "args": ["--catalog-arg"], "env": {"CATALOG_VALUE": "catalog", "OVERRIDE": "catalog"}}}
    return {"agents": [{"id": "fixture-agent", "version": version, "distribution": distribution}]}


def registry_document(kind, marker, sha256=None, binary_root=None, version="1.2.3"):
    entry = {
        "transport": "registry",
        "agent_id": "fixture-agent",
        "version": version,
        "distribution": kind,
        "args": ["--user-arg"],
        "env": {"OVERRIDE": "user", "ACPC_FIXTURE_MARKER": str(marker), "ACPC_SERVE": "1"},
    }
    if sha256 is not None:
        entry["sha256"] = sha256
    if binary_root is not None:
        entry["binary_root"] = binary_root
    return {"catalog": "catalog.json", "harnesses": {"pinned": entry}}


def write_json(path, value):
    path.write_text(json.dumps(value), encoding="utf-8")


def run_cli(root, extra_env=None):
    workspace = root / "workspace"
    workspace.mkdir(exist_ok=True)
    env = os.environ.copy()
    env["PATH"] = str(root / "bin") + os.pathsep + env.get("PATH", "")
    if extra_env:
        env.update(extra_env)
    return subprocess.run([str(executable()), "--registry", str(root / "registry.json"), "--harness", "pinned", "--cwd", str(workspace), "--data-dir", str(root / "data"), "--prompt", "hello"], capture_output=True, text=True, timeout=20, env=env)


def package_case(kind):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        (root / "bin").mkdir()
        executable_copy(root / "bin" / kind)
        marker = root / "marker.json"
        write_json(root / "catalog.json", catalog_document(kind))
        write_json(root / "registry.json", registry_document(kind, marker))
        completed = run_cli(root)
        if completed.returncode != 0 or completed.stdout != "echo hello":
            raise AssertionError(f"{kind} pinned launch failed: {completed.stderr} {completed.stdout!r}")
        observed = json.loads(marker.read_text(encoding="utf-8"))
        if kind == "npx":
            expected = ["--yes", "--ignore-scripts", "--", "fixture-acp@1.2.3", "--catalog-arg", "--user-arg"]
        else:
            expected = ["--from", "fixture-acp==1.2.3", "--", "fixture-acp", "--catalog-arg", "--user-arg"]
        if observed["argv"] != expected:
            raise AssertionError(f"{kind} argv mismatch: {observed}")
        if observed["catalog_value"] != "catalog" or observed["override"] != "user":
            raise AssertionError(f"{kind} env merge mismatch: {observed}")


def malicious_package_case(package, version="1.2.3"):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        (root / "bin").mkdir()
        executable_copy(root / "bin" / "npx")
        marker = root / "marker.json"
        write_json(root / "catalog.json", catalog_document("npx", package=package, version=version))
        write_json(root / "registry.json", registry_document("npx", marker, version=version))
        completed = run_cli(root)
        if completed.returncode == 0 or "registry package pin is invalid" not in completed.stderr:
            raise AssertionError(f"malicious package did not fail closed: {completed.stderr}")
        if marker.exists():
            raise AssertionError("fake package manager was invoked for a malicious package")


def binary_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        binary_root = root / "binroot"
        binary_root.mkdir()
        agent = binary_root / "agent"
        executable_copy(agent)
        digest = hashlib.sha256(agent.read_bytes()).hexdigest()
        marker = root / "marker.json"
        write_json(root / "catalog.json", catalog_document("binary"))
        write_json(root / "registry.json", registry_document("binary", marker, sha256=digest, binary_root="binroot"))
        completed = run_cli(root)
        if completed.returncode != 0 or completed.stdout != "echo hello":
            raise AssertionError(f"binary pinned launch failed: {completed.stderr} {completed.stdout!r}")
        observed = json.loads(marker.read_text(encoding="utf-8"))
        if observed["argv"] != ["--catalog-arg", "--user-arg"]:
            raise AssertionError(f"binary argv mismatch: {observed}")


def binary_mutation_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        binary_root = root / "binroot"
        binary_root.mkdir()
        agent = binary_root / "agent"
        executable_copy(agent)
        digest = hashlib.sha256(agent.read_bytes()).hexdigest()
        agent.write_text(agent.read_text(encoding="utf-8") + "\n", encoding="utf-8")
        marker = root / "marker.json"
        write_json(root / "catalog.json", catalog_document("binary"))
        write_json(root / "registry.json", registry_document("binary", marker, sha256=digest, binary_root="binroot"))
        completed = run_cli(root)
        if completed.returncode == 0 or "registry binary sha256 mismatch" not in completed.stderr:
            raise AssertionError(f"mutated binary did not fail closed: {completed.stderr}")
        if marker.exists():
            raise AssertionError("mutated binary was launched")


def binary_traversal_case():
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        binary_root = root / "binroot"
        binary_root.mkdir()
        marker = root / "marker.json"
        write_json(root / "catalog.json", catalog_document("binary", binary_cmd="../agent"))
        write_json(root / "registry.json", registry_document("binary", marker, sha256="0" * 64, binary_root="binroot"))
        completed = run_cli(root)
        if completed.returncode == 0 or "registry binary command is invalid" not in completed.stderr:
            raise AssertionError(f"binary traversal did not fail closed: {completed.stderr}")


def direct_entry(role, marker="", extra_env=None):
    env = {"ACPC_ROLE": role}
    if marker:
        env["ACPC_FIXTURE_MARKER"] = marker
    if extra_env:
        env.update(extra_env)
    return {"transport": "stdio", "command": sys.executable, "args": [str(SCRIPT), "--serve"], "env": env}


def reload_case(valid):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        workspace.mkdir()
        registry_path = root / "registry.json"
        initial = {"harnesses": {"source": direct_entry("source", extra_env={"ACPC_REWRITE_PATH": str(registry_path)})}}
        replacement = {"harnesses": {"source": direct_entry("source"), "secondary": direct_entry("target")}}
        initial["harnesses"]["source"]["env"]["ACPC_REWRITE_TEXT"] = json.dumps(replacement) if valid else "{malformed"
        write_json(registry_path, initial)
        data = root / "data"
        completed = subprocess.run([str(executable()), "--registry", str(registry_path), "--harness", "source", "--cwd", str(workspace), "--data-dir", str(data)], input="hello\n/switch secondary\ncontinue\n/quit\n", capture_output=True, text=True, timeout=25)
        if completed.returncode != 0:
            raise AssertionError(f"reload case failed: {completed.stderr}")
        if valid:
            if "Harness: secondary" not in completed.stderr or "target answer" not in completed.stdout:
                raise AssertionError(f"refreshed target did not open: {completed.stderr} {completed.stdout!r}")
        elif "Switch failed:" not in completed.stderr or completed.stdout.count("source answer") != 2:
            raise AssertionError(f"malformed refresh did not preserve old session: {completed.stderr} {completed.stdout!r}")


def main():
    if "--serve" in sys.argv or os.environ.get("ACPC_SERVE") == "1":
        serve()
        return
    package_case("npx")
    package_case("uvx")
    malicious_package_case("fixture-acp extra")
    malicious_package_case("fixture-acp@latest")
    malicious_package_case("fixture-acp", version="1")
    binary_case()
    binary_mutation_case()
    binary_traversal_case()
    reload_case(True)
    reload_case(False)


if __name__ == "__main__":
    main()
