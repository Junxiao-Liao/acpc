import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from websockets.sync.server import serve

ROOT = Path(__file__).resolve().parents[1]
TOKEN = "test-fixture"
AUTHORIZATION = "Bearer " + TOKEN
CONNECTION_ID = "fixture-connection"
SESSION_ID = "fixture-session"
REMOTE_CWD = "/remote/only"
OUTPUT = "remote hello"


def response(request, result):
    return {"jsonrpc": "2.0", "id": request.get("id"), "result": result}


def session_update(update):
    return {
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {"sessionId": SESSION_ID, "update": update},
    }


def reply(request):
    method = request.get("method")
    if method == "initialize":
        return [
            response(
                request,
                {
                    "protocolVersion": 1,
                    "agentInfo": {"name": "remote-fixture", "version": "0"},
                    "agentCapabilities": {},
                },
            )
        ]
    if method == "session/new":
        return [response(request, {"sessionId": SESSION_ID})]
    if method == "session/prompt":
        return [
            session_update(
                {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": OUTPUT},
                }
            ),
            response(request, {"stopReason": "end_turn"}),
        ]
    return []


def validate_request(request, errors):
    method = request.get("method")
    params = request.get("params") or {}
    if method == "initialize":
        info = params.get("info")
        checks = [
            (params.get("protocolVersion") == 2, "hybrid initialize version missing"),
            (isinstance(info, dict), "v2 info shape missing"),
            (isinstance(params.get("capabilities"), dict), "v2 capabilities missing"),
            (params.get("clientInfo") == info, "legacy client info mismatch"),
            (
                isinstance(params.get("clientCapabilities"), dict),
                "legacy client capabilities missing",
            ),
        ]
    elif method == "session/new":
        checks = [
            (params.get("cwd") == REMOTE_CWD, "remote cwd was not used"),
            (params.get("mcpServers") == [], "mcpServers was not empty"),
        ]
    elif method == "session/prompt":
        checks = [
            (params.get("sessionId") == SESSION_ID, "wrong session id"),
            (
                params.get("prompt") == [{"type": "text", "text": "hello"}],
                "prompt shape mismatch",
            ),
        ]
    else:
        checks = []
    for condition, message in checks:
        if not condition and message not in errors:
            errors.append(message)


class FixtureHttpServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), FixtureHttpHandler)
        self.port = self.server_address[1]
        self.connection_queue = queue.Queue()
        self.session_queue = queue.Queue()
        self.errors = []
        self.stopping = threading.Event()
        self.thread = threading.Thread(target=self.serve_forever, daemon=True)
        self.thread.start()


class FixtureHttpHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        pass

    def note(self, condition, message):
        if not condition and message not in self.server.errors:
            self.server.errors.append(message)

    def valid_authenticated_headers(self):
        self.note(
            self.headers.get("Authorization") == AUTHORIZATION,
            "HTTP authorization header mismatch",
        )
        self.note(
            self.headers.get("Acp-Connection-Id") == CONNECTION_ID,
            "HTTP connection header mismatch",
        )
        self.note(
            "affinity=fixture" in (self.headers.get("Cookie") or ""),
            "HTTP affinity cookie missing",
        )

    def write_json(self, status, payload, extra_headers=None):
        body = json.dumps(payload, separators=(",", ":")).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for name, value in (extra_headers or {}).items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()

    def write_empty(self, status):
        self.send_response(status)
        self.send_header("Content-Length", "0")
        self.end_headers()
        self.wfile.flush()

    def do_POST(self):
        try:
            length = int(self.headers.get("Content-Length") or "0")
            request = json.loads(self.rfile.read(length).decode())
        except (ValueError, json.JSONDecodeError):
            self.server.errors.append("HTTP request was malformed")
            self.write_empty(400)
            return

        validate_request(request, self.server.errors)
        if request.get("method") == "initialize":
            self.note(
                self.headers.get("Authorization") == AUTHORIZATION,
                "HTTP initialize authorization header mismatch",
            )
            messages = reply(request)
            self.write_json(
                200,
                messages[0],
                {
                    "Acp-Connection-Id": CONNECTION_ID,
                    "Set-Cookie": "affinity=fixture; Path=/",
                },
            )
            return

        self.valid_authenticated_headers()
        if request.get("method") == "session/prompt":
            self.note(
                self.headers.get("Acp-Session-Id") == SESSION_ID,
                "HTTP prompt session header mismatch",
            )
        self.write_empty(202)
        target = (
            self.server.session_queue
            if request.get("method") == "session/prompt"
            else self.server.connection_queue
        )
        for message in reply(request):
            target.put(message)

    def do_GET(self):
        self.valid_authenticated_headers()
        session_header = self.headers.get("Acp-Session-Id")
        if session_header is not None:
            self.note(session_header == SESSION_ID, "HTTP session header mismatch")
        events = (
            self.server.session_queue if session_header is not None else self.server.connection_queue
        )
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        self.wfile.flush()
        while not self.server.stopping.is_set():
            try:
                message = events.get(timeout=0.1)
            except queue.Empty:
                continue
            data = json.dumps(message, separators=(",", ":"))
            try:
                self.wfile.write(f"event: message\ndata: {data}\n\n".encode())
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                return

    def do_DELETE(self):
        self.valid_authenticated_headers()
        self.write_empty(202)


class FixtureWebSocketServer:
    def __init__(self):
        self.errors = []
        self.server = serve(self.handle, "127.0.0.1", 0)
        self.port = self.server.socket.getsockname()[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def handle(self, connection):
        headers = connection.request.headers
        if headers.get("Authorization") != AUTHORIZATION:
            self.errors.append("WebSocket authorization header mismatch")
        try:
            for text in connection:
                try:
                    request = json.loads(text)
                except json.JSONDecodeError:
                    self.errors.append("WebSocket request was malformed")
                    continue
                validate_request(request, self.errors)
                for message in reply(request):
                    connection.send(json.dumps(message, separators=(",", ":")))
        except Exception:
            return

    def close(self):
        self.server.shutdown()


def executable_path():
    suffix = ".exe" if os.name == "nt" else ""
    return ROOT / "target" / "debug" / ("acpc" + suffix)


def run_cli(endpoint):
    with tempfile.TemporaryDirectory() as temporary:
        registry_path = Path(temporary) / "registry.json"
        registry = {
            "harnesses": {
                "fixture": {
                    "transport": "remote",
                    "endpoint": endpoint,
                    "cwd": REMOTE_CWD,
                    "bearer_token": TOKEN,
                }
            }
        }
        registry_path.write_text(json.dumps(registry), encoding="utf-8")
        data_dir = Path(temporary) / "data"
        environment = os.environ.copy()
        environment.pop("HTTP_PROXY", None)
        environment.pop("HTTPS_PROXY", None)
        environment.pop("ALL_PROXY", None)
        environment.pop("http_proxy", None)
        environment.pop("https_proxy", None)
        environment.pop("all_proxy", None)
        return subprocess.run(
            [
                str(executable_path()),
                "--registry",
                str(registry_path),
                "--harness",
                "fixture",
                "--prompt",
                "hello",
                "--data-dir",
                str(data_dir),
            ],
            capture_output=True,
            text=True,
            env=environment,
            timeout=20,
        )


def assert_success(completed, errors, transport):
    if completed.returncode != 0:
        raise AssertionError(
            f"{transport} acpc failed: rc={completed.returncode}\n"
            f"stderr={completed.stderr}\nfixture={errors}"
        )
    if completed.stdout != OUTPUT:
        raise AssertionError(
            f"{transport} unexpected stdout: {completed.stdout!r}\nfixture={errors}"
        )
    if TOKEN in completed.stderr:
        raise AssertionError(f"{transport} stderr exposed the bearer token")
    if errors:
        raise AssertionError(f"{transport} fixture diagnostics: {errors}")


def assert_plaintext_refused():
    completed = run_cli("http://example.com/acp")
    if completed.returncode == 0:
        raise AssertionError("plaintext remote endpoint unexpectedly succeeded")
    if "plaintext ACP endpoint requires a loopback host" not in completed.stderr:
        raise AssertionError(f"plaintext refusal missing: {completed.stderr!r}")
    if TOKEN in completed.stderr:
        raise AssertionError("plaintext refusal exposed the bearer token")


def main():
    http_server = FixtureHttpServer()
    try:
        completed = run_cli(f"http://127.0.0.1:{http_server.port}/acp")
        http_server.stopping.set()
        assert_success(completed, http_server.errors, "HTTP")
    finally:
        http_server.stopping.set()
        http_server.shutdown()
        http_server.server_close()

    websocket_server = FixtureWebSocketServer()
    try:
        completed = run_cli(f"ws://127.0.0.1:{websocket_server.port}/acp")
        assert_success(completed, websocket_server.errors, "WebSocket")
    finally:
        websocket_server.close()

    assert_plaintext_refused()


if __name__ == "__main__":
    main()
