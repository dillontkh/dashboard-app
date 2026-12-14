use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::alignment::Horizontal;
use iced::border::{Border, Radius};
use iced::mouse;
use iced::widget::{column, container, responsive, text};
use iced::{Background, Color, Element, Length, Point, Rectangle, Renderer, Shadow, Size, Theme};

use crate::theme::{self, AppPalette};
use crate::types::{VISUALIZER_BAND_COUNT, VisualizerSnapshot};

struct SpectrumWidget<'a> {
    snapshot: &'a VisualizerSnapshot,
    palette: AppPalette,
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn sample_band(values: &[f32; VISUALIZER_BAND_COUNT], frac: f32) -> f32 {
    let f = if frac.is_finite() {
        frac.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let scaled = f * ((VISUALIZER_BAND_COUNT - 1) as f32);
    let i0 = (scaled.floor() as usize).min(VISUALIZER_BAND_COUNT - 1);
    let i1 = (i0 + 1).min(VISUALIZER_BAND_COUNT - 1);
    let t = scaled - (i0 as f32);
    let raw = values[i0] * (1.0 - t) + values[i1] * t;
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl<Message> Widget<Message, Theme, Renderer> for SpectrumWidget<'_> {
    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fill,
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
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
        if w < 16.0 || h < 12.0 {
            return;
        }

        // Minimum visible bars; must never exceed the band count or `clamp`
        // below would panic.
        const MIN_BARS: usize = 14;
        const _: () = assert!(MIN_BARS <= VISUALIZER_BAND_COUNT);
        let bar_count = ((w / 17.0).floor() as usize).clamp(MIN_BARS, VISUALIZER_BAND_COUNT);
        let gap = ((w / (bar_count as f32)) * 0.34).clamp(3.0, 8.0);
        let total_gaps = gap * ((bar_count.saturating_sub(1)) as f32);
        let bar_w = ((w - total_gaps) / (bar_count as f32)).max(3.0);
        let used_w = bar_w * (bar_count as f32) + total_gaps;
        let x_offset = bounds.x + (w - used_w) * 0.5;
        let bottom_y = bounds.y + h;

        let rest_h = (bar_w * 0.55).clamp(3.0, 6.0);
        let max_bar_h = (h - 2.0).max(rest_h + 2.0);
        let bar_radius = Radius::from((bar_w * 0.5).min(6.0));

        for i in 0..bar_count {
            let frac = if bar_count > 1 {
                (i as f32) / ((bar_count - 1) as f32)
            } else {
                0.0
            };
            let level = sample_band(&self.snapshot.bands, frac);
            let x = x_offset + (i as f32) * (bar_w + gap);

            if level <= 0.012 {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new(x, bottom_y - rest_h),
                            Size::new(bar_w, rest_h),
                        ),
                        border: Border {
                            radius: bar_radius,
                            ..Border::default()
                        },
                        shadow: Shadow::default(),
                    },
                    Background::Color(self.palette.border_strong),
                );
                continue;
            }

            let base_color = lerp_color(self.palette.accent_blue, self.palette.accent_indigo, frac);
            let active_fill = lerp_color(base_color, self.palette.text_primary, level * 0.14);
            let bar_h = (rest_h + level * (max_bar_h - rest_h)).min(max_bar_h);
            let bar_y = bottom_y - bar_h;

            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(x, bar_y), Size::new(bar_w, bar_h)),
                    border: Border {
                        radius: bar_radius,
                        ..Border::default()
                    },
                    shadow: Shadow::default(),
                },
                Background::Color(active_fill),
            );
        }
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        _event: iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> iced::event::Status {
        iced::event::Status::Ignored
    }
}

impl<'a, Message: 'a> From<SpectrumWidget<'a>> for Element<'a, Message> {
    fn from(widget: SpectrumWidget<'a>) -> Self {
        Element::new(widget)
    }
}

pub fn view<'a, Message: 'a>(
    snapshot: &'a VisualizerSnapshot,
    palette: AppPalette,
) -> Element<'a, Message> {
    responsive(move |size| {
        let w = size.width.max(120.0);
        let h = size.height.max(80.0);
        let s = (w.min(h) / 360.0).clamp(0.45, 1.35);
        let pad = (16.0 * s).round().max(8.0);
        let show_header = h >= 135.0;
        let header_size = (17.0 * s).round().clamp(11.0, 22.0);

        let mut body = column![]
            .spacing((8.0 * s).round().max(4.0))
            .width(Length::Fill)
            .height(Length::Fill);

        if show_header {
            body = body.push(
                container(
                    text("AUDIO VISUALIZER")
                        .size(header_size)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Semibold)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            );
        }

        body = body.push(Element::from(SpectrumWidget { snapshot, palette }));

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

    #[test]
    fn sample_band_handles_nan_and_interpolates() {
        let mut bands = [0.0_f32; VISUALIZER_BAND_COUNT];
        bands[0] = 0.2;
        bands[1] = 0.8;
        bands[2] = f32::NAN;
        bands[VISUALIZER_BAND_COUNT - 1] = 1.5;

        assert_eq!(sample_band(&bands, f32::NAN), 0.2);
        assert_eq!(sample_band(&bands, 0.05), 0.0);
        assert_eq!(sample_band(&bands, 1.0), 1.0);
    }

    #[test]
    fn lerp_color_clamps_non_finite() {
        let a = Color::from_rgb(0.0, 0.5, 1.0);
        let b = Color::from_rgb(1.0, 0.5, 0.0);
        assert_eq!(lerp_color(a, b, f32::NAN), a);
        assert_eq!(lerp_color(a, b, 2.0), b);
    }
}
