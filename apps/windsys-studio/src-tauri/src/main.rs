#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--elevated-build") {
        let code = windsys_studio_lib::run_elevated_worker_entry();
        std::process::exit(code);
    }
    windsys_studio_lib::run()
}
