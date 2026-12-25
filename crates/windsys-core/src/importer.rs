use crate::encoding::{decode_text_auto, read_text_auto_encoding, write_text_gbk, write_text_utf8_nobom};
use crate::pack_builder::{extract_archive_7z, new_wtdr_pack};
use crate::profiles::{
    is_builtin_profile, is_safe_profile_name, read_yaml_as_json, safe_profile_path,
    write_profile_yaml_guarded,
};
use crate::toolbox_builder::{
    copy_dir_recursive, is_builtin_toolbox_id, load_effective_toolbox_catalog,
    remove_custom_toolbox_entry, upsert_custom_toolbox_entry,
};
use crate::tools::silent_command;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ImportInspection {
    pub Path: String,
    pub IsDirectory: bool,
    pub Kind: String,
    pub SuggestedMode: String,
    pub SuggestedSilentArgs: String,
    pub SuggestedName: String,
    pub SuggestedId: String,
    pub SignatureNote: String,
    pub CandidateExes: Vec<String>,
    pub SizeBytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub source_path: String,
    pub mode: String,
    pub name: String,
    pub id: Option<String>,
    pub category: Option<String>,
    pub target_exe: Option<String>,
    pub shortcut_name: Option<String>,
    pub silent_args: Option<String>,
    pub first_desktop: Option<bool>,
    pub os_update: Option<bool>,
    pub profile_name: Option<String>,
    pub description: Option<String>,
}

pub fn convert_to_safe_import_id(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let mut clean = out.trim_matches('-').to_string();
    if clean.is_empty() {
        clean = format!("custom-{}", Local::now().format("%Y%m%d%H%M%S"));
    }
    if clean.len() > 48 {
        clean = clean[..48].trim_end_matches('-').to_string();
    }
    clean
}

fn read_binary_sample_ascii(file_path: &Path, max_bytes: usize) -> String {
    let Ok(mut f) = File::open(file_path) else {
        return String::new();
    };
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn inspect_software_import_source(
    source_path: &Path,
    seven_zip_path: Option<&Path>,
) -> Result<ImportInspection, String> {
    if !source_path.exists() {
        return Err(format!("Import source not found: {}", source_path.display()));
    }
    let is_dir = source_path.is_dir();
    let base_name = if is_dir {
        source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("custom")
            .to_string()
    } else {
        source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom")
            .to_string()
    };
    let suggested_id = convert_to_safe_import_id(&base_name);
    let mut kind = "directory".to_string();
    let mut suggested_mode = "portable_toolbox".to_string();
    let mut suggested_args = String::new();
    let mut signature_note = "文件夹（建议作为便携工具导入工具箱）".to_string();
    let mut candidate_exes = Vec::new();
    let mut size_bytes = 0u64;

    if is_dir {
        let mut exes: Vec<(u64, String)> = Vec::new();
        for entry in WalkDir::new(source_path).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            size_bytes += len;
            if entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
            {
                if let Ok(rel) = entry.path().strip_prefix(source_path) {
                    exes.push((len, rel.to_string_lossy().replace('/', "\\")));
                }
            }
        }
        exes.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, r) in exes.into_iter().take(15) {
            candidate_exes.push(r);
        }
    } else {
        size_bytes = fs::metadata(source_path).map(|m| m.len()).unwrap_or(0);
        let leaf = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| format!(".{}", s.to_ascii_lowercase()))
            .unwrap_or_default();

        match ext.as_str() {
            ".msi" => {
                kind = "msi".into();
                suggested_mode = "silent_install".into();
                suggested_args = "/qn /norestart".into();
                signature_note = "Windows Installer (.msi) — 支持标准静默参数".into();
                candidate_exes.push(leaf);
            }
            ".zip" | ".7z" => {
                kind = if ext == ".zip" {
                    "archive_zip".into()
                } else {
                    "archive_7z".into()
                };
                suggested_mode = "portable_toolbox".into();
                signature_note = format!("压缩包 ({ext}) — 将自动解压至工具箱目录");
                if let Some(sz) = seven_zip_path.filter(|p| p.is_file()) {
                    if let Ok(out) = silent_command(sz)
                        .args(["l", "-slt", "-sccUTF-8"])
                        .arg(source_path)
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .output()
                    {
                        let text = decode_text_auto(&out.stdout);
                        for line in text.lines() {
                            if let Some(rest) = line.strip_prefix("Path = ") {
                                let t = rest.trim();
                                if t.to_ascii_lowercase().ends_with(".exe") {
                                    candidate_exes.push(t.to_string());
                                    if candidate_exes.len() >= 20 {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            ".exe" => {
                candidate_exes.push(leaf);
                let head = read_binary_sample_ascii(source_path, 4 * 1024 * 1024);
                let mut tail = String::new();
                if size_bytes > 4 * 1024 * 1024 {
                    if let Ok(mut f) = File::open(source_path) {
                        let tail_len = 1024 * 1024;
                        if f.seek(SeekFrom::End(-(tail_len as i64))).is_ok() {
                            let mut buf = vec![0u8; tail_len];
                            let n = f.read(&mut buf).unwrap_or(0);
                            buf.truncate(n);
                            tail = String::from_utf8_lossy(&buf).into_owned();
                        }
                    }
                }
                let combined = format!("{head}{tail}");
                if combined.contains("Inno Setup") {
                    kind = "exe_inno".into();
                    suggested_mode = "silent_install".into();
                    suggested_args = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART".into();
                    signature_note = "检测到 Inno Setup 安装包".into();
                } else if combined.contains("NullsoftInst") || combined.contains("Nullsoft.NSIS") {
                    kind = "exe_nsis".into();
                    suggested_mode = "silent_install".into();
                    suggested_args = "/S".into();
                    signature_note = "检测到 NSIS 安装包".into();
                } else if combined.contains("InstallShield") {
                    kind = "exe_installshield".into();
                    suggested_mode = "silent_install".into();
                    suggested_args = r#"/s /v"/qn""#.into();
                    signature_note = "检测到 InstallShield 安装包".into();
                } else if combined.contains("WixBundle") || combined.contains("Burn Engine") {
                    kind = "exe_wix_burn".into();
                    suggested_mode = "silent_install".into();
                    suggested_args = "/quiet /norestart".into();
                    signature_note = "检测到 WiX Burn 安装包".into();
                } else {
                    kind = "exe_generic".into();
                    suggested_mode = "portable_toolbox".into();
                    suggested_args = "/S".into();
                    signature_note =
                        "单文件 EXE（未检测到常见安装包签名，可选择便携工具或手动指定静默参数）".into();
                }
            }
            _ => {
                return Err(format!(
                    "Unsupported file type '{ext}'. Supported: .exe, .msi, .zip, .7z, or folder."
                ));
            }
        }
    }

    Ok(ImportInspection {
        Path: crate::encoding::strip_win_verbatim_prefix(source_path),
        IsDirectory: is_dir,
        Kind: kind,
        SuggestedMode: suggested_mode,
        SuggestedSilentArgs: suggested_args,
        SuggestedName: base_name,
        SuggestedId: suggested_id,
        SignatureNote: signature_note,
        CandidateExes: candidate_exes,
        SizeBytes: size_bytes,
    })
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

    for pf in targets {
        let stem = pf
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if is_builtin_profile(stem) {
            continue;
        }
        let Ok(mut prof) = read_yaml_as_json(&pf) else {
            continue;
        };
        let mut changed = false;
        if let Some(packs_obj) = prof.get_mut("packs").and_then(Value::as_object_mut) {
            if let Some(existing) = packs_obj.get("customPacks").and_then(Value::as_array) {
                let kept: Vec<Value> = existing
                    .iter()
                    .filter(|e| {
                        let ef = e
                            .as_str()
                            .or_else(|| e.get("file").and_then(Value::as_str))
                            .unwrap_or("");
                        if ef.eq_ignore_ascii_case(file_name) {
                            changed = true;
                            false
                        } else {
                            true
                        }
                    })
                    .cloned()
                    .collect();
                if changed {
                    packs_obj.insert("customPacks".into(), Value::Array(kept));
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
        "portable_toolbox" | "silent_install" | "manual_installer"
    ) {
        return Err(format!("Unsupported import mode: {}", req.mode));
    }

    let safe_id = match req.id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(custom) => convert_to_safe_import_id(custom),
        None => convert_to_safe_import_id(&req.name),
    };
    let is_dir = src.is_dir();

    if req.mode == "silent_install" {
        let sz = seven_zip_path
            .filter(|p| p.is_file())
            .ok_or_else(|| "7z.exe is required to package silent_install WTDR.Pack.".to_string())?;
        let stage_dir = repo_root.join("work").join(format!("_custom_pack_stage_{safe_id}"));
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
                        ext == "msi" || ext == "exe"
                    })
                    .and_then(|e| {
                        e.path()
                            .strip_prefix(&meta_payload)
                            .ok()
                            .map(|r| r.to_string_lossy().replace('/', "\\"))
                    })
                    .unwrap_or_default();
            }
            if main_file.trim().is_empty() {
                return Err("Could not determine installer executable/MSI inside source.".into());
            }

            let mut args_clean = req.silent_args.as_deref().unwrap_or("").trim().to_string();
            if main_file.contains("..") || Path::new(&main_file).is_absolute() {
                return Err(format!("非法安装程序路径: {main_file}"));
            }
            let safe_main = sanitize_cmd_token(&main_file, "主安装文件名", true)?;
            let cmd_body = if main_file.to_ascii_lowercase().ends_with(".msi") {
                if args_clean.is_empty() {
                    args_clean = "/qn /norestart".into();
                }
                let safe_args = sanitize_cmd_token(&args_clean, "静默参数", false)?;
                format!("@echo off\r\nmsiexec.exe /i \"%~dp0{safe_main}\" {safe_args}\r\n")
            } else {
                let safe_args = sanitize_cmd_token(&args_clean, "静默参数", false)?;
                format!("@echo off\r\n\"%~dp0{safe_main}\" {safe_args}\r\n")
            };
            write_text_gbk(&meta_payload.join("install.cmd"), &cmd_body)?;

            let out_file = format!("Custom_{safe_id}_Pack.7z");
            let out_path = repo_root.join(r"assets\packs").join(&out_file);
            let first_desktop = req.first_desktop.unwrap_or(false);
            let os_update = req.os_update.unwrap_or(false);
            let run_timing = if first_desktop { "2" } else { "" };

            new_wtdr_pack(
                &stage_dir,
                &out_path,
                &req.name,
                sz,
                "",
                "X64",
                "",
                run_timing,
                &[],
                &["R|install.cmd||1".to_string()],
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
                .unwrap_or_else(|| format!("用户导入静默安装包 ({main_file})"));
            manifest.push(json!({
                "id": safe_id,
                "file": out_file,
                "title": req.name,
                "description": desc,
                "silentArgs": args_clean,
                "mainFile": main_file,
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
                "Name": req.name
            }))
        })();

        let _ = fs::remove_dir_all(&stage_dir);
        return result;
    }

    // portable_toolbox or manual_installer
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
        cands.sort_by(|a, b| b.0.cmp(&a.0));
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
        let file_name = format!("Custom_{safe_id}_Pack.7z");
        let pack_path = repo_root.join(r"assets\packs").join(&file_name);
        if pack_path.exists() {
            let _ = fs::remove_file(&pack_path);
        }
        let manifest: Vec<Value> = read_custom_packs_manifest(repo_root)
            .into_iter()
            .filter(|x| {
                !x.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .eq_ignore_ascii_case(&safe_id)
            })
            .collect();
        write_custom_packs_manifest(repo_root, &manifest)?;
        remove_custom_pack_from_profiles(repo_root, &file_name, profile_name)?;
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
    use super::*;

    #[test]
    fn converts_import_ids_safely() {
        assert_eq!(convert_to_safe_import_id("My App v2.0!"), "my-app-v2-0");
        assert_eq!(convert_to_safe_import_id("_ut_inno"), "ut-inno");
    }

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
}
