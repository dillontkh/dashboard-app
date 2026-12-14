//! Reusable Apple System Settings layout primitives and helper widgets.

use std::borrow::Cow;

use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::widget::{Space, button, column, container, row, text, toggler};
use iced::{Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use crate::theme::{self, AppPalette};
use crate::ui::settings::theme::{SettingsTheme, card_container_style, pill_button_style};
use crate::ui::{UiMessage, icons, launcher_list};

pub const GROUP_ROW_PAD_X: f32 = 16.0;

pub fn hairline(color: Color) -> Element<'static, UiMessage> {
    container(Space::new(Length::Fill, 1.0))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        })
        .into()
}

pub fn inset_hairline(color: Color) -> Element<'static, UiMessage> {
    container(hairline(color))
        .padding([0.0, GROUP_ROW_PAD_X])
        .width(Length::Fill)
        .into()
}

pub fn vertical_hairline(color: Color) -> Element<'static, UiMessage> {
    container(Space::new(1.0, Length::Fill))
        .width(Length::Fixed(1.0))
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        })
        .into()
}

pub fn page_header<'a>(
    title: &'a str,
    subtitle: &'a str,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    column![
        text(title)
            .size(20)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Semibold)),
        text(subtitle).size(12.5).color(palette.text_muted),
    ]
    .spacing(3)
    .into()
}

pub fn section_heading(title: &str, palette: AppPalette) -> Element<'_, UiMessage> {
    container(
        text(title)
            .size(12)
            .color(palette.text_secondary)
            .font(theme::font_weight(iced::font::Weight::Semibold)),
    )
    .padding(Padding {
        top: 4.0,
        right: 4.0,
        bottom: 0.0,
        left: 4.0,
    })
    .into()
}

pub fn grouped_card(
    rows: Vec<Element<'_, UiMessage>>,
    st: SettingsTheme,
) -> Element<'_, UiMessage> {
    let mut col = column![].width(Length::Fill);
    let last = rows.len().saturating_sub(1);
    for (i, item) in rows.into_iter().enumerate() {
        col = col.push(item);
        if i < last {
            col = col.push(inset_hairline(st.surfaces.hairline));
        }
    }

    container(col)
        .width(Length::Fill)
        .style(move |_| card_container_style(st, st.surfaces.hairline, 6.0))
        .into()
}

pub struct SegmentItem<'a> {
    pub label: &'a str,
    pub active: bool,
    pub msg: UiMessage,
}

pub fn segmented_control<'a>(
    items: impl IntoIterator<Item = SegmentItem<'a>>,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let mut track = row![].spacing(2).align_y(Vertical::Center);

    for item in items {
        let active = item.active;
        let btn = button(
            container(
                text(item.label)
                    .size(12.5)
                    .font(theme::font_weight(if active {
                        iced::font::Weight::Semibold
                    } else {
                        iced::font::Weight::Medium
                    })),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([5, 13])
        .on_press(item.msg)
        .style(pill_button_style(st, active, 0.06));
        track = track.push(btn);
    }

    container(track)
        .padding(3)
        .style(move |_| container::Style {
            background: Some(Background::Color(st.surfaces.well_bg)),
            border: Border {
                color: st.surfaces.hairline,
                width: 1.0,
                radius: Radius::from(9.0),
            },
            ..Default::default()
        })
        .into()
}

pub fn setting_row<'a>(
    title: &'a str,
    subtitle: impl Into<Cow<'a, str>>,
    control: Element<'a, UiMessage>,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    row![
        column![
            text(title)
                .size(13.5)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Medium)),
            text(subtitle.into()).size(11.5).color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        control,
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .padding([8.0, GROUP_ROW_PAD_X])
    .into()
}

pub fn color_dot<'a>(
    size: f32,
    fill: Color,
    border_color: Color,
    border_width: f32,
) -> Element<'a, UiMessage> {
    container(Space::new(Length::Fixed(size), Length::Fixed(size)))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                color: border_color,
                width: border_width,
                radius: Radius::from(size * 0.5),
            },
            ..Default::default()
        })
        .into()
}

pub fn swatch_button<'a>(
    hex: &str,
    size: f32,
    check_size: f32,
    selected: bool,
    message: UiMessage,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let swatch_color = theme::parse_hex_color(hex).unwrap_or(palette.accent_blue);
    let body: Element<'a, UiMessage> = if selected {
        container(icons::check(check_size, Color::WHITE))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into()
    } else {
        Space::new(Length::Fill, Length::Fill).into()
    };

    button(body)
        .padding(0)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .on_press(message)
        .style(move |_theme, status| {
            let show_ring = status == button::Status::Hovered && !selected;
            button::Style {
                background: Some(Background::Color(swatch_color)),
                text_color: Color::WHITE,
                border: Border {
                    color: if show_ring {
                        palette.border_strong
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if show_ring { 1.5 } else { 0.0 },
                    radius: Radius::from(size * 0.5),
                },
                shadow: Shadow::default(),
            }
        })
        .into()
}

pub fn icon_button<'a>(
    icon: iced::widget::svg::Svg<'a>,
    message: UiMessage,
    style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
) -> Element<'a, UiMessage> {
    button(
        container(icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(Length::Fixed(launcher_list::HEADER_HEIGHT))
    .height(Length::Fixed(launcher_list::HEADER_HEIGHT))
    .style(style)
    .on_press(message)
    .into()
}

/// macOS-style pill switch built on iced's native `toggler`, styled with
/// the track/knob colors the custom switch widget used.
pub fn apple_switch<'a>(
    checked: bool,
    palette: AppPalette,
    is_light_surface: bool,
    on_toggle: fn(bool) -> UiMessage,
) -> Element<'a, UiMessage> {
    toggler(checked)
        .size(22.0)
        .on_toggle(on_toggle)
        .style(move |_theme, status| {
            let (is_toggled, hovered) = match status {
                toggler::Status::Active { is_toggled } => (is_toggled, false),
                toggler::Status::Hovered { is_toggled } => (is_toggled, true),
                toggler::Status::Disabled => (checked, false),
            };
            let background = if is_toggled {
                if hovered {
                    palette.accent_hover
                } else {
                    palette.accent_blue
                }
            } else if is_light_surface {
                if hovered {
                    Color::from_rgb8(0xC2, 0xC2, 0xC8)
                } else {
                    Color::from_rgb8(0xD4, 0xD4, 0xDA)
                }
            } else if hovered {
                Color::from_rgb8(0x48, 0x48, 0x52)
            } else {
                Color::from_rgb8(0x3A, 0x3A, 0x42)
            };
            let borderless = is_toggled || is_light_surface;
            toggler::Style {
                background,
                background_border_width: if borderless { 0.0 } else { 1.0 },
                background_border_color: if borderless {
                    Color::TRANSPARENT
                } else {
                    Color::from_rgb8(0x4E, 0x4E, 0x58)
                },
                foreground: Color::WHITE,
                foreground_border_width: 0.5,
                foreground_border_color: theme::with_alpha(Color::BLACK, 0.12),
            }
        })
        .into()
}

pub fn muted_danger_ghost_style(
    palette: AppPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered => theme::with_alpha(palette.accent_danger, 0.14),
            button::Status::Pressed => theme::with_alpha(palette.accent_danger, 0.24),
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: palette.accent_danger,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(8.0),
            },
            shadow: Shadow::default(),
        }
    }
}
