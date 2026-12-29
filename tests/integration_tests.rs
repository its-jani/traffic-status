use std::fs;
use tempfile::tempdir;
use traffic_status::installer::{
    has_our_marker, install_project, safe_remove_file, safe_write_file, uninstall_project,
    MARKER_MD,
};
use traffic_status::types::LightState;

#[test]
fn test_marker_detection() {
    assert!(has_our_marker(
        "<!-- generated-by: traffic-status -->\n# Test"
    ));
    assert!(has_our_marker(
        "// generated-by: traffic-status\nconsole.log(1);"
    ));
    assert!(has_our_marker("Traffic Light Slash Command (/traffic)"));
    assert!(has_our_marker("TrafficLightPlugin"));
    assert!(has_our_marker("TrafficStatusPlugin"));
    assert!(!has_our_marker(
        "This is an unrelated user configuration file."
    ));
}

#[test]
fn test_safe_write_protection_and_idempotency() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("test.md");

    // 1. Write an unrelated user file
    fs::write(&file_path, "# User Custom File without marker").unwrap();

    // 2. safe_write_file should fail without force
    let result = safe_write_file(
        &file_path,
        &format!("{}\n# New Content", MARKER_MD),
        false,
        false,
    );
    assert!(
        result.is_err(),
        "Should refuse to overwrite unmarked user file"
    );

    // 3. safe_write_file with force=true should succeed
    let result_forced = safe_write_file(
        &file_path,
        &format!("{}\n# New Content", MARKER_MD),
        false,
        true,
    );
    assert!(result_forced.is_ok(), "Forced write should succeed");
    assert!(result_forced.unwrap());

    // 4. Idempotency test: writing the same content again should return Ok(false)
    let result_idempotent = safe_write_file(
        &file_path,
        &format!("{}\n# New Content", MARKER_MD),
        false,
        false,
    );
    assert!(
        !result_idempotent.unwrap(),
        "Idempotent write should return false (no change)"
    );
}

#[test]
fn test_safe_remove_protection() {
    let dir = tempdir().unwrap();
    let user_file = dir.path().join("user_config.md");
    let marked_file = dir.path().join("our_hook.md");

    fs::write(&user_file, "# Important custom config").unwrap();
    fs::write(&marked_file, format!("{}\n# Hook", MARKER_MD)).unwrap();

    // 1. safe_remove on user_file should fail without force
    let rem_user = safe_remove_file(&user_file, false, false);
    assert!(rem_user.is_err());
    assert!(user_file.exists());

    // 2. safe_remove on marked_file should succeed
    let rem_marked = safe_remove_file(&marked_file, false, false);
    assert!(rem_marked.unwrap());
    assert!(!marked_file.exists());
}

#[test]
fn test_full_project_install_and_uninstall_lifecycle() {
    let dir = tempdir().unwrap();
    let project_path = dir.path();

    // Setup sentinel files in the target directories to prove uninstall never deletes unrelated files
    let claude_sentinel = project_path
        .join(".claude")
        .join("commands")
        .join("custom_command.md");
    let opencode_sentinel = project_path
        .join(".opencode")
        .join("plugins")
        .join("custom_plugin.js");

    fs::create_dir_all(claude_sentinel.parent().unwrap()).unwrap();
    fs::create_dir_all(opencode_sentinel.parent().unwrap()).unwrap();
    fs::write(&claude_sentinel, "# My Custom Claude Command").unwrap();
    fs::write(&opencode_sentinel, "// My Custom OpenCode Plugin").unwrap();

    // Legacy marked OpenCode markdown command must be removed so it cannot shadow the plugin command.
    let opencode_cmd = project_path
        .join(".opencode")
        .join("commands")
        .join("traffic.md");
    fs::create_dir_all(opencode_cmd.parent().unwrap()).unwrap();
    fs::write(&opencode_cmd, format!("{MARKER_MD}\n# Legacy")).unwrap();
    let opencode_custom_cmd = project_path
        .join(".opencode")
        .join("commands")
        .join("custom.md");
    fs::write(&opencode_custom_cmd, "# User Custom OpenCode Command").unwrap();

    // 1. Install to project
    install_project(project_path, false, false);

    let claude_hook = project_path
        .join(".claude")
        .join("commands")
        .join("traffic.md");
    let opencode_plugin = project_path
        .join(".opencode")
        .join("plugins")
        .join("traffic-status.js");

    assert!(claude_hook.exists(), "Claude hook should exist");
    assert!(
        !opencode_cmd.exists(),
        "Legacy OpenCode command should be removed"
    );
    assert!(
        opencode_custom_cmd.exists(),
        "Unrelated user OpenCode command must remain"
    );
    assert!(opencode_plugin.exists(), "OpenCode plugin should exist");

    // Check markers
    assert!(has_our_marker(&fs::read_to_string(&claude_hook).unwrap()));
    assert!(has_our_marker(
        &fs::read_to_string(&opencode_plugin).unwrap()
    ));

    // Check sentinel files are intact
    assert!(claude_sentinel.exists());
    assert!(opencode_sentinel.exists());

    // 2. Run install again (idempotent)
    install_project(project_path, false, false);
    assert!(claude_hook.exists());

    // 3. Uninstall from project
    uninstall_project(project_path, false, false);

    assert!(!claude_hook.exists(), "Claude hook should be removed");
    assert!(
        !opencode_plugin.exists(),
        "OpenCode plugin should be removed"
    );

    // Sentinel files MUST remain intact
    assert!(
        claude_sentinel.exists(),
        "Unrelated user command must NOT be deleted"
    );
    assert!(
        opencode_sentinel.exists(),
        "Unrelated user plugin must NOT be deleted"
    );
}

#[test]
fn test_opencode_plugin_contract_and_fail_silent_event() {
    use std::process::Command;

    let dir = tempdir().unwrap();
    traffic_status::installer::install_project(dir.path(), false, true);

    let plugin_path = dir
        .path()
        .join(".opencode")
        .join("plugins")
        .join("traffic-status.js");
    let node_modules = dir
        .path()
        .join("node_modules")
        .join("@opencode-ai")
        .join("plugin");
    fs::create_dir_all(&node_modules).unwrap();
    fs::write(dir.path().join("package.json"), r#"{"type":"module"}"#).unwrap();
    fs::write(
        node_modules.join("package.json"),
        r#"{"type":"module","exports":"./index.js"}"#,
    )
    .unwrap();
    fs::write(
        node_modules.join("index.js"),
        r#"export const tool = Object.assign((definition) => definition, {
  schema: {
    enum: () => ({ describe: () => ({}) }),
    string: () => ({ optional: () => ({ describe: () => ({}) }) }),
  },
});"#,
    )
    .unwrap();

    let plugin_src = fs::read_to_string(&plugin_path).unwrap();
    assert!(plugin_src.contains("\"--parent-pid\""));
    assert!(plugin_src.contains("\"--session-id\""));
    assert!(plugin_src.contains("detached: true"));
    assert!(plugin_src.contains("stdio: \"ignore\""));
    assert!(plugin_src.contains("child.unref()"));

    let node_script = r#"
import { pathToFileURL } from "node:url";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const isolated = fs.mkdtempSync(path.join(os.tmpdir(), "traffic-contract-"));
process.env.LOCALAPPDATA = isolated;
process.env.USERPROFILE = isolated;
process.env.HOME = isolated;
process.env.PATH = isolated;
process.env.TRAFFIC_DEBUG = "1";

const mod = await import(pathToFileURL(process.argv[1]));
if (mod.default?.id !== "traffic-status") {
  throw new Error("OpenCode plugin must export the traffic-status id");
}
if (typeof mod.default.setup !== "function") {
  throw new Error("OpenCode plugin must export a setup function");
}

const hooks = await mod.default.setup({});
if (typeof hooks?.event !== "function") {
  throw new Error("OpenCode setup must return an event hook");
}
if (typeof hooks["command.execute.before"] !== "function") {
  throw new Error("OpenCode setup must return a command hook");
}

const withTimeout = async (promise, ms, message) => {
  let timer;
  try {
    return await Promise.race([
      promise,
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error(message)), ms);
        timer.unref?.();
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
};

const requests = [];
const immediateFetch = async (url, init) => {
  requests.push({ url: String(url), body: JSON.parse(init.body) });
  return { ok: true };
};
globalThis.fetch = immediateFetch;

// Warm the debug log path so cold Windows CI disk latency is not timed.
await hooks["command.execute.before"]({
  command: "warmup",
  sessionID: "ses_abcdef123456",
  arguments: "",
});
requests.length = 0;

// The fetch mock intentionally never settles: /traffic off must not await it.
globalThis.fetch = async (url, init) => {
  requests.push({ url: String(url), body: JSON.parse(init.body) });
  return new Promise(() => {});
};
let start = performance.now();
await withTimeout(
  hooks["command.execute.before"]({
    command: "traffic",
    sessionID: "ses_abcdef123456",
    arguments: "off",
  }),
  1000,
  "/traffic off must not block on the daemon",
);
if (performance.now() - start >= 500) {
  throw new Error("/traffic off must not block on the daemon");
}
const off = requests.find((r) => r.url.endsWith("/session/off"));
if (!off) throw new Error("/traffic off must dismiss this session");
if (!off.body.session_id.startsWith(`opencode-${process.pid}-`)) {
  throw new Error(`unexpected session id: ${off.body.session_id}`);
}
if (off.body.parent_pid !== process.pid) {
  throw new Error(`expected parent_pid ${process.pid}, got ${off.body.parent_pid}`);
}

globalThis.fetch = immediateFetch;
requests.length = 0;
start = performance.now();
await hooks["command.execute.before"]({
  command: "traffic",
  sessionID: "ses_abcdef123456",
  arguments: "",
});
if (performance.now() - start >= 200) {
  throw new Error("/traffic must spawn the CLI without waiting for the LLM or daemon");
}
if (requests.some((r) => r.url.endsWith("/session/on"))) {
  throw new Error("/traffic on must launch the CLI directly instead of POSTing");
}

start = performance.now();
await hooks["command.execute.before"]({
  command: "traffic",
  sessionID: "ses_abcdef123456",
  arguments: "ghost on",
});
await hooks["command.execute.before"]({
  command: "traffic",
  sessionID: "ses_abcdef123456",
  arguments: "scale 0.75",
});
if (performance.now() - start >= 200) {
  throw new Error("/traffic ghost/scale must not block on the daemon");
}

const lastState = () => requests.at(-1)?.body.state;
const lastSession = () => requests.at(-1)?.body.session_id;

requests.length = 0;
await hooks.event({
  event: {
    type: "session.status",
    properties: { sessionID: "ses_abcdef123456", status: { type: "busy" } },
  },
});
if (lastState() !== "yellow") throw new Error(`busy should be yellow, got ${lastState()}`);

await hooks.event({
  event: {
    type: "permission.asked",
    properties: { id: "perm_1", sessionID: "ses_abcdef123456" },
  },
});
if (lastState() !== "red") throw new Error(`permission.asked should be red, got ${lastState()}`);

await hooks.event({
  event: {
    type: "permission.replied",
    properties: { sessionID: "ses_abcdef123456", requestID: "perm_1", reply: "once" },
  },
});
if (lastState() !== "yellow") throw new Error(`permission.replied should be yellow, got ${lastState()}`);

await hooks.event({
  event: {
    type: "session.status",
    properties: { sessionID: "ses_abcdef123456", status: { type: "idle" } },
  },
});
if (lastState() !== "green") throw new Error(`idle should be green, got ${lastState()}`);

await hooks.event({
  event: {
    type: "question.asked",
    properties: { id: "q_1", sessionID: "ses_abcdef123456" },
  },
});
if (lastState() !== "red") throw new Error(`question.asked should be red, got ${lastState()}`);

await hooks.event({
  event: { type: "session.idle", properties: { sessionID: "ses_abcdef123456" } },
});
if (lastState() !== "red") throw new Error(`idle while awaiting input should stay red, got ${lastState()}`);

await hooks.event({
  event: {
    type: "question.replied",
    properties: { sessionID: "ses_abcdef123456", requestID: "q_1", answers: [["yes"]] },
  },
});
if (lastState() !== "yellow") throw new Error(`question.replied should be yellow, got ${lastState()}`);

await hooks.event({
  event: { type: "session.idle", properties: { sessionID: "ses_abcdef123456" } },
});
if (lastState() !== "green") throw new Error(`idle after reply should be green, got ${lastState()}`);

await hooks.event({
  event: {
    type: "message.part.updated",
    properties: { part: { sessionID: "ses_stream99" } },
  },
});
if (lastState() !== "yellow") throw new Error(`message.part.updated should be yellow, got ${lastState()}`);
if (!lastSession().endsWith("-ses_stre")) {
  throw new Error(`message.part.updated should bind nested sessionID, got ${lastSession()}`);
}

const logPath = process.platform === "win32"
  ? path.join(isolated, "traffic-status", "hook.log")
  : path.join(isolated, ".local", "share", "traffic-status", "hook.log");
if (!fs.existsSync(logPath)) throw new Error("TRAFFIC_DEBUG=1 must write hook.log");
const logText = fs.readFileSync(logPath, "utf8");
if (!logText.includes("command.execute.before")) throw new Error("hook.log must record command hook");
if (!logText.includes("permission.asked")) throw new Error("hook.log must record permission.asked event");
if (!logText.includes("question.asked")) throw new Error("hook.log must record question.asked event");

globalThis.fetch = async () => {
  throw new TypeError("fetch failed: ECONNREFUSED");
};
await hooks.event({ event: { type: "session.busy" } });

// V2 plugin API: register /traffic directly and subscribe to raw events.
requests.length = 0;
globalThis.fetch = async (url, init) => {
  requests.push({ url: String(url), body: JSON.parse(init.body) });
  return { ok: true };
};
const registered = [];
const pendingEvents = [];
let notifyEvent = null;
let streamClosed = false;
const stream = {
  [Symbol.asyncIterator]() {
    return this;
  },
  async next() {
    while (pendingEvents.length === 0 && !streamClosed) {
      await new Promise((resolve) => {
        notifyEvent = resolve;
      });
    }
    if (pendingEvents.length > 0) {
      return { value: pendingEvents.shift(), done: false };
    }
    return { value: undefined, done: true };
  },
};
const pushEvent = async (event) => {
  pendingEvents.push(event);
  if (notifyEvent) {
    const wake = notifyEvent;
    notifyEvent = null;
    wake();
  }
  await new Promise((resolve) => setTimeout(resolve, 5));
};
const v2ctx = {
  command: {
    async transform(fn) {
      await fn({
        add(command) {
          registered.push(command);
        },
      });
    },
  },
  event: {
    subscribe() {
      return stream;
    },
  },
};
await mod.default.setup(v2ctx);
if (registered.length !== 1) {
  throw new Error(`V2 setup must register one /traffic command, got ${registered.length}`);
}
const trafficCommand = registered[0];
if (trafficCommand.name !== "traffic") {
  throw new Error("V2 command must be named traffic");
}
if (typeof trafficCommand.execute !== "function") {
  throw new Error("V2 command must be executable");
}

requests.length = 0;
start = performance.now();
await trafficCommand.execute({
  sessionID: "ses_abcdef123456",
  prompt: { text: "on" },
  delivery: "steer",
});
if (performance.now() - start >= 200) {
  throw new Error("V2 /traffic on must spawn without waiting for the LLM or daemon");
}
if (requests.some((r) => r.url.endsWith("/session/on"))) {
  throw new Error("V2 /traffic on must launch the CLI directly instead of POSTing");
}

start = performance.now();
await trafficCommand.execute({
  sessionID: "ses_abcdef123456",
  prompt: { text: "ghost on" },
  delivery: "steer",
});
await trafficCommand.execute({
  sessionID: "ses_abcdef123456",
  prompt: { text: "scale 0.75" },
  delivery: "steer",
});
if (performance.now() - start >= 200) {
  throw new Error("V2 /traffic ghost/scale must not block on the daemon");
}

requests.length = 0;
globalThis.fetch = async (url, init) => {
  requests.push({ url: String(url), body: JSON.parse(init.body) });
  return new Promise(() => {});
};
start = performance.now();
await withTimeout(
  trafficCommand.execute({
    sessionID: "ses_abcdef123456",
    prompt: { text: "off" },
    delivery: "steer",
  }),
  1000,
  "V2 /traffic off must not block on the daemon",
);
if (performance.now() - start >= 500) {
  throw new Error("V2 /traffic off must not block on the daemon");
}
const offV2 = requests.find((r) => r.url.endsWith("/session/off"));
if (!offV2) throw new Error("V2 /traffic off must dismiss this session");
if (!offV2.body.session_id.startsWith(`opencode-${process.pid}-`)) {
  throw new Error(`unexpected V2 session id: ${offV2.body.session_id}`);
}
if (offV2.body.parent_pid !== process.pid) {
  throw new Error(`expected V2 parent_pid ${process.pid}, got ${offV2.body.parent_pid}`);
}

globalThis.fetch = immediateFetch;
requests.length = 0;
await trafficCommand.execute({
  sessionID: "ses_abcdef123456",
  prompt: { text: "on" },
  delivery: "steer",
});

const v2Session = "ses_abcdef123456";
await pushEvent({
  type: "session.status",
  data: { sessionID: v2Session, status: { type: "busy" } },
});
if (lastState() !== "yellow") throw new Error(`V2 busy should be yellow, got ${lastState()}`);

await pushEvent({
  type: "permission.asked",
  data: { id: "perm_v2", sessionID: v2Session, action: "run" },
});
if (lastState() !== "red") throw new Error(`V2 permission.asked should be red, got ${lastState()}`);

await pushEvent({
  type: "permission.replied",
  data: { sessionID: v2Session, requestID: "perm_v2", reply: "once" },
});
if (lastState() !== "yellow") throw new Error(`V2 permission.replied should be yellow, got ${lastState()}`);

await pushEvent({
  type: "form.created",
  data: { id: "form_1", form: { sessionID: "ses_v2form99" } },
});
if (lastState() !== "red") throw new Error(`V2 form.created should be red, got ${lastState()}`);
if (!lastSession().endsWith("-ses_v2fo")) {
  throw new Error(`V2 form.created should bind nested sessionID, got ${lastSession()}`);
}

await pushEvent({
  type: "form.replied",
  data: { id: "form_1", sessionID: "ses_v2form99", answer: { ok: true } },
});
if (lastState() !== "yellow") throw new Error(`V2 form.replied should be yellow, got ${lastState()}`);

await pushEvent({
  type: "form.created",
  data: { id: "form_2", form: { sessionID: "ses_v2form99" } },
});
await pushEvent({
  type: "session.idle",
  data: { sessionID: "ses_v2form99" },
});
if (lastState() !== "red") throw new Error(`V2 idle while awaiting form should stay red, got ${lastState()}`);

await pushEvent({
  type: "form.cancelled",
  data: { id: "form_2", sessionID: "ses_v2form99" },
});
if (lastState() !== "yellow") throw new Error(`V2 form.cancelled should resume yellow, got ${lastState()}`);

await pushEvent({
  type: "session.step.failed",
  data: { sessionID: v2Session, error: {} },
});
if (lastState() !== "red") throw new Error(`V2 session.step.failed should be red, got ${lastState()}`);

await pushEvent({
  type: "session.status",
  data: { sessionID: v2Session, status: { type: "busy" } },
});
if (lastState() !== "yellow") throw new Error(`V2 busy after failure should be yellow, got ${lastState()}`);

await pushEvent({
  type: "session.step.started",
  data: { sessionID: v2Session },
});
if (lastState() !== "yellow") throw new Error(`V2 session.step.started should be yellow, got ${lastState()}`);

await pushEvent({
  type: "session.reasoning.delta",
  data: { sessionID: v2Session, delta: "x" },
});
if (lastState() !== "yellow") throw new Error(`V2 session.reasoning.delta should be yellow, got ${lastState()}`);

await pushEvent({
  type: "session.status",
  data: { sessionID: v2Session, status: { type: "idle" } },
});
if (lastState() !== "green") throw new Error(`V2 idle should be green, got ${lastState()}`);

const v2LogText = fs.readFileSync(logPath, "utf8");
if (!v2LogText.includes("command.execute {")) {
  throw new Error("hook.log must record V2 command execution");
}
if (!v2LogText.includes("form.created")) {
  throw new Error("hook.log must record V2 form.created event");
}

streamClosed = true;
if (notifyEvent) {
  const wake = notifyEvent;
  notifyEvent = null;
  wake();
}
"#;

    let output = Command::new("node")
        .args(["--input-type=module", "--eval", node_script])
        .arg(&plugin_path)
        .output()
        .expect("Node.js is required to verify the OpenCode plugin contract");

    assert!(
        output.status.success(),
        "Node.js plugin contract test failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_cli_flags_parent_pid_and_session_id() {
    let old_session = std::env::var_os("TRAFFIC_STATUS_SESSION");
    let old_parent = std::env::var_os("TRAFFIC_STATUS_PARENT_PID");
    std::env::remove_var("TRAFFIC_STATUS_SESSION");
    std::env::remove_var("TRAFFIC_STATUS_PARENT_PID");

    let args: Vec<String> = [
        "traffic-status",
        "on",
        "OpenCode",
        "--parent-pid",
        "4242",
        "--session-id",
        "opencode-4242-deadbeef",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    assert_eq!(traffic_status::cli::resolve_parent_pid(&args), Some(4242));
    assert_eq!(
        traffic_status::cli::resolve_session_id(&args),
        "opencode-4242-deadbeef"
    );

    if let Some(value) = old_session {
        std::env::set_var("TRAFFIC_STATUS_SESSION", value);
    }
    if let Some(value) = old_parent {
        std::env::set_var("TRAFFIC_STATUS_PARENT_PID", value);
    }
}

#[test]
fn test_global_install_and_uninstall_lifecycle() {
    let dir = tempdir().unwrap();
    let temp_home = dir.path().to_path_buf();

    // Set temporary HOME / USERPROFILE for test isolation
    std::env::set_var("USERPROFILE", &temp_home);
    std::env::set_var("HOME", &temp_home);
    std::env::set_var("LOCALAPPDATA", temp_home.join("AppData").join("Local"));

    // Sentinel files in global directories
    let global_claude_sentinel = temp_home.join(".claude").join("commands").join("custom.md");
    let global_opencode_sentinel = temp_home
        .join(".config")
        .join("opencode")
        .join("plugins")
        .join("custom.js");

    fs::create_dir_all(global_claude_sentinel.parent().unwrap()).unwrap();
    fs::create_dir_all(global_opencode_sentinel.parent().unwrap()).unwrap();
    fs::write(&global_claude_sentinel, "# Unrelated Global Claude Command").unwrap();
    fs::write(
        &global_opencode_sentinel,
        "// Unrelated Global OpenCode Plugin",
    )
    .unwrap();

    // Legacy marked global OpenCode command must be removed on install.
    let global_opencode_cmd = temp_home
        .join(".config")
        .join("opencode")
        .join("commands")
        .join("traffic.md");
    fs::create_dir_all(global_opencode_cmd.parent().unwrap()).unwrap();
    fs::write(&global_opencode_cmd, format!("{MARKER_MD}\n# Legacy")).unwrap();

    // Legacy marked Antigravity skill path must migrate to ~/.gemini/skills.
    let legacy_gemini_skill = temp_home
        .join(".gemini")
        .join("antigravity")
        .join("skills")
        .join("traffic-status")
        .join("SKILL.md");
    fs::create_dir_all(legacy_gemini_skill.parent().unwrap()).unwrap();
    fs::write(&legacy_gemini_skill, format!("{MARKER_MD}\n# Legacy skill")).unwrap();

    // 1. Install globally
    traffic_status::installer::install_global(false, false);

    let global_claude = temp_home
        .join(".claude")
        .join("commands")
        .join("traffic.md");
    let global_qoder = temp_home.join(".qoder").join("commands").join("traffic.md");
    let global_codex = temp_home.join(".codex").join("commands").join("traffic.md");
    let global_gemini = temp_home
        .join(".gemini")
        .join("commands")
        .join("traffic.md");
    let global_gemini_skill = temp_home
        .join(".gemini")
        .join("skills")
        .join("traffic-status")
        .join("SKILL.md");
    let global_agent_skill = temp_home
        .join(".agents")
        .join("skills")
        .join("traffic-status")
        .join("SKILL.md");
    let global_opencode_plugin = temp_home
        .join(".config")
        .join("opencode")
        .join("plugins")
        .join("traffic-status.js");
    let alt_opencode_plugin = temp_home
        .join(".opencode")
        .join("plugins")
        .join("traffic-status.js");

    for command_file in [&global_claude, &global_qoder, &global_codex, &global_gemini] {
        assert!(
            command_file.exists(),
            "Global command should exist: {}",
            command_file.display()
        );
        let content = fs::read_to_string(command_file).unwrap();
        assert!(has_our_marker(&content));
        assert!(
            content.contains("Start-Process")
                && content.contains("'on'")
                && content.contains("'off'"),
            "Global command must launch and dismiss detached: {}",
            command_file.display()
        );
        assert!(
            content.len() < 1000,
            "Global command template should stay minimal: {}",
            command_file.display()
        );
    }

    assert!(
        !global_opencode_cmd.exists(),
        "Legacy global OpenCode command should be removed"
    );
    assert!(
        global_opencode_plugin.exists(),
        "Global OpenCode plugin should exist"
    );
    assert!(
        alt_opencode_plugin.exists(),
        "Global .opencode plugin should exist"
    );
    assert!(
        global_gemini_skill.exists(),
        "Global Gemini skill should exist"
    );
    assert!(
        global_agent_skill.exists(),
        "Global agent skill should exist"
    );
    assert!(fs::read_to_string(&global_gemini_skill)
        .unwrap()
        .contains("generated-by: traffic-status"));
    assert!(fs::read_to_string(&global_agent_skill)
        .unwrap()
        .contains("generated-by: traffic-status"));
    assert!(
        !legacy_gemini_skill.exists(),
        "Legacy global Antigravity skill path should be removed"
    );

    // Sentinel files untouched
    assert!(global_claude_sentinel.exists());
    assert!(global_opencode_sentinel.exists());

    // 2. Uninstall globally
    traffic_status::installer::uninstall_global(false, false);

    for removed in [
        &global_claude,
        &global_qoder,
        &global_codex,
        &global_gemini,
        &global_gemini_skill,
        &global_agent_skill,
        &global_opencode_plugin,
        &alt_opencode_plugin,
    ] {
        assert!(
            !removed.exists(),
            "Global install file should be removed: {}",
            removed.display()
        );
    }

    // Sentinel files MUST remain intact
    assert!(
        global_claude_sentinel.exists(),
        "Unrelated user global command must NOT be deleted"
    );
    assert!(
        global_opencode_sentinel.exists(),
        "Unrelated user global plugin must NOT be deleted"
    );
}

#[test]
fn test_light_state_parsing() {
    assert_eq!(LightState::parse_str("green"), Some(LightState::Green));
    assert_eq!(LightState::parse_str("ready"), Some(LightState::Green));
    assert_eq!(LightState::parse_str("done"), Some(LightState::Green));
    assert_eq!(LightState::parse_str("yellow"), Some(LightState::Yellow));
    assert_eq!(LightState::parse_str("working"), Some(LightState::Yellow));
    assert_eq!(LightState::parse_str("thinking"), Some(LightState::Yellow));
    assert_eq!(LightState::parse_str("red"), Some(LightState::Red));
    assert_eq!(LightState::parse_str("error"), Some(LightState::Red));
    assert_eq!(LightState::parse_str("needs_input"), Some(LightState::Red));
    assert_eq!(LightState::parse_str("off"), Some(LightState::Off));
    assert_eq!(LightState::parse_str("unknown_state"), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_server_http_security_and_contracts() {
    use crossbeam_channel::unbounded;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use traffic_status::ipc::start_ipc_server;
    use traffic_status::types::IpcCommand;

    let (tx, _rx) = unbounded::<IpcCommand>();
    let port = 18765; // Test port
    let repaint_ctx = eframe::egui::Context::default();
    let server_ctx = repaint_ctx.clone();

    let server_handle = tokio::spawn(async move {
        let _ = start_ipc_server(port, tx, Some(server_ctx)).await;
    });

    // Wait for server to bind
    tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;

    // 1. GET /ping -> 200 OK
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        stream
            .write_all(b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains(r#""app":"traffic-status""#));
    }

    // 2. GET /state -> 405 Method Not Allowed (CSRF prevention)
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        stream
            .write_all(
                b"GET /state?state=yellow HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 405 Method Not Allowed"));
    }

    // 3. POST /state without Content-Type -> 415 Unsupported Media Type
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        stream
            .write_all(
                b"POST /state HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"state\":\"yellow\"}",
            )
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 415 Unsupported Media Type"));
    }

    // 4. POST /state with invalid JSON -> 400 Bad Request
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        stream
            .write_all(
                b"POST /state HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{invalid json..",
            )
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 400 Bad Request"));
    }

    // 5. POST /state with valid JSON -> 200 OK, even when headers and body
    // arrive in separate TCP writes (Invoke-WebRequest behaves this way).
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        let body = r#"{"session_id":"test-sess","state":"yellow","message":"Running tests"}"#;
        let headers = format!(
            "POST /state HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        tokio::time::sleep(tokio::time::Duration::from_millis(20)).await;
        stream.write_all(body.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains(r#""status":"ok""#));
        assert!(resp.contains(r#""session_id":"test-sess""#));
        assert!(
            repaint_ctx.has_requested_repaint(),
            "POST /state must wake the egui event loop immediately"
        );
    }

    server_handle.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_server_survives_1000_malformed_requests() {
    use crossbeam_channel::unbounded;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::time::{timeout, Duration};
    use traffic_status::ipc::start_ipc_server;
    use traffic_status::types::IpcCommand;

    let (tx, _rx) = unbounded::<IpcCommand>();
    let port = 18766;

    let server_handle = tokio::spawn(async move {
        let _ = start_ipc_server(port, tx, None).await;
    });

    tokio::time::sleep(Duration::from_millis(200)).await;

    let payloads: Vec<Vec<u8>> = vec![
        b"garbage\r\n\r\n".to_vec(),
        b"GET\r\n\r\n".to_vec(),
        b"POST /state HTTP/1.1\r\nHost: localhost\r\n\r\n{not-json".to_vec(),
        b"\x00\x01\x02\xff\xfe\r\n\r\n".to_vec(),
        b"GET /state HTTP/1.1\r\nHost: evil.example.com\r\n\r\n".to_vec(),
        b"POST /state HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: not-a-number\r\n\r\n{}".to_vec(),
        b"OPTIONS * HTTP/1.1\r\nHost: localhost\r\n\r\n".to_vec(),
        vec![b'A'; 70_000], // larger than the 64 KB read limit
    ];

    for i in 0..1000 {
        let payload = payloads[i % payloads.len()].clone();
        if let Ok(mut stream) = TcpStream::connect(format!("127.0.0.1:{port}")).await {
            let _ = stream.write_all(&payload).await;
            let _ = stream.flush().await;
            let mut buf = Vec::new();
            let _ = timeout(Duration::from_secs(2), stream.read_to_end(&mut buf)).await;
        }
    }

    // The server must still answer correctly after the flood.
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
        .await
        .expect("server should still accept connections");
    stream
        .write_all(b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut buf = Vec::new();
    timeout(Duration::from_secs(2), stream.read_to_end(&mut buf))
        .await
        .expect("server should respond within timeout")
        .unwrap();
    let resp = String::from_utf8_lossy(&buf);
    assert!(
        resp.starts_with("HTTP/1.1 200 OK"),
        "server unhealthy after malformed-request flood: {resp:?}"
    );

    server_handle.abort();
}

#[test]
fn test_parent_pid_termination_removes_session_and_exits() {
    use traffic_status::app::session::{AppEffect, SessionStore};
    use traffic_status::process::is_process_alive;
    use traffic_status::types::IpcCommand;

    // Spawn a real child process that exits when killed, simulating an IDE/terminal closing.
    #[cfg(target_os = "windows")]
    let mut child = std::process::Command::new("cmd")
        .args(["/C", "ping -n 30 127.0.0.1 >nul"])
        .spawn()
        .expect("failed to spawn helper child process");
    #[cfg(not(target_os = "windows"))]
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("failed to spawn helper child process");

    let pid = child.id();
    assert!(is_process_alive(pid), "newly spawned child should be alive");

    let mut store = SessionStore::with_default_session();
    store.apply(IpcCommand::SessionOn {
        session_id: format!("opencode-{pid}"),
        label: Some("OpenCode".to_string()),
        source: Some("OpenCode".to_string()),
        parent_pid: Some(pid),
        initial_state: Some(LightState::Green),
    });

    assert!(store.prune_dead_parents(is_process_alive).is_empty());

    let _ = child.kill();
    let _ = child.wait();
    assert!(
        !is_process_alive(pid),
        "killed child process must report not alive"
    );

    let effects = store.prune_dead_parents(is_process_alive);
    assert_eq!(
        effects,
        vec![AppEffect::CloseWindow, AppEffect::ExitProcess]
    );
    assert!(store.is_empty());
}
