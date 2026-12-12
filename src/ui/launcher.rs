use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::widget::{Space, button, column, container, responsive, row, scrollable, text};
use iced::{Background, Border, Element, Length};

use crate::config::{AppConfig, LauncherItem};
use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;
use crate::ui::icons;

fn launcher_list_item<'a>(
    item: &'a LauncherItem,
    scale: f32,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let accent_color = item
        .accent
        .as_deref()
        .and_then(theme::parse_hex_color)
        .unwrap_or(palette.accent_blue);
    let label_size = (25.0 * scale).round().clamp(14.0, 34.0);
    let row_h = (68.0 * scale).round().clamp(42.0, 88.0);
    let badge_sz = (42.0 * scale).round().clamp(26.0, 52.0);
    let icon_sz = (22.0 * scale).round().clamp(14.0, 28.0);
    let chevron_sz = (20.0 * scale).round().clamp(13.0, 26.0);

    let icon_badge = container(icons::launcher_icon(item.kind, icon_sz, accent_color))
        .width(Length::Fixed(badge_sz))
        .height(Length::Fixed(badge_sz))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(theme::with_alpha(
                accent_color,
                if palette.is_dark { 0.18 } else { 0.14 },
            ))),
            border: Border {
                color: theme::with_alpha(accent_color, 0.25),
                width: 1.0,
                radius: Radius::from(12.0),
            },
            ..Default::default()
        });

    let item_row = row![
        icon_badge,
        container(
            text(item.label.as_str())
                .size(label_size)
                .color(palette.text_primary)
                .wrapping(text::Wrapping::None)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
        )
        .width(Length::Fill)
        .clip(true),
        icons::chevron_right(chevron_sz, palette.text_muted),
    ]
    .spacing((12.0 * scale).round())
    .align_y(Vertical::Center)
    .width(Length::Fill);

    button(
        container(item_row)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Left)
            .align_y(Vertical::Center),
    )
    .padding([0, (14.0 * scale).round() as u16])
    .width(Length::Fill)
    .height(Length::Fixed(row_h))
    .style(theme::list_row_button_style(
        palette,
        item.accent.as_deref(),
    ))
    .on_press(UiMessage::LaunchItem(item.id.clone()))
    .into()
}

pub fn adaptive_launcher_columns(width: f32) -> usize {
    if width < 380.0 {
        1
    } else if width > 980.0 {
        3
    } else {
        2
    }
}

pub fn view<'a>(config: &'a AppConfig, palette: AppPalette) -> Element<'a, UiMessage> {
    responsive(move |size| {
        let w = size.width.max(200.0);
        let h = size.height.max(120.0);
        let cols = adaptive_launcher_columns(w);
        let scale = (w / 780.0).min(h / 600.0).clamp(0.55, 1.4);
        let pad = (20.0 * scale).round().max(10.0);
        let gap = (12.0 * scale).round().max(6.0);
        let show_header = h >= 180.0;
        let header_size = (17.0 * scale).round().clamp(11.0, 22.0);

        let list_body: Element<'a, UiMessage> = if config.launchers.is_empty() {
            container(
                text("No Launchers Configured")
                    .size((22.0 * scale).round().max(14.0))
                    .color(palette.text_muted)
                    .wrapping(text::Wrapping::None)
                    .font(theme::font_weight(iced::font::Weight::Medium)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into()
        } else {
            let mut rows_col = column![].spacing(gap).width(Length::Fill);

            for chunk in config.launchers.chunks(cols) {
                let mut r = row![].spacing(gap).width(Length::Fill);
                for item in chunk {
                    r = r.push(launcher_list_item(item, scale, palette));
                }
                for _ in chunk.len()..cols {
                    r = r.push(Space::with_width(Length::Fill));
                }
                rows_col = rows_col.push(r);
            }

            scrollable(rows_col)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        };

        let mut body = column![]
            .spacing((12.0 * scale).round())
            .width(Length::Fill)
            .height(Length::Fill);
        if show_header {
            body = body.push(
                container(
                    text("APPLICATIONS")
                        .size(header_size)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Semibold)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center),
            );
        }
        body = body.push(list_body);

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
    use super::adaptive_launcher_columns;

    #[test]
    fn adaptive_launcher_columns_scales_with_width() {
        assert_eq!(adaptive_launcher_columns(300.0), 1);
        assert_eq!(adaptive_launcher_columns(700.0), 2);
        assert_eq!(adaptive_launcher_columns(1100.0), 3);
    }
}
