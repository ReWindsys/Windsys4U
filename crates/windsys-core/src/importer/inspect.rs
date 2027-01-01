use super::{
    format_wtdr_timing_label, is_supported_run_ext, strip_pack_suffix_for_id, ImportInspection,
    WtdrPackInspection,
};
use crate::encoding::decode_text_auto;
use crate::tools::silent_command;
use chrono::Local;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::Stdio;
use walkdir::WalkDir;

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
            "pack.after" if key.to_ascii_lowercase().starts_with("task") && !val.is_empty() => {
                info.after_tasks.push(val.to_string());
            }
            _ => {}
        }
    }
    info
}

pub(super) fn inspect_wtdr_pack_archive(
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
        exes.sort_by_key(|b| std::cmp::Reverse(b.0));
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
                    signature_note = "单文件 EXE · 可导入工具箱或封装为 WTDR.Pack 任务".into();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_import_ids_safely() {
        assert_eq!(convert_to_safe_import_id("My App v2.0!"), "my-app-v2-0");
        assert_eq!(convert_to_safe_import_id("_ut_inno"), "ut-inno");
    }

    #[test]
    fn parses_wtdr_pack_ini() {
        let ini = ";comment\r\n[Pack]\r\nConfigVer=2\r\nTitle=测试包\r\nSys=Win11\r\nArch=X64\r\nApply_Path=C:\\Tools\r\nRunTiming=2\r\n[Pack.Before]\r\nTask1=R|prep.cmd||1\r\n[Pack.After]\r\nTask1=R|setup.exe|/S|1\r\n";
        let meta = parse_wtdr_pack_config_ini(ini);
        assert_eq!(meta.title, "测试包");
        assert_eq!(meta.arch, "X64");
        assert_eq!(meta.run_timing, "2");
        assert_eq!(meta.before_tasks, vec!["R|prep.cmd||1"]);
        assert_eq!(meta.after_tasks, vec!["R|setup.exe|/S|1"]);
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
}
