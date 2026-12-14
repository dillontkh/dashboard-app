//! Layout tab in Settings: interactive 32:9 drag-and-drop dashboard layout replica.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Element, Length};

use crate::config::AppConfig;
use crate::theme;
use crate::ui::settings::theme::SettingsTheme;
use crate::ui::settings::widgets::{GROUP_ROW_PAD_X, grouped_card, page_header};
use crate::ui::{UiMessage, layout_editor};

pub fn view<'a>(
    draft: &'a AppConfig,
    edit_mode: bool,
    st: SettingsTheme,
) -> Element<'a, UiMessage> {
    let palette = st.palette;
    let header = page_header(
        "Layout",
        "Drag widgets in the preview to reorder or stack them. Double-click any border on the live dashboard to equalize sizes.",
        palette,
    );

    let edit_btn = button(
        container(
            text(if edit_mode {
                "Done Editing on Dashboard"
            } else {
                "Show Move Handles on Dashboard"
            })
            .size(12.5)
            .font(theme::font_weight(iced::font::Weight::Semibold)),
        )
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .padding([0, 14])
    .height(Length::Fixed(32.0))
    .on_press(UiMessage::ToggleEditMode);

    let edit_btn: Element<'a, UiMessage> = if edit_mode {
        edit_btn.style(theme::primary_button_style(palette)).into()
    } else {
        edit_btn.style(theme::ghost_button_style(palette)).into()
    };

    let toolbar = container(
        row![
            edit_btn,
            Space::with_width(Length::Fill),
            button(
                container(
                    text("Reset Layout")
                        .size(12.5)
                        .font(theme::font_weight(iced::font::Weight::Medium)),
                )
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
            )
            .padding([0, 14])
            .height(Length::Fixed(32.0))
            .style(theme::ghost_button_style(palette))
            .on_press(UiMessage::ResetLayout),
        ]
        .align_y(Vertical::Center),
    )
    .padding([12.0, GROUP_ROW_PAD_X])
    .width(Length::Fill);

    let unified_card = grouped_card(
        vec![
            container(layout_editor::view(&draft.layout, palette))
                .padding([12, 10])
                .width(Length::Fill)
                .into(),
            toolbar.into(),
        ],
        st,
    );

    column![header, Space::with_height(4), unified_card]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
