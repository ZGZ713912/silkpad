//! macOS-inspired pointer acceleration curve.
//!
//! Pure function mapping physical displacement (mm) and frame interval (s)
//! to logical pointer pixels. Monotonic in speed so slow targeting is pixel-accurate
//! while quick flicks cross wide monitors effortlessly.

use crate::config::{AccelProfile, PointerConfig};

/// Base logical pixels per millimetre before acceleration.
const BASE_PX_PER_MM: f64 = 11.5;

/// Compute velocity-dependent gain multiplier (>= 0.35, monotonically non-decreasing in `speed_mm_s`).
pub fn gain_for_speed(speed_mm_s: f64, profile: AccelProfile, strength: f64) -> f64 {
    let v = speed_mm_s.max(0.0);
    let s = strength.clamp(0.0, 2.5);
    match profile {
        AccelProfile::Flat => 1.0,
        AccelProfile::Adaptive => {
            // Smooth ramp from 0.72 at micro-speeds up to ~2.4 at fast flicks.
            let norm = (v / 140.0).min(3.5);
            0.72 + s * (0.65 * norm.powf(0.85))
        }
        AccelProfile::Macos => {
            // Three smooth blended regimes modeled after macOS IOHID pointer feel:
            //  1) Micro-precision (< 18 mm/s): gentle damping (~0.52..0.85) for pixel work.
            //  2) Cruise (18..160 mm/s): smooth S-curve ramp (~0.85..1.85).
            //  3) Ballistic flick (> 160 mm/s): responsive boost saturating smoothly (~3.2).
            let low = 0.52 + 0.38 * smoothstep(0.0, 32.0, v);
            let mid = 1.15 * smoothstep(22.0, 220.0, v);
            let high = 1.15 * (1.0 - (-((v - 140.0).max(0.0)) / 240.0).exp());
            let curve = low + mid + high;
            // Blend between flat (1.0) and full macOS curve according to `strength`.
            let blended = 1.0 + (curve - 1.0) * s;
            blended.max(0.35)
        }
    }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Convert physical finger delta (mm) over `dt_s` seconds into logical pointer delta (px).
pub fn pointer_delta_px(dx_mm: f64, dy_mm: f64, dt_s: f64, cfg: &PointerConfig) -> (f64, f64) {
    let dist = dx_mm.hypot(dy_mm);
    if dist <= 1e-9 {
        return (0.0, 0.0);
    }
    let dt = dt_s.clamp(0.002, 0.08);
    let speed_mm_s = dist / dt;
    let gain = gain_for_speed(speed_mm_s, cfg.accel_profile, cfg.accel_strength);
    let scale = BASE_PX_PER_MM * cfg.speed * gain;
    (dx_mm * scale, dy_mm * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_gain_is_monotonic_in_speed() {
        let mut prev = 0.0;
        for v in (0..=600).step_by(5) {
            let g = gain_for_speed(f64::from(v), AccelProfile::Macos, 1.0);
            assert!(g + 1e-12 >= prev, "gain decreased at v={v}: {g} < {prev}");
            prev = g;
        }
        assert!(
            prev > 2.0,
            "expected ballistic boost at high speed, got {prev}"
        );
    }

    #[test]
    fn flat_profile_is_constant() {
        let a = gain_for_speed(5.0, AccelProfile::Flat, 1.0);
        let b = gain_for_speed(300.0, AccelProfile::Flat, 1.0);
        assert!((a - 1.0).abs() < 1e-12);
        assert!((b - 1.0).abs() < 1e-12);
    }

    #[test]
    fn pointer_delta_preserves_direction() {
        let cfg = PointerConfig::default();
        let (px, py) = pointer_delta_px(1.5, -3.0, 0.011, &cfg);
        assert!(px > 0.0 && py < 0.0);
        assert!(((py / px) - (-2.0)).abs() < 1e-9);
    }
}
