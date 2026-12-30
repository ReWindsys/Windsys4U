mod runner;
mod workspace;

use runner::{
    reveal_path_in_explorer, send_windows_toast, TaskCancelHandle, TaskDoneEvent, TaskLogEvent,
    TaskRegistry, TaskUpdateEvent,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, Theme, WebviewWindow};
use windsys_core::encoding::{
    clean_win_arg, expand_workflow_template, is_win_drive_root, quote_win32_arg,
    resolve_normalized_dir_path,
};
use windsys_core::importer::{
    import_custom_software as core_import_custom, inspect_software_import_source,
    remove_custom_software as core_remove_custom, ImportRequest,
};
#[cfg(windows)]
use windsys_core::ipc::{launch_elevated_executable, PipeServer, WorkerPipeClient};
use windsys_core::pack_manager::{
    check_app_update_async, check_updates_async, check_updates_with_events_async,
    import_local_tool_binary, replace_core_pack_from_file, replace_toolbox_tool_from_file,
    run_update_packs_with_events_async, AppUpdateInfo, UpdatePacksOptions, UpdateTarget,
};
use windsys_core::progress::BuildEvent;
use windsys_core::scanner::scan_source_image_appx as core_scan_appx;
use windsys_core::toolbox_builder::{
    inspect_toolbox_availability, inspect_windsys_tools_plus_status,
    load_effective_toolbox_catalog, save_toolbox_selection_overlay,
};
use windsys_core::tools::find_workflow_tools;
use windsys_core::wim_engine::{run_build_pipeline, BuildRequest};
use workspace::{
    delete_profile_in_dir, fork_profile_branch_in_dir, is_builtin_profile, is_valid_workspace,
    list_profiles_in_dir, parse_yaml_str_as_json, read_base_profile_header, read_yaml_as_json,
    rename_profile_in_dir, safe_profile_path, strip_win_verbatim_prefix,
    write_profile_yaml_guarded, AppState, StudioPrefs,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceStatus {
    root: Option<String>,
    valid: bool,
}

fn resolve_output_dir_for_root(raw: &str, root: &Path) -> String {
    resolve_normalized_dir_path(raw, Some(root))
}

fn format_source_flag_cli(raw: &str) -> Option<String> {
    let clean = clean_win_arg(raw);
    if clean.is_empty() {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    if lower.ends_with(".wim") || lower.ends_with(".esd") {
        Some(format!("--wim-path {}", quote_win32_arg(&clean)))
    } else if let Some(letter) = is_win_drive_root(&clean) {
        Some(format!("--mounted-drive {letter}:"))
    } else {
        Some(format!("--iso-path {}", quote_win32_arg(&clean)))
    }
}

fn format_source_flag_ps1(raw: &str) -> Option<String> {
    let clean = clean_win_arg(raw);
    if clean.is_empty() {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    if lower.ends_with(".wim") || lower.ends_with(".esd") {
        Some(format!("-WimPath {}", quote_win32_arg(&clean)))
    } else if let Some(letter) = is_win_drive_root(&clean) {
        Some(format!("-MountedDrive {letter}:"))
    } else {
        Some(format!("-IsoPath {}", quote_win32_arg(&clean)))
    }
}

fn find_newest_cli_binary(root: &Path) -> Option<PathBuf> {
    let candidates = [
        root.join(r"target\release\windsys-cli.exe"),
        root.join("windsys-cli.exe"),
        root.join(r"bin\windsys-cli.exe"),
    ];
    candidates
        .into_iter()
        .filter(|p| p.is_file())
        .max_by_key(|p| {
            p.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        })
}

fn map_theme(mode: &str) -> Option<Theme> {
    match mode {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

fn validate_and_parse_worker_request(
    raw: &str,
    expected_sha256: Option<&str>,
    expected_root: Option<&str>,
) -> Result<BuildRequest, String> {
    if let Some(exp) = expected_sha256 {
        let exp_trimmed = exp.trim();
        if exp_trimmed.is_empty() {
            return Err("构建请求校验摘要为空，已拒绝执行。".into());
        }
        let actual = windsys_core::ipc::sha256_hex(raw.as_bytes());
        if !actual.eq_ignore_ascii_case(exp_trimmed) {
            return Err("构建请求完整性校验失败（SHA-256 不匹配），疑似文件被篡改，已拒绝执行。".into());
        }
    }
    let req: BuildRequest =
        serde_json::from_str(raw).map_err(|e| format!("解析构建请求 JSON 失败: {e}"))?;
    if let Some(exp_root) = expected_root.map(str::trim).filter(|s| !s.is_empty()) {
        let norm = |p: &str| {
            let pb = PathBuf::from(p);
            let canon = pb.canonicalize().unwrap_or(pb);
            strip_win_verbatim_prefix(&canon)
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase()
        };
        if norm(&req.repo_root) != norm(exp_root) {
            return Err(format!(
                "构建请求工作区路径与预期不一致（拒绝提权重定向）: '{}' != '{}'",
                req.repo_root, exp_root
            ));
        }
    }
    Ok(req)
}

/// Entrypoint when `windsys-studio.exe` is relaunched elevated via UAC:
/// `windsys-studio.exe --elevated-build --pipe <base_name> --request <req_json_path> --request-sha256 <hex> --expected-root <root>`
pub fn run_elevated_worker_entry() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let mut pipe_name = String::new();
    let mut req_path = String::new();
    let mut req_sha256: Option<String> = None;
    let mut expected_root: Option<String> = None;
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--pipe" if i + 1 < args.len() => {
                pipe_name = args[i + 1].clone();
                i += 2;
            }
            "--request" if i + 1 < args.len() => {
                req_path = args[i + 1].clone();
                i += 2;
            }
            "--request-sha256" if i + 1 < args.len() => {
                req_sha256 = Some(args[i + 1].clone());
                i += 2;
            }
            "--expected-root" if i + 1 < args.len() => {
                expected_root = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let req_file = PathBuf::from(&req_path);
    let cancel = Arc::new(AtomicBool::new(false));
    let client = if !pipe_name.is_empty() {
        match WorkerPipeClient::connect(&pipe_name, Arc::clone(&cancel)) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[windsys-studio worker] 连接命名管道 '{pipe_name}' 失败，终止提权构建: {e}");
                let _ = std::fs::remove_file(&req_file);
                return 1;
            }
        }
    } else {
        None
    };

    if !pipe_name.is_empty() && req_sha256.as_deref().map(str::trim).unwrap_or("").is_empty() {
        let msg = "缺少构建请求校验摘要 (--request-sha256)，拒绝提权执行。".to_string();
        if let Some(ref c) = client {
            c.send(&BuildEvent::Done {
                code: 1,
                ok: false,
                outputs: Vec::new(),
                error: Some(msg),
            });
        }
        let _ = std::fs::remove_file(&req_file);
        return 1;
    }

    let raw = match std::fs::read_to_string(&req_file) {
        Ok(s) => s,
        Err(e) => {
            if let Some(ref c) = client {
                c.send(&BuildEvent::Done {
                    code: 1,
                    ok: false,
                    outputs: Vec::new(),
                    error: Some(format!("无法读取构建请求文件: {e}")),
                });
            }
            return 1;
        }
    };
    let _ = std::fs::remove_file(&req_file);

    let req = match validate_and_parse_worker_request(
        &raw,
        req_sha256.as_deref(),
        expected_root.as_deref(),
    ) {
        Ok(r) => r,
        Err(e) => {
            if let Some(ref c) = client {
                c.send(&BuildEvent::Done {
                    code: 1,
                    ok: false,
                    outputs: Vec::new(),
                    error: Some(e),
                });
            }
            return 1;
        }
    };

    let res = run_build_pipeline(&req, &cancel, |ev| {
        if let Some(ref c) = client {
            c.send(&ev);
        }
    });

    match res {
        Ok(br) => {
            if let Some(ref c) = client {
                c.send(&BuildEvent::Done {
                    code: 0,
                    ok: true,
                    outputs: br.outputs,
                    error: None,
                });
            }
            0
        }
        Err(err) => {
            if let Some(ref c) = client {
                c.send(&BuildEvent::Log {
                    stream: "stderr".into(),
                    line: err.clone(),
                });
                c.send(&BuildEvent::Done {
                    code: 1,
                    ok: false,
                    outputs: Vec::new(),
                    error: Some(err),
                });
            }
            1
        }
    }
}

#[tauri::command]
fn detect_workspace(state: State<'_, AppState>) -> WorkspaceStatus {
    match state.get_root() {
        Ok(root) => WorkspaceStatus {
            root: Some(strip_win_verbatim_prefix(&root)),
            valid: is_valid_workspace(&root),
        },
        Err(_) => WorkspaceStatus {
            root: None,
            valid: false,
        },
    }
}

#[tauri::command]
fn set_workspace(path: String, state: State<'_, AppState>) -> Result<WorkspaceStatus, String> {
    let root = state.set_root(PathBuf::from(path))?;
    Ok(WorkspaceStatus {
        root: Some(strip_win_verbatim_prefix(&root)),
        valid: true,
    })
}

#[tauri::command]
fn load_studio_prefs(state: State<'_, AppState>) -> StudioPrefs {
    state.get_prefs()
}

#[tauri::command]
fn save_studio_prefs(prefs: StudioPrefs, state: State<'_, AppState>) -> Result<StudioPrefs, String> {
    state.set_prefs(prefs)
}

#[tauri::command]
fn set_window_theme(theme: String, window: WebviewWindow) -> Result<(), String> {
    window
        .set_theme(map_theme(theme.as_str()))
        .map_err(|e| format!("同步窗口主题失败: {e}"))
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    reveal_path_in_explorer(&path)
}

#[tauri::command]
fn send_desktop_notification(title: String, body: String) {
    send_windows_toast(&title, &body);
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err("仅允许打开 https:// 官方链接。".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"') {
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
async fn detect_proxy_status(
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
async fn check_app_update(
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
async fn check_software_updates(
    scope: String,
    only: Option<Vec<String>>,
    enabled_packs: Option<Vec<String>>,
    proxy: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let only_vec = only.unwrap_or_default();
    let cancel = Arc::new(AtomicBool::new(false));
    check_updates_async(
        &root,
        &scope,
        &only_vec,
        enabled_packs.as_deref(),
        proxy.as_deref(),
        false,
        cancel,
        |_, _| {},
    )
    .await
}

#[tauri::command]
async fn replace_core_pack(
    pack_id: String,
    source_path: String,
    silent_args: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        replace_core_pack_from_file(
            &root,
            &pack_id,
            Path::new(&source_path),
            silent_args.as_deref(),
            tools.seven_zip_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("替换软件包线程异常: {e}"))?
}

#[tauri::command]
async fn replace_toolbox_tool(
    tool_id: String,
    source_path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        replace_toolbox_tool_from_file(
            &root,
            &tool_id,
            Path::new(&source_path),
            tools.seven_zip_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("替换工具箱项线程异常: {e}"))?
}

#[tauri::command]
fn get_catalog_bundle(state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let appx = read_yaml_as_json(&root.join("catalog").join("appx-catalog.yaml"))?;
    let options_help = read_yaml_as_json(&root.join("catalog").join("options-help.yaml"))?;
    let tweaks = read_yaml_as_json(&root.join("catalog").join("tweaks-catalog.yaml"))?;
    let packs = read_yaml_as_json(&root.join("catalog").join("packs-catalog.yaml"))?;
    let toolbox = load_effective_toolbox_catalog(&root)?;
    let toolbox_availability = inspect_toolbox_availability(&toolbox, &root);
    let windsys_tools_plus = inspect_windsys_tools_plus_status(&packs, &toolbox, &root);

    let mut local_packs = Vec::new();
    let packs_dir = root.join("assets").join("packs");
    if let Ok(entries) = std::fs::read_dir(&packs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| matches!(s.to_ascii_lowercase().as_str(), "7z" | "pack"))
                    .unwrap_or(false)
            {
                let size_mb = p
                    .metadata()
                    .map(|m| m.len() as f64 / 1_048_576.0)
                    .unwrap_or(0.0);
                local_packs.push(json!({
                    "name": p.file_name().unwrap_or_default().to_string_lossy(),
                    "sizeMb": (size_mb * 100.0).round() / 100.0
                }));
            }
        }
    }

    let custom_manifest_path = packs_dir.join("custom-packs-manifest.json");
    let custom_packs_manifest: Value = if custom_manifest_path.is_file() {
        let raw = std::fs::read_to_string(&custom_manifest_path).unwrap_or_else(|_| "[]".into());
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_else(|_| json!([]))
    } else {
        json!([])
    };

    let wt = find_workflow_tools(&root);
    let tools = json!({
        "sevenZip": wt.has_seven_zip(),
        "oscdimg": wt.has_oscdimg(),
        "wimlib": wt.has_wimlib(),
        "wshubBuilt": wt.wshub_built,
        "rustEngine": true
    });

    let default_profile = read_yaml_as_json(&root.join("profiles").join("pro-standard.yaml")).ok();

    Ok(json!({
        "repoRoot": strip_win_verbatim_prefix(&root),
        "appx": appx,
        "optionsHelp": options_help,
        "tweaks": tweaks,
        "packs": packs,
        "toolbox": toolbox,
        "toolboxAvailability": toolbox_availability,
        "windsysToolsPlus": windsys_tools_plus,
        "localPacks": local_packs,
        "customPacksManifest": custom_packs_manifest,
        "tools": tools,
        "eeaCountries": windsys_core::schema::EEA_COUNTRY_SPECS,
        "eeaLinkedTweakIds": windsys_core::schema::EEA_LINKED_TWEAK_IDS,
        "builtinProfiles": windsys_core::profiles::BUILTIN_PROFILES,
        "defaultProfile": default_profile
    }))
}

#[tauri::command]
fn list_profiles(state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let profiles = list_profiles_in_dir(&root);
    Ok(json!({ "profiles": profiles }))
}

#[tauri::command]
fn read_profile(name: String, state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let path = safe_profile_path(&root, &name)?;
    if !path.is_file() {
        return Err(format!("找不到配置文件: {}", path.display()));
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let data = read_yaml_as_json(&path)?;
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let builtin = is_builtin_profile(&stem);
    let base_profile = if builtin {
        None
    } else {
        read_base_profile_header(&path)
    };
    Ok(json!({
        "name": stem,
        "data": data,
        "yaml": raw,
        "builtin": builtin,
        "baseProfile": base_profile
    }))
}

const MAX_EXTERNAL_PROFILE_BYTES: u64 = 2 * 1024 * 1024;

fn validate_external_profile_path_and_size(p: &Path, clean: &str) -> Result<(), String> {
    if !p.is_file() {
        return Err(format!("找不到配置文件或快照: {clean}"));
    }
    let ext_ok = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "yaml" | "yml"))
        .unwrap_or(false);
    if !ext_ok {
        return Err("仅支持读取 .yaml 或 .yml 格式的配置文件或快照。".into());
    }
    let len = std::fs::metadata(p)
        .map_err(|e| format!("读取配置文件大小失败: {e}"))?
        .len();
    if len > MAX_EXTERNAL_PROFILE_BYTES {
        return Err(format!("配置文件过大 ({len} 字节)，超过 2 MiB 安全上限。"));
    }
    Ok(())
}

#[tauri::command]
fn read_external_profile(path: String) -> Result<Value, String> {
    let clean = path.trim().trim_matches('"');
    let p = PathBuf::from(clean);
    validate_external_profile_path_and_size(&p, clean)?;
    let raw = std::fs::read_to_string(&p).map_err(|e| format!("读取快照失败: {e}"))?;
    let data = parse_yaml_str_as_json(&raw).map_err(|e| format!("解析快照 YAML 失败: {e}"))?;
    if data.get("meta").is_none() || data.get("appx").is_none() {
        return Err("所选 YAML 不是有效的 Windsys 构建配置或快照文件（缺少 meta 或 appx 节点）。".into());
    }
    Ok(json!({
        "path": strip_win_verbatim_prefix(&p),
        "name": p.file_stem().unwrap_or_default().to_string_lossy(),
        "data": data,
        "yaml": raw
    }))
}

#[tauri::command]
fn parse_profile_yaml(yaml: String) -> Result<Value, String> {
    let data = parse_yaml_str_as_json(&yaml).map_err(|e| format!("解析内嵌快照 YAML 失败: {e}"))?;
    if data.get("meta").is_none() || data.get("appx").is_none() {
        return Err("镜像内嵌 YAML 不是有效的 Windsys 构建配置快照。".into());
    }
    Ok(json!({
        "data": data,
        "yaml": yaml
    }))
}

#[tauri::command]
fn save_profile(
    name: String,
    data: Value,
    base_profile: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let (clean, path, yaml, effective_base) =
        write_profile_yaml_guarded(&root, &name, &data, base_profile.as_deref())?;
    Ok(json!({
        "ok": true,
        "name": clean,
        "path": strip_win_verbatim_prefix(&path),
        "yaml": yaml,
        "builtin": false,
        "baseProfile": effective_base
    }))
}

#[tauri::command]
fn fork_profile_branch(
    base_name: String,
    data: Value,
    custom_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let auto_branched = custom_name
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty();
    let (clean, path, yaml, lineage) =
        fork_profile_branch_in_dir(&root, &base_name, &data, custom_name.as_deref())?;
    Ok(json!({
        "ok": true,
        "name": clean,
        "path": strip_win_verbatim_prefix(&path),
        "yaml": yaml,
        "builtin": false,
        "baseProfile": lineage,
        "autoBranched": auto_branched
    }))
}

#[tauri::command]
fn rename_profile(
    old_name: String,
    new_name: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let (clean, path, base_profile) = rename_profile_in_dir(&root, &old_name, &new_name)?;
    Ok(json!({
        "ok": true,
        "name": clean,
        "path": strip_win_verbatim_prefix(&path),
        "baseProfile": base_profile
    }))
}

#[tauri::command]
fn delete_profile(name: String, state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    delete_profile_in_dir(&root, &name)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
fn save_toolbox_selection(
    enabled_ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    save_toolbox_selection_overlay(&root, &enabled_ids)?;
    Ok(json!({ "ok": true, "count": enabled_ids.len() }))
}

#[tauri::command]
async fn inspect_import_file(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        let insp = inspect_software_import_source(Path::new(&path), tools.seven_zip_path.as_deref())?;
        serde_json::to_value(insp).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("识别导入项线程异常: {e}"))?
}

#[tauri::command]
async fn import_custom_software(
    req: ImportRequest,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        core_import_custom(&root, &req, tools.seven_zip_path.as_deref())
    })
    .await
    .map_err(|e| format!("导入软件线程异常: {e}"))?
}

#[tauri::command]
async fn remove_custom_software(
    id: String,
    kind: String,
    profile_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        core_remove_custom(&root, &id, &kind, profile_name.as_deref())
    })
    .await
    .map_err(|e| format!("移除自定义软件线程异常: {e}"))?
}

#[tauri::command]
fn preview_outdate_dialog(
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

#[tauri::command]
fn generate_build_command(
    profile: String,
    iso_path: String,
    output_dir: String,
    no_profile_sidecar: Option<bool>,
    no_embed_profile: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let _ = safe_profile_path(&root, &profile)?;
    let clean = profile.trim().trim_end_matches(".yaml");
    let resolved_out = resolve_output_dir_for_root(&output_dir, &root);

    let cli_cand = find_newest_cli_binary(&root);
    let command = if let Some(ref cli_exe) = cli_cand {
        let mut parts = vec![
            quote_win32_arg(&strip_win_verbatim_prefix(cli_exe)),
            "build".into(),
            format!("--profile {}", quote_win32_arg(clean)),
        ];
        if let Some(src_flag) = format_source_flag_cli(&iso_path) {
            parts.push(src_flag);
        }
        if !resolved_out.is_empty() {
            parts.push(format!("--output-dir {}", quote_win32_arg(&resolved_out)));
        }
        if no_profile_sidecar.unwrap_or(false) {
            parts.push("--no-profile-sidecar".into());
        }
        if no_embed_profile.unwrap_or(false) {
            parts.push("--no-embed-profile".into());
        }
        parts.join(" ")
    } else {
        let build_script = root.join("Build.ps1");
        let mut parts = vec![
            format!(
                "powershell.exe -NoProfile -ExecutionPolicy Bypass -File {}",
                quote_win32_arg(&strip_win_verbatim_prefix(&build_script))
            ),
            format!("-Profile {}", quote_win32_arg(clean)),
        ];
        if let Some(src_flag) = format_source_flag_ps1(&iso_path) {
            parts.push(src_flag);
        }
        if !resolved_out.is_empty() {
            parts.push(format!("-OutputDir {}", quote_win32_arg(&resolved_out)));
        }
        if no_profile_sidecar.unwrap_or(false) {
            parts.push("-NoProfileSidecar".into());
        }
        if no_embed_profile.unwrap_or(false) {
            parts.push("-NoEmbedProfile".into());
        }
        parts.join(" ")
    };

    let upd_cmd = if let Some(ref cli_exe) = cli_cand {
        format!(
            "{} update --target all",
            quote_win32_arg(&strip_win_verbatim_prefix(cli_exe))
        )
    } else {
        format!(
            "powershell.exe -NoProfile -ExecutionPolicy Bypass -File {} -Target All",
            quote_win32_arg(&strip_win_verbatim_prefix(&root.join("Update-Packs.ps1")))
        )
    };

    Ok(json!({
        "command": command,
        "updateCommand": upd_cmd
    }))
}

#[tauri::command]
fn run_workflow_task(
    task_id: String,
    action: String,
    proxy: Option<String>,
    only: Option<Vec<String>>,
    scope: Option<String>,
    enabled_packs: Option<Vec<String>>,
    app: AppHandle,
    state: State<'_, AppState>,
    registry: State<'_, TaskRegistry>,
) -> Result<(), String> {
    let root = state.get_root()?;
    let only_vec: Vec<String> = only
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let proxy_clean = proxy.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    let cancel = Arc::new(AtomicBool::new(false));
    registry.insert(task_id.clone(), TaskCancelHandle::AtomicToken(Arc::clone(&cancel)));
    let reg_arc = registry.clone_arc();

    match action.as_str() {
        "check_updates" | "rebuild_toolbox" | "update_tools" | "update_packs" | "update_toolbox" | "update_all" => {
            tauri::async_runtime::spawn(async move {
                let emit_log = |stream: &str, line: &str| {
                    let _ = app.emit(
                        "task-log",
                        TaskLogEvent {
                            task_id: task_id.clone(),
                            stream: stream.to_string(),
                            line: line.to_string(),
                        },
                    );
                };
                let emit_update = |event: windsys_core::pack_manager::UpdateEvent| {
                    let _ = app.emit(
                        "update-event",
                        TaskUpdateEvent {
                            task_id: task_id.clone(),
                            event,
                        },
                    );
                };

                emit_log("system", &format!("> [windsys-core] 启动原生任务: {action}"));

                let res = match action.as_str() {
                    "check_updates" => {
                        let safe_scope = scope.unwrap_or_else(|| "All".into());
                        check_updates_with_events_async(
                            &root,
                            &safe_scope,
                            &only_vec,
                            enabled_packs.as_deref(),
                            proxy_clean.as_deref(),
                            true,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                        .map(|_| ())
                    }
                    "rebuild_toolbox" => {
                        let opts = UpdatePacksOptions {
                            target: UpdateTarget::Toolbox,
                            only: Vec::new(),
                            proxy: proxy_clean,
                            force: false,
                            skip_download: true,
                        };
                        run_update_packs_with_events_async(
                            &root,
                            &opts,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                    }
                    "update_tools" => {
                        let opts = UpdatePacksOptions {
                            target: UpdateTarget::Tools,
                            only: only_vec,
                            proxy: proxy_clean,
                            force: false,
                            skip_download: false,
                        };
                        run_update_packs_with_events_async(
                            &root,
                            &opts,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                    }
                    "update_packs" => {
                        let opts = UpdatePacksOptions {
                            target: UpdateTarget::CorePacks,
                            only: only_vec,
                            proxy: proxy_clean,
                            force: false,
                            skip_download: false,
                        };
                        run_update_packs_with_events_async(
                            &root,
                            &opts,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                    }
                    "update_toolbox" => {
                        let opts = UpdatePacksOptions {
                            target: UpdateTarget::Toolbox,
                            only: only_vec,
                            proxy: proxy_clean,
                            force: false,
                            skip_download: false,
                        };
                        run_update_packs_with_events_async(
                            &root,
                            &opts,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                    }
                    "update_all" => {
                        let opts = UpdatePacksOptions {
                            target: UpdateTarget::All,
                            only: Vec::new(),
                            proxy: proxy_clean,
                            force: false,
                            skip_download: false,
                        };
                        run_update_packs_with_events_async(
                            &root,
                            &opts,
                            Arc::clone(&cancel),
                            emit_log,
                            emit_update,
                        )
                        .await
                    }
                    _ => unreachable!(),
                };

                if let Ok(mut g) = reg_arc.lock() {
                    g.remove(&task_id);
                }

                let was_cancelled = cancel.load(std::sync::atomic::Ordering::Acquire);
                let ok = res.is_ok() && !was_cancelled;
                if was_cancelled {
                    emit_log("system", "> 任务已终止。");
                } else if let Err(err) = res {
                    emit_log("stderr", &err);
                }
                let _ = app.emit(
                    "task-done",
                    TaskDoneEvent {
                        task_id,
                        code: if ok { 0 } else if was_cancelled { -2 } else { 1 },
                        ok,
                        cancelled: was_cancelled,
                    },
                );
            });
            Ok(())
        }
        _ => {
            registry.remove(&task_id);
            Err(format!("未知或已移除的任务类型: {action}"))
        }
    }
}

#[tauri::command]
fn import_local_tool(
    tool_id: String,
    source_path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    import_local_tool_binary(
        &root,
        &tool_id,
        Path::new(source_path.trim().trim_matches('"')),
    )
}

#[tauri::command]
fn cancel_workflow_task(task_id: String, registry: State<'_, TaskRegistry>) -> Result<bool, String> {
    registry.cancel(&task_id)
}

#[tauri::command]
async fn scan_source_image_appx(
    source_path: String,
    image_index: Option<u32>,
    preferred_edition: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let tools = find_workflow_tools(&root);
        let appx_cat = read_yaml_as_json(&root.join(r"catalog\appx-catalog.yaml"))?;
        let res = core_scan_appx(
            &source_path,
            &appx_cat,
            &tools,
            image_index.unwrap_or(0),
            preferred_edition.as_deref().unwrap_or(""),
        )?;
        serde_json::to_value(res).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("扫描线程异常: {e}"))?
}

#[tauri::command]
fn launch_elevated_build(
    profile: String,
    iso_path: String,
    output_dir: String,
    no_profile_sidecar: Option<bool>,
    no_embed_profile: Option<bool>,
    task_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
    registry: State<'_, TaskRegistry>,
) -> Result<Value, String> {
    let root = state.get_root()?;
    let _ = safe_profile_path(&root, &profile)?;
    let clean_profile = profile.trim().trim_end_matches(".yaml").to_string();
    let src_clean = clean_win_arg(&iso_path);
    let lower = src_clean.to_ascii_lowercase();
    let (iso_arg, drv_arg, wim_arg) = if lower.ends_with(".wim") || lower.ends_with(".esd") {
        (String::new(), String::new(), src_clean)
    } else if let Some(letter) = is_win_drive_root(&src_clean) {
        (String::new(), format!("{letter}:"), String::new())
    } else {
        (src_clean, String::new(), String::new())
    };

    let run_id = windsys_core::ipc::generate_random_run_id("build");
    let tid = task_id.unwrap_or_else(|| run_id.clone());
    let resolved_out = resolve_output_dir_for_root(&output_dir, &root);
    let canonical_root = strip_win_verbatim_prefix(&root.canonicalize().unwrap_or_else(|_| root.clone()));

    let req = BuildRequest {
        repo_root: canonical_root.clone(),
        profile: clean_profile,
        iso_path: iso_arg,
        mounted_drive: drv_arg,
        wim_path: wim_arg,
        output_dir: resolved_out,
        work_dir: String::new(),
        dry_run: false,
        keep_work_dir: false,
        no_profile_sidecar: no_profile_sidecar.unwrap_or(false),
        no_embed_profile: no_embed_profile.unwrap_or(false),
        run_id: Some(run_id.clone()),
    };

    let req_dir = root.join("work");
    std::fs::create_dir_all(&req_dir).map_err(|e| e.to_string())?;
    let req_path = req_dir.join(format!("_build_req_{run_id}.json"));
    let req_json = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    let req_sha256 = windsys_core::ipc::sha256_hex(req_json.as_bytes());
    std::fs::write(&req_path, req_json.as_bytes())
        .map_err(|e| format!("写入构建请求失败: {e}"))?;

    #[cfg(windows)]
    {
        let pipe_name = format!("windsys-{run_id}");
        let server = match PipeServer::bind(&pipe_name) {
            Ok(s) => s,
            Err(e) => {
                let _ = std::fs::remove_file(&req_path);
                return Err(e);
            }
        };
        let cancel_sender = server.cancel_sender();
        let current_exe = std::env::current_exe().map_err(|e| {
            let _ = std::fs::remove_file(&req_path);
            e.to_string()
        })?;
        let worker_args = format!(
            "--elevated-build --pipe {} --request {} --request-sha256 {} --expected-root {}",
            quote_win32_arg(&pipe_name),
            quote_win32_arg(&strip_win_verbatim_prefix(&req_path)),
            quote_win32_arg(&req_sha256),
            quote_win32_arg(&canonical_root),
        );

        if let Err(e) = launch_elevated_executable(&current_exe, &worker_args, &root, true) {
            drop(server);
            let _ = std::fs::remove_file(&req_path);
            return Err(e);
        }

        let cancel_observer = cancel_sender.clone();
        registry.insert(tid.clone(), TaskCancelHandle::Pipe(cancel_sender));
        let reg_arc = registry.clone_arc();
        let app_c = app.clone();
        let tid_c = tid.clone();
        let req_path_c = req_path.clone();
        std::thread::spawn(move || {
            let mut got_done = false;
            let pipe_res = server.accept_and_read(|ev| match ev {
                BuildEvent::Log { stream, line } => {
                    let _ = app_c.emit(
                        "task-log",
                        TaskLogEvent {
                            task_id: tid_c.clone(),
                            stream,
                            line,
                        },
                    );
                }
                BuildEvent::Progress { snapshot } => {
                    let _ = app_c.emit("build-progress", snapshot);
                }
                BuildEvent::Done {
                    code,
                    ok,
                    outputs: _,
                    error: _,
                } => {
                    got_done = true;
                    let cancelled = cancel_observer.was_cancel_requested();
                    let _ = app_c.emit(
                        "task-done",
                        TaskDoneEvent {
                            task_id: tid_c.clone(),
                            code,
                            ok: if cancelled { false } else { ok },
                            cancelled,
                        },
                    );
                }
            });
            if let Ok(mut g) = reg_arc.lock() {
                g.remove(&tid_c);
            }
            if !got_done {
                let err_msg = match pipe_res {
                    Err(e) => format!("[IPC] 提权构建进程未正常回报完成状态: {e}"),
                    Ok(()) => "[IPC] 提权构建进程连接已断开且未回报完成事件。".into(),
                };
                let _ = app_c.emit(
                    "task-log",
                    TaskLogEvent {
                        task_id: tid_c.clone(),
                        stream: "stderr".into(),
                        line: err_msg,
                    },
                );
                let _ = std::fs::remove_file(&req_path_c);
                let cancelled = cancel_observer.was_cancel_requested();
                let _ = app_c.emit(
                    "task-done",
                    TaskDoneEvent {
                        task_id: tid_c,
                        code: -1,
                        ok: false,
                        cancelled,
                    },
                );
            }
        });

        Ok(json!({ "ok": true, "taskId": tid, "runId": run_id }))
    }
    #[cfg(not(windows))]
    {
        let _ = std::fs::remove_file(&req_path);
        Err("Elevated build is only supported on Windows.".into())
    }
}

#[tauri::command]
fn read_build_progress(state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let path = root.join("work").join("_build_progress.json");
    if !path.is_file() {
        return Ok(Value::Null);
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok(Value::Null);
    };
    let parsed = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
        .unwrap_or(Value::Null);
    Ok(parsed)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::new();
    let initial_prefs = app_state.get_prefs();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .manage(TaskRegistry::new())
        .setup(move |app| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_theme(map_theme(&initial_prefs.theme));
                let monitors = win.available_monitors().unwrap_or_default();
                let saved_w = initial_prefs
                    .window_width
                    .filter(|&w| (960..=8192).contains(&w));
                let saved_h = initial_prefs
                    .window_height
                    .filter(|&h| (640..=4320).contains(&h));

                let mut applied_pos = false;
                if let (Some(x), Some(y)) = (initial_prefs.window_x, initial_prefs.window_y) {
                    let w_i = saved_w.unwrap_or(1280) as i32;
                    let matched = monitors.iter().find(|m| {
                        let mp = m.position();
                        let ms = m.size();
                        let mx = mp.x;
                        let my = mp.y;
                        let mw = ms.width as i32;
                        let mh = ms.height as i32;
                        // 标题栏区域必须落在有效显示器内（兼容左侧/上方负坐标多屏）
                        x + w_i > mx + 80
                            && x < mx + mw - 80
                            && y >= my - 16
                            && y < my + mh - 60
                    });
                    if let Some(mon) = matched {
                        let mp = mon.position();
                        let ms = mon.size();
                        let mw = ms.width.max(960);
                        let mh = ms.height.max(640);
                        let cw = saved_w.map(|w| w.min(mw).max(960.min(mw)));
                        let ch = saved_h.map(|h| h.min(mh).max(640.min(mh)));
                        if let (Some(w), Some(h)) = (cw, ch) {
                            let _ = win.set_size(PhysicalSize::new(w, h));
                        }
                        let eff_w = cw.unwrap_or(1280).min(mw) as i32;
                        let eff_h = ch.unwrap_or(820).min(mh) as i32;
                        let max_x = mp.x + (ms.width as i32 - eff_w).max(0);
                        let max_y = mp.y + (ms.height as i32 - eff_h).max(0);
                        let cx = x.clamp(mp.x, max_x);
                        let cy = y.clamp(mp.y, max_y);
                        let _ = win.set_position(PhysicalPosition::new(cx, cy));
                        applied_pos = true;
                    }
                }
                if !applied_pos {
                    if let (Some(w), Some(h)) = (saved_w, saved_h) {
                        if let Some(mon) = win
                            .primary_monitor()
                            .ok()
                            .flatten()
                            .or_else(|| monitors.first().cloned())
                        {
                            let ms = mon.size();
                            let cw = w.min(ms.width.max(960)).max(960.min(ms.width.max(960)));
                            let ch = h.min(ms.height.max(640)).max(640.min(ms.height.max(640)));
                            let _ = win.set_size(PhysicalSize::new(cw, ch));
                        } else {
                            let _ = win.set_size(PhysicalSize::new(w, h));
                        }
                    }
                    if initial_prefs.window_x.is_some() || initial_prefs.window_y.is_some() {
                        let _ = win.center();
                    }
                }
                if initial_prefs.window_maximized {
                    let _ = win.maximize();
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            detect_workspace,
            set_workspace,
            load_studio_prefs,
            save_studio_prefs,
            set_window_theme,
            reveal_in_explorer,
            send_desktop_notification,
            open_external_url,
            check_app_update,
            check_software_updates,
            replace_core_pack,
            replace_toolbox_tool,
            import_local_tool,
            preview_outdate_dialog,
            get_catalog_bundle,
            list_profiles,
            read_profile,
            read_external_profile,
            parse_profile_yaml,
            save_profile,
            fork_profile_branch,
            rename_profile,
            delete_profile,
            save_toolbox_selection,
            inspect_import_file,
            import_custom_software,
            remove_custom_software,
            generate_build_command,
            run_workflow_task,
            cancel_workflow_task,
            scan_source_image_appx,
            launch_elevated_build,
            read_build_progress,
            detect_proxy_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running Windsys Studio");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_output_dir_resolves_relative_and_drive_roots() {
        let root = Path::new(r"D:\WindsysForYou");
        assert_eq!(
            resolve_output_dir_for_root("output", root),
            r"D:\WindsysForYou\output"
        );
        assert_eq!(
            resolve_output_dir_for_root(r".\output", root),
            r"D:\WindsysForYou\output"
        );
        assert_eq!(resolve_output_dir_for_root("D:", root), r"D:\");
        assert_eq!(resolve_output_dir_for_root(r"D:\Builds\", root), r"D:\Builds");
    }

    #[test]
    fn source_flag_and_drive_root_quoting_avoid_dangling_backslash() {
        assert_eq!(
            format_source_flag_cli("G:").as_deref(),
            Some("--mounted-drive G:")
        );
        assert_eq!(
            format_source_flag_cli(r"G:\").as_deref(),
            Some("--mounted-drive G:")
        );
        assert_eq!(
            format_source_flag_ps1(r"g:\").as_deref(),
            Some("-MountedDrive G:")
        );
        assert_eq!(
            format_source_flag_cli(r"D:\My ISOs\win11.iso").as_deref(),
            Some("--iso-path \"D:\\My ISOs\\win11.iso\"")
        );
        assert_eq!(
            format_source_flag_cli(r"D:\Sources\install.esd").as_deref(),
            Some("--wim-path D:\\Sources\\install.esd")
        );
        // Drive root output dir must NOT produce dangling trailing backslash inside quotes
        assert_eq!(quote_win32_arg(r"D:\"), r"D:\");
    }

    #[test]
    fn worker_request_validation_blocks_tampering_and_root_redirect() {
        let valid_req = BuildRequest {
            repo_root: r"D:\WindsysForYou".into(),
            profile: "pro-standard".into(),
            iso_path: String::new(),
            mounted_drive: String::new(),
            wim_path: String::new(),
            output_dir: r"D:\Out".into(),
            work_dir: String::new(),
            dry_run: true,
            keep_work_dir: false,
            no_profile_sidecar: false,
            no_embed_profile: false,
            run_id: Some("build-test".into()),
        };
        let raw = serde_json::to_string(&valid_req).unwrap();
        let digest = windsys_core::ipc::sha256_hex(raw.as_bytes());

        assert!(validate_and_parse_worker_request(&raw, Some(&digest), Some(r"D:\WindsysForYou")).is_ok());

        // Tampered JSON must fail SHA-256 check
        let tampered = raw.replace(r"D:\\WindsysForYou", r"C:\\Evil");
        assert_ne!(tampered, raw);
        assert!(validate_and_parse_worker_request(&tampered, Some(&digest), Some(r"D:\WindsysForYou")).is_err());

        // Re-hashed JSON with redirected repo_root must still fail expected-root check
        let evil_digest = windsys_core::ipc::sha256_hex(tampered.as_bytes());
        assert!(validate_and_parse_worker_request(&tampered, Some(&evil_digest), Some(r"D:\WindsysForYou")).is_err());

        // Empty digest rejected
        assert!(validate_and_parse_worker_request(&raw, Some(""), None).is_err());
    }

    #[test]
    fn external_profile_validation_enforces_yaml_ext_and_size_limit() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ws_ext_prof_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let ok_yaml = dir.join("ok.yaml");
        let ok_yml = dir.join("ok.yml");
        let bad_txt = dir.join("bad.txt");
        std::fs::write(&ok_yaml, b"meta: {}\n").unwrap();
        std::fs::write(&ok_yml, b"meta: {}\n").unwrap();
        std::fs::write(&bad_txt, b"meta: {}\n").unwrap();

        assert!(validate_external_profile_path_and_size(&ok_yaml, "ok.yaml").is_ok());
        assert!(validate_external_profile_path_and_size(&ok_yml, "ok.yml").is_ok());
        assert!(validate_external_profile_path_and_size(&bad_txt, "bad.txt").is_err());

        let huge_yaml = dir.join("huge.yaml");
        std::fs::write(&huge_yaml, vec![b'a'; (MAX_EXTERNAL_PROFILE_BYTES as usize) + 1]).unwrap();
        assert!(validate_external_profile_path_and_size(&huge_yaml, "huge.yaml").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
