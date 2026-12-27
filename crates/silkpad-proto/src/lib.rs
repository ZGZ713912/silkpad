//! Wire protocol between `silkpadd` and its clients (Quickshell ii, studio, CLI).
//!
//! Transport: newline-delimited JSON-RPC 2.0 over a unix stream socket at
//! [`socket_path`] (mode 0600, current user only).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use silkpad_core::config::Config;
use silkpad_core::recording::DeviceInfo;
use silkpad_core::{Frame, Geometry, GestureStatus};

/// Bumped on any breaking change to method names or payloads.
pub const PROTOCOL_VERSION: u32 = 1;

/// `$XDG_RUNTIME_DIR/silkpad.sock`, falling back to `/tmp/silkpad-$UID.sock`.
pub fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("silkpad.sock"),
        _ => {
            // SAFETY: getuid has no preconditions and cannot fail.
            let uid = unsafe { libc::getuid() };
            PathBuf::from(format!("/tmp/silkpad-{uid}.sock"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    pub fn ok(id: Option<u64>, value: impl Serialize) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(serde_json::to_value(value).unwrap_or(serde_json::Value::Null)),
            error: None,
        }
    }

    pub fn err(id: Option<u64>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// Client → daemon calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Handshake; returns [`Hello`].
    Hello,
    /// Return live daemon status and telemetry ([`DaemonStatus`]).
    GetStatus,
    /// Return the full active [`Config`].
    GetConfig,
    /// Validate, persist, and hot-apply a new [`Config`].
    SetConfig(Box<Config>),
    /// Reset config to macOS defaults, persist, and hot-apply.
    ResetConfig,
    /// Pause or resume processing (ungrabs hardware when disabled).
    SetEnabled {
        enabled: bool,
    },
    /// Start streaming raw [`Frame`]s as `frame` notifications.
    SubscribeFrames,
    /// Start streaming throttled [`LiveSnapshot`] + `action_event` + `config_changed`.
    SubscribeLive {
        #[serde(default)]
        fps: Option<u8>,
    },
    Unsubscribe,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub daemon_version: String,
    pub device: Option<DeviceInfo>,
    pub geometry: Option<Geometry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentGestureEvent {
    pub t_ms: u64,
    pub rule_id: String,
    pub rule_name: String,
    pub trigger_label: String,
    pub action_label: String,
    pub velocity_mm_s: f64,
    pub scale: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub daemon_version: String,
    pub device_path: Option<String>,
    pub device: Option<DeviceInfo>,
    pub geometry: Option<Geometry>,
    pub enabled: bool,
    pub grabbed: bool,
    pub active_backend: String,
    pub hypr_plugin_connected: bool,
    pub active_app: Option<String>,
    pub active_rate_hz: f64,
    pub latency_p50_us: u64,
    pub latency_p99_us: u64,
    pub gesture: GestureStatus,
    pub recent_events: Vec<RecentGestureEvent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSnapshot {
    pub frame: Frame,
    pub gesture: GestureStatus,
    pub active_app: Option<String>,
    pub active_backend: String,
    pub hypr_plugin_connected: bool,
    pub grabbed: bool,
    pub enabled: bool,
    pub active_rate_hz: f64,
    pub latency_p50_us: u64,
}

/// Daemon → client notifications (no `id`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Notification {
    Frame(Frame),
    Live(LiveSnapshot),
    ActionEvent(RecentGestureEvent),
    ConfigChanged(Box<Config>),
    StatusChanged(Box<DaemonStatus>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_shape() {
        let r = Request {
            jsonrpc: "2.0".into(),
            id: Some(1),
            call: Call::SubscribeFrames,
        };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(s, r#"{"jsonrpc":"2.0","id":1,"method":"subscribe_frames"}"#);
        assert_eq!(serde_json::from_str::<Request>(&s).unwrap(), r);
    }

    #[test]
    fn set_enabled_roundtrip() {
        let r = Request {
            jsonrpc: "2.0".into(),
            id: Some(42),
            call: Call::SetEnabled { enabled: false },
        };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&s).unwrap(), r);
    }

    #[test]
    fn socket_path_prefers_runtime_dir() {
        let p = socket_path();
        assert!(p.to_string_lossy().ends_with(".sock"));
    }
}
