use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Geometry, LineCap, Path, Stroke};
use iced::widget::{column, container, responsive, text};
use iced::{Color, Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme};

use crate::theme::{self, AppPalette};
use crate::types::TelemetrySnapshot;

pub struct TelemetryCaches {
    pub combined: canvas::Cache,
}

impl Default for TelemetryCaches {
    fn default() -> Self {
        Self {
            combined: canvas::Cache::new(),
        }
    }
}

impl TelemetryCaches {
    pub fn clear(&self) {
        self.combined.clear();
    }
}

struct DualGaugeProgram<'a> {
    cache: &'a canvas::Cache,
    cpu_percent: f32,
    gpu_percent: f32,
    gpu_available: bool,
    horizontal: bool,
    gap: f32,
    palette: AppPalette,
}

#[allow(clippy::too_many_arguments)] // canvas helper: frame+geometry+palette would be a struct
fn draw_single_gauge(
    frame: &mut canvas::Frame,
    origin: Point,
    size: Size,
    label: &str,
    percent: f32,
    available: bool,
    accent: Color,
    palette: AppPalette,
) {
    let center = Point::new(origin.x + size.width * 0.5, origin.y + size.height * 0.48);
    let radius = (size.width.min(size.height) * 0.40).max(20.0);
    let stroke_w = (radius * 0.14).clamp(6.0, 22.0);

    let start_rad = 135.0_f32.to_radians();
    let sweep_rad = 270.0_f32.to_radians();
    let full_end_rad = start_rad + sweep_rad;

    let track = Path::new(|b| {
        b.arc(canvas::path::Arc {
            center,
            radius,
            start_angle: Radians(start_rad),
            end_angle: Radians(full_end_rad),
        });
    });
    frame.stroke(
        &track,
        Stroke::default()
            .with_width(stroke_w)
            .with_color(palette.border_strong)
            .with_line_cap(LineCap::Round),
    );

    if available {
        let clamped = percent.clamp(0.0, 100.0) / 100.0;
        if clamped > 0.005 {
            let value_end = start_rad + sweep_rad * clamped;

            let glow_arc = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: Radians(start_rad),
                    end_angle: Radians(value_end),
                });
            });
            frame.stroke(
                &glow_arc,
                Stroke::default()
                    .with_width(stroke_w + 5.0)
                    .with_color(theme::with_alpha(
                        accent,
                        if palette.is_dark { 0.22 } else { 0.16 },
                    ))
                    .with_line_cap(LineCap::Round),
            );

            let active_arc = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: Radians(start_rad),
                    end_angle: Radians(value_end),
                });
            });
            frame.stroke(
                &active_arc,
                Stroke::default()
                    .with_width(stroke_w)
                    .with_color(accent)
                    .with_line_cap(LineCap::Round),
            );
        }
    }

    let value_text = if available {
        format!("{:.0}%", percent.clamp(0.0, 100.0))
    } else {
        "N/A".to_string()
    };
    let value_color = if available {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let value_size = (radius * 0.44).clamp(16.0, 58.0);
    let label_size = (radius * 0.30).clamp(13.0, 38.0);

    frame.fill_text(canvas::Text {
        content: value_text,
        position: Point::new(center.x, center.y - radius * 0.02),
        color: value_color,
        size: value_size.into(),
        font: theme::font_weight(iced::font::Weight::Bold),
        horizontal_alignment: Horizontal::Center,
        vertical_alignment: Vertical::Center,
        ..Default::default()
    });

    frame.fill_text(canvas::Text {
        content: label.to_string(),
        position: Point::new(center.x, center.y + radius * 0.84),
        color: palette.text_muted,
        size: label_size.into(),
        font: theme::font_weight(iced::font::Weight::Semibold),
        horizontal_alignment: Horizontal::Center,
        vertical_alignment: Vertical::Center,
        ..Default::default()
    });
}

impl<Message> canvas::Program<Message, Theme, Renderer> for DualGaugeProgram<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geom = self.cache.draw(renderer, bounds.size(), |frame| {
            let size = bounds.size();
            if self.horizontal {
                let cell_w = ((size.width - self.gap) * 0.5).max(20.0);
                let cell_size = Size::new(cell_w, size.height);
                draw_single_gauge(
                    frame,
                    Point::ORIGIN,
                    cell_size,
                    "cpu",
                    self.cpu_percent,
                    true,
                    self.palette.accent_blue,
                    self.palette,
                );
                draw_single_gauge(
                    frame,
                    Point::new(cell_w + self.gap, 0.0),
                    cell_size,
                    "gpu",
                    self.gpu_percent,
                    self.gpu_available,
                    self.palette.accent_indigo,
                    self.palette,
                );
            } else {
                let cell_h = ((size.height - self.gap) * 0.5).max(20.0);
                let cell_size = Size::new(size.width, cell_h);
                draw_single_gauge(
                    frame,
                    Point::ORIGIN,
                    cell_size,
                    "cpu",
                    self.cpu_percent,
                    true,
                    self.palette.accent_blue,
                    self.palette,
                );
                draw_single_gauge(
                    frame,
                    Point::new(0.0, cell_h + self.gap),
                    cell_size,
                    "gpu",
                    self.gpu_percent,
                    self.gpu_available,
                    self.palette.accent_indigo,
                    self.palette,
                );
            }
        });

        vec![geom]
    }
}

pub fn view<'a, Message: 'a>(
    telemetry: &'a TelemetrySnapshot,
    caches: &'a TelemetryCaches,
    palette: AppPalette,
) -> Element<'a, Message> {
    let cpu_percent = telemetry.cpu_percent;
    let gpu_percent = telemetry.gpu_percent;
    let gpu_available = telemetry.gpu_available;

    responsive(move |size| {
        let w = size.width.max(120.0);
        let h = size.height.max(120.0);
        let s = (w.min(h) / 480.0).clamp(0.45, 1.4);
        let pad = (18.0 * s).round().max(8.0);
        let show_header = h >= 180.0;
        let header_size = (17.0 * s).round().clamp(11.0, 22.0);

        let gauges = Canvas::new(DualGaugeProgram {
            cache: &caches.combined,
            cpu_percent,
            gpu_percent,
            gpu_available,
            horizontal: w >= h * 0.95,
            gap: (10.0 * s).round(),
            palette,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        let mut body = column![]
            .spacing((6.0 * s).round())
            .width(Length::Fill)
            .height(Length::Fill);
        if show_header {
            body = body.push(
                container(
                    text("SYSTEM TELEMETRY")
                        .size(header_size)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Semibold)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            );
        }
        body = body.push(gauges);

        container(body)
            .padding(pad)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    })
    .into()
}
