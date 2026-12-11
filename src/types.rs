#[derive(Debug, Clone, PartialEq)]
pub struct TelemetrySnapshot {
    pub cpu_percent: f32,
    pub gpu_percent: f32,
    pub gpu_available: bool,
}

pub const VISUALIZER_BAND_COUNT: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct VisualizerSnapshot {
    pub bands: [f32; VISUALIZER_BAND_COUNT],
    pub peaks: [f32; VISUALIZER_BAND_COUNT],
    pub active: bool,
}

impl Default for VisualizerSnapshot {
    fn default() -> Self {
        Self {
            bands: [0.0; VISUALIZER_BAND_COUNT],
            peaks: [0.0; VISUALIZER_BAND_COUNT],
            active: false,
        }
    }
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            cpu_percent: 0.0,
            gpu_percent: 0.0,
            gpu_available: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDeviceKind {
    Playback,
    Recording,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub kind: AudioDeviceKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioState {
    pub master_volume: f32,
    pub is_muted: bool,
    pub playback_devices: Vec<AudioDevice>,
    pub recording_devices: Vec<AudioDevice>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            master_volume: 0.5,
            is_muted: false,
            playback_devices: Vec::new(),
            recording_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenSettings,
    ToggleEditMode,
    SetDisplayMode(crate::config::DisplayMode),
    ReloadConfig,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowStatus {
    pub display_mode: crate::config::DisplayMode,
    pub is_secondary_monitor: bool,
    pub no_activate_enabled: bool,
    pub monitor_name: String,
}
