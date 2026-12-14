import asyncio
import base64
import http.client
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid

import websockets

import auth

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
PUBLIC_ORIGIN = "https://acpc.example.test"
AUTHORITY = "acpc.example.test"
TEST_P256_PRIV_HEX = "0000000000000000000000000000000000000000000000000000000000000001"
TEST_P256_PUB_BYTES = bytes.fromhex(
    "04"
    "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296"
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5"
)
TEST_P256_PUB_B64 = base64.urlsafe_b64encode(TEST_P256_PUB_BYTES).rstrip(b"=").decode("ascii")
TEST_AUTH_B64 = base64.urlsafe_b64encode(b"0123456789abcdef").rstrip(b"=").decode("ascii")


def host_binary():
    name = "acpc-host.exe" if os.name == "nt" else "acpc-host"
    return ROOT / "target" / "debug" / name


def http_json(port, method, path, body=None, headers=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    req_headers = dict(headers or {})
    payload = None
    if body is not None:
        payload = json.dumps(body, separators=(",", ":")).encode("utf-8")
        req_headers["Content-Type"] = "application/json"
    conn.request(method, path, body=payload, headers=req_headers)
    resp = conn.getresponse()
    raw = resp.read().decode("utf-8", errors="replace")
    conn.close()
    try:
        parsed = json.loads(raw) if raw else None
    except json.JSONDecodeError:
        parsed = raw
    return resp.status, parsed


def start_push_receiver():
    received = queue.Queue()

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            body = self.rfile.read(length)
            received.put(
                {
                    "auth": self.headers.get("Authorization", ""),
                    "encoding": self.headers.get("Content-Encoding", ""),
                    "body_len": len(body),
                }
            )
            self.send_response(201)
            self.end_headers()

        def log_message(self, format, *args):
            pass

    server = HTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, port, received


def start_smtp_sink():
    codes = queue.Queue()
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    sock.bind(("127.0.0.1", 0))
    sock.listen(8)
    port = sock.getsockname()[1]
    return sock, port, codes


from local_db import seed_harness


def check_local_login_models_and_skills():
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        workspace = base / "ws"
        workspace.mkdir()
        data_dir = base / "data"
        data_dir.mkdir()
        pty_script = ROOT / "checks" / "tui_pty.py"
        seed_harness(
            ROOT / "target" / "debug" / ("acpc.exe" if os.name == "nt" else "acpc"),
            data_dir,
            "demo",
            sys.executable,
            args=[str(pty_script), "--mock-agent"],
            env={"ACPC_PTY_ROLE": "single", "SECRET_TOKEN": "do-not-leak"},
            login_command=sys.executable,
            login_args=[str(pty_script), "--mock-login"],
            default=True,
        )
        token = "a" * 64
        proc = subprocess.Popen(
            [
                str(host_binary()),
                "--data-dir",
                str(data_dir),
                "--workspace-root",
                str(workspace),
                "--skills-dir",
                str(ROOT / "skills"),
                "--port",
                "0",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            proc.stdin.write(token + "\n")
            proc.stdin.flush()
            listening = proc.stdout.readline().strip()
            assert listening.startswith("Listening: http://127.0.0.1:"), listening
            port = int(listening.rsplit(":", 1)[1])
            headers = {"Authorization": f"Bearer {token}", "Host": f"127.0.0.1:{port}"}

            status, skills = http_json(port, "GET", "/api/skills", headers=headers)
            assert status == 200, (status, skills)
            names = [item["name"] for item in skills]
            assert "visualization" in names and "office-docs" in names, names

            status, login_start = http_json(port, "POST", "/api/harnesses/demo/login", headers=headers)
            assert status == 202, (status, login_start)
            attempt_id = login_start["attempt_id"]
            saw_done = False
            for _ in range(40):
                status, polled = http_json(
                    port, "GET", f"/api/harnesses/demo/login/{attempt_id}", headers=headers
                )
                assert status == 200, (status, polled)
                assert "do-not-leak" not in json.dumps(polled)
                if polled["status"]["state"] == "succeeded":
                    saw_done = True
                    break
                time.sleep(0.1)
            assert saw_done, "harness login did not complete"

            status, created = http_json(
                port,
                "POST",
                "/api/sessions",
                {"harness": "demo", "workspace": "."},
                headers=headers,
            )
            assert status == 201, (status, created)
            sid = created["id"]

            status, empty_search = http_json(
                port, "GET", f"/api/sessions/{sid}/models?q=", headers=headers
            )
            assert (
                status == 200
                and len(empty_search["matches"]) == 2
                and empty_search["total_available"] == 2
            ), empty_search

            status, found = http_json(
                port, "GET", f"/api/sessions/{sid}/models?q=beta", headers=headers
            )
            assert status == 200 and len(found["matches"]) == 1 and found["matches"][0]["id"] == "model-beta", found

            status, switched = http_json(
                port, "POST", f"/api/sessions/{sid}/model", {"model_id": "model-beta"}, headers=headers
            )
            assert status == 200 and switched["model_id"] == "model-beta", (status, switched)
        finally:
            proc.terminate()
            proc.wait(timeout=10)


async def run_bridge_scenario(port, token, push_received):
    headers = {"Authorization": f"Bearer {token}", "Host": AUTHORITY}
    ws_url = f"ws://{AUTHORITY}/api/remote-works/connect"
    raw_sock = socket.create_connection(("127.0.0.1", port), timeout=10)
    work_id = str(uuid.uuid4())
    perm_id = str(uuid.uuid4())
    prompt_received = asyncio.Event()
    perm_received = asyncio.Event()

    async with websockets.connect(
        ws_url, sock=raw_sock, additional_headers={"Authorization": f"Bearer {token}"}
    ) as ws:
        await ws.send(
            json.dumps(
                {
                    "type": "register",
                    "id": work_id,
                    "title": "Local TUI Demo",
                    "harness": "demo",
                    "cwd": "/work/demo",
                    "controls": {
                        "models": [{"id": "model-alpha", "name": "Alpha"}],
                        "current_model": "model-alpha",
                        "commands": [{"name": "research"}],
                        "supports_research": True,
                    },
                }
            )
        )
        ack = json.loads(await ws.recv())
        assert ack["type"] == "registered" and ack["work_id"] == work_id, ack

        status, works = await asyncio.to_thread(http_json, port, "GET", "/api/works", None, headers)
        assert status == 200 and len(works) == 1 and works[0]["id"] == work_id, (status, works)

        status, chats = await asyncio.to_thread(
            http_json, port, "GET", "/api/cloud/chats", None, headers
        )
        assert status == 200 and all(chat["id"] != work_id for chat in chats), chats

        await ws.send(
            json.dumps(
                {
                    "type": "event",
                    "event": {
                        "logical_session_id": work_id,
                        "seq": 1,
                        "kind": "permission_requested",
                        "card": {
                            "decision_id": perm_id,
                            "title": "Run tests",
                            "can_approve": True,
                            "can_deny": True,
                            "can_always_this_session": True,
                        },
                    },
                }
            )
        )

        push_msg = await asyncio.to_thread(push_received.get, True, 8)
        assert push_msg["encoding"] == "aes128gcm", push_msg
        assert push_msg["auth"].startswith("vapid t=") and TEST_P256_PUB_B64 in push_msg["auth"], push_msg
        assert push_msg["body_len"] > 86, push_msg

        async def handle_commands():
            for _ in range(2):
                msg = json.loads(await ws.recv())
                if msg["type"] == "submit_prompt":
                    prompt_received.set()
                    await ws.send(
                        json.dumps(
                            {
                                "type": "response",
                                "request_id": msg["request_id"],
                                "ok": True,
                                "payload": {"turn_id": str(uuid.uuid4())},
                            }
                        )
                    )
                elif msg["type"] == "resolve_permission":
                    perm_received.set()
                    await ws.send(
                        json.dumps(
                            {
                                "type": "response",
                                "request_id": msg["request_id"],
                                "ok": True,
                                "payload": {"status": "resolved"},
                            }
                        )
                    )

        responder = asyncio.create_task(handle_commands())
        status, reply = await asyncio.to_thread(
            http_json, port, "POST", f"/api/works/{work_id}/prompts", {"text": "check bridge"}, headers
        )
        assert status == 202 and "turn_id" in reply, (status, reply)
        status, perm_reply = await asyncio.to_thread(
            http_json,
            port,
            "POST",
            f"/api/works/{work_id}/permissions/{perm_id}",
            {"decision": "approve"},
            headers,
        )
        assert status == 200 and perm_reply["status"] == "resolved", (status, perm_reply)
        await responder
        assert prompt_received.is_set() and perm_received.is_set()

        status, events = await asyncio.to_thread(
            http_json, port, "GET", f"/api/works/{work_id}/events?after_seq=0", None, headers
        )
        assert status == 200 and len(events) == 1 and events[0]["seq"] == 1, (status, events)

        for seq in range(2, 4098):
            await ws.send(
                json.dumps(
                    {
                        "type": "event",
                        "event": {
                            "logical_session_id": work_id,
                            "seq": seq,
                            "kind": "agent_update",
                            "update": {
                                "sessionUpdate": "agent_message_chunk",
                                "messageId": "long-tail",
                                "content": {"type": "text", "text": f"event {seq}"},
                            },
                        },
                    }
                )
            )

        async def snapshot_at_head(expected_head):
            deadline = time.monotonic() + 10
            latest = None
            while time.monotonic() < deadline:
                status, snapshot = await asyncio.to_thread(
                    http_json, port, "GET", f"/api/works/{work_id}/snapshot", None, headers
                )
                latest = (status, snapshot)
                if status == 200 and snapshot.get("head") == expected_head:
                    return snapshot
                await asyncio.sleep(0.05)
            raise AssertionError(f"snapshot did not reach {expected_head}: {latest!r}")

        snapshot = await snapshot_at_head(4097)
        assert snapshot["version"] == 1 and snapshot["logical_session_id"] == work_id, snapshot
        assert snapshot["floor"] == 2 and len(snapshot["events"]) == 4096, (
            snapshot["floor"],
            len(snapshot["events"]),
        )
        assert [event["seq"] for event in snapshot["events"][:3]] == [2, 3, 4]
        assert [event["seq"] for event in snapshot["events"][-3:]] == [4095, 4096, 4097]
        assert all(
            event["seq"] == snapshot["floor"] + index
            for index, event in enumerate(snapshot["events"])
        )
        assert [event["seq"] for event in snapshot["state"]] == [1], snapshot["state"][:5]
        assert snapshot["state"][0]["kind"] == "permission_requested", snapshot["state"][0]

        duplicate = {
            "logical_session_id": work_id,
            "seq": 4097,
            "kind": "agent_update",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "duplicate"}},
        }
        await ws.send(json.dumps({"type": "event", "event": duplicate}))
        await asyncio.sleep(0.25)
        snapshot = await snapshot_at_head(4097)
        assert not any(event.get("seq") == 4097 and "duplicate" in json.dumps(event) for event in snapshot["events"])

        next_event = {
            "logical_session_id": work_id,
            "seq": 4098,
            "kind": "agent_update",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "after duplicate"}},
        }
        await ws.send(json.dumps({"type": "event", "event": next_event}))
        snapshot = await snapshot_at_head(4098)
        assert snapshot["floor"] == 3 and snapshot["events"][-1]["seq"] == 4098

        status, tail = await asyncio.to_thread(
            http_json, port, "GET", f"/api/works/{work_id}/events?after_seq=4097", None, headers
        )
        assert status == 200 and [event["seq"] for event in tail] == [4098], (status, tail[-3:])
        status, empty = await asyncio.to_thread(
            http_json, port, "GET", f"/api/works/{work_id}/events?after_seq=4098", None, headers
        )
        assert status == 200 and empty == [], (status, empty)

        gap_event = {
            "logical_session_id": work_id,
            "seq": 4100,
            "kind": "agent_update",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "gap"}},
        }
        await ws.send(json.dumps({"type": "event", "event": gap_event}))
        await asyncio.wait_for(ws.wait_closed(), timeout=5)
        status, after_gap = await asyncio.to_thread(
            http_json, port, "GET", f"/api/works/{work_id}/events?after_seq=4098", None, headers
        )
        assert status in (200, 404), (status, after_gap)
        if status == 200:
            assert after_gap == [], after_gap


def check_hosted_bridge_push_and_projects():
    push_server, push_port, push_received = start_push_receiver()
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        ca_cert, leaf_cert, leaf_key = auth.make_certificates(base)
        smtp = auth.FakeSmtp(leaf_cert, leaf_key)
        smtp.start()
        db_dir = base / "db"
        db_dir.mkdir(mode=0o700)
        os.chmod(db_dir, 0o700)
        auth_path = base / "auth.json"
        auth_path.write_text(
            json.dumps(
                {
                    "public_origin": PUBLIC_ORIGIN,
                    "allowlist": ["owner@example.test"],
                    "signing_key_env": "ACPC_SIGNING_KEY",
                    "sender": "otp@example.test",
                    "delivery": {
                        "kind": "smtp",
                        "hostname": "localhost",
                        "port": smtp.port,
                        "username_env": "ACPC_SMTP_USER",
                        "password_env": "ACPC_SMTP_PASS",
                        "ca_certificate": str(ca_cert),
                    },
                    "cloud_database": str(db_dir / "cloud.sqlite3"),
                    "vapid": {
                        "public_key": TEST_P256_PUB_B64,
                        "private_key_env": "ACPC_VAPID_PRIV",
                        "subject": "mailto:ops@example.test",
                        "allow_loopback_endpoints": True,
                    },
                }
            ),
            encoding="utf-8",
        )
        env = {
            **os.environ,
            "ACPC_SIGNING_KEY": "1" * 64,
            "ACPC_SMTP_USER": auth.SMTP_USERNAME,
            "ACPC_SMTP_PASS": auth.SMTP_PASSWORD,
            "ACPC_VAPID_PRIV": TEST_P256_PRIV_HEX,
        }
        proc = subprocess.Popen(
            [str(host_binary()), "--auth-config", str(auth_path), "--port", "0"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        try:
            listening = proc.stdout.readline().strip()
            if not listening.startswith("Listening: http://127.0.0.1:"):
                stderr_out = proc.stderr.read()
                raise AssertionError(f"host failed to start: {listening!r} stderr={stderr_out!r}")
            port = int(listening.rsplit(":", 1)[1])
            base_headers = {"Host": AUTHORITY}

            status, _ = http_json(
                port,
                "POST",
                "/api/auth/otp/request",
                {"email": "owner@example.test"},
                headers=base_headers,
            )
            assert status == 202
            delivery = smtp.deliveries.get(timeout=8)
            code = auth.extract_code(delivery)
            status, verified = http_json(
                port,
                "POST",
                "/api/auth/otp/verify",
                {"email": "owner@example.test", "code": code},
                headers={**base_headers, "X-ACPC-Client": "native"},
            )
            assert status == 200 and verified.get("token"), (status, verified)
            token = verified["token"]
            auth_headers = {**base_headers, "Authorization": f"Bearer {token}"}

            status, vapid = http_json(port, "GET", "/api/push/vapid-key", headers=auth_headers)
            assert status == 200 and vapid["public_key"] == TEST_P256_PUB_B64, (status, vapid)

            status, _ = http_json(
                port,
                "POST",
                "/api/push/subscribe",
                {
                    "endpoint": f"http://127.0.0.1:{push_port}/push",
                    "keys": {"p256dh": TEST_P256_PUB_B64, "auth": TEST_AUTH_B64},
                },
                headers=auth_headers,
            )
            assert status == 201, status

            status, project = http_json(
                port,
                "POST",
                "/api/cloud/projects",
                {
                    "title": "Architecture",
                    "instructions": "Be concise",
                    "default_harness": "lh",
                    "default_model": "model-alpha",
                },
                headers=auth_headers,
            )
            assert status == 201 and project["default_harness"] == "lh", (status, project)
            pid = project["id"]

            status, updated = http_json(
                port,
                "PATCH",
                f"/api/cloud/projects/{pid}",
                {"instructions": "Updated guidance", "default_harness": "codex", "default_model": "model-beta"},
                headers=auth_headers,
            )
            assert status == 200 and updated["default_harness"] == "codex", (status, updated)

            status, added_file = http_json(
                port,
                "POST",
                f"/api/cloud/projects/{pid}/files",
                {"name": "notes.md", "content": "# Design Notes\nKeep modules small."},
                headers=auth_headers,
            )
            assert status == 201 and added_file["name"] == "notes.md", (status, added_file)
            status, files = http_json(
                port, "GET", f"/api/cloud/projects/{pid}/files", headers=auth_headers
            )
            assert status == 200 and len(files) == 1, (status, files)

            status, chat = http_json(
                port,
                "POST",
                "/api/cloud/chats",
                {"title": "Sprint Review", "project_id": pid},
                headers=auth_headers,
            )
            assert status == 201, (status, chat)
            cid = chat["id"]

            status, switch_events = http_json(
                port,
                "POST",
                f"/api/cloud/chats/{cid}/switch",
                {"harness": "codex", "model": "model-beta"},
                headers=auth_headers,
            )
            assert status == 404 and switch_events == "hosted runtime unavailable", (status, switch_events)
            status, after_rejected_switch = http_json(
                port, "GET", f"/api/cloud/chats/{cid}/events?after_seq=0", headers=auth_headers
            )
            assert status == 200 and after_rejected_switch == [], (status, after_rejected_switch)

            asyncio.run(run_bridge_scenario(port, token, push_received))
        finally:
            proc.terminate()
            proc.wait(timeout=10)
            smtp.stop()
            push_server.shutdown()


def main():
    check_local_login_models_and_skills()
    check_hosted_bridge_push_and_projects()
    print("remote_works checks passed")


if __name__ == "__main__":
    main()
