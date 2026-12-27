//! Device-independent multitouch model for silkpad.
//!
//! Everything in this crate is pure computation: no IO, no clocks, no
//! device access. That keeps recognisers deterministic and lets every
//! algorithm be regression-tested by replaying recorded frames.

pub mod config;
pub mod frame;
pub mod geometry;
pub mod gesture;
pub mod palm;
pub mod pointer;
pub mod recording;
pub mod scroll;
pub mod stats;

pub use config::Config;
pub use frame::{Contact, Frame};
pub use geometry::{AxisRange, Geometry};
pub use gesture::{GestureStatus, MouseButton, OutputEvent, Pipeline, ScrollSource};
