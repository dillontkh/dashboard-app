pub mod apple_switch;
pub mod clock;
pub mod color_picker;
pub mod icons;
pub mod launcher;
pub mod launcher_list;
pub mod layout_editor;
pub mod settings;
pub(crate) mod slider;
pub mod telemetry;
pub mod transparency_slider;
pub mod visualizer;
pub mod volume;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::mouse;
use iced::touch;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, event::Status};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::config::{
    AppConfig, ClockFormat, DisplayMode, DropTarget, LauncherKind, MoveDirection, ThemeMode,
    ThemeOverrides, WidgetKind,
};
use crate::theme::{self, AppPalette};
use crate::types::{AudioState, TelemetrySnapshot, VisualizerSnapshot, WindowStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Layout,
    AppLauncher,
}

/// One of the overridable palette colors in the Appearance tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorField {
    Accent,
    AccentHover,
    AccentPressed,
    AccentSecondary,
    Background,
    Card,
    Elevated,
    Hover,
    BorderSubtle,
    BorderStrong,
    Text,
    TextSecondary,
    TextMuted,
    Success,
    Danger,
}

impl ColorField {
    /// Grouped for the settings grid: accents, surfaces, borders, text, status.
    pub const ALL: [ColorField; 15] = [
        ColorField::Accent,
        ColorField::AccentHover,
        ColorField::AccentPressed,
        ColorField::AccentSecondary,
        ColorField::Background,
        ColorField::Card,
        ColorField::Elevated,
        ColorField::Hover,
        ColorField::BorderSubtle,
        ColorField::BorderStrong,
        ColorField::Text,
        ColorField::TextSecondary,
        ColorField::TextMuted,
        ColorField::Success,
        ColorField::Danger,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorField::Accent => "Accent",
            ColorField::AccentHover => "Accent Hover",
            ColorField::AccentPressed => "Accent Pressed",
            ColorField::AccentSecondary => "Secondary",
            ColorField::Background => "Background",
            ColorField::Card => "Card",
            ColorField::Elevated => "Elevated",
            ColorField::Hover => "Hover",
            ColorField::BorderSubtle => "Border Subtle",
            ColorField::BorderStrong => "Border Strong",
            ColorField::Text => "Text",
            ColorField::TextSecondary => "Text Secondary",
            ColorField::TextMuted => "Text Muted",
            ColorField::Success => "Success",
            ColorField::Danger => "Danger",
        }
    }

    /// What the color actually shows up on, so the picker isn't guesswork.
    pub fn description(self) -> &'static str {
        match self {
            ColorField::Accent => "Primary buttons, toggles, highlights, visualizer bars",
            ColorField::AccentHover => "Accent shade when hovering primary buttons and toggles",
            ColorField::AccentPressed => "Accent shade while holding a primary button",
            ColorField::AccentSecondary => "Badges, launcher rings, visualizer bar tint",
            ColorField::Background => {
                "Dashboard canvas; also the acrylic tint under Transparency Mode"
            }
            ColorField::Card => "Widget card surfaces; also the card acrylic tint",
            ColorField::Elevated => {
                "Menus, popups and edit-overlay bars (translucent under Transparency Mode)"
            }
            ColorField::Hover => {
                "Wash behind hovered rows and ghost buttons (translucent under Transparency Mode)"
            }
            ColorField::BorderSubtle => "Hairlines, card outlines, input borders",
            ColorField::BorderStrong => "Emphasized borders and dividers",
            ColorField::Text => "Headings and primary text",
            ColorField::TextSecondary => "Labels and captions",
            ColorField::TextMuted => "Hints, timestamps, footnotes",
            ColorField::Success => "Positive states and OK indicators",
            ColorField::Danger => "Delete buttons, error text and warnings",
        }
    }

    pub fn override_in(self, o: &ThemeOverrides) -> Option<&str> {
        match self {
            ColorField::Accent => o.accent.as_deref(),
            ColorField::AccentHover => o.accent_hover.as_deref(),
            ColorField::AccentPressed => o.accent_pressed.as_deref(),
            ColorField::AccentSecondary => o.accent_secondary.as_deref(),
            ColorField::Background => o.background.as_deref(),
            ColorField::Card => o.card.as_deref(),
            ColorField::Elevated => o.elevated.as_deref(),
            ColorField::Hover => o.hover.as_deref(),
            ColorField::BorderSubtle => o.border_subtle.as_deref(),
            ColorField::BorderStrong => o.border_strong.as_deref(),
            ColorField::Text => o.text.as_deref(),
            ColorField::TextSecondary => o.text_secondary.as_deref(),
            ColorField::TextMuted => o.text_muted.as_deref(),
            ColorField::Success => o.success.as_deref(),
            ColorField::Danger => o.danger.as_deref(),
        }
    }

    pub fn set_on(self, o: &mut ThemeOverrides, value: Option<String>) {
        match self {
            ColorField::Accent => o.accent = value,
            ColorField::AccentHover => o.accent_hover = value,
            ColorField::AccentPressed => o.accent_pressed = value,
            ColorField::AccentSecondary => o.accent_secondary = value,
            ColorField::Background => o.background = value,
            ColorField::Card => o.card = value,
            ColorField::Elevated => o.elevated = value,
            ColorField::Hover => o.hover = value,
            ColorField::BorderSubtle => o.border_subtle = value,
            ColorField::BorderStrong => o.border_strong = value,
            ColorField::Text => o.text = value,
            ColorField::TextSecondary => o.text_secondary = value,
            ColorField::TextMuted => o.text_muted = value,
            ColorField::Success => o.success = value,
            ColorField::Danger => o.danger = value,
        }
    }

    /// The currently effective color for this field, from a resolved palette
    /// (which already folds in config overrides and hover/pressed derivation).
    pub fn read_effective(self, p: &AppPalette) -> iced::Color {
        match self {
            ColorField::Accent => p.accent_blue,
            ColorField::AccentHover => p.accent_hover,
            ColorField::AccentPressed => p.accent_pressed,
            ColorField::AccentSecondary => p.accent_indigo,
            ColorField::Background => p.bg_canvas,
            ColorField::Card => p.bg_card,
            ColorField::Elevated => p.bg_elevated,
            ColorField::Hover => p.bg_hover,
            ColorField::BorderSubtle => p.border_subtle,
            ColorField::BorderStrong => p.border_strong,
            ColorField::Text => p.text_primary,
            ColorField::TextSecondary => p.text_secondary,
            ColorField::TextMuted => p.text_muted,
            ColorField::Success => p.accent_emerald,
            ColorField::Danger => p.accent_danger,
        }
    }
}

/// UI state for the appearance color picker: which mode/field is being edited,
/// the picker's current HSV (kept separately from the hex so hue survives
/// drags through gray/black), and the sticky offset pinning the picker pane
/// while the color section scrolls.
#[derive(Debug, Clone, Copy)]
pub struct ColorPickerState {
    pub mode: ThemeMode,
    pub field: ColorField,
    pub hue: f32,
    pub sat: f32,
    pub val: f32,
    pub sticky_offset: f32,
}

impl ColorPickerState {
    /// Moves the picker's thumbs onto `color`. Hue is kept when the color
    /// carries none (gray/black), so the ring does not jump while such a
    /// color is selected.
    pub fn follow_color(&mut self, color: iced::Color) {
        let (h, s, v) = theme::rgb_to_hsv(color);
        self.sat = s;
        self.val = v;
        if s > 0.02 && v > 0.02 {
            self.hue = h;
        }
    }
}

/// Semantic severity for footer status banners in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerTone {
    Info,
    Success,
    Error,
}

/// Borrowed status banner passed into `view_settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusBannerRef<'a> {
    pub tone: BannerTone,
    pub text: &'a str,
}

/// Everything the settings window view needs, bundled so the view functions
/// don't take a dozen parameters.
pub struct SettingsViewCtx<'a> {
    pub draft: &'a AppConfig,
    pub window_status: &'a WindowStatus,
    pub edit_mode: bool,
    pub has_unsaved: bool,
    pub active_tab: SettingsTab,
    pub expanded_launcher_ids: &'a HashSet<String>,
    pub interval_input: &'a str,
    pub color_picker: &'a ColorPickerState,
    /// Text currently being typed into the picker's hex box, if any. `None`
    /// makes the box show the canonical hex of the selected color instead.
    pub color_hex_input: Option<&'a str>,
    /// Shared probe target the Appearance tab writes its measured color-section
    /// bounds into (for the sticky picker pane).
    pub color_section_bounds: Arc<Mutex<Option<(f32, f32)>>>,
    pub advanced_colors_open: bool,
    pub config_path_str: &'a str,
    pub status_banner: Option<StatusBannerRef<'a>>,
}

#[derive(Debug, Clone)]
pub enum UiMessage {
    SetDisplayMode(DisplayMode),
    ToggleEditMode,
    ReloadConfig,
    OpenConfigFolder,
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
    /// Appearance tab: switch which theme mode's overrides the picker edits.
    SelectAppearanceMode(ThemeMode),
    /// Appearance tab: switch which palette color the picker edits.
    SelectAppearanceField(ColorField),
    /// The picker's hue ring was moved.
    ColorPickedHue(f32),
    /// The picker's saturation/value square was moved.
    ColorPickedSv {
        s: f32,
        v: f32,
    },
    /// The hex box under the picker was edited. Carries the text exactly as
    /// typed; a complete `#RRGGBB` / `#RRGGBBAA` code is applied straight away.
    ColorHexTyped(String),
    /// Enter was pressed in the hex box: applies what was typed (the `#RGB`
    /// shorthand included) and puts the box back to the canonical code.
    ColorHexSubmitted,
    /// Remove the override on the currently selected field (falls back to the
    /// built-in palette or derived hover/pressed).
    ClearAppearanceField,
    /// Remove all overrides for the mode currently being edited.
    ResetAppearanceMode,
    /// Expand or collapse the advanced palette tokens drawer in Appearance.
    ToggleAdvancedColors,
    /// Apply a preset accent hex color for the currently edited appearance mode.
    SelectAccentPreset(&'static str),
    /// The Appearance tab's scrollable moved; keeps the picker pane pinned
    /// within the color section. Carries the scroll offset and the viewport's
    /// window-space top.
    ColorAreaScrolled {
        scroll_y: f32,
        viewport_top: f32,
    },
    /// Toggle the acrylic "frosted glass" backdrop behind the dashboard window.
    SetFrostedGlass(bool),
    /// Transparency Mode: how much desktop shows through the canvas (0..=1).
    SetBackgroundTransparency(f32),
    /// Transparency Mode: how much desktop shows through cards/menus (0..=1).
    SetCardTransparency(f32),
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

#[derive(Clone)]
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
                mouse::Event::ButtonPressed(mouse::Button::Left)
                    if !state.dragging_mouse && state.active_finger.is_none() =>
                {
                    if let Some(pos) = cursor.position() {
                        if bounds.contains(pos) {
                            let now = Instant::now();
                            if state.last_click_at.is_some_and(|prev| {
                                now.saturating_duration_since(prev) <= double_click_window
                            }) {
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
                    // Only consume the anchor when a delta was emitted;
                    // otherwise sub-threshold moves accumulate against the
                    // old anchor instead of being silently lost.
                    if msg.is_some() {
                        state.last_pos = Some(position);
                    }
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
                touch::Event::FingerPressed { id, position }
                    if !state.dragging_mouse && state.active_finger.is_none() =>
                {
                    if bounds.contains(position) {
                        let now = Instant::now();
                        if state.last_click_at.is_some_and(|prev| {
                            now.saturating_duration_since(prev) <= double_click_window
                        }) {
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
                    // Same anchor rule as the mouse arm (see above).
                    if msg.is_some() {
                        state.last_pos = Some(position);
                    }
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

fn edit_move_btn(
    label: &str,
    enabled: bool,
    msg: UiMessage,
    palette: AppPalette,
) -> Element<'_, UiMessage> {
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

/// Programs wrapped by [`UnfocusCanvas`] can cancel their drag state when
/// the window loses focus. Returns `(changed, message_to_publish)`.
pub trait UnfocusReset<State> {
    fn reset_on_unfocus(&self, state: &mut State) -> (bool, Option<UiMessage>);
}

impl UnfocusReset<SplitHandleState> for SplitHandleProgram {
    fn reset_on_unfocus(&self, state: &mut SplitHandleState) -> (bool, Option<UiMessage>) {
        let changed = state.dragging_mouse || state.active_finger.is_some();
        if changed {
            state.dragging_mouse = false;
            state.active_finger = None;
            state.last_pos = None;
            // Release semantics: persist the partial resize (same message a
            // button release emits). Guarded on an actual drag above, so a
            // plain Alt-Tab never writes config.
            (true, Some(UiMessage::CommitLayoutResize))
        } else {
            (false, None)
        }
    }
}

/// A `canvas::Program` cannot react to window unfocus: `canvas::Event` has
/// no window variants and `Canvas` drops `Event::Window` before dispatch.
/// This wrapper widget intercepts `Window(Unfocused)`, resets the program
/// state (via the child tree `Canvas` owns), and delegates everything else
/// to the inner `Canvas`.
pub struct UnfocusCanvas<P: canvas::Program<UiMessage, Theme, Renderer>> {
    program: P,
    canvas: Canvas<P, UiMessage, Theme, Renderer>,
}

impl<P: Clone + canvas::Program<UiMessage, Theme, Renderer>> UnfocusCanvas<P> {
    pub fn new(program: P) -> Self {
        let canvas = Canvas::new(program.clone());
        Self { program, canvas }
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.canvas = self.canvas.width(width);
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.canvas = self.canvas.height(height);
        self
    }
}

/// A fresh tree for the inner Canvas (its `Widget::state`/`children`).
fn canvas_child_tree<P: canvas::Program<UiMessage, Theme, Renderer>>(
    canvas: &Canvas<P, UiMessage, Theme, Renderer>,
) -> Tree {
    Tree {
        tag: canvas.tag(),
        state: canvas.state(),
        children: canvas.children(),
    }
}

impl<P> Widget<UiMessage, Theme, Renderer> for UnfocusCanvas<P>
where
    P: canvas::Program<UiMessage, Theme, Renderer> + UnfocusReset<P::State>,
{
    fn tag(&self) -> tree::Tag {
        struct Tag<T>(T);
        tree::Tag::of::<Tag<P::State>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(())
    }

    fn children(&self) -> Vec<Tree> {
        vec![canvas_child_tree(&self.canvas)]
    }

    fn diff(&self, tree: &mut Tree) {
        let wanted = self.canvas.tag();
        let needs_new = tree.children.len() != 1 || tree.children[0].tag != wanted;
        if needs_new {
            tree.children.clear();
            tree.children.push(canvas_child_tree(&self.canvas));
        }
    }

    fn size(&self) -> Size<Length> {
        self.canvas.size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        match tree.children.first_mut() {
            Some(child) => self.canvas.layout(child, renderer, limits),
            None => {
                let mut scratch = canvas_child_tree(&self.canvas);
                self.canvas.layout(&mut scratch, renderer, limits)
            }
        }
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, UiMessage>,
        viewport: &Rectangle,
    ) -> iced::event::Status {
        if matches!(event, iced::Event::Window(iced::window::Event::Unfocused)) {
            let Some(child) = tree.children.first_mut() else {
                return iced::event::Status::Ignored;
            };
            // The child tree is the inner Canvas's own tree, so its state
            // is exactly `P::State` (downcast_mut panics on mismatch).
            let state = child.state.downcast_mut::<P::State>();
            let (changed, message) = self.program.reset_on_unfocus(state);
            if let Some(message) = message {
                shell.publish(message);
            }
            return if changed {
                iced::event::Status::Captured
            } else {
                iced::event::Status::Ignored
            };
        }
        match tree.children.first_mut() {
            Some(child) => self.canvas.on_event(
                child, event, layout, cursor, renderer, clipboard, shell, viewport,
            ),
            None => iced::event::Status::Ignored,
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        match tree.children.first() {
            Some(child) => self
                .canvas
                .mouse_interaction(child, layout, cursor, viewport, renderer),
            None => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        match tree.children.first() {
            Some(child) => self
                .canvas
                .draw(child, renderer, theme, style, layout, cursor, viewport),
            None => {
                let scratch = canvas_child_tree(&self.canvas);
                self.canvas
                    .draw(&scratch, renderer, theme, style, layout, cursor, viewport)
            }
        }
    }
}

pub fn view_dashboard(vm: DashboardViewModel<'_>) -> Element<'_, UiMessage> {
    // With frosted glass, the window surface is transparent and the gaps are
    // painted here: the Background color at the configured background
    // transparency (this IS the acrylic tint), while widget cards carry their
    // own Card-color tint from the card slider.
    let palette = if vm.config.frosted_glass {
        let base = theme::resolve(vm.config.theme_mode, &vm.config.theme);
        theme::palette_translucent(
            base,
            vm.config.background_transparency,
            vm.config.card_transparency,
        )
    } else {
        theme::resolve(vm.config.theme_mode, &vm.config.theme)
    };
    let scale = compute_dashboard_scale(vm.window_size);
    let outer_pad = (10.0 * scale).round().max(6.0);
    let splitter_size = (12.0 * scale).round().clamp(8.0, 14.0);

    let columns = vm.config.layout.columns();
    let mut main_row = row![].width(Length::Fill).height(Length::Fill);
    let mut first_widget_seen = false;

    for (c_pos, (col_idx, col_weight, slots)) in columns.iter().enumerate() {
        if c_pos > 0 {
            let v_split = UnfocusCanvas::new(SplitHandleProgram {
                axis: SplitAxis::Vertical {
                    left_col: c_pos - 1,
                },
                edit_mode: vm.edit_mode,
                palette,
            })
            .width(Length::Fixed(splitter_size))
            .height(Length::Fill);
            main_row = main_row.push(Element::new(v_split));
        }

        let mut col_stack = column![].width(Length::Fill).height(Length::Fill);
        for (r_pos, slot) in slots.iter().enumerate() {
            if r_pos > 0 {
                let h_split = UnfocusCanvas::new(SplitHandleProgram {
                    axis: SplitAxis::Horizontal {
                        col: *col_idx,
                        top_row: r_pos - 1,
                    },
                    edit_mode: vm.edit_mode,
                    palette,
                })
                .width(Length::Fill)
                .height(Length::Fixed(splitter_size));
                col_stack = col_stack.push(Element::new(h_split));
            }

            let show_done = !first_widget_seen;
            first_widget_seen = true;

            let portion = sanitize_fill_portion(slot.height_weight);
            let widget_box = container(render_widget(&vm, slot.kind, show_done, palette))
                .width(Length::Fill)
                .height(Length::FillPortion(portion));
            col_stack = col_stack.push(widget_box);
        }

        let col_portion = sanitize_fill_portion(*col_weight);
        main_row = main_row.push(
            container(col_stack)
                .width(Length::FillPortion(col_portion))
                .height(Length::Fill),
        );
    }

    container(main_row)
        .padding(outer_pad)
        // Paint the canvas (Background color) across the whole window: opaque
        // when frosted glass is off (matches program_appearance), and the
        // translucent acrylic tint in the gaps when it's on.
        .style(theme::canvas_style(palette))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn sanitize_fill_portion(weight: f32) -> u16 {
    if weight.is_finite() {
        weight.round().clamp(10.0, 1000.0) as u16
    } else {
        100
    }
}

pub fn view_settings(ctx: SettingsViewCtx<'_>) -> Element<'_, UiMessage> {
    settings::view(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette;

    #[test]
    fn color_field_set_get_and_effective_round_trip() {
        let mut o = ThemeOverrides::default();
        for field in ColorField::ALL {
            assert!(field.override_in(&o).is_none());
            field.set_on(&mut o, Some("#123456".into()));
            assert_eq!(field.override_in(&o), Some("#123456"));
            field.set_on(&mut o, None);
            assert!(field.override_in(&o).is_none());
        }

        // read_effective maps each field onto a distinct built-in palette entry.
        let p = palette(ThemeMode::Dark);
        assert_eq!(ColorField::Accent.read_effective(&p), p.accent_blue);
        assert_eq!(ColorField::AccentHover.read_effective(&p), p.accent_hover);
        assert_eq!(
            ColorField::AccentPressed.read_effective(&p),
            p.accent_pressed
        );
        assert_eq!(
            ColorField::AccentSecondary.read_effective(&p),
            p.accent_indigo
        );
        assert_eq!(ColorField::Background.read_effective(&p), p.bg_canvas);
        assert_eq!(ColorField::Card.read_effective(&p), p.bg_card);
        assert_eq!(ColorField::Elevated.read_effective(&p), p.bg_elevated);
        assert_eq!(ColorField::Hover.read_effective(&p), p.bg_hover);
        assert_eq!(ColorField::BorderSubtle.read_effective(&p), p.border_subtle);
        assert_eq!(ColorField::BorderStrong.read_effective(&p), p.border_strong);
        assert_eq!(ColorField::Text.read_effective(&p), p.text_primary);
        assert_eq!(
            ColorField::TextSecondary.read_effective(&p),
            p.text_secondary
        );
        assert_eq!(ColorField::TextMuted.read_effective(&p), p.text_muted);
        assert_eq!(ColorField::Success.read_effective(&p), p.accent_emerald);
        assert_eq!(ColorField::Danger.read_effective(&p), p.accent_danger);

        // Every field has a non-empty label and description, and the
        // descriptions are unique so each color explains something distinct.
        let descriptions: Vec<_> = ColorField::ALL.iter().map(|f| f.description()).collect();
        for field in ColorField::ALL {
            assert!(!field.label().is_empty());
            assert!(!field.description().is_empty());
        }
        let mut sorted = descriptions.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), descriptions.len());
    }

    #[test]
    fn picker_follows_a_color_exactly_and_keeps_hue_on_grays() {
        for hex in [
            "#3B82F6", "#FFFFFF", "#000000", "#10B981", "#EF4444", "#1C2331", "#808080",
        ] {
            let color = theme::parse_hex_color(hex).expect("sample hex should parse");
            let mut picker = ColorPickerState {
                mode: ThemeMode::Dark,
                field: ColorField::Accent,
                hue: 0.33,
                sat: 0.5,
                val: 0.5,
                sticky_offset: 0.0,
            };
            picker.follow_color(color);

            // The thumbs now describe that exact color: the picker's HSV → RGB
            // conversion reproduces the code that was typed, digit for digit,
            // so a following nudge of a thumb starts from the same color.
            let back = theme::hsv_to_rgb(picker.hue, picker.sat, picker.val);
            assert_eq!(theme::color_to_hex(back), hex);
        }

        // Grays have no hue to offer: the previous one survives.
        let mut picker = ColorPickerState {
            mode: ThemeMode::Dark,
            field: ColorField::Accent,
            hue: 0.33,
            sat: 0.5,
            val: 0.5,
            sticky_offset: 0.0,
        };
        picker.follow_color(theme::parse_hex_color("#808080").unwrap());
        assert!((picker.hue - 0.33).abs() < 1e-5);
        assert!(picker.sat.abs() < 1e-5);

        // A colored one takes over the hue as well.
        picker.follow_color(theme::parse_hex_color("#FF0000").unwrap());
        assert!(picker.hue.abs() < 1e-5 || (picker.hue - 1.0).abs() < 1e-5);
    }

    #[test]
    fn split_handle_slow_drags_accumulate_past_the_emit_threshold() {
        use iced::widget::canvas::Program as _;

        let program = SplitHandleProgram {
            axis: SplitAxis::Vertical { left_col: 0 },
            edit_mode: true,
            palette: palette(ThemeMode::Dark),
        };
        let mut state = SplitHandleState::default();
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
        let at = |x: f32| mouse::Cursor::Available(Point::new(x, 10.0));
        let moved = |x: f32| {
            canvas::Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(x, 10.0),
            })
        };

        // Press at x=10 (starts the drag; no message).
        let (status, msg) = program.update(
            &mut state,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            bounds,
            at(10.0),
        );
        assert_eq!(status, Status::Captured);
        assert!(msg.is_none());

        // Sub-threshold moves emit nothing and must not lose distance.
        for x in [10.2, 10.4] {
            let (status, msg) = program.update(&mut state, moved(x), bounds, at(x));
            assert_eq!(status, Status::Captured);
            assert!(msg.is_none(), "0.4px from anchor must not emit yet");
        }

        // Crossing 0.5px from the ORIGINAL anchor emits the full delta.
        let (_, msg) = program.update(&mut state, moved(10.6), bounds, at(10.6));
        assert!(matches!(
            msg,
            Some(UiMessage::ResizeColumns { left_col: 0, delta_px }) if (delta_px - 0.6).abs() < 1e-4
        ));
    }
}
