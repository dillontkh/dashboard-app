//! Circular HSV color picker: a hue ring with a saturation/value square in
//! the middle. Built as a custom low-level widget (same pattern as the volume
//! slider) because the ring needs stroked arc geometry and gradient fills.
//!
//! The widget is stateless with respect to the color itself: the app owns the
//! current hue/sat/val (so hue survives drags through gray) and applies the
//! picked values to the selected config field via `UiMessage`.
//!
//! It lives inside a `scrollable`, which hands its content the *raw* window
//! positions in the event, but a *scroll-translated* `cursor` next to an
//! *un-scrolled* `bounds`. Pointer positions are therefore always read from
//! `cursor.position_in(bounds)`. Taking them off the event instead describes
//! where the pointer would be if the page had not scrolled, so a drag would
//! land short by the scroll offset — the thumbs "sticking" to the top as soon
//! as the page had moved.

use std::sync::{Arc, Mutex};

use iced::touch;
use iced::widget::canvas::{self, Canvas, Gradient};
use iced::{Color, Element, Length, Point, Rectangle, Size, Theme, Vector};

use crate::theme;
use crate::ui::UiMessage;
use std::f32::consts::{SQRT_2, TAU};

/// Fixed picker size (square).
pub const SIZE: f32 = 160.0;
/// Height of the sticky pane card: picker + padding + hex line + action row.
pub const PICKER_CARD_HEIGHT: f32 = 250.0;
/// Gap kept between the viewport top and the pinned picker card.
pub const STICKY_TOP_GAP: f32 = 14.0;
/// Gap kept between the pinned card and the bottom of the color section.
pub const STICKY_BOTTOM_GAP: f32 = 8.0;
/// Outer radius of the hue ring.
const RING_OUT: f32 = SIZE / 2.0 - 2.0;
/// Inner radius of the hue ring.
const RING_IN: f32 = RING_OUT - 18.0;
/// Mid radius where the hue thumb rides.
const RING_MID: f32 = (RING_OUT + RING_IN) / 2.0;
/// Width of the dark halo drawn around the hue thumb.
const HUE_THUMB_HALO: f32 = 4.0;
/// Radius of the hue thumb's circle; the halo extends half its width beyond.
const HUE_THUMB_RADIUS: f32 = 6.5;
/// Width of the dark halo around the saturation/value thumb.
const SV_THUMB_HALO: f32 = 3.5;
/// Width of the saturation/value thumb's outline.
const SV_THUMB_STROKE: f32 = 2.0;
/// Radius of the saturation/value thumb's circle; the halo extends half
/// its width beyond.
const SV_THUMB_RADIUS: f32 = 7.5;
/// Clearance kept between the corners of the square — thumb included — and
/// the inner edge of the hue ring, so the square never covers the ring.
const SQUARE_CORNER_GAP: f32 = 10.0;
/// Half side length of the saturation/value square: the largest square that
/// fits inside the ring, i.e. inscribed in the circle of radius
/// `RING_IN - SQUARE_CORNER_GAP` (its corners are the points closest to it).
const SQUARE_HALF: f32 = (RING_IN - SQUARE_CORNER_GAP) / SQRT_2;
const RING_STROKE: f32 = RING_OUT - RING_IN;

// The constants above are tied together by a few invariants. Check them at
// compile time, so a tweak that breaks the layout — a square grown back over
// the ring, a thumb spilling off the canvas — fails the build outright.
const _: () = {
    assert!(
        SQUARE_HALF * SQRT_2 + SV_THUMB_RADIUS + SV_THUMB_HALO / 2.0 <= RING_IN,
        "the SV square, thumb halo included, must stay clear of the hue ring"
    );
    assert!(
        RING_MID + HUE_THUMB_RADIUS + HUE_THUMB_HALO / 2.0 <= RING_OUT,
        "the hue thumb must not spill past the ring"
    );
    assert!(
        RING_MID - HUE_THUMB_RADIUS - HUE_THUMB_HALO / 2.0 >= RING_IN,
        "the hue thumb must not reach into the square"
    );
    assert!(SQUARE_HALF > 0.0, "the SV square must have an area");
    assert!(
        RING_OUT < SIZE / 2.0,
        "the ring must stay inside the canvas"
    );
};

/// Which part of the picker a drag is manipulating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Ring,
    Square,
}

/// Active input modality and dragged region (mutually exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragSource {
    Mouse(Region),
    Touch(touch::Finger, Region),
}

/// Per-widget drag state and cached static hue ring.
#[derive(Debug, Default)]
pub struct PickerState {
    dragging: Option<DragSource>,
    hue_ring_cache: canvas::Cache,
}

#[derive(Clone)]
pub struct ColorPickerWidget {
    /// (hue, saturation, value), each 0..=1.
    hsv: (f32, f32, f32),
}

impl ColorPickerWidget {
    pub fn new(hsv: (f32, f32, f32)) -> Self {
        Self { hsv }
    }

    /// Center of the ring, in widget-local coordinates.
    fn center() -> Point {
        Point::new(SIZE / 2.0, SIZE / 2.0)
    }

    fn hue_from_pos(center: Point, pos: Point) -> f32 {
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        // Normalized angle (clockwise from +x); matches `hue_thumb_pos`.
        ((dy.atan2(dx) / TAU) + 1.0) % 1.0
    }

    fn sv_from_pos(center: Point, pos: Point) -> (f32, f32) {
        let side = SQUARE_HALF * 2.0;
        let s = ((pos.x - (center.x - SQUARE_HALF)) / side).clamp(0.0, 1.0);
        let v = 1.0 - ((pos.y - (center.y - SQUARE_HALF)) / side).clamp(0.0, 1.0);
        (s, v)
    }

    /// Where the hue thumb for `h` is drawn; the inverse of [`Self::hue_from_pos`].
    fn hue_thumb_pos(center: Point, h: f32) -> Point {
        let angle = h.clamp(0.0, 1.0) * TAU;
        center + Vector::new(angle.cos() * RING_MID, angle.sin() * RING_MID)
    }

    /// Where the saturation/value thumb for `(s, v)` is drawn; the inverse of
    /// [`Self::sv_from_pos`].
    fn sv_thumb_pos(center: Point, s: f32, v: f32) -> Point {
        let side = SQUARE_HALF * 2.0;
        Point::new(
            center.x - SQUARE_HALF + s.clamp(0.0, 1.0) * side,
            center.y + SQUARE_HALF - v.clamp(0.0, 1.0) * side,
        )
    }

    fn region_at(center: Point, pos: Point) -> Option<Region> {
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

    /// Message that moves the thumb of `region` to the widget-local `pos`.
    fn message_at(region: Region, center: Point, pos: Point) -> UiMessage {
        match region {
            Region::Ring => UiMessage::ColorPickedHue(Self::hue_from_pos(center, pos)),
            Region::Square => {
                let (s, v) = Self::sv_from_pos(center, pos);
                UiMessage::ColorPickedSv { s, v }
            }
        }
    }

    fn handle_input(
        state: &mut PickerState,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> (iced::event::Status, Option<UiMessage>) {
        // All positions below are widget-local and come from `cursor`, never
        // from the event payload — see the module docs. Touch positions are
        // fed into the cursor as well, so finger drags take the same path.
        let center = Self::center();
        let position = || cursor.position_in(bounds);
        let mut status = iced::event::Status::Ignored;

        match event {
            canvas::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
                if state.dragging.is_none() =>
            {
                if let Some(pos) = position() {
                    if let Some(region) = Self::region_at(center, pos) {
                        state.dragging = Some(DragSource::Mouse(region));
                        // Act immediately on press, not only on the first move.
                        let msg = Self::message_at(region, center, pos);
                        return (iced::event::Status::Captured, Some(msg));
                    }
                }
            }
            canvas::Event::Mouse(iced::mouse::Event::CursorMoved { .. }) => {
                if let Some(DragSource::Mouse(region)) = state.dragging {
                    status = iced::event::Status::Captured;
                    // While a drag is in flight the pointer may leave the
                    // scrollable, where no translated position exists; the
                    // drag simply holds its last value until it comes back.
                    if let Some(pos) = position() {
                        let msg = Self::message_at(region, center, pos);
                        return (status, Some(msg));
                    }
                }
            }
            canvas::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                if matches!(state.dragging, Some(DragSource::Mouse(_))) {
                    state.dragging = None;
                    status = iced::event::Status::Captured;
                }
            }
            canvas::Event::Touch(iced::touch::Event::FingerPressed { id, .. })
                if state.dragging.is_none() =>
            {
                if let Some(pos) = position() {
                    if let Some(region) = Self::region_at(center, pos) {
                        state.dragging = Some(DragSource::Touch(id, region));
                        let msg = Self::message_at(region, center, pos);
                        return (iced::event::Status::Captured, Some(msg));
                    }
                }
            }
            canvas::Event::Touch(iced::touch::Event::FingerMoved { id, .. }) => {
                if let Some(DragSource::Touch(active, region)) = state.dragging {
                    if active == id {
                        // The gesture belongs to the picker wherever the finger is.
                        status = iced::event::Status::Captured;
                        if let Some(pos) = position() {
                            let msg = Self::message_at(region, center, pos);
                            return (status, Some(msg));
                        }
                    }
                }
            }
            canvas::Event::Touch(
                iced::touch::Event::FingerLifted { id, .. }
                | iced::touch::Event::FingerLost { id, .. },
            ) => {
                if let Some(DragSource::Touch(active, _)) = state.dragging {
                    if active == id {
                        state.dragging = None;
                        status = iced::event::Status::Captured;
                    }
                }
            }
            _ => {}
        }

        (status, None)
    }

    fn draw_hue_ring(frame: &mut canvas::Frame) {
        let center = Self::center();
        let segments = 120;
        for i in 0..segments {
            let start = (i as f32) / segments as f32 * TAU;
            let end = ((i + 1) as f32) / segments as f32 * TAU;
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
    }

    fn draw_foreground(&self, frame: &mut canvas::Frame) {
        let center = Self::center();
        let (h, s, v) = self.hsv;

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
        let hue_pos = Self::hue_thumb_pos(center, h);
        let hue_thumb = canvas::Path::circle(hue_pos, HUE_THUMB_RADIUS);
        frame.stroke(
            &hue_thumb,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))
                .with_width(HUE_THUMB_HALO),
        );
        frame.stroke(
            &hue_thumb,
            canvas::Stroke::default()
                .with_color(Color::WHITE)
                .with_width(2.5),
        );

        // SV thumb at the current (s, v) position, filled with the picked color
        // and framed with a high-contrast halo + white ring.
        let sv_pos = Self::sv_thumb_pos(center, s, v);
        let picked = theme::hsv_to_rgb(h, s, v);
        let sv_thumb = canvas::Path::circle(sv_pos, SV_THUMB_RADIUS);
        frame.fill(&sv_thumb, picked);
        frame.stroke(
            &sv_thumb,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(0.0, 0.0, 0.0, 0.55))
                .with_width(SV_THUMB_HALO),
        );
        frame.stroke(
            &sv_thumb,
            canvas::Stroke::default()
                .with_color(Color::WHITE)
                .with_width(SV_THUMB_STROKE),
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
        Self::handle_input(state, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ring = state
            .hue_ring_cache
            .draw(renderer, bounds.size(), Self::draw_hue_ring);
        let mut fg = canvas::Frame::new(renderer, bounds.size());
        self.draw_foreground(&mut fg);
        vec![ring, fg.into_geometry()]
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

impl super::UnfocusReset<PickerState> for ColorPickerWidget {
    fn reset_on_unfocus(&self, state: &mut PickerState) -> (bool, Option<UiMessage>) {
        // Release semantics for the picker are silent (value already
        // published live during the drag): just clear the drag state.
        let changed = state.dragging.take().is_some();
        (changed, None)
    }
}

impl From<ColorPickerWidget> for Element<'_, UiMessage> {
    fn from(widget: ColorPickerWidget) -> Self {
        Element::new(
            super::UnfocusCanvas::new(widget)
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
/// - `pane_top` / `pane_bottom` — y of the color section's top and bottom
///   edges in (un-scrolled) layout space, as probed from the color-card
///   column. That column never contains the sticky spacer, so the height it
///   reports is the section's natural one however far the card is pinned.
pub fn sticky_offset(scroll_y: f32, viewport_top: f32, pane_top: f32, pane_bottom: f32) -> f32 {
    let pinned = viewport_top + scroll_y + STICKY_TOP_GAP - pane_top;
    let max = (pane_bottom - pane_top - PICKER_CARD_HEIGHT - STICKY_BOTTOM_GAP).max(0.0);
    pinned.clamp(0.0, max)
}

/// Invisible canvas that reports its laid-out bounds (top and bottom, in
/// un-scrolled layout space) into shared state every frame. Used to measure
/// where the color section starts and ends, so the sticky offset can be
/// computed.
///
/// It is layered *over* the color-card column as the **second** child of a
/// `Stack`. Order matters: the first child of a `Stack` is laid out with the
/// incoming limits and decides the `Stack`'s size, and inside a scrollable
/// those limits are unbounded — a `Fill` probe placed first grows as tall as
/// the whole scrollable could ever scroll (and makes the content infinitely
/// long). As the second child it is sized to the column it measures instead.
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
        // No visible geometry; the frame keeps the renderer happy.
        let frame = canvas::Frame::new(renderer, bounds.size());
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

    const EPSILON: f32 = 1e-4;

    fn picker() -> ColorPickerWidget {
        ColorPickerWidget::new((0.0, 0.0, 0.0))
    }

    #[test]
    fn sticky_offset_pins_then_caps() {
        let (pane_top, pane_bottom) = (100.0, 900.0); // 800 tall

        // Section not yet scrolled to the viewport top: no pinning.
        assert_eq!(sticky_offset(0.0, 0.0, pane_top, pane_bottom), 0.0);
        assert_eq!(sticky_offset(50.0, 0.0, pane_top, pane_bottom), 0.0);

        // Once scrolled past the section top, the card pins at the gap: offset
        // grows with scroll to cancel the content's upward movement.
        assert_eq!(sticky_offset(200.0, 0.0, pane_top, pane_bottom), 114.0);

        // Cap: stops at the section bottom (800 - 250 - 8), so the picker can
        // never overlap content below the color section.
        assert_eq!(sticky_offset(10_000.0, 0.0, pane_top, pane_bottom), 542.0);

        // Pane smaller than the card: never pinned.
        assert_eq!(sticky_offset(1_000.0, 0.0, 100.0, 200.0), 0.0);

        // The viewport's own position counts: pinning is relative to where the
        // scrollable sits in the window, not to the layout origin.
        assert_eq!(sticky_offset(200.0, 300.0, pane_top, pane_bottom), 414.0);
    }

    #[test]
    fn square_is_as_large_as_the_ring_clearance_allows() {
        // The compile-time check above guarantees the clearance; this pins the
        // other side of the bargain — the square is not left smaller than it
        // could be, and the gap is measured to the corner, thumb included.
        let corner = SQUARE_HALF * SQRT_2;
        assert!((corner + SQUARE_CORNER_GAP - RING_IN).abs() < EPSILON);

        // What the thumb actually keeps from the ring when parked on a corner:
        // the gap minus the thumb's own outline, and never less than a pixel.
        let thumb_outline = SV_THUMB_RADIUS + SV_THUMB_STROKE / 2.0;
        let margin = RING_IN - (corner + thumb_outline);
        assert!((margin - (SQUARE_CORNER_GAP - thumb_outline)).abs() < EPSILON);
        assert!(margin >= 1.0);

        // The ring is drawn centred on RING_MID, exactly between its radii.
        assert!((RING_MID + RING_STROKE / 2.0 - RING_OUT).abs() < EPSILON);
        assert!((RING_MID - RING_STROKE / 2.0 - RING_IN).abs() < EPSILON);
    }

    #[test]
    fn regions_split_ring_square_and_the_gap_between() {
        let _ = picker();
        let c = ColorPickerWidget::center();

        assert_eq!(ColorPickerWidget::region_at(c, c), Some(Region::Square));
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(SQUARE_HALF, -SQUARE_HALF)),
            Some(Region::Square)
        );
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(RING_MID, 0.0)),
            Some(Region::Ring)
        );
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(0.0, -RING_IN)),
            Some(Region::Ring)
        );

        // Between a square edge and the ring there is now dead space: nothing
        // to grab there.
        let midway = (SQUARE_HALF + RING_IN) / 2.0;
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(midway, 0.0)),
            None
        );
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(RING_IN - 1.0, RING_IN - 1.0)),
            None
        );
        // Outside the ring: nothing either.
        assert_eq!(
            ColorPickerWidget::region_at(c, c + Vector::new(RING_OUT + 1.0, 0.0)),
            None
        );
    }

    #[test]
    fn sv_thumb_position_reads_back_as_the_same_saturation_and_value() {
        let c = ColorPickerWidget::center();

        for i in 0..=10 {
            for j in 0..=10 {
                let (s, v) = (i as f32 / 10.0, j as f32 / 10.0);
                let (s2, v2) =
                    ColorPickerWidget::sv_from_pos(c, ColorPickerWidget::sv_thumb_pos(c, s, v));
                assert!((s2 - s).abs() < EPSILON && (v2 - v).abs() < EPSILON);
            }
        }

        // Positions off the square clamp to its edges rather than going out of
        // range, which is what lets a drag run past the widget.
        let (s, v) = ColorPickerWidget::sv_from_pos(c, c + Vector::new(-500.0, 500.0));
        assert_eq!((s, v), (0.0, 0.0));
        let (s, v) = ColorPickerWidget::sv_from_pos(c, c + Vector::new(500.0, -500.0));
        assert_eq!((s, v), (1.0, 1.0));
    }

    #[test]
    fn hue_thumb_position_reads_back_as_the_same_hue() {
        let c = ColorPickerWidget::center();

        for i in 0..24 {
            let h = i as f32 / 24.0;
            let read = ColorPickerWidget::hue_from_pos(c, ColorPickerWidget::hue_thumb_pos(c, h));
            let delta = (read - h)
                .abs()
                .min((read - h + 1.0).abs())
                .min((read - h - 1.0).abs());
            assert!(delta < EPSILON, "hue {h} read back as {read}");
        }

        // Orientation: hue 0 sits on the right and increases clockwise on
        // screen (y grows downwards), matching how the ring segments are drawn.
        let right = ColorPickerWidget::hue_thumb_pos(c, 0.0);
        assert!((right.x - (c.x + RING_MID)).abs() < EPSILON && (right.y - c.y).abs() < EPSILON);
        let quarter = ColorPickerWidget::hue_thumb_pos(c, 0.25);
        assert!(
            (quarter.y - (c.y + RING_MID)).abs() < EPSILON && (quarter.x - c.x).abs() < EPSILON
        );
        let read = ColorPickerWidget::hue_from_pos(c, c + Vector::new(0.0, RING_MID));
        assert!((read - 0.25).abs() < EPSILON);
    }
}
