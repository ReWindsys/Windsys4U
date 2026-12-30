use crate::encoding::{read_text_auto_encoding, wildcard_match, write_text_utf8_nobom};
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

pub const WINDSYS_TOOLS_PLUS_RELEASES_URL: &str =
    "https://github.com/ReWindsys/Windsys4U/releases/latest";

const CORE_TRACKED_LEGACY_FILES: &[&str] = &["DriveLetterNote.exe", "DnsClear.bat"];
const CORE_TRACKED_PACK_IDS: &[&str] = &["notepad_open", "userdirchanger"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolboxItemAvailability {
    pub id: String,
    pub available: bool,
    pub source_location: String,
    pub requires_windsys_tools_plus: bool,
    pub online_updatable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindsysToolsPlusStatus {
    pub state: String, // "installed" | "partial" | "missing"
    pub installed: bool,
    pub present_count: usize,
    pub total_count: usize,
    pub required_pack_ids: Vec<String>,
    pub missing_pack_ids: Vec<String>,
    pub missing_pack_names: Vec<String>,
    pub missing_toolbox_ids: Vec<String>,
    pub missing_toolbox_names: Vec<String>,
    pub download_url: String,
}

fn is_nonempty_dir_or_file(path: &Path) -> bool {
    if path.is_file() {
        return true;
    }
    if path.is_dir() {
        return fs::read_dir(path)
            .map(|mut rd| rd.next().is_some())
            .unwrap_or(false);
    }
    false
}

fn is_core_tracked_legacy_file(legacy_rel: &str) -> bool {
    let trimmed = legacy_rel.trim();
    if trimmed.is_empty() {
        return false;
    }
    CORE_TRACKED_LEGACY_FILES
        .iter()
        .any(|f| f.eq_ignore_ascii_case(trimmed))
}

pub fn toolbox_item_requires_windsys_tools_plus(tool: &Value) -> bool {
    if tool.get("coreTracked").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    let legacy_rel = tool
        .get("legacyRelPath")
        .and_then(Value::as_str)
        .unwrap_or("");
    if is_core_tracked_legacy_file(legacy_rel) {
        return false;
    }
    let source_type = tool
        .get("sourceType")
        .and_then(Value::as_str)
        .unwrap_or("");
    let scrape_only = tool
        .get("scrapeOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    source_type == "esd_legacy" || scrape_only
}

pub fn pack_item_requires_windsys_tools_plus(pack: &Value) -> bool {
    if pack.get("coreTracked").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    let id = pack.get("id").and_then(Value::as_str).unwrap_or("");
    if CORE_TRACKED_PACK_IDS
        .iter()
        .any(|p| p.eq_ignore_ascii_case(id))
    {
        return false;
    }
    let source_type = pack
        .get("sourceType")
        .and_then(Value::as_str)
        .unwrap_or("");
    matches!(source_type, "esd_legacy" | "esd_legacy_modernized")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindsysToolsPlusManifest {
    pub pack_paths: Vec<String>,
    pub legacy_paths: Vec<String>,
    pub all_paths: Vec<String>,
    pub tracked_legacy_files: Vec<String>,
}

pub fn build_windsys_tools_plus_manifest(
    packs_catalog: &Value,
    toolbox_catalog: &Value,
    repo_root: &Path,
    offline_only: bool,
) -> WindsysToolsPlusManifest {
    let packs_dir = repo_root.join(r"assets\packs");
    let mut local_pack_names: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(&packs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    local_pack_names.push(name.to_string());
                }
            }
        }
    }

    let mut pack_paths: Vec<String> = Vec::new();
    if let Some(packs) = packs_catalog.get("packs").and_then(Value::as_array) {
        for pack in packs {
            if !pack_item_requires_windsys_tools_plus(pack) {
                continue;
            }
            let pattern = pack
                .get("packFilePattern")
                .and_then(Value::as_str)
                .unwrap_or("");
            let default_file = pack
                .get("defaultPackFile")
                .and_then(Value::as_str)
                .unwrap_or("");
            for name in &local_pack_names {
                let matched = (!pattern.is_empty() && wildcard_match(name, pattern))
                    || (!default_file.is_empty() && name.eq_ignore_ascii_case(default_file));
                if matched {
                    let rel = format!(r"assets\packs\{name}");
                    if !pack_paths.iter().any(|x| x.eq_ignore_ascii_case(&rel)) {
                        pack_paths.push(rel);
                    }
                }
            }
        }
    }
    pack_paths.sort();

    let mut tracked_legacy_files: Vec<String> = Vec::new();
    let mut allowed_offline_names: Vec<String> = Vec::new();
    if let Some(tools) = toolbox_catalog.get("tools").and_then(Value::as_array) {
        for tool in tools {
            let legacy_rel = tool
                .get("legacyRelPath")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if legacy_rel.is_empty() {
                continue;
            }
            if tool.get("coreTracked").and_then(Value::as_bool) == Some(true) {
                if !tracked_legacy_files
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(legacy_rel))
                {
                    tracked_legacy_files.push(legacy_rel.to_string());
                }
            }
            if toolbox_item_requires_windsys_tools_plus(tool) {
                if !allowed_offline_names
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(legacy_rel))
                {
                    allowed_offline_names.push(legacy_rel.to_string());
                }
            }
        }
    }
    if tracked_legacy_files.is_empty() {
        tracked_legacy_files = CORE_TRACKED_LEGACY_FILES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    }
    tracked_legacy_files.sort();

    let mut legacy_paths: Vec<String> = Vec::new();
    let legacy_dir = repo_root.join(r"assets\toolbox-legacy");
    if legacy_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&legacy_dir) {
            for entry in entries.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if tracked_legacy_files
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(&name))
                {
                    continue;
                }
                if offline_only
                    && !allowed_offline_names
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&name))
                {
                    continue;
                }
                legacy_paths.push(format!(r"assets\toolbox-legacy\{name}"));
            }
        }
    }
    legacy_paths.sort();

    let mut all_paths = pack_paths.clone();
    all_paths.extend(legacy_paths.iter().cloned());

    WindsysToolsPlusManifest {
        pack_paths,
        legacy_paths,
        all_paths,
        tracked_legacy_files,
    }
}

pub fn is_toolbox_item_online_updatable(tool: &Value) -> bool {
    let scrape_only = tool
        .get("scrapeOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if scrape_only {
        return false;
    }
    let source_type = tool
        .get("sourceType")
        .and_then(Value::as_str)
        .unwrap_or("");
    matches!(source_type, "github_release" | "direct_url" | "page_scrape")
}

/// Resolves the actual local source path for a toolbox item, matching packaging rules exactly.
pub fn resolve_toolbox_item_source(tool: &Value, repo_root: &Path) -> Option<(PathBuf, &'static str)> {
    let cache_root = repo_root.join(r"assets\toolbox-cache");
    let legacy_root = repo_root.join(r"assets\toolbox-legacy");
    let custom_root = repo_root.join(r"assets\toolbox-custom");
    let id = tool.get("id").and_then(Value::as_str).unwrap_or("");
    let source_type = tool
        .get("sourceType")
        .and_then(Value::as_str)
        .unwrap_or("");

    if source_type == "built_in_script" {
        let rel = tool
            .get("scriptSource")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !rel.trim().is_empty() {
            let safe_rel = crate::encoding::sanitize_safe_rel_path(rel).ok()?;
            let sp = repo_root.join(safe_rel);
            if sp.is_file() {
                return Some((sp, "builtin"));
            }
        }
        return None;
    }

    let safe_id = crate::encoding::sanitize_safe_filename(id).ok()?;
    let cache_dir = cache_root.join(safe_id);
    if is_nonempty_dir_or_file(&cache_dir) {
        return Some((cache_dir, "cache"));
    }

    if source_type == "local_runtime" {
        let rt_rel = tool
            .get("runtimeRelPath")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !rt_rel.trim().is_empty() {
            let safe_rel = crate::encoding::sanitize_safe_rel_path(rt_rel).ok()?;
            let rp = repo_root.join(safe_rel);
            if is_nonempty_dir_or_file(&rp) {
                return Some((rp, "runtime"));
            }
        }
        return None;
    }

    if source_type == "user_imported" {
        let rel = tool
            .get("customRelPath")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !rel.trim().is_empty() {
            let safe_rel = crate::encoding::sanitize_safe_rel_path(rel).ok()?;
            let cp = custom_root.join(safe_rel);
            if is_nonempty_dir_or_file(&cp) {
                return Some((cp, "custom"));
            }
        }
        return None;
    }

    let legacy_rel = tool
        .get("legacyRelPath")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !legacy_rel.trim().is_empty() {
        let safe_rel = crate::encoding::sanitize_safe_rel_path(legacy_rel).ok()?;
        let lp = legacy_root.join(safe_rel);
        if is_nonempty_dir_or_file(&lp) {
            return Some((lp, "legacy"));
        }
    }
    None
}

pub fn inspect_toolbox_availability(
    toolbox_catalog: &Value,
    repo_root: &Path,
) -> BTreeMap<String, ToolboxItemAvailability> {
    let mut map = BTreeMap::new();
    let tools = toolbox_catalog
        .get("tools")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for tool in tools {
        let id = tool.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let resolved = resolve_toolbox_item_source(tool, repo_root);
        let (available, source_location) = match resolved {
            Some((_, tag)) => (true, tag.to_string()),
            None => (false, "missing".to_string()),
        };
        map.insert(
            id.to_string(),
            ToolboxItemAvailability {
                id: id.to_string(),
                available,
                source_location,
                requires_windsys_tools_plus: toolbox_item_requires_windsys_tools_plus(tool),
                online_updatable: is_toolbox_item_online_updatable(tool),
            },
        );
    }
    map
}

pub fn inspect_windsys_tools_plus_status(
    packs_catalog: &Value,
    toolbox_catalog: &Value,
    repo_root: &Path,
) -> WindsysToolsPlusStatus {
    let packs_dir = repo_root.join(r"assets\packs");
    let mut local_pack_names: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(&packs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| matches!(s.to_ascii_lowercase().as_str(), "7z" | "pack"))
                    .unwrap_or(false)
            {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    local_pack_names.push(name.to_string());
                }
            }
        }
    }

    let mut required_pack_ids = Vec::new();
    let mut missing_pack_ids = Vec::new();
    let mut missing_pack_names = Vec::new();
    let mut total_count = 0usize;
    let mut present_count = 0usize;

    let packs = packs_catalog
        .get("packs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for pack in packs {
        if !pack_item_requires_windsys_tools_plus(pack) {
            continue;
        }
        let id = pack.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = pack.get("name").and_then(Value::as_str).unwrap_or(id);
        let pattern = pack
            .get("packFilePattern")
            .and_then(Value::as_str)
            .unwrap_or("");
        let default_file = pack
            .get("defaultPackFile")
            .and_then(Value::as_str)
            .unwrap_or("");
        required_pack_ids.push(id.to_string());
        total_count += 1;
        let hit = local_pack_names.iter().any(|n| {
            (!pattern.is_empty() && wildcard_match(n, pattern))
                || (!default_file.is_empty() && n.eq_ignore_ascii_case(default_file))
        });
        if hit {
            present_count += 1;
        } else {
            missing_pack_ids.push(id.to_string());
            missing_pack_names.push(name.to_string());
        }
    }

    let mut missing_toolbox_ids = Vec::new();
    let mut missing_toolbox_names = Vec::new();
    let tools = toolbox_catalog
        .get("tools")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for tool in tools {
        if !toolbox_item_requires_windsys_tools_plus(tool) {
            continue;
        }
        let id = tool.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = tool.get("name").and_then(Value::as_str).unwrap_or(id);
        total_count += 1;
        if resolve_toolbox_item_source(tool, repo_root).is_some() {
            present_count += 1;
        } else {
            missing_toolbox_ids.push(id.to_string());
            missing_toolbox_names.push(name.to_string());
        }
    }

    let installed = present_count >= total_count;
    let state = if installed {
        "installed"
    } else if present_count == 0 {
        "missing"
    } else {
        "partial"
    }
    .to_string();

    WindsysToolsPlusStatus {
        state,
        installed,
        present_count,
        total_count,
        required_pack_ids,
        missing_pack_ids,
        missing_pack_names,
        missing_toolbox_ids,
        missing_toolbox_names,
        download_url: WINDSYS_TOOLS_PLUS_RELEASES_URL.to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolboxBuildResult {
    pub output_path: PathBuf,
    pub included: usize,
    pub skipped: Vec<String>,
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.is_dir() {
        return Err(format!("Source directory does not exist: '{}'", src.display()));
    }
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating '{}': {e}", dst.display()))?;
    for entry_res in WalkDir::new(src) {
        let entry = entry_res.map_err(|e| format!("Failed walking '{}': {e}", src.display()))?;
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
                let safe_sub = crate::encoding::sanitize_safe_rel_path(target_sub)?;
                tool_root.join(safe_sub)
            };

            let Some((src_path, source_tag)) = resolve_toolbox_item_source(tool, repo_root) else {
                skipped.push(id.to_string());
                if toolbox_item_requires_windsys_tools_plus(tool) {
                    on_log(
                        "stderr",
                        &format!(
                            "提示: 工具箱条目 '{id}' 需要离线补充包 WindsysTools+.zip 或手动替换，本次打包已跳过。"
                        ),
                    );
                } else {
                    on_log(
                        "stderr",
                        &format!("警告: 工具箱条目 '{id}' 尚未下载缓存，本次打包已跳过。"),
                    );
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn make_core_only_sandbox(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ws_wtplus_{tag}_{nanos}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::create_dir_all(root.join(r"assets\toolbox-legacy")).unwrap();
        fs::create_dir_all(root.join(r"deploy")).unwrap();
        fs::create_dir_all(root.join(r"runtime\privacy")).unwrap();
        fs::write(root.join(r"assets\packs\Notepad_Open_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\packs\UserDirChanger_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\DriveLetterNote.exe"), b"MZ").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\DnsClear.bat"), b"@echo off\r\n").unwrap();
        fs::write(root.join(r"deploy\SuperfetchSet.ps1"), b"").unwrap();
        fs::write(root.join(r"runtime\privacy\OOSU10.exe"), b"MZ").unwrap();
        root
    }

    fn sample_catalogs() -> (Value, Value) {
        let packs = json!({
            "packs": [
                { "id": "notepad_open", "name": "Notepad", "sourceType": "esd_legacy", "packFilePattern": "Notepad_Open_Pack.7z", "defaultPackFile": "Notepad_Open_Pack.7z" },
                { "id": "userdirchanger", "name": "UserDirChanger", "sourceType": "esd_legacy", "packFilePattern": "UserDirChanger_Pack.7z", "defaultPackFile": "UserDirChanger_Pack.7z" },
                { "id": "directx9", "name": "DirectX 9.0c", "sourceType": "esd_legacy", "packFilePattern": "DirectX_Redist_*_Pack.7z", "defaultPackFile": "DirectX_Redist_(June 2010)_Pack.7z" },
                { "id": "win32calc", "name": "Win32Calc", "sourceType": "esd_legacy_modernized", "packFilePattern": "Win32Calc_X64_Pack.7z", "defaultPackFile": "Win32Calc_X64_Pack.7z" },
                { "id": "7zip", "name": "7-Zip", "sourceType": "github_release", "packFilePattern": "7Zip*_X64_Pack.7z", "defaultPackFile": "7Zip_X64_Pack.7z" }
            ]
        });
        let toolbox = json!({
            "tools": [
                { "id": "driveletternote", "name": "DriveLetterNote", "sourceType": "esd_legacy", "legacyRelPath": "DriveLetterNote.exe" },
                { "id": "dnsclear", "name": "DnsClear", "sourceType": "esd_legacy", "legacyRelPath": "DnsClear.bat" },
                { "id": "superfetchset", "name": "SuperfetchSet", "sourceType": "built_in_script", "scriptSource": "deploy/SuperfetchSet.ps1" },
                { "id": "oosu10", "name": "OOSU10", "sourceType": "local_runtime", "runtimeRelPath": "runtime/privacy/OOSU10.exe" },
                { "id": "aida64", "name": "AIDA64", "sourceType": "esd_legacy", "legacyRelPath": "AIDA64" },
                { "id": "cpuz", "name": "CPU-Z", "sourceType": "page_scrape", "scrapeOnly": true, "legacyRelPath": "cpuz_x64.exe" },
                { "id": "everything", "name": "Everything", "sourceType": "page_scrape", "legacyRelPath": "" },
                { "id": "rufus", "name": "Rufus", "sourceType": "github_release", "legacyRelPath": "" }
            ]
        });
        (packs, toolbox)
    }

    #[test]
    fn detects_missing_partial_and_installed_windsys_tools_plus() {
        let root = make_core_only_sandbox("states");
        let (packs, toolbox) = sample_catalogs();

        // 1. Core-only workspace -> missing
        let st_missing = inspect_windsys_tools_plus_status(&packs, &toolbox, &root);
        assert_eq!(st_missing.state, "missing");
        assert!(!st_missing.installed);
        assert_eq!(st_missing.present_count, 0);
        assert_eq!(st_missing.total_count, 4);
        assert_eq!(st_missing.required_pack_ids, vec!["directx9", "win32calc"]);
        assert_eq!(st_missing.missing_pack_ids, vec!["directx9", "win32calc"]);
        assert_eq!(st_missing.missing_toolbox_ids, vec!["aida64", "cpuz"]);

        let avail = inspect_toolbox_availability(&toolbox, &root);
        assert!(avail["driveletternote"].available && !avail["driveletternote"].requires_windsys_tools_plus);
        assert!(avail["dnsclear"].available && !avail["dnsclear"].requires_windsys_tools_plus);
        assert!(avail["superfetchset"].available && avail["superfetchset"].source_location == "builtin");
        assert!(avail["oosu10"].available && avail["oosu10"].source_location == "runtime");
        assert!(!avail["aida64"].available && avail["aida64"].requires_windsys_tools_plus && !avail["aida64"].online_updatable);
        assert!(!avail["cpuz"].available && avail["cpuz"].requires_windsys_tools_plus && !avail["cpuz"].online_updatable);
        assert!(!avail["everything"].available && !avail["everything"].requires_windsys_tools_plus && avail["everything"].online_updatable);
        assert!(!avail["rufus"].available && !avail["rufus"].requires_windsys_tools_plus && avail["rufus"].online_updatable);

        // 2. Empty directory must NOT count as available
        fs::create_dir_all(root.join(r"assets\toolbox-legacy\AIDA64")).unwrap();
        let avail_empty = inspect_toolbox_availability(&toolbox, &root);
        assert!(!avail_empty["aida64"].available);

        // 3. Manual replacement in toolbox-cache unlocks aida64 -> partial
        fs::create_dir_all(root.join(r"assets\toolbox-cache\aida64")).unwrap();
        fs::write(root.join(r"assets\toolbox-cache\aida64\aida64.exe"), b"MZ").unwrap();
        let avail_cached = inspect_toolbox_availability(&toolbox, &root);
        assert!(avail_cached["aida64"].available);
        assert_eq!(avail_cached["aida64"].source_location, "cache");
        let st_partial = inspect_windsys_tools_plus_status(&packs, &toolbox, &root);
        assert_eq!(st_partial.state, "partial");
        assert!(!st_partial.installed);
        assert_eq!(st_partial.present_count, 1);
        assert_eq!(st_partial.missing_toolbox_ids, vec!["cpuz"]);

        // 4. Full overlay -> installed
        fs::write(root.join(r"assets\packs\DirectX_Redist_(June 2010)_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\packs\Win32Calc_X64_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\cpuz_x64.exe"), b"MZ").unwrap();
        let st_full = inspect_windsys_tools_plus_status(&packs, &toolbox, &root);
        assert_eq!(st_full.state, "installed");
        assert!(st_full.installed);
        assert_eq!(st_full.present_count, 4);
        assert!(st_full.missing_pack_ids.is_empty());
        assert!(st_full.missing_toolbox_ids.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_dir_recursive_copies_nested_tree_and_preserves_contents() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("ws_tb_copy_{nanos}"));
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();
        fs::write(src.join("sub").join("b.bin"), b"world").unwrap();

        copy_dir_recursive(&src, &dst).unwrap();
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(dst.join("sub").join("b.bin")).unwrap(), b"world");

        assert!(copy_dir_recursive(&base.join("does_not_exist"), &base.join("dst2")).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn arch_rank_and_find_exe_prefer_x64_over_x86_and_arm64() {
        let x64 = Path::new(r"C:\tool\x64\app.exe");
        let x86 = Path::new(r"C:\tool\x86\app.exe");
        let arm = Path::new(r"C:\tool\arm64\app.exe");
        assert!(get_binary_arch_rank(x64) < get_binary_arch_rank(x86));
        assert!(get_binary_arch_rank(x86) < get_binary_arch_rank(arm));

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ws_tb_find_{nanos}"));
        fs::create_dir_all(dir.join("x86")).unwrap();
        fs::create_dir_all(dir.join("x64")).unwrap();
        fs::write(dir.join(r"x86\demo.exe"), b"MZ").unwrap();
        fs::write(dir.join(r"x64\demo.exe"), b"MZ").unwrap();

        let found = find_exe_in_directory(&dir, "demo.exe").unwrap();
        assert!(found.to_string_lossy().to_ascii_lowercase().contains(r"\x64\demo.exe"));

        let _ = fs::remove_dir_all(&dir);
    }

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

    #[test]
    fn builds_tools_plus_manifest_respecting_core_tracked_and_offline_only() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ws_tp_manifest_{nanos}"));
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::create_dir_all(root.join(r"assets\toolbox-legacy")).unwrap();
        fs::write(root.join(r"assets\packs\DirectX_Redist_(June 2010)_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\packs\CustomCore_Pack.7z"), b"7z").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\CoreTool.exe"), b"MZ").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\OfflineTool.exe"), b"MZ").unwrap();
        fs::write(root.join(r"assets\toolbox-legacy\OnlineLegacy.exe"), b"MZ").unwrap();

        let packs = json!({
            "packs": [
                {
                    "id": "directx9",
                    "sourceType": "esd_legacy",
                    "packFilePattern": "DirectX_Redist_*_Pack.7z",
                    "defaultPackFile": "DirectX_Redist_(June 2010)_Pack.7z"
                },
                {
                    "id": "custom_core",
                    "sourceType": "esd_legacy",
                    "coreTracked": true,
                    "packFilePattern": "CustomCore_*_Pack.7z",
                    "defaultPackFile": "CustomCore_Pack.7z"
                }
            ]
        });
        let toolbox = json!({
            "tools": [
                { "id": "core", "sourceType": "esd_legacy", "coreTracked": true, "legacyRelPath": "CoreTool.exe" },
                { "id": "off", "sourceType": "esd_legacy", "legacyRelPath": "OfflineTool.exe" },
                { "id": "on", "sourceType": "github_release", "legacyRelPath": "OnlineLegacy.exe" }
            ]
        });

        let full = build_windsys_tools_plus_manifest(&packs, &toolbox, &root, false);
        assert_eq!(full.pack_paths, vec![r"assets\packs\DirectX_Redist_(June 2010)_Pack.7z"]);
        assert_eq!(full.tracked_legacy_files, vec!["CoreTool.exe"]);
        assert_eq!(
            full.legacy_paths,
            vec![
                r"assets\toolbox-legacy\OfflineTool.exe",
                r"assets\toolbox-legacy\OnlineLegacy.exe"
            ]
        );

        let offline = build_windsys_tools_plus_manifest(&packs, &toolbox, &root, true);
        assert_eq!(offline.legacy_paths, vec![r"assets\toolbox-legacy\OfflineTool.exe"]);

        let _ = fs::remove_dir_all(&root);
    }
}
