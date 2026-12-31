use crate::encoding::{
    decode_text_auto, encode_gbk_checked, read_text_auto_encoding, wildcard_match,
    write_text_gbk, write_text_utf8_nobom,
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
use crate::tools::silent_command;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WtdrPackInspection {
    pub title: String,
    pub config_ver: String,
    pub sys: String,
    pub arch: String,
    pub apply_path: String,
    pub run_timing: String,
    pub setup_path: String,
    pub before_tasks: Vec<String>,
    pub after_tasks: Vec<String>,
}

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
    #[serde(default)]
    pub IsWtdrPack: bool,
    #[serde(default)]
    pub WtdrPackMeta: Option<WtdrPackInspection>,
    #[serde(default)]
    pub HasVbsWarning: bool,
    #[serde(default)]
    pub SuggestedRunTiming: String,
    #[serde(default)]
    pub SuggestedHideWindow: bool,
    #[serde(default)]
    pub SuggestedNoWait: bool,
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
    #[serde(default)]
    pub run_timing: Option<String>,
    #[serde(default)]
    pub hide_window: Option<bool>,
    #[serde(default)]
    pub no_wait: Option<bool>,
    pub profile_name: Option<String>,
    pub description: Option<String>,
}

fn reject_any_vbs_in_dir(dir: &Path) -> Result<(), String> {
    for entry_res in WalkDir::new(dir) {
        let entry = entry_res.map_err(|e| format!("扫描目录 '{}' 失败: {e}", dir.display()))?;
        if entry.file_type().is_file() {
            let is_vbs = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("vbs"))
                .unwrap_or(false);
            if is_vbs {
                return Err(format!(
                    "出于安全与 Win11 兼容性规范，检测到禁止携带的 .vbs 脚本: '{}'。",
                    entry.path().file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
    }
    Ok(())
}

fn is_supported_run_ext(ext_no_dot: &str) -> bool {
    matches!(
        ext_no_dot,
        "exe" | "msi" | "cmd" | "bat" | "ps1" | "reg" | "msix" | "appx" | "appxbundle"
    )
}

fn is_archive_wtdr_config_path(entry_path: &str) -> bool {
    let mut norm = entry_path.replace('/', "\\");
    while let Some(rest) = norm.strip_prefix(".\\") {
        norm = rest.to_string();
    }
    norm.trim_start_matches('\\')
        .eq_ignore_ascii_case(r"@@pack@@\config.ini")
}

fn parse_wtdr_pack_config_ini(raw: &str) -> WtdrPackInspection {
    let mut info = WtdrPackInspection::default();
    let mut section = String::new();
    for line in raw.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        let Some((k_raw, v_raw)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k_raw.trim();
        let val = v_raw.trim();
        match section.as_str() {
            "pack" => match key.to_ascii_lowercase().as_str() {
                "title" => info.title = val.to_string(),
                "configver" => info.config_ver = val.to_string(),
                "sys" => info.sys = val.to_string(),
                "arch" => info.arch = val.to_string(),
                "apply_path" => info.apply_path = val.to_string(),
                "runtiming" => info.run_timing = val.to_string(),
                "setuppath" => info.setup_path = val.to_string(),
                _ => {}
            },
            "pack.before" => {
                if key.to_ascii_lowercase().starts_with("task") && !val.is_empty() {
                    info.before_tasks.push(val.to_string());
                }
            }
            "pack.after" => {
                if key.to_ascii_lowercase().starts_with("task") && !val.is_empty() {
                    info.after_tasks.push(val.to_string());
                }
            }
            _ => {}
        }
    }
    info
}

fn inspect_wtdr_pack_archive(
    archive_path: &Path,
    seven_zip_path: Option<&Path>,
    is_pack_ext: bool,
) -> Result<(Option<WtdrPackInspection>, bool, Vec<String>), String> {
    let Some(sz) = seven_zip_path.filter(|p| p.is_file()) else {
        if is_pack_ext {
            return Err("需要 7z.exe 才能解析并校验 .Pack 软件包。".into());
        }
        return Ok((None, false, Vec::new()));
    };
    let mut list_cmd = silent_command(sz);
    list_cmd.arg("l");
    if is_pack_ext {
        list_cmd.arg("-t7z");
    }
    list_cmd.args(["-slt", "-sccUTF-8"]).arg(archive_path);
    let out = list_cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("调用 7z.exe 失败: {e}"))?;
    if !out.status.success() {
        if is_pack_ext {
            return Err(format!(
                "无法解析 .Pack 压缩包: {}",
                decode_text_auto(&out.stderr).trim()
            ));
        }
        return Ok((None, false, Vec::new()));
    }

    let text = decode_text_auto(&out.stdout);
    let mut config_entry: Option<String> = None;
    let mut has_vbs = false;
    let mut candidates = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Path = ") {
            let entry = rest.trim();
            if entry.is_empty() {
                continue;
            }
            let lower = entry.to_ascii_lowercase();
            if is_archive_wtdr_config_path(entry) {
                config_entry = Some(entry.to_string());
            }
            if lower.ends_with(".vbs") {
                has_vbs = true;
            }
            let ext_no_dot = Path::new(entry)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if is_supported_run_ext(&ext_no_dot) && candidates.len() < 25 {
                candidates.push(entry.to_string());
            }
        }
    }

    let Some(cfg_entry) = config_entry else {
        return Ok((None, has_vbs, candidates));
    };

    let mut read_cmd = silent_command(sz);
    read_cmd.arg("e");
    if is_pack_ext {
        read_cmd.arg("-t7z");
    }
    // Use -i! so 7-Zip does not interpret the leading '@' of @@Pack@@\Config.ini as a listfile
    let include_arg = format!("-i!{cfg_entry}");
    read_cmd
        .args(["-so", "-y"])
        .arg(archive_path)
        .arg(include_arg)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let cfg_out = read_cmd
        .output()
        .map_err(|e| format!("读取 @@Pack@@\\Config.ini 失败: {e}"))?;
    if !cfg_out.status.success() {
        if is_pack_ext {
            return Err("无法从 .Pack 包中读取 @@Pack@@\\Config.ini。".into());
        }
        return Ok((None, has_vbs, candidates));
    }

    let meta = parse_wtdr_pack_config_ini(&decode_text_auto(&cfg_out.stdout));
    if !has_vbs {
        has_vbs = meta
            .before_tasks
            .iter()
            .chain(meta.after_tasks.iter())
            .any(|t| t.to_ascii_lowercase().contains(".vbs"));
    }
    Ok((Some(meta), has_vbs, candidates))
}

fn format_wtdr_timing_label(run_timing: &str) -> &'static str {
    match run_timing.trim() {
        "1" => "仅部署期",
        "2" => "仅桌面期",
        _ => "部署/桌面均可",
    }
}

fn strip_pack_suffix_for_id(stem: &str) -> &str {
    let bytes = stem.as_bytes();
    if bytes.len() > 5 && stem[bytes.len() - 5..].eq_ignore_ascii_case("_pack") {
        &stem[..bytes.len() - 5]
    } else if bytes.len() > 5 && stem[bytes.len() - 5..].eq_ignore_ascii_case(".pack") {
        &stem[..bytes.len() - 5]
    } else {
        stem
    }
}

fn load_builtin_pack_rules(repo_root: &Path) -> Vec<(String, String)> {
    let cat_path = repo_root.join(r"catalog\packs-catalog.yaml");
    let Ok(cat) = read_yaml_as_json(&cat_path) else {
        return Vec::new();
    };
    cat.get("packs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| {
                    let pat = p
                        .get("packFilePattern")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let def = p
                        .get("defaultPackFile")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    (pat, def)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn matches_builtin_core_pack_file(repo_root: &Path, file_name: &str) -> bool {
    for (pat, def) in load_builtin_pack_rules(repo_root) {
        if (!def.is_empty() && file_name.eq_ignore_ascii_case(&def))
            || (!pat.is_empty() && wildcard_match(file_name, &pat))
        {
            return true;
        }
    }
    false
}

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
    let mut suggested_id = convert_to_safe_import_id(&base_name);
    let mut suggested_name = base_name.clone();
    let mut kind = "directory".to_string();
    let mut suggested_mode = "portable_toolbox".to_string();
    let mut suggested_args = String::new();
    let mut signature_note = "文件夹（可导入工具箱或封装为 WTDR.Pack 任务）".to_string();
    let mut candidate_exes = Vec::new();
    let mut size_bytes = 0u64;
    let mut is_wtdr_pack = false;
    let mut wtdr_pack_meta: Option<WtdrPackInspection> = None;
    let mut has_vbs_warning = false;
    let mut suggested_run_timing = "deploy".to_string();
    let suggested_hide_window = true;
    let suggested_no_wait = false;

    if is_dir {
        let mut exes: Vec<(u64, String)> = Vec::new();
        for entry in WalkDir::new(source_path).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            size_bytes += len;
            let ext_no_dot = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if is_supported_run_ext(&ext_no_dot) {
                if let Ok(rel) = entry.path().strip_prefix(source_path) {
                    exes.push((len, rel.to_string_lossy().replace('/', "\\")));
                }
            }
        }
        exes.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, r) in exes.into_iter().take(20) {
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
            ".vbs" => {
                return Err(
                    "出于安全与 Win11 兼容性规范，不支持将 .vbs 脚本封装导入镜像。请改用 .ps1、.cmd 或 .exe。"
                        .into(),
                );
            }
            ".msi" => {
                kind = "msi".into();
                suggested_mode = "silent_install".into();
                suggested_args = "/qn /norestart".into();
                suggested_run_timing = "desktop".into();
                signature_note = "Windows Installer 安装包 · 建议首次进入桌面期安装".into();
                candidate_exes.push(leaf);
            }
            ".cmd" | ".bat" => {
                kind = "script_cmd".into();
                suggested_mode = "silent_install".into();
                suggested_args = String::new();
                suggested_run_timing = "deploy".into();
                signature_note = "批处理脚本 · 封装为 WTDR.Pack 任务并保留原始编码".into();
                candidate_exes.push(leaf);
            }
            ".ps1" => {
                kind = "script_ps1".into();
                suggested_mode = "silent_install".into();
                suggested_args = String::new();
                suggested_run_timing = "deploy".into();
                signature_note = "PowerShell 脚本 · 自动使用完整系统路径调用".into();
                candidate_exes.push(leaf);
            }
            ".reg" => {
                kind = "reg_file".into();
                suggested_mode = "silent_install".into();
                suggested_args = String::new();
                suggested_run_timing = "deploy".into();
                signature_note = "注册表文件 · 通过 reg.exe import 离线导入".into();
                candidate_exes.push(leaf);
            }
            ".msix" | ".appx" | ".appxbundle" => {
                kind = "appx_package".into();
                suggested_mode = "silent_install".into();
                suggested_args = "-WSET_Provisioned".into();
                suggested_run_timing = "desktop".into();
                signature_note = "UWP / MSIX 应用包 · 支持 WTDR 原生全局部署参数".into();
                candidate_exes.push(leaf);
            }
            ".pack" => {
                let (meta_opt, vbs_flag, cands) =
                    inspect_wtdr_pack_archive(source_path, seven_zip_path, true)?;
                let Some(meta) = meta_opt else {
                    return Err("所选 .Pack 文件缺少 @@Pack@@\\Config.ini，不是有效的 WTDR.Pack 软件包。".into());
                };
                is_wtdr_pack = true;
                has_vbs_warning = vbs_flag;
                kind = "wtdr_pack".into();
                suggested_mode = "import_wtdr_pack".into();
                suggested_run_timing = "pack_default".into();
                if !meta.title.trim().is_empty() {
                    suggested_name = meta.title.trim().to_string();
                }
                suggested_id = convert_to_safe_import_id(strip_pack_suffix_for_id(&base_name));
                signature_note = format!(
                    "标准 WTDR.Pack 软件包 · 包内时机：{}",
                    format_wtdr_timing_label(&meta.run_timing)
                );
                wtdr_pack_meta = Some(meta);
                candidate_exes = cands;
            }
            ".zip" | ".7z" => {
                if ext == ".7z" {
                    let (meta_opt, vbs_flag, cands) =
                        inspect_wtdr_pack_archive(source_path, seven_zip_path, false)?;
                    has_vbs_warning = vbs_flag;
                    if let Some(meta) = meta_opt {
                        is_wtdr_pack = true;
                        kind = "wtdr_pack".into();
                        suggested_mode = "import_wtdr_pack".into();
                        suggested_run_timing = "pack_default".into();
                        if !meta.title.trim().is_empty() {
                            suggested_name = meta.title.trim().to_string();
                        }
                        suggested_id =
                            convert_to_safe_import_id(strip_pack_suffix_for_id(&base_name));
                        signature_note = format!(
                            "标准 WTDR.Pack 软件包 · 包内时机：{}",
                            format_wtdr_timing_label(&meta.run_timing)
                        );
                        wtdr_pack_meta = Some(meta);
                        candidate_exes = cands;
                    } else {
                        kind = "archive_7z".into();
                        suggested_mode = "portable_toolbox".into();
                        signature_note = "压缩包 (.7z) · 将自动解压至工具箱目录或封装任务".into();
                        candidate_exes = cands;
                    }
                } else {
                    kind = "archive_zip".into();
                    suggested_mode = "portable_toolbox".into();
                    signature_note = "压缩包 (.zip) · 将自动解压至工具箱目录或封装任务".into();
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
                                    let ext_no_dot = Path::new(t)
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .map(|s| s.to_ascii_lowercase())
                                        .unwrap_or_default();
                                    if is_supported_run_ext(&ext_no_dot) {
                                        candidate_exes.push(t.to_string());
                                        if candidate_exes.len() >= 25 {
                                            break;
                                        }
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
                    suggested_args = String::new();
                    signature_note =
                        "单文件 EXE · 可导入工具箱或封装为 WTDR.Pack 任务".into();
                }
            }
            _ => {
                return Err(format!(
                    "不支持的文件类型 '{ext}'。支持：.pack、.7z、.zip、.exe、.msi、.cmd、.bat、.ps1、.reg、.msix、.appx、.appxbundle 或文件夹。"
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
        SuggestedName: suggested_name,
        SuggestedId: suggested_id,
        SignatureNote: signature_note,
        CandidateExes: candidate_exes,
        SizeBytes: size_bytes,
        IsWtdrPack: is_wtdr_pack,
        WtdrPackMeta: wtdr_pack_meta,
        HasVbsWarning: has_vbs_warning,
        SuggestedRunTiming: suggested_run_timing,
        SuggestedHideWindow: suggested_hide_window,
        SuggestedNoWait: suggested_no_wait,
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
                    format!("自定义 WTDR.Pack · 包内时机：{}", format_wtdr_timing_label(&meta.run_timing))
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyTisImportItem {
    pub tis_key: String,
    pub target_path: String,
    pub value: Value,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyTisBlockedItem {
    pub tis_key: String,
    pub category: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyTisImportReport {
    pub source_path: String,
    pub total_sections: usize,
    pub active_sections: usize,
    pub mapped: Vec<LegacyTisImportItem>,
    pub blocked: Vec<LegacyTisBlockedItem>,
    pub profile_patch: Value,
}

fn decode_legacy_ini_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return decoded.into_owned();
    }
    decode_text_auto(bytes)
}

fn legacy_tis_unsafe_reason(key_lower: &str) -> Option<&'static str> {
    match key_lower {
        "optimize/deletescheduleddefrag" => {
            Some("安全红线拦截：禁用 ScheduledDefrag 会破坏 SSD TRIM 优化，永久禁止迁移。")
        }
        "security/disablespectremeltdownpatch" => {
            Some("安全红线拦截：关闭 Spectre/Meltdown 缓解会暴露 CPU 侧信道漏洞，永久禁止迁移。")
        }
        "security/enableinteltsx" => {
            Some("安全风险拦截：重新启用 Intel TSX 会暴露 CVE-2019-11135，永久禁止迁移。")
        }
        "security/network_enableoldsecureprotocols" => {
            Some("安全红线拦截：启用 TLS 1.0/1.1 违反 RFC 8996，永久禁止迁移。")
        }
        "optimize/less_autoendtasks_apptimeout" => {
            Some("数据安全拦截：强杀未响应进程与极短超时可能导致文档丢失与关机竞态，永久禁止迁移。")
        }
        "optimize/clearpagefileatshutdown" => {
            Some("性能/寿命拦截：关机清空页面文件会显著拖慢关机并加剧 SSD 写入磨损，不予迁移。")
        }
        "security/disablecomputerrestore" | "security/disbalesystemrestore" => {
            Some("安全风险拦截：禁用系统还原会移除系统回滚保护，不默认迁移。")
        }
        "service/dismpp_disablepcasvcservice" => {
            Some("兼容性拦截：禁用 PcaSvc 会破坏程序兼容层与安装器/反作弊，不予迁移。")
        }
        "security/disablesecuritycenternotifications" => {
            Some("安全基线拦截：Defender 状态须在 Profile 中显式设置 securityAndTweaks.defender，禁止由旧规则静默关闭通知。")
        }
        _ => None,
    }
}

fn legacy_tis_obsolete_reason(key_lower: &str) -> Option<&'static str> {
    if key_lower.starts_with("ie/") {
        return Some("已过时：Windows 11 已退役 IE11 桌面浏览器，旧规则无效。");
    }
    match key_lower {
        "service/disablehomegroupservice" | "shell/explorer/dismpp_attributes_2962489612" => {
            Some("已过时：家庭组 (HomeGroup) 已自 Windows 10 1803 起移除。")
        }
        "shell/dismpp_hidepeoplebar" | "shell/dismpp_hidetaskbarcortana" => {
            Some("已过时：人脉栏与旧版任务栏 Cortana 在 Windows 11 中已移除。")
        }
        "shell/disablefeed" => {
            Some("已过时：Win10 资讯与兴趣已被 Win11 小组件策略取代。")
        }
        "shell/taskbar/chat_win11/hide" | "shell/taskbar/chat_win11/show" => {
            Some("已过时：Win11 21H2-22H2 Teams Chat 图标已在 23H2/24H2+ 移除。")
        }
        "oobe/setpersonaldataexportisshow" => {
            Some("已过时：已被 KB5028723 之后的 PDEShown=2（disablePersonalDataExportNotice）取代。")
        }
        "shell/explorer/dismpp_attributes_2696937728" => {
            Some("已过时：仅适用于旧版 Windows 7/8 收藏夹节点。")
        }
        "settings/enablehttp1_1_http_2" => {
            Some("已过时：现代 Windows 11 默认启用 HTTP/1.1 与 HTTP/2。")
        }
        "shell/explorer/dismpp_showbasedonvelocityid_6527944" => {
            Some("已过时：Windows 11 已统一使用 Windows Terminal 替代经典 CMD 菜单项。")
        }
        _ => None,
    }
}

fn legacy_tis_special_mapping(
    key_lower: &str,
) -> Option<(&'static str, &'static str, Value, &'static str)> {
    match key_lower {
        "oobe/bypassnro" => Some((
            "bypass",
            "oobeBypassNro",
            Value::Bool(true),
            "由离线注册表与部署期原生写入 OOBE\\BypassNRO=1。",
        )),
        "shell/unsupportedhardwarenotification" => Some((
            "bypass",
            "hideUnsupportedHardwareWatermark",
            Value::Bool(true),
            "由离线注册表与桌面脚本双写 UnsupportedHardwareNotificationCache\\SV2=0。",
        )),
        "security/network_disablefirewall" => Some((
            "securityAndTweaks",
            "firewall",
            Value::String("disabled_profiles".into()),
            "已安全迁移：仅关闭域/专用/公用防火墙配置档，始终保持 mpssvc 服务运行。",
        )),
        "security/disablesmartscreen" => Some((
            "securityAndTweaks",
            "smartScreen",
            Value::String("disabled".into()),
            "由原生离线策略与部署期脚本以正确类型写入。",
        )),
        "optimize/enableultimateperformancepowerplan" => Some((
            "securityAndTweaks",
            "powerPlan",
            Value::String("auto".into()),
            "安全降级为 auto：保护现代待机 (S0ix)、笔记本续航与 AMD 双 CCD X3D 调度。",
        )),
        "shell/taskbar/align_win11/left" => Some((
            "securityAndTweaks",
            "taskbarAlign",
            Value::String("left".into()),
            "映射为原生任务栏对齐设置。",
        )),
        "shell/taskbar/align_win11/center" => Some((
            "securityAndTweaks",
            "taskbarAlign",
            Value::String("center".into()),
            "映射为原生任务栏对齐设置。",
        )),
        "shell/taskbar/searchbox_win11/hide" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("hide".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/icononly" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("iconOnly".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/bar" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("bar".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/searchbox_win11/iconandlable" => Some((
            "securityAndTweaks",
            "taskbarSearchMode",
            Value::String("iconAndLabel".into()),
            "映射为原生任务栏搜索样式。",
        )),
        "shell/taskbar/taskview_win11/hide" => Some((
            "securityAndTweaks",
            "hideTaskView",
            Value::Bool(true),
            "映射为原生任务视图按钮开关。",
        )),
        "shell/taskbar/taskview_win11/show" => Some((
            "securityAndTweaks",
            "hideTaskView",
            Value::Bool(false),
            "映射为原生任务视图按钮开关。",
        )),
        "shell/taskbar/widgets_win11/hide" => Some((
            "securityAndTweaks",
            "disableWidgetsPolicy",
            Value::Bool(true),
            "映射为原生小组件禁用策略（离线预置以兼容 UCPD.sys）。",
        )),
        "shell/taskbar/widgets_win11/show" => Some((
            "securityAndTweaks",
            "disableWidgetsPolicy",
            Value::Bool(false),
            "映射为原生小组件开关。",
        )),
        "settings/enableshowfileext" => Some((
            "securityAndTweaks",
            "showFileExt",
            Value::Bool(true),
            "同义旧规则映射至 showFileExt。",
        )),
        "shell/explorer/dismpp_disableautoplay" => Some((
            "securityAndTweaks",
            "disableAutoRun",
            Value::Bool(true),
            "同义旧规则映射至 disableAutoRun。",
        )),
        _ => None,
    }
}

pub fn parse_legacy_tis_ini_text(
    ini_text: &str,
    source_label: &str,
    tweaks_catalog: &Value,
) -> LegacyTisImportReport {
    use std::collections::{HashMap, HashSet};

    // Parse [Section] entries preserving order and tracking apply=<0|1>
    let mut sections: Vec<(String, Option<String>)> = Vec::new();
    let mut current_idx: Option<usize> = None;
    for raw_line in ini_text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            let name = line[1..line.len() - 1].trim().to_string();
            if !name.is_empty() {
                sections.push((name, None));
                current_idx = Some(sections.len() - 1);
            }
            continue;
        }
        if let Some(idx) = current_idx {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case("apply") {
                    sections[idx].1 = Some(v.trim().to_string());
                }
            }
        }
    }

    // Build SSOT lookup map from tweaks-catalog.yaml legacyTisKey -> (id, type)
    let mut catalog_map: HashMap<String, (String, String)> = HashMap::new();
    if let Some(arr) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        for t in arr {
            let legacy_key = t
                .get("legacyTisKey")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let id = t.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let ty = t
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("bool")
                .trim();
            if !legacy_key.is_empty() && !id.is_empty() {
                catalog_map.insert(legacy_key.to_ascii_lowercase(), (id.to_string(), ty.to_string()));
            }
        }
    }
    let mut forced_disabled: HashSet<String> = HashSet::new();
    if let Some(arr) = tweaks_catalog
        .get("forcedDisabledTisKeys")
        .and_then(Value::as_array)
    {
        for fk in arr {
            if let Some(s) = fk.as_str() {
                let k = s.trim().to_ascii_lowercase();
                if !k.is_empty() {
                    forced_disabled.insert(k);
                }
            }
        }
    }

    let mut bypass_patch = serde_json::Map::new();
    let mut tweaks_patch = serde_json::Map::new();
    let mut mapped: Vec<LegacyTisImportItem> = Vec::new();
    let mut blocked: Vec<LegacyTisBlockedItem> = Vec::new();
    let mut active_sections = 0usize;

    for (sec_name, apply_val) in &sections {
        let is_active = apply_val
            .as_deref()
            .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !is_active {
            continue;
        }
        active_sections += 1;
        let key_lower = sec_name.to_ascii_lowercase();

        // Priority 1: explicit unsafe denylist (always blocked)
        if let Some(reason) = legacy_tis_unsafe_reason(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unsafe".into(),
                reason: reason.into(),
            });
            continue;
        }

        // Priority 2: explicit obsolete rules (always blocked)
        if let Some(reason) = legacy_tis_obsolete_reason(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "obsolete".into(),
                reason: reason.into(),
            });
            continue;
        }

        // Priority 3: safe cross-component, enum & alias mappings
        if let Some((section_key, field_key, val, note)) = legacy_tis_special_mapping(&key_lower) {
            let target_path = format!("{section_key}.{field_key}");
            if section_key == "bypass" {
                bypass_patch.insert(field_key.to_string(), val.clone());
            } else {
                tweaks_patch.insert(field_key.to_string(), val.clone());
            }
            mapped.push(LegacyTisImportItem {
                tis_key: sec_name.clone(),
                target_path,
                value: val,
                note: note.into(),
            });
            continue;
        }

        // Priority 3b: catalog-driven legacyTisKey mapping for boolean tweaks
        if let Some((id, ty)) = catalog_map.get(&key_lower) {
            if ty == "bool" {
                let target_path = format!("securityAndTweaks.{id}");
                tweaks_patch.insert(id.clone(), Value::Bool(true));
                mapped.push(LegacyTisImportItem {
                    tis_key: sec_name.clone(),
                    target_path,
                    value: Value::Bool(true),
                    note: "由 catalog/tweaks-catalog.yaml legacyTisKey 自动映射至原生实现。".into(),
                });
                continue;
            }
        }

        // Priority 4: remaining forcedDisabledTisKeys or unknown active keys
        if forced_disabled.contains(&key_lower) {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unsafe".into(),
                reason: "位于 tweaks-catalog.yaml forcedDisabledTisKeys 拦截名单中，需人工复核。".into(),
            });
        } else {
            blocked.push(LegacyTisBlockedItem {
                tis_key: sec_name.clone(),
                category: "unmapped".into(),
                reason: "未收录至原生安全映射表，已跳过并等待人工评估。".into(),
            });
        }
    }

    let mut profile_patch = serde_json::Map::new();
    if !bypass_patch.is_empty() {
        profile_patch.insert("bypass".into(), Value::Object(bypass_patch));
    }
    if !tweaks_patch.is_empty() {
        profile_patch.insert("securityAndTweaks".into(), Value::Object(tweaks_patch));
    }

    LegacyTisImportReport {
        source_path: source_label.to_string(),
        total_sections: sections.len(),
        active_sections,
        mapped,
        blocked,
        profile_patch: Value::Object(profile_patch),
    }
}

pub fn import_legacy_tis_ini(
    ini_path: &Path,
    tweaks_catalog: &Value,
) -> Result<LegacyTisImportReport, String> {
    if !ini_path.is_file() {
        return Err(format!("未找到旧版 TIS 配置文件: '{}'", ini_path.display()));
    }
    let meta = fs::metadata(ini_path)
        .map_err(|e| format!("读取旧版 TIS 配置文件元数据失败: {e}"))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(format!(
            "旧版 TIS 配置文件体积异常（{} bytes，上限 4 MB）",
            meta.len()
        ));
    }
    let bytes =
        fs::read(ini_path).map_err(|e| format!("读取旧版 TIS 配置文件失败: {e}"))?;
    let text = decode_legacy_ini_bytes(&bytes);
    Ok(parse_legacy_tis_ini_text(
        &text,
        &ini_path.to_string_lossy(),
        tweaks_catalog,
    ))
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

    #[test]
    fn parses_wtdr_pack_ini_and_formats_tasks() {
        let ini = ";comment\r\n[Pack]\r\nConfigVer=2\r\nTitle=测试包\r\nSys=Win11\r\nArch=X64\r\nApply_Path=C:\\Tools\r\nRunTiming=2\r\n[Pack.Before]\r\nTask1=R|prep.cmd||1\r\n[Pack.After]\r\nTask1=R|setup.exe|/S|1\r\n";
        let meta = parse_wtdr_pack_config_ini(ini);
        assert_eq!(meta.title, "测试包");
        assert_eq!(meta.arch, "X64");
        assert_eq!(meta.run_timing, "2");
        assert_eq!(meta.before_tasks, vec!["R|prep.cmd||1"]);
        assert_eq!(meta.after_tasks, vec!["R|setup.exe|/S|1"]);

        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", true, false), "R|_wfy_run.cmd||1");
        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", true, true), "R|_wfy_run.cmd||1|1");
        assert_eq!(format_wtdr_run_task("_wfy_run.cmd", "", false, true), "R|_wfy_run.cmd|||1");
        assert_eq!(format_wtdr_run_task("app.msix", "-WSET_Provisioned", false, false), "R|app.msix|-WSET_Provisioned");
        assert_eq!(format_wtdr_run_task("app.exe", "", false, false), "R|app.exe");
    }

    #[test]
    fn inspects_scripts_unknown_exe_and_rejects_vbs() {
        let tmp = std::env::temp_dir().join(format!("ws_imp_inspect_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let vbs = tmp.join("bad.vbs");
        fs::write(&vbs, b"WScript.Echo 1").unwrap();
        assert!(inspect_software_import_source(&vbs, None).is_err());

        let cmd = tmp.join("my_task.cmd");
        fs::write(&cmd, b"@echo off\r\n").unwrap();
        let ci = inspect_software_import_source(&cmd, None).unwrap();
        assert_eq!(ci.Kind, "script_cmd");
        assert_eq!(ci.SuggestedMode, "silent_install");
        assert_eq!(ci.SuggestedSilentArgs, "");
        assert_eq!(ci.SuggestedRunTiming, "deploy");

        let ps1 = tmp.join("tweak.ps1");
        fs::write(&ps1, b"Write-Host 'hi'").unwrap();
        assert_eq!(inspect_software_import_source(&ps1, None).unwrap().Kind, "script_ps1");

        let reg = tmp.join("tweak.reg");
        fs::write(&reg, b"Windows Registry Editor Version 5.00\r\n").unwrap();
        assert_eq!(inspect_software_import_source(&reg, None).unwrap().Kind, "reg_file");

        let msix = tmp.join("pkg.msix");
        fs::write(&msix, b"PK\x03\x04").unwrap();
        let mi = inspect_software_import_source(&msix, None).unwrap();
        assert_eq!(mi.Kind, "appx_package");
        assert_eq!(mi.SuggestedSilentArgs, "-WSET_Provisioned");
        assert_eq!(mi.SuggestedRunTiming, "desktop");

        let exe = tmp.join("custom_tool.exe");
        fs::write(&exe, b"MZ\x90\x00").unwrap();
        let ei = inspect_software_import_source(&exe, None).unwrap();
        assert_eq!(ei.Kind, "exe_generic");
        assert_eq!(ei.SuggestedSilentArgs, "");

        let _ = fs::remove_dir_all(&tmp);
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

    #[test]
    fn import_inspection_serde_contract_preserves_pascal_case_keys() {
        let insp = ImportInspection {
            Path: r"C:\Demo.exe".into(),
            IsDirectory: false,
            Kind: "exe_inno".into(),
            SuggestedMode: "silent_install".into(),
            SuggestedSilentArgs: "/VERYSILENT".into(),
            SuggestedName: "Demo".into(),
            SuggestedId: "demo".into(),
            SignatureNote: "Inno Setup".into(),
            CandidateExes: vec!["Demo.exe".into()],
            SizeBytes: 1234,
            IsWtdrPack: false,
            WtdrPackMeta: None,
            HasVbsWarning: false,
            SuggestedRunTiming: "deploy".into(),
            SuggestedHideWindow: true,
            SuggestedNoWait: false,
        };
        let v = serde_json::to_value(&insp).unwrap();
        let obj = v.as_object().unwrap();
        for key in [
            "Path",
            "IsDirectory",
            "Kind",
            "SuggestedMode",
            "SuggestedSilentArgs",
            "SuggestedName",
            "SuggestedId",
            "SignatureNote",
            "CandidateExes",
            "SizeBytes",
            "IsWtdrPack",
            "WtdrPackMeta",
            "HasVbsWarning",
            "SuggestedRunTiming",
            "SuggestedHideWindow",
            "SuggestedNoWait",
        ] {
            assert!(obj.contains_key(key), "missing expected JSON key '{key}'");
        }
    }

    #[test]
    fn import_legacy_tis_ini_maps_safe_rules_and_blocks_unsafe_and_obsolete() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat =
            read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml")).unwrap();

        let ini = r#"; Legacy TIS config fixture
[Optimize/DeleteScheduledDefrag]
apply=1

[Security/DisableSpectreMeltdownPatch]
apply=1

[Security/Network_EnableOldSecureProtocols]
apply=1

[Security/EnableIntelTSX]
apply=1

[Optimize/Less_AutoEndTasks_AppTimeout]
apply=1

[IE/SetStartPageBlank]
apply=1

[Service/DisableHomeGroupService]
apply=1

[Shell/Taskbar/Chat_Win11/Hide]
apply=1

[OOBE/BypassNRO]
apply=1

[Shell/UnsupportedHardwareNotification]
apply=1

[Security/Network_DisableFireWall]
apply=1

[Optimize/EnableUltimatePerformancePowerPlan]
apply=1

[Shell/Explorer/DismPP_OpenExplorerShowThisPC]
apply=1

[Shell/Explorer/DismPP_Delete_ContextMenuHandlers_OfflineFiles]
apply=1

[Shell/Taskbar/Searchbox_Win11/IconOnly]
apply=1

[Shell/Explorer/DismPP_ShowRecent_0]
apply=0

[Custom/UnknownExperimentalRule]
apply=1
"#;

        let report = parse_legacy_tis_ini_text(ini, "fixture.ini", &real_tcat);
        assert_eq!(report.total_sections, 17);
        assert_eq!(report.active_sections, 16);

        // Safe mappings verified
        assert_eq!(report.profile_patch["bypass"]["oobeBypassNro"], true);
        assert_eq!(
            report.profile_patch["bypass"]["hideUnsupportedHardwareWatermark"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["firewall"],
            "disabled_profiles"
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["powerPlan"],
            "auto"
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["openExplorerThisPC"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["disableOfflineFilesMenu"],
            true
        );
        assert_eq!(
            report.profile_patch["securityAndTweaks"]["taskbarSearchMode"],
            "iconOnly"
        );
        // apply=0 section must not be imported
        assert!(report.profile_patch["securityAndTweaks"]
            .get("hideQuickAccessRecent")
            .is_none());

        let find_blocked = |k: &str| {
            report
                .blocked
                .iter()
                .find(|b| b.tis_key.eq_ignore_ascii_case(k))
        };
        for unsafe_key in [
            "Optimize/DeleteScheduledDefrag",
            "Security/DisableSpectreMeltdownPatch",
            "Security/Network_EnableOldSecureProtocols",
            "Security/EnableIntelTSX",
            "Optimize/Less_AutoEndTasks_AppTimeout",
        ] {
            let item = find_blocked(unsafe_key).expect("expected unsafe rule blocked");
            assert_eq!(item.category, "unsafe", "{unsafe_key}");
        }
        for obs_key in [
            "IE/SetStartPageBlank",
            "Service/DisableHomeGroupService",
            "Shell/Taskbar/Chat_Win11/Hide",
        ] {
            let item = find_blocked(obs_key).expect("expected obsolete rule blocked");
            assert_eq!(item.category, "obsolete", "{obs_key}");
        }
        let unm = find_blocked("Custom/UnknownExperimentalRule").expect("expected unmapped");
        assert_eq!(unm.category, "unmapped");
    }

    #[test]
    fn import_legacy_tis_ini_supports_utf16_utf8_and_gbk_files() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat =
            read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml")).unwrap();
        let tmp = std::env::temp_dir().join(format!("ws_tis_enc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let body = "; 注释\r\n[Shell/Explorer/DismPP_ShowFileExtName]\r\napply=1\r\n[Optimize/DeleteScheduledDefrag]\r\napply=1\r\n";

        // UTF-8 BOM
        let f_utf8 = tmp.join("utf8_bom.ini");
        let mut b_utf8 = vec![0xEF, 0xBB, 0xBF];
        b_utf8.extend_from_slice(body.as_bytes());
        fs::write(&f_utf8, b_utf8).unwrap();

        // UTF-16 LE BOM
        let f_u16 = tmp.join("utf16_le.ini");
        let mut b_u16 = vec![0xFF, 0xFE];
        for unit in body.encode_utf16() {
            b_u16.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&f_u16, b_u16).unwrap();

        // GBK
        let f_gbk = tmp.join("gbk.ini");
        let (gbk_cow, _, had_err) = encoding_rs::GBK.encode(body);
        assert!(!had_err);
        fs::write(&f_gbk, gbk_cow.as_ref()).unwrap();

        for path in [&f_utf8, &f_u16, &f_gbk] {
            let rep = import_legacy_tis_ini(path, &real_tcat).unwrap();
            assert_eq!(rep.active_sections, 2, "{}", path.display());
            assert_eq!(
                rep.profile_patch["securityAndTweaks"]["showFileExt"], true,
                "{}",
                path.display()
            );
            assert_eq!(rep.blocked.len(), 1, "{}", path.display());
            assert_eq!(rep.blocked[0].category, "unsafe", "{}", path.display());
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
