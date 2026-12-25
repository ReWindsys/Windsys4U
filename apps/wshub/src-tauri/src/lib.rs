mod sysinfo;

use std::ptr::{null, null_mut};
use sysinfo::{
    collect_system_info, read_deploy_message, read_mem_usage, read_windsys_ini, CpuSampler,
    DeployMessage, MemUsage, SystemInfo, WindsysIni,
};
use tauri::{State, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
fn get_windsys_ini() -> Option<WindsysIni> {
    read_windsys_ini()
}

#[tauri::command]
fn get_deploy_message() -> Option<DeployMessage> {
    read_deploy_message()
}

#[tauri::command]
fn get_cpu_usage(sampler: State<'_, CpuSampler>) -> f64 {
    sampler.sample_percent()
}

#[tauri::command]
fn get_mem_usage() -> MemUsage {
    read_mem_usage()
}

#[tauri::command]
async fn get_system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(collect_system_info)
        .await
        .map_err(|e| format!("Failed collecting system info: {e}"))
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Only http/https URLs are permitted.".into());
    }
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
    let args: Vec<String> = std::env::args().collect();
    let is_deploying = args.iter().any(|a| {
        a.eq_ignore_ascii_case("deploying")
            || a.eq_ignore_ascii_case("-deploying")
            || a.eq_ignore_ascii_case("--deploying")
    });

    tauri::Builder::default()
        .manage(CpuSampler::new())
        .invoke_handler(tauri::generate_handler![
            get_windsys_ini,
            get_deploy_message,
            get_cpu_usage,
            get_mem_usage,
            get_system_info,
            open_url
        ])
        .setup(move |app| {
            let (url, title, w, h) = if is_deploying {
                ("index.html#/deploying", "WSHub", 800.0, 400.0)
            } else {
                ("index.html", "关于系统", 900.0, 500.0)
            };

            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(url.into()))
                .title(title)
                .inner_size(w, h)
                .decorations(false)
                .resizable(false)
                .maximizable(false)
                .center()
                .visible(true)
                .build()?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running WSHub");
}
