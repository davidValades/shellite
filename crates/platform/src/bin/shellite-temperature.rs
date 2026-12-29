//! Dedicated service entry point. Never run the shell at service privilege.
#![windows_subsystem = "windows"]
fn main() {
    if smooth_platform::thermal_service::dispatch().is_err() {
        std::process::exit(1);
    }
}
