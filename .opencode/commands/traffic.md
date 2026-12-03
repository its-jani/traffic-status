<!-- generated-by: traffic-status -->
# Traffic Status Slash Command (/traffic)

The desktop floating traffic light runs silently in the background and switches states automatically:
- 🟢 **GREEN**: Ready and waiting for user input.
- 🟡 **YELLOW**: Working, generating code, thinking, or running background tools.
- 🔴 **RED**: Blocked, error encountered, or paused for user confirmation.

**Strict Opt-In & Zero-Noise Protocol:**
- The widget **ONLY** launches when the user explicitly runs `/traffic on` (or `traffic-status on`) in this session.
- Background `POST /state` updates **NEVER** spawn the daemon if `http://127.0.0.1:8765` is unreachable; they fail silently in `<10ms`.
- Every session binds to its owning `parent_pid`, so closing OpenCode or the terminal auto-cleans up the session and closes the widget when no sessions remain.

### Usage:
- **/traffic on** (or **/traffic**):
  Call the `traffic` tool with `action: "on"` (preferred, zero shell prompts). If unavailable, run:
  ```powershell
  & "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" on "OpenCode"
  ```
- **/traffic off**:
  Call the `traffic` tool with `action: "off"`, or run:
  ```powershell
  & "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" off
  ```
- **/traffic ghost** (`on` | `off`):
  Click-through mode (requires an active session). Call `traffic` tool with `action: "ghost"` and `message: "on"|"off"`, or run:
  ```powershell
  & "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" ghost on
  ```
- **/traffic scale** (`0.5` – `2.0`):
  Shrinks or grows the capsule (requires an active session). Call `traffic` tool with `action: "scale"` and `message: "0.75"`, or run:
  ```powershell
  & "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" scale 0.75
  ```
