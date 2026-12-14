use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Timelike};
use iced::daemon::Appearance;
use iced::futures::SinkExt;
use iced::{Point, Size, Subscription, Task, Theme, window};
use notify::{EventKind, RecursiveMode, Watcher};
use tokio::sync::Notify;

use crate::config::{
    AppConfig, DashboardLayout, DisplayMode, LauncherItem, LauncherKind, TELEMETRY_INTERVAL_MAX_MS,
    TELEMETRY_INTERVAL_MIN_MS, ThemeMode, ThemeOverrides, parse_config_str, save_config,
};
#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
use crate::screenshot::ScreenshotSession;
use crate::theme;
use crate::types::{AudioState, TelemetrySnapshot, TrayCommand, VisualizerSnapshot, WindowStatus};
use crate::ui::{
    self, BannerTone, ColorField, ColorPickerState, DashboardViewModel, SettingsTab,
    SettingsViewCtx, StatusBannerRef, UiMessage, color_picker,
};
use crate::win;
use crate::win::audio::{AudioController, AudioWatchEvent};
use crate::win::telemetry::TelemetryCollector;
use crate::win::tray::TrayManager;

const PLACEMENT_SAVE_DEBOUNCE: Duration = Duration::from_millis(450);
const VOLUME_POLL_SUPPRESS_WINDOW: Duration = Duration::from_millis(800);

#[derive(Debug, Clone)]
struct StatusBanner {
    tone: BannerTone,
    text: String,
}

#[derive(Debug, Clone)]
#[expect(
    clippy::large_enum_variant,
    reason = "messages are transient owned values; boxing Ui would churn every match site for no measurable gain"
)]
pub enum Message {
    Ui(UiMessage),
    ClockTick(DateTime<Local>),
    TelemetrySampled(TelemetrySnapshot),
    VisualizerSampled(VisualizerSnapshot),
    AudioUpdated(AudioState),
    FlushPlacementSave,
    /// Frame tick while launcher cards are sliding in settings (see `subscription`).
    LauncherDragTick,
    TrayPoll,
    WindowEvent(window::Id, window::Event),
    WindowOpened,
    WindowBehaviorSynced(WindowStatus),
    ConfigFileChanged,
    CommandCompleted(Result<Option<String>, String>),
    AudioDeviceSwitched(Result<AudioState, String>),
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    ScreenshotReady,
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    ScreenshotCaptured(window::Screenshot),
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    ScreenshotSaved(Result<(), String>),
}

pub struct DashboardApp {
    config: AppConfig,
    draft_config: AppConfig,
    config_path: PathBuf,
    config_path_str: String,
    /// Content hash of the config bytes this process last wrote (or loaded),
    /// so the file watcher can tell its own writes from external edits.
    last_saved_hash: Option<u64>,
    /// Last placement-save error already bannered/logged (transition throttle).
    last_placement_error: Option<String>,
    pending_placement_save: Option<Instant>,
    last_volume_interaction: Option<Instant>,
    telemetry_collector: Arc<Mutex<TelemetryCollector>>,
    telemetry: TelemetrySnapshot,
    telemetry_caches: ui::telemetry::TelemetryCaches,
    visualizer: VisualizerSnapshot,
    visualizer_device_gen: Arc<AtomicU64>,
    audio_ctrl: AudioController,
    audio: AudioState,
    tray: Option<TrayManager>,
    dashboard_id: window::Id,
    settings_id: Option<window::Id>,
    dashboard_size: Size,
    window_status: WindowStatus,
    display_mode: DisplayMode,
    edit_mode: bool,
    settings_tab: SettingsTab,
    /// Launcher ids whose settings card is expanded. Cards start collapsed; this is
    /// UI-only state and is not persisted.
    expanded_launcher_ids: HashSet<String>,
    /// True while a launcher card is being dragged in settings. The window only redraws
    /// on events, so this keeps a frame tick running for the push/slide animation.
    launcher_drag_active: bool,
    /// Keeps the tick running briefly after a drop so the final glide can finish.
    launcher_anim_until: Option<Instant>,
    interval_input: String,
    /// Appearance-tab picker state (which mode/field + current HSV). UI-only.
    color_picker: ColorPickerState,
    /// Text being typed into the picker's hex box, exactly as typed. `None`
    /// while the box just shows the selected color's canonical hex. UI-only.
    color_hex_input: Option<String>,
    /// Measured (top, bottom) bounds of the color section in un-scrolled
    /// layout space, probed from the layout each frame; shared with the probe
    /// canvas.
    color_section_bounds: Arc<Mutex<Option<(f32, f32)>>>,
    /// Latest Appearance-tab scroll info: (scroll offset, viewport top).
    color_scroll: Option<(f32, f32)>,
    advanced_colors_open: bool,
    status_banner: Option<StatusBanner>,
    now: DateTime<Local>,
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    screenshot_session: Option<ScreenshotSession>,
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    screenshot_failed_flag: Option<Arc<AtomicBool>>,
}

fn app_window_icon() -> Option<window::Icon> {
    window::icon::from_rgba(win::tray::generate_tray_icon_rgba(), 32, 32).ok()
}

fn dashboard_window_settings(cfg: &AppConfig) -> window::Settings {
    let position = match (cfg.window.x, cfg.window.y) {
        (Some(x), Some(y)) => window::Position::Specific(Point::new(x as f32, y as f32)),
        _ => window::Position::Default,
    };

    window::Settings {
        size: Size::new(cfg.window.width.max(720.0), cfg.window.height.max(280.0)),
        position,
        min_size: Some(Size::new(720.0, 280.0)),
        icon: app_window_icon(),
        // Transparent surface so the DWM acrylic backdrop (frosted glass) shows through.
        // When frosted glass is disabled, the program style paints an opaque background.
        transparent: true,
        ..window::Settings::default()
    }
}

fn settings_window_settings(cfg: &AppConfig) -> window::Settings {
    let w = cfg.settings_window.width.max(940.0);
    let h = cfg.settings_window.height.max(500.0);

    let position = match (cfg.settings_window.x, cfg.settings_window.y) {
        (Some(x), Some(y)) => window::Position::Specific(Point::new(x as f32, y as f32)),
        _ => match win::window_ctrl::primary_monitor_centered_position(w, h) {
            Some((x, y)) => window::Position::Specific(Point::new(x, y)),
            None => window::Position::Centered,
        },
    };

    window::Settings {
        size: Size::new(w, h),
        position,
        min_size: Some(Size::new(680.0, 500.0)),
        icon: app_window_icon(),
        ..window::Settings::default()
    }
}

fn iced_mode_for_display_mode(mode: DisplayMode) -> window::Mode {
    match mode {
        DisplayMode::Windowed => window::Mode::Windowed,
        DisplayMode::Borderless | DisplayMode::Fullscreen => window::Mode::Fullscreen,
    }
}

impl DashboardApp {
    pub fn new(
        mut config: AppConfig,
        config_path: PathBuf,
        startup_warning: Option<String>,
        last_saved_hash: Option<u64>,
    ) -> (Self, Task<Message>) {
        let startup_enabled = win::window_ctrl::is_startup_enabled();
        config.launch_at_startup = startup_enabled;
        config.layout.normalize();
        let draft_config = config.clone();
        let interval_input = config.telemetry_interval_ms.to_string();
        let display_mode = config.window.display_mode;
        let color_picker = ColorPickerState {
            mode: config.theme_mode,
            field: ColorField::Accent,
            hue: 0.0,
            sat: 0.0,
            val: 0.0,
            sticky_offset: 0.0,
        };
        let initial_size = Size::new(
            config.window.width.max(720.0),
            config.window.height.max(280.0),
        );

        let (dashboard_id, open_task) = window::open(dashboard_window_settings(&config));

        let (tray, tray_warning) = match TrayManager::new() {
            Ok(manager) => {
                manager.update_display_mode(display_mode);
                (Some(manager), None)
            }
            Err(err) => {
                crate::app_log::log_line(&format!("tray initialization failed: {err}"));
                (None, Some(format!("Tray unavailable: {err}")))
            }
        };

        let banner_text = match (startup_warning, tray_warning) {
            (Some(startup), Some(tray)) => Some(format!("{startup} {tray}")),
            (Some(startup), None) => Some(startup),
            (None, tray) => tray,
        };
        let status_banner = banner_text.map(|text| StatusBanner {
            tone: BannerTone::Error,
            text,
        });

        let window_status = WindowStatus {
            display_mode,
            ..WindowStatus::default()
        };

        let mut app = Self {
            config,
            draft_config,
            config_path_str: config_path.to_string_lossy().into_owned(),
            config_path,
            last_saved_hash,
            last_placement_error: None,
            pending_placement_save: None,
            last_volume_interaction: None,
            telemetry_collector: Arc::new(Mutex::new(TelemetryCollector::new())),
            telemetry: TelemetrySnapshot::default(),
            telemetry_caches: ui::telemetry::TelemetryCaches::default(),
            visualizer: VisualizerSnapshot::default(),
            visualizer_device_gen: Arc::new(AtomicU64::new(0)),
            audio_ctrl: AudioController::new(),
            audio: AudioState::default(),
            tray,
            dashboard_id,
            settings_id: None,
            dashboard_size: initial_size,
            window_status,
            display_mode,
            edit_mode: false,
            settings_tab: SettingsTab::default(),
            expanded_launcher_ids: HashSet::new(),
            launcher_drag_active: false,
            launcher_anim_until: None,
            interval_input,
            color_picker,
            color_hex_input: None,
            color_section_bounds: Arc::new(Mutex::new(None)),
            color_scroll: None,
            advanced_colors_open: false,
            status_banner,
            now: Local::now(),
            #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
            screenshot_session: None,
            #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
            screenshot_failed_flag: None,
        };

        // No initial audio fetch task: `audio_watch_stream` fetches the
        // initial state itself before subscribing to events.
        let initial_tasks = Task::batch([
            open_task.map(|_| Message::WindowOpened),
            app.spawn_initial_telemetry(),
        ]);

        // Sync the picker to the effective accent color (needs draft_config,
        // hence after the struct is built).
        app.sync_color_picker();

        (app, initial_tasks)
    }

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    pub fn new_screenshot(
        mut config: AppConfig,
        config_path: PathBuf,
        out_dir: PathBuf,
        failed_flag: Arc<AtomicBool>,
    ) -> (Self, Task<Message>) {
        config.launch_at_startup = false;
        config.layout.normalize();
        let draft_config = config.clone();
        let interval_input = config.telemetry_interval_ms.to_string();
        let display_mode = config.window.display_mode;
        let color_picker = ColorPickerState {
            mode: config.theme_mode,
            field: ColorField::Accent,
            hue: 0.0,
            sat: 0.0,
            val: 0.0,
            sticky_offset: 0.0,
        };
        let initial_size = Size::new(
            config.window.width.max(720.0),
            config.window.height.max(280.0),
        );

        let (settings_id, open_task) = window::open(settings_window_settings(&config));
        let window_status = WindowStatus {
            display_mode,
            monitor_name: String::from("CORSAIR XENEON EDGE"),
            ..WindowStatus::default()
        };

        let mut app = Self {
            config,
            draft_config,
            config_path_str: config_path.to_string_lossy().into_owned(),
            config_path,
            last_saved_hash: None,
            last_placement_error: None,
            pending_placement_save: None,
            last_volume_interaction: None,
            telemetry_collector: Arc::new(Mutex::new(TelemetryCollector::new())),
            telemetry: TelemetrySnapshot::default(),
            telemetry_caches: ui::telemetry::TelemetryCaches::default(),
            visualizer: VisualizerSnapshot::default(),
            visualizer_device_gen: Arc::new(AtomicU64::new(0)),
            audio_ctrl: AudioController::new(),
            audio: AudioState::default(),
            tray: None,
            dashboard_id: window::Id::unique(),
            settings_id: Some(settings_id),
            dashboard_size: initial_size,
            window_status,
            display_mode,
            edit_mode: false,
            settings_tab: SettingsTab::default(),
            expanded_launcher_ids: HashSet::new(),
            launcher_drag_active: false,
            launcher_anim_until: None,
            interval_input,
            color_picker,
            color_hex_input: None,
            color_section_bounds: Arc::new(Mutex::new(None)),
            color_scroll: None,
            advanced_colors_open: false,
            status_banner: None,
            now: Local::now(),
            screenshot_session: Some(ScreenshotSession::new(out_dir)),
            screenshot_failed_flag: Some(failed_flag),
        };
        app.sync_color_picker();

        (app, open_task.map(|_| Message::WindowOpened))
    }

    fn is_screenshot_mode(&self) -> bool {
        #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
        {
            self.screenshot_session.is_some()
        }
        #[cfg(not(any(debug_assertions, feature = "screenshot-harness")))]
        {
            false
        }
    }

    pub fn has_unsaved_changes(&self) -> bool {
        has_unsaved_settings(&self.config, &self.draft_config, &self.interval_input)
    }

    pub fn title(&self, id: window::Id) -> String {
        if Some(id) == self.settings_id {
            String::from("Xeneon Dashboard — Settings")
        } else {
            String::from("Xeneon Dashboard")
        }
    }

    pub fn theme(&self, _id: window::Id) -> Theme {
        theme::app_theme(self.draft_config.theme_mode, &self.draft_config.theme)
    }

    /// Program-wide renderer style. With frosted glass enabled the window background is
    /// cleared to transparent so the desktop (wallpaper) shows through the gaps;
    /// otherwise it paints an opaque background.
    pub fn program_appearance(&self, _theme: &Theme) -> Appearance {
        let p = theme::resolve(self.draft_config.theme_mode, &self.draft_config.theme);
        let transparent = self.draft_config.frosted_glass;
        Appearance {
            background_color: if transparent {
                iced::Color::TRANSPARENT
            } else {
                p.bg_canvas
            },
            text_color: p.text_primary,
        }
    }

    pub fn view(&self, id: window::Id) -> iced::Element<'_, Message> {
        if Some(id) == self.settings_id {
            return ui::view_settings(SettingsViewCtx {
                draft: &self.draft_config,
                window_status: &self.window_status,
                edit_mode: self.edit_mode,
                has_unsaved: self.has_unsaved_changes(),
                active_tab: self.settings_tab,
                expanded_launcher_ids: &self.expanded_launcher_ids,
                interval_input: &self.interval_input,
                color_picker: &self.color_picker,
                color_hex_input: self.color_hex_input.as_deref(),
                color_section_bounds: Arc::clone(&self.color_section_bounds),
                advanced_colors_open: self.advanced_colors_open,
                config_path_str: &self.config_path_str,
                status_banner: self.status_banner.as_ref().map(|b| StatusBannerRef {
                    tone: b.tone,
                    text: &b.text,
                }),
            })
            .map(Message::Ui);
        }

        let vm = DashboardViewModel {
            config: &self.draft_config,
            telemetry: &self.telemetry,
            telemetry_caches: &self.telemetry_caches,
            visualizer: &self.visualizer,
            audio: &self.audio,
            window_size: self.dashboard_size,
            edit_mode: self.edit_mode,
            now: self.now,
        };

        ui::view_dashboard(vm).map(Message::Ui)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.is_screenshot_mode() {
            return iced::window::events().map(|(id, event)| Message::WindowEvent(id, event));
        }

        let telemetry_ms = self
            .draft_config
            .telemetry_interval_ms
            .clamp(TELEMETRY_INTERVAL_MIN_MS, TELEMETRY_INTERVAL_MAX_MS);

        let mut subs = vec![
            Subscription::run(clock_minute_stream),
            Subscription::run_with_id(
                ("telemetry", telemetry_ms),
                telemetry_watch_stream(telemetry_ms, Arc::clone(&self.telemetry_collector)),
            ),
            Subscription::run_with_id(
                "audio-visualizer",
                visualizer_stream(Arc::clone(&self.visualizer_device_gen)),
            ),
            Subscription::run(audio_watch_stream),
            iced::window::events().map(|(id, event)| Message::WindowEvent(id, event)),
            Subscription::run_with_id(
                ("config-watcher", self.config_path.clone()),
                config_watcher_stream(self.config_path.clone()),
            ),
        ];

        if let Some(tray) = &self.tray {
            subs.push(Subscription::run_with_id(
                "tray-events",
                tray_event_stream(tray.notifier()),
            ));
        }

        if self.pending_placement_save.is_some() {
            subs.push(
                iced::time::every(Duration::from_millis(250)).map(|_| Message::FlushPlacementSave),
            );
        }

        if self.launcher_drag_active
            || self
                .launcher_anim_until
                .is_some_and(|until| Instant::now() < until)
        {
            subs.push(
                iced::time::every(Duration::from_millis(16)).map(|_| Message::LauncherDragTick),
            );
        }

        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Ui(ui_msg) => self.handle_ui_message(ui_msg),

            Message::ClockTick(now) => {
                self.now = now;
                Task::none()
            }

            Message::TelemetrySampled(snapshot) => {
                self.telemetry = snapshot;
                self.telemetry_caches.clear();
                Task::none()
            }

            Message::VisualizerSampled(snapshot) => {
                self.visualizer = snapshot;
                Task::none()
            }

            Message::AudioUpdated(mut audio) => {
                if audio.playback_devices != self.audio.playback_devices {
                    self.visualizer_device_gen.fetch_add(1, Ordering::Relaxed);
                    self.audio_ctrl.invalidate_cache();
                }
                if let Some(last_vol) = self.last_volume_interaction {
                    if last_vol.elapsed() < VOLUME_POLL_SUPPRESS_WINDOW {
                        audio.master_volume = self.audio.master_volume;
                        audio.is_muted = self.audio.is_muted;
                    } else {
                        self.last_volume_interaction = None;
                    }
                }
                self.audio = audio;
                Task::none()
            }

            Message::LauncherDragTick => {
                // Only purpose is a redraw; stop once the drop glide has had time to land.
                if !self.launcher_drag_active
                    && self
                        .launcher_anim_until
                        .is_some_and(|until| Instant::now() >= until)
                {
                    self.launcher_anim_until = None;
                }
                Task::none()
            }

            Message::FlushPlacementSave => {
                if let Some(dirty_since) = self.pending_placement_save {
                    if dirty_since.elapsed() >= PLACEMENT_SAVE_DEBOUNCE {
                        self.pending_placement_save = None;
                        self.save_window_placement_to_disk();
                    }
                }
                Task::none()
            }

            Message::TrayPoll => self.poll_tray_commands(),

            Message::WindowEvent(id, event) => self.handle_window_event(id, &event),

            Message::WindowOpened => Task::none(),

            Message::WindowBehaviorSynced(status) => {
                self.window_status = status;
                Task::none()
            }

            Message::ConfigFileChanged => {
                self.reload_config_from_disk("Reloaded config.toml from disk", false)
            }

            Message::CommandCompleted(result) => {
                match result {
                    Ok(Some(msg)) => {
                        self.status_banner = Some(StatusBanner {
                            tone: BannerTone::Success,
                            text: msg,
                        });
                    }
                    Ok(None) => {}
                    Err(err) => {
                        self.status_banner = Some(StatusBanner {
                            tone: BannerTone::Error,
                            text: err,
                        });
                    }
                }
                Task::none()
            }

            Message::AudioDeviceSwitched(result) => {
                self.audio_ctrl.invalidate_cache();
                self.visualizer_device_gen.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(state) => self.audio = state,
                    Err(err) => {
                        self.status_banner = Some(StatusBanner {
                            tone: BannerTone::Error,
                            text: err,
                        });
                    }
                }
                Task::none()
            }

            #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
            Message::ScreenshotReady => {
                if let Some(settings_id) = self.settings_id {
                    window::screenshot(settings_id).map(Message::ScreenshotCaptured)
                } else {
                    iced::exit()
                }
            }

            #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
            Message::ScreenshotCaptured(shot) => self.handle_screenshot_captured(&shot),

            #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
            Message::ScreenshotSaved(result) => self.handle_screenshot_saved(result),
        }
    }

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    fn apply_screenshot_step(&mut self) -> Task<Message> {
        let Some(session) = self.screenshot_session.as_ref() else {
            return Task::none();
        };
        let Some(&(_, tab, mode, expand_first)) = ScreenshotSession::STEPS.get(session.step) else {
            return iced::exit();
        };
        self.settings_tab = tab;
        self.draft_config.theme_mode = mode;
        self.color_picker.mode = mode;
        self.sync_color_picker();
        self.expanded_launcher_ids.clear();
        if expand_first {
            if let Some(first) = self.draft_config.launchers.first() {
                self.expanded_launcher_ids.insert(first.id.clone());
            }
        }
        let titlebar = self.sync_settings_titlebar_task();
        let wait = Task::perform(
            async {
                tokio::time::sleep(Duration::from_millis(90)).await;
            },
            |()| Message::ScreenshotReady,
        );
        Task::batch([titlebar, wait])
    }

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    fn handle_screenshot_captured(&mut self, shot: &window::Screenshot) -> Task<Message> {
        let Some(session) = self.screenshot_session.as_ref() else {
            return Task::none();
        };
        let Some(&(name, _, _, _)) = ScreenshotSession::STEPS.get(session.step) else {
            return iced::exit();
        };
        let path = session.out_dir.join(format!("{name}.png"));
        let width = shot.size.width;
        let height = shot.size.height;
        let bytes = shot.bytes.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    crate::screenshot::save_rgba_png(&path, width, height, &bytes).map_err(|err| {
                        format!("screenshot save failed for {}: {err}", path.display())
                    })
                })
                .await
                .map_err(|err| format!("screenshot save task failed: {err}"))?
            },
            Message::ScreenshotSaved,
        )
    }

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    fn handle_screenshot_saved(&mut self, result: Result<(), String>) -> Task<Message> {
        let Some(session) = self.screenshot_session.as_mut() else {
            return Task::none();
        };
        if let Err(err) = result {
            crate::app_log::log_line(&err);
            session.had_error = true;
            if let Some(flag) = &self.screenshot_failed_flag {
                flag.store(true, Ordering::Release);
            }
        }
        session.step += 1;
        if session.step >= ScreenshotSession::STEPS.len() {
            iced::exit()
        } else {
            self.apply_screenshot_step()
        }
    }

    fn handle_ui_message(&mut self, msg: UiMessage) -> Task<Message> {
        match msg {
            UiMessage::SetDisplayMode(mode) => self.apply_display_mode(mode),

            UiMessage::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                Task::none()
            }

            UiMessage::ReloadConfig => {
                self.reload_config_from_disk("Config reloaded from disk", true)
            }

            UiMessage::OpenConfigFolder => {
                let dir = self
                    .config_path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            std::process::Command::new("explorer.exe")
                                .arg(&dir)
                                .spawn()
                                .map(|_| None)
                                .map_err(|e| {
                                    let msg = format!("Could not open {}: {e}", dir.display());
                                    crate::app_log::log_line(&msg);
                                    msg
                                })
                        })
                        .await
                        .map_err(|e| format!("Open folder task failed: {e}"))?
                    },
                    Message::CommandCompleted,
                )
            }

            UiMessage::VolumeChanged(level) => {
                let clamped = level.clamp(0.0, 1.0);
                self.audio.master_volume = clamped;
                self.last_volume_interaction = Some(Instant::now());
                self.audio_ctrl.set_volume(clamped);
                Task::none()
            }

            UiMessage::VolumeDragEnded => {
                self.last_volume_interaction = Some(Instant::now());
                self.audio_ctrl.set_volume(self.audio.master_volume);
                Task::none()
            }

            UiMessage::ToggleMute => {
                let next_muted = !self.audio.is_muted;
                self.audio.is_muted = next_muted;
                self.last_volume_interaction = Some(Instant::now());
                self.audio_ctrl.set_mute(next_muted);
                Task::none()
            }

            UiMessage::SelectPlaybackDevice(id) => Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        win::audio::set_default_audio_device(&id)?;
                        Ok(win::audio::get_audio_state())
                    })
                    .await
                    .map_err(|e| format!("Audio switch task failed: {e}"))?
                },
                Message::AudioDeviceSwitched,
            ),

            UiMessage::LaunchItem(id) => {
                let Some(item) = find_launcher_by_id(&self.draft_config.launchers, &id).cloned()
                else {
                    self.status_banner = Some(StatusBanner {
                        tone: BannerTone::Error,
                        text: format!("Launcher '{id}' not found"),
                    });
                    return Task::none();
                };
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || win::launcher::execute_launcher(&item))
                            .await
                            .map_err(|e| format!("Launcher task failed: {e}"))?
                            .map(|()| None)
                    },
                    Message::CommandCompleted,
                )
            }

            UiMessage::MoveWidget(kind, dir) => {
                self.draft_config.layout.move_widget(kind, dir);
                self.status_banner = None;
                Task::none()
            }

            UiMessage::DropWidget { kind, target } => {
                self.draft_config.layout.drop_widget(kind, target);
                self.status_banner = None;
                Task::none()
            }

            UiMessage::ResizeColumns { left_col, delta_px } => {
                let sum_weights: f32 = self.draft_config.layout.column_weights.iter().sum();
                let usable_w = (self.dashboard_size.width - 40.0).max(200.0);
                let delta_weight = delta_px * (sum_weights / usable_w);
                self.draft_config
                    .layout
                    .resize_columns(left_col, delta_weight);
                Task::none()
            }

            UiMessage::ResizeRows {
                col,
                top_row,
                delta_px,
            } => {
                let row_sum: f32 = self
                    .draft_config
                    .layout
                    .widgets
                    .iter()
                    .filter(|w| w.column == col)
                    .map(|w| w.height_weight)
                    .sum();
                let usable_h = (self.dashboard_size.height - 40.0).max(160.0);
                let delta_weight = delta_px * (row_sum / usable_h);
                self.draft_config
                    .layout
                    .resize_rows(col, top_row, delta_weight);
                Task::none()
            }

            UiMessage::ResetColumnSizes => {
                self.draft_config.layout.equalize_all_columns();
                self.config.layout = self.draft_config.layout.clone();
                self.save_window_placement_to_disk();
                Task::none()
            }

            UiMessage::ResetRowSizes(col) => {
                self.draft_config.layout.equalize_column_rows(col);
                self.config.layout = self.draft_config.layout.clone();
                self.save_window_placement_to_disk();
                Task::none()
            }

            UiMessage::CommitLayoutResize => {
                self.config.layout = self.draft_config.layout.clone();
                self.save_window_placement_to_disk();
                Task::none()
            }

            UiMessage::ResetLayout => {
                self.draft_config.layout = DashboardLayout::default();
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Info,
                    text: "Default layout applied".to_string(),
                });
                Task::none()
            }

            UiMessage::SwitchSettingsTab(tab) => {
                self.settings_tab = tab;
                Task::none()
            }

            UiMessage::SelectAppearanceMode(mode) => {
                self.color_picker.mode = mode;
                self.sync_color_picker();
                Task::none()
            }

            UiMessage::SelectAppearanceField(field) => {
                self.color_picker.field = field;
                self.sync_color_picker();
                Task::none()
            }

            UiMessage::ColorPickedHue(h) => {
                self.color_picker.hue = h;
                // A hue drag on a gray/black color is invisible; jump to a
                // fully-saturated version so the ring always does something.
                if self.color_picker.sat < 0.02 {
                    self.color_picker.sat = 1.0;
                    self.color_picker.val = 1.0;
                }
                self.apply_color_picker();
                Task::none()
            }

            UiMessage::ColorPickedSv { s, v } => {
                self.color_picker.sat = s;
                self.color_picker.val = v;
                self.apply_color_picker();
                Task::none()
            }

            UiMessage::ColorHexTyped(raw) => {
                self.color_hex_input = Some(raw.clone());
                // Live-preview complete codes only: a `#RGB` shorthand is
                // indistinguishable from the first half of a longer code, so
                // it waits for Enter (`ColorHexSubmitted`).
                if let Some(color) = theme::parse_full_hex_color(&raw) {
                    self.apply_hex_color(color);
                }
                Task::none()
            }

            UiMessage::ColorHexSubmitted => {
                let typed = self.color_hex_input.take();
                if let Some(color) = typed.as_deref().and_then(theme::parse_hex_color) {
                    self.apply_hex_color(color);
                }
                // Either way the box goes back to the canonical code of the
                // color now in effect; an unparsable entry is simply dropped.
                Task::none()
            }

            UiMessage::ClearAppearanceField => {
                self.clear_color_field();
                Task::none()
            }

            UiMessage::ResetAppearanceMode => {
                let mode = self.color_picker.mode;
                match mode {
                    ThemeMode::Dark => self.draft_config.theme.dark = None,
                    ThemeMode::Light => self.draft_config.theme.light = None,
                }
                self.sync_color_picker();
                Task::none()
            }

            UiMessage::ToggleAdvancedColors => {
                self.advanced_colors_open = !self.advanced_colors_open;
                Task::none()
            }

            UiMessage::SelectAccentPreset(hex) => {
                self.color_picker.field = ColorField::Accent;
                if let Some(color) = theme::parse_hex_color(hex) {
                    self.apply_hex_color(color);
                }
                self.color_hex_input = None;
                Task::none()
            }

            UiMessage::ColorAreaScrolled {
                scroll_y,
                viewport_top,
            } => {
                self.color_scroll = Some((scroll_y, viewport_top));
                self.update_color_picker_offset();
                Task::none()
            }

            UiMessage::SetThemeMode(mode) => {
                self.draft_config.theme_mode = mode;
                self.telemetry_caches.clear();
                self.status_banner = None;
                // Re-sync frosted glass so the acrylic tint / dark-mode backdrop follows the theme.
                Task::batch([
                    frosted_glass_task(self.dashboard_id, &self.draft_config),
                    self.sync_settings_titlebar_task(),
                ])
            }

            UiMessage::SetFrostedGlass(enabled) => {
                self.draft_config.frosted_glass = enabled;
                self.status_banner = None;
                frosted_glass_task(self.dashboard_id, &self.draft_config)
            }

            UiMessage::SetBackgroundTransparency(t) => {
                self.draft_config.background_transparency = t.clamp(0.0, 1.0);
                Task::none()
            }

            UiMessage::SetCardTransparency(t) => {
                self.draft_config.card_transparency = t.clamp(0.0, 1.0);
                Task::none()
            }

            UiMessage::SetClockFormat(fmt) => {
                self.draft_config.clock_format = fmt;
                self.status_banner = None;
                Task::none()
            }

            UiMessage::ToggleLaunchAtStartup(enabled) => {
                self.draft_config.launch_at_startup = enabled;
                self.status_banner = None;
                Task::none()
            }

            UiMessage::SetTelemetryIntervalInput(raw) => {
                self.interval_input = raw.chars().filter(char::is_ascii_digit).take(5).collect();
                if let Ok(parsed) = self.interval_input.parse::<u64>() {
                    if parsed >= 250 {
                        self.draft_config.telemetry_interval_ms =
                            parsed.clamp(TELEMETRY_INTERVAL_MIN_MS, TELEMETRY_INTERVAL_MAX_MS);
                    }
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::AddLauncher => {
                let id = next_launcher_id(&self.draft_config.launchers);
                // A brand-new card opens expanded so it can be edited right away.
                self.expanded_launcher_ids.insert(id.clone());
                self.draft_config.launchers.push(LauncherItem {
                    id,
                    label: String::from("New Action"),
                    kind: LauncherKind::App,
                    target: String::new(),
                    args: None,
                    badge: None,
                    accent: Some(String::from("#3B82F6")),
                });
                self.status_banner = None;
                Task::none()
            }

            UiMessage::RemoveLauncher(idx) => {
                if idx < self.draft_config.launchers.len() {
                    let removed = self.draft_config.launchers.remove(idx);
                    self.expanded_launcher_ids.remove(&removed.id);
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::DropLauncher { from, to } => {
                let len = self.draft_config.launchers.len();
                if from < len && to < len {
                    let item = self.draft_config.launchers.remove(from);
                    self.draft_config.launchers.insert(to, item);
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::ToggleLauncherExpanded(idx) => {
                if let Some(item) = self.draft_config.launchers.get(idx) {
                    let id = item.id.clone();
                    if !self.expanded_launcher_ids.remove(&id) {
                        self.expanded_launcher_ids.insert(id);
                    }
                }
                Task::none()
            }

            UiMessage::LauncherDragActive(active) => {
                self.launcher_drag_active = active;
                if active {
                    self.launcher_anim_until = None;
                } else {
                    self.launcher_anim_until =
                        Some(Instant::now() + ui::launcher_list::SETTLE_TICK);
                }
                Task::none()
            }

            UiMessage::LauncherListScrollTo(offset) => {
                iced::widget::scrollable::scroll_to::<Message>(
                    ui::launcher_list::scrollable_id(),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
                )
                .map(|_| Message::LauncherDragTick)
            }

            UiMessage::UpdateLauncherLabel(idx, val) => {
                if let Some(item) = self.draft_config.launchers.get_mut(idx) {
                    item.label = val;
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::UpdateLauncherKind(idx, kind) => {
                if let Some(item) = self.draft_config.launchers.get_mut(idx) {
                    item.kind = kind;
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::UpdateLauncherTarget(idx, val) => {
                if let Some(item) = self.draft_config.launchers.get_mut(idx) {
                    item.target = val;
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::UpdateLauncherArgs(idx, val) => {
                if let Some(item) = self.draft_config.launchers.get_mut(idx) {
                    item.args = if val.is_empty() { None } else { Some(val) };
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::UpdateLauncherAccent(idx, val) => {
                if let Some(item) = self.draft_config.launchers.get_mut(idx) {
                    item.accent = if val.is_empty() { None } else { Some(val) };
                }
                self.status_banner = None;
                Task::none()
            }

            UiMessage::RevertSettings => self
                .revert_draft()
                .chain(frosted_glass_task(self.dashboard_id, &self.config))
                .chain(self.sync_settings_titlebar_task()),

            UiMessage::SaveSettings => {
                self.save_settings();
                Task::none()
            }
        }
    }

    fn handle_window_event(&mut self, id: window::Id, event: &window::Event) -> Task<Message> {
        if Some(id) == self.settings_id {
            match *event {
                window::Event::Opened { .. } =>
                {
                    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
                    if self.screenshot_session.is_some() {
                        return self.apply_screenshot_step();
                    }
                }
                window::Event::Moved(pos) => {
                    if !self.is_screenshot_mode() {
                        self.config.settings_window.x = Some(pos.x.round() as i32);
                        self.config.settings_window.y = Some(pos.y.round() as i32);
                        self.draft_config.settings_window = self.config.settings_window.clone();
                        self.pending_placement_save = Some(Instant::now());
                    }
                }
                window::Event::Resized(size) => {
                    if !self.is_screenshot_mode() {
                        self.config.settings_window.width = size.width.max(680.0);
                        self.config.settings_window.height = size.height.max(500.0);
                        self.draft_config.settings_window = self.config.settings_window.clone();
                        self.pending_placement_save = Some(Instant::now());
                    }
                }
                window::Event::Closed => {
                    self.settings_id = None;
                    // A drag can't outlive its window; make sure its tick stops too.
                    self.launcher_drag_active = false;
                    self.launcher_anim_until = None;
                    // A reopened window builds its scrollable from scratch, at
                    // the top of the page: forget where the picker was pinned
                    // and anything half-typed into the hex box.
                    self.color_picker.sticky_offset = 0.0;
                    self.color_scroll = None;
                    self.color_hex_input = None;
                    if self.is_screenshot_mode() {
                        self.pending_placement_save = None;
                        return iced::exit();
                    }
                    if self.pending_placement_save.take().is_some() {
                        self.save_window_placement_to_disk();
                    }
                }
                _ => {}
            }
            return Task::none();
        }

        if id != self.dashboard_id {
            return Task::none();
        }

        match *event {
            window::Event::Opened { size, .. } => {
                self.dashboard_size = size;
                let sync_task = sync_window_task(id, self.display_mode)
                    .chain(frosted_glass_task(id, &self.draft_config));
                let iced_mode = iced_mode_for_display_mode(self.display_mode);
                if iced_mode == window::Mode::Windowed {
                    sync_task
                } else {
                    window::change_mode(id, iced_mode).chain(sync_task)
                }
            }

            window::Event::Moved(pos) => {
                if self.display_mode == DisplayMode::Windowed {
                    self.config.window.x = Some(pos.x.round() as i32);
                    self.config.window.y = Some(pos.y.round() as i32);
                    self.draft_config.window = self.config.window.clone();
                    self.pending_placement_save = Some(Instant::now());
                }
                sync_window_task(id, self.display_mode)
            }

            window::Event::Resized(size) => {
                self.dashboard_size = size;
                if self.display_mode == DisplayMode::Windowed {
                    self.config.window.width = size.width.max(720.0);
                    self.config.window.height = size.height.max(280.0);
                    self.draft_config.window = self.config.window.clone();
                    self.pending_placement_save = Some(Instant::now());
                }
                sync_window_task(id, self.display_mode)
            }

            window::Event::Unfocused => {
                if self.display_mode == DisplayMode::Windowed {
                    Task::none()
                } else {
                    maintain_display_task(id, self.display_mode)
                }
            }

            window::Event::Closed => {
                if self.pending_placement_save.take().is_some() {
                    self.save_window_placement_to_disk();
                }
                iced::exit()
            }

            _ => Task::none(),
        }
    }

    fn poll_tray_commands(&mut self) -> Task<Message> {
        let Some(tray) = &self.tray else {
            return Task::none();
        };
        let cmds = tray.poll_commands();
        if cmds.is_empty() {
            return Task::none();
        }

        let mut tasks = Vec::new();
        for cmd in cmds {
            match cmd {
                TrayCommand::OpenSettings => {
                    tasks.push(self.open_or_focus_settings());
                }
                TrayCommand::ToggleEditMode => {
                    self.edit_mode = !self.edit_mode;
                }
                TrayCommand::SetDisplayMode(mode) => {
                    tasks.push(self.apply_display_mode(mode));
                }
                TrayCommand::ReloadConfig => {
                    tasks.push(self.reload_config_from_disk("Config reloaded from tray", true));
                }
                TrayCommand::Quit => {
                    if self.pending_placement_save.take().is_some() {
                        self.save_window_placement_to_disk();
                    }
                    return iced::exit();
                }
            }
        }

        Task::batch(tasks)
    }

    /// Re-reads the picker's HSV from the effective color of the selected
    /// mode/field. Hue is preserved when the color carries none (gray/black).
    /// The hex box follows suit: it shows that color's canonical code again.
    fn sync_color_picker(&mut self) {
        let cp = self.color_picker;
        let p = theme::resolve(cp.mode, &self.draft_config.theme);
        self.color_picker.follow_color(cp.field.read_effective(&p));
        self.color_hex_input = None;
    }

    /// Writes the picker's current HSV back into the draft config override for
    /// the selected mode/field, as a `#RRGGBB` string. The picker owns the
    /// color from here on, so any half-typed hex text is dropped.
    fn apply_color_picker(&mut self) {
        let cp = self.color_picker;
        let color = theme::hsv_to_rgb(cp.hue, cp.sat, cp.val);
        self.set_color_override(theme::color_to_hex(color));
        self.color_hex_input = None;
    }

    /// Applies a color typed into the hex box to the selected mode/field and
    /// moves the picker's thumbs onto it. Alpha is ignored: the picker edits
    /// opaque colors, and the next drag would drop it anyway.
    fn apply_hex_color(&mut self, color: iced::Color) {
        self.set_color_override(theme::color_to_hex(color));
        self.color_picker.follow_color(color);
    }

    /// Stores `hex` as the draft config override for the picker's selected
    /// mode/field.
    fn set_color_override(&mut self, hex: String) {
        let (mode, field) = (self.color_picker.mode, self.color_picker.field);
        let overrides = match mode {
            ThemeMode::Dark => self
                .draft_config
                .theme
                .dark
                .get_or_insert_with(Default::default),
            ThemeMode::Light => self
                .draft_config
                .theme
                .light
                .get_or_insert_with(Default::default),
        };
        field.set_on(overrides, Some(hex));
    }

    /// Recomputes the sticky offset that pins the picker pane near the top of
    /// the viewport while the color section scrolls, capped so the pane stops
    /// at the section's bottom edge and never overlaps later content.
    fn update_color_picker_offset(&mut self) {
        let Some((scroll_y, viewport_top)) = self.color_scroll else {
            return;
        };
        let bounds = *self
            .color_section_bounds
            .lock()
            .expect("color section bounds lock poisoned");
        if let Some((pane_top, pane_bottom)) = bounds {
            self.color_picker.sticky_offset =
                color_picker::sticky_offset(scroll_y, viewport_top, pane_top, pane_bottom);
        }
    }

    /// Removes the override on the selected field and re-syncs the picker.
    fn clear_color_field(&mut self) {
        let cp = self.color_picker;
        let slot = match cp.mode {
            ThemeMode::Dark => &mut self.draft_config.theme.dark,
            ThemeMode::Light => &mut self.draft_config.theme.light,
        };
        if let Some(overrides) = slot {
            cp.field.set_on(overrides, None);
            if *overrides == ThemeOverrides::default() {
                *slot = None;
            }
        }
        self.sync_color_picker();
    }

    fn open_or_focus_settings(&mut self) -> Task<Message> {
        if let Some(settings_id) = self.settings_id {
            return window::gain_focus(settings_id);
        }

        self.status_banner = None;
        let (settings_id, open_task) = window::open(settings_window_settings(&self.config));
        self.settings_id = Some(settings_id);

        // New iced/winit windows are shown with SW_SHOWNOACTIVATE, so the settings
        // window would silently appear *behind* the active window. Once the window
        // is created, sync its titlebar theme and bring it to the front.
        let mode = self.draft_config.theme_mode;
        open_task
            .then(move |_| {
                settings_titlebar_task(settings_id, mode)
                    .chain(window::gain_focus::<Message>(settings_id))
            })
            .map(|_| Message::WindowOpened)
    }

    fn sync_settings_titlebar_task(&self) -> Task<Message> {
        let Some(settings_id) = self.settings_id else {
            return Task::none();
        };
        settings_titlebar_task(settings_id, self.draft_config.theme_mode)
    }

    fn apply_display_mode(&mut self, mode: DisplayMode) -> Task<Message> {
        self.display_mode = mode;
        self.config.window.display_mode = mode;
        self.config.window.fullscreen = mode != DisplayMode::Windowed;
        self.draft_config.window.display_mode = mode;
        self.draft_config.window.fullscreen = mode != DisplayMode::Windowed;
        self.pending_placement_save = None;
        if !self.is_screenshot_mode() {
            self.save_window_placement_to_disk();
        }

        if let Some(tray) = &self.tray {
            tray.update_display_mode(mode);
        }

        let iced_mode = iced_mode_for_display_mode(mode);
        window::change_mode(self.dashboard_id, iced_mode)
            .chain(sync_window_task(self.dashboard_id, mode))
            .chain(frosted_glass_task(self.dashboard_id, &self.draft_config))
    }

    fn spawn_initial_telemetry(&self) -> Task<Message> {
        let collector = Arc::clone(&self.telemetry_collector);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = collector.lock().expect("telemetry collector lock poisoned");
                    guard.sample()
                })
                .await
                .unwrap_or_default()
            },
            Message::TelemetrySampled,
        )
    }

    /// Reload config from disk, reading the file bytes exactly once.
    ///
    /// `force` is for explicit user reloads (settings button, tray menu):
    /// they discard unsaved draft edits deliberately. The watcher path
    /// passes `force = false` and is governed by `reload_decision` — our
    /// own writes (hash match) are ignored, and a dirty draft is never
    /// clobbered by an external edit.
    fn reload_config_from_disk(&mut self, success_banner: &str, force: bool) -> Task<Message> {
        let raw = match std::fs::read_to_string(&self.config_path) {
            Ok(raw) => raw,
            Err(err) => {
                crate::app_log::log_line(&format!(
                    "config reload: could not read {}: {err}",
                    self.config_path.display()
                ));
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Error,
                    text: format!("Could not read config: {err}"),
                });
                return Task::none();
            }
        };
        let disk_hash = crate::config::hash_config_content(&raw);
        let dirty = has_unsaved_settings(&self.config, &self.draft_config, &self.interval_input);
        match reload_decision(self.last_saved_hash, disk_hash, dirty, force) {
            ReloadDecision::IgnoreUnchanged => return Task::none(),
            ReloadDecision::IgnoreDirty => {
                // Deliberately do NOT record `disk_hash`: the external edit
                // is deferred, not handled. `revert_draft` re-runs this
                // check once the draft is clean and picks the edit up then.
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Info,
                    text: "config.toml changed on disk, but you have unsaved settings edits — \
                     Save, Revert, or Reload to load the on-disk version"
                        .to_string(),
                });
                return Task::none();
            }
            ReloadDecision::Reload => {}
        }
        // Record the hash before parsing: a partially-written external file
        // that fails to parse must not re-banner on every watcher burst;
        // the completed write has a different hash and reloads then.
        self.last_saved_hash = Some(disk_hash);
        let loaded = match parse_config_str(&raw, &self.config_path) {
            Ok(loaded) => loaded,
            Err(err) => {
                crate::app_log::log_line(&format!("config reload rejected: {err}"));
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Error,
                    text: err,
                });
                return Task::none();
            }
        };
        let new_mode = apply_reload_from_disk(
            &mut self.config,
            &mut self.draft_config,
            loaded,
            win::window_ctrl::is_startup_enabled(),
        );
        self.interval_input = self.config.telemetry_interval_ms.to_string();
        self.telemetry_caches.clear();
        self.status_banner = Some(StatusBanner {
            tone: BannerTone::Success,
            text: success_banner.to_string(),
        });
        // The color overrides may have changed on disk: re-read the
        // picker (and its hex box) from the reloaded draft.
        self.sync_color_picker();
        let frosted = Task::batch([
            frosted_glass_task(self.dashboard_id, &self.config),
            self.sync_settings_titlebar_task(),
        ]);
        if self.display_mode != new_mode {
            self.display_mode = new_mode;
            if let Some(tray) = &self.tray {
                tray.update_display_mode(new_mode);
            }
            let iced_mode = iced_mode_for_display_mode(new_mode);
            return window::change_mode(self.dashboard_id, iced_mode)
                .chain(sync_window_task(self.dashboard_id, new_mode))
                .chain(frosted);
        }
        frosted
    }

    fn revert_draft(&mut self) -> Task<Message> {
        self.draft_config = self.config.clone();
        self.interval_input = self.config.telemetry_interval_ms.to_string();
        self.telemetry_caches.clear();
        self.sync_color_picker();
        self.status_banner = Some(StatusBanner {
            tone: BannerTone::Info,
            text: "Reverted unsaved changes".to_string(),
        });
        // An external edit may have been deferred by the watcher while the
        // draft was dirty (`IgnoreDirty`); now that the draft is clean,
        // re-check the disk so that edit is picked up instead of dropped.
        // On the unchanged path this is a no-op and the banner above stands.
        self.reload_config_from_disk("Reloaded config.toml from disk", false)
    }

    fn save_settings(&mut self) {
        if self.is_screenshot_mode() {
            return;
        }
        self.draft_config.window = self.config.window.clone();
        self.draft_config.settings_window = self.config.settings_window.clone();

        let parsed_interval = self
            .interval_input
            .parse::<u64>()
            .unwrap_or(self.draft_config.telemetry_interval_ms);
        let clamped_interval =
            parsed_interval.clamp(TELEMETRY_INTERVAL_MIN_MS, TELEMETRY_INTERVAL_MAX_MS);
        self.draft_config.telemetry_interval_ms = clamped_interval;
        self.interval_input = clamped_interval.to_string();

        for item in &mut self.draft_config.launchers {
            item.label = item.label.trim().to_string();
            item.target = item.target.trim().to_string();
            item.args = item
                .args
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            item.badge = item
                .badge
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            item.accent = item
                .accent
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }

        let startup_res =
            win::window_ctrl::set_startup_enabled(self.draft_config.launch_at_startup);
        let save_res = save_config(&self.draft_config, &self.config_path);

        match (startup_res, save_res) {
            (Ok(()), Ok(hash)) => {
                self.last_saved_hash = Some(hash);
                self.config = self.draft_config.clone();
                self.telemetry_caches.clear();
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Success,
                    text: "Settings saved".to_string(),
                });
            }
            (Err(startup_err), Ok(hash)) => {
                self.last_saved_hash = Some(hash);
                self.config = self.draft_config.clone();
                self.telemetry_caches.clear();
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Error,
                    text: format!("Saved, startup warning: {startup_err}"),
                });
            }
            (_, Err(save_err)) => {
                crate::app_log::log_line(&format!("settings save failed: {save_err}"));
                self.status_banner = Some(StatusBanner {
                    tone: BannerTone::Error,
                    text: save_err,
                });
            }
        }
    }

    fn save_window_placement_to_disk(&mut self) {
        if self.is_screenshot_mode() {
            return;
        }
        match save_config(&self.config, &self.config_path) {
            Ok(hash) => {
                self.last_saved_hash = Some(hash);
                self.last_placement_error = None;
            }
            Err(err) => {
                // Placement saves fire on every move/resize burst: surface and
                // log each distinct failure once, not per attempt.
                if self.last_placement_error.as_deref() != Some(err.as_str()) {
                    crate::app_log::log_line(&format!("placement save failed: {err}"));
                    self.status_banner = Some(StatusBanner {
                        tone: BannerTone::Error,
                        text: err.clone(),
                    });
                    self.last_placement_error = Some(err);
                }
            }
        }
    }
}

/// True when the draft holds edits that `Save Changes` would persist.
///
/// Destructures `AppConfig` exhaustively (masking out window placement, which is
/// saved continuously) so adding a new field fails to compile until covered,
/// without cloning configs or allocating strings on every Settings frame.
pub fn has_unsaved_settings(saved: &AppConfig, draft: &AppConfig, interval_input: &str) -> bool {
    let AppConfig {
        config_version,
        theme_mode,
        theme,
        clock_format,
        launch_at_startup,
        frosted_glass,
        background_transparency,
        card_transparency,
        telemetry_interval_ms,
        window: _,
        settings_window: _,
        layout,
        launchers,
    } = saved;
    let same_config = draft.config_version == *config_version
        && draft.theme_mode == *theme_mode
        && draft.theme == *theme
        && draft.clock_format == *clock_format
        && draft.launch_at_startup == *launch_at_startup
        && draft.frosted_glass == *frosted_glass
        && draft.background_transparency == *background_transparency
        && draft.card_transparency == *card_transparency
        && draft.telemetry_interval_ms == *telemetry_interval_ms
        && draft.layout == *layout
        && draft.launchers == *launchers;
    !same_config || interval_input.trim().parse::<u64>().ok() != Some(*telemetry_interval_ms)
}

fn sync_window_task(id: window::Id, mode: DisplayMode) -> Task<Message> {
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::sync_window_behavior(handle.as_raw(), mode)
    })
    .map(Message::WindowBehaviorSynced)
}

fn frosted_glass_task(id: window::Id, cfg: &AppConfig) -> Task<Message> {
    let enabled = cfg.frosted_glass;
    let mode = cfg.theme_mode;
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::set_frosted_glass(handle.as_raw(), enabled, mode);
    })
    .discard()
}

fn settings_titlebar_task(id: window::Id, mode: ThemeMode) -> Task<Message> {
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::sync_settings_titlebar(handle.as_raw(), mode);
    })
    .discard()
}

fn maintain_display_task(id: window::Id, mode: DisplayMode) -> Task<Message> {
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::maintain_display_mode(handle.as_raw(), mode);
    })
    .discard()
}

fn find_launcher_by_id<'a>(launchers: &'a [LauncherItem], id: &str) -> Option<&'a LauncherItem> {
    launchers.iter().find(|item| item.id == id)
}

fn next_launcher_id(launchers: &[LauncherItem]) -> String {
    let mut n = launchers.len() + 1;
    loop {
        let candidate = format!("launcher-{n}");
        if !launchers.iter().any(|item| item.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// What a config-file change should do, decided by content hash (exact)
/// rather than by elapsed time since our last save (racy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReloadDecision {
    /// Bytes match what we last wrote/loaded: this event is our own save.
    IgnoreUnchanged,
    /// External edit, but unsaved draft edits would be clobbered: skip.
    IgnoreDirty,
    Reload,
}

fn reload_decision(
    stored_hash: Option<u64>,
    disk_hash: u64,
    dirty_draft: bool,
    force: bool,
) -> ReloadDecision {
    if force {
        return ReloadDecision::Reload;
    }
    if stored_hash == Some(disk_hash) {
        return ReloadDecision::IgnoreUnchanged;
    }
    if dirty_draft {
        return ReloadDecision::IgnoreDirty;
    }
    ReloadDecision::Reload
}

fn apply_reload_from_disk(
    config: &mut AppConfig,
    draft_config: &mut AppConfig,
    mut loaded: AppConfig,
    startup_enabled: bool,
) -> DisplayMode {
    loaded.launch_at_startup = startup_enabled;
    let mode = loaded.window.display_mode;
    *draft_config = loaded.clone();
    *config = loaded;
    mode
}

fn telemetry_display_changed(prev: &TelemetrySnapshot, next: &TelemetrySnapshot) -> bool {
    prev.gpu_available != next.gpu_available
        || prev.cpu_percent.clamp(0.0, 100.0).round() as u32
            != next.cpu_percent.clamp(0.0, 100.0).round() as u32
        || prev.gpu_percent.clamp(0.0, 100.0).round() as u32
            != next.gpu_percent.clamp(0.0, 100.0).round() as u32
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "retained for audio comparison unit test")
)]
fn audio_state_changed(prev: &AudioState, next: &AudioState) -> bool {
    prev.is_muted != next.is_muted
        || (prev.master_volume - next.master_volume).abs() >= 0.005
        || prev.playback_devices != next.playback_devices
        || prev.recording_devices != next.recording_devices
}

fn clock_minute_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(2, |mut output| async move {
        let initial = Local::now();
        let mut last_key = (initial.date_naive(), initial.hour(), initial.minute());
        loop {
            let now = Local::now();
            let remaining_ms = (u64::from(60 - now.second().min(59)) * 1000)
                .saturating_sub(u64::from(now.nanosecond() / 1_000_000))
                .saturating_add(50);
            // Cap sleep at 30s so sleep/wake or clock adjustments catch up promptly.
            tokio::time::sleep(Duration::from_millis(remaining_ms.clamp(250, 30_000))).await;
            let after = Local::now();
            let key = (after.date_naive(), after.hour(), after.minute());
            if key != last_key {
                last_key = key;
                if output.send(Message::ClockTick(after)).await.is_err() {
                    break;
                }
            }
        }
    })
}

fn tray_event_stream(notify: Arc<Notify>) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(8, move |mut output| async move {
        loop {
            notify.notified().await;
            if output.send(Message::TrayPoll).await.is_err() {
                break;
            }
        }
    })
}

fn audio_watch_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(8, |mut output| async move {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AudioWatchEvent>();
        if let Err(err) = std::thread::Builder::new()
            .name("xeneon-audio-watch".to_string())
            .spawn(move || win::audio::run_audio_watcher(tx))
        {
            crate::app_log::log_line(&format!("failed to spawn audio watcher thread: {err}"));
            return;
        }

        // Initial state so the widget has something to render right away.
        if let Ok(next) = tokio::task::spawn_blocking(win::audio::get_audio_state).await {
            let _ = output.send(Message::AudioUpdated(next)).await;
        }

        // Fully event-driven: Windows notifies the watcher thread via COM
        // callbacks (volume/mute changes, default-device switches, device
        // list changes). Refetch immediately, then drop any events that piled
        // up while fetching so bursts collapse into one refresh with no
        // added latency.
        while rx.recv().await.is_some() {
            while rx.try_recv().is_ok() {}
            let Ok(next) = tokio::task::spawn_blocking(win::audio::get_audio_state).await else {
                continue;
            };
            if output.send(Message::AudioUpdated(next)).await.is_err() {
                break;
            }
        }
    })
}

struct VisualizerStopGuard(Arc<AtomicBool>);

impl Drop for VisualizerStopGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn visualizer_stream(
    device_generation: Arc<AtomicU64>,
) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(4, move |mut output| async move {
        let stop = Arc::new(AtomicBool::new(false));
        let _stop_guard = VisualizerStopGuard(Arc::clone(&stop));
        let (tx, mut rx) = tokio::sync::mpsc::channel::<VisualizerSnapshot>(2);

        let worker_stop = Arc::clone(&stop);
        let worker_gen = Arc::clone(&device_generation);
        if let Err(err) = std::thread::Builder::new()
            .name(String::from("wasapi-visualizer"))
            .spawn(move || {
                win::visualizer::run_loopback_capture_loop(
                    worker_stop,
                    worker_gen,
                    move |snapshot| match tx.try_send(snapshot) {
                        Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => true,
                        Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
                    },
                );
            })
        {
            crate::app_log::log_line(&format!("failed to spawn visualizer thread: {err}"));
        }

        while let Some(snapshot) = rx.recv().await {
            if output
                .send(Message::VisualizerSampled(snapshot))
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

fn telemetry_watch_stream(
    interval_ms: u64,
    collector: Arc<Mutex<TelemetryCollector>>,
) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(4, move |mut output| async move {
        let mut last_sent: Option<TelemetrySnapshot> = None;
        // `interval_at` with the first tick one interval out (matching the
        // old sleep-first loop; the initial sample comes from
        // `spawn_initial_telemetry`) and missed ticks skipped, so the
        // period no longer drifts by the sample duration.
        let mut tick = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_millis(interval_ms),
            Duration::from_millis(interval_ms),
        );
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let c = Arc::clone(&collector);
            let Ok(next) = tokio::task::spawn_blocking(move || {
                let mut guard = c.lock().expect("telemetry collector lock poisoned");
                guard.sample()
            })
            .await
            else {
                continue;
            };
            let changed = match &last_sent {
                Some(prev) => telemetry_display_changed(prev, &next),
                None => true,
            };
            if changed {
                last_sent = Some(next.clone());
                if output.send(Message::TelemetrySampled(next)).await.is_err() {
                    break;
                }
            }
        }
    })
}

fn config_watcher_stream(config_path: PathBuf) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(8, move |mut output| async move {
        let Some(watch_dir) = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
        else {
            std::future::pending::<()>().await;
            return;
        };
        let target_name = config_path.file_name().map(std::ffi::OsStr::to_os_string);
        let watched_file = config_path.clone();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();

        let mut watcher =
            match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res {
                    let is_relevant = matches!(
                        event.kind,
                        EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                    );
                    if !is_relevant {
                        return;
                    }
                    let matches_target = event
                        .paths
                        .iter()
                        .any(|p| p == &watched_file || p.file_name() == target_name.as_deref());
                    if matches_target {
                        let _ = tx.send(());
                    }
                }
            }) {
                Ok(w) => w,
                Err(err) => {
                    crate::app_log::log_line(&format!(
                        "config watcher unavailable ({err}); external edits will not reload"
                    ));
                    std::future::pending::<()>().await;
                    return;
                }
            };

        if let Err(err) = watcher.watch(&watch_dir, RecursiveMode::NonRecursive) {
            crate::app_log::log_line(&format!(
                "config watcher could not watch {} ({err}); external edits will not reload",
                watch_dir.display()
            ));
            std::future::pending::<()>().await;
            return;
        }

        while rx.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(120)).await;
            while rx.try_recv().is_ok() {}
            if output.send(Message::ConfigFileChanged).await.is_err() {
                break;
            }
        }
        drop(watcher);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ClockFormat, ThemeMode};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_config_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("xeneon_dashboard_test_{name}_{nanos}"))
            .join("config.toml")
    }

    #[test]
    fn reload_config_syncs_config_and_draft_and_rejects_invalid_toml() {
        let path = unique_temp_config_path("reload");
        let cfg = AppConfig {
            theme_mode: ThemeMode::Light,
            clock_format: ClockFormat::H12,
            telemetry_interval_ms: 2000,
            window: crate::config::WindowPlacement {
                display_mode: DisplayMode::Fullscreen,
                fullscreen: true,
                ..Default::default()
            },
            ..Default::default()
        };
        save_config(&cfg, &path).expect("should write temp config");

        let mut active = AppConfig::default();
        let mut draft = AppConfig {
            telemetry_interval_ms: 500,
            ..Default::default()
        };

        let loaded = crate::config::load_config_from_path(&path).expect("load written config");
        let mode = apply_reload_from_disk(&mut active, &mut draft, loaded, true);

        assert_eq!(mode, DisplayMode::Fullscreen);
        assert_eq!(active.theme_mode, ThemeMode::Light);
        assert_eq!(active.clock_format, ClockFormat::H12);
        assert_eq!(active.telemetry_interval_ms, 2000);
        assert!(active.launch_at_startup);
        assert_eq!(active, draft);

        fs::write(&path, "not = [valid toml").expect("should write broken toml");
        let err = crate::config::load_config_from_path(&path);
        assert!(err.is_err());
        assert_eq!(active.clock_format, ClockFormat::H12);
        assert_eq!(draft.telemetry_interval_ms, 2000);

        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn has_unsaved_settings_detects_draft_changes() {
        let saved = AppConfig::default();
        let mut draft = saved.clone();
        assert!(!has_unsaved_settings(&saved, &draft, "5000"));

        draft.clock_format = ClockFormat::H12;
        assert!(has_unsaved_settings(&saved, &draft, "5000"));

        draft.clock_format = ClockFormat::H24;
        assert!(has_unsaved_settings(&saved, &draft, "2500"));

        // frosted_glass is draft-editable (SetFrostedGlass) and must count as
        // unsaved; the whole-struct comparison covers it without a field list.
        let mut draft = saved.clone();
        draft.frosted_glass = !saved.frosted_glass;
        assert!(has_unsaved_settings(&saved, &draft, "5000"));

        // Window placement is saved continuously and never counts as unsaved.
        let mut draft = saved.clone();
        draft.window.x = Some(9999);
        draft.window.width = 1234.0;
        assert!(!has_unsaved_settings(&saved, &draft, "5000"));
    }

    #[test]
    fn reload_decision_ignores_own_writes_and_protects_dirty_drafts() {
        assert_eq!(
            reload_decision(Some(7), 7, false, false),
            ReloadDecision::IgnoreUnchanged
        );
        assert_eq!(
            reload_decision(Some(7), 8, true, false),
            ReloadDecision::IgnoreDirty
        );
        assert_eq!(
            reload_decision(Some(7), 8, false, false),
            ReloadDecision::Reload
        );
        assert_eq!(
            reload_decision(None, 8, false, false),
            ReloadDecision::Reload
        );
        assert_eq!(
            reload_decision(Some(7), 7, true, true),
            ReloadDecision::Reload
        );
    }

    #[test]
    fn launcher_lookup_finds_matching_item_and_generates_unique_id() {
        let cfg = AppConfig::default();
        let found = find_launcher_by_id(&cfg.launchers, "terminal")
            .expect("default config should contain terminal launcher");
        assert_eq!(found.target, "wt.exe");
        assert!(find_launcher_by_id(&cfg.launchers, "missing-id").is_none());

        let next_id = next_launcher_id(&cfg.launchers);
        assert!(!cfg.launchers.iter().any(|l| l.id == next_id));
    }

    #[test]
    fn change_detectors_suppress_identical_idle_redraws() {
        let a = TelemetrySnapshot {
            cpu_percent: 12.2,
            gpu_percent: 4.1,
            gpu_available: true,
        };
        let b = TelemetrySnapshot {
            cpu_percent: 12.4,
            gpu_percent: 4.3,
            gpu_available: true,
        };
        let c = TelemetrySnapshot {
            cpu_percent: 13.0,
            gpu_percent: 4.3,
            gpu_available: true,
        };
        assert!(!telemetry_display_changed(&a, &b));
        assert!(telemetry_display_changed(&a, &c));

        let audio_a = AudioState::default();
        let mut audio_b = audio_a.clone();
        audio_b.master_volume += 0.001;
        assert!(!audio_state_changed(&audio_a, &audio_b));

        audio_b.master_volume += 0.02;
        assert!(audio_state_changed(&audio_a, &audio_b));
    }
}
