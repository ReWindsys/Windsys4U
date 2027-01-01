use crate::encoding::{read_text_auto_encoding, write_text_utf8_nobom};
use crate::profiles::read_yaml_as_json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn selection_overlay_merges_without_mutating_catalog_yaml() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ws_tb_overlay_{nanos}"));
        fs::create_dir_all(root.join("catalog")).unwrap();
        let cat_yaml = "tools:\n- id: alpha\n  enabled: true\n  sourceType: esd_legacy\n- id: beta\n  enabled: false\n  sourceType: esd_legacy\n";
        let cat_path = root.join(r"catalog\toolbox-catalog.yaml");
        fs::write(&cat_path, cat_yaml).unwrap();

        save_toolbox_selection_overlay(&root, &["beta".to_string()]).unwrap();
        let eff = load_effective_toolbox_catalog(&root).unwrap();
        let tools = eff["tools"].as_array().unwrap();
        assert_eq!(tools[0]["id"], "alpha");
        assert_eq!(tools[0]["enabled"], false);
        assert_eq!(tools[1]["id"], "beta");
        assert_eq!(tools[1]["enabled"], true);
        assert_eq!(fs::read_to_string(&cat_path).unwrap(), cat_yaml);

        let _ = fs::remove_dir_all(&root);
    }
}
