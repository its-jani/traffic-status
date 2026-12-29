# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.4] - 2026-12-29

### Fixed
- **Instant Non-Blocking `/traffic off`**: `off` now dispatches its local HTTP request without awaiting the daemon and returns immediately even when the daemon is offline or slow.
- **Reliable Windows CI Contract Test**: The plugin contract test now uses a never-settling fetch mock with a warmed debug-log path so cold Windows CI runners cannot fail the non-blocking assertion.

### Changed
- **One-Step Universal Global Setup**: `traffic-status install --global --force` installs minimal, detached launch/off commands and skills for Claude Code, Qoder, Codex, OpenCode, Gemini CLI (`~/.gemini/skills/traffic-status/SKILL.md`), and universal agents, and migrates the legacy Antigravity skill path.

## [0.4.3] - 2026-12-28

### Added
- **3D Smoked Fresnel Lens Renderer**: Rebuilt the capsule with an anodized graphite body, recessed bezels, sculpted visor cowls, smoked inactive lenses, lit Fresnel rings with bounce light, 250ms exponential transitions, 1.8s red pulse, 4Hz yellow shimmer (±5%), and 0.5Hz green glow (±3%).
- **OpenCode V2 Native Integration**: The plugin now registers `/traffic` directly through OpenCode's V2 command API and consumes raw V2 event streams (`data` payloads, `session.status`/`idle`, `permission.*`, `form.*`, tool failures, and working events) while keeping the legacy V1 hook fallback and detached spawn behavior.
- **Opt-In Hook Debug Logging**: Setting `TRAFFIC_DEBUG=1` writes hook, command, and HTTP details to `%LOCALAPPDATA%\traffic-status\hook.log`.

### Fixed
- **Immediate IPC Repaint**: `POST /state`, `/session/on`, and `/session/off` now wake the egui event loop immediately via a cloned `egui::Context`, with 16ms repaint scheduling during active pulses and transitions, and split HTTP headers/body handling.
- **Instant `/traffic on` Interception**: Removed the shadowing OpenCode markdown command so the plugin's synchronous command handler runs before any LLM prompt and returns immediately after detached spawn.

## [0.4.2] - 2026-12-18

### Fixed
- **Deterministic `/traffic` Interception**: The OpenCode plugin now handles `/traffic`, `/traffic on`, `/traffic off`, `/traffic ghost`, and `/traffic scale` directly in `command.execute.before`, spawning the stable binary detached with the true OpenCode PID instead of waiting on an LLM tool call or daemon startup.
- **Persistent Host PID Binding**: `traffic-status on` now accepts `--session-id` and `--parent-pid`, and Windows process-tree fallback skips transient `cmd.exe`, `powershell.exe`, `pwsh.exe`, and `conhost.exe` wrappers so widgets stay bound to the owning terminal/IDE host.

### Tests
- Added coverage for `--parent-pid`/`--session-id` parsing, wrapper-skipping process-tree resolution, and deterministic OpenCode command hook behavior.

## [0.4.1] - 2026-12-03

### Added
- **Frosted Industrial Hardware UI**: Redesigned the `104×280` (`136×280` multi-session) widget with a sculpted soft-matte slate-charcoal capsule (`#252A32` / `#1E232A`), rounded 3D cylindrical visor cowls casting curved upper-third lens shadows, and smooth frosted silicone diffuser lenses (muted rose-slate `#9E5A63`, sand-amber `#A68E74`, sage-slate `#3A4F48` unlit; radial subsurface `#F87171` / `#FBBF24` / `#4ADE80` lit) — removing the LED dot grid, corner screws, double rings, and white hotspots while preserving the 250ms transition and 1.6s red pulse.
- **Hover-Only Industrial Controls & Compact Pill Mode**: Window controls (`−` / `+` and `×`) are hidden at rest (`alpha = 0.0`) and fade in smoothly (`150ms`) on capsule hover with drag-conflict exclusion and Ghost Mode control-strip suspension. Clicking `×` terminates the daemon immediately; clicking `−` collapses to a `104×116` single-aperture status pill (`compact` persisted in `config.json`).

### Fixed
- **Strict `/traffic on` Opt-In**: Disabled implicit daemon auto-launch across all agent hooks and CLI state commands (`POST /state` fails silently in `<10ms` when unreachable).
- **Process-Bound Session Lifecycle**: Sessions carry `parent_pid` (Win32 process-tree detection & Node PID); a 2-second Win32 `OpenProcess` / `GetExitCodeProcess` monitor prunes terminated parent sessions and exits the daemon immediately when empty.

## [0.4.0] - 2026-11-25

### Added
- **Multi-Session Multiplexing (`Red > Yellow > Green`)**: `/state` now accepts an optional `session_id` (defaulting to `"default"`, so existing hooks keep working). The daemon stores every active session as a `SessionEntry` (`state`, `source`, `last_updated`) and resolves the visible bulb with strict severity precedence — a single `Red` session keeps the widget red even when another agent reports `Green`.
- **Stale Session Garbage Collection**: Sessions silent for 20 minutes are pruned automatically, and `off` removes the reporting session immediately, so a closed terminal can never leave the light stuck on Yellow or Red. The widget closes only when the last session leaves.
- **Per-Agent Session Identifiers**: The OpenCode plugin sends `opencode-<pid>-<session>`, the CLI derives `cli-<workspace-hash>`, and `TRAFFIC_STATUS_SESSION` / `--session <ID>` override both. All slash commands and skill docs document the payload (`session_id`, `source`).
- **Draggable Capsule with Saved Coordinates**: The capsule can be dragged anywhere; the position is persisted to `%LOCALAPPDATA%\traffic-status\config.json` on drag release and restored on startup with virtual-desktop bounds validation, so a disconnected monitor never strands the widget off-screen.
- **Ghost (Click-Through) Mode**: `--ghost`, `/traffic ghost on|off`, and `traffic-status ghost toggle` make clicks pass straight through to the IDE underneath; holding `Alt` temporarily suspends passthrough so the capsule stays draggable.
- **Compact Scale Multiplier**: `--scale`, `/traffic scale 0.75`, and `POST /config` scale the 72px lens apertures, 80px spacing, and visor proportions between 0.5x and 2.0x for smaller displays (`1.0` default).
- **Red Breathing Pulse**: The red lens now breathes with a 1.6-second sinusoidal brightness sweep between 82% and 100% intensity, confined inside the lens ring; Green and Yellow remain steady after their 250ms exponential fade.
- **`traffic-status shutdown` / `/traffic shutdown`**: Explicit daemon termination, separated from per-session `off`.
- **`config` IPC endpoint**: `POST /config` with `{"scale":0.75,"ghost":true}` updates the live widget without restarting it.

### Changed
- `doctor` now reports the desktop config path, remembered position, scale, and ghost state.
- Removed the unused `chrono` dependency.

### Tests
- Unit coverage for priority aggregation, TTL pruning, session removal, coordinate serialization/loading, scale clamping, and on-screen bounds validation.

## [0.3.2] - 2026-11-13

### Fixed
- **Contained Lamp Illumination**: Confined all optical lighting and glows strictly within the 36px lens radius, eliminating light bleeding beyond the circular bezel, housing, or adjacent lamps.
- **Removed Overlapping Tooltip**: Removed the full-window hover tooltip box that was covering the top of the traffic light when scrolling or moving the cursor across the screen.
- **Automated Red State on Questions & Prompts**: Added `isAwaitingInput` lifecycle tracking in the OpenCode plugin and agent skills to immediately transition to 🔴 Red on questions (`ask_question`), interactive option selects, and permission requests, maintaining red state until the user replies.
- **Code Formatting**: Fixed `cargo fmt` multiline function signature in `draw_3d_visor_cowl` to satisfy CI checks.

## [0.3.0] - 2026-10-31

### Added
- **Hardware-Faithful UI Overhaul**: Upgraded widget to full 3D visor cowl hardware design matching high-fidelity hardware references and scroll-craft site. Features 72px lamp apertures (36px radius), 80px vertical step spacing, dark-matte capsule housing (`#191D23`), deep cylindrical hood visors with top rim highlights and inner dark lips, fine-grained 9x9 dotted LED matrix grid with active LED cores, smooth 250ms exponential color transition blending between states, and dual-stage ambient bloom halos.
- **Zero-Friction Automated State Engine**: Fully automated background transitions without manual approval prompts or terminal subshell spawning. The user only ever executes `/traffic on` (to launch/show) and `/traffic off` (to close/terminate).
- **Silent Background IPC Loopback**: State shifts across all AI coding agents (OpenCode, Qoder CLI, Antigravity/Gemini, Codex, Claude Code) stream silently over local loopback HTTP (`http://127.0.0.1:8765`), eliminating subshell noise (`npx -y`, `2>/dev/null`, piped shells) and CLI security warnings.

## [0.2.2] - 2026-10-30

### Fixed
- **Agent Lifecycle Event Transitions**: Fixed status event hooks so `traffic-status` actively updates colors during agent execution and permission prompts. Added listeners for `permission.updated`, `permission.ask`, `session.error` (🔴 Red), `chat.message`, `command.execute.before`, `tool.execute.before` (🟡 Yellow), and `session.idle`, `session.status: idle` (🟢 Green).
- **Tool Execution & CLI Fallbacks**: Added support for `traffic-status set <green|yellow|red> [MSG]` alongside direct state commands (`traffic-status <green|yellow|red> [MSG]`) for seamless integration across all AI coding agent skills and plugins.
- **Universal Agent Skill Guidelines**: Updated `/traffic` slash commands and skill instructions across OpenCode, Qoder, Codex, Antigravity, and Claude Code to enforce active lifecycle transitions.

## [0.2.1] - 2026-10-30

### Fixed
- **npm Platform Package Metadata**: Explicitly declared `"publishConfig": { "access": "public" }` in `@its-jani/traffic-status-win32-x64` manifest and `prepare.mjs` generator script to resolve npm OIDC trusted publisher provenance verification.
- **Repository URL**: Enforced canonical `git+https://github.com/its-jani/traffic-status.git` format across all npm package manifests.

## [0.2.0] - 2026-10-30

### Added
- **Authentic hardware UI redesign**: Polycarbonate capsule housing with beveled rim, cylindrical visor cowls (sun shades), concentric dotted LED emitter matrix, multi-stage ambient bloom halos, and hardware screws — matching real-world traffic light hardware aesthetics.
- **Multi-CLI agent support**: Slash commands (`/traffic on|off`) now work in Qoder CLI, Codex, Antigravity (AGY/Gemini), Claude Code, and OpenCode via per-project and global hook files.
- **Project-level BeautifulRust skills**: `rust-best-practices`, `rust-port`, and `rust-review` skills installed at project level (`.agents/skills/`, `.claude/skills/`, `.gemini/skills/`) for AI coding agent quality enforcement.

### Fixed
- **`/traffic off` now fully terminates the widget**: Previously only dismissed the current session. Now sends `POST /shutdown` to kill the daemon process entirely.
- **No taskbar icon**: Widget no longer appears in the Windows taskbar (`with_taskbar(false)`).
- **Default top-right placement**: Widget spawns at the top-right corner of the primary screen with a 28 px margin.

### Changed
- Window size tuned: 86×236 px (single session) or 118×236 px (multi-session).
- Yellow breathing pulse animation retained and refined.
- Hover-activated close/minimize controls (only visible on hover).

## [0.1.1] - 2026-10-17

### Fixed
- `SHA256SUMS` was published without filenames because `Get-FileHash` returns objects exposing `Path` and `Hash` but no `Name` property, so `$_.Name` expanded to an empty string. `install.ps1` matches its archive by filename and therefore could never find a checksum, making every standalone (Node-free) installation fail. The filename is now derived from `Path` via `Split-Path -Leaf`.
- npm metadata: `repository.url` normalized to the `git+https://` form in both the launcher package and the `prepare.mjs` platform-package generator, so `npm publish` no longer auto-corrects the manifest (and the correction was previously reverted on every `prepare.mjs` run).
- npm metadata: the launcher package now ships the `LICENSE` file it already declared in `files`, declares `publishConfig.access`, and uses the canonical `bin` path without a `./` prefix.

## [0.1.0] - 2026-10-07

### Added
- Renamed project to `traffic-status` with clean single-command distribution.
- Zero-dependency Node.js distribution via `npm i -g traffic-status` and `npx traffic-status install --global`.
- Node-free standalone installer scripts `install.ps1` (Windows) and `install.sh` (Linux/macOS) with SHA-256 verification.
- Safe installation and uninstallation with marker headers (`<!-- generated-by: traffic-status -->`), protecting user configuration files from destruction.
- Subcommand `traffic-status doctor` for diagnosing PATH, background daemon status, and active integrations.
- Hardened loopback REST API server:
  - Binds to `127.0.0.1` only.
  - Strict method check (POST required for state mutations).
  - Strict `Content-Type: application/json` enforcement.
  - 64KB request body size limit.
  - Rejection of cross-origin state mutations (CSRF mitigation).
  - Port customization via `TRAFFIC_STATUS_PORT`.
- Migration and cleanup logic for previous `traffic-light` installations.
- Automated GitHub Actions CI and Release pipelines.
