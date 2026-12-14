//! Shared COM apartment guards and string cleanup helpers.

use std::marker::PhantomData;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_core::PWSTR;

/// RAII guard for Multi-Threaded Apartment (MTA) initialization on worker threads.
///
/// `!Send` and `!Sync` because COM initialization is thread-affine and must be
/// uninitialized on the exact same thread that called `CoInitializeEx`.
#[derive(Debug)]
#[must_use]
pub struct ComGuard {
    should_uninit: bool,
    _not_send_sync: PhantomData<*const ()>,
}

impl ComGuard {
    pub fn new() -> Result<Self, String> {
        // SAFETY: `CoInitializeEx` with `None` reserved pointer and `COINIT_MULTITHREADED`
        // is safe on any thread; `should_uninit` records whether this call incremented the
        // thread's COM init count so `Drop` calls `CoUninitialize` symmetrically.
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            if hr.is_ok() {
                Ok(Self {
                    should_uninit: true,
                    _not_send_sync: PhantomData,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                    _not_send_sync: PhantomData,
                })
            } else {
                Err(format!("CoInitializeEx(MTA) failed: {hr:?}"))
            }
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balanced 1:1 with the `CoInitializeEx` call on this thread in `new()`.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// RAII guard for Single-Threaded Apartment (STA) initialization on UI/shell threads.
///
/// Used inline by `window_ctrl` (`ITaskbarList`) and `launcher` (`ShellExecuteW`).
#[derive(Debug)]
#[must_use]
pub(super) struct StaGuard {
    should_uninit: bool,
    _not_send_sync: PhantomData<*const ()>,
}

impl StaGuard {
    pub fn acquire() -> windows_core::Result<Self> {
        // SAFETY: Standard STA COM initialization on the current thread; pairs with
        // `CoUninitialize` in `Drop` only when `hr.is_ok()`.
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr.is_ok() {
                Ok(Self {
                    should_uninit: true,
                    _not_send_sync: PhantomData,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                    _not_send_sync: PhantomData,
                })
            } else {
                Err(windows_core::Error::from(hr))
            }
        }
    }
}

impl Drop for StaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balanced 1:1 with the `CoInitializeEx` call on this thread in `acquire()`.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Converts a COM-allocated `PWSTR` into an owned `String` and frees it with `CoTaskMemFree`.
///
/// # Safety
///
/// `pwstr` must be null or point to a valid NUL-terminated UTF-16 string allocated via the
/// COM task allocator (`CoTaskMemAlloc`).
pub(super) unsafe fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
    if pwstr.is_null() {
        return String::new();
    }
    // SAFETY: Caller guarantees `pwstr` is a valid CoTaskMem-allocated UTF-16 string;
    // it is read completely before being freed once below.
    unsafe {
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0.cast::<core::ffi::c_void>()));
        s
    }
}
