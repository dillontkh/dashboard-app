use iced::widget::svg::{self, Handle, Svg};
use iced::{Color, Length, Theme};

use crate::config::LauncherKind;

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
