pub mod clock;
pub mod icons;
pub mod launcher;
pub mod launcher_list;
pub mod layout_editor;
pub mod settings;
pub mod telemetry;
pub mod visualizer;
pub mod volume;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::mouse;
use iced::touch;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, event::Status};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::config::{
    AppConfig, ClockFormat, DisplayMode, DropTarget, LauncherKind, MoveDirection, ThemeMode,
    WidgetKind,
};
use crate::theme::{self, AppPalette};
use crate::types::{AudioState, TelemetrySnapshot, VisualizerSnapshot, WindowStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Layout,
    AppLauncher,
}

#[derive(Debug, Clone)]
pub enum UiMessage {
    SetDisplayMode(DisplayMode),
    ToggleEditMode,
    ReloadConfig,
    VolumeChanged(f32),
    VolumeDragEnded,
    ToggleMute,
    SelectPlaybackDevice(String),
    LaunchItem(String),
    MoveWidget(WidgetKind, MoveDirection),
    DropWidget {
        kind: WidgetKind,
        target: DropTarget,
    },
    ResizeColumns {
        left_col: usize,
        delta_px: f32,
    },
    ResizeRows {
        col: usize,
        top_row: usize,
        delta_px: f32,
    },
    ResetColumnSizes,
    ResetRowSizes(usize),
    CommitLayoutResize,
    ResetLayout,
    SwitchSettingsTab(SettingsTab),
    SetThemeMode(ThemeMode),
    /// Toggle the acrylic "frosted glass" backdrop behind the dashboard window.
    SetFrostedGlass(bool),
    SetClockFormat(ClockFormat),
    ToggleLaunchAtStartup(bool),
    SetTelemetryIntervalInput(String),
    AddLauncher,
    RemoveLauncher(usize),
    /// Move the launcher at `from` so it ends up at index `to` (drop target of a drag).
    DropLauncher {
        from: usize,
        to: usize,
    },
    /// Collapse/expand a launcher card in settings. UI state only; not persisted.
    ToggleLauncherExpanded(usize),
    /// A launcher-card drag started (`true`) or ended. The app keeps the settings window
    /// redrawing while slides are in flight.
    LauncherDragActive(bool),
    /// Scroll the launcher-card list to this absolute offset (auto-scroll during a drag).
    LauncherListScrollTo(f32),
    UpdateLauncherLabel(usize, String),
    UpdateLauncherKind(usize, LauncherKind),
    UpdateLauncherTarget(usize, String),
    UpdateLauncherArgs(usize, String),
    UpdateLauncherAccent(usize, String),
    RevertSettings,
    SaveSettings,
}

pub struct DashboardViewModel<'a> {
    pub config: &'a AppConfig,
    pub telemetry: &'a TelemetrySnapshot,
    pub telemetry_caches: &'a telemetry::TelemetryCaches,
    pub visualizer: &'a VisualizerSnapshot,
    pub audio: &'a AudioState,
    pub window_size: Size,
    pub edit_mode: bool,
    pub now: DateTime<Local>,
}

/// Computes a responsive scale factor targeting 1.0 on a 2560x720 Xeneon Edge display.
pub fn compute_dashboard_scale(size: Size) -> f32 {
    let h_scale = size.height / 720.0;
    let w_scale = size.width / 2300.0;
    h_scale.min(w_scale).clamp(0.45, 1.35)
}

#[derive(Clone, Copy)]
enum SplitAxis {
    Vertical { left_col: usize },
    Horizontal { col: usize, top_row: usize },
}

#[derive(Default)]
struct SplitHandleState {
    dragging_mouse: bool,
    active_finger: Option<touch::Finger>,
    last_pos: Option<Point>,
    last_click_at: Option<Instant>,
}

struct SplitHandleProgram {
    axis: SplitAxis,
    edit_mode: bool,
    palette: AppPalette,
}

impl SplitHandleProgram {
    fn reset_message(&self) -> UiMessage {
        match self.axis {
            SplitAxis::Vertical { .. } => UiMessage::ResetColumnSizes,
            SplitAxis::Horizontal { col, .. } => UiMessage::ResetRowSizes(col),
        }
    }
}

impl canvas::Program<UiMessage, Theme, Renderer> for SplitHandleProgram {
    type State = SplitHandleState;

    fn update(
        &self,
        state: &mut Self::State,
        event: Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (Status, Option<UiMessage>) {
        let emit_delta = |prev: Point, next: Point| -> Option<UiMessage> {
            match self.axis {
                SplitAxis::Vertical { left_col } => {
                    let dx = next.x - prev.x;
                    if dx.abs() >= 0.5 {
                        Some(UiMessage::ResizeColumns {
                            left_col,
                            delta_px: dx,
                        })
                    } else {
                        None
                    }
                }
                SplitAxis::Horizontal { col, top_row } => {
                    let dy = next.y - prev.y;
                    if dy.abs() >= 0.5 {
                        Some(UiMessage::ResizeRows {
                            col,
                            top_row,
                            delta_px: dy,
                        })
                    } else {
                        None
                    }
                }
            }
        };

        let double_click_window = Duration::from_millis(360);

        match event {
            Event::Mouse(mouse_evt) => match mouse_evt {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    if let Some(pos) = cursor.position() {
                        if bounds.contains(pos) {
                            let now = Instant::now();
                            if state
                                .last_click_at
                                .map(|prev| {
                                    now.saturating_duration_since(prev) <= double_click_window
                                })
                                .unwrap_or(false)
                            {
                                state.last_click_at = None;
                                state.dragging_mouse = false;
                                state.last_pos = None;
                                return (Status::Captured, Some(self.reset_message()));
                            }
                            state.last_click_at = Some(now);
                            state.dragging_mouse = true;
                            state.last_pos = Some(pos);
                            return (Status::Captured, None);
                        }
                    }
                }
                mouse::Event::CursorMoved { position } if state.dragging_mouse => {
                    let msg = state.last_pos.and_then(|prev| emit_delta(prev, position));
                    state.last_pos = Some(position);
                    return (Status::Captured, msg);
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) if state.dragging_mouse => {
                    state.dragging_mouse = false;
                    state.last_pos = None;
                    return (Status::Captured, Some(UiMessage::CommitLayoutResize));
                }
                _ => {}
            },
            Event::Touch(touch_evt) => match touch_evt {
                touch::Event::FingerPressed { id, position } => {
                    if bounds.contains(position) {
                        let now = Instant::now();
                        if state
                            .last_click_at
                            .map(|prev| now.saturating_duration_since(prev) <= double_click_window)
                            .unwrap_or(false)
                        {
                            state.last_click_at = None;
                            state.active_finger = None;
                            state.last_pos = None;
                            return (Status::Captured, Some(self.reset_message()));
                        }
                        state.last_click_at = Some(now);
                        state.active_finger = Some(id);
                        state.last_pos = Some(position);
                        return (Status::Captured, None);
                    }
                }
                touch::Event::FingerMoved { id, position } if state.active_finger == Some(id) => {
                    let msg = state.last_pos.and_then(|prev| emit_delta(prev, position));
                    state.last_pos = Some(position);
                    return (Status::Captured, msg);
                }
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }
                    if state.active_finger == Some(id) =>
                {
                    state.active_finger = None;
                    state.last_pos = None;
                    return (Status::Captured, Some(UiMessage::CommitLayoutResize));
                }
                _ => {}
            },
            Event::Keyboard(_) => {}
        }

        (Status::Ignored, None)
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.dragging_mouse || state.active_finger.is_some() || cursor.is_over(bounds) {
            match self.axis {
                SplitAxis::Vertical { .. } => mouse::Interaction::ResizingHorizontally,
                SplitAxis::Horizontal { .. } => mouse::Interaction::ResizingVertically,
            }
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let active = state.dragging_mouse || state.active_finger.is_some();
        let hovered = cursor.is_over(bounds);

        if active || hovered || self.edit_mode {
            let color = if active {
                self.palette.accent_blue
            } else if hovered {
                theme::with_alpha(self.palette.accent_blue, 0.75)
            } else {
                theme::with_alpha(self.palette.text_muted, 0.45)
            };

            let pill_rect = match self.axis {
                SplitAxis::Vertical { .. } => {
                    let pill_w = 4.0;
                    let pill_h = (bounds.height * 0.28).clamp(32.0, 96.0);
                    let x = (bounds.width - pill_w) * 0.5;
                    let y = (bounds.height - pill_h) * 0.5;
                    (Point::new(x, y), Size::new(pill_w, pill_h))
                }
                SplitAxis::Horizontal { .. } => {
                    let pill_w = (bounds.width * 0.28).clamp(32.0, 96.0);
                    let pill_h = 4.0;
                    let x = (bounds.width - pill_w) * 0.5;
                    let y = (bounds.height - pill_h) * 0.5;
                    (Point::new(x, y), Size::new(pill_w, pill_h))
                }
            };

            let handle = Path::rounded_rectangle(pill_rect.0, pill_rect.1, Radius::from(999.0));
            frame.fill(&handle, color);
        }

        vec![frame.into_geometry()]
    }
}

fn edit_move_btn<'a>(
    label: &'a str,
    enabled: bool,
    msg: UiMessage,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let mut btn = button(
        container(
            text(label)
                .size(14)
                .font(theme::font_weight(iced::font::Weight::Bold)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .width(Length::Fixed(30.0))
    .height(Length::Fixed(28.0))
    .style(theme::ghost_button_style(palette));

    if enabled {
        btn = btn.on_press(msg);
    }
    btn.into()
}

fn render_widget<'a>(
    vm: &DashboardViewModel<'a>,
    kind: WidgetKind,
    show_done_btn: bool,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let content: Element<'a, UiMessage> = match kind {
        WidgetKind::Clock => clock::view(vm.now, vm.config.clock_format, palette),
        WidgetKind::Volume => volume::view(vm.audio, palette),
        WidgetKind::Telemetry => telemetry::view(vm.telemetry, vm.telemetry_caches, palette),
        WidgetKind::Visualizer => visualizer::view(vm.visualizer, palette),
        WidgetKind::Launcher => launcher::view(vm.config, palette),
    };

    if !vm.edit_mode {
        return container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::card_style(palette))
            .into();
    }

    let layout = &vm.config.layout;
    let mut controls = row![
        text(kind.display_name())
            .size(13)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Bold)),
        Space::with_width(Length::Fill),
        edit_move_btn(
            "←",
            layout.can_move(kind, MoveDirection::Left),
            UiMessage::MoveWidget(kind, MoveDirection::Left),
            palette,
        ),
        edit_move_btn(
            "↑",
            layout.can_move(kind, MoveDirection::Up),
            UiMessage::MoveWidget(kind, MoveDirection::Up),
            palette,
        ),
        edit_move_btn(
            "↓",
            layout.can_move(kind, MoveDirection::Down),
            UiMessage::MoveWidget(kind, MoveDirection::Down),
            palette,
        ),
        edit_move_btn(
            "→",
            layout.can_move(kind, MoveDirection::Right),
            UiMessage::MoveWidget(kind, MoveDirection::Right),
            palette,
        ),
    ]
    .spacing(4)
    .align_y(Vertical::Center);

    if show_done_btn {
        controls = controls.push(
            button(
                container(
                    text("Done")
                        .size(12)
                        .font(theme::font_weight(iced::font::Weight::Bold)),
                )
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([4, 10])
            .height(Length::Fixed(28.0))
            .style(theme::primary_button_style(palette))
            .on_press(UiMessage::ToggleEditMode),
        );
    }

    let edit_bar = container(controls)
        .padding([6, 10])
        .width(Length::Fill)
        .style(theme::edit_overlay_bar_style(palette));

    container(
        column![
            edit_bar,
            container(content).width(Length::Fill).height(Length::Fill)
        ]
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::card_style(palette))
    .into()
}

pub fn view_dashboard<'a>(vm: DashboardViewModel<'a>) -> Element<'a, UiMessage> {
    // With frosted glass, backgrounds turn translucent black so the wallpaper
    // shows through the widget cards; gaps paint nothing at all (fully clear).
    let palette = if vm.config.frosted_glass {
        theme::palette_translucent(vm.config.theme_mode)
    } else {
        theme::palette(vm.config.theme_mode)
    };
    let scale = compute_dashboard_scale(vm.window_size);
    let outer_pad = (10.0 * scale).round().max(6.0);
    let splitter_size = (12.0 * scale).round().clamp(8.0, 14.0);

    let columns = vm.config.layout.columns();
    let mut main_row = row![].width(Length::Fill).height(Length::Fill);
    let mut first_widget_seen = false;

    for (c_pos, (col_idx, col_weight, slots)) in columns.iter().enumerate() {
        if c_pos > 0 {
            let v_split = Canvas::new(SplitHandleProgram {
                axis: SplitAxis::Vertical {
                    left_col: c_pos - 1,
                },
                edit_mode: vm.edit_mode,
                palette,
            })
            .width(Length::Fixed(splitter_size))
            .height(Length::Fill);
            main_row = main_row.push(v_split);
        }

        let mut col_stack = column![].width(Length::Fill).height(Length::Fill);
        for (r_pos, slot) in slots.iter().enumerate() {
            if r_pos > 0 {
                let h_split = Canvas::new(SplitHandleProgram {
                    axis: SplitAxis::Horizontal {
                        col: *col_idx,
                        top_row: r_pos - 1,
                    },
                    edit_mode: vm.edit_mode,
                    palette,
                })
                .width(Length::Fill)
                .height(Length::Fixed(splitter_size));
                col_stack = col_stack.push(h_split);
            }

            let show_done = !first_widget_seen;
            first_widget_seen = true;

            let portion = slot.height_weight.round().clamp(10.0, 1000.0) as u16;
            let widget_box = container(render_widget(&vm, slot.kind, show_done, palette))
                .width(Length::Fill)
                .height(Length::FillPortion(portion));
            col_stack = col_stack.push(widget_box);
        }

        let col_portion = col_weight.round().clamp(10.0, 1000.0) as u16;
        main_row = main_row.push(
            container(col_stack)
                .width(Length::FillPortion(col_portion))
                .height(Length::Fill),
        );
    }

    container(main_row)
        .padding(outer_pad)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub fn view_settings<'a>(
    draft: &'a AppConfig,
    window_status: &'a WindowStatus,
    edit_mode: bool,
    has_unsaved: bool,
    active_tab: SettingsTab,
    expanded_launcher_ids: &'a HashSet<String>,
    interval_input: &'a str,
    config_path_str: &'a str,
    status_banner: Option<&'a str>,
) -> Element<'a, UiMessage> {
    settings::view(
        draft,
        window_status,
        edit_mode,
        has_unsaved,
        active_tab,
        expanded_launcher_ids,
        interval_input,
        config_path_str,
        status_banner,
    )
}
