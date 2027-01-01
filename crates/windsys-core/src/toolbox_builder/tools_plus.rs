use crate::encoding::wildcard_match;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
            if tool.get("coreTracked").and_then(Value::as_bool) == Some(true)
                && !tracked_legacy_files
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(legacy_rel))
            {
                tracked_legacy_files.push(legacy_rel.to_string());
            }
            if toolbox_item_requires_windsys_tools_plus(tool)
                && !allowed_offline_names
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(legacy_rel))
            {
                allowed_offline_names.push(legacy_rel.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
