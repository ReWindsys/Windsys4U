#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn configure_webview2_env(is_deploying: bool) {
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        let dir = wshub_lib::resolve_webview_data_dir(is_deploying);
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir);
    }
    if is_deploying && std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--no-sandbox --disable-gpu",
        );
    }
}

fn main() {
    if wshub_lib::print_cli_info_if_requested() {
        return;
    }
    let is_deploying = wshub_lib::is_deploying_mode();
    if !is_deploying {
        configure_webview2_env(false);
    }
    wshub_lib::run();
}
