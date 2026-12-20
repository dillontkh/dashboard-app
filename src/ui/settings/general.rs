//! General tab in Settings: clock format, polling interval, startup, and config file.

use std::path::Path;

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Element, Length};

use crate::config::{AppConfig, ClockFormat, TELEMETRY_INTERVAL_MAX_MS, TELEMETRY_INTERVAL_MIN_MS};
use crate::theme;
use crate::ui::UiMessage;
use crate::ui::settings::theme::{SettingsTheme, settings_input_style, settings_scrollbar};
use crate::ui::settings::widgets::{
    GROUP_ROW_PAD_X, SegmentItem, apple_switch, grouped_card, page_header, section_heading,
    segmented_control, setting_row,
};

const MAX_DISPLAY_PATH_CHARS: usize = 38;

pub fn is_valid_telemetry_interval(input: &str) -> bool {
    input
        .trim()
        .parse::<u64>()
        .is_ok_and(|v| (TELEMETRY_INTERVAL_MIN_MS..=TELEMETRY_INTERVAL_MAX_MS).contains(&v))
}

fn truncate_left_ellipsis(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = s.chars().skip(count.saturating_sub(keep)).collect();
    format!("\u{2026}{tail}")
}

/// Condenses a long filesystem path cleanly (`...\parent\file.toml`), handling root,
/// UNC, forward-slash, multi-byte Unicode, and oversized single-segment paths.
pub fn short_display_path(path: &Path) -> String {
    let raw_cow = path.to_string_lossy();
    let raw: &str = &raw_cow;
    if raw.chars().count() <= MAX_DISPLAY_PATH_CHARS {
        return raw.to_string();
    }
    let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
        return truncate_left_ellipsis(raw, MAX_DISPLAY_PATH_CHARS);
    };
    let sep = if raw.contains('/') && !raw.contains('\\') {
        '/'
    } else {
        '\\'
    };
    let condensed = match path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
    {
        Some(parent) => format!("\u{2026}{sep}{parent}{sep}{file}"),
        None => format!("\u{2026}{sep}{file}"),
    };
    if condensed.chars().count() <= MAX_DISPLAY_PATH_CHARS {
        condensed
    } else {
        truncate_left_ellipsis(&format!("\u{2026}{sep}{file}"), MAX_DISPLAY_PATH_CHARS)
    }
}

pub fn view<'a>(
    draft: &'a AppConfig,
    interval_input: &'a str,
    config_path: &'a Path,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let palette = st.palette;
    let header = page_header(
        "General",
        "Clock format, polling interval, and startup behavior.",
        palette,
    );

    let clock_row = setting_row(
        "Clock Format",
        "12-hour or 24-hour display",
        segmented_control(
            [
                SegmentItem {
                    label: "24-Hour",
                    active: draft.clock_format == ClockFormat::H24,
                    msg: UiMessage::SetClockFormat(ClockFormat::H24),
                },
                SegmentItem {
                    label: "12-Hour",
                    active: draft.clock_format == ClockFormat::H12,
                    msg: UiMessage::SetClockFormat(ClockFormat::H12),
                },
            ],
            st,
        ),
        palette,
    );

    let interval_valid = is_valid_telemetry_interval(interval_input);

    let interval_row = setting_row(
        "CPU, RAM & GPU Poll Interval",
        format!(
            "Milliseconds between sensor updates ({TELEMETRY_INTERVAL_MIN_MS}\u{2013}{TELEMETRY_INTERVAL_MAX_MS} ms)"
        ),
        row![
            text_input("5000", interval_input)
                .on_input(UiMessage::SetTelemetryIntervalInput)
                .padding([6, 10])
                .size(13.0)
                .width(Length::Fixed(84.0))
                .style(settings_input_style(st, !interval_valid)),
            text("ms")
                .size(12.5)
                .color(palette.text_muted)
                .font(theme::font_weight(iced::font::Weight::Medium)),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .into(),
        palette,
    );

    let startup_row = setting_row(
        "Launch at Windows Startup",
        "Automatically start Xeneon Dashboard when signing in",
        apple_switch(
            draft.launch_at_startup,
            palette,
            st.surfaces.is_light_surface,
            UiMessage::ToggleLaunchAtStartup,
        ),
        palette,
    );

    let short_path = short_display_path(config_path);
    let config_row = row![
        column![
            text("Configuration File")
                .size(13.5)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Medium)),
            text(short_path).size(11.5).color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        row![
            button(
                container(
                    text("Open Folder")
                        .size(12.5)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                )
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([6, 12])
            .height(Length::Fixed(30.0))
            .style(theme::ghost_button_style(palette))
            .on_press(UiMessage::OpenConfigFolder),
            button(
                container(
                    text("Reload")
                        .size(12.5)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                )
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([6, 12])
            .height(Length::Fixed(30.0))
            .style(theme::ghost_button_style(palette))
            .on_press(UiMessage::ReloadConfig),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .padding([11.0, GROUP_ROW_PAD_X])
    .into();

    scrollable(
        column![
            header,
            Space::with_height(2),
            section_heading("Clock & Sensors", palette),
            grouped_card(vec![clock_row, interval_row], st),
            Space::with_height(2),
            section_heading("System & Files", palette),
            grouped_card(vec![startup_row, config_row], st),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .direction(settings_scrollbar())
    .style(theme::scrollable_style(palette))
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_display_path_condenses_long_paths() {
        assert_eq!(
            short_display_path(Path::new(
                r"C:\Users\alice\AppData\Roaming\xeneon-dashboard\config.toml"
            )),
            "\u{2026}\\xeneon-dashboard\\config.toml"
        );
        assert_eq!(
            short_display_path(Path::new(
                "/home/alice/.config/xeneon-dashboard/config.toml"
            )),
            "\u{2026}/xeneon-dashboard/config.toml"
        );
        // Root path with no named parent directory still condenses when long.
        let root_long = r"C:\very_long_dashboard_configuration_file_name_for_root.toml";
        let shortened_root = short_display_path(Path::new(root_long));
        assert!(shortened_root.starts_with('\u{2026}'));
        assert!(shortened_root.chars().count() <= MAX_DISPLAY_PATH_CHARS);
        // Multi-byte Unicode short paths under char limit are left intact.
        let unicode_ok = "C:\\Users\\é\\xeneon\\config.toml";
        assert_eq!(short_display_path(Path::new(unicode_ok)), unicode_ok);
        assert_eq!(short_display_path(Path::new("config.toml")), "config.toml");
    }

    #[test]
    fn interval_validation_matches_config_bounds() {
        assert!(is_valid_telemetry_interval("250"));
        assert!(is_valid_telemetry_interval("60000"));
        assert!(!is_valid_telemetry_interval("249"));
        assert!(!is_valid_telemetry_interval("60001"));
        assert!(!is_valid_telemetry_interval(""));
    }
}
