use serde::{Deserialize, Serialize};

/// One finger (or palm/thumb) currently on the surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// Kernel tracking id; stable for the lifetime of one touch.
    pub id: i32,
    /// MT slot the contact lives in.
    pub slot: u8,
    /// Position in millimetres from the top-left corner.
    pub x: f64,
    pub y: f64,
    /// Raw contact ellipse axes (device units, not yet calibrated to mm).
    pub major: i32,
    pub minor: i32,
    /// Raw ellipse orientation (device units).
    pub orientation: i32,
}

/// A consistent snapshot of the surface, emitted once per `SYN_REPORT`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// Kernel event timestamp in microseconds (CLOCK_MONOTONIC by default).
    pub t_us: u64,
    /// Contacts sorted by slot.
    pub contacts: Vec<Contact>,
    /// Physical click button state.
    pub button: bool,
    /// True when this frame follows a `SYN_DROPPED` resync; deltas across
    /// it are unreliable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resync: bool,
}

impl Frame {
    pub fn finger_count(&self) -> usize {
        self.contacts.len()
    }

    pub fn contact(&self, id: i32) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    /// Mean position of all contacts, or `None` when the surface is empty.
    pub fn centroid(&self) -> Option<(f64, f64)> {
        if self.contacts.is_empty() {
            return None;
        }
        let n = self.contacts.len() as f64;
        let (sx, sy) = self
            .contacts
            .iter()
            .fold((0.0, 0.0), |(sx, sy), c| (sx + c.x, sy + c.y));
        Some((sx / n, sy / n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i32, x: f64, y: f64) -> Contact {
        Contact {
            id,
            slot: id as u8,
            x,
            y,
            major: 0,
            minor: 0,
            orientation: 0,
        }
    }

    #[test]
    fn centroid() {
        let f = Frame {
            contacts: vec![c(1, 0.0, 0.0), c(2, 10.0, 20.0)],
            ..Default::default()
        };
        assert_eq!(f.centroid(), Some((5.0, 10.0)));
        assert_eq!(Frame::default().centroid(), None);
    }

    #[test]
    fn resync_flag_is_omitted_when_false() {
        let json = serde_json::to_string(&Frame::default()).unwrap();
        assert!(!json.contains("resync"), "{json}");
    }
}
