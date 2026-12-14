from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
from pathlib import Path
import sqlite3
import tempfile
import time
import uuid

import auth
import hosted_runtime_mock as fixture


def measure(port, owner, chat, head, prompt, viewers, slow):
    path = "/api/cloud/chats/" + chat
    key = str(uuid.uuid4())

    def elapsed():
        return round((time.perf_counter() - start) * 1000, 2)

    def watch(stream, delay):
        seen = {}
        count = 0
        while True:
            event, value = fixture.read_sse(stream)
            assert event == "preview" and "seq" not in value
            if value.get("request_id") != key:
                continue
            count += 1
            status = value["status"]
            seen.setdefault(status, elapsed())
            if status == "generating" and value.get("text"):
                seen.setdefault("first_text", elapsed())
            assert status not in ("failed", "unknown"), value
            if status == "saved":
                return {"events": count, "head": value["head"], "ms": seen}
            if delay:
                time.sleep(0.05)

    with ExitStack() as stack:
        streams = [stack.enter_context(fixture.open_sse(port, path + "/preview", owner))
                   for _ in range(viewers)]
        for stream in streams:
            assert fixture.read_sse(stream)[0] == "preview"
        pool = stack.enter_context(ThreadPoolExecutor(max_workers=viewers))
        start = time.perf_counter()
        pending = [pool.submit(watch, stream, slow and index == viewers - 1)
                   for index, stream in enumerate(streams)]
        status, turn, _ = fixture.post_turn(port, chat, owner, prompt, head, key)
        completed = elapsed()
        assert status == 200, (status, turn)
        end = turn[-1]["seq"]
        assert turn[0]["seq"] == head + 1 and turn[-1]["kind"] == "prompt_finished"
        results = [item.result(timeout=10) for item in pending]
        assert all(item["head"] == end for item in results)
        assert fixture.events(port, chat, owner, head) == turn
        print(json.dumps({"case": prompt.split()[0], "viewers": viewers,
                          "slow_reader": slow, "post_ms": completed, "traces": results}), flush=True)
        return end


def main():
    with tempfile.TemporaryDirectory() as directory, auth.auth_fixture(catalog=True) as (root, smtp, command, env):
        config = fixture.write_fixture(Path(directory), tiny=True)
        command[0] = str(fixture.ROOT / "target" / "release" / "acpc-host")
        with auth.running_host(command + ["--secret-chat-runtime", str(config)], env) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            status, chat, _ = auth.request(port, "POST", "/api/cloud/chats", {"title": "Trace"}, owner)
            assert status == 201
            chat = chat["id"]
            head = 0
            for viewers in [1, 8, 8, 1]:
                head = measure(port, owner, chat, head, "fragmented answer", viewers, viewers > 1)
            head = measure(port, owner, chat, head, "slow save", 8, True)
            status, _, _ = auth.request(port, "POST", f"/api/cloud/chats/{chat}/switch",
                                        {"harness": "alpha", "model": "tiny"}, owner)
            assert status == 200
            for index in range(5):
                head = measure(port, owner, chat, head, f"compact {index} " + "word " * 60, 1, False)
        with sqlite3.connect(root / "cloud.sqlite3") as connection:
            connection.execute(
                "CREATE TRIGGER reject_save BEFORE INSERT ON chat_turn_index "
                "BEGIN SELECT RAISE(ABORT,'fixture rejected save'); END"
            )
        connection.close()
        with auth.running_host(command + ["--secret-chat-runtime", str(config)], env) as port:
            owner = auth.native_auth(port, smtp, "allowed@example.test")
            key = str(uuid.uuid4())
            status, _, _ = fixture.post_turn(port, chat, owner, "reject this save", head, key)
            assert status >= 500, status
            assert fixture.events(port, chat, owner, head) == []
            terminal = fixture.wait_preview_saved(port, chat, owner, key)
            assert terminal["status"] == "failed" and not terminal.get("text")
            print(json.dumps({"case": "failed save", "status": status, "uncommitted_events_visible": 0}))


if __name__ == "__main__":
    main()
