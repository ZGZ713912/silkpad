//! Palm and resting-thumb rejection filter.
//!
//! Works purely on calibrated contact coordinates (mm) and raw `touch_major`
//! values so it can be regression-tested against recorded touch streams.

use std::collections::HashMap;

use crate::config::PalmConfig;
use crate::{Contact, Frame, Geometry};

#[derive(Debug, Clone, Copy)]
struct TrackedContact {
    start_x: f64,
    start_y: f64,
    max_travel: f64,
    is_palm: bool,
}

#[derive(Debug, Default)]
pub struct PalmFilter {
    tracked: HashMap<i32, TrackedContact>,
}

impl PalmFilter {
    pub fn reset(&mut self) {
        self.tracked.clear();
    }

    /// Return the subset of contacts that represent intentional fingers.
    pub fn filter(&mut self, frame: &Frame, geo: &Geometry, cfg: &PalmConfig) -> Vec<Contact> {
        if frame.resync {
            self.tracked.clear();
        }
        if !cfg.enabled {
            return frame.contacts.clone();
        }

        // Remove lifted contacts.
        self.tracked
            .retain(|id, _| frame.contacts.iter().any(|c| c.id == *id));

        let width = geo.width_mm();
        let edge = cfg.edge_margin_mm;

        let mut out = Vec::with_capacity(frame.contacts.len());
        for &c in &frame.contacts {
            let entry = self.tracked.entry(c.id).or_insert(TrackedContact {
                start_x: c.x,
                start_y: c.y,
                max_travel: 0.0,
                is_palm: false,
            });
            let travel = (c.x - entry.start_x).hypot(c.y - entry.start_y);
            if travel > entry.max_travel {
                entry.max_travel = travel;
            }

            // Large 2D contact area marks contact as palm for its lifetime.
            // Require both major and minor axes to be large: on Magic Trackpad 1,
            // an angled fingertip can report high major (~900) with narrow minor (~150).
            if c.major >= cfg.palm_major_threshold
                && (c.minor == 0 || c.minor >= (cfg.palm_major_threshold * 55) / 100)
            {
                entry.is_palm = true;
            }

            if entry.is_palm {
                continue;
            }

            // Side-edge palm rest heuristic: ONLY apply for 2-contact cases (1 active finger +
            // resting side palm). Never drop fingers during 3/4/5-finger gestures where thumb
            // and pinky naturally rest near the edges of a 132mm trackpad!
            let in_side_edge = edge > 0.0 && (entry.start_x < edge || entry.start_x > width - edge);
            if in_side_edge && entry.max_travel < 3.5 && frame.contacts.len() == 2 {
                continue;
            }

            out.push(c);
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxisRange;

    fn geo() -> Geometry {
        Geometry {
            x: AxisRange {
                min: 0,
                max: 1320,
                resolution: 10,
            },
            y: AxisRange {
                min: 0,
                max: 1120,
                resolution: 10,
            },
            flip_y: false,
            size_hint_mm: (132.0, 112.0),
        }
    }

    fn contact(id: i32, x: f64, y: f64, major: i32) -> Contact {
        Contact {
            id,
            slot: id as u8,
            x,
            y,
            major,
            minor: major * 3 / 4,
            orientation: 0,
        }
    }

    #[test]
    fn rejects_large_palm_contact() {
        let mut pf = PalmFilter::default();
        let cfg = PalmConfig::default();
        let f = Frame {
            t_us: 1000,
            contacts: vec![
                contact(1, 60.0, 50.0, 300),
                Contact {
                    id: 2,
                    slot: 2,
                    x: 110.0,
                    y: 90.0,
                    major: 980,
                    minor: 620,
                    orientation: 0,
                },
            ],
            button: false,
            resync: false,
        };
        let valid = pf.filter(&f, &geo(), &cfg);
        assert_eq!(valid.len(), 1);
        assert_eq!(valid[0].id, 1);
    }

    #[test]
    fn keeps_angled_fingertip_with_high_major_and_narrow_minor() {
        let mut pf = PalmFilter::default();
        let cfg = PalmConfig::default();
        let f = Frame {
            t_us: 1000,
            contacts: vec![Contact {
                id: 1,
                slot: 0,
                x: 55.0,
                y: 57.0,
                major: 898,
                minor: 165,
                orientation: 0,
            }],
            button: false,
            resync: false,
        };
        let valid = pf.filter(&f, &geo(), &cfg);
        assert_eq!(valid.len(), 1);
    }

    #[test]
    fn rejects_stationary_edge_palm_when_other_finger_present() {
        let mut pf = PalmFilter::default();
        let cfg = PalmConfig::default();
        let f = Frame {
            t_us: 1000,
            contacts: vec![contact(1, 60.0, 50.0, 300), contact(2, 2.5, 85.0, 420)],
            button: false,
            resync: false,
        };
        let valid = pf.filter(&f, &geo(), &cfg);
        assert_eq!(valid.len(), 1);
        assert_eq!(valid[0].id, 1);
    }
}
