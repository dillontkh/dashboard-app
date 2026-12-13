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
    AppConfig, DashboardLayout, DisplayMode, LauncherItem, LauncherKind, ThemeMode,
    load_config_from_path, save_config,
};
use crate::theme;
use crate::types::{AudioState, TelemetrySnapshot, TrayCommand, VisualizerSnapshot, WindowStatus};
use crate::ui::{
    self, ColorField, ColorPickerState, DashboardViewModel, SettingsTab, SettingsViewCtx,
    UiMessage, color_picker,
};
use crate::win;
use crate::win::audio::{AudioController, AudioWatchEvent};
use crate::win::telemetry::TelemetryCollector;
use crate::win::tray::TrayManager;

const SELF_SAVE_IGNORE_WINDOW: Duration = Duration::from_millis(600);
const PLACEMENT_SAVE_DEBOUNCE: Duration = Duration::from_millis(450);
const VOLUME_POLL_SUPPRESS_WINDOW: Duration = Duration::from_millis(800);

#[derive(Debug, Clone)]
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
}

pub struct DashboardApp {
    config: AppConfig,
    draft_config: AppConfig,
    config_path: PathBuf,
    config_path_str: String,
    last_self_save: Option<Instant>,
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
    status_banner: Option<String>,
    now: DateTime<Local>,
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
    pub fn new(mut config: AppConfig, config_path: PathBuf) -> (Self, Task<Message>) {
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

        let (dashboard_id, open_dashboard_task) = window::open(dashboard_window_settings(&config));

        let (tray, tray_warning) = match TrayManager::new() {
            Ok(manager) => {
                manager.update_display_mode(display_mode);
                (Some(manager), None)
            }
            Err(err) => (None, Some(format!("Tray unavailable: {err}"))),
        };

        let app = Self {
            config,
            draft_config,
            config_path_str: config_path.to_string_lossy().into_owned(),
            config_path,
            last_self_save: None,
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
            window_status: WindowStatus {
                display_mode,
                ..WindowStatus::default()
            },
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
            status_banner: tray_warning,
            now: Local::now(),
        };

        let initial_tasks = Task::batch([
            open_dashboard_task.map(|_| Message::WindowOpened),
            app.spawn_initial_telemetry(),
            app.spawn_initial_audio(),
        ]);

        // Sync the picker to the effective accent color (needs draft_config,
        // hence after the struct is built).
        let mut app = app;
        app.sync_color_picker();

        (app, initial_tasks)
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
                config_path_str: &self.config_path_str,
                status_banner: self.status_banner.as_deref(),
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
        let telemetry_ms = self.draft_config.telemetry_interval_ms.clamp(250, 60_000);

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

            Message::WindowEvent(id, event) => self.handle_window_event(id, event),

            Message::WindowOpened => Task::none(),

            Message::WindowBehaviorSynced(status) => {
                self.window_status = status;
                Task::none()
            }

            Message::ConfigFileChanged => {
                if should_ignore_watcher_event(self.last_self_save, Instant::now()) {
                    return Task::none();
                }
                self.reload_config_from_disk("Reloaded config.toml from disk")
            }

            Message::CommandCompleted(result) => {
                match result {
                    Ok(Some(msg)) => self.status_banner = Some(msg),
                    Ok(None) => {}
                    Err(err) => self.status_banner = Some(err),
                }
                Task::none()
            }

            Message::AudioDeviceSwitched(result) => {
                self.audio_ctrl.invalidate_cache();
                self.visualizer_device_gen.fetch_add(1, Ordering::Relaxed);
                match result {
                    Ok(state) => self.audio = state,
                    Err(err) => self.status_banner = Some(err),
                }
                Task::none()
            }
        }
    }

    fn handle_ui_message(&mut self, msg: UiMessage) -> Task<Message> {
        match msg {
            UiMessage::SetDisplayMode(mode) => self.apply_display_mode(mode),

            UiMessage::ToggleEditMode => {
                self.edit_mode = !self.edit_mode;
                Task::none()
            }

            UiMessage::ReloadConfig => self.reload_config_from_disk("Config reloaded from disk"),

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
                    self.status_banner = Some(format!("Launcher '{id}' not found"));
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
                self.status_banner = Some("Default layout applied".to_string());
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
                frosted_glass_task(self.dashboard_id, &self.draft_config)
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
                self.interval_input = raw.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                if let Ok(parsed) = self.interval_input.parse::<u64>() {
                    if parsed >= 250 {
                        self.draft_config.telemetry_interval_ms = parsed.clamp(250, 60_000);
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

            UiMessage::RevertSettings => {
                self.revert_draft();
                frosted_glass_task(self.dashboard_id, &self.config)
            }

            UiMessage::SaveSettings => {
                self.save_settings();
                Task::none()
            }
        }
    }

    fn handle_window_event(&mut self, id: window::Id, event: window::Event) -> Task<Message> {
        if Some(id) == self.settings_id {
            match event {
                window::Event::Moved(pos) => {
                    self.config.settings_window.x = Some(pos.x.round() as i32);
                    self.config.settings_window.y = Some(pos.y.round() as i32);
                    self.draft_config.settings_window = self.config.settings_window.clone();
                    self.pending_placement_save = Some(Instant::now());
                }
                window::Event::Resized(size) => {
                    self.config.settings_window.width = size.width.max(680.0);
                    self.config.settings_window.height = size.height.max(500.0);
                    self.draft_config.settings_window = self.config.settings_window.clone();
                    self.pending_placement_save = Some(Instant::now());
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

        match event {
            window::Event::Opened { size, .. } => {
                self.dashboard_size = size;
                let sync_task = sync_window_task(id, self.display_mode)
                    .chain(frosted_glass_task(id, &self.draft_config));
                let iced_mode = iced_mode_for_display_mode(self.display_mode);
                if iced_mode != window::Mode::Windowed {
                    window::change_mode(id, iced_mode).chain(sync_task)
                } else {
                    sync_task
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
                if self.display_mode != DisplayMode::Windowed {
                    maintain_display_task(id, self.display_mode)
                } else {
                    Task::none()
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
                    tasks.push(self.reload_config_from_disk("Config reloaded from tray"));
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
        let bounds = self
            .color_section_bounds
            .lock()
            .ok()
            .and_then(|guard| *guard);
        if let Some((pane_top, pane_bottom)) = bounds {
            self.color_picker.sticky_offset =
                color_picker::sticky_offset(scroll_y, viewport_top, pane_top, pane_bottom);
        }
    }

    /// Removes the override on the selected field and re-syncs the picker.
    fn clear_color_field(&mut self) {
        let cp = self.color_picker;
        let overrides = match cp.mode {
            ThemeMode::Dark => self.draft_config.theme.dark.as_mut(),
            ThemeMode::Light => self.draft_config.theme.light.as_mut(),
        };
        if let Some(overrides) = overrides {
            cp.field.set_on(overrides, None);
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
        // is created, bring it to the front and give it input focus.
        open_task
            .then(move |_| window::gain_focus::<Message>(settings_id))
            .map(|_| Message::WindowOpened)
    }

    fn apply_display_mode(&mut self, mode: DisplayMode) -> Task<Message> {
        self.display_mode = mode;
        self.config.window.display_mode = mode;
        self.config.window.fullscreen = mode != DisplayMode::Windowed;
        self.draft_config.window.display_mode = mode;
        self.draft_config.window.fullscreen = mode != DisplayMode::Windowed;
        self.pending_placement_save = None;
        self.save_window_placement_to_disk();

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
                tokio::task::spawn_blocking(move || match collector.lock() {
                    Ok(mut guard) => guard.sample(),
                    Err(_) => TelemetrySnapshot::default(),
                })
                .await
                .unwrap_or_default()
            },
            Message::TelemetrySampled,
        )
    }

    fn spawn_initial_audio(&self) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(win::audio::get_audio_state)
                    .await
                    .unwrap_or_default()
            },
            Message::AudioUpdated,
        )
    }

    fn reload_config_from_disk(&mut self, success_banner: &str) -> Task<Message> {
        match apply_reload_from_disk(
            &mut self.config,
            &mut self.draft_config,
            &self.config_path,
            win::window_ctrl::is_startup_enabled(),
        ) {
            Ok(new_mode) => {
                self.interval_input = self.config.telemetry_interval_ms.to_string();
                self.telemetry_caches.clear();
                self.status_banner = Some(success_banner.to_string());
                // The color overrides may have changed on disk: re-read the
                // picker (and its hex box) from the reloaded draft.
                self.sync_color_picker();
                let frosted = frosted_glass_task(self.dashboard_id, &self.config);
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
                return frosted;
            }
            Err(err) => {
                self.status_banner = Some(err);
            }
        }
        Task::none()
    }

    fn revert_draft(&mut self) {
        self.draft_config = self.config.clone();
        self.interval_input = self.config.telemetry_interval_ms.to_string();
        self.telemetry_caches.clear();
        self.sync_color_picker();
        self.status_banner = Some("Reverted unsaved changes".to_string());
    }

    fn save_settings(&mut self) {
        self.draft_config.window = self.config.window.clone();
        self.draft_config.settings_window = self.config.settings_window.clone();

        let parsed_interval = self
            .interval_input
            .parse::<u64>()
            .unwrap_or(self.draft_config.telemetry_interval_ms);
        let clamped_interval = parsed_interval.clamp(250, 60_000);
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
            (Ok(()), Ok(())) => {
                self.last_self_save = Some(Instant::now());
                self.config = self.draft_config.clone();
                self.status_banner = Some("Settings saved".to_string());
            }
            (Err(startup_err), Ok(())) => {
                self.last_self_save = Some(Instant::now());
                self.config = self.draft_config.clone();
                self.status_banner = Some(format!("Saved, startup warning: {startup_err}"));
            }
            (_, Err(save_err)) => {
                self.status_banner = Some(save_err);
            }
        }
    }

    fn save_window_placement_to_disk(&mut self) {
        if save_config(&self.config, &self.config_path).is_ok() {
            self.last_self_save = Some(Instant::now());
        }
    }
}

/// True when the draft holds edits that `Save Changes` would persist.
///
/// Compares whole structs (with window placement masked out, since placement is
/// saved continuously and is never part of settings dirty-tracking) so any new
/// field added to `AppConfig` is covered automatically — there is no per-field
/// list to keep in sync.
pub fn has_unsaved_settings(saved: &AppConfig, draft: &AppConfig, interval_input: &str) -> bool {
    // save_settings() overwrites the draft's placement with the saved one before
    // persisting, so placement differences can never become unsaved changes.
    let mut effective = draft.clone();
    effective.window = saved.window.clone();
    effective.settings_window = saved.settings_window.clone();
    effective != *saved || interval_input.trim() != saved.telemetry_interval_ms.to_string()
}

fn sync_window_task(id: window::Id, mode: DisplayMode) -> Task<Message> {
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::sync_window_behavior(handle.as_raw(), mode)
    })
    .map(Message::WindowBehaviorSynced)
}

fn frosted_glass_task(id: window::Id, cfg: &AppConfig) -> Task<Message> {
    let enabled = cfg.frosted_glass;
    let dark = cfg.theme_mode == crate::config::ThemeMode::Dark;
    window::run_with_handle(id, move |handle| {
        win::window_ctrl::set_frosted_glass(handle.as_raw(), enabled, dark);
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

fn should_ignore_watcher_event(last_self_save: Option<Instant>, now: Instant) -> bool {
    last_self_save
        .map(|saved| now.saturating_duration_since(saved) < SELF_SAVE_IGNORE_WINDOW)
        .unwrap_or(false)
}

fn apply_reload_from_disk(
    config: &mut AppConfig,
    draft_config: &mut AppConfig,
    config_path: &Path,
    startup_enabled: bool,
) -> Result<DisplayMode, String> {
    let mut loaded = load_config_from_path(config_path)?;
    loaded.launch_at_startup = startup_enabled;
    loaded.telemetry_interval_ms = loaded.telemetry_interval_ms.clamp(250, 60_000);
    let mode = loaded.window.display_mode;
    *draft_config = loaded.clone();
    *config = loaded;
    Ok(mode)
}

fn telemetry_display_changed(prev: &TelemetrySnapshot, next: &TelemetrySnapshot) -> bool {
    prev.gpu_available != next.gpu_available
        || prev.cpu_percent.clamp(0.0, 100.0).round() as u32
            != next.cpu_percent.clamp(0.0, 100.0).round() as u32
        || prev.gpu_percent.clamp(0.0, 100.0).round() as u32
            != next.gpu_percent.clamp(0.0, 100.0).round() as u32
}

// Kept for the unit test below; the live stream is now event-driven.
#[cfg_attr(not(test), allow(dead_code))]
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
            let remaining_ms = ((60 - now.second().min(59)) as u64 * 1000)
                .saturating_sub((now.nanosecond() / 1_000_000) as u64)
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
        if std::thread::Builder::new()
            .name("xeneon-audio-watch".to_string())
            .spawn(move || win::audio::run_audio_watcher(tx))
            .is_err()
        {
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
        let _worker = std::thread::Builder::new()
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
            });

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
        loop {
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
            let c = Arc::clone(&collector);
            let Ok(next) = tokio::task::spawn_blocking(move || match c.lock() {
                Ok(mut guard) => guard.sample(),
                Err(_) => TelemetrySnapshot::default(),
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
        let Some(watch_dir) = config_path.parent().map(Path::to_path_buf) else {
            std::future::pending::<()>().await;
            return;
        };
        let target_name = config_path.file_name().map(|n| n.to_os_string());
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
                Err(_) => {
                    std::future::pending::<()>().await;
                    return;
                }
            };

        if watcher
            .watch(&watch_dir, RecursiveMode::NonRecursive)
            .is_err()
        {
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
        let mut cfg = AppConfig::default();
        cfg.theme_mode = ThemeMode::Light;
        cfg.clock_format = ClockFormat::H12;
        cfg.telemetry_interval_ms = 2000;
        cfg.window.display_mode = DisplayMode::Fullscreen;
        cfg.window.fullscreen = true;
        save_config(&cfg, &path).expect("should write temp config");

        let mut active = AppConfig::default();
        let mut draft = AppConfig::default();
        draft.telemetry_interval_ms = 500;

        let mode = apply_reload_from_disk(&mut active, &mut draft, &path, true)
            .expect("should reload valid config");

        assert_eq!(mode, DisplayMode::Fullscreen);
        assert_eq!(active.theme_mode, ThemeMode::Light);
        assert_eq!(active.clock_format, ClockFormat::H12);
        assert_eq!(active.telemetry_interval_ms, 2000);
        assert!(active.launch_at_startup);
        assert_eq!(active, draft);

        fs::write(&path, "not = [valid toml").expect("should write broken toml");
        let err = apply_reload_from_disk(&mut active, &mut draft, &path, false);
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
    fn watcher_ignores_events_within_self_save_debounce_window() {
        let t0 = Instant::now();
        assert!(should_ignore_watcher_event(
            Some(t0),
            t0 + Duration::from_millis(200)
        ));
        assert!(!should_ignore_watcher_event(
            Some(t0),
            t0 + Duration::from_millis(700)
        ));
        assert!(!should_ignore_watcher_event(None, t0));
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
