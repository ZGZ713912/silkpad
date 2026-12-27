//! Direct Hyprland IPC client (zero-fork dispatch + live active window tracking).

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

#[derive(Clone)]
pub struct HyprlandIpc {
    active_class: Arc<RwLock<Option<String>>>,
}

impl Default for HyprlandIpc {
    fn default() -> Self {
        Self::new()
    }
}

impl HyprlandIpc {
    pub fn new() -> Self {
        let active_class = Arc::new(RwLock::new(None));
        let slot = Arc::clone(&active_class);
        std::thread::Builder::new()
            .name("silkpad-hypr-events".into())
            .spawn(move || active_window_loop(slot))
            .ok();
        Self { active_class }
    }

    pub fn active_window_class(&self) -> Option<String> {
        self.active_class.read().ok().and_then(|g| g.clone())
    }

    /// Execute a Hyprland dispatcher directly over `.socket.sock` (<0.2ms, no fork).
    pub fn dispatch(&self, dispatcher: &str, args: &str) -> Result<String, std::io::Error> {
        let Some(sock) = command_socket_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "HYPRLAND_INSTANCE_SIGNATURE not found",
            ));
        };
        let mut stream = UnixStream::connect(sock)?;
        stream.set_write_timeout(Some(Duration::from_millis(200)))?;
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        let cmd = if args.trim().is_empty() {
            format!("dispatch {dispatcher}")
        } else {
            format!("dispatch {dispatcher} {args}")
        };
        stream.write_all(cmd.as_bytes())?;
        let mut resp = String::new();
        let _ = stream.read_to_string(&mut resp);
        Ok(resp)
    }

    /// Send an arbitrary Hyprland IPC request (e.g. `j/activewindow`).
    pub fn request(&self, req: &str) -> Result<String, std::io::Error> {
        let Some(sock) = command_socket_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "HYPRLAND_INSTANCE_SIGNATURE not found",
            ));
        };
        let mut stream = UnixStream::connect(sock)?;
        stream.set_write_timeout(Some(Duration::from_millis(200)))?;
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        stream.write_all(req.as_bytes())?;
        let mut resp = String::new();
        let _ = stream.read_to_string(&mut resp);
        Ok(resp)
    }
}

fn hypr_instance_dir() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let base = PathBuf::from(runtime).join("hypr");
    if let Ok(sig) = std::env::var("HYPRLAND_INSTANCE_SIGNATURE") {
        if !sig.is_empty() {
            let p = base.join(sig);
            if p.exists() {
                return Some(p);
            }
        }
    }
    // Auto-discover the newest Hyprland instance (useful when started by systemd before env import).
    let entries = std::fs::read_dir(base).ok()?;
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.join(".socket.sock").exists())
}

fn command_socket_path() -> Option<PathBuf> {
    Some(hypr_instance_dir()?.join(".socket.sock"))
}

fn event_socket_path() -> Option<PathBuf> {
    Some(hypr_instance_dir()?.join(".socket2.sock"))
}

fn active_window_loop(slot: Arc<RwLock<Option<String>>>) {
    // Seed initial active window class via j/activewindow.
    if let Some(cmd_sock) = command_socket_path() {
        if let Ok(mut s) = UnixStream::connect(cmd_sock) {
            let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
            if s.write_all(b"j/activewindow").is_ok() {
                let mut buf = String::new();
                if s.read_to_string(&mut buf).is_ok() {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&buf) {
                        if let Some(cls) = v.get("class").and_then(|c| c.as_str()) {
                            if !cls.is_empty() {
                                if let Ok(mut w) = slot.write() {
                                    *w = Some(cls.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    loop {
        if let Some(path) = event_socket_path() {
            if let Ok(stream) = UnixStream::connect(&path) {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(rest) = line.strip_prefix("activewindow>>") {
                        let class = rest.split(',').next().unwrap_or("").trim();
                        if let Ok(mut w) = slot.write() {
                            *w = if class.is_empty() {
                                None
                            } else {
                                Some(class.to_string())
                            };
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
