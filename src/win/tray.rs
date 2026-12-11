use crate::config::DisplayMode;
use crate::types::TrayCommand;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_SIZE: u32 = 32;

pub struct TrayManager {
    _tray_icon: TrayIcon,
    open_settings_id: MenuId,
    toggle_edit_mode_id: MenuId,
    _display_mode_submenu: Submenu,
    windowed_item: CheckMenuItem,
    windowed_id: MenuId,
    borderless_item: CheckMenuItem,
    borderless_id: MenuId,
    fullscreen_item: CheckMenuItem,
    fullscreen_id: MenuId,
    reload_config_id: MenuId,
    quit_id: MenuId,
}

/// Generates a crisp 32x32 RGBA icon (dark slate rounded card with cyan/indigo dashboard grid glyph).
pub fn generate_tray_icon_rgba() -> Vec<u8> {
    let size = ICON_SIZE as usize;
    let mut rgba = vec![0u8; size * size * 4];

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;

            // Rounded outer mask (radius ~5px)
            let dx = if x < 5 {
                5 - x
            } else if x >= size - 5 {
                x - (size - 6)
            } else {
                0
            };
            let dy = if y < 5 {
                5 - y
            } else if y >= size - 5 {
                y - (size - 6)
            } else {
                0
            };

            if dx * dx + dy * dy > 28 {
                // Transparent outside corner
                continue;
            }

            let is_border = x == 1 || x == size - 2 || y == 1 || y == size - 2;
            let mut color: [u8; 4] = if is_border {
                [0x23, 0x2B, 0x3B, 0xFF]
            } else {
                [0x0D, 0x12, 0x1B, 0xFF]
            };

            // 2x2 dashboard bento glyph inside 7..25
            let in_top = (7..=14).contains(&y);
            let in_bot = (17..=24).contains(&y);
            let in_left = (7..=14).contains(&x);
            let in_right = (17..=24).contains(&x);

            if (in_top || in_bot) && (in_left || in_right) {
                color = if in_top && in_left {
                    // Cyan primary tile
                    [0x38, 0xBD, 0xF8, 0xFF]
                } else if in_top && in_right {
                    // Indigo secondary tile
                    [0x81, 0x8C, 0xF8, 0xFF]
                } else if in_bot && in_left {
                    // Emerald accent tile
                    [0x34, 0xD3, 0x99, 0xFF]
                } else {
                    // Bright cyan-white telemetry tile
                    [0x7D, 0xD3, 0xFC, 0xFF]
                };
            }

            rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }

    rgba
}

impl TrayManager {
    pub fn new() -> Result<Self, String> {
        let menu = Menu::new();
        let open_settings = MenuItem::new("Settings...", true, None);
        let toggle_edit_mode = MenuItem::new("Edit Widget Layout", true, None);

        let windowed_item = CheckMenuItem::new("Windowed", true, true, None);
        let borderless_item = CheckMenuItem::new("Borderless Window", true, false, None);
        let fullscreen_item = CheckMenuItem::new("Fullscreen", true, false, None);
        let display_mode_submenu = Submenu::with_items(
            "Display Mode",
            true,
            &[&windowed_item, &borderless_item, &fullscreen_item],
        )
        .map_err(|e| format!("Failed to create Display Mode submenu: {e}"))?;

        let reload_config = MenuItem::new("Reload Config", true, None);
        let separator = PredefinedMenuItem::separator();
        let quit = MenuItem::new("Quit", true, None);

        let open_settings_id = open_settings.id().clone();
        let toggle_edit_mode_id = toggle_edit_mode.id().clone();
        let windowed_id = windowed_item.id().clone();
        let borderless_id = borderless_item.id().clone();
        let fullscreen_id = fullscreen_item.id().clone();
        let reload_config_id = reload_config.id().clone();
        let quit_id = quit.id().clone();

        menu.append_items(&[
            &open_settings,
            &toggle_edit_mode,
            &display_mode_submenu,
            &reload_config,
            &separator,
            &quit,
        ])
        .map_err(|e| format!("Failed to populate tray menu: {e}"))?;

        let icon = Icon::from_rgba(generate_tray_icon_rgba(), ICON_SIZE, ICON_SIZE)
            .map_err(|e| format!("Failed to construct tray icon: {e}"))?;

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Xeneon Dashboard")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Failed to create tray icon: {e}"))?;

        Ok(Self {
            _tray_icon: tray_icon,
            open_settings_id,
            toggle_edit_mode_id,
            _display_mode_submenu: display_mode_submenu,
            windowed_item,
            windowed_id,
            borderless_item,
            borderless_id,
            fullscreen_item,
            fullscreen_id,
            reload_config_id,
            quit_id,
        })
    }

    pub fn update_display_mode(&self, mode: DisplayMode) {
        self.windowed_item
            .set_checked(mode == DisplayMode::Windowed);
        self.borderless_item
            .set_checked(mode == DisplayMode::Borderless);
        self.fullscreen_item
            .set_checked(mode == DisplayMode::Fullscreen);
    }

    pub fn poll_commands(&self) -> Vec<TrayCommand> {
        let mut cmds = Vec::new();

        for event in TrayIconEvent::receiver().try_iter() {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                cmds.push(TrayCommand::OpenSettings);
            }
        }

        for event in MenuEvent::receiver().try_iter() {
            if event.id == self.open_settings_id {
                cmds.push(TrayCommand::OpenSettings);
            } else if event.id == self.toggle_edit_mode_id {
                cmds.push(TrayCommand::ToggleEditMode);
            } else if event.id == self.windowed_id {
                cmds.push(TrayCommand::SetDisplayMode(DisplayMode::Windowed));
            } else if event.id == self.borderless_id {
                cmds.push(TrayCommand::SetDisplayMode(DisplayMode::Borderless));
            } else if event.id == self.fullscreen_id {
                cmds.push(TrayCommand::SetDisplayMode(DisplayMode::Fullscreen));
            } else if event.id == self.reload_config_id {
                cmds.push(TrayCommand::ReloadConfig);
            } else if event.id == self.quit_id {
                cmds.push(TrayCommand::Quit);
            }
        }

        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::generate_tray_icon_rgba;

    #[test]
    fn tray_icon_rgba_has_expected_byte_length_and_pixels() {
        let pixels = generate_tray_icon_rgba();
        assert_eq!(pixels.len(), 32 * 32 * 4);

        // Corner pixel should be transparent
        assert_eq!(pixels[3], 0);

        // Center-ish glyph pixel (x=10, y=10) should be cyan (#38BDF8)
        let idx = (10 * 32 + 10) * 4;
        assert_eq!(&pixels[idx..idx + 4], &[0x38, 0xBD, 0xF8, 0xFF]);
    }
}
