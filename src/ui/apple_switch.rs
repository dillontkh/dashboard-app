//! Custom macOS-style pill toggle switch widget with scroll-aware touch hit-testing.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::border::Radius;
use iced::mouse;
use iced::touch;
use iced::{
    Background, Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size,
    Theme, Vector,
};

use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;

/// Custom macOS-style pill toggle switch (replaces iced's bulky default toggler).
pub struct AppleSwitch {
    checked: bool,
    palette: AppPalette,
    is_light_surface: bool,
    on_toggle: fn(bool) -> UiMessage,
}

impl AppleSwitch {
    const WIDTH: f32 = 38.0;
    const HEIGHT: f32 = 22.0;

    pub fn new(
        checked: bool,
        palette: AppPalette,
        is_light_surface: bool,
        on_toggle: fn(bool) -> UiMessage,
    ) -> Self {
        Self {
            checked,
            palette,
            is_light_surface,
            on_toggle,
        }
    }

    fn handle_event(
        &self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, UiMessage>,
    ) -> iced::event::Status {
        let bounds = layout.bounds();
        // Inside scrollables, raw `position` in touch events stays window-space while
        // `bounds` is content-space; `cursor` is already scroll-translated by iced.
        let activated = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => cursor.is_over(bounds),
            _ => false,
        };
        if activated {
            shell.publish((self.on_toggle)(!self.checked));
            iced::event::Status::Captured
        } else {
            iced::event::Status::Ignored
        }
    }
}

impl Widget<UiMessage, Theme, Renderer> for AppleSwitch {
    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fixed(Self::WIDTH),
            height: Length::Fixed(Self::HEIGHT),
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Self::WIDTH, Self::HEIGHT)
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, UiMessage>,
        _viewport: &Rectangle,
    ) -> iced::event::Status {
        self.handle_event(&event, layout, cursor, shell)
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
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        let bounds = layout.bounds();
        let hovered = cursor.is_over(bounds);

        let track_bg = if self.checked {
            if hovered {
                self.palette.accent_hover
            } else {
                self.palette.accent_blue
            }
        } else if self.is_light_surface {
            if hovered {
                Color::from_rgb8(0xC2, 0xC2, 0xC8)
            } else {
                Color::from_rgb8(0xD4, 0xD4, 0xDA)
            }
        } else if hovered {
            Color::from_rgb8(0x48, 0x48, 0x52)
        } else {
            Color::from_rgb8(0x3A, 0x3A, 0x42)
        };

        let track_border = if self.checked || self.is_light_surface {
            Color::TRANSPARENT
        } else {
            Color::from_rgb8(0x4E, 0x4E, 0x58)
        };

        renderer.fill_quad(
            Quad {
                bounds,
                border: Border {
                    color: track_border,
                    width: if self.checked || self.is_light_surface {
                        0.0
                    } else {
                        1.0
                    },
                    radius: Radius::from(Self::HEIGHT * 0.5),
                },
                shadow: Shadow::default(),
            },
            Background::Color(track_bg),
        );

        let inset = 2.0;
        let knob_d = Self::HEIGHT - inset * 2.0;
        let knob_x = if self.checked {
            bounds.x + bounds.width - inset - knob_d
        } else {
            bounds.x + inset
        };
        let knob_y = bounds.y + inset;

        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(Point::new(knob_x, knob_y), Size::new(knob_d, knob_d)),
                border: Border {
                    color: theme::with_alpha(Color::BLACK, 0.12),
                    width: 0.5,
                    radius: Radius::from(knob_d * 0.5),
                },
                shadow: Shadow {
                    color: theme::with_alpha(Color::BLACK, 0.22),
                    offset: Vector::new(0.0, 1.0),
                    blur_radius: 3.0,
                },
            },
            Background::Color(Color::WHITE),
        );
    }
}

impl From<AppleSwitch> for Element<'_, UiMessage> {
    fn from(sw: AppleSwitch) -> Self {
        Element::new(sw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeMode;

    #[test]
    fn touch_tap_inside_scrolled_container_toggles_switch() {
        let sw = AppleSwitch::new(
            false,
            theme::palette(ThemeMode::Dark),
            false,
            UiMessage::SetFrostedGlass,
        );
        let node = layout::Node::new(Size::new(AppleSwitch::WIDTH, AppleSwitch::HEIGHT));
        let layout = Layout::with_offset(Vector::new(100.0, 420.0), &node);
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);

        let status = sw.handle_event(
            &Event::Touch(touch::Event::FingerPressed {
                id: touch::Finger(1),
                position: Point::new(110.0, 40.0),
            }),
            layout,
            mouse::Cursor::Available(Point::new(110.0, 430.0)),
            &mut shell,
        );
        assert_eq!(status, iced::event::Status::Captured);
        assert!(matches!(
            messages.as_slice(),
            [UiMessage::SetFrostedGlass(true)]
        ));
    }
}
