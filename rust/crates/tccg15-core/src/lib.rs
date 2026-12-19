//! TCC-G15 Modern core: pure, allocation-conscious logic with no Win32 or I/O.
//!
//! Layering rule: this crate must never reference Windows APIs, files or
//! threads. Timestamps are passed in from the host, which keeps every
//! behaviour unit-testable and keeps the 1 Hz hot path allocation-free.

pub mod curve;
pub mod devices;
pub mod diagnostics;
pub mod history;
pub mod json;
pub mod model;
pub mod protocol;
pub mod safety;
pub mod session;
pub mod settings;
pub mod time;

pub use model::{ChannelHealth, FailSafeState, FanDescriptor, FanRole, ThermalSnapshot};
pub use protocol::ThermalMode;
