//! Device-independent multitouch model for silkpad.
//!
//! Everything in this crate is pure computation: no IO, no clocks, no
//! device access. That keeps recognisers deterministic and lets every
//! algorithm be regression-tested by replaying recorded frames.

pub mod frame;
pub mod geometry;
pub mod recording;
pub mod stats;

pub use frame::{Contact, Frame};
pub use geometry::{AxisRange, Geometry};
