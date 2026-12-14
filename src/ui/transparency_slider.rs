//! A palette-styled drag slider for the Transparency Mode settings, backed
//! by the shared [`super::slider::PillSliderSpec`] widget.

use iced::border::{Border, Radius};
use iced::{Color, Element, Length, Shadow, Vector};

use crate::theme::{self, AppPalette};
use crate::ui::UiMessage;
use crate::ui::slider::PillSliderSpec;

const THUMB_RADIUS: f32 = 8.0;
const TRACK_HEIGHT: f32 = 4.0;
const SLIDER_HEIGHT: f32 = 24.0;

pub struct TransparencySliderWidget {
    value: f32,
    enabled: bool,
    palette: AppPalette,
    on_change: fn(f32) -> UiMessage,
}

impl TransparencySliderWidget {
    pub fn new(
        value: f32,
        enabled: bool,
        palette: AppPalette,
        on_change: fn(f32) -> UiMessage,
    ) -> Self {
        Self {
            value: if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
            enabled,
            palette,
            on_change,
        }
    }
}

impl From<TransparencySliderWidget> for Element<'_, UiMessage> {
    fn from(widget: TransparencySliderWidget) -> Self {
        let track_color = if widget.enabled {
            widget.palette.border_strong
        } else {
            widget.palette.border_subtle
        };
        let active_color = if widget.enabled {
            widget.palette.accent_blue
        } else {
            widget.palette.text_muted
        };
        let thumb_color = if widget.enabled {
            Color::WHITE
        } else {
            widget.palette.bg_elevated
        };
        let thumb_border = Border {
            color: if widget.enabled {
                theme::with_alpha(Color::BLACK, 0.22)
            } else {
                widget.palette.border_subtle
            },
            width: 1.0,
            radius: Radius::from(THUMB_RADIUS),
        };
        let thumb_shadow = if widget.enabled {
            Shadow {
                color: theme::with_alpha(Color::BLACK, 0.24),
                offset: Vector::new(0.0, 1.5),
                blur_radius: 4.0,
            }
        } else {
            Shadow::default()
        };

        PillSliderSpec {
            value: widget.value,
            enabled: widget.enabled,
            height: Length::Fixed(SLIDER_HEIGHT),
            thumb_radius: THUMB_RADIUS,
            track_height: TRACK_HEIGHT,
            track_color,
            active_color,
            thumb_color,
            thumb_border,
            thumb_shadow,
            emit_step: 0.005,
            quantize: Some(100.0),
            on_change: widget.on_change,
            on_release: None,
        }
        .into()
    }
}
