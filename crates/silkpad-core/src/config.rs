//! Configuration schema for silkpad (shared by core, rules, daemon, CLI and UI).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccelProfile {
    /// Smooth macOS-inspired sigmoid/power curve: high precision at slow speeds,
    /// effortless cross-screen travel on fast flicks.
    #[default]
    Macos,
    /// Gentle linear-plus-boost adaptive curve.
    Adaptive,
    /// Constant 1:1 gain (no velocity scaling).
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputBackendMode {
    /// Prefer the native Hyprland plugin when connected, fall back to uinput automatically.
    #[default]
    Auto,
    /// Force Hyprland native plugin injection (no uinput fallback).
    Hyprland,
    /// Force uinput virtual pointer/keyboard + Hyprland IPC dispatchers.
    Uinput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointerConfig {
    pub enabled: bool,
    /// Base tracking speed multiplier (0.2 .. 3.0, default 1.0).
    pub speed: f64,
    pub accel_profile: AccelProfile,
    /// Strength of velocity acceleration (0.0 .. 2.0, default 1.0).
    pub accel_strength: f64,
    /// Physical click button maps 1f=left, 2f=right, 3f=middle.
    pub clickfinger: bool,
    /// Light tap to click.
    pub tap_to_click: bool,
    /// Two-finger tap emits right click.
    pub two_finger_tap_right_click: bool,
    /// Three-finger tap emits middle click (when no 3-finger tap rule overrides it).
    pub three_finger_tap_middle_click: bool,
    /// Maximum tap duration in ms.
    pub tap_timeout_ms: u64,
    /// Maximum finger travel in mm to still count as a tap.
    pub tap_max_move_mm: f64,
    /// Suppress tiny pointer jitter for N ms around physical click down/up.
    pub click_jitter_guard_ms: u64,
}

impl Default for PointerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            speed: 0.90,
            accel_profile: AccelProfile::Macos,
            accel_strength: 0.90,
            clickfinger: true,
            tap_to_click: true,
            two_finger_tap_right_click: true,
            three_finger_tap_middle_click: true,
            tap_timeout_ms: 170,
            tap_max_move_mm: 1.8,
            click_jitter_guard_ms: 45,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollConfig {
    /// macOS-style content moves with fingers.
    pub natural_scroll: bool,
    /// Scroll sensitivity multiplier (0.1 .. 3.0, default 0.85).
    pub speed: f64,
    /// Allow horizontal two-finger scrolling.
    pub horizontal_scroll: bool,
    /// Smooth momentum coasting after lifting fingers.
    pub inertia_enabled: bool,
    /// Exponential decay time constant tau in ms (120 .. 800, default 360).
    pub inertia_decay_ms: f64,
    /// Soft directional axis assist (0.0 = completely free diagonal, 0.55 = macOS-like,
    /// 1.0 = strong axis bias). Never hard-locks for 100ms like libinput.
    pub axis_assist: f64,
    /// Enable native 2-finger pinch-to-zoom separation from scroll.
    pub two_finger_pinch_zoom: bool,
    /// Pinch zoom sensitivity multiplier (0.3 .. 2.5).
    pub pinch_sensitivity: f64,
    /// Double-tap with two fingers triggers Smart Zoom.
    pub smart_zoom_double_tap: bool,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            natural_scroll: true,
            speed: 0.70,
            horizontal_scroll: true,
            inertia_enabled: true,
            inertia_decay_ms: 190.0,
            axis_assist: 0.65,
            two_finger_pinch_zoom: true,
            pinch_sensitivity: 0.85,
            smart_zoom_double_tap: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreeFingerDragConfig {
    /// macOS Accessibility-style three-finger drag (replaces fusuma+ydotool with <1ms latency).
    pub enabled: bool,
    /// Movement threshold in mm before drag engages (default 1.0mm).
    pub start_threshold_mm: f64,
    /// Grace period in ms after lifting 3 fingers to reposition and keep dragging (0 = immediate release).
    pub drag_lock_ms: u64,
    /// Pointer speed multiplier during 3-finger drag (default 1.0).
    pub speed_multiplier: f64,
}

impl Default for ThreeFingerDragConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            start_threshold_mm: 1.0,
            drag_lock_ms: 320,
            speed_multiplier: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PalmConfig {
    pub enabled: bool,
    /// Contacts with raw `touch_major >= palm_major_threshold` are rejected as palms.
    pub palm_major_threshold: i32,
    /// Side edge margin in mm where stationary contacts are ignored as resting palms.
    pub edge_margin_mm: f64,
    /// Cooldown in ms after a multi-finger gesture ends to prevent uneven lift-off jitter.
    pub lift_guard_ms: u64,
}

impl Default for PalmConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            palm_major_threshold: 960,
            edge_margin_mm: 7.0,
            lift_guard_ms: 75,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GestureTuningConfig {
    /// Staggered finger landing window in ms so 3/4/5-finger landings settle smoothly.
    pub landing_settle_ms: u64,
    /// Minimum travel in mm before locking swipe direction.
    pub swipe_engage_mm: f64,
    /// Deliberate drag distance in mm required to commit a discrete swipe.
    pub swipe_commit_mm: f64,
    /// Instantaneous speed (mm/s) that lets a quick short flick commit immediately.
    pub flick_velocity_mm_s: f64,
    /// Minimum distance in mm even for a high-speed flick.
    pub flick_min_distance_mm: f64,
    /// Dominant-to-minor axis ratio for smooth directional lock (e.g. 1.35).
    pub direction_lock_ratio: f64,
    /// Scale delta (e.g. 0.22 means <=0.78 for pinch-in or >=1.22 for spread-out) for 4/5f pinch.
    pub pinch_commit_delta: f64,
    /// Scale multiplier forwarded to Hyprland 1:1 workspace swipe (1.0 = default).
    pub workspace_swipe_scale: f64,
    /// Invert horizontal direction for swipe workspace gestures (macOS natural swipe).
    pub natural_swipe: bool,
    /// Hold gesture minimum duration in ms.
    pub hold_duration_ms: u64,
}

impl Default for GestureTuningConfig {
    fn default() -> Self {
        Self {
            landing_settle_ms: 28,
            swipe_engage_mm: 3.0,
            swipe_commit_mm: 18.0,
            flick_velocity_mm_s: 165.0,
            flick_min_distance_mm: 6.0,
            direction_lock_ratio: 1.35,
            pinch_commit_delta: 0.14,
            workspace_swipe_scale: 1.0,
            natural_swipe: true,
            hold_duration_ms: 380,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwipeDirection {
    Left,
    Right,
    Up,
    Down,
    Horizontal,
    Vertical,
}

impl SwipeDirection {
    pub fn matches(self, actual: SwipeDirection) -> bool {
        match self {
            SwipeDirection::Horizontal => {
                matches!(
                    actual,
                    SwipeDirection::Left | SwipeDirection::Right | SwipeDirection::Horizontal
                )
            }
            SwipeDirection::Vertical => {
                matches!(
                    actual,
                    SwipeDirection::Up | SwipeDirection::Down | SwipeDirection::Vertical
                )
            }
            other => other == actual,
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(
            self,
            SwipeDirection::Left | SwipeDirection::Right | SwipeDirection::Horizontal
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinchDirection {
    In,
    Out,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GestureTrigger {
    Swipe {
        fingers: u8,
        direction: SwipeDirection,
    },
    Pinch {
        fingers: u8,
        direction: PinchDirection,
    },
    Tap {
        fingers: u8,
    },
    Click {
        fingers: u8,
    },
    DoubleTap {
        fingers: u8,
    },
    Hold {
        fingers: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// 1:1 follow-finger Hyprland workspace swipe (uses Hyprland plugin when connected,
    /// falls back to smooth threshold workspace switch via IPC).
    WorkspaceSwipe1To1,
    /// Native Wayland pinch-to-zoom forwarded to compositor/client (or Ctrl+/- fallback).
    NativePinch,
    /// Hyprland dispatcher executed directly over Hyprland's IPC socket.
    HyprlandDispatch { dispatcher: String, args: String },
    /// Quickshell `ii` IPC call: `qs -c ii ipc call <target> <function> [args...]`.
    QuickshellIpc {
        target: String,
        function: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// Synthesise a key combination via uinput virtual keyboard (e.g. `["LEFTALT", "LEFT"]`).
    KeyCombo { keys: Vec<String> },
    /// Run an arbitrary shell command (`sh -c`).
    Command { command: String },
    /// Continuous volume scrub during swipe.
    ContinuousVolume,
    /// Continuous brightness scrub during swipe.
    ContinuousBrightness,
    /// Smart Zoom (Ctrl+0 toggle or zoom reset).
    SmartZoom,
    /// Explicitly disabled.
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GestureRule {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub name: String,
    pub gesture: GestureTrigger,
    /// Optional case-insensitive substring or `|`-separated window class filter (e.g. `"firefox|zen|chromium"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    pub action: Action,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Master enable switch (when false, daemon ungrabs or passes through without gestures).
    pub enabled: bool,
    /// Grab the evdev device exclusively so libinput stops double-processing it.
    pub grab_device: bool,
    /// Preferred output path.
    pub output_backend: OutputBackendMode,
    pub pointer: PointerConfig,
    pub scroll: ScrollConfig,
    pub three_finger_drag: ThreeFingerDragConfig,
    pub palm: PalmConfig,
    pub gestures: GestureTuningConfig,
    pub rules: Vec<GestureRule>,
}

impl Default for Config {
    fn default() -> Self {
        Self::macos_defaults()
    }
}

impl Config {
    /// Curated macOS-like defaults integrated with Hyprland + Quickshell `ii`.
    pub fn macos_defaults() -> Self {
        Self {
            enabled: true,
            grab_device: true,
            output_backend: OutputBackendMode::Auto,
            pointer: PointerConfig::default(),
            scroll: ScrollConfig::default(),
            three_finger_drag: ThreeFingerDragConfig::default(),
            palm: PalmConfig::default(),
            gestures: GestureTuningConfig::default(),
            rules: default_rules(),
        }
    }

    /// Clamp numeric values to safe, physically meaningful ranges.
    pub fn sanitize(&mut self) {
        self.pointer.speed = self.pointer.speed.clamp(0.15, 3.5);
        self.pointer.accel_strength = self.pointer.accel_strength.clamp(0.0, 2.5);
        self.pointer.tap_timeout_ms = self.pointer.tap_timeout_ms.clamp(60, 450);
        self.pointer.tap_max_move_mm = self.pointer.tap_max_move_mm.clamp(0.5, 6.0);
        self.pointer.click_jitter_guard_ms = self.pointer.click_jitter_guard_ms.clamp(0, 150);

        self.scroll.speed = self.scroll.speed.clamp(0.1, 4.0);
        self.scroll.inertia_decay_ms = self.scroll.inertia_decay_ms.clamp(80.0, 1200.0);
        self.scroll.axis_assist = self.scroll.axis_assist.clamp(0.0, 1.0);
        self.scroll.pinch_sensitivity = self.scroll.pinch_sensitivity.clamp(0.2, 3.0);

        self.three_finger_drag.start_threshold_mm =
            self.three_finger_drag.start_threshold_mm.clamp(0.2, 5.0);
        self.three_finger_drag.drag_lock_ms = self.three_finger_drag.drag_lock_ms.clamp(0, 1000);
        self.three_finger_drag.speed_multiplier =
            self.three_finger_drag.speed_multiplier.clamp(0.3, 2.5);

        self.palm.palm_major_threshold = self.palm.palm_major_threshold.clamp(300, 3000);
        self.palm.edge_margin_mm = self.palm.edge_margin_mm.clamp(0.0, 25.0);
        self.palm.lift_guard_ms = self.palm.lift_guard_ms.clamp(0, 250);

        self.gestures.landing_settle_ms = self.gestures.landing_settle_ms.clamp(0, 80);
        self.gestures.swipe_engage_mm = self.gestures.swipe_engage_mm.clamp(0.8, 10.0);
        self.gestures.swipe_commit_mm = self.gestures.swipe_commit_mm.clamp(5.0, 50.0);
        self.gestures.flick_velocity_mm_s = self.gestures.flick_velocity_mm_s.clamp(40.0, 600.0);
        self.gestures.flick_min_distance_mm = self.gestures.flick_min_distance_mm.clamp(2.0, 25.0);
        self.gestures.direction_lock_ratio = self.gestures.direction_lock_ratio.clamp(1.05, 3.0);
        self.gestures.pinch_commit_delta = self.gestures.pinch_commit_delta.clamp(0.08, 0.55);
        self.gestures.workspace_swipe_scale = self.gestures.workspace_swipe_scale.clamp(0.3, 3.0);
        self.gestures.hold_duration_ms = self.gestures.hold_duration_ms.clamp(150, 1200);
    }
}

pub fn default_rules() -> Vec<GestureRule> {
    vec![
        GestureRule {
            id: "4f_workspace_swipe".into(),
            enabled: true,
            name: "Four-Finger Workspace Swipe (1:1)".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 4,
                direction: SwipeDirection::Horizontal,
            },
            app: None,
            action: Action::WorkspaceSwipe1To1,
        },
        GestureRule {
            id: "4f_swipe_up_overview".into(),
            enabled: true,
            name: "Mission Control / Overview".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 4,
                direction: SwipeDirection::Up,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "search".into(),
                function: "workspacesToggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "4f_swipe_down_focus".into(),
            enabled: true,
            name: "Toggle Floating / Expose".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 4,
                direction: SwipeDirection::Down,
            },
            app: None,
            action: Action::HyprlandDispatch {
                dispatcher: "fullscreen".into(),
                args: "1".into(),
            },
        },
        GestureRule {
            id: "4f_pinch_in_launcher".into(),
            enabled: true,
            name: "App Launcher (Launchpad)".into(),
            gesture: GestureTrigger::Pinch {
                fingers: 4,
                direction: PinchDirection::In,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "search".into(),
                function: "toggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "4f_pinch_out_sidebar".into(),
            enabled: true,
            name: "Control Center / Right Sidebar".into(),
            gesture: GestureTrigger::Pinch {
                fingers: 4,
                direction: PinchDirection::Out,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "sidebarRight".into(),
                function: "toggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "3f_swipe_left_back".into(),
            enabled: false,
            name: "Navigate Back".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 3,
                direction: SwipeDirection::Left,
            },
            app: None,
            action: Action::KeyCombo {
                keys: vec!["LEFTALT".into(), "LEFT".into()],
            },
        },
        GestureRule {
            id: "3f_swipe_right_forward".into(),
            enabled: false,
            name: "Navigate Forward".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 3,
                direction: SwipeDirection::Right,
            },
            app: None,
            action: Action::KeyCombo {
                keys: vec!["LEFTALT".into(), "RIGHT".into()],
            },
        },
        GestureRule {
            id: "3f_swipe_up_overview".into(),
            enabled: false,
            name: "Mission Control (3-Finger)".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 3,
                direction: SwipeDirection::Up,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "search".into(),
                function: "workspacesToggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "3f_swipe_down_minimize".into(),
            enabled: false,
            name: "Toggle Floating Window".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 3,
                direction: SwipeDirection::Down,
            },
            app: None,
            action: Action::HyprlandDispatch {
                dispatcher: "togglefloating".into(),
                args: "".into(),
            },
        },
        GestureRule {
            id: "5f_pinch_in_session".into(),
            enabled: true,
            name: "Session Power Menu".into(),
            gesture: GestureTrigger::Pinch {
                fingers: 5,
                direction: PinchDirection::In,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "session".into(),
                function: "toggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "5f_pinch_out_bar".into(),
            enabled: true,
            name: "Toggle Top Bar / Desktop".into(),
            gesture: GestureTrigger::Pinch {
                fingers: 5,
                direction: PinchDirection::Out,
            },
            app: None,
            action: Action::QuickshellIpc {
                target: "bar".into(),
                function: "toggle".into(),
                args: vec![],
            },
        },
        GestureRule {
            id: "5f_swipe_up".into(),
            enabled: false,
            name: "Five-Finger Swipe Up".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 5,
                direction: SwipeDirection::Up,
            },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "5f_swipe_down".into(),
            enabled: false,
            name: "Five-Finger Swipe Down".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 5,
                direction: SwipeDirection::Down,
            },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "5f_swipe_left".into(),
            enabled: false,
            name: "Five-Finger Swipe Left".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 5,
                direction: SwipeDirection::Left,
            },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "5f_swipe_right".into(),
            enabled: false,
            name: "Five-Finger Swipe Right".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 5,
                direction: SwipeDirection::Right,
            },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "4f_tap".into(),
            enabled: false,
            name: "Four-Finger Tap".into(),
            gesture: GestureTrigger::Tap { fingers: 4 },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "4f_click".into(),
            enabled: false,
            name: "Four-Finger Physical Click".into(),
            gesture: GestureTrigger::Click { fingers: 4 },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "5f_tap".into(),
            enabled: false,
            name: "Five-Finger Tap".into(),
            gesture: GestureTrigger::Tap { fingers: 5 },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "5f_click".into(),
            enabled: false,
            name: "Five-Finger Physical Click".into(),
            gesture: GestureTrigger::Click { fingers: 5 },
            app: None,
            action: Action::Disabled,
        },
        GestureRule {
            id: "2f_double_tap_smart_zoom".into(),
            enabled: true,
            name: "Smart Zoom".into(),
            gesture: GestureTrigger::DoubleTap { fingers: 2 },
            app: None,
            action: Action::SmartZoom,
        },
    ]
}
