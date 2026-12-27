//! Executes matched gesture actions (Hyprland dispatchers, Quickshell IPC,
//! virtual key combos, shell commands, continuous volume/brightness scrubbing).

use std::process::{Command, Stdio};

use silkpad_core::config::Action;

use crate::hyprland::HyprlandIpc;
use crate::uinput::VirtualKeyboard;

pub struct ActionExecutor {
    hypr: HyprlandIpc,
    keyboard: Option<VirtualKeyboard>,
    vol_accum: f64,
    bright_accum: f64,
    zoom_in_state: bool,
}

impl ActionExecutor {
    pub fn new(hypr: HyprlandIpc) -> Self {
        let keyboard = match VirtualKeyboard::new() {
            Ok(kb) => Some(kb),
            Err(e) => {
                tracing::warn!("virtual keyboard unavailable ({e}); key combos disabled");
                None
            }
        };
        Self {
            hypr,
            keyboard,
            vol_accum: 0.0,
            bright_accum: 0.0,
            zoom_in_state: false,
        }
    }

    pub fn active_window_class(&self) -> Option<String> {
        self.hypr.active_window_class()
    }

    /// Execute a discrete gesture action.
    pub fn execute(&mut self, action: &Action) {
        match action {
            Action::HyprlandDispatch { dispatcher, args } => {
                if let Err(e) = self.hypr.dispatch(dispatcher, args) {
                    tracing::debug!("direct hypr IPC failed ({e}), trying hyprctl");
                    let mut cmd = Command::new("hyprctl");
                    cmd.arg("dispatch").arg(dispatcher);
                    if !args.trim().is_empty() {
                        cmd.arg(args);
                    }
                    spawn_detached(cmd);
                }
            }
            Action::QuickshellIpc {
                target,
                function,
                args,
            } => {
                let mut cmd = Command::new("qs");
                cmd.args(["-c", "ii", "ipc", "call", target, function]);
                for a in args {
                    cmd.arg(a);
                }
                spawn_detached(cmd);
            }
            Action::KeyCombo { keys } => {
                if let Some(kb) = self.keyboard.as_mut() {
                    if let Err(e) = kb.tap_combo(keys) {
                        tracing::warn!("key combo failed: {e}");
                    }
                }
            }
            Action::Command { command } => {
                let mut cmd = Command::new("sh");
                cmd.args(["-c", command]);
                spawn_detached(cmd);
            }
            Action::SmartZoom => {
                // Toggle smooth Hyprland cursor zoom or browser Ctrl+0/Ctrl+= depending on preference.
                self.zoom_in_state = !self.zoom_in_state;
                let target = if self.zoom_in_state { "1.65" } else { "1.0" };
                let _ = self
                    .hypr
                    .request(&format!("keyword cursor:zoom_factor {target}"));
            }
            Action::WorkspaceSwipe1To1
            | Action::NativePinch
            | Action::ContinuousVolume
            | Action::ContinuousBrightness
            | Action::Disabled => {}
        }
    }

    /// Execute a continuous incremental scrub (delta in mm along swipe axis).
    pub fn scrub(&mut self, action: &Action, delta_mm: f64) {
        match action {
            Action::ContinuousVolume => {
                self.vol_accum += delta_mm;
                let step_mm = 3.0;
                while self.vol_accum.abs() >= step_mm {
                    let up = self.vol_accum > 0.0;
                    self.vol_accum -= if up { step_mm } else { -step_mm };
                    let arg = if up { "2%+" } else { "2%-" };
                    let mut cmd = Command::new("wpctl");
                    cmd.args(["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", arg]);
                    spawn_detached(cmd);
                }
            }
            Action::ContinuousBrightness => {
                self.bright_accum += delta_mm;
                let step_mm = 3.5;
                while self.bright_accum.abs() >= step_mm {
                    let up = self.bright_accum > 0.0;
                    self.bright_accum -= if up { step_mm } else { -step_mm };
                    let arg = if up { "2%+" } else { "2%-" };
                    let mut cmd = Command::new("brightnessctl");
                    cmd.args(["set", arg]);
                    spawn_detached(cmd);
                }
            }
            _ => {}
        }
    }

    /// Fallback for 2-finger pinch when Hyprland native plugin is not loaded:
    /// emits smooth Ctrl+Equal / Ctrl+Minus steps as scale changes.
    pub fn pinch_zoom_step(&mut self, zoom_in: bool) {
        let key = if zoom_in { "EQUAL" } else { "MINUS" };
        if let Some(kb) = self.keyboard.as_mut() {
            let _ = kb.tap_combo(&["LEFTCTRL".into(), key.into()]);
        }
    }

    /// Fallback workspace switch when Hyprland native plugin is not connected.
    pub fn fallback_workspace_step(&self, next: bool) {
        let arg = if next { "r+1" } else { "r-1" };
        let _ = self.hypr.dispatch("workspace", arg);
    }

    pub fn reset_scrub(&mut self) {
        self.vol_accum = 0.0;
        self.bright_accum = 0.0;
    }
}

fn spawn_detached(mut cmd: Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Err(e) = cmd.spawn() {
        tracing::warn!("failed to spawn command {:?}: {e}", cmd.get_program());
    }
}
