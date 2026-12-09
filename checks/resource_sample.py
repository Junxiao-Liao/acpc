import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import selectors
import statistics
import subprocess
import threading
import time

from released_codex import TURNS, prepare, with_provider
from released_mixed import LhProvider, register_lh

TRIALS = 3
WINDOW_S = 0.25
SAMPLE_S = 0.01


def process_sample(root):
    pending = [root]
    seen = set()
    processes = []
    while pending:
        pid = pending.pop()
        if pid in seen:
            continue
        seen.add(pid)
        proc = Path(f"/proc/{pid}")
        try:
            stat = (proc / "stat").read_text()
            start = int(stat[stat.rfind(")") + 2:].split()[19])
            name = (proc / "comm").read_text().strip()
            for line in (proc / "status").read_text().splitlines():
                if line.startswith("VmRSS:"):
                    processes.append({"pid": pid, "start_ticks": start, "name": name,
                                      "rss_kib": int(line.split()[1])})
                    break
            for task in (proc / "task").iterdir():
                try:
                    pending.extend(map(int, (task / "children").read_text().split()))
                except FileNotFoundError:
                    continue
        except (FileNotFoundError, ProcessLookupError):
            continue
    assert any(item["pid"] == root for item in processes), processes
    return {"rss_kib": sum(item["rss_kib"] for item in processes), "processes": processes}


def sample_window(pid):
    rows = []
    started = time.monotonic_ns()
    while True:
        now = time.monotonic_ns()
        elapsed_ms = (now - started) / 1_000_000
        if rows and elapsed_ms >= WINDOW_S * 1000:
            return rows
        rows.append({"offset_ms": elapsed_ms, **process_sample(pid)})
        time.sleep(SAMPLE_S)


def trial(acpc, codex, lh, harness, number, root, server):
    _, _, registry, workspace, data, env = prepare(codex, root, server)
    if harness == "lh":
        register_lh(lh, root, registry, workspace, env, server.server_port)
    command = [str(acpc), "--registry", str(registry), "--harness", harness,
               "--cwd", str(workspace), "--data-dir", str(data)]
    request_ready = threading.Event()
    release_reply = threading.Event()

    def hold_response():
        request_ready.set()
        return release_reply.wait(30)

    server.before_reply = hold_response
    started_ns = time.monotonic_ns()
    with subprocess.Popen(command, cwd=workspace, env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0) as child:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stderr, selectors.EVENT_READ)
                assert selector.select(timeout=30), "timed out waiting for session start"
                ready = child.stderr.readline()
            ready_ns = time.monotonic_ns()
            assert ready.startswith(b"Session: "), ready
            idle = sample_window(child.pid)
            prompt, reply = TURNS[0]
            child.stdin.write((prompt + "\n").encode())
            assert request_ready.wait(30), server.errors
            active = sample_window(child.pid)
            release_reply.set()
            stdout, stderr = child.communicate(b"/quit\n", timeout=30)
            assert child.returncode == 0 and stdout == reply.encode(), (stdout, stderr, server.errors)
        finally:
            release_reply.set()
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    observed = {item["pid"]: item["start_ticks"] for row in idle + active for item in row["processes"]}
    process_name = {"codex": "codex-acp", "lh": "lh"}[harness]
    for phase in (idle, active):
        assert all(any(item["name"] == process_name and item["pid"] != child.pid
                       for item in row["processes"]) for row in phase), (harness, phase)
    for pid, start in observed.items():
        try:
            stat = Path(f"/proc/{pid}/stat").read_text()
        except (FileNotFoundError, ProcessLookupError):
            continue
        assert start != int(stat[stat.rfind(")") + 2:].split()[19]), f"process {pid} remained after exit"
    return {"trial": number, "startup_ms": (ready_ns - started_ns) / 1_000_000,
            "idle": idle, "active_provider_wait": active,
            "idle_median_rss_kib": statistics.median(row["rss_kib"] for row in idle),
            "active_provider_wait_peak_rss_kib": max(row["rss_kib"] for row in active)}


def summarize(samples):
    keys = ("startup_ms", "idle_median_rss_kib", "active_provider_wait_peak_rss_kib")
    summary = {}
    for key in keys:
        values = [sample[key] for sample in samples]
        summary[key] = {"min": min(values), "median": statistics.median(values), "max": max(values)}
    return summary


def sha256(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def measure(acpc, codex, lh, output):
    samples = {"codex": [], "lh": []}
    prompt, reply = TURNS[0]
    script = [((prompt,), reply)]
    for number in range(1, TRIALS + 1):
        def run_codex(binary, root, server):
            samples["codex"].append(trial(acpc, binary, lh, "codex", number, root, server))

        def run_lh(binary, root, server):
            samples["lh"].append(trial(acpc, codex, binary, "lh", number, root, server))

        with_provider(codex, script, run_codex)
        with_provider(lh, script, run_lh, LhProvider)
    scenarios = {
        "codex": {"binary": "codex-acp 0.16.0", "acp_version": 1, "provider": "Responses"},
        "lh": {"binary": "lh 0.0.1-rc13", "acp_version": 2, "provider": "Chat Completions"},
    }
    for harness, scenario in scenarios.items():
        scenario["summary"] = summarize(samples[harness])
        scenario["trials"] = samples[harness]
    cpu = subprocess.run(["lscpu", "-J"], check=True, capture_output=True, text=True)
    report = {"scenario": "interactive acpc over stdio, one loopback turn per trial",
              "machine": {"platform": platform.platform(), "cpu": json.loads(cpu.stdout),
                          "logical_cpus": os.cpu_count()},
              "sha256": {"acpc": sha256(acpc), "codex-acp": sha256(codex), "lh": sha256(lh)},
              "window_ms": WINDOW_S * 1000, "target_sample_interval_ms": SAMPLE_S * 1000,
              "scenarios": scenarios}
    output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({harness: scenario["summary"] for harness, scenario in scenarios.items()}, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Sample Linux acpc and released harness process trees.")
    for name in ("acpc", "codex", "lh", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    measure(args.acpc.resolve(strict=True), args.codex.resolve(strict=True),
            args.lh.resolve(strict=True), args.output.resolve())
