//! Known devices and their quirks.
//!
//! The reader works with any multitouch touchpad that reports
//! `ABS_MT_POSITION_{X,Y}` and `ABS_MT_TRACKING_ID`; a profile only adds
//! a friendly name and a fallback physical size.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub vendor: u16,
    pub product: u16,
    pub model: &'static str,
    /// Physical size used only when the kernel reports no axis resolution.
    pub size_hint_mm: (u16, u16),
    /// True for devices with Force Touch pressure sensing.
    pub force_touch: bool,
}

pub const APPLE: u16 = 0x05ac;

pub const PROFILES: &[Profile] = &[
    Profile {
        vendor: APPLE,
        product: 0x030e,
        model: "Magic Trackpad 1",
        size_hint_mm: (130, 110),
        force_touch: false,
    },
    Profile {
        vendor: APPLE,
        product: 0x0265,
        model: "Magic Trackpad 2",
        size_hint_mm: (160, 114),
        force_touch: true,
    },
    Profile {
        vendor: APPLE,
        product: 0x0324,
        model: "Magic Trackpad (USB-C)",
        size_hint_mm: (160, 114),
        force_touch: true,
    },
];

/// Fallback when the device is a multitouch touchpad we have no profile for.
pub const GENERIC_SIZE_HINT_MM: (u16, u16) = (100, 60);

pub fn lookup(vendor: u16, product: u16) -> Option<&'static Profile> {
    PROFILES
        .iter()
        .find(|p| p.vendor == vendor && p.product == product)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_known_and_unknown() {
        assert_eq!(lookup(APPLE, 0x030e).unwrap().model, "Magic Trackpad 1");
        assert!(!lookup(APPLE, 0x030e).unwrap().force_touch);
        assert!(lookup(APPLE, 0xffff).is_none());
    }
}
