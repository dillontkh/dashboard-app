//! Apple System Settings-inspired window shell (sidebar, footer, and tab dispatch).

mod appearance;
mod general;
mod launchers;
mod layout;
mod theme;
mod widgets;

use std::borrow::Cow;

use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Background, Border, Color, Element, Length, Padding, Shadow};

use crate::config::{
    DisplayMode, LauncherKind, TELEMETRY_INTERVAL_MAX_MS, TELEMETRY_INTERVAL_MIN_MS,
};
use crate::theme::{self as app_theme, AppPalette};
use crate::ui::settings::theme::{SettingsTheme, mix_color, pill_button_style};
use crate::ui::settings::widgets::{color_dot, hairline, vertical_hairline};
use crate::ui::{BannerTone, SettingsTab, SettingsViewCtx, UiMessage, icons};

const TABS: [(&str, SettingsTab); 4] = [
    ("General", SettingsTab::General),
    ("Appearance", SettingsTab::Appearance),
    ("Layout", SettingsTab::Layout),
    ("App Launcher", SettingsTab::AppLauncher),
];

fn nav_badge(
    tab: SettingsTab,
    is_active: bool,
    palette: AppPalette,
) -> Element<'static, UiMessage> {
    let icon: iced::widget::svg::Svg<'static> = match tab {
        SettingsTab::General => icons::gear(14.0, Color::WHITE),
        SettingsTab::Appearance => icons::paintbrush(14.0, Color::WHITE),
        SettingsTab::Layout => icons::layout_grid(14.0, Color::WHITE),
        SettingsTab::AppLauncher => icons::launcher_icon(LauncherKind::App, 14.0, Color::WHITE),
    };

    if is_active {
        return container(icon)
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into();
    }

    let badge_color = match tab {
        SettingsTab::General => Color::from_rgb8(118, 118, 124),
        SettingsTab::Appearance => palette.accent_blue,
        SettingsTab::Layout => Color::from_rgb8(94, 92, 230),
        SettingsTab::AppLauncher => Color::from_rgb8(245, 158, 11),
    };

    container(icon)
        .width(Length::Fixed(22.0))
        .height(Length::Fixed(22.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(badge_color)),
            border: Border {
                radius: Radius::from(6.0),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn nav_item(
    label: &str,
    tab: SettingsTab,
    active: SettingsTab,
    st: SettingsTheme,
) -> Element<'_, UiMessage> {
    let is_active = tab == active;
    let palette = st.palette;

    let content = row![
        nav_badge(tab, is_active, palette),
        text(label)
            .size(13.5)
            .font(app_theme::font_weight(if is_active {
                iced::font::Weight::Semibold
            } else {
                iced::font::Weight::Medium
            })),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    button(
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Left)
            .align_y(Vertical::Center),
    )
    .padding([0, 10])
    .width(Length::Fill)
    .height(Length::Fixed(34.0))
    .on_press(UiMessage::SwitchSettingsTab(tab))
    .style(move |_theme, status| {
        let bg = if is_active {
            palette.accent_blue
        } else if status == button::Status::Hovered {
            mix_color(st.surfaces.sidebar_bg, palette.text_primary, 0.06)
        } else if status == button::Status::Pressed {
            mix_color(st.surfaces.sidebar_bg, palette.text_primary, 0.10)
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_active {
                Color::WHITE
            } else {
                palette.text_primary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(8.0),
            },
            shadow: Shadow::default(),
        }
    })
    .into()
}

fn mode_button(
    label: &str,
    mode: DisplayMode,
    current: DisplayMode,
    st: SettingsTheme,
) -> Element<'_, UiMessage> {
    let active = mode == current;
    button(
        container(
            text(label)
                .size(12.5)
                .font(app_theme::font_weight(if active {
                    iced::font::Weight::Semibold
                } else {
                    iced::font::Weight::Medium
                })),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding([0, 10])
    .width(Length::Fill)
    .height(Length::Fixed(29.0))
    .on_press(UiMessage::SetDisplayMode(mode))
    .style(pill_button_style(st, active, 0.05))
    .into()
}

pub fn view(ctx: SettingsViewCtx<'_>) -> Element<'_, UiMessage> {
    let SettingsViewCtx {
        draft,
        window_status,
        edit_mode,
        has_unsaved,
        active_tab,
        expanded_launcher_ids,
        interval_input,
        color_picker,
        color_hex_input,
        color_section_bounds,
        advanced_colors_open,
        config_path,
        status_banner,
    } = ctx;
    let st = SettingsTheme::from_config(draft);
    let palette = st.palette;

    let monitor_label = if window_status.monitor_name.trim().is_empty() {
        if window_status.is_secondary_monitor {
            "Secondary Display"
        } else {
            "Primary Display"
        }
    } else {
        window_status.monitor_name.as_str()
    };

    let monitor_pill = row![
        color_dot(7.0, palette.accent_emerald, Color::TRANSPARENT, 0.0),
        container(
            text(monitor_label)
                .size(11.5)
                .color(palette.text_secondary)
                .font(app_theme::font_weight(iced::font::Weight::Medium)),
        )
        .height(Length::Fixed(16.0))
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(7)
    .align_y(Vertical::Center);

    let sidebar_well_bg = if st.surfaces.is_light_surface {
        mix_color(st.surfaces.sidebar_bg, Color::BLACK, 0.055)
    } else {
        mix_color(st.surfaces.sidebar_bg, Color::BLACK, 0.24)
    };
    let display_mode_well = container(
        column![
            mode_button(
                "Windowed",
                DisplayMode::Windowed,
                draft.window.display_mode,
                st,
            ),
            mode_button(
                "Borderless Window",
                DisplayMode::Borderless,
                draft.window.display_mode,
                st,
            ),
            mode_button(
                "Fullscreen",
                DisplayMode::Fullscreen,
                draft.window.display_mode,
                st,
            ),
        ]
        .spacing(2),
    )
    .padding(3)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(sidebar_well_bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::from(9.0),
        },
        ..Default::default()
    });

    let mut sidebar_col = column![
        container(
            text("Settings")
                .size(18)
                .color(palette.text_primary)
                .font(app_theme::font_weight(iced::font::Weight::Semibold)),
        )
        .padding(Padding {
            top: 2.0,
            right: 6.0,
            bottom: 8.0,
            left: 6.0,
        }),
    ]
    .spacing(4)
    .width(Length::Fill)
    .height(Length::Fill);

    for (label, tab) in TABS {
        sidebar_col = sidebar_col.push(nav_item(label, tab, active_tab, st));
    }

    sidebar_col = sidebar_col
        .push(Space::with_height(Length::Fill))
        .push(hairline(st.surfaces.hairline))
        .push(Space::with_height(6))
        .push(monitor_pill)
        .push(Space::with_height(4))
        .push(
            text("DISPLAY MODE")
                .size(10)
                .color(palette.text_muted)
                .font(app_theme::font_weight(iced::font::Weight::Semibold)),
        )
        .push(display_mode_well);

    let sidebar = container(sidebar_col)
        .padding([18, 14])
        .width(Length::Fixed(216.0))
        .height(Length::Fill)
        .style(move |_| container::Style {
            text_color: Some(palette.text_primary),
            background: Some(Background::Color(st.surfaces.sidebar_bg)),
            ..Default::default()
        });

    let main_tab_content = match active_tab {
        SettingsTab::General => general::view(draft, interval_input, config_path, st),
        SettingsTab::Appearance => appearance::view(
            draft,
            color_picker,
            color_hex_input,
            &color_section_bounds,
            advanced_colors_open,
            st,
        ),
        SettingsTab::Layout => layout::view(draft, edit_mode, st),
        SettingsTab::AppLauncher => launchers::view(draft, expanded_launcher_ids, st),
    };

    let interval_valid = general::is_valid_telemetry_interval(interval_input);
    let launcher_accent_invalid = launchers::has_invalid_launcher_accent(&draft.launchers);
    let can_save = interval_valid && !launcher_accent_invalid;

    let (status_text, status_color): (Cow<'_, str>, Color) = if !interval_valid {
        (
            Cow::Owned(format!(
                "Polling interval must be {TELEMETRY_INTERVAL_MIN_MS}\u{2013}{TELEMETRY_INTERVAL_MAX_MS} ms"
            )),
            palette.accent_danger,
        )
    } else if launcher_accent_invalid {
        (
            Cow::Borrowed("Launcher accent color must be a valid hex code (e.g. #3B82F6)"),
            palette.accent_danger,
        )
    } else if let Some(banner) = status_banner {
        let color = match banner.tone {
            BannerTone::Error => palette.accent_danger,
            BannerTone::Info => palette.accent_blue,
            BannerTone::Success => palette.accent_emerald,
        };
        (Cow::Borrowed(banner.text), color)
    } else if has_unsaved {
        (Cow::Borrowed("Unsaved changes"), palette.accent_blue)
    } else {
        (Cow::Borrowed(""), palette.accent_emerald)
    };

    let show_footer =
        has_unsaved || !interval_valid || launcher_accent_invalid || status_banner.is_some();

    let mut content_col = column![
        container(main_tab_content)
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .spacing(12)
    .width(Length::Fill)
    .height(Length::Fill);

    if show_footer {
        let status_indicator: Element<'_, UiMessage> = if status_text.is_empty() {
            Space::with_width(Length::Fill).into()
        } else {
            row![
                color_dot(7.0, status_color, Color::TRANSPARENT, 0.0),
                text(status_text)
                    .size(12.5)
                    .color(status_color)
                    .font(app_theme::font_weight(iced::font::Weight::Medium)),
            ]
            .spacing(8)
            .align_y(Vertical::Center)
            .width(Length::Fill)
            .into()
        };

        let mut footer = row![status_indicator]
            .spacing(10)
            .align_y(Vertical::Center)
            .width(Length::Fill);

        if has_unsaved {
            footer = footer.push(
                button(
                    row![
                        icons::rewind(13.5, palette.accent_danger),
                        text("Revert")
                            .size(12.5)
                            .color(palette.accent_danger)
                            .font(app_theme::font_weight(iced::font::Weight::Medium)),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([6, 10])
                .style(app_theme::danger_ghost_button_style(palette))
                .on_press(UiMessage::RevertSettings),
            );

            footer = footer.push(
                button(
                    container(
                        text("Save Changes")
                            .size(12.5)
                            .font(app_theme::font_weight(iced::font::Weight::Semibold)),
                    )
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                )
                .padding([0, 16])
                .height(Length::Fixed(32.0))
                .style(app_theme::primary_button_style(palette))
                .on_press_maybe(can_save.then_some(UiMessage::SaveSettings)),
            );
        }

        content_col = content_col
            .push(hairline(st.surfaces.hairline))
            .push(footer);
    }

    let content_pane = container(content_col)
        .padding([20, 24])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(app_theme::canvas_style(palette));

    container(
        row![
            sidebar,
            vertical_hairline(st.surfaces.hairline),
            content_pane
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(app_theme::canvas_style(palette))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::types::WindowStatus;
    use crate::ui::{ColorField, ColorPickerState};
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    #[test]
    fn settings_view_builds_for_every_tab_and_hex_box_state() {
        let config = AppConfig::default();
        let window_status = WindowStatus::default();
        let expanded = HashSet::new();
        let picker = ColorPickerState {
            mode: config.theme_mode,
            field: ColorField::Accent,
            hue: 0.6,
            sat: 0.7,
            val: 0.9,
            sticky_offset: 42.0,
        };
        let bounds = Arc::new(Mutex::new(None));

        for tab in [
            SettingsTab::General,
            SettingsTab::Appearance,
            SettingsTab::Layout,
            SettingsTab::AppLauncher,
        ] {
            for (hex, unsaved, adv) in [
                (None, false, false),
                (Some("#A855F7"), true, true),
                (Some("3B8"), true, false),
                (Some("not a color"), false, true),
            ] {
                drop(view(SettingsViewCtx {
                    draft: &config,
                    window_status: &window_status,
                    edit_mode: false,
                    has_unsaved: unsaved,
                    active_tab: tab,
                    expanded_launcher_ids: &expanded,
                    interval_input: "5000",
                    color_picker: &picker,
                    color_hex_input: hex,
                    color_section_bounds: Arc::clone(&bounds),
                    advanced_colors_open: adv,
                    config_path: std::path::Path::new("config.toml"),
                    status_banner: None,
                }));
            }
        }
    }
}
