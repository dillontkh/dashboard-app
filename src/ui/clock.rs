use chrono::{DateTime, Datelike, Local, Timelike};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{column, container, responsive, row, Space, text};
use iced::{Element, Length};

use crate::config::ClockFormat;
use crate::theme::{self, AppPalette};

/// Formats time string without seconds, e.g. `5:43pm` or `17:43`.
pub fn format_clock_string(now: DateTime<Local>, format: ClockFormat) -> String {
    match format {
        ClockFormat::H12 => {
            let (is_pm, h12) = now.hour12();
            let suffix = if is_pm { "pm" } else { "am" };
            format!("{h12}:{:02}{suffix}", now.minute())
        }
        ClockFormat::H24 => {
            format!("{:02}:{:02}", now.hour(), now.minute())
        }
    }
}

/// Formats date string like `11 Dec 2026`.
pub fn format_date_string(now: DateTime<Local>) -> String {
    format!("{} {}", now.day(), now.format("%b %Y"))
}

pub fn view<'a, Message: 'a>(
    now: DateTime<Local>,
    clock_format: ClockFormat,
    palette: AppPalette,
) -> Element<'a, Message> {
    responsive(move |size| {
        let time_str = format_clock_string(now, clock_format);
        let weekday = now.format("%A").to_string();
        let date_str = format_date_string(now);

        let w = size.width.max(120.0);
        let h = size.height.max(80.0);
        let compact_horizontal = w > h * 2.5 && h < 180.0;

        if compact_horizontal {
            let s = (h / 160.0).min(w / 620.0).clamp(0.65, 1.5);
            let time_size = (56.0 * s).round();
            let weekday_size = (26.0 * s).round();
            let date_size = (22.0 * s).round();

            let inner = row![
                text(time_str)
                    .size(time_size)
                    .color(palette.text_primary)
                    .wrapping(text::Wrapping::None)
                    .font(theme::font_weight(iced::font::Weight::Bold)),
                Space::with_width(Length::Fill),
                column![
                    text(weekday)
                        .size(weekday_size)
                        .color(palette.text_secondary)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Semibold)),
                    text(date_str)
                        .size(date_size)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                ]
                .spacing(2)
                .align_x(Horizontal::Right),
            ]
            .spacing((16.0 * s).round())
            .align_y(Vertical::Center)
            .width(Length::Fill);

            container(inner)
                .padding((18.0 * s).round())
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Vertical::Center)
                .into()
        } else {
            let s = (w / 700.0).min(h / 280.0).clamp(0.45, 1.8);
            let time_size = (88.0 * s).round().max(28.0);
            let weekday_size = (34.0 * s).round().max(16.0);
            let date_size = (28.0 * s).round().max(14.0);
            let pad = (18.0 * s).round().max(10.0);

            let content = column![
                Space::with_height(Length::Fill),
                container(
                    text(time_str)
                        .size(time_size)
                        .color(palette.text_primary)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Bold)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .clip(true),
                container(
                    text(weekday)
                        .size(weekday_size)
                        .color(palette.text_secondary)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Semibold)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .clip(true),
                container(
                    text(date_str)
                        .size(date_size)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                )
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .clip(true),
                Space::with_height(Length::Fill),
            ]
            .spacing((4.0 * s).round())
            .align_x(Horizontal::Center)
            .width(Length::Fill)
            .height(Length::Fill);

            container(content)
                .padding(pad)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .into()
        }
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn format_clock_and_date_has_no_seconds() {
        let dt = Local.with_ymd_and_hms(2026, 12, 11, 17, 43, 59).unwrap();
        assert_eq!(format_clock_string(dt, ClockFormat::H12), "5:43pm");
        assert_eq!(format_clock_string(dt, ClockFormat::H24), "17:43");
        assert_eq!(format_date_string(dt), "11 Dec 2026");
    }
}
