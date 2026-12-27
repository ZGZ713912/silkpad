//! Low-latency Unix socket bridge to the native Hyprland C++ plugin (`libsilkpad_hyprland.so`).
//!
//! The daemon listens on `$XDG_RUNTIME_DIR/silkpad-hypr.sock` (mode 0600).
//! When the Hyprland plugin is loaded, it connects and receives compact line-based
//! commands that inject directly into `CInputManager` and `CUnifiedWorkspaceSwipeGesture`,
//! bypassing libinput completely.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use silkpad_core::{MouseButton, ScrollSource};

/// `$XDG_RUNTIME_DIR/silkpad-hypr.sock`.
pub fn hypr_socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("silkpad-hypr.sock"),
        _ => {
            // SAFETY: getuid has no preconditions.
            let uid = unsafe { libc::getuid() };
            PathBuf::from(format!("/tmp/silkpad-hypr-{uid}.sock"))
        }
    }
}

pub struct HyprBridge {
    client: Arc<Mutex<Option<UnixStream>>>,
    connected: Arc<AtomicBool>,
    path: PathBuf,
}

impl HyprBridge {
    pub fn bind() -> std::io::Result<Self> {
        let path = hypr_socket_path();
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path)?;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));

        let client: Arc<Mutex<Option<UnixStream>>> = Arc::new(Mutex::new(None));
        let connected = Arc::new(AtomicBool::new(false));
        let c_slot = Arc::clone(&client);
        let c_flag = Arc::clone(&connected);

        std::thread::Builder::new()
            .name("silkpad-hypr-bridge".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    match incoming {
                        Ok(stream) => {
                            let _ = stream.set_nonblocking(true);
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(5)));
                            if let Ok(mut guard) = c_slot.lock() {
                                *guard = Some(stream);
                            }
                            c_flag.store(true, Ordering::SeqCst);
                            tracing::info!("Hyprland native plugin connected to silkpad-hypr.sock");
                        }
                        Err(e) => {
                            tracing::debug!("hypr bridge accept error: {e}");
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })?;

        Ok(Self {
            client,
            connected,
            path,
        })
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn send_line(&self, line: &str) -> bool {
        if !self.is_connected() {
            return false;
        }
        let Ok(mut guard) = self.client.lock() else {
            return false;
        };
        let Some(stream) = guard.as_mut() else {
            self.connected.store(false, Ordering::SeqCst);
            return false;
        };
        if stream.write_all(line.as_bytes()).is_err() {
            tracing::warn!("Hyprland native plugin disconnected; falling back to uinput");
            *guard = None;
            self.connected.store(false, Ordering::SeqCst);
            return false;
        }
        true
    }

    pub fn pointer_move(&self, dx: f64, dy: f64) -> bool {
        self.send_line(&format!("M {dx:.4} {dy:.4}\n"))
    }

    pub fn pointer_button(&self, btn: MouseButton, pressed: bool) -> bool {
        let code: u32 = match btn {
            MouseButton::Left => 0x110,
            MouseButton::Right => 0x111,
            MouseButton::Middle => 0x112,
        };
        self.send_line(&format!("B {code} {}\n", u8::from(pressed)))
    }

    pub fn scroll(&self, dx: f64, dy: f64, source: ScrollSource) -> bool {
        let src = match source {
            ScrollSource::Finger => 1u8,
            ScrollSource::Inertia => 2u8,
        };
        self.send_line(&format!("W {dx:.4} {dy:.4} {src}\n"))
    }

    pub fn scroll_stop(&self) -> bool {
        self.send_line("WS\n")
    }

    pub fn swipe_begin(&self, fingers: u8) -> bool {
        self.send_line(&format!("SB {fingers}\n"))
    }

    pub fn swipe_update(&self, fingers: u8, dx: f64, dy: f64) -> bool {
        self.send_line(&format!("SU {fingers} {dx:.4} {dy:.4}\n"))
    }

    pub fn swipe_end(&self, cancelled: bool) -> bool {
        self.send_line(&format!("SE {}\n", u8::from(cancelled)))
    }

    pub fn pinch_begin(&self, fingers: u8) -> bool {
        self.send_line(&format!("PB {fingers}\n"))
    }

    pub fn pinch_update(&self, fingers: u8, dx: f64, dy: f64, scale: f64, rot_deg: f64) -> bool {
        self.send_line(&format!(
            "PU {fingers} {dx:.4} {dy:.4} {scale:.5} {rot_deg:.4}\n"
        ))
    }

    pub fn pinch_end(&self, cancelled: bool) -> bool {
        self.send_line(&format!("PE {}\n", u8::from(cancelled)))
    }

    pub fn workspace_swipe_begin(&self) -> bool {
        self.send_line("WSB\n")
    }

    pub fn workspace_swipe_update(&self, delta: f64) -> bool {
        self.send_line(&format!("WSU {delta:.4}\n"))
    }

    pub fn workspace_swipe_end(&self, cancelled: bool) -> bool {
        if cancelled {
            self.send_line("WSC\n")
        } else {
            self.send_line("WSE\n")
        }
    }
}

impl Drop for HyprBridge {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
