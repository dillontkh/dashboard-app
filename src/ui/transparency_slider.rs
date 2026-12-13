//! A palette-styled drag slider for the Transparency Mode settings, following
//! the same widget design and interaction model as the dashboard's volume
//! slider (mouse press-drag-release plus touch finger tracking). Uses the
//! low-level widget API rather than iced's built-in `Slider`, which misbehaves
//! in the settings layout (snapping to extremes while dragging).

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::border::{Border, Radius};
use iced::mouse;
use iced::touch;
use iced::{
    Background, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
    Vector,
};

use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;

#[derive(Debug, Default)]
struct TransparencySliderState {
    dragging_mouse: bool,
    active_finger: Option<touch::Finger>,
    last_emitted: f32,
}

impl TransparencySliderState {
    fn new() -> Self {
        Self {
            last_emitted: -1.0,
            ..Self::default()
        }
    }
}

pub struct TransparencySliderWidget {
    value: f32,
    palette: AppPalette,
    on_change: fn(f32) -> UiMessage,
}

impl TransparencySliderWidget {
    pub fn new(value: f32, palette: AppPalette, on_change: fn(f32) -> UiMessage) -> Self {
        Self {
            value: value.clamp(0.0, 1.0),
            palette,
            on_change,
        }
    }

    /// Radius of the thumb knob.
    fn thumb_r(&self) -> f32 {
        12.0
    }

    /// Horizontal inset that keeps the thumb inside the widget at 0% and 100%.
    fn thumb_pad(&self) -> f32 {
        self.thumb_r() + 2.0
    }

    /// Track thickness, matching the volume slider's chunky touch target.
    fn track_h(&self) -> f32 {
        16.0
    }

    fn value_from_pos(&self, bounds: Rectangle, pos: Point) -> f32 {
        let pad = self.thumb_pad();
        let usable = (bounds.width - pad * 2.0).max(1.0);
        ((pos.x - bounds.x - pad) / usable).clamp(0.0, 1.0)
    }

    fn maybe_emit(state: &mut TransparencySliderState, val: f32) -> Option<f32> {
        if (val - state.last_emitted).abs() >= 0.005 || val <= 0.001 || val >= 0.999 {
            state.last_emitted = val;
            Some((val.clamp(0.0, 1.0) * 100.0).round() / 100.0)
        } else {
            None
        }
    }
}

impl Widget<UiMessage, Theme, Renderer> for TransparencySliderWidget {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<TransparencySliderState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(TransparencySliderState::new())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fixed(30.0),
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(30.0))
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, UiMessage>,
        _viewport: &Rectangle,
    ) -> iced::event::Status {
        let state = tree.state.downcast_mut::<TransparencySliderState>();
        let bounds = layout.bounds();

        match event {
            Event::Mouse(mouse_evt) => match mouse_evt {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    if let Some(pos) = cursor.position_in(bounds) {
                        state.dragging_mouse = true;
                        let pad = self.thumb_pad();
                        let usable = (bounds.width - pad * 2.0).max(1.0);
                        let val = ((pos.x - pad) / usable).clamp(0.0, 1.0);
                        state.last_emitted = val;
                        shell.publish((self.on_change)(val));
                        return iced::event::Status::Captured;
                    }
                }
                mouse::Event::CursorMoved { position } if state.dragging_mouse => {
                    let val = self.value_from_pos(bounds, position);
                    if let Some(msg) = Self::maybe_emit(state, val) {
                        shell.publish((self.on_change)(msg));
                    }
                    return iced::event::Status::Captured;
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) if state.dragging_mouse => {
                    state.dragging_mouse = false;
                    return iced::event::Status::Captured;
                }
                _ => {}
            },
            Event::Touch(touch_evt) => match touch_evt {
                touch::Event::FingerPressed { id, position } => {
                    if bounds.contains(position) {
                        state.active_finger = Some(id);
                        let val = self.value_from_pos(bounds, position);
                        state.last_emitted = val;
                        shell.publish((self.on_change)(val));
                        return iced::event::Status::Captured;
                    }
                }
                touch::Event::FingerMoved { id, position } if state.active_finger == Some(id) => {
                    let val = self.value_from_pos(bounds, position);
                    if let Some(msg) = Self::maybe_emit(state, val) {
                        shell.publish((self.on_change)(msg));
                    }
                    return iced::event::Status::Captured;
                }
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }
                    if state.active_finger == Some(id) =>
                {
                    state.active_finger = None;
                    return iced::event::Status::Captured;
                }
                _ => {}
            },
            // Alt-Tab mid-drag: the release will never arrive. Release is
            // silent for this slider (values publish live), so just clear
            // the drag flags.
            Event::Window(iced::window::Event::Unfocused) => {
                let mut ended = false;
                if state.dragging_mouse {
                    state.dragging_mouse = false;
                    ended = true;
                }
                if state.active_finger.is_some() {
                    state.active_finger = None;
                    ended = true;
                }
                if ended {
                    return iced::event::Status::Captured;
                }
            }
            _ => {}
        }

        iced::event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        let bounds = layout.bounds();
        let w = bounds.width;
        let h = bounds.height;
        let pad = self.thumb_pad();
        let usable_w = (w - pad * 2.0).max(1.0);
        let track_h = self.track_h();
        let track_y = bounds.y + (h - track_h) * 0.5;
        let thumb_r = self.thumb_r();
        let track_x = bounds.x + pad;

        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(Point::new(track_x, track_y), Size::new(usable_w, track_h)),
                border: Border {
                    radius: Radius::from(track_h * 0.5),
                    ..Border::default()
                },
                shadow: Shadow::default(),
            },
            Background::Color(self.palette.border_strong),
        );

        let frac = self.value.clamp(0.0, 1.0);
        let fill_w = usable_w * frac;
        if fill_w > 1.0 {
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(track_x, track_y),
                        Size::new(fill_w, track_h),
                    ),
                    border: Border {
                        radius: Radius::from(track_h * 0.5),
                        ..Border::default()
                    },
                    shadow: Shadow::default(),
                },
                Background::Color(self.palette.accent_blue),
            );
        }

        let thumb_x = track_x + fill_w;
        let thumb_y = bounds.y + h * 0.5;
        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(
                    Point::new(thumb_x - thumb_r, thumb_y - thumb_r),
                    Size::new(thumb_r * 2.0, thumb_r * 2.0),
                ),
                border: Border {
                    radius: Radius::from(thumb_r),
                    ..Border::default()
                },
                shadow: Shadow {
                    color: theme::with_alpha(Color::BLACK, 0.16),
                    offset: Vector::new(0.0, 1.0),
                    blur_radius: 2.0,
                },
            },
            Background::Color(self.palette.text_primary),
        );
    }
}

impl From<TransparencySliderWidget> for Element<'_, UiMessage> {
    fn from(widget: TransparencySliderWidget) -> Self {
        Element::new(widget)
    }
}
