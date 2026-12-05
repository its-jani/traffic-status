// generated-by: traffic-status
import { tool } from "@opencode-ai/plugin";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";

const PORT = process.env.TRAFFIC_STATUS_PORT || "8765";
const BASE_URL = `http://127.0.0.1:${PORT}`;
const STATE_TIMEOUT_MS = 8;

async function isDaemonRunning() {
  try {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 300);
    const res = await fetch(`${BASE_URL}/ping`, { signal: controller.signal });
    clearTimeout(timeout);
    return res.ok;
  } catch {
    return false;
  }
}

function getCandidateBinPaths() {
  const isWin = os.platform() === "win32";
  const binName = isWin ? "traffic-status.exe" : "traffic-status";
  const candidates = [
    binName,
    isWin
      ? path.join(process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local"), "traffic-status", "bin", binName)
      : path.join(os.homedir(), ".local", "share", "traffic-status", "bin", binName),
    path.join(os.homedir(), ".cargo", "bin", binName),
  ];
  return candidates;
}

async function ensureDaemonRunning() {
  if (await isDaemonRunning()) return true;

  const candidates = getCandidateBinPaths();
  for (const bin of candidates) {
    try {
      if (bin.includes(path.sep) && !fs.existsSync(bin)) continue;
      const child = spawn(bin, ["daemon"], {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      });
      child.unref();

      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 100));
        if (await isDaemonRunning()) return true;
      }
    } catch {
      // try next candidate
    }
  }
  return false;
}

async function sendTrafficPayload(endpoint, body, autoStart = false) {
  // Tag every payload with the agent name and OpenCode's PID so the daemon
  // auto-closes this session as soon as OpenCode or its terminal exits.
  const payload = {
    source: "opencode",
    parent_pid: process.ppid || process.pid,
    ...body,
  };
  const controller = new AbortController();
  const timeoutMs = autoStart ? 1000 : STATE_TIMEOUT_MS;
  const timeout = setTimeout(() => controller.abort(), timeoutMs);
  try {
    if (autoStart) {
      const started = await ensureDaemonRunning();
      if (!started) return false;
    }
    const res = await fetch(`${BASE_URL}${endpoint}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    return res.ok;
  } catch {
    // Never auto-spawn on background /state calls; fail silently in <10ms.
    return false;
  } finally {
    clearTimeout(timeout);
  }
}

// Strict opt-in: remains inactive until the user explicitly runs `/traffic on`.
let isSessionActive = false;
// Unique per OpenCode process, so two agents in separate terminals never
// overwrite each other's light.
const SESSION_PREFIX = `opencode-${process.pid}`;
let activeSessionId = SESSION_PREFIX;
let isAwaitingInput = false;

function bindSession(sessionID) {
  activeSessionId = sessionID ? `${SESSION_PREFIX}-${sessionID.slice(0, 8)}` : SESSION_PREFIX;
  return activeSessionId;
}

export const TrafficStatusPlugin = async (_ctx) => {
  return {
    tool: {
      traffic: tool({
        description:
          "Control floating desktop traffic status indicator (on, off, green, yellow, red, ghost, scale)",
        args: {
          action: tool.schema
            .enum(["on", "off", "green", "yellow", "red", "ghost", "scale"])
            .describe("Action to perform"),
          message: tool.schema
            .string()
            .optional()
            .describe("Status message, 'on'/'off' for ghost mode, or a 0.5-2.0 factor for scale"),
        },
        async execute(args) {
          if (args.action === "on") {
            isSessionActive = true;
            isAwaitingInput = false;
            const ok = await sendTrafficPayload(
              "/session/on",
              {
                session_id: activeSessionId,
                label: "OpenCode",
                state: "green",
              },
              true
            );
            return ok
              ? "Traffic Status activated (Green) 🟢"
              : "Failed to connect to Traffic Status daemon. Ensure traffic-status is installed.";
          }
          if (args.action === "off") {
            isSessionActive = false;
            isAwaitingInput = false;
            await sendTrafficPayload("/session/off", {
              session_id: activeSessionId,
            });
            return "Traffic Status dismissed ⚪";
          }
          if (args.action === "ghost") {
            const enable = (args.message || "on").toLowerCase() !== "off";
            const ok = await sendTrafficPayload("/config", { ghost: enable }, false);
            if (!ok) return "Traffic Status is not running. Run /traffic on first.";
            return enable
              ? "Ghost mode enabled — clicks pass through, hold Alt to drag 👻"
              : "Ghost mode disabled 🖱️";
          }
          if (args.action === "scale") {
            const scale = Number.parseFloat(args.message || "1");
            if (!Number.isFinite(scale)) return "Usage: traffic scale <0.5-2.0>";
            const ok = await sendTrafficPayload("/config", { scale }, false);
            return ok
              ? `Widget scale set to ${scale}x 🔍`
              : "Traffic Status is not running. Run /traffic on first.";
          }
          if (isSessionActive) {
            await sendTrafficPayload("/state", {
              session_id: activeSessionId,
              state: args.action,
              message: args.message || "",
            });
          }
          return `Traffic Status state set to ${args.action}`;
        },
      }),
    },

    event: async (input) => {
      try {
        const event = input?.event;
        if (!event || !event.type) return;

        const props = event.properties || {};
        if (props.sessionID) {
          bindSession(props.sessionID);
        }

        const stateByEvent = {
          "session.busy": "yellow",
          "message.part.updated": "yellow",
          "permission.updated": "red",
          "session.error": "red",
          "session.idle": "green",
        };
        const state = stateByEvent[event.type];
        if (state) {
          if (state === "yellow" || event.type === "session.idle" || event.type === "session.error") {
            isAwaitingInput = false;
          } else if (event.type === "permission.updated") {
            isAwaitingInput = true;
          }
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state,
          });
          return;
        }

        if (!isSessionActive) return;

        const evType = event.type || "";

        // 1. Red transitions: Permission prompts, questions, input requests, errors
        const isQuestionOrPromptEvent =
          evType.includes("question") ||
          evType.includes("prompt") ||
          evType.includes("ask") ||
          evType.startsWith("permission");

        const isResolvedOrRepliedEvent =
          evType.includes("replied") ||
          evType.includes("reply") ||
          evType.includes("answer") ||
          evType.includes("grant") ||
          evType.includes("allow") ||
          evType.includes("dismiss") ||
          evType.includes("resolve");

        if (isQuestionOrPromptEvent) {
          if (isResolvedOrRepliedEvent) {
            isAwaitingInput = false;
            await sendTrafficPayload("/state", {
              session_id: activeSessionId,
              state: "yellow",
              message: "Response received, resuming... 🟡",
            });
            return;
          }

          isAwaitingInput = true;
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state: "red",
            message: "Waiting for user answer / input 🔴",
          });
          return;
        }

        if (evType === "session.error") {
          isAwaitingInput = false;
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state: "red",
            message: "Session encountered an error 🔴",
          });
          return;
        }

        // 2. Idle transitions
        if (evType === "session.idle") {
          if (isAwaitingInput) {
            await sendTrafficPayload("/state", {
              session_id: activeSessionId,
              state: "red",
              message: "Waiting for user answer / input 🔴",
            });
            return;
          }
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state: "green",
            message: "Ready 🟢",
          });
          return;
        }

        // 3. Status changes (busy -> yellow, idle -> green or red if awaiting input)
        if (evType === "session.status" && props.status) {
          const statusType = props.status.type;
          if (statusType === "busy") {
            isAwaitingInput = false;
            await sendTrafficPayload("/state", {
              session_id: activeSessionId,
              state: "yellow",
              message: "Working / Thinking... 🟡",
            });
          } else if (statusType === "idle") {
            if (isAwaitingInput) {
              await sendTrafficPayload("/state", {
                session_id: activeSessionId,
                state: "red",
                message: "Waiting for user answer / input 🔴",
              });
            } else {
              await sendTrafficPayload("/state", {
                session_id: activeSessionId,
                state: "green",
                message: "Ready 🟢",
              });
            }
          }
        }
      } catch {
        // Never allow unhandled errors to bubble into OpenCode's server runtime.
      }
    },

    "chat.message": async (input) => {
      bindSession(input.sessionID);
      isAwaitingInput = false;
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message: "Thinking... 🟡",
        });
      }
    },

    "command.execute.before": async (input) => {
      bindSession(input.sessionID);
      isAwaitingInput = false;
      const cmd = (input.command || "").trim().toLowerCase();
      const cmdArgs = (input.arguments || "").trim().toLowerCase();
      if (cmd === "traffic") {
        if (cmdArgs.startsWith("off") || cmdArgs.startsWith("shutdown") || cmdArgs.startsWith("clear")) {
          isSessionActive = false;
          await sendTrafficPayload("/session/off", { session_id: activeSessionId });
          return;
        }
        if (cmdArgs === "" || cmdArgs.startsWith("on")) {
          isSessionActive = true;
          await sendTrafficPayload(
            "/session/on",
            {
              session_id: activeSessionId,
              label: "OpenCode",
              state: "yellow",
              message: "Activating Traffic Status... 🟡",
            },
            true
          );
          return;
        }
      }
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message: `Executing ${input.command || "command"}... 🟡`,
        });
      }
    },

    "tool.execute.before": async (input) => {
      bindSession(input.sessionID);
      if (isSessionActive) {
        const toolName = (input.tool || "").toLowerCase();
        const isQuestionOrPromptTool =
          toolName.includes("question") ||
          toolName.includes("ask") ||
          toolName.includes("prompt") ||
          toolName.includes("confirm") ||
          toolName.includes("input") ||
          toolName.includes("choice") ||
          toolName.includes("select");

        if (isQuestionOrPromptTool) {
          isAwaitingInput = true;
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state: "red",
            message: `Waiting for user answer (${input.tool})... 🔴`,
          });
        } else {
          isAwaitingInput = false;
          await sendTrafficPayload("/state", {
            session_id: activeSessionId,
            state: "yellow",
            message: `Running ${input.tool}... 🟡`,
          });
        }
      }
    },

    "permission.ask": async () => {
      isAwaitingInput = true;
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "red",
          message: "Waiting for user permission / input 🔴",
        });
      }
    },

    "permission.replied": async () => {
      isAwaitingInput = false;
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message: "Permission received, resuming... 🟡",
        });
      }
    },

    "question.ask": async () => {
      isAwaitingInput = true;
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "red",
          message: "Waiting for user answer / input 🔴",
        });
      }
    },

    "question.replied": async () => {
      isAwaitingInput = false;
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message: "Response received, processing... 🟡",
        });
      }
    },

    "tool.execute.after": async (input, output) => {
      const toolName = (input.tool || "").toLowerCase();
      if (
        toolName.includes("question") ||
        toolName.includes("ask") ||
        toolName.includes("prompt") ||
        toolName.includes("confirm") ||
        toolName.includes("input") ||
        toolName.includes("choice") ||
        toolName.includes("select")
      ) {
        isAwaitingInput = false;
      }

      if (isSessionActive) {
        const isError = output && output.output && (
          output.output.includes("error:") ||
          output.output.includes("Error:") ||
          output.output.includes("Failed") ||
          output.output.includes("permission denied")
        );
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: isError ? "red" : "green",
          message: isError ? "Tool error / attention needed 🔴" : "Ready 🟢",
        });
      }
    },
  };
};

export default {
  id: "traffic-status",
  async setup(ctx) {
    return TrafficStatusPlugin(ctx);
  },
};
