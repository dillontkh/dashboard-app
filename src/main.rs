#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_log;
mod config;
#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
mod screenshot;
mod theme;
mod types;
mod ui;
mod win;

use app::DashboardApp;

const MONTSERRAT_REGULAR: &[u8] = include_bytes!("../assets/fonts/Montserrat-Regular.ttf");
const MONTSERRAT_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Montserrat-Medium.ttf");
const MONTSERRAT_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Montserrat-SemiBold.ttf");
const MONTSERRAT_BOLD: &[u8] = include_bytes!("../assets/fonts/Montserrat-Bold.ttf");

/// Named-mutex single-instance guard. Must run before any config access:
/// a second instance loading the config first could race the first
/// instance's corrupt-file backup. Fails open (runs anyway) if the mutex
/// cannot be created; exits silently if another instance already owns it.
/// The handle is intentionally kept open (never closed) for the process lifetime.
fn acquire_single_instance() -> bool {
    use windows::Win32::Foundation::ERROR_ALREADY_EXISTS;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;
    // SAFETY: `w!(...)` produces a valid static NUL-terminated UTF-16 string and no
    // security descriptor is passed. `GetLastError` is sampled immediately after
    // `CreateMutexW`, and `handle` is kept unclosed so Windows holds the mutex
    // until process termination.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\XeneonDashboardSingleInstance")) {
            Ok(handle) => {
                let already_exists =
                    windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS;
                let _ = handle;
                !already_exists
            }
            Err(_) => true,
        }
    }
}

fn main() -> iced::Result {
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    let screenshot_dir = match screenshot::parse_screenshot_dir(std::env::args()) {
        Ok(dir) => dir,
        Err(err) => {
            app_log::log_line(&err);
            eprintln!("{err}");
            std::process::exit(2);
        }
    };
    #[cfg(not(any(debug_assertions, feature = "screenshot-harness")))]
    let screenshot_dir: Option<std::path::PathBuf> = None;

    if screenshot_dir.is_none() && !acquire_single_instance() {
        app_log::log_line("second instance detected; exiting");
        return Ok(());
    }

    let (cfg, config_path, startup_warning, saved_hash) = if let Some(ref dir) = screenshot_dir {
        (
            config::AppConfig::default(),
            dir.join("config.toml"),
            None,
            None,
        )
    } else {
        config::load_or_create_config()
    };

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    let screenshot_failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    let screenshot_failed_flag = std::sync::Arc::clone(&screenshot_failed);

    iced::daemon(
        DashboardApp::title,
        DashboardApp::update,
        DashboardApp::view,
    )
    .font(MONTSERRAT_REGULAR)
    .font(MONTSERRAT_MEDIUM)
    .font(MONTSERRAT_SEMIBOLD)
    .font(MONTSERRAT_BOLD)
    .default_font(theme::APP_FONT)
    .subscription(DashboardApp::subscription)
    .theme(DashboardApp::theme)
    .style(DashboardApp::program_appearance)
    .run_with(move || {
        #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
        if let Some(dir) = screenshot_dir {
            return DashboardApp::new_screenshot(cfg, config_path, dir, screenshot_failed_flag);
        }
        DashboardApp::new(cfg, config_path, startup_warning, saved_hash)
    })?;

    #[cfg(any(debug_assertions, feature = "screenshot-harness"))]
    if screenshot_failed.load(std::sync::atomic::Ordering::Acquire) {
        std::process::exit(1);
    }

    Ok(())
}
