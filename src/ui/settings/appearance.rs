//! Appearance tab in Settings: Dark/Light selector, transparency sliders, accent presets, and color picker.

use std::sync::{Arc, Mutex};

use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Background, Border, Color, Element, Length, Shadow, Vector};

use crate::config::{AppConfig, ThemeMode};
use crate::theme::{self, AppPalette};
use crate::ui::settings::theme::{
    SettingsTheme, card_container_style, mix_color, settings_input_style, settings_scrollbar,
};
use crate::ui::settings::widgets::{
    GROUP_ROW_PAD_X, SegmentItem, apple_switch, color_dot, grouped_card, page_header,
    section_heading, segmented_control, setting_row, swatch_button,
};
use crate::ui::slider::PillSliderSpec;
use crate::ui::{ColorField, ColorPickerState, UiMessage, color_picker, icons};

/// Text size shared by the hex box and the action buttons in the picker card.
pub const PICKER_ROW_TEXT: f32 = 12.0;
/// Vertical padding shared by the hex box and the action buttons.
pub const PICKER_ROW_PAD_Y: f32 = 5.0;
/// Padding of the picker card itself.
pub const PICKER_CARD_PAD: f32 = 10.0;
/// Spacing between the rows inside the picker card.
pub const PICKER_CARD_SPACING: f32 = 8.0;

/// Curated accent presets shown as quick swatches in Appearance.
const ACCENT_PRESETS: [&str; 7] = [
    "#3B82F6", "#6366F1", "#A855F7", "#EC4899", "#F97316", "#10B981", "#64748B",
];

const PRIMARY_COLOR_FIELDS: [ColorField; 4] = [
    ColorField::Accent,
    ColorField::Background,
    ColorField::Card,
    ColorField::Text,
];

/// Whether the interactive color-picker hex box's content is acceptable while typing.
pub fn hex_box_is_valid(text: &str) -> bool {
    if theme::parse_hex_color(text).is_some() {
        return true;
    }
    let trimmed = text.trim();
    let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
    raw.len() <= 8 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn transparency_slider_row<'a>(
    label: &'a str,
    hint: &'a str,
    value: f32,
    enabled: bool,
    on_change: fn(f32) -> UiMessage,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let label_color = if enabled {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let readout_color = if enabled {
        palette.text_secondary
    } else {
        palette.text_muted
    };
    let pct = if value.is_finite() {
        (value.clamp(0.0, 1.0) * 100.0).round() as i32
    } else {
        0
    };
    let slider: Element<'_, UiMessage> = PillSliderSpec {
        value,
        enabled,
        height: Length::Fixed(24.0),
        thumb_radius: 8.0,
        track_height: 4.0,
        track_color: if enabled {
            palette.border_strong
        } else {
            palette.border_subtle
        },
        active_color: if enabled {
            palette.accent_blue
        } else {
            palette.text_muted
        },
        thumb_color: if enabled {
            Color::WHITE
        } else {
            palette.bg_elevated
        },
        thumb_border: Border {
            color: if enabled {
                theme::with_alpha(Color::BLACK, 0.22)
            } else {
                palette.border_subtle
            },
            width: 1.0,
            radius: Radius::from(8.0),
        },
        thumb_shadow: if enabled {
            Shadow {
                color: theme::with_alpha(Color::BLACK, 0.24),
                offset: Vector::new(0.0, 1.5),
                blur_radius: 4.0,
            }
        } else {
            Shadow::default()
        },
        emit_step: 0.005,
        quantize: Some(100.0),
        on_change,
        on_release: None,
    }
    .into();

    row![
        column![
            text(label)
                .size(13.5)
                .color(label_color)
                .font(theme::font_weight(iced::font::Weight::Medium)),
            text(hint).size(11.5).color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::FillPortion(2)),
        row![
            slider,
            container(
                text(format!("{pct}%"))
                    .size(12.5)
                    .color(readout_color)
                    .font(theme::font_weight(iced::font::Weight::Medium)),
            )
            .width(Length::Fixed(40.0))
            .align_x(Horizontal::Right),
        ]
        .spacing(10)
        .align_y(Vertical::Center)
        .width(Length::FillPortion(3)),
    ]
    .spacing(16)
    .align_y(Vertical::Center)
    .padding([7.0, GROUP_ROW_PAD_X])
    .into()
}

fn theme_preview_card(
    label: &str,
    mode: ThemeMode,
    active: bool,
    st: SettingsTheme,
) -> Element<'_, UiMessage> {
    let palette = st.palette;
    let thumb_border = if st.surfaces.is_light_surface {
        Color::from_rgb8(0xD4, 0xD4, 0xDC)
    } else {
        Color::from_rgb8(0x36, 0x36, 0x3E)
    };

    let mini_window = container(icons::theme_thumbnail(mode, 72.0, 42.0))
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(42.0))
        .clip(true)
        .style(move |_| container::Style {
            border: Border {
                color: thumb_border,
                width: 1.0,
                radius: Radius::from(6.0),
            },
            ..Default::default()
        });

    let thumb_btn = button(mini_window)
        .padding(2)
        .on_press(UiMessage::SetThemeMode(mode))
        .style(move |_theme, status| {
            let border_color = if active {
                palette.accent_blue
            } else if status == button::Status::Hovered {
                palette.border_strong
            } else {
                Color::TRANSPARENT
            };
            button::Style {
                background: Some(Background::Color(Color::TRANSPARENT)),
                text_color: palette.text_primary,
                border: Border {
                    color: border_color,
                    width: if active { 2.0 } else { 1.0 },
                    radius: Radius::from(8.0),
                },
                shadow: Shadow::default(),
            }
        });

    column![
        thumb_btn,
        text(label)
            .size(11.5)
            .color(if active {
                palette.text_primary
            } else {
                palette.text_muted
            })
            .font(theme::font_weight(if active {
                iced::font::Weight::Semibold
            } else {
                iced::font::Weight::Medium
            })),
    ]
    .spacing(4)
    .align_x(Horizontal::Center)
    .into()
}

fn color_token_row<'a>(
    field: ColorField,
    selected: bool,
    overridden: bool,
    color: Color,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let palette = st.palette;
    let swatch_border = if st.surfaces.is_light_surface {
        mix_color(palette.bg_card, Color::BLACK, 0.16)
    } else {
        mix_color(palette.bg_card, Color::WHITE, 0.16)
    };
    let swatch = color_dot(16.0, color, swatch_border, 1.0);

    let mut left = row![
        swatch,
        text(field.label())
            .size(13.0)
            .color(if selected {
                palette.text_primary
            } else {
                palette.text_secondary
            })
            .font(theme::font_weight(if selected {
                iced::font::Weight::Semibold
            } else {
                iced::font::Weight::Medium
            })),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if overridden {
        left = left.push(color_dot(5.0, palette.accent_blue, Color::TRANSPARENT, 0.0));
    }

    let content = row![
        left,
        Space::with_width(Length::Fill),
        text(theme::color_to_hex(color))
            .size(12.0)
            .color(if overridden {
                palette.accent_blue
            } else {
                palette.text_muted
            })
            .font(theme::font_weight(iced::font::Weight::Medium)),
        icons::chevron_right(13.0, palette.text_muted),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    button(content)
        .padding([9, 14])
        .width(Length::Fill)
        .style(move |_theme, status| {
            let bg = if selected {
                mix_color(palette.bg_card, palette.accent_blue, 0.14)
            } else if status == button::Status::Hovered {
                mix_color(palette.bg_card, palette.text_primary, 0.05)
            } else {
                Color::TRANSPARENT
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: palette.text_primary,
                border: Border::default(),
                shadow: Shadow::default(),
            }
        })
        .on_press(UiMessage::SelectAppearanceField(field))
        .into()
}

fn hex_box<'a>(text: &str, valid: bool, st: SettingsTheme) -> Element<'a, UiMessage> {
    text_input("#RRGGBB", text)
        .on_input(UiMessage::ColorHexTyped)
        .on_submit(UiMessage::ColorHexSubmitted)
        .size(PICKER_ROW_TEXT)
        .padding([PICKER_ROW_PAD_Y, 8.0])
        .width(Length::Fill)
        .style(settings_input_style(st, !valid))
        .into()
}

pub fn view<'a>(
    draft: &'a AppConfig,
    picker: &ColorPickerState,
    hex_text: Option<&'a str>,
    color_section_bounds: &Arc<Mutex<Option<(f32, f32)>>>,
    advanced_colors_open: bool,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let palette = st.palette;
    let header = page_header(
        "Appearance",
        "Theme mode, acrylic transparency, and custom dashboard colors.",
        palette,
    );

    let theme_card = grouped_card(
        vec![setting_row(
            "Theme",
            "Choose Dark or Light window styling",
            row![
                theme_preview_card(
                    "Dark",
                    ThemeMode::Dark,
                    draft.theme_mode == ThemeMode::Dark,
                    st,
                ),
                theme_preview_card(
                    "Light",
                    ThemeMode::Light,
                    draft.theme_mode == ThemeMode::Light,
                    st,
                ),
            ]
            .spacing(12)
            .align_y(Vertical::Center)
            .into(),
            palette,
        )],
        st,
    );

    let transparency_card = grouped_card(
        vec![
            setting_row(
                "Transparency Mode",
                "Acrylic backdrop tinted by your Background & Card colors",
                apple_switch(
                    draft.frosted_glass,
                    palette,
                    st.surfaces.is_light_surface,
                    UiMessage::SetFrostedGlass,
                ),
                palette,
            ),
            transparency_slider_row(
                "Background",
                "Desktop shows through the canvas",
                draft.background_transparency,
                draft.frosted_glass,
                UiMessage::SetBackgroundTransparency,
                palette,
            ),
            transparency_slider_row(
                "Cards & Menus",
                "Widget cards, popups, hover wash",
                draft.card_transparency,
                draft.frosted_glass,
                UiMessage::SetCardTransparency,
                palette,
            ),
        ],
        st,
    );

    let mode_overrides = draft.theme.overrides_for(picker.mode);
    let picker_resolved = theme::resolve(picker.mode, &draft.theme);
    let effective_hex = theme::color_to_hex(picker.field.read_effective(&picker_resolved));
    let has_override = mode_overrides
        .and_then(|o| picker.field.override_in(o))
        .is_some();
    let any_override =
        mode_overrides.is_some_and(|o| ColorField::ALL.iter().any(|f| f.override_in(o).is_some()));
    let mode_label = match picker.mode {
        ThemeMode::Dark => "Dark",
        ThemeMode::Light => "Light",
    };

    let overrides_header = row![
        column![
            text("Dashboard Colors")
                .size(14)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            text(format!(
                "{}: {}",
                picker.field.label(),
                picker.field.description()
            ))
            .size(12)
            .color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        segmented_control(
            [
                SegmentItem {
                    label: "Dark",
                    active: picker.mode == ThemeMode::Dark,
                    msg: UiMessage::SelectAppearanceMode(ThemeMode::Dark),
                },
                SegmentItem {
                    label: "Light",
                    active: picker.mode == ThemeMode::Light,
                    msg: UiMessage::SelectAppearanceMode(ThemeMode::Light),
                },
            ],
            st,
        ),
    ]
    .spacing(16)
    .align_y(Vertical::Center);

    let current_accent_hex = theme::color_to_hex(picker_resolved.accent_blue);
    let mut swatches = row![].spacing(8).align_y(Vertical::Center);
    for hex in ACCENT_PRESETS {
        swatches = swatches.push(swatch_button(
            hex,
            22.0,
            12.0,
            current_accent_hex.eq_ignore_ascii_case(hex),
            UiMessage::SelectAccentPreset(hex),
            palette,
        ));
    }

    let accent_presets_row = row![
        text("Accent Color")
            .size(13.0)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Medium)),
        Space::with_width(Length::Fill),
        swatches,
    ]
    .padding([10.0, 14.0])
    .align_y(Vertical::Center);

    let primary_rows: Vec<Element<'a, UiMessage>> = PRIMARY_COLOR_FIELDS
        .iter()
        .map(|field| {
            color_token_row(
                *field,
                *field == picker.field,
                mode_overrides.and_then(|o| field.override_in(o)).is_some(),
                field.read_effective(&picker_resolved),
                st,
            )
        })
        .collect();

    let mut left_rows: Vec<Element<'a, UiMessage>> = Vec::new();
    left_rows.push(accent_presets_row.into());
    left_rows.extend(primary_rows);

    let disclosure_icon = if advanced_colors_open {
        icons::chevron_down(13.5, palette.text_secondary)
    } else {
        icons::chevron_right(13.5, palette.text_secondary)
    };
    let advanced_count = ColorField::ALL
        .iter()
        .filter(|f| !PRIMARY_COLOR_FIELDS.contains(f))
        .count();
    let disclosure_row = button(
        row![
            text(format!("Advanced Tokens ({advanced_count})"))
                .size(12.5)
                .color(palette.text_secondary)
                .font(theme::font_weight(iced::font::Weight::Medium)),
            Space::with_width(Length::Fill),
            disclosure_icon,
        ]
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .on_press(UiMessage::ToggleAdvancedColors)
    .style(move |_theme, status| button::Style {
        background: Some(Background::Color(if status == button::Status::Hovered {
            mix_color(palette.bg_card, palette.text_primary, 0.05)
        } else {
            Color::TRANSPARENT
        })),
        text_color: palette.text_secondary,
        border: Border::default(),
        shadow: Shadow::default(),
    });

    left_rows.push(disclosure_row.into());

    if advanced_colors_open {
        for field in ColorField::ALL {
            if PRIMARY_COLOR_FIELDS.contains(&field) {
                continue;
            }
            left_rows.push(color_token_row(
                field,
                field == picker.field,
                mode_overrides.and_then(|o| field.override_in(o)).is_some(),
                field.read_effective(&picker_resolved),
                st,
            ));
        }
    }

    let groups_col = column![grouped_card(left_rows, st)].width(Length::Fill);

    let hex_shown = hex_text.unwrap_or(effective_hex.as_str());
    let hex_valid = hex_text.is_none_or(hex_box_is_valid);
    let picker_pane = column![
        Space::with_height(Length::Fixed(picker.sticky_offset)),
        container(
            column![
                color_picker::ColorPickerWidget::new((picker.hue, picker.sat, picker.val)),
                hex_box(hex_shown, hex_valid, st),
                row![
                    button(
                        text("Clear")
                            .size(PICKER_ROW_TEXT)
                            .color(if has_override {
                                palette.accent_danger
                            } else {
                                palette.text_muted
                            })
                            .font(theme::font_weight(iced::font::Weight::Medium))
                    )
                    .padding([PICKER_ROW_PAD_Y, 10.0])
                    .style(theme::danger_ghost_button_style(palette))
                    .on_press_maybe(has_override.then_some(UiMessage::ClearAppearanceField)),
                    button(
                        text(format!("Reset {mode_label}"))
                            .size(PICKER_ROW_TEXT)
                            .color(if any_override {
                                palette.text_secondary
                            } else {
                                palette.text_muted
                            })
                            .font(theme::font_weight(iced::font::Weight::Medium))
                    )
                    .padding([PICKER_ROW_PAD_Y, 10.0])
                    .style(theme::ghost_button_style(palette))
                    .on_press_maybe(any_override.then_some(UiMessage::ResetAppearanceMode)),
                ]
                .spacing(6),
            ]
            .spacing(PICKER_CARD_SPACING)
            .align_x(Horizontal::Center)
        )
        .padding(PICKER_CARD_PAD)
        .width(Length::Fill)
        .height(Length::Fixed(color_picker::PICKER_CARD_HEIGHT))
        .style(move |_| card_container_style(st, st.surfaces.hairline, 8.0)),
    ]
    .width(Length::Fixed(color_picker::SIZE + 2.0 * PICKER_CARD_PAD));

    let probe: Element<UiMessage> = color_picker::BoundsProbe {
        cell: Arc::clone(color_section_bounds),
    }
    .into();
    let color_cards =
        iced::widget::Stack::with_children(vec![groups_col.into(), probe]).width(Length::Fill);

    scrollable(
        column![
            header,
            theme_card,
            section_heading("Transparency", palette),
            transparency_card,
            Space::with_height(2),
            overrides_header,
            row![color_cards, picker_pane]
                .spacing(16)
                .width(Length::Fill),
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .direction(settings_scrollbar())
    .style(theme::scrollable_style(palette))
    .on_scroll(|viewport| UiMessage::ColorAreaScrolled {
        scroll_y: viewport.absolute_offset().y,
        viewport_top: viewport.bounds().y,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_color_fields_are_valid_and_unique() {
        let mut seen = Vec::new();
        for field in PRIMARY_COLOR_FIELDS {
            assert!(ColorField::ALL.contains(&field));
            assert!(!seen.contains(&field), "{field:?} duplicated");
            seen.push(field);
        }
    }

    #[test]
    fn hex_box_only_flags_text_that_could_never_be_a_color() {
        for valid in [
            "#3B82F6",
            "3b82f6",
            "  #3B82F6  ",
            "#3B82F680",
            "#F80",
            "F80",
        ] {
            assert!(hex_box_is_valid(valid), "{valid:?}");
        }
        for partial in ["", "   ", "#", "#3", "3B8", "3B82F", "#3B82F6", "3B82F68"] {
            assert!(hex_box_is_valid(partial), "{partial:?}");
        }
        for invalid in [
            "#-12345",
            "+B82F6",
            "#3B82F6;",
            "#FF 000",
            "rgb(59, 130, 246)",
            "123456789",
            "#123456789",
        ] {
            assert!(!hex_box_is_valid(invalid), "{invalid:?}");
        }
    }

    fn picker_row_height() -> f32 {
        let line =
            iced::widget::text::LineHeight::default().to_absolute(iced::Pixels(PICKER_ROW_TEXT));
        line.0 + 2.0 * PICKER_ROW_PAD_Y
    }

    #[test]
    fn picker_card_content_fits_its_fixed_height() {
        let content = color_picker::SIZE + 2.0 * PICKER_CARD_SPACING + 2.0 * picker_row_height();
        let total = content + 2.0 * PICKER_CARD_PAD;
        assert!(
            total <= color_picker::PICKER_CARD_HEIGHT,
            "picker card content is {total}px tall"
        );
        assert!(
            color_picker::PICKER_CARD_HEIGHT - total <= 2.0 * PICKER_CARD_SPACING,
            "picker card has {}px of unused height",
            color_picker::PICKER_CARD_HEIGHT - total
        );
    }
}
