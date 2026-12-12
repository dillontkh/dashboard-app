//! Circular HSV color picker: a hue ring with a saturation/value square in
//! the middle. Built as a custom low-level widget (same pattern as the volume
//! slider) because the ring needs stroked arc geometry and gradient fills.
//!
//! The widget is stateless with respect to the color itself: the app owns the
//! current hue/sat/val (so hue survives drags through gray) and applies the
//! picked values to the selected config field via `UiMessage`.

use iced::touch;
use iced::widget::canvas::{self, Canvas, Gradient};
use iced::{Color, Element, Length, Point, Rectangle, Size, Theme};
use std::sync::{Arc, Mutex};

use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;

/// Fixed picker size (square).
pub const SIZE: f32 = 220.0;
/// Height of the sticky pane card: picker + padding + hex line + action row.
pub const PICKER_CARD_HEIGHT: f32 = 310.0;
/// Gap kept between the viewport top and the pinned picker card.
pub const STICKY_TOP_GAP: f32 = 14.0;
/// Gap kept between the pinned card and the bottom of the color section.
pub const STICKY_BOTTOM_GAP: f32 = 8.0;
/// Outer radius of the hue ring.
const RING_OUT: f32 = SIZE / 2.0 - 2.0;
/// Inner radius of the hue ring.
const RING_IN: f32 = RING_OUT - 22.0;
/// Mid radius where the hue thumb rides.
const RING_MID: f32 = (RING_OUT + RING_IN) / 2.0;
/// Half side length of the inner saturation/value square.
const SQUARE_HALF: f32 = RING_IN - 12.0;
const RING_STROKE: f32 = RING_OUT - RING_IN;

/// Which part of the picker a drag is manipulating.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Region {
    Ring,
    Square,
}

/// Per-widget drag state (lives in the widget tree across redraws).
#[derive(Debug, Default)]
pub struct PickerState {
    dragging: Option<Region>,
    active_finger: Option<touch::Finger>,
}

pub struct ColorPickerWidget {
    /// (hue, saturation, value), each 0..=1.
    hsv: (f32, f32, f32),
    _palette: AppPalette,
}

impl ColorPickerWidget {
    pub fn new(hsv: (f32, f32, f32), palette: AppPalette) -> Self {
        Self {
            hsv,
            _palette: palette,
        }
    }

    fn hue_from_pos(&self, center: Point, pos: Point) -> f32 {
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        // Normalized angle (clockwise from +x); matches the draw mapping.
        ((dy.atan2(dx) / std::f32::consts::TAU) + 1.0) % 1.0
    }

    fn sv_from_pos(&self, center: Point, pos: Point) -> (f32, f32) {
        let side = SQUARE_HALF * 2.0;
        let s = ((pos.x - (center.x - SQUARE_HALF)) / side).clamp(0.0, 1.0);
        let v = 1.0 - ((pos.y - (center.y - SQUARE_HALF)) / side).clamp(0.0, 1.0);
        (s, v)
    }

    fn region_at(&self, center: Point, pos: Point) -> Option<Region> {
        let d = {
            let v = pos - center;
            (v.x * v.x + v.y * v.y).sqrt()
        };
        let in_ring = (RING_IN..=RING_OUT).contains(&d);
        let in_square = (center.x - SQUARE_HALF..=center.x + SQUARE_HALF).contains(&pos.x)
            && (center.y - SQUARE_HALF..=center.y + SQUARE_HALF).contains(&pos.y);
        if in_ring {
            Some(Region::Ring)
        } else if in_square {
            Some(Region::Square)
        } else {
            None
        }
    }

    /// Window-level event positions are absolute; the geometry (center, ring,
    /// square) is expressed in widget-local coordinates like `draw_scene`.
    fn to_local(bounds: Rectangle, pos: Point) -> Point {
        Point::new(pos.x - bounds.x, pos.y - bounds.y)
    }

    fn handle_input(
        &self,
        state: &mut PickerState,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> (iced::event::Status, Option<UiMessage>) {
        // All positions below are widget-local.
        let center = Point::new(SIZE / 2.0, SIZE / 2.0);
        let mut status = iced::event::Status::Ignored;

        let emit = |state: &PickerState, pos: Point| -> Option<UiMessage> {
            match state.dragging {
                Some(Region::Ring) => {
                    Some(UiMessage::ColorPickedHue(self.hue_from_pos(center, pos)))
                }
                Some(Region::Square) => {
                    let (s, v) = self.sv_from_pos(center, pos);
                    Some(UiMessage::ColorPickedSv { s, v })
                }
                None => None,
            }
        };

        match event {
            canvas::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    if let Some(region) = self.region_at(center, pos) {
                        state.dragging = Some(region);
                        // Act immediately on press, not only on the first move.
                        let msg = match region {
                            Region::Ring => {
                                UiMessage::ColorPickedHue(self.hue_from_pos(center, pos))
                            }
                            Region::Square => {
                                let (s, v) = self.sv_from_pos(center, pos);
                                UiMessage::ColorPickedSv { s, v }
                            }
                        };
                        return (iced::event::Status::Captured, Some(msg));
                    }
                }
            }
            canvas::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                if state.dragging.is_some() {
                    status = iced::event::Status::Captured;
                    let msg = emit(state, Self::to_local(bounds, position));
                    if let Some(msg) = msg {
                        return (status, Some(msg));
                    }
                }
            }
            canvas::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                if state.dragging.take().is_some() {
                    status = iced::event::Status::Captured;
                }
            }
            canvas::Event::Touch(iced::touch::Event::FingerPressed { id, position, .. }) => {
                let pos = Self::to_local(bounds, position);
                if let Some(region) = self.region_at(center, pos) {
                    // Single-finger widget; remember the finger by overwriting the drag.
                    state.dragging = Some(region);
                    state.active_finger = Some(id);
                    let msg = match region {
                        Region::Ring => UiMessage::ColorPickedHue(self.hue_from_pos(center, pos)),
                        Region::Square => {
                            let (s, v) = self.sv_from_pos(center, pos);
                            UiMessage::ColorPickedSv { s, v }
                        }
                    };
                    return (iced::event::Status::Captured, Some(msg));
                }
            }
            canvas::Event::Touch(iced::touch::Event::FingerMoved { id, position, .. })
                if state.active_finger == Some(id) =>
            {
                if let Some(msg) = emit(state, Self::to_local(bounds, position)) {
                    return (iced::event::Status::Captured, Some(msg));
                }
            }
            canvas::Event::Touch(
                iced::touch::Event::FingerLifted { id, .. }
                | iced::touch::Event::FingerLost { id, .. },
            ) if state.active_finger == Some(id) => {
                state.active_finger = None;
                if state.dragging.take().is_some() {
                    status = iced::event::Status::Captured;
                }
            }
            _ => {}
        }

        (status, None)
    }

    fn draw_scene(&self, frame: &mut canvas::Frame) {
        let center = Point::new(SIZE / 2.0, SIZE / 2.0);
        let (h, s, v) = self.hsv;

        // Hue ring: 60 stroked arc segments, each a solid hue color.
        let segments = 60;
        for i in 0..segments {
            let start = (i as f32) / segments as f32 * std::f32::consts::TAU;
            let end = ((i + 1) as f32) / segments as f32 * std::f32::consts::TAU;
            let color = theme::hsv_to_rgb((i as f32 + 0.5) / segments as f32, 1.0, 1.0);
            let path = canvas::Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius: RING_MID,
                    start_angle: iced::Radians(start),
                    end_angle: iced::Radians(end + 0.004),
                });
            });
            frame.stroke(
                &path,
                canvas::Stroke::default()
                    .with_color(color)
                    .with_width(RING_STROKE),
            );
        }

        // Saturation/value square: horizontal white -> hue gradient, overlaid
        // with a vertical transparent -> black gradient.
        let sq_origin = Point::new(center.x - SQUARE_HALF, center.y - SQUARE_HALF);
        let sq_size = Size::new(SQUARE_HALF * 2.0, SQUARE_HALF * 2.0);
        let hue_color = theme::hsv_to_rgb(h, 1.0, 1.0);
        let sv_grad = canvas::gradient::Linear::new(
            Point::new(sq_origin.x, 0.0),
            Point::new(sq_origin.x + sq_size.width, 0.0),
        )
        .add_stop(0.0, Color::WHITE)
        .add_stop(1.0, hue_color);
        frame.fill_rectangle(sq_origin, sq_size, Gradient::Linear(sv_grad));
        let shade_grad = canvas::gradient::Linear::new(
            Point::new(0.0, sq_origin.y),
            Point::new(0.0, sq_origin.y + sq_size.height),
        )
        .add_stop(
            0.0,
            Color {
                a: 0.0,
                ..Color::BLACK
            },
        )
        .add_stop(1.0, Color::BLACK);
        frame.fill_rectangle(sq_origin, sq_size, Gradient::Linear(shade_grad));

        frame.stroke(
            &canvas::Path::rectangle(sq_origin, sq_size),
            canvas::Stroke::default()
                .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.18))
                .with_width(1.0),
        );

        // Hue thumb.
        let hue_angle = h * std::f32::consts::TAU;
        let hue_pos = Point::new(
            center.x + hue_angle.cos() * RING_MID,
            center.y + hue_angle.sin() * RING_MID,
        );
        let hue_thumb = canvas::Path::circle(hue_pos, 7.5);
        frame.stroke(
            &hue_thumb,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))
                .with_width(5.0),
        );
        frame.stroke(
            &hue_thumb,
            canvas::Stroke::default()
                .with_color(Color::WHITE)
                .with_width(2.5),
        );

        // SV thumb at the current (s, v) position, filled with the picked color.
        let sv_pos = Point::new(
            center.x - SQUARE_HALF + s * SQUARE_HALF * 2.0,
            center.y + SQUARE_HALF - v * SQUARE_HALF * 2.0,
        );
        let picked = theme::hsv_to_rgb(h, s, v);
        frame.fill(&canvas::Path::circle(sv_pos, 6.5), picked);
        frame.stroke(
            &canvas::Path::circle(sv_pos, 7.5),
            canvas::Stroke::default()
                .with_color(if v > 0.4 { Color::BLACK } else { Color::WHITE })
                .with_width(2.0),
        );
    }
}

impl canvas::Program<UiMessage> for ColorPickerWidget {
    type State = PickerState;

    fn update(
        &self,
        state: &mut Self::State,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> (iced::event::Status, Option<UiMessage>) {
        self.handle_input(state, event, bounds, cursor)
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        self.draw_scene(&mut frame);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if cursor.is_over(bounds) {
            iced::mouse::Interaction::Crosshair
        } else {
            iced::mouse::Interaction::default()
        }
    }
}

impl From<ColorPickerWidget> for Element<'_, UiMessage> {
    fn from(widget: ColorPickerWidget) -> Self {
        Element::new(
            Canvas::new(widget)
                .width(Length::Fixed(SIZE))
                .height(Length::Fixed(SIZE)),
        )
    }
}

/// Vertical offset that keeps the picker card pinned near the top of the
/// viewport while its color section is on screen: it "sticks" once the section
/// scrolls up, and stops at the section's bottom so it can never overlap
/// content that comes after the color settings.
///
/// - `scroll_y` — current scroll offset of the Appearance tab's scrollable.
/// - `viewport_top` — window-space y of the scrollable's viewport.
/// - `pane_top` / `pane_bottom` — window-space y of the sticky pane (probed
///   from the layout), i.e. the color section's top and bottom edges.
pub fn sticky_offset(scroll_y: f32, viewport_top: f32, pane_top: f32, pane_bottom: f32) -> f32 {
    let pinned = viewport_top + scroll_y + STICKY_TOP_GAP - pane_top;
    let max = (pane_bottom - pane_top - PICKER_CARD_HEIGHT - STICKY_BOTTOM_GAP).max(0.0);
    pinned.clamp(0.0, max)
}

/// Invisible canvas that reports its laid-out bounds (window-space top and
/// bottom) into shared state every frame. Used to measure where the color
/// section starts and ends, so the sticky offset can be computed.
pub struct BoundsProbe {
    pub cell: Arc<Mutex<Option<(f32, f32)>>>,
}

impl canvas::Program<UiMessage> for BoundsProbe {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let _ = &mut frame; // no visible geometry; the frame keeps the renderer happy
        if let Ok(mut cell) = self.cell.lock() {
            *cell = Some((bounds.y, bounds.y + bounds.height));
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        iced::mouse::Interaction::default()
    }
}

impl From<BoundsProbe> for Element<'_, UiMessage> {
    fn from(probe: BoundsProbe) -> Self {
        Element::new(Canvas::new(probe).width(Length::Fill).height(Length::Fill))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticky_offset_pins_then_caps() {
        let (pane_top, pane_bottom) = (100.0, 900.0); // 800 tall

        // Section not yet scrolled to the viewport top: no pinning.
        assert_eq!(sticky_offset(0.0, 0.0, pane_top, pane_bottom), 0.0);
        assert_eq!(sticky_offset(50.0, 0.0, pane_top, pane_bottom), 0.0);

        // Once scrolled past the section top, the card pins at the gap: offset
        // grows with scroll to cancel the content's upward movement.
        assert_eq!(sticky_offset(200.0, 0.0, pane_top, pane_bottom), 114.0);

        // Cap: stops at the section bottom (800 - 310 - 8), so the picker can
        // never overlap content below the color section.
        assert_eq!(sticky_offset(10_000.0, 0.0, pane_top, pane_bottom), 482.0);

        // Pane smaller than the card: never pinned.
        assert_eq!(sticky_offset(1_000.0, 0.0, 100.0, 200.0), 0.0);
    }
}
