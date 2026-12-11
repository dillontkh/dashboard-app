#[derive(Debug, Clone, PartialEq)]
pub struct TelemetrySnapshot {
    pub cpu_percent: f32,
    pub gpu_percent: f32,
    pub gpu_available: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaInfo {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub status: PlaybackStatus,
    pub album_art_bytes: Option<Vec<u8>>,
    pub position_secs: f64,
    pub duration_secs: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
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
    ShowHide,
    ToggleFullscreen,
    ReloadConfig,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowStatus {
    pub is_fullscreen: bool,
    pub is_secondary_monitor: bool,
    pub no_activate_enabled: bool,
    pub monitor_name: String,
}
