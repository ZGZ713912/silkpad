//! Zero-deadzone two-finger scrolling and exponential momentum inertia.
//!
//! Unlike libinput (which drops the first 1.5 mm of motion and hard-locks axes
//! for 100 ms), silkpad emits smooth high-resolution scroll from the very first
//! frame and uses a soft angular assist that never feels stuck.

use crate::config::ScrollConfig;

/// Base logical scroll pixels per mm of physical finger travel.
/// Calibrated to feel like macOS / libinput scroll_factor ~0.7 at speed = 0.70 (~6.5 px/mm).
const SCROLL_PX_PER_MM: f64 = 9.2;

/// Minimum coasting velocity (px/s) below which inertia stops cleanly.
const INERTIA_STOP_PX_S: f64 = 24.0;

/// Cap maximum launch velocity (px/s) to prevent crazy spikes on Bluetooth packet bursts.
const INERTIA_MAX_PX_S: f64 = 3600.0;

/// Coulomb (constant friction) deceleration in px/s² added on top of exponential viscous
/// damping so coasting settles with a decisive, weighted macOS feel rather than skating.
const INERTIA_COULOMB_DECEL_PX_S2: f64 = 380.0;

/// Ignore peel-off velocity distortion in the final ~22ms right before fingers leave the glass.
const LIFT_TAIL_EXCLUDE_US: u64 = 22_000;

/// Rolling window of recent velocity samples used to compute a spike-immune median launch speed.
const VELOCITY_WINDOW_US: u64 = 110_000;

/// Adaptive 2D One-Euro velocity smoother + sign-cancelling micro-tremor noise gate.
///
/// Eliminates Magic Trackpad capacitive resting jitter (~0.03..0.10 mm oscillations)
/// completely while preserving <0.3 mm first-frame responsiveness and zero high-speed lag.
#[derive(Debug, Clone)]
pub struct MotionFilter {
    min_cutoff_hz: f64,
    beta: f64,
    rest_gate_mm: f64,
    slew_limit: bool,
    vel_x: f64,
    vel_y: f64,
    acc_x: f64,
    acc_y: f64,
    last_step_mm: f64,
    engaged: bool,
}

impl MotionFilter {
    pub fn new(min_cutoff_hz: f64, beta: f64, rest_gate_mm: f64) -> Self {
        Self {
            min_cutoff_hz,
            beta,
            rest_gate_mm,
            slew_limit: false,
            vel_x: 0.0,
            vel_y: 0.0,
            acc_x: 0.0,
            acc_y: 0.0,
            last_step_mm: 0.0,
            engaged: false,
        }
    }

    pub fn with_slew_limit(mut self, enabled: bool) -> Self {
        self.slew_limit = enabled;
        self
    }

    pub fn reset(&mut self) {
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        self.acc_x = 0.0;
        self.acc_y = 0.0;
        self.last_step_mm = 0.0;
        self.engaged = false;
    }

    /// Filter a raw physical displacement `(dx_mm, dy_mm)` over `dt_s` seconds.
    pub fn filter(&mut self, dx_mm: f64, dy_mm: f64, dt_s: f64) -> (f64, f64) {
        let dt = dt_s.clamp(0.002, 0.08);
        let raw_mag = dx_mm.hypot(dy_mm);

        // Slew-rate / spike limiter (scroll only): prevent a single corrupted BT/peel-off
        // frame from emitting a sudden huge jump while keeping smooth fast flicks responsive.
        let (dx_mm, dy_mm) = if self.slew_limit && self.engaged && raw_mag > 0.0 {
            let max_step = (self.last_step_mm * 1.75 + 0.95).max(1.35);
            if raw_mag > max_step {
                let s = max_step / raw_mag;
                (dx_mm * s, dy_mm * s)
            } else {
                (dx_mm, dy_mm)
            }
        } else if self.slew_limit && !self.engaged && raw_mag > 1.8 {
            // Soft-cap the very first scroll frame if a burst packet arrives right on landing.
            let s = 1.8 / raw_mag;
            (dx_mm * s, dy_mm * s)
        } else {
            (dx_mm, dy_mm)
        };

        let raw_vx = dx_mm / dt;
        let raw_vy = dy_mm / dt;

        // Smooth velocity estimate (derivative cutoff ~10 Hz).
        let alpha_d = smoothing_alpha(dt, 10.0);
        self.vel_x += alpha_d * (raw_vx - self.vel_x);
        self.vel_y += alpha_d * (raw_vy - self.vel_y);

        let speed = self.vel_x.hypot(self.vel_y);

        // If motion stops completely (< 3.5 mm/s), gently re-engage stationary noise gate
        // so resting or decelerating fingers at the end of a scroll NEVER jitter.
        if speed < 3.5 && dx_mm.hypot(dy_mm) < self.rest_gate_mm * 0.70 {
            self.engaged = false;
            self.last_step_mm *= 0.5;
            // Sign-cancelling micro-accumulator: alternating +0.05/-0.05 cancels to 0,
            // while consistent slow creeping sums smoothly past rest_gate_mm.
            if self.acc_x * dx_mm < 0.0 {
                self.acc_x *= 0.2;
            }
            if self.acc_y * dy_mm < 0.0 {
                self.acc_y *= 0.2;
            }
            self.acc_x += dx_mm;
            self.acc_y += dy_mm;

            let acc_mag = self.acc_x.hypot(self.acc_y);
            if acc_mag < self.rest_gate_mm {
                return (0.0, 0.0);
            }
            // Crossed noise floor intentionally -> release ONLY the excess smoothly (no jump!).
            let excess = (acc_mag - self.rest_gate_mm * 0.65) / acc_mag;
            let out = (self.acc_x * excess, self.acc_y * excess);
            self.acc_x = 0.0;
            self.acc_y = 0.0;
            self.last_step_mm = out.0.hypot(out.1);
            self.engaged = true;
            return out;
        }

        if !self.engaged {
            // Check initial breakout threshold (tiny ~0.28 mm, 5x smaller than libinput).
            if self.acc_x * dx_mm < 0.0 {
                self.acc_x *= 0.2;
            }
            if self.acc_y * dy_mm < 0.0 {
                self.acc_y *= 0.2;
            }
            self.acc_x += dx_mm;
            self.acc_y += dy_mm;
            let acc_mag = self.acc_x.hypot(self.acc_y);
            if acc_mag < self.rest_gate_mm {
                return (0.0, 0.0);
            }
            self.engaged = true;
            // Subtract noise-gate portion on breakout so first emitted scroll is silky, never a jump.
            let excess = ((acc_mag - self.rest_gate_mm * 0.65) / acc_mag).clamp(0.15, 1.0);
            let out_x = self.acc_x * excess;
            let out_y = self.acc_y * excess;
            self.acc_x = 0.0;
            self.acc_y = 0.0;
            self.last_step_mm = out_x.hypot(out_y);
            return (out_x, out_y);
        }

        // One-Euro adaptive low-pass on displacement when moving:
        // Low cutoff at slow speeds removes end-of-scroll tremor; high cutoff at fast speeds gives 0 lag.
        let cutoff = self.min_cutoff_hz + self.beta * speed;
        let alpha = smoothing_alpha(dt, cutoff);
        let fx = self.vel_x * dt + alpha * (dx_mm - self.vel_x * dt);
        let fy = self.vel_y * dt + alpha * (dy_mm - self.vel_y * dt);

        // Micro-deadband when crawling near rest (< 8 mm/s) to absorb end-of-scroll finger shake.
        let fmag = fx.hypot(fy);
        if speed < 8.0 && fmag < 0.075 {
            self.last_step_mm *= 0.7;
            return (0.0, 0.0);
        }
        self.last_step_mm = 0.5 * self.last_step_mm + 0.5 * fmag;
        (fx, fy)
    }
}

fn smoothing_alpha(dt: f64, cutoff_hz: f64) -> f64 {
    let tau = 1.0 / (2.0 * std::f64::consts::PI * cutoff_hz.max(0.1));
    1.0 / (1.0 + tau / dt)
}

/// Compute zero-deadzone scroll delta in logical pixels from physical centroid delta (mm).
pub fn scroll_delta_px(dx_mm: f64, dy_mm: f64, cfg: &ScrollConfig) -> (f64, f64) {
    if dx_mm.abs() <= 1e-9 && dy_mm.abs() <= 1e-9 {
        return (0.0, 0.0);
    }

    let mut dx = if cfg.horizontal_scroll { dx_mm } else { 0.0 };
    let mut dy = dy_mm;

    // Soft angular axis assist: gently attenuates minor-axis wobble when moving
    // nearly purely horizontally or vertically, without ever locking the axis.
    let assist = cfg.axis_assist.clamp(0.0, 1.0);
    if assist > 0.0 && cfg.horizontal_scroll {
        let ax = dx.abs();
        let ay = dy.abs();
        let mag = ax.hypot(ay);
        if mag > 1e-9 {
            let minor = ax.min(ay);
            let ratio = minor / mag; // 0 = pure axis, 0.707 = 45° diagonal
                                     // Smooth ramp: below ~14° attenuate minor axis up to `assist`, above ~32° full diagonal.
            let t = ((ratio - 0.12) / 0.36).clamp(0.0, 1.0);
            let smooth = t * t * (3.0 - 2.0 * t);
            let minor_gain = (1.0 - assist) + assist * smooth;
            if ax < ay {
                dx *= minor_gain;
            } else {
                dy *= minor_gain;
            }
        }
    }

    // Wayland / evdev convention: positive dy scrolls DOWN (content moves UP).
    // With natural_scroll = true, dragging fingers UP (dy_mm < 0) moves content UP (scroll DOWN > 0).
    let sign = if cfg.natural_scroll { -1.0 } else { 1.0 };
    let scale = SCROLL_PX_PER_MM * cfg.speed * sign;
    (dx * scale, dy * scale)
}

#[derive(Debug, Clone, Copy)]
struct VelSample {
    t_us: u64,
    vx: f64,
    vy: f64,
}

/// Velocity tracker + high-damping macOS momentum coasting (viscous + Coulomb friction)
/// with lift-off peel-spike rejection.
#[derive(Debug, Clone, Default)]
pub struct Inertia {
    /// Recent instantaneous velocity samples `(t_us, vx, vy)` for median launch estimation.
    samples: Vec<VelSample>,
    last_sample_us: Option<u64>,
    /// Active coasting velocity (px/s) after fingers lift.
    coast_vx: f64,
    coast_vy: f64,
    last_tick_us: Option<u64>,
    coasting: bool,
}

impl Inertia {
    /// Immediately halt any active inertia and clear velocity history (e.g. finger touchdown).
    pub fn cancel(&mut self) {
        self.samples.clear();
        self.last_sample_us = None;
        self.coast_vx = 0.0;
        self.coast_vy = 0.0;
        self.last_tick_us = None;
        self.coasting = false;
    }

    pub fn is_coasting(&self) -> bool {
        self.coasting
    }

    /// Current velocity magnitude in px/s (either tracked or coasting).
    pub fn speed_px_s(&self) -> f64 {
        if self.coasting {
            self.coast_vx.hypot(self.coast_vy)
        } else {
            self.samples.last().map(|s| s.vx.hypot(s.vy)).unwrap_or(0.0)
        }
    }

    /// Record a live scroll sample while two fingers are moving.
    pub fn push_scroll(&mut self, dx_px: f64, dy_px: f64, t_us: u64) {
        self.coasting = false;
        self.last_tick_us = None;
        if let Some(prev) = self.last_sample_us {
            let dt_us = t_us.saturating_sub(prev);
            if dt_us > 1500 && dt_us < 120_000 {
                let dt_s = dt_us as f64 / 1e6;
                let inst_vx = (dx_px / dt_s).clamp(-INERTIA_MAX_PX_S, INERTIA_MAX_PX_S);
                let inst_vy = (dy_px / dt_s).clamp(-INERTIA_MAX_PX_S, INERTIA_MAX_PX_S);
                self.samples.push(VelSample {
                    t_us,
                    vx: inst_vx,
                    vy: inst_vy,
                });
                // Prune samples older than VELOCITY_WINDOW_US (keep compact).
                let cutoff = t_us.saturating_sub(VELOCITY_WINDOW_US);
                self.samples.retain(|s| s.t_us >= cutoff);
            } else if dt_us >= 120_000 {
                self.samples.clear();
            }
        }
        self.last_sample_us = Some(t_us);
    }

    /// Begin high-damping inertia coasting on finger lift, rejecting capacitive peel-off
    /// velocity spikes in the final frames before liftoff.
    pub fn launch(&mut self, now_us: u64, cfg: &ScrollConfig) -> bool {
        if !cfg.inertia_enabled {
            self.cancel();
            return false;
        }
        // If fingers rested still for > 65ms before lifting, do NOT coast (macOS feel!).
        let Some(last) = self.last_sample_us else {
            self.cancel();
            return false;
        };
        if now_us.saturating_sub(last) > 65_000 || self.samples.len() < 2 {
            self.cancel();
            return false;
        }

        // Discard final peel-off tail frames (~22ms before lift) when enough earlier samples exist,
        // so fingertip separation jitter can NEVER cause a sudden launch speed burst!
        let tail_cut = now_us.saturating_sub(LIFT_TAIL_EXCLUDE_US);
        let pre_tail: Vec<VelSample> = self
            .samples
            .iter()
            .copied()
            .filter(|s| s.t_us <= tail_cut)
            .collect();
        let clean: &[VelSample] = if pre_tail.len() >= 2 {
            &pre_tail
        } else if self.samples.len() >= 3 {
            // Drop the very last frame even on very quick flicks.
            &self.samples[..self.samples.len() - 1]
        } else {
            &self.samples
        };

        // Component-wise median completely rejects single-frame outliers / BT packet bursts.
        let med_vx = median_of(clean.iter().map(|s| s.vx));
        let med_vy = median_of(clean.iter().map(|s| s.vy));

        // Additional safeguard: if the user was decelerating before lift, never launch faster
        // than the recent steady pace (weighted damping factor 0.85 for plush macOS feel).
        let launch_vx = med_vx * 0.85;
        let launch_vy = med_vy * 0.85;

        let speed = launch_vx.hypot(launch_vy);
        if speed < 110.0 {
            self.cancel();
            return false;
        }

        self.coast_vx = launch_vx;
        self.coast_vy = launch_vy;
        self.last_tick_us = Some(now_us);
        self.coasting = true;
        true
    }

    /// Advance coasting to `now_us` with combined viscous exponential + Coulomb damping,
    /// returning `Some((dx_px, dy_px))` to emit, or `None` when coasting has finished.
    pub fn tick(&mut self, now_us: u64, cfg: &ScrollConfig) -> Option<(f64, f64)> {
        if !self.coasting || !cfg.inertia_enabled {
            self.coasting = false;
            return None;
        }
        let prev = self.last_tick_us.replace(now_us).unwrap_or(now_us);
        let dt_s = now_us.saturating_sub(prev) as f64 / 1e6;
        if dt_s <= 0.0 {
            return Some((0.0, 0.0));
        }

        let tau = (cfg.inertia_decay_ms / 1000.0).max(0.05);
        // Exact analytical integral of viscous exponential decay over [0, dt_s].
        let decay = (-dt_s / tau).exp();
        let factor = tau * (1.0 - decay);
        let dx = self.coast_vx * factor;
        let dy = self.coast_vy * factor;

        self.coast_vx *= decay;
        self.coast_vy *= decay;

        // Apply subtle Coulomb dry friction so the tail stops firmly without skating.
        let speed = self.coast_vx.hypot(self.coast_vy);
        let next_speed = (speed - INERTIA_COULOMB_DECEL_PX_S2 * dt_s).max(0.0);
        if next_speed < INERTIA_STOP_PX_S || speed <= 1e-6 {
            self.coasting = false;
            self.coast_vx = 0.0;
            self.coast_vy = 0.0;
            self.last_tick_us = None;
        } else {
            let ratio = next_speed / speed;
            self.coast_vx *= ratio;
            self.coast_vy *= ratio;
        }
        Some((dx, dy))
    }
}

fn median_of(iter: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = iter.collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let mid = v.len() / 2;
    if v.len() % 2 == 1 {
        v[mid]
    } else {
        0.5 * (v[mid - 1] + v[mid])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_deadzone_first_frame_produces_output() {
        let cfg = ScrollConfig::default();
        // Tiny 0.15 mm movement (10x smaller than libinput's 1.5mm deadzone!)
        let (dx, dy) = scroll_delta_px(0.0, -0.15, &cfg);
        assert_eq!(dx, 0.0);
        assert!(
            dy > 0.0,
            "expected positive scroll on first tiny frame, got {dy}"
        );
    }

    #[test]
    fn inertia_decays_exponentially_and_cancels_on_touch() {
        let cfg = ScrollConfig {
            inertia_decay_ms: 300.0,
            ..Default::default()
        };
        let mut inertia = Inertia::default();
        for i in 0..8 {
            inertia.push_scroll(0.0, 12.0, i * 10_000);
        }
        assert!(inertia.launch(75_000, &cfg));
        assert!(inertia.is_coasting());

        let (_, d1) = inertia.tick(85_000, &cfg).unwrap();
        let (_, d2) = inertia.tick(95_000, &cfg).unwrap();
        assert!(d1 > 0.0 && d2 > 0.0 && d2 < d1, "d1={d1}, d2={d2}");

        // Touch down immediately cancels inertia.
        inertia.cancel();
        assert!(!inertia.is_coasting());
        assert!(inertia.tick(105_000, &cfg).is_none());
    }

    #[test]
    fn resting_before_lift_does_not_launch_inertia() {
        let cfg = ScrollConfig::default();
        let mut inertia = Inertia::default();
        inertia.push_scroll(0.0, 20.0, 10_000);
        inertia.push_scroll(0.0, 20.0, 20_000);
        // Finger stayed still for 120ms before lifting
        assert!(!inertia.launch(140_000, &cfg));
        assert!(!inertia.is_coasting());
    }

    #[test]
    fn lift_off_tail_jitter_spike_does_not_boost_launch_speed() {
        let cfg = ScrollConfig {
            inertia_decay_ms: 190.0,
            ..Default::default()
        };
        let mut inertia = Inertia::default();
        // Steady moderate scroll: 4px per 10ms = 400 px/s.
        for i in 0..8u64 {
            inertia.push_scroll(0.0, 4.0, i * 10_000);
        }
        // Fake capacitive peel-off spike on the final frame right before lift: 32px in 10ms = 3200 px/s (8x!).
        inertia.push_scroll(0.0, 32.0, 80_000);

        assert!(inertia.launch(85_000, &cfg));
        let launched = inertia.speed_px_s();
        assert!(
            launched < 420.0,
            "peel-off spike poisoned launch velocity: {launched} px/s (expected ~340 px/s)"
        );
    }
}
