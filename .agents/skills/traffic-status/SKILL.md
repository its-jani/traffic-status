---
name: traffic-status
description: Zero-friction floating desktop traffic status widget for AI coding agents. Shows live state: 🟢 Green=Ready, 🟡 Yellow=Working/Thinking, 🔴 Red=Error/Waiting for user approval, off=dismiss. Multiplexes concurrent agent sessions with Red > Yellow > Green priority.
---
<!-- generated-by: traffic-status -->

# Traffic Status Skill

Controls the lightweight, native floating desktop traffic light for AI coding agents (Claude Code, Qoder, Codex, OpenCode, Gemini CLI, Antigravity, generic agents).

## Fast Commands
Run detached immediately; never wait on the process, ask for confirmation, or prompt the user:
- `/traffic` or `/traffic on` — `Start-Process -WindowStyle Hidden "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" -ArgumentList 'on','Agent'`
- `/traffic off` — `Start-Process -WindowStyle Hidden "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" -ArgumentList 'off'`
- `/traffic ghost on|off` or `/traffic scale <0.5-2.0>` — pass the arguments through the same detached command.

## Automated State Protocol
The widget starts only when the user explicitly runs `/traffic on` (or `traffic-status on`). Send silent background updates to `http://127.0.0.1:8765/state`; never auto-launch the daemon if the port is unreachable (fail silently in <10ms).
- Always send `session_id`, `source`, and `parent_pid` (the owning agent/shell PID) so the daemon removes the session when that process exits.
- 🟢 Ready / finished: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"green","message":"Ready"}`
- 🟡 Thinking / tool running: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"yellow","message":"Working..."}`
- 🔴 Waiting for user input / permission / error: `{"session_id":"qoder-4f2a","source":"Qoder","parent_pid":12345,"state":"red","message":"Waiting for user input / answer"}`
- Never share one session_id across concurrent agents; the daemon resolves display priority as Red > Yellow > Green and exits when no sessions remain (on `off`, parent exit, or 20 minutes idle).
