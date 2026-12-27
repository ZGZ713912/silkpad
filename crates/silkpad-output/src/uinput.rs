//! uinput virtual pointer and virtual keyboard.
//!
//! Creates `"silkpad virtual pointer"` with high-resolution scroll wheels and
//! fractional cross-frame accumulators so small motions and smooth inertia never
//! get truncated to zero.

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode};
use silkpad_core::MouseButton;

/// Conversion from logical scroll pixels to Linux `REL_WHEEL_HI_RES` units.
/// 120 hi-res units == 1 discrete wheel detent (~30 logical pixels -> 4.0 hi-res/px).
const HI_RES_PER_PX: f64 = 4.0;
const HI_RES_DETENT: i32 = 120;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("uinput io error: {0}")]
    Io(#[from] std::io::Error),
}

pub struct VirtualPointer {
    dev: VirtualDevice,
    acc_x: f64,
    acc_y: f64,
    scroll_hires_x: f64,
    scroll_hires_y: f64,
    discrete_carry_x: i32,
    discrete_carry_y: i32,
}

impl VirtualPointer {
    pub fn new() -> Result<Self, Error> {
        let mut rel = AttributeSet::<RelativeAxisCode>::new();
        rel.insert(RelativeAxisCode::REL_X);
        rel.insert(RelativeAxisCode::REL_Y);
        rel.insert(RelativeAxisCode::REL_WHEEL);
        rel.insert(RelativeAxisCode::REL_HWHEEL);
        rel.insert(RelativeAxisCode::REL_WHEEL_HI_RES);
        rel.insert(RelativeAxisCode::REL_HWHEEL_HI_RES);

        let mut keys = AttributeSet::<KeyCode>::new();
        keys.insert(KeyCode::BTN_LEFT);
        keys.insert(KeyCode::BTN_RIGHT);
        keys.insert(KeyCode::BTN_MIDDLE);
        keys.insert(KeyCode::BTN_SIDE);
        keys.insert(KeyCode::BTN_EXTRA);

        let dev = VirtualDevice::builder()?
            .name("silkpad virtual pointer")
            .with_relative_axes(&rel)?
            .with_keys(&keys)?
            .build()?;

        Ok(Self {
            dev,
            acc_x: 0.0,
            acc_y: 0.0,
            scroll_hires_x: 0.0,
            scroll_hires_y: 0.0,
            discrete_carry_x: 0,
            discrete_carry_y: 0,
        })
    }

    pub fn move_rel(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        self.acc_x += dx;
        self.acc_y += dy;
        let ix = self.acc_x.trunc() as i32;
        let iy = self.acc_y.trunc() as i32;
        if ix == 0 && iy == 0 {
            return Ok(());
        }
        self.acc_x -= f64::from(ix);
        self.acc_y -= f64::from(iy);

        let mut evs = Vec::with_capacity(2);
        if ix != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_X.0,
                ix,
            ));
        }
        if iy != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_Y.0,
                iy,
            ));
        }
        self.dev.emit(&evs)?;
        Ok(())
    }

    pub fn button(&mut self, btn: MouseButton, pressed: bool) -> Result<(), Error> {
        let code = match btn {
            MouseButton::Left => KeyCode::BTN_LEFT,
            MouseButton::Right => KeyCode::BTN_RIGHT,
            MouseButton::Middle => KeyCode::BTN_MIDDLE,
        };
        let ev = InputEvent::new(EventType::KEY.0, code.0, i32::from(pressed));
        self.dev.emit(&[ev])?;
        Ok(())
    }

    /// Emit high-resolution scroll from logical pixel delta (`dy > 0` = scroll down).
    pub fn scroll(&mut self, dx_px: f64, dy_px: f64) -> Result<(), Error> {
        // In Linux evdev: REL_WHEEL positive = scroll UP (opposite of Wayland +y down),
        // REL_HWHEEL positive = scroll RIGHT.
        self.scroll_hires_x += dx_px * HI_RES_PER_PX;
        self.scroll_hires_y += -dy_px * HI_RES_PER_PX;

        let hx = self.scroll_hires_x.trunc() as i32;
        let hy = self.scroll_hires_y.trunc() as i32;
        if hx == 0 && hy == 0 {
            return Ok(());
        }
        self.scroll_hires_x -= f64::from(hx);
        self.scroll_hires_y -= f64::from(hy);

        let mut evs = Vec::with_capacity(4);
        if hy != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_WHEEL_HI_RES.0,
                hy,
            ));
            self.discrete_carry_y += hy;
            let detents = self.discrete_carry_y / HI_RES_DETENT;
            if detents != 0 {
                self.discrete_carry_y -= detents * HI_RES_DETENT;
                evs.push(InputEvent::new(
                    EventType::RELATIVE.0,
                    RelativeAxisCode::REL_WHEEL.0,
                    detents,
                ));
            }
        }
        if hx != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_HWHEEL_HI_RES.0,
                hx,
            ));
            self.discrete_carry_x += hx;
            let detents = self.discrete_carry_x / HI_RES_DETENT;
            if detents != 0 {
                self.discrete_carry_x -= detents * HI_RES_DETENT;
                evs.push(InputEvent::new(
                    EventType::RELATIVE.0,
                    RelativeAxisCode::REL_HWHEEL.0,
                    detents,
                ));
            }
        }
        self.dev.emit(&evs)?;
        Ok(())
    }

    pub fn reset_scroll_carry(&mut self) {
        self.scroll_hires_x = 0.0;
        self.scroll_hires_y = 0.0;
        self.discrete_carry_x = 0;
        self.discrete_carry_y = 0;
    }
}

pub struct VirtualKeyboard {
    dev: VirtualDevice,
}

impl VirtualKeyboard {
    pub fn new() -> Result<Self, Error> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for code in 1..=248u16 {
            keys.insert(KeyCode::new(code));
        }
        let dev = VirtualDevice::builder()?
            .name("silkpad virtual keyboard")
            .with_keys(&keys)?
            .build()?;
        Ok(Self { dev })
    }

    /// Press all keys in order, then release them in reverse order.
    pub fn tap_combo(&mut self, names: &[String]) -> Result<(), Error> {
        let codes: Vec<KeyCode> = names.iter().filter_map(|s| parse_key(s)).collect();
        if codes.is_empty() {
            return Ok(());
        }
        for &k in &codes {
            self.dev
                .emit(&[InputEvent::new(EventType::KEY.0, k.0, 1)])?;
        }
        for &k in codes.iter().rev() {
            self.dev
                .emit(&[InputEvent::new(EventType::KEY.0, k.0, 0)])?;
        }
        Ok(())
    }
}

pub fn parse_key(name: &str) -> Option<KeyCode> {
    let norm = name
        .trim()
        .to_ascii_uppercase()
        .replace("KEY_", "")
        .replace(['-', ' '], "");
    Some(match norm.as_str() {
        "CTRL" | "CONTROL" | "LEFTCTRL" | "LCTRL" => KeyCode::KEY_LEFTCTRL,
        "RIGHTCTRL" | "RCTRL" => KeyCode::KEY_RIGHTCTRL,
        "ALT" | "LEFTALT" | "LALT" => KeyCode::KEY_LEFTALT,
        "RIGHTALT" | "RALT" => KeyCode::KEY_RIGHTALT,
        "SHIFT" | "LEFTSHIFT" | "LSHIFT" => KeyCode::KEY_LEFTSHIFT,
        "RIGHTSHIFT" | "RSHIFT" => KeyCode::KEY_RIGHTSHIFT,
        "SUPER" | "META" | "LEFTMETA" | "LMETA" | "CMD" => KeyCode::KEY_LEFTMETA,
        "RIGHTMETA" | "RMETA" => KeyCode::KEY_RIGHTMETA,
        "LEFT" => KeyCode::KEY_LEFT,
        "RIGHT" => KeyCode::KEY_RIGHT,
        "UP" => KeyCode::KEY_UP,
        "DOWN" => KeyCode::KEY_DOWN,
        "TAB" => KeyCode::KEY_TAB,
        "ESC" | "ESCAPE" => KeyCode::KEY_ESC,
        "ENTER" | "RETURN" => KeyCode::KEY_ENTER,
        "SPACE" => KeyCode::KEY_SPACE,
        "BACKSPACE" => KeyCode::KEY_BACKSPACE,
        "DELETE" | "DEL" => KeyCode::KEY_DELETE,
        "HOME" => KeyCode::KEY_HOME,
        "END" => KeyCode::KEY_END,
        "PAGEUP" | "PGUP" => KeyCode::KEY_PAGEUP,
        "PAGEDOWN" | "PGDN" => KeyCode::KEY_PAGEDOWN,
        "EQUAL" | "PLUS" | "=" | "+" => KeyCode::KEY_EQUAL,
        "MINUS" | "-" => KeyCode::KEY_MINUS,
        "LEFTBRACE" | "[" => KeyCode::KEY_LEFTBRACE,
        "RIGHTBRACE" | "]" => KeyCode::KEY_RIGHTBRACE,
        "SLASH" | "/" => KeyCode::KEY_SLASH,
        "0" => KeyCode::KEY_0,
        "1" => KeyCode::KEY_1,
        "2" => KeyCode::KEY_2,
        "3" => KeyCode::KEY_3,
        "4" => KeyCode::KEY_4,
        "5" => KeyCode::KEY_5,
        "6" => KeyCode::KEY_6,
        "7" => KeyCode::KEY_7,
        "8" => KeyCode::KEY_8,
        "9" => KeyCode::KEY_9,
        "A" => KeyCode::KEY_A,
        "B" => KeyCode::KEY_B,
        "C" => KeyCode::KEY_C,
        "D" => KeyCode::KEY_D,
        "E" => KeyCode::KEY_E,
        "F" => KeyCode::KEY_F,
        "G" => KeyCode::KEY_G,
        "H" => KeyCode::KEY_H,
        "I" => KeyCode::KEY_I,
        "J" => KeyCode::KEY_J,
        "K" => KeyCode::KEY_K,
        "L" => KeyCode::KEY_L,
        "M" => KeyCode::KEY_M,
        "N" => KeyCode::KEY_N,
        "O" => KeyCode::KEY_O,
        "P" => KeyCode::KEY_P,
        "Q" => KeyCode::KEY_Q,
        "R" => KeyCode::KEY_R,
        "S" => KeyCode::KEY_S,
        "T" => KeyCode::KEY_T,
        "U" => KeyCode::KEY_U,
        "V" => KeyCode::KEY_V,
        "W" => KeyCode::KEY_W,
        "X" => KeyCode::KEY_X,
        "Y" => KeyCode::KEY_Y,
        "Z" => KeyCode::KEY_Z,
        "F1" => KeyCode::KEY_F1,
        "F2" => KeyCode::KEY_F2,
        "F3" => KeyCode::KEY_F3,
        "F4" => KeyCode::KEY_F4,
        "F5" => KeyCode::KEY_F5,
        "F6" => KeyCode::KEY_F6,
        "F7" => KeyCode::KEY_F7,
        "F8" => KeyCode::KEY_F8,
        "F9" => KeyCode::KEY_F9,
        "F10" => KeyCode::KEY_F10,
        "F11" => KeyCode::KEY_F11,
        "F12" => KeyCode::KEY_F12,
        "VOLUMEUP" => KeyCode::KEY_VOLUMEUP,
        "VOLUMEDOWN" => KeyCode::KEY_VOLUMEDOWN,
        "MUTE" => KeyCode::KEY_MUTE,
        "PLAYPAUSE" => KeyCode::KEY_PLAYPAUSE,
        "NEXTSONG" => KeyCode::KEY_NEXTSONG,
        "PREVIOUSSONG" => KeyCode::KEY_PREVIOUSSONG,
        "BRIGHTNESSUP" => KeyCode::KEY_BRIGHTNESSUP,
        "BRIGHTNESSDOWN" => KeyCode::KEY_BRIGHTNESSDOWN,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_parser_handles_common_aliases() {
        assert_eq!(parse_key("LEFTALT"), Some(KeyCode::KEY_LEFTALT));
        assert_eq!(parse_key("alt"), Some(KeyCode::KEY_LEFTALT));
        assert_eq!(parse_key("KEY_LEFT"), Some(KeyCode::KEY_LEFT));
        assert_eq!(parse_key("super"), Some(KeyCode::KEY_LEFTMETA));
        assert_eq!(parse_key("+"), Some(KeyCode::KEY_EQUAL));
        assert_eq!(parse_key("nonexistent_key"), None);
    }
}
