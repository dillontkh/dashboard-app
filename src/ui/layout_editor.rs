use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::mouse;
use iced::touch;
use iced::widget::canvas::{self, Event, Frame, Geometry, LineCap, Path, Stroke, event::Status};
use iced::{Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme};

use crate::config::{DashboardLayout, DropTarget, WidgetKind};
use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;

#[derive(Debug, Clone)]
struct CardRect {
    kind: WidgetKind,
    col: usize,
    order: usize,
    rect: Rectangle,
}

#[derive(Debug, Clone)]
struct ColBounds {
    col: usize,
    x: f32,
    width: f32,
}

#[derive(Default)]
struct ReplicaState {
    dragging: Option<WidgetKind>,
    drag_pos: Point,
    active_finger: Option<touch::Finger>,
    hover_target: Option<DropTarget>,
}

#[derive(Clone)]
struct LayoutReplicaProgram<'a> {
    layout: &'a DashboardLayout,
    palette: AppPalette,
}

impl super::UnfocusReset<ReplicaState> for LayoutReplicaProgram<'_> {
    fn reset_on_unfocus(&self, state: &mut ReplicaState) -> (bool, Option<UiMessage>) {
        // Cancel (do NOT commit a drop): the user alt-tabbed away mid-drag,
        // so a surprise widget move on refocus would be unwelcome. This
        // deliberately differs from FingerLost, which commits.
        let changed = state.dragging.is_some() || state.active_finger.is_some();
        state.dragging = None;
        state.active_finger = None;
        state.hover_target = None;
        (changed, None)
    }
}

fn compute_geometry(
    layout: &DashboardLayout,
    bounds: Size,
) -> (Vec<ColBounds>, Vec<CardRect>, Rectangle) {
    let pad = 14.0;
    let gap = 8.0;
    let inner_w = (bounds.width - pad * 2.0).max(40.0);
    let inner_h = (bounds.height - pad * 2.0).max(40.0);

    // Maintain a crisp 32:9 aspect replica centered inside the available canvas box.
    let target_aspect = 32.0 / 9.0;
    let (rep_w, rep_h) = if inner_w / inner_h > target_aspect {
        (inner_h * target_aspect, inner_h)
    } else {
        (inner_w, inner_w / target_aspect)
    };
    let rep_x = (bounds.width - rep_w) * 0.5;
    let rep_y = (bounds.height - rep_h) * 0.5;
    let frame_rect = Rectangle::new(Point::new(rep_x, rep_y), Size::new(rep_w, rep_h));

    let cols = layout.columns();
    let col_count = cols.len().max(1);
    let total_col_gap = gap * (col_count.saturating_sub(1) as f32);
    let usable_w = (rep_w - pad * 2.0 - total_col_gap).max(20.0);
    let total_col_weight: f32 = cols.iter().map(|(_, w, _)| *w).sum::<f32>().max(1.0);

    let mut col_bounds = Vec::with_capacity(col_count);
    let mut cards = Vec::with_capacity(4);
    let mut cur_x = rep_x + pad;

    for (col_idx, col_weight, slots) in cols {
        let cw = usable_w * (col_weight / total_col_weight);
        col_bounds.push(ColBounds {
            col: col_idx,
            x: cur_x,
            width: cw,
        });

        let row_count = slots.len().max(1);
        let total_row_gap = gap * (row_count.saturating_sub(1) as f32);
        let usable_h = (rep_h - pad * 2.0 - total_row_gap).max(20.0);
        let total_row_weight: f32 = slots.iter().map(|s| s.height_weight).sum::<f32>().max(1.0);
        let mut cur_y = rep_y + pad;

        for slot in slots {
            let rh = usable_h * (slot.height_weight / total_row_weight);
            cards.push(CardRect {
                kind: slot.kind,
                col: col_idx,
                order: slot.order,
                rect: Rectangle::new(Point::new(cur_x, cur_y), Size::new(cw, rh)),
            });
            cur_y += rh + gap;
        }

        cur_x += cw + gap;
    }

    (col_bounds, cards, frame_rect)
}

fn hit_test_drop(
    pos: Point,
    col_bounds: &[ColBounds],
    cards: &[CardRect],
    frame_rect: Rectangle,
) -> Option<DropTarget> {
    if col_bounds.is_empty() {
        return Some(DropTarget::NewColumn(0));
    }

    let edge_zone = (frame_rect.width * 0.055).clamp(14.0, 28.0);

    if pos.x < col_bounds[0].x + edge_zone {
        return Some(DropTarget::NewColumn(0));
    }
    if let Some(last) = col_bounds.last() {
        if pos.x > last.x + last.width - edge_zone {
            return Some(DropTarget::NewColumn(col_bounds.len()));
        }
    }

    // Check gaps between columns
    for i in 0..col_bounds.len().saturating_sub(1) {
        let left_end = col_bounds[i].x + col_bounds[i].width;
        let right_start = col_bounds[i + 1].x;
        let mid = (left_end + right_start) * 0.5;
        if (pos.x - mid).abs() <= 12.0 {
            return Some(DropTarget::NewColumn(i + 1));
        }
    }

    // Otherwise find which column we are inside
    let col_idx = col_bounds
        .iter()
        .min_by(|a, b| {
            let ca = (a.x + a.width * 0.5 - pos.x).abs();
            let cb = (b.x + b.width * 0.5 - pos.x).abs();
            ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.col)?;

    let mut col_cards: Vec<&CardRect> = cards.iter().filter(|c| c.col == col_idx).collect();
    col_cards.sort_by_key(|c| c.order);

    for c in &col_cards {
        let mid_y = c.rect.y + c.rect.height * 0.5;
        if pos.y < mid_y {
            return Some(DropTarget::InsertInColumn {
                col: col_idx,
                order: c.order,
            });
        }
    }

    Some(DropTarget::InsertInColumn {
        col: col_idx,
        order: col_cards.len(),
    })
}

fn draw_mini_preview(frame: &mut Frame, card: &CardRect, palette: AppPalette) {
    let r = card.rect;
    let cx = r.x + r.width * 0.5;
    let cy = r.y + r.height * 0.5;

    match card.kind {
        WidgetKind::Clock => {
            frame.fill_text(canvas::Text {
                content: "5:43".to_string(),
                position: Point::new(cx, cy - 8.0),
                color: palette.text_primary,
                size: (r.height * 0.24).clamp(12.0, 20.0).into(),
                font: theme::font_weight(iced::font::Weight::Bold),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
            frame.fill_text(canvas::Text {
                content: "Clock".to_string(),
                position: Point::new(cx, cy + 12.0),
                color: palette.text_muted,
                size: 11.0.into(),
                font: theme::font_weight(iced::font::Weight::Medium),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }
        WidgetKind::Volume => {
            let pill_w = (r.width * 0.68).max(24.0);
            let pill_h = 8.0;
            let bar = Path::rounded_rectangle(
                Point::new(cx - pill_w * 0.5, cy - 12.0),
                Size::new(pill_w, pill_h),
                Radius::from(4.0),
            );
            frame.fill(&bar, palette.border_strong);
            let fill = Path::rounded_rectangle(
                Point::new(cx - pill_w * 0.5, cy - 12.0),
                Size::new(pill_w * 0.65, pill_h),
                Radius::from(4.0),
            );
            frame.fill(&fill, palette.accent_blue);

            frame.fill_text(canvas::Text {
                content: "Volume & Audio".to_string(),
                position: Point::new(cx, cy + 10.0),
                color: palette.text_muted,
                size: 11.0.into(),
                font: theme::font_weight(iced::font::Weight::Medium),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }
        WidgetKind::Telemetry => {
            let rad = (r.height * 0.14).min(r.width * 0.10).clamp(6.0, 14.0);
            let offset = rad * 2.65;
            for (dx, color) in [
                (-offset, palette.accent_blue),
                (0.0, palette.accent_emerald),
                (offset, palette.accent_indigo),
            ] {
                let arc = Path::new(|b| {
                    b.arc(canvas::path::Arc {
                        center: Point::new(cx + dx, cy - 8.0),
                        radius: rad,
                        start_angle: Radians(135.0_f32.to_radians()),
                        end_angle: Radians(405.0_f32.to_radians()),
                    });
                });
                frame.stroke(
                    &arc,
                    Stroke::default()
                        .with_width(3.0)
                        .with_color(color)
                        .with_line_cap(LineCap::Round),
                );
            }
            frame.fill_text(canvas::Text {
                content: WidgetKind::Telemetry.display_name().to_string(),
                position: Point::new(cx, cy + rad + 8.0),
                color: palette.text_muted,
                size: 11.0.into(),
                font: theme::font_weight(iced::font::Weight::Medium),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }
        WidgetKind::Visualizer => {
            let heights = [0.45_f32, 0.85, 0.65, 1.0, 0.55, 0.75];
            let bar_w = 4.0_f32;
            let gap = 3.0_f32;
            let total_w = (heights.len() as f32) * bar_w + ((heights.len() - 1) as f32) * gap;
            let max_h = (r.height * 0.34).clamp(10.0, 22.0);
            let start_x = cx - total_w * 0.5;
            let base_y = cy + 2.0;

            for (i, h_frac) in heights.iter().enumerate() {
                let bh = max_h * h_frac;
                let x = start_x + (i as f32) * (bar_w + gap);
                let color = if i < heights.len() / 2 {
                    palette.accent_blue
                } else {
                    palette.accent_indigo
                };
                let bar = Path::rounded_rectangle(
                    Point::new(x, base_y - bh),
                    Size::new(bar_w, bh),
                    Radius::from(2.0),
                );
                frame.fill(&bar, color);
            }

            frame.fill_text(canvas::Text {
                content: "Visualizer".to_string(),
                position: Point::new(cx, cy + 14.0),
                color: palette.text_muted,
                size: 11.0.into(),
                font: theme::font_weight(iced::font::Weight::Medium),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }
        WidgetKind::Launcher => {
            let box_w = (r.width * 0.30).clamp(12.0, 32.0);
            let box_h = 8.0;
            for row_i in 0..2 {
                for col_i in 0..2 {
                    let x = cx + (col_i as f32 - 0.5) * (box_w + 6.0) - box_w * 0.5;
                    let y = cy - 16.0 + row_i as f32 * (box_h + 4.0);
                    let pill = Path::rounded_rectangle(
                        Point::new(x, y),
                        Size::new(box_w, box_h),
                        Radius::from(3.0),
                    );
                    frame.fill(&pill, palette.border_strong);
                }
            }
            frame.fill_text(canvas::Text {
                content: "Applications".to_string(),
                position: Point::new(cx, cy + 16.0),
                color: palette.text_muted,
                size: 11.0.into(),
                font: theme::font_weight(iced::font::Weight::Medium),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }
    }
}

impl canvas::Program<UiMessage, Theme, Renderer> for LayoutReplicaProgram<'_> {
    type State = ReplicaState;

    fn update(
        &self,
        state: &mut Self::State,
        event: Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (Status, Option<UiMessage>) {
        match event {
            Event::Mouse(mouse_evt) => match mouse_evt {
                mouse::Event::ButtonPressed(mouse::Button::Left)
                    if state.dragging.is_none() && state.active_finger.is_none() =>
                {
                    if let Some(pos) = cursor.position_in(bounds) {
                        let (col_bounds, cards, frame_rect) =
                            compute_geometry(self.layout, bounds.size());
                        if let Some(card) = cards.iter().find(|c| c.rect.contains(pos)) {
                            state.dragging = Some(card.kind);
                            state.drag_pos = pos;
                            state.hover_target =
                                hit_test_drop(pos, &col_bounds, &cards, frame_rect);
                            return (Status::Captured, None);
                        }
                    }
                }
                mouse::Event::CursorMoved { position }
                    if state.dragging.is_some() && state.active_finger.is_none() =>
                {
                    let (col_bounds, cards, frame_rect) =
                        compute_geometry(self.layout, bounds.size());
                    let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                    state.drag_pos = local;
                    state.hover_target = hit_test_drop(local, &col_bounds, &cards, frame_rect);
                    return (Status::Captured, None);
                }
                mouse::Event::ButtonReleased(mouse::Button::Left)
                    if state.dragging.is_some() && state.active_finger.is_none() =>
                {
                    let kind = state.dragging.take();
                    let target = state.hover_target.take();
                    if let (Some(k), Some(t)) = (kind, target) {
                        return (
                            Status::Captured,
                            Some(UiMessage::DropWidget { kind: k, target: t }),
                        );
                    }
                    return (Status::Captured, None);
                }
                _ => {}
            },
            Event::Touch(touch_evt) => match touch_evt {
                touch::Event::FingerPressed { id, position }
                    if state.dragging.is_none() && state.active_finger.is_none() =>
                {
                    let (col_bounds, cards, frame_rect) =
                        compute_geometry(self.layout, bounds.size());
                    let local = cursor.position_in(bounds).unwrap_or_else(|| {
                        Point::new(position.x - bounds.x, position.y - bounds.y)
                    });
                    if let Some(card) = cards.iter().find(|c| c.rect.contains(local)) {
                        state.active_finger = Some(id);
                        state.dragging = Some(card.kind);
                        state.drag_pos = local;
                        state.hover_target = hit_test_drop(local, &col_bounds, &cards, frame_rect);
                        return (Status::Captured, None);
                    }
                }
                touch::Event::FingerMoved { id, position } if state.active_finger == Some(id) => {
                    let (col_bounds, cards, frame_rect) =
                        compute_geometry(self.layout, bounds.size());
                    let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                    state.drag_pos = local;
                    state.hover_target = hit_test_drop(local, &col_bounds, &cards, frame_rect);
                    return (Status::Captured, None);
                }
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }
                    if state.active_finger == Some(id) =>
                {
                    state.active_finger = None;
                    let kind = state.dragging.take();
                    let target = state.hover_target.take();
                    if let (Some(k), Some(t)) = (kind, target) {
                        return (
                            Status::Captured,
                            Some(UiMessage::DropWidget { kind: k, target: t }),
                        );
                    }
                    return (Status::Captured, None);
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
        if state.dragging.is_some() {
            return mouse::Interaction::Grabbing;
        }
        if let Some(pos) = cursor.position_in(bounds) {
            let (_, cards, _) = compute_geometry(self.layout, bounds.size());
            if cards.iter().any(|c| c.rect.contains(pos)) {
                return mouse::Interaction::Grab;
            }
        }
        mouse::Interaction::default()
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
        let (col_bounds, cards, frame_rect) = compute_geometry(self.layout, bounds.size());
        let local_cursor = cursor.position_in(bounds);

        // Subtle 32:9 monitor canvas inside the Settings Layout card (respects Background override).
        let bezel =
            Path::rounded_rectangle(frame_rect.position(), frame_rect.size(), Radius::from(12.0));
        frame.fill(&bezel, self.palette.bg_canvas);
        frame.stroke(
            &bezel,
            Stroke::default()
                .with_width(1.0)
                .with_color(self.palette.border_subtle),
        );

        for card in &cards {
            let is_dragged = state.dragging == Some(card.kind);
            let is_hovered =
                state.dragging.is_none() && local_cursor.is_some_and(|p| card.rect.contains(p));

            let card_path =
                Path::rounded_rectangle(card.rect.position(), card.rect.size(), Radius::from(10.0));

            let resting_fill = if self.palette.is_dark {
                self.palette.bg_elevated
            } else {
                self.palette.bg_card
            };
            let bg = if is_dragged {
                theme::with_alpha(resting_fill, 0.35)
            } else {
                resting_fill
            };
            let border_color = if is_hovered {
                self.palette.accent_blue
            } else {
                self.palette.border_subtle
            };

            frame.fill(&card_path, bg);
            frame.stroke(
                &card_path,
                Stroke::default()
                    .with_width(if is_hovered { 1.5 } else { 1.0 })
                    .with_color(border_color),
            );

            if !is_dragged {
                draw_mini_preview(&mut frame, card, self.palette);
            }
        }

        // Draw active drop target guide
        if let (Some(drag_kind), Some(target)) = (state.dragging, state.hover_target) {
            match target {
                DropTarget::NewColumn(insert_col) => {
                    let line_x = if insert_col == 0 {
                        col_bounds
                            .first()
                            .map_or(frame_rect.x + 12.0, |c| c.x - 5.0)
                    } else if insert_col >= col_bounds.len() {
                        col_bounds
                            .last()
                            .map_or(frame_rect.x + frame_rect.width - 12.0, |c| {
                                c.x + c.width + 5.0
                            })
                    } else {
                        let left_end =
                            col_bounds[insert_col - 1].x + col_bounds[insert_col - 1].width;
                        let right_start = col_bounds[insert_col].x;
                        (left_end + right_start) * 0.5
                    };

                    let guide = Path::rounded_rectangle(
                        Point::new(line_x - 2.5, frame_rect.y + 12.0),
                        Size::new(5.0, (frame_rect.height - 24.0).max(12.0)),
                        Radius::from(3.0),
                    );
                    frame.fill(&guide, self.palette.accent_blue);
                }
                DropTarget::InsertInColumn { col, order } => {
                    if let Some(cb) = col_bounds.iter().find(|c| c.col == col) {
                        let mut col_cards: Vec<&CardRect> =
                            cards.iter().filter(|c| c.col == col).collect();
                        col_cards.sort_by_key(|c| c.order);

                        let guide_y = if col_cards.is_empty() {
                            frame_rect.y + 14.0
                        } else if order == 0 {
                            col_cards[0].rect.y - 4.0
                        } else if order >= col_cards.len() {
                            col_cards
                                .last()
                                .map_or(frame_rect.y + 14.0, |c| c.rect.y + c.rect.height + 2.0)
                        } else {
                            let prev_end =
                                col_cards[order - 1].rect.y + col_cards[order - 1].rect.height;
                            let next_start = col_cards[order].rect.y;
                            (prev_end + next_start) * 0.5 - 2.0
                        };

                        let guide = Path::rounded_rectangle(
                            Point::new(cb.x + 4.0, guide_y),
                            Size::new((cb.width - 8.0).max(10.0), 4.0),
                            Radius::from(2.0),
                        );
                        frame.fill(&guide, self.palette.accent_blue);
                    }
                }
            }

            // Floating ghost chip following cursor
            let ghost_size = Size::new(118.0, 44.0);
            let ghost_pos = Point::new(
                state.drag_pos.x - ghost_size.width * 0.5,
                state.drag_pos.y - ghost_size.height * 0.5,
            );
            let ghost = Path::rounded_rectangle(ghost_pos, ghost_size, Radius::from(10.0));
            frame.fill(&ghost, theme::with_alpha(self.palette.bg_card, 0.92));
            frame.stroke(
                &ghost,
                Stroke::default()
                    .with_width(1.75)
                    .with_color(self.palette.accent_blue),
            );
            frame.fill_text(canvas::Text {
                content: drag_kind.display_name().to_string(),
                position: state.drag_pos,
                color: self.palette.text_primary,
                size: 12.0.into(),
                font: theme::font_weight(iced::font::Weight::Bold),
                horizontal_alignment: Horizontal::Center,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            });
        }

        vec![frame.into_geometry()]
    }
}

pub fn view(layout: &DashboardLayout, palette: AppPalette) -> Element<'_, UiMessage> {
    Element::new(
        super::UnfocusCanvas::new(LayoutReplicaProgram { layout, palette })
            .width(Length::Fill)
            .height(Length::Fixed(240.0)),
    )
}
