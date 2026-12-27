# Subagents of a harness

Many harnesses can start their own subagents. You would not see their work, their limits or their approvals. `acpc` therefore switches them off, also with 1 tier, and offers its own [tiers](tiers.md) instead.

## How each one is switched off

| Harness | Way |
|---|---|
| `lh` 0.7 or newer, and any harness that offers the switch `acpc/nativeDelegation` | A setting sent with each session |
| Claude | A list of tools it may not use, and an environment variable |
| Devin | A private copy of its configuration, deleted when the harness stops |
| Codex, Gemini, OpenCode, Copilot, Qwen Code, Kimi Code, Grok Build | An environment variable, an argument or a policy file |
| Cursor, Amp, Antigravity, Goose, Cline, Factory Droid and others | No known switch; the agent is asked not to use them |

Your own settings of the harness are kept.

## Limits of this

Asking is not enforcing. An agent without a switch can still start subagents. If a harness does not start with the switch, `acpc` starts it without, and asks it instead.

The exact switches are in [`switches.toml`](https://github.com/Junxiao-Liao/acpc/blob/main/core/src/native_delegation/switches.toml).
