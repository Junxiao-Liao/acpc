import base64
import fcntl
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import platform
import pty
import re
import select
import shutil
import sqlite3
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import termios
import threading
import time
import uuid

from local_db import seed_harness
from terminal_screen import TerminalScreen

ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


def acpc_binary():
    name = "acpc.exe" if os.name == "nt" else "acpc"
    return ROOT / "target" / "debug" / name


def write_msg(obj):
    try:
        sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
        sys.stdout.flush()
    except BrokenPipeError:
        raise SystemExit(0)


def mock_model_entries():
    return [
        {"value": "model-alpha", "name": "Alpha Fast"},
        {"value": "model-beta", "name": "Beta Deep"},
        {"value": "model-orchestrator", "name": "Orchestrator"},
    ]


def mock_effort_options(current_model):
    if current_model == "model-orchestrator":
        return []
    options = [
        {"value": "low", "name": "Low"},
        {"value": "medium", "name": "Medium"},
        {"value": "high", "name": "High"},
    ]
    if current_model == "model-beta":
        options.append({"value": "xhigh", "name": "Xhigh"})
    return options


def mock_config_options(current_model, current_effort):
    options = [
        {
            "configId": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": current_model,
            "options": mock_model_entries(),
        },
    ]
    efforts = mock_effort_options(current_model)
    if efforts:
        options.append(
            {
                "configId": "effort",
                "name": "Effort",
                "category": "thought_level",
                "type": "select",
                "currentValue": current_effort,
                "options": efforts,
            }
        )
    return options


def join_reply(prompt_text, final_text):
    line = prompt_text.splitlines()[0] if prompt_text else ""
    match = re.search(r"\{.*\}", line)
    live = []
    results = []
    if match:
        try:
            payload = json.loads(match.group(0))
            live = payload.get("live") or []
            results = payload.get("results") or []
        except json.JSONDecodeError:
            live = []
            results = []
    for entry in live:
        handle = entry.get("handle") if isinstance(entry, dict) else None
        if handle:
            actions = {"actions": [{"action": "await", "handle": handle}]}
            return f"```acpc-delegate\n{json.dumps(actions)}\n```"
    return final_text


def mock_usage(session_id, used, size, amount):
    write_msg(
        {
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": used,
                    "size": size,
                    "cost": {"amount": amount, "currency": "USD"},
                },
            },
        }
    )


def mock_readline():
    line = sys.stdin.readline()
    trace = os.environ.get("ACPC_MOCK_TRACE")
    if trace and line:
        with open(trace, "a", encoding="utf-8") as handle:
            handle.write(line)
    return line


def steer_delay():
    try:
        return float(os.environ.get("ACPC_MOCK_STEER_DELAY", "0"))
    except ValueError:
        return 0.0


def mock_agent():
    role = os.environ.get("ACPC_PTY_ROLE", "single")
    protocol_v1 = os.environ.get("ACPC_MOCK_VERSION") == "1"
    marker = os.environ.get("ACPC_AGENT_START_MARKER")
    if marker:
        with open(marker, "a", encoding="utf-8") as handle:
            handle.write(f"{os.getpid()}\n")
    session_id = f"sess-{role}"
    current_model = "model-alpha"
    current_effort = "medium"
    lead_result_rounds = 0
    while True:
        line = mock_readline()
        if not line:
            break
        msg = json.loads(line)
        method = msg.get("method")
        req_id = msg.get("id")
        params = msg.get("params") or {}
        if method == "initialize":
            meta = {
                **({"acpc/midTurnInput": True} if os.environ.get("ACPC_MOCK_STEER") else {}),
                **({"cognition.ai/midTurnPrompts": True} if os.environ.get("ACPC_MOCK_MID_PROMPTS") else {}),
            }
            if protocol_v1:
                result = {
                    "protocolVersion": 1,
                    "agentInfo": {"name": "pty-mock", "version": "1.0.0"},
                    "agentCapabilities": {
                        "loadSession": True,
                        "sessionCapabilities": {"systemPrompt": True},
                        "mcpCapabilities": {"stdio": False, "http": False},
                        **({"_meta": meta} if meta else {}),
                    },
                }
            else:
                result = {
                    "protocolVersion": 2,
                    "info": {"name": "pty-mock", "version": "1.0.0"},
                    "capabilities": {
                        "session": {"systemPrompt": True},
                        **({"_meta": meta} if meta else {}),
                    },
                }
            write_msg({"jsonrpc": "2.0", "id": req_id, "result": result})
        elif method == "session/new":
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "sessionId": session_id,
                        "models": {
                            "currentModelId": current_model,
                            "availableModels": [
                                {"modelId": entry["value"], "name": entry["name"]}
                                for entry in mock_model_entries()
                            ],
                        },
                        "availableCommands": [
                            {"name": "research", "description": "Deep research run"}
                        ],
                        "configOptions": mock_config_options(current_model, current_effort),
                    },
                }
            )
        elif method in ("session/resume", "session/load"):
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"},
                    },
                }
            )
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "models": {
                            "currentModelId": current_model,
                            "availableModels": [
                                {"modelId": entry["value"], "name": entry["name"]}
                                for entry in mock_model_entries()
                            ],
                        },
                        "availableCommands": [
                            {"name": "research", "description": "Deep research run"}
                        ],
                        "configOptions": mock_config_options(current_model, current_effort),
                    },
                }
            )
        elif method == "session/set_model":
            current_model = params.get("modelId", current_model)
            write_msg({"jsonrpc": "2.0", "id": req_id, "result": {}})
        elif method == "session/set_config_option":
            config_id = params.get("configId")
            value = str(params.get("value", ""))
            if config_id == "model" and value:
                current_model = value
            elif config_id == "effort" and value in ("low", "medium", "high", "xhigh"):
                current_effort = value
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {"configOptions": mock_config_options(current_model, current_effort)},
                }
            )
        elif method == "session/steer":
            delay = steer_delay()
            if delay > 0:
                time.sleep(delay)
            write_msg({"jsonrpc": "2.0", "id": req_id, "result": {"accepted": False, "mode": "idle"}})
        elif method == "session/prompt":
            prompt_text = params["prompt"][0]["text"]
            if not protocol_v1:
                write_msg({"jsonrpc": "2.0", "id": req_id, "result": {}})
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {"sessionUpdate": "state_update", "state": "running"},
                    },
                }
            )
            stop_reason = "end_turn"
            if "slow cancel" in prompt_text:
                deadline = time.monotonic() + float(os.environ.get("ACPC_CANCEL_WINDOW", "1.8"))
                cancelled = False
                while time.monotonic() < deadline and not cancelled:
                    ready, _, _ = select.select([sys.stdin], [], [], max(0.0, deadline - time.monotonic()))
                    if not ready:
                        break
                    nested_line = mock_readline()
                    if not nested_line:
                        break
                    nested = json.loads(nested_line)
                    if nested.get("method") == "session/cancel":
                        cancelled = True
                    elif nested.get("id") is not None:
                        write_msg(
                            {
                                "jsonrpc": "2.0",
                                "id": nested.get("id"),
                                "error": {"code": -32601, "message": "unexpected nested request"},
                            }
                        )
                reply = "cancelled-primary" if cancelled else "cancel-missed"
                stop_reason = "cancelled" if cancelled else "end_turn"
            elif "slow steer" in prompt_text:
                deadline = time.monotonic() + float(os.environ.get("ACPC_STEER_WINDOW", "1.4"))
                steered = []
                deferred_prompt_ids = []
                while time.monotonic() < deadline:
                    ready, _, _ = select.select([sys.stdin], [], [], max(0.0, deadline - time.monotonic()))
                    if not ready:
                        break
                    nested_line = mock_readline()
                    if not nested_line:
                        break
                    nested = json.loads(nested_line)
                    if nested.get("method") == "session/steer":
                        delay = steer_delay()
                        if delay > 0:
                            time.sleep(delay)
                        nested_params = nested.get("params") or {}
                        nested_prompt = nested_params.get("prompt") or []
                        text = nested_prompt[0].get("text", "") if nested_prompt else ""
                        accept_steer = not os.environ.get("ACPC_MOCK_STEER_IDLE")
                        if accept_steer:
                            steered.append(text)
                        write_msg(
                            {
                                "jsonrpc": "2.0",
                                "id": nested.get("id"),
                                "result": {
                                    "accepted": accept_steer,
                                    "mode": "steered" if accept_steer else "idle",
                                },
                            }
                        )
                    elif nested.get("method") == "session/prompt" and os.environ.get("ACPC_MOCK_MID_PROMPTS"):
                        nested_params = nested.get("params") or {}
                        nested_prompt = nested_params.get("prompt") or []
                        text = nested_prompt[0].get("text", "") if nested_prompt else ""
                        steered.append(text)
                        deferred_prompt_ids.append(nested.get("id"))
                    elif nested.get("id") is not None:
                        write_msg(
                            {
                                "jsonrpc": "2.0",
                                "id": nested.get("id"),
                                "error": {"code": -32601, "message": "unexpected nested request"},
                            }
                        )
                if not protocol_v1:
                    for deferred_id in deferred_prompt_ids:
                        write_msg({"jsonrpc": "2.0", "id": deferred_id, "result": {}})
                reply = "steer-echo:" + ",".join(steered or ["missing"])
            elif prompt_text == "approval keep":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": "pty-permission",
                        "method": "session/request_permission",
                        "params": {
                            "sessionId": session_id,
                            "toolCall": {"toolCallId": "pty-tool", "title": "live approval survives paging", "kind": "execute", "rawInput": {}},
                            "options": [
                                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
                            ],
                        },
                    }
                )
                response = mock_readline()
                reply = "approval done"
            elif prompt_text == "form test":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": "pty-form",
                        "method": "elicitation/create",
                        "params": {
                            "sessionId": session_id,
                            "mode": "form",
                            "message": "Deployment details",
                            "requestedSchema": {
                                "type": "object",
                                "required": ["a_text", "b_number", "c_bool", "d_enum"],
                                "properties": {
                                    "a_text": {"type": "string", "title": "Service", "minLength": 3},
                                    "b_number": {"type": "integer", "title": "Replicas", "minimum": 1, "maximum": 5, "default": 2},
                                    "c_bool": {"type": "boolean", "title": "Enabled", "default": True},
                                    "d_enum": {
                                        "type": "string",
                                        "title": "Tier",
                                        "default": "small",
                                        "oneOf": [
                                            {"const": "small", "title": "Small"},
                                            {"const": "large", "title": "Large"},
                                        ],
                                    },
                                },
                            },
                        },
                    }
                )
                response_line = mock_readline()
                try:
                    response_msg = json.loads(response_line)
                    content = (response_msg.get("result") or {}).get("content") or {}
                except json.JSONDecodeError:
                    content = {}
                reply = "form:{}:{}:{}:{}".format(
                    content.get("a_text", "missing"),
                    content.get("b_number", "missing"),
                    str(content.get("c_bool", "missing")).lower(),
                    content.get("d_enum", "missing"),
                )
            elif prompt_text == "question one":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": "pty-question-one",
                        "method": "elicitation/create",
                        "params": {
                            "sessionId": session_id,
                            "mode": "form",
                            "message": "Single decision",
                            "requestedSchema": {
                                "type": "object",
                                "required": ["question_1"],
                                "properties": {
                                    "question_1": {
                                        "type": "string",
                                        "title": "Pick the only option?",
                                        "oneOf": [
                                            {"const": "alpha", "title": "Alpha"},
                                            {"const": "beta", "title": "Beta"},
                                        ],
                                    },
                                    "question_1_note": {
                                        "type": "string",
                                        "title": "Note for only option",
                                    },
                                },
                            },
                        },
                    }
                )
                response_line = mock_readline()
                try:
                    response_msg = json.loads(response_line)
                    content = (response_msg.get("result") or {}).get("content") or {}
                except json.JSONDecodeError:
                    content = {}
                reply = "one:{}".format(content.get("question_1", "missing"))
            elif prompt_text == "question test":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": "pty-question",
                        "method": "elicitation/create",
                        "params": {
                            "sessionId": session_id,
                            "mode": "form",
                            "message": "Architecture decisions",
                            "requestedSchema": {
                                "type": "object",
                                "required": ["question_1", "question_2"],
                                "properties": {
                                    "question_1": {
                                        "type": "string",
                                        "title": "Which storage engine?",
                                        "oneOf": [
                                            {"const": "sqlite", "title": "SQLite", "description": "Embedded file database"},
                                            {"const": "postgres", "title": "PostgreSQL", "description": "Client-server SQL"},
                                        ],
                                    },
                                    "question_1_other": {
                                        "type": "string",
                                        "title": "Other storage",
                                    },
                                    "question_1_note": {
                                        "type": "string",
                                        "title": "Note for storage",
                                    },
                                    "question_2": {
                                        "type": "array",
                                        "title": "Target platforms?",
                                        "items": {
                                            "anyOf": [
                                                {"const": "linux", "title": "Linux"},
                                                {"const": "macos", "title": "macOS"},
                                                {"const": "windows", "title": "Windows"},
                                            ]
                                        },
                                    },
                                    "question_2_note": {
                                        "type": "string",
                                        "title": "Note for platforms",
                                    },
                                },
                            },
                        },
                    }
                )
                response_line = mock_readline()
                try:
                    response_msg = json.loads(response_line)
                    content = (response_msg.get("result") or {}).get("content") or {}
                except json.JSONDecodeError:
                    content = {}
                reply = "q:{}:{}:{}".format(
                    content.get("question_1") or content.get("question_1_other", "missing"),
                    content.get("question_1_note", "none"),
                    ",".join(content.get("question_2", [])) if isinstance(content.get("question_2"), list) else "missing",
                )
                if "question_2_note" in content:
                    reply += ":" + str(content.get("question_2_note"))
            elif prompt_text == "markdown test":
                reply = "# Title\n\n- item with **bold** and `code`\n\n| Name | Count |\n| --- | ---: |\n| alpha | 12 |\n\n```rust\nfn main() {}\n```"
            elif prompt_text == "unicode test":
                reply = (
                    "uni cjk \u4f60\u597d\u4e16\u754c tail\n\n"
                    "uni zwj \U0001f468\u200d\U0001f469\u200d\U0001f467 tail\n\n"
                    "uni comb cafe\u0301 tail\n\n"
                    "uni zwsp a\u200bb tail\n\n"
                    "uni tab a\tb tail\n\n"
                    "uni link [labeltext](https://example.invalid) tail\n\n"
                    "- uni bullet \u4f60\u597d tail\n\n"
                    "uniwrap\u95ef\u6d4b" + "\u957f\u5ea6" * 30 + " end\n\n"
                    "| Key | Val |\n| --- | --- |\n| alpha\u4f60 | x9 |\n"
                    "| \u8bcd\uff0c\u89e3\u51b3\u201c\u8282\u7701\u4ee3\u5e01 vs \u9a8c\u8bc1\u8f93\u51fa\u201d | z |"
                )
            elif role == "lead" and "ACPC SUBAGENT OPERATION RESULTS:" not in prompt_text and "ACPC SUBAGENT JOIN:" not in prompt_text:
                mock_usage(session_id, 256, 2000, 0.01)
                if os.environ.get("ACPC_LEAD_BATCH"):
                    actions = [
                        {"action": "spawn", "worker": f"w{index}", "task": f"batch task {index}"}
                        for index in range(1, 5)
                    ]
                    payload = {"actions": actions}
                else:
                    task = os.environ.get("ACPC_LEAD_TASK", "check pty")
                    payload = {"actions": [{"action": "spawn", "worker": "helper", "task": task}]}
                reply = f"```acpc-delegate\n{json.dumps(payload)}\n```"
            elif role == "lead" and "ACPC SUBAGENT JOIN:" in prompt_text:
                mock_usage(session_id, 256, 2000, 0.01)
                reply = join_reply(prompt_text, "lead-final: join synthesis")
            elif role == "lead":
                mock_usage(session_id, 256, 2000, 0.01)
                lead_result_rounds += 1
                if os.environ.get("ACPC_LEAD_BATCH") and lead_result_rounds == 1:
                    payload = {
                        "actions": [
                            {"action": "spawn", "worker": "w5", "task": "fail worker"}
                        ]
                    }
                    reply = f"```acpc-delegate\n{json.dumps(payload)}\n```"
                else:
                    reply = "lead-final: results synthesis"
            elif role == "middle" and "ACPC SUBAGENT OPERATION RESULTS:" not in prompt_text and "ACPC SUBAGENT JOIN:" not in prompt_text:
                reply = '```acpc-delegate\n{"actions":[{"action":"spawn","worker":"helper","task":"nested check"}]}\n```'
            elif role == "middle" and "ACPC SUBAGENT JOIN:" in prompt_text:
                reply = join_reply(prompt_text, "middle-done: ok")
            elif role == "middle":
                reply = "middle-done: ok"
            elif role == "worker":
                if "approval worker" in prompt_text:
                    write_msg(
                        {
                            "jsonrpc": "2.0",
                            "id": "worker-permission",
                            "method": "session/request_permission",
                            "params": {
                                "sessionId": session_id,
                                "toolCall": {"toolCallId": "worker-approval-tool", "title": "worker mutating tool", "kind": "execute", "rawInput": {}},
                                "options": [
                                    {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                                    {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
                                ],
                            },
                        }
                    )
                    mock_readline()
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "agent_thought_chunk",
                                "messageId": "worker-thought",
                                "content": {"type": "text", "text": "worker inspects the task"},
                            },
                        },
                    }
                )
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": "worker-tool-1",
                                "title": "worker tool",
                                "status": "running",
                            },
                        },
                    }
                )
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "usage_update",
                                "used": 128,
                                "size": 1000,
                                "cost": {"amount": 0.002, "currency": "USD"},
                            },
                        },
                    }
                )
                delay = float(os.environ.get("ACPC_WORKER_DELAY", "0") or 0)
                if delay > 0:
                    time.sleep(delay)
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call_update",
                                "toolCallId": "worker-tool-1",
                                "title": "worker tool",
                                "status": "completed",
                            },
                        },
                    }
                )
                reply = "" if "fail worker" in prompt_text else f"worker-done({current_model}): ok"
            elif prompt_text == "effort probe":
                reply = f"effort({current_effort})"
            elif prompt_text == "code sample":
                reply = "here is code:\n```python\nprint('hello')\n```\ndone"
            elif prompt_text == "detail test":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "agent_thought_chunk",
                                "messageId": "detail-thought",
                                "content": {"type": "text", "text": "thinking deeply about the detail test"},
                            },
                        },
                    }
                )
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": "detail-tool-1",
                                "title": "run shell",
                                "status": "completed",
                                "rawInput": {"command": "echo detail-output"},
                                "rawOutput": {"output": "detail-output-visible-only-in-full-mode"},
                            },
                        },
                    }
                )
                reply = "detail done"
            elif prompt_text == "stream test":
                for index in range(48):
                    write_msg(
                        {
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": session_id,
                                "update": {
                                    "sessionUpdate": "agent_message_chunk",
                                    "content": {"type": "text", "text": f"stream-line-{index:03d}\n"},
                                },
                            },
                        }
                    )
                    time.sleep(0.025)
                reply = "stream end"
            elif prompt_text == "markdown link":
                reply = ("# See [tmp/plan/02-head.md](file:///home/user/tmp/plan/02-head.md) details\n\n"
                         "- [tmp/plan/01-file.md](file:///home/user/tmp/plan/01-file.md) "
                         "\u2014 preserving @ on accept")
            elif prompt_text == "question bare":
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": "pty-question-bare",
                        "method": "elicitation/create",
                        "params": {
                            "sessionId": session_id,
                            "mode": "form",
                            "message": "Bare ordering probe",
                            "requestedSchema": {
                                "type": "object",
                                "required": ["q_b", "q_a"],
                                "properties": {
                                    "q_b": {
                                        "type": "string",
                                        "title": "Bee question?",
                                        "oneOf": [
                                            {"const": "b1", "title": "Bee one"},
                                            {"const": "b2", "title": "Bee two"},
                                        ],
                                    },
                                    "q_a": {
                                        "type": "string",
                                        "title": "Ay question?",
                                        "oneOf": [
                                            {"const": "a1", "title": "Ay one"},
                                            {"const": "a2", "title": "Ay two"},
                                        ],
                                    },
                                    "q_d": {
                                        "type": "string",
                                        "title": "Dee question?",
                                        "oneOf": [
                                            {"const": "d1", "title": "Dee one"},
                                            {"const": "d2", "title": "Dee two"},
                                        ],
                                    },
                                    "q_c": {
                                        "type": "string",
                                        "title": "Cee question?",
                                        "oneOf": [
                                            {"const": "c1", "title": "Cee one"},
                                            {"const": "c2", "title": "Cee two"},
                                        ],
                                    },
                                },
                            },
                        },
                    }
                )
                response_line = mock_readline()
                try:
                    response_msg = json.loads(response_line)
                    content = (response_msg.get("result") or {}).get("content") or {}
                except json.JSONDecodeError:
                    content = {}
                reply = "bare:{}:{}:{}:{}".format(
                    content.get("q_b", "missing"),
                    content.get("q_a", "missing"),
                    content.get("q_d", "missing"),
                    content.get("q_c", "missing"),
                )
            else:
                reply = f"echo({current_model}): {prompt_text[:80]}"
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": reply},
                        },
                    },
                }
            )
            write_msg(
                {
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "state_update",
                            "state": "idle",
                            "stopReason": stop_reason,
                        },
                    },
                }
            )
            if protocol_v1:
                write_msg(
                    {
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {"stopReason": stop_reason},
                    }
                )
                if "slow steer" in prompt_text:
                    for deferred_id in deferred_prompt_ids:
                        write_msg(
                            {
                                "jsonrpc": "2.0",
                                "id": deferred_id,
                                "result": {"stopReason": stop_reason},
                            }
                        )


def mock_login():
    print("Visit https://auth.example.invalid/device and enter code: ABCD-1234", flush=True)
    time.sleep(0.35)
    print("Authorized", flush=True)


def run_pty(cmd, interactions, extra_env=None, include_raw=False, with_screen=False, cols=110, rows=32):
    master_fd, slave_fd = pty.openpty()
    fcntl.ioctl(slave_fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    env = {**os.environ, "TERM": "xterm-256color"}
    if extra_env:
        env.update(extra_env)
    proc = subprocess.Popen(
        cmd,
        stdin=slave_fd,
        stdout=slave_fd,
        stderr=slave_fd,
        close_fds=True,
        env=env,
    )
    os.close(slave_fd)
    collected = bytearray()
    screen = TerminalScreen(rows, cols)

    def pump(duration):
        deadline = time.monotonic() + duration
        while time.monotonic() < deadline:
            ready, _, _ = select.select([master_fd], [], [], 0.03)
            if ready:
                try:
                    chunk = os.read(master_fd, 4096)
                    if not chunk:
                        break
                    if b"\x1b[6n" in chunk and not os.environ.get("ACPC_PTY_NO_CPR"):
                        os.write(master_fd, b"\x1b[1;1R")
                    collected.extend(chunk)
                    screen.feed(chunk)
                except OSError:
                    break

    def plain_text():
        return ANSI_RE.sub("", collected.decode("utf-8", errors="ignore"))

    try:
        if with_screen:
            interactions(master_fd, pump, plain_text, screen.text)
        else:
            interactions(master_fd, pump, plain_text)
        exit_code = proc.wait(timeout=10)
    finally:
        os.close(master_fd)
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
    raw = collected.decode("utf-8", errors="ignore")
    if include_raw and with_screen:
        return exit_code, plain_text(), raw, screen.text()
    if include_raw:
        return exit_code, plain_text(), raw
    if with_screen:
        return exit_code, plain_text(), screen.text()
    return exit_code, plain_text()


def wait_harness_prompt(trace_path, pump, timeout=4.0):
    deadline = time.monotonic() + timeout
    running = False
    while time.monotonic() < deadline and not running:
        if trace_path.exists():
            for line in trace_path.read_text(encoding="utf-8").splitlines():
                try:
                    running = json.loads(line).get("method") == "session/prompt"
                except json.JSONDecodeError:
                    running = False
                if running:
                    break
        if not running:
            pump(0.05)
    return running


def check_first_run_onboarding(cwd, data_dir):
    mock = cwd / "mock-acp"
    mock.write_text(
        f'#!/bin/sh\nexec "{sys.executable}" "{SCRIPT}" --mock-agent\n',
        encoding="utf-8",
    )
    mock.chmod(0o755)

    def interact(fd, pump, _text, screen):
        wait_screen(screen, pump, "+ Add custom harness")
        wait_screen(screen, pump, "Connect a Harness")
        assert "Quick Start" not in screen(), f"legacy first-run quick start rendered:\n{screen()}"
        assert "1 Harnesses" not in screen() and "2 Tiers" not in screen() and "3 Models" not in screen(), (
            f"legacy advanced setup steps rendered:\n{screen()}"
        )
        assert "ACP Registry" in screen() and "Configured" in screen(), (
            f"connect panes missing on first run:\n{screen()}"
        )
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Command")
        assert "Save" in screen() and "Cancel" in screen(), (
            f"explicit harness command form missing:\n{screen()}"
        )
        os.write(fd, str(mock).encode())
        pump(0.3)
        for _ in range(5):
            os.write(fd, b"\x1b[B")
            pump(0.1)
        os.write(fd, b"\r")
        wait_screen_clear(screen, pump, ("Saving",), timeout=10.0)
        wait_screen(screen, pump, "model:default", timeout=8.0)
        os.write(fd, b"\x1b[B")
        pump(0.15)
        os.write(fd, b"\x1b[B")
        pump(0.15)
        os.write(fd, b"\r")
        pump(1.2)
        close_overlay_with_esc(fd, pump, screen, "Configured")
        wait_screen(screen, pump, "mock-acp", timeout=4.0)
        assert "Harness   mock-acp (default)" in screen(), (
            f"activated harness missing after leaving connect:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"first-run connect flow exited with {code}: {out[-400:]}"
    assert "Quick Start" not in out, f"legacy quick start text in output: {out[-500:]}"


def check_registry_sync_consent_and_probe(cwd, data_dir, bin_dir):
    local_bin = bin_dir / "mock-local-acp"
    local_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    local_bin.chmod(local_bin.stat().st_mode | stat.S_IEXEC)

    payload = json.dumps(
        {
            "version": "1.0.0",
            "agents": [
                {
                    "id": "local-agent",
                    "name": "Local Mock ACP",
                    "version": "0.1.0",
                    "description": "Local PATH binary agent",
                    "distribution": {
                        "binary": {
                            "linux-x86_64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                            "darwin-aarch64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                        }
                    },
                },
                {
                    "id": "npx-agent",
                    "name": "NPX Mock ACP",
                    "version": "0.2.0",
                    "description": "NPX runner agent",
                    "distribution": {
                        "npx": {"package": "@example/mock-npx-acp@0.2.0", "args": ["--acp"]}
                    },
                },
                {
                    "id": "missing-agent",
                    "name": "Missing Binary Agent",
                    "version": "0.3.0",
                    "description": "Binary not on PATH",
                    "website": "https://example.invalid/missing",
                    "distribution": {
                        "binary": {
                            "linux-x86_64": {"cmd": "./nonexistent-acp-bin", "args": ["acp"]}
                        }
                    },
                },
            ],
        }
    ).encode("utf-8")

    class RegistryHandler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def log_message(self, _format, *_args):
            pass

    server = HTTPServer(("127.0.0.1", 0), RegistryHandler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()

    env = {
        **os.environ,
        "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}",
        "ACPC_ACP_REGISTRY_URL": f"http://127.0.0.1:{port}/registry.json",
    }
    try:
        synced = subprocess.run(
            [str(acpc_binary()), "--data-dir", str(data_dir), "harness", "sync"],
            env=env,
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
        assert synced.returncode == 0, f"harness sync failed: {synced.stderr}"
        assert "Synced 3 agent(s)" in synced.stdout, f"unexpected sync output: {synced.stdout}"
        assert "local-agent\t[PATH]" in synced.stdout, f"missing PATH resolution: {synced.stdout}"
        assert "npx-agent\t[npx:" in synced.stdout, f"missing npx resolution: {synced.stdout}"
    finally:
        server.shutdown()
        server.server_close()

    catalog = subprocess.run(
        [str(acpc_binary()), "--data-dir", str(data_dir), "harness", "catalog"],
        env={**os.environ, "PATH": env["PATH"]},
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )
    assert catalog.returncode == 0, f"offline catalog failed: {catalog.stderr}"
    assert "local-agent\t[PATH]" in catalog.stdout, f"offline cache missing entry: {catalog.stdout}"

    install_local = subprocess.run(
        [str(acpc_binary()), "--data-dir", str(data_dir), "harness", "install", "local-agent"],
        env={**os.environ, "PATH": env["PATH"]},
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )
    assert install_local.returncode == 0, f"local install failed: {install_local.stderr}"

    install_npx_denied = subprocess.run(
        [str(acpc_binary()), "--data-dir", str(data_dir), "harness", "install", "npx-agent"],
        env={**os.environ, "PATH": env["PATH"]},
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )
    assert install_npx_denied.returncode != 0, "npx install should require --consent-runner"
    assert "--consent-runner" in install_npx_denied.stderr, f"missing consent error: {install_npx_denied.stderr}"

    install_npx_ok = subprocess.run(
        [
            str(acpc_binary()),
            "--data-dir",
            str(data_dir),
            "harness",
            "install",
            "npx-agent",
            "--consent-runner",
        ],
        env={**os.environ, "PATH": env["PATH"]},
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )
    assert install_npx_ok.returncode == 0, f"consented npx install failed: {install_npx_ok.stderr}"

    seed_harness(
        acpc_binary(),
        data_dir,
        "probe-target",
        sys.executable,
        args=[str(SCRIPT), "--mock-agent"],
        env={"ACPC_PTY_ROLE": "single"},
    )
    probe = subprocess.run(
        [
            str(acpc_binary()),
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
            "harness",
            "test",
            "probe-target",
        ],
        text=True,
        capture_output=True,
        timeout=15,
        check=False,
    )
    assert probe.returncode == 0, f"harness test failed: {probe.stderr}"
    assert "ACP v2" in probe.stdout and "pty-mock 1.0.0" in probe.stdout, f"unexpected probe output: {probe.stdout}"


def check_self_update(base):
    system = platform.system()
    machine = platform.machine().lower()
    if system == "Linux" and machine in ("x86_64", "amd64"):
        asset_name = "acpc-x86_64-unknown-linux-gnu.tar.gz"
    elif system == "Darwin" and machine in ("arm64", "aarch64"):
        asset_name = "acpc-aarch64-apple-darwin.tar.gz"
    else:
        return
    install_dir = base / "self-update-bin"
    install_dir.mkdir()
    copied = install_dir / "acpc"
    shutil.copy2(acpc_binary(), copied)

    new_script = b"#!/bin/sh\necho 'acpc 9.9.9-test'\n"
    staged_new = base / "new-acpc"
    staged_new.write_bytes(new_script)
    staged_new.chmod(0o755)
    archive_path = base / asset_name
    with tarfile.open(archive_path, "w:gz") as tar:
        tar.add(staged_new, arcname="acpc")
    archive_bytes = archive_path.read_bytes()
    digest = hashlib.sha256(archive_bytes).hexdigest()
    sums_bytes = f"{digest}  {asset_name}\n".encode("utf-8")
    meta_bytes = json.dumps({"tag_name": "9.9.9-test"}).encode("utf-8")

    class ReleaseHandler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/releases/latest":
                body = meta_bytes
            elif self.path == f"/download/9.9.9-test/{asset_name}":
                body = archive_bytes
            elif self.path == "/download/9.9.9-test/SHA256SUMS.txt":
                body = sums_bytes
            else:
                self.send_response(404)
                self.end_headers()
                return
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, _format, *_args):
            pass

    server = HTTPServer(("127.0.0.1", 0), ReleaseHandler)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = {
        **os.environ,
        "ACPC_RELEASE_API_URL": f"http://127.0.0.1:{port}/releases",
        "ACPC_RELEASE_DOWNLOAD_URL": f"http://127.0.0.1:{port}/download",
    }
    try:
        checked = subprocess.run(
            [str(copied), "update", "--check"],
            env=env,
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
        assert checked.returncode == 0, f"update --check failed: {checked.stderr}"
        assert "9.9.9-test" in checked.stdout, f"unexpected check output: {checked.stdout}"

        updated = subprocess.run(
            [str(copied), "update"],
            env=env,
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
        assert updated.returncode == 0, f"update failed: {updated.stderr}"
        assert "9.9.9-test" in updated.stdout, f"unexpected update output: {updated.stdout}"
    finally:
        server.shutdown()
        server.server_close()

    verify = subprocess.run(
        [str(copied), "--version"],
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert verify.returncode == 0 and "acpc 9.9.9-test" in verify.stdout, (
        f"binary was not replaced: {verify.stdout} {verify.stderr}"
    )


def check_uninstall(base):
    if platform.system() not in ("Linux", "Darwin"):
        return
    install_dir = base / "uninstall-bin"
    install_dir.mkdir()
    data_keep = base / "uninstall-data-keep"
    data_keep.mkdir()
    (data_keep / "acpc.db").write_text("dummy", encoding="utf-8")

    bin_keep = install_dir / "acpc-keep"
    shutil.copy2(acpc_binary(), bin_keep)
    denied = subprocess.run(
        [str(bin_keep), "--data-dir", str(data_keep), "uninstall"],
        stdin=subprocess.DEVNULL,
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert denied.returncode != 0 and "--yes" in denied.stderr, (
        f"non-interactive uninstall without --yes should fail: {denied.stderr}"
    )
    assert bin_keep.exists(), "binary should remain when uninstall is refused"

    removed_bin_only = subprocess.run(
        [str(bin_keep), "--data-dir", str(data_keep), "uninstall", "--yes"],
        stdin=subprocess.DEVNULL,
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert removed_bin_only.returncode == 0, f"uninstall --yes failed: {removed_bin_only.stderr}"
    assert not bin_keep.exists(), "binary should be deleted"
    assert (data_keep / "acpc.db").exists(), "local data should be kept without --purge"

    fake_home = base / "fake-home"
    fake_home.mkdir()
    bashrc = fake_home / ".bashrc"
    bashrc.write_text(
        f'export FOO=1\nexport PATH="{install_dir}:$PATH"\n',
        encoding="utf-8",
    )
    data_purge = base / "uninstall-data-purge"
    data_purge.mkdir()
    (data_purge / "acpc.db").write_text("dummy", encoding="utf-8")
    bin_purge = install_dir / "acpc-purge"
    shutil.copy2(acpc_binary(), bin_purge)

    purged = subprocess.run(
        [str(bin_purge), "--data-dir", str(data_purge), "uninstall", "--purge", "-y"],
        stdin=subprocess.DEVNULL,
        env={**os.environ, "HOME": str(fake_home)},
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert purged.returncode == 0, f"uninstall --purge -y failed: {purged.stderr}"
    assert not bin_purge.exists(), "binary should be deleted on purge"
    assert not data_purge.exists(), "data dir should be deleted on purge"
    assert bashrc.read_text(encoding="utf-8") == "export FOO=1\n", (
        f"PATH line should be stripped from .bashrc: {bashrc.read_text(encoding='utf-8')!r}"
    )


def check_fullscreen_zero_arg_and_fusion(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"hello tui\r")
        wait_screen(screen, pump, "echo(model-alpha): hello tui")
        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        assert "1-tier (Solo)" in screen() and "2-tier (Lead + Workers)" in screen(), (
            f"mode row missing tier options:\n{screen()}"
        )
        os.write(fd, b"\x1b[C")
        wait_screen(screen, pump, "unsaved changes")
        assert "Worker" in screen(), f"right-arrow did not switch draft to 2-tier:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Discard unsaved changes?")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        os.write(fd, b"/harnesses\r")
        wait_screen(screen, pump, "Configured")
        assert "ACP Registry" in screen(), f"/harnesses alias did not open /connect:\n{screen()}"
        close_overlay_with_esc(fd, pump, screen, "Configured")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        os.write(fd, b"/model\r")
        wait_screen(screen, pump, "Topology & Delegation")
        os.write(fd, b"\t")
        pump(0.2)
        os.write(fd, b"\x1b[B")
        pump(0.15)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Tier Model")
        assert "Alpha Fast" in screen() and "Beta Deep" in screen(), (
            f"model picker rows missing:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        pump(0.3)
        close_overlay_with_esc(fd, pump, screen, "Topology & Delegation")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        os.write(fd, b"/help\r")
        wait_screen(screen, pump, "Commands")
        os.write(fd, b"\x1b")
        pump(0.2)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"fullscreen TUI exited with {code}: {out[-400:]}"
    assert "echo(model-alpha)" in out and "hello tui" in out, f"missing echoed response: {out[-400:]}"
    assert "1-tier (Solo)" in out and "2-tier (Lead + Workers)" in out, f"missing /tiers mode row: {out[-500:]}"
    assert "Configured" in out and "ACP Registry" in out, f"missing /connect panes: {out[-500:]}"
    assert "Alpha Fast" in out and "Beta Deep" in out, f"missing model picker rows: {out[-500:]}"
    assert "local ACP meta-harness" not in out and "Quick actions" not in out, (
        f"hype wording still rendered: {out[:500]}"
    )


def seed_history_boundary(data_dir, cwd, count):
    connection = sqlite3.connect(data_dir / "acpc.db")
    session_id = str(uuid.uuid4())
    connection.execute(
        "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?, ?, ?)",
        (session_id, str(cwd), int(time.time() * 1000) + count),
    )

    def write(seq, kind, payload):
        connection.execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?, ?, ?, ?)",
            (session_id, seq, kind, json.dumps(payload, separators=(",", ":"))),
        )

    write(1, "session_created", {"kind": "session_created"})
    write(
        2,
        "harness_bound",
        {
            "kind": "harness_bound",
            "harness_id": "main",
            "native_session_id": "sess-single",
            "cwd": str(cwd),
        },
    )
    for seq in range(3, count - 1):
        write(
            seq,
            "agent_update",
            {
                "kind": "agent_update",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "x"},
                },
            },
        )
    write(
        count - 1,
        "agent_update",
        {
            "kind": "agent_update",
            "update": {
                "sessionUpdate": "agent_message",
                "content": {"type": "text", "text": f"boundary-{count}"},
            },
        },
    )
    write(count, "prompt_finished", {"kind": "prompt_finished"})
    connection.commit()
    connection.close()


def check_history_page_boundaries(cwd, data_dir):
    for count in (255, 256, 257, 513):
        seed_history_boundary(data_dir, cwd, count)

        def interact(fd, pump, text):
            deadline = time.monotonic() + 6.0
            while time.monotonic() < deadline:
                pump(0.15)
                if f"boundary-{count}" in text():
                    break
            os.write(fd, b"\x03")
            pump(0.15)
            os.write(fd, b"\x03")
            pump(0.2)

        code, out = run_pty(
            [
                str(acpc_binary()),
                "--cwd",
                str(cwd),
                "--data-dir",
                str(data_dir),
                "--continue",
            ],
            interact,
        )
        assert code == 0, f"history boundary {count} exited with {code}: {out[-400:]}"
        assert f"boundary-{count}" in out, f"history boundary {count} missing tail: {out[-600:]}"
        assert "History refresh failed" not in out, f"history boundary {count} refresh error: {out[-600:]}"

def seed_turn_history(data_dir, cwd, turns=13, bulky_first_turn=False, stale_approval=False):
    connection = sqlite3.connect(data_dir / "acpc.db")
    session_id = str(uuid.uuid4())
    connection.execute(
        "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?, ?, ?)",
        (session_id, str(cwd), int(time.time() * 1000)),
    )

    seq = 0

    def write(kind, payload):
        nonlocal seq
        seq += 1
        connection.execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?, ?, ?, ?)",
            (session_id, seq, kind, json.dumps(payload, separators=(",", ":"))),
        )

    write("session_created", {"kind": "session_created"})
    write(
        "harness_bound",
        {
            "kind": "harness_bound",
            "harness_id": "main",
            "native_session_id": "sess-single",
            "cwd": str(cwd),
        },
    )
    for turn in range(turns):
        turn_id = str(uuid.uuid4())
        write(
            "prompt_submitted",
            {"kind": "prompt_submitted", "text": f"question-{turn}", "turn_id": turn_id},
        )
        if stale_approval and turn == 0:
            write(
                "permission_requested",
                {
                    "kind": "permission_requested",
                    "card": {
                        "decision_id": str(uuid.uuid4()),
                        "title": "stale approval must not be actionable",
                        "can_approve": True,
                        "can_deny": True,
                        "can_always_this_session": True,
                    },
                },
            )
        chunks = 10000 if bulky_first_turn and turn == 0 else 1
        for _ in range(chunks):
            write(
                "agent_update",
                {
                    "kind": "agent_update",
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "x"},
                    },
                },
            )
        write(
            "agent_update",
            {
                "kind": "agent_update",
                "update": {
                    "sessionUpdate": "agent_message",
                    "content": {"type": "text", "text": f"answer-{turn}"},
                },
            },
        )
        write("prompt_finished", {"kind": "prompt_finished", "turn_id": turn_id})
    connection.commit()
    connection.close()
    return session_id


def mutate_history_replacement(data_dir):
    connection = sqlite3.connect(data_dir / "acpc.db")
    row = connection.execute("SELECT logical_session_id, MAX(seq) FROM session_events GROUP BY logical_session_id").fetchone()
    assert row is not None
    session_id, seq = row

    def write(kind, payload):
        nonlocal seq
        seq += 1
        connection.execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?, ?, ?, ?)",
            (session_id, seq, kind, json.dumps(payload, separators=(",", ":"))),
        )

    def agent(update):
        write("agent_update", {"kind": "agent_update", "update": update})

    agent({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "outdated replacement source"}]})
    agent({"sessionUpdate": "tool_call", "toolCallId": "remove-tool", "title": "temporary tool", "status": "running"})
    agent({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "replacement survived tool"}]})
    agent({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": [{"type": "text", "text": "deleted message marker"}]})
    agent({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": None})
    agent({"sessionUpdate": "tool_call_update", "toolCallId": "remove-tool", "status": "deleted"})
    connection.commit()
    connection.close()


def check_history_replacement_deletion_and_live_decision(cwd, data_dir):
    seed_turn_history(data_dir, cwd, turns=13)
    mutate_history_replacement(data_dir)

    def interact(fd, pump, text, screen):
        wait_screen(screen, pump, "replacement survived tool", timeout=8.0)
        for stale in ("outdated replacement source", "deleted message marker", "temporary tool"):
            assert stale not in screen(), f"{stale} visible on screen:\n{screen()}"
            assert stale not in text(), f"{stale} painted in output stream"
        os.write(fd, b"approval keep\r")
        wait_screen(screen, pump, "live approval survives paging", timeout=6.0)
        deadline = time.monotonic() + 10.0
        while "answer-0" not in screen() and time.monotonic() < deadline:
            os.write(fd, b"\x1b[5~")
            pump(0.1)
        assert "answer-0" in screen(), f"older page missing:\n{screen()}"
        assert "live approval survives paging" in screen(), (
            f"live decision lost after paging:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir), "--continue"],
        interact,
        with_screen=True,
    )
    assert code == 0, f"replacement/decision history exited with {code}: {out[-600:]}"


def close_after(fd, pump, text, marker, timeout=6.0, ctrl_c_count=2):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        pump(0.15)
        if marker in text():
            break
    for _ in range(ctrl_c_count):
        os.write(fd, b"\x03")
        pump(0.15)
    pump(0.1)


def check_lazy_launch_and_failed_draft(cwd, data_dir, fail_data_dir, temp_base):
    marker = temp_base / "agent-started"
    env = {"ACPC_AGENT_START_MARKER": str(marker)}

    def interact(fd, pump, text):
        pump(0.8)
        assert not marker.exists(), "harness process started before the first prompt"
        os.write(fd, b"lazy launch draft\r")
        close_after(fd, pump, text, "echo(model-alpha): lazy launch draft", ctrl_c_count=3)

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        extra_env=env,
    )
    assert code == 0, f"lazy launch TUI exited with {code}: {out[-500:]}"
    assert marker.exists(), "first prompt did not launch the harness process"
    assert "echo(model-alpha):lazylaunchdraft" in "".join(out.split()), f"deferred prompt was not sent: {out[-600:]}"

    def failed_interact(fd, pump, text):
        pump(0.8)
        os.write(fd, b"keep this draft\r")
        close_after(fd, pump, text, "Launch failed", ctrl_c_count=3)

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(fail_data_dir)],
        failed_interact,
    )
    assert code == 0, f"failed launch TUI exited with {code}: {out[-500:]}"
    assert "Launch failed" in out, f"missing launch failure notice: {out[-600:]}"
    assert "keepthisdraft" in "".join(out.split()), f"failed launch did not preserve draft: {out[-600:]}"


def check_large_history_paging_and_checkpoint(cwd, data_dir):
    seed_turn_history(data_dir, cwd, bulky_first_turn=True)

    def interact(fd, pump, text):
        close_after(fd, pump, text, "answer-12", timeout=8.0)

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir), "--continue"],
        interact,
    )
    assert code == 0, f"large history open exited with {code}: {out[-500:]}"
    assert "answer-12" in out, f"latest marker missing from 10000-row history: {out[-600:]}"
    assert "answer-0" not in out, f"oldest turn unexpectedly included in latest page: {out[-600:]}"

    connection = sqlite3.connect(data_dir / "acpc.db")
    row = connection.execute(
        "SELECT head, state_json, facts_json, checksum FROM session_history_checkpoints LIMIT 1"
    ).fetchone()
    assert row is not None, "opening latest history did not create a checkpoint"
    original_checksum = row[3]
    connection.execute("UPDATE session_history_checkpoints SET checksum = 'corrupted'")
    connection.commit()
    connection.close()

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir), "--continue"],
        interact,
    )
    assert code == 0, f"mutated checkpoint open exited with {code}: {out[-500:]}"
    assert "answer-12" in out, f"mutated checkpoint prevented correct rebuild: {out[-600:]}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    repaired = connection.execute(
        "SELECT checksum FROM session_history_checkpoints LIMIT 1"
    ).fetchone()
    connection.close()
    assert repaired is not None and repaired[0] != "corrupted", "mutated checkpoint was not rebuilt"
    assert repaired[0] == original_checksum, f"rebuilt checkpoint changed unexpectedly: {repaired[0]} != {original_checksum}"

    def older_interact(fd, pump, _text, screen):
        deadline = time.monotonic() + 8.0
        while time.monotonic() < deadline:
            pump(0.15)
            if "answer-12" in screen():
                break
        assert "answer-0" not in screen(), "older turn visible before paging"
        deadline = time.monotonic() + 8.0
        while "answer-0" not in screen() and time.monotonic() < deadline:
            os.write(fd, b"\x1b[5~")
            pump(0.08)
        assert "answer-0" in screen(), f"older page did not load:\n{screen()}"
        exit_tui(fd, pump)

    code, out, final_screen = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir), "--continue"],
        older_interact,
        with_screen=True,
    )
    assert code == 0, f"older history paging exited with {code}: {out[-500:]}"
    assert "answer-0" in final_screen, f"older page did not load: {final_screen}"


def check_offline_history_hides_stale_approval(cwd, data_dir):
    seed_turn_history(data_dir, cwd, turns=13, stale_approval=True)

    def interact(fd, pump, text):
        close_after(fd, pump, text, "answer-12")

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir), "--continue"],
        interact,
    )
    assert code == 0, f"stale approval history exited with {code}: {out[-500:]}"
    assert "answer-12" in out, f"history missing in stale approval check: {out[-600:]}"
    assert "stale approval must not be actionable" not in out, (
        f"offline history surfaced a stale approval: {out[-700:]}"
    )


def check_history_commit_failure(cwd, data_dir):
    connection = sqlite3.connect(data_dir / "acpc.db")
    connection.execute(
        "CREATE TRIGGER aborting_agent_update BEFORE INSERT ON session_events "
        "WHEN NEW.kind = 'agent_update' BEGIN SELECT RAISE(ABORT, 'forced history failure'); END"
    )
    connection.commit()
    connection.close()

    def interact(fd, pump, text):
        pump(0.8)
        os.write(fd, b"trigger write failure\r")
        deadline = time.monotonic() + 7.0
        while time.monotonic() < deadline:
            pump(0.15)
            current = text()
            if "forced history failure" in current or "Session driver stopped" in current:
                break
        for _ in range(3):
            os.write(fd, b"\x03")
            pump(0.15)
        pump(0.1)

    code, out = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
    )
    assert code == 0, f"commit failure TUI exited with {code}: {out[-500:]}"
    assert "forced history failure" in out or "Session driver stopped" in out, (
        f"commit failure was not surfaced: {out[-800:]}"
    )


def wait_screen(screen, pump, marker, timeout=6.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        pump(0.08)
        if marker in screen():
            return
    raise AssertionError(f"missing {marker!r} on screen:\n{screen()}")


def close_overlay_with_esc(fd, pump, screen, marker):
    for _ in range(5):
        os.write(fd, b"\x1b")
        pump(0.3)
        if marker not in screen():
            return
    raise AssertionError(f"overlay did not close; {marker!r} still visible:\n{screen()}")


def wait_screen_clear(screen, pump, markers, timeout=6.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        pump(0.08)
        if not any(marker in screen() for marker in markers):
            return
    raise AssertionError(f"markers {markers!r} still on screen:\n{screen()}")


def mouse_move(fd, col, row):
    os.write(fd, f"\x1b[<35;{col};{row}M".encode())


def mouse_click(fd, col, row):
    os.write(fd, f"\x1b[<0;{col};{row}M".encode())
    os.write(fd, f"\x1b[<0;{col};{row}m".encode())


def mouse_drag(fd, start_col, end_col, row):
    os.write(fd, f"\x1b[<0;{start_col};{row}M".encode())
    os.write(fd, f"\x1b[<32;{end_col};{row}M".encode())
    os.write(fd, f"\x1b[<0;{end_col};{row}m".encode())


def mouse_drag_rows(fd, start_col, start_row, end_col, end_row):
    os.write(fd, f"\x1b[<0;{start_col};{start_row}M".encode())
    os.write(fd, f"\x1b[<32;{end_col};{end_row}M".encode())
    os.write(fd, f"\x1b[<0;{end_col};{end_row}m".encode())


def exit_tui(fd, pump):
    for _ in range(3):
        os.write(fd, b"\x03")
        pump(0.15)
    pump(0.1)


def check_a4_keyboard_effort_theme_mouse(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"hello a4\r")
        wait_screen(screen, pump, "echo(model-alpha): hello a4")
        os.write(fd, b"markdown test\r")
        wait_screen(screen, pump, "fn main() {}")
        for marker in (
            "Title",
            "• item with bold and code",
            "Name  │ Count",
            "alpha │    12",
            "[copy]",
        ):
            assert marker in screen(), f"missing markdown rendering {marker!r}:\n{screen()}"
        echo_row = next(
            idx + 1 for idx, line in enumerate(screen().splitlines()) if "echo(model-alpha): hello a4" in line
        )
        mouse_drag(fd, 4, 24, echo_row)
        wait_screen(screen, pump, "Copied (1 line(s), 20 chars)")

        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        pump(0.5)
        os.write(fd, b"\t")
        pump(0.2)
        os.write(fd, b"\x1b[B")
        pump(0.15)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Lead Tier Model")
        os.write(fd, b"\x1b[B")
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Low")
        os.write(fd, b"\x1b[C")
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Medium")
        os.write(fd, b"\x1b[D")
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Low")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "unsaved changes")
        assert "model-alpha" in screen(), f"draft lead model missing after picker choice:\n{screen()}"
        os.write(fd, b"\t")
        pump(0.15)
        os.write(fd, b"\t")
        pump(0.15)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        for _ in range(2):
            os.write(fd, b"\x1b.")
            pump(0.15)
            os.write(fd, b"\x1b,")
            pump(0.15)
        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        os.write(fd, b"\t")
        pump(0.25)
        effort_row = next(
            (line for line in screen().splitlines() if "Effort" in line and "model" not in line.lower()),
            "",
        )
        assert " low" in effort_row and "medium" not in effort_row and "high" not in effort_row, (
            f"removed Alt effort bindings changed saved effort: {effort_row!r}\n{screen()}"
        )
        close_overlay_with_esc(fd, pump, screen, "Topology & Delegation")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        os.write(fd, b"/theme 16-color\r")
        wait_screen(screen, pump, "Theme: 16-color")
        os.write(fd, b"/theme high-contrast\r")
        wait_screen(screen, pump, "Theme: high-contrast")
        os.write(fd, b"/theme dark\r")
        wait_screen(screen, pump, "Theme: dark")
        os.write(fd, b"/theme light\r")
        wait_screen(screen, pump, "Theme: light")

        os.write(fd, b"/connect\r")
        wait_screen(screen, pump, "● Configured")
        pump(0.6)
        os.write(fd, b"\x1b[C")
        wait_screen(screen, pump, "● ACP Registry")
        os.write(fd, b"\x1b[D")
        wait_screen(screen, pump, "● Configured")
        close_overlay_with_esc(fd, pump, screen, "Configured")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        os.write(fd, b"\x1b[C")
        wait_screen(screen, pump, "unsaved changes")
        assert "Delegation" in screen(), f"delegation row missing in 2-tier draft:\n{screen()}"
        assert "Flexible" in screen() and "Coordinator" in screen(), (
            f"delegation policy toggle missing:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Discard unsaved changes?")
        os.write(fd, b"\x1b")
        pump(0.4)
        assert "Discard unsaved changes?" not in screen(), (
            f"second Esc did not keep editing:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Discard unsaved changes?")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        pump(0.4)
        assert "\n    Worker" not in screen(), f"Esc silently saved the unsaved tier change:\n{screen()}"
        close_overlay_with_esc(fd, pump, screen, "Topology & Delegation")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        mouse_click(fd, 106, 32)
        os.write(fd, b"\x1b[B" * 20)
        wait_screen(screen, pump, "Ctrl+C")
        assert "Alt+," not in screen() and "Alt+." not in screen(), (
            f"removed Alt effort hints still visible in help:\n{screen()}"
        )
        assert "Ctrl+S" not in screen(), f"removed Ctrl+S hint still visible in help:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        status_line = screen().splitlines()[0] if screen().splitlines() else ""
        assert "copy" not in status_line.lower(), (
            f"copy-mode text visible in status bar: {status_line!r}\n{screen()}"
        )
        assert "copy:on" not in screen(), f"copy:on indicator visible:\n{screen()}"
        before = screen()
        os.write(fd, b"\x13")
        pump(0.5)
        assert "copy:on" not in screen() and screen() == before, (
            f"Ctrl+S still toggles copy mode:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, raw, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        include_raw=True,
        with_screen=True,
    )
    assert code == 0, f"A4 TUI exited with {code}: {out[-500:]}"
    for sequence in (
        "48;2;20;27;25",
        "48;2;248;246;239",
    ):
        assert sequence in raw, f"missing exact theme color {sequence} in raw terminal output"
    connection = sqlite3.connect(data_dir / "acpc.db")
    theme = connection.execute("SELECT theme FROM local_settings LIMIT 1").fetchone()
    effort = connection.execute(
        "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'"
    ).fetchone()
    connection.close()
    assert theme is not None and theme[0] == "light", f"theme was not persisted: {theme}"
    assert effort is not None and effort[0] == "low", f"effort was not persisted: {effort}"
    loading_at = raw.find("Loading clients")
    configured_at = raw.find("● Configured")
    assert loading_at >= 0 and configured_at > loading_at, (
        "connect did not render its loading state before the loaded catalog"
    )

    def reopen_interact(fd, pump, _text, screen):
        pump(0.7)
        assert "main/model-alpha" in screen(), (
            f"tier-resolved harness header missing:\n{screen()}"
        )
        os.write(fd, b"effort probe\r")
        wait_screen(screen, pump, "effort(low)")
        assert "main/model-alpha · low" in screen(), (
            f"restored effort missing from reopened session header:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, reopen_raw, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        reopen_interact,
        include_raw=True,
        with_screen=True,
    )
    assert code == 0, f"persisted-theme reopen exited with {code}: {out[-400:]}"
    assert "48;2;248;246;239" in reopen_raw, "persisted light theme was not active on first repaint"


def check_setup_split_mouse_selection(cwd, data_dir):
    def interact(fd, pump, text, screen):
        pump(0.8)
        os.write(fd, b"/connect\r")
        wait_screen(screen, pump, "+ Add custom harness")
        lines = screen().splitlines()
        header = next(
            (row, line)
            for row, line in enumerate(lines)
            if "Configured" in line and "ACP Registry" in line and "│" in line
        )
        divider_col = header[1].index("│") + 1
        add_row = next(
            row + 1 for row, line in enumerate(lines) if "+ Add custom harness" in line
        )
        add_col = lines[add_row - 1].index("+ Add custom harness") + 1
        mouse_drag_rows(fd, add_col, add_row, divider_col + 14, add_row + 3)
        pump(0.6)
        payloads = re.findall(r"\x1b\]52;c;([A-Za-z0-9+/=]+)\x07", text())
        assert payloads, f"connect split drag produced no OSC52 copy:\n{screen()}"
        copied = base64.b64decode(payloads[-1]).decode("utf-8", errors="replace")
        assert "+ Add custom harness" in copied and "Sync" in copied, (
            f"connect split copy missing configured pane rows: {copied!r}\n{screen()}"
        )
        assert "Not synced" not in copied and "Filter (/)" not in copied and "│" not in copied, (
            f"connect split copy leaked the divider or right pane: {copied!r}\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, raw, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        include_raw=True,
        with_screen=True,
    )
    assert code == 0, f"connect split selection TUI exited with {code}: {out[-500:]}"


def check_setup_model_picker_per_model_effort(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        pump(0.6)
        os.write(fd, b"\t")
        pump(0.15)
        os.write(fd, b"\t")
        wait_screen(screen, pump, "Harness Defaults")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Default Model for 'main'", timeout=3.0)
        wait_screen(screen, pump, "Beta Deep", timeout=5.0)
        assert "Alpha Fast" in screen() and "Beta Deep" in screen() and "Orchestrator" in screen(), (
            f"probed model rows missing from tiers picker:\n{screen()}"
        )
        os.write(fd, b"\x1b[B")
        pump(0.3)
        os.write(fd, b"\x1b[B")
        wait_screen_clear(screen, pump, ("Probing 'main'", "Loading models"), timeout=6.0)
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Medium", timeout=3.0)
        for _ in range(2):
            os.write(fd, b"\x1b[C")
            pump(0.08)
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Xhigh", timeout=2.0)
        os.write(fd, b"\x1b[B")
        wait_screen_clear(screen, pump, ("Probing 'main'", "Loading models"), timeout=6.0)
        wait_screen(screen, pump, "Effort not supported", timeout=2.0)
        os.write(fd, b"\x1b[A")
        wait_screen(screen, pump, "Effort (ACP thought_level): ● Xhigh", timeout=2.0)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "unsaved changes", timeout=3.0)
        os.write(fd, b"\t")
        pump(0.15)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Type a message to start the session", timeout=6.0)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"tiers model picker TUI exited with {code}: {out[-500:]}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    default_model = connection.execute(
        "SELECT default_model FROM harnesses WHERE harness_id = 'main'"
    ).fetchone()
    effort = connection.execute(
        "SELECT thought_level FROM harness_model_effort WHERE harness_id = 'main' AND model_id = 'model-beta'"
    ).fetchone()
    probed = dict(
        connection.execute(
            "SELECT model_id, COUNT(*) FROM harness_model_effort_options WHERE harness_id = 'main' GROUP BY model_id"
        ).fetchall()
    )
    probe_marks = {
        row[0]
        for row in connection.execute(
            "SELECT model_id FROM harness_model_effort_probes WHERE harness_id = 'main'"
        ).fetchall()
    }
    connection.close()
    assert default_model is not None and default_model[0] == "model-beta", (
        f"default model was not persisted: {default_model}"
    )
    assert effort is not None and effort[0] == "xhigh", f"model effort was not persisted: {effort}"
    assert probed.get("model-beta") == 4, f"beta effort options were not cached per model: {probed}"
    assert "model-orchestrator" in probe_marks and "model-orchestrator" not in probed, (
        f"empty orchestrator effort probe was not remembered: marks={probe_marks} options={probed}"
    )


def check_a4_structured_form(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"form test\r")
        wait_screen(screen, pump, "ACP v2 Structured Form")
        os.write(fd, b"\x06")
        wait_screen(screen, pump, "[form 1]")
        os.write(fd, b"\x06")
        wait_screen(screen, pump, "ACP v2 Structured Form")
        assert "Service*" in screen() and "Replicas*" in screen() and "Enabled*" in screen() and "Tier*" in screen(), (
            f"typed form fields missing:\n{screen()}"
        )
        assert "2" in screen() and "[x] true" in screen() and "‹ Small ›" in screen(), (
            f"schema defaults were not seeded:\n{screen()}"
        )
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Field 'Service' is required.")
        os.write(fd, b"ab")
        pump(0.1)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "That answer does not match the requested form; the form is still open.")
        os.write(fd, b"c")
        pump(0.08)
        os.write(fd, b"\x1b[B")
        pump(0.08)
        os.write(fd, b"\x1b[B")
        pump(0.08)
        os.write(fd, b" ")
        pump(0.08)
        os.write(fd, b"\x1b[B")
        pump(0.08)
        os.write(fd, b"\x1b[C")
        pump(0.08)
        assert "[ ] false" in screen() and "‹ Large ›" in screen(), (
            f"boolean/enum controls did not update:\n{screen()}"
        )
        os.write(fd, b"\r")
        wait_screen(screen, pump, "form:abc:2:false:large")
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"structured form TUI exited with {code}: {out[-500:]}"
    assert "form:abc:2:false:large" in final, f"accepted form answer missing:\n{final}"


def check_interactive_ux_upgrades(cwd, data_dir):
    os.makedirs(cwd / "src", exist_ok=True)
    (cwd / "src" / "main.rs").write_text("fn main() {}\n")
    (cwd / "README.md").write_text("seed\n")

    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"alpha beta")
        pump(0.08)
        os.write(fd, b"\x1b[1;5D")
        pump(0.08)
        os.write(fd, b"mid \r")
        wait_screen(screen, pump, "echo(model-alpha): alpha mid beta")
        assert "main/model-alpha" in screen(), f"harness/model attribution missing:\n{screen()}"

        os.write(fd, b"\x1b[Z")
        wait_screen(screen, pump, "mode:Allow Edits")
        os.write(fd, b"\x1b[Z")
        wait_screen(screen, pump, "mode:Auto")
        os.write(fd, b"\x1b[Z")
        wait_screen(screen, pump, "mode:Bypass")
        os.write(fd, b"approval keep\r")
        wait_screen(screen, pump, "approval done")

        os.write(fd, b"@READ")
        wait_screen(screen, pump, "README.md", timeout=4.0)
        assert " Files " in screen(), f"file completion popup missing:\n{screen()}"
        os.write(fd, b"\x1b[B")
        pump(0.1)
        os.write(fd, b"\t")
        pump(0.3)
        assert "@README.md" in screen(), (
            f"accept did not insert the completed path:\n{screen()}"
        )
        for _ in range(11):
            os.write(fd, b"\x7f")
            pump(0.02)
        pump(0.2)

        os.write(fd, b"/th")
        wait_screen(screen, pump, "Switch terminal color theme")
        os.write(fd, b"\t")
        pump(0.3)
        assert "/theme " in screen().replace(" ", " ") or "/theme" in screen(), (
            f"Tab did not complete the slash command:\n{screen()}"
        )
        for _ in range(8):
            os.write(fd, b"\x7f")
            pump(0.03)

        pasted = "\n".join(f"line {index}" for index in range(30))
        os.write(fd, b"\x1b[200~" + pasted.encode() + b"\x1b[201~")
        pump(0.5)
        assert "[Pasted #1 · 30 lines]" in screen(), (
            f"large paste did not collapse into a chip:\n{screen()}"
        )
        os.write(fd, b" chip probe\r")
        wait_screen(screen, pump, "line 5", timeout=5.0)

        os.write(fd, b"question test\r")
        wait_screen(screen, pump, "Which storage engine?")
        assert "SQLite" in screen() and "Embedded file database" in screen(), (
            f"question options or descriptions missing:\n{screen()}"
        )
        pump(0.3)
        os.write(fd, b"n")
        pump(0.08)
        os.write(fd, b"fast path\r")
        pump(0.1)
        os.write(fd, b"2")
        wait_screen(screen, pump, "Target platforms?")
        os.write(fd, b"1")
        pump(0.08)
        os.write(fd, b"2")
        pump(0.08)
        os.write(fd, b"\t")
        wait_screen(screen, pump, "Review answers")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "q:postgres:fast path:linux,macos")
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"interactive UX upgrades TUI exited with {code}: {out[-500:]}"
    assert "q:postgres:fast path:linux,macos" in final, f"question submission missing:\n{final}"


def check_question_form_acceptance(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)

        os.write(fd, b"question one\r")
        wait_screen(screen, pump, "Pick the only option?")
        assert "Single choice" in screen(), f"single-choice badge missing:\n{screen()}"
        assert "○" in screen(), f"single-choice radio glyphs missing:\n{screen()}"
        assert "[ ] Q1" not in screen() and "✓ Submit" not in screen(), (
            f"single-question form still shows redundant tabs:\n{screen()}"
        )
        pump(0.3)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "one:alpha")

        os.write(fd, b"question test\r")
        wait_screen(screen, pump, "Which storage engine?")
        assert "Single choice" in screen(), f"single-choice badge missing:\n{screen()}"
        assert "○" in screen(), f"radio glyphs missing:\n{screen()}"
        assert "1-9/Enter select" in screen(), f"single-choice footer missing:\n{screen()}"
        os.write(fd, b"n")
        os.write(fd, b"storage note")
        os.write(fd, b"\r")
        pump(0.1)
        os.write(fd, b"3")
        wait_screen(screen, pump, "type custom answer")
        assert "Which storage engine?" in screen(), (
            f"question title scrolled away while editing Other:\n{screen()}"
        )
        assert "Esc back to options" in screen(), f"Other footer missing:\n{screen()}"
        os.write(fd, b"custom storage")
        os.write(fd, b"\x1b")
        pump(0.12)
        assert "Cancel questions?" not in screen(), (
            f"Esc inside Other opened cancel confirmation instead of leaving edit mode:\n{screen()}"
        )
        os.write(fd, b"\r")
        pump(0.08)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Target platforms?")
        assert "Multiple choice" in screen(), f"multi-choice badge missing:\n{screen()}"
        assert "☐" in screen(), f"multi-choice checkbox glyphs missing:\n{screen()}"
        assert "Space/1-9 toggle" in screen(), f"multi-choice footer missing:\n{screen()}"
        os.write(fd, b"1")
        pump(0.06)
        os.write(fd, b"2")
        pump(0.06)
        assert "☑" in screen(), f"checked multi-choice glyph missing:\n{screen()}"
        os.write(fd, b"n")
        os.write(fd, b"platform note")
        assert "Target platforms?" in screen(), (
            f"question title scrolled away while editing a note:\n{screen()}"
        )
        os.write(fd, b"\r")
        pump(0.08)
        os.write(fd, b"\t")
        wait_screen(screen, pump, "Review answers")
        assert "custom storage" in screen(), f"custom Other missing from review:\n{screen()}"
        pump(0.3)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "q:custom storage:storage note:linux,macos:platform note", timeout=6.0)
        flat = " ".join(screen().split())
        assert "Which storage engine?: custom storage" in flat, (
            f"custom Other summary did not use the parent question title:\n{screen()}"
        )
        assert "note: storage note" in flat, f"question note missing from summary:\n{screen()}"
        assert "Other: custom storage" not in flat, (
            f"custom Other summary used the companion field title:\n{screen()}"
        )

        os.write(fd, b"question test\r")
        wait_screen(screen, pump, "Single choice")
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Cancel questions?")
        os.write(fd, b"\x1b")
        pump(0.12)
        assert "Cancel questions?" not in screen(), (
            f"Esc did not dismiss cancel confirmation:\n{screen()}"
        )
        assert "Single choice" in screen(), f"form closed instead of resuming edit:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Cancel questions?")
        os.write(fd, b"n")
        pump(0.12)
        assert "Cancel questions?" not in screen(), (
            f"N did not dismiss cancel confirmation:\n{screen()}"
        )
        assert "Single choice" in screen(), f"N closed the form:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Cancel questions?")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Form cancelled", timeout=4.0)
        pump(1.0)
        assert "Single choice" not in screen(), (
            f"cancelled form re-opened while resolution was in flight:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"question form acceptance TUI exited with {code}: {out[-500:]}"
    assert "q:custom storage:storage note:linux,macos:platform note" in final, (
        f"custom question submission missing:\n{final}"
    )


def screen_row(text, marker):
    for index, line in enumerate(text.splitlines()):
        if marker in line:
            return index
    return None


def check_scroll_anchoring(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"stream test\r")
        wait_screen(screen, pump, "stream-line-012", timeout=4.0)
        os.write(fd, b"\x1b[5~")
        pump(0.15)
        before = screen_row(screen(), "stream-line-012")
        assert before is not None, f"anchor line missing after scrolling up:\n{screen()}"
        pump(0.55)
        after = screen_row(screen(), "stream-line-012")
        assert after == before, (
            f"streaming dragged the viewport while the user was scrolled up: before row {before}, after row {after}:\n{screen()}"
        )
        assert "new" in screen() and "↓" in screen(), (
            f"unread jump-to-bottom pill missing while scrolled up:\n{screen()}"
        )
        os.write(fd, b"\x1b[F")
        wait_screen(screen, pump, "stream end", timeout=4.0)
        pump(0.35)
        bottom_row = screen_row(screen(), "stream end")
        assert bottom_row is not None, f"stream end missing after jumping to bottom:\n{screen()}"
        assert "↓" not in screen(), f"unread pill remained after jumping to bottom:\n{screen()}"
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"scroll anchoring TUI exited with {code}: {out[-500:]}"
    assert "stream end" in final, f"stream output missing:\n{final}"


def check_hover_highlight(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"detail test\r")
        wait_screen(screen, pump, "detail done")
        pump(0.3)
        terminal = screen.__self__
        lines = terminal.lines()
        row = next(
            (index for index, line in enumerate(lines) if "▸ Thinking" in line),
            None,
        )
        assert row is not None, f"thinking fold row missing:\n{screen()}"
        mouse_move(fd, 12, row + 1)
        pump(0.35)
        line = terminal.lines()[row]
        content_width = max(1, len(line) - 1)
        visible = [
            index for index, ch in enumerate(line[:content_width]) if not ch.isspace()
        ]
        assert visible, f"thinking fold row became blank after hover:\n{screen()}"
        first, last = visible[0], visible[-1]
        backgrounds = terminal.bg_grid[row][first : last + 1]
        expected = ("indexed", 238)
        missing = [
            (first + offset, bg)
            for offset, bg in enumerate(backgrounds)
            if bg != expected
        ]
        assert not missing, (
            f"hover highlight is chopped or missing inside columns {first}..={last}: {missing[:12]}\n{line!r}\n{screen()}"
        )
        trailing = terminal.bg_grid[row][last + 1 : content_width]
        assert all(bg != expected for bg in trailing), (
            f"hover highlight spilled past the end of the content span at column {last}:\n{line!r}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"hover highlight TUI exited with {code}: {out[-500:]}"
    assert "detail done" in final, f"detail output missing:\n{final}"


def check_composer_keyboard_parity(cwd, data_dir):
    echoes_seen = []

    def interact(fd, pump, _text, screen):
        pump(0.8)

        def echo_count():
            return screen().count("echo(model-alpha):")

        def stage(label, keys, expected):
            before = echo_count()
            for chunk in keys:
                os.write(fd, chunk)
                pump(0.15)
            os.write(fd, b"\r")
            deadline = time.monotonic() + 6.0
            while time.monotonic() < deadline:
                pump(0.1)
                if echo_count() > before:
                    break
            assert echo_count() > before, f"{label}: no echo arrived:\n{screen()}"
            lines = [line for line in screen().splitlines() if "echo(model-alpha)" in line]
            echoes_seen.append((label, lines[-1].strip()))
            assert expected in lines[-1], (
                f"{label}: expected {expected!r} in echo: {lines[-1].strip()!r}\n{screen()}"
            )

        stage("ctrl+backspace word", [b"aa bb", b"\x1b[127;5u", b"cc"], "echo(model-alpha): aa cc")
        stage(
            "ctrl+backspace punctuation run",
            [b"ab--cd", b"\x1b[127;5u", b"\x1b[127;5u", b"X"],
            "echo(model-alpha): abX",
        )
        stage("ctrl+left", [b"red blue", b"\x1b[1;5D", b"X"], "echo(model-alpha): red Xblue")
        stage("ctrl+right", [b"red blue", b"\x1b[H", b"\x1b[1;5C", b"X"], "echo(model-alpha): red Xblue")
        stage("alt+left", [b"go far", b"\x1b[1;3D", b"X"], "echo(model-alpha): go Xfar")
        stage("alt+right", [b"go far", b"\x1b[H", b"\x1b[1;3C", b"X"], "echo(model-alpha): go Xfar")
        stage("ctrl+delete", [b"big dog", b"\x1b[H", b"\x1b[3;5~"], "echo(model-alpha): dog")
        stage("alt+backspace", [b"aa bb", b"\x1b\x7f", b"cc"], "echo(model-alpha): aa cc")
        stage("alt+delete", [b"big dog", b"\x1b[H", b"\x1b[3;3~"], "echo(model-alpha): dog")
        stage("home end", [b"mid", b"\x1b[H", b"X", b"\x1b[F", b"Y"], "echo(model-alpha): XmidY")
        stage("undo redo", [b"abc", b"\x1a", b"\x1a", b"\x19"], "echo(model-alpha): ab")
        stage("ctrl+u is unbound", [b"keep", b"\x15"], "echo(model-alpha): keep")

        before = echo_count()
        for chunk in (b"l1", b"\x1b\r", b"l2", b"\x1b[1;5H", b"S", b"\x1b[1;5F", b"E"):
            os.write(fd, chunk)
            pump(0.15)
        os.write(fd, b"\r")
        deadline = time.monotonic() + 6.0
        while time.monotonic() < deadline:
            pump(0.1)
            if echo_count() > before:
                break
        assert echo_count() > before, f"ctrl+home/end echo never arrived:\n{screen()}"
        assert "Sl1" in screen() and "l2E" in screen(), (
            f"ctrl+home/end did not jump to document boundaries:\n{screen()}"
        )

        before = echo_count()
        for chunk in (b"k1", b"\x1b\r", b"k2", b"\x1b[H", b"X"):
            os.write(fd, chunk)
            pump(0.15)
        os.write(fd, b"\r")
        deadline = time.monotonic() + 6.0
        while time.monotonic() < deadline:
            pump(0.1)
            if echo_count() > before:
                break
        assert echo_count() > before, f"line-home echo never arrived:\n{screen()}"
        assert "Xk2" in screen(), (
            f"plain Home did not stop at the start of the visual line:\n{screen()}"
        )

        os.write(fd, b"/resume\r")
        wait_screen(screen, pump, "Enter resume")
        os.write(fd, b"alpha beta")
        pump(0.3)
        os.write(fd, b"\x1b[127;5u")
        pump(0.3)
        os.write(fd, b"gamma")
        pump(0.3)
        assert "alpha gamma" in screen(), (
            f"overlay search input did not word-delete like the composer:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        pump(0.3)
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
        rows=80,
    )
    assert code == 0, f"keyboard parity TUI exited with {code}: {out[-500:]}"
    assert len(echoes_seen) == 12, f"not all echo stages completed: {echoes_seen}"


def check_mid_turn_steering(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"slow steer\r")
        trace_path = Path(data_dir).parent / (Path(data_dir).name + ".trace")
        assert wait_harness_prompt(trace_path, pump), "steering harness did not receive its first prompt"
        os.write(fd, b"mid correction\r")
        wait_screen(screen, pump, "mid correction", timeout=2.0)
        wait_screen(screen, pump, "steer-echo:mid correction", timeout=6.0)
        for index in range(11):
            prompt = f"replay filler {index}"
            os.write(fd, prompt.encode() + b"\r")
            wait_screen(screen, pump, f"echo(model-alpha): {prompt}", timeout=3.0)
        os.write(fd, b"/resume\r")
        wait_screen(screen, pump, "Enter resume")
        pump(0.3)
        os.write(fd, b"\x1b[B")
        pump(0.2)
        os.write(fd, b"\r")
        pump(1.2)
        os.write(fd, b"\x1b[H")
        pump(0.3)
        assert "slow steer" in screen() and "mid correction" in screen(), (
            f"native steering turn incomplete after resume replay:\n{screen()}"
        )
        assert screen().count("› mid correction") == 1, (
            f"steered user prompt rendered zero times or duplicated after replay:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
        rows=80,
    )
    assert code == 0, f"mid-turn steering TUI exited with {code}: {out[-500:]}"
    assert "steer-echo:mid correction" in final, f"steered reply missing:\n{final}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    rows = connection.execute(
        "SELECT kind, payload FROM session_events ORDER BY seq"
    ).fetchall()
    connection.close()
    submitted = [json.loads(payload) for kind, payload in rows if kind == "prompt_submitted"]
    assert len(submitted) == 13, f"expected steered turn plus replay filler submissions: {rows}"
    assert submitted[0].get("text") == "slow steer", f"unexpected first submission: {submitted}"
    assert submitted[1].get("text") == "mid correction", f"unexpected steered submission: {submitted}"
    assert submitted[0].get("turn_id") and submitted[0].get("turn_id") == submitted[1].get("turn_id"), (
        f"steered input did not join the active turn: {submitted}"
    )
    assert submitted[1].get("steered") is True, f"steering metadata missing: {submitted}"
    assert submitted[1].get("source_turn_id") and submitted[1].get("source_turn_id") != submitted[1].get("turn_id"), (
        f"steered source queue metadata missing: {submitted}"
    )
    cancelled = [kind for kind, _payload in rows if kind in ("prompt_cancel_requested", "prompt_cancelled")]
    assert not cancelled, f"native steering cancelled the active turn: {rows}"


def check_mid_turn_idle_requeue(cwd, data_dir):
    trace_path = Path(data_dir).parent / "steer-idle.trace"

    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"slow steer\r")
        assert wait_harness_prompt(trace_path, pump), "idle-steering harness did not receive its first prompt"
        os.write(fd, b"first idle\r")
        pump(0.15)
        os.write(fd, b"second idle\r")
        wait_screen(screen, pump, "steer-echo:missing", timeout=5.0)
        wait_screen(screen, pump, "echo(model-alpha): first idle", timeout=5.0)
        wait_screen(screen, pump, "echo(model-alpha): second idle", timeout=5.0)
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"idle steering requeue TUI exited with {code}: {out[-500:]}"
    assert "echo(model-alpha): second idle" in final, f"idle steered input missing:\n{final}"
    steered_texts = []
    for line in trace_path.read_text(encoding="utf-8").splitlines():
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("method") != "session/steer":
            continue
        prompt = ((msg.get("params") or {}).get("prompt") or [])
        if prompt:
            steered_texts.append(prompt[0].get("text"))
    assert steered_texts.count("first idle") == 1, (
        f"idle steering input was re-forwarded or dropped: {steered_texts}"
    )
    assert steered_texts.count("second idle") == 1, (
        f"follow-up steering input was re-forwarded or dropped: {steered_texts}"
    )


def check_mid_turn_cancel_fallback(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"slow cancel\r")
        trace_path = Path(data_dir).parent / "steer-fallback.trace"
        assert wait_harness_prompt(trace_path, pump), "cancel fallback harness did not receive its first prompt"
        os.write(fd, b"follow up\r")
        wait_screen(screen, pump, "Cancelling turn", timeout=2.0)
        wait_screen(screen, pump, "echo(model-alpha): follow up", timeout=5.0)
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"mid-turn fallback TUI exited with {code}: {out[-500:]}"
    assert "echo(model-alpha): follow up" in final, f"fallback prompt missing:\n{final}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    rows = connection.execute(
        "SELECT kind, payload FROM session_events ORDER BY seq"
    ).fetchall()
    connection.close()
    kinds = [kind for kind, _payload in rows]
    assert "prompt_cancel_requested" in kinds, f"fallback did not request cancellation: {rows}"
    assert "prompt_cancelled" in kinds, f"fallback cancellation was not persisted: {rows}"
    submitted = [json.loads(payload) for kind, payload in rows if kind == "prompt_submitted"]
    assert len(submitted) == 2, f"expected original plus fallback submissions: {rows}"
    assert submitted[0].get("turn_id") != submitted[1].get("turn_id"), (
        f"fallback prompt reused the cancelled turn: {submitted}"
    )


def check_mid_turn_orchestration(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"slow steer\r")
        trace_path = Path(data_dir).parent / "orch-steer-lead.trace"
        assert wait_harness_prompt(trace_path, pump), "orchestrated lead did not receive its first prompt"
        os.write(fd, b"mid correction\r")
        wait_screen(screen, pump, "mid correction", timeout=2.0)
        wait_screen(screen, pump, "steer-echo:mid correction", timeout=6.0)
        wait_screen(screen, pump, "Type a message · / commands · @ files", timeout=4.0)
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"orchestrated mid-turn steering TUI exited with {code}: {out[-500:]}"
    assert "steer-echo:mid correction" in final, f"orchestrated steered reply missing:\n{final}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    rows = connection.execute(
        "SELECT kind, payload FROM session_events ORDER BY seq"
    ).fetchall()
    connection.close()
    submitted = [json.loads(payload) for kind, payload in rows if kind == "prompt_submitted"]
    assert len(submitted) == 2, f"expected original plus steered submissions: {rows}"
    assert submitted[0].get("turn_id") and submitted[0].get("turn_id") == submitted[1].get("turn_id"), (
        f"orchestrated steering did not join the active turn: {submitted}"
    )
    assert submitted[1].get("steered") is True, f"orchestrated steering metadata missing: {submitted}"
    cancelled = [kind for kind, _payload in rows if kind in ("prompt_cancel_requested", "prompt_cancelled")]
    assert not cancelled, f"orchestrated native steering cancelled the active turn: {rows}"


def slash_popup_row(lines, cmd):
    for line in lines:
        stripped = line.strip().lstrip("\u2502\u25b8").strip()
        if stripped.startswith(cmd + " ") or stripped == cmd:
            return stripped
    return ""


def check_connect_login_flow(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"/connect\r")
        wait_screen(screen, pump, "Configured")
        pump(0.5)
        for _ in range(3):
            os.write(fd, b"\x1b[B")
            pump(0.1)
        os.write(fd, b"l")
        wait_screen(screen, pump, "Harness login completed", timeout=6.0)
        os.write(fd, b"\x1b")
        pump(0.3)
        os.write(fd, b"\x1b")
        pump(0.3)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"connect login TUI exited with {code}: {out[-500:]}"
    assert "https://auth.example.invalid/device" in out and "ABCD-1234" in out, (
        f"device flow details never rendered in the login view: {out[-600:]}"
    )


def check_tiers_inline_controls(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"warm up\r")
        wait_screen(screen, pump, "echo(model-alpha): warm up")
        os.write(fd, b"/tiers\r")
        wait_screen(screen, pump, "Topology & Delegation")
        wait_screen(screen, pump, "Harness Defaults")
        pump(0.4)
        os.write(fd, b"\t")
        pump(0.25)
        os.write(fd, b"\r")
        pump(0.4)
        assert "● main" in screen(), f"harness dropdown did not open inline:\n{screen()}"
        os.write(fd, b"\x1b[B")
        pump(0.12)
        os.write(fd, b"\r")
        pump(0.3)
        harness_row = next(
            (line for line in screen().splitlines() if "Harness" in line and "Enter pick" in line),
            "",
        )
        assert "worker" in harness_row, f"dropdown pick did not retarget the tier harness: {harness_row!r}\n{screen()}"
        assert "unsaved changes" in screen(), f"dirty badge missing after harness pick:\n{screen()}"
        os.write(fd, b"\r")
        pump(0.3)
        os.write(fd, b"\x1b[A")
        pump(0.1)
        os.write(fd, b"\r")
        pump(0.3)
        assert "unsaved changes" not in screen(), (
            f"reselecting the original harness should restore the clean draft:\n{screen()}"
        )
        harness_row = next(
            (line for line in screen().splitlines() if "Harness" in line and "Enter pick" in line),
            "",
        )
        assert "main" in harness_row, f"roundtrip did not restore main: {harness_row!r}\n{screen()}"

        os.write(fd, b"\x1b[B")
        pump(0.12)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Tier Model", timeout=3.0)
        wait_screen(screen, pump, "Alpha Fast", timeout=4.0)
        os.write(fd, b"\x1b[B")
        wait_screen_clear(screen, pump, ("Probing 'main'", "Loading models"), timeout=6.0)
        os.write(fd, b"\r")
        pump(0.4)
        assert "unsaved changes" in screen(), f"dirty badge missing after model pick:\n{screen()}"
        os.write(fd, b"\x1b[B")
        pump(0.15)
        effort_row = next(
            (line for line in screen().splitlines() if "Effort" in line and "step" in line),
            "",
        )
        assert effort_row and "inherit" not in effort_row, (
            f"effort row did not adopt the picker effort: {effort_row!r}\n{screen()}"
        )
        for _ in range(4):
            os.write(fd, b"\x1b[D")
            pump(0.1)
        effort_row = next(
            (line for line in screen().splitlines() if "Effort" in line and "step" in line),
            "",
        )
        assert " low" in effort_row and "medium" not in effort_row, (
            f"inline effort stepping did not clamp at low: {effort_row!r}\n{screen()}"
        )
        os.write(fd, b"\t")
        pump(0.15)
        os.write(fd, b"\t")
        pump(0.15)
        for _ in range(3):
            os.write(fd, b"\x1b[A")
            pump(0.08)
        os.write(fd, b"\x1b[B")
        pump(0.1)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Type a message · / commands · @ files", timeout=6.0)
        os.write(fd, b"effort probe\r")
        wait_screen(screen, pump, "effort(low)", timeout=8.0)

        os.write(fd, b"/connect\r")
        wait_screen(screen, pump, "Configured")
        pump(0.5)
        os.write(fd, b"\x1b[B")
        pump(0.1)
        os.write(fd, b"\x1b[B")
        pump(0.1)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "\u25cf lead", timeout=6.0)
        os.write(fd, b"\x1b")
        pump(0.3)
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "lead/", timeout=8.0)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"tiers inline controls TUI exited with {code}: {out[-500:]}"
    connection = sqlite3.connect(data_dir / "acpc.db")
    effort = connection.execute(
        "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'"
    ).fetchone()
    lead = connection.execute("SELECT lead_harness_id FROM local_settings LIMIT 1").fetchone()
    connection.close()
    assert effort is not None and effort[0] == "low", f"inline effort was not persisted: {effort}"
    assert lead is not None and lead[0] == "lead", f"connect activation did not persist lead harness: {lead}"


def check_slash_command_aliases(cwd, data_dir):
    def type_text(fd, pump, text):
        for ch in text:
            os.write(fd, ch.encode())
            pump(0.04)

    def clear_composer(fd, pump, count):
        for _ in range(count):
            os.write(fd, b"\x7f")
            pump(0.03)

    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"seed turn\r")
        wait_screen(screen, pump, "echo(model-alpha): seed turn")

        os.write(fd, b"/")
        wait_screen(screen, pump, "Connect, configure, and authenticate")
        for cmd in ("/connect", "/tiers", "/theme", "/resume", "/new", "/bridge", "/copy", "/fork"):
            assert slash_popup_row(screen().splitlines(), cmd), (
                f"canonical {cmd} missing from slash popup rows:\n{screen()}"
            )
        for _ in range(10):
            os.write(fd, b"\x1b[B")
            pump(0.06)
        for cmd in ("/export", "/tree", "/help"):
            assert slash_popup_row(screen().splitlines(), cmd), (
                f"canonical {cmd} missing after scrolling slash popup:\n{screen()}"
            )
        assert "/setup" not in screen() and "/switch" not in screen(), (
            f"retired commands still visible in slash popup:\n{screen()}"
        )
        assert "Alias for" not in screen(), (
            f"legacy alias-copy rows still visible in slash popup:\n{screen()}"
        )
        assert "(alias" not in screen(), (
            f"bare slash popup should not render alias badges:\n{screen()}"
        )
        clear_composer(fd, pump, 1)
        pump(0.2)

        type_text(fd, pump, "/fusion")
        wait_screen(screen, pump, "(alias /fusion)")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Topology & Delegation")
        close_overlay_with_esc(fd, pump, screen, "Topology & Delegation")

        type_text(fd, pump, "/effort")
        wait_screen(screen, pump, "(alias /effort)")
        clear_composer(fd, pump, 7)
        pump(0.2)
        type_text(fd, pump, "/model")
        wait_screen(screen, pump, "(alias /model)")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Topology & Delegation")
        close_overlay_with_esc(fd, pump, screen, "Topology & Delegation")

        type_text(fd, pump, "/harnesses")
        wait_screen(screen, pump, "(alias /harnesses)")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Configured")
        close_overlay_with_esc(fd, pump, screen, "Configured")
        type_text(fd, pump, "/login")
        wait_screen(screen, pump, "(alias /login)")
        rows = [line for line in screen().splitlines() if "(alias /login)" in line]
        assert rows and "/connect" in rows[0], (
            f"/login alias did not resolve to /connect:\n{screen()}"
        )
        clear_composer(fd, pump, 6)
        pump(0.2)

        type_text(fd, pump, "/rewind")
        wait_screen(screen, pump, "(alias /rewind)")
        rows = [line for line in screen().splitlines() if "(alias /rewind)" in line]
        assert rows and "/tree" in rows[0], (
            f"/rewind alias did not resolve to /tree:\n{screen()}"
        )
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Conversation tree", timeout=4.0)
        close_overlay_with_esc(fd, pump, screen, "Conversation tree")

        type_text(fd, pump, "/config")
        pump(0.5)
        assert "(alias" not in screen(), f"/config produced a bogus alias match:\n{screen()}"
        assert "Configure 1/2/3-tier" not in screen(), (
            f"/config bogusly matched the /tiers row:\n{screen()}"
        )
        clear_composer(fd, pump, 7)
        pump(0.2)

        type_text(fd, pump, "/e")
        wait_screen(screen, pump, "Export transcript as Markdown")
        lines = screen().splitlines()
        export_row = next(
            idx for idx, line in enumerate(lines) if "Export transcript as Markdown" in line
        )
        tiers_row = next(
            (idx for idx, line in enumerate(lines) if "(alias /effort)" in line),
            len(lines),
        )
        assert export_row < tiers_row, (
            f"/e ranked the /effort alias above canonical /export:\n{screen()}"
        )
        clear_composer(fd, pump, 2)
        pump(0.2)

        os.write(fd, b"/help\r")
        wait_screen(screen, pump, "Ctrl+C")
        assert "/connect" in screen() and "/tiers" in screen(), (
            f"dynamic help missing canonical commands:\n{screen()}"
        )
        assert "/setup" not in screen() and "/switch" not in screen(), (
            f"dynamic help still lists retired commands:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        pump(0.3)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"slash alias TUI exited with {code}: {out[-500:]}"


def check_conversation_commands(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"turn one\r")
        wait_screen(screen, pump, "echo(model-alpha): turn one")
        os.write(fd, b"code sample\r")
        wait_screen(screen, pump, "here is code")
        os.write(fd, b"turn three\r")
        wait_screen(screen, pump, "echo(model-alpha): turn three")

        os.write(fd, b"/copy\r")
        wait_screen(screen, pump, "Copied message")
        os.write(fd, b"/copy code\r")
        wait_screen(screen, pump, "Copied code block")
        os.write(fd, b"/copy all\r")
        wait_screen(screen, pump, "Copied transcript")

        os.write(fd, b"/export\r")
        wait_screen(screen, pump, "Exported transcript")

        os.write(fd, b"/tree\r")
        wait_screen(screen, pump, "onversation")
        assert "turn one" in screen() or "turn 1" in screen() or "#1" in screen(), (
            f"tree overlay missing turn rows:\n{screen()}"
        )

        Path(cwd).joinpath("rewind-marker.txt").write_text("untouched", encoding="utf-8")
        os.write(fd, b"\x1b[H")
        pump(0.2)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Forked into session")
        pump(0.8)
        assert Path(cwd).joinpath("rewind-marker.txt").read_text(encoding="utf-8") == "untouched", (
            "rewind modified workspace files"
        )
        assert "turn one" in screen(), (
            f"rewound transcript missing the turn-1 prefix:\n{screen()}"
        )
        assert "turn three" not in screen(), (
            f"rewound transcript still shows turns past the rewind point:\n{screen()}"
        )

        os.write(fd, b"branch alpha\r")
        wait_screen(screen, pump, "echo(model-alpha): branch alpha")

        os.write(fd, b"/tree\r")
        wait_screen(screen, pump, "1 branch")
        assert "branch alpha" in screen(), (
            f"tree overlay missing new-turn preview:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        pump(0.2)

        os.write(fd, b"/fork\r")
        wait_screen(screen, pump, "Forked into session")
        pump(0.8)
        assert "turn one" in screen() and "echo(model-alpha): branch alpha" in screen(), (
            f"full fork transcript incomplete:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"conversation commands TUI exited with {code}: {out[-500:]}"
    exports = list(Path(cwd).glob("acpc-session-*.md"))
    assert exports, f"/export wrote no file in {cwd}"
    content = exports[0].read_text(encoding="utf-8")
    assert "turn one" in content and "echo(model-alpha): turn three" in content, (
        f"export content incomplete:\n{content[:400]}"
    )
    assert "print('hello')" in content, f"export missing tool/code content:\n{content[:400]}"

    connection = sqlite3.connect(data_dir / "acpc.db")
    lineage = connection.execute(
        "SELECT logical_session_id, parent_session_id, fork_seq FROM sessions ORDER BY created_at_ms"
    ).fetchall()
    connection.close()
    forks = [row for row in lineage if row[1] is not None]
    assert len(forks) >= 2, f"expected at least two forked sessions, got {lineage}"
    roots = [row[0] for row in lineage if row[1] is None]
    rewind_fork = forks[0]
    head_fork = forks[1]
    assert rewind_fork[1] in roots, f"rewind fork parent is not the root session: {lineage}"
    assert head_fork[1] == rewind_fork[0], (
        f"head fork should descend from the rewound session: {lineage}"
    )
    assert rewind_fork[2] is not None and head_fork[2] is not None, (
        f"fork rows missing fork_seq linkage: {lineage}"
    )


def check_module05_acceptance(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)

        os.write(fd, b"detail test\r")
        wait_screen(screen, pump, "detail done")
        pump(0.4)
        assert "detail-output-visible-only-in-full-mode" not in screen(), (
            f"concise mode leaked full tool output:\n{screen()}"
        )
        assert "thinking deeply about the detail test" not in screen(), (
            f"concise mode leaked thinking text:\n{screen()}"
        )
        os.write(fd, b"\x0f")
        wait_screen(screen, pump, "detail-output-visible-only-in-full-mode")
        assert "thinking deeply about the detail test" in screen(), (
            f"full mode missing thinking text:\n{screen()}"
        )
        os.write(fd, b"\x0f")
        pump(0.5)
        assert "detail-output-visible-only-in-full-mode" not in screen(), (
            f"second Ctrl+O did not collapse tool output:\n{screen()}"
        )

        os.write(fd, b"markdown link\r")
        wait_screen(screen, pump, "preserving @ on accept")
        assert "file:///" not in screen(), f"raw link url visible:\n{screen()}"
        assert "tmp/plan/01-file.md" in screen(), f"link label missing:\n{screen()}"
        assert "tmp/plan/02-head.md" in screen(), f"heading link label missing:\n{screen()}"

        os.write(fd, b"question bare\r")
        wait_screen(screen, pump, "Bee question?")
        assert "Ay question?" not in screen(), (
            f"questions not in schema order (q_a rendered before q_b):\n{screen()}"
        )
        assert "○" in screen(), f"single-choice radio glyph missing:\n{screen()}"
        assert "( )" not in screen(), f"legacy ASCII radio glyph still rendered:\n{screen()}"
        pump(0.2)
        os.write(fd, b"n")
        wait_screen(screen, pump, "Note")
        os.write(fd, b"bee note\r")
        pump(0.2)
        os.write(fd, b"1")
        wait_screen(screen, pump, "Ay question?")
        os.write(fd, b"1")
        wait_screen(screen, pump, "Dee question?")
        os.write(fd, b"1")
        wait_screen(screen, pump, "Cee question?")
        os.write(fd, b"1")
        wait_screen(screen, pump, "Review answers")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "bare:b1")
        pump(0.5)
        assert "Note: bee note" in screen() or "bee note" in screen(), (
            f"note missing from submitted payload echo:\n{screen()}"
        )
        assert "Bee question?" in screen(), (
            f"Q&A summary missing from transcript after submit:\n{screen()}"
        )
        os.write(fd, b"/resume\r")
        wait_screen(screen, pump, "Enter resume")
        pump(0.3)
        os.write(fd, b"\x1b[B")
        pump(0.2)
        os.write(fd, b"\r")
        pump(1.2)
        assert "Bee question?" in screen() and "bee note" in screen(), (
            f"Q&A summary missing after resume replay:\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        with_screen=True,
    )
    assert code == 0, f"module05 acceptance TUI exited with {code}: {out[-500:]}"


class BridgeServer:
    def __init__(self):
        self.registrations = []
        self.active = 0
        self.lock = threading.Lock()
        self.server = None
        self.port = 0

    def start(self):
        from websockets.sync.server import serve
        self.server = serve(self.handle, "127.0.0.1", 0)
        self.port = self.server.socket.getsockname()[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def handle(self, connection):
        request = connection.request
        path = request.path if request is not None else ""
        auth = ""
        if request is not None:
            auth = request.headers.get("Authorization", "")
        with self.lock:
            self.active += 1
        try:
            for message in connection:
                try:
                    data = json.loads(message)
                except ValueError:
                    continue
                if data.get("type") == "register":
                    with self.lock:
                        self.registrations.append({"id": data.get("id"), "auth": auth, "path": path})
                    connection.send(json.dumps({"type": "registered", "work_id": str(uuid.uuid4())}))
        except Exception:
            pass
        finally:
            with self.lock:
                self.active -= 1

    def count(self):
        with self.lock:
            return len(self.registrations)

    def registration_ids(self):
        with self.lock:
            return [row["id"] for row in self.registrations]

    def active_count(self):
        with self.lock:
            return self.active

    def stop(self):
        if self.server is not None:
            self.server.shutdown()


def wait_bridge_registration(server, pump, count, timeout=10.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        pump(0.2)
        if server.count() >= count:
            return True
    return False


def check_persistent_bridge(cwd, data_dir):
    server = BridgeServer()
    server.start()
    origin = f"http://127.0.0.1:{server.port}"
    token = "pty-bridge-token"
    try:
        def interact_enable(fd, pump, text):
            pump(0.8)
            os.write(fd, b"/bridge\r")
            pump(0.5)
            os.write(fd, origin.encode())
            pump(0.2)
            os.write(fd, b"\t")
            pump(0.2)
            os.write(fd, token.encode())
            pump(0.2)
            os.write(fd, b"\t")
            pump(0.3)
            os.write(fd, b"\r")
            if not wait_bridge_registration(server, pump, 1):
                raise AssertionError(f"bridge did not register after Enable & Connect:\n{text()[-400:]}")
            exit_tui(fd, pump)

        code, out = run_pty(
            [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
            interact_enable,
        )
        assert code == 0, f"bridge enable TUI exited with {code}: {out[-400:]}"
        assert server.count() == 1, f"unexpected registrations: {server.registrations}"
        first = server.registrations[0]
        assert first["auth"] == f"Bearer {token}", f"bridge auth header wrong: {first}"
        assert first["path"] == "/api/remote-works/connect", f"bridge connect path wrong: {first}"
        first_id = first["id"]

        connection = sqlite3.connect(data_dir / "acpc.db")
        row = connection.execute("SELECT bridge_origin, bridge_enabled FROM local_settings WHERE id = 1").fetchone()
        connection.close()
        assert row and row[0] == origin and row[1] == 1, f"bridge settings not persisted: {row}"
        token_path = data_dir / "bridge_token"
        assert token_path.exists(), "bridge token file missing after enable"
        mode = stat.S_IMODE(token_path.stat().st_mode)
        assert mode == 0o600, f"bridge token file permissions {oct(mode)} != 0o600"
        assert token in token_path.read_text(encoding="utf-8"), "bridge token file content mismatch"

        def interact_lifecycle(fd, pump, text):
            if not wait_bridge_registration(server, pump, 2):
                raise AssertionError("bridge did not auto-attach on startup")
            startup_id = server.registration_ids()[1]
            os.write(fd, b"/new\r")
            if not wait_bridge_registration(server, pump, 3):
                raise AssertionError("bridge did not attach to the /new session")
            ids = server.registration_ids()
            assert ids[2] != startup_id, f"/new attach reused the prior session: {ids}"
            new_id = ids[2]
            pump(0.4)
            os.write(fd, b"/resume\r")
            pump(0.6)
            os.write(fd, b"\x1b[B")
            pump(0.2)
            os.write(fd, b"\x1b[B")
            pump(0.2)
            os.write(fd, b"\r")
            if not wait_bridge_registration(server, pump, 4):
                raise AssertionError("bridge did not reattach after /resume")
            ids = server.registration_ids()
            assert ids[3] != new_id, f"/resume attach kept the /new session: {ids}"
            assert ids[3] in (first_id, startup_id), f"/resume attach registered an unexpected session: {ids}"
            pump(0.3)
            os.write(fd, b"/bridge\r")
            pump(0.5)
            os.write(fd, b"\x1b[A")
            pump(0.2)
            os.write(fd, b"\r")
            deadline = time.monotonic() + 5.0
            while time.monotonic() < deadline:
                pump(0.2)
                if server.active_count() == 0:
                    break
            if server.active_count() != 0:
                raise AssertionError("bridge websocket still connected after Disable Bridge")
            exit_tui(fd, pump)

        code, out = run_pty(
            [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
            interact_lifecycle,
        )
        assert code == 0, f"bridge lifecycle TUI exited with {code}: {out[-400:]}"
        assert server.count() == 4, f"unexpected registration sequence: {server.registration_ids()}"

        connection = sqlite3.connect(data_dir / "acpc.db")
        row = connection.execute("SELECT bridge_enabled FROM local_settings WHERE id = 1").fetchone()
        connection.close()
        assert row and row[0] == 0, f"bridge_enabled not cleared after disable: {row}"

        def interact_disabled(fd, pump, text):
            pump(3.0)
            exit_tui(fd, pump)

        before = server.count()
        code, out = run_pty(
            [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
            interact_disabled,
        )
        assert code == 0, f"disabled bridge TUI exited with {code}: {out[-400:]}"
        assert server.count() == before, "bridge auto-attached even though disabled"
    finally:
        server.stop()


def check_plain_features(cwd, data_dir):
    proc = subprocess.run(
        [
            str(acpc_binary()),
            "--plain",
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
        ],
        input="/model\n/model beta\n/model model-beta\n/login\nping model\n",
        text=True,
        capture_output=True,
        timeout=20,
        check=False,
    )
    assert proc.returncode == 0, f"plain feature check failed: {proc.stderr}"
    assert "model-alpha" in proc.stderr and "model-beta" in proc.stderr, (
        f"missing immediate available models on /model: {proc.stderr}"
    )
    assert "Model: model-beta" in proc.stderr, f"missing model switch: {proc.stderr}"
    assert "https://auth.example.invalid/device" in proc.stderr, f"missing login URL: {proc.stderr}"
    assert "ABCD-1234" in proc.stderr, f"missing login device code: {proc.stderr}"
    assert "echo(model-beta): ping model" in proc.stdout, f"missing updated model response: {proc.stdout}"


def check_interactive_orchestration_with_worker_model(cwd, data_dir):
    proc = subprocess.run(
        [
            str(acpc_binary()),
            "--plain",
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
        ],
        input="first orchestrated turn\n",
        text=True,
        capture_output=True,
        timeout=20,
        check=False,
    )
    assert proc.returncode == 0, f"interactive orchestration failed: {proc.stderr}"
    assert "consumer_subscription" in proc.stderr, f"missing consumer ToS warning: {proc.stderr}"
    assert "worker-done(model-beta)" in proc.stderr, (
        f"missing per-tier model worker output on stderr: {proc.stderr}"
    )
    assert "worker-done(model-beta)" not in proc.stdout, (
        f"worker scoped activity polluted the answer stream: {proc.stdout}"
    )


def check_a5_worker_tree_ui(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"a5 tree\r")
        wait_screen(screen, pump, "worker tool")
        assert "running" in screen(), f"worker running status missing:\n{screen()}"
        wait_screen(screen, pump, "lead-final:", timeout=8.0)

        def worker_anchor_done():
            pump(0.15)
            return any(
                "✓" in line and "Worker · helper" in line
                for line in screen().splitlines()
            )

        deadline = time.monotonic() + 8.0
        while time.monotonic() < deadline and not worker_anchor_done():
            pass
        assert worker_anchor_done(), f"worker anchor never reached terminal state:\n{screen()}"
        lines = screen().splitlines()
        left = [line[:74] for line in lines]
        right = [line[75:] for line in lines]
        assert any(
            "✓" in line and "Worker · helper" in line and "check pty" in line and "1 tool" in line
            for line in left
        ), f"inline worker anchor missing:\n{screen()}"
        assert any("↳" in line and "worker-done" in line for line in left), (
            f"inline worker activity detail missing:\n{screen()}"
        )
        standalone = [line for line in left if line.strip() == "worker-done(model-beta): ok"]
        assert len(standalone) == 1, f"worker report missing or duplicated in transcript:\n{screen()}"
        assert not any("worker-done" in line and "lead/" in line for line in left), (
            f"worker answer attributed to the lead:\n{screen()}"
        )
        assert any(
            "Worker · helper" in part and re.search(r"\d+s", part) for part in right
        ), f"right workers HUD row missing:\n{screen()}"
        assert any("128/1000" in part for part in right), (
            f"worker scoped usage missing from HUD:\n{screen()}"
        )
        assert "ctx 256/2000" in screen(), f"lead context usage missing from footer:\n{screen()}"
        assert "0.0120 USD" in screen(), f"rolled-up tree cost missing from footer:\n{screen()}"

        deadline = time.monotonic() + 9.0
        while time.monotonic() < deadline:
            pump(0.3)
        assert "│ Workers" in screen() or "\n Workers" in "\n" + screen(), (
            f"workers pane auto-hid despite topology visibility:\n{screen()}"
        )

        os.write(fd, b"\x1bw")
        wait_screen(screen, pump, "Workers · focused")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Live activity")
        for marker in (
            "Worker · helper",
            "worker/model-beta/medium",
            "ctx 128/1000",
            "Task",
            "Timeline",
            "Dispatched",
            "Reported",
            "worker inspects the task",
            "worker tool",
            "[completed]",
            "worker-done",
        ):
            assert marker in screen(), f"worker inspector missing {marker!r}:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        target = None
        for row, line in enumerate(screen().splitlines()):
            col = line.find("↳")
            if col >= 0 and "worker-done" in line:
                target = (col + 1, row + 1)
                break
        assert target is not None, f"clickable inline worker anchor missing:\n{screen()}"
        mouse_click(fd, *target)
        wait_screen(screen, pump, "Live activity")
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")

        worker_row = None
        for row, line in enumerate(screen().splitlines()):
            if "Worker · hel" in line[75:]:
                worker_row = row + 1
                break
        assert worker_row is not None, f"workers pane row missing for drag probe:\n{screen()}"
        mouse_drag_rows(fd, 78, worker_row, 105, worker_row + 3)
        pump(0.5)
        copied = re.search(r"Copied \((\d+) line\(s\), (\d+) chars\)", screen())
        assert copied, f"workers pane drag produced no copy toast:\n{screen()}"
        drag_lines, drag_chars = int(copied.group(1)), int(copied.group(2))
        assert drag_lines <= 4, f"drag escaped the workers pane rows: {copied.group(0)}\n{screen()}"
        assert drag_chars <= drag_lines * 36, (
            f"dragged text leaked outside the workers pane: {copied.group(0)}\n{screen()}"
        )
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"A5 worker tree TUI exited with {code}: {out[-500:]}"

    def replay_interact(fd, pump, _text, screen):
        wait_screen(screen, pump, "Worker · helper", timeout=6.0)
        os.write(fd, b"\x1bw")
        wait_screen(screen, pump, "Workers · focused")
        assert "Worker · hel" in screen(), f"replayed worker row missing:\n{screen()}"
        os.write(fd, b"\r")
        wait_screen(screen, pump, "worker/model-beta/medium")
        assert "check pty" in screen(), f"replayed dispatched task missing:\n{screen()}"
        assert "worker-done(model-beta): ok" in screen(), (
            f"replayed worker report missing:\n{screen()}"
        )
        os.write(fd, b"\x1b")
        pump(0.2)
        exit_tui(fd, pump)

    replay_cmd = [
        str(acpc_binary()),
        "--cwd",
        str(cwd),
        "--data-dir",
        str(data_dir),
        "--worker",
        "worker",
        "--worker-model",
        "model-beta",
        "--allow-automated-workers",
        "--continue",
    ]
    code, out, _final = run_pty(replay_cmd, replay_interact, with_screen=True)
    assert code == 0, f"A5 replayed worker tree TUI exited with {code}: {out[-500:]}"



def check_a5_failure_status(workspace, data_dir):
    def interact(fd, pump, plain, screen):
        pump(0.8)
        os.write(fd, b"a5 failure")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "failed")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        lines = screen().splitlines()
        failure_rows = [line for line in lines if "Worker · hel" in line and "×" in line]
        assert failure_rows, f"failed worker did not use the failure glyph:\n{screen()}"
        assert not any("✓ Worker · hel" in line for line in lines), (
            f"failed worker rendered as done:\n{screen()}"
        )
        os.write(fd, b"\x1bw")
        wait_screen(screen, pump, "Workers · focused")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "orchestration answer was empty")
        assert "failed" in screen(), f"failure inspector missing failed status:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(workspace),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"A5 failure TUI exited with {code}: {out[-500:]}"




def check_a5_worker_approval_origin(workspace, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"a5 approval\r")
        wait_screen(screen, pump, "Approval needed · Worker · helper", timeout=8.0)
        assert "worker mutating tool" in screen(), f"worker approval title missing:\n{screen()}"
        assert "approval required" in screen(), f"worker approval attention missing from anchors/HUD:\n{screen()}"
        pump(0.35)
        os.write(fd, b"y")
        wait_screen(screen, pump, "lead-final:", timeout=8.0)
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(workspace),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"A5 approval TUI exited with {code}: {out[-500:]}"


def check_a5_anchor_cap_and_failure_priority(workspace, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"a5 batch\r")
        wait_screen(screen, pump, "lead-final:", timeout=10.0)
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        deadline = time.monotonic() + 6.0
        while True:
            pump(0.08)
            left = [line[:76] for line in screen().splitlines()]
            if any("· w5 failed" in line for line in left) and any("worker 'w5' failed" in line for line in left):
                break
            if time.monotonic() >= deadline:
                raise AssertionError(f"failed worker terminal rows missing:\n{screen()}")
        found_anchor = any("× Worker · w5" in line for line in left)
        for _ in range(10):
            if found_anchor:
                break
            os.write(fd, b"\x1b[5~")
            pump(0.12)
            if any("× Worker · w5" in line[:76] for line in screen().splitlines()):
                found_anchor = True
        assert found_anchor, f"failed worker anchor missing from transcript scrollback:\n{screen()}" 
        pane_lines = screen().splitlines()
        pane_workers = {
            name
            for name in ("w1", "w2", "w3", "w4", "w5")
            if any(f"Worker · {name}" in line for line in pane_lines)
        }
        assert len(pane_workers) == 5, f"workers pane does not track all batch workers:\n{screen()}"
        failed_rows = [line for line in pane_lines if "× Worker · w5" in line]
        assert failed_rows, f"failed worker not marked in workers pane:\n{screen()}"
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(workspace),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"A5 anchor cap TUI exited with {code}: {out[-500:]}"


def check_a5_three_tier_and_narrow_strip(cwd, data_dir):
    def interact(fd, pump, _text, screen):
        pump(0.8)
        os.write(fd, b"a5 nested\r")
        wait_screen(screen, pump, "lead-final:", timeout=9.0)
        wait_screen(screen, pump, "Type a message · / commands · @ files", timeout=20.0)
        lines = screen().splitlines()
        hud_start = next(
            (index for index, line in enumerate(lines) if line.strip() == "Workers"),
            0,
        )
        hud_lines = list(enumerate(lines[hud_start + 1 :], start=hud_start + 1))
        middle_rows = [(index, line) for index, line in hud_lines if "Middle · helper" in line]
        worker_rows = [(index, line) for index, line in hud_lines if "Worker · helper" in line]
        assert middle_rows and worker_rows, f"3-tier worker rows missing:\n{screen()}"
        middle_row, middle_line = middle_rows[0]
        worker_row, worker_line = worker_rows[0]
        assert worker_row > middle_row, f"worker row is not tree-ordered below middle:\n{screen()}"
        assert worker_line.find("Worker · helper") > middle_line.find("Middle · helper"), (
            f"nested worker row is not indented below middle:\n{screen()}"
        )
        wait_screen(screen, pump, "128/1000", timeout=9.0)
        lines = screen().splitlines()

        os.write(fd, b"\x1bw")
        wait_screen(screen, pump, "Workers · focused")
        os.write(fd, b"\r")
        wait_screen(screen, pump, "middle/model-alpha/medium")
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        os.write(fd, b"\x1b[B")
        pump(0.15)
        os.write(fd, b"\r")
        wait_screen(screen, pump, "worker/model-beta/medium")
        assert "nested check" in screen(), f"nested worker task missing in inspector:\n{screen()}"
        os.write(fd, b"\x1b")
        wait_screen(screen, pump, "Type a message · / commands · @ files")
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(cwd),
            "--data-dir",
            str(data_dir),
            "--harness",
            "lead",
            "--middle",
            "middle",
            "--middle-model",
            "model-alpha",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        interact,
        with_screen=True,
        cols=80,
    )
    assert code == 0, f"A5 narrow 3-tier TUI exited with {code}: {out[-500:]}"


def check_bare_command_autodetect(cwd, data_dir, bin_dir):
    subcmd_bin = bin_dir / "mock-subcmd"
    subcmd_bin.write_text(
        f'#!/bin/sh\nif [ "$1" = "acp" ]; then\n  exec "{sys.executable}" "{SCRIPT}" --mock-agent\nfi\nexit 1\n',
        encoding="utf-8",
    )
    subcmd_bin.chmod(0o755)

    bare_bin = bin_dir / "mock-bare"
    bare_bin.write_text(
        f'#!/bin/sh\nif [ "$#" -eq 0 ]; then\n  exec "{sys.executable}" "{SCRIPT}" --mock-agent\nfi\nexit 1\n',
        encoding="utf-8",
    )
    bare_bin.chmod(0o755)

    env = {**os.environ, "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}"}

    def add_harness(fd, pump, screen, command):
        os.write(fd, b"\r")
        wait_screen(screen, pump, "Command", timeout=3.0)
        os.write(fd, command.encode())
        pump(0.3)
        for _ in range(5):
            os.write(fd, b"\x1b[B")
            pump(0.1)
        os.write(fd, b"\r")
        wait_screen(screen, pump, f"Saved '{command}'", timeout=10.0)

    def interact(fd, pump, _text, screen):
        wait_screen(screen, pump, "+ Add custom harness", timeout=5.0)
        pump(0.4)
        add_harness(fd, pump, screen, "mock-subcmd")
        for _ in range(6):
            os.write(fd, b"\x1b[A")
            pump(0.08)
        add_harness(fd, pump, screen, "mock-bare")
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [str(acpc_binary()), "--cwd", str(cwd), "--data-dir", str(data_dir)],
        interact,
        extra_env={"PATH": env["PATH"]},
        with_screen=True,
    )
    assert code == 0, f"autodetect TUI exited with {code}: {out[-600:]}"

    listed = subprocess.run(
        [str(acpc_binary()), "--data-dir", str(data_dir), "harness", "list"],
        env=env,
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )
    assert listed.returncode == 0, f"harness list failed: {listed.stderr}"
    assert "mock-subcmd\tmock-subcmd acp" in listed.stdout or "mock-subcmd (default)\tmock-subcmd acp" in listed.stdout, (
        f"expected bare command to auto-detect `acp` arg: {listed.stdout!r}\nSCREEN:\n{out[-800:]}"
    )
    assert "mock-bare\tmock-bare\n" in listed.stdout or "mock-bare\tmock-bare\t" in listed.stdout, (
        f"expected standalone binary to fall back to bare command: {listed.stdout!r}\nSCREEN:\n{out[-800:]}"
    )


def check_mode_downgrade_clears_grants(workspace, data_dir):
    connection = sqlite3.connect(str(data_dir / "acpc.db"))
    try:
        connection.execute("UPDATE local_settings SET approval_mode = 'auto' WHERE id = 1")
        connection.commit()
    finally:
        connection.close()

    def interact(fd, pump, _text, screen):
        pump(0.8)
        wait_screen(screen, pump, "mode:Auto", timeout=6.0)
        os.write(fd, b"hello\r")
        wait_screen(screen, pump, "Update notes", timeout=8.0)
        pump(0.3)
        os.write(fd, b"a")
        wait_screen(screen, pump, "stage done", timeout=8.0)
        os.write(fd, b"\x1b[Z")
        wait_screen(screen, pump, "mode:Bypass", timeout=6.0)
        os.write(fd, b"\x1b[Z")
        wait_screen(screen, pump, "mode:Manual", timeout=6.0)
        os.write(fd, b"again\r")
        wait_screen(screen, pump, "Update notes", timeout=8.0)
        pump(0.3)
        os.write(fd, b"y")
        wait_screen(screen, pump, "stage done", timeout=8.0)
        exit_tui(fd, pump)

    code, out, _final = run_pty(
        [
            str(acpc_binary()),
            "--cwd",
            str(workspace),
            "--data-dir",
            str(data_dir),
            "--harness",
            "approval",
        ],
        interact,
        with_screen=True,
    )
    assert code == 0, f"downgrade PTY exited with {code}: {out[-500:]}"
    connection = sqlite3.connect(str(data_dir / "acpc.db"))
    try:
        session_rows = connection.execute("SELECT logical_session_id FROM sessions").fetchall()
    finally:
        connection.close()
    assert len(session_rows) == 1, f"downgrade session rows mismatch: {session_rows}"
    replay = subprocess.run(
        [str(acpc_binary()), "--data-dir", str(data_dir), "--replay", session_rows[0][0]],
        capture_output=True, text=True, timeout=15,
    )
    assert replay.returncode == 0, f"downgrade replay failed: {replay.stderr}"
    events = [json.loads(line) for line in replay.stdout.splitlines() if line.strip()]
    decisions = [
        event.get("decision")
        for event in events
        if event.get("kind") == "permission_resolved"
    ]
    assert decisions == ["always_this_session", "approve"], f"downgrade decisions mismatch: {decisions}; events={events}"


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--mock-agent":
        mock_agent()
        return
    if len(sys.argv) > 1 and sys.argv[1] == "--mock-login":
        mock_login()
        return

    if len(sys.argv) > 2 and sys.argv[1] == "--check":
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            workspace = base / "work"
            workspace.mkdir()
            if sys.argv[2] == "setup-split":
                seed_harness(
                    acpc_binary(),
                    base / "data-setup-split",
                    "main",
                    sys.executable,
                    args=[str(SCRIPT), "--mock-agent"],
                    env={"ACPC_PTY_ROLE": "single"},
                    default=True,
                )
                check_setup_split_mouse_selection(workspace, base / "data-setup-split")
                print("setup split PTY check passed")
                return
            raise SystemExit(f"unknown PTY check: {sys.argv[2]}")

    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        workspace = base / "work"
        workspace.mkdir()

        check_first_run_onboarding(workspace, base / "data-empty")
        bin_dir = base / "bin"
        bin_dir.mkdir()
        check_bare_command_autodetect(workspace, base / "data-autodetect", bin_dir)
        check_registry_sync_consent_and_probe(workspace, base / "data-registry", bin_dir)
        check_self_update(base)
        check_uninstall(base)

        for folder in ("data-pty", "data-plain", "data-orch", "data-failed", "data-large", "data-stale", "data-poison", "data-lazy", "data-decision", "data-a4", "data-a4-form", "data-ux", "data-m05", "data-a5", "data-a5-3", "data-a5-fail", "data-a5-batch", "data-a5-approval", "data-slash", "data-inline", "data-login", "data-keys"):
            data_dir = base / folder
            seed_harness(
                acpc_binary(),
                data_dir,
                "main",
                sys.executable,
                args=[str(SCRIPT), "--mock-agent"],
                env={
                    "ACPC_PTY_ROLE": "single",
                    **({"ACPC_AGENT_START_MARKER": str(base / "agent-started")} if folder == "data-lazy" else {}),
                },
                login_command=sys.executable,
                login_args=[str(SCRIPT), "--mock-login"],
                default=True,
            )
            seed_harness(
                acpc_binary(),
                data_dir,
                "lead",
                sys.executable,
                args=[str(SCRIPT), "--mock-agent"],
                env={
                    "ACPC_PTY_ROLE": "lead",
                    **({"ACPC_LEAD_TASK": "fail worker"} if folder == "data-a5-fail" else {}),
                    **({"ACPC_LEAD_TASK": "approval worker"} if folder == "data-a5-approval" else {}),
                    **({"ACPC_LEAD_BATCH": "1"} if folder == "data-a5-batch" else {}),
                },
            )
            seed_harness(
                acpc_binary(),
                data_dir,
                "worker",
                sys.executable,
                args=[str(SCRIPT), "--mock-agent"],
                env={
                    "ACPC_PTY_ROLE": "worker",
                    **({"ACPC_WORKER_DELAY": "0.8"} if folder in ("data-a5", "data-a5-3") else {}),
                },
                consumer_subscription=True,
            )

        seed_harness(
            acpc_binary(),
            base / "data-setup-picker",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={"ACPC_PTY_ROLE": "single"},
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-steer",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={
                "ACPC_PTY_ROLE": "single",
                "ACPC_MOCK_STEER": "1",
                "ACPC_MOCK_STEER_DELAY": "0.9",
                "ACPC_MOCK_TRACE": str(base / "data-steer.trace"),
            },
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-steer-fallback",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={"ACPC_PTY_ROLE": "single", "ACPC_MOCK_TRACE": str(base / "steer-fallback.trace")},
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-steer-prompt",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={
                "ACPC_PTY_ROLE": "single",
                "ACPC_MOCK_MID_PROMPTS": "1",
                "ACPC_MOCK_TRACE": str(base / "data-steer-prompt.trace"),
            },
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-steer-idle",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={
                "ACPC_PTY_ROLE": "single",
                "ACPC_MOCK_STEER": "1",
                "ACPC_MOCK_STEER_IDLE": "1",
                "ACPC_MOCK_TRACE": str(base / "steer-idle.trace"),
            },
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-devin-shaped",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={
                "ACPC_PTY_ROLE": "single",
                "ACPC_MOCK_MID_PROMPTS": "1",
                "ACPC_MOCK_VERSION": "1",
                "ACPC_MOCK_TRACE": str(base / "data-devin-shaped.trace"),
            },
            default=True,
        )

        seed_harness(
            acpc_binary(),
            base / "data-orch-steer",
            "lead",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={
                "ACPC_PTY_ROLE": "lead",
                "ACPC_MOCK_STEER": "1",
                "ACPC_MOCK_TRACE": str(base / "orch-steer-lead.trace"),
            },
        )
        seed_harness(
            acpc_binary(),
            base / "data-orch-steer",
            "worker",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={"ACPC_PTY_ROLE": "worker"},
        )

        for folder in ("data-a5", "data-a5-3"):
            seed_harness(
                acpc_binary(),
                base / folder,
                "middle",
                sys.executable,
                args=[str(SCRIPT), "--mock-agent"],
                env={"ACPC_PTY_ROLE": "middle"},
            )

        seed_harness(
            acpc_binary(),
            base / "data-failed",
            "missing",
            str(base / "definitely-missing-agent"),
            default=True,
        )
        check_fullscreen_zero_arg_and_fusion(workspace, base / "data-pty")
        check_a4_keyboard_effort_theme_mouse(workspace, base / "data-a4")
        check_setup_model_picker_per_model_effort(workspace, base / "data-setup-picker")
        check_setup_split_mouse_selection(workspace, base / "data-pty")
        check_a4_structured_form(workspace, base / "data-a4-form")
        check_interactive_ux_upgrades(workspace, base / "data-ux")
        check_question_form_acceptance(workspace, base / "data-ux")
        check_scroll_anchoring(workspace, base / "data-ux")
        check_hover_highlight(workspace, base / "data-ux")
        check_composer_keyboard_parity(workspace, base / "data-keys")
        check_mid_turn_steering(workspace, base / "data-steer")
        check_mid_turn_steering(workspace, base / "data-steer-prompt")
        check_mid_turn_steering(workspace, base / "data-devin-shaped")
        check_mid_turn_idle_requeue(workspace, base / "data-steer-idle")
        check_mid_turn_cancel_fallback(workspace, base / "data-steer-fallback")
        check_mid_turn_orchestration(workspace, base / "data-orch-steer")
        check_module05_acceptance(workspace, base / "data-m05")
        check_connect_login_flow(workspace, base / "data-login")
        check_tiers_inline_controls(workspace, base / "data-inline")
        check_slash_command_aliases(workspace, base / "data-slash")
        check_conversation_commands(workspace, base / "data-ux")
        check_lazy_launch_and_failed_draft(workspace, base / "data-lazy", base / "data-failed", base)
        check_large_history_paging_and_checkpoint(workspace, base / "data-large")
        check_offline_history_hides_stale_approval(workspace, base / "data-stale")
        check_history_replacement_deletion_and_live_decision(workspace, base / "data-decision")
        check_history_commit_failure(workspace, base / "data-poison")
        check_history_page_boundaries(workspace, base / "data-pty")
        check_a5_worker_tree_ui(workspace, base / "data-a5")
        check_a5_three_tier_and_narrow_strip(workspace, base / "data-a5-3")
        check_a5_failure_status(workspace, base / "data-a5-fail")
        check_a5_anchor_cap_and_failure_priority(workspace, base / "data-a5-batch")
        check_a5_worker_approval_origin(workspace, base / "data-a5-approval")
        downgrade_data = base / "data-downgrade"
        seed_harness(
            acpc_binary(),
            downgrade_data,
            "approval",
            sys.executable,
            args=[str(ROOT / "checks" / "approvals.py"), "--mock"],
            env={"ACPC_APPROVAL_BEHAVIOR": "downgrade", "ACPC_APPROVAL_VERSION": "1"},
            default=True,
        )
        check_mode_downgrade_clears_grants(workspace, downgrade_data)
        seed_harness(
            acpc_binary(),
            base / "data-bridge",
            "main",
            sys.executable,
            args=[str(SCRIPT), "--mock-agent"],
            env={"ACPC_PTY_ROLE": "single"},
            default=True,
        )
        check_persistent_bridge(workspace, base / "data-bridge")
        check_plain_features(workspace, base / "data-plain")
        check_interactive_orchestration_with_worker_model(workspace, base / "data-orch")
        print("tui_pty checks passed")


if __name__ == "__main__":
    main()
