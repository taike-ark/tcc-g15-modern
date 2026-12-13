//! Hardware backends: real AWCC over native WMI, NVML GPU temperature, and a
//! simulator. No third-party crates.

pub mod nvml;
pub mod probe;
pub mod sim;
pub mod wmi_channel;

pub use nvml::NvmlGpu;
pub use probe::{run as run_probe, ProbeOptions, ProbeReport};
pub use sim::SimulatedChannel;
pub use wmi_channel::{UnavailableChannel, WmiChannel};
