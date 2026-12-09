import json
import subprocess
import sys
import threading

MODEL = "acpcfixture/fixture-model"
CONFIG_ID = "fixture-select-lh-model"


def main():
    child = subprocess.Popen(
        ["setpriv", "--pdeathsig", "TERM", "--", sys.argv[1], "acp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    lock = threading.Lock()
    requests = {}
    pending = None

    def write_child(line):
        with lock:
            child.stdin.write(line)
            child.stdin.flush()

    def inbound():
        try:
            for line in sys.stdin:
                try:
                    message = json.loads(line)
                except ValueError:
                    message = None
                if isinstance(message, dict) and message.get("method") in ("initialize", "session/new") and "id" in message:
                    with lock:
                        requests[message["id"]] = message["method"]
                try:
                    write_child(line)
                except BrokenPipeError:
                    return
        finally:
            try:
                with lock:
                    child.stdin.close()
            except (BrokenPipeError, ValueError):
                pass

    threading.Thread(target=inbound, daemon=True).start()
    try:
        for line in child.stdout:
            try:
                message = json.loads(line)
            except ValueError:
                message = None
            if not isinstance(message, dict) or "method" in message:
                sys.stdout.write(line)
                sys.stdout.flush()
                continue
            with lock:
                tracked = requests.pop(message.get("id"), None)
            if tracked == "initialize":
                if message.get("result", {}).get("protocolVersion") != 2:
                    raise AssertionError("lh initialize did not negotiate protocol version 2")
                sys.stdout.write(line)
                sys.stdout.flush()
                continue
            if tracked == "session/new" and isinstance(message.get("result"), dict) and message["result"].get("sessionId"):
                if pending is not None:
                    raise AssertionError("lh opened a second session before the first model configuration finished")
                pending = line
                injection = {
                    "jsonrpc": "2.0",
                    "id": CONFIG_ID,
                    "method": "session/set_config_option",
                    "params": {
                        "sessionId": message["result"]["sessionId"],
                        "configId": "model",
                        "type": "id",
                        "value": MODEL,
                    },
                }
                write_child(json.dumps(injection, separators=(",", ":")) + "\n")
                continue
            if message.get("id") == CONFIG_ID:
                if pending is None:
                    raise AssertionError("lh model configuration reply without a pending session")
                options = message.get("result", {}).get("configOptions", [])
                if not any(option.get("configId") == "model" and option.get("currentValue") == MODEL for option in options):
                    raise AssertionError("lh model configuration was not applied")
                sys.stdout.write(pending)
                sys.stdout.flush()
                pending = None
                continue
            sys.stdout.write(line)
            sys.stdout.flush()
        return child.wait(timeout=10)
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=5)


if __name__ == "__main__":
    sys.exit(main())
