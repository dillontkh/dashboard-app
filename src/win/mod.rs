//! Windows platform integrations: audio control, shell launching, PDH/DXGI telemetry, system tray, loopback FFT, and window behavior.

pub mod audio;
pub(crate) mod com;
pub mod launcher;
pub mod telemetry;
pub mod tray;
pub mod visualizer;
pub mod window_ctrl;
