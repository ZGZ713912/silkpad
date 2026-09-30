//! Kernel multitouch (protocol B) state machine.
//!
//! Pure logic over `(type, code, value)` triples so it can be unit-tested
//! without a device. [`crate::device`] feeds it real events.

use silkpad_core::{Contact, Frame, Geometry};

pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_ABS: u16 = 0x03;

pub const SYN_REPORT: u16 = 0;
pub const SYN_DROPPED: u16 = 3;

pub const BTN_LEFT: u16 = 0x110;

pub const ABS_MT_SLOT: u16 = 0x2f;
pub const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
pub const ABS_MT_TOUCH_MINOR: u16 = 0x31;
pub const ABS_MT_ORIENTATION: u16 = 0x34;
pub const ABS_MT_POSITION_X: u16 = 0x35;
pub const ABS_MT_POSITION_Y: u16 = 0x36;
pub const ABS_MT_TRACKING_ID: u16 = 0x39;

/// Per-slot codes that need to be re-read after `SYN_DROPPED`.
pub const SLOT_CODES: [u16; 6] = [
    ABS_MT_TRACKING_ID,
    ABS_MT_POSITION_X,
    ABS_MT_POSITION_Y,
    ABS_MT_TOUCH_MAJOR,
    ABS_MT_TOUCH_MINOR,
    ABS_MT_ORIENTATION,
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Slot {
    /// `-1` when the slot is empty.
    pub tracking_id: i32,
    pub x: i32,
    pub y: i32,
    pub major: i32,
    pub minor: i32,
    pub orientation: i32,
}

impl Slot {
    const EMPTY: Slot = Slot {
        tracking_id: -1,
        x: 0,
        y: 0,
        major: 0,
        minor: 0,
        orientation: 0,
    };

    fn set(&mut self, code: u16, value: i32) {
        match code {
            ABS_MT_TRACKING_ID => self.tracking_id = value,
            ABS_MT_POSITION_X => self.x = value,
            ABS_MT_POSITION_Y => self.y = value,
            ABS_MT_TOUCH_MAJOR => self.major = value,
            ABS_MT_TOUCH_MINOR => self.minor = value,
            ABS_MT_ORIENTATION => self.orientation = value,
            _ => {}
        }
    }
}

/// What the caller should do after feeding an event.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Nothing to emit yet.
    Pending,
    /// A complete frame is ready.
    Frame(Frame),
    /// Events were dropped; the caller must query the full device state and
    /// call [`MtState::resync`] before the next frame is trustworthy.
    NeedResync,
}

pub struct MtState {
    geometry: Geometry,
    slots: Vec<Slot>,
    current: usize,
    button: bool,
    /// Between `SYN_DROPPED` and the following `SYN_REPORT` every event
    /// must be discarded (see kernel Documentation/input/event-codes.rst).
    dropping: bool,
    resynced: bool,
}

impl MtState {
    pub fn new(geometry: Geometry, num_slots: usize) -> Self {
        Self {
            geometry,
            slots: vec![Slot::EMPTY; num_slots.max(1)],
            current: 0,
            button: false,
            dropping: false,
            resynced: false,
        }
    }

    pub fn num_slots(&self) -> usize {
        self.slots.len()
    }

    pub fn feed(&mut self, ty: u16, code: u16, value: i32, t_us: u64) -> Step {
        if self.dropping {
            if ty == EV_SYN && code == SYN_REPORT {
                self.dropping = false;
                return Step::NeedResync;
            }
            return Step::Pending;
        }
        match (ty, code) {
            (EV_SYN, SYN_REPORT) => return Step::Frame(self.snapshot(t_us)),
            (EV_SYN, SYN_DROPPED) => self.dropping = true,
            (EV_KEY, BTN_LEFT) => self.button = value != 0,
            (EV_ABS, ABS_MT_SLOT) => {
                // Out-of-range slots are clamped to a scratch slot that is
                // never reported rather than panicking on odd hardware.
                self.current = usize::try_from(value).unwrap_or(usize::MAX);
            }
            (EV_ABS, c) if SLOT_CODES.contains(&c) => {
                if let Some(s) = self.slots.get_mut(self.current) {
                    s.set(c, value);
                }
            }
            _ => {}
        }
        Step::Pending
    }

    /// Overwrite state with values read directly from the kernel.
    ///
    /// `per_code` yields, for each code in [`SLOT_CODES`], one value per slot.
    pub fn resync(
        &mut self,
        per_code: impl IntoIterator<Item = (u16, Vec<i32>)>,
        current_slot: i32,
        button: bool,
    ) {
        for (code, values) in per_code {
            for (slot, v) in self.slots.iter_mut().zip(values) {
                slot.set(code, v);
            }
        }
        self.current = usize::try_from(current_slot).unwrap_or(0);
        self.button = button;
        self.resynced = true;
    }

    /// Current frame without waiting for `SYN_REPORT` (used after resync).
    pub fn snapshot(&mut self, t_us: u64) -> Frame {
        let g = &self.geometry;
        let contacts = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.tracking_id >= 0)
            .map(|(i, s)| Contact {
                id: s.tracking_id,
                slot: i as u8,
                x: g.x_to_mm(s.x),
                y: g.y_to_mm(s.y),
                major: s.major,
                minor: s.minor,
                orientation: s.orientation,
            })
            .collect();
        Frame {
            t_us,
            contacts,
            button: self.button,
            resync: std::mem::take(&mut self.resynced),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use silkpad_core::AxisRange;

    fn geo() -> Geometry {
        Geometry {
            x: AxisRange {
                min: 0,
                max: 1000,
                resolution: 10,
            },
            y: AxisRange {
                min: 0,
                max: 500,
                resolution: 10,
            },
            flip_y: false,
            size_hint_mm: (100.0, 50.0),
        }
    }

    fn frame(st: &mut MtState, events: &[(u16, u16, i32)], t: u64) -> Frame {
        for &(ty, c, v) in events {
            assert_eq!(st.feed(ty, c, v, t), Step::Pending);
        }
        match st.feed(EV_SYN, SYN_REPORT, 0, t) {
            Step::Frame(f) => f,
            other => panic!("expected frame, got {other:?}"),
        }
    }

    #[test]
    fn two_finger_lifecycle() {
        let mut st = MtState::new(geo(), 16);
        let f = frame(
            &mut st,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, 10),
                (EV_ABS, ABS_MT_POSITION_X, 100),
                (EV_ABS, ABS_MT_POSITION_Y, 200),
                (EV_ABS, ABS_MT_TOUCH_MAJOR, 300),
                (EV_ABS, ABS_MT_SLOT, 1),
                (EV_ABS, ABS_MT_TRACKING_ID, 11),
                (EV_ABS, ABS_MT_POSITION_X, 500),
                (EV_ABS, ABS_MT_POSITION_Y, 250),
            ],
            1,
        );
        assert_eq!(f.finger_count(), 2);
        assert_eq!((f.contacts[0].x, f.contacts[0].y), (10.0, 20.0));
        assert_eq!(f.contacts[0].major, 300);
        assert_eq!((f.contacts[1].id, f.contacts[1].slot), (11, 1));

        // Only slot 1 moves; the kernel does not repeat unchanged values.
        let f = frame(&mut st, &[(EV_ABS, ABS_MT_POSITION_X, 510)], 2);
        assert_eq!(f.contacts[1].x, 51.0);
        assert_eq!(f.contacts[0].x, 10.0);

        // Lift slot 0, press the button.
        let f = frame(
            &mut st,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_KEY, BTN_LEFT, 1),
            ],
            3,
        );
        assert_eq!(f.finger_count(), 1);
        assert_eq!(f.contacts[0].id, 11);
        assert!(f.button);
    }

    #[test]
    fn syn_dropped_discards_until_report_then_requests_resync() {
        let mut st = MtState::new(geo(), 4);
        frame(
            &mut st,
            &[
                (EV_ABS, ABS_MT_TRACKING_ID, 1),
                (EV_ABS, ABS_MT_POSITION_X, 100),
            ],
            1,
        );

        assert_eq!(st.feed(EV_SYN, SYN_DROPPED, 0, 2), Step::Pending);
        // garbage that must be ignored
        assert_eq!(st.feed(EV_ABS, ABS_MT_POSITION_X, 999, 2), Step::Pending);
        assert_eq!(st.feed(EV_SYN, SYN_REPORT, 0, 2), Step::NeedResync);

        st.resync(
            [
                (ABS_MT_TRACKING_ID, vec![1, 2, -1, -1]),
                (ABS_MT_POSITION_X, vec![200, 300, 0, 0]),
            ],
            1,
            false,
        );
        let f = st.snapshot(3);
        assert!(f.resync);
        assert_eq!(f.finger_count(), 2);
        assert_eq!(f.contacts[0].x, 20.0);
        // flag is one-shot
        assert!(!st.snapshot(4).resync);
    }

    #[test]
    fn out_of_range_slot_is_ignored() {
        let mut st = MtState::new(geo(), 2);
        let f = frame(
            &mut st,
            &[
                (EV_ABS, ABS_MT_SLOT, 7),
                (EV_ABS, ABS_MT_TRACKING_ID, 5),
                (EV_ABS, ABS_MT_SLOT, -1),
            ],
            1,
        );
        assert_eq!(f.finger_count(), 0);
    }
}
