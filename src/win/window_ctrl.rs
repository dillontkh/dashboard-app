use crate::config::DisplayMode;
use crate::types::WindowStatus;
use raw_window_handle::RawWindowHandle;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, RPC_E_CHANGED_MODE,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetDeviceCaps, GetMonitorInfoW, LOGPIXELSX, MONITOR_DEFAULTTOPRIMARY,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
    ReleaseDC,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWL_EXSTYLE, GWLP_WNDPROC, GetClassNameW,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    IsIconic, IsWindowVisible, MA_NOACTIVATE, MONITORINFOF_PRIMARY, SC_MINIMIZE, SIZE_MINIMIZED,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WINDOWPOS, WM_MOUSEACTIVATE,
    WM_NCDESTROY, WM_SIZE, WM_SYSCOMMAND, WM_WINDOWPOSCHANGING, WNDPROC, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{PCWSTR, w};

const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("XeneonDashboard");

#[derive(Clone, Copy)]
struct SubclassEntry {
    orig_wndproc: isize,
    no_activate: bool,
    allow_minimize: bool,
    enforce_topmost: bool,
}

static WINDOW_HOOKS: OnceLock<Mutex<HashMap<isize, SubclassEntry>>> = OnceLock::new();

fn hooks_map() -> &'static Mutex<HashMap<isize, SubclassEntry>> {
    WINDOW_HOOKS.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe extern "system" fn dashboard_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hwnd_key = hwnd.0 as isize;
    let entry = {
        let guard = hooks_map().lock().ok();
        guard.and_then(|map| map.get(&hwnd_key).copied())
    };

    if let Some(entry) = entry {
        if msg == WM_MOUSEACTIVATE && entry.no_activate {
            return LRESULT(MA_NOACTIVATE as isize);
        }

        if msg == WM_SYSCOMMAND && (wparam.0 as u32 & 0xFFF0) == SC_MINIMIZE && !entry.allow_minimize
        {
            return LRESULT(0);
        }

        if msg == WM_SIZE && wparam.0 as u32 == SIZE_MINIMIZED && !entry.allow_minimize {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            return LRESULT(0);
        }

        // In true Fullscreen mode, keep the dashboard topmost so other windows cannot cover it.
        if msg == WM_WINDOWPOSCHANGING && entry.enforce_topmost && lparam.0 != 0 {
            unsafe {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_TOPMOST;
                wp.flags &= !SWP_NOZORDER;
            }
        }

        if msg == WM_NCDESTROY {
            if let Ok(mut map) = hooks_map().lock() {
                map.remove(&hwnd_key);
            }
        }

        if entry.orig_wndproc != 0 {
            let orig_proc: WNDPROC = unsafe { std::mem::transmute(entry.orig_wndproc) };
            return unsafe { CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam) };
        }
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn hwnd_from_raw(raw_handle: RawWindowHandle) -> Option<HWND> {
    match raw_handle {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

fn utf16_slice_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

/// Resolves the friendly monitor model name (e.g. `"XENEON EDGE"`) from Windows DisplayConfig,
/// falling back to a readable `"Display N"` string if unavailable.
fn resolve_friendly_monitor_name(gdi_device: &str) -> String {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            == ERROR_SUCCESS
            && path_count > 0
        {
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            ) == ERROR_SUCCESS
            {
                for path in &paths[..path_count as usize] {
                    let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                    source_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                    source_name.header.size =
                        std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
                    source_name.header.adapterId = path.sourceInfo.adapterId;
                    source_name.header.id = path.sourceInfo.id;

                    if DisplayConfigGetDeviceInfo(&mut source_name.header) != 0 {
                        continue;
                    }
                    let src_gdi = utf16_slice_to_string(&source_name.viewGdiDeviceName);
                    if !src_gdi.eq_ignore_ascii_case(gdi_device) {
                        continue;
                    }

                    let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                    target_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                    target_name.header.size =
                        std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
                    target_name.header.adapterId = path.targetInfo.adapterId;
                    target_name.header.id = path.targetInfo.id;

                    if DisplayConfigGetDeviceInfo(&mut target_name.header) == 0 {
                        let friendly =
                            utf16_slice_to_string(&target_name.monitorFriendlyDeviceName);
                        if !friendly.trim().is_empty() {
                            return friendly.trim().to_string();
                        }
                    }
                }
            }
        }
    }

    if let Some(num) = gdi_device.strip_prefix("\\\\.\\DISPLAY") {
        format!("Display {num}")
    } else if gdi_device.trim().is_empty() {
        String::from("Unknown Display")
    } else {
        gdi_device.to_string()
    }
}

/// Toggles `WS_EX_TOOLWINDOW` / `WS_EX_APPWINDOW` and hides/re-shows when transitioning so
/// Windows Explorer reliably removes or restores the taskbar button.
fn apply_extended_styles(hwnd: HWND, hide_from_taskbar: bool, no_activate: bool) {
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let tool_flag = WS_EX_TOOLWINDOW.0 as isize;
        let app_flag = WS_EX_APPWINDOW.0 as isize;
        let no_act_flag = WS_EX_NOACTIVATE.0 as isize;

        let updated = if hide_from_taskbar {
            let mut s = (ex_style | tool_flag) & !app_flag;
            if no_activate {
                s |= no_act_flag;
            } else {
                s &= !no_act_flag;
            }
            s
        } else {
            (ex_style & !tool_flag & !no_act_flag) | app_flag
        };

        let taskbar_flag_changed = (ex_style & (tool_flag | app_flag))
            != (updated & (tool_flag | app_flag));

        if updated != ex_style {
            let was_visible = IsWindowVisible(hwnd).as_bool();
            if taskbar_flag_changed && was_visible {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }

            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            if taskbar_flag_changed && was_visible {
                let _ = ShowWindow(
                    hwnd,
                    if hide_from_taskbar {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_SHOW
                    },
                );
            }
        }

        if taskbar_flag_changed {
            set_taskbar_tab_visible(hwnd, !hide_from_taskbar);
        }
    }
}

fn set_taskbar_tab_visible(hwnd: HWND, visible: bool) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        if hr.is_ok() || hr == RPC_E_CHANGED_MODE {
            if let Ok(taskbar) =
                CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            {
                if taskbar.HrInit().is_ok() {
                    if visible {
                        let _ = taskbar.AddTab(hwnd);
                    } else {
                        let _ = taskbar.DeleteTab(hwnd);
                    }
                }
            }
        }
        if should_uninit {
            CoUninitialize();
        }
    }
}

fn apply_z_order(hwnd: HWND, keep_topmost: bool) {
    unsafe {
        let insert_after = if keep_topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn sync_subclass(hwnd: HWND, no_activate: bool, allow_minimize: bool, enforce_topmost: bool) {
    let hwnd_key = hwnd.0 as isize;
    let hook_ptr = dashboard_wndproc as *const () as isize;

    let already_hooked = {
        if let Ok(mut map) = hooks_map().lock() {
            if let Some(entry) = map.get_mut(&hwnd_key) {
                entry.no_activate = no_activate;
                entry.allow_minimize = allow_minimize;
                entry.enforce_topmost = enforce_topmost;
                true
            } else {
                false
            }
        } else {
            return;
        }
    };

    if already_hooked {
        return;
    }

    unsafe {
        let current_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current_proc == hook_ptr {
            return;
        }

        let orig_wndproc = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_ptr);
        if let Ok(mut map) = hooks_map().lock() {
            map.insert(
                hwnd_key,
                SubclassEntry {
                    orig_wndproc,
                    no_activate,
                    allow_minimize,
                    enforce_topmost,
                },
            );
        }
    }
}

/// Synchronizes taskbar visibility, `Win + D` protection, topmost enforcement,
/// friendly monitor name, and `WS_EX_NOACTIVATE` for the selected `DisplayMode`.
pub fn sync_window_behavior(raw_handle: RawWindowHandle, mode: DisplayMode) -> WindowStatus {
    let Some(hwnd) = hwnd_from_raw(raw_handle) else {
        return WindowStatus {
            display_mode: mode,
            ..WindowStatus::default()
        };
    };

    let (is_secondary_monitor, gdi_device) = unsafe {
        let hmonitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

        if GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool()
        {
            let is_secondary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) == 0;
            let name = utf16_slice_to_string(&info.szDevice);
            (is_secondary, name)
        } else {
            (false, String::new())
        }
    };

    let monitor_name = resolve_friendly_monitor_name(&gdi_device);
    let is_borderless_or_full = mode != DisplayMode::Windowed;
    let is_true_fullscreen = mode == DisplayMode::Fullscreen;
    let no_activate_enabled = is_borderless_or_full && is_secondary_monitor;
    let allow_minimize = mode == DisplayMode::Windowed;

    // Sync subclass BEFORE applying z-order so WM_WINDOWPOSCHANGING sees the updated flag.
    sync_subclass(hwnd, no_activate_enabled, allow_minimize, is_true_fullscreen);
    apply_extended_styles(hwnd, is_borderless_or_full, no_activate_enabled);
    apply_z_order(hwnd, is_true_fullscreen);

    WindowStatus {
        display_mode: mode,
        is_secondary_monitor,
        no_activate_enabled,
        monitor_name,
    }
}

/// Keeps Borderless Window / Fullscreen visible on `Win + D` and enforces `HWND_TOPMOST` in Fullscreen mode.
pub fn maintain_display_mode(raw_handle: RawWindowHandle, mode: DisplayMode) {
    if mode == DisplayMode::Windowed {
        return;
    }
    let Some(hwnd) = hwnd_from_raw(raw_handle) else {
        return;
    };

    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        if mode == DisplayMode::Fullscreen {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            return;
        }

        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            let mut class_buf = [0u16; 64];
            let len = GetClassNameW(fg, &mut class_buf);
            if len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
                if class_name == "WorkerW" || class_name == "Progman" {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
}

/// Computes a centered logical `(x, y)` position on the primary Windows monitor
/// for a window of logical `width x height`.
pub fn primary_monitor_centered_position(width: f32, height: f32) -> Option<(f32, f32)> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return None;
        }

        let hdc = GetDC(None);
        let dpi = if !hdc.0.is_null() {
            let d = GetDeviceCaps(Some(hdc), LOGPIXELSX);
            let _ = ReleaseDC(None, hdc);
            d
        } else {
            96
        };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

        let work = info.rcWork;
        let work_x = work.left as f32 / scale;
        let work_y = work.top as f32 / scale;
        let work_w = (work.right - work.left) as f32 / scale;
        let work_h = (work.bottom - work.top) as f32 / scale;

        let x = work_x + ((work_w - width) * 0.5).max(0.0);
        let y = work_y + ((work_h - height) * 0.5).max(0.0);
        Some((x, y))
    }
}

#[allow(dead_code)]
pub fn get_window_rect(raw_handle: RawWindowHandle) -> Option<(i32, i32, f32, f32)> {
    let hwnd = hwnd_from_raw(raw_handle)?;
    let mut rect = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let width = (rect.right - rect.left).max(0) as f32;
            let height = (rect.bottom - rect.top).max(0) as f32;
            Some((rect.left, rect.top, width, height))
        } else {
            None
        }
    }
}

pub fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }

        let mut data_type = REG_VALUE_TYPE::default();
        let mut data_len = 0u32;
        let status = RegQueryValueExW(
            hkey,
            RUN_VALUE_NAME,
            None,
            Some(&mut data_type),
            None,
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);

        status == ERROR_SUCCESS && data_len > 2
    }
}

pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    unsafe {
        if enabled {
            let exe_path = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve current executable path: {e}"))?;
            let quoted = format!("\"{}\"", exe_path.display());
            let mut wide: Vec<u16> = quoted.encode_utf16().collect();
            wide.push(0);
            let byte_slice = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * std::mem::size_of::<u16>(),
            );

            let mut hkey = HKEY::default();
            let create_status = RegCreateKeyW(HKEY_CURRENT_USER, RUN_SUBKEY, &mut hkey);
            if create_status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to open/create Run registry key: {create_status:?}"
                ));
            }

            let set_status = RegSetValueExW(hkey, RUN_VALUE_NAME, Some(0), REG_SZ, Some(byte_slice));
            let _ = RegCloseKey(hkey);

            if set_status != ERROR_SUCCESS {
                return Err(format!("Failed to write startup registry value: {set_status:?}"));
            }
            Ok(())
        } else {
            let mut hkey = HKEY::default();
            let open_status =
                RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_SET_VALUE, &mut hkey);
            if open_status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if open_status != ERROR_SUCCESS {
                return Err(format!("Failed to open Run registry key: {open_status:?}"));
            }

            let del_status = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            let _ = RegCloseKey(hkey);

            if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!("Failed to remove startup registry value: {del_status:?}"))
            }
        }
    }
}
