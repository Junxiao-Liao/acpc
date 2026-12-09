import base64
from contextlib import contextmanager
import http.client
import json
import os
import queue
import re
import select
import signal
import socket
import ssl
import subprocess
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PUBLIC_ORIGIN = "https://acpc.example.test"
HOST = "acpc.example.test"
SMTP_USERNAME = "fixture-user"
SMTP_PASSWORD = "fixture-password"
ALLOWED = {
    "allowed@example.test",
    "second@example.test",
    "race@example.test",
    "capped@example.test",
}


class FakeSmtp:
    def __init__(self, certificate, key):
        self.deliveries = queue.Queue()
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.context.load_cert_chain(certificate, key)
        self.listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen()
        self.port = self.listener.getsockname()[1]
        self.stopping = threading.Event()
        self.thread = threading.Thread(target=self.accept_loop, daemon=True)

    def start(self):
        self.thread.start()

    def accept_loop(self):
        while not self.stopping.is_set():
            try:
                connection, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self.handle, args=(connection,), daemon=True).start()

    def handle(self, raw):
        try:
            with self.context.wrap_socket(raw, server_side=True) as connection:
                connection.settimeout(10)
                lines = connection.makefile("rb")

                def send(text):
                    connection.sendall(text.encode("ascii") + b"\r\n")

                def read_line():
                    line = lines.readline()
                    if not line:
                        raise EOFError
                    return line.decode("utf-8", errors="replace").rstrip("\r\n")

                send("220 localhost test service")
                recipient = None
                authenticated = None
                while True:
                    line = read_line()
                    upper = line.upper()
                    if upper.startswith("EHLO") or upper.startswith("HELO"):
                        send("250-localhost")
                        send("250-AUTH PLAIN")
                        send("250 8BITMIME")
                    elif upper.startswith("AUTH PLAIN"):
                        parts = line.split(" ", 2)
                        if len(parts) == 3:
                            payload = parts[2]
                        else:
                            send("334 ")
                            payload = read_line()
                        try:
                            decoded = base64.b64decode(payload).decode("utf-8")
                            pieces = decoded.split("\x00")
                            username = pieces[-2] if len(pieces) >= 2 else ""
                            password = pieces[-1] if len(pieces) >= 1 else ""
                        except Exception:
                            username = ""
                            password = ""
                        if username == SMTP_USERNAME and password == SMTP_PASSWORD:
                            authenticated = username
                            send("235 authentication successful")
                        else:
                            send("535 authentication rejected")
                    elif upper.startswith("MAIL FROM:"):
                        send("250 accepted")
                    elif upper.startswith("RCPT TO:"):
                        match = re.search(r"<([^>]+)>", line)
                        recipient = match.group(1) if match else line.split(":", 1)[1].strip()
                        send("250 accepted")
                    elif upper == "DATA":
                        send("354 end with termination sequence")
                        data = []
                        while True:
                            data_line = read_line()
                            if data_line == ".":
                                break
                            data.append(data_line)
                        send("250 accepted")
                        self.deliveries.put(
                            {
                                "recipient": recipient,
                                "authenticated": authenticated,
                                "data": "\n".join(data),
                            }
                        )
                    elif upper == "RSET":
                        recipient = None
                        send("250 accepted")
                    elif upper == "NOOP":
                        send("250 accepted")
                    elif upper == "QUIT":
                        send("221 closing")
                        return
                    else:
                        send("502 unsupported")
        except (EOFError, OSError, ssl.SSLError, TimeoutError):
            pass

    def stop(self):
        self.stopping.set()
        try:
            self.listener.close()
        except OSError:
            pass
        self.thread.join(timeout=2)


def openssl(arguments):
    subprocess.run(
        ["openssl", *arguments],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def make_certificates(root):
    ca_key = root / "ca-key.pem"
    ca_certificate = root / "ca.pem"
    leaf_key = root / "leaf-key.pem"
    leaf_request = root / "leaf.csr"
    leaf_certificate = root / "leaf.pem"
    leaf_extensions = root / "leaf.ext"
    openssl([
        "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=ACPC fixture CA", "-addext", "basicConstraints=critical,CA:TRUE",
        "-keyout", str(ca_key), "-out", str(ca_certificate),
    ])
    openssl([
        "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
        "-keyout", str(leaf_key), "-out", str(leaf_request),
    ])
    leaf_extensions.write_text(
        "subjectAltName=DNS:localhost\nbasicConstraints=critical,CA:FALSE\n",
        encoding="ascii",
    )
    openssl([
        "x509", "-req", "-in", str(leaf_request), "-CA", str(ca_certificate),
        "-CAkey", str(ca_key), "-set_serial", "1", "-days", "1",
        "-out", str(leaf_certificate), "-extfile", str(leaf_extensions),
    ])
    return ca_certificate, leaf_certificate, leaf_key


def read_stdout_line(process):
    deadline = time.monotonic() + 10
    fd = process.stdout.fileno()
    while time.monotonic() < deadline:
        ready, _, _ = select.select([fd], [], [], deadline - time.monotonic())
        if not ready:
            break
        return process.stdout.readline().decode("utf-8")
    raise AssertionError("timed out waiting for host listener line")


def request(port, method, path, body=None, headers=None, *, timeout=10):
    request_headers = {"Host": HOST}
    encoded = None
    if body is not None:
        encoded = json.dumps(body, separators=(",", ":"))
        request_headers["Content-Type"] = "application/json"
    if headers:
        request_headers.update(headers)
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        connection.request(method, path, body=encoded, headers=request_headers)
        response = connection.getresponse()
        payload = response.read()
        result_headers = {name.lower(): value for name, value in response.getheaders()}
        try:
            parsed = json.loads(payload) if payload else None
        except Exception:
            parsed = payload.decode("utf-8", errors="replace")
        return response.status, parsed, result_headers
    finally:
        connection.close()


def request_otp(port, email, headers=None):
    status, body, _ = request(
        port,
        "POST",
        "/api/auth/otp/request",
        {"email": email},
        headers,
    )
    assert (status, body) == (202, {"status": "accepted"})


def verify_otp(port, email, code, headers=None):
    return request(
        port,
        "POST",
        "/api/auth/otp/verify",
        {"email": email, "code": code},
        headers,
    )


def wait_delivery(smtp, timeout=10):
    try:
        return smtp.deliveries.get(timeout=timeout)
    except queue.Empty:
        raise AssertionError("timed out waiting for SMTP delivery")


def extract_code(delivery):
    match = re.search(r"\b(\d{6})\b", delivery["data"])
    if not match:
        raise AssertionError("SMTP delivery did not contain a six digit code")
    return match.group(1)


def assert_cookie_flags(cookie, max_age):
    assert cookie.startswith("__Host-acpc=")
    parts = [part.strip() for part in cookie.split(";")]
    assert "Path=/" in parts
    assert "Secure" in parts
    assert "HttpOnly" in parts
    assert "SameSite=Lax" in parts
    assert "Max-Age=" + str(max_age) in parts


def concurrent_verify(port, email, code):
    barrier = threading.Barrier(3)
    outcomes = []
    outcomes_lock = threading.Lock()

    def worker():
        barrier.wait()
        try:
            status, body, _ = verify_otp(port, email, code, {"Origin": PUBLIC_ORIGIN})
            outcome = (status, body)
        except Exception:
            outcome = (0, None)
        with outcomes_lock:
            outcomes.append(outcome)

    threads = [threading.Thread(target=worker) for _ in range(2)]
    for thread in threads:
        thread.start()
    barrier.wait()
    for thread in threads:
        thread.join(timeout=10)
    assert len(outcomes) == 2
    statuses = [status for status, _ in outcomes]
    assert statuses.count(200) == 1
    assert statuses.count(401) == 1


@contextmanager
def auth_fixture(catalog=False):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        ca_certificate, leaf_certificate, leaf_key = make_certificates(root)
        smtp = FakeSmtp(leaf_certificate, leaf_key)
        smtp.start()
        try:
            signing_env = "ACPC_TEST_SIGNING_KEY"
            username_env = "ACPC_TEST_SMTP_USERNAME"
            password_env = "ACPC_TEST_SMTP_PASSWORD"
            environment = os.environ.copy()
            environment[signing_env] = os.urandom(32).hex()
            environment[username_env] = SMTP_USERNAME
            environment[password_env] = SMTP_PASSWORD
            cloud_database = root / "cloud.sqlite3"
            config = {
                "public_origin": PUBLIC_ORIGIN,
                "allowlist": [
                    "Allowed@Example.TEST",
                    "second@example.test",
                    "race@example.test",
                    "capped@example.test",
                ],
                "signing_key_env": signing_env,
                "sender": "otp@example.test",
                "cloud_database": str(cloud_database) if catalog else None,
                "delivery": {
                    "kind": "smtp",
                    "hostname": "localhost",
                    "port": smtp.port,
                    "username_env": username_env,
                    "password_env": password_env,
                    "ca_certificate": str(ca_certificate),
                },
            }
            config_path = root / "auth.json"
            config_path.write_text(json.dumps(config), encoding="utf-8")
            command = [
                str(ROOT / "target" / "debug" / "acpc-host"),
                "--auth-config",
                str(config_path),
                "--port",
                "0",
            ]
            yield root, smtp, command, environment
        finally:
            smtp.stop()


@contextmanager
def running_host(command, environment):
    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        start_new_session=True,
        env=environment,
    )
    try:
        line = read_stdout_line(process)
        prefix = "Listening: http://127.0.0.1:"
        if not line.startswith(prefix):
            raise AssertionError("unexpected listener line")
        yield int(line.strip().removeprefix(prefix))
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGTERM)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=5)
        process.stdout.close()
        process.stderr.close()
        assert process.returncode in (0, -signal.SIGTERM, -signal.SIGKILL), "host process failed"


def auth_case():
    with auth_fixture() as (root, smtp, command, environment):
        with running_host(command, environment) as port:
            browser = {"Origin": PUBLIC_ORIGIN}
            request_otp(port, " Allowed@Example.TEST ", browser)
            request_otp(port, "unknown@example.test", browser)
            request_otp(port, "not-an-email", browser)
            first_delivery = wait_delivery(smtp)
            assert first_delivery["recipient"] == "allowed@example.test"
            assert first_delivery["authenticated"] == SMTP_USERNAME
            first_code = extract_code(first_delivery)

            request_otp(port, "allowed@example.test", browser)
            try:
                smtp.deliveries.get(timeout=1)
                raise AssertionError("immediate resend produced another delivery")
            except queue.Empty:
                pass

            wrong_code = "000000" if first_code != "000000" else "000001"
            status, _, _ = verify_otp(port, "allowed@example.test", wrong_code, browser)
            assert status == 401
            browser_native = {
                "Origin": PUBLIC_ORIGIN,
                "X-ACPC-Client": "native",
            }
            status, body, headers = verify_otp(
                port,
                "allowed@example.test",
                first_code,
                browser_native,
            )
            assert status == 200
            assert body == {"email": "allowed@example.test"}
            cookie = headers.get("set-cookie", "")
            assert_cookie_flags(cookie, 900)
            cookie_value = cookie.split(";", 1)[0].split("=", 1)[1]

            status, _, _ = verify_otp(port, "allowed@example.test", first_code, browser)
            assert status == 401

            cookie_header = {
                "Cookie": "__Host-acpc=" + cookie_value,
                "Origin": PUBLIC_ORIGIN,
            }
            status, body, _ = request(port, "GET", "/api/auth/session", headers=cookie_header)
            assert (status, body) == (200, {"email": "allowed@example.test"})
            conflicting = dict(cookie_header)
            conflicting["Authorization"] = "Bearer invalid"
            status, _, _ = request(port, "GET", "/api/auth/session", headers=conflicting)
            assert status == 401
            status, body, headers = request(port, "POST", "/api/auth/logout", headers=cookie_header)
            assert status == 204
            assert_cookie_flags(headers.get("set-cookie", ""), 0)
            status, _, _ = request(port, "GET", "/api/auth/session", headers=cookie_header)
            assert status == 401

            request_otp(port, "second@example.test")
            second_delivery = wait_delivery(smtp)
            assert second_delivery["recipient"] == "second@example.test"
            second_code = extract_code(second_delivery)
            status, body, headers = verify_otp(
                port,
                "second@example.test",
                second_code,
                {"X-ACPC-Client": "native"},
            )
            assert status == 200
            assert body["email"] == "second@example.test"
            assert isinstance(body.get("token"), str) and body["token"]
            assert_cookie_flags(headers.get("set-cookie", ""), 900)
            token = body["token"]
            status, body, _ = request(
                port,
                "GET",
                "/api/auth/session",
                headers={"Authorization": "Bearer " + token},
            )
            assert (status, body) == (200, {"email": "second@example.test"})
            request_otp(port, "race@example.test")
            race_delivery = wait_delivery(smtp)
            assert race_delivery["recipient"] == "race@example.test"
            concurrent_verify(port, "race@example.test", extract_code(race_delivery))

            request_otp(port, "capped@example.test")
            capped_delivery = wait_delivery(smtp)
            assert capped_delivery["recipient"] == "capped@example.test"
            capped_code = extract_code(capped_delivery)
            wrong_capped = "000000" if capped_code != "000000" else "000001"
            for _ in range(5):
                status, _, _ = verify_otp(port, "capped@example.test", wrong_capped, browser)
                assert status == 401
            status, _, _ = verify_otp(port, "capped@example.test", capped_code, browser)
            assert status == 401

            status, _, _ = request_otp_prevalidate(port)
            assert status == 403
            hostile = {"Host": "localhost:" + str(port)}
            status, _, _ = request(port, "GET", "/api/auth/session", headers=hostile)
            assert status == 400
            status, _, _ = request(
                port,
                "POST",
                "/api/sessions",
                {"harness": "none", "workspace": "."},
            )
            assert status == 404

            remaining = []
            while True:
                try:
                    remaining.append(smtp.deliveries.get_nowait())
                except queue.Empty:
                    break
            recipients = [item["recipient"] for item in remaining]
            assert "unknown@example.test" not in recipients
            assert all(item in ALLOWED for item in recipients)
            expected_files = {
                "ca-key.pem",
                "ca.pem",
                "leaf-key.pem",
                "leaf.csr",
                "leaf.pem",
                "leaf.ext",
                "auth.json",
            }
            unexpected = [path.name for path in root.iterdir() if path.name not in expected_files]
            assert unexpected == []


def native_auth(port, smtp, email):
    request_otp(port, email)
    delivery = wait_delivery(smtp)
    assert delivery["recipient"] == email
    status, body, _ = verify_otp(port, email, extract_code(delivery), {"X-ACPC-Client": "native"})
    assert status == 200 and body["email"] == email
    return {"Authorization": "Bearer " + body["token"]}


def assert_catalog(port, credentials, project, chat):
    assert request(port, "GET", "/api/cloud/projects", headers=credentials)[:2] == (200, [project])
    assert request(port, "GET", "/api/cloud/chats", headers=credentials)[:2] == (200, [chat])


def catalog_pages(port, path, credentials, expected):
    ordered = sorted(expected, key=lambda item: (item["created_at_ms"], item["id"]), reverse=True)
    status, body, _ = request(port, "GET", path, headers=credentials)
    assert (status, body) == (200, ordered)
    cursor = None
    for index in range(len(ordered) + 1):
        if cursor is None:
            page_path = path + "?limit=1"
        else:
            page_path = path + "?limit=1&before=" + str(cursor["created_at_ms"]) + ":" + cursor["id"]
        status, page, _ = request(port, "GET", page_path, headers=credentials)
        assert (status, page) == (200, ordered[index:index + 1])
        if page:
            cursor = page[-1]


def catalog_subset(ordered, created_at_ms, item_id):
    return [
        item
        for item in ordered
        if item["created_at_ms"] < created_at_ms or (item["created_at_ms"] == created_at_ms and item["id"] < item_id)
    ]


CHANGE_PATH = "/api/cloud/catalog/changes"

@contextmanager
def open_catalog_changes(port, credentials):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("GET", CHANGE_PATH, headers={"Host": HOST, **credentials})
        with connection.getresponse() as response:
            assert response.status == 200, response.status
            assert response.getheader("Cache-Control") == "no-store"
            assert response.getheader("Content-Type", "").startswith("text/event-stream")
            yield response
    finally:
        connection.close()

def expect_catalog_change(response):
    assert response.readline() == b"event: catalog_changed\n"
    assert response.readline() == b"data: {}\n"
    assert response.readline() == b"\n"

def no_pending_bytes(response):
    return select.select([response.fileno()], [], [], 0.25)[0] == []

def check_catalog_changes(port, first, second, first_projects, first_chats, second_projects):
    projects = "/api/cloud/projects"
    chats = "/api/cloud/chats"
    assert request(port, "GET", CHANGE_PATH)[0] == 401
    assert request(port, "GET", CHANGE_PATH, headers={**first, "Origin": "https://invalid.test"})[0] == 403
    with open_catalog_changes(port, first) as first_feed, open_catalog_changes(port, second) as second_feed:
        expect_catalog_change(first_feed)
        expect_catalog_change(second_feed)
        status, project, _ = request(port, "POST", projects, {"title": "streamed project"}, first)
        assert status == 201, status
        first_projects.append(project)
        expect_catalog_change(first_feed)
        status, chat, _ = request(port, "POST", chats, {"title": "streamed chat"}, first)
        assert status == 201, status
        first_chats.append(chat)
        expect_catalog_change(first_feed)
        status, body, _ = request(port, "POST", projects, {"title": ""}, second)
        assert status == 400, (status, body)
        assert no_pending_bytes(second_feed), "foreign or failed write reached second feed"
        status, second_project, _ = request(port, "POST", projects, {"title": "second streamed project"}, second)
        assert status == 201, status
        second_projects.append(second_project)
        expect_catalog_change(second_feed)
        assert no_pending_bytes(first_feed), "foreign write reached first feed"
        status, _, _ = request(port, "POST", "/api/auth/logout", headers=second)
        assert status == 204, status
        assert second_feed.read(1) == b"", "revoked second stream did not close"
        status, _, _ = request(port, "POST", "/api/auth/logout", headers=first)
        assert status == 204, status
        assert first_feed.read(1) == b"", "revoked first stream did not close"


def cloud_case():
    with auth_fixture(catalog=True) as (root, smtp, command, environment):
        with running_host(command, environment) as port:
            assert request(port, "GET", "/api/cloud/projects")[0] == 401
            first = native_auth(port, smtp, "allowed@example.test")
            second = native_auth(port, smtp, "second@example.test")
            projects = "/api/cloud/projects"
            chats = "/api/cloud/chats"
            instructions = "First line\nSecond line"
            status, project, _ = request(port, "POST", projects, {"title": " First project ", "instructions": instructions}, first)
            assert status == 201 and project["title"] == "First project" and project["instructions"] == instructions
            status, chat, _ = request(port, "POST", chats, {"title": "linked chat", "project_id": project["id"]}, first)
            assert status == 201 and chat["project_id"] == project["id"]
            assert request(port, "GET", projects, headers=second)[:2] == (200, [])
            assert request(port, "GET", chats, headers=second)[:2] == (200, [])
            status, second_project, _ = request(port, "POST", projects, {"title": "Second project"}, second)
            assert status == 201
            status, second_chat, _ = request(port, "POST", chats, {"title": "standalone chat"}, second)
            assert status == 201 and second_chat["project_id"] is None
            foreign = request(port, "POST", chats, {"title": "foreign", "project_id": project["id"]}, second)
            missing = request(port, "POST", chats, {"title": "unknown", "project_id": "00000000-0000-0000-0000-000000000000"}, second)
            assert foreign[:2] == missing[:2] == (404, "cloud project not found")
            assert request(port, "POST", chats, {"title": "secret", "kind": "secret"}, second)[0] == 400
            assert request(port, "POST", projects, {"title": "spoofed", "owner": "allowed@example.test"}, second)[0] == 400
            assert_catalog(port, first, project, chat)
            assert_catalog(port, second, second_project, second_chat)
            first_projects = [project]
            first_chats = [chat]
            for index in range(2):
                status, extra_project, _ = request(port, "POST", projects, {"title": "extra project " + str(index)}, first)
                assert status == 201
                first_projects.append(extra_project)
                status, extra_chat, _ = request(port, "POST", chats, {"title": "extra chat " + str(index)}, first)
                assert status == 201
                first_chats.append(extra_chat)
            catalog_pages(port, projects, first, first_projects)
            catalog_pages(port, chats, first, first_chats)
            for path in (projects, chats):
                for suffix in (
                    "?limit=0",
                    "?limit=101",
                    "?limit=oops",
                    "?before=-1:00000000-0000-0000-0000-000000000000",
                    "?before=0:nope",
                ):
                    status, body, _ = request(port, "GET", path + suffix, headers=first)
                    assert (status, body) == (400, "invalid catalog page")
                assert request(port, "GET", path + "?limit=oops")[0] == 401
            second_projects = [second_project]
            second_chats = [second_chat]
            check_catalog_changes(port, first, second, first_projects, first_chats, second_projects)
        assert (root / "cloud.sqlite3").is_file()
        assert not list(root.rglob("events.sqlite3"))
        with running_host(command, environment) as port:
            assert request(port, "GET", "/api/auth/session", headers=first)[0] == 401
            first = native_auth(port, smtp, "allowed@example.test")
            second = native_auth(port, smtp, "second@example.test")
            with open_catalog_changes(port, first) as reconnected:
                expect_catalog_change(reconnected)
            catalog_pages(port, projects, first, first_projects)
            catalog_pages(port, chats, first, first_chats)
            catalog_pages(port, projects, second, second_projects)
            catalog_pages(port, chats, second, second_chats)
            ordered_projects = sorted(first_projects, key=lambda item: (item["created_at_ms"], item["id"]), reverse=True)
            cursor = "?limit=100&before=" + str(second_project["created_at_ms"]) + ":" + second_project["id"]
            status, body, _ = request(port, "GET", projects + cursor, headers=first)
            assert (status, body) == (200, catalog_subset(ordered_projects, second_project["created_at_ms"], second_project["id"]))
            ordered_chats = sorted(first_chats, key=lambda item: (item["created_at_ms"], item["id"]), reverse=True)
            cursor = "?limit=100&before=" + str(second_chat["created_at_ms"]) + ":" + second_chat["id"]
            status, body, _ = request(port, "GET", chats + cursor, headers=first)
            assert (status, body) == (200, catalog_subset(ordered_chats, second_chat["created_at_ms"], second_chat["id"]))


def request_otp_prevalidate(port):
    return request(
        port,
        "POST",
        "/api/auth/otp/request",
        {"email": "second@example.test"},
        {"Origin": "https://invalid.test"},
    )


def main():
    auth_case()
    if os.environ.get("ACPC_TEST_CLOUD_CATALOG") == "1":
        cloud_case()
    print("auth ok")


if __name__ == "__main__":
    main()
