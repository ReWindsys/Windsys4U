use crate::runner::{reveal_path_in_explorer, send_windows_toast};
use crate::workspace::{strip_win_verbatim_prefix, AppState};
use std::collections::HashMap;
use tauri::{State, Theme, WebviewWindow};
use windsys_core::encoding::expand_workflow_template;
use windsys_core::pack_manager::{check_app_update_async, AppUpdateInfo};

pub fn map_theme(mode: &str) -> Option<Theme> {
    match mode {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

#[tauri::command]
pub fn set_window_theme(theme: String, window: WebviewWindow) -> Result<(), String> {
    window
        .set_theme(map_theme(theme.as_str()))
        .map_err(|e| format!("同步窗口主题失败: {e}"))
}

#[tauri::command]
pub fn reveal_in_explorer(path: String) -> Result<(), String> {
    reveal_path_in_explorer(&path)
}

#[tauri::command]
pub fn send_desktop_notification(title: String, body: String) {
    send_windows_toast(&title, &body);
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err("仅允许打开 https:// 官方链接。".into());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '"')
    {
        return Err("链接包含非法控制字符或空白。".into());
    }
    #[cfg(windows)]
    {
        use std::ptr::null_mut;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if res <= 32 {
            return Err(format!("无法调用默认浏览器打开链接 (code {res})。"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = trimmed;
        Err("当前平台不支持打开外部链接。".into())
    }
}

#[tauri::command]
pub async fn detect_proxy_status(
    mode: Option<String>,
    manual_proxy: Option<String>,
) -> Result<windsys_core::proxy::ProxyDiagnostics, String> {
    let arg = match mode.as_deref().map(str::trim) {
        Some("direct") => Some("direct".to_string()),
        Some("manual") => manual_proxy
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        _ => Some("auto".to_string()),
    };
    tauri::async_runtime::spawn_blocking(move || {
        windsys_core::proxy::inspect_proxy_diagnostics(arg.as_deref())
    })
    .await
    .map_err(|e| format!("代理检测线程异常: {e}"))
}

#[tauri::command]
pub async fn check_app_update(
    proxy: Option<String>,
    state: State<'_, AppState>,
) -> Result<AppUpdateInfo, String> {
    let eff_proxy = proxy
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let prefs = state.get_prefs();
            match prefs.proxy_mode.as_str() {
                "direct" => Some("direct".to_string()),
                "manual" => {
                    let p = prefs.default_proxy.trim().to_string();
                    if p.is_empty() {
                        Some("auto".to_string())
                    } else {
                        Some(p)
                    }
                }
                _ => Some("auto".to_string()),
            }
        });
    check_app_update_async(env!("CARGO_PKG_VERSION"), eff_proxy.as_deref()).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn preview_outdate_dialog(
    mode: String,
    expire_days: i32,
    fixed_date: String,
    title: String,
    message: String,
    action_url: String,
    action_button_text: String,
    countdown_seconds: i32,
    code: String,
    version: String,
    website: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let root = state.get_root()?;
    let script = root.join("deploy").join("Show-OutDateWarning.ps1");
    if !script.is_file() {
        return Err(format!("预览脚本不存在: {}", script.display()));
    }
    // 预览前先展开 ${date(...)} 与 ${code} 等工作流模板变量，确保弹窗所见即所得
    let mut tpl_vars = HashMap::new();
    let expanded_code = expand_workflow_template(&code, &tpl_vars);
    tpl_vars.insert("code".into(), expanded_code.clone());
    let expanded_version = expand_workflow_template(&version, &tpl_vars);
    let expanded_title = expand_workflow_template(&title, &tpl_vars);
    let expanded_message = expand_workflow_template(&message, &tpl_vars);
    let website_val = website.unwrap_or_default();
    let ps_exe = windsys_core::tools::system32_powershell();
    let script_arg = strip_win_verbatim_prefix(&script);
    let expire_arg = expire_days.max(0).to_string();
    let countdown_arg = countdown_seconds.max(0).to_string();

    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(ps_exe)
            .creation_flags(0x0800_0000)
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &script_arg,
                "-Preview",
                "-Mode",
                &mode,
                "-ExpireDays",
                &expire_arg,
                "-FixedDate",
                &fixed_date,
                "-Title",
                &expanded_title,
                "-Message",
                &expanded_message,
                "-ActionUrl",
                &action_url,
                "-ActionButtonText",
                &action_button_text,
                "-CountdownSeconds",
                &countdown_arg,
                "-Code",
                &expanded_code,
                "-Version",
                &expanded_version,
                "-Website",
                &website_val,
            ])
            .status();
    });
    Ok(())
}
