#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod theme;
mod types;
mod ui;
mod win;

use app::DashboardApp;

const MONTSERRAT_REGULAR: &[u8] = include_bytes!("../assets/fonts/Montserrat-Regular.ttf");
const MONTSERRAT_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Montserrat-Medium.ttf");
const MONTSERRAT_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Montserrat-SemiBold.ttf");
const MONTSERRAT_BOLD: &[u8] = include_bytes!("../assets/fonts/Montserrat-Bold.ttf");

fn main() -> iced::Result {
    let (cfg, config_path) = config::load_or_create_config();

    iced::daemon(DashboardApp::title, DashboardApp::update, DashboardApp::view)
        .font(MONTSERRAT_REGULAR)
        .font(MONTSERRAT_MEDIUM)
        .font(MONTSERRAT_SEMIBOLD)
        .font(MONTSERRAT_BOLD)
        .default_font(theme::APP_FONT)
        .subscription(DashboardApp::subscription)
        .theme(DashboardApp::theme)
        .style(DashboardApp::program_appearance)
        .run_with(move || DashboardApp::new(cfg, config_path))
}
