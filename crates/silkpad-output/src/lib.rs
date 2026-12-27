//! Output backends for silkpad:
//! - [`uinput`]: Virtual pointer (hi-res scroll, buttons, motion) and virtual keyboard (key combos)
//! - [`hyprland`]: Direct Hyprland IPC dispatcher + live active window class monitor
//! - [`hypr_bridge`]: Low-latency Unix socket bridge to the native Hyprland C++ plugin
//! - [`executor`]: Unified executor for gesture actions (dispatchers, Quickshell IPC, keys, shell, volume/brightness)

pub mod executor;
pub mod hypr_bridge;
pub mod hyprland;
pub mod uinput;

pub use executor::ActionExecutor;
pub use hypr_bridge::{hypr_socket_path, HyprBridge};
pub use hyprland::HyprlandIpc;
pub use uinput::{VirtualKeyboard, VirtualPointer};
