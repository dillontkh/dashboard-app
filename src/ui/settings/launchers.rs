//! App Launcher tab in Settings: drag-reorderable accordion launcher cards.

use std::collections::HashSet;
use std::fmt;

use iced::alignment::{Horizontal, Vertical};
use iced::border::Radius;
use iced::widget::{
    Space, button, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::config::{AppConfig, LauncherItem, LauncherKind};
use crate::theme::{self, AppPalette};
use crate::ui::settings::theme::{
    SettingsTheme, card_container_style, mix_color, settings_input_style, settings_pick_list_style,
    settings_scrollbar,
};
use crate::ui::settings::widgets::{
    color_dot, grouped_card, hairline, icon_button, muted_danger_ghost_style, swatch_button,
};
use crate::ui::{UiMessage, icons, launcher_list};

const LAUNCHER_CARD_GAP: f32 = 8.0;
const HEADER_LINE_HEIGHT: f32 = 20.0;
const SHORT_TARGET_CHARS: usize = 32;
const LAUNCHER_ACCENT_SWATCHES: [&str; 5] = ["#3B82F6", "#6366F1", "#10B981", "#F59E0B", "#EF4444"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KindOption(LauncherKind);

impl KindOption {
    fn as_str(self) -> &'static str {
        match self.0 {
            LauncherKind::App => "App",
            LauncherKind::Url => "URL",
            LauncherKind::Command => "Command",
        }
    }
}

impl fmt::Display for KindOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const KIND_OPTIONS: [KindOption; 3] = [
    KindOption(LauncherKind::App),
    KindOption(LauncherKind::Url),
    KindOption(LauncherKind::Command),
];

/// Empty/None means "use theme default"; non-empty persisted accents must parse as full hex colors.
pub fn is_valid_persisted_accent(accent: Option<&str>) -> bool {
    let Some(trimmed) = accent.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    theme::parse_hex_color(trimmed).is_some()
}

pub fn has_invalid_launcher_accent(launchers: &[LauncherItem]) -> bool {
    launchers
        .iter()
        .any(|item| !is_valid_persisted_accent(item.accent.as_deref()))
}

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
    .align_y(Vertical::Center)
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

/// Compact description of what a collapsed card launches, e.g. `URL • github.com` or `App • app.exe`.
pub fn launcher_summary(item: &LauncherItem) -> String {
    let kind = KindOption(item.kind).as_str();
    let raw = item.target.trim();
    if raw.is_empty() {
        return kind.to_string();
    }

    let short = match item.kind {
        LauncherKind::Url => {
            let first = raw.split_whitespace().next().unwrap_or(raw);
            first
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .split(['/', '?', '#'])
                .next()
                .unwrap_or(first)
        }
        // `App` keeps optional CLI flags in `item.args`, so unquoted targets with spaces
        // (e.g. `C:\Program Files\My App\app.exe`) should resolve to the executable filename.
        LauncherKind::App => raw
            .trim_matches('"')
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(raw),
        LauncherKind::Command => {
            let first = raw.split_whitespace().next().unwrap_or(raw);
            first.rsplit(['\\', '/']).next().unwrap_or(first)
        }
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

fn launcher_card(
    index: usize,
    item: &LauncherItem,
    expanded: bool,
    st: SettingsTheme,
) -> Element<'_, UiMessage> {
    let palette = st.palette;
    let accent = launcher_accent(item, palette);
    let label = launcher_display_label(item);

    let badge = container(icons::launcher_icon(item.kind, 14.0, accent))
        .width(Length::Fixed(26.0))
        .height(Length::Fixed(26.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(mix_color(palette.bg_card, accent, 0.16))),
            border: Border {
                color: mix_color(palette.bg_card, accent, 0.30),
                width: 1.0,
                radius: Radius::from(7.0),
            },
            ..Default::default()
        });

    let handle = container(icons::grip(15.0, palette.text_muted))
        .width(Length::Fixed(launcher_list::HANDLE_WIDTH))
        .height(Length::Fixed(launcher_list::HEADER_HEIGHT))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    let mut header = row![
        handle,
        badge,
        clipped_text(
            label.to_string(),
            13.5,
            palette.text_primary,
            iced::font::Weight::Semibold,
            Length::Fill,
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if !expanded {
        header = header.push(
            container(
                text(launcher_summary(item))
                    .size(12.0)
                    .color(palette.text_muted)
                    .font(theme::font_weight(iced::font::Weight::Medium)),
            )
            .padding(Padding {
                top: 0.0,
                right: 4.0,
                bottom: 0.0,
                left: 0.0,
            }),
        );
    }

    let disclosure = if expanded {
        icons::chevron_down(14.5, palette.text_secondary)
    } else {
        icons::chevron_right(14.5, palette.text_secondary)
    };

    let header = header
        .push(
            row![
                icon_button(
                    icons::trash(14.5, palette.text_muted),
                    UiMessage::RemoveLauncher(index),
                    muted_danger_ghost_style(palette),
                ),
                icon_button(
                    disclosure,
                    UiMessage::ToggleLauncherExpanded(index),
                    theme::icon_ghost_button_style(palette),
                ),
            ]
            .spacing(2)
            .align_y(Vertical::Center),
        )
        .height(Length::Fixed(launcher_list::HEADER_HEIGHT));

    let body = expanded.then(|| {
        let mut accent_dots = row![].spacing(5).align_y(Vertical::Center);
        for hex in LAUNCHER_ACCENT_SWATCHES {
            let is_selected = item
                .accent
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(hex));
            accent_dots = accent_dots.push(swatch_button(
                hex,
                16.0,
                9.5,
                is_selected,
                UiMessage::UpdateLauncherAccent(index, hex.to_string()),
                palette,
            ));
        }

        let accent_dot = color_dot(14.0, accent, st.surfaces.hairline, 1.0);
        let accent_invalid = !is_valid_persisted_accent(item.accent.as_deref());

        column![
            hairline(st.surfaces.hairline),
            row![
                column![
                    text("Label")
                        .size(11.5)
                        .color(palette.text_secondary)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                    text_input("Display label", &item.label)
                        .on_input(move |v| UiMessage::UpdateLauncherLabel(index, v))
                        .padding([7, 10])
                        .size(13.0)
                        .style(settings_input_style(st, false)),
                ]
                .spacing(5)
                .width(Length::FillPortion(3)),
                column![
                    text("Kind")
                        .size(11.5)
                        .color(palette.text_secondary)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                    pick_list(
                        KIND_OPTIONS.as_slice(),
                        Some(KindOption(item.kind)),
                        move |opt| UiMessage::UpdateLauncherKind(index, opt.0),
                    )
                    .text_size(13.0)
                    .padding([7, 10])
                    .width(Length::Fill)
                    .style(settings_pick_list_style(st))
                    .menu_style(theme::device_menu_style(palette)),
                ]
                .spacing(5)
                .width(Length::FillPortion(2)),
                column![
                    row![
                        text("Accent")
                            .size(11.5)
                            .color(palette.text_secondary)
                            .font(theme::font_weight(iced::font::Weight::Medium)),
                        Space::with_width(Length::Fill),
                        accent_dots,
                    ]
                    .align_y(Vertical::Center),
                    row![
                        accent_dot,
                        text_input("#3B82F6", item.accent.as_deref().unwrap_or(""))
                            .on_input(move |v| UiMessage::UpdateLauncherAccent(index, v))
                            .padding([7, 10])
                            .size(13.0)
                            .style(settings_input_style(st, accent_invalid)),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                ]
                .spacing(5)
                .width(Length::FillPortion(3)),
            ]
            .spacing(12),
            row![
                column![
                    text("Target")
                        .size(11.5)
                        .color(palette.text_secondary)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                    text_input("wt.exe, https://..., or command", &item.target)
                        .on_input(move |v| UiMessage::UpdateLauncherTarget(index, v))
                        .padding([7, 10])
                        .size(13.0)
                        .style(settings_input_style(st, false)),
                ]
                .spacing(5)
                .width(Length::FillPortion(3)),
                column![
                    text("Arguments")
                        .size(11.5)
                        .color(palette.text_secondary)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                    text_input("Optional flags", item.args.as_deref().unwrap_or(""))
                        .on_input(move |v| UiMessage::UpdateLauncherArgs(index, v))
                        .padding([7, 10])
                        .size(13.0)
                        .style(settings_input_style(st, false)),
                ]
                .spacing(5)
                .width(Length::FillPortion(2)),
            ]
            .spacing(12),
        ]
        .spacing(12)
    });

    let mut content = column![header].spacing(10);
    if let Some(body) = body {
        content = content.push(body);
    }

    let border_color = if expanded {
        palette.border_strong
    } else {
        st.surfaces.hairline
    };

    container(content)
        .padding(launcher_list::CARD_PADDING)
        .width(Length::Fill)
        .style(move |_| card_container_style(st, border_color, 6.0))
        .into()
}

pub fn view<'a>(
    draft: &'a AppConfig,
    expanded_launcher_ids: &HashSet<String>,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let palette = st.palette;
    let header = row![
        column![
            text("App Launcher")
                .size(20)
                .color(palette.text_primary)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
            text(format!(
                "{} configured applications. Drag the handle to reorder; click a card to edit.",
                draft.launchers.len()
            ))
            .size(12.5)
            .color(palette.text_muted),
        ]
        .spacing(3)
        .width(Length::Fill),
        Space::with_width(Length::Fixed(16.0)),
        button(
            container(
                text("+ Add Application")
                    .size(12.5)
                    .font(theme::font_weight(iced::font::Weight::Semibold)),
            )
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
        )
        .padding([0, 14])
        .height(Length::Fixed(32.0))
        .style(theme::primary_button_style(palette))
        .on_press(UiMessage::AddLauncher),
    ]
    .align_y(Vertical::Center);

    let list: Element<'a, UiMessage> = if draft.launchers.is_empty() {
        grouped_card(
            vec![
                container(
                    text("No applications configured. Click \"+ Add Application\" to create one.")
                        .size(13)
                        .color(palette.text_muted),
                )
                .padding(28)
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .into(),
            ],
            st,
        )
    } else {
        let mut cards = Vec::with_capacity(draft.launchers.len());
        let mut ids = Vec::with_capacity(draft.launchers.len());
        for (idx, item) in draft.launchers.iter().enumerate() {
            let expanded = expanded_launcher_ids.contains(&item.id);
            cards.push(launcher_card(idx, item, expanded, st));
            ids.push(item.id.clone());
        }
        scrollable(launcher_list::LauncherList::new(
            cards,
            ids,
            LAUNCHER_CARD_GAP,
            palette,
        ))
        .id(launcher_list::scrollable_id())
        .direction(settings_scrollbar())
        .style(theme::scrollable_style(palette))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };

    column![header, Space::with_height(4), list]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: LauncherKind, target: &str, accent: Option<&str>) -> LauncherItem {
        LauncherItem {
            id: "x".into(),
            label: "X".into(),
            kind,
            target: target.into(),
            args: None,
            badge: None,
            accent: accent.map(str::to_string),
        }
    }

    #[test]
    fn launcher_summary_preserves_unquoted_paths_with_spaces() {
        let app = item(LauncherKind::App, r"C:\Program Files\My App\app.exe", None);
        assert_eq!(launcher_summary(&app), "App \u{2022} app.exe");

        let url = item(LauncherKind::Url, "https://github.com/rust-lang/rust", None);
        assert_eq!(launcher_summary(&url), "URL \u{2022} github.com");

        let cmd = item(LauncherKind::Command, "wt.exe -p PowerShell", None);
        assert_eq!(launcher_summary(&cmd), "Command \u{2022} wt.exe");
    }

    #[test]
    fn persisted_launcher_accent_validation_rejects_partial_hex() {
        assert!(is_valid_persisted_accent(None));
        assert!(is_valid_persisted_accent(Some("  ")));
        assert!(is_valid_persisted_accent(Some("#3B82F6")));
        assert!(is_valid_persisted_accent(Some("#F80")));
        assert!(!is_valid_persisted_accent(Some("#")));
        assert!(!is_valid_persisted_accent(Some("#12")));
        assert!(!is_valid_persisted_accent(Some("#12345")));
    }
}
