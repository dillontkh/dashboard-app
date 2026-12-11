mod config;
mod types;

fn main() {
    let (_cfg, _path) = config::load_or_create_config();
    let _ = types::TelemetrySnapshot::default();
    println!("Scaffold ok");
}
