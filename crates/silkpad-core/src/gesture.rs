//! Fluid, physics-driven multitouch gesture pipeline.
//!
//! Combines palm rejection, staggered-landing stabilization, zero-deadzone
//! scroll + inertia, macOS three-finger drag with reposition grace, continuous
//! 1:1 swipes & pinches with velocity-assisted flick commit, tap/clickfinger,
//! and post-gesture lift-off anti-bounce into a single pure state machine.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::config::{Config, GestureTrigger, PinchDirection, SwipeDirection};
use crate::palm::PalmFilter;
use crate::pointer::pointer_delta_px;
use crate::scroll::{scroll_delta_px, Inertia, MotionFilter};
use crate::{Contact, Frame, Geometry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollSource {
    Finger,
    Inertia,
}

/// High-level output emitted by the pure [`Pipeline`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutputEvent {
    PointerMove {
        dx: f64,
        dy: f64,
    },
    PointerButton {
        button: MouseButton,
        pressed: bool,
    },
    Scroll {
        dx: f64,
        dy: f64,
        source: ScrollSource,
    },
    ScrollStop,
    SwipeBegin {
        fingers: u8,
    },
    SwipeUpdate {
        fingers: u8,
        dx: f64,
        dy: f64,
        total_dx: f64,
        total_dy: f64,
        progress: f64,
        direction: Option<SwipeDirection>,
    },
    SwipeEnd {
        fingers: u8,
        cancelled: bool,
        committed_direction: Option<SwipeDirection>,
        velocity_mm_s: f64,
    },
    PinchBegin {
        fingers: u8,
    },
    PinchUpdate {
        fingers: u8,
        dx: f64,
        dy: f64,
        scale: f64,
        delta_scale: f64,
        rotation_deg: f64,
    },
    PinchEnd {
        fingers: u8,
        cancelled: bool,
        final_scale: f64,
        direction: Option<PinchDirection>,
    },
    GestureTriggered {
        trigger: GestureTrigger,
        velocity_mm_s: f64,
        scale: f64,
    },
    ContinuousGestureDelta {
        trigger: GestureTrigger,
        delta: f64,
    },
}

/// Live UI telemetry snapshot describing what the recogniser is currently doing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GestureStatus {
    pub state: String,
    pub fingers: u8,
    pub progress: f64,
    pub direction: Option<SwipeDirection>,
    pub pinch_scale: f64,
    pub velocity_mm_s: f64,
    pub inertia_active: bool,
    pub drag_active: bool,
    pub button_down: bool,
}

#[derive(Debug, Clone)]
enum Phase {
    Idle,
    /// Brief landing settle window so staggered multi-finger touchdowns don't misfire.
    Landing {
        start_us: u64,
        peak_fingers: u8,
        origin_centroid: (f64, f64),
        origin_contacts: HashMap<i32, (f64, f64)>,
        max_move_mm: f64,
    },
    /// Single-finger cursor tracking (tracks early displacement so staggered 2-finger
    /// landings within ~115ms cleanly roll back stray cursor drift).
    Pointing {
        start_us: u64,
        origin: (f64, f64),
        max_move_mm: f64,
        early_px: (f64, f64),
    },
    /// Two-finger touch: zero-deadzone scroll or pinch-to-zoom.
    TwoFinger {
        start_us: u64,
        origin_centroid: (f64, f64),
        origin_span: f64,
        max_move_mm: f64,
        scrolled: bool,
        pinch_active: bool,
        last_scale: f64,
        last_angle: f64,
    },
    /// Three-finger touch: either macOS Three-Finger Drag or 3-finger swipe/pinch.
    ThreeFingerPending {
        start_us: u64,
        origin_centroid: (f64, f64),
        max_move_mm: f64,
    },
    /// Active three-finger drag (BTN_LEFT held).
    ThreeFingerDragging,
    /// Waiting during post-drag grace window so user can reposition 3 fingers to continue dragging.
    DragLock {
        release_at_us: u64,
    },
    /// 3/4/5-finger multi-gesture disambiguation (swipe vs pinch vs hold).
    MultiPending {
        fingers: u8,
        start_us: u64,
        origin_centroid: (f64, f64),
        origin_radius: f64,
        origin_angle: f64,
        origin_contacts: HashMap<i32, (f64, f64)>,
        max_move_mm: f64,
        hold_fired: bool,
    },
    /// Continuous 3/4/5-finger swipe.
    Swiping {
        fingers: u8,
        start_us: u64,
        origin_radius: f64,
        origin_contacts: HashMap<i32, (f64, f64)>,
        total_dx: f64,
        total_dy: f64,
        locked_dir: Option<SwipeDirection>,
        ema_vx: f64,
        ema_vy: f64,
    },
    /// Continuous 3/4/5-finger radial pinch/spread.
    Pinching {
        fingers: u8,
        start_us: u64,
        origin_radius: f64,
        last_scale: f64,
        min_scale: f64,
        max_scale: f64,
        last_angle: f64,
        ema_dscale: f64,
        fired: Option<PinchDirection>,
    },
    /// Post-gesture anti-bounce: ignore remaining fingers lifting unevenly until surface clears.
    LiftGuard {
        until_us: u64,
        saw_zero: bool,
    },
}

pub struct Pipeline {
    geometry: Geometry,
    palm: PalmFilter,
    inertia: Inertia,
    scroll_filter: MotionFilter,
    swipe_filter: MotionFilter,
    pointer_filter: MotionFilter,
    phase: Phase,
    prev_t_us: Option<u64>,
    prev_contacts: HashMap<i32, Contact>,
    prev_button: bool,
    pressed_button: Option<MouseButton>,
    click_guard_until_us: u64,
    last_two_finger_tap_us: Option<u64>,
    last_status: GestureStatus,
}

impl Pipeline {
    pub fn new(geometry: Geometry) -> Self {
        Self {
            geometry,
            palm: PalmFilter::default(),
            inertia: Inertia::default(),
            scroll_filter: MotionFilter::new(3.2, 0.07, 0.30).with_slew_limit(true),
            swipe_filter: MotionFilter::new(5.5, 0.12, 0.16),
            pointer_filter: MotionFilter::new(7.0, 0.14, 0.10),
            phase: Phase::Idle,
            prev_t_us: None,
            prev_contacts: HashMap::new(),
            prev_button: false,
            pressed_button: None,
            click_guard_until_us: 0,
            last_two_finger_tap_us: None,
            last_status: GestureStatus {
                state: "idle".into(),
                pinch_scale: 1.0,
                ..Default::default()
            },
        }
    }

    pub fn status(&self) -> GestureStatus {
        self.last_status.clone()
    }

    pub fn needs_timer_tick(&self) -> bool {
        self.inertia.is_coasting()
            || matches!(
                self.phase,
                Phase::DragLock { .. }
                    | Phase::Landing { .. }
                    | Phase::MultiPending { .. }
                    | Phase::LiftGuard { .. }
            )
    }

    /// Release any held state cleanly (e.g. on pause/disable/device disconnect).
    pub fn reset(&mut self) -> Vec<OutputEvent> {
        let mut out = Vec::new();
        if let Some(btn) = self.pressed_button.take() {
            out.push(OutputEvent::PointerButton {
                button: btn,
                pressed: false,
            });
        }
        if matches!(
            self.phase,
            Phase::ThreeFingerDragging | Phase::DragLock { .. }
        ) {
            out.push(OutputEvent::PointerButton {
                button: MouseButton::Left,
                pressed: false,
            });
        }
        if let Phase::Swiping { fingers, .. } = self.phase {
            out.push(OutputEvent::SwipeEnd {
                fingers,
                cancelled: true,
                committed_direction: None,
                velocity_mm_s: 0.0,
            });
        }
        if let Phase::Pinching {
            fingers,
            last_scale,
            ..
        } = self.phase
        {
            out.push(OutputEvent::PinchEnd {
                fingers,
                cancelled: true,
                final_scale: last_scale,
                direction: None,
            });
        }
        if self.inertia.is_coasting() {
            out.push(OutputEvent::ScrollStop);
        }
        self.inertia.cancel();
        self.scroll_filter.reset();
        self.swipe_filter.reset();
        self.pointer_filter.reset();
        self.palm.reset();
        self.prev_contacts.clear();
        self.prev_t_us = None;
        self.prev_button = false;
        self.phase = Phase::Idle;
        self.refresh_status(0);
        out
    }

    /// Periodic timer tick (e.g. ~120 Hz) for smooth inertia coasting, drag-lock release,
    /// and hold gestures even while no evdev frames arrive.
    pub fn tick(&mut self, now_us: u64, cfg: &Config) -> Vec<OutputEvent> {
        let mut out = Vec::new();

        if self.inertia.is_coasting() {
            if let Some((dx, dy)) = self.inertia.tick(now_us, &cfg.scroll) {
                if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
                    out.push(OutputEvent::Scroll {
                        dx,
                        dy,
                        source: ScrollSource::Inertia,
                    });
                }
                if !self.inertia.is_coasting() {
                    out.push(OutputEvent::ScrollStop);
                }
            }
        }

        match &mut self.phase {
            Phase::DragLock { release_at_us } if now_us >= *release_at_us => {
                out.push(OutputEvent::PointerButton {
                    button: MouseButton::Left,
                    pressed: false,
                });
                self.phase = Phase::Idle;
            }
            Phase::LiftGuard { until_us, saw_zero } if *saw_zero && now_us >= *until_us => {
                self.phase = Phase::Idle;
            }
            Phase::MultiPending {
                fingers,
                start_us,
                max_move_mm,
                hold_fired,
                ..
            } if !*hold_fired
                && *max_move_mm < 2.0
                && now_us.saturating_sub(*start_us) >= cfg.gestures.hold_duration_ms * 1000 =>
            {
                *hold_fired = true;
                out.push(OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Hold { fingers: *fingers },
                    velocity_mm_s: 0.0,
                    scale: 1.0,
                });
            }
            _ => {}
        }

        let n = self.prev_contacts.len() as u8;
        self.refresh_status(n);
        out
    }

    /// Process one calibrated multitouch frame and emit resulting output events.
    pub fn process(&mut self, frame: &Frame, cfg: &Config) -> Vec<OutputEvent> {
        let mut out = Vec::new();
        if !cfg.enabled {
            return out;
        }

        let valid = self.palm.filter(frame, &self.geometry, &cfg.palm);
        let t_us = frame.t_us;
        let dt_s = self
            .prev_t_us
            .map(|p| t_us.saturating_sub(p) as f64 / 1e6)
            .unwrap_or(0.011)
            .clamp(0.001, 0.1);

        if frame.resync {
            self.prev_contacts.clear();
            for &c in &valid {
                self.prev_contacts.insert(c.id, c);
            }
            self.prev_t_us = Some(t_us);
            self.refresh_status(valid.len() as u8);
            return out;
        }

        // Physical click button handling (clickfinger: 1f=left, 2f=right, 3f=middle).
        if frame.button != self.prev_button {
            self.prev_button = frame.button;
            if cfg.pointer.click_jitter_guard_ms > 0 {
                self.click_guard_until_us = t_us + cfg.pointer.click_jitter_guard_ms * 1000;
            }
            if frame.button {
                // Cancel drag-lock if user clicks physically.
                if matches!(self.phase, Phase::DragLock { .. }) {
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Left,
                        pressed: false,
                    });
                    self.phase = Phase::Idle;
                }
                if valid.len() >= 4 {
                    // 4-finger / 5-finger physical click triggers a custom Click rule
                    // without leaking a stray Left mouse button press!
                    out.push(OutputEvent::GestureTriggered {
                        trigger: GestureTrigger::Click {
                            fingers: valid.len().min(5) as u8,
                        },
                        velocity_mm_s: 0.0,
                        scale: 1.0,
                    });
                    self.phase = Phase::LiftGuard {
                        until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                        saw_zero: false,
                    };
                } else {
                    let btn = if cfg.pointer.clickfinger {
                        match valid.len() {
                            2 => MouseButton::Right,
                            3 => MouseButton::Middle,
                            _ => MouseButton::Left,
                        }
                    } else {
                        MouseButton::Left
                    };
                    self.pressed_button = Some(btn);
                    out.push(OutputEvent::PointerButton {
                        button: btn,
                        pressed: true,
                    });
                }
            } else if let Some(btn) = self.pressed_button.take() {
                out.push(OutputEvent::PointerButton {
                    button: btn,
                    pressed: false,
                });
            }
        }

        let n = valid.len() as u8;
        let centroid = mean_pos(&valid);
        let (dx_mm, dy_mm) = matched_centroid_delta(&self.prev_contacts, &valid);

        // Any new touch immediately stops inertia coasting (signature macOS touch-to-stop).
        if n > 0 && self.inertia.is_coasting() {
            self.inertia.cancel();
            out.push(OutputEvent::ScrollStop);
        }

        let click_guarded = t_us < self.click_guard_until_us;

        // Dispatch based on current phase.
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        self.phase = match phase {
            Phase::Idle => {
                if n == 0 {
                    Phase::Idle
                } else if n == 1 && (cfg.gestures.landing_settle_ms == 0 || frame.button) {
                    Phase::Pointing {
                        start_us: t_us,
                        origin: centroid.unwrap_or((0.0, 0.0)),
                        max_move_mm: 0.0,
                        early_px: (0.0, 0.0),
                    }
                } else {
                    Phase::Landing {
                        start_us: t_us,
                        peak_fingers: n,
                        origin_centroid: centroid.unwrap_or((0.0, 0.0)),
                        origin_contacts: contacts_map(&valid),
                        max_move_mm: 0.0,
                    }
                }
            }

            Phase::DragLock { release_at_us } => {
                if n == 0 {
                    if t_us >= release_at_us {
                        out.push(OutputEvent::PointerButton {
                            button: MouseButton::Left,
                            pressed: false,
                        });
                        Phase::Idle
                    } else {
                        Phase::DragLock { release_at_us }
                    }
                } else if n == 3 {
                    // Seamlessly resume 3-finger drag!
                    Phase::ThreeFingerDragging
                } else if n == 1 || n == 2 {
                    // Quick check: if 3 fingers are landing staggered within 25ms, wait briefly?
                    // For immediate responsiveness, if 1 finger moves or taps after drag-lock, release!
                    if t_us < release_at_us && dx_mm.hypot(dy_mm) < 0.8 {
                        // Allow brief staggered landing up to 24ms to reach 3 fingers again.
                        Phase::DragLock {
                            release_at_us: release_at_us.min(t_us + 24_000),
                        }
                    } else {
                        out.push(OutputEvent::PointerButton {
                            button: MouseButton::Left,
                            pressed: false,
                        });
                        if n == 1 {
                            Phase::Pointing {
                                start_us: t_us,
                                origin: centroid.unwrap_or((0.0, 0.0)),
                                max_move_mm: 0.0,
                                early_px: (0.0, 0.0),
                            }
                        } else {
                            enter_two_finger(t_us, &valid)
                        }
                    }
                } else {
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Left,
                        pressed: false,
                    });
                    enter_multi_pending(n, t_us, &valid)
                }
            }

            Phase::LiftGuard { until_us, saw_zero } => {
                if n == 0 {
                    if saw_zero && t_us >= until_us {
                        Phase::Idle
                    } else {
                        Phase::LiftGuard {
                            until_us: if saw_zero {
                                until_us
                            } else {
                                t_us + cfg.palm.lift_guard_ms * 1000
                            },
                            saw_zero: true,
                        }
                    }
                } else if saw_zero {
                    // Fresh gesture started after lifting all fingers!
                    Phase::Landing {
                        start_us: t_us,
                        peak_fingers: n,
                        origin_centroid: centroid.unwrap_or((0.0, 0.0)),
                        origin_contacts: contacts_map(&valid),
                        max_move_mm: 0.0,
                    }
                } else {
                    Phase::LiftGuard {
                        until_us,
                        saw_zero: false,
                    }
                }
            }

            Phase::Landing {
                start_us,
                mut peak_fingers,
                origin_centroid,
                mut origin_contacts,
                mut max_move_mm,
            } => {
                if n == 0 {
                    // Quick tap happened within the landing window!
                    self.emit_tap(peak_fingers, t_us, start_us, max_move_mm, cfg, &mut out);
                    Phase::Idle
                } else {
                    peak_fingers = peak_fingers.max(n);
                    // Record each newly landed finger's own starting point so staggered
                    // 2/3/4/5-finger landings NEVER create fake centroid-jump travel!
                    for &c in &valid {
                        origin_contacts.entry(c.id).or_insert((c.x, c.y));
                    }
                    let cur = centroid.unwrap_or(origin_centroid);
                    max_move_mm = max_move_mm.max(max_individual_travel(&origin_contacts, &valid));
                    let elapsed_ms = t_us.saturating_sub(start_us) / 1000;

                    // Short-circuit immediately for crisp response:
                    // - 2 fingers moving immediately past noise floor → zero-deadzone scroll!
                    // - 1 finger moving > 1.6mm → instant cursor tracking (leaves room for staggered 2F landing)!
                    // - settle window elapsed → lock in finger count!
                    let fast_two_finger = n == 2 && dx_mm.hypot(dy_mm) > 0.32 && elapsed_ms >= 10;
                    let fast_one_finger = n == 1 && max_move_mm > 1.6;
                    let settled = elapsed_ms >= cfg.gestures.landing_settle_ms;

                    if fast_two_finger || fast_one_finger || settled || frame.button {
                        // If fingers already started lifting off a quick multi-finger tap
                        // (n < peak_fingers with minimal travel), stay in tap-tracking until
                        // surface clears instead of downgrading a 4F/5F tap into a 1F/2F click!
                        let lifting_quick_tap = !frame.button
                            && n < peak_fingers
                            && peak_fingers >= 2
                            && max_move_mm
                                <= cfg.pointer.tap_max_move_mm
                                    * if peak_fingers >= 4 { 1.8 } else { 1.0 }
                            && elapsed_ms
                                <= cfg.pointer.tap_timeout_ms
                                    + if peak_fingers >= 4 { 70 } else { 0 };
                        if lifting_quick_tap {
                            Phase::Landing {
                                start_us,
                                peak_fingers,
                                origin_centroid,
                                origin_contacts,
                                max_move_mm,
                            }
                        } else {
                            self.scroll_filter.reset();
                            self.swipe_filter.reset();
                            self.pointer_filter.reset();
                            match n {
                                1 => {
                                    let mut early = (0.0, 0.0);
                                    if !click_guarded && cfg.pointer.enabled {
                                        let (fdx, fdy) =
                                            self.pointer_filter.filter(dx_mm, dy_mm, dt_s);
                                        let ramp = early_pointer_ramp(max_move_mm);
                                        let (px, py) = pointer_delta_px(
                                            fdx * ramp,
                                            fdy * ramp,
                                            dt_s,
                                            &cfg.pointer,
                                        );
                                        if px.abs() > 1e-6 || py.abs() > 1e-6 {
                                            early = (px, py);
                                            out.push(OutputEvent::PointerMove { dx: px, dy: py });
                                        }
                                    }
                                    Phase::Pointing {
                                        start_us,
                                        origin: origin_centroid,
                                        max_move_mm,
                                        early_px: early,
                                    }
                                }
                                2 => {
                                    let mut next = enter_two_finger(start_us, &valid);
                                    if fast_two_finger {
                                        self.handle_two_finger(
                                            &mut next, &valid, dx_mm, dy_mm, dt_s, t_us, cfg,
                                            &mut out,
                                        );
                                    }
                                    next
                                }
                                3 => {
                                    if cfg.three_finger_drag.enabled {
                                        Phase::ThreeFingerPending {
                                            start_us,
                                            origin_centroid: cur,
                                            max_move_mm: 0.0,
                                        }
                                    } else {
                                        enter_multi_pending(3, start_us, &valid)
                                    }
                                }
                                f => enter_multi_pending(f, start_us, &valid),
                            }
                        }
                    } else {
                        Phase::Landing {
                            start_us,
                            peak_fingers,
                            origin_centroid,
                            origin_contacts,
                            max_move_mm,
                        }
                    }
                }
            }

            Phase::Pointing {
                start_us,
                origin,
                mut max_move_mm,
                mut early_px,
            } => {
                if n == 0 {
                    if self.pressed_button.is_none() {
                        self.emit_tap(1, t_us, start_us, max_move_mm, cfg, &mut out);
                    }
                    Phase::Idle
                } else if n == 1 {
                    let cur = valid[0];
                    max_move_mm = max_move_mm.max((cur.x - origin.0).hypot(cur.y - origin.1));
                    let elapsed_ms = t_us.saturating_sub(start_us) / 1000;
                    if !click_guarded && cfg.pointer.enabled {
                        let (fdx, fdy) = self.pointer_filter.filter(dx_mm, dy_mm, dt_s);
                        let ramp = if elapsed_ms < 110 && max_move_mm < 4.0 {
                            early_pointer_ramp(max_move_mm)
                        } else {
                            1.0
                        };
                        let (px, py) = pointer_delta_px(fdx * ramp, fdy * ramp, dt_s, &cfg.pointer);
                        if px.abs() > 1e-6 || py.abs() > 1e-6 {
                            if elapsed_ms <= 125 && max_move_mm <= 5.0 {
                                early_px.0 += px;
                                early_px.1 += py;
                            } else {
                                early_px = (0.0, 0.0);
                            }
                            out.push(OutputEvent::PointerMove { dx: px, dy: py });
                        }
                    }
                    Phase::Pointing {
                        start_us,
                        origin,
                        max_move_mm,
                        early_px,
                    }
                } else if self.pressed_button.is_some() {
                    // Holding physical click while a 2nd finger drags (macOS click-and-drag!):
                    // keep moving pointer smoothly with the moving finger.
                    if !click_guarded && cfg.pointer.enabled {
                        let (px, py) = pointer_delta_px(dx_mm, dy_mm, dt_s, &cfg.pointer);
                        if px.abs() > 1e-6 || py.abs() > 1e-6 {
                            out.push(OutputEvent::PointerMove { dx: px, dy: py });
                        }
                    }
                    Phase::Pointing {
                        start_us,
                        origin,
                        max_move_mm: max_move_mm + 10.0,
                        early_px: (0.0, 0.0),
                    }
                } else {
                    // Staggered multi-finger landing: if a 2nd/3rd/4th finger arrived within 125ms
                    // after minimal 1-finger drift, roll back the tiny stray cursor flash cleanly!
                    let elapsed_ms = t_us.saturating_sub(start_us) / 1000;
                    if elapsed_ms <= 125
                        && max_move_mm <= 5.0
                        && (early_px.0.abs() > 0.25 || early_px.1.abs() > 0.25)
                    {
                        out.push(OutputEvent::PointerMove {
                            dx: -early_px.0,
                            dy: -early_px.1,
                        });
                    }
                    if n == 2 {
                        self.scroll_filter.reset();
                        enter_two_finger(t_us, &valid)
                    } else if n == 3 && cfg.three_finger_drag.enabled {
                        Phase::ThreeFingerPending {
                            start_us: t_us,
                            origin_centroid: centroid.unwrap_or((0.0, 0.0)),
                            max_move_mm: 0.0,
                        }
                    } else {
                        self.swipe_filter.reset();
                        enter_multi_pending(n, t_us, &valid)
                    }
                }
            }

            mut tf @ Phase::TwoFinger { .. } => {
                if n == 0 {
                    if let Phase::TwoFinger {
                        start_us,
                        max_move_mm,
                        scrolled,
                        pinch_active,
                        last_scale,
                        ..
                    } = tf
                    {
                        if pinch_active {
                            let dir = if last_scale < 0.96 {
                                Some(PinchDirection::In)
                            } else if last_scale > 1.04 {
                                Some(PinchDirection::Out)
                            } else {
                                None
                            };
                            out.push(OutputEvent::PinchEnd {
                                fingers: 2,
                                cancelled: false,
                                final_scale: last_scale,
                                direction: dir,
                            });
                        } else if scrolled {
                            if !self.inertia.launch(t_us, &cfg.scroll) {
                                out.push(OutputEvent::ScrollStop);
                            }
                        } else {
                            self.emit_tap(2, t_us, start_us, max_move_mm, cfg, &mut out);
                        }
                    }
                    Phase::Idle
                } else if n == 2 {
                    self.handle_two_finger(
                        &mut tf, &valid, dx_mm, dy_mm, dt_s, t_us, cfg, &mut out,
                    );
                    tf
                } else if n == 1 {
                    // Finger lifted unevenly from a 2-finger scroll/pinch.
                    if let Phase::TwoFinger {
                        scrolled,
                        pinch_active,
                        last_scale,
                        ..
                    } = tf
                    {
                        if pinch_active {
                            out.push(OutputEvent::PinchEnd {
                                fingers: 2,
                                cancelled: false,
                                final_scale: last_scale,
                                direction: None,
                            });
                            Phase::LiftGuard {
                                until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                                saw_zero: false,
                            }
                        } else if scrolled {
                            // Launch inertia right away on lift-off!
                            if !self.inertia.launch(t_us, &cfg.scroll) {
                                out.push(OutputEvent::ScrollStop);
                            }
                            Phase::LiftGuard {
                                until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                                saw_zero: false,
                            }
                        } else {
                            // Possibly still a 2-finger tap releasing one finger 1 frame early.
                            Phase::TwoFinger {
                                start_us: match tf {
                                    Phase::TwoFinger { start_us, .. } => start_us,
                                    _ => t_us,
                                },
                                origin_centroid: centroid.unwrap_or((0.0, 0.0)),
                                origin_span: 1.0,
                                max_move_mm: match tf {
                                    Phase::TwoFinger { max_move_mm, .. } => max_move_mm,
                                    _ => 0.0,
                                },
                                scrolled: false,
                                pinch_active: false,
                                last_scale: 1.0,
                                last_angle: 0.0,
                            }
                        }
                    } else {
                        Phase::Idle
                    }
                } else {
                    // Escalated to 3+ fingers mid-touch.
                    if let Phase::TwoFinger {
                        scrolled,
                        pinch_active,
                        last_scale,
                        ..
                    } = tf
                    {
                        if scrolled {
                            self.inertia.cancel();
                            out.push(OutputEvent::ScrollStop);
                        }
                        if pinch_active {
                            out.push(OutputEvent::PinchEnd {
                                fingers: 2,
                                cancelled: true,
                                final_scale: last_scale,
                                direction: None,
                            });
                        }
                    }
                    if n == 3 && cfg.three_finger_drag.enabled {
                        Phase::ThreeFingerPending {
                            start_us: t_us,
                            origin_centroid: centroid.unwrap_or((0.0, 0.0)),
                            max_move_mm: 0.0,
                        }
                    } else {
                        enter_multi_pending(n, t_us, &valid)
                    }
                }
            }

            Phase::ThreeFingerPending {
                start_us,
                origin_centroid,
                mut max_move_mm,
            } => {
                if n == 0 {
                    self.emit_tap(3, t_us, start_us, max_move_mm, cfg, &mut out);
                    Phase::Idle
                } else if n >= 4 {
                    // Staggered 4-finger landing promoted cleanly!
                    enter_multi_pending(n, start_us, &valid)
                } else if n < 3 {
                    // Allow brief uneven lift for 3-finger tap.
                    if t_us.saturating_sub(start_us) <= cfg.pointer.tap_timeout_ms * 1000
                        && max_move_mm <= cfg.pointer.tap_max_move_mm
                    {
                        Phase::ThreeFingerPending {
                            start_us,
                            origin_centroid,
                            max_move_mm,
                        }
                    } else {
                        Phase::LiftGuard {
                            until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                            saw_zero: false,
                        }
                    }
                } else {
                    let cur = centroid.unwrap_or(origin_centroid);
                    max_move_mm = max_move_mm
                        .max((cur.0 - origin_centroid.0).hypot(cur.1 - origin_centroid.1));
                    if max_move_mm >= cfg.three_finger_drag.start_threshold_mm {
                        out.push(OutputEvent::PointerButton {
                            button: MouseButton::Left,
                            pressed: true,
                        });
                        let (px, py) = pointer_delta_px(
                            dx_mm * cfg.three_finger_drag.speed_multiplier,
                            dy_mm * cfg.three_finger_drag.speed_multiplier,
                            dt_s,
                            &cfg.pointer,
                        );
                        if px.abs() > 1e-6 || py.abs() > 1e-6 {
                            out.push(OutputEvent::PointerMove { dx: px, dy: py });
                        }
                        Phase::ThreeFingerDragging
                    } else {
                        Phase::ThreeFingerPending {
                            start_us,
                            origin_centroid,
                            max_move_mm,
                        }
                    }
                }
            }

            Phase::ThreeFingerDragging => {
                if n == 3 {
                    let (px, py) = pointer_delta_px(
                        dx_mm * cfg.three_finger_drag.speed_multiplier,
                        dy_mm * cfg.three_finger_drag.speed_multiplier,
                        dt_s,
                        &cfg.pointer,
                    );
                    if px.abs() > 1e-6 || py.abs() > 1e-6 {
                        out.push(OutputEvent::PointerMove { dx: px, dy: py });
                    }
                    Phase::ThreeFingerDragging
                } else if n == 0 {
                    if cfg.three_finger_drag.drag_lock_ms > 0 {
                        Phase::DragLock {
                            release_at_us: t_us + cfg.three_finger_drag.drag_lock_ms * 1000,
                        }
                    } else {
                        out.push(OutputEvent::PointerButton {
                            button: MouseButton::Left,
                            pressed: false,
                        });
                        Phase::Idle
                    }
                } else if n < 3 {
                    // Lifting fingers from 3-finger drag: hold drag lock smoothly.
                    if cfg.three_finger_drag.drag_lock_ms > 0 {
                        Phase::DragLock {
                            release_at_us: t_us + cfg.three_finger_drag.drag_lock_ms * 1000,
                        }
                    } else {
                        out.push(OutputEvent::PointerButton {
                            button: MouseButton::Left,
                            pressed: false,
                        });
                        Phase::LiftGuard {
                            until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                            saw_zero: false,
                        }
                    }
                } else {
                    // 4th finger dropped — release drag safely and start 4f gesture.
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Left,
                        pressed: false,
                    });
                    enter_multi_pending(n, t_us, &valid)
                }
            }

            Phase::MultiPending {
                fingers,
                start_us,
                origin_centroid,
                origin_radius,
                origin_angle,
                origin_contacts,
                mut max_move_mm,
                hold_fired,
            } => {
                if n == 0 {
                    if !hold_fired {
                        self.emit_tap(fingers, t_us, start_us, max_move_mm, cfg, &mut out);
                    }
                    Phase::Idle
                } else if n > fingers {
                    // Staggered landing or bunched 5-finger spread separating from 4 -> 5 contacts:
                    // Preserve the earlier smaller origin_radius if fingers were already expanding!
                    self.swipe_filter.reset();
                    let cur = centroid.unwrap_or(origin_centroid);
                    let new_radius = mean_radius(&valid, cur);
                    let elapsed_us = t_us.saturating_sub(start_us);
                    if elapsed_us <= 160_000
                        && origin_radius > 5.0
                        && new_radius > origin_radius * 1.08
                    {
                        let cur_angle = mean_angle_deg(&valid, cur);
                        let scale = (new_radius / origin_radius).clamp(0.15, 4.0);
                        out.push(OutputEvent::PinchBegin { fingers: n });
                        out.push(OutputEvent::PinchUpdate {
                            fingers: n,
                            dx: 0.0,
                            dy: 0.0,
                            scale,
                            delta_scale: scale - 1.0,
                            rotation_deg: 0.0,
                        });
                        Phase::Pinching {
                            fingers: n,
                            start_us,
                            origin_radius,
                            last_scale: scale,
                            min_scale: scale.min(1.0),
                            max_scale: scale.max(1.0),
                            last_angle: cur_angle,
                            ema_dscale: (scale - 1.0) / dt_s,
                            fired: None,
                        }
                    } else {
                        let mut next = enter_multi_pending(n, start_us, &valid);
                        if let Phase::MultiPending {
                            origin_radius: ref mut nr,
                            ..
                        } = next
                        {
                            if elapsed_us <= 140_000 && origin_radius > 5.0 && *nr > origin_radius {
                                *nr = origin_radius;
                            }
                        }
                        next
                    }
                } else if n < fingers {
                    let tap_timeout_us =
                        (cfg.pointer.tap_timeout_ms + if fingers >= 4 { 70 } else { 0 }) * 1000;
                    let tap_move_lim =
                        cfg.pointer.tap_max_move_mm * if fingers >= 4 { 1.8 } else { 1.0 };
                    if !hold_fired
                        && t_us.saturating_sub(start_us) <= tap_timeout_us
                        && max_move_mm <= tap_move_lim
                    {
                        Phase::MultiPending {
                            fingers,
                            start_us,
                            origin_centroid,
                            origin_radius,
                            origin_angle,
                            origin_contacts,
                            max_move_mm,
                            hold_fired,
                        }
                    } else {
                        Phase::LiftGuard {
                            until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                            saw_zero: false,
                        }
                    }
                } else {
                    let cur = centroid.unwrap_or(origin_centroid);
                    let total_dx = cur.0 - origin_centroid.0;
                    let total_dy = cur.1 - origin_centroid.1;
                    let dist = total_dx.hypot(total_dy);
                    let mean_ind_travel = mean_individual_travel(&origin_contacts, &valid);
                    max_move_mm = max_move_mm.max(mean_ind_travel);

                    let cur_radius = mean_radius(&valid, cur);
                    let scale = if origin_radius > 2.0 {
                        cur_radius / origin_radius
                    } else {
                        1.0
                    };
                    let dr = (cur_radius - origin_radius).abs();
                    let scale_delta = (scale - 1.0).abs();
                    let radial_ratio = if mean_ind_travel > 0.5 {
                        dr / mean_ind_travel
                    } else {
                        0.0
                    };

                    let pinch_engaged = origin_radius > 5.0
                        && (scale_delta >= 0.055 || dr >= 2.1)
                        && radial_ratio >= 0.28;
                    let swipe_engaged = dist >= cfg.gestures.swipe_engage_mm
                        && radial_ratio < 0.34
                        && scale_delta < 0.07;

                    if pinch_engaged {
                        let cur_angle = mean_angle_deg(&valid, cur);
                        out.push(OutputEvent::PinchBegin { fingers });
                        out.push(OutputEvent::PinchUpdate {
                            fingers,
                            dx: total_dx,
                            dy: total_dy,
                            scale,
                            delta_scale: scale - 1.0,
                            rotation_deg: angle_diff_deg(cur_angle, origin_angle),
                        });
                        Phase::Pinching {
                            fingers,
                            start_us,
                            origin_radius,
                            last_scale: scale,
                            min_scale: scale.min(1.0),
                            max_scale: scale.max(1.0),
                            last_angle: cur_angle,
                            ema_dscale: (scale - 1.0) / dt_s,
                            fired: None,
                        }
                    } else if swipe_engaged {
                        self.swipe_filter.reset();
                        let dir = classify_direction(
                            total_dx,
                            total_dy,
                            cfg.gestures.direction_lock_ratio,
                        );
                        let progress = swipe_progress(total_dx, total_dy, dir, cfg);
                        out.push(OutputEvent::SwipeBegin { fingers });
                        out.push(OutputEvent::SwipeUpdate {
                            fingers,
                            dx: total_dx,
                            dy: total_dy,
                            total_dx,
                            total_dy,
                            progress,
                            direction: dir,
                        });
                        Phase::Swiping {
                            fingers,
                            start_us,
                            origin_radius,
                            origin_contacts,
                            total_dx,
                            total_dy,
                            locked_dir: dir,
                            ema_vx: dx_mm / dt_s,
                            ema_vy: dy_mm / dt_s,
                        }
                    } else {
                        Phase::MultiPending {
                            fingers,
                            start_us,
                            origin_centroid,
                            origin_radius,
                            origin_angle,
                            origin_contacts,
                            max_move_mm,
                            hold_fired,
                        }
                    }
                }
            }

            Phase::Swiping {
                fingers,
                start_us,
                origin_radius,
                origin_contacts,
                mut total_dx,
                mut total_dy,
                mut locked_dir,
                mut ema_vx,
                mut ema_vy,
            } => {
                if n > fingers
                    && t_us.saturating_sub(start_us) < 90_000
                    && total_dx.hypot(total_dy) < 7.0
                {
                    // Staggered 5th finger landed slightly late -> cancel early 4f swipe & promote!
                    out.push(OutputEvent::SwipeEnd {
                        fingers,
                        cancelled: true,
                        committed_direction: None,
                        velocity_mm_s: 0.0,
                    });
                    self.swipe_filter.reset();
                    enter_multi_pending(n, start_us, &valid)
                } else if n == fingers {
                    // Check if an early 4F/5F swipe is actually a strong radial pinch/spread
                    // (e.g. thumb stationary while 4 fingers curl inward).
                    let cur = centroid.unwrap_or((0.0, 0.0));
                    let cur_radius = mean_radius(&valid, cur);
                    let scale = if origin_radius > 4.0 {
                        cur_radius / origin_radius
                    } else {
                        1.0
                    };
                    let dr = (cur_radius - origin_radius).abs();
                    let mean_ind = mean_individual_travel(&origin_contacts, &valid);
                    if fingers >= 4
                        && total_dx.hypot(total_dy) < 12.0
                        && (scale - 1.0).abs() >= 0.11
                        && mean_ind > 1.0
                        && (dr / mean_ind) >= 0.36
                    {
                        out.push(OutputEvent::SwipeEnd {
                            fingers,
                            cancelled: true,
                            committed_direction: None,
                            velocity_mm_s: 0.0,
                        });
                        let cur_angle = mean_angle_deg(&valid, cur);
                        out.push(OutputEvent::PinchBegin { fingers });
                        out.push(OutputEvent::PinchUpdate {
                            fingers,
                            dx: 0.0,
                            dy: 0.0,
                            scale,
                            delta_scale: scale - 1.0,
                            rotation_deg: 0.0,
                        });
                        Phase::Pinching {
                            fingers,
                            start_us,
                            origin_radius,
                            last_scale: scale,
                            min_scale: scale.min(1.0),
                            max_scale: scale.max(1.0),
                            last_angle: cur_angle,
                            ema_dscale: (scale - 1.0) / dt_s,
                            fired: None,
                        }
                    } else {
                        let (fdx, fdy) = self.swipe_filter.filter(dx_mm, dy_mm, dt_s);
                        total_dx += fdx;
                        total_dy += fdy;
                        let alpha = 1.0 - (-dt_s / 0.035).exp();
                        ema_vx += alpha * ((fdx / dt_s) - ema_vx);
                        ema_vy += alpha * ((fdy / dt_s) - ema_vy);

                        // Lock axis cleanly once dominant axis is clear; allow updating sign along axis.
                        let axis_dir = if let Some(prev_dir) = locked_dir {
                            if prev_dir.is_horizontal() {
                                if total_dx < 0.0 {
                                    Some(SwipeDirection::Left)
                                } else if total_dx > 0.0 {
                                    Some(SwipeDirection::Right)
                                } else {
                                    Some(prev_dir)
                                }
                            } else if total_dy < 0.0 {
                                Some(SwipeDirection::Up)
                            } else if total_dy > 0.0 {
                                Some(SwipeDirection::Down)
                            } else {
                                Some(prev_dir)
                            }
                        } else {
                            classify_direction(
                                total_dx,
                                total_dy,
                                cfg.gestures.direction_lock_ratio,
                            )
                        };
                        locked_dir = axis_dir;

                        let progress = swipe_progress(total_dx, total_dy, locked_dir, cfg);
                        if fdx.abs() > 1e-6 || fdy.abs() > 1e-6 {
                            out.push(OutputEvent::SwipeUpdate {
                                fingers,
                                dx: fdx,
                                dy: fdy,
                                total_dx,
                                total_dy,
                                progress,
                                direction: locked_dir,
                            });

                            if let Some(dir) = locked_dir {
                                let axis_delta = if dir.is_horizontal() { fdx } else { -fdy };
                                out.push(OutputEvent::ContinuousGestureDelta {
                                    trigger: GestureTrigger::Swipe {
                                        fingers,
                                        direction: dir,
                                    },
                                    delta: axis_delta,
                                });
                            }
                        }

                        Phase::Swiping {
                            fingers,
                            start_us,
                            origin_radius,
                            origin_contacts,
                            total_dx,
                            total_dy,
                            locked_dir,
                            ema_vx,
                            ema_vy,
                        }
                    }
                } else {
                    // Fingers lifted (all or uneven lift): decide commit vs elastic cancel!
                    let final_dir =
                        locked_dir.or_else(|| classify_direction(total_dx, total_dy, 1.05));
                    let (axis_dist, axis_vel) = match final_dir {
                        Some(SwipeDirection::Left) => (-total_dx, -ema_vx),
                        Some(SwipeDirection::Right) => (total_dx, ema_vx),
                        Some(SwipeDirection::Up) => (-total_dy, -ema_vy),
                        Some(SwipeDirection::Down) => (total_dy, ema_vy),
                        _ => (0.0, 0.0),
                    };

                    // Commit if user dragged far enough OR performed a brisk flick!
                    // If user dragged back toward start (axis_vel strongly opposite & short dist), cancel!
                    let deliberate_commit =
                        axis_dist >= cfg.gestures.swipe_commit_mm && axis_vel > -80.0;
                    let flick_commit = axis_dist >= cfg.gestures.flick_min_distance_mm
                        && axis_vel >= cfg.gestures.flick_velocity_mm_s;
                    let committed = final_dir.is_some() && (deliberate_commit || flick_commit);

                    out.push(OutputEvent::SwipeEnd {
                        fingers,
                        cancelled: !committed,
                        committed_direction: if committed { final_dir } else { None },
                        velocity_mm_s: axis_vel.max(0.0),
                    });

                    if let (true, Some(dir)) = (committed, final_dir) {
                        out.push(OutputEvent::GestureTriggered {
                            trigger: GestureTrigger::Swipe {
                                fingers,
                                direction: dir,
                            },
                            velocity_mm_s: axis_vel.max(0.0),
                            scale: 1.0,
                        });
                    }

                    if n == 0 {
                        Phase::Idle
                    } else {
                        Phase::LiftGuard {
                            until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                            saw_zero: false,
                        }
                    }
                }
            }

            Phase::Pinching {
                mut fingers,
                start_us,
                origin_radius,
                mut last_scale,
                mut min_scale,
                mut max_scale,
                mut last_angle,
                mut ema_dscale,
                mut fired,
            } => {
                // Allow bunched 4-contact spread to cleanly promote to 5-finger Pinching
                // without resetting origin_radius!
                let promoted_to_5 =
                    n > fingers && fired.is_none() && t_us.saturating_sub(start_us) <= 180_000;
                if promoted_to_5 {
                    fingers = n;
                }
                if n == fingers {
                    let cur = centroid.unwrap_or((0.0, 0.0));
                    let cur_radius = mean_radius(&valid, cur);
                    let scale = (cur_radius / origin_radius.max(2.0)).clamp(0.15, 4.0);
                    let cur_angle = mean_angle_deg(&valid, cur);
                    let dscale = scale - last_scale;
                    let alpha = 1.0 - (-dt_s / 0.035).exp();
                    ema_dscale += alpha * ((dscale / dt_s) - ema_dscale);
                    let rot = angle_diff_deg(cur_angle, last_angle);
                    last_scale = scale;
                    min_scale = min_scale.min(scale);
                    max_scale = max_scale.max(scale);
                    last_angle = cur_angle;

                    out.push(OutputEvent::PinchUpdate {
                        fingers,
                        dx: dx_mm,
                        dy: dy_mm,
                        scale,
                        delta_scale: dscale,
                        rotation_deg: rot,
                    });

                    // Live mid-gesture commit & latch for 4F/5F pinch/spread:
                    // Fires immediately once the user clearly crosses threshold so it feels
                    // crisp like macOS Launchpad/Show Desktop, and latches so finger lift
                    // rebound can NEVER cancel or reverse-fire the opposite direction!
                    if fired.is_none() {
                        let base_thr = cfg.gestures.pinch_commit_delta;
                        let eff_thr = if fingers >= 5 {
                            (base_thr * 0.85).max(0.09)
                        } else {
                            base_thr
                        };
                        let live_dir = if scale <= 1.0 - eff_thr {
                            Some(PinchDirection::In)
                        } else if scale >= 1.0 + eff_thr {
                            Some(PinchDirection::Out)
                        } else {
                            None
                        };
                        if let Some(dir) = live_dir {
                            fired = Some(dir);
                            out.push(OutputEvent::GestureTriggered {
                                trigger: GestureTrigger::Pinch {
                                    fingers,
                                    direction: dir,
                                },
                                velocity_mm_s: ema_dscale.abs() * 100.0,
                                scale,
                            });
                        }
                    }

                    Phase::Pinching {
                        fingers,
                        start_us,
                        origin_radius,
                        last_scale,
                        min_scale,
                        max_scale,
                        last_angle,
                        ema_dscale,
                        fired,
                    }
                } else {
                    let committed_dir = if let Some(already) = fired {
                        Some(already)
                    } else {
                        let base_thr = cfg.gestures.pinch_commit_delta;
                        let eff_thr = if fingers >= 5 {
                            (base_thr * 0.85).max(0.09)
                        } else {
                            base_thr
                        };
                        let in_peak = 1.0 - min_scale;
                        let out_peak = max_scale - 1.0;
                        let dir = if in_peak >= out_peak
                            && (in_peak >= eff_thr
                                || (in_peak >= eff_thr * 0.55 && ema_dscale < -0.7))
                        {
                            Some(PinchDirection::In)
                        } else if out_peak > in_peak
                            && (out_peak >= eff_thr
                                || (out_peak >= eff_thr * 0.55 && ema_dscale > 0.7))
                        {
                            Some(PinchDirection::Out)
                        } else {
                            None
                        };
                        if let Some(d) = dir {
                            out.push(OutputEvent::GestureTriggered {
                                trigger: GestureTrigger::Pinch {
                                    fingers,
                                    direction: d,
                                },
                                velocity_mm_s: ema_dscale.abs() * 100.0,
                                scale: last_scale,
                            });
                        }
                        dir
                    };

                    out.push(OutputEvent::PinchEnd {
                        fingers,
                        cancelled: committed_dir.is_none(),
                        final_scale: last_scale,
                        direction: committed_dir,
                    });

                    if n == 0 {
                        Phase::Idle
                    } else {
                        Phase::LiftGuard {
                            until_us: t_us + cfg.palm.lift_guard_ms * 1000,
                            saw_zero: false,
                        }
                    }
                }
            }
        };

        self.prev_contacts.clear();
        for &c in &valid {
            self.prev_contacts.insert(c.id, c);
        }
        self.prev_t_us = Some(t_us);
        self.refresh_status(n);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_two_finger(
        &mut self,
        phase: &mut Phase,
        valid: &[Contact],
        dx_mm: f64,
        dy_mm: f64,
        dt_s: f64,
        t_us: u64,
        cfg: &Config,
        out: &mut Vec<OutputEvent>,
    ) {
        let Phase::TwoFinger {
            origin_centroid,
            origin_span,
            max_move_mm,
            scrolled,
            pinch_active,
            last_scale,
            last_angle,
            ..
        } = phase
        else {
            return;
        };

        let cur = mean_pos(valid).unwrap_or(*origin_centroid);
        let travel = (cur.0 - origin_centroid.0).hypot(cur.1 - origin_centroid.1);
        *max_move_mm = max_move_mm.max(travel);

        let cur_span = two_finger_span(valid);
        let cur_angle = two_finger_angle_deg(valid);
        let span_change = (cur_span - *origin_span).abs();

        // Check if fingers are moving oppositely (pinch) rather than parallel (scroll).
        let opposite_motion = if valid.len() == 2 {
            let d0 = self
                .prev_contacts
                .get(&valid[0].id)
                .map(|p| (valid[0].x - p.x, valid[0].y - p.y))
                .unwrap_or((0.0, 0.0));
            let d1 = self
                .prev_contacts
                .get(&valid[1].id)
                .map(|p| (valid[1].x - p.x, valid[1].y - p.y))
                .unwrap_or((0.0, 0.0));
            let dot = d0.0 * d1.0 + d0.1 * d1.1;
            let m0 = d0.0.hypot(d0.1);
            let m1 = d1.0.hypot(d1.1);
            m0 > 0.05 && m1 > 0.05 && dot < -0.15 * m0 * m1
        } else {
            false
        };

        if !*pinch_active
            && cfg.scroll.two_finger_pinch_zoom
            && *origin_span > 6.0
            && span_change >= 3.2
            && (span_change > travel * 1.25 || opposite_motion)
        {
            if *scrolled {
                self.inertia.cancel();
                out.push(OutputEvent::ScrollStop);
                *scrolled = false;
            }
            *pinch_active = true;
            *last_scale = (cur_span / *origin_span).clamp(0.2, 5.0);
            *last_angle = cur_angle;
            out.push(OutputEvent::PinchBegin { fingers: 2 });
        }

        if *pinch_active {
            let raw_scale = (cur_span / origin_span.max(3.0)).clamp(0.15, 5.0);
            let scale = 1.0 + (raw_scale - 1.0) * cfg.scroll.pinch_sensitivity;
            let dscale = scale - *last_scale;
            let rot = angle_diff_deg(cur_angle, *last_angle);
            *last_scale = scale;
            *last_angle = cur_angle;
            out.push(OutputEvent::PinchUpdate {
                fingers: 2,
                dx: dx_mm,
                dy: dy_mm,
                scale,
                delta_scale: dscale,
                rotation_deg: rot,
            });
            return;
        }

        // Zero-deadzone scroll with peel-off consensus + One-Euro + slew-rate limiter:
        // 1) Rejects single-finger capacitive peel-off jumps (shrinking contact ellipse or
        //    one finger twitching wildly at the end of a scroll while the other stays calm).
        // 2) Eliminates stationary jitter & breakout jumps while starting smoothly at ~0.30 mm.
        let likely_pinching =
            cfg.scroll.two_finger_pinch_zoom && opposite_motion && dx_mm.hypot(dy_mm) < 0.25;
        if !likely_pinching {
            let (cdx, cdy) =
                two_finger_scroll_consensus(&self.prev_contacts, valid, *scrolled, dx_mm, dy_mm);
            let (fdx, fdy) = self.scroll_filter.filter(cdx, cdy, dt_s);
            if fdx.abs() > 1e-6 || fdy.abs() > 1e-6 {
                let (sx, sy) = scroll_delta_px(fdx, fdy, &cfg.scroll);
                if sx.abs() > 1e-6 || sy.abs() > 1e-6 {
                    *scrolled = true;
                    self.inertia.push_scroll(sx, sy, t_us);
                    out.push(OutputEvent::Scroll {
                        dx: sx,
                        dy: sy,
                        source: ScrollSource::Finger,
                    });
                }
            }
        }
    }

    fn emit_tap(
        &mut self,
        fingers: u8,
        t_us: u64,
        start_us: u64,
        max_move_mm: f64,
        cfg: &Config,
        out: &mut Vec<OutputEvent>,
    ) {
        let dur_ms = t_us.saturating_sub(start_us) / 1000;
        let max_dur = cfg.pointer.tap_timeout_ms + if fingers >= 4 { 70 } else { 0 };
        let max_move = cfg.pointer.tap_max_move_mm * if fingers >= 4 { 1.8 } else { 1.0 };
        if dur_ms > max_dur || max_move_mm > max_move {
            return;
        }
        match fingers {
            1 if cfg.pointer.tap_to_click => {
                out.push(OutputEvent::PointerButton {
                    button: MouseButton::Left,
                    pressed: true,
                });
                out.push(OutputEvent::PointerButton {
                    button: MouseButton::Left,
                    pressed: false,
                });
            }
            2 => {
                // Check for 2-finger double-tap Smart Zoom.
                if cfg.scroll.smart_zoom_double_tap {
                    if let Some(prev) = self.last_two_finger_tap_us {
                        if t_us.saturating_sub(prev) <= 340_000 {
                            self.last_two_finger_tap_us = None;
                            out.push(OutputEvent::GestureTriggered {
                                trigger: GestureTrigger::DoubleTap { fingers: 2 },
                                velocity_mm_s: 0.0,
                                scale: 1.0,
                            });
                            return;
                        }
                    }
                    self.last_two_finger_tap_us = Some(t_us);
                }
                if cfg.pointer.tap_to_click && cfg.pointer.two_finger_tap_right_click {
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Right,
                        pressed: true,
                    });
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Right,
                        pressed: false,
                    });
                }
                out.push(OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Tap { fingers: 2 },
                    velocity_mm_s: 0.0,
                    scale: 1.0,
                });
            }
            3 => {
                if cfg.pointer.tap_to_click && cfg.pointer.three_finger_tap_middle_click {
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Middle,
                        pressed: true,
                    });
                    out.push(OutputEvent::PointerButton {
                        button: MouseButton::Middle,
                        pressed: false,
                    });
                }
                out.push(OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Tap { fingers: 3 },
                    velocity_mm_s: 0.0,
                    scale: 1.0,
                });
            }
            f if f >= 4 => {
                out.push(OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Tap { fingers: f },
                    velocity_mm_s: 0.0,
                    scale: 1.0,
                });
            }
            _ => {}
        }
    }

    fn refresh_status(&mut self, fingers: u8) {
        let (state, progress, direction, pinch_scale, velocity_mm_s, drag_active) =
            match &self.phase {
                Phase::Idle => (
                    if self.inertia.is_coasting() {
                        "inertia"
                    } else {
                        "idle"
                    },
                    0.0,
                    None,
                    1.0,
                    self.inertia.speed_px_s() / 16.0,
                    false,
                ),
                Phase::Landing { .. } => ("landing", 0.0, None, 1.0, 0.0, false),
                Phase::Pointing { .. } => ("pointing", 0.0, None, 1.0, 0.0, false),
                Phase::TwoFinger {
                    pinch_active,
                    last_scale,
                    scrolled,
                    ..
                } => (
                    if *pinch_active {
                        "pinch"
                    } else if *scrolled {
                        "scrolling"
                    } else {
                        "two_finger"
                    },
                    0.0,
                    None,
                    *last_scale,
                    self.inertia.speed_px_s() / 16.0,
                    false,
                ),
                Phase::ThreeFingerPending { .. } => ("three_finger", 0.0, None, 1.0, 0.0, false),
                Phase::ThreeFingerDragging => ("three_finger_drag", 1.0, None, 1.0, 0.0, true),
                Phase::DragLock { .. } => ("drag_lock", 1.0, None, 1.0, 0.0, true),
                Phase::MultiPending { .. } => ("multi_pending", 0.0, None, 1.0, 0.0, false),
                Phase::Swiping {
                    total_dx,
                    total_dy,
                    locked_dir,
                    ema_vx,
                    ema_vy,
                    ..
                } => (
                    "swiping",
                    (total_dx.hypot(*total_dy) / 16.0).clamp(0.0, 1.0),
                    *locked_dir,
                    1.0,
                    ema_vx.hypot(*ema_vy),
                    false,
                ),
                Phase::Pinching { last_scale, .. } => (
                    "pinching",
                    ((last_scale - 1.0).abs() / 0.25).clamp(0.0, 1.0),
                    None,
                    *last_scale,
                    0.0,
                    false,
                ),
                Phase::LiftGuard { .. } => ("lift_guard", 0.0, None, 1.0, 0.0, false),
            };

        self.last_status = GestureStatus {
            state: state.into(),
            fingers,
            progress,
            direction,
            pinch_scale,
            velocity_mm_s,
            inertia_active: self.inertia.is_coasting(),
            drag_active,
            button_down: self.prev_button || drag_active,
        };
    }
}

fn enter_two_finger(start_us: u64, valid: &[Contact]) -> Phase {
    Phase::TwoFinger {
        start_us,
        origin_centroid: mean_pos(valid).unwrap_or((0.0, 0.0)),
        origin_span: two_finger_span(valid),
        max_move_mm: 0.0,
        scrolled: false,
        pinch_active: false,
        last_scale: 1.0,
        last_angle: two_finger_angle_deg(valid),
    }
}

fn contacts_map(valid: &[Contact]) -> HashMap<i32, (f64, f64)> {
    valid.iter().map(|c| (c.id, (c.x, c.y))).collect()
}

fn max_individual_travel(origins: &HashMap<i32, (f64, f64)>, cur: &[Contact]) -> f64 {
    cur.iter()
        .filter_map(|c| {
            origins
                .get(&c.id)
                .map(|&(ox, oy)| (c.x - ox).hypot(c.y - oy))
        })
        .fold(0.0_f64, f64::max)
}

fn enter_multi_pending(fingers: u8, start_us: u64, valid: &[Contact]) -> Phase {
    let center = mean_pos(valid).unwrap_or((0.0, 0.0));
    let origin_contacts: HashMap<i32, (f64, f64)> =
        valid.iter().map(|c| (c.id, (c.x, c.y))).collect();
    Phase::MultiPending {
        fingers,
        start_us,
        origin_centroid: center,
        origin_radius: mean_radius(valid, center),
        origin_angle: mean_angle_deg(valid, center),
        origin_contacts,
        max_move_mm: 0.0,
        hold_fired: false,
    }
}

fn mean_individual_travel(origins: &HashMap<i32, (f64, f64)>, cur: &[Contact]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0u32;
    for c in cur {
        if let Some(&(ox, oy)) = origins.get(&c.id) {
            sum += (c.x - ox).hypot(c.y - oy);
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / f64::from(count)
    }
}

fn mean_pos(contacts: &[Contact]) -> Option<(f64, f64)> {
    if contacts.is_empty() {
        return None;
    }
    let n = contacts.len() as f64;
    let (sx, sy) = contacts
        .iter()
        .fold((0.0, 0.0), |(x, y), c| (x + c.x, y + c.y));
    Some((sx / n, sy / n))
}

fn early_pointer_ramp(travel_mm: f64) -> f64 {
    let t = (travel_mm / 3.0).clamp(0.0, 1.0);
    0.30 + 0.70 * (t * t * (3.0 - 2.0 * t))
}

fn is_peeling_off(prev: &Contact, cur: &Contact) -> bool {
    // Magic Trackpad fingertips shrink rapidly in major/minor on the last 1-2 frames
    // before losing capacitive contact, causing bogus centroid snaps.
    let major_drop = prev.major > 120 && cur.major < (prev.major * 68) / 100;
    let minor_drop = prev.minor > 90 && cur.minor < (prev.minor * 65) / 100;
    let tiny_shrinking = (cur.major > 0 && cur.major < 95 && cur.major < prev.major)
        || (cur.minor > 0 && cur.minor < 75 && cur.minor < prev.minor);
    major_drop || minor_drop || tiny_shrinking
}

/// Peel-off-resistant 2-finger scroll delta:
/// - Ignores contacts actively peeling off the glass (shrinking ellipse right before lift)
/// - When one finger twitches/snaps >2.4x farther than the other finger (or reverses),
///   uses the calmer finger's consensus instead of letting a single-finger glitch jump the page!
fn two_finger_scroll_consensus(
    prev: &HashMap<i32, Contact>,
    valid: &[Contact],
    already_scrolling: bool,
    fallback_dx: f64,
    fallback_dy: f64,
) -> (f64, f64) {
    if valid.len() != 2 {
        return (fallback_dx, fallback_dy);
    }
    let (Some(p0), Some(p1)) = (prev.get(&valid[0].id), prev.get(&valid[1].id)) else {
        return (fallback_dx, fallback_dy);
    };

    let peel0 = is_peeling_off(p0, &valid[0]);
    let peel1 = is_peeling_off(p1, &valid[1]);
    let d0 = (valid[0].x - p0.x, valid[0].y - p0.y);
    let d1 = (valid[1].x - p1.x, valid[1].y - p1.y);

    if peel0 && peel1 {
        // Both fingers are lifting off the glass: suppress tail snap completely.
        return (0.0, 0.0);
    }
    if peel0 {
        return d1;
    }
    if peel1 {
        return d0;
    }

    let m0 = d0.0.hypot(d0.1);
    let m1 = d1.0.hypot(d1.1);
    let big = m0.max(m1);
    let small = m0.min(m1);

    // If one finger suddenly glitches/snaps much farther than the other during scroll
    // (classic end-of-scroll lift jitter), bias strongly toward the calmer finger!
    if big > 0.75 && (small < 0.05 || big > small * 2.4) {
        let calm = if m0 <= m1 { d0 } else { d1 };
        if already_scrolling {
            return (calm.0 * 0.85, calm.1 * 0.85);
        }
        return calm;
    }

    // Component-wise consensus: if the two fingers disagree in sign along an axis while
    // scrolling (micro-rotation / lift wobble), dampen that axis instead of jumping.
    let cx = if d0.0 * d1.0 < 0.0 {
        0.0
    } else {
        0.5 * (d0.0 + d1.0)
    };
    let cy = if d0.1 * d1.1 < 0.0 {
        0.0
    } else {
        0.5 * (d0.1 + d1.1)
    };
    (cx, cy)
}

fn matched_centroid_delta(prev: &HashMap<i32, Contact>, cur: &[Contact]) -> (f64, f64) {
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut count = 0u32;
    for c in cur {
        if let Some(p) = prev.get(&c.id) {
            sx += c.x - p.x;
            sy += c.y - p.y;
            count += 1;
        }
    }
    if count == 0 {
        (0.0, 0.0)
    } else {
        let n = f64::from(count);
        (sx / n, sy / n)
    }
}

fn two_finger_span(contacts: &[Contact]) -> f64 {
    if contacts.len() < 2 {
        return 0.0;
    }
    (contacts[0].x - contacts[1].x).hypot(contacts[0].y - contacts[1].y)
}

fn two_finger_angle_deg(contacts: &[Contact]) -> f64 {
    if contacts.len() < 2 {
        return 0.0;
    }
    (contacts[1].y - contacts[0].y)
        .atan2(contacts[1].x - contacts[0].x)
        .to_degrees()
}

fn mean_radius(contacts: &[Contact], center: (f64, f64)) -> f64 {
    if contacts.is_empty() {
        return 0.0;
    }
    let sum: f64 = contacts
        .iter()
        .map(|c| (c.x - center.0).hypot(c.y - center.1))
        .sum();
    sum / contacts.len() as f64
}

fn mean_angle_deg(contacts: &[Contact], center: (f64, f64)) -> f64 {
    if contacts.is_empty() {
        return 0.0;
    }
    let (mut cs, mut sn) = (0.0, 0.0);
    for c in contacts {
        let a = (c.y - center.1).atan2(c.x - center.0);
        cs += a.cos();
        sn += a.sin();
    }
    sn.atan2(cs).to_degrees()
}

fn angle_diff_deg(cur: f64, prev: f64) -> f64 {
    let mut d = cur - prev;
    while d > 180.0 {
        d -= 360.0;
    }
    while d < -180.0 {
        d += 360.0;
    }
    d
}

fn classify_direction(dx: f64, dy: f64, lock_ratio: f64) -> Option<SwipeDirection> {
    let ax = dx.abs();
    let ay = dy.abs();
    if ax >= ay * lock_ratio && ax > 0.5 {
        Some(if dx < 0.0 {
            SwipeDirection::Left
        } else {
            SwipeDirection::Right
        })
    } else if ay >= ax * lock_ratio && ay > 0.5 {
        Some(if dy < 0.0 {
            SwipeDirection::Up
        } else {
            SwipeDirection::Down
        })
    } else {
        None
    }
}

fn swipe_progress(dx: f64, dy: f64, dir: Option<SwipeDirection>, cfg: &Config) -> f64 {
    let along = match dir {
        Some(SwipeDirection::Left) => (-dx).max(0.0),
        Some(SwipeDirection::Right) => dx.max(0.0),
        Some(SwipeDirection::Up) => (-dy).max(0.0),
        Some(SwipeDirection::Down) => dy.max(0.0),
        _ => dx.hypot(dy),
    };
    (along / cfg.gestures.swipe_commit_mm.max(1.0)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxisRange;

    fn mt1_geo() -> Geometry {
        Geometry {
            x: AxisRange {
                min: -2909,
                max: 3167,
                resolution: 46,
            },
            y: AxisRange {
                min: -2456,
                max: 2565,
                resolution: 45,
            },
            flip_y: false,
            size_hint_mm: (130.0, 110.0),
        }
    }

    fn mk_frame(t_ms: u64, pts: &[(i32, f64, f64)]) -> Frame {
        Frame {
            t_us: t_ms * 1000,
            contacts: pts
                .iter()
                .enumerate()
                .map(|(i, &(id, x, y))| Contact {
                    id,
                    slot: i as u8,
                    x,
                    y,
                    major: 300,
                    minor: 240,
                    orientation: 0,
                })
                .collect(),
            button: false,
            resync: false,
        }
    }

    #[test]
    fn two_finger_zero_deadzone_scroll_and_touch_stop() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        // Land 2 fingers and move only 0.4mm within 12ms.
        p.process(&mk_frame(0, &[(1, 40.0, 50.0), (2, 60.0, 50.0)]), &cfg);
        let evs = p.process(&mk_frame(12, &[(1, 40.0, 49.6), (2, 60.0, 49.6)]), &cfg);
        assert!(
            evs.iter()
                .any(|e| matches!(e, OutputEvent::Scroll { dy, .. } if *dy > 0.0)),
            "expected immediate zero-deadzone scroll, got {evs:?}"
        );

        // Flick upwards and lift -> inertia should start.
        for i in 2..=8 {
            let y = 50.0 - f64::from(i) * 1.4;
            p.process(
                &mk_frame(i as u64 * 10, &[(1, 40.0, y), (2, 60.0, y)]),
                &cfg,
            );
        }
        p.process(&mk_frame(90, &[]), &cfg);
        let tick_evs = p.tick(100_000, &cfg);
        assert!(
            tick_evs.iter().any(|e| matches!(
                e,
                OutputEvent::Scroll {
                    source: ScrollSource::Inertia,
                    ..
                }
            )),
            "expected inertia coasting tick, got {tick_evs:?}"
        );

        // Touching down stops inertia immediately.
        let stop_evs = p.process(&mk_frame(110, &[(3, 50.0, 50.0)]), &cfg);
        assert!(stop_evs
            .iter()
            .any(|e| matches!(e, OutputEvent::ScrollStop)));
    }

    #[test]
    fn three_finger_drag_engages_quickly_and_supports_reposition_grace() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        p.process(
            &mk_frame(0, &[(1, 30.0, 50.0), (2, 50.0, 50.0), (3, 70.0, 50.0)]),
            &cfg,
        );
        p.process(
            &mk_frame(30, &[(1, 30.2, 50.0), (2, 50.2, 50.0), (3, 70.2, 50.0)]),
            &cfg,
        );
        let evs = p.process(
            &mk_frame(42, &[(1, 31.8, 50.0), (2, 51.8, 50.0), (3, 71.8, 50.0)]),
            &cfg,
        );
        assert!(
            evs.iter().any(|e| matches!(
                e,
                OutputEvent::PointerButton {
                    button: MouseButton::Left,
                    pressed: true
                }
            )),
            "expected 3-finger drag button press, got {evs:?}"
        );

        // Lift fingers -> enters DragLock, button stays held during grace period.
        let lift_evs = p.process(&mk_frame(60, &[]), &cfg);
        assert!(!lift_evs
            .iter()
            .any(|e| matches!(e, OutputEvent::PointerButton { pressed: false, .. })));

        // After drag_lock_ms passes, tick releases BTN_LEFT.
        let rel_evs = p.tick(
            60_000 + cfg.three_finger_drag.drag_lock_ms * 1000 + 5_000,
            &cfg,
        );
        assert!(rel_evs.iter().any(|e| matches!(
            e,
            OutputEvent::PointerButton {
                button: MouseButton::Left,
                pressed: false
            }
        )));
    }

    #[test]
    fn four_finger_quick_flick_commits_and_lift_guard_blocks_bounce() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mk4 = |t_ms: u64, dx: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 25.0 + dx, 50.0),
                    (2, 45.0 + dx, 45.0),
                    (3, 65.0 + dx, 45.0),
                    (4, 85.0 + dx, 50.0),
                ],
            )
        };

        // Land 4 fingers, settle, then quick 9mm right flick in 30ms (~300 mm/s!).
        p.process(&mk4(0, 0.0), &cfg);
        p.process(&mk4(30, 0.2), &cfg);
        p.process(&mk4(40, 3.5), &cfg);
        p.process(&mk4(50, 7.0), &cfg);
        p.process(&mk4(60, 10.5), &cfg);

        // Uneven lift: 1 finger stays down for 1 frame!
        let end_evs = p.process(&mk_frame(70, &[(1, 36.0, 50.0)]), &cfg);
        assert!(
            end_evs.iter().any(|e| matches!(
                e,
                OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Swipe {
                        fingers: 4,
                        direction: SwipeDirection::Right
                    },
                    ..
                }
            )),
            "expected 4-finger right flick trigger, got {end_evs:?}"
        );

        // Remaining finger moving during lift-off MUST NOT move the pointer!
        let bounce_evs = p.process(&mk_frame(80, &[(1, 39.0, 52.0)]), &cfg);
        assert!(
            !bounce_evs
                .iter()
                .any(|e| matches!(e, OutputEvent::PointerMove { .. })),
            "lift guard failed to suppress bounce: {bounce_evs:?}"
        );
    }

    #[test]
    fn two_finger_pinch_separates_from_scroll() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        p.process(&mk_frame(0, &[(1, 50.0, 50.0), (2, 70.0, 50.0)]), &cfg);
        p.process(&mk_frame(30, &[(1, 50.0, 50.0), (2, 70.0, 50.0)]), &cfg);
        // Move fingers apart symmetrically (centroid stationary!).
        let mut saw_pinch = false;
        for i in 1..=6 {
            let d = f64::from(i) * 1.5;
            let evs = p.process(
                &mk_frame(
                    30 + i as u64 * 10,
                    &[(1, 50.0 - d, 50.0), (2, 70.0 + d, 50.0)],
                ),
                &cfg,
            );
            if evs.iter().any(
                |e| matches!(e, OutputEvent::PinchUpdate { fingers: 2, scale, .. } if *scale > 1.1),
            ) {
                saw_pinch = true;
            }
        }
        assert!(saw_pinch, "expected 2-finger pinch update");
    }

    #[test]
    fn four_finger_pinch_in_triggers_launcher() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mk4_r = |t_ms: u64, r: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 60.0 - r, 50.0),
                    (2, 60.0 + r, 50.0),
                    (3, 60.0, 50.0 - r),
                    (4, 60.0, 50.0 + r),
                ],
            )
        };
        let mut all_evs = Vec::new();
        all_evs.extend(p.process(&mk4_r(0, 30.0), &cfg));
        all_evs.extend(p.process(&mk4_r(30, 30.0), &cfg));
        all_evs.extend(p.process(&mk4_r(45, 25.0), &cfg));
        all_evs.extend(p.process(&mk4_r(60, 20.0), &cfg));
        // Slight rebound before lifting must NOT cancel or fire Pinch Out!
        all_evs.extend(p.process(&mk4_r(68, 26.0), &cfg));
        all_evs.extend(p.process(&mk_frame(75, &[]), &cfg));
        let pinch_in_count = all_evs
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    OutputEvent::GestureTriggered {
                        trigger: GestureTrigger::Pinch {
                            fingers: 4,
                            direction: PinchDirection::In
                        },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            pinch_in_count, 1,
            "expected exactly 1 live 4F pinch-in trigger, got {all_evs:?}"
        );
    }

    #[test]
    fn tap_and_clickfinger_work() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        // 1-finger tap -> Left click.
        p.process(&mk_frame(0, &[(1, 50.0, 50.0)]), &cfg);
        let tap1 = p.process(&mk_frame(60, &[]), &cfg);
        assert!(tap1.iter().any(|e| matches!(
            e,
            OutputEvent::PointerButton {
                button: MouseButton::Left,
                pressed: true
            }
        )));

        // Physical 2-finger click -> Right click.
        let mut f = mk_frame(200, &[(2, 40.0, 50.0), (3, 60.0, 50.0)]);
        f.button = true;
        let click2 = p.process(&f, &cfg);
        assert!(click2.iter().any(|e| matches!(
            e,
            OutputEvent::PointerButton {
                button: MouseButton::Right,
                pressed: true
            }
        )));
    }

    #[test]
    fn stationary_two_finger_capacitive_jitter_emits_zero_scroll() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        // Land 2 fingers and oscillate ±0.06 mm (realistic Magic Trackpad 1 resting noise).
        p.process(&mk_frame(0, &[(1, 40.0, 50.0), (2, 60.0, 50.0)]), &cfg);
        for i in 1..=25u64 {
            let jitter = if i % 2 == 0 { 0.06 } else { -0.06 };
            let evs = p.process(
                &mk_frame(
                    i * 11,
                    &[
                        (1, 40.0 + jitter, 50.0 - jitter),
                        (2, 60.0 + jitter, 50.0 - jitter),
                    ],
                ),
                &cfg,
            );
            assert!(
                !evs.iter().any(|e| matches!(e, OutputEvent::Scroll { .. })),
                "stationary jitter emitted spurious scroll on frame {i}: {evs:?}"
            );
        }

        // Now deliberately creep 0.5mm upward across 5 frames -> must scroll smoothly!
        let mut scrolled = false;
        for i in 1..=5u64 {
            let y = 50.0 - (i as f64) * 0.12;
            let evs = p.process(&mk_frame(300 + i * 11, &[(1, 40.0, y), (2, 60.0, y)]), &cfg);
            if evs
                .iter()
                .any(|e| matches!(e, OutputEvent::Scroll { dy, .. } if *dy > 0.0))
            {
                scrolled = true;
            }
        }
        assert!(
            scrolled,
            "intentional slow 2-finger creep should scroll smoothly"
        );
    }

    #[test]
    fn five_finger_thumb_fixed_pinch_at_edge_triggers_cleanly() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        // Thumb stays near left edge (x=4.5mm, inside 7mm edge margin!) while 4 fingers curl toward it.
        let mk5 = |t_ms: u64, frac: f64| {
            let lerp = |a: f64, b: f64| a + (b - a) * frac;
            mk_frame(
                t_ms,
                &[
                    (1, 4.5, 78.0), // stationary thumb near edge
                    (2, lerp(30.0, 18.0), lerp(25.0, 58.0)),
                    (3, lerp(55.0, 26.0), lerp(18.0, 55.0)),
                    (4, lerp(80.0, 34.0), lerp(22.0, 58.0)),
                    (5, lerp(105.0, 42.0), lerp(35.0, 64.0)),
                ],
            )
        };

        let mut all_evs = Vec::new();
        all_evs.extend(p.process(&mk5(0, 0.0), &cfg));
        all_evs.extend(p.process(&mk5(32, 0.02), &cfg));
        for i in 1..=8u64 {
            all_evs.extend(p.process(&mk5(32 + i * 12, (i as f64) * 0.09), &cfg));
        }
        // Slight hand relaxation right before lift must NOT cancel or reverse-fire!
        all_evs.extend(p.process(&mk5(140, 0.45), &cfg));
        all_evs.extend(p.process(&mk_frame(150, &[]), &cfg));
        let triggers: Vec<_> = all_evs
            .iter()
            .filter(|e| matches!(e, OutputEvent::GestureTriggered { .. }))
            .collect();
        assert_eq!(
            triggers.len(),
            1,
            "expected single latched 5F pinch-in, got {triggers:?}"
        );
        assert!(matches!(
            triggers[0],
            OutputEvent::GestureTriggered {
                trigger: GestureTrigger::Pinch {
                    fingers: 5,
                    direction: PinchDirection::In
                },
                ..
            }
        ));
    }

    #[test]
    fn slow_four_finger_swipe_accumulates_smoothly_and_commits() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mk4 = |t_ms: u64, x_off: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 20.0 + x_off, 50.0),
                    (2, 40.0 + x_off, 44.0),
                    (3, 60.0 + x_off, 44.0),
                    (4, 80.0 + x_off, 50.0),
                ],
            )
        };

        p.process(&mk4(0, 0.0), &cfg);
        p.process(&mk4(32, 0.1), &cfg);
        let mut last_total_dx = 0.0;
        let mut update_count = 0;
        // Slow deliberate drag: 0.45mm per 11ms frame (~40 mm/s) for 45 frames (~20mm total).
        for i in 1..=45u64 {
            let evs = p.process(&mk4(32 + i * 11, (i as f64) * 0.45), &cfg);
            for e in evs {
                if let OutputEvent::SwipeUpdate { total_dx, .. } = e {
                    assert!(
                        total_dx + 0.05 >= last_total_dx,
                        "slow swipe total_dx regressed: {total_dx} < {last_total_dx}"
                    );
                    last_total_dx = total_dx;
                    update_count += 1;
                }
            }
        }
        assert!(
            update_count > 10 && last_total_dx > 16.0,
            "updates={update_count}, total_dx={last_total_dx}"
        );

        let end = p.process(&mk_frame(600, &[]), &cfg);
        assert!(
            end.iter().any(|e| matches!(
                e,
                OutputEvent::SwipeEnd {
                    fingers: 4,
                    cancelled: false,
                    committed_direction: Some(SwipeDirection::Right),
                    ..
                }
            )),
            "slow 4-finger swipe should commit cleanly, got {end:?}"
        );
    }

    #[test]
    fn staggered_two_finger_landing_rolls_back_stray_cursor_move() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mut net_px = (0.0, 0.0);
        let track = |evs: &[OutputEvent], acc: &mut (f64, f64)| {
            for e in evs {
                if let OutputEvent::PointerMove { dx, dy } = e {
                    acc.0 += dx;
                    acc.1 += dy;
                }
            }
        };

        // Finger 1 lands at t=0 and drifts slightly over 65ms before Finger 2 arrives!
        track(
            &p.process(&mk_frame(0, &[(1, 40.0, 50.0)]), &cfg),
            &mut net_px,
        );
        track(
            &p.process(&mk_frame(40, &[(1, 40.6, 49.4)]), &cfg),
            &mut net_px,
        );
        track(
            &p.process(&mk_frame(55, &[(1, 41.3, 48.8)]), &cfg),
            &mut net_px,
        );
        // Finger 2 lands staggered at t=70ms -> stray cursor movement must roll back to ~0!
        track(
            &p.process(&mk_frame(70, &[(1, 41.3, 48.8), (2, 62.0, 49.0)]), &cfg),
            &mut net_px,
        );
        assert!(
            net_px.0.abs() < 1e-6 && net_px.1.abs() < 1e-6,
            "staggered 2F landing left stray cursor offset: {net_px:?}"
        );
    }

    #[test]
    fn two_finger_peel_off_spike_at_end_of_scroll_is_suppressed() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mk2_sized = |t_ms: u64, y0: f64, maj0: i32, y1: f64, maj1: i32| Frame {
            t_us: t_ms * 1000,
            contacts: vec![
                Contact {
                    id: 1,
                    slot: 0,
                    x: 40.0,
                    y: y0,
                    major: maj0,
                    minor: maj0 * 3 / 4,
                    orientation: 0,
                },
                Contact {
                    id: 2,
                    slot: 1,
                    x: 62.0,
                    y: y1,
                    major: maj1,
                    minor: maj1 * 3 / 4,
                    orientation: 0,
                },
            ],
            button: false,
            resync: false,
        };

        // Smooth steady scroll upward (~0.4mm/frame)
        p.process(&mk2_sized(0, 50.0, 320, 50.0, 320), &cfg);
        let mut last_y = 50.0;
        for i in 1..=8u64 {
            last_y -= 0.4;
            p.process(&mk2_sized(i * 11, last_y, 320, last_y, 320), &cfg);
        }

        // Peel-off frame: finger 1 shrinks (320 -> 140) and snaps +5.0mm wildly,
        // while finger 2 stays calm (moves -0.1mm).
        let evs = p.process(&mk2_sized(99, last_y + 5.0, 140, last_y - 0.1, 315), &cfg);
        let max_jump = evs
            .iter()
            .filter_map(|e| match e {
                OutputEvent::Scroll { dy, .. } => Some(dy.abs()),
                _ => None,
            })
            .fold(0.0_f64, f64::max);
        assert!(
            max_jump < 6.0,
            "peel-off frame emitted huge scroll jump: {max_jump} px ({evs:?})"
        );
    }

    #[test]
    fn five_finger_spread_out_from_merged_four_fingers_triggers_cleanly() {
        let mut p = Pipeline::new(mt1_geo());
        let cfg = Config::macos_defaults();

        let mut all_evs = Vec::new();
        // Bunched hand starts with 4 distinct contacts (2 fingertips merged initially, r=14mm)
        let mk4_r = |t_ms: u64, r: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 60.0 - r, 55.0),
                    (2, 60.0 + r, 55.0),
                    (3, 60.0, 55.0 - r),
                    (4, 60.0, 55.0 + r),
                ],
            )
        };
        let mk5_r = |t_ms: u64, r: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 60.0 - r, 55.0),
                    (2, 60.0 + r, 55.0),
                    (3, 60.0, 55.0 - r),
                    (4, 60.0, 55.0 + r),
                    (5, 60.0 + r * 0.7, 55.0 - r * 0.7),
                ],
            )
        };
        all_evs.extend(p.process(&mk4_r(0, 14.0), &cfg));
        all_evs.extend(p.process(&mk4_r(32, 14.5), &cfg));
        // Fingers spread and split into 5 distinct contacts
        all_evs.extend(p.process(&mk5_r(50, 16.5), &cfg));
        all_evs.extend(p.process(&mk5_r(70, 20.0), &cfg));
        all_evs.extend(p.process(&mk_frame(90, &[]), &cfg));

        assert!(
            all_evs.iter().any(|e| matches!(
                e,
                OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Pinch {
                        fingers: 5,
                        direction: PinchDirection::Out
                    },
                    ..
                }
            )),
            "expected 5F spread-out from merged 4F start, got {all_evs:?}"
        );
    }

    #[test]
    fn five_finger_swipes_and_four_five_finger_taps_and_clicks_work() {
        let cfg = Config::macos_defaults();

        // 5-finger swipe UP
        let mut p = Pipeline::new(mt1_geo());
        let mk5_y = |t_ms: u64, dy: f64| {
            mk_frame(
                t_ms,
                &[
                    (1, 20.0, 75.0 + dy),
                    (2, 40.0, 55.0 + dy),
                    (3, 60.0, 50.0 + dy),
                    (4, 80.0, 55.0 + dy),
                    (5, 100.0, 65.0 + dy),
                ],
            )
        };
        p.process(&mk5_y(0, 0.0), &cfg);
        p.process(&mk5_y(32, -0.2), &cfg);
        for i in 1..=10u64 {
            p.process(&mk5_y(32 + i * 11, -(i as f64) * 2.2), &cfg);
        }
        let swipe_end = p.process(&mk_frame(160, &[]), &cfg);
        assert!(
            swipe_end.iter().any(|e| matches!(
                e,
                OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Swipe {
                        fingers: 5,
                        direction: SwipeDirection::Up
                    },
                    ..
                }
            )),
            "expected 5F swipe up, got {swipe_end:?}"
        );

        // Staggered 4-finger light tap (lands 1 -> 2 -> 4 over 25ms, lifts unevenly)
        let mut p2 = Pipeline::new(mt1_geo());
        p2.process(&mk_frame(0, &[(1, 30.0, 50.0)]), &cfg);
        p2.process(&mk_frame(12, &[(1, 30.1, 50.0), (2, 50.0, 48.0)]), &cfg);
        p2.process(
            &mk_frame(
                24,
                &[
                    (1, 30.2, 50.1),
                    (2, 50.1, 48.0),
                    (3, 70.0, 48.0),
                    (4, 90.0, 52.0),
                ],
            ),
            &cfg,
        );
        p2.process(&mk_frame(70, &[(1, 30.2, 50.1), (4, 90.0, 52.0)]), &cfg);
        let tap4 = p2.process(&mk_frame(85, &[]), &cfg);
        assert!(
            tap4.iter().any(|e| matches!(
                e,
                OutputEvent::GestureTriggered {
                    trigger: GestureTrigger::Tap { fingers: 4 },
                    ..
                }
            )),
            "expected staggered 4F tap, got {tap4:?}"
        );

        // 5-finger physical click triggers Click { fingers: 5 } without leaking BTN_LEFT!
        let mut p3 = Pipeline::new(mt1_geo());
        let mut f = mk5_y(0, 0.0);
        f.button = true;
        let click5 = p3.process(&f, &cfg);
        assert!(click5.iter().any(|e| matches!(
            e,
            OutputEvent::GestureTriggered {
                trigger: GestureTrigger::Click { fingers: 5 },
                ..
            }
        )));
        assert!(
            !click5
                .iter()
                .any(|e| matches!(e, OutputEvent::PointerButton { .. })),
            "5F physical click should not leak mouse button press: {click5:?}"
        );
    }
}
