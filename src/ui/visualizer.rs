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
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn sample_band(values: &[f32; VISUALIZER_BAND_COUNT], frac: f32) -> f32 {
    let scaled = frac.clamp(0.0, 1.0) * ((VISUALIZER_BAND_COUNT - 1) as f32);
    let i0 = scaled.floor() as usize;
    let i1 = (i0 + 1).min(VISUALIZER_BAND_COUNT - 1);
    let t = scaled - (i0 as f32);
    (values[i0] * (1.0 - t) + values[i1] * t).clamp(0.0, 1.0)
}

impl<'a, Message> Widget<Message, Theme, Renderer> for SpectrumWidget<'a> {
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

        let bar_count = ((w / 17.0).floor() as usize).clamp(14, VISUALIZER_BAND_COUNT);
        let gap = ((w / (bar_count as f32)) * 0.34).clamp(3.0, 8.0);
        let total_gaps = gap * ((bar_count.saturating_sub(1)) as f32);
        let bar_w = ((w - total_gaps) / (bar_count as f32)).max(3.0);
        let used_w = bar_w * (bar_count as f32) + total_gaps;
        let x_offset = bounds.x + (w - used_w) * 0.5;
        let bottom_y = bounds.y + h;

        let cap_h = (bar_w * 0.30).clamp(2.5, 4.5);
        let cap_gap = (bar_w * 0.28).clamp(2.5, 4.5);
        let top_reserve = cap_h + cap_gap + 2.0;
        let rest_h = (bar_w * 0.55).clamp(3.0, 6.0);
        let max_bar_h = (h - top_reserve).max(rest_h + 2.0);
        let bar_radius = Radius::from((bar_w * 0.5).min(6.0));
        let cap_radius = Radius::from(cap_h * 0.5);

        for i in 0..bar_count {
            let frac = if bar_count > 1 {
                (i as f32) / ((bar_count - 1) as f32)
            } else {
                0.0
            };
            let level = sample_band(&self.snapshot.bands, frac);
            let peak = sample_band(&self.snapshot.peaks, frac).max(level);
            let x = x_offset + (i as f32) * (bar_w + gap);

            if level <= 0.012 && peak <= 0.015 {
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

            if peak > 0.03 {
                let peak_bar_h = rest_h + peak * (max_bar_h - rest_h);
                let cap_y = (bottom_y - peak_bar_h - cap_gap - cap_h).max(bounds.y);
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(x, cap_y), Size::new(bar_w, cap_h)),
                        border: Border {
                            radius: cap_radius,
                            ..Border::default()
                        },
                        shadow: Shadow::default(),
                    },
                    Background::Color(theme::with_alpha(base_color, 0.92)),
                );
            }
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
