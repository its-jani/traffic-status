// generated-by: traffic-status
import { tool } from "@opencode-ai/plugin";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";

const PORT = process.env.TRAFFIC_STATUS_PORT || "8765";
const BASE_URL = `http://127.0.0.1:${PORT}`;
const STATE_TIMEOUT_MS = 8;
const DEBUG = process.env.TRAFFIC_DEBUG === "1";

function hookLog(message, data) {
  if (!DEBUG) return;
  try {
    const isWin = os.platform() === "win32";
    const base = isWin
      ? process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local")
      : path.join(os.homedir(), ".local", "share");
    const dir = path.join(base, "traffic-status");
    fs.mkdirSync(dir, { recursive: true });
    const detail = data === undefined ? "" : ` ${JSON.stringify(data)}`;
    fs.appendFileSync(path.join(dir, "hook.log"), `${new Date().toISOString()} ${message}${detail}\n`);
  } catch {
    // Debug logging must never break the agent runtime.
  }
}

function getStableBinPath() {
  const isWin = os.platform() === "win32";
  const binName = isWin ? "traffic-status.exe" : "traffic-status";
  return isWin
    ? path.join(process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local"), "traffic-status", "bin", binName)
    : path.join(os.homedir(), ".local", "share", "traffic-status", "bin", binName);
}

function getCandidateBinPaths() {
  const isWin = os.platform() === "win32";
  const binName = isWin ? "traffic-status.exe" : "traffic-status";
  const candidates = [
    getStableBinPath(),
    binName,
    path.join(os.homedir(), ".cargo", "bin", binName),
  ];
  return candidates;
}

function spawnTrafficDetached(args) {
  for (const bin of getCandidateBinPaths()) {
    try {
      if (bin.includes(path.sep) && !fs.existsSync(bin)) continue;
      const child = spawn(bin, args, {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      });
      child.on("error", (err) => {
        hookLog("spawn-error", { bin, args, error: String(err) });
      });
      child.unref();
      hookLog("spawn", { bin, args, pid: child.pid });
      return true;
    } catch (err) {
      hookLog("spawn-failed", { bin, args, error: String(err) });
      // try next candidate
    }
  }
  return false;
}

async function sendTrafficPayload(endpoint, body) {
  // Tag every payload with OpenCode's PID so the daemon auto-closes this
  // session as soon as OpenCode exits.
  const payload = {
    source: "opencode",
    parent_pid: process.pid,
    ...body,
  };
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), STATE_TIMEOUT_MS);
  try {
    const res = await fetch(`${BASE_URL}${endpoint}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    hookLog("http", { endpoint, payload, ok: res.ok, status: res.status });
    return res.ok;
  } catch (err) {
    // Background calls never auto-spawn; fail silently in <10ms.
    hookLog("http-failed", { endpoint, payload, error: String(err) });
    return false;
  } finally {
    clearTimeout(timeout);
  }
}

function fireTrafficPayload(endpoint, body) {
  // Strictly fire-and-forget: dispatch now, never block the slash command.
  const payload = {
    source: "opencode",
    parent_pid: process.pid,
    ...body,
  };
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), STATE_TIMEOUT_MS);
  timeout.unref?.();
  try {
    Promise.resolve(
      fetch(`${BASE_URL}${endpoint}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
        signal: controller.signal,
      }),
    )
      .then((res) => {
        hookLog("http", { endpoint, payload, ok: res.ok, status: res.status });
      })
      .catch((err) => {
        hookLog("http-failed", { endpoint, payload, error: String(err) });
      })
      .finally(() => clearTimeout(timeout));
  } catch (err) {
    clearTimeout(timeout);
    hookLog("http-failed", { endpoint, payload, error: String(err) });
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

async function executeTrafficSlash(text, sessionId) {
  const tokens = String(text || "").trim().split(/\s+/).filter(Boolean);
  const action = (tokens[0] || "on").toLowerCase();
  const arg = tokens[1];
  isAwaitingInput = false;
  if (action === "off" || action === "shutdown" || action === "clear") {
    isSessionActive = false;
    fireTrafficPayload("/session/off", { session_id: sessionId });
    return true;
  }
  if (action === "on") {
    isSessionActive = true;
    spawnTrafficDetached([
      "on",
      "OpenCode",
      "--parent-pid",
      String(process.pid),
      "--session-id",
      sessionId,
    ]);
    return true;
  }
  if (action === "ghost") {
    spawnTrafficDetached(["ghost", (arg || "toggle").toLowerCase()]);
    return true;
  }
  if (action === "scale") {
    if (arg) spawnTrafficDetached(["scale", arg]);
    return true;
  }
  if (action === "green" || action === "yellow" || action === "red") {
    if (isSessionActive) {
      await sendTrafficPayload("/state", {
        session_id: sessionId,
        state: action,
        message: tokens.slice(1).join(" "),
      });
    }
    return true;
  }
  return false;
}

async function processEvent(event) {
  try {
    if (!event || !event.type) return;

    const props = event.data || event.properties || {};
    const eventSessionId =
      props.sessionID ||
      props.form?.sessionID ||
      props.part?.sessionID ||
      props.info?.sessionID ||
      null;
    if (eventSessionId) {
      bindSession(eventSessionId);
    }
    hookLog("event", {
      type: event.type,
      sessionID: eventSessionId,
      active: isSessionActive,
      awaiting: isAwaitingInput,
    });
    if (!isSessionActive) return;

    const evType = event.type;
    const isFailureEvent =
      evType === "session.error" ||
      evType === "session.step.failed" ||
      evType === "session.tool.failed" ||
      evType === "session.execution.failed";

    // Red: permission prompts, questions/forms and session errors.
    if (
      evType === "permission.asked" ||
      evType === "permission.updated" ||
      evType === "question.asked" ||
      evType === "form.created" ||
      isFailureEvent
    ) {
      isAwaitingInput = !isFailureEvent;
      const message = isFailureEvent
        ? "Session encountered an error 🔴"
        : evType === "form.created" || evType.startsWith("question")
          ? "Waiting for user answer / input 🔴"
          : "Waiting for user permission / input 🔴";
      await sendTrafficPayload("/state", {
        session_id: activeSessionId,
        state: "red",
        message,
      });
      return;
    }

    // Prompt resolved: work continues in yellow.
    if (
      evType === "permission.replied" ||
      evType === "question.replied" ||
      evType === "question.rejected" ||
      evType === "form.replied" ||
      evType === "form.cancelled"
    ) {
      isAwaitingInput = false;
      await sendTrafficPayload("/state", {
        session_id: activeSessionId,
        state: "yellow",
        message:
          evType === "permission.replied"
            ? "Permission received, resuming... 🟡"
            : "Response received, processing... 🟡",
      });
      return;
    }

    // Busy/retry -> yellow; idle -> green unless still awaiting input.
    if (evType === "session.status") {
      const statusType = props.status?.type;
      if (statusType === "busy" || statusType === "retry") {
        isAwaitingInput = false;
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message:
            statusType === "retry"
              ? "Retrying request... 🟡"
              : "Working / Thinking... 🟡",
        });
      } else if (statusType === "idle") {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: isAwaitingInput ? "red" : "green",
          message: isAwaitingInput
            ? "Waiting for user answer / input 🔴"
            : "Ready 🟢",
        });
      }
      return;
    }

    if (evType === "session.retry.scheduled") {
      isAwaitingInput = false;
      await sendTrafficPayload("/state", {
        session_id: activeSessionId,
        state: "yellow",
        message: "Retrying request... 🟡",
      });
      return;
    }

    if (evType === "session.idle") {
      await sendTrafficPayload("/state", {
        session_id: activeSessionId,
        state: isAwaitingInput ? "red" : "green",
        message: isAwaitingInput
          ? "Waiting for user answer / input 🔴"
          : "Ready 🟢",
      });
      return;
    }

    // Streaming/working events (v2 plus legacy session.busy).
    if (
      evType === "session.busy" ||
      evType === "experimental.job.updated" ||
      evType === "message.part.updated" ||
      evType === "message.part.delta" ||
      evType === "message.updated" ||
      evType.startsWith("session.step.") ||
      evType.startsWith("session.reasoning.") ||
      evType.startsWith("session.tool.") ||
      evType.startsWith("session.execution.") ||
      evType.startsWith("shell.") ||
      evType.startsWith("session.compaction.")
    ) {
      if (!isAwaitingInput) {
        await sendTrafficPayload("/state", {
          session_id: activeSessionId,
          state: "yellow",
          message: "Working / Thinking... 🟡",
        });
      }
      return;
    }

    // Fallback for future prompt lifecycle event names.
    const isQuestionOrPromptEvent =
      evType.includes("question") ||
      evType.includes("form") ||
      evType.includes("prompt") ||
      evType.includes("ask") ||
      evType.startsWith("permission");

    const isResolvedOrRepliedEvent =
      evType.includes("replied") ||
      evType.includes("reply") ||
      evType.includes("answer") ||
      evType.includes("cancel") ||
      evType.includes("grant") ||
      evType.includes("allow") ||
      evType.includes("dismiss") ||
      evType.includes("resolve") ||
      evType.includes("reject");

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
    }
  } catch {
    // Never allow unhandled errors to bubble into OpenCode's server runtime.
  }
}

async function executeV2Command(args) {
  const sessionId = bindSession(args?.sessionID);
  const text = String(args?.prompt?.text ?? "");
  isAwaitingInput = false;
  hookLog("command.execute", {
    command: "traffic",
    arguments: text,
    sessionID: args?.sessionID,
  });
  const handled = await executeTrafficSlash(text, sessionId);
  if (!handled && isSessionActive) {
    await sendTrafficPayload("/state", {
      session_id: sessionId,
      state: "yellow",
      message: "Executing traffic... 🟡",
    });
  }
}

function subscribeV2Events(ctx) {
  const stream = ctx.event.subscribe();
  (async () => {
    try {
      for await (const event of stream) {
        await processEvent(event);
      }
    } catch (err) {
      hookLog("event-stream-error", { error: String(err) });
    }
  })();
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
            const ok = spawnTrafficDetached([
              "on",
              "OpenCode",
              "--parent-pid",
              String(process.pid),
              "--session-id",
              activeSessionId,
            ]);
            return ok
              ? "Traffic Status activated (Green) 🟢"
              : "Failed to start Traffic Status. Ensure traffic-status is installed.";
          }
          if (args.action === "off") {
            isSessionActive = false;
            isAwaitingInput = false;
            fireTrafficPayload("/session/off", {
              session_id: activeSessionId,
            });
            return "Traffic Status dismissed ⚪";
          }
          if (args.action === "ghost") {
            const enable = (args.message || "on").toLowerCase() !== "off";
            const ok = await sendTrafficPayload("/config", { ghost: enable });
            if (!ok) return "Traffic Status is not running. Run /traffic on first.";
            return enable
              ? "Ghost mode enabled — clicks pass through, hold Alt to drag 👻"
              : "Ghost mode disabled 🖱️";
          }
          if (args.action === "scale") {
            const scale = Number.parseFloat(args.message || "1");
            if (!Number.isFinite(scale)) return "Usage: traffic scale <0.5-2.0>";
            const ok = await sendTrafficPayload("/config", { scale });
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
      await processEvent(input?.event);
    },

    "chat.message": async (input) => {
      hookLog("hook", { hook: "chat.message", sessionID: input?.sessionID });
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
      const sessionId = bindSession(input.sessionID);
      isAwaitingInput = false;
      hookLog("hook", {
        hook: "command.execute.before",
        command: input.command,
        arguments: input.arguments,
        sessionID: input.sessionID,
      });
      const cmd = (input.command || "").trim().toLowerCase();
      if (cmd === "traffic") {
        const handled = await executeTrafficSlash(input.arguments || "", sessionId);
        if (handled) return;
      }
      if (isSessionActive) {
        await sendTrafficPayload("/state", {
          session_id: sessionId,
          state: "yellow",
          message: `Executing ${input.command || "command"}... 🟡`,
        });
      }
    },

    "tool.execute.before": async (input) => {
      bindSession(input.sessionID);
      hookLog("hook", {
        hook: "tool.execute.before",
        tool: input.tool,
        sessionID: input.sessionID,
      });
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
      hookLog("hook", { hook: "permission.ask" });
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
      hookLog("hook", { hook: "permission.replied" });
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
      hookLog("hook", { hook: "question.ask" });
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
      hookLog("hook", { hook: "question.replied" });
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
      hookLog("hook", {
        hook: "tool.execute.after",
        tool: input.tool,
        sessionID: input.sessionID,
      });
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
    if (
      ctx &&
      typeof ctx.command?.transform === "function" &&
      typeof ctx.event?.subscribe === "function"
    ) {
      await ctx.command.transform((editor) => {
        editor.add({
          name: "traffic",
          description:
            "Control floating desktop traffic status indicator (on, off, ghost, scale)",
          execute: async (args) => {
            await executeV2Command(args);
          },
        });
      });
      subscribeV2Events(ctx);
      return;
    }
    return TrafficStatusPlugin(ctx);
  },
};
