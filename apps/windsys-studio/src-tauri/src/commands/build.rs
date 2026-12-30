use crate::runner::{TaskCancelHandle, TaskDoneEvent, TaskLogEvent, TaskRegistry, TaskUpdateEvent};
use crate::workspace::{read_yaml_as_json, safe_profile_path, strip_win_verbatim_prefix, AppState};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use windsys_core::encoding::{
    clean_win_arg, is_win_drive_root, quote_win32_arg, resolve_normalized_dir_path,
};
#[cfg(windows)]
use windsys_core::ipc::{launch_elevated_executable, PipeServer, WorkerPipeClient};
use windsys_core::pack_manager::{
    check_updates_with_events_async, run_update_packs_with_events_async, UpdatePacksOptions,
    UpdateTarget,
};
use windsys_core::progress::BuildEvent;
use windsys_core::scanner::scan_source_image_appx as core_scan_appx;
use windsys_core::tools::find_workflow_tools;
use windsys_core::wim_engine::{run_build_pipeline, BuildRequest};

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
            return Err(
                "构建请求完整性校验失败（SHA-256 不匹配），疑似文件被篡改，已拒绝执行。".into(),
            );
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
pub fn generate_build_command(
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
pub fn run_workflow_task(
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
        "check_updates" | "rebuild_toolbox" | "update_tools" | "update_packs" | "update_toolbox"
        | "update_all" => {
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
                        code: if ok {
                            0
                        } else if was_cancelled {
                            -2
                        } else {
                            1
                        },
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
pub fn cancel_workflow_task(
    task_id: String,
    registry: State<'_, TaskRegistry>,
) -> Result<bool, String> {
    registry.cancel(&task_id)
}

#[tauri::command]
pub async fn scan_source_image_appx(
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
pub fn launch_elevated_build(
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
    let canonical_root =
        strip_win_verbatim_prefix(&root.canonicalize().unwrap_or_else(|_| root.clone()));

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
pub fn read_build_progress(state: State<'_, AppState>) -> Result<Value, String> {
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

        assert!(
            validate_and_parse_worker_request(&raw, Some(&digest), Some(r"D:\WindsysForYou"))
                .is_ok()
        );

        let tampered = raw.replace(r"D:\\WindsysForYou", r"C:\\Evil");
        assert_ne!(tampered, raw);
        assert!(
            validate_and_parse_worker_request(&tampered, Some(&digest), Some(r"D:\WindsysForYou"))
                .is_err()
        );

        let evil_digest = windsys_core::ipc::sha256_hex(tampered.as_bytes());
        assert!(validate_and_parse_worker_request(
            &tampered,
            Some(&evil_digest),
            Some(r"D:\WindsysForYou")
        )
        .is_err());

        assert!(validate_and_parse_worker_request(&raw, Some(""), None).is_err());
    }
}
