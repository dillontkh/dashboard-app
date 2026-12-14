//! Calibrated Apple System Settings chrome palette and surface tokens.

use iced::border::Radius;
use iced::widget::{button, container, pick_list, scrollable, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

use crate::config::{AppConfig, ThemeMode};
use crate::theme::{self, AppPalette};

pub const GROUP_CARD_RADIUS: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
pub struct AppleSurfaces {
    pub sidebar_bg: Color,
    pub well_bg: Color,
    pub thumb_bg: Color,
    pub thumb_border: Color,
    pub hairline: Color,
    pub input_bg: Color,
    pub is_light_surface: bool,
}

/// Bundled neutral Settings palette + pre-blended surface tones computed once per frame.
#[derive(Debug, Clone, Copy)]
pub struct SettingsTheme {
    pub palette: AppPalette,
    pub surfaces: AppleSurfaces,
}

impl SettingsTheme {
    pub fn from_config(draft: &AppConfig) -> Self {
        let palette = settings_palette(draft);
        let surfaces = apple_surfaces(palette);
        Self { palette, surfaces }
    }
}

/// Calibrated Apple System Settings palette for the Settings window chrome.
///
/// Settings keeps crisp, legible neutral surfaces regardless of experimental
/// Dashboard `[theme]` background/card overrides, while adopting the user's
/// active Accent and status colors so changes still feel cohesive.
pub fn settings_palette(draft: &AppConfig) -> AppPalette {
    let resolved = theme::resolve(draft.theme_mode, &draft.theme);
    match draft.theme_mode {
        ThemeMode::Dark => AppPalette {
            is_dark: true,
            bg_canvas: Color::from_rgb8(0x1A, 0x1A, 0x1E),
            bg_card: Color::from_rgb8(0x24, 0x24, 0x29),
            bg_elevated: Color::from_rgb8(0x2F, 0x2F, 0x36),
            bg_hover: Color::from_rgb8(0x38, 0x38, 0x40),
            border_subtle: Color::from_rgb8(0x32, 0x32, 0x38),
            border_strong: Color::from_rgb8(0x46, 0x46, 0x4F),
            text_primary: Color::from_rgb8(0xF5, 0xF5, 0xF7),
            text_secondary: Color::from_rgb8(0xA1, 0xA1, 0xA8),
            text_muted: Color::from_rgb8(0x78, 0x78, 0x82),
            accent_blue: resolved.accent_blue,
            accent_hover: resolved.accent_hover,
            accent_pressed: resolved.accent_pressed,
            accent_indigo: resolved.accent_indigo,
            accent_emerald: resolved.accent_emerald,
            accent_danger: resolved.accent_danger,
        },
        ThemeMode::Light => AppPalette {
            is_dark: false,
            bg_canvas: Color::from_rgb8(0xF5, 0xF5, 0xF7),
            bg_card: Color::WHITE,
            bg_elevated: Color::from_rgb8(0xEF, 0xEF, 0xF4),
            bg_hover: Color::from_rgb8(0xE8, 0xE8, 0xEE),
            border_subtle: Color::from_rgb8(0xE2, 0xE2, 0xE8),
            border_strong: Color::from_rgb8(0xC7, 0xC7, 0xCE),
            text_primary: Color::from_rgb8(0x1D, 0x1D, 0x1F),
            text_secondary: Color::from_rgb8(0x6E, 0x6E, 0x73),
            text_muted: Color::from_rgb8(0x8E, 0x8E, 0x93),
            accent_blue: resolved.accent_blue,
            accent_hover: resolved.accent_hover,
            accent_pressed: resolved.accent_pressed,
            accent_indigo: resolved.accent_indigo,
            accent_emerald: resolved.accent_emerald,
            accent_danger: resolved.accent_danger,
        },
    }
}

pub fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn relative_luma(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

pub fn apple_surfaces(palette: AppPalette) -> AppleSurfaces {
    let is_light_surface = relative_luma(palette.bg_canvas) > 0.5;
    // Opaque, pre-blended surface steps avoid sRGB linear-alpha washout in Dark mode.
    let sidebar_bg = if is_light_surface {
        mix_color(palette.bg_canvas, palette.bg_hover, 0.45)
    } else {
        mix_color(palette.bg_canvas, palette.bg_card, 0.55)
    };
    let well_bg = if is_light_surface {
        mix_color(palette.bg_canvas, Color::BLACK, 0.065)
    } else {
        mix_color(palette.bg_canvas, Color::BLACK, 0.28)
    };
    let thumb_bg = if is_light_surface {
        palette.bg_card
    } else {
        mix_color(palette.bg_elevated, Color::WHITE, 0.05)
    };
    let thumb_border = if is_light_surface {
        mix_color(palette.bg_card, Color::BLACK, 0.08)
    } else {
        mix_color(thumb_bg, Color::WHITE, 0.10)
    };
    let hairline = if is_light_surface {
        mix_color(palette.bg_card, Color::BLACK, 0.085)
    } else {
        mix_color(palette.bg_card, Color::WHITE, 0.085)
    };
    let input_bg = if is_light_surface {
        Color::WHITE
    } else {
        mix_color(palette.bg_canvas, Color::BLACK, 0.18)
    };
    AppleSurfaces {
        sidebar_bg,
        well_bg,
        thumb_bg,
        thumb_border,
        hairline,
        input_bg,
        is_light_surface,
    }
}

pub fn settings_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(5)
            .scroller_width(5)
            .margin(2)
            .spacing(10),
    )
}

pub fn settings_input_style(
    theme: SettingsTheme,
    invalid: bool,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    let SettingsTheme { palette, surfaces } = theme;
    move |_theme: &Theme, status: text_input::Status| {
        let (bg, border_color) = match status {
            text_input::Status::Active => (surfaces.input_bg, surfaces.hairline),
            text_input::Status::Hovered => (surfaces.input_bg, palette.border_strong),
            text_input::Status::Focused => (surfaces.input_bg, palette.accent_blue),
            text_input::Status::Disabled => (palette.bg_elevated, surfaces.hairline),
        };
        text_input::Style {
            background: Background::Color(bg),
            border: Border {
                color: if invalid {
                    palette.accent_danger
                } else {
                    border_color
                },
                width: 1.0,
                radius: Radius::from(8.0),
            },
            icon: palette.text_secondary,
            placeholder: palette.text_muted,
            value: if invalid {
                palette.accent_danger
            } else {
                palette.text_primary
            },
            selection: theme::with_alpha(palette.accent_blue, 0.25),
        }
    }
}

pub fn settings_pick_list_style(
    theme: SettingsTheme,
) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    let SettingsTheme { palette, surfaces } = theme;
    move |_theme: &Theme, status: pick_list::Status| {
        let (bg, border_color) = match status {
            pick_list::Status::Active => (surfaces.input_bg, surfaces.hairline),
            pick_list::Status::Hovered => (palette.bg_elevated, palette.border_strong),
            pick_list::Status::Opened => (surfaces.input_bg, palette.accent_blue),
        };
        pick_list::Style {
            text_color: palette.text_primary,
            placeholder_color: palette.text_muted,
            handle_color: palette.text_secondary,
            background: Background::Color(bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(8.0),
            },
        }
    }
}

pub fn card_container_style(
    theme: SettingsTheme,
    border_color: Color,
    blur_radius: f32,
) -> container::Style {
    let SettingsTheme { palette, surfaces } = theme;
    container::Style {
        text_color: Some(palette.text_primary),
        background: Some(Background::Color(palette.bg_card)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::from(GROUP_CARD_RADIUS),
        },
        shadow: if surfaces.is_light_surface {
            Shadow {
                color: theme::with_alpha(Color::BLACK, 0.04),
                offset: Vector::new(0.0, if blur_radius > 6.5 { 2.0 } else { 1.5 }),
                blur_radius,
            }
        } else {
            Shadow::default()
        },
    }
}

pub fn pill_button_style(
    theme: SettingsTheme,
    active: bool,
    hover_tint: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    let SettingsTheme { palette, surfaces } = theme;
    move |_theme, status| {
        let bg = if active {
            surfaces.thumb_bg
        } else if status == button::Status::Hovered {
            mix_color(surfaces.well_bg, palette.text_primary, hover_tint)
        } else {
            Color::TRANSPARENT
        };
        let border = if active {
            Border {
                color: surfaces.thumb_border,
                width: 1.0,
                radius: Radius::from(6.5),
            }
        } else {
            Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(6.5),
            }
        };
        let shadow = if active && surfaces.is_light_surface {
            Shadow {
                color: theme::with_alpha(Color::BLACK, 0.08),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 3.0,
            }
        } else {
            Shadow::default()
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                palette.text_primary
            } else {
                palette.text_secondary
            },
            border,
            shadow,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_input_style_reads_as_an_error_in_every_state() {
        use text_input::Status;
        let p = settings_palette(&AppConfig::default());
        let st = SettingsTheme {
            palette: p,
            surfaces: apple_surfaces(p),
        };
        for status in [
            Status::Active,
            Status::Hovered,
            Status::Focused,
            Status::Disabled,
        ] {
            let normal = settings_input_style(st, false)(&Theme::Dark, status);
            let invalid = settings_input_style(st, true)(&Theme::Dark, status);
            assert_eq!(normal.background, invalid.background);
            assert_eq!(normal.border.width, invalid.border.width);
            assert_eq!(normal.border.radius, invalid.border.radius);
            assert_eq!(invalid.border.color, p.accent_danger);
            assert_eq!(invalid.value, p.accent_danger);
            assert_ne!(normal.border.color, invalid.border.color);
            assert_ne!(normal.value, invalid.value);
        }
    }

    #[test]
    fn apple_surfaces_derive_clean_contrast_and_blend_smoothly() {
        let dark = apple_surfaces(theme::palette(ThemeMode::Dark));
        assert!(!dark.is_light_surface);
        assert!(relative_luma(dark.sidebar_bg) > relative_luma(theme::DARK_PALETTE.bg_canvas));
        assert!(relative_luma(dark.well_bg) < relative_luma(dark.thumb_bg));

        let light = apple_surfaces(theme::palette(ThemeMode::Light));
        assert!(light.is_light_surface);
        assert!(relative_luma(light.sidebar_bg) < relative_luma(theme::LIGHT_PALETTE.bg_canvas));
        assert!(relative_luma(light.well_bg) < relative_luma(light.thumb_bg));

        let mut custom = theme::palette(ThemeMode::Dark);
        custom.accent_blue = Color::from_rgb(0.8, 0.2, 0.9);
        let dark_custom = apple_surfaces(custom);
        assert_eq!(dark_custom.sidebar_bg, dark.sidebar_bg);
        assert_eq!(dark_custom.hairline, dark.hairline);
    }
}
