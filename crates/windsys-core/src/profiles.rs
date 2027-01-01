use crate::encoding::strip_win_verbatim_prefix;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const BUILTIN_PROFILES: &[&str] = &["pro-standard", "pro-ltsc-like"];
pub const BASE_PROFILE_HEADER: &str = "# Windsys-Base-Profile: ";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEntry {
    pub name: String,
    pub file_name: String,
    pub builtin: bool,
    pub base_profile: Option<String>,
}

pub fn is_valid_workspace(dir: &Path) -> bool {
    dir.join("catalog").join("appx-catalog.yaml").is_file()
        && dir.join("catalog").join("packs-catalog.yaml").is_file()
}

/// Detects a valid workspace from explicit environment variables or by walking up
/// from the current executable's directory (used for portable Release self-binding).
pub fn detect_workspace_from_env_or_exe() -> Option<PathBuf> {
    for env_key in ["WINDSYS_FOR_YOU_ROOT", "WINDSYS_WORKFLOW_ROOT"] {
        if let Ok(env_root) = std::env::var(env_key) {
            let p = PathBuf::from(env_root);
            if is_valid_workspace(&p) {
                return Some(PathBuf::from(strip_win_verbatim_prefix(&p)));
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..8 {
            if let Some(dir) = cur {
                if is_valid_workspace(dir) {
                    return Some(PathBuf::from(strip_win_verbatim_prefix(dir)));
                }
                cur = dir.parent();
            } else {
                break;
            }
        }
    }
    None
}

pub fn auto_detect_workspace() -> Option<PathBuf> {
    if let Some(ws) = detect_workspace_from_env_or_exe() {
        return Some(ws);
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur: Option<&Path> = Some(&cwd);
        for _ in 0..8 {
            if let Some(dir) = cur {
                if is_valid_workspace(dir) {
                    return Some(PathBuf::from(strip_win_verbatim_prefix(dir)));
                }
                cur = dir.parent();
            } else {
                break;
            }
        }
    }
    None
}

pub fn normalize_profile_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.len() >= 5
        && trimmed.is_char_boundary(trimmed.len() - 5)
        && trimmed[trimmed.len() - 5..].eq_ignore_ascii_case(".yaml")
    {
        trimmed[..trimmed.len() - 5].to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn canonical_builtin_name(name: &str) -> Option<&'static str> {
    let clean = normalize_profile_name(name);
    BUILTIN_PROFILES
        .iter()
        .copied()
        .find(|b| b.eq_ignore_ascii_case(&clean))
}

pub fn is_builtin_profile(name: &str) -> bool {
    canonical_builtin_name(name).is_some()
}

pub fn is_windows_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn is_safe_profile_name(name: &str) -> bool {
    let trimmed = normalize_profile_name(name);
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || is_windows_reserved_device_name(&trimmed)
    {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

pub fn safe_profile_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    if !is_safe_profile_name(name) {
        return Err("无效的配置文件名（仅允许字母、数字、点、下划线和连字符）。".into());
    }
    let clean = normalize_profile_name(name);
    Ok(root.join("profiles").join(format!("{clean}.yaml")))
}

pub fn resolve_profile_path(root: &Path, profile: &str) -> Result<PathBuf, String> {
    let trimmed = profile.trim().trim_matches('"');
    let direct = PathBuf::from(trimmed);
    if direct.is_file() {
        return Ok(direct);
    }
    let cand1 = root.join("profiles").join(trimmed);
    if cand1.is_file() {
        return Ok(cand1);
    }
    let cand2 = root.join("profiles").join(format!("{trimmed}.yaml"));
    if cand2.is_file() {
        return Ok(cand2);
    }
    Err(format!("Profile not found: {profile}"))
}

pub fn read_base_profile_header(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    if is_builtin_profile(&stem) {
        return None;
    }
    if let Ok(raw) = fs::read_to_string(path) {
        for line in raw.trim_start_matches('\u{feff}').lines().take(5) {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix(BASE_PROFILE_HEADER) {
                let candidate = normalize_profile_name(rest);
                if !candidate.is_empty() && is_safe_profile_name(&candidate) {
                    return Some(
                        canonical_builtin_name(&candidate)
                            .map(str::to_string)
                            .unwrap_or(candidate),
                    );
                }
            }
        }
    }
    let lower = stem.to_ascii_lowercase();
    for builtin in BUILTIN_PROFILES {
        let prefix = format!("{builtin}-");
        if lower.starts_with(&prefix) {
            return Some((*builtin).to_string());
        }
    }
    None
}

pub fn list_profiles_in_dir(root: &Path) -> Vec<ProfileEntry> {
    let pdir = root.join("profiles");
    let Ok(entries) = fs::read_dir(&pdir) else {
        return Vec::new();
    };
    let mut items: Vec<ProfileEntry> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("yaml"))
                    .unwrap_or(false)
            {
                let file_name = p.file_name()?.to_string_lossy().to_string();
                let name = p.file_stem()?.to_string_lossy().to_string();
                let builtin = is_builtin_profile(&name);
                let base_profile = if builtin {
                    None
                } else {
                    read_base_profile_header(&p)
                };
                Some(ProfileEntry {
                    name,
                    file_name,
                    builtin,
                    base_profile,
                })
            } else {
                None
            }
        })
        .collect();

    items.sort_by(|a, b| {
        let rank = |entry: &ProfileEntry| -> (u8, usize, String) {
            if entry.builtin {
                let pos = canonical_builtin_name(&entry.name)
                    .and_then(|c| BUILTIN_PROFILES.iter().position(|x| *x == c))
                    .unwrap_or(usize::MAX);
                (0, pos, entry.name.to_ascii_lowercase())
            } else {
                (1, 0, entry.name.to_ascii_lowercase())
            }
        };
        rank(a).cmp(&rank(b))
    });
    items
}

fn local_yymmdd() -> String {
    chrono::Local::now().format("%y%m%d").to_string()
}

pub fn generate_unique_branch_name(root: &Path, base_name: &str) -> Result<String, String> {
    let clean_base = normalize_profile_name(base_name);
    if !is_safe_profile_name(&clean_base) {
        return Err("无效的基础配置名称。".into());
    }
    let canon_base = canonical_builtin_name(&clean_base).unwrap_or(&clean_base);
    let prefix = format!("{canon_base}-{}", local_yymmdd());
    let first_path = root.join("profiles").join(format!("{prefix}.yaml"));
    if !first_path.exists() && !is_builtin_profile(&prefix) {
        return Ok(prefix);
    }
    for n in 2..=999 {
        let cand = format!("{prefix}-{n}");
        let cand_path = root.join("profiles").join(format!("{cand}.yaml"));
        if !cand_path.exists() && !is_builtin_profile(&cand) {
            return Ok(cand);
        }
    }
    Err("无法生成唯一的分支文件名，请手动指定名称。".into())
}

pub fn write_profile_yaml_guarded(
    root: &Path,
    name: &str,
    value: &Value,
    base_profile: Option<&str>,
) -> Result<(String, PathBuf, String, Option<String>), String> {
    let path = safe_profile_path(root, name)?;
    let clean = normalize_profile_name(name);
    if is_builtin_profile(&clean) {
        return Err(
            "内置预设 pro-standard / pro-ltsc-like 为只读模板，不可覆盖，请保存为自定义分支。"
                .into(),
        );
    }
    let effective_base = base_profile
        .map(normalize_profile_name)
        .filter(|b| !b.is_empty() && is_safe_profile_name(b))
        .map(|b| {
            canonical_builtin_name(&b)
                .map(str::to_string)
                .unwrap_or(b)
        })
        .or_else(|| {
            if path.is_file() {
                read_base_profile_header(&path)
            } else {
                None
            }
        });
    let body = serde_yaml_ng::to_string(value).map_err(|e| format!("序列化 YAML 失败: {e}"))?;
    let full_yaml = if let Some(ref base) = effective_base {
        format!("{BASE_PROFILE_HEADER}{base}\n{body}")
    } else {
        body
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, full_yaml.as_bytes())
        .map_err(|e| format!("写入 {} 失败: {}", path.display(), e))?;
    Ok((clean, path, full_yaml, effective_base))
}

pub fn fork_profile_branch_in_dir(
    root: &Path,
    source_name: &str,
    value: &Value,
    custom_name: Option<&str>,
) -> Result<(String, PathBuf, String, String), String> {
    let lineage = if let Some(builtin) = canonical_builtin_name(source_name) {
        builtin.to_string()
    } else {
        let src_path = safe_profile_path(root, source_name)?;
        read_base_profile_header(&src_path).unwrap_or_else(|| normalize_profile_name(source_name))
    };

    let target = match custom_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let cn = normalize_profile_name(raw);
            if !is_safe_profile_name(&cn) {
                return Err("无效的配置文件名（仅允许字母、数字、点、下划线和连字符）。".into());
            }
            if is_builtin_profile(&cn) {
                return Err("不能使用内置只读预设名称作为分支名，请另起名称。".into());
            }
            cn
        }
        None => generate_unique_branch_name(root, &lineage)?,
    };

    let (clean, path, yaml, eff_base) =
        write_profile_yaml_guarded(root, &target, value, Some(&lineage))?;
    Ok((clean, path, yaml, eff_base.unwrap_or(lineage)))
}

pub fn rename_profile_in_dir(
    root: &Path,
    old_name: &str,
    new_name: &str,
) -> Result<(String, PathBuf, Option<String>), String> {
    let old_path = safe_profile_path(root, old_name)?;
    let new_path = safe_profile_path(root, new_name)?;
    let old_clean = normalize_profile_name(old_name);
    let new_clean = normalize_profile_name(new_name);
    if is_builtin_profile(&old_clean) {
        return Err("内置只读预设不可重命名。".into());
    }
    if is_builtin_profile(&new_clean) {
        return Err("不能使用内置预设名称。".into());
    }
    if !old_path.is_file() {
        return Err(format!("找不到要重命名的分支: {old_clean}.yaml"));
    }
    if old_clean.eq_ignore_ascii_case(&new_clean) {
        if old_clean == new_clean {
            return Ok((new_clean, new_path.clone(), read_base_profile_header(&new_path)));
        }
    } else if new_path.exists() {
        return Err(format!("目标分支已存在: {new_clean}.yaml"));
    }
    fs::rename(&old_path, &new_path).map_err(|e| format!("重命名分支失败: {e}"))?;
    let base = read_base_profile_header(&new_path);
    Ok((new_clean, new_path, base))
}

pub fn delete_profile_in_dir(root: &Path, name: &str) -> Result<(), String> {
    let path = safe_profile_path(root, name)?;
    let clean = normalize_profile_name(name);
    if is_builtin_profile(&clean) {
        return Err("内置只读预设不可删除。".into());
    }
    if !path.is_file() {
        return Err(format!("找不到要删除的分支: {clean}.yaml"));
    }
    fs::remove_file(&path).map_err(|e| format!("删除分支失败: {e}"))
}

pub fn read_yaml_as_json(path: &Path) -> Result<Value, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("读取 {} 失败: {}", path.display(), e))?;
    parse_yaml_str_as_json(&raw)
        .map_err(|e| format!("解析 YAML {} 失败: {}", path.display(), e))
}

pub fn parse_yaml_str_as_json(raw: &str) -> Result<Value, String> {
    let stripped = raw.trim_start_matches('\u{feff}');
    serde_yaml_ng::from_str::<Value>(stripped).map_err(|e| e.to_string())
}

pub fn write_json_as_yaml(path: &Path, value: &Value) -> Result<String, String> {
    let yaml = serde_yaml_ng::to_string(value).map_err(|e| format!("序列化 YAML 失败: {e}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, yaml.as_bytes())
        .map_err(|e| format!("写入 {} 失败: {}", path.display(), e))?;
    Ok(yaml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("windsys_core_prof_{tag}_{nanos}"));
        fs::create_dir_all(dir.join("profiles")).unwrap();
        dir
    }

    #[test]
    fn builtin_guard_and_fork_work() {
        let root = make_temp_root("guard");
        let sample = json!({ "meta": { "code": "Standard" }, "appx": { "strict": false } });
        assert!(write_profile_yaml_guarded(&root, "pro-standard", &sample, None).is_err());
        assert!(delete_profile_in_dir(&root, "pro-ltsc-like").is_err());
        assert!(rename_profile_in_dir(&root, "PRO-STANDARD.YAML", "x").is_err());

        let (n1, p1, y1, b1) =
            fork_profile_branch_in_dir(&root, "pro-standard", &sample, None).unwrap();
        assert_eq!(b1, "pro-standard");
        assert!(y1.starts_with(BASE_PROFILE_HEADER));
        assert_eq!(read_base_profile_header(&p1).as_deref(), Some("pro-standard"));

        let (n2, _, _, _) =
            fork_profile_branch_in_dir(&root, "pro-standard", &sample, None).unwrap();
        assert_eq!(n2, format!("{n1}-2"));

        let (ren, rp, rb) = rename_profile_in_dir(&root, &n1, "my-branch").unwrap();
        assert_eq!(ren, "my-branch");
        assert_eq!(rb.as_deref(), Some("pro-standard"));
        assert!(rp.is_file());
        delete_profile_in_dir(&root, &ren).unwrap();
        assert!(!rp.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_dot_reserved_and_non_ascii_profile_names() {
        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "trailing.",
            "CON",
            "con.yaml",
            "NUL",
            "PRN.custom",
            "AUX",
            "COM1",
            "lpt9",
            "中文配置",
            "a/b",
            r"a\b",
        ] {
            assert!(!is_safe_profile_name(bad), "should reject '{bad}'");
        }
        assert!(is_safe_profile_name("my-branch_2026.v1"));
        assert!(is_safe_profile_name("pro-standard-261225.yaml"));
        assert_eq!(normalize_profile_name("中文"), "中文");
    }

    #[test]
    fn profile_yaml_roundtrip_preserves_hidden_and_unknown_fields() {
        let root = make_temp_root("roundtrip");
        let yaml_in = r#"
meta:
  code: Custom
  registeredOwner: HiddenOwner
  timeZone: Tokyo Standard Time
  workgroup: LABGROUP
  futureMetaKey: metaVal
appx:
  strict: true
  keepList:
    - Microsoft.WindowsStore
deployUi:
  wtdrTakeover: false
  outDate:
    mode: days_after_build
    customOutDateExtra: 42
volumes:
  - key: Admin
    inherit: false
    enableAdminUser: true
    skipOobe: true
    customUser: OpsUser
    adminGroup: true
    nameTemplate: "Win11 Name"
    descTemplate: "Custom Description Kept"
    unknownVolumeKey: keep-me
output:
  optimizeWim: false
futureRootSection:
  enabled: true
  note: preserved
"#;
        let parsed = parse_yaml_str_as_json(yaml_in).unwrap();
        let (_, path, _, _) =
            write_profile_yaml_guarded(&root, "compat-test", &parsed, Some("pro-standard"))
                .unwrap();
        let reloaded = read_yaml_as_json(&path).unwrap();

        assert_eq!(reloaded["meta"]["registeredOwner"], "HiddenOwner");
        assert_eq!(reloaded["meta"]["timeZone"], "Tokyo Standard Time");
        assert_eq!(reloaded["meta"]["workgroup"], "LABGROUP");
        assert_eq!(reloaded["meta"]["futureMetaKey"], "metaVal");
        assert_eq!(reloaded["appx"]["strict"], true);
        assert_eq!(reloaded["deployUi"]["wtdrTakeover"], false);
        assert_eq!(reloaded["deployUi"]["outDate"]["customOutDateExtra"], 42);
        assert_eq!(reloaded["volumes"][0]["customUser"], "OpsUser");
        assert_eq!(reloaded["volumes"][0]["adminGroup"], true);
        assert_eq!(reloaded["volumes"][0]["descTemplate"], "Custom Description Kept");
        assert_eq!(reloaded["volumes"][0]["unknownVolumeKey"], "keep-me");
        assert_eq!(reloaded["output"]["optimizeWim"], false);
        assert_eq!(reloaded["futureRootSection"]["enabled"], true);
        assert_eq!(reloaded["futureRootSection"]["note"], "preserved");

        let _ = fs::remove_dir_all(&root);
    }
}
