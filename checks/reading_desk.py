import argparse
import fcntl
import json
import math
import os
from pathlib import Path
import pty
import re
import select
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import time
import uuid

from local_db import seed_harness


def agent(trace):
    def send(**packet):
        print(json.dumps({"jsonrpc": "2.0", **packet}), flush=True)

    def mark(name):
        with trace.open("a") as out:
            print(name, time.monotonic_ns(), file=out)

    def update(**fields):
        send(method="session/update", params={"sessionId": "desk", "update": fields})

    mark("spawn")
    for line in sys.stdin:
        request = json.loads(line)
        method = request.get("method")
        if method == "initialize":
            send(id=request["id"], result={"protocolVersion": 2,
                 "info": {"name": "desk", "version": "1"}, "capabilities": {"session": {}}})
        elif method in ("session/new", "session/resume"):
            if method == "session/resume":
                update(sessionUpdate="state_update", state="idle")
            send(id=request["id"], result={"sessionId": "desk"})
            mark("ready")
        elif method == "session/prompt":
            mark("prompt")
            send(id=request["id"], result={})
            update(sessionUpdate="state_update", state="running")
            for i in range(512):
                text = "FirstToken" if i == 0 else " FinalToken" if i == 511 else " z"
                update(sessionUpdate="agent_message_chunk", messageId="burst",
                       content={"type": "text", "text": text})
                if i % 32 == 31:
                    time.sleep(0.012)
            update(sessionUpdate="state_update", state="idle", stopReason="end_turn")
            mark("sent")


def history(directory, count):
    session = str(uuid.uuid4())
    db = sqlite3.connect(directory / "acpc.db")
    with db:
        db.execute("INSERT INTO sessions VALUES (?, ?, ?)", (session, str(directory), 1))

        def events():
            yield {"kind": "session_created"}
            yield {"kind": "harness_bound", "harness_id": "desk", "cwd": str(directory),
                   "native_session_id": "desk"}
            remaining = count - 2
            while remaining:
                size = min(10, remaining)
                if remaining - size in (1, 2):
                    size -= 2
                yield {"kind": "prompt_submitted", "text": f"Question {remaining}"}
                for i in range(size - 2):
                    text = "TailVisible" if remaining == size and i == size - 3 else "part "
                    yield {"kind": "agent_update", "update": {"sessionUpdate": "agent_message_chunk",
                           "content": {"type": "text", "text": text}}}
                yield {"kind": "prompt_finished"}
                remaining -= size

        db.executemany("INSERT INTO session_events VALUES (?, ?, ?, ?)",
                       ((session, seq, row["kind"], json.dumps(row))
                        for seq, row in enumerate(events(), 1)))
        assert db.execute("SELECT COUNT(*) FROM session_events").fetchone()[0] == count
    db.close()
    return session


def tree(pid):
    pending = [pid]
    seen = set()
    pages = ticks = written = 0
    while pending:
        child = pending.pop()
        if child in seen:
            continue
        seen.add(child)
        proc = Path("/proc") / str(child)
        try:
            stats = (proc / "stat").read_text().rsplit(")", 1)[1].split()
            pages += int(stats[21])
            ticks += int(stats[11]) + int(stats[12])
            written += int(re.search(r"^write_bytes: (\d+)", (proc / "io").read_text(), re.M)[1])
            for file in proc.glob("task/*/children"):
                pending.extend(map(int, file.read_text().split()))
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            pass
    return pages * os.sysconf("SC_PAGE_SIZE"), ticks, written


def capture(binary, directory, resume, cols, batch_trace, during_stream):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, cols, 0, 0))
    command = [binary, "--cwd", directory, "--data-dir", directory]
    if resume:
        command.extend(["--resume", resume])
    screen = bytearray()
    marks = {}
    peak = [0, 0, 0]
    start = time.monotonic_ns()
    env = {**os.environ, "TERM": "xterm-256color"}
    trace_path = directory / "batches.jsonl"
    if batch_trace:
        env["ACPC_BATCH_TRACE"] = str(trace_path)
    proc = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave, env=env)
    os.close(slave)

    def elapsed():
        return (time.monotonic_ns() - start) / 1e6

    def pump(until, target=None):
        last_sample = -10
        while elapsed() < until and proc.poll() is None:
            if select.select([master], [], [], 0.005)[0]:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    break
                screen.extend(data)
                if b"\x1b[6n" in data:
                    os.write(master, b"\x1b[1;1R")
                plain = re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]", b"", screen)
                if re.search(rb"[a-zA-Z]{4}", plain):
                    marks.setdefault("first_text", elapsed())
                if during_stream and "key" in marks and b"Q" in data:
                    marks.setdefault("key_to_text", elapsed() - marks["key"])
                for needle in ("TailVisible", "FirstToken", "FinalToken", "Qwerty"):
                    if needle.encode() in plain:
                        marks.setdefault(needle, elapsed())
                if target in marks:
                    return
            if elapsed() - last_sample >= 10:
                peak[:] = map(max, peak, tree(proc.pid))
                last_sample = elapsed()

    try:
        if resume:
            pump(2500, "TailVisible")
            if "first_text" not in marks:
                pump(60000, "TailVisible")
        else:
            pump(450)
            marks["send"] = elapsed()
            os.write(master, b"start\r")
            if during_stream:
                pump(marks["send"] + 30000, "FirstToken")
                assert "FirstToken" in marks and "FinalToken" not in marks, marks
            else:
                pump(marks["send"] + 100)
            marks["key"] = elapsed()
            os.write(master, b"Q" if during_stream else b"Qwerty")
            pump(marks["send"] + 30000, "FinalToken")
        pump(elapsed() + 150)
        if proc.poll() is not None:
            raise RuntimeError(screen[-600:])
        for _ in range(5):
            if proc.poll() is None:
                os.write(master, b"\x03")
                pump(elapsed() + 140)
        if proc.wait(timeout=5) != 0:
            raise RuntimeError(screen[-600:])
    finally:
        os.close(master)
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    trace = directory / "agent.trace"
    if trace.exists():
        for line in trace.read_text().splitlines():
            name, timestamp = line.split()
            marks.setdefault(name, (int(timestamp) - start) / 1e6)
        trace.unlink()
    extra = {}
    if not resume:
        with sqlite3.connect(directory / "acpc.db") as db:
            updates = [json.loads(row[0])["update"] for row in db.execute(
                "SELECT payload FROM session_events WHERE kind='agent_update' ORDER BY seq")]
            chunks = [row["content"]["text"] for row in updates if row["sessionUpdate"] == "agent_message_chunk"]
            assert chunks == ["FirstToken"] + [" z"] * 510 + [" FinalToken"], len(chunks)
            assert db.execute("SELECT COUNT(*) FROM session_events WHERE kind='prompt_finished'").fetchone() == (1,)
        if "Qwerty" in marks:
            marks["key_to_text"] = marks["Qwerty"] - marks["key"]
        if during_stream:
            assert marks["FirstToken"] <= marks["key"] < marks["sent"], marks
            assert "key_to_text" in marks
        if "FirstToken" in marks:
            marks["send_to_text"] = marks["FirstToken"] - marks["send"]
        if batch_trace:
            batches = [json.loads(line) for line in trace_path.read_text().splitlines()]
            waits = sorted(t for batch in batches for t in batch)
            assert len(waits) == len(chunks)
            extra = {"text_transactions": len(batches), "queue_p95_ms": waits[math.ceil(0.95 * len(waits)) - 1] / 1000,
                     "queue_us": batches, "batch_size": env.get("ACPC_EVENT_BATCH_SIZE", "32")}
    return {**extra, "ms": {key: round(value, 2) for key, value in marks.items()},
            "peak_tree_rss": peak[0], "max_sampled_tree_cpu_ms": peak[1] * 1000 / os.sysconf("SC_CLK_TCK"),
            "max_sampled_tree_write_bytes": peak[2], "terminal_bytes": len(screen)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--events", nargs="+", type=int, default=[0, 100, 10000, 100000])
    parser.add_argument("--trials", default=3, type=int)
    parser.add_argument("--cols", default=80, type=int)
    parser.add_argument("--batch-trace", action="store_true")
    parser.add_argument("--during-stream", action="store_true")
    args = parser.parse_args()
    for trial in range(args.trials):
        for count in args.events:
            if count != 0 and count < 5:
                parser.error("use zero for a new session or at least five events")
            for binary in args.binaries[::1 if trial % 2 == 0 else -1]:
                with tempfile.TemporaryDirectory() as temp:
                    directory = Path(temp).resolve()
                    seed_harness(binary.resolve(), directory, "desk", sys.executable,
                                 [Path(__file__).resolve(), "--agent", directory / "agent.trace"], default=True)
                    resume = history(directory, count) if count else None
                    for opening in (["cold", "reopen"] if count else ["new"]):
                        sample = capture(binary.resolve(), directory, resume, args.cols, args.batch_trace, args.during_stream)
                        print(json.dumps({"binary": str(binary), "trial": trial, "events": count,
                                          "cols": args.cols, "opening": opening, **sample}), flush=True)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--agent"]:
        agent(Path(sys.argv[2]))
    else:
        main()
