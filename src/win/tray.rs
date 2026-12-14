//! Windows system tray icon and context menu integration.

use crate::config::DisplayMode;
use crate::types::TrayCommand;
use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_SIZE: u32 = 32;
/// Squared corner-distance threshold (~5.3px circle radius) for anti-aliased rounded 32x32 card corners.
const CORNER_MASK_RADIUS_SQ: usize = 28;

struct TrayIds {
    open_settings_id: MenuId,
    toggle_edit_mode_id: MenuId,
    windowed_id: MenuId,
    borderless_id: MenuId,
    fullscreen_id: MenuId,
    reload_config_id: MenuId,
    quit_id: MenuId,
}

pub struct TrayManager {
    _tray_icon: TrayIcon,
    _display_mode_submenu: Submenu,
    windowed_item: CheckMenuItem,
    borderless_item: CheckMenuItem,
    fullscreen_item: CheckMenuItem,
    queue: Arc<Mutex<VecDeque<TrayCommand>>>,
    notify: Arc<Notify>,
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

            if dx * dx + dy * dy > CORNER_MASK_RADIUS_SQ {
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

        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let notify = Arc::new(Notify::new());

        let ids = Arc::new(TrayIds {
            open_settings_id: open_settings.id().clone(),
            toggle_edit_mode_id: toggle_edit_mode.id().clone(),
            windowed_id: windowed_item.id().clone(),
            borderless_id: borderless_item.id().clone(),
            fullscreen_id: fullscreen_item.id().clone(),
            reload_config_id: reload_config.id().clone(),
            quit_id: quit.id().clone(),
        });

        {
            let tray_queue = Arc::clone(&queue);
            let tray_notify = Arc::clone(&notify);
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } = event
                {
                    if let Ok(mut guard) = tray_queue.lock() {
                        guard.push_back(TrayCommand::OpenSettings);
                    }
                    tray_notify.notify_one();
                }
            }));
        }

        {
            let menu_queue = Arc::clone(&queue);
            let menu_notify = Arc::clone(&notify);
            let menu_ids = Arc::clone(&ids);
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let cmd = if event.id == menu_ids.open_settings_id {
                    Some(TrayCommand::OpenSettings)
                } else if event.id == menu_ids.toggle_edit_mode_id {
                    Some(TrayCommand::ToggleEditMode)
                } else if event.id == menu_ids.windowed_id {
                    Some(TrayCommand::SetDisplayMode(DisplayMode::Windowed))
                } else if event.id == menu_ids.borderless_id {
                    Some(TrayCommand::SetDisplayMode(DisplayMode::Borderless))
                } else if event.id == menu_ids.fullscreen_id {
                    Some(TrayCommand::SetDisplayMode(DisplayMode::Fullscreen))
                } else if event.id == menu_ids.reload_config_id {
                    Some(TrayCommand::ReloadConfig)
                } else if event.id == menu_ids.quit_id {
                    Some(TrayCommand::Quit)
                } else {
                    None
                };

                if let Some(cmd) = cmd {
                    if let Ok(mut guard) = menu_queue.lock() {
                        guard.push_back(cmd);
                    }
                    menu_notify.notify_one();
                }
            }));
        }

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
            _display_mode_submenu: display_mode_submenu,
            windowed_item,
            borderless_item,
            fullscreen_item,
            queue,
            notify,
        })
    }

    pub fn notifier(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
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
        let mut guard = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.drain(..).collect()
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        MenuEvent::set_event_handler(None::<fn(MenuEvent)>);
    }
}

impl fmt::Debug for TrayManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrayManager").finish_non_exhaustive()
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
