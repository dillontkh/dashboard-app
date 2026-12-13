//! Vertical list of launcher cards that can be reordered by dragging a card's handle.
//!
//! This is a custom widget (the same approach iced's own `pane_grid` uses) rather than a
//! plain `column!`, because a drag has to keep receiving mouse/touch events after the
//! pointer has left the card that was grabbed. Children are regular widgets, so text
//! inputs, pick lists and buttons inside each card keep working.
//!
//! Interaction model:
//! - The handle at the left of a card's header is the only place a drag starts from. While
//!   dragging, the card floats under the pointer, the other cards slide aside to open a gap
//!   where it will land, and the gap follows the pointer. Dropping publishes a single
//!   [`UiMessage::DropLauncher`]; the rebuilt list then glides every card into place.
//! - A click anywhere else on a card, as long as it isn't on an interactive child, toggles
//!   the card.
//!
//! Slides are time-based and iced 0.13 windows only redraw on events, so the widget
//! announces drags with [`UiMessage::LauncherDragActive`] and the app runs a frame tick
//! for the duration (plus a moment afterwards for the settle glide).

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Widget};
use iced::alignment::Alignment;
use iced::border::{Border, Radius};
use iced::event::Status;
use iced::mouse;
use iced::touch;
use iced::{
    Background, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
    Vector, window,
};

use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;

/// Padding applied inside each card by [`crate::ui::settings`]. Must match the card builder.
pub const CARD_PADDING: f32 = 16.0;
/// Height of the card header row. Must match the card builder.
pub const HEADER_HEIGHT: f32 = 32.0;
/// Width of the drag handle at the left of the header. Must match the card builder.
pub const HANDLE_WIDTH: f32 = 24.0;
/// How long the app should keep ticking after [`UiMessage::LauncherDragActive(false)`] so
/// the drop glide can finish.
pub const SETTLE_TICK: Duration = Duration::from_millis(300);

const CARD_RADIUS: f32 = 16.0;
/// Pointer travel (px) required before a handle press counts as a drag instead of a click.
const DRAG_THRESHOLD: f32 = 4.0;
const SLIDE_DURATION: Duration = Duration::from_millis(140);
const SETTLE_DURATION: Duration = Duration::from_millis(180);

/// Widget id of the scrollable that hosts the launcher list (see `settings`), so the app
/// can scroll it while a drag is pushed against the edge of the viewport.
pub fn scrollable_id() -> iced::widget::scrollable::Id {
    iced::widget::scrollable::Id::new("launcher-list")
}

/// One in-flight vertical slide. Time-based so `draw` needs no mutable state.
#[derive(Debug, Clone)]
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Slide {
    fn new(from: f32, to: f32, start: Instant, duration: Duration) -> Self {
        Self {
            from,
            to,
            start,
            duration,
        }
    }

    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32()
            / self.duration.as_secs_f32().max(f32::EPSILON);
        if t >= 1.0 {
            return self.to;
        }
        // Ease-out cubic: fast start, gentle landing.
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }
}

#[derive(Debug, Clone)]
struct Drag {
    index: usize,
    /// Where in the card the handle was grabbed, so the floating card stays under the pointer.
    grab: Vector,
    start: Point,
    pos: Point,
    moved: bool,
    target: usize,
}

#[derive(Default)]
struct LauncherListState {
    drag: Option<Drag>,
    active_finger: Option<touch::Finger>,
    /// Card that received a non-handle press and toggles if released over it, plus the
    /// finger that pressed it (`None` for the mouse).
    pressed: Option<usize>,
    pressed_finger: Option<touch::Finger>,
    /// Vertical slide of each non-dragged card while dragging (parallel to `cards`).
    slides: Vec<Option<Slide>>,
    /// Slide of the gap placeholder's top edge while dragging.
    gap: Option<Slide>,
    /// Last time an auto-scroll step was taken; paces the scroll to real frames.
    last_auto_scroll: Option<Instant>,
    /// After a drop: where each card (by launcher id) was last drawn, and when, so the
    /// reordered list glides out of these positions instead of snapping.
    settle: Vec<(String, Point)>,
    settle_at: Option<Instant>,
    /// Launcher id of the card that was dropped; it glides above the others.
    settle_top: Option<String>,
}

pub struct LauncherList<'a> {
    cards: Vec<Element<'a, UiMessage>>,
    /// Stable launcher id per card (see `LauncherListState::settle`).
    ids: Vec<String>,
    spacing: f32,
    palette: AppPalette,
}

/// Window→content translation imposed by the enclosing scrollable, derived
/// from the handed-in viewport and content bounds (see `on_event`).
fn scroll_translation(viewport: &Rectangle, content_bounds: Rectangle) -> Vector {
    Vector::new(viewport.x - content_bounds.x, viewport.y - content_bounds.y)
}

/// Vertical offset card `i` slides to when dragged card `dragged` is destined for `target`.
/// Cards between the two slots are pushed aside by the dragged card's footprint.
fn slide_target(i: usize, dragged: usize, target: usize, footprint: f32) -> f32 {
    match i.cmp(&dragged) {
        // Above the dragged card: moves down when the gap opens at or above it.
        Ordering::Less if i >= target => footprint,
        // Below the dragged card: moves up when the gap opens at or below it.
        Ordering::Greater if i <= target => -footprint,
        _ => 0.0,
    }
}

/// Top edge of the gap left by `dragged` (original bounds of every card, in list order)
/// when it is destined for `target`.
///
/// Dropping above where it was: the cards in between slide down and the gap is exactly
/// where `target` used to be. Dropping below: they slide up past the dragged card, so the
/// gap ends up under `target`'s new position, which depends on both heights.
fn gap_top(cards: &[Rectangle], dragged: usize, target: usize) -> Option<f32> {
    let t = cards.get(target)?;
    let d = cards.get(dragged)?;
    Some(match target.cmp(&dragged) {
        Ordering::Less => t.y,
        Ordering::Greater => t.y + t.height - d.height,
        Ordering::Equal => d.y,
    })
}

impl<'a> LauncherList<'a> {
    pub fn new(
        cards: Vec<Element<'a, UiMessage>>,
        ids: Vec<String>,
        spacing: f32,
        palette: AppPalette,
    ) -> Self {
        debug_assert_eq!(cards.len(), ids.len(), "one id per card");
        Self {
            cards,
            ids,
            spacing,
            palette,
        }
    }

    /// The drag handle of a card, in content coordinates.
    fn handle_rect(card: Layout<'_>) -> Rectangle {
        let b = card.bounds();
        Rectangle {
            x: b.x + CARD_PADDING,
            y: b.y + CARD_PADDING,
            width: HANDLE_WIDTH,
            height: HEADER_HEIGHT,
        }
    }

    fn handle_at(&self, layout: Layout<'_>, pos: Point) -> Option<usize> {
        layout
            .children()
            .position(|card| Self::handle_rect(card).contains(pos))
    }

    fn card_at(&self, layout: Layout<'_>, pos: Point) -> Option<usize> {
        layout
            .children()
            .position(|card| card.bounds().contains(pos))
    }

    /// Index the dragged card will occupy if dropped at `pos`: the number of *other*
    /// cards whose (original) vertical center is above the pointer, so the gap flips as
    /// soon as the pointer crosses a neighbour's center. Using the original layout keeps
    /// the target stable while cards slide past a stationary pointer.
    fn drop_target(&self, layout: Layout<'_>, dragged: usize, pos: Point) -> usize {
        layout
            .children()
            .enumerate()
            .filter(|(i, card)| *i != dragged && card.bounds().center_y() <= pos.y)
            .count()
    }

    /// Height the dragged card takes up in the list, gap included.
    fn footprint(&self, layout: Layout<'_>, dragged: usize) -> f32 {
        layout
            .children()
            .nth(dragged)
            .map_or(0.0, |card| card.bounds().height + self.spacing)
    }

    fn begin_drag(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        index: usize,
        pos: Point,
    ) {
        let grab = pos
            - layout
                .children()
                .nth(index)
                .map_or(Point::ORIGIN, |card| card.bounds().position());
        state.drag = Some(Drag {
            index,
            grab,
            start: pos,
            pos,
            moved: false,
            target: index,
        });
        state.pressed = None;
        state.pressed_finger = None;
        state.slides = vec![None; self.cards.len()];
        state.gap = None;
        state.last_auto_scroll = None;
    }

    /// Pointer moved while dragging: lift the card once past the threshold, and retarget
    /// the slides when the pointer crosses into another slot.
    fn drag_move(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        pos: Point,
        now: Instant,
    ) {
        let Some(mut drag) = state.drag.clone() else {
            return;
        };
        drag.pos = pos;

        if !drag.moved {
            if pos.distance(drag.start) < DRAG_THRESHOLD {
                state.drag = Some(drag);
                return;
            }
            drag.moved = true;
            // The card leaves its slot: a gap opens where it was.
            let own_top = layout
                .children()
                .nth(drag.index)
                .map_or(0.0, |card| card.bounds().y);
            state.gap = Some(Slide::new(own_top, own_top, now, SLIDE_DURATION));
        }

        let target = self.drop_target(layout, drag.index, pos);
        if target != drag.target {
            drag.target = target;
            let footprint = self.footprint(layout, drag.index);
            let cards: Vec<Rectangle> = layout.children().map(|card| card.bounds()).collect();

            state.slides.resize(self.cards.len(), None);
            for (i, slide) in state.slides.iter_mut().enumerate() {
                if i == drag.index {
                    continue;
                }
                let current = slide.as_ref().map_or(0.0, |s| s.at(now));
                *slide = Some(Slide::new(
                    current,
                    slide_target(i, drag.index, target, footprint),
                    now,
                    SLIDE_DURATION,
                ));
            }
            if let Some(gap) = &state.gap {
                let from = gap.at(now);
                let to = gap_top(&cards, drag.index, target).unwrap_or(from);
                state.gap = Some(Slide::new(from, to, now, SLIDE_DURATION));
            }
        }

        state.drag = Some(drag);
    }

    /// Drop: publish the move and remember where every card is drawn right now, so the
    /// reordered list can glide from these positions.
    fn finish_drag(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        drag: Drag,
        now: Instant,
        shell: &mut Shell<'_, UiMessage>,
    ) {
        if drag.moved {
            let cards: Vec<Rectangle> = layout.children().map(|card| card.bounds()).collect();
            state.settle = cards
                .iter()
                .enumerate()
                .filter_map(|(i, card)| {
                    let at = if i == drag.index {
                        // Still floating under the pointer.
                        drag.pos - drag.grab
                    } else {
                        let dy = state.slides.get(i)?.as_ref().map_or(0.0, |s| s.at(now));
                        Point::new(card.x, card.y + dy)
                    };
                    Some((self.ids.get(i)?.clone(), at))
                })
                .collect();
            state.settle_at = Some(now);
            state.settle_top = self.ids.get(drag.index).cloned();
            shell.publish(UiMessage::DropLauncher {
                from: drag.index,
                to: drag.target,
            });
        }
        self.cancel_drag(state, shell);
    }

    /// Vertical scroll step to take this frame while dragging, when the pointer is
    /// pushed against the top or bottom edge of the visible area. `None` when it is not
    /// near an edge or the list already ends there.
    fn auto_scroll_step(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        viewport: &Rectangle,
        now: Instant,
    ) -> Option<f32> {
        const EDGE_ZONE: f32 = 56.0;
        const MAX_SPEED: f32 = 640.0; // px per second at the very edge

        let drag = state.drag.as_ref()?;
        if !drag.moved {
            return None;
        }

        // Pace the scroll by real frames so holding still keeps gliding smoothly.
        let dt = state
            .last_auto_scroll
            .map_or(0.016, |t| now.saturating_duration_since(t).as_secs_f32())
            .clamp(0.001, 0.05);
        state.last_auto_scroll = Some(now);

        // MAX_SPEED is px per second at the very edge. The factor is clamped to
        // 0..=1 because drags are tracked past the viewport bounds — without the
        // clamp, dragging far above/below the list would accelerate without bound.
        let speed = if drag.pos.y < viewport.y + EDGE_ZONE {
            let factor = (1.0 - (drag.pos.y - viewport.y) / EDGE_ZONE).clamp(0.0, 1.0);
            -MAX_SPEED * factor
        } else if drag.pos.y > viewport.y + viewport.height - EDGE_ZONE {
            let factor =
                (1.0 - (viewport.y + viewport.height - drag.pos.y) / EDGE_ZONE).clamp(0.0, 1.0);
            MAX_SPEED * factor
        } else {
            return None;
        };

        // Clamp to what the list can still scroll.
        let list = layout.bounds();
        let current = viewport.y - list.y;
        let max_offset = (list.height - viewport.height).max(0.0);
        let target = (current + speed * dt).clamp(0.0, max_offset);
        let delta = target - current;
        (delta.abs() > 0.01).then_some(delta)
    }

    fn cancel_drag(&self, state: &mut LauncherListState, shell: &mut Shell<'_, UiMessage>) {
        state.drag = None;
        state.active_finger = None;
        state.slides.clear();
        state.gap = None;
        state.last_auto_scroll = None;
        shell.publish(UiMessage::LauncherDragActive(false));
    }

    /// A press that didn't hit an interactive child: grab the handle, or arm a toggle.
    fn on_press(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        pos: Point,
        shell: &mut Shell<'_, UiMessage>,
    ) -> bool {
        if let Some(index) = self.handle_at(layout, pos) {
            self.begin_drag(state, layout, index, pos);
            shell.publish(UiMessage::LauncherDragActive(true));
            true
        } else if let Some(index) = self.card_at(layout, pos) {
            state.pressed = Some(index);
            true
        } else {
            false
        }
    }

    /// Release of an armed toggle; only counts while the pointer is still over that card.
    fn on_release(
        &self,
        state: &mut LauncherListState,
        layout: Layout<'_>,
        pos: Point,
        shell: &mut Shell<'_, UiMessage>,
    ) {
        if let Some(index) = state.pressed.take() {
            if self.card_at(layout, pos) == Some(index) {
                shell.publish(UiMessage::ToggleLauncherExpanded(index));
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // mirrors `Widget::on_event`
    fn forward_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, UiMessage>,
        viewport: &Rectangle,
    ) -> Status {
        self.cards
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child.as_widget_mut().on_event(
                    state,
                    event.clone(),
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                )
            })
            .fold(Status::Ignored, Status::merge)
    }

    #[allow(clippy::too_many_arguments)] // mirrors `Widget::draw`
    fn draw_card(
        &self,
        child: &Element<'a, UiMessage>,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        dy: f32,
    ) {
        if dy.abs() > 0.05 {
            renderer.with_translation(Vector::new(0.0, dy), |renderer| {
                child
                    .as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            });
        } else {
            child
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }
}

impl Widget<UiMessage, Theme, Renderer> for LauncherList<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<LauncherListState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(LauncherListState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.cards.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.cards);
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Shrink,
        }
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::flex::resolve(
            layout::flex::Axis::Vertical,
            renderer,
            limits,
            Length::Fill,
            Length::Shrink,
            iced::Padding::ZERO,
            self.spacing,
            Alignment::Start,
            &self.cards,
            &mut tree.children,
        )
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds(), &mut |operation| {
            self.cards
                .iter()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), layout)| {
                    child
                        .as_widget()
                        .operate(state, layout, renderer, operation);
                });
        });
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, UiMessage>,
        viewport: &Rectangle,
    ) -> Status {
        let now = Instant::now();

        // Scroll translation, derived fresh from the layout/viewport the
        // scrollable hands us: content viewport origin minus content bounds
        // origin is exactly the scroll offset for this padding-less
        // scrollable (the same derivation `auto_scroll_step` relies on).
        // Deriving per event means touch drags track correctly with no
        // preceding mouse move, and wheel/scrollbar/auto scrolls cannot
        // leave a stale learned value behind.
        let translation = scroll_translation(viewport, layout.bounds());
        if let Event::Mouse(mouse::Event::CursorMoved { position }) = &event {
            if let Some(p) = cursor.position() {
                let learned = p - *position;
                debug_assert!(
                    (learned.x - translation.x).abs() < 1.0
                        && (learned.y - translation.y).abs() < 1.0,
                    "derived scroll translation {translation:?} != mouse-learned {learned:?}"
                );
            }
        }

        // Drop finished glide bookkeeping once it can no longer be visible.
        if tree
            .state
            .downcast_ref::<LauncherListState>()
            .settle_at
            .is_some_and(|at| now >= at + SETTLE_DURATION)
        {
            let state = tree.state.downcast_mut::<LauncherListState>();
            state.settle.clear();
            state.settle_at = None;
            state.settle_top = None;
        }

        // While dragging, the pointer belongs to the drag; only keyboard traffic still
        // reaches the cards. Otherwise the cards get first pick at every event.
        let dragging = tree
            .state
            .downcast_ref::<LauncherListState>()
            .drag
            .is_some();
        if !dragging || matches!(event, Event::Keyboard(_)) {
            let status = self.forward_event(
                tree,
                event.clone(),
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if status == Status::Captured {
                return status;
            }
        }

        let state = tree.state.downcast_mut::<LauncherListState>();
        // All pointer positions are kept in content coordinates (the same frame as the
        // card layouts). The scrollable hands us an already-translated cursor when the
        // mouse is over it; raw event positions are window coordinates and need the
        // scroll offset applied.
        let cursor_pos = |cursor: mouse::Cursor| cursor.position();
        let window_pos = |pos: Point| pos + translation;

        match event {
            Event::Window(window::Event::Unfocused) => {
                state.pressed = None;
                state.pressed_finger = None;
                if state.drag.take().is_some() {
                    self.cancel_drag(state, shell);
                    return Status::Captured;
                }
            }
            Event::Mouse(mouse_evt) => match mouse_evt {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    if let Some(pos) = cursor_pos(cursor) {
                        if self.on_press(state, layout, pos, shell) {
                            return Status::Captured;
                        }
                    }
                }
                mouse::Event::CursorMoved { position } => {
                    if state.drag.is_some() {
                        let pos = cursor_pos(cursor).unwrap_or_else(|| window_pos(position));
                        self.drag_move(state, layout, pos, now);
                        return Status::Captured;
                    }
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) => {
                    if let Some(drag) = state.drag.take() {
                        self.finish_drag(state, layout, drag, now, shell);
                        return Status::Captured;
                    }
                    if state.pressed.is_some() {
                        if let Some(pos) = cursor_pos(cursor) {
                            self.on_release(state, layout, pos, shell);
                        } else {
                            state.pressed = None;
                        }
                        return Status::Captured;
                    }
                }
                _ => {}
            },
            Event::Window(window::Event::RedrawRequested(_)) if state.drag.is_some() => {
                if let Some(delta) = self.auto_scroll_step(state, layout, viewport, now) {
                    // The pointer stays put on screen, so in content coordinates it has
                    // moved by the scroll delta; keep the drag (and slides) in sync.
                    if let Some(drag) = state.drag.as_ref() {
                        let pos = Point::new(drag.pos.x, drag.pos.y + delta);
                        self.drag_move(state, layout, pos, now);
                    }
                    shell.publish(UiMessage::LauncherListScrollTo(
                        (viewport.y - layout.bounds().y).max(0.0) + delta,
                    ));
                    return Status::Captured;
                }
            }
            Event::Touch(touch_evt) => match touch_evt {
                touch::Event::FingerPressed { id, position } => {
                    let pos = window_pos(position);
                    if self.on_press(state, layout, pos, shell) {
                        if state.drag.is_some() {
                            state.active_finger = Some(id);
                        } else {
                            state.pressed_finger = Some(id);
                        }
                        return Status::Captured;
                    }
                }
                touch::Event::FingerMoved { id, position } if state.active_finger == Some(id) => {
                    let pos = window_pos(position);
                    self.drag_move(state, layout, pos, now);
                    return Status::Captured;
                }
                touch::Event::FingerLifted { id, position }
                    if state.active_finger == Some(id) || state.pressed_finger == Some(id) =>
                {
                    if let Some(drag) = state.drag.take() {
                        self.finish_drag(state, layout, drag, now, shell);
                    } else {
                        self.on_release(state, layout, window_pos(position), shell);
                    }
                    state.pressed_finger = None;
                    return Status::Captured;
                }
                touch::Event::FingerLost { id, .. }
                    if state.active_finger == Some(id) || state.pressed_finger == Some(id) =>
                {
                    state.pressed = None;
                    state.pressed_finger = None;
                    if state.drag.take().is_some() {
                        self.cancel_drag(state, shell);
                    }
                    return Status::Captured;
                }
                _ => {}
            },
            _ => {}
        }

        Status::Ignored
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<LauncherListState>();
        if state.drag.is_some() {
            return mouse::Interaction::Grabbing;
        }

        // Let interactive children (inputs, buttons) win when they are under the pointer.
        let child = self
            .cards
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default();
        if child != mouse::Interaction::None {
            return child;
        }

        cursor.position().map_or(mouse::Interaction::None, |pos| {
            if self.handle_at(layout, pos).is_some() {
                mouse::Interaction::Grab
            } else if self.card_at(layout, pos).is_some() {
                mouse::Interaction::Pointer
            } else {
                mouse::Interaction::None
            }
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        widget_theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let theme = widget_theme;
        let state = tree.state.downcast_ref::<LauncherListState>();
        let now = Instant::now();
        let cards: Vec<Rectangle> = layout.children().map(|card| card.bounds()).collect();

        // Per-card vertical offsets, and the card (if any) that floats above the others:
        // (index, dx, dy, lift) where `lift` is how raised it looks (drives the shadow).
        let mut offsets = vec![0.0; self.cards.len()];
        let mut floating: Option<(usize, f32, f32, f32)> = None;

        if let Some(drag) = &state.drag {
            if drag.moved {
                for (i, slide) in state.slides.iter().enumerate() {
                    if let Some(slide) = slide {
                        if let Some(offset) = offsets.get_mut(i) {
                            *offset = slide.at(now);
                        }
                    }
                }
                if let Some(card) = cards.get(drag.index) {
                    floating = Some((
                        drag.index,
                        drag.pos.x - drag.grab.x - card.x,
                        drag.pos.y - drag.grab.y - card.y,
                        1.0,
                    ));
                }
                // The slot the dragged card will land in.
                if let (Some(gap), Some(card)) = (&state.gap, cards.get(drag.index)) {
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle {
                                y: gap.at(now),
                                ..*card
                            },
                            border: Border {
                                color: theme::with_alpha(self.palette.border_strong, 0.7),
                                width: 1.0,
                                radius: Radius::from(CARD_RADIUS),
                            },
                            shadow: Shadow::default(),
                        },
                        Background::Color(theme::with_alpha(self.palette.bg_elevated, 0.35)),
                    );
                }
            }
        } else if let Some(settle_at) = state.settle_at {
            let (mut settle_dx, mut settle_lift) = (0.0, 0.0);
            for (i, id) in self.ids.iter().enumerate() {
                if let (Some(card), Some(offset)) = (cards.get(i), offsets.get_mut(i)) {
                    if let Some(&(_, at)) = state.settle.iter().find(|(sid, _)| sid == id) {
                        let glide = Slide::new(0.0, 1.0, settle_at, SETTLE_DURATION).at(now);
                        *offset = (at.y - card.y) * (1.0 - glide);
                        if Some(id) == state.settle_top.as_ref() {
                            // Shadow fades as the dropped card settles into its slot.
                            settle_dx = (at.x - card.x) * (1.0 - glide);
                            settle_lift = 1.0 - glide;
                        }
                    }
                }
            }
            if let Some(top_id) = &state.settle_top {
                floating = self
                    .ids
                    .iter()
                    .position(|id| id == top_id)
                    .filter(|i| offsets[*i].abs() > 0.05 || settle_dx.abs() > 0.05)
                    .map(|i| (i, settle_dx, offsets[i], settle_lift));
            }
        }

        // Hover affordances: a lit handle to drag, an outlined card to toggle.
        if state.drag.is_none() {
            if let Some(pos) = cursor.position() {
                if let Some(index) = self.handle_at(layout, pos) {
                    // handle_at returns an index over the same layout children,
                    // but stay panic-free if its iteration ever changes.
                    if let Some(child) = layout.children().nth(index) {
                        let h = Self::handle_rect(child);
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle {
                                    x: h.x - 4.0,
                                    width: h.width + 8.0,
                                    ..h
                                },
                                border: Border {
                                    radius: Radius::from(8.0),
                                    ..Border::default()
                                },
                                shadow: Shadow::default(),
                            },
                            Background::Color(self.palette.bg_hover),
                        );
                    }
                } else if let Some(card) =
                    self.card_at(layout, pos).and_then(|index| cards.get(index))
                {
                    renderer.fill_quad(
                        Quad {
                            bounds: *card,
                            border: Border {
                                color: self.palette.border_strong,
                                width: 1.0,
                                radius: Radius::from(CARD_RADIUS),
                            },
                            shadow: Shadow::default(),
                        },
                        Background::Color(Color::TRANSPARENT),
                    );
                }
            }
        }

        for (i, ((child, child_tree), child_layout)) in self
            .cards
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            if floating.is_some_and(|(index, _, _, _)| index == i) {
                continue;
            }
            self.draw_card(
                child,
                child_tree,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
                offsets[i],
            );
        }

        // The floating card: in its own layer so it paints above the other cards' text,
        // with a drop shadow so it reads as lifted.
        if let Some((index, dx, dy, lift)) = floating {
            if let (Some(card), Some(child), Some(child_tree), Some(child_layout)) = (
                cards.get(index),
                self.cards.get(index),
                tree.children.get(index),
                layout.children().nth(index),
            ) {
                if let Some(clip) = layout.bounds().intersection(viewport) {
                    renderer.with_layer(clip, |renderer| {
                        renderer.with_translation(Vector::new(dx, dy), |renderer| {
                            renderer.fill_quad(
                                Quad {
                                    bounds: *card,
                                    border: Border {
                                        radius: Radius::from(CARD_RADIUS),
                                        ..Border::default()
                                    },
                                    shadow: Shadow {
                                        color: theme::with_alpha(Color::BLACK, 0.35 * lift),
                                        offset: Vector::new(0.0, 10.0),
                                        blur_radius: 24.0,
                                    },
                                },
                                Background::Color(Color::TRANSPARENT),
                            );
                            child.as_widget().draw(
                                child_tree,
                                renderer,
                                theme,
                                style,
                                child_layout,
                                // No hover state inside a card that is being carried.
                                mouse::Cursor::Unavailable,
                                viewport,
                            );
                        });
                    });
                }
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, UiMessage, Theme, Renderer>> {
        overlay::from_children(&mut self.cards, tree, layout, renderer, translation)
    }
}

impl<'a> From<LauncherList<'a>> for Element<'a, UiMessage> {
    fn from(widget: LauncherList<'a>) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeMode;

    const SPACING: f32 = 12.0;
    const CARD_H: f32 = 100.0;

    /// Three 100px-tall cards stacked at x=250 / y=100, like a list inside the settings pane.
    fn layout() -> layout::Node {
        let children = (0..3)
            .map(|i| {
                layout::Node::with_children(Size::new(600.0, CARD_H), Vec::new())
                    .move_to(Point::new(250.0, 100.0 + i as f32 * (CARD_H + SPACING)))
            })
            .collect();
        // Children carry absolute positions; `Node::move_to` would shift them as a group.
        layout::Node::with_children(Size::new(600.0, 3.0 * CARD_H + 2.0 * SPACING), children)
    }

    fn list() -> LauncherList<'static> {
        LauncherList::new(vec![], vec![], SPACING, theme::palette(ThemeMode::Dark))
    }

    #[test]
    fn only_the_handle_in_the_top_strip_of_a_card_grabs_a_drag() {
        let node = layout();
        let list = list();

        // Body, padding and the gaps between cards are not part of any handle.
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(300.0, 120.0)),
            None
        );
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(260.0, 120.0)),
            None
        );
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(275.0, 150.0)),
            None
        );
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(275.0, 206.0)),
            None
        );

        // Handle: CARD_PADDING..CARD_PADDING + HANDLE_WIDTH wide, HEADER_HEIGHT tall.
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(275.0, 120.0)),
            Some(0)
        );
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(275.0, 232.0)),
            Some(1)
        );
        assert_eq!(
            list.handle_at(Layout::new(&node), Point::new(275.0, 356.0)),
            Some(2)
        );
    }

    #[test]
    fn a_click_anywhere_on_a_card_resolves_to_that_card() {
        let node = layout();
        let list = list();
        let layout = Layout::new(&node);

        assert_eq!(list.card_at(layout, Point::new(300.0, 120.0)), Some(0));
        assert_eq!(list.card_at(layout, Point::new(300.0, 190.0)), Some(0));
        assert_eq!(
            list.card_at(layout, Point::new(300.0, 206.0)),
            None,
            "between cards"
        );
        assert_eq!(list.card_at(layout, Point::new(700.0, 423.0)), Some(2));
        assert_eq!(
            list.card_at(layout, Point::new(700.0, 424.0)),
            None,
            "below the list"
        );
    }

    #[test]
    fn drop_target_counts_other_cards_above_the_pointer() {
        let node = layout();
        let list = list();
        let layout = Layout::new(&node);
        // Card centers sit at y = 150 / 262 / 374.
        let target =
            |dragged: usize, y: f32| list.drop_target(layout, dragged, Point::new(400.0, y));

        // Dragging the first card down.
        assert_eq!(target(0, 110.0), 0, "above everything: stays first");
        assert_eq!(target(0, 261.0), 0, "just above card 1's center");
        assert_eq!(target(0, 262.0), 1, "at card 1's center: moves below it");
        assert_eq!(target(0, 374.0), 2, "below card 2's center: moves last");
        assert_eq!(
            target(0, 900.0),
            2,
            "pointer far below the list clamps to the end"
        );

        // Dragging the last card up.
        assert_eq!(
            target(2, 50.0),
            0,
            "pointer far above the list clamps to the start"
        );
        assert_eq!(target(2, 150.0), 1, "at card 0's center: moves below it");
        assert_eq!(
            target(2, 149.0),
            0,
            "just above card 0's center: moves to the top"
        );
        assert_eq!(target(2, 300.0), 2, "still below both: unchanged");

        // Dragging the middle card: dropping back between its neighbours is a no-op.
        assert_eq!(target(1, 262.0), 1);
    }

    #[test]
    fn cards_between_the_old_and_new_slot_slide_by_the_dragged_footprint() {
        // Equal 100px cards, 12px gaps: footprint = 112.
        let f = CARD_H + SPACING;
        let cards: Vec<Rectangle> = (0..3)
            .map(|i| Rectangle {
                x: 250.0,
                y: 100.0 + i as f32 * f,
                width: 600.0,
                height: CARD_H,
            })
            .collect();

        // First card dragged to the end: everything below slides up...
        assert_eq!(
            slide_target(0, 0, 2, f),
            0.0,
            "the dragged card itself stays put"
        );
        assert_eq!(slide_target(1, 0, 2, f), -f);
        assert_eq!(slide_target(2, 0, 2, f), -f);
        // ...and the gap opens where card 2 used to be.
        assert_eq!(gap_top(&cards, 0, 2), Some(324.0));

        // Last card dragged to the top: everything above slides down, gap at the very top.
        assert_eq!(slide_target(0, 2, 0, f), f);
        assert_eq!(slide_target(1, 2, 0, f), f);
        assert_eq!(slide_target(2, 2, 0, f), 0.0);
        assert_eq!(gap_top(&cards, 2, 0), Some(100.0));

        // Middle card dragged up one: only the first card slides down, gap above it.
        assert_eq!(slide_target(0, 1, 0, f), f);
        assert_eq!(slide_target(2, 1, 0, f), 0.0);
        assert_eq!(gap_top(&cards, 1, 0), Some(100.0));

        // Dropped back in its own slot: nothing moves.
        assert_eq!(slide_target(0, 1, 1, f), 0.0);
        assert_eq!(slide_target(2, 1, 1, f), 0.0);
        assert_eq!(gap_top(&cards, 1, 1), Some(212.0));
    }

    #[test]
    fn the_gap_fits_the_dragged_card_between_unequal_neighbours() {
        let card = |y: f32, h: f32| Rectangle {
            x: 0.0,
            y,
            width: 600.0,
            height: h,
        };
        // A tall expanded card above two collapsed ones.
        let tall_first = vec![card(100.0, 240.0), card(352.0, 80.0), card(444.0, 80.0)];
        let f = 240.0 + SPACING;

        // Tall card dragged under both: the small ones slide up, and the 240px gap opens
        // right below card 1's new position (100 + 80 + 12), leaving card 2 untouched.
        assert_eq!(slide_target(1, 0, 1, f), -f);
        assert_eq!(slide_target(2, 0, 1, f), 0.0);
        assert_eq!(gap_top(&tall_first, 0, 1), Some(192.0));

        // ...or under everything: gap lands just above card 2.
        assert_eq!(slide_target(2, 0, 2, f), -f);
        assert_eq!(gap_top(&tall_first, 0, 2), Some(284.0));

        // The same list with the tall card last, dragged up under card 0: only card 1
        // (between the slots) slides down into the tall card's old place, card 0 stays,
        // and the gap is exactly where card 1 used to be.
        let tall_last = vec![card(100.0, 80.0), card(192.0, 80.0), card(284.0, 240.0)];
        assert_eq!(slide_target(0, 2, 1, f), 0.0);
        assert_eq!(slide_target(1, 2, 1, f), f);
        assert_eq!(gap_top(&tall_last, 2, 1), Some(192.0));
    }

    #[test]
    fn slides_ease_out_and_land_exactly_on_target() {
        let start = Instant::now();
        let slide = Slide::new(0.0, -112.0, start, SLIDE_DURATION);

        assert_eq!(slide.at(start), 0.0, "starts where it was");
        assert_eq!(slide.at(start + SLIDE_DURATION), -112.0);
        assert_eq!(
            slide.at(start + Duration::from_secs(1)),
            -112.0,
            "clamped past the end"
        );

        let halfway = slide.at(start + SLIDE_DURATION / 2);
        assert!(
            halfway < -112.0 * 0.75 && halfway > -112.0,
            "ease-out covers most of the distance early: {halfway}"
        );
    }

    #[test]
    fn drag_lifts_past_the_threshold_and_tracks_the_target_slot() {
        let node = layout();
        let card = || iced::widget::text("card").into();
        let list = LauncherList::new(
            vec![card(), card(), card()],
            vec!["a".into(), "b".into(), "c".into()],
            SPACING,
            theme::palette(ThemeMode::Dark),
        );
        let layout = Layout::new(&node);
        let mut state = LauncherListState::default();
        let t0 = Instant::now();

        list.begin_drag(&mut state, layout, 1, Point::new(275.0, 232.0));
        assert_eq!(state.drag.as_ref().map(|d| d.index), Some(1));

        list.drag_move(&mut state, layout, Point::new(277.0, 234.0), t0);
        assert!(
            !state.drag.as_ref().unwrap().moved,
            "jitter keeps the card in place"
        );
        assert!(state.gap.is_none(), "nothing has been lifted yet");

        list.drag_move(&mut state, layout, Point::new(277.0, 420.0), t0);
        let drag = state.drag.as_ref().unwrap();
        assert!(drag.moved);
        assert_eq!(
            drag.target, 2,
            "below both other cards: destined for the last slot"
        );
        assert!(state.gap.is_some(), "the card's own slot is now a gap");
        // Card "a" is above and stays put; card "c" is pushed up by the dragged footprint.
        assert_eq!(state.slides[0].as_ref().map(|s| s.to), Some(0.0));
        assert!(state.slides[1].is_none(), "the dragged card has no slide");
        assert_eq!(
            state.slides[2].as_ref().map(|s| s.to),
            Some(-(CARD_H + SPACING))
        );
    }

    #[test]
    fn scroll_translation_is_viewport_minus_content_bounds() {
        let viewport = Rectangle::new(Point::new(40.0, 100.0), Size::new(600.0, 400.0));
        // Unscrolled: content top aligns with viewport top.
        let bounds = Rectangle::new(Point::new(40.0, 100.0), Size::new(600.0, 900.0));
        assert_eq!(scroll_translation(&viewport, bounds), Vector::ZERO);
        // Scrolled down 250px: content bounds sit 250px above the viewport.
        let bounds = Rectangle::new(Point::new(40.0, -150.0), Size::new(600.0, 900.0));
        assert_eq!(
            scroll_translation(&viewport, bounds),
            Vector::new(0.0, 250.0)
        );
    }
}
