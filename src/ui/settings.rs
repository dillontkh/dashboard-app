use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    Space, button, column, container, pick_list, row, scrollable, text, text_input, toggler,
};
use iced::{Background, Color, Element, Length, Theme};

use crate::config::{AppConfig, ClockFormat, DisplayMode, LauncherItem, LauncherKind, ThemeMode};
use crate::theme::{self, AppPalette};
use crate::ui::{
    ColorField, ColorPickerState, SettingsTab, SettingsViewCtx, UiMessage, color_picker, icons,
    launcher_list, layout_editor, transparency_slider,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KindOption(LauncherKind);

impl fmt::Display for KindOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            LauncherKind::App => f.write_str("App"),
            LauncherKind::Url => f.write_str("URL"),
            LauncherKind::Command => f.write_str("Command"),
        }
    }
}

const KIND_OPTIONS: [KindOption; 3] = [
    KindOption(LauncherKind::App),
    KindOption(LauncherKind::Url),
    KindOption(LauncherKind::Command),
];

/// Vertical gap between launcher cards in the Settings list.
const LAUNCHER_CARD_GAP: f32 = 12.0;

/// Text size shared by the hex box and the action buttons in the picker card.
const PICKER_ROW_TEXT: f32 = 12.0;
/// Vertical padding shared by the hex box and the action buttons, which is
/// what makes those two rows the same height.
const PICKER_ROW_PAD_Y: f32 = 5.0;
/// Padding of the picker card itself.
const PICKER_CARD_PAD: f32 = 10.0;
/// Spacing between the rows inside the picker card.
const PICKER_CARD_SPACING: f32 = 8.0;

fn hairline(palette: AppPalette) -> Element<'static, UiMessage> {
    container(Space::new(Length::Fill, 1.0))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(palette.border_subtle)),
            ..Default::default()
        })
        .into()
}

fn vertical_hairline(palette: AppPalette) -> Element<'static, UiMessage> {
    container(Space::new(1.0, Length::Fill))
        .width(Length::Fixed(1.0))
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(palette.border_subtle)),
            ..Default::default()
        })
        .into()
}

fn nav_item<'a>(
    label: &'a str,
    tab: SettingsTab,
    active: SettingsTab,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let is_active = tab == active;
    let btn = button(
        container(text(label).size(15).font(theme::font_weight(if is_active {
            iced::font::Weight::Bold
        } else {
            iced::font::Weight::Medium
        })))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Left)
        .align_y(Vertical::Center),
    )
    .padding([0, 14])
    .width(Length::Fill)
    .height(Length::Fixed(40.0))
    .on_press(UiMessage::SwitchSettingsTab(tab));

    if is_active {
        btn.style(theme::primary_button_style(palette)).into()
    } else {
        btn.style(theme::icon_ghost_button_style(palette)).into()
    }
}

fn mode_button<'a>(
    label: &'a str,
    mode: DisplayMode,
    current: DisplayMode,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let active = mode == current;
    let btn = button(
        container(text(label).size(13).font(theme::font_weight(if active {
            iced::font::Weight::Bold
        } else {
            iced::font::Weight::Medium
        })))
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .on_press(UiMessage::SetDisplayMode(mode));

    if active {
        btn.style(theme::primary_button_style(palette)).into()
    } else {
        btn.style(theme::ghost_button_style(palette)).into()
    }
}

/// One transparency slider row: label, palette-styled rail, live % readout.
fn transparency_slider<'a>(
    label: &'a str,
    hint: &'a str,
    value: f32,
    on_change: fn(f32) -> UiMessage,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    row![
        column![
            text(label)
                .size(12)
                .color(palette.text_secondary)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            text(hint).size(10).color(palette.text_muted),
        ]
        .spacing(1)
        .width(Length::Fixed(120.0)),
        transparency_slider::TransparencySliderWidget::new(value, palette, on_change),
        text(format!("{}%", (value * 100.0).round() as i32))
            .size(12)
            .color(palette.text_muted)
            .width(Length::Fixed(40.0)),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}

fn segment_button<'a>(
    label: &'a str,
    active: bool,
    msg: UiMessage,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let btn = button(
        container(text(label).size(14).font(theme::font_weight(if active {
            iced::font::Weight::Bold
        } else {
            iced::font::Weight::Medium
        })))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding([0, 14])
    .width(Length::Fixed(110.0))
    .height(Length::Fixed(36.0))
    .on_press(msg);

    if active {
        btn.style(theme::primary_button_style(palette)).into()
    } else {
        btn.style(theme::ghost_button_style(palette)).into()
    }
}

fn setting_row<'a>(
    title: &'a str,
    subtitle: &'a str,
    control: Element<'a, UiMessage>,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    row![
        column![
            text(title)
                .size(15)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            text(subtitle).size(12).color(palette.text_muted),
        ]
        .spacing(3)
        .width(Length::Fill),
        control,
    ]
    .spacing(20)
    .align_y(Vertical::Center)
    .padding([14, 0])
    .into()
}

/// Height of a single-line text cell in a launcher card header.
const HEADER_LINE_HEIGHT: f32 = 20.0;
/// Max characters of the collapsed-card hint / drag ghost before ellipsizing.
const SHORT_TARGET_CHARS: usize = 28;

/// Single-line, clipped text cell.
///
/// iced 0.13's wgpu text pipeline ignores `Wrapping::None` (long strings still word-wrap),
/// so instead the cell is pinned to one line height and clipped: overflow is cut off and
/// the header keeps a predictable height for the drag hit-test.
fn clipped_text<'a>(
    content: String,
    size: f32,
    color: Color,
    weight: iced::font::Weight,
    width: Length,
) -> Element<'a, UiMessage> {
    container(
        text(content)
            .size(size)
            .color(color)
            .font(theme::font_weight(weight)),
    )
    .width(width)
    .height(Length::Fixed(HEADER_LINE_HEIGHT))
    .align_y(Vertical::Top)
    .clip(true)
    .into()
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}

/// Compact description of what a collapsed card launches, e.g. `App · Spotify.exe`
/// or `URL · github.com`.
fn launcher_summary(item: &LauncherItem) -> String {
    let kind = KindOption(item.kind).to_string();
    let raw = item.target.trim();
    if raw.is_empty() {
        return kind;
    }

    let first_token = raw.split_whitespace().next().unwrap_or(raw);
    let short = match item.kind {
        // Keep just the host.
        LauncherKind::Url => first_token
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split(['/', '?', '#'])
            .next()
            .unwrap_or(first_token),
        // Keep just the file name of the executable / first word of the command.
        _ => first_token
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(first_token),
    };
    format!(
        "{kind} \u{2022} {}",
        truncate_chars(short, SHORT_TARGET_CHARS)
    )
}

fn launcher_display_label(item: &LauncherItem) -> &str {
    if item.label.trim().is_empty() {
        "Untitled"
    } else {
        item.label.as_str()
    }
}

fn launcher_accent(item: &LauncherItem, palette: AppPalette) -> Color {
    item.accent
        .as_deref()
        .and_then(theme::parse_hex_color)
        .unwrap_or(palette.accent_blue)
}

fn icon_button<'a>(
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

/// One launcher in the Settings list. The grip at the left is the drag handle; the rest
/// of the card toggles collapse (see [`launcher_list`]). The handle and header geometry
/// must stay in sync with the `CARD_PADDING` / `HEADER_HEIGHT` / `HANDLE_WIDTH` constants
/// declared there.
fn launcher_card<'a>(
    index: usize,
    item: &'a LauncherItem,
    expanded: bool,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let accent = launcher_accent(item, palette);
    let label = launcher_display_label(item);

    let swatch = container(Space::new(14, 14)).style(move |_| container::Style {
        background: Some(iced::Background::Color(accent)),
        border: iced::Border {
            color: palette.border_strong,
            width: 1.0,
            radius: iced::border::Radius::from(4.0),
        },
        ..Default::default()
    });

    let handle = container(icons::grip(16.0, palette.text_secondary))
        .width(Length::Fixed(launcher_list::HANDLE_WIDTH))
        .height(Length::Fixed(launcher_list::HEADER_HEIGHT))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    let mut header = row![
        handle,
        swatch,
        clipped_text(
            label.to_string(),
            15.0,
            palette.text_primary,
            iced::font::Weight::Semibold,
            Length::FillPortion(1),
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if !expanded {
        header = header.push(clipped_text(
            launcher_summary(item),
            13.0,
            palette.text_muted,
            iced::font::Weight::Medium,
            Length::FillPortion(2),
        ));
    }

    let disclosure = if expanded {
        icons::chevron_down(16.0, palette.text_secondary)
    } else {
        icons::chevron_right(16.0, palette.text_secondary)
    };

    let header = header
        .push(icon_button(
            disclosure,
            UiMessage::ToggleLauncherExpanded(index),
            theme::icon_ghost_button_style(palette),
        ))
        .push(icon_button(
            icons::trash(16.0, palette.accent_danger),
            UiMessage::RemoveLauncher(index),
            theme::danger_ghost_button_style(palette),
        ))
        .height(Length::Fixed(launcher_list::HEADER_HEIGHT));

    let body = expanded.then(|| {
        column![
            row![
                column![
                    text("Label").size(12).color(palette.text_muted),
                    text_input("Display label", &item.label)
                        .on_input(move |v| UiMessage::UpdateLauncherLabel(index, v))
                        .padding([8, 10])
                        .size(14)
                        .style(theme::text_input_style(palette)),
                ]
                .spacing(4)
                .width(Length::FillPortion(3)),
                column![
                    text("Kind").size(12).color(palette.text_muted),
                    pick_list(
                        KIND_OPTIONS.as_slice(),
                        Some(KindOption(item.kind)),
                        move |opt| UiMessage::UpdateLauncherKind(index, opt.0),
                    )
                    .text_size(14)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .style(theme::device_pick_list_style(palette))
                    .menu_style(theme::device_menu_style(palette)),
                ]
                .spacing(4)
                .width(Length::FillPortion(2)),
                column![
                    text("Accent").size(12).color(palette.text_muted),
                    text_input("#3B82F6", item.accent.as_deref().unwrap_or(""))
                        .on_input(move |v| UiMessage::UpdateLauncherAccent(index, v))
                        .padding([8, 10])
                        .size(14)
                        .style(theme::text_input_style(palette)),
                ]
                .spacing(4)
                .width(Length::FillPortion(2)),
            ]
            .spacing(10),
            row![
                column![
                    text("Target (Exe, URL, or Command)")
                        .size(12)
                        .color(palette.text_muted),
                    text_input("wt.exe / https://... / command", &item.target)
                        .on_input(move |v| UiMessage::UpdateLauncherTarget(index, v))
                        .padding([8, 10])
                        .size(14)
                        .style(theme::text_input_style(palette)),
                ]
                .spacing(4)
                .width(Length::FillPortion(3)),
                column![
                    text("Arguments").size(12).color(palette.text_muted),
                    text_input("Optional", item.args.as_deref().unwrap_or(""))
                        .on_input(move |v| UiMessage::UpdateLauncherArgs(index, v))
                        .padding([8, 10])
                        .size(14)
                        .style(theme::text_input_style(palette)),
                ]
                .spacing(4)
                .width(Length::FillPortion(2)),
            ]
            .spacing(10),
        ]
        .spacing(10)
    });

    let mut content = column![header].spacing(10);
    if let Some(body) = body {
        content = content.push(body);
    }

    let card: Element<'a, UiMessage> = container(content)
        .padding(launcher_list::CARD_PADDING)
        .width(Length::Fill)
        .style(theme::elevated_card_style(palette))
        .into();

    card
}

/// Whether the hex box's content is acceptable as it stands: a color in any
/// form [`theme::parse_hex_color`] takes, or the start of one that is still
/// being typed. Only text that could never become a color — a character that
/// is not a hex digit, or more digits than `RRGGBBAA` — is flagged.
fn hex_box_is_valid(text: &str) -> bool {
    if theme::parse_hex_color(text).is_some() {
        return true;
    }
    let trimmed = text.trim();
    let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
    raw.len() <= 8 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The picker's hex box: a text input showing either the text being typed or
/// the canonical `#RRGGBB` of the selected color. A complete code applies as
/// soon as it is typed and Enter applies the rest (see `ColorHexTyped`); text
/// that can never be a color turns the field red until it is fixed.
fn hex_box<'a>(text: &str, valid: bool, palette: AppPalette) -> Element<'a, UiMessage> {
    // The input copies `text`; the element only borrows `palette`.
    let normal = theme::text_input_style(palette);
    let invalid = theme::text_input_invalid_style(palette);
    text_input("#RRGGBB", text)
        .on_input(UiMessage::ColorHexTyped)
        .on_submit(UiMessage::ColorHexSubmitted)
        // As tall as the action row below it (same text size and vertical
        // padding), so the card keeps an even rhythm.
        .size(PICKER_ROW_TEXT)
        .padding([PICKER_ROW_PAD_Y, 8.0])
        .width(Length::Fill)
        .style(move |theme, status| {
            if valid {
                normal(theme, status)
            } else {
                invalid(theme, status)
            }
        })
        .into()
}

/// Theme tab: theme mode, transparency mode, and per-mode palette overrides
/// edited with a circular HSV picker. The settings palette itself is resolved
/// from the draft, so every change previews live across the whole settings
/// window.
fn view_theme_tab<'a>(
    draft: &'a AppConfig,
    picker: &ColorPickerState,
    hex_text: Option<&'a str>,
    color_section_bounds: &Arc<Mutex<Option<(f32, f32)>>>,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let header = column![
        text("Theme")
            .size(22)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Bold)),
        text("Mode, transparency, and custom accent colors.")
            .size(13)
            .color(palette.text_muted),
    ]
    .spacing(4);

    let theme_mode_row = setting_row(
        "Theme",
        "Dark mode is default; switch anytime",
        row![
            segment_button(
                "Dark",
                draft.theme_mode == ThemeMode::Dark,
                UiMessage::SetThemeMode(ThemeMode::Dark),
                palette,
            ),
            segment_button(
                "Light",
                draft.theme_mode == ThemeMode::Light,
                UiMessage::SetThemeMode(ThemeMode::Light),
                palette,
            ),
        ]
        .spacing(8)
        .into(),
        palette,
    );

    let transparency_row = setting_row(
        "Transparency Mode",
        "Acrylic backdrop; the tint comes from your Background & Card colors",
        column![
            row![
                segment_button(
                    "On",
                    draft.frosted_glass,
                    UiMessage::SetFrostedGlass(true),
                    palette,
                ),
                segment_button(
                    "Off",
                    !draft.frosted_glass,
                    UiMessage::SetFrostedGlass(false),
                    palette,
                ),
            ]
            .spacing(8),
            transparency_slider(
                "Background",
                "Desktop shows through the canvas",
                draft.background_transparency,
                UiMessage::SetBackgroundTransparency,
                palette,
            ),
            transparency_slider(
                "Cards & Menus",
                "Widget cards, popups, hover wash",
                draft.card_transparency,
                UiMessage::SetCardTransparency,
                palette,
            ),
        ]
        .spacing(10)
        .width(Length::Fixed(360.0))
        .into(),
        palette,
    );

    let mode_overrides = draft.theme.overrides_for(picker.mode);
    let picker_resolved = theme::resolve(picker.mode, &draft.theme);
    let effective_hex = theme::color_to_hex(picker.field.read_effective(&picker_resolved));
    let has_override = mode_overrides
        .and_then(|o| picker.field.get_from(o))
        .is_some();
    let any_override = mode_overrides.is_some();
    let mode_label = match picker.mode {
        ThemeMode::Dark => "Dark",
        ThemeMode::Light => "Light",
    };

    let mode_row = row![
        text("STYLING")
            .size(11)
            .color(palette.text_muted)
            .font(theme::font_weight(iced::font::Weight::Semibold)),
        segment_button(
            "Dark",
            picker.mode == ThemeMode::Dark,
            UiMessage::SelectAppearanceMode(ThemeMode::Dark),
            palette,
        ),
        segment_button(
            "Light",
            picker.mode == ThemeMode::Light,
            UiMessage::SelectAppearanceMode(ThemeMode::Light),
            palette,
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    // Grouped color cards (left column of the sticky-pair row).
    let mut groups_col = column![].spacing(10).width(Length::Fill);
    for group in COLOR_GROUPS {
        groups_col = groups_col.push(
            text(group.title)
                .size(11)
                .color(palette.text_muted)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
        );
        let mut grid = column![].spacing(8);
        for chunk in group.fields.chunks(2) {
            let mut grid_row = row![].spacing(8);
            for field in chunk {
                grid_row = grid_row.push(color_card_button(
                    *field,
                    *field == picker.field,
                    mode_overrides.and_then(|o| field.get_from(o)).is_some(),
                    field.read_effective(&picker_resolved),
                    palette,
                ));
            }
            grid = grid.push(grid_row.width(Length::Fill));
        }
        groups_col = groups_col.push(grid);
    }

    // Sticky picker pane (right column): pinned near the viewport top while the
    // color section scrolls, capped at the section's bottom edge. A spacer
    // above the card does the pinning; its height comes back from the app,
    // which works it out from the probe further down.
    let hex_shown = hex_text.unwrap_or(effective_hex.as_str());
    let hex_valid = hex_text.is_none_or(hex_box_is_valid);
    let picker_pane = column![
        Space::with_height(Length::Fixed(picker.sticky_offset)),
        container(
            column![
                color_picker::ColorPickerWidget::new(
                    (picker.hue, picker.sat, picker.val),
                    palette,
                ),
                hex_box(hex_shown, hex_valid, palette),
                row![
                    button(
                        text("Clear Override")
                            .size(PICKER_ROW_TEXT)
                            .color(palette.accent_danger)
                            .font(theme::font_weight(iced::font::Weight::Medium))
                    )
                    .padding([PICKER_ROW_PAD_Y, 10.0])
                    .style(theme::danger_ghost_button_style(palette))
                    .on_press_maybe(has_override.then_some(UiMessage::ClearAppearanceField)),
                    button(
                        text(format!("Reset {}", mode_label))
                            .size(PICKER_ROW_TEXT)
                            .color(palette.text_secondary)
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
        // The card's height feeds the sticky computation (`PICKER_CARD_HEIGHT`).
        // Its content is top-aligned and comes to roughly 307px, so it fits.
        .height(Length::Fixed(color_picker::PICKER_CARD_HEIGHT))
        .style(move |_| container::Style {
            background: Some(Background::Color(palette.bg_elevated)),
            border: iced::Border {
                color: palette.border_subtle,
                width: 1.0,
                radius: iced::border::Radius::from(12.0),
            },
            ..Default::default()
        }),
    ]
    .width(Length::Fixed(color_picker::SIZE + 20.0));

    // The probe is layered over the color-card column so it reports the
    // section's natural bounds — that column never holds the sticky spacer, so
    // what it measures does not change as the picker is pinned. It must stay
    // the Stack's *second* child; see `color_picker::BoundsProbe` for why.
    let probe: Element<UiMessage> = color_picker::BoundsProbe {
        cell: Arc::clone(color_section_bounds),
    }
    .into();
    let color_cards =
        iced::widget::Stack::with_children(vec![groups_col.into(), probe]).width(Length::Fill);

    scrollable(
        column![
            header,
            Space::with_height(12),
            theme_mode_row,
            hairline(palette),
            transparency_row,
            hairline(palette),
            text("ACCENT & SURFACE OVERRIDES")
                .size(11)
                .color(palette.text_muted)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            mode_row,
            hairline(palette),
            row![color_cards, picker_pane]
                .spacing(16)
                .width(Length::Fill),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .on_scroll(|viewport| UiMessage::ColorAreaScrolled {
        scroll_y: viewport.absolute_offset().y,
        viewport_top: viewport.bounds().y,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Visual grouping of the overridable palette colors in the Appearance tab.
struct ColorGroup {
    title: &'static str,
    fields: &'static [ColorField],
}

const COLOR_GROUPS: &[ColorGroup] = &[
    ColorGroup {
        title: "BRAND & ACCENT",
        fields: &[
            ColorField::Accent,
            ColorField::AccentHover,
            ColorField::AccentPressed,
            ColorField::AccentSecondary,
        ],
    },
    ColorGroup {
        title: "SURFACES",
        fields: &[
            ColorField::Background,
            ColorField::Card,
            ColorField::Elevated,
            ColorField::Hover,
        ],
    },
    ColorGroup {
        title: "BORDERS",
        fields: &[ColorField::BorderSubtle, ColorField::BorderStrong],
    },
    ColorGroup {
        title: "TEXT",
        fields: &[
            ColorField::Text,
            ColorField::TextSecondary,
            ColorField::TextMuted,
        ],
    },
    ColorGroup {
        title: "STATUS",
        fields: &[ColorField::Success, ColorField::Danger],
    },
];

/// One color card in the grouped grid: color dot, name, what it affects, and
/// the currently effective hex. Selected card gets an accent border and wash;
/// overridden cards show their hex in the accent color.
fn color_card_button<'a>(
    field: ColorField,
    selected: bool,
    overridden: bool,
    color: iced::Color,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let dot = container(Space::new(Length::Fixed(14.0), Length::Fixed(14.0))).style(move |_| {
        container::Style {
            background: Some(Background::Color(color)),
            border: iced::Border {
                color: if selected {
                    palette.accent_blue
                } else {
                    palette.border_strong
                },
                width: if selected { 2.0 } else { 1.0 },
                radius: iced::border::Radius::from(7.0),
            },
            ..Default::default()
        }
    });

    let content = column![
        row![
            dot,
            text(field.label())
                .size(13)
                .color(if selected {
                    palette.text_primary
                } else {
                    palette.text_secondary
                })
                .font(theme::font_weight(if selected {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Semibold
                })),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(field.description()).size(10).color(palette.text_muted),
        text(theme::color_to_hex(color))
            .size(11)
            .color(if overridden {
                palette.accent_blue
            } else {
                palette.text_secondary
            }),
    ]
    .spacing(4);

    button(content)
        .padding(10)
        .width(Length::Fill)
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(Background::Color(if selected {
                theme::with_alpha(palette.accent_blue, 0.10)
            } else if status == iced::widget::button::Status::Hovered {
                theme::with_alpha(palette.bg_hover, 0.6)
            } else {
                palette.bg_elevated
            })),
            text_color: palette.text_primary,
            border: iced::Border {
                color: if selected {
                    palette.accent_blue
                } else {
                    palette.border_subtle
                },
                width: if selected { 1.5 } else { 1.0 },
                radius: iced::border::Radius::from(10.0),
            },
            shadow: iced::Shadow::default(),
        })
        .on_press(UiMessage::SelectAppearanceField(field))
        .into()
}

fn view_general_tab<'a>(
    draft: &'a AppConfig,
    interval_input: &'a str,
    config_path_str: &'a str,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let header = column![
        text("General")
            .size(22)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Bold)),
        text("Clock format, polling interval, and startup behavior.")
            .size(13)
            .color(palette.text_muted),
    ]
    .spacing(4);

    let clock_row = setting_row(
        "Clock Format",
        "12-hour or 24-hour display",
        row![
            segment_button(
                "24-Hour",
                draft.clock_format == ClockFormat::H24,
                UiMessage::SetClockFormat(ClockFormat::H24),
                palette,
            ),
            segment_button(
                "12-Hour",
                draft.clock_format == ClockFormat::H12,
                UiMessage::SetClockFormat(ClockFormat::H12),
                palette,
            ),
        ]
        .spacing(8)
        .into(),
        palette,
    );

    let interval_row = setting_row(
        "CPU & GPU Poll Interval",
        "Milliseconds between sensor updates (default 5000)",
        row![
            text_input("5000", interval_input)
                .on_input(UiMessage::SetTelemetryIntervalInput)
                .padding([8, 12])
                .size(14)
                .width(Length::Fixed(110.0))
                .style(theme::text_input_style(palette)),
            text("ms")
                .size(14)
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
        toggler(draft.launch_at_startup)
            .on_toggle(UiMessage::ToggleLaunchAtStartup)
            .size(22)
            .style(theme::toggler_style(palette))
            .into(),
        palette,
    );

    let config_row = setting_row(
        "Configuration File",
        config_path_str,
        button(
            container(
                text("Reload")
                    .size(13)
                    .font(theme::font_weight(iced::font::Weight::Semibold)),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([8, 16])
        .height(Length::Fixed(36.0))
        .style(theme::ghost_button_style(palette))
        .on_press(UiMessage::ReloadConfig)
        .into(),
        palette,
    );

    scrollable(
        column![
            header,
            Space::with_height(12),
            clock_row,
            hairline(palette),
            interval_row,
            hairline(palette),
            startup_row,
            hairline(palette),
            config_row,
        ]
        .spacing(2)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn view_layout_tab<'a>(
    draft: &'a AppConfig,
    edit_mode: bool,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let header = column![
        text("Layout")
            .size(22)
            .color(palette.text_primary)
            .font(theme::font_weight(iced::font::Weight::Bold)),
        text("Drag widgets in the preview to reorder or stack them. Double-click any border on the live dashboard to equalize sizes.")
            .size(13)
            .color(palette.text_muted),
    ]
    .spacing(4);

    let replica = layout_editor::view(&draft.layout, palette);

    let edit_btn = button(
        container(
            text(if edit_mode {
                "Done Editing on Dashboard"
            } else {
                "Show Move Handles on Dashboard"
            })
            .size(14)
            .font(theme::font_weight(iced::font::Weight::Semibold)),
        )
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding([0, 16])
    .height(Length::Fixed(38.0))
    .on_press(UiMessage::ToggleEditMode);

    let edit_btn: Element<'a, UiMessage> = if edit_mode {
        edit_btn.style(theme::primary_button_style(palette)).into()
    } else {
        edit_btn.style(theme::ghost_button_style(palette)).into()
    };

    let actions = row![
        edit_btn,
        Space::with_width(Length::Fill),
        button(
            container(
                text("Reset Layout")
                    .size(14)
                    .font(theme::font_weight(iced::font::Weight::Semibold)),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([0, 16])
        .height(Length::Fixed(38.0))
        .style(theme::ghost_button_style(palette))
        .on_press(UiMessage::ResetLayout),
    ]
    .align_y(Vertical::Center);

    column![header, Space::with_height(8), replica, actions]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn view_launchers_tab<'a>(
    draft: &'a AppConfig,
    expanded_launcher_ids: &HashSet<String>,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let header = row![
        column![
            text("App Launcher")
                .size(22)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Bold)),
            text(format!(
                "{} configured applications. Drag the handle to reorder; click a card to expand or collapse it.",
                draft.launchers.len()
            ))
            .size(13)
            .color(palette.text_muted),
        ]
        .spacing(4)
        // Take the leftover space so the button keeps its natural width.
        .width(Length::Fill),
        Space::with_width(Length::Fixed(16.0)),
        button(
            container(
                text("+ Add Application")
                    .size(14)
                    .font(theme::font_weight(iced::font::Weight::Bold)),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([0, 16])
        .height(Length::Fixed(38.0))
        .style(theme::primary_button_style(palette))
        .on_press(UiMessage::AddLauncher),
    ]
    .align_y(Vertical::Center);

    let list: Element<'a, UiMessage> = if draft.launchers.is_empty() {
        container(
            text("No applications configured. Click \"+ Add Application\" to create one.")
                .size(14)
                .color(palette.text_muted),
        )
        .padding(32)
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .into()
    } else {
        let mut cards = Vec::with_capacity(draft.launchers.len());
        let mut ids = Vec::with_capacity(draft.launchers.len());
        for (idx, item) in draft.launchers.iter().enumerate() {
            let expanded = expanded_launcher_ids.contains(&item.id);
            cards.push(launcher_card(idx, item, expanded, palette));
            ids.push(item.id.clone());
        }
        scrollable(launcher_list::LauncherList::new(
            cards,
            ids,
            LAUNCHER_CARD_GAP,
            palette,
        ))
        .id(launcher_list::scrollable_id())
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };

    column![header, Space::with_height(8), list]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill)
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
        config_path_str,
        status_banner,
    } = ctx;
    let palette = theme::resolve(draft.theme_mode, &draft.theme);

    let monitor_label = if window_status.monitor_name.trim().is_empty() {
        if window_status.is_secondary_monitor {
            "Secondary Display"
        } else {
            "Primary Display"
        }
    } else {
        window_status.monitor_name.as_str()
    };

    let sidebar = container(
        column![
            column![
                text("Settings")
                    .size(20)
                    .color(palette.text_primary)
                    .font(theme::font_weight(iced::font::Weight::Bold)),
                text(format!("Currently on: {monitor_label}"))
                    .size(12)
                    .color(palette.text_muted),
            ]
            .spacing(4),
            Space::with_height(14),
            nav_item("General", SettingsTab::General, active_tab, palette),
            nav_item("Appearance", SettingsTab::Appearance, active_tab, palette),
            nav_item("Layout", SettingsTab::Layout, active_tab, palette),
            nav_item(
                "App Launcher",
                SettingsTab::AppLauncher,
                active_tab,
                palette
            ),
            Space::with_height(Length::Fill),
            hairline(palette),
            Space::with_height(6),
            text("DISPLAY MODE")
                .size(11)
                .color(palette.text_muted)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            mode_button(
                "Windowed",
                DisplayMode::Windowed,
                window_status.display_mode,
                palette,
            ),
            mode_button(
                "Borderless Window",
                DisplayMode::Borderless,
                window_status.display_mode,
                palette,
            ),
            mode_button(
                "Fullscreen",
                DisplayMode::Fullscreen,
                window_status.display_mode,
                palette,
            ),
        ]
        .spacing(6)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding(20)
    .width(Length::Fixed(220.0))
    .height(Length::Fill)
    .style(theme::canvas_style(palette));

    let main_tab_content = match active_tab {
        SettingsTab::General => view_general_tab(draft, interval_input, config_path_str, palette),
        SettingsTab::Appearance => view_theme_tab(
            draft,
            color_picker,
            color_hex_input,
            &color_section_bounds,
            palette,
        ),
        SettingsTab::Layout => view_layout_tab(draft, edit_mode, palette),
        SettingsTab::AppLauncher => view_launchers_tab(draft, expanded_launcher_ids, palette),
    };

    // The interval input is adopted into the draft only while it parses to a
    // valid value, so gate Save on it: otherwise the user could see "120" in
    // the field while Save persists the stale draft value (or an out-of-range
    // one looks silently accepted).
    let interval_valid = interval_input
        .trim()
        .parse::<u64>()
        .is_ok_and(|v| (250..=60_000).contains(&v));

    let status_text = if !interval_valid {
        String::from("Polling interval must be 250–60000 ms")
    } else if let Some(banner) = status_banner {
        banner.to_string()
    } else if has_unsaved {
        String::from("Unsaved changes")
    } else {
        String::new()
    };
    let status_color = if !interval_valid {
        palette.accent_danger
    } else if has_unsaved && status_banner.is_none() {
        palette.accent_blue
    } else {
        palette.accent_emerald
    };

    let mut footer = row![
        container(
            text(status_text)
                .size(13)
                .color(status_color)
                .font(theme::font_weight(iced::font::Weight::Medium)),
        )
        .width(Length::Fill),
    ]
    .spacing(14)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    if has_unsaved {
        let revert_btn = button(
            row![
                icons::rewind(15.0, palette.accent_danger),
                text("Revert Changes")
                    .size(14)
                    .color(palette.accent_danger)
                    .font(theme::font_weight(iced::font::Weight::Semibold)),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .padding([6, 8])
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(Background::Color(match status {
                iced::widget::button::Status::Hovered => {
                    theme::with_alpha(palette.accent_danger, 0.08)
                }
                iced::widget::button::Status::Pressed => {
                    theme::with_alpha(palette.accent_danger, 0.14)
                }
                _ => iced::Color::TRANSPARENT,
            })),
            text_color: palette.accent_danger,
            border: iced::Border {
                color: iced::Color::TRANSPARENT,
                width: 0.0,
                radius: iced::border::Radius::from(8.0),
            },
            shadow: iced::Shadow::default(),
        })
        .on_press(UiMessage::RevertSettings);

        footer = footer.push(revert_btn);
    }

    footer = footer.push(
        button(
            container(
                text("Save Changes")
                    .size(14)
                    .font(theme::font_weight(iced::font::Weight::Bold)),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([0, 20])
        .height(Length::Fixed(38.0))
        .style(theme::primary_button_style(palette))
        .on_press_maybe(interval_valid.then_some(UiMessage::SaveSettings)),
    );

    let content_pane = container(
        column![
            container(main_tab_content)
                .width(Length::Fill)
                .height(Length::Fill),
            hairline(palette),
            footer,
        ]
        .spacing(16)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding([24, 28])
    .width(Length::Fill)
    .height(Length::Fill)
    // The same canvas color as the sidebar: the settings window reads as one
    // surface, and only the cards and controls on top of it provide contrast.
    .style(theme::canvas_style(palette));

    container(
        row![sidebar, vertical_hairline(palette), content_pane]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    // The dashboard window goes transparent with frosted glass; keep the settings
    // window fully painted (opaque canvas background) so it never shows gaps.
    .style(theme::canvas_style(palette))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_groups_cover_every_field_exactly_once() {
        let mut seen = Vec::new();
        for group in COLOR_GROUPS {
            seen.extend_from_slice(group.fields);
        }
        assert_eq!(seen.len(), ColorField::ALL.len());
        for field in ColorField::ALL {
            let count = seen.iter().filter(|f| **f == field).count();
            assert_eq!(count, 1, "{:?} must appear exactly once", field);
        }
    }

    #[test]
    fn hex_box_only_flags_text_that_could_never_be_a_color() {
        // A color in any form `parse_hex_color` takes is fine...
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
        // ...and so is the beginning of one: typing a code character by
        // character must not flash red on the way.
        for partial in ["", "   ", "#", "#3", "3B8", "3B82F", "#3B82F6", "3B82F68"] {
            assert!(hex_box_is_valid(partial), "{partial:?}");
        }
        // What can never become a color is flagged.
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

    /// Height of one row of the picker card (hex box or action row): a single
    /// line of text plus its vertical padding, laid out the way iced sizes a
    /// text input and a button.
    fn picker_row_height() -> f32 {
        let line =
            iced::widget::text::LineHeight::default().to_absolute(iced::Pixels(PICKER_ROW_TEXT));
        line.0 + 2.0 * PICKER_ROW_PAD_Y
    }

    #[test]
    fn picker_card_content_fits_its_fixed_height() {
        // `PICKER_CARD_HEIGHT` is baked into the sticky-pin computation, so the
        // card cannot simply grow when something is added to it: its content
        // — picker, hex box, action row — has to stay inside.
        let content = color_picker::SIZE + 2.0 * PICKER_CARD_SPACING + 2.0 * picker_row_height();
        let total = content + 2.0 * PICKER_CARD_PAD;
        assert!(
            total <= color_picker::PICKER_CARD_HEIGHT,
            "picker card content is {total}px tall"
        );
        // Snug, not accidental: a spare of more than a few pixels means the
        // card height has drifted away from its content.
        assert!(
            color_picker::PICKER_CARD_HEIGHT - total <= 2.0 * PICKER_CARD_SPACING,
            "picker card has {}px of unused height",
            color_picker::PICKER_CARD_HEIGHT - total
        );
    }

    /// Building the widget tree needs no renderer (only laying it out and
    /// drawing it does), so every tab can be constructed in a plain test.
    #[test]
    fn settings_view_builds_for_every_tab_and_hex_box_state() {
        use crate::types::WindowStatus;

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
            // No typed text, a complete code, a half-typed one and junk: the
            // hex box takes a different style path for each.
            for (hex, unsaved) in [
                (None, false),
                (Some("#A855F7"), true),
                (Some("3B8"), true),
                (Some("not a color"), false),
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
                    config_path_str: "config.toml",
                    status_banner: None,
                }));
            }
        }
    }
}
