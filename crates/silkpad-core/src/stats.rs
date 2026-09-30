//! Summary statistics over a stream of frames.
//!
//! Used by `silkpadctl stats` to characterise a device (report rate,
//! jitter, contact sizes) before tuning any recogniser.

use serde::Serialize;

use crate::Frame;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub frames: u64,
    pub duration_s: f64,
    /// Frames per second over frames that had at least one contact.
    pub active_rate_hz: f64,
    /// Inter-frame interval while touching, in milliseconds.
    pub interval_ms: Distribution,
    /// Number of frames by finger count (index = count, capped at 5+).
    pub finger_hist: [u64; 6],
    pub touch_major: Distribution,
    pub touch_minor: Distribution,
    /// Observed position envelope in mm.
    pub x_mm: (f64, f64),
    pub y_mm: (f64, f64),
    pub button_presses: u64,
    pub resyncs: u64,
    pub touches: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Distribution {
    pub n: u64,
    pub min: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

impl Distribution {
    fn from_samples(mut v: Vec<f64>) -> Self {
        if v.is_empty() {
            return Self::default();
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        Self {
            n: v.len() as u64,
            min: v[0],
            p50: pct(0.50),
            p95: pct(0.95),
            p99: pct(0.99),
            max: v[v.len() - 1],
            mean: v.iter().sum::<f64>() / v.len() as f64,
        }
    }
}

#[derive(Default)]
pub struct Accumulator {
    frames: u64,
    first_t: Option<u64>,
    last_t: u64,
    prev_active_t: Option<u64>,
    active_frames: u64,
    active_span_us: u64,
    intervals: Vec<f64>,
    finger_hist: [u64; 6],
    majors: Vec<f64>,
    minors: Vec<f64>,
    x: Option<(f64, f64)>,
    y: Option<(f64, f64)>,
    prev_button: bool,
    button_presses: u64,
    resyncs: u64,
    prev_ids: Vec<i32>,
    touches: u64,
}

fn widen(r: &mut Option<(f64, f64)>, v: f64) {
    *r = Some(match *r {
        None => (v, v),
        Some((lo, hi)) => (lo.min(v), hi.max(v)),
    });
}

impl Accumulator {
    pub fn push(&mut self, f: &Frame) {
        self.frames += 1;
        self.first_t.get_or_insert(f.t_us);
        self.last_t = f.t_us;
        if f.resync {
            self.resyncs += 1;
        }
        if f.button && !self.prev_button {
            self.button_presses += 1;
        }
        self.prev_button = f.button;
        self.finger_hist[f.contacts.len().min(5)] += 1;

        // A touch is a tracking id that was not present in the previous frame
        // (kernel ids wrap at 65535, so a global set would undercount).
        for c in &f.contacts {
            if !self.prev_ids.contains(&c.id) {
                self.touches += 1;
            }
            self.majors.push(f64::from(c.major));
            self.minors.push(f64::from(c.minor));
            widen(&mut self.x, c.x);
            widen(&mut self.y, c.y);
        }
        self.prev_ids.clear();
        self.prev_ids.extend(f.contacts.iter().map(|c| c.id));

        if f.contacts.is_empty() {
            self.prev_active_t = None;
        } else {
            self.active_frames += 1;
            if let Some(prev) = self.prev_active_t {
                let dt = f.t_us.saturating_sub(prev);
                // Gaps > 250ms are pauses (e.g. a resting finger with no
                // motion), not the device report interval.
                if dt < 250_000 {
                    self.intervals.push(dt as f64 / 1000.0);
                    self.active_span_us += dt;
                }
            }
            self.prev_active_t = Some(f.t_us);
        }
    }

    pub fn finish(self) -> Summary {
        let active_rate_hz = if self.active_span_us > 0 {
            self.intervals.len() as f64 / (self.active_span_us as f64 / 1e6)
        } else {
            0.0
        };
        Summary {
            frames: self.frames,
            duration_s: self.last_t.saturating_sub(self.first_t.unwrap_or(0)) as f64 / 1e6,
            active_rate_hz,
            interval_ms: Distribution::from_samples(self.intervals),
            finger_hist: self.finger_hist,
            touch_major: Distribution::from_samples(self.majors),
            touch_minor: Distribution::from_samples(self.minors),
            x_mm: self.x.unwrap_or_default(),
            y_mm: self.y.unwrap_or_default(),
            button_presses: self.button_presses,
            resyncs: self.resyncs,
            touches: self.touches,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Contact;

    fn frame(t_ms: u64, ids: &[i32], button: bool) -> Frame {
        Frame {
            t_us: t_ms * 1000,
            contacts: ids
                .iter()
                .enumerate()
                .map(|(i, &id)| Contact {
                    id,
                    slot: i as u8,
                    x: 10.0 * i as f64,
                    y: 5.0,
                    major: 100 + id,
                    minor: 80,
                    orientation: 0,
                })
                .collect(),
            button,
            resync: false,
        }
    }

    #[test]
    fn rate_touches_and_clicks() {
        let mut acc = Accumulator::default();
        // 11 frames at 10ms with one finger, then lift, then a 2-finger touch.
        for i in 0..=10 {
            acc.push(&frame(i * 10, &[1], i == 5));
        }
        acc.push(&frame(120, &[], false));
        acc.push(&frame(2000, &[2, 3], false));
        acc.push(&frame(2010, &[2, 3], false));
        let s = acc.finish();
        assert_eq!(s.touches, 3);
        assert_eq!(s.button_presses, 1);
        assert_eq!(s.finger_hist[1], 11);
        assert_eq!(s.finger_hist[2], 2);
        assert!(
            (s.active_rate_hz - 100.0).abs() < 1e-6,
            "{}",
            s.active_rate_hz
        );
        assert!((s.interval_ms.p50 - 10.0).abs() < 1e-9);
        assert_eq!(s.x_mm, (0.0, 10.0));
    }
}
