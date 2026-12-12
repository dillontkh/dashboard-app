use iced::border::Radius;
use iced::theme::Palette;
use iced::widget::{button, container, overlay, pick_list, text_input, toggler};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

use crate::config::ThemeMode;

pub const APP_FONT: Font = Font::with_name("Montserrat");

pub fn font_weight(weight: iced::font::Weight) -> Font {
    Font { weight, ..APP_FONT }
}

#[derive(Debug, Clone, Copy)]
pub struct AppPalette {
    pub is_dark: bool,
    pub bg_canvas: Color,
    pub bg_card: Color,
    pub bg_elevated: Color,
    pub bg_hover: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent_blue: Color,
    /// Darker accent for hover states on primary controls.
    pub accent_hover: Color,
    /// Darkest accent for pressed states on primary controls.
    pub accent_pressed: Color,
    pub accent_indigo: Color,
    pub accent_emerald: Color,
    pub accent_danger: Color,
}

pub const DARK_PALETTE: AppPalette = AppPalette {
    is_dark: true,
    bg_canvas: Color::from_rgb(0.043, 0.055, 0.078), // #0B0E14
    bg_card: Color::from_rgb(0.078, 0.098, 0.137),   // #141923
    bg_elevated: Color::from_rgb(0.110, 0.137, 0.192), // #1C2331
    bg_hover: Color::from_rgb(0.145, 0.180, 0.251),  // #252E40
    border_subtle: Color::from_rgb(0.137, 0.169, 0.231), // #232B3B
    border_strong: Color::from_rgb(0.200, 0.243, 0.329), // #333E54
    text_primary: Color::from_rgb(0.953, 0.957, 0.965), // #F3F4F6
    text_secondary: Color::from_rgb(0.612, 0.639, 0.686), // #9CA3AF
    text_muted: Color::from_rgb(0.420, 0.447, 0.502), // #6B7280
    accent_blue: Color::from_rgb(0.231, 0.510, 0.965), // #3B82F6
    accent_hover: Color::from_rgb(0.145, 0.388, 0.922), // #2563EB
    accent_pressed: Color::from_rgb(0.114, 0.306, 0.847), // #1D4ED8
    accent_indigo: Color::from_rgb(0.388, 0.400, 0.945), // #6366F1
    accent_emerald: Color::from_rgb(0.063, 0.725, 0.506), // #10B981
    accent_danger: Color::from_rgb(0.937, 0.267, 0.267), // #EF4444
};

pub const LIGHT_PALETTE: AppPalette = AppPalette {
    is_dark: false,
    bg_canvas: Color::from_rgb(0.953, 0.961, 0.973), // #F3F5F8
    bg_card: Color::WHITE,                           // #FFFFFF
    bg_elevated: Color::from_rgb(0.949, 0.953, 0.965), // #F2F3F6
    bg_hover: Color::from_rgb(0.914, 0.922, 0.941),  // #E9EBF0
    border_subtle: Color::from_rgb(0.902, 0.910, 0.929), // #E6E8ED
    border_strong: Color::from_rgb(0.820, 0.835, 0.867), // #D1D5DD
    text_primary: Color::from_rgb(0.067, 0.094, 0.153), // #111827
    text_secondary: Color::from_rgb(0.294, 0.333, 0.388), // #4B5563
    text_muted: Color::from_rgb(0.420, 0.447, 0.502), // #6B7280
    accent_blue: Color::from_rgb(0.145, 0.388, 0.922), // #2563EB
    accent_hover: Color::from_rgb(0.114, 0.306, 0.847), // #1D4ED8
    accent_pressed: Color::from_rgb(0.118, 0.251, 0.686), // #1E40AF
    accent_indigo: Color::from_rgb(0.310, 0.275, 0.898), // #4F46E5
    accent_emerald: Color::from_rgb(0.063, 0.725, 0.506), // #10B981
    accent_danger: Color::from_rgb(0.937, 0.267, 0.267), // #EF4444
};

pub fn palette(mode: ThemeMode) -> AppPalette {
    match mode {
        ThemeMode::Dark => DARK_PALETTE,
        ThemeMode::Light => LIGHT_PALETTE,
    }
}

/// Palette variant used when frosted glass is enabled: the window is fully
/// transparent (no blur) so the desktop wallpaper shows through sharply — gaps
/// paint nothing at all, and widget cards are translucent (bg_card at 0.8,
/// bg_hover at 0.62 alpha) so the wallpaper reads through them.
/// Text/accent colors stay fully opaque for readability.
pub fn palette_translucent(mode: ThemeMode) -> AppPalette {
    let p = palette(mode);
    AppPalette {
        bg_canvas: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
        bg_card: Color::from_rgba(0.0, 0.0, 0.0, 0.8),
        bg_elevated: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
        bg_hover: Color::from_rgba(0.0, 0.0, 0.0, 0.62),
        border_subtle: with_alpha(p.border_subtle, 0.8),
        border_strong: with_alpha(p.border_strong, 0.8),
        ..p
    }
}

pub fn app_theme(mode: ThemeMode) -> Theme {
    let p = palette(mode);
    Theme::custom(
        match mode {
            ThemeMode::Dark => "XeneonDark".to_string(),
            ThemeMode::Light => "XeneonLight".to_string(),
        },
        Palette {
            background: p.bg_canvas,
            text: p.text_primary,
            primary: p.accent_blue,
            success: p.accent_emerald,
            danger: p.accent_danger,
        },
    )
}

/// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, `RGB`, `#RRGGBBAA`, or `RRGGBBAA` into an `iced::Color`.
pub fn parse_hex_color(hex: &str) -> Option<Color> {
    let trimmed = hex.trim();
    let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !raw.is_ascii() {
        return None;
    }

    match raw.len() {
        3 => {
            let mut bytes = raw.bytes();
            let r = hex_nibble(bytes.next()?)?;
            let g = hex_nibble(bytes.next()?)?;
            let b = hex_nibble(bytes.next()?)?;
            Some(Color::from_rgb8(r * 17, g * 17, b * 17))
        }
        6 => {
            let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
            let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
            let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
            Some(Color::from_rgb8(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
            let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
            let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
            let a = u8::from_str_radix(&raw[6..8], 16).ok()?;
            Some(Color::from_rgba8(r, g, b, f32::from(a) / 255.0))
        }
        _ => None,
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn with_alpha(color: Color, alpha: f32) -> Color {
    Color {
        a: alpha.clamp(0.0, 1.0),
        ..color
    }
}

pub fn canvas_style(p: AppPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.bg_canvas)),
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

pub fn card_style(p: AppPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.bg_card)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(22.0),
        },
        shadow: if p.is_dark {
            Shadow::default()
        } else {
            Shadow {
                color: with_alpha(Color::BLACK, 0.06),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            }
        },
    }
}

pub fn elevated_card_style(p: AppPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.bg_elevated)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(16.0),
        },
        shadow: Shadow::default(),
    }
}

pub fn pill_container_style(p: AppPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.bg_elevated)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::from(18.0),
        },
        shadow: Shadow::default(),
    }
}

pub fn edit_overlay_bar_style(p: AppPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(with_alpha(p.bg_elevated, 0.94))),
        border: Border {
            color: with_alpha(p.accent_blue, 0.5),
            width: 1.0,
            radius: Radius::from(12.0),
        },
        shadow: Shadow::default(),
    }
}

pub fn icon_ghost_button_style(p: AppPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = match status {
            button::Status::Active => Color::TRANSPARENT,
            button::Status::Hovered => p.bg_hover,
            button::Status::Pressed => p.border_strong,
            button::Status::Disabled => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                p.text_muted
            } else {
                p.text_primary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(12.0),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn list_row_button_style(
    p: AppPalette,
    accent_hex: Option<&str>,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    let accent = accent_hex
        .and_then(parse_hex_color)
        .unwrap_or(p.accent_blue);

    move |_theme: &Theme, status: button::Status| {
        let (bg, border_color) = match status {
            button::Status::Active => (p.bg_elevated, Color::TRANSPARENT),
            button::Status::Hovered => (p.bg_hover, with_alpha(accent, 0.40)),
            button::Status::Pressed => (with_alpha(accent, 0.16), accent),
            button::Status::Disabled => (with_alpha(p.bg_elevated, 0.5), p.border_subtle),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                p.text_muted
            } else {
                p.text_primary
            },
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(16.0),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn danger_ghost_button_style(
    p: AppPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = match status {
            button::Status::Hovered => with_alpha(p.accent_danger, 0.10),
            button::Status::Pressed => with_alpha(p.accent_danger, 0.18),
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.accent_danger,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(12.0),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn primary_button_style(p: AppPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, border_color) = match status {
            button::Status::Active => (p.accent_blue, p.accent_blue),
            button::Status::Hovered => (p.accent_hover, p.accent_blue),
            button::Status::Pressed => (p.accent_pressed, p.accent_blue),
            button::Status::Disabled => (p.bg_elevated, p.border_subtle),
        };
        let text_color = if matches!(status, button::Status::Disabled) {
            p.text_muted
        } else {
            Color::WHITE
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(12.0),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn ghost_button_style(p: AppPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, border_color, text_color) = match status {
            button::Status::Active => (p.bg_elevated, p.border_subtle, p.text_primary),
            button::Status::Hovered => (p.bg_hover, p.border_strong, p.text_primary),
            button::Status::Pressed => (
                with_alpha(p.accent_blue, 0.14),
                p.accent_blue,
                p.text_primary,
            ),
            button::Status::Disabled => (
                with_alpha(p.bg_elevated, 0.5),
                p.border_subtle,
                p.text_muted,
            ),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(12.0),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn device_pick_list_style(
    p: AppPalette,
) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_theme: &Theme, status: pick_list::Status| {
        let (bg, border_color) = match status {
            pick_list::Status::Active => (p.bg_card, p.border_subtle),
            pick_list::Status::Hovered => (p.bg_hover, p.border_strong),
            pick_list::Status::Opened => (p.bg_card, p.accent_blue),
        };

        pick_list::Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: p.text_secondary,
            background: Background::Color(bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(10.0),
            },
        }
    }
}

pub fn device_menu_style(p: AppPalette) -> impl Fn(&Theme) -> overlay::menu::Style {
    move |_theme: &Theme| overlay::menu::Style {
        background: Background::Color(p.bg_card),
        border: Border {
            color: p.border_strong,
            width: 1.0,
            radius: Radius::from(10.0),
        },
        text_color: p.text_primary,
        selected_text_color: Color::WHITE,
        selected_background: Background::Color(p.accent_blue),
    }
}

pub fn text_input_style(p: AppPalette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme: &Theme, status: text_input::Status| {
        let (bg, border_color) = match status {
            text_input::Status::Active => (p.bg_card, p.border_subtle),
            text_input::Status::Hovered => (p.bg_card, p.border_strong),
            text_input::Status::Focused => (p.bg_card, p.accent_blue),
            text_input::Status::Disabled => (p.bg_elevated, p.border_subtle),
        };

        text_input::Style {
            background: Background::Color(bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(10.0),
            },
            icon: p.text_secondary,
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: with_alpha(p.accent_blue, 0.25),
        }
    }
}

pub fn toggler_style(p: AppPalette) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_theme: &Theme, status: toggler::Status| {
        let bg = match status {
            toggler::Status::Active { is_toggled: true } => p.accent_blue,
            toggler::Status::Hovered { is_toggled: true } => p.accent_hover,
            toggler::Status::Active { is_toggled: false } => p.border_strong,
            toggler::Status::Hovered { is_toggled: false } => p.text_muted,
            toggler::Status::Disabled => p.bg_elevated,
        };

        toggler::Style {
            background: bg,
            background_border_width: 0.0,
            background_border_color: Color::TRANSPARENT,
            foreground: Color::WHITE,
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_color_valid_formats() {
        let c6 = parse_hex_color("#38BDF8").expect("should parse #RRGGBB");
        assert!((c6.r - (0x38 as f32 / 255.0)).abs() < 1e-4);
        assert!((c6.g - (0xBD as f32 / 255.0)).abs() < 1e-4);
        assert!((c6.b - (0xF8 as f32 / 255.0)).abs() < 1e-4);
        assert!((c6.a - 1.0).abs() < 1e-4);

        let no_hash = parse_hex_color("34d399").expect("should parse RRGGBB");
        assert!((no_hash.g - (0xD3 as f32 / 255.0)).abs() < 1e-4);

        let short = parse_hex_color(" #f80 ").expect("should parse #RGB with whitespace");
        assert!((short.r - 1.0).abs() < 1e-4);
        assert!((short.g - (0x88 as f32 / 255.0)).abs() < 1e-4);
        assert!(short.b.abs() < 1e-4);

        let c8 = parse_hex_color("#818CF880").expect("should parse #RRGGBBAA");
        assert!((c8.a - (0x80 as f32 / 255.0)).abs() < 1e-4);
    }

    #[test]
    fn parse_hex_color_invalid_formats() {
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(parse_hex_color("#"), None);
        assert_eq!(parse_hex_color("#12"), None);
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
        assert_eq!(parse_hex_color("not-a-color"), None);
    }
}
