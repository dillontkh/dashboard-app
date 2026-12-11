use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ClockFormat {
    H12,
    #[default]
    H24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LauncherKind {
    #[default]
    App,
    Url,
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherItem {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: LauncherKind,
    pub target: String,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default = "default_height")]
    pub height: f32,
    #[serde(default)]
    pub fullscreen: bool,
}

fn default_width() -> f32 {
    1280.0
}

fn default_height() -> f32 {
    360.0
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: default_width(),
            height: default_height(),
            fullscreen: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub clock_format: ClockFormat,
    #[serde(default = "default_true")]
    pub show_seconds: bool,
    #[serde(default)]
    pub launch_at_startup: bool,
    #[serde(default = "default_interval_ms")]
    pub telemetry_interval_ms: u64,
    #[serde(default)]
    pub window: WindowPlacement,
    #[serde(default = "default_launchers")]
    pub launchers: Vec<LauncherItem>,
}

fn default_true() -> bool {
    true
}

fn default_interval_ms() -> u64 {
    1000
}

fn default_launchers() -> Vec<LauncherItem> {
    vec![
        LauncherItem {
            id: "terminal".to_string(),
            label: "Terminal".to_string(),
            kind: LauncherKind::App,
            target: "wt.exe".to_string(),
            args: None,
            badge: Some("TERM".to_string()),
            accent: Some("#38BDF8".to_string()),
        },
        LauncherItem {
            id: "browser".to_string(),
            label: "Browser".to_string(),
            kind: LauncherKind::Url,
            target: "https://google.com".to_string(),
            args: None,
            badge: Some("WEB".to_string()),
            accent: Some("#818CF8".to_string()),
        },
        LauncherItem {
            id: "taskmgr".to_string(),
            label: "Task Mgr".to_string(),
            kind: LauncherKind::App,
            target: "taskmgr.exe".to_string(),
            args: None,
            badge: Some("SYS".to_string()),
            accent: Some("#34D399".to_string()),
        },
        LauncherItem {
            id: "calc".to_string(),
            label: "Calculator".to_string(),
            kind: LauncherKind::App,
            target: "calc.exe".to_string(),
            args: None,
            badge: Some("CALC".to_string()),
            accent: Some("#FBBF24".to_string()),
        },
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            clock_format: ClockFormat::H24,
            show_seconds: true,
            launch_at_startup: false,
            telemetry_interval_ms: default_interval_ms(),
            window: WindowPlacement::default(),
            launchers: default_launchers(),
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("xeneon-dashboard").join("config.toml")
}

pub fn load_or_create_config() -> (AppConfig, PathBuf) {
    let path = config_path();
    if path.exists() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str::<AppConfig>(&raw) {
                return (cfg, path);
            }
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg, &path);
    (cfg, path)
}

pub fn save_config(cfg: &AppConfig, path: &PathBuf) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let content =
        toml::to_string_pretty(cfg).map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(path, content).map_err(|e| format!("Failed to write config: {e}"))?;
    Ok(())
}
