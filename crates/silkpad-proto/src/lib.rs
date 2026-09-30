//! Wire protocol between `silkpadd` and its clients (studio, CLI,
//! compositor adapters).
//!
//! Transport: newline-delimited JSON-RPC 2.0 over a unix stream socket at
//! [`socket_path`]. The socket is created with mode 0600, so only the user
//! running the daemon can connect. This crate is the single source of truth
//! for message shapes; TypeScript types for the studio are generated from it
//! (planned for P2).
//!
//! Status: skeleton. Only the envelope and a handful of methods are defined.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Bumped on any breaking change to method names or payloads.
pub const PROTOCOL_VERSION: u32 = 0;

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
    pub id: Option<u64>,
    #[serde(flatten)]
    pub call: Call,
}

/// Client → daemon calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Handshake; returns [`Hello`].
    Hello,
    /// Start streaming raw [`silkpad_core::Frame`]s as `frame` notifications.
    SubscribeFrames,
    Unsubscribe,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub daemon_version: String,
    pub device: Option<silkpad_core::recording::DeviceInfo>,
    pub geometry: Option<silkpad_core::Geometry>,
}

/// Daemon → client notifications (no `id`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Notification {
    Frame(silkpad_core::Frame),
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
    fn socket_path_prefers_runtime_dir() {
        // Only check the shape; env is process-global so we do not mutate it.
        let p = socket_path();
        assert!(p.to_string_lossy().ends_with(".sock"));
    }
}
