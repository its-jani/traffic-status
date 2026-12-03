use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LightState {
    Green,
    Yellow,
    Red,
    Off,
}

impl LightState {
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.to_lowercase().trim() {
            "green" | "idle" | "ready" | "done" | "success" | "ok" | "pass" | "completed" => {
                Some(Self::Green)
            }
            "yellow" | "working" | "thinking" | "generating" | "busy" | "running"
            | "in_progress" | "warn" | "warning" => Some(Self::Yellow),
            "red" | "error" | "halted" | "needs_input" | "input" | "blocked" | "failed"
            | "fail" | "stop" | "waiting" | "review" => Some(Self::Red),
            "off" | "dim" | "standby" | "inactive" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Green => "Ready / Done",
            Self::Yellow => "Working / Thinking",
            Self::Red => "Needs Input / Error",
            Self::Off => "Standby",
        }
    }

    /// Severity used to multiplex concurrent sessions: `Red > Yellow > Green`.
    /// `Off` only describes an empty registry and ranks below everything.
    pub fn severity(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Green => 1,
            Self::Yellow => 2,
            Self::Red => 3,
        }
    }
}

/// One concurrently tracked agent session in the daemon registry.
#[derive(Debug, Clone)]
pub struct SessionEntry {
    pub id: String,
    pub label: String,
    /// Agent that owns the session (e.g. `"OpenCode"`), when reported.
    pub source: Option<String>,
    /// OS process ID of the owning agent or shell; daemon auto-drops the
    /// session once this process exits.
    pub parent_pid: Option<u32>,
    pub state: LightState,
    pub message: Option<String>,
    pub last_updated: Instant,
}

impl SessionEntry {
    pub fn new(
        id: String,
        label: Option<String>,
        source: Option<String>,
        initial_state: Option<LightState>,
    ) -> Self {
        let display_label = label.or_else(|| source.clone()).unwrap_or_else(|| {
            if id.starts_with("session-") || id.chars().count() <= 12 {
                id.clone()
            } else {
                let short_id: String = id.chars().take(8).collect();
                format!("Agent {short_id}")
            }
        });
        Self {
            id,
            label: display_label,
            source,
            parent_pid: None,
            state: initial_state.unwrap_or(LightState::Green),
            message: None,
            last_updated: Instant::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcPayload {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    /// Agent name owning the session, e.g. `"Qoder"` or `"OpenCode"`.
    #[serde(default)]
    pub source: Option<String>,
    /// Parent process ID of the agent or shell owning the session.
    #[serde(default)]
    pub parent_pid: Option<u32>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub action: Option<String>, // "on", "off", "set", "clear", "config", "ping"
    /// Desired widget scale multiplier (`/config`).
    #[serde(default)]
    pub scale: Option<f32>,
    /// Desired click-through mode (`/config`).
    #[serde(default)]
    pub ghost: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum IpcCommand {
    SetState {
        session_id: String,
        state: LightState,
        label: Option<String>,
        source: Option<String>,
        parent_pid: Option<u32>,
        message: Option<String>,
    },
    SessionOn {
        session_id: String,
        label: Option<String>,
        source: Option<String>,
        parent_pid: Option<u32>,
        initial_state: Option<LightState>,
    },
    SessionOff {
        session_id: String,
    },
    /// Desktop ergonomics: widget scale and/or click-through mode.
    UpdateConfig {
        scale: Option<f32>,
        ghost: Option<bool>,
    },
    ClearAll,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetOrientation {
    Horizontal,
    Vertical,
}
