use serde::{Deserialize, Serialize};

/// Calibration for one absolute axis as reported by the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AxisRange {
    pub min: i32,
    pub max: i32,
    /// Device units per millimetre. `0` means the kernel did not report it.
    pub resolution: i32,
}

impl AxisRange {
    pub fn span_units(&self) -> i32 {
        self.max - self.min
    }

    /// Units per mm, falling back to `fallback_mm` of physical size when the
    /// kernel reports no resolution.
    pub fn units_per_mm(&self, fallback_mm: f64) -> f64 {
        if self.resolution > 0 {
            f64::from(self.resolution)
        } else {
            f64::from(self.span_units().max(1)) / fallback_mm.max(1.0)
        }
    }
}

/// Physical geometry of a touch surface, used to convert raw device units
/// into millimetres with the origin at the top-left corner and +y pointing
/// towards the user.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: AxisRange,
    pub y: AxisRange,
    /// Invert the y axis if the driver reports it bottom-up.
    #[serde(default)]
    pub flip_y: bool,
    /// Fallback physical size (mm) used only when resolution is missing.
    pub size_hint_mm: (f64, f64),
}

impl Geometry {
    pub fn width_mm(&self) -> f64 {
        f64::from(self.x.span_units()) / self.x.units_per_mm(self.size_hint_mm.0)
    }

    pub fn height_mm(&self) -> f64 {
        f64::from(self.y.span_units()) / self.y.units_per_mm(self.size_hint_mm.1)
    }

    pub fn x_to_mm(&self, raw: i32) -> f64 {
        f64::from(raw - self.x.min) / self.x.units_per_mm(self.size_hint_mm.0)
    }

    pub fn y_to_mm(&self, raw: i32) -> f64 {
        let mm = f64::from(raw - self.y.min) / self.y.units_per_mm(self.size_hint_mm.1);
        if self.flip_y {
            self.height_mm() - mm
        } else {
            mm
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values read from a real Magic Trackpad 1 (bluetooth 05ac:030e).
    fn mt1() -> Geometry {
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

    #[test]
    fn mt1_physical_size_matches_libinput() {
        let g = mt1();
        // libinput reports 132x112mm for this device.
        assert!((g.width_mm() - 132.1).abs() < 0.5, "{}", g.width_mm());
        assert!((g.height_mm() - 111.6).abs() < 0.5, "{}", g.height_mm());
    }

    #[test]
    fn origin_and_flip() {
        let mut g = mt1();
        assert_eq!(g.x_to_mm(g.x.min), 0.0);
        assert_eq!(g.y_to_mm(g.y.min), 0.0);
        g.flip_y = true;
        assert!((g.y_to_mm(g.y.min) - g.height_mm()).abs() < 1e-9);
    }

    #[test]
    fn missing_resolution_uses_size_hint() {
        let g = Geometry {
            x: AxisRange {
                min: 0,
                max: 1000,
                resolution: 0,
            },
            y: AxisRange {
                min: 0,
                max: 500,
                resolution: 0,
            },
            flip_y: false,
            size_hint_mm: (100.0, 50.0),
        };
        assert!((g.width_mm() - 100.0).abs() < 1e-9);
        assert!((g.x_to_mm(500) - 50.0).abs() < 1e-9);
    }
}
