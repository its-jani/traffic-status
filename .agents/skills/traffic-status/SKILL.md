---
name: traffic-status
description: Zero-friction floating desktop traffic status widget for AI coding agents. Shows live state: 🟢 Green=Ready, 🟡 Yellow=Working/Thinking, 🔴 Red=Error/Waiting for user approval, off=dismiss. Multiplexes concurrent agent sessions with Red > Yellow > Green priority.
---

# Traffic Status Skill

Controls the lightweight, native floating desktop traffic light for AI coding agents (Claude Code, Qoder, Codex, OpenCode, Antigravity).

## Strict Opt-In & Automated Silent Protocol:
The user should NEVER be prompted to run color commands manually, and the widget MUST ONLY start when the user explicitly runs `/traffic on` (or `traffic-status on`) in this session.
- **Never Auto-Spawn on `/state`**: Background `POST /state` updates (`http://127.0.0.1:8765/state`) MUST NEVER launch the `traffic-status` daemon if it is not running. If `127.0.0.1:8765` is unreachable, fail silently in `<10ms` with zero side effects.
- **Process-Bound Lifecycle**: Always pass `session_id`, `source`, and `parent_pid` (the owning agent/shell PID) when registering or updating a session so the daemon auto-removes the session and exits as soon as that process terminates:
  - 🟢 **Ready / Finished**: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"green","message":"Ready"}`
  - 🟡 **Thinking / Tool Invocation**: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"yellow","message":"Working..."}`
  - 🔴 **Asking Question / Approval / User Prompt / Error**: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"red","message":"Waiting for user input / answer"}` (When calling `ask_question`, requesting permission, or waiting for any user choice or answer, transition to RED immediately)
- Never send a shared global identifier: concurrent agents must not overwrite each other. The daemon resolves the displayed bulb with strict severity precedence **Red > Yellow > Green**, so a blocked session keeps the widget red even when another session turns green.
- Sessions whose `parent_pid` exits, that stay silent for 20 minutes, or that send `POST /session/off` (`"state":"off"`) are dropped immediately, and the daemon exits when no sessions remain.
- When using command-line tools, invoke the native binary directly without subshells or piping:
  - `& "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" on [LABEL]`
  - `& "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" off`
  - `& "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" ghost [on|off]` (click-through; hold `Alt` to drag)
  - `& "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" scale <0.5-2.0>`
