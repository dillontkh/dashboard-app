//! Windows HWND behavior overrides, DWM titlebar/backdrop styling, taskbar visibility, and Startup registry entry.

use super::com::StaGuard;
use crate::config::{DisplayMode, ThemeMode};
use crate::types::WindowStatus;
use raw_window_handle::RawWindowHandle;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetDeviceCaps, GetMonitorInfoW, LOGPIXELSX, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
    ReleaseDC,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::{ITaskbarList, ITaskbarList2, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GWLP_WNDPROC,
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    IsIconic, IsWindowVisible, MA_NOACTIVATE, MONITORINFOF_PRIMARY, SC_MINIMIZE, SIZE_MINIMIZED,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WINDOWPOS, WINEVENT_OUTOFCONTEXT,
    WM_MOUSEACTIVATE, WM_NCDESTROY, WM_SIZE, WM_SYSCOMMAND, WM_WINDOWPOSCHANGING, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::{BOOL, Interface, PCWSTR, w};

const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("XeneonDashboard");
const EMPTY_UTF16_NUL_BYTES: u32 = 2;

#[derive(Clone, Copy)]
struct SubclassEntry {
    orig_wndproc: isize,
    no_activate: bool,
    allow_minimize: bool,
    enforce_topmost: bool,
    taskbar_hidden: Option<bool>,
}

static WINDOW_HOOKS: OnceLock<Mutex<HashMap<isize, SubclassEntry>>> = OnceLock::new();
static DASHBOARD_HWND: AtomicIsize = AtomicIsize::new(0);
static DASHBOARD_MODE: AtomicU8 = AtomicU8::new(0);
static FOREGROUND_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);

fn mode_to_u8(mode: DisplayMode) -> u8 {
    match mode {
        DisplayMode::Windowed => 0,
        DisplayMode::Borderless => 1,
        DisplayMode::Fullscreen => 2,
    }
}

fn mode_from_u8(val: u8) -> DisplayMode {
    match val {
        1 => DisplayMode::Borderless,
        2 => DisplayMode::Fullscreen,
        _ => DisplayMode::Windowed,
    }
}

unsafe extern "system" fn foreground_event_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    fg_hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let raw_hwnd = DASHBOARD_HWND.load(Ordering::Acquire);
    if raw_hwnd == 0 {
        return;
    }
    let mode = mode_from_u8(DASHBOARD_MODE.load(Ordering::Acquire));
    if mode == DisplayMode::Windowed {
        return;
    }
    let dash_hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
    if !fg_hwnd.0.is_null() && is_desktop_shell_window(fg_hwnd) {
        maintain_hwnd_display_mode(dash_hwnd, mode);
    }
}

fn ensure_foreground_hook_installed() {
    if FOREGROUND_HOOK_INSTALLED.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: `foreground_event_hook` has the `WINEVENTPROC` signature and never unwinds.
    // `WINEVENT_OUTOFCONTEXT` delivers events to the calling UI message loop.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_event_hook),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if hook.is_invalid() {
        crate::app_log::log_line("SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed");
    } else {
        FOREGROUND_HOOK_INSTALLED.store(true, Ordering::Release);
    }
}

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

        if msg == WM_SYSCOMMAND
            && (wparam.0 as u32 & 0xFFF0) == SC_MINIMIZE
            && !entry.allow_minimize
        {
            return LRESULT(0);
        }

        if msg == WM_SIZE && wparam.0 as u32 == SIZE_MINIMIZED && !entry.allow_minimize {
            // SAFETY: `hwnd` is a valid subclassed window handle on the UI thread.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            return LRESULT(0);
        }

        // In true Fullscreen mode, keep the dashboard topmost so other windows cannot cover it.
        if msg == WM_WINDOWPOSCHANGING && entry.enforce_topmost && lparam.0 != 0 {
            // SAFETY: For `WM_WINDOWPOSCHANGING`, Windows passes a valid mutable `WINDOWPOS` pointer in `lparam`.
            unsafe {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_TOPMOST;
                wp.flags &= !SWP_NOZORDER;
            }
        }

        if msg == WM_NCDESTROY {
            if DASHBOARD_HWND.load(Ordering::Acquire) == hwnd_key {
                DASHBOARD_HWND.store(0, Ordering::Release);
            }
            if let Ok(mut map) = hooks_map().lock() {
                map.remove(&hwnd_key);
            }
        }

        if entry.orig_wndproc != 0 {
            // SAFETY: `orig_wndproc` is a valid function pointer returned by
            // `SetWindowLongPtrW(GWLP_WNDPROC)` for this window; chained exclusively via `CallWindowProcW`.
            let orig_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                unsafe { std::mem::transmute::<*const (), _>(entry.orig_wndproc as *const ()) };
            // SAFETY: `hwnd`, `msg`, `wparam`, and `lparam` match the incoming WndProc invocation.
            return unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) };
        }
    }

    // SAFETY: Fallback when window is no longer tracked or has no prior proc.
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
    // SAFETY: Windows DisplayConfig buffers are sized from `GetDisplayConfigBufferSizes` before querying.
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

pub(crate) fn compute_target_ex_style(
    current_ex_style: isize,
    hide_from_taskbar: bool,
    no_activate: bool,
) -> isize {
    let tool_flag = WS_EX_TOOLWINDOW.0 as isize;
    let app_flag = WS_EX_APPWINDOW.0 as isize;
    let no_act_flag = WS_EX_NOACTIVATE.0 as isize;

    if hide_from_taskbar {
        let mut s = (current_ex_style | tool_flag) & !app_flag;
        if no_activate {
            s |= no_act_flag;
        } else {
            s &= !no_act_flag;
        }
        s
    } else {
        (current_ex_style & !tool_flag & !no_act_flag) | app_flag
    }
}

pub(crate) fn should_refresh_taskbar_state(
    prev_taskbar_hidden: Option<bool>,
    hide_from_taskbar: bool,
    current_ex_style: isize,
    target_ex_style: isize,
) -> bool {
    let taskbar_mask = (WS_EX_TOOLWINDOW.0 | WS_EX_APPWINDOW.0) as isize;
    let ex_flag_changed = (current_ex_style & taskbar_mask) != (target_ex_style & taskbar_mask);
    let mode_transitioned = prev_taskbar_hidden != Some(hide_from_taskbar);
    ex_flag_changed || mode_transitioned
}

/// Toggles `WS_EX_TOOLWINDOW` / `WS_EX_APPWINDOW`, hides/re-shows, and updates `ITaskbarList`
/// when transitioning taskbar visibility—even if `winit::set_fullscreen` already rewrote
/// `GWL_EXSTYLE` beforehand.
fn apply_extended_styles(hwnd: HWND, hide_from_taskbar: bool, no_activate: bool) {
    let hwnd_key = hwnd.0 as isize;
    let prev_taskbar_hidden = hooks_map()
        .lock()
        .ok()
        .and_then(|map| map.get(&hwnd_key).and_then(|e| e.taskbar_hidden));

    // SAFETY: `hwnd` is a valid window handle owned by this thread.
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let updated = compute_target_ex_style(ex_style, hide_from_taskbar, no_activate);
        let refresh_taskbar =
            should_refresh_taskbar_state(prev_taskbar_hidden, hide_from_taskbar, ex_style, updated);

        let was_visible = IsWindowVisible(hwnd).as_bool();
        if refresh_taskbar && was_visible {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }

        if updated != ex_style || refresh_taskbar {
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
        }

        if refresh_taskbar && was_visible {
            let _ = ShowWindow(
                hwnd,
                if hide_from_taskbar {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_SHOW
                },
            );
        }

        if refresh_taskbar {
            let _ = set_taskbar_tab_visible(hwnd, !hide_from_taskbar);
            if !hide_from_taskbar {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            if let Ok(mut map) = hooks_map().lock() {
                if let Some(entry) = map.get_mut(&hwnd_key) {
                    entry.taskbar_hidden = Some(hide_from_taskbar);
                }
            }
        }
    }
}

fn set_taskbar_tab_visible(hwnd: HWND, visible: bool) -> windows::core::Result<()> {
    let _sta = StaGuard::acquire()?;
    // SAFETY: `StaGuard` guarantees COM STA is initialized for this scope and uninitialized on drop
    // even if `CoCreateInstance` or `HrInit` returns early via `?`.
    unsafe {
        let taskbar =
            CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        if visible {
            if let Ok(taskbar2) = taskbar.cast::<ITaskbarList2>() {
                let _ = taskbar2.MarkFullscreenWindow(hwnd, false);
            }
            taskbar.AddTab(hwnd)
        } else {
            taskbar.DeleteTab(hwnd)
        }
    }
}

fn apply_z_order(hwnd: HWND, keep_topmost: bool) {
    // SAFETY: `hwnd` is a live window handle; `SetWindowPos` runs synchronously on the UI thread.
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let is_topmost = (ex_style & WS_EX_TOPMOST.0 as isize) != 0;
        if keep_topmost == is_topmost {
            return;
        }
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

    // SAFETY: `GetWindowLongPtrW` reads the existing WNDPROC so it is recorded in `hooks_map()`
    // BEFORE `SetWindowLongPtrW` installs `dashboard_wndproc`, preventing any re-entrant message
    // during installation from missing its `orig_wndproc`. The entry is removed on `WM_NCDESTROY`.
    unsafe {
        let current_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current_proc == hook_ptr {
            return;
        }

        if let Ok(mut map) = hooks_map().lock() {
            map.insert(
                hwnd_key,
                SubclassEntry {
                    orig_wndproc: current_proc,
                    no_activate,
                    allow_minimize,
                    enforce_topmost,
                    taskbar_hidden: None,
                },
            );
        }

        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_ptr);
        if prev == 0 {
            if let Ok(mut map) = hooks_map().lock() {
                map.remove(&hwnd_key);
            }
        } else if prev != current_proc {
            if let Ok(mut map) = hooks_map().lock() {
                if let Some(entry) = map.get_mut(&hwnd_key) {
                    entry.orig_wndproc = prev;
                }
            }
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

    // SAFETY: `hwnd` is valid; `MONITORINFOEXW::monitorInfo.cbSize` is initialized to struct size.
    let (is_secondary_monitor, gdi_device) = unsafe {
        let hmonitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

        if GetMonitorInfoW(
            hmonitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        )
        .as_bool()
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

    DASHBOARD_HWND.store(hwnd.0 as isize, Ordering::Release);
    DASHBOARD_MODE.store(mode_to_u8(mode), Ordering::Release);
    ensure_foreground_hook_installed();

    // Sync subclass BEFORE applying z-order so WM_WINDOWPOSCHANGING sees the updated flag.
    sync_subclass(
        hwnd,
        no_activate_enabled,
        allow_minimize,
        is_true_fullscreen,
    );
    apply_extended_styles(hwnd, is_borderless_or_full, no_activate_enabled);
    apply_z_order(hwnd, is_true_fullscreen);

    WindowStatus {
        display_mode: mode,
        is_secondary_monitor,
        no_activate_enabled,
        monitor_name,
    }
}

fn is_desktop_shell_window(hwnd: HWND) -> bool {
    const WORKER_W: PCWSTR = w!("WorkerW");
    const PROGMAN: PCWSTR = w!("Progman");
    if hwnd.0.is_null() {
        return false;
    }
    let mut class_buf = [0u16; 64];
    // SAFETY: `GetClassNameW` writes at most `class_buf.len()` UTF-16 code units and returns
    // the count written (excluding NUL). `WORKER_W` and `PROGMAN` are static NUL-terminated constants.
    unsafe {
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len <= 0 {
            return false;
        }
        let slice = &class_buf[..len as usize];
        slice == WORKER_W.as_wide() || slice == PROGMAN.as_wide()
    }
}

fn maintain_hwnd_display_mode(hwnd: HWND, mode: DisplayMode) {
    if mode == DisplayMode::Windowed {
        return;
    }

    // SAFETY: `hwnd` is a live window handle tracked by `DASHBOARD_HWND`.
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
        if is_desktop_shell_window(fg) {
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

/// Keeps Borderless Window / Fullscreen visible on `Win + D` and enforces `HWND_TOPMOST` in Fullscreen mode.
pub fn maintain_display_mode(raw_handle: RawWindowHandle, mode: DisplayMode) {
    let Some(hwnd) = hwnd_from_raw(raw_handle) else {
        return;
    };
    maintain_hwnd_display_mode(hwnd, mode);
}

/// Applies `DWMWA_USE_IMMERSIVE_DARK_MODE` to `hwnd`.
///
/// Pre-19041 Windows 10 builds return `E_INVALIDARG` for attribute `20`, which is harmlessly ignored.
fn apply_immersive_dark_mode(hwnd: HWND, mode: ThemeMode) {
    let dark_mode = BOOL::from(mode == ThemeMode::Dark);
    // SAFETY: `dark_mode` is a live stack `BOOL` matching `DWMWA_USE_IMMERSIVE_DARK_MODE`'s 4-byte size.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&dark_mode).cast::<core::ffi::c_void>(),
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// Configures the window for the "frosted glass" look: the window itself stays
/// fully transparent (winit's DWM blur-behind empty region enables per-pixel
/// alpha without blur), gaps paint nothing, and widget cards are translucent in
/// the UI layer. No DWM blur/backdrop is used — the desktop shows through
/// sharply. This function just ensures no backdrop material is active and keeps
/// the titlebar in sync with the theme.
pub fn set_frosted_glass(raw_handle: RawWindowHandle, enabled: bool, mode: ThemeMode) {
    let Some(hwnd) = hwnd_from_raw(raw_handle) else {
        return;
    };

    // SAFETY: `hwnd` is valid on this UI thread and `none` outlives `DwmSetWindowAttribute`.
    unsafe {
        // No blur, no system backdrop — pure per-pixel transparency.
        let none = DWMSBT_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            std::ptr::from_ref(&none).cast(),
            std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        );
    }
    if enabled {
        apply_immersive_dark_mode(hwnd, mode);
    }
}

/// Syncs the Settings window's native Windows titlebar with Dark or Light mode
/// and forces a non-client frame repaint so changes apply immediately.
pub fn sync_settings_titlebar(raw_handle: RawWindowHandle, mode: ThemeMode) {
    let Some(hwnd) = hwnd_from_raw(raw_handle) else {
        return;
    };

    apply_immersive_dark_mode(hwnd, mode);
    // SAFETY: `hwnd` belongs to the Settings window on the UI thread.
    unsafe {
        if let Err(err) = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) {
            crate::app_log::log_line(&format!(
                "sync_settings_titlebar SetWindowPos failed: {err}"
            ));
        }
    }
}

/// Computes a centered logical `(x, y)` position on the primary Windows monitor
/// for a window of logical `width x height`.
pub fn primary_monitor_centered_position(width: f32, height: f32) -> Option<(f32, f32)> {
    // SAFETY: Queries read-only primary monitor work area and screen DPI, releasing `hdc` if non-null.
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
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

pub fn is_startup_enabled() -> bool {
    // SAFETY: Opens HKCU Run read-only and always closes `hkey` before returning.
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

        status == ERROR_SUCCESS && data_type == REG_SZ && data_len > EMPTY_UTF16_NUL_BYTES
    }
}

pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to resolve current executable path: {e}"))?;
        let quoted = format!("\"{}\"", exe_path.display());
        let byte_slice: Vec<u8> = quoted
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();

        // SAFETY: Opens/creates HKCU Run and writes a NUL-terminated UTF-16 `REG_SZ` byte slice,
        // closing `hkey` immediately afterwards.
        unsafe {
            let mut hkey = HKEY::default();
            let create_status = RegCreateKeyW(HKEY_CURRENT_USER, RUN_SUBKEY, &mut hkey);
            if create_status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to open/create Run registry key: {create_status:?}"
                ));
            }

            let set_status =
                RegSetValueExW(hkey, RUN_VALUE_NAME, Some(0), REG_SZ, Some(&byte_slice));
            let _ = RegCloseKey(hkey);

            if set_status != ERROR_SUCCESS {
                return Err(format!(
                    "Failed to write startup registry value: {set_status:?}"
                ));
            }
        }
        Ok(())
    } else {
        // SAFETY: Opens HKCU Run with `KEY_SET_VALUE`, deletes our value if present, and closes `hkey`.
        unsafe {
            let mut hkey = HKEY::default();
            let open_status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                RUN_SUBKEY,
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            );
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
                Err(format!(
                    "Failed to remove startup registry value: {del_status:?}"
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
    };

    #[test]
    fn compute_target_ex_style_toggles_taskbar_and_noactivate_flags() {
        let app = WS_EX_APPWINDOW.0 as isize;
        let tool = WS_EX_TOOLWINDOW.0 as isize;
        let no_act = WS_EX_NOACTIVATE.0 as isize;

        let borderless_secondary = compute_target_ex_style(app, true, true);
        assert_ne!(borderless_secondary & tool, 0);
        assert_eq!(borderless_secondary & app, 0);
        assert_ne!(borderless_secondary & no_act, 0);

        let borderless_primary = compute_target_ex_style(borderless_secondary, true, false);
        assert_ne!(borderless_primary & tool, 0);
        assert_eq!(borderless_primary & app, 0);
        assert_eq!(borderless_primary & no_act, 0);

        let restored = compute_target_ex_style(borderless_secondary, false, false);
        assert_eq!(restored & tool, 0);
        assert_ne!(restored & app, 0);
        assert_eq!(restored & no_act, 0);
    }

    #[test]
    fn should_refresh_taskbar_detects_fullscreen_to_windowed_even_after_winit_style_reset() {
        let app = WS_EX_APPWINDOW.0 as isize;
        // Simulate winit::set_fullscreen(None) having already written WS_EX_APPWINDOW
        // before sync_window_behavior runs while returning from Fullscreen (prev = Some(true)).
        let target = compute_target_ex_style(app, false, false);
        assert_eq!(target, app);
        assert!(should_refresh_taskbar_state(Some(true), false, app, target));

        // Once Windowed is already synced (prev = Some(false)) and style matches, no churn.
        assert!(!should_refresh_taskbar_state(
            Some(false),
            false,
            app,
            target
        ));
    }

    struct TempHwnd(HWND);
    impl Drop for TempHwnd {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a test window created on this thread and destroyed at most once here.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn real_hwnd_fullscreen_to_windowed_restores_taskbar_state_and_ex_styles() {
        // SAFETY: Standard Win32 `STATIC` class window created and destroyed cleanly on this test thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("STATIC"),
                w!("XeneonTaskbarStateTest"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .expect("should create hidden test window")
        };
        let _guard = TempHwnd(hwnd);
        let hwnd_key = hwnd.0 as isize;

        let tool = WS_EX_TOOLWINDOW.0 as isize;
        let app = WS_EX_APPWINDOW.0 as isize;
        let no_act = WS_EX_NOACTIVATE.0 as isize;

        // 1. Initial Windowed sync
        sync_subclass(hwnd, false, true, false);
        apply_extended_styles(hwnd, false, false);
        // SAFETY: `hwnd` is alive for the duration of `_guard`.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_ne!(ex & app, 0);
            assert_eq!(ex & tool, 0);
        }
        assert_eq!(
            hooks_map()
                .lock()
                .unwrap()
                .get(&hwnd_key)
                .unwrap()
                .taskbar_hidden,
            Some(false)
        );

        // 2. Enter Fullscreen on secondary monitor
        sync_subclass(hwnd, true, false, true);
        apply_extended_styles(hwnd, true, true);
        // SAFETY: `hwnd` is alive for the duration of `_guard`.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_eq!(ex & app, 0);
            assert_ne!(ex & tool, 0);
            assert_ne!(ex & no_act, 0);
        }
        assert_eq!(
            hooks_map()
                .lock()
                .unwrap()
                .get(&hwnd_key)
                .unwrap()
                .taskbar_hidden,
            Some(true)
        );

        // 3. Simulate winit::set_fullscreen(None) resetting GWL_EXSTYLE to WS_EX_APPWINDOW
        // before sync_window_behavior runs!
        // SAFETY: `hwnd` is alive for the duration of `_guard`.
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (current & !tool) | app);
        }

        // 4. Return to Windowed: must still detect transition and restore taskbar_hidden = Some(false)
        sync_subclass(hwnd, false, true, false);
        apply_extended_styles(hwnd, false, false);
        // SAFETY: `hwnd` is alive for the duration of `_guard`.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_ne!(ex & app, 0);
            assert_eq!(ex & tool, 0);
            assert_eq!(ex & no_act, 0);
        }
        assert_eq!(
            hooks_map()
                .lock()
                .unwrap()
                .get(&hwnd_key)
                .unwrap()
                .taskbar_hidden,
            Some(false)
        );

        // Also check COM ITaskbarList AddTab / DeleteTab works on this HWND
        assert!(set_taskbar_tab_visible(hwnd, false).is_ok());
        assert!(set_taskbar_tab_visible(hwnd, true).is_ok());
    }
}
