use super::inspect::{convert_to_safe_import_id, inspect_wtdr_pack_archive};
use super::{
    format_wtdr_timing_label, is_supported_run_ext, matches_builtin_core_pack_file,
    reject_any_vbs_in_dir, ImportRequest,
};
use crate::encoding::{
    encode_gbk_checked, read_text_auto_encoding, write_text_gbk, write_text_utf8_nobom,
};
use crate::pack_builder::{extract_archive_7z, new_wtdr_pack};
use crate::profiles::{
    is_builtin_profile, is_safe_profile_name, read_yaml_as_json, safe_profile_path,
    write_profile_yaml_guarded,
};
use crate::toolbox_builder::{
    copy_dir_recursive, is_builtin_toolbox_id, load_effective_toolbox_catalog,
    remove_custom_toolbox_entry, upsert_custom_toolbox_entry,
};
use chrono::Local;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

fn sanitize_wtdr_pack_filename(
    src: &Path,
    safe_id: &str,
    repo_root: &Path,
    existing_manifest: &[Value],
) -> String {
    let is_pack_ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("pack"))
        .unwrap_or(false);
    let fallback = if is_pack_ext {
        format!("Custom_{safe_id}.Pack")
    } else {
        format!("Custom_{safe_id}_Pack.7z")
    };

    let raw_leaf = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if raw_leaf.is_empty()
        || raw_leaf.contains("..")
        || raw_leaf.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\r', '\n', '\0'])
    {
        return fallback;
    }

    let mut candidate = raw_leaf.to_string();
    let lower = candidate.to_ascii_lowercase();
    if !lower.ends_with(".pack") && !lower.ends_with("_pack.7z") {
        let stem = Path::new(&candidate)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(safe_id);
        candidate = format!("{stem}_Pack.7z");
    }

    // Ensure Pack_Config.ini (GBK / CP936) can encode the filename losslessly
    let (_, had_unmappable) = encode_gbk_checked(&candidate);
    if had_unmappable {
        candidate = fallback.clone();
    }

    if matches_builtin_core_pack_file(repo_root, &candidate) {
        candidate = format!("Custom_{candidate}");
        if matches_builtin_core_pack_file(repo_root, &candidate) {
            candidate = fallback.clone();
        }
    }

    let owned_by_other = existing_manifest.iter().any(|x| {
        let xf = x.get("file").and_then(Value::as_str).unwrap_or("");
        let xi = x.get("id").and_then(Value::as_str).unwrap_or("");
        xf.eq_ignore_ascii_case(&candidate) && !xi.eq_ignore_ascii_case(safe_id)
    });
    if owned_by_other {
        candidate = fallback;
    }
    candidate
}

fn format_wtdr_run_task(path: &str, args: &str, hide_window: bool, no_wait: bool) -> String {
    let hide_flag = if hide_window { "1" } else { "" };
    if no_wait {
        format!("R|{path}|{args}|{hide_flag}|1")
    } else if hide_window {
        format!("R|{path}|{args}|1")
    } else if !args.is_empty() {
        format!("R|{path}|{args}")
    } else {
        format!("R|{path}")
    }
}

fn validate_direct_wtdr_token(raw: &str, field_name: &str) -> Result<(), String> {
    if raw.contains(['\r', '\n', '\0', '|']) {
        return Err(format!("{field_name} 不能包含换行符、空字符或竖线 (|)。"));
    }
    Ok(())
}

pub fn read_custom_packs_manifest(repo_root: &Path) -> Vec<Value> {
    let manifest_path = repo_root.join(r"assets\packs\custom-packs-manifest.json");
    if !manifest_path.is_file() {
        return Vec::new();
    }
    let Ok(raw) = read_text_auto_encoding(&manifest_path) else {
        return Vec::new();
    };
    serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

pub fn write_custom_packs_manifest(repo_root: &Path, items: &[Value]) -> Result<(), String> {
    let manifest_path = repo_root.join(r"assets\packs\custom-packs-manifest.json");
    let json = serde_json::to_string_pretty(&Value::Array(items.to_vec()))
        .map_err(|e| e.to_string())?;
    write_text_utf8_nobom(&manifest_path, &format!("{json}\r\n"))
}

pub fn add_custom_pack_to_profile(
    repo_root: &Path,
    profile_name: &str,
    pack_entry: Value,
) -> Result<(), String> {
    let clean = profile_name
        .trim()
        .trim_end_matches(".yaml")
        .trim_end_matches(".YAML")
        .trim();
    if clean.is_empty() || !is_safe_profile_name(clean) || is_builtin_profile(clean) {
        return Ok(());
    }
    let prof_path = repo_root.join("profiles").join(format!("{clean}.yaml"));
    if !prof_path.is_file() {
        return Ok(());
    }
    let mut prof = read_yaml_as_json(&prof_path)?;
    let entry_file = pack_entry.get("file").and_then(Value::as_str).unwrap_or("");
    if let Some(packs_obj) = prof.get_mut("packs").and_then(Value::as_object_mut) {
        let mut new_list = Vec::new();
        if let Some(existing) = packs_obj.get("customPacks").and_then(Value::as_array) {
            for e in existing {
                let ef = e
                    .as_str()
                    .or_else(|| e.get("file").and_then(Value::as_str))
                    .unwrap_or("");
                if !ef.eq_ignore_ascii_case(entry_file) {
                    new_list.push(e.clone());
                }
            }
        }
        new_list.push(pack_entry);
        packs_obj.insert("customPacks".into(), Value::Array(new_list));
        // Preserves `# Windsys-Base-Profile:` lineage header and built-in guard
        write_profile_yaml_guarded(repo_root, clean, &prof, None)?;
    }
    Ok(())
}

pub fn remove_custom_pack_from_profiles(
    repo_root: &Path,
    file_name: &str,
    pack_id: &str,
    profile_name: Option<&str>,
) -> Result<(), String> {
    let profiles_dir = repo_root.join("profiles");
    if !profiles_dir.is_dir() {
        return Ok(());
    }
    let targets: Vec<PathBuf> = if let Some(pn) = profile_name.filter(|s| !s.trim().is_empty()) {
        match safe_profile_path(repo_root, pn) {
            Ok(p) if p.is_file() => vec![p],
            _ => Vec::new(),
        }
    } else {
        fs::read_dir(&profiles_dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|s| s.to_str())
                                .map(|s| s.eq_ignore_ascii_case("yaml"))
                                .unwrap_or(false)
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let custom_id_key = format!("custom:{}", pack_id.to_ascii_lowercase());
    let custom_file_key = format!("custom:{}", file_name.to_ascii_lowercase());

    for pf in targets {
        let stem = pf.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if is_builtin_profile(stem) {
            continue;
        }
        let Ok(mut prof) = read_yaml_as_json(&pf) else {
            continue;
        };
        let mut changed = false;
        if let Some(packs_obj) = prof.get_mut("packs").and_then(Value::as_object_mut) {
            if let Some(existing) = packs_obj.get("customPacks").and_then(Value::as_array) {
                let mut list_changed = false;
                let kept: Vec<Value> = existing
                    .iter()
                    .filter(|e| {
                        let ef = e
                            .as_str()
                            .or_else(|| e.get("file").and_then(Value::as_str))
                            .unwrap_or("");
                        let eid = e.get("id").and_then(Value::as_str).unwrap_or("");
                        if ef.eq_ignore_ascii_case(file_name)
                            || (!pack_id.is_empty() && eid.eq_ignore_ascii_case(pack_id))
                        {
                            list_changed = true;
                            false
                        } else {
                            true
                        }
                    })
                    .cloned()
                    .collect();
                if list_changed {
                    packs_obj.insert("customPacks".into(), Value::Array(kept));
                    changed = true;
                }
            }
            if let Some(order_arr) = packs_obj.get("packOrder").and_then(Value::as_array) {
                let mut order_changed = false;
                let kept_order: Vec<Value> = order_arr
                    .iter()
                    .filter(|v| {
                        let s = v.as_str().unwrap_or("").trim();
                        if s.eq_ignore_ascii_case(&custom_id_key)
                            || s.eq_ignore_ascii_case(&custom_file_key)
                            || s.eq_ignore_ascii_case(file_name)
                        {
                            order_changed = true;
                            false
                        } else {
                            true
                        }
                    })
                    .cloned()
                    .collect();
                if order_changed {
                    packs_obj.insert("packOrder".into(), Value::Array(kept_order));
                    changed = true;
                }
            }
        }
        if changed {
            write_profile_yaml_guarded(repo_root, stem, &prof, None)?;
        }
    }
    Ok(())
}

pub fn sanitize_cmd_token(raw: &str, field_name: &str, forbid_quotes: bool) -> Result<String, String> {
    if raw.contains(['\r', '\n', '\0']) {
        return Err(format!("{field_name} 不能包含换行符或空字符。"));
    }
    if forbid_quotes && raw.contains('"') {
        return Err(format!("{field_name} 不能包含双引号。"));
    }
    // Escape `%` to `%%` to prevent unintended batch environment variable expansion in install.cmd
    Ok(raw.replace('%', "%%"))
}

pub fn import_custom_software(
    repo_root: &Path,
    req: &ImportRequest,
    seven_zip_path: Option<&Path>,
) -> Result<Value, String> {
    let src = Path::new(&req.source_path);
    if !src.exists() {
        return Err(format!("Source path does not exist: {}", src.display()));
    }
    if !matches!(
        req.mode.as_str(),
        "portable_toolbox" | "silent_install" | "manual_installer" | "import_wtdr_pack"
    ) {
        return Err(format!("Unsupported import mode: {}", req.mode));
    }

    let safe_id = match req.id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(custom) => convert_to_safe_import_id(custom),
        None => convert_to_safe_import_id(&req.name),
    };
    let is_dir = src.is_dir();

    if req.mode == "import_wtdr_pack" {
        if is_dir {
            return Err("原样导入 WTDR.Pack 仅支持 .Pack 或 *_Pack.7z 文件。".into());
        }
        let ext_low = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext_low != "pack" && ext_low != "7z" {
            return Err("原样导入 WTDR.Pack 仅支持 .Pack 或 .7z 后缀。".into());
        }
        let sz = seven_zip_path
            .filter(|p| p.is_file())
            .ok_or_else(|| "需要 7z.exe 才能校验 WTDR.Pack 软件包。".to_string())?;
        let (meta_opt, has_vbs_warning, _) =
            inspect_wtdr_pack_archive(src, Some(sz), ext_low == "pack")?;
        if has_vbs_warning {
            return Err("出于安全与 Win11 兼容性规范，该 WTDR.Pack 内含 .vbs 脚本，已拒绝导入镜像。".into());
        }
        let Some(meta) = meta_opt else {
            return Err("所选压缩包不含 @@Pack@@\\Config.ini，不是有效的 WTDR.Pack 软件包。".into());
        };

        let existing_manifest = read_custom_packs_manifest(repo_root);
        let out_file = sanitize_wtdr_pack_filename(src, &safe_id, repo_root, &existing_manifest);
        let packs_dir = repo_root.join(r"assets\packs");
        fs::create_dir_all(&packs_dir).map_err(|e| e.to_string())?;
        let out_path = packs_dir.join(&out_file);

        let same_path = src
            .canonicalize()
            .ok()
            .zip(out_path.canonicalize().ok())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if !same_path {
            fs::copy(src, &out_path).map_err(|e| format!("复制 WTDR.Pack 失败: {e}"))?;
        }

        let run_timing = match req
            .run_timing
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some("deploy") => "deploy",
            Some("desktop") => "desktop",
            Some("pack_default") => "pack_default",
            Some(other) => {
                return Err(format!(
                    "不支持的执行时机 '{other}'（可选 pack_default / deploy / desktop）。"
                ));
            }
            None => {
                if req.first_desktop == Some(true) {
                    "desktop"
                } else {
                    "pack_default"
                }
            }
        };
        let first_desktop = run_timing == "desktop"
            || (run_timing == "pack_default" && meta.run_timing.trim() == "2");
        let os_update = req.os_update.unwrap_or(false);
        let desc = req
            .description
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if !meta.title.trim().is_empty() {
                    format!(
                        "自定义 WTDR.Pack · 包内时机：{}",
                        format_wtdr_timing_label(&meta.run_timing)
                    )
                } else {
                    "用户导入的自定义 WTDR.Pack 软件包".into()
                }
            });

        let mut manifest: Vec<Value> = existing_manifest
            .into_iter()
            .filter(|x| {
                !x.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .eq_ignore_ascii_case(&safe_id)
            })
            .collect();
        manifest.push(json!({
            "id": safe_id,
            "file": out_file,
            "title": req.name,
            "description": desc,
            "sourceKind": "wtdr_pack",
            "silentArgs": "",
            "mainFile": r"@@Pack@@\Config.ini",
            "runTiming": run_timing,
            "firstDesktop": first_desktop,
            "osUpdate": os_update,
            "hasVbsWarning": has_vbs_warning,
            "packMeta": meta,
            "importedAt": Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
        }));
        write_custom_packs_manifest(repo_root, &manifest)?;

        if let Some(pn) = req.profile_name.as_deref().filter(|s| !s.trim().is_empty()) {
            add_custom_pack_to_profile(
                repo_root,
                pn,
                json!({
                    "id": safe_id,
                    "file": out_file,
                    "title": req.name,
                    "runTiming": run_timing,
                    "firstDesktop": first_desktop,
                    "osUpdate": os_update
                }),
            )?;
        }

        return Ok(json!({
            "Ok": true,
            "Kind": "pack",
            "Id": safe_id,
            "File": out_file,
            "Path": crate::encoding::strip_win_verbatim_prefix(&out_path),
            "Mode": req.mode,
            "Name": req.name,
            "RunTiming": run_timing,
            "FirstDesktop": first_desktop,
            "OsUpdate": os_update
        }));
    }

    if req.mode == "silent_install" {
        if !is_dir
            && src
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("vbs"))
                .unwrap_or(false)
        {
            return Err("出于安全与 Win11 兼容性规范，不支持将 .vbs 脚本封装导入镜像。".into());
        }
        let sz = seven_zip_path
            .filter(|p| p.is_file())
            .ok_or_else(|| "7z.exe is required to package silent_install WTDR.Pack.".to_string())?;
        let stage_dir = repo_root
            .join("work")
            .join(format!("_custom_pack_stage_{safe_id}"));
        if stage_dir.exists() {
            let _ = fs::remove_dir_all(&stage_dir);
        }
        let meta_payload = stage_dir.join("@@Pack@@");
        fs::create_dir_all(&meta_payload).map_err(|e| e.to_string())?;

        let result = (|| -> Result<Value, String> {
            let mut main_file: String;
            if is_dir {
                copy_dir_recursive(src, &meta_payload)?;
                main_file = req.target_exe.clone().unwrap_or_default();
            } else {
                let ext = src
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "zip" || ext == "7z" {
                    extract_archive_7z(sz, src, &meta_payload)?;
                    main_file = req.target_exe.clone().unwrap_or_default();
                } else {
                    let leaf = src
                        .file_name()
                        .ok_or_else(|| "Invalid source filename".to_string())?;
                    fs::copy(src, meta_payload.join(leaf)).map_err(|e| e.to_string())?;
                    main_file = leaf.to_string_lossy().to_string();
                }
            }

            reject_any_vbs_in_dir(&meta_payload)?;

            if main_file.trim().is_empty() {
                main_file = WalkDir::new(&meta_payload)
                    .into_iter()
                    .filter_map(Result::ok)
                    .find(|e| {
                        if !e.file_type().is_file() {
                            return false;
                        }
                        let ext = e
                            .path()
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        is_supported_run_ext(&ext)
                    })
                    .and_then(|e| {
                        e.path()
                            .strip_prefix(&meta_payload)
                            .ok()
                            .map(|r| r.to_string_lossy().replace('/', "\\"))
                    })
                    .unwrap_or_default();
            }
            main_file = main_file.trim().replace('/', "\\");
            if main_file.is_empty() {
                return Err("无法确定要执行的主程序或脚本文件。".into());
            }
            if main_file.contains("..") || Path::new(&main_file).is_absolute() {
                return Err(format!("非法安装程序路径: {main_file}"));
            }
            let main_ext = Path::new(&main_file)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if main_ext == "vbs" {
                return Err("出于安全与 Win11 兼容性规范，不支持将 .vbs 脚本封装导入镜像。".into());
            }

            let mut args_clean = req.silent_args.as_deref().unwrap_or("").trim().to_string();
            let run_timing = match req
                .run_timing
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some("deploy") => "deploy",
                Some("desktop") => "desktop",
                Some("pack_default") => {
                    if req.first_desktop == Some(true) {
                        "desktop"
                    } else {
                        "deploy"
                    }
                }
                Some(other) => {
                    return Err(format!(
                        "不支持的执行时机 '{other}'（可选 deploy / desktop）。"
                    ));
                }
                None => {
                    if req.first_desktop == Some(true) {
                        "desktop"
                    } else {
                        "deploy"
                    }
                }
            };
            let first_desktop = run_timing == "desktop";
            let os_update = req.os_update.unwrap_or(false);
            let hide_window = req.hide_window.unwrap_or(true);
            let no_wait = req.no_wait.unwrap_or(false);

            let (after_task, source_kind) = match main_ext.as_str() {
                "msix" | "appx" | "appxbundle" => {
                    validate_direct_wtdr_token(&main_file, "主文件名")?;
                    validate_direct_wtdr_token(&args_clean, "运行参数")?;
                    (
                        format_wtdr_run_task(&main_file, &args_clean, hide_window, no_wait),
                        "appx",
                    )
                }
                "msi" => {
                    let safe_main = sanitize_cmd_token(&main_file, "主安装文件名", true)?;
                    if args_clean.is_empty() {
                        args_clean = "/qn /norestart".into();
                    }
                    let safe_args = sanitize_cmd_token(&args_clean, "静默参数", false)?;
                    let cmd_body = format!(
                        "@echo off\r\ncd /d \"%~dp0\"\r\nmsiexec.exe /i \"%~dp0{safe_main}\" {safe_args}\r\n"
                    );
                    write_text_gbk(&meta_payload.join("_wfy_run.cmd"), &cmd_body)?;
                    (
                        format_wtdr_run_task("_wfy_run.cmd", "", hide_window, no_wait),
                        "executable",
                    )
                }
                "cmd" | "bat" => {
                    let safe_main = sanitize_cmd_token(&main_file, "脚本文件名", true)?;
                    let safe_args = sanitize_cmd_token(&args_clean, "运行参数", false)?;
                    let args_suffix = if safe_args.is_empty() {
                        String::new()
                    } else {
                        format!(" {safe_args}")
                    };
                    let cmd_body = format!(
                        "@echo off\r\ncd /d \"%~dp0\"\r\ncall \"%~dp0{safe_main}\"{args_suffix}\r\n"
                    );
                    write_text_gbk(&meta_payload.join("_wfy_run.cmd"), &cmd_body)?;
                    (
                        format_wtdr_run_task("_wfy_run.cmd", "", hide_window, no_wait),
                        "script",
                    )
                }
                "ps1" => {
                    let safe_main = sanitize_cmd_token(&main_file, "脚本文件名", true)?;
                    let safe_args = sanitize_cmd_token(&args_clean, "运行参数", false)?;
                    let win_style = if hide_window {
                        " -WindowStyle Hidden"
                    } else {
                        ""
                    };
                    let args_suffix = if safe_args.is_empty() {
                        String::new()
                    } else {
                        format!(" {safe_args}")
                    };
                    let cmd_body = format!(
                        "@echo off\r\ncd /d \"%~dp0\"\r\n\"%SystemDrive%\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -ExecutionPolicy Bypass{win_style} -File \"%~dp0{safe_main}\"{args_suffix}\r\n"
                    );
                    write_text_gbk(&meta_payload.join("_wfy_run.cmd"), &cmd_body)?;
                    (
                        format_wtdr_run_task("_wfy_run.cmd", "", hide_window, no_wait),
                        "script",
                    )
                }
                "reg" => {
                    let safe_main = sanitize_cmd_token(&main_file, "注册表文件名", true)?;
                    let cmd_body =
                        format!("@echo off\r\nreg.exe import \"%~dp0{safe_main}\"\r\n");
                    write_text_gbk(&meta_payload.join("_wfy_run.cmd"), &cmd_body)?;
                    (
                        format_wtdr_run_task("_wfy_run.cmd", "", hide_window, no_wait),
                        "script",
                    )
                }
                _ => {
                    let safe_main = sanitize_cmd_token(&main_file, "主安装文件名", true)?;
                    let safe_args = sanitize_cmd_token(&args_clean, "静默参数", false)?;
                    let args_suffix = if safe_args.is_empty() {
                        String::new()
                    } else {
                        format!(" {safe_args}")
                    };
                    let cmd_body = format!(
                        "@echo off\r\ncd /d \"%~dp0\"\r\n\"%~dp0{safe_main}\"{args_suffix}\r\n"
                    );
                    write_text_gbk(&meta_payload.join("_wfy_run.cmd"), &cmd_body)?;
                    (
                        format_wtdr_run_task("_wfy_run.cmd", "", hide_window, no_wait),
                        "executable",
                    )
                }
            };

            let out_file = format!("Custom_{safe_id}_Pack.7z");
            let out_path = repo_root.join(r"assets\packs").join(&out_file);
            let wtdr_run_timing = if first_desktop { "2" } else { "" };

            new_wtdr_pack(
                &stage_dir,
                &out_path,
                &req.name,
                sz,
                "",
                "X64",
                "",
                wtdr_run_timing,
                &[],
                &[after_task],
            )?;

            let mut manifest: Vec<Value> = read_custom_packs_manifest(repo_root)
                .into_iter()
                .filter(|x| {
                    !x.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .eq_ignore_ascii_case(&safe_id)
                })
                .collect();
            let desc = req
                .description
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("用户导入任务 ({main_file})"));
            manifest.push(json!({
                "id": safe_id,
                "file": out_file,
                "title": req.name,
                "description": desc,
                "sourceKind": source_kind,
                "silentArgs": args_clean,
                "mainFile": main_file,
                "runTiming": run_timing,
                "hideWindow": hide_window,
                "noWait": no_wait,
                "firstDesktop": first_desktop,
                "osUpdate": os_update,
                "importedAt": Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
            }));
            write_custom_packs_manifest(repo_root, &manifest)?;

            if let Some(pn) = req.profile_name.as_deref().filter(|s| !s.trim().is_empty()) {
                add_custom_pack_to_profile(
                    repo_root,
                    pn,
                    json!({
                        "id": safe_id,
                        "file": out_file,
                        "title": req.name,
                        "runTiming": run_timing,
                        "firstDesktop": first_desktop,
                        "osUpdate": os_update
                    }),
                )?;
            }

            Ok(json!({
                "Ok": true,
                "Kind": "pack",
                "Id": safe_id,
                "File": out_file,
                "Path": crate::encoding::strip_win_verbatim_prefix(&out_path),
                "Mode": req.mode,
                "Name": req.name,
                "RunTiming": run_timing,
                "FirstDesktop": first_desktop,
                "OsUpdate": os_update
            }))
        })();

        let _ = fs::remove_dir_all(&stage_dir);
        return result;
    }

    // portable_toolbox or manual_installer
    if !is_dir
        && src
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("vbs"))
            .unwrap_or(false)
    {
        return Err("出于安全与 Win11 兼容性规范，不支持将 .vbs 脚本导入工具箱。".into());
    }
    if is_builtin_toolbox_id(repo_root, &safe_id)? {
        return Err(format!(
            "ID '{safe_id}' 与内置工具箱条目冲突，请更改 ID 或使用「手动替换」功能。"
        ));
    }
    let custom_dir = repo_root.join(r"assets\toolbox-custom").join(&safe_id);
    if custom_dir.exists() {
        let _ = fs::remove_dir_all(&custom_dir);
    }
    fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;

    let copy_and_check = (|| -> Result<(), String> {
        if req.mode == "portable_toolbox" {
            if is_dir {
                copy_dir_recursive(src, &custom_dir)?;
            } else {
                let ext = src
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "zip" || ext == "7z" {
                    let sz = seven_zip_path
                        .filter(|p| p.is_file())
                        .ok_or_else(|| "7z.exe is required to extract archive.".to_string())?;
                    extract_archive_7z(sz, src, &custom_dir)?;
                    flatten_single_wrapper_dir(&custom_dir, None)?;
                } else {
                    let leaf = src
                        .file_name()
                        .ok_or_else(|| "Invalid source filename".to_string())?;
                    fs::copy(src, custom_dir.join(leaf)).map_err(|e| e.to_string())?;
                }
            }
        } else if is_dir {
            copy_dir_recursive(src, &custom_dir)?;
        } else {
            let leaf = src
                .file_name()
                .ok_or_else(|| "Invalid source filename".to_string())?;
            fs::copy(src, custom_dir.join(leaf)).map_err(|e| e.to_string())?;
        }
        reject_any_vbs_in_dir(&custom_dir)?;
        Ok(())
    })();
    if let Err(e) = copy_and_check {
        let _ = fs::remove_dir_all(&custom_dir);
        return Err(e);
    }

    let resolved_exe = if let Some(te) = req.target_exe.as_deref().filter(|s| !s.trim().is_empty()) {
        let norm = te.replace('/', "\\").trim_start_matches('\\').to_string();
        if !Path::new(&norm).is_absolute() && custom_dir.join(&norm).is_file() {
            norm
        } else {
            Path::new(&norm)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&norm)
                .to_string()
        }
    } else if !is_dir
        && matches!(
            src.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .as_deref(),
            Some("exe") | Some("msi")
        )
    {
        src.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    } else {
        let mut cands: Vec<(u64, String)> = WalkDir::new(&custom_dir)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                if !e.file_type().is_file() {
                    return false;
                }
                let ext = e
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                ext == "exe" || ext == "msi"
            })
            .map(|e| {
                (
                    e.metadata().map(|m| m.len()).unwrap_or(0),
                    e.file_name().to_string_lossy().to_string(),
                )
            })
            .collect();
        cands.sort_by_key(|b| std::cmp::Reverse(b.0));
        cands.into_iter().next().map(|x| x.1).unwrap_or_default()
    };

    let lnk = req
        .shortcut_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if req.mode == "manual_installer" {
                format!("{} (手动安装)", req.name)
            } else {
                req.name.clone()
            }
        });

    let desc_text = req
        .description
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if req.mode == "manual_installer" {
                "用户导入安装包（装机后手动双击运行安装）。".into()
            } else {
                "用户导入便携工具。".into()
            }
        });

    let category = req
        .category
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("custom");

    // Store user-imported toolbox entries in Git-ignored assets/toolbox-custom/toolbox-user.json
    // so Git-tracked catalog/toolbox-catalog.yaml is never dirtied.
    upsert_custom_toolbox_entry(
        repo_root,
        json!({
            "id": safe_id,
            "name": req.name,
            "shortcutName": lnk,
            "category": category,
            "enabled": true,
            "sourceType": "user_imported",
            "importMode": req.mode,
            "customRelPath": safe_id,
            "targetSubDir": format!(r"Custom\{safe_id}"),
            "targetExe": resolved_exe,
            "description": desc_text
        }),
    )?;

    Ok(json!({
        "Ok": true,
        "Kind": "toolbox",
        "Id": safe_id,
        "Mode": req.mode,
        "Name": req.name,
        "TargetExe": resolved_exe,
        "Path": crate::encoding::strip_win_verbatim_prefix(&custom_dir)
    }))
}

pub fn flatten_single_wrapper_dir(dir: &Path, expected_exe: Option<&str>) -> Result<(), String> {
    if let Some(exe) = expected_exe.filter(|s| !s.trim().is_empty()) {
        if dir.join(exe).is_file() {
            return Ok(());
        }
    }
    let entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        let inner = entries[0].path();
        // Move wrapper to a unique temporary sibling name first so nested same-name dirs
        // like `App/App/tool.exe` never collide with `inner` when renamed into `dir`.
        let tmp_inner = dir.join(format!(
            "__ws_flatten_{}_{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::rename(&inner, &tmp_inner).map_err(|e| e.to_string())?;
        let move_res = (|| -> Result<(), String> {
            for item in fs::read_dir(&tmp_inner).map_err(|e| e.to_string())?.flatten() {
                let dst = dir.join(item.file_name());
                fs::rename(item.path(), &dst).map_err(|e| e.to_string())?;
            }
            Ok(())
        })();
        if move_res.is_ok() {
            let _ = fs::remove_dir_all(&tmp_inner);
        }
        move_res?;
    }
    Ok(())
}

pub fn remove_custom_software(
    repo_root: &Path,
    id: &str,
    kind: &str,
    profile_name: Option<&str>,
) -> Result<Value, String> {
    let safe_id = convert_to_safe_import_id(id);
    if kind == "toolbox" {
        // Strictly reject deleting built-in entries; only allow deleting user_imported entries.
        if is_builtin_toolbox_id(repo_root, &safe_id)? || is_builtin_toolbox_id(repo_root, id)? {
            return Err(format!("内置工具箱条目 '{id}' 不可删除。"));
        }
        let removed_overlay = remove_custom_toolbox_entry(repo_root, &safe_id)?;

        // Also clean up any legacy user_imported entry if previously written into toolbox-catalog.yaml
        let mut removed_legacy = false;
        let tb_path = repo_root.join(r"catalog\toolbox-catalog.yaml");
        if tb_path.is_file() {
            let mut tb_obj = read_yaml_as_json(&tb_path)?;
            if let Some(arr) = tb_obj.get("tools").and_then(Value::as_array) {
                let has_user_entry = arr.iter().any(|t| {
                    t.get("sourceType").and_then(Value::as_str) == Some("user_imported")
                        && t.get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .eq_ignore_ascii_case(&safe_id)
                });
                if has_user_entry {
                    let kept: Vec<Value> = arr
                        .iter()
                        .filter(|t| {
                            !(t.get("sourceType").and_then(Value::as_str) == Some("user_imported")
                                && t.get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .eq_ignore_ascii_case(&safe_id))
                        })
                        .cloned()
                        .collect();
                    tb_obj["tools"] = Value::Array(kept);
                    crate::profiles::write_json_as_yaml(&tb_path, &tb_obj)?;
                    removed_legacy = true;
                }
            }
        }
        let dir = repo_root.join(r"assets\toolbox-custom").join(&safe_id);
        let cache_dir = repo_root.join(r"assets\toolbox-cache").join(&safe_id);
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        if cache_dir.exists() && (removed_overlay || removed_legacy) {
            let _ = fs::remove_dir_all(&cache_dir);
        }
        Ok(json!({ "Ok": true, "Kind": "toolbox", "Id": safe_id }))
    } else if kind == "pack" {
        let existing_manifest = read_custom_packs_manifest(repo_root);
        let matched_file = existing_manifest
            .iter()
            .find(|x| {
                let xi = x.get("id").and_then(Value::as_str).unwrap_or("");
                xi.eq_ignore_ascii_case(&safe_id) || xi.eq_ignore_ascii_case(id)
            })
            .and_then(|x| x.get("file").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let file_name = matched_file.unwrap_or_else(|| format!("Custom_{safe_id}_Pack.7z"));
        if file_name.contains("..") || file_name.contains(['/', '\\', ':', '\r', '\n', '\0']) {
            return Err(format!("拒绝删除非法文件名: {file_name}"));
        }
        if matches_builtin_core_pack_file(repo_root, &file_name) {
            return Err(format!("拒绝删除内置核心软件包 '{file_name}'。"));
        }
        let pack_path = repo_root.join(r"assets\packs").join(&file_name);
        if pack_path.exists() {
            let _ = fs::remove_file(&pack_path);
        }
        let manifest: Vec<Value> = existing_manifest
            .into_iter()
            .filter(|x| {
                let xi = x.get("id").and_then(Value::as_str).unwrap_or("");
                !xi.eq_ignore_ascii_case(&safe_id) && !xi.eq_ignore_ascii_case(id)
            })
            .collect();
        write_custom_packs_manifest(repo_root, &manifest)?;
        remove_custom_pack_from_profiles(repo_root, &file_name, &safe_id, profile_name)?;
        Ok(json!({ "Ok": true, "Kind": "pack", "Id": safe_id, "File": file_name }))
    } else {
        Err(format!("Invalid kind '{kind}' (expected 'toolbox' or 'pack')."))
    }
}

pub fn get_custom_software_inventory(repo_root: &Path) -> Result<Value, String> {
    let tb_imported: Vec<Value> = load_effective_toolbox_catalog(repo_root)
        .ok()
        .and_then(|v| {
            v.get("tools").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter(|t| t.get("sourceType").and_then(Value::as_str) == Some("user_imported"))
                    .cloned()
                    .collect()
            })
        })
        .unwrap_or_default();
    let packs = read_custom_packs_manifest(repo_root);
    Ok(json!({
        "ToolboxItems": tb_imported,
        "CustomPacks": packs
    }))
}

#[cfg(test)]
mod tests {
    use super::super::inspect::inspect_software_import_source;
    use super::*;
    use crate::tools::silent_command;
    use std::process::Stdio;

    #[test]
    fn flattens_nested_same_name_wrapper_dir() {
        let tmp = std::env::temp_dir().join(format!("ws_flat_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join(r"App\App")).unwrap();
        fs::write(tmp.join(r"App\App\tool.exe"), b"MZ").unwrap();
        flatten_single_wrapper_dir(&tmp, None).unwrap();
        assert!(tmp.join(r"App\tool.exe").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sanitizes_cmd_injection_and_percent_expansion() {
        assert!(sanitize_cmd_token("ok.exe\r\ncalc", "main", true).is_err());
        assert!(sanitize_cmd_token("bad\"name.exe", "main", true).is_err());
        assert_eq!(
            sanitize_cmd_token("My%20App.exe", "main", true).unwrap(),
            "My%%20App.exe"
        );
        assert_eq!(
            sanitize_cmd_token("/D=%TEMP%", "args", false).unwrap(),
            "/D=%%TEMP%%"
        );
    }

    #[test]
    fn formats_wtdr_run_tasks_properly() {
        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", true, false), "R|_wfy_run.cmd||1");
        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", true, true), "R|_wfy_run.cmd||1|1");
        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", false, true), "R|_wfy_run.cmd|||1");
        assert_eq!(format_wtdr_run_task("app.msix", "-WSET_Provisioned", false, false), "R|app.msix|-WSET_Provisioned");
        assert_eq!(format_wtdr_run_task("app.exe", "", false, false), "R|app.exe");
    }

    #[test]
    fn imports_wtdr_pack_scripts_and_removes_real_filename() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let tools = crate::tools::find_workflow_tools(&repo_root);
        let Some(sz) = tools.seven_zip_path.as_deref() else {
            return;
        };
        let tmp = std::env::temp_dir().join(format!("ws_imp_e2e_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join(r"assets\packs")).unwrap();
        fs::create_dir_all(tmp.join("profiles")).unwrap();
        fs::create_dir_all(tmp.join(r"catalog")).unwrap();
        fs::write(
            tmp.join(r"catalog\packs-catalog.yaml"),
            "packs:\n  - id: 7zip\n    packFilePattern: \"7Zip*_X64_Pack.7z\"\n    defaultPackFile: \"7Zip_X64_Pack.7z\"\n",
        )
        .unwrap();
        fs::write(
            tmp.join(r"profiles\my-branch.yaml"),
            "# Windsys-Base-Profile: pro-standard\nmeta:\n  code: Test\npacks:\n  customPacks: []\n  packOrder: []\n",
        )
        .unwrap();

        // Build synthetic .Pack with GBK Chinese Title + a .vbs file to confirm warning detection AND rejection
        let src_pack_stage = tmp.join("src_pack");
        let vbs_pack_out = tmp.join("BadSample.Pack");
        fs::create_dir_all(src_pack_stage.join("@@Pack@@")).unwrap();
        fs::write(src_pack_stage.join(r"@@Pack@@\helper.vbs"), b"WScript.Echo 1").unwrap();
        new_wtdr_pack(
            &src_pack_stage,
            &vbs_pack_out,
            "自定义中文包",
            sz,
            "Win11",
            "X64",
            "",
            "2",
            &[],
            &["R|run.exe|/S|1".into()],
        )
        .unwrap();

        let insp = inspect_software_import_source(&vbs_pack_out, Some(sz)).unwrap();
        assert!(insp.IsWtdrPack);
        assert!(insp.HasVbsWarning);
        assert_eq!(insp.SuggestedMode, "import_wtdr_pack");
        assert_eq!(insp.SuggestedName, "自定义中文包");
        assert_eq!(insp.WtdrPackMeta.as_ref().unwrap().run_timing, "2");

        // .Pack containing .vbs must be rejected on import
        assert!(import_custom_software(
            &tmp,
            &ImportRequest {
                source_path: vbs_pack_out.to_string_lossy().into_owned(),
                mode: "import_wtdr_pack".into(),
                name: "自定义中文包".into(),
                id: Some("bad-sample-pack".into()),
                category: None,
                target_exe: None,
                shortcut_name: None,
                silent_args: None,
                first_desktop: None,
                os_update: Some(true),
                run_timing: Some("pack_default".into()),
                hide_window: None,
                no_wait: None,
                profile_name: Some("my-branch".into()),
                description: None,
            },
            Some(sz),
        )
        .is_err());

        // Clean .Pack without .vbs imports normally
        let _ = fs::remove_file(src_pack_stage.join(r"@@Pack@@\helper.vbs"));
        let pack_out = tmp.join("MySample.Pack");
        new_wtdr_pack(
            &src_pack_stage,
            &pack_out,
            "自定义中文包",
            sz,
            "Win11",
            "X64",
            "",
            "2",
            &[],
            &["R|run.exe|/S|1".into()],
        )
        .unwrap();
        let clean_insp = inspect_software_import_source(&pack_out, Some(sz)).unwrap();
        assert!(!clean_insp.HasVbsWarning);

        let imp_res = import_custom_software(
            &tmp,
            &ImportRequest {
                source_path: pack_out.to_string_lossy().into_owned(),
                mode: "import_wtdr_pack".into(),
                name: "自定义中文包".into(),
                id: Some("my-sample".into()),
                category: None,
                target_exe: None,
                shortcut_name: None,
                silent_args: None,
                first_desktop: None,
                os_update: Some(true),
                run_timing: Some("pack_default".into()),
                hide_window: None,
                no_wait: None,
                profile_name: Some("my-branch".into()),
                description: None,
            },
            Some(sz),
        )
        .unwrap();
        assert_eq!(imp_res["File"], "MySample.Pack");
        assert!(tmp.join(r"assets\packs\MySample.Pack").is_file());

        // Test install.cmd preservation + _wfy_run.cmd wrapper
        let user_cmd = tmp.join("install.cmd");
        let user_cmd_bytes = b"@echo off\r\necho USER_INSTALL_MARKER\r\n";
        fs::write(&user_cmd, user_cmd_bytes).unwrap();
        let cmd_res = import_custom_software(
            &tmp,
            &ImportRequest {
                source_path: user_cmd.to_string_lossy().into_owned(),
                mode: "silent_install".into(),
                name: "用户脚本".into(),
                id: Some("user-script".into()),
                category: None,
                target_exe: None,
                shortcut_name: None,
                silent_args: Some("/flag".into()),
                first_desktop: None,
                os_update: Some(false),
                run_timing: Some("deploy".into()),
                hide_window: Some(true),
                no_wait: Some(true),
                profile_name: Some("my-branch".into()),
                description: None,
            },
            Some(sz),
        )
        .unwrap();
        let cmd_pack_path = tmp.join(r"assets\packs").join(cmd_res["File"].as_str().unwrap());
        let extracted = tmp.join("extracted_cmd");
        extract_archive_7z(sz, &cmd_pack_path, &extracted).unwrap();
        assert_eq!(fs::read(extracted.join(r"@@Pack@@\install.cmd")).unwrap(), user_cmd_bytes);
        let wrapper = read_text_auto_encoding(&extracted.join(r"@@Pack@@\_wfy_run.cmd")).unwrap();
        assert!(wrapper.contains("call \"%~dp0install.cmd\" /flag"));
        let cfg = read_text_auto_encoding(&extracted.join(r"@@Pack@@\Config.ini")).unwrap();
        assert!(cfg.contains("Task1=R|_wfy_run.cmd||1|1"));

        // Verify .ps1 wrapper uses full system powershell.exe path
        let user_ps1 = tmp.join("run.ps1");
        fs::write(&user_ps1, "Write-Host ok").unwrap();
        let ps_res = import_custom_software(
            &tmp,
            &ImportRequest {
                source_path: user_ps1.to_string_lossy().into_owned(),
                mode: "silent_install".into(),
                name: "PS脚本".into(),
                id: Some("ps-script".into()),
                category: None,
                target_exe: None,
                shortcut_name: None,
                silent_args: None,
                first_desktop: None,
                os_update: Some(false),
                run_timing: Some("deploy".into()),
                hide_window: Some(true),
                no_wait: Some(false),
                profile_name: None,
                description: None,
            },
            Some(sz),
        )
        .unwrap();
        let ps_extracted = tmp.join("extracted_ps");
        extract_archive_7z(
            sz,
            &tmp.join(r"assets\packs").join(ps_res["File"].as_str().unwrap()),
            &ps_extracted,
        )
        .unwrap();
        let ps_wrapper = read_text_auto_encoding(&ps_extracted.join(r"@@Pack@@\_wfy_run.cmd")).unwrap();
        assert!(ps_wrapper.contains(r"%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"));

        // Remove real .Pack file and verify profile customPacks + packOrder cleanup
        let mut prof_val = read_yaml_as_json(&tmp.join(r"profiles\my-branch.yaml")).unwrap();
        prof_val["packs"]["packOrder"] = json!(["custom:my-sample", "7zip"]);
        write_profile_yaml_guarded(&tmp, "my-branch", &prof_val, None).unwrap();

        let rem = remove_custom_software(&tmp, "my-sample", "pack", Some("my-branch")).unwrap();
        assert_eq!(rem["File"], "MySample.Pack");
        assert!(!tmp.join(r"assets\packs\MySample.Pack").exists());
        let after_prof = read_yaml_as_json(&tmp.join(r"profiles\my-branch.yaml")).unwrap();
        assert_eq!(after_prof["packs"]["packOrder"], json!(["7zip"]));

        // Ensure .vbs direct import, folder with .vbs, archive with .vbs, and portable_toolbox .vbs are all rejected
        let vbs_path = tmp.join("evil.vbs");
        fs::write(&vbs_path, b"MsgBox 1").unwrap();
        let base_req = |src: &Path, mode: &str, id: &str| ImportRequest {
            source_path: src.to_string_lossy().into_owned(),
            mode: mode.into(),
            name: "Bad".into(),
            id: Some(id.into()),
            category: None,
            target_exe: None,
            shortcut_name: None,
            silent_args: None,
            first_desktop: None,
            os_update: None,
            run_timing: None,
            hide_window: None,
            no_wait: None,
            profile_name: None,
            description: None,
        };
        assert!(import_custom_software(&tmp, &base_req(&vbs_path, "silent_install", "bad-vbs"), Some(sz)).is_err());
        assert!(import_custom_software(&tmp, &base_req(&vbs_path, "portable_toolbox", "bad-tb-vbs"), Some(sz)).is_err());

        let vbs_dir = tmp.join("dir_with_vbs");
        fs::create_dir_all(vbs_dir.join("sub")).unwrap();
        fs::write(vbs_dir.join("app.exe"), b"MZ").unwrap();
        fs::write(vbs_dir.join(r"sub\hidden.vbs"), b"MsgBox 1").unwrap();
        assert!(import_custom_software(&tmp, &base_req(&vbs_dir, "silent_install", "bad-dir-vbs"), Some(sz)).is_err());
        assert!(import_custom_software(&tmp, &base_req(&vbs_dir, "portable_toolbox", "bad-tb-dir-vbs"), Some(sz)).is_err());
        assert!(!tmp.join(r"assets\toolbox-custom\bad-tb-dir-vbs").exists());

        let vbs_archive = tmp.join("dir_with_vbs.7z");
        let st = silent_command(sz)
            .current_dir(&vbs_dir)
            .args(["a", "-t7z", "-y"])
            .arg(&vbs_archive)
            .arg("*")
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        assert!(import_custom_software(&tmp, &base_req(&vbs_archive, "silent_install", "bad-arch-vbs"), Some(sz)).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
