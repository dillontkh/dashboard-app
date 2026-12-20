use std::sync::Mutex;

use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Geometry, LineCap, Path, Stroke};
use iced::widget::{column, container, responsive, text};
use iced::{Color, Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme};

use crate::theme::{self, AppPalette};
use crate::types::TelemetrySnapshot;

#[derive(Debug, PartialEq)]
struct CacheKey {
    cpu_bits: u32,
    ram_bits: u32,
    gpu_bits: u32,
    gpu_available: bool,
    horizontal: bool,
    gap_bits: u32,
    accent_blue: [u32; 4],
    accent_emerald: [u32; 4],
    accent_indigo: [u32; 4],
    text_primary: [u32; 4],
    text_muted: [u32; 4],
    border_strong: [u32; 4],
    is_dark: bool,
}

fn color_bits(c: Color) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

impl CacheKey {
    fn from_program(p: &TelemetryGaugeProgram<'_>) -> Self {
        Self {
            cpu_bits: p.cpu_percent.to_bits(),
            ram_bits: p.ram_percent.to_bits(),
            gpu_bits: p.gpu_percent.to_bits(),
            gpu_available: p.gpu_available,
            horizontal: p.horizontal,
            gap_bits: p.gap.to_bits(),
            accent_blue: color_bits(p.palette.accent_blue),
            accent_emerald: color_bits(p.palette.accent_emerald),
            accent_indigo: color_bits(p.palette.accent_indigo),
            text_primary: color_bits(p.palette.text_primary),
            text_muted: color_bits(p.palette.text_muted),
            border_strong: color_bits(p.palette.border_strong),
            is_dark: p.palette.is_dark,
        }
    }
}

pub struct TelemetryCaches {
    pub combined: canvas::Cache,
    last_key: Mutex<Option<CacheKey>>,
}

impl Default for TelemetryCaches {
    fn default() -> Self {
        Self {
            combined: canvas::Cache::new(),
            last_key: Mutex::new(None),
        }
    }
}

impl TelemetryCaches {
    pub fn clear(&self) {
        self.combined.clear();
        if let Ok(mut key) = self.last_key.lock() {
            *key = None;
        }
    }

    fn sync_key(&self, key: CacheKey) {
        let mut last = self
            .last_key
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.as_ref() != Some(&key) {
            self.combined.clear();
            *last = Some(key);
        }
    }
}

struct TelemetryGaugeProgram<'a> {
    caches: &'a TelemetryCaches,
    cpu_percent: f32,
    ram_percent: f32,
    gpu_percent: f32,
    gpu_available: bool,
    horizontal: bool,
    gap: f32,
    palette: AppPalette,
}

#[expect(
    clippy::too_many_arguments,
    reason = "canvas draw helper passes layout geometry inline"
)]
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

    let finite_pct = if available && percent.is_finite() {
        Some(percent.clamp(0.0, 100.0))
    } else {
        None
    };

    if let Some(pct) = finite_pct {
        let clamped = pct / 100.0;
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

    let value_text = match finite_pct {
        Some(pct) => format!("{pct:.0}%"),
        None => "N/A".to_string(),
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

impl<Message> canvas::Program<Message, Theme, Renderer> for TelemetryGaugeProgram<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        self.caches.sync_key(CacheKey::from_program(self));
        let geom = self.caches.combined.draw(renderer, bounds.size(), |frame| {
            let size = bounds.size();
            let gauges = [
                ("cpu", self.cpu_percent, true, self.palette.accent_blue),
                ("ram", self.ram_percent, true, self.palette.accent_emerald),
                (
                    "gpu",
                    self.gpu_percent,
                    self.gpu_available,
                    self.palette.accent_indigo,
                ),
            ];
            let (cell_size, step) = if self.horizontal {
                let cell_w = ((size.width - self.gap * 2.0) / 3.0).max(20.0);
                (
                    Size::new(cell_w, size.height),
                    Point::new(cell_w + self.gap, 0.0),
                )
            } else {
                let cell_h = ((size.height - self.gap * 2.0) / 3.0).max(20.0);
                (
                    Size::new(size.width, cell_h),
                    Point::new(0.0, cell_h + self.gap),
                )
            };
            for (idx, (label, percent, available, accent)) in (0_u8..).zip(gauges) {
                let i = f32::from(idx);
                draw_single_gauge(
                    frame,
                    Point::new(step.x * i, step.y * i),
                    cell_size,
                    label,
                    percent,
                    available,
                    accent,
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
    let ram_percent = telemetry.ram_percent;
    let gpu_percent = telemetry.gpu_percent;
    let gpu_available = telemetry.gpu_available;

    responsive(move |size| {
        let w = size.width.max(120.0);
        let h = size.height.max(120.0);
        let s = (w.min(h) / 480.0).clamp(0.45, 1.4);
        let pad = (18.0 * s).round().max(8.0);
        let show_header = h >= 180.0;
        let header_size = (17.0 * s).round().clamp(11.0, 22.0);

        let gauges = Canvas::new(TelemetryGaugeProgram {
            caches,
            cpu_percent,
            ram_percent,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeMode;

    #[test]
    fn telemetry_caches_invalidate_when_palette_changes() {
        let caches = TelemetryCaches::default();
        let dark = theme::palette(ThemeMode::Dark);
        let light = theme::palette(ThemeMode::Light);

        let p1 = TelemetryGaugeProgram {
            caches: &caches,
            cpu_percent: 25.0,
            ram_percent: 50.0,
            gpu_percent: 10.0,
            gpu_available: true,
            horizontal: true,
            gap: 10.0,
            palette: dark,
        };
        caches.sync_key(CacheKey::from_program(&p1));
        assert!(caches.last_key.lock().unwrap().is_some());

        let p2 = TelemetryGaugeProgram {
            palette: light,
            ..p1
        };
        let k2 = CacheKey::from_program(&p2);
        assert_ne!(caches.last_key.lock().unwrap().as_ref(), Some(&k2));
        caches.sync_key(k2);
    }

    #[test]
    fn telemetry_caches_invalidate_when_ram_or_emerald_changes() {
        let caches = TelemetryCaches::default();
        let dark = theme::palette(ThemeMode::Dark);

        let p1 = TelemetryGaugeProgram {
            caches: &caches,
            cpu_percent: 25.0,
            ram_percent: 50.0,
            gpu_percent: 10.0,
            gpu_available: true,
            horizontal: true,
            gap: 10.0,
            palette: dark,
        };
        caches.sync_key(CacheKey::from_program(&p1));

        let p_ram = TelemetryGaugeProgram {
            ram_percent: 51.0,
            ..p1
        };
        let k_ram = CacheKey::from_program(&p_ram);
        assert_ne!(caches.last_key.lock().unwrap().as_ref(), Some(&k_ram));
        caches.sync_key(k_ram);

        let mut custom_palette = dark;
        custom_palette.accent_emerald = Color::from_rgb(0.2, 0.9, 0.5);
        let p_emerald = TelemetryGaugeProgram {
            palette: custom_palette,
            ..p_ram
        };
        let k_emerald = CacheKey::from_program(&p_emerald);
        assert_ne!(caches.last_key.lock().unwrap().as_ref(), Some(&k_emerald));
        caches.sync_key(k_emerald);
    }
}
