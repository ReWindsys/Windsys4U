use crate::encoding::{read_text_auto_encoding, write_text_utf8_nobom};
use crate::pack_builder::new_wtdr_pack;
use crate::profiles::read_yaml_as_json;
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ToolboxUserOverlay {
    pub enabled_overrides: BTreeMap<String, bool>,
    pub custom_tools: Vec<Value>,
}

pub fn toolbox_user_overlay_path(repo_root: &Path) -> PathBuf {
    repo_root.join(r"assets\toolbox-custom\toolbox-user.json")
}

pub fn read_toolbox_user_overlay(repo_root: &Path) -> ToolboxUserOverlay {
    let path = toolbox_user_overlay_path(repo_root);
    if !path.is_file() {
        return ToolboxUserOverlay::default();
    }
    let Ok(raw) = read_text_auto_encoding(&path) else {
        return ToolboxUserOverlay::default();
    };
    serde_json::from_str::<ToolboxUserOverlay>(raw.trim_start_matches('\u{feff}'))
        .unwrap_or_default()
}

pub fn write_toolbox_user_overlay(
    repo_root: &Path,
    overlay: &ToolboxUserOverlay,
) -> Result<(), String> {
    let path = toolbox_user_overlay_path(repo_root);
    let json = serde_json::to_string_pretty(overlay).map_err(|e| e.to_string())?;
    write_text_utf8_nobom(&path, &format!("{json}\r\n"))
}

pub fn is_builtin_toolbox_id(repo_root: &Path, id: &str) -> Result<bool, String> {
    let tb_path = repo_root.join(r"catalog\toolbox-catalog.yaml");
    if !tb_path.is_file() {
        return Ok(false);
    }
    let base = read_yaml_as_json(&tb_path)?;
    Ok(base
        .get("tools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter().any(|t| {
                t.get("sourceType").and_then(Value::as_str) != Some("user_imported")
                    && t.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .eq_ignore_ascii_case(id)
            })
        })
        .unwrap_or(false))
}

/// Loads the effective toolbox catalog by merging Git-tracked read-only `catalog/toolbox-catalog.yaml`
/// with Git-ignored local user overlay `assets/toolbox-custom/toolbox-user.json`
/// (enabled overrides + user-imported custom tools).
pub fn load_effective_toolbox_catalog(repo_root: &Path) -> Result<Value, String> {
    let tb_path = repo_root.join(r"catalog\toolbox-catalog.yaml");
    let mut base = read_yaml_as_json(&tb_path)?;
    let overlay = read_toolbox_user_overlay(repo_root);

    let mut merged: Vec<Value> = Vec::new();
    let mut seen_ids: Vec<String> = Vec::new();

    if let Some(arr) = base.get("tools").and_then(Value::as_array) {
        for item in arr {
            let mut cloned = item.clone();
            if let Some(id) = cloned.get("id").and_then(Value::as_str).map(str::to_string) {
                seen_ids.push(id.to_ascii_lowercase());
                if let Some((_, &ov_enabled)) = overlay
                    .enabled_overrides
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&id))
                {
                    if let Some(obj) = cloned.as_object_mut() {
                        obj.insert("enabled".into(), json!(ov_enabled));
                    }
                }
            }
            merged.push(cloned);
        }
    }

    for custom in overlay.custom_tools {
        let cid = custom
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if cid.is_empty() || seen_ids.iter().any(|x| x == &cid) {
            continue;
        }
        seen_ids.push(cid);
        merged.push(custom);
    }

    base["tools"] = Value::Array(merged);
    Ok(base)
}

pub fn save_toolbox_selection_overlay(
    repo_root: &Path,
    enabled_ids: &[String],
) -> Result<(), String> {
    let tb_path = repo_root.join(r"catalog\toolbox-catalog.yaml");
    let base = read_yaml_as_json(&tb_path)?;
    let mut overlay = read_toolbox_user_overlay(repo_root);

    let mut next_overrides = BTreeMap::new();
    if let Some(arr) = base.get("tools").and_then(Value::as_array) {
        for item in arr {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let default_on = item.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            let target_on = enabled_ids.iter().any(|e| e.eq_ignore_ascii_case(id));
            if target_on != default_on {
                next_overrides.insert(id.to_string(), target_on);
            }
        }
    }
    overlay.enabled_overrides = next_overrides;

    for custom in overlay.custom_tools.iter_mut() {
        if let Some(id) = custom.get("id").and_then(Value::as_str).map(str::to_string) {
            let target_on = enabled_ids.iter().any(|e| e.eq_ignore_ascii_case(&id));
            if let Some(obj) = custom.as_object_mut() {
                obj.insert("enabled".into(), json!(target_on));
            }
        }
    }

    write_toolbox_user_overlay(repo_root, &overlay)
}

pub fn upsert_custom_toolbox_entry(repo_root: &Path, entry: Value) -> Result<(), String> {
    let id = entry
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return Err("Custom toolbox entry missing id.".into());
    }
    if is_builtin_toolbox_id(repo_root, &id)? {
        return Err(format!(
            "ID '{id}' 与内置工具箱条目冲突，请更换自定义 ID（内置条目不可被覆盖）。"
        ));
    }
    let mut overlay = read_toolbox_user_overlay(repo_root);
    overlay.custom_tools.retain(|t| {
        !t.get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .eq_ignore_ascii_case(&id)
    });
    overlay.custom_tools.push(entry);
    write_toolbox_user_overlay(repo_root, &overlay)
}

pub fn remove_custom_toolbox_entry(repo_root: &Path, id: &str) -> Result<bool, String> {
    if is_builtin_toolbox_id(repo_root, id)? {
        return Err(format!("内置工具箱条目 '{id}' 不可删除。"));
    }
    let mut overlay = read_toolbox_user_overlay(repo_root);
    let before = overlay.custom_tools.len();
    overlay.custom_tools.retain(|t| {
        !(t.get("sourceType").and_then(Value::as_str) == Some("user_imported")
            && t.get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .eq_ignore_ascii_case(id))
    });
    let removed = overlay.custom_tools.len() != before;
    if removed {
        write_toolbox_user_overlay(repo_root, &overlay)?;
    }
    Ok(removed)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolboxBuildResult {
    pub output_path: PathBuf,
    pub included: usize,
    pub skipped: Vec<String>,
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating '{}': {e}", dst.display()))?;
    for entry in WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| e.to_string())?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(entry.path(), &target).map_err(|e| {
                format!(
                    "Failed copying '{}' -> '{}': {e}",
                    entry.path().display(),
                    target.display()
                )
            })?;
        }
    }
    Ok(())
}

pub fn copy_tool_payload(src: &Path, dst_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_dir).map_err(|e| e.to_string())?;
    if src.is_dir() {
        copy_dir_recursive(src, dst_dir)
    } else if src.is_file() {
        let leaf = src
            .file_name()
            .ok_or_else(|| format!("Invalid source path: {}", src.display()))?;
        fs::copy(src, dst_dir.join(leaf))
            .map(|_| ())
            .map_err(|e| format!("Failed copying '{}': {e}", src.display()))
    } else {
        Err(format!("Source payload not found: {}", src.display()))
    }
}

pub fn get_binary_arch_rank(full_path: &Path) -> i32 {
    static X64_DIR: OnceLock<Regex> = OnceLock::new();
    static X64_NAME: OnceLock<Regex> = OnceLock::new();
    static X86_DIR: OnceLock<Regex> = OnceLock::new();
    static X86_NAME: OnceLock<Regex> = OnceLock::new();
    static ARM_DIR: OnceLock<Regex> = OnceLock::new();
    static ARM_NAME: OnceLock<Regex> = OnceLock::new();

    let lower = full_path.to_string_lossy().to_lowercase();
    let mut score = 50;
    if X64_DIR
        .get_or_init(|| Regex::new(r"\\(64|x64|amd64)\\").unwrap())
        .is_match(&lower)
        || X64_NAME
            .get_or_init(|| Regex::new(r"(x64|amd64|64[ks]?\.exe$)").unwrap())
            .is_match(&lower)
    {
        score -= 30;
    }
    if lower.contains("net.4") {
        score -= 20;
    }
    if X86_DIR
        .get_or_init(|| Regex::new(r"\\(32|x86)\\").unwrap())
        .is_match(&lower)
        || X86_NAME
            .get_or_init(|| Regex::new(r"(x86|32\.exe$)").unwrap())
            .is_match(&lower)
    {
        score += 30;
    }
    if ARM_DIR
        .get_or_init(|| Regex::new(r"\\arm64\\").unwrap())
        .is_match(&lower)
        || ARM_NAME
            .get_or_init(|| Regex::new(r"64a\.exe$").unwrap())
            .is_match(&lower)
    {
        score += 40;
    }
    if lower.contains("net.3.5") {
        score += 25;
    }
    score
}

pub fn find_exe_in_directory(dir: &Path, preferred_exe: &str) -> Option<PathBuf> {
    if preferred_exe.trim().is_empty() {
        return None;
    }
    let exact = dir.join(preferred_exe);
    if exact.is_file() {
        return Some(exact);
    }
    let leaf = Path::new(preferred_exe)
        .file_name()?
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut hits: Vec<PathBuf> = WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&leaf)
        })
        .map(|e| e.into_path())
        .collect();
    hits.sort_by_key(|p| (get_binary_arch_rank(p), p.to_string_lossy().len()));
    hits.into_iter().next()
}

pub fn create_windows_shortcut(
    lnk_path: &Path,
    target_path: &str,
    arguments: &str,
    working_dir: &str,
    description: &str,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let lnk = lnk_path.to_path_buf();
        let target = target_path.to_string();
        let args = arguments.to_string();
        let cwd = working_dir.to_string();
        let desc = description.to_string();
        // Run on a short-lived dedicated thread so COM STA never conflicts with Tauri/Tokio apartments
        std::thread::spawn(move || -> Result<(), String> {
            use windows::core::{Interface, HSTRING};
            use windows::Win32::System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            };
            use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

            unsafe {
                let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let did_init = hr.is_ok();
                let res = (|| -> Result<(), String> {
                    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {e}"))?;
                    let target_h = HSTRING::from(&target);
                    link.SetPath(&target_h)
                        .map_err(|e| format!("SetPath failed: {e}"))?;
                    if !args.is_empty() {
                        let args_h = HSTRING::from(&args);
                        link.SetArguments(&args_h)
                            .map_err(|e| format!("SetArguments failed: {e}"))?;
                    }
                    if !cwd.is_empty() {
                        let cwd_h = HSTRING::from(&cwd);
                        link.SetWorkingDirectory(&cwd_h)
                            .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
                    }
                    if !desc.is_empty() {
                        let desc_h = HSTRING::from(&desc);
                        link.SetDescription(&desc_h)
                            .map_err(|e| format!("SetDescription failed: {e}"))?;
                    }
                    let persist: IPersistFile = link
                        .cast()
                        .map_err(|e| format!("QueryInterface(IPersistFile) failed: {e}"))?;
                    let lnk_h = HSTRING::from(lnk.to_string_lossy().as_ref());
                    persist
                        .Save(&lnk_h, true)
                        .map_err(|e| format!("IPersistFile::Save failed: {e}"))?;
                    Ok(())
                })();
                if did_init {
                    CoUninitialize();
                }
                res
            }
        })
        .join()
        .map_err(|_| "Shortcut creator thread panicked".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (lnk_path, target_path, arguments, working_dir, description);
        Err("Windows shortcuts can only be created on Windows.".into())
    }
}

pub fn build_custom_toolbox_pack<F>(
    toolbox_catalog: &Value,
    repo_root: &Path,
    seven_zip_path: &Path,
    output_pack_path: &Path,
    mut on_log: F,
) -> Result<ToolboxBuildResult, String>
where
    F: FnMut(&str, &str),
{
    let cache_root = repo_root.join(r"assets\toolbox-cache");
    let legacy_root = repo_root.join(r"assets\toolbox-legacy");
    let custom_root = repo_root.join(r"assets\toolbox-custom");
    let stage_dir = repo_root
        .join("work")
        .join(format!("_toolbox_stage_{}", Local::now().format("%Y%m%d_%H%M%S")));
    let tool_root = stage_dir.join(r"Program Files\WindsysTool");
    let menu_root =
        stage_dir.join(r"ProgramData\Microsoft\Windows\Start Menu\Programs\Windsys 工具箱");

    fs::create_dir_all(&tool_root).map_err(|e| e.to_string())?;
    fs::create_dir_all(&menu_root).map_err(|e| e.to_string())?;

    let mut included = 0usize;
    let mut skipped = Vec::new();

    let res = (|| -> Result<(), String> {
        let tools = toolbox_catalog
            .get("tools")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        for tool in tools {
            if !tool.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
                continue;
            }
            let id = tool.get("id").and_then(Value::as_str).unwrap_or("");
            let target_sub = tool
                .get("targetSubDir")
                .and_then(Value::as_str)
                .unwrap_or("");
            let dest_dir = if target_sub.trim().is_empty() {
                tool_root.clone()
            } else {
                tool_root.join(target_sub)
            };
            let source_type = tool
                .get("sourceType")
                .and_then(Value::as_str)
                .unwrap_or("");

            let mut resolved_source: Option<(PathBuf, &'static str)> = None;
            if source_type == "built_in_script" {
                let rel = tool
                    .get("scriptSource")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let sp = repo_root.join(rel);
                if sp.is_file() {
                    resolved_source = Some((sp, "builtin"));
                }
            } else if source_type == "local_runtime" {
                let cache_dir = cache_root.join(id);
                let cache_nonempty = cache_dir.is_dir()
                    && fs::read_dir(&cache_dir)
                        .map(|mut rd| rd.next().is_some())
                        .unwrap_or(false);
                if cache_nonempty {
                    resolved_source = Some((cache_dir, "cache"));
                } else {
                    let rt_rel = tool
                        .get("runtimeRelPath")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !rt_rel.trim().is_empty() {
                        let rp = repo_root.join(rt_rel);
                        if rp.exists() {
                            resolved_source = Some((rp, "runtime"));
                        }
                    }
                }
            } else if source_type == "user_imported" {
                let cache_dir = cache_root.join(id);
                let cache_nonempty = cache_dir.is_dir()
                    && fs::read_dir(&cache_dir)
                        .map(|mut rd| rd.next().is_some())
                        .unwrap_or(false);
                if cache_nonempty {
                    resolved_source = Some((cache_dir, "cache"));
                } else {
                    let rel = tool
                        .get("customRelPath")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !rel.trim().is_empty() {
                        let cp = custom_root.join(rel);
                        if cp.exists() {
                            resolved_source = Some((cp, "custom"));
                        }
                    }
                }
            } else {
                let cache_dir = cache_root.join(id);
                let cache_nonempty = cache_dir.is_dir()
                    && fs::read_dir(&cache_dir)
                        .map(|mut rd| rd.next().is_some())
                        .unwrap_or(false);
                if cache_nonempty {
                    resolved_source = Some((cache_dir, "cache"));
                } else {
                    let legacy_rel = tool
                        .get("legacyRelPath")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !legacy_rel.trim().is_empty() {
                        let lp = legacy_root.join(legacy_rel);
                        if lp.exists() {
                            resolved_source = Some((lp, "legacy"));
                        }
                    }
                }
            }

            let Some((src_path, source_tag)) = resolved_source else {
                skipped.push(id.to_string());
                on_log(
                    "stderr",
                    &format!("警告: Toolbox item '{id}' is enabled but has no available files in cache or legacy."),
                );
                continue;
            };

            copy_tool_payload(&src_path, &dest_dir)?;

            let target_exe = tool.get("targetExe").and_then(Value::as_str).unwrap_or("");
            let mut found_local = find_exe_in_directory(&dest_dir, target_exe);
            if found_local.is_none() && !target_sub.trim().is_empty() {
                let mut cands: Vec<PathBuf> = WalkDir::new(&dest_dir)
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
                        matches!(ext.as_str(), "exe" | "msi" | "bat" | "cmd")
                    })
                    .map(|e| e.into_path())
                    .collect();
                cands.sort_by_key(|p| {
                    let ext_rank = match p
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("exe") => 0u8,
                        Some("msi") => 1u8,
                        _ => 2u8,
                    };
                    let depth = p
                        .strip_prefix(&dest_dir)
                        .map(|r| r.components().count())
                        .unwrap_or(99);
                    let rank = get_binary_arch_rank(p);
                    let inv_len = std::cmp::Reverse(p.metadata().map(|m| m.len()).unwrap_or(0));
                    (ext_rank, depth, rank, inv_len)
                });
                found_local = cands.into_iter().next();
            }

            if let Some(found) = found_local {
                let rel_from_stage = found
                    .strip_prefix(&stage_dir)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .replace('/', "\\");
                let runtime_target = format!(r"C:\{rel_from_stage}");
                let shortcut_raw = tool
                    .get("shortcutName")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| tool.get("name").and_then(Value::as_str))
                    .unwrap_or(id);
                let shortcut_name: String = shortcut_raw
                    .chars()
                    .map(|c| {
                        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                            || c.is_control()
                        {
                            '_'
                        } else {
                            c
                        }
                    })
                    .collect::<String>()
                    .trim()
                    .trim_end_matches('.')
                    .to_string();
                let shortcut_final = if shortcut_name.is_empty() {
                    id.to_string()
                } else {
                    shortcut_name
                };
                let lnk_path = menu_root.join(format!("{shortcut_final}.lnk"));
                let working_dir = Path::new(&runtime_target)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| r"C:\Program Files\WindsysTool".into());
                let desc = tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let use_ps = tool
                    .get("usePowerShellLauncher")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);

                if use_ps {
                    create_windows_shortcut(
                        &lnk_path,
                        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                        &format!(r#"-NoProfile -ExecutionPolicy Bypass -File "{runtime_target}""#),
                        &working_dir,
                        desc,
                    )?;
                } else if found
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("msi"))
                    .unwrap_or(false)
                {
                    create_windows_shortcut(
                        &lnk_path,
                        r"C:\Windows\System32\msiexec.exe",
                        &format!(r#"/i "{runtime_target}""#),
                        &working_dir,
                        desc,
                    )?;
                } else {
                    create_windows_shortcut(&lnk_path, &runtime_target, "", &working_dir, desc)?;
                }
            }

            included += 1;
            on_log("stdout", &format!("  >> Toolbox + [{source_tag}] {id}"));
        }

        create_windows_shortcut(
            &menu_root.join("00-工具箱主目录.lnk"),
            r"C:\Program Files\WindsysTool",
            "",
            "",
            "",
        )?;

        new_wtdr_pack(
            &stage_dir,
            output_pack_path,
            "WindsysTool 定制版工具箱",
            seven_zip_path,
            "Win10,Win11",
            "X64",
            "",
            "",
            &[],
            &[],
        )?;
        Ok(())
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    res?;

    Ok(ToolboxBuildResult {
        output_path: output_pack_path.to_path_buf(),
        included,
        skipped,
    })
}
