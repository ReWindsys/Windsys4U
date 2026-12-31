mod custom_software;
mod inspect;
mod tis_ini;

pub use custom_software::{
    add_custom_pack_to_profile, flatten_single_wrapper_dir, get_custom_software_inventory,
    import_custom_software, read_custom_packs_manifest, remove_custom_pack_from_profiles,
    remove_custom_software, sanitize_cmd_token, write_custom_packs_manifest,
};
pub use inspect::{convert_to_safe_import_id, inspect_software_import_source};
pub use tis_ini::{import_legacy_tis_ini, parse_legacy_tis_ini_text};

use crate::encoding::wildcard_match;
use crate::profiles::read_yaml_as_json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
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

pub(super) fn reject_any_vbs_in_dir(dir: &Path) -> Result<(), String> {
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

pub(super) fn is_supported_run_ext(ext_no_dot: &str) -> bool {
    matches!(
        ext_no_dot,
        "exe" | "msi" | "cmd" | "bat" | "ps1" | "reg" | "msix" | "appx" | "appxbundle"
    )
}

pub(super) fn format_wtdr_timing_label(run_timing: &str) -> &'static str {
    match run_timing.trim() {
        "1" => "仅部署期",
        "2" => "仅桌面期",
        _ => "部署/桌面均可",
    }
}

pub(super) fn strip_pack_suffix_for_id(stem: &str) -> &str {
    let bytes = stem.as_bytes();
    if bytes.len() > 5
        && (stem[bytes.len() - 5..].eq_ignore_ascii_case("_pack")
            || stem[bytes.len() - 5..].eq_ignore_ascii_case(".pack"))
    {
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

pub(super) fn matches_builtin_core_pack_file(repo_root: &Path, file_name: &str) -> bool {
    for (pat, def) in load_builtin_pack_rules(repo_root) {
        if (!def.is_empty() && file_name.eq_ignore_ascii_case(&def))
            || (!pat.is_empty() && wildcard_match(file_name, &pat))
        {
            return true;
        }
    }
    false
}
