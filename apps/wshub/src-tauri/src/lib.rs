#[cfg(windows)]
mod native_about;
#[cfg(windows)]
mod native_deploy;
mod sysinfo;

use std::io::Write;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{collect_system_info, has_webview2_runtime, read_windsys_ini, SystemInfo, WindsysIni};
use tauri::{WebviewUrl, WebviewWindowBuilder};

const DEPLOY_LOG_PATH: &str = r"C:\Windows\Temp\WSHub_deploy.log";

pub fn is_deploying_mode() -> bool {
    std::env::args().any(|a| {
        a.eq_ignore_ascii_case("deploying")
            || a.eq_ignore_ascii_case("-deploying")
            || a.eq_ignore_ascii_case("--deploying")
    })
}

pub fn is_native_about_forced() -> bool {
    std::env::args().any(|a| {
        a.eq_ignore_ascii_case("--native-about") || a.eq_ignore_ascii_case("-native-about")
    })
}

pub fn should_use_native_about(forced: bool, has_webview2: bool) -> bool {
    forced || !has_webview2
}

pub fn resolve_webview_data_dir(is_deploying: bool) -> PathBuf {
    let candidates: Vec<PathBuf> = if is_deploying {
        let win_temp = std::env::var_os("WINDIR")
            .or_else(|| std::env::var_os("SystemRoot"))
            .map(|r| PathBuf::from(r).join("Temp").join("WSHub_WebView2_Deploy"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2_Deploy"));
        let prog_data = std::env::var_os("ProgramData")
            .map(|p| PathBuf::from(p).join("Windsys").join("WSHub_WebView2_Deploy"))
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\Windsys\WSHub_WebView2_Deploy"));
        vec![win_temp, prog_data]
    } else {
        let user_temp = std::env::var_os("TEMP")
            .or_else(|| std::env::var_os("TMP"))
            .map(|p| PathBuf::from(p).join("WSHub_WebView2"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2"));
        vec![user_temp, PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2")]
    };
    for dir in &candidates {
        if std::fs::create_dir_all(dir).is_ok() {
            return dir.clone();
        }
    }
    candidates[0].clone()
}

pub fn deploy_log(msg: &str) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let log_path = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(|r| PathBuf::from(r).join("Temp").join("WSHub_deploy.log"))
        .unwrap_or_else(|| PathBuf::from(DEPLOY_LOG_PATH));
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

#[tauri::command]
fn get_windsys_ini() -> Option<WindsysIni> {
    read_windsys_ini()
}

#[tauri::command]
async fn get_system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(collect_system_info)
        .await
        .map_err(|e| format!("Failed collecting system info: {e}"))
}

fn validate_external_https_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err("Only https:// URLs are permitted.".into());
    }
    if trimmed.len() <= "https://".len()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
    {
        return Err("Invalid characters in URL.".into());
    }
    Ok(trimmed.to_string())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let trimmed = validate_external_https_url(&url)?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = format!("{trimmed}\0").encode_utf16().collect();
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOW,
        );
    }
    Ok(())
}

pub fn print_cli_info_if_requested() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--version") || a.eq_ignore_ascii_case("-v"))
    {
        println!("WSHub {}", env!("CARGO_PKG_VERSION"));
        return true;
    }
    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--info") || a.eq_ignore_ascii_case("--json"))
    {
        let payload = serde_json::json!({
            "name": "WSHub",
            "version": env!("CARGO_PKG_VERSION"),
            "windsysIni": read_windsys_ini(),
            "systemInfo": collect_system_info()
        });
        println!("{}", payload);
        return true;
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if is_deploying_mode() {
        deploy_log(&format!(
            "Starting WSHub v{} in -deploying mode (bypassing WebView2/COM via native Win32/GDI+)",
            env!("CARGO_PKG_VERSION")
        ));
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            deploy_log(&format!("PANIC: {info}"));
            prev_hook(info);
        }));
        #[cfg(windows)]
        native_deploy::run_native_deploy_ui();
        return;
    }

    if should_use_native_about(is_native_about_forced(), has_webview2_runtime()) {
        #[cfg(windows)]
        native_about::run_native_about_ui();
        return;
    }

    let udf_dir = resolve_webview_data_dir(false);
    let builder_res = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_windsys_ini,
            get_system_info,
            open_url
        ])
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("关于系统")
                .inner_size(900.0, 500.0)
                .decorations(false)
                .resizable(false)
                .maximizable(false)
                .center()
                .visible(true)
                .data_directory(udf_dir.clone())
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!());

    match builder_res {
        Ok(app) => {
            app.run(|_, _| {});
        }
        Err(e) => {
            eprintln!("error while running WSHub: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_about_fallback_and_webview2_version_checks() {
        assert!(should_use_native_about(true, true));
        assert!(should_use_native_about(false, false));
        assert!(!should_use_native_about(false, true));
        assert!(!sysinfo::is_valid_webview2_version(""));
        assert!(!sysinfo::is_valid_webview2_version("   "));
        assert!(!sysinfo::is_valid_webview2_version("0.0.0.0"));
        assert!(sysinfo::is_valid_webview2_version("132.0.2957.115"));
    }

    #[test]
    fn open_url_allows_clean_https_only() {
        assert!(validate_external_https_url("https://github.com/Windsys4U/repo").is_ok());
        assert!(validate_external_https_url("http://example.com").is_err());
        assert!(validate_external_https_url("file:///C:/Windows/cmd.exe").is_err());
        assert!(validate_external_https_url("https://example.com/a b").is_err());
        assert!(validate_external_https_url("https://example.com/\"x").is_err());
        assert!(validate_external_https_url("https://example.com/'x").is_err());
        assert!(validate_external_https_url("https://example.com/<x>").is_err());
        assert!(validate_external_https_url("https://example.com/\nx").is_err());
        assert!(validate_external_https_url("https://").is_err());
    }
}
