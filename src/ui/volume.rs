use iced::alignment::{Horizontal, Vertical};
use iced::border::{Border, Radius};
use iced::widget::{Space, button, column, container, responsive, row, text};
use iced::{Color, Element, Length, Shadow, Vector};

use crate::theme::{self, AppPalette};
use crate::types::{AudioDevice, AudioState};
use crate::ui::UiMessage;
use crate::ui::icons;
use crate::ui::slider::PillSliderSpec;

/// Returns `(current_device_name, prev_device_id, next_device_id)`.
/// `prev` and `next` are `None` when no previous/next device exists, so `<` / `>` buttons stay hidden.
pub fn resolve_device_nav(devices: &[AudioDevice]) -> (String, Option<String>, Option<String>) {
    if devices.is_empty() {
        return ("No Device".to_string(), None, None);
    }

    let idx = devices.iter().position(|d| d.is_default).unwrap_or(0);
    let current_name = devices[idx].name.clone();
    let prev_id = idx.checked_sub(1).map(|i| devices[i].id.clone());
    let next_id = if idx + 1 < devices.len() {
        Some(devices[idx + 1].id.clone())
    } else {
        None
    };

    (current_name, prev_id, next_id)
}

struct VolumeSliderWidget {
    volume: f32,
    is_muted: bool,
    scale: f32,
    height: Length,
    palette: AppPalette,
}

impl From<VolumeSliderWidget> for Element<'_, UiMessage> {
    fn from(widget: VolumeSliderWidget) -> Self {
        let thumb_radius = (14.0 * widget.scale).max(10.0);
        let track_height = (18.0 * widget.scale).max(12.0);
        let active_color = if widget.is_muted {
            widget.palette.accent_danger
        } else {
            widget.palette.accent_blue
        };

        PillSliderSpec {
            value: if widget.volume.is_finite() {
                widget.volume.clamp(0.0, 1.0)
            } else {
                0.0
            },
            enabled: true,
            height: widget.height,
            thumb_radius,
            track_height,
            track_color: widget.palette.border_strong,
            active_color,
            thumb_color: active_color,
            thumb_border: Border {
                radius: Radius::from(thumb_radius),
                ..Border::default()
            },
            thumb_shadow: Shadow {
                color: theme::with_alpha(Color::BLACK, 0.16),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 2.0,
            },
            emit_step: 0.005,
            quantize: None,
            on_change: UiMessage::VolumeChanged,
            on_release: Some(UiMessage::VolumeDragEnded),
        }
        .into()
    }
}

fn nav_chevron_button<'a>(
    is_next: bool,
    target_id: Option<String>,
    on_select: impl Fn(String) -> UiMessage,
    scale: f32,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let btn_w = (52.0 * scale).round().max(34.0);
    let btn_h = (52.0 * scale).round().max(34.0);
    let icon_sz = (26.0 * scale).round().max(18.0);

    match target_id {
        Some(id) => {
            let icon = if is_next {
                icons::chevron_right(icon_sz, palette.text_primary)
            } else {
                icons::chevron_left(icon_sz, palette.text_primary)
            };
            button(
                container(icon)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .width(Length::Fixed(btn_w))
            .height(Length::Fixed(btn_h))
            .style(theme::icon_ghost_button_style(palette))
            .on_press(on_select(id))
            .into()
        }
        None => Space::new(Length::Fixed(btn_w), Length::Fixed(btn_h)).into(),
    }
}

/// The output device picker: a chunky pill with prev/next chevrons and the device name,
/// with its caption placed underneath.
fn output_device_section<'a>(
    devices: &[AudioDevice],
    on_select: impl Fn(String) -> UiMessage + Copy,
    scale: f32,
    show_label: bool,
    palette: AppPalette,
) -> Element<'a, UiMessage> {
    let (name, prev_id, next_id) = resolve_device_nav(devices);
    let label_size = (16.0 * scale).round().clamp(11.0, 20.0);
    let name_size = (30.0 * scale).round().clamp(18.0, 38.0);
    let icon_size = (28.0 * scale).round().clamp(18.0, 36.0);
    let pill_h = (84.0 * scale).round().clamp(52.0, 104.0);

    let dev_icon = icons::headphones(icon_size, palette.text_primary);

    let center_label = container(
        row![
            dev_icon,
            container(
                text(name)
                    .size(name_size)
                    .color(palette.text_primary)
                    .wrapping(text::Wrapping::None)
                    .font(theme::font_weight(iced::font::Weight::Medium)),
            )
            .clip(true),
        ]
        .spacing((10.0 * scale).round())
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .clip(true);

    let pill = container(
        row![
            nav_chevron_button(false, prev_id, on_select, scale, palette),
            center_label,
            nav_chevron_button(true, next_id, on_select, scale, palette),
        ]
        .spacing((6.0 * scale).round())
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding([0, (8.0 * scale).round() as u16])
    .width(Length::Fill)
    .height(Length::Fixed(pill_h))
    .style(theme::pill_container_style(palette));

    if show_label {
        let caption = container(
            text("OUTPUT DEVICE")
                .size(label_size)
                .color(palette.text_muted)
                .wrapping(text::Wrapping::None)
                .font(theme::font_weight(iced::font::Weight::Semibold)),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center);

        column![pill, caption]
            .spacing((7.0 * scale).round())
            .width(Length::Fill)
            .into()
    } else {
        pill.into()
    }
}

pub fn view(audio: &AudioState, palette: AppPalette) -> Element<'_, UiMessage> {
    responsive(move |size| {
        let w = size.width.max(200.0);
        let h = size.height.max(140.0);
        let scale = (w / 720.0).min(h / 360.0).clamp(0.55, 1.45);
        // Only the output picker lives below the volume pill now, so the caption fits
        // even in fairly short widgets.
        let show_labels = h >= 165.0;

        let vol_pct = (audio.master_volume.clamp(0.0, 1.0) * 100.0).round() as u32;
        let pad = (18.0 * scale).round().max(10.0);
        let pill_h = (60.0 * scale).round().clamp(38.0, 76.0);
        let icon_sz = (25.0 * scale).round().clamp(16.0, 32.0);
        let mute_btn_sz = (42.0 * scale).round().clamp(30.0, 52.0);
        let pct_size = (25.0 * scale).round().clamp(14.0, 32.0);

        let speaker_color = if audio.is_muted {
            palette.accent_danger
        } else {
            palette.text_primary
        };
        let speaker_btn = button(
            container(icons::speaker(audio.is_muted, icon_sz, speaker_color))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(Length::Fixed(mute_btn_sz))
        .height(Length::Fixed(mute_btn_sz))
        .style(theme::icon_ghost_button_style(palette))
        .on_press(UiMessage::ToggleMute);

        let slider_canvas: Element<'_, UiMessage> = Element::from(VolumeSliderWidget {
            volume: audio.master_volume,
            is_muted: audio.is_muted,
            scale,
            height: Length::Fixed(mute_btn_sz),
            palette,
        });

        let pct_text = container(
            text(format!("{vol_pct}%"))
                .size(pct_size)
                .color(if audio.is_muted {
                    palette.accent_danger
                } else {
                    palette.text_primary
                })
                .wrapping(text::Wrapping::None)
                .font(theme::font_weight(iced::font::Weight::Medium)),
        )
        .width(Length::Fixed((66.0 * scale).round().max(42.0)))
        .align_x(Horizontal::Right)
        .align_y(Vertical::Center);

        let volume_pill = container(
            row![speaker_btn, slider_canvas, pct_text]
                .spacing((10.0 * scale).round())
                .align_y(Vertical::Center)
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .padding([0, (12.0 * scale).round() as u16])
        .width(Length::Fill)
        .height(Length::Fixed(pill_h))
        .style(theme::pill_container_style(palette));

        let output_section = output_device_section(
            &audio.playback_devices,
            UiMessage::SelectPlaybackDevice,
            scale,
            show_labels,
            palette,
        );

        let content = column![
            volume_pill,
            Space::with_height(Length::Fill),
            output_section,
            Space::with_height(Length::Fill),
        ]
        .spacing((6.0 * scale).round())
        .width(Length::Fill)
        .height(Length::Fill);

        container(content)
            .padding(pad)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::AudioDeviceKind;

    fn dev(id: &str, name: &str, is_default: bool) -> AudioDevice {
        AudioDevice {
            id: id.to_string(),
            name: name.to_string(),
            is_default,
            kind: AudioDeviceKind::Playback,
        }
    }

    #[test]
    fn resolve_device_nav_hides_missing_prev_and_next() {
        assert_eq!(
            resolve_device_nav(&[]),
            ("No Device".to_string(), None, None)
        );

        let single = vec![dev("1", "Speakers", true)];
        assert_eq!(
            resolve_device_nav(&single),
            ("Speakers".to_string(), None, None)
        );

        let two_first = vec![dev("1", "Speakers", true), dev("2", "Headphones", false)];
        assert_eq!(
            resolve_device_nav(&two_first),
            ("Speakers".to_string(), None, Some("2".to_string()))
        );

        let two_last = vec![dev("1", "Speakers", false), dev("2", "Headphones", true)];
        assert_eq!(
            resolve_device_nav(&two_last),
            ("Headphones".to_string(), Some("1".to_string()), None)
        );

        let three_mid = vec![
            dev("1", "Speakers", false),
            dev("2", "Headphones", true),
            dev("3", "Monitor", false),
        ];
        assert_eq!(
            resolve_device_nav(&three_mid),
            (
                "Headphones".to_string(),
                Some("1".to_string()),
                Some("3".to_string())
            )
        );
    }
}
