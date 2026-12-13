use iced::border::Radius;
use iced::theme::Palette;
use iced::widget::{button, container, overlay, pick_list, text_input, toggler};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

use crate::config::{ThemeCustomization, ThemeMode};

pub const APP_FONT: Font = Font::with_name("Montserrat");

pub fn font_weight(weight: iced::font::Weight) -> Font {
    Font { weight, ..APP_FONT }
}

#[derive(Debug, Clone, Copy, PartialEq)]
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

/// Palette variant used when frosted glass is enabled: the window surface is
/// transparent so the desktop wallpaper shows through the gaps, and widget
/// surfaces are drawn translucent. Unlike the older hardcoded black washes,
/// the acrylic tint IS the configured palette color — i.e. the resolved
/// Background/Card colors (including any user overrides) shown through at the
/// configured transparency, so a purple Background makes a purple acrylic.
/// Text/accent colors stay fully opaque for readability.
pub fn palette_translucent(
    base: AppPalette,
    background_transparency: f32,
    card_transparency: f32,
) -> AppPalette {
    let t = |v: f32| v.clamp(0.0, 1.0);
    let p = base;
    AppPalette {
        bg_canvas: with_alpha(p.bg_canvas, 1.0 - t(background_transparency)),
        bg_card: with_alpha(p.bg_card, 1.0 - t(card_transparency)),
        bg_elevated: with_alpha(p.bg_elevated, 1.0 - t(card_transparency)),
        bg_hover: with_alpha(p.bg_hover, 1.0 - t(card_transparency)),
        border_subtle: with_alpha(p.border_subtle, 0.8),
        border_strong: with_alpha(p.border_strong, 0.8),
        ..p
    }
}

pub fn app_theme(mode: ThemeMode, custom: &ThemeCustomization) -> Theme {
    let p = resolve(mode, custom);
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
///
/// Surrounding whitespace is ignored and letters may be either case. Every
/// other character must be a hex digit — in particular no sign, which the
/// number parser behind each channel would otherwise accept.
pub fn parse_hex_color(hex: &str) -> Option<Color> {
    let trimmed = hex.trim();
    let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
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

/// Like [`parse_hex_color`], but only for a fully written-out color:
/// `#RRGGBB` / `#RRGGBBAA`, with or without the `#`.
///
/// The abbreviated `#RGB` form is deliberately rejected: while a code is being
/// typed, its first three digits are indistinguishable from that shorthand, and
/// applying them would flash some unrelated color before the code is complete.
pub fn parse_full_hex_color(hex: &str) -> Option<Color> {
    let trimmed = hex.trim();
    let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if matches!(raw.len(), 6 | 8) {
        parse_hex_color(hex)
    } else {
        None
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

/// Converts to HSV (h, s, v each in 0..=1). Used by the appearance color picker.
pub fn rgb_to_hsv(c: Color) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let d = max - min;
    let v = max;
    if d.abs() < f32::EPSILON || max.abs() < f32::EPSILON {
        return (0.0, 0.0, v);
    }
    let s = d / max;
    let h = if (max - c.r).abs() < f32::EPSILON {
        (c.g - c.b) / d
    } else if (max - c.g).abs() < f32::EPSILON {
        2.0 + (c.b - c.r) / d
    } else {
        4.0 + (c.r - c.g) / d
    } / 6.0;
    ((h + 1.0) % 1.0, s, v)
}

/// Converts HSV (h, s, v each in 0..=1) back to a color.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Color {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (r, g, b) = match (i as u8) % 6 {
        0 => (v, v * (1.0 - s * (1.0 - f)), v * (1.0 - s)),
        1 => (v * (1.0 - s * f), v, v * (1.0 - s)),
        2 => (v * (1.0 - s), v, v * (1.0 - s * (1.0 - f))),
        3 => (v * (1.0 - s), v * (1.0 - s * f), v),
        4 => (v * (1.0 - s * (1.0 - f)), v * (1.0 - s), v),
        _ => (v, v * (1.0 - s), v * (1.0 - s * f)),
    };
    Color::from_rgb(r, g, b)
}

/// Formats an opaque color as `#RRGGBB` (the config-file override format).
pub fn color_to_hex(c: Color) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (c.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (c.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (c.b * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Resolves the palette for `mode`, applying the config's `[theme]` color
/// overrides on top of the built-in palette. Colors that are absent from the
/// overrides, or whose hex fails to parse, fall back to the built-in value.
/// When `accent` is set without explicit `accent_hover`/`accent_pressed`,
/// those are derived from it by stepping the HSL lightness down.
pub fn resolve(mode: ThemeMode, custom: &ThemeCustomization) -> AppPalette {
    let mut p = palette(mode);
    let Some(o) = custom.overrides_for(mode) else {
        return p;
    };

    let parse = |hex: &Option<String>| hex.as_deref().and_then(parse_hex_color);

    if let Some(accent) = parse(&o.accent) {
        p.accent_blue = accent;
        // Derive when there is no *usable* override: an unparsable string
        // falls back to the built-in palette below, which would clash with
        // the custom accent, so derivation must win over the invalid string.
        if parse(&o.accent_hover).is_none() {
            p.accent_hover = darken(accent, 0.13);
        }
        if parse(&o.accent_pressed).is_none() {
            p.accent_pressed = darken(accent, 0.24);
        }
    }
    if let Some(hover) = parse(&o.accent_hover) {
        p.accent_hover = hover;
    }
    if let Some(pressed) = parse(&o.accent_pressed) {
        p.accent_pressed = pressed;
    }
    if let Some(secondary) = parse(&o.accent_secondary) {
        p.accent_indigo = secondary;
    }
    if let Some(v) = parse(&o.elevated) {
        p.bg_elevated = v;
    }
    if let Some(v) = parse(&o.hover) {
        p.bg_hover = v;
    }
    if let Some(v) = parse(&o.border_subtle) {
        p.border_subtle = v;
    }
    if let Some(v) = parse(&o.border_strong) {
        p.border_strong = v;
    }
    if let Some(v) = parse(&o.text) {
        p.text_primary = v;
    }
    if let Some(v) = parse(&o.text_secondary) {
        p.text_secondary = v;
    }
    if let Some(v) = parse(&o.text_muted) {
        p.text_muted = v;
    }
    if let Some(v) = parse(&o.success) {
        p.accent_emerald = v;
    }
    if let Some(v) = parse(&o.danger) {
        p.accent_danger = v;
    }
    if let Some(bg) = parse(&o.background) {
        p.bg_canvas = bg;
    }
    if let Some(card) = parse(&o.card) {
        p.bg_card = card;
    }
    p
}

/// Steps a color's HSL lightness down by `amount` (clamped to a floor so the
/// result never collapses to pure black), keeping hue and saturation intact.
fn darken(color: Color, amount: f32) -> Color {
    let (h, s, l) = rgb_to_hsl(color);
    hsl_to_rgb(h, s, (l - amount).clamp(0.06, 1.0))
}

fn rgb_to_hsl(c: Color) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - c.r).abs() < f32::EPSILON {
        (c.g - c.b) / d + if c.g < c.b { 6.0 } else { 0.0 }
    } else if (max - c.g).abs() < f32::EPSILON {
        (c.b - c.r) / d + 2.0
    } else {
        (c.r - c.g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color {
    if s.abs() < f32::EPSILON {
        return Color::from_rgb(l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    Color::from_rgb(
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    )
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
    text_input_style_with(p, false)
}

/// [`text_input_style`] for a field whose content is not acceptable as typed:
/// same shape, but the text and the border read as an error in every state, so
/// the red can never be mistaken for the accent-blue focus ring.
pub fn text_input_invalid_style(
    p: AppPalette,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    text_input_style_with(p, true)
}

fn text_input_style_with(
    p: AppPalette,
    invalid: bool,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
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
                color: if invalid {
                    p.accent_danger
                } else {
                    border_color
                },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            icon: p.text_secondary,
            placeholder: p.text_muted,
            value: if invalid {
                p.accent_danger
            } else {
                p.text_primary
            },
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
    use crate::config::ThemeOverrides;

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
        // A sign is not a hex digit, even though the number parser behind each
        // channel would happily accept one.
        assert_eq!(parse_hex_color("+B82F6"), None);
        assert_eq!(parse_hex_color("#-12345"), None);
        // Nor is whitespace inside the code (only around it).
        assert_eq!(parse_hex_color("#FF 000"), None);
    }

    #[test]
    fn parse_full_hex_color_accepts_only_complete_codes() {
        let expected = parse_hex_color("#3B82F6");
        assert_eq!(parse_full_hex_color("#3B82F6"), expected);
        assert_eq!(parse_full_hex_color("3b82f6"), expected);
        assert_eq!(parse_full_hex_color("  3B82F6  "), expected);

        let with_alpha = parse_full_hex_color("#3B82F680").expect("8 digits are complete");
        assert_eq!(Some(with_alpha), parse_hex_color("#3B82F680"));

        // Half-typed (the `#RGB` shorthand included) or plain wrong: unapplied.
        for rejected in [
            "", "#", "3B8", "#3B8", "3B82F", "#3B82F", "3B82F68", "GGGGGG", "#3B82F6;", "+B82F6",
        ] {
            assert_eq!(parse_full_hex_color(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn invalid_text_input_style_reads_as_an_error_in_every_state() {
        use text_input::Status;
        let p = palette(ThemeMode::Dark);
        for status in [
            Status::Active,
            Status::Hovered,
            Status::Focused,
            Status::Disabled,
        ] {
            let normal = text_input_style(p)(&Theme::Dark, status);
            let invalid = text_input_invalid_style(p)(&Theme::Dark, status);
            // Everything but the error ink is identical...
            assert_eq!(normal.background, invalid.background);
            assert_eq!(normal.border.width, invalid.border.width);
            assert_eq!(normal.border.radius, invalid.border.radius);
            // ...and the error ink is the danger color, never the focus blue.
            assert_eq!(invalid.border.color, p.accent_danger);
            assert_eq!(invalid.value, p.accent_danger);
            assert_ne!(normal.border.color, invalid.border.color);
            assert_ne!(normal.value, invalid.value);
        }
    }

    fn accent_luma(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    #[test]
    fn resolve_without_overrides_matches_builtin() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let p = resolve(mode, &ThemeCustomization::default());
            assert_eq!(p, palette(mode));
        }
        // A mode with no overrides leaves the other mode's palette untouched.
        let custom = ThemeCustomization {
            dark: Some(ThemeOverrides {
                accent: Some("#FF0000".into()),
                ..ThemeOverrides::default()
            }),
            light: None,
        };
        assert_eq!(
            resolve(ThemeMode::Light, &custom).accent_blue,
            palette(ThemeMode::Light).accent_blue
        );
    }

    #[test]
    fn resolve_applies_overrides_and_derives_hover_pressed() {
        let custom = ThemeCustomization {
            dark: Some(ThemeOverrides {
                accent: Some("#A855F7".into()),
                background: Some("#12081F".into()),
                card: Some("#1A0F2E".into()),
                accent_secondary: Some("#22D3EE".into()),
                elevated: Some("#2A1840".into()),
                hover: Some("#33204E".into()),
                border_subtle: Some("#3A2558".into()),
                border_strong: Some("#4A3070".into()),
                text: Some("#F5EFFF".into()),
                text_secondary: Some("#C4B5FD".into()),
                text_muted: Some("#8B7BB8".into()),
                success: Some("#34D399".into()),
                danger: Some("#F87171".into()),
                ..ThemeOverrides::default()
            }),
            light: None,
        };
        let p = resolve(ThemeMode::Dark, &custom);

        let hex = |s: &str| parse_hex_color(s).unwrap();
        assert_eq!(p.accent_blue, hex("#A855F7"));
        assert_eq!(p.bg_canvas, hex("#12081F"));
        assert_eq!(p.bg_card, hex("#1A0F2E"));
        assert_eq!(p.accent_indigo, hex("#22D3EE"));
        assert_eq!(p.bg_elevated, hex("#2A1840"));
        assert_eq!(p.bg_hover, hex("#33204E"));
        assert_eq!(p.border_subtle, hex("#3A2558"));
        assert_eq!(p.border_strong, hex("#4A3070"));
        assert_eq!(p.text_primary, hex("#F5EFFF"));
        assert_eq!(p.text_secondary, hex("#C4B5FD"));
        assert_eq!(p.text_muted, hex("#8B7BB8"));
        assert_eq!(p.accent_emerald, hex("#34D399"));
        assert_eq!(p.accent_danger, hex("#F87171"));

        // Derived hover/pressed are strictly darker than the custom accent.
        assert!(accent_luma(p.accent_hover) < accent_luma(p.accent_blue));
        assert!(accent_luma(p.accent_pressed) < accent_luma(p.accent_hover));
    }

    #[test]
    fn resolve_derives_hover_pressed_when_override_hex_is_invalid() {
        let with_invalid = ThemeCustomization {
            dark: Some(ThemeOverrides {
                accent: Some("#A855F7".into()),
                accent_hover: Some("not-a-color".into()),
                accent_pressed: Some("#XYZ".into()),
                ..ThemeOverrides::default()
            }),
            light: None,
        };
        let without = ThemeCustomization {
            dark: Some(ThemeOverrides {
                accent: Some("#A855F7".into()),
                ..ThemeOverrides::default()
            }),
            light: None,
        };
        let p_invalid = resolve(ThemeMode::Dark, &with_invalid);
        let p_derived = resolve(ThemeMode::Dark, &without);
        assert_eq!(p_invalid.accent_hover, p_derived.accent_hover);
        assert_eq!(p_invalid.accent_pressed, p_derived.accent_pressed);
    }

    #[test]
    fn resolve_explicit_hover_pressed_win_and_bad_hex_falls_back() {
        let custom = ThemeCustomization {
            dark: Some(ThemeOverrides {
                accent: Some("#A855F7".into()),
                accent_hover: Some("#C084FC".into()),
                accent_pressed: Some("#D8B4FE".into()),
                background: Some("#ZZZZZZ".into()),
                ..ThemeOverrides::default()
            }),
            light: None,
        };
        let p = resolve(ThemeMode::Dark, &custom);
        assert_eq!(p.accent_hover, parse_hex_color("#C084FC").unwrap());
        assert_eq!(p.accent_pressed, parse_hex_color("#D8B4FE").unwrap());
        assert_eq!(
            p.bg_canvas,
            palette(ThemeMode::Dark).bg_canvas,
            "bad hex falls back"
        );
    }

    #[test]
    fn translucent_palette_tints_from_configured_colors() {
        let base = palette(ThemeMode::Dark);
        let p = palette_translucent(base, 0.65, 0.2);
        // Alphas mirror the configured transparency (1 - t).
        assert!((p.bg_canvas.a - 0.35).abs() < 1e-4);
        assert!((p.bg_card.a - 0.8).abs() < 1e-4);
        assert!((p.bg_elevated.a - 0.8).abs() < 1e-4);
        assert!((p.bg_hover.a - 0.8).abs() < 1e-4);
        // The tint is the configured color (not a hardcoded black wash).
        assert!((p.bg_canvas.r - base.bg_canvas.r).abs() < 1e-5);
        assert!((p.bg_card.g - base.bg_card.g).abs() < 1e-5);
        // Out-of-range values clamp.
        let p = palette_translucent(base, 5.0, -1.0);
        assert!((p.bg_canvas.a - 0.0).abs() < 1e-4);
        assert!((p.bg_card.a - 1.0).abs() < 1e-4);
        // Text and accents stay fully opaque for readability.
        assert!((p.text_primary.a - 1.0).abs() < 1e-4);
        assert!((p.accent_blue.a - 1.0).abs() < 1e-4);
    }

    #[test]
    fn hsv_round_trip_preserves_color() {
        let samples = [
            (0.231, 0.510, 0.965),
            (0.953, 0.957, 0.965),
            (0.5, 0.5, 0.5),
            (1.0, 1.0, 1.0),
            (0.0, 0.0, 0.0),
            (0.043, 0.055, 0.078),
        ];
        for (r, g, b) in samples {
            let c = Color::from_rgb(r, g, b);
            let (h, s, v) = rgb_to_hsv(c);
            let back = hsv_to_rgb(h, s, v);
            assert!((back.r - c.r).abs() < 1e-4);
            assert!((back.g - c.g).abs() < 1e-4);
            assert!((back.b - c.b).abs() < 1e-4);
        }
    }

    #[test]
    fn hsv_primary_hues_map_to_expected_colors() {
        let red = hsv_to_rgb(0.0, 1.0, 1.0);
        let green = hsv_to_rgb(1.0 / 3.0, 1.0, 1.0);
        let blue = hsv_to_rgb(2.0 / 3.0, 1.0, 1.0);
        assert!((red.r - 1.0).abs() < 1e-5 && red.g.abs() < 1e-5 && red.b.abs() < 1e-5);
        assert!(green.r.abs() < 1e-5 && (green.g - 1.0).abs() < 1e-5 && green.b.abs() < 1e-5);
        assert!(blue.r.abs() < 1e-5 && blue.g.abs() < 1e-5 && (blue.b - 1.0).abs() < 1e-5);
        // Gray colors carry no hue.
        let (h, s, v) = rgb_to_hsv(Color::from_rgb(0.5, 0.5, 0.5));
        assert!((s - 0.0).abs() < 1e-5 && (v - 0.5).abs() < 1e-5);
        assert!(h.abs() < 1e-5);
    }

    #[test]
    fn color_to_hex_round_trips_through_parse() {
        let c = parse_hex_color("#3B82F6").unwrap();
        assert_eq!(color_to_hex(c), "#3B82F6");
        let picked = hsv_to_rgb(0.55, 0.7, 0.9);
        let hex = color_to_hex(picked);
        let reparsed = parse_hex_color(&hex).unwrap();
        // Hex quantizes to 8 bits per channel; f32 representation can push a
        // value just past the rounding boundary, so allow one full step.
        assert!((reparsed.r - picked.r).abs() < 1.0 / 255.0);
        assert!((reparsed.g - picked.g).abs() < 1.0 / 255.0);
        assert!((reparsed.b - picked.b).abs() < 1.0 / 255.0);
    }
}
