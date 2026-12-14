use iced::widget::svg::{self, Handle, Svg};
use iced::{Color, Length, Theme};

use crate::config::{LauncherKind, ThemeMode};

const SPEAKER_ON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>"##;

const SPEAKER_OFF_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg>"##;

const HEADPHONES_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 18v-6a9 9 0 0 1 18 0v6"/><path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z"/></svg>"##;

const CHEVRON_LEFT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>"##;

const CHEVRON_RIGHT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"/></svg>"##;

const TRASH_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><line x1="10" y1="11" x2="10" y2="17"/><line x1="14" y1="11" x2="14" y2="17"/></svg>"##;

const GRIP_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.4" stroke-linecap="round"><circle cx="9" cy="6" r="0.6"/><circle cx="9" cy="12" r="0.6"/><circle cx="9" cy="18" r="0.6"/><circle cx="15" cy="6" r="0.6"/><circle cx="15" cy="12" r="0.6"/><circle cx="15" cy="18" r="0.6"/></svg>"##;

const CHEVRON_DOWN_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"/></svg>"##;

const APP_GRID_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/></svg>"##;

const GLOBE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>"##;

const TERMINAL_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg>"##;

const REWIND_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/></svg>"##;

const GEAR_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>"##;

const PAINTBRUSH_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18.37 2.63 14 7l-1.59-1.59a2 2 0 0 0-2.82 0L8 7l9 9 1.59-1.59a2 2 0 0 0 0-2.82L17 10l4.37-4.37a2.12 2.12 0 1 0-3-3Z"/><path d="M9 8c-2 3-4 3.5-7 4l8 10c2-1 6-5 6-7"/><path d="M14.5 17.5 4.5 15"/></svg>"##;

const LAYOUT_GRID_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2.5"/><line x1="9" y1="3" x2="9" y2="21"/><line x1="9" y1="12" x2="21" y2="12"/></svg>"##;

const CHECK_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#111827" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"##;

fn make_svg<'a>(bytes: &'static [u8], size: f32, color: Color) -> Svg<'a, Theme> {
    Svg::new(Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
}

pub fn speaker<'a>(muted: bool, size: f32, color: Color) -> Svg<'a, Theme> {
    let bytes = if muted {
        SPEAKER_OFF_SVG
    } else {
        SPEAKER_ON_SVG
    };
    make_svg(bytes, size, color)
}

pub fn headphones<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(HEADPHONES_SVG, size, color)
}

pub fn chevron_left<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(CHEVRON_LEFT_SVG, size, color)
}

pub fn chevron_right<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(CHEVRON_RIGHT_SVG, size, color)
}

pub fn trash<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(TRASH_SVG, size, color)
}

pub fn grip<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(GRIP_SVG, size, color)
}

pub fn chevron_down<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(CHEVRON_DOWN_SVG, size, color)
}

pub fn launcher_icon<'a>(kind: LauncherKind, size: f32, color: Color) -> Svg<'a, Theme> {
    let bytes = match kind {
        LauncherKind::App => APP_GRID_SVG,
        LauncherKind::Url => GLOBE_SVG,
        LauncherKind::Command => TERMINAL_SVG,
    };
    make_svg(bytes, size, color)
}

pub fn rewind<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(REWIND_SVG, size, color)
}

pub fn gear<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(GEAR_SVG, size, color)
}

pub fn paintbrush<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(PAINTBRUSH_SVG, size, color)
}

pub fn layout_grid<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(LAYOUT_GRID_SVG, size, color)
}

pub fn check<'a>(size: f32, color: Color) -> Svg<'a, Theme> {
    make_svg(CHECK_SVG, size, color)
}

pub fn theme_thumbnail<'a>(mode: ThemeMode, width: f32, height: f32) -> Svg<'a, Theme> {
    let bytes = build_theme_thumbnail_svg(mode);
    Svg::new(Handle::from_memory(bytes))
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
}

fn build_theme_thumbnail_svg(mode: ThemeMode) -> Vec<u8> {
    let p = crate::theme::palette(mode);
    let hex = crate::theme::color_to_hex;
    let (canvas, sidebar, divider, accent, nav_muted, card, card_border, text_bar, sub_bar) =
        if mode == ThemeMode::Dark {
            (
                "#18191E",
                "#23252C",
                "#30323B",
                hex(p.accent_blue),
                "#434654",
                "#262830",
                "#343742",
                "#8C909E",
                "#5A5E6E",
            )
        } else {
            (
                "#F4F5F7",
                "#E9EBEF",
                "#DCDEE5",
                hex(p.accent_blue),
                "#C7CCD6",
                "#FFFFFF",
                "#DCE0E8",
                "#9CA3AF",
                "#CBD0DA",
            )
        };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 72 42\">\
         <rect width=\"72\" height=\"42\" rx=\"6\" fill=\"{canvas}\"/>\
         <rect width=\"22\" height=\"42\" fill=\"{sidebar}\"/>\
         <rect x=\"22\" width=\"1\" height=\"42\" fill=\"{divider}\"/>\
         <circle cx=\"6.5\" cy=\"6\" r=\"1.3\" fill=\"#FF5F57\"/>\
         <circle cx=\"10.5\" cy=\"6\" r=\"1.3\" fill=\"#FEBC2E\"/>\
         <circle cx=\"14.5\" cy=\"6\" r=\"1.3\" fill=\"#28C840\"/>\
         <rect x=\"4\" y=\"11\" width=\"14\" height=\"4\" rx=\"2\" fill=\"{accent}\"/>\
         <rect x=\"4\" y=\"17.5\" width=\"14\" height=\"3.5\" rx=\"1.75\" fill=\"{nav_muted}\"/>\
         <rect x=\"4\" y=\"23.5\" width=\"11\" height=\"3.5\" rx=\"1.75\" fill=\"{nav_muted}\"/>\
         <rect x=\"27\" y=\"5\" width=\"40\" height=\"12\" rx=\"2.5\" fill=\"{card}\" stroke=\"{card_border}\" stroke-width=\"0.6\"/>\
         <rect x=\"30\" y=\"9\" width=\"16\" height=\"2\" rx=\"1\" fill=\"{text_bar}\"/>\
         <rect x=\"57\" y=\"8.5\" width=\"7\" height=\"4\" rx=\"2\" fill=\"{accent}\"/>\
         <rect x=\"27\" y=\"20\" width=\"40\" height=\"11\" rx=\"2.5\" fill=\"{card}\" stroke=\"{card_border}\" stroke-width=\"0.6\"/>\
         <rect x=\"30\" y=\"23.5\" width=\"21\" height=\"2\" rx=\"1\" fill=\"{text_bar}\"/>\
         <rect x=\"30\" y=\"27\" width=\"12\" height=\"1.5\" rx=\"0.75\" fill=\"{sub_bar}\"/>\
         <rect x=\"51\" y=\"34\" width=\"16\" height=\"4.5\" rx=\"2.25\" fill=\"{accent}\"/>\
         </svg>"
    )
    .into_bytes()
}
