//! Shared low-level horizontal pill slider widget with mutually exclusive mouse/touch dragging.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::border::{Border, Radius};
use iced::mouse;
use iced::touch;
use iced::{
    Background, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
};

use crate::ui::UiMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragInput {
    Mouse,
    Touch(touch::Finger),
}

#[derive(Debug)]
struct SliderState {
    drag: Option<DragInput>,
    last_emitted: f32,
}

impl Default for SliderState {
    fn default() -> Self {
        Self {
            drag: None,
            last_emitted: -1.0,
        }
    }
}

pub(super) struct PillSliderSpec {
    pub value: f32,
    pub enabled: bool,
    pub height: Length,
    pub thumb_radius: f32,
    pub track_height: f32,
    pub track_color: Color,
    pub active_color: Color,
    pub thumb_color: Color,
    pub thumb_border: Border,
    pub thumb_shadow: Shadow,
    pub emit_step: f32,
    /// Optional quantization step multiplier (e.g. `100.0` rounds to `0.01`).
    pub quantize: Option<f32>,
    pub on_change: fn(f32) -> UiMessage,
    pub on_release: Option<UiMessage>,
}

impl PillSliderSpec {
    fn thumb_pad(&self) -> f32 {
        self.thumb_radius + 2.0
    }

    fn normalized_value(&self) -> f32 {
        if self.value.is_finite() {
            self.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn raw_from_local_x(&self, width: f32, local_x: f32) -> f32 {
        let pad = self.thumb_pad();
        let usable = (width - pad * 2.0).max(1.0);
        ((local_x - pad) / usable).clamp(0.0, 1.0)
    }

    fn quantize(&self, raw: f32) -> f32 {
        let clamped = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match self.quantize {
            Some(scale) => (clamped * scale).round() / scale,
            None => clamped,
        }
    }

    fn emit_press(&self, state: &mut SliderState, width: f32, local_x: f32) -> UiMessage {
        let raw = self.raw_from_local_x(width, local_x);
        state.last_emitted = raw;
        (self.on_change)(self.quantize(raw))
    }

    fn maybe_emit_move(
        &self,
        state: &mut SliderState,
        bounds: Rectangle,
        pos: Point,
    ) -> Option<UiMessage> {
        let raw = self.raw_from_local_x(bounds.width, pos.x - bounds.x);
        if (raw - state.last_emitted).abs() >= self.emit_step || raw <= 0.001 || raw >= 0.999 {
            state.last_emitted = raw;
            Some((self.on_change)(self.quantize(raw)))
        } else {
            None
        }
    }

    fn handle_event(
        &self,
        state: &mut SliderState,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, UiMessage>,
    ) -> iced::event::Status {
        if !self.enabled {
            state.drag = None;
            return iced::event::Status::Ignored;
        }

        let bounds = layout.bounds();

        match event {
            Event::Mouse(mouse_evt) => match mouse_evt {
                mouse::Event::ButtonPressed(mouse::Button::Left) if state.drag.is_none() => {
                    if let Some(pos) = cursor.position_in(bounds) {
                        state.drag = Some(DragInput::Mouse);
                        shell.publish(self.emit_press(state, bounds.width, pos.x));
                        return iced::event::Status::Captured;
                    }
                }
                mouse::Event::CursorMoved { position } if state.drag == Some(DragInput::Mouse) => {
                    if let Some(msg) = self.maybe_emit_move(state, bounds, *position) {
                        shell.publish(msg);
                    }
                    return iced::event::Status::Captured;
                }
                mouse::Event::ButtonReleased(mouse::Button::Left)
                    if state.drag == Some(DragInput::Mouse) =>
                {
                    state.drag = None;
                    if let Some(msg) = &self.on_release {
                        shell.publish(msg.clone());
                    }
                    return iced::event::Status::Captured;
                }
                _ => {}
            },
            Event::Touch(touch_evt) => match touch_evt {
                touch::Event::FingerPressed { id, .. } if state.drag.is_none() => {
                    if let Some(pos) = cursor.position_in(bounds) {
                        state.drag = Some(DragInput::Touch(*id));
                        shell.publish(self.emit_press(state, bounds.width, pos.x));
                        return iced::event::Status::Captured;
                    }
                }
                touch::Event::FingerMoved { id, position }
                    if state.drag == Some(DragInput::Touch(*id)) =>
                {
                    let local_or_window = cursor.position_in(bounds).map_or_else(
                        || *position,
                        |local| Point::new(bounds.x + local.x, bounds.y + local.y),
                    );
                    if let Some(msg) = self.maybe_emit_move(state, bounds, local_or_window) {
                        shell.publish(msg);
                    }
                    return iced::event::Status::Captured;
                }
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }
                    if state.drag == Some(DragInput::Touch(*id)) =>
                {
                    state.drag = None;
                    if let Some(msg) = &self.on_release {
                        shell.publish(msg.clone());
                    }
                    return iced::event::Status::Captured;
                }
                _ => {}
            },
            Event::Window(iced::window::Event::Unfocused) => {
                if state.drag.take().is_some() {
                    if let Some(msg) = &self.on_release {
                        shell.publish(msg.clone());
                    }
                    return iced::event::Status::Captured;
                }
            }
            _ => {}
        }

        iced::event::Status::Ignored
    }
}

impl Widget<UiMessage, Theme, Renderer> for PillSliderSpec {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SliderState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SliderState::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: self.height,
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, self.height)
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
        let state = tree.state.downcast_mut::<SliderState>();
        self.handle_event(state, &event, layout, cursor, shell)
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<SliderState>();
        if self.enabled && (state.drag == Some(DragInput::Mouse) || cursor.is_over(layout.bounds()))
        {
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
        let pad = self.thumb_pad();
        let usable_w = (bounds.width - pad * 2.0).max(1.0);
        let track_y = bounds.y + (bounds.height - self.track_height) * 0.5;
        let track_x = bounds.x + pad;

        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(
                    Point::new(track_x, track_y),
                    Size::new(usable_w, self.track_height),
                ),
                border: Border {
                    radius: Radius::from(self.track_height * 0.5),
                    ..Border::default()
                },
                shadow: Shadow::default(),
            },
            Background::Color(self.track_color),
        );

        let frac = self.normalized_value();
        let fill_w = usable_w * frac;
        if fill_w > 1.0 {
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(track_x, track_y),
                        Size::new(fill_w, self.track_height),
                    ),
                    border: Border {
                        radius: Radius::from(self.track_height * 0.5),
                        ..Border::default()
                    },
                    shadow: Shadow::default(),
                },
                Background::Color(self.active_color),
            );
        }

        let thumb_x = track_x + fill_w;
        let thumb_y = bounds.y + bounds.height * 0.5;
        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(
                    Point::new(thumb_x - self.thumb_radius, thumb_y - self.thumb_radius),
                    Size::new(self.thumb_radius * 2.0, self.thumb_radius * 2.0),
                ),
                border: self.thumb_border,
                shadow: self.thumb_shadow,
            },
            Background::Color(self.thumb_color),
        );
    }
}

impl From<PillSliderSpec> for Element<'_, UiMessage> {
    fn from(widget: PillSliderSpec) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_spec(enabled: bool, quantize: Option<f32>) -> PillSliderSpec {
        PillSliderSpec {
            value: 0.5,
            enabled,
            height: Length::Fixed(24.0),
            thumb_radius: 8.0,
            track_height: 4.0,
            track_color: Color::BLACK,
            active_color: Color::WHITE,
            thumb_color: Color::WHITE,
            thumb_border: Border::default(),
            thumb_shadow: Shadow::default(),
            emit_step: 0.005,
            quantize,
            on_change: UiMessage::SetBackgroundTransparency,
            on_release: None,
        }
    }

    #[test]
    fn disabled_slider_clears_active_drag_state() {
        let enabled_spec = make_spec(true, Some(100.0));
        let mut state = SliderState::default();
        let node = layout::Node::new(Size::new(120.0, 24.0));
        let layout = Layout::new(&node);
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);

        let _ = enabled_spec.handle_event(
            &mut state,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            layout,
            mouse::Cursor::Available(Point::new(60.0, 12.0)),
            &mut shell,
        );
        assert!(state.drag.is_some());

        let disabled_spec = make_spec(false, Some(100.0));
        let _ = disabled_spec.handle_event(
            &mut state,
            &Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(80.0, 12.0),
            }),
            layout,
            mouse::Cursor::Available(Point::new(80.0, 12.0)),
            &mut shell,
        );
        assert!(state.drag.is_none());
    }

    #[test]
    fn touch_press_respects_scroll_translated_cursor_and_quantizes() {
        let spec = make_spec(true, Some(100.0));
        let mut state = SliderState::default();
        let content_node = layout::Node::new(Size::new(120.0, 24.0));
        let layout = Layout::with_offset(iced::Vector::new(0.0, 500.0), &content_node);

        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);

        let status = spec.handle_event(
            &mut state,
            &Event::Touch(touch::Event::FingerPressed {
                id: touch::Finger(1),
                position: Point::new(50.0, 100.0),
            }),
            layout,
            mouse::Cursor::Available(Point::new(50.0, 512.0)),
            &mut shell,
        );
        assert_eq!(status, iced::event::Status::Captured);
        assert_eq!(messages.len(), 1);
        if let UiMessage::SetBackgroundTransparency(v) = messages[0] {
            assert!(((v * 100.0).round() - v * 100.0).abs() < 1e-5);
        } else {
            panic!("unexpected message");
        }
    }
}
