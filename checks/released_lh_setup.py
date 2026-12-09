import json
import sqlite3
import subprocess
import threading
import time
from contextlib import closing
from queue import Empty, Queue

MODEL = "acpcfixture/fixture-model"


def configure_model(lh, workspace, env):
    with subprocess.Popen([str(lh), "acp"], cwd=workspace, env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8") as child:
        replies = Queue()

        def read_replies():
            try:
                for line in child.stdout:
                    replies.put(json.loads(line))
            finally:
                replies.put(None)

        threading.Thread(target=read_replies, daemon=True).start()

        def call(request_id, method, params):
            child.stdin.write(json.dumps({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}) + "\n")
            child.stdin.flush()
            deadline = time.monotonic() + 8
            while True:
                try:
                    message = replies.get(timeout=max(0.0, deadline - time.monotonic()))
                except Empty:
                    raise AssertionError(f"lh {method} did not reply")
                if message is None:
                    raise AssertionError(f"lh {method} closed before replying")
                if isinstance(message, dict) and "method" not in message and message.get("id") == request_id:
                    break
            if not isinstance(message.get("result"), dict):
                raise AssertionError(f"lh {method} did not return a result: {message.get('error')!r}")
            return message["result"]

        try:
            init = call(1, "initialize", {"protocolVersion": 2, "info": {"name": "acpc", "version": "0"},
                                          "capabilities": {}, "clientCapabilities": {}})
            if init.get("protocolVersion") != 2:
                raise AssertionError("lh initialize did not negotiate protocol version 2")
            created = call(2, "session/new", {"cwd": str(workspace), "mcpServers": []})
            call(3, "session/set_config_option", {"sessionId": created["sessionId"], "configId": "mode",
                                                  "type": "id", "value": "manual"})
        finally:
            try:
                child.stdin.close()
            except (BrokenPipeError, ValueError):
                pass
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=5)
                raise
        if child.returncode != 0:
            raise AssertionError(f"lh setup exited with status {child.returncode}")
    path = workspace / ".agents" / "config.db"
    if not path.exists():
        raise AssertionError("lh setup did not initialize the workspace configuration database")
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True)) as db, db:
        seed = db.execute("SELECT * FROM configuration WHERE key = ?", ("approval.mode",)).fetchone()
        if seed is None or len(seed) != 3:
            raise AssertionError(f"lh configuration layout mismatch: {seed!r}")
        db.execute("INSERT INTO configuration VALUES (?, ?, ?)", ("model", MODEL, seed[2]))
