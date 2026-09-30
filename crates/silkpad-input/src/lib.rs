//! evdev multitouch input for silkpad.
//!
//! [`mt::MtState`] is a pure kernel-protocol-B state machine; [`Touchpad`]
//! wires it to a real `/dev/input/event*` node.

pub mod device;
pub mod mt;
pub mod profile;

pub use device::{enumerate, find_default, Candidate, Error, Touchpad};
