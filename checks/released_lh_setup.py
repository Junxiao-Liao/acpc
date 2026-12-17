import json
import sqlite3
import subprocess
import threading
import time
from contextlib import closing, contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from queue import Empty, Queue

MODEL = "acpcfixture/fixture-model"
ALPHA_MODEL = "alpha/fixture-reasoner"
BETA_MODEL = "beta/gpt-5-fixture"
EXPECTED_MODELS = {
    "alpha/fixture-static",
    "alpha/fixture-fast",
    "alpha/fixture-reasoner",
    "beta/beta-static",
    "beta/beta-vision",
    "beta/gpt-5-fixture",
}


def json_response(handler, body, content_type="application/json"):
    payload = body if isinstance(body, bytes) else json.dumps(body).encode()
    handler.send_response(200)
    handler.send_header("Content-Type", content_type)
    handler.send_header("Content-Length", str(len(payload)))
    handler.end_headers()
    handler.wfile.write(payload)


def stream_text(text):
    chunks = [
        {"choices": [{"delta": {"content": text}, "finish_reason": None}]},
        {"choices": [{"delta": {}, "finish_reason": "stop"}],
         "usage": {"prompt_tokens": 10, "completion_tokens": 4}},
    ]
    return ("".join(f"data: {json.dumps(chunk)}\n\n" for chunk in chunks) + "data: [DONE]\n\n").encode()


def catalog_entries(provider):
    if provider == "alpha":
        return [
            {"id": "fixture-fast", "name": "Fixture Fast", "context_length": 32768,
             "supported_parameters": []},
            {"id": "fixture-reasoner", "name": "Fixture Reasoner", "context_length": 128000,
             "supported_parameters": ["reasoning"]},
        ]
    return [
        {"id": "beta-vision", "name": "Beta Vision", "context_length": 65536,
         "supported_parameters": []},
        {"id": "gpt-5-fixture", "name": "Beta GPT-5", "context_length": 256000,
         "supported_parameters": ["reasoning_effort"]},
    ]


class CatalogProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        parts = self.path.strip("/").split("/")
        if len(parts) == 2 and parts[0] in ("alpha", "beta") and parts[1] == "models":
            with self.server.lock:
                self.server.catalog_requests.append(self.path)
            json_response(self, {"data": catalog_entries(parts[0])})
            return
        with self.server.lock:
            self.server.errors.append(f"unexpected catalog GET {self.path}")
        self.send_error(404)

    def do_POST(self):
        parts = self.path.strip("/").split("/")
        if len(parts) != 3 or parts[0] not in ("alpha", "beta") or parts[1:] != ["chat", "completions"]:
            with self.server.lock:
                self.server.errors.append(f"unexpected catalog POST {self.path}")
            self.send_error(404)
            return
        try:
            payload = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        except (ValueError, UnicodeError):
            with self.server.lock:
                self.server.errors.append("catalog provider received invalid JSON")
            self.send_error(400)
            return
        with self.server.lock:
            self.server.completion_requests.append({"path": self.path, "payload": payload})
        text = f"fixture {parts[0]} {payload.get('model', 'unknown')} reply"
        if payload.get("stream"):
            json_response(self, stream_text(text), "text/event-stream")
            return
        json_response(self, {
            "choices": [{
                "message": {"role": "assistant", "content": text},
                "finish_reason": "stop",
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 4},
        })


@contextmanager
def catalog_server():
    server = ThreadingHTTPServer(("127.0.0.1", 0), CatalogProvider)
    server.catalog_requests = []
    server.completion_requests = []
    server.errors = []
    server.lock = threading.Lock()
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()
        thread.join(5)


def install_catalog_providers(lh, root, workspace, env, port):
    for provider, static_model in (("alpha", "fixture-static"), ("beta", "beta-static")):
        extension = root / f"{provider}-provider"
        extension.mkdir()
        (extension / "main.lua").write_text("", encoding="ascii")
        base = f"http://127.0.0.1:{port}/{provider}"
        (extension / "extension.toml").write_text(f'''name = "{provider}fixture"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "{provider}"
base_url = "{base}"
catalog_url = "{base}/models"
catalog_reader = "openai-list"
format = "chat-completions"

[provider.auth]
kind = "none"

[[provider.models]]
id = "{static_model}"
context_window = 32768
input_image = false
''', encoding="ascii")
        completed = subprocess.run([str(lh), "install", str(extension)], cwd=workspace, env=env,
                                   capture_output=True, text=True, timeout=20)
        if completed.returncode != 0:
            raise AssertionError((provider, completed.returncode, completed.stdout, completed.stderr))


class AcpClient:
    def __init__(self, lh, workspace, env):
        self.child = subprocess.Popen([str(lh), "acp"], cwd=workspace, env=env,
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      text=True, encoding="utf-8")
        self.replies = Queue()
        self.notifications = []
        self.next_id = 0
        self.reader = threading.Thread(target=self.read_replies, daemon=True)
        self.reader.start()

    def read_replies(self):
        try:
            for line in self.child.stdout:
                self.replies.put(json.loads(line))
        finally:
            self.replies.put(None)

    def call(self, method, params, timeout=8):
        self.next_id += 1
        request_id = self.next_id
        self.child.stdin.write(json.dumps({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}) + "\n")
        self.child.stdin.flush()
        deadline = time.monotonic() + timeout
        while True:
            try:
                message = self.replies.get(timeout=max(0.0, deadline - time.monotonic()))
            except Empty:
                raise AssertionError(f"lh {method} did not reply")
            if message is None:
                raise AssertionError(f"lh {method} closed before replying")
            if isinstance(message, dict) and "method" not in message and message.get("id") == request_id:
                if not isinstance(message.get("result"), dict):
                    raise AssertionError(f"lh {method} did not return a result: {message.get('error')!r}")
                return message["result"]
            self.notifications.append(message)

    def wait_notification(self, predicate, timeout=8):
        deadline = time.monotonic() + timeout
        while True:
            found = next((message for message in self.notifications if predicate(message)), None)
            if found is not None:
                return found
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise AssertionError(f"timed out waiting for lh notification: {self.notifications!r}")
            try:
                message = self.replies.get(timeout=remaining)
            except Empty:
                continue
            if message is None:
                raise AssertionError("lh closed before the expected notification")
            self.notifications.append(message)

    def initialize_v2(self):
        result = self.call("initialize", {"protocolVersion": 2, "info": {"name": "acpc", "version": "0"},
                                          "capabilities": {}, "clientCapabilities": {}})
        if result.get("protocolVersion") != 2:
            raise AssertionError("lh initialize did not negotiate protocol version 2")
        return result

    def close(self):
        try:
            self.child.stdin.close()
        except (BrokenPipeError, ValueError):
            pass
        try:
            self.child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.child.kill()
            self.child.wait(timeout=5)
            raise
        if self.child.returncode != 0:
            raise AssertionError(f"lh acp exited with status {self.child.returncode}")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def configure_model(lh, workspace, env, model=MODEL):
    with AcpClient(lh, workspace, env) as client:
        client.initialize_v2()
        created = client.call("session/new", {"cwd": str(workspace), "mcpServers": []})
        client.call("session/set_config_option", {"sessionId": created["sessionId"], "configId": "mode",
                                                  "type": "id", "value": "manual"})
    path = workspace / ".agents" / "config.db"
    if not path.exists():
        raise AssertionError("lh setup did not initialize the workspace configuration database")
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True)) as db, db:
        seed = db.execute("SELECT * FROM configuration WHERE key = ?", ("approval.mode",)).fetchone()
        if seed is None or len(seed) != 3:
            raise AssertionError(f"lh configuration layout mismatch: {seed!r}")
        db.execute("INSERT INTO configuration VALUES (?, ?, ?)", ("model", model, seed[2]))


def find_config_option(options, config_id):
    return next((option for option in options if option.get("configId") == config_id or option.get("id") == config_id), None)


def select_values(option):
    values = []
    for entry in option.get("options") or []:
        if isinstance(entry.get("value"), str):
            values.append(entry["value"])
        for nested in entry.get("options") or []:
            if isinstance(nested.get("value"), str):
                values.append(nested["value"])
    return values


def update_options(message):
    return (((message.get("params") or {}).get("update") or {}).get("configOptions")) or []


def assert_thought_values(options, expected):
    thought = find_config_option(options, "thought_level")
    if thought is None:
        raise AssertionError(f"thought_level option missing: {options!r}")
    values = select_values(thought)
    if values != expected:
        raise AssertionError(f"thought_level values mismatch: {values!r}")


def probe_released_lh_catalog(lh, workspace, env):
    with AcpClient(lh, workspace, env) as client:
        client.initialize_v2()
        created = client.call("session/new", {"cwd": str(workspace), "mcpServers": []})
        session_id = created["sessionId"]
        options = created.get("configOptions") or []
        model = find_config_option(options, "model")
        values = select_values(model or {})
        if not EXPECTED_MODELS.issubset(set(values)):
            update = client.wait_notification(
                lambda message: (message.get("params") or {}).get("update", {}).get("sessionUpdate") == "config_option_update"
                and EXPECTED_MODELS.issubset(set(select_values(find_config_option(update_options(message), "model") or {})))
            )
            options = update_options(update)
        model = find_config_option(options, "model")
        values = select_values(model or {})
        missing = EXPECTED_MODELS - set(values)
        duplicates = sorted(value for value in EXPECTED_MODELS if values.count(value) != 1)
        if missing or duplicates:
            raise AssertionError(f"lh model catalog mismatch, missing={missing!r} duplicates={duplicates!r} values={values!r}")
        if model.get("currentValue") != ALPHA_MODEL:
            raise AssertionError(f"lh current model mismatch: {model!r}")
        assert_thought_values(options, ["off", "low", "medium", "high"])

        switched = client.call("session/set_config_option", {"sessionId": session_id, "configId": "model",
                                                             "type": "id", "value": BETA_MODEL})
        options = switched.get("configOptions") or []
        model = find_config_option(options, "model")
        if (model or {}).get("currentValue") != BETA_MODEL:
            raise AssertionError(f"cross-provider model switch mismatch: {model!r}")
        assert_thought_values(options, ["off", "low", "medium", "high", "xhigh"])

        plain = client.call("session/set_config_option", {"sessionId": session_id, "configId": "model",
                                                          "type": "id", "value": "alpha/fixture-fast"})
        options = plain.get("configOptions") or []
        if find_config_option(options, "thought_level") is not None:
            raise AssertionError(f"non-reasoning model still advertised thought_level: {options!r}")

        restored = client.call("session/set_config_option", {"sessionId": session_id, "configId": "model",
                                                             "type": "id", "value": ALPHA_MODEL})
        assert_thought_values(restored.get("configOptions") or [], ["off", "low", "medium", "high"])
