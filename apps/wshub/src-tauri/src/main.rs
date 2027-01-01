#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn configure_webview2_env() {
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        let dir = wshub_lib::resolve_webview_data_dir(false);
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir);
    }
}

fn main() {
    if wshub_lib::print_cli_info_if_requested() {
        return;
    }
    if !wshub_lib::is_deploying_mode() {
        configure_webview2_env();
    }
    wshub_lib::run();
}
