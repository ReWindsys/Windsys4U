use crate::workspace::{
    delete_profile_in_dir, fork_profile_branch_in_dir, is_builtin_profile, list_profiles_in_dir,
    parse_yaml_str_as_json, read_base_profile_header, read_yaml_as_json, rename_profile_in_dir,
    safe_profile_path, strip_win_verbatim_prefix, write_profile_yaml_guarded, AppState,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::State;

pub const MAX_EXTERNAL_PROFILE_BYTES: u64 = 2 * 1024 * 1024;

pub fn validate_external_profile_path_and_size(p: &Path, clean: &str) -> Result<(), String> {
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
pub fn list_profiles(state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    let profiles = list_profiles_in_dir(&root);
    Ok(json!({ "profiles": profiles }))
}

#[tauri::command]
pub fn read_profile(name: String, state: State<'_, AppState>) -> Result<Value, String> {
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

#[tauri::command]
pub fn read_external_profile(path: String) -> Result<Value, String> {
    let clean = path.trim().trim_matches('"');
    let p = PathBuf::from(clean);
    validate_external_profile_path_and_size(&p, clean)?;
    let raw = std::fs::read_to_string(&p).map_err(|e| format!("读取快照失败: {e}"))?;
    let data = parse_yaml_str_as_json(&raw).map_err(|e| format!("解析快照 YAML 失败: {e}"))?;
    if data.get("meta").is_none() || data.get("appx").is_none() {
        return Err(
            "所选 YAML 不是有效的 Windsys 构建配置或快照文件（缺少 meta 或 appx 节点）。".into(),
        );
    }
    Ok(json!({
        "path": strip_win_verbatim_prefix(&p),
        "name": p.file_stem().unwrap_or_default().to_string_lossy(),
        "data": data,
        "yaml": raw
    }))
}

#[tauri::command]
pub fn parse_profile_yaml(yaml: String) -> Result<Value, String> {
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
pub fn save_profile(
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
pub fn fork_profile_branch(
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
pub fn rename_profile(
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
pub fn delete_profile(name: String, state: State<'_, AppState>) -> Result<Value, String> {
    let root = state.get_root()?;
    delete_profile_in_dir(&root, &name)?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        std::fs::write(
            &huge_yaml,
            vec![b'a'; (MAX_EXTERNAL_PROFILE_BYTES as usize) + 1],
        )
        .unwrap();
        assert!(validate_external_profile_path_and_size(&huge_yaml, "huge.yaml").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
