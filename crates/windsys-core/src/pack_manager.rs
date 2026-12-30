use crate::encoding::{
    ensure_parent_dir, read_text_auto_encoding, strip_win_verbatim_prefix, wildcard_match,
    write_text_gbk, write_text_utf8_nobom,
};
use crate::importer::{
    flatten_single_wrapper_dir, inspect_software_import_source, sanitize_cmd_token,
};
use crate::pack_builder::{
    build_http_client_with_info, extract_archive_7z, http_download_file, http_get_text,
    is_cancelled, is_downloaded_file_not_html, new_wtdr_pack, race_cancel,
    resolve_core_pack_output_name, resolve_github_release_asset, resolve_scraped_download_url,
    wait_until_cancelled, CANCELLED_ERR_MSG,
};
use crate::profiles::read_yaml_as_json;
use crate::toolbox_builder::{
    build_custom_toolbox_pack, copy_dir_recursive, load_effective_toolbox_catalog,
    pack_item_requires_windsys_tools_plus, resolve_toolbox_item_source,
    toolbox_item_requires_windsys_tools_plus, WINDSYS_TOOLS_PLUS_RELEASES_URL,
};
use crate::tools::{get_tool_version_line, silent_command};
use chrono::{DateTime, Local, Utc};
use futures_util::stream::{self, StreamExt};
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

fn write_chrome_exe_wrapper(
    meta_payload: &Path,
    exe_name: &str,
    silent_args: &str,
) -> Result<(), String> {
    let safe_exe = sanitize_cmd_token(exe_name, "Chrome 安装文件名", true)?;
    let safe_args = sanitize_cmd_token(silent_args, "Chrome 静默参数", false)?;
    let content = format!(
        "@echo off\r\n\
setlocal enabledelayedexpansion\r\n\
set \"LOG=%SystemRoot%\\Temp\\ChromeInstall.log\"\r\n\
echo [%DATE% %TIME%] Starting \"{safe_exe}\" {safe_args} >> \"%LOG%\"\r\n\
\"%~dp0{safe_exe}\" {safe_args}\r\n\
set \"RC=%ERRORLEVEL%\"\r\n\
echo [%DATE% %TIME%] ExitCode=%RC% >> \"%LOG%\"\r\n\
set /a _w=0\r\n\
:wait_chrome\r\n\
set \"_busy=0\"\r\n\
for %%P in (UpdaterSetup.exe updater.exe GoogleUpdateSetup.exe chrome_installer.exe setup.exe) do (\r\n\
    tasklist /FI \"IMAGENAME eq %%P\" 2>nul | find /I \"%%P\" >nul && set \"_busy=1\"\r\n\
)\r\n\
if \"!_busy!\"==\"0\" goto done\r\n\
if %_w% GEQ 20 goto done\r\n\
set /a _w+=1\r\n\
ping -n 4 127.0.0.1 >nul\r\n\
goto wait_chrome\r\n\
:done\r\n\
if exist \"%ProgramFiles%\\Google\\Chrome\\Application\\chrome.exe\" (\r\n\
    echo [%DATE% %TIME%] OK: chrome.exe present in Program Files. >> \"%LOG%\"\r\n\
) else if exist \"%ProgramFiles(x86)%\\Google\\Chrome\\Application\\chrome.exe\" (\r\n\
    echo [%DATE% %TIME%] OK: chrome.exe present in Program Files (x86). >> \"%LOG%\"\r\n\
) else (\r\n\
    echo [%DATE% %TIME%] WARN: chrome.exe not found after install wait. >> \"%LOG%\"\r\n\
)\r\n\
exit /b 0\r\n"
    );
    write_text_gbk(&meta_payload.join("install_chrome.cmd"), &content)
}

/// Attempts to unwrap Google Chrome's Omaha 4 `ChromeStandaloneSetup64.exe` (`UpdaterSetup.exe`)
/// or detect an already-unpacked `mini_installer.exe` (`chrome_installer.exe`).
/// Returns `Ok(Some(("chrome_installer.exe", detected_version)))` when extracted/detected,
/// or `Ok(None)` for generic/custom EXE installers (e.g. test stubs).
fn extract_chrome_mini_installer(
    seven_zip: &Path,
    src_exe: &Path,
    dest_dir: &Path,
) -> Result<Option<(String, String)>, String> {
    let list_out = silent_command(seven_zip)
        .args(["l", "-ba"])
        .arg(src_exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("Failed invoking 7z.exe to inspect Chrome installer: {e}"))?;
    if !list_out.status.success() {
        return Ok(None);
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    let listing_lower = listing.to_ascii_lowercase();

    static VER_RE: OnceLock<Regex> = OnceLock::new();
    let ver_re = VER_RE.get_or_init(|| Regex::new(r"(\d+\.\d+\.\d+\.\d+)").unwrap());

    // Case B: already a mini_installer.exe / *_chrome_installer.exe
    if listing_lower.contains("chrome.packed.7z") || listing_lower.contains("chrome.7z") {
        let out_exe = dest_dir.join("chrome_installer.exe");
        fs::copy(src_exe, &out_exe).map_err(|e| e.to_string())?;
        let leaf = src_exe
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let ver = ver_re
            .captures(leaf)
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        return Ok(Some(("chrome_installer.exe".to_string(), ver)));
    }

    // Case A: Omaha 4 ChromeStandaloneSetup64.exe (UpdaterSetup.exe containing updater.7z)
    if !listing_lower.contains("updater.7z") {
        return Ok(None);
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "ws_chrome_mini_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let inner_res = (|| -> Result<Option<(String, String)>, String> {
        let out_flag = format!("-o{}", strip_win_verbatim_prefix(&tmp_dir));
        let ex1 = silent_command(seven_zip)
            .args(["e", "-y", &out_flag])
            .arg(src_exe)
            .arg("updater.7z")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Failed extracting updater.7z: {e}"))?;
        let updater_7z = tmp_dir.join("updater.7z");
        if !ex1.status.success() || !updater_7z.is_file() {
            return Ok(None);
        }

        let u_dir = tmp_dir.join("u");
        extract_archive_7z(seven_zip, &updater_7z, &u_dir)?;

        let mut cands: Vec<(u64, PathBuf)> = WalkDir::new(&u_dir)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_type().is_file()
                    && e.file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with("chrome_installer.exe")
            })
            .map(|e| {
                (
                    e.metadata().map(|m| m.len()).unwrap_or(0),
                    e.path().to_path_buf(),
                )
            })
            .collect();
        cands.sort_by(|a, b| b.0.cmp(&a.0));
        let Some((_, mini_path)) = cands.into_iter().next() else {
            return Ok(None);
        };

        let mini_leaf = mini_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let ver = ver_re
            .captures(mini_leaf)
            .map(|c| c[1].to_string())
            .unwrap_or_default();

        let dst_exe = dest_dir.join("chrome_installer.exe");
        fs::copy(&mini_path, &dst_exe).map_err(|e| e.to_string())?;
        Ok(Some(("chrome_installer.exe".to_string(), ver)))
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    inner_res
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareUpdateItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub category: String,
    pub updatable: bool,
    pub has_update: bool,
    pub status: String,
    pub reason: String,
    pub local_version: String,
    pub remote_version: String,
    pub local_file: String,
    pub error: String,
    pub manual_download_url: String,
}

#[derive(Debug, Clone)]
pub struct RemoteHeadInfo {
    pub url: String,
    pub status: String,
    pub etag: String,
    pub last_modified: String,
    pub last_modified_utc: Option<DateTime<Utc>>,
    pub content_length: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTarget {
    All,
    Tools,
    CorePacks,
    Toolbox,
}

#[derive(Debug, Clone)]
pub struct UpdatePacksOptions {
    pub target: UpdateTarget,
    pub only: Vec<String>,
    pub proxy: Option<String>,
    pub force: bool,
    pub skip_download: bool,
}

fn read_versions_state_file(path: &Path) -> BTreeMap<String, Value> {
    if !path.is_file() {
        return BTreeMap::new();
    }
    let Ok(raw) = read_text_auto_encoding(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str::<BTreeMap<String, Value>>(raw.trim_start_matches('\u{feff}'))
        .unwrap_or_default()
}

fn write_versions_state_file(path: &Path, state: &BTreeMap<String, Value>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    write_text_utf8_nobom(path, &format!("{json}\r\n"))
}

fn set_pack_version_entry(repo_root: &Path, pack_id: &str, entry: Value) -> Result<(), String> {
    let path = repo_root.join(r"assets\packs\.versions.json");
    let mut state = read_versions_state_file(&path);
    state.insert(pack_id.to_string(), entry);
    write_versions_state_file(&path, &state)
}

fn set_toolbox_version_entry(repo_root: &Path, tool_id: &str, entry: Value) -> Result<(), String> {
    let path = repo_root.join(r"assets\toolbox-cache\.versions.json");
    let mut state = read_versions_state_file(&path);
    state.insert(tool_id.to_string(), entry);
    write_versions_state_file(&path, &state)
}

fn make_only_set(only: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    for entry in only {
        for part in entry.split(',') {
            let t = part.trim();
            if !t.is_empty() {
                set.insert(t.to_ascii_lowercase());
            }
        }
    }
    set
}

pub fn normalize_version_token(pack_id: &str, tag: &str) -> String {
    let mut clean = tag.trim().to_string();
    if clean.is_empty() {
        return String::new();
    }
    if (clean.starts_with('v') || clean.starts_with('V'))
        && clean.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
    {
        clean = clean[1..].to_string();
    }
    if pack_id == "7zip" {
        static DOT_RE: OnceLock<Regex> = OnceLock::new();
        static FILE_RE: OnceLock<Regex> = OnceLock::new();
        if let Some(c) = DOT_RE
            .get_or_init(|| Regex::new(r"^(\d+)\.(\d+)$").unwrap())
            .captures(&clean)
        {
            let minor = format!("{:0>2}", &c[2]);
            return format!("{}{minor}", &c[1]);
        }
        if let Some(c) = FILE_RE
            .get_or_init(|| Regex::new(r"7z(\d+)-x64").unwrap())
            .captures(&clean)
        {
            return c[1].to_string();
        }
    }
    clean
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect()
}

pub fn test_version_differs(pack_id: &str, local_token: &str, remote_token: &str) -> bool {
    if remote_token.trim().is_empty() {
        return false;
    }
    if local_token.trim().is_empty() {
        return true;
    }
    let nl = normalize_version_token(pack_id, local_token);
    let nr = normalize_version_token(pack_id, remote_token);
    !nl.eq_ignore_ascii_case(&nr)
}

pub fn extract_version_from_file_name(pack_id: &str, file_name: &str) -> String {
    if file_name.trim().is_empty() {
        return String::new();
    }
    if pack_id == "7zip" {
        static Z7_RE: OnceLock<Regex> = OnceLock::new();
        if let Some(c) = Z7_RE
            .get_or_init(|| Regex::new(r"7z(\d+)-x64").unwrap())
            .captures(file_name)
        {
            return c[1].to_string();
        }
    }
    if pack_id == "vcredist" {
        static VC_RE: OnceLock<Regex> = OnceLock::new();
        if let Some(c) = VC_RE
            .get_or_init(|| Regex::new(r"(\d+\.\d+\.\d+|\d{2,3})").unwrap())
            .captures(file_name)
        {
            return c[1].to_string();
        }
    }
    static GEN_RE: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = GEN_RE
        .get_or_init(|| Regex::new(r"[_-](v?\d+(?:\.\d+){1,3})").unwrap())
        .captures(file_name)
    {
        return c[1].to_string();
    }
    String::new()
}

fn get_local_pack_version_token(
    pack_meta: &Value,
    local_file_name: &str,
    ver_entry: Option<&Value>,
) -> String {
    let id = pack_meta.get("id").and_then(Value::as_str).unwrap_or("");
    if let Some(e) = ver_entry {
        if let Some(tag) = e.get("tag").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            return tag.to_string();
        }
        if let Some(v) = e
            .get("version")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return v.to_string();
        }
    }
    if local_file_name.is_empty() {
        return String::new();
    }
    let rx = match id {
        "vcredist" => Some(r"VisualCppRedist_([^_]+)_abbodi1406_Pack\.7z"),
        "7zip" => Some(r"7Zip-([^_]+)_X64_Pack\.7z"),
        "openhashtab" => Some(r"OpenHashTab_([^_]+)_X64_Pack\.7z"),
        "imageglass" => Some(r"ImageGlass_([^_]+)_X64_Pack\.7z"),
        _ => None,
    };
    if let Some(pat) = rx {
        if let Ok(re) = Regex::new(pat) {
            if let Some(c) = re.captures(local_file_name) {
                return c[1].to_string();
            }
        }
    }
    String::new()
}

pub async fn get_remote_head_info(
    client: &Client,
    url: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
) -> Result<RemoteHeadInfo, String> {
    let url_owned = url.to_string();
    let resp = race_cancel(cancel, async {
        client
            .head(&url_owned)
            .timeout(Duration::from_secs(timeout_sec.max(5)))
            .send()
            .await
            .map_err(|e| format!("HEAD request failed for '{url_owned}': {e}"))
    })
    .await?;
    if !resp.status().is_success() {
        return Err(format!("HEAD request returned HTTP {} for '{url}'", resp.status()));
    }
    let headers = resp.headers();
    let etag = headers
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let last_modified = headers
        .get("last-modified")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let content_length = headers
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let last_modified_utc = if !last_modified.is_empty() {
        DateTime::parse_from_rfc2822(&last_modified)
            .ok()
            .map(|dt| dt.with_timezone(&Utc))
    } else {
        None
    };

    Ok(RemoteHeadInfo {
        url: url.to_string(),
        status: resp.status().as_u16().to_string(),
        etag,
        last_modified,
        last_modified_utc,
        content_length,
    })
}

fn find_latest_matching_pack(packs_dir: &Path, pattern: &str) -> Option<(String, SystemTime)> {
    if !packs_dir.is_dir() || pattern.is_empty() {
        return None;
    }
    let mut hits: Vec<(SystemTime, String)> = fs::read_dir(packs_dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() {
                return None;
            }
            let name = p.file_name()?.to_string_lossy().to_string();
            if !wildcard_match(&name, pattern) {
                return None;
            }
            let mtime = p
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((mtime, name))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().next().map(|(t, n)| (n, t))
}

fn format_check_item_log(it: &SoftwareUpdateItem) -> String {
    let label = match it.category.as_str() {
        "update_available" => format!("有可用更新 ({} -> {})", it.local_version, it.remote_version),
        "up_to_date" => format!(
            "已是最新 ({})",
            if !it.remote_version.is_empty() {
                &it.remote_version
            } else {
                &it.local_version
            }
        ),
        "cannot_update" => format!("无法自动更新: {}", it.reason),
        _ => format!("跳过检查: {}", it.reason),
    };
    format!("  [{}] {} -> {}", it.kind, it.name, label)
}

fn format_system_time_ymd(t: SystemTime) -> String {
    let dt: DateTime<Utc> = t.into();
    dt.format("%Y-%m-%d").to_string()
}

fn remove_matching_old_packs_except(packs_dir: &Path, pattern: &str, keep_name: &str) {
    if pattern.trim().is_empty() {
        return;
    }
    if let Ok(rd) = fs::read_dir(packs_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if !name.eq_ignore_ascii_case(keep_name) && wildcard_match(name, pattern) {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

/// Atomically installs a staged pack file into `packs_dir/out_name` and ONLY THEN
/// cleans up other stale archives matching `pattern`. Prevents self-deletion when
/// replacing from a file already inside `packs_dir`, and keeps existing packs intact on failure.
fn commit_staged_pack(
    packs_dir: &Path,
    staged_path: &Path,
    out_name: &str,
    pattern: &str,
) -> Result<PathBuf, String> {
    let out_path = packs_dir.join(out_name);
    if let Err(e) = crate::pack_builder::atomic_replace_file(staged_path, &out_path) {
        let _ = fs::remove_file(staged_path);
        return Err(format!("Failed committing staged pack '{}': {e}", out_path.display()));
    }
    remove_matching_old_packs_except(packs_dir, pattern, out_name);
    Ok(out_path)
}

fn compare_direct_url_update(
    url: &str,
    head: &RemoteHeadInfo,
    ver_entry: Option<&Value>,
    local_mtime: Option<SystemTime>,
) -> (bool, &'static str) {
    let mut compared_by_header = false;
    if let Some(ve) = ver_entry {
        let prev_url = ve.get("url").and_then(Value::as_str).unwrap_or("");
        if !prev_url.is_empty() && !prev_url.eq_ignore_ascii_case(url) {
            return (true, "下载地址已变更");
        }
        let pe = ve.get("etag").and_then(Value::as_str).unwrap_or("");
        let plm = ve.get("lastModified").and_then(Value::as_str).unwrap_or("");
        let plen = ve.get("contentLength").and_then(Value::as_str).unwrap_or("");
        if !pe.is_empty() && !head.etag.is_empty() {
            let changed = pe != head.etag;
            return (changed, if changed { "远端文件已更新" } else { "" });
        }
        if !plm.is_empty() && !head.last_modified.is_empty() {
            let changed = plm != head.last_modified;
            return (changed, if changed { "远端文件已更新" } else { "" });
        }
        if !plen.is_empty() && !head.content_length.is_empty() {
            let changed = plen != head.content_length;
            return (changed, if changed { "远端文件已更新" } else { "" });
        }
        let _ = &mut compared_by_header;
    }
    if !compared_by_header {
        if let (Some(dt), Some(mtime)) = (head.last_modified_utc, local_mtime) {
            let local_dt: DateTime<Utc> = mtime.into();
            if dt > local_dt + chrono::Duration::seconds(60) {
                return (true, "远端文件已更新");
            }
            return (false, "");
        }
        // Without a Last-Modified header and without stored etag/lastModified/contentLength,
        // we cannot prove an untracked local file is current when .versions.json is absent.
        if ver_entry.is_none() {
            return (true, "本地缺少版本记录（建议更新以同步版本状态）");
        }
    }
    (false, "")
}

pub async fn check_updates_async<F>(
    repo_root: &Path,
    scope: &str,
    only: &[String],
    enabled_packs: Option<&[String]>,
    proxy: Option<&str>,
    emit_stream: bool,
    cancel: Arc<AtomicBool>,
    mut on_log: F,
) -> Result<Value, String>
where
    F: FnMut(&str, &str),
{
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERR_MSG.into());
    }
    let safe_scope = match scope {
        "Packs" | "packs" => "Packs",
        "Toolbox" | "toolbox" => "Toolbox",
        _ => "All",
    };
    let only_set = make_only_set(only);
    let enabled_pack_set: Option<HashSet<String>> = enabled_packs.map(|list| {
        list.iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    });
    let (client, resolved_proxy) = build_http_client_with_info(proxy, 20)?;

    if emit_stream {
        on_log("stdout", &format!("网络代理: {}", resolved_proxy.detail));
        on_log("stdout", &format!("开始检查软件更新 (范围: {safe_scope})..."));
    }

    let mut items: Vec<SoftwareUpdateItem> = Vec::new();

    if safe_scope == "All" || safe_scope == "Packs" {
        if emit_stream {
            on_log("stdout", "=== 正在检查核心软件包与运行库更新（并发） ===");
        }
        let catalog = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
        let packs_dir = repo_root.join(r"assets\packs");
        let versions_state = read_versions_state_file(&packs_dir.join(".versions.json"));
        let only_empty = only_set.is_empty();
        let list: Vec<Value> = catalog
            .get("packs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| {
                let id = m.get("id").and_then(Value::as_str).unwrap_or("");
                only_set.is_empty() || only_set.contains(&id.to_ascii_lowercase())
            })
            .collect();

        let pack_stream = stream::iter(list.into_iter().map(|meta| {
            let client = client.clone();
            let packs_dir = packs_dir.clone();
            let versions_state = versions_state.clone();
            let enabled_pack_set = enabled_pack_set.clone();
            let cancel = Arc::clone(&cancel);
            async move {
                if cancel.load(Ordering::Acquire) {
                    return None;
                }
                let id = meta.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let name = meta.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
                let src_type = meta.get("sourceType").and_then(Value::as_str).unwrap_or("");
                let pattern = meta.get("packFilePattern").and_then(Value::as_str).unwrap_or("");
                let manual_url = meta
                    .get("manualDownloadUrl")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let hit = find_latest_matching_pack(&packs_dir, pattern);
                let ver_entry = versions_state.get(&id);
                let local_name = hit.as_ref().map(|(n, _)| n.clone()).unwrap_or_default();
                let local_ver = get_local_pack_version_token(&meta, &local_name, ver_entry);

                if src_type == "toolbox_builder" {
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "pack".into(),
                        category: "skipped".into(),
                        updatable: false,
                        has_update: false,
                        status: if hit.is_some() { "local_only" } else { "missing" }.into(),
                        reason: "由工具箱子项动态打包生成，请在「WindsysTool 工具箱」页签检查".into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }

                if only_empty {
                    if let Some(ref ep_set) = enabled_pack_set {
                        if !ep_set.contains(&id.to_ascii_lowercase()) {
                            return Some(SoftwareUpdateItem {
                                id,
                                name,
                                kind: "pack".into(),
                                category: "skipped".into(),
                                updatable: false,
                                has_update: false,
                                status: if hit.is_some() { "local_only" } else { "missing" }.into(),
                                reason: "当前方案未勾选启用，跳过在线检查".into(),
                                local_version: local_ver,
                                remote_version: String::new(),
                                local_file: local_name,
                                error: String::new(),
                                manual_download_url: manual_url,
                            });
                        }
                    }
                }

                if matches!(src_type, "esd_legacy" | "esd_legacy_modernized") {
                    if hit.is_none() && pack_item_requires_windsys_tools_plus(&meta) {
                        let dl_url = if manual_url.is_empty() {
                            WINDSYS_TOOLS_PLUS_RELEASES_URL.to_string()
                        } else {
                            manual_url
                        };
                        return Some(SoftwareUpdateItem {
                            id,
                            name,
                            kind: "pack".into(),
                            category: "cannot_update".into(),
                            updatable: false,
                            has_update: false,
                            status: "missing".into(),
                            reason: "缺少离线补充包 WindsysTools+.zip，请下载解压覆盖至工作流根目录，或点击手动替换".into(),
                            local_version: local_ver,
                            remote_version: String::new(),
                            local_file: local_name,
                            error: String::new(),
                            manual_download_url: dl_url,
                        });
                    }
                    let reason = match src_type {
                        "esd_legacy_modernized" => "本地定制组件，无在线版本源（支持手动替换）",
                        _ => "本地静态组件，无官方在线检查源（支持手动替换）",
                    };
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "pack".into(),
                        category: "skipped".into(),
                        updatable: false,
                        has_update: false,
                        status: if hit.is_some() { "local_only" } else { "missing" }.into(),
                        reason: reason.into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }

                let res = match src_type {
                    "github_release" => {
                        let repo = meta.get("repo").and_then(Value::as_str).unwrap_or("");
                        let regex = meta.get("assetRegex").and_then(Value::as_str).unwrap_or("");
                        resolve_github_release_asset(&client, repo, regex, Some(cancel.as_ref()))
                            .await
                            .map(|asset| {
                                let has_upd = hit.is_none()
                                    || test_version_differs(&id, &local_ver, &asset.tag_name);
                                (
                                    has_upd,
                                    asset.tag_name,
                                    if hit.is_none() {
                                        "本地缺少该安装包"
                                    } else if has_upd {
                                        "检测到新版本"
                                    } else {
                                        ""
                                    }
                                    .to_string(),
                                    local_ver.clone(),
                                )
                            })
                    }
                    "page_scrape" => {
                        let page_url = meta.get("pageUrl").and_then(Value::as_str).unwrap_or("");
                        let link_re = meta.get("linkRegex").and_then(Value::as_str).unwrap_or("");
                        let base_url = meta.get("baseUrl").and_then(Value::as_str).unwrap_or("");
                        resolve_scraped_download_url(
                            &client,
                            page_url,
                            link_re,
                            base_url,
                            Some(cancel.as_ref()),
                        )
                        .await
                        .map(|dl_url| {
                            let leaf = dl_url
                                .split('?')
                                .next()
                                .unwrap_or(&dl_url)
                                .rsplit('/')
                                .next()
                                .unwrap_or("")
                                .to_string();
                            let prev_url = ver_entry
                                .and_then(|e| e.get("url").and_then(Value::as_str))
                                .unwrap_or("");
                            let prev_tag = ver_entry
                                .and_then(|e| e.get("tag").and_then(Value::as_str))
                                .unwrap_or("");
                            let has_upd = if hit.is_none() {
                                true
                            } else if !prev_url.is_empty() {
                                !prev_url.eq_ignore_ascii_case(&dl_url)
                            } else if !prev_tag.is_empty() {
                                !prev_tag.eq_ignore_ascii_case(&leaf)
                            } else {
                                true
                            };
                            let reason = if hit.is_none() {
                                "本地缺少该安装包"
                            } else if has_upd {
                                "检测到新文件版本"
                            } else {
                                ""
                            };
                            (has_upd, leaf, reason.to_string(), local_ver.clone())
                        })
                    }
                    "direct_url" => {
                        let url = meta.get("downloadUrl").and_then(Value::as_str).unwrap_or("");
                        get_remote_head_info(&client, url, 12, Some(cancel.as_ref()))
                            .await
                            .map(|head| {
                                let remote_label = if let Some(dt) = head.last_modified_utc {
                                    dt.format("%Y-%m-%d").to_string()
                                } else if !head.etag.is_empty() {
                                    head.etag.trim_matches('"').to_string()
                                } else {
                                    "online".into()
                                };
                                let (has_upd, reason) = if let Some((_, mtime)) = &hit {
                                    compare_direct_url_update(url, &head, ver_entry, Some(*mtime))
                                } else {
                                    (true, "本地缺少该安装包")
                                };
                                let lv = if !local_ver.is_empty() {
                                    local_ver.clone()
                                } else if let Some((_, mtime)) = &hit {
                                    format_system_time_ymd(*mtime)
                                } else {
                                    String::new()
                                };
                                (has_upd, remote_label, reason.to_string(), lv)
                            })
                    }
                    _ => {
                        return Some(SoftwareUpdateItem {
                            id,
                            name,
                            kind: "pack".into(),
                            category: "skipped".into(),
                            updatable: false,
                            has_update: false,
                            status: if hit.is_some() { "local_only" } else { "missing" }.into(),
                            reason: "无在线检查规则".into(),
                            local_version: local_ver,
                            remote_version: String::new(),
                            local_file: local_name,
                            error: String::new(),
                            manual_download_url: manual_url,
                        });
                    }
                };

                if cancel.load(Ordering::Acquire) {
                    return None;
                }

                Some(match res {
                    Ok((has_upd, remote_ver, reason, lv)) => SoftwareUpdateItem {
                        id,
                        name,
                        kind: "pack".into(),
                        category: if has_upd { "update_available" } else { "up_to_date" }.into(),
                        updatable: true,
                        has_update: has_upd,
                        status: if hit.is_none() {
                            "missing"
                        } else if has_upd {
                            "update_available"
                        } else {
                            "up_to_date"
                        }
                        .into(),
                        reason,
                        local_version: lv,
                        remote_version: remote_ver,
                        local_file: local_name,
                        error: String::new(),
                        manual_download_url: manual_url,
                    },
                    Err(err_msg) => SoftwareUpdateItem {
                        id,
                        name,
                        kind: "pack".into(),
                        category: "cannot_update".into(),
                        updatable: true,
                        has_update: false,
                        status: "check_failed".into(),
                        reason: format!("检测失败: {err_msg}"),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        error: err_msg,
                        manual_download_url: manual_url,
                    },
                })
            }
        }))
        .buffer_unordered(8);

        tokio::pin!(pack_stream);
        loop {
            let next = tokio::select! {
                biased;
                _ = wait_until_cancelled(&cancel) => return Err(CANCELLED_ERR_MSG.into()),
                item = pack_stream.next() => item,
            };
            let Some(item_opt) = next else { break; };
            if let Some(it) = item_opt {
                if emit_stream {
                    on_log("stdout", &format_check_item_log(&it));
                    if let Ok(line) = serde_json::to_string(&it) {
                        on_log("stdout", &format!("[CHECK_ITEM] {line}"));
                    }
                }
                items.push(it);
            }
        }
    }

    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERR_MSG.into());
    }

    if safe_scope == "All" || safe_scope == "Toolbox" {
        if emit_stream {
            on_log("stdout", "=== 正在检查 WindsysTool 工具箱更新（并发） ===");
        }
        let tb_catalog = load_effective_toolbox_catalog(repo_root)?;
        let cache_root = repo_root.join(r"assets\toolbox-cache");
        let versions_state = read_versions_state_file(&cache_root.join(".versions.json"));
        let only_empty = only_set.is_empty();
        let list: Vec<Value> = tb_catalog
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|t| {
                let id = t.get("id").and_then(Value::as_str).unwrap_or("");
                only_set.is_empty() || only_set.contains(&id.to_ascii_lowercase())
            })
            .collect();

        let tb_stream = stream::iter(list.into_iter().map(|tool| {
            let client = client.clone();
            let repo_root_owned = repo_root.to_path_buf();
            let cache_root = cache_root.clone();
            let versions_state = versions_state.clone();
            let cancel = Arc::clone(&cancel);
            async move {
                if cancel.load(Ordering::Acquire) {
                    return None;
                }
                let id = tool.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let name = tool.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
                let enabled = tool.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                let src_type = tool.get("sourceType").and_then(Value::as_str).unwrap_or("");
                let manual_url = tool
                    .get("manualDownloadUrl")
                    .or_else(|| tool.get("pageUrl"))
                    .or_else(|| tool.get("downloadUrl"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| {
                        tool.get("repo")
                            .and_then(Value::as_str)
                            .map(|r| format!("https://github.com/{r}/releases/latest"))
                    })
                    .unwrap_or_default();

                let cache_dir = cache_root.join(&id);
                let has_cache = cache_dir.is_dir()
                    && fs::read_dir(&cache_dir)
                        .map(|mut rd| rd.next().is_some())
                        .unwrap_or(false);
                let ver_entry = versions_state.get(&id);
                let local_ver = ver_entry
                    .and_then(|e| e.get("tag").and_then(Value::as_str))
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        if has_cache {
                            fs::metadata(&cache_dir)
                                .and_then(|m| m.modified())
                                .ok()
                                .map(format_system_time_ymd)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();

                if only_empty && !enabled {
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: "skipped".into(),
                        updatable: false,
                        has_update: false,
                        status: "local_only".into(),
                        reason: "当前未勾选启用，跳过在线检查".into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: String::new(),
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }
                if matches!(
                    src_type,
                    "esd_legacy" | "built_in_script" | "user_imported" | "local_runtime"
                ) {
                    if src_type == "esd_legacy"
                        && toolbox_item_requires_windsys_tools_plus(&tool)
                        && resolve_toolbox_item_source(&tool, &repo_root_owned).is_none()
                    {
                        let dl_url = if manual_url.is_empty() {
                            WINDSYS_TOOLS_PLUS_RELEASES_URL.to_string()
                        } else {
                            manual_url
                        };
                        return Some(SoftwareUpdateItem {
                            id,
                            name,
                            kind: "toolbox".into(),
                            category: "cannot_update".into(),
                            updatable: false,
                            has_update: false,
                            status: "missing".into(),
                            reason: "缺少离线补充包 WindsysTools+.zip，请下载解压覆盖至工作流根目录，或点击手动替换".into(),
                            local_version: local_ver,
                            remote_version: String::new(),
                            local_file: String::new(),
                            error: String::new(),
                            manual_download_url: dl_url,
                        });
                    }
                    let skip_reason = match src_type {
                        "built_in_script" => "内置开源脚本，随工作流同步更新",
                        "user_imported" => "用户手动导入项，不参与自动更新",
                        "local_runtime" => {
                            "默认复用内置轻量签名版（在线新版体积显著增大，如需新版可点击手动替换）"
                        }
                        _ => "本地内置工具（无官方直链），支持手动替换",
                    };
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: "skipped".into(),
                        updatable: false,
                        has_update: false,
                        status: "local_only".into(),
                        reason: skip_reason.into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: String::new(),
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }
                if tool.get("scrapeOnly").and_then(Value::as_bool).unwrap_or(false) {
                    if toolbox_item_requires_windsys_tools_plus(&tool)
                        && resolve_toolbox_item_source(&tool, &repo_root_owned).is_none()
                    {
                        let dl_url = if manual_url.is_empty() {
                            WINDSYS_TOOLS_PLUS_RELEASES_URL.to_string()
                        } else {
                            manual_url
                        };
                        return Some(SoftwareUpdateItem {
                            id,
                            name,
                            kind: "toolbox".into(),
                            category: "cannot_update".into(),
                            updatable: false,
                            has_update: false,
                            status: "missing".into(),
                            reason: "缺少离线补充包 WindsysTools+.zip，请下载解压覆盖至工作流根目录，或点击手动替换".into(),
                            local_version: local_ver,
                            remote_version: String::new(),
                            local_file: String::new(),
                            error: String::new(),
                            manual_download_url: dl_url,
                        });
                    }
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: "cannot_update".into(),
                        updatable: false,
                        has_update: false,
                        status: "local_only".into(),
                        reason: "官方网站含下载防护/交互验证，无法自动抓取，可点击打开下载页后手动替换".into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: String::new(),
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }

                let res = match src_type {
                    "github_release" => {
                        let repo = tool.get("repo").and_then(Value::as_str).unwrap_or("");
                        let regex = tool.get("assetRegex").and_then(Value::as_str).unwrap_or("");
                        let fb_url = tool
                            .get("fallbackDirectUrl")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let primary = resolve_github_release_asset(
                            &client,
                            repo,
                            regex,
                            Some(cancel.as_ref()),
                        )
                        .await
                        .map(|asset| {
                            let (has_upd, reason) = if !has_cache {
                                (true, "本地尚未缓存最新版")
                            } else if let Some(tag) = ver_entry
                                .and_then(|e| e.get("tag").and_then(Value::as_str))
                                .filter(|s| !s.trim().is_empty())
                            {
                                let diff = test_version_differs(&id, tag, &asset.tag_name);
                                (diff, if diff { "检测到新版本" } else { "" })
                            } else {
                                (true, "本地缓存缺少版本记录（建议更新以同步版本状态）")
                            };
                            (has_upd, asset.tag_name, reason.to_string())
                        });
                        match primary {
                            Ok(v) => Ok(v),
                            Err(err) => {
                                if cancel.load(Ordering::Acquire) {
                                    return None;
                                }
                                if !fb_url.trim().is_empty() {
                                    get_remote_head_info(&client, fb_url, 12, Some(cancel.as_ref()))
                                        .await
                                        .map(|head| {
                                            let label = head
                                                .last_modified_utc
                                                .map(|dt| dt.format("%Y-%m-%d").to_string())
                                                .unwrap_or_else(|| "fallback".into());
                                            (
                                                !has_cache || ver_entry.is_none(),
                                                label,
                                                if !has_cache {
                                                    "本地尚未缓存最新版（备用直链可用）".into()
                                                } else {
                                                    "主源不可用，已探测备用直链".into()
                                                },
                                            )
                                        })
                                        .map_err(|_| err)
                                } else {
                                    Err(err)
                                }
                            }
                        }
                    }
                    "page_scrape" => {
                        let page_url = tool.get("pageUrl").and_then(Value::as_str).unwrap_or("");
                        let link_re = tool.get("linkRegex").and_then(Value::as_str).unwrap_or("");
                        let base_url = tool.get("baseUrl").and_then(Value::as_str).unwrap_or("");
                        resolve_scraped_download_url(
                            &client,
                            page_url,
                            link_re,
                            base_url,
                            Some(cancel.as_ref()),
                        )
                        .await
                        .map(|dl_url| {
                            let leaf = dl_url
                                .split('?')
                                .next()
                                .unwrap_or(&dl_url)
                                .rsplit('/')
                                .next()
                                .unwrap_or("")
                                .to_string();
                            let (has_upd, reason) = if !has_cache {
                                (true, "本地尚未缓存最新版")
                            } else if let Some(prev_file) = ver_entry
                                .and_then(|e| e.get("fileName").and_then(Value::as_str))
                                .filter(|s| !s.trim().is_empty())
                            {
                                let diff = !prev_file.eq_ignore_ascii_case(&leaf);
                                (diff, if diff { "检测到新文件版本" } else { "" })
                            } else {
                                (true, "本地缓存缺少版本记录（建议更新以同步版本状态）")
                            };
                            (has_upd, leaf, reason.to_string())
                        })
                    }
                    "direct_url" => {
                        let url = tool.get("downloadUrl").and_then(Value::as_str).unwrap_or("");
                        get_remote_head_info(&client, url, 12, Some(cancel.as_ref()))
                            .await
                            .map(|head| {
                                let label = head
                                    .last_modified_utc
                                    .map(|dt| dt.format("%Y-%m-%d").to_string())
                                    .or_else(|| {
                                        (!head.etag.is_empty()).then(|| head.etag.trim_matches('"').to_string())
                                    })
                                    .unwrap_or_else(|| "online".into());
                                let (has_upd, reason) = if !has_cache {
                                    (true, "本地尚未缓存最新版")
                                } else {
                                    let mtime = fs::metadata(&cache_dir).and_then(|m| m.modified()).ok();
                                    compare_direct_url_update(url, &head, ver_entry, mtime)
                                };
                                (has_upd, label, reason.to_string())
                            })
                    }
                    _ => return None,
                };

                if cancel.load(Ordering::Acquire) {
                    return None;
                }

                Some(match res {
                    Ok((has_upd, remote_ver, reason)) => SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: if has_upd { "update_available" } else { "up_to_date" }.into(),
                        updatable: true,
                        has_update: has_upd,
                        status: if has_upd { "update_available" } else { "up_to_date" }.into(),
                        reason,
                        local_version: local_ver,
                        remote_version: remote_ver,
                        local_file: String::new(),
                        error: String::new(),
                        manual_download_url: manual_url,
                    },
                    Err(err_msg) => SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: "cannot_update".into(),
                        updatable: true,
                        has_update: false,
                        status: "check_failed".into(),
                        reason: format!("检测失败: {err_msg}"),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: String::new(),
                        error: err_msg,
                        manual_download_url: manual_url,
                    },
                })
            }
        }))
        .buffer_unordered(8);

        tokio::pin!(tb_stream);
        loop {
            let next = tokio::select! {
                biased;
                _ = wait_until_cancelled(&cancel) => return Err(CANCELLED_ERR_MSG.into()),
                item = tb_stream.next() => item,
            };
            let Some(item_opt) = next else { break; };
            if let Some(it) = item_opt {
                if emit_stream {
                    on_log("stdout", &format_check_item_log(&it));
                    if let Ok(line) = serde_json::to_string(&it) {
                        on_log("stdout", &format!("[CHECK_ITEM] {line}"));
                    }
                }
                items.push(it);
            }
        }
    }

    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERR_MSG.into());
    }

    let avail_cnt = items.iter().filter(|x| x.category == "update_available").count();
    let latest_cnt = items.iter().filter(|x| x.category == "up_to_date").count();
    let cannot_cnt = items.iter().filter(|x| x.category == "cannot_update").count();
    let skip_cnt = items.iter().filter(|x| x.category == "skipped").count();

    let summary_obj = json!({
        "ok": true,
        "scope": safe_scope,
        "checkedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "summary": {
            "total": items.len(),
            "updateAvailable": avail_cnt,
            "upToDate": latest_cnt,
            "cannotUpdate": cannot_cnt,
            "skipped": skip_cnt
        },
        "items": items
    });

    if emit_stream {
        on_log(
            "stdout",
            &format!(
                "\n检查完成: 共 {} 项 | 有更新 {avail_cnt} | 已最新 {latest_cnt} | 无法自动更新 {cannot_cnt} | 跳过 {skip_cnt}",
                items.len()
            ),
        );
        if let Ok(s) = serde_json::to_string(&summary_obj) {
            on_log("stdout", &format!("[CHECK_SUMMARY] {s}"));
        }
    }

    Ok(summary_obj)
}

pub async fn run_update_packs_async<F>(
    repo_root: &Path,
    opts: &UpdatePacksOptions,
    cancel: Arc<AtomicBool>,
    mut on_log: F,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
{
    let mut tools = crate::tools::find_workflow_tools(repo_root);
    let downloads_dir = repo_root.join("downloads");
    let packs_dir = repo_root.join(r"assets\packs");
    let reg_dir = repo_root.join(r"runtime\reg");
    fs::create_dir_all(&downloads_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&packs_dir).map_err(|e| e.to_string())?;

    let (client, resolved_proxy) = build_http_client_with_info(opts.proxy.as_deref(), 180)?;
    on_log("stdout", &format!("网络代理: {}", resolved_proxy.detail));
    let effective_proxy_str: Option<String> = resolved_proxy
        .url
        .clone()
        .or_else(|| (resolved_proxy.mode == "direct").then(|| "direct".to_string()));
    let eff_proxy = effective_proxy_str.as_deref();
    let only_set = make_only_set(&opts.only);
    let mut fail_count = 0usize;

    if matches!(opts.target, UpdateTarget::All | UpdateTarget::Tools) {
        let want_7z = only_set.is_empty() || only_set.contains("7zip") || only_set.contains("7z");
        let want_wimlib = only_set.is_empty() || only_set.contains("wimlib");
        let explicit_7z = only_set.contains("7zip") || only_set.contains("7z");

        if want_7z && (tools.seven_zip_path.is_none() || opts.force || explicit_7z) {
            install_portable_7zip_async(
                repo_root,
                &downloads_dir,
                &client,
                eff_proxy,
                opts.force,
                Some(cancel.as_ref()),
                &mut on_log,
            )
            .await?;
            tools = crate::tools::find_workflow_tools(repo_root);
        }
        if want_wimlib {
            update_wimlib_tool(
                repo_root,
                tools.seven_zip_path.as_deref(),
                &downloads_dir,
                &client,
                eff_proxy,
                opts.force,
                Some(cancel.as_ref()),
                &mut on_log,
            )
            .await?;
        }
        if opts.target == UpdateTarget::Tools {
            on_log("stdout", "\nAll requested tool updates finished.");
            return Ok(());
        }
        tools = crate::tools::find_workflow_tools(repo_root);
    }

    let sz = tools
        .seven_zip_path
        .ok_or_else(|| "未检测到 7z.exe，请先在「环境与设置」中点击一键下载便携版 7-Zip。".to_string())?;

    if matches!(opts.target, UpdateTarget::All | UpdateTarget::CorePacks) {
        on_log("stdout", "\n=== [CorePacks] Updating WTDR.Pack software packages ===");
        let catalog = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
        let packs = catalog
            .get("packs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        for meta in packs {
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED_ERR_MSG.into());
            }
            let id = meta.get("id").and_then(Value::as_str).unwrap_or("");
            let src_type = meta.get("sourceType").and_then(Value::as_str).unwrap_or("");
            if matches!(src_type, "esd_legacy" | "esd_legacy_modernized" | "toolbox_builder") {
                continue;
            }
            if !only_set.is_empty() && !only_set.contains(&id.to_ascii_lowercase()) {
                continue;
            }
            let name = meta.get("name").and_then(Value::as_str).unwrap_or(id);
            let stage_dir = repo_root.join("work").join(format!("_pack_stage_{id}"));
            if stage_dir.exists() {
                let _ = fs::remove_dir_all(&stage_dir);
            }
            let step_res = async {
                fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;
                let (mut dl_url, mut file_name, mut tag_label) = match src_type {
                    "github_release" => {
                        let asset = resolve_github_release_asset(
                            &client,
                            meta.get("repo").and_then(Value::as_str).unwrap_or(""),
                            meta.get("assetRegex").and_then(Value::as_str).unwrap_or(""),
                            Some(cancel.as_ref()),
                        )
                        .await?;
                        (asset.url, asset.name, asset.tag_name)
                    }
                    "page_scrape" => {
                        let u = resolve_scraped_download_url(
                            &client,
                            meta.get("pageUrl").and_then(Value::as_str).unwrap_or(""),
                            meta.get("linkRegex").and_then(Value::as_str).unwrap_or(""),
                            meta.get("baseUrl").and_then(Value::as_str).unwrap_or(""),
                            Some(cancel.as_ref()),
                        )
                        .await?;
                        let leaf_raw = u
                            .split('?')
                            .next()
                            .unwrap_or(&u)
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or("");
                        let leaf = crate::encoding::sanitize_safe_filename(leaf_raw)?;
                        (u, leaf.clone(), leaf)
                    }
                    "direct_url" => (
                        meta.get("downloadUrl").and_then(Value::as_str).unwrap_or("").to_string(),
                        crate::encoding::sanitize_safe_filename(
                            meta.get("fileName").and_then(Value::as_str).unwrap_or(""),
                        )?,
                        "latest".to_string(),
                    ),
                    _ => return Err(format!("Unsupported sourceType: {src_type}")),
                };

                file_name = crate::encoding::sanitize_safe_filename(&file_name)?;
                let mut dl_path = downloads_dir.join(&file_name);
                on_log("stdout", &format!("[UPDATE_START] pack:{id}|{name}"));
                on_log("stdout", &format!("  >> [{id}] Downloading {file_name} ({tag_label})..."));

                if let Err(primary_err) = http_download_file(
                    &client,
                    &dl_url,
                    &dl_path,
                    eff_proxy,
                    180,
                    2,
                    Some(cancel.as_ref()),
                )
                .await
                {
                    if cancel.load(Ordering::Acquire) {
                        return Err(CANCELLED_ERR_MSG.into());
                    }
                    if let Some(fb) = meta
                        .get("fallbackDownloadUrl")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                    {
                        let fb_leaf_raw = fb
                            .split('?')
                            .next()
                            .unwrap_or(fb)
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or("fallback.bin");
                        let fb_leaf = crate::encoding::sanitize_safe_filename(fb_leaf_raw)?;
                        on_log("stderr", &format!("  [{id}] Primary URL failed ({primary_err}); trying fallback {fb}"));
                        dl_url = fb.to_string();
                        file_name = fb_leaf;
                        dl_path = downloads_dir.join(&file_name);
                        http_download_file(
                            &client,
                            &dl_url,
                            &dl_path,
                            eff_proxy,
                            180,
                            2,
                            Some(cancel.as_ref()),
                        )
                        .await?;
                    } else {
                        return Err(primary_err);
                    }
                }

                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED_ERR_MSG.into());
                }

                let meta_payload = stage_dir.join("@@Pack@@");
                fs::create_dir_all(&meta_payload).map_err(|e| e.to_string())?;
                let lower = dl_path.to_string_lossy().to_ascii_lowercase();
                let mut before_tasks = Vec::new();
                let mut after_tasks = Vec::new();

                let out_name = if id == "chrome" {
                    if lower.ends_with(".msi") {
                        "Chrome_Enterprise_X64_Pack.7z".into()
                    } else {
                        "Chrome_Standalone_X64_Pack.7z".into()
                    }
                } else {
                    resolve_core_pack_output_name(&meta, &tag_label, &file_name)?
                };
                let run_timing = if (id == "chrome" && lower.ends_with(".msi"))
                    || meta.get("firstDesktop").and_then(Value::as_bool).unwrap_or(false)
                {
                    "2"
                } else {
                    ""
                };
                let mut chrome_inner_installer = false;

                if id == "vcredist" {
                    if lower.ends_with(".zip") {
                        extract_archive_7z(&sz, &dl_path, &meta_payload)?;
                    } else {
                        let inner = meta.get("innerExe").and_then(Value::as_str).unwrap_or("VisualCppRedist_AIO_x86_x64.exe");
                        fs::copy(&dl_path, meta_payload.join(inner)).map_err(|e| e.to_string())?;
                    }
                    after_tasks.push("R|VisualCppRedist_AIO_x86_x64.exe|/ai9 /gm2".into());
                } else if lower.ends_with(".msi") {
                    fs::copy(&dl_path, meta_payload.join(&file_name)).map_err(|e| e.to_string())?;
                    let msi_args = meta
                        .get("msiArgs")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("/qn /norestart");
                    let safe_msi = sanitize_cmd_token(&file_name, "MSI 文件名", true)?;
                    let safe_args = sanitize_cmd_token(msi_args, "MSI 参数", false)?;
                    let log_flag = if id == "chrome" {
                        " /l*v \"%SystemRoot%\\Temp\\ChromeInstall.log\""
                    } else {
                        ""
                    };
                    write_text_gbk(
                        &meta_payload.join("install_msi.cmd"),
                        &format!("@echo off\r\nmsiexec.exe /i \"%~dp0{safe_msi}\" {safe_args}{log_flag}\r\n"),
                    )?;
                    after_tasks.push("R|install_msi.cmd||1".into());
                } else if id == "chrome" {
                    if let Some((mini_name, detected_ver)) =
                        extract_chrome_mini_installer(&sz, &dl_path, &meta_payload)?
                    {
                        chrome_inner_installer = true;
                        if !detected_ver.is_empty() {
                            tag_label = detected_ver;
                        }
                        on_log(
                            "stdout",
                            &format!("  >> [chrome] Extracted native mini_installer ({mini_name}, ver={tag_label})"),
                        );
                        after_tasks.push(format!(
                            "R|{mini_name}|--system-level --do-not-launch-chrome --verbose-logging"
                        ));
                    } else {
                        fs::copy(&dl_path, meta_payload.join(&file_name)).map_err(|e| e.to_string())?;
                        let silent = meta
                            .get("silentArgs")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| meta.get("exeFallbackArgs").and_then(Value::as_str))
                            .unwrap_or("/silent /install");
                        write_chrome_exe_wrapper(&meta_payload, &file_name, silent)?;
                        after_tasks.push("R|install_chrome.cmd||1".into());
                    }
                } else {
                    fs::copy(&dl_path, meta_payload.join(&file_name)).map_err(|e| e.to_string())?;
                    let silent = meta
                        .get("silentArgs")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| meta.get("exeFallbackArgs").and_then(Value::as_str))
                        .unwrap_or("");
                    let safe_fn = crate::encoding::sanitize_wtdr_task_field(&file_name);
                    let safe_silent = crate::encoding::sanitize_wtdr_task_field(silent);
                    if id == "7zip" {
                        before_tasks.push(format!("R|{safe_fn}|{safe_silent}"));
                        let ext_reg = reg_dir.join("7zip_ext.reg");
                        if ext_reg.is_file() {
                            fs::copy(&ext_reg, meta_payload.join("ext.reg")).map_err(|e| e.to_string())?;
                            before_tasks.push("R|ext.reg".into());
                        }
                    } else {
                        after_tasks.push(format!("R|{safe_fn}|{safe_silent}"));
                    }
                }

                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED_ERR_MSG.into());
                }
                let staged_out = packs_dir.join(format!(".{out_name}.{}.tmp", std::process::id()));
                new_wtdr_pack(
                    &stage_dir,
                    &staged_out,
                    name,
                    &sz,
                    "",
                    "X64",
                    "",
                    run_timing,
                    &before_tasks,
                    &after_tasks,
                )?;
                let out_path = commit_staged_pack(
                    &packs_dir,
                    &staged_out,
                    &out_name,
                    meta.get("packFilePattern").and_then(Value::as_str).unwrap_or(""),
                )?;

                let mut entry = json!({
                    "source": "auto",
                    "url": dl_url,
                    "tag": tag_label,
                    "fileName": out_name,
                    "sizeBytes": fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0),
                    "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
                });
                if chrome_inner_installer {
                    entry["innerInstaller"] = json!(true);
                }
                if src_type == "direct_url" {
                    if let Ok(hd) = get_remote_head_info(&client, &dl_url, 10, Some(cancel.as_ref())).await {
                        entry["etag"] = json!(hd.etag);
                        entry["lastModified"] = json!(hd.last_modified);
                        entry["contentLength"] = json!(hd.content_length);
                    }
                }
                set_pack_version_entry(repo_root, id, entry)?;
                on_log("stdout", &format!("  OK [{id}] -> {out_name}"));
                on_log("stdout", &format!("[UPDATE_OK] pack:{id}|{out_name}"));
                Ok::<(), String>(())
            }
            .await;

            let _ = fs::remove_dir_all(&stage_dir);
            if let Err(e) = step_res {
                if cancel.load(Ordering::Acquire) {
                    on_log("stdout", &format!("  >> [{id}] 已终止。"));
                    return Err(CANCELLED_ERR_MSG.into());
                }
                fail_count += 1;
                let one_line = e.replace(['\r', '\n'], " ");
                on_log("stderr", &format!("  FAILED [{id}]: {one_line}"));
                on_log("stdout", &format!("[UPDATE_FAIL] pack:{id}|{one_line}"));
            }
        }
    }

    if matches!(opts.target, UpdateTarget::All | UpdateTarget::Toolbox) {
        on_log("stdout", "\n=== [Toolbox] Updating enabled updatable tools & rebuilding pack ===");
        let tb_catalog = load_effective_toolbox_catalog(repo_root)?;
        let cache_root = repo_root.join(r"assets\toolbox-cache");
        fs::create_dir_all(&cache_root).map_err(|e| e.to_string())?;
        let mut updated = 0usize;
        let mut fallback = 0usize;

        if opts.skip_download {
            on_log("stdout", "  -- skip-download specified; rebuilding toolbox pack from local cache, legacy ESD & custom imports.");
        } else {
            let tools_list = tb_catalog
                .get("tools")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for tool in tools_list {
                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED_ERR_MSG.into());
                }
                if !tool.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                let id = tool.get("id").and_then(Value::as_str).unwrap_or("");
                if !only_set.is_empty() && !only_set.contains(&id.to_ascii_lowercase()) {
                    continue;
                }
                let src_type = tool.get("sourceType").and_then(Value::as_str).unwrap_or("");
                if matches!(
                    src_type,
                    "esd_legacy" | "built_in_script" | "user_imported" | "local_runtime"
                ) {
                    continue;
                }
                if tool.get("scrapeOnly").and_then(Value::as_bool).unwrap_or(false) {
                    fallback += 1;
                    on_log("stdout", &format!("  -- [{id}] No reliable direct download link; using local copy."));
                    continue;
                }
                let name = tool.get("name").and_then(Value::as_str).unwrap_or(id);
                let tool_cache = cache_root.join(id);
                let tmp_ext = repo_root.join("work").join(format!("_tb_dl_{id}"));
                if tmp_ext.exists() {
                    let _ = fs::remove_dir_all(&tmp_ext);
                }

                let step_res = async {
                    fs::create_dir_all(&tmp_ext).map_err(|e| e.to_string())?;
                    let fb_direct = tool
                        .get("fallbackDirectUrl")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty());

                    let resolved = match src_type {
                        "github_release" => resolve_github_release_asset(
                            &client,
                            tool.get("repo").and_then(Value::as_str).unwrap_or(""),
                            tool.get("assetRegex").and_then(Value::as_str).unwrap_or(""),
                            Some(cancel.as_ref()),
                        )
                        .await
                        .map(|asset| (asset.url, asset.name, asset.tag_name)),
                        "page_scrape" => resolve_scraped_download_url(
                            &client,
                            tool.get("pageUrl").and_then(Value::as_str).unwrap_or(""),
                            tool.get("linkRegex").and_then(Value::as_str).unwrap_or(""),
                            tool.get("baseUrl").and_then(Value::as_str).unwrap_or(""),
                            Some(cancel.as_ref()),
                        )
                        .await
                        .map(|u| {
                            let mut leaf = u
                                .split('?')
                                .next()
                                .unwrap_or(&u)
                                .rsplit(['/', '\\'])
                                .next()
                                .unwrap_or("")
                                .to_string();
                            let ll = leaf.to_ascii_lowercase();
                            if leaf.is_empty()
                                || !(ll.ends_with(".zip") || ll.ends_with(".7z") || ll.ends_with(".exe"))
                            {
                                leaf = format!("{id}.zip");
                            }
                            let leaf = crate::encoding::sanitize_safe_filename(&leaf).unwrap_or_else(|_| format!("{id}.zip"));
                            (u, leaf.clone(), leaf)
                        }),
                        "direct_url" => Ok((
                            tool.get("downloadUrl").and_then(Value::as_str).unwrap_or("").to_string(),
                            tool.get("fileName").and_then(Value::as_str).unwrap_or("").to_string(),
                            String::new(),
                        )),
                        _ => Err(format!("Unsupported sourceType: {src_type}")),
                    };

                    let (mut dl_url, mut file_name, mut tb_tag) = match resolved {
                        Ok(v) => v,
                        Err(primary_err) => {
                            if cancel.load(Ordering::Acquire) {
                                return Err(CANCELLED_ERR_MSG.into());
                            }
                            if let Some(fb) = fb_direct {
                                let fb_leaf_raw = fb
                                    .split('?')
                                    .next()
                                    .unwrap_or(fb)
                                    .rsplit(['/', '\\'])
                                    .next()
                                    .unwrap_or("fallback.exe");
                                let fb_leaf = crate::encoding::sanitize_safe_filename(fb_leaf_raw)?;
                                on_log("stderr", &format!("  [{id}] Primary source failed ({primary_err}); trying fallbackDirectUrl {fb}"));
                                (fb.to_string(), fb_leaf.clone(), fb_leaf)
                            } else {
                                return Err(primary_err);
                            }
                        }
                    };

                    if file_name.is_empty() {
                        file_name = format!("{id}.bin");
                    }
                    file_name = crate::encoding::sanitize_safe_filename(&file_name)?;
                    let mut dl_path = downloads_dir.join(format!("tb_{id}_{file_name}"));
                    on_log("stdout", &format!("[UPDATE_START] toolbox:{id}|{name}"));
                    on_log("stdout", &format!("  >> [{id}] Downloading {file_name} ..."));
                    if let Err(dl_err) = http_download_file(
                        &client,
                        &dl_url,
                        &dl_path,
                        eff_proxy,
                        120,
                        2,
                        Some(cancel.as_ref()),
                    )
                    .await
                    {
                        if cancel.load(Ordering::Acquire) {
                            return Err(CANCELLED_ERR_MSG.into());
                        }
                        if let Some(fb) = fb_direct.filter(|u| !u.eq_ignore_ascii_case(&dl_url)) {
                            let fb_leaf = fb
                                .split('?')
                                .next()
                                .unwrap_or(fb)
                                .rsplit('/')
                                .next()
                                .unwrap_or("fallback.exe")
                                .to_string();
                            on_log("stderr", &format!("  [{id}] Primary download failed ({dl_err}); trying fallbackDirectUrl {fb}"));
                            dl_url = fb.to_string();
                            file_name = fb_leaf.clone();
                            tb_tag = fb_leaf;
                            dl_path = downloads_dir.join(format!("tb_{id}_{file_name}"));
                            http_download_file(
                                &client,
                                &dl_url,
                                &dl_path,
                                eff_proxy,
                                120,
                                2,
                                Some(cancel.as_ref()),
                            )
                            .await?;
                        } else {
                            return Err(dl_err);
                        }
                    }

                    if cancel.load(Ordering::Acquire) {
                        return Err(CANCELLED_ERR_MSG.into());
                    }

                    let dl_lower = dl_path.to_string_lossy().to_ascii_lowercase();
                    if dl_lower.ends_with(".zip") || dl_lower.ends_with(".7z") {
                        extract_archive_7z(&sz, &dl_path, &tmp_ext)?;
                        let target_exe = tool.get("targetExe").and_then(Value::as_str);
                        flatten_single_wrapper_dir(&tmp_ext, target_exe)?;
                    } else if dl_lower.ends_with(".exe") {
                        if !is_downloaded_file_not_html(&dl_path) {
                            let _ = fs::remove_file(&dl_path);
                            return Err("Downloaded file appears to be HTML rather than an executable.".into());
                        }
                        let dst_name = if id == "rufus" {
                            "rufus.exe"
                        } else {
                            tool.get("targetExe")
                                .and_then(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(&file_name)
                        };
                        let dst_path = tmp_ext.join(dst_name);
                        ensure_parent_dir(&dst_path)?;
                        fs::copy(&dl_path, &dst_path).map_err(|e| e.to_string())?;
                    }

                    if fs::read_dir(&tmp_ext)
                        .map(|mut rd| rd.next().is_none())
                        .unwrap_or(true)
                    {
                        return Err(format!("Staged extraction produced zero files for {id}."));
                    }

                    if tool_cache.exists() {
                        fs::remove_dir_all(&tool_cache).map_err(|e| e.to_string())?;
                    }
                    fs::create_dir_all(&tool_cache).map_err(|e| e.to_string())?;
                    for entry in fs::read_dir(&tmp_ext).map_err(|e| e.to_string())?.flatten() {
                        fs::rename(entry.path(), tool_cache.join(entry.file_name()))
                            .map_err(|e| e.to_string())?;
                    }

                    let mut entry = json!({
                        "source": "auto",
                        "url": dl_url,
                        "tag": tb_tag,
                        "fileName": file_name,
                        "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
                    });
                    if src_type == "direct_url" {
                        if let Ok(hd) = get_remote_head_info(&client, &dl_url, 10, Some(cancel.as_ref())).await {
                            entry["etag"] = json!(hd.etag);
                            entry["lastModified"] = json!(hd.last_modified);
                            entry["contentLength"] = json!(hd.content_length);
                        }
                    }
                    set_toolbox_version_entry(repo_root, id, entry)?;
                    on_log("stdout", &format!("  OK [{id}] updated in cache."));
                    on_log("stdout", &format!("[UPDATE_OK] toolbox:{id}|{file_name}"));
                    Ok::<(), String>(())
                }
                .await;

                let _ = fs::remove_dir_all(&tmp_ext);
                match step_res {
                    Ok(()) => updated += 1,
                    Err(e) => {
                        if cancel.load(Ordering::Acquire) {
                            on_log("stdout", &format!("  >> [{id}] 已终止。"));
                            return Err(CANCELLED_ERR_MSG.into());
                        }
                        fallback += 1;
                        fail_count += 1;
                        let one_line = e.replace(['\r', '\n'], " ");
                        on_log("stderr", &format!("  [{id}] update failed ({one_line}); keeping existing cache or local copy."));
                        on_log("stdout", &format!("[UPDATE_FAIL] toolbox:{id}|{one_line}"));
                    }
                }
            }
        }

        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED_ERR_MSG.into());
        }

        on_log("stdout", &format!("\n  >> Rebuilding WindsysTool_Custom_X64_Pack.7z (updated={updated}, fallback/skipped={fallback})..."));
        let out_pack = packs_dir.join("WindsysTool_Custom_X64_Pack.7z");
        let res = build_custom_toolbox_pack(&tb_catalog, repo_root, &sz, &out_pack, &mut on_log)?;
        let sz_mb = fs::metadata(&res.output_path).map(|m| m.len()).unwrap_or(0) as f64 / 1_048_576.0;
        on_log("stdout", &format!("  OK WindsysTool_Custom_X64_Pack.7z built ({sz_mb:.2} MB, {} tools included)", res.included));
        if !res.skipped.is_empty() {
            on_log("stderr", &format!("  Skipped (missing files): {}", res.skipped.join(", ")));
        }
    }

    if !only_set.is_empty() && fail_count > 0 {
        return Err(format!("Update-Packs finished with {fail_count} targeted failure(s)."));
    }
    on_log("stdout", "\nAll requested Update-Packs operations finished.");
    Ok(())
}

fn extract_zip_builtin(
    zip_path: &Path,
    dest_dir: &Path,
    seven_zip: Option<&Path>,
) -> Result<(), String> {
    if let Some(sz) = seven_zip.filter(|p| p.is_file()) {
        return extract_archive_7z(sz, zip_path, dest_dir);
    }
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let zp = strip_win_verbatim_prefix(zip_path);
    let dp = strip_win_verbatim_prefix(dest_dir);
    let out = silent_command(crate::tools::system32_powershell())
        .env("WS_ZIP_SRC", &zp)
        .env("WS_ZIP_DST", &dp)
        .args([
            "-NoProfile",
            "-Command",
            "Expand-Archive -LiteralPath $env:WS_ZIP_SRC -DestinationPath $env:WS_ZIP_DST -Force",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed invoking PowerShell Expand-Archive: {e}"))?;
    if !out.status.success() {
        let err = crate::encoding::decode_text_auto(&out.stderr).trim().to_string();
        return Err(format!("Expand-Archive failed: {err}"));
    }
    Ok(())
}

async fn install_portable_7zip_async<F>(
    repo_root: &Path,
    downloads_dir: &Path,
    client: &Client,
    proxy: Option<&str>,
    force: bool,
    cancel: Option<&AtomicBool>,
    on_log: &mut F,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
{
    if is_cancelled(cancel) {
        return Err(CANCELLED_ERR_MSG.into());
    }
    on_log("stdout", "\n=== [Tools] Installing portable 7-Zip (x64) ===");
    let existing = crate::tools::find_workflow_tools(repo_root).seven_zip_path;
    if let Some(ref exe) = existing {
        if !force {
            let ver = get_tool_version_line(exe, &[]).unwrap_or_default();
            on_log("stdout", &format!("  OK Already installed: {} ({ver})", exe.display()));
            return Ok(());
        }
    }

    let asset = resolve_github_release_asset(client, "ip7z/7zip", r"^7z\d+-x64\.msi$", cancel).await?;
    let msi_path = downloads_dir.join(&asset.name);
    on_log(
        "stdout",
        &format!("  >> Downloading {} ({}) ...", asset.name, asset.tag_name),
    );
    http_download_file(client, &asset.url, &msi_path, proxy, 180, 2, cancel).await?;
    if is_cancelled(cancel) {
        return Err(CANCELLED_ERR_MSG.into());
    }

    let stage_dir = repo_root
        .join("work")
        .join(format!("_7z_stage_{}", std::process::id()));
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;

    let msi_str = strip_win_verbatim_prefix(&msi_path);
    let stage_str = strip_win_verbatim_prefix(&stage_dir)
        .trim_end_matches(['\\', '/'])
        .to_string();
    let extract_res = (|| -> Result<(), String> {
        let mut cmd = silent_command(crate::tools::system32_exe("msiexec.exe"));
        cmd.args(["/a", &msi_str, "/qn"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.raw_arg(format!("TARGETDIR=\"{stage_str}\""));
        }
        #[cfg(not(windows))]
        {
            cmd.arg(format!("TARGETDIR={stage_str}"));
        }
        let out = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Failed invoking msiexec.exe: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "msiexec administrative extract failed (exit {:?})",
                out.status.code()
            ));
        }

        let mut exe_src = None;
        let mut dll_src = None;
        for entry in WalkDir::new(&stage_dir).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "7z.exe" && exe_src.is_none() {
                exe_src = Some(entry.path().to_path_buf());
            } else if name == "7z.dll" && dll_src.is_none() {
                dll_src = Some(entry.path().to_path_buf());
            }
        }
        let exe_src = exe_src.ok_or_else(|| "Extracted 7-Zip MSI missing 7z.exe".to_string())?;
        let target_dir = repo_root.join(r"tools\7zip");
        fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
        let dst_exe = target_dir.join("7z.exe");
        fs::copy(&exe_src, &dst_exe).map_err(|e| e.to_string())?;
        if let Some(dll) = dll_src {
            fs::copy(&dll, target_dir.join("7z.dll")).map_err(|e| e.to_string())?;
        }
        let ver = get_tool_version_line(&dst_exe, &[]).unwrap_or_default();
        on_log("stdout", &format!("  OK Installed portable 7-Zip: {ver}"));
        Ok(())
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    extract_res
}

async fn update_wimlib_tool<F>(
    repo_root: &Path,
    sz: Option<&Path>,
    downloads_dir: &Path,
    client: &Client,
    proxy: Option<&str>,
    force: bool,
    cancel: Option<&AtomicBool>,
    on_log: &mut F,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
{
    if is_cancelled(cancel) {
        return Err(CANCELLED_ERR_MSG.into());
    }
    on_log("stdout", "\n=== [Tools] Updating portable wimlib-imagex ===");
    let wimlib_dir = repo_root.join(r"tools\wimlib");
    let wimlib_exe = wimlib_dir.join("wimlib-imagex.exe");
    if wimlib_exe.is_file() && !force {
        let ver = get_tool_version_line(&wimlib_exe, &["--version"]).unwrap_or_default();
        on_log("stdout", &format!("  OK Already installed: {ver}"));
        return Ok(());
    }
    let html = http_get_text(client, "https://wimlib.net/", None, cancel).await?;
    static RE: OnceLock<Regex> = OnceLock::new();
    let caps = RE
        .get_or_init(|| Regex::new(r#"href="(downloads/wimlib-[0-9.]+-windows-x86_64-bin\.zip)""#).unwrap())
        .captures(&html)
        .ok_or_else(|| "Could not locate latest wimlib x86_64 zip URL on https://wimlib.net/".to_string())?;
    let dl_url = format!("https://wimlib.net/{}", &caps[1]);
    let file_name = caps[1].rsplit('/').next().unwrap_or("wimlib.zip");
    let zip_path = downloads_dir.join(file_name);
    on_log("stdout", &format!("  >> Downloading {dl_url} ..."));
    http_download_file(client, &dl_url, &zip_path, proxy, 180, 2, cancel).await?;
    if is_cancelled(cancel) {
        return Err(CANCELLED_ERR_MSG.into());
    }

    let stage_dir = repo_root
        .join("work")
        .join(format!("_wimlib_stage_{}", std::process::id()));
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    let stage_res = (|| -> Result<(), String> {
        extract_zip_builtin(&zip_path, &stage_dir, sz)?;
        let staged_exe = stage_dir.join("wimlib-imagex.exe");
        let src_dir = if staged_exe.is_file() {
            stage_dir.clone()
        } else {
            WalkDir::new(&stage_dir)
                .into_iter()
                .filter_map(Result::ok)
                .find(|e| {
                    e.file_type().is_file()
                        && e.file_name()
                            .to_string_lossy()
                            .eq_ignore_ascii_case("wimlib-imagex.exe")
                })
                .and_then(|e| e.path().parent().map(Path::to_path_buf))
                .ok_or_else(|| "Extracted wimlib archive missing wimlib-imagex.exe".to_string())?
        };
        if wimlib_dir.exists() {
            fs::remove_dir_all(&wimlib_dir).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(&wimlib_dir).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(&src_dir).map_err(|e| e.to_string())?.flatten() {
            fs::rename(entry.path(), wimlib_dir.join(entry.file_name()))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage_dir);
    stage_res?;
    let ver = get_tool_version_line(&wimlib_exe, &["--version"]).unwrap_or_default();
    on_log("stdout", &format!("  OK Installed: {ver}"));
    Ok(())
}

pub fn import_local_tool_binary(
    repo_root: &Path,
    tool_id: &str,
    source_path: &Path,
) -> Result<Value, String> {
    if !source_path.is_file() {
        return Err(format!("文件不存在: {}", source_path.display()));
    }
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "exe" {
        return Err("请选择有效的 .exe 可执行文件。".into());
    }

    let id_norm = tool_id.trim().to_ascii_lowercase();
    let dst = match id_norm.as_str() {
        "oscdimg" => {
            let dir = repo_root.join(r"tools\oscdimg");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let dst = dir.join("oscdimg.exe");
            fs::copy(source_path, &dst).map_err(|e| e.to_string())?;
            dst
        }
        "7zip" | "7z" => {
            let dir = repo_root.join(r"tools\7zip");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let dst = dir.join("7z.exe");
            fs::copy(source_path, &dst).map_err(|e| e.to_string())?;
            if let Some(parent) = source_path.parent() {
                let dll = parent.join("7z.dll");
                if dll.is_file() {
                    fs::copy(&dll, dir.join("7z.dll")).map_err(|e| e.to_string())?;
                }
            }
            dst
        }
        "wimlib" => {
            let dir = repo_root.join(r"tools\wimlib");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let dst = dir.join("wimlib-imagex.exe");
            fs::copy(source_path, &dst).map_err(|e| e.to_string())?;
            if let Some(parent) = source_path.parent() {
                if let Ok(rd) = fs::read_dir(parent) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                        if p.is_file() && name.starts_with("libwim") && name.ends_with(".dll") {
                            fs::copy(&p, dir.join(entry.file_name())).map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
            dst
        }
        other => return Err(format!("不支持导入的工具标识: {other}")),
    };

    Ok(json!({
        "ok": true,
        "toolId": id_norm,
        "path": strip_win_verbatim_prefix(&dst)
    }))
}

pub fn replace_core_pack_from_file(
    repo_root: &Path,
    pack_id: &str,
    source_path: &Path,
    silent_args: Option<&str>,
    seven_zip_path: Option<&Path>,
) -> Result<Value, String> {
    if !source_path.is_file() {
        return Err(format!("Source file not found: {}", source_path.display()));
    }
    let sz_owned;
    let sz = match seven_zip_path {
        Some(p) if p.is_file() => p,
        _ => {
            sz_owned = crate::tools::find_workflow_tools(repo_root)
                .seven_zip_path
                .ok_or_else(|| "7z.exe is required to repackage WTDR.Pack.".to_string())?;
            &sz_owned
        }
    };

    let catalog = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
    let meta = catalog
        .get("packs")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|p| p.get("id").and_then(Value::as_str).unwrap_or("").eq_ignore_ascii_case(pack_id))
        })
        .ok_or_else(|| format!("Unknown core pack ID: {pack_id}"))?;
    if pack_id.eq_ignore_ascii_case("windsystool") {
        return Err(
            "WindsysTool is built from individual toolbox items; replace individual tools in the Toolbox tab instead.".into(),
        );
    }

    let id = meta.get("id").and_then(Value::as_str).unwrap_or(pack_id);
    let packs_dir = repo_root.join(r"assets\packs");
    let reg_dir = repo_root.join(r"runtime\reg");
    fs::create_dir_all(&packs_dir).map_err(|e| e.to_string())?;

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
    let pattern = meta.get("packFilePattern").and_then(Value::as_str).unwrap_or("");
    let default_out = meta.get("defaultPackFile").and_then(Value::as_str).unwrap_or("");
    let run_timing = if meta.get("firstDesktop").and_then(Value::as_bool).unwrap_or(false) {
        "2"
    } else {
        ""
    };

    // Case 1: Pre-built WTDR.Pack .7z
    if ext == ".7z" {
        let out = silent_command(sz)
            .args(["l", "-sccUTF-8"])
            .arg(source_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;
        let listing = format!(
            "{}\n{}",
            crate::encoding::decode_text_auto(&out.stdout),
            crate::encoding::decode_text_auto(&out.stderr)
        );
        static PACK_INI_RE: OnceLock<Regex> = OnceLock::new();
        if !PACK_INI_RE
            .get_or_init(|| Regex::new(r"(?i)@@Pack@@[\\/]Config\.ini").unwrap())
            .is_match(&listing)
        {
            return Err(
                "Selected .7z archive does not contain @@Pack@@\\Config.ini (not a valid WTDR.Pack).".into(),
            );
        }
        let out_name = if wildcard_match(&leaf, pattern) {
            leaf.clone()
        } else {
            default_out.to_string()
        };
        let staged_out = packs_dir.join(format!(".{out_name}.{}.tmp", std::process::id()));
        fs::copy(source_path, &staged_out).map_err(|e| e.to_string())?;
        let out_path = commit_staged_pack(&packs_dir, &staged_out, &out_name, pattern)?;
        set_pack_version_entry(
            repo_root,
            id,
            json!({
                "source": "manual",
                "fileName": out_name,
                "originalFile": leaf,
                "tag": extract_version_from_file_name(pack_id, &leaf),
                "sizeBytes": fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0),
                "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
            }),
        )?;
        return Ok(json!({
            "ok": true,
            "id": id,
            "file": out_name,
            "path": strip_win_verbatim_prefix(&out_path),
            "source": "manual_wtdr_pack"
        }));
    }

    if !matches!(ext.as_str(), ".exe" | ".msi" | ".zip") {
        return Err(format!(
            "Unsupported file type '{ext}' for core pack replacement. Supported: .exe, .msi, .zip, or WTDR .7z."
        ));
    }

    let stage_dir = repo_root
        .join("work")
        .join(format!("_replace_pack_{id}_{}", Local::now().format("%Y%m%d%H%M%S")));
    let meta_payload = stage_dir.join("@@Pack@@");
    fs::create_dir_all(&meta_payload).map_err(|e| e.to_string())?;

    let result = (|| -> Result<Value, String> {
        let main_file = if ext == ".zip" {
            extract_archive_7z(sz, source_path, &meta_payload)?;
            if pack_id.eq_ignore_ascii_case("vcredist") {
                meta.get("innerExe")
                    .and_then(Value::as_str)
                    .unwrap_or("VisualCppRedist_AIO_x86_x64.exe")
                    .to_string()
            } else {
                let mut cands: Vec<(u64, String)> = WalkDir::new(&meta_payload)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| {
                        if !e.file_type().is_file() {
                            return false;
                        }
                        let ex = e
                            .path()
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        ex == "msi" || ex == "exe"
                    })
                    .filter_map(|e| {
                        let rel = e.path().strip_prefix(&meta_payload).ok()?;
                        Some((
                            e.metadata().map(|m| m.len()).unwrap_or(0),
                            rel.to_string_lossy().replace('/', "\\"),
                        ))
                    })
                    .collect();
                cands.sort_by(|a, b| b.0.cmp(&a.0));
                cands
                    .into_iter()
                    .next()
                    .map(|x| x.1)
                    .ok_or_else(|| "Zip archive contains no .exe or .msi installer.".to_string())?
            }
        } else {
            let dest_name = if pack_id.eq_ignore_ascii_case("vcredist") && ext == ".exe" {
                meta.get("innerExe")
                    .and_then(Value::as_str)
                    .unwrap_or(&leaf)
            } else {
                &leaf
            };
            fs::copy(source_path, meta_payload.join(dest_name)).map_err(|e| e.to_string())?;
            dest_name.to_string()
        };

        let main_lower = main_file.to_ascii_lowercase();
        let mut before_tasks = Vec::new();
        let mut after_tasks = Vec::new();
        let mut effective_run_timing = run_timing;
        let mut ver_token = extract_version_from_file_name(pack_id, &leaf);
        let mut chrome_inner_installer = false;
        let used_args: String;

        if pack_id.eq_ignore_ascii_case("vcredist") {
            after_tasks.push(format!("R|{main_file}|/ai9 /gm2"));
            used_args = "/ai9 /gm2".into();
        } else if main_lower.ends_with(".msi") {
            let msi_args = silent_args
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| meta.get("msiArgs").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                .unwrap_or("/qn /norestart");
            used_args = msi_args.to_string();
            let safe_main = sanitize_cmd_token(&main_file, "MSI 文件名", true)?;
            let safe_args = sanitize_cmd_token(msi_args, "MSI 参数", false)?;
            let log_flag = if pack_id.eq_ignore_ascii_case("chrome") {
                effective_run_timing = "2";
                " /l*v \"%SystemRoot%\\Temp\\ChromeInstall.log\""
            } else {
                ""
            };
            write_text_gbk(
                &meta_payload.join("install_msi.cmd"),
                &format!("@echo off\r\nmsiexec.exe /i \"%~dp0{safe_main}\" {safe_args}{log_flag}\r\n"),
            )?;
            after_tasks.push("R|install_msi.cmd||1".into());
        } else if pack_id.eq_ignore_ascii_case("chrome") {
            let staged_main = meta_payload.join(&main_file);
            if let Some((mini_name, detected_ver)) =
                extract_chrome_mini_installer(sz, &staged_main, &meta_payload)?
            {
                chrome_inner_installer = true;
                if staged_main != meta_payload.join(&mini_name) {
                    let _ = fs::remove_file(&staged_main);
                }
                if !detected_ver.is_empty() {
                    ver_token = detected_ver;
                }
                let mini_args = "--system-level --do-not-launch-chrome --verbose-logging";
                used_args = mini_args.to_string();
                after_tasks.push(format!("R|{mini_name}|{mini_args}"));
            } else {
                let resolved_args = silent_args
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        meta.get("silentArgs")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| "/silent /install".to_string());
                used_args = resolved_args.clone();
                write_chrome_exe_wrapper(&meta_payload, &main_file, &resolved_args)?;
                after_tasks.push("R|install_chrome.cmd||1".into());
            }
        } else {
            let resolved_args = silent_args
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    meta.get("silentArgs")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string)
                })
                .or_else(|| {
                    meta.get("exeFallbackArgs")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| {
                    inspect_software_import_source(&meta_payload.join(&main_file), Some(sz))
                        .map(|i| i.SuggestedSilentArgs)
                        .unwrap_or_default()
                });
            used_args = resolved_args.clone();

            if pack_id.eq_ignore_ascii_case("7zip") {
                let safe_mf = crate::encoding::sanitize_wtdr_task_field(&main_file);
                let safe_ra = crate::encoding::sanitize_wtdr_task_field(&resolved_args);
                before_tasks.push(format!("R|{safe_mf}|{safe_ra}"));
                let ext_reg = reg_dir.join("7zip_ext.reg");
                if ext_reg.is_file() {
                    fs::copy(&ext_reg, meta_payload.join("ext.reg")).map_err(|e| e.to_string())?;
                    before_tasks.push("R|ext.reg".into());
                }
            } else if resolved_args.contains(['"', '<', '>', '|', '&'])
                || main_file.contains(['\\', '/'])
            {
                let safe_main = sanitize_cmd_token(&main_file, "主安装文件名", true)?;
                let safe_args = sanitize_cmd_token(&resolved_args, "静默参数", false)?;
                write_text_gbk(
                    &meta_payload.join("install.cmd"),
                    &format!("@echo off\r\n\"%~dp0{safe_main}\" {safe_args}\r\n"),
                )?;
                after_tasks.push("R|install.cmd||1".into());
            } else {
                let safe_mf = crate::encoding::sanitize_wtdr_task_field(&main_file);
                let safe_ra = crate::encoding::sanitize_wtdr_task_field(&resolved_args);
                after_tasks.push(format!("R|{safe_mf}|{safe_ra}"));
            }
        }

        let out_name = if pack_id.eq_ignore_ascii_case("chrome") {
            let cand = if main_lower.ends_with(".msi") {
                "Chrome_Enterprise_X64_Pack.7z"
            } else {
                "Chrome_Standalone_X64_Pack.7z"
            };
            if wildcard_match(cand, pattern) {
                cand.to_string()
            } else {
                default_out.to_string()
            }
        } else {
            resolve_core_pack_output_name(meta, &ver_token, &leaf)?
        };

        let staged_out = packs_dir.join(format!(".{out_name}.{}.tmp", std::process::id()));
        new_wtdr_pack(
            &stage_dir,
            &staged_out,
            meta.get("name").and_then(Value::as_str).unwrap_or(id),
            sz,
            "",
            "X64",
            "",
            effective_run_timing,
            &before_tasks,
            &after_tasks,
        )?;
        let out_path = commit_staged_pack(&packs_dir, &staged_out, &out_name, pattern)?;

        let mut ver_entry = json!({
            "source": "manual",
            "fileName": out_name,
            "originalFile": leaf,
            "tag": ver_token,
            "silentArgs": used_args,
            "sizeBytes": fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0),
            "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
        });
        if chrome_inner_installer {
            ver_entry["innerInstaller"] = json!(true);
        }
        set_pack_version_entry(repo_root, id, ver_entry)?;

        Ok(json!({
            "ok": true,
            "id": id,
            "file": out_name,
            "path": strip_win_verbatim_prefix(&out_path),
            "source": "manual_repackaged",
            "mainFile": main_file
        }))
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    result
}

pub fn replace_toolbox_tool_from_file(
    repo_root: &Path,
    tool_id: &str,
    source_path: &Path,
    seven_zip_path: Option<&Path>,
) -> Result<Value, String> {
    if !source_path.exists() {
        return Err(format!("Source path not found: {}", source_path.display()));
    }
    let tb_catalog = load_effective_toolbox_catalog(repo_root)?;
    let tool = tb_catalog
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|t| t.get("id").and_then(Value::as_str).unwrap_or("").eq_ignore_ascii_case(tool_id))
        })
        .ok_or_else(|| format!("Unknown toolbox tool ID: {tool_id}"))?;
    let src_type = tool.get("sourceType").and_then(Value::as_str).unwrap_or("");
    if src_type == "built_in_script" {
        return Err(format!(
            "Built-in PowerShell script '{tool_id}' cannot be replaced with an external binary."
        ));
    }

    let id = tool.get("id").and_then(Value::as_str).unwrap_or(tool_id);
    let safe_id = crate::encoding::sanitize_safe_filename(id)?;
    // For user_imported entries, update assets/toolbox-custom/<customRelPath> directly so rebuild picks it up
    let (dest_root, tool_dest) = if src_type == "user_imported" {
        let rel = tool
            .get("customRelPath")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&safe_id);
        let safe_rel = crate::encoding::sanitize_safe_rel_path(rel)?;
        let custom_root = repo_root.join(r"assets\toolbox-custom");
        fs::create_dir_all(&custom_root).map_err(|e| e.to_string())?;
        let dest = custom_root.join(safe_rel);
        (custom_root, dest)
    } else {
        let cache_root = repo_root.join(r"assets\toolbox-cache");
        fs::create_dir_all(&cache_root).map_err(|e| e.to_string())?;
        let dest = cache_root.join(&safe_id);
        (cache_root, dest)
    };
    if !tool_dest.starts_with(&dest_root) || tool_dest == dest_root {
        return Err(format!("非法工具目标目录: '{}'", tool_dest.display()));
    }
    let tmp_dir = repo_root
        .join("work")
        .join(format!("_replace_tb_{id}_{}", Local::now().format("%Y%m%d%H%M%S")));
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let result = (|| -> Result<Value, String> {
        let leaf = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if source_path.is_dir() {
            copy_dir_recursive(source_path, &tmp_dir)?;
        } else {
            let ext = source_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "zip" || ext == "7z" {
                let sz_owned;
                let sz = match seven_zip_path {
                    Some(p) if p.is_file() => p,
                    _ => {
                        sz_owned = crate::tools::find_workflow_tools(repo_root)
                            .seven_zip_path
                            .ok_or_else(|| "7z.exe is required to extract archive.".to_string())?;
                        &sz_owned
                    }
                };
                extract_archive_7z(sz, source_path, &tmp_dir)?;
                flatten_single_wrapper_dir(&tmp_dir, tool.get("targetExe").and_then(Value::as_str))?;
            } else if matches!(ext.as_str(), "exe" | "msi" | "bat" | "cmd") {
                let target_exe_raw = tool
                    .get("targetExe")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let dst_rel_raw = match target_exe_raw {
                    Some(te) => {
                        let safe_te = crate::encoding::sanitize_safe_rel_path(te)?;
                        let te_path = Path::new(&safe_te);
                        let te_ext = te_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        if te_ext == ext {
                            PathBuf::from(safe_te)
                        } else if let Some(parent) = te_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                            // Never corrupt a .msi/.bat/.cmd by renaming it to .exe; keep its real extension.
                            parent.join(crate::encoding::sanitize_safe_filename(&leaf)?)
                        } else {
                            PathBuf::from(crate::encoding::sanitize_safe_filename(&leaf)?)
                        }
                    }
                    None => PathBuf::from(crate::encoding::sanitize_safe_filename(&leaf)?),
                };
                let safe_dst_rel =
                    crate::encoding::sanitize_safe_rel_path(&dst_rel_raw.to_string_lossy())?;
                let dst_path = tmp_dir.join(safe_dst_rel);
                ensure_parent_dir(&dst_path)?;
                fs::copy(source_path, &dst_path).map_err(|e| e.to_string())?;
            } else {
                return Err(format!(
                    "Unsupported file type '.{ext}'. Supported: folder, .zip, .7z, .exe, .msi, .bat, or .cmd."
                ));
            }
        }

        if fs::read_dir(&tmp_dir)
            .map(|mut rd| rd.next().is_none())
            .unwrap_or(true)
        {
            return Err("Replacement source produced zero files.".into());
        }

        if tool_dest.exists() {
            fs::remove_dir_all(&tool_dest).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(&tool_dest).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(&tmp_dir).map_err(|e| e.to_string())?.flatten() {
            fs::rename(entry.path(), tool_dest.join(entry.file_name()))
                .map_err(|e| e.to_string())?;
        }
        if src_type == "user_imported" {
            let stale_cache = repo_root.join(r"assets\toolbox-cache").join(id);
            if stale_cache.exists() {
                let _ = fs::remove_dir_all(&stale_cache);
            }
        }

        set_toolbox_version_entry(
            repo_root,
            id,
            json!({
                "source": "manual",
                "fileName": leaf,
                "tag": extract_version_from_file_name(tool_id, &leaf),
                "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
            }),
        )?;

        Ok(json!({
            "ok": true,
            "id": id,
            "cacheDir": strip_win_verbatim_prefix(&tool_dest),
            "source": "manual",
            "file": leaf
        }))
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

pub const WINDSYS_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/ReWindsys/Windsys4U/releases/latest";
pub const WINDSYS_RELEASES_FALLBACK_URL: &str =
    "https://github.com/ReWindsys/Windsys4U/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_app_version: String,
    pub release_tag: String,
    pub release_name: String,
    pub release_url: String,
    pub published_at: String,
    pub body: String,
    pub has_update: bool,
    pub proxy_source: String,
}

pub fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed
        .split(['-', '+'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn compare_semver_str(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let ta = parse_semver_tuple(a)?;
    let tb = parse_semver_tuple(b)?;
    Some(ta.cmp(&tb))
}

pub fn parse_app_semver_from_release_body(body: &str) -> Option<String> {
    static MARKER_RE: OnceLock<Regex> = OnceLock::new();
    static STUDIO_RE: OnceLock<Regex> = OnceLock::new();
    static CLI_RE: OnceLock<Regex> = OnceLock::new();

    let marker_re = MARKER_RE.get_or_init(|| {
        Regex::new(r"(?i)<!--\s*windsys-app-version:\s*v?(\d+\.\d+\.\d+)\s*-->").unwrap()
    });
    if let Some(cap) = marker_re.captures(body) {
        return Some(cap[1].to_string());
    }
    let studio_re =
        STUDIO_RE.get_or_init(|| Regex::new(r"(?i)Windsys\s+Studio\s+v?(\d+\.\d+\.\d+)").unwrap());
    if let Some(cap) = studio_re.captures(body) {
        return Some(cap[1].to_string());
    }
    let cli_re =
        CLI_RE.get_or_init(|| Regex::new(r"(?i)windsys-cli\s+v?(\d+\.\d+\.\d+)").unwrap());
    cli_re.captures(body).map(|cap| cap[1].to_string())
}

fn sanitize_release_html_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://github.com/ReWindsys/Windsys4U/")
        && !trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"')
    {
        trimmed.to_string()
    } else {
        WINDSYS_RELEASES_FALLBACK_URL.to_string()
    }
}

enum AppUpdateFetchError {
    RateLimited(String),
    HttpStatus(String),
    Network(String),
}

impl AppUpdateFetchError {
    fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited(_))
    }

    fn message(&self) -> &str {
        match self {
            Self::RateLimited(m) | Self::HttpStatus(m) | Self::Network(m) => m,
        }
    }
}

fn is_loopback_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://localhost:")
}

fn percent_decode_simple(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_basic_html_entities(s: &str) -> String {
    let base = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"&#(x[0-9a-fA-F]+|\d+);").unwrap());
    num_re
        .replace_all(&base, |caps: &regex::Captures<'_>| {
            let token = &caps[1];
            let code = if let Some(hex) = token.strip_prefix('x') {
                u32::from_str_radix(hex, 16).ok()
            } else {
                token.parse::<u32>().ok()
            };
            code.and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned()
}

fn strip_all_html_tags(s: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"(?s)<[^>]+>").unwrap());
    tag_re.replace_all(s, "").into_owned()
}

fn extract_balanced_markdown_body(html: &str) -> Option<String> {
    static OPEN_RE: OnceLock<Regex> = OnceLock::new();
    let open_re =
        OPEN_RE.get_or_init(|| Regex::new(r#"(?i)<div[^>]*class="[^"]*\bmarkdown-body\b[^"]*"[^>]*>"#).unwrap());
    let m = open_re.find(html)?;
    let start = m.end();
    static DIV_TOKEN_RE: OnceLock<Regex> = OnceLock::new();
    let div_re = DIV_TOKEN_RE.get_or_init(|| Regex::new(r"(?i)</?div\b[^>]*>").unwrap());
    let mut depth = 1usize;
    for tok in div_re.find_iter(&html[start..]) {
        let s = tok.as_str();
        if s.starts_with("</") {
            depth -= 1;
            if depth == 0 {
                return Some(html[start..start + tok.start()].to_string());
            }
        } else if !s.ends_with("/>") {
            depth += 1;
        }
    }
    None
}

fn render_inline_html_to_markdown(raw: &str) -> String {
    static ANCHOR_RE: OnceLock<Regex> = OnceLock::new();
    static CODE_RE: OnceLock<Regex> = OnceLock::new();
    static STRONG_RE: OnceLock<Regex> = OnceLock::new();
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();

    let mut out = raw.to_string();
    out = ANCHOR_RE
        .get_or_init(|| Regex::new(r#"(?is)<a[^>]*class="[^"]*\banchor\b[^"]*"[^>]*>.*?</a>"#).unwrap())
        .replace_all(&out, "")
        .into_owned();
    out = BR_RE
        .get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap())
        .replace_all(&out, "\n")
        .into_owned();
    out = CODE_RE
        .get_or_init(|| Regex::new(r"(?is)<code[^>]*>(.*?)</code>").unwrap())
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let inner = decode_basic_html_entities(&strip_all_html_tags(&caps[1]));
            let clean = inner.trim();
            if clean.is_empty() {
                String::new()
            } else {
                format!("`{clean}`")
            }
        })
        .into_owned();
    out = STRONG_RE
        .get_or_init(|| Regex::new(r"(?is)<(?:strong|b)[^>]*>(.*?)</(?:strong|b)>").unwrap())
        .replace_all(&out, "**$1**")
        .into_owned();
    out = LINK_RE
        .get_or_init(|| Regex::new(r#"(?is)<a[^>]*href="(https://[^"]+)"[^>]*>(.*?)</a>"#).unwrap())
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let href = decode_basic_html_entities(&caps[1]);
            let label = decode_basic_html_entities(&strip_all_html_tags(&caps[2]));
            let clean_label = label.trim();
            if clean_label.is_empty() || clean_label == href {
                href
            } else {
                format!("[{clean_label}]({href})")
            }
        })
        .into_owned();
    decode_basic_html_entities(&strip_all_html_tags(&out))
}

fn convert_html_table_to_markdown(table_html: &str) -> String {
    static TR_RE: OnceLock<Regex> = OnceLock::new();
    static CELL_RE: OnceLock<Regex> = OnceLock::new();
    let tr_re = TR_RE.get_or_init(|| Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap());
    let cell_re =
        CELL_RE.get_or_init(|| Regex::new(r"(?is)<(th|td)[^>]*>(.*?)</(?:th|td)>").unwrap());

    let mut rows: Vec<(bool, Vec<String>)> = Vec::new();
    for tr in tr_re.captures_iter(table_html) {
        let mut is_header = false;
        let mut cells = Vec::new();
        for c in cell_re.captures_iter(&tr[1]) {
            if c[1].eq_ignore_ascii_case("th") {
                is_header = true;
            }
            let text = render_inline_html_to_markdown(&c[2])
                .replace('\r', " ")
                .replace('\n', " ")
                .replace('|', "\\|")
                .trim()
                .to_string();
            cells.push(text);
        }
        if !cells.is_empty() {
            rows.push((is_header, cells));
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let (_, header_cells) = &rows[0];
    out.push_str(&format!("\n| {} |\n", header_cells.join(" | ")));
    let sep: Vec<&str> = header_cells.iter().map(|_| "---").collect();
    out.push_str(&format!("| {} |\n", sep.join(" | ")));
    for (_, body_cells) in rows.iter().skip(1) {
        out.push_str(&format!("| {} |\n", body_cells.join(" | ")));
    }
    out.push('\n');
    out
}

fn github_release_html_to_markdown(inner_html: &str) -> String {
    static NOISE_RE: OnceLock<Regex> = OnceLock::new();
    static TABLE_RE: OnceLock<Regex> = OnceLock::new();
    static OL_RE: OnceLock<Regex> = OnceLock::new();
    static UL_RE: OnceLock<Regex> = OnceLock::new();
    static LI_RE: OnceLock<Regex> = OnceLock::new();
    static HEAD_RE: OnceLock<Regex> = OnceLock::new();
    static P_RE: OnceLock<Regex> = OnceLock::new();
    static MULTI_NL_RE: OnceLock<Regex> = OnceLock::new();

    let mut s = NOISE_RE
        .get_or_init(|| {
            Regex::new(
                r"(?is)<(?:svg|script|style|clipboard-copy)\b[^>]*>.*?</(?:svg|script|style|clipboard-copy)>",
            )
            .unwrap()
        })
        .replace_all(inner_html, "")
        .into_owned();

    s = TABLE_RE
        .get_or_init(|| Regex::new(r"(?is)<table\b[^>]*>.*?</table>").unwrap())
        .replace_all(&s, |caps: &regex::Captures<'_>| convert_html_table_to_markdown(&caps[0]))
        .into_owned();

    let li_re = LI_RE.get_or_init(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").unwrap());
    s = OL_RE
        .get_or_init(|| Regex::new(r"(?is)<ol\b[^>]*>(.*?)</ol>").unwrap())
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            let mut buf = String::from("\n");
            for (i, li) in li_re.captures_iter(&caps[1]).enumerate() {
                let text = render_inline_html_to_markdown(&li[1]).trim().to_string();
                if !text.is_empty() {
                    buf.push_str(&format!("{}. {}\n", i + 1, text));
                }
            }
            buf.push('\n');
            buf
        })
        .into_owned();

    s = UL_RE
        .get_or_init(|| Regex::new(r"(?is)<ul\b[^>]*>(.*?)</ul>").unwrap())
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            let mut buf = String::from("\n");
            for li in li_re.captures_iter(&caps[1]) {
                let text = render_inline_html_to_markdown(&li[1]).trim().to_string();
                if !text.is_empty() {
                    buf.push_str(&format!("- {}\n", text));
                }
            }
            buf.push('\n');
            buf
        })
        .into_owned();

    s = HEAD_RE
        .get_or_init(|| Regex::new(r"(?is)<h([1-4])\b[^>]*>(.*?)</h[1-4]>").unwrap())
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            let level = caps[1].parse::<usize>().unwrap_or(3).clamp(1, 4);
            let hashes = "#".repeat(level);
            let title = render_inline_html_to_markdown(&caps[2]).trim().to_string();
            format!("\n{hashes} {title}\n\n")
        })
        .into_owned();

    s = P_RE
        .get_or_init(|| Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>").unwrap())
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            let text = render_inline_html_to_markdown(&caps[1]).trim().to_string();
            if text.is_empty() {
                String::new()
            } else {
                format!("\n{text}\n\n")
            }
        })
        .into_owned();

    let cleaned = s
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    let collapsed = MULTI_NL_RE
        .get_or_init(|| Regex::new(r"\n{3,}").unwrap())
        .replace_all(&cleaned, "\n\n")
        .into_owned();
    collapsed.trim().to_string()
}

fn parse_app_update_from_release_html(
    html: &str,
    final_url: &str,
    current_version: &str,
    proxy_source: String,
) -> Result<AppUpdateInfo, String> {
    static CANON_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    static H1_RE: OnceLock<Regex> = OnceLock::new();
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();
    static TIME_RE: OnceLock<Regex> = OnceLock::new();

    let canonical_url = CANON_RE
        .get_or_init(|| Regex::new(r#"(?i)<link[^>]*rel="canonical"[^>]*href="([^"]+)""#).unwrap())
        .captures(html)
        .map(|c| decode_basic_html_entities(&c[1]))
        .unwrap_or_default();
    let raw_url = if final_url.contains("/releases/tag/") {
        final_url
    } else if !canonical_url.is_empty() {
        canonical_url.as_str()
    } else {
        final_url
    };

    let release_tag = TAG_RE
        .get_or_init(|| Regex::new(r"/releases/tag/([^/?#]+)").unwrap())
        .captures(raw_url)
        .map(|c| percent_decode_simple(&c[1]))
        .unwrap_or_default();
    let release_url = sanitize_release_html_url(raw_url);

    let release_name = H1_RE
        .get_or_init(|| Regex::new(r#"(?is)<h1[^>]*class="[^"]*\bd-inline\b[^"]*"[^>]*>(.*?)</h1>"#).unwrap())
        .captures(html)
        .map(|c| decode_basic_html_entities(&strip_all_html_tags(&c[1])).trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            TITLE_RE
                .get_or_init(|| Regex::new(r"(?is)<title>\s*Release\s+(.*?)\s*·").unwrap())
                .captures(html)
                .map(|c| decode_basic_html_entities(&c[1]).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| release_tag.clone());

    let published_at = TIME_RE
        .get_or_init(|| Regex::new(r#"(?i)<relative-time[^>]*datetime="([^"]+)""#).unwrap())
        .captures(html)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default();

    let body_html = extract_balanced_markdown_body(html)
        .ok_or_else(|| "无法从 GitHub Release 页面提取更新日志内容。".to_string())?;
    let body = github_release_html_to_markdown(&body_html);

    let latest_app_version = parse_app_semver_from_release_body(&body)
        .ok_or_else(|| "无法从最新 Release 页面解析 Windsys Studio 版本号。".to_string())?;
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update =
        compare_semver_str(&latest_app_version, &current_clean) == Some(std::cmp::Ordering::Greater);

    Ok(AppUpdateInfo {
        current_version: current_clean,
        latest_app_version,
        release_tag,
        release_name,
        release_url,
        published_at,
        body,
        has_update,
        proxy_source,
    })
}

async fn fetch_app_update_text(
    url: &str,
    accept: &str,
    proxy_url: Option<&str>,
    proxy_mode: &str,
    is_loopback_override: bool,
) -> Result<(String, String), AppUpdateFetchError> {
    let mut builder = Client::builder()
        .user_agent(crate::pack_builder::USER_AGENT)
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::limited(5))
        .no_proxy();
    if let Some(u) = proxy_url {
        let px = reqwest::Proxy::all(u)
            .map_err(|e| AppUpdateFetchError::Network(format!("代理配置无效 '{u}': {e}")))?;
        builder = builder.proxy(px);
    }
    let client = builder
        .build()
        .map_err(|e| AppUpdateFetchError::Network(format!("创建更新检查客户端失败: {e}")))?;

    let mut req = client.get(url).header("Accept", accept);
    if crate::pack_builder::is_github_api_url(url) {
        if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
            if !tok.trim().is_empty() {
                req = req.bearer_auth(tok.trim());
            }
        }
    }

    let reqwest_err = match req.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let final_url = resp.url().to_string();
            if status == 403 || status == 429 {
                return Err(AppUpdateFetchError::RateLimited(format!(
                    "GitHub 接口触发频率限制 (HTTP {status})"
                )));
            }
            if !resp.status().is_success() {
                return Err(AppUpdateFetchError::HttpStatus(format!(
                    "GitHub 返回异常状态: HTTP {status}"
                )));
            }
            let text = resp
                .text()
                .await
                .map_err(|e| AppUpdateFetchError::Network(format!("读取更新信息失败: {e}")))?;
            return Ok((text, final_url));
        }
        Err(e) => AppUpdateFetchError::Network(format!("请求更新信息失败: {e}")),
    };

    if let Some(curl) = crate::tools::system32_or_path_exe("curl.exe") {
        let mut cmd = tokio::process::Command::new(curl);
        #[cfg(windows)]
        {
            cmd.creation_flags(crate::tools::CREATE_NO_WINDOW);
        }
        cmd.kill_on_drop(true);
        cmd.args(["-sSL"]);
        if !is_loopback_override {
            cmd.args(["--proto", "=https", "--proto-redir", "=https"]);
        }
        let accept_hdr = format!("Accept: {accept}");
        cmd.args([
            "--connect-timeout",
            "4",
            "--max-time",
            "6",
            "-A",
            crate::pack_builder::USER_AGENT,
            "-H",
            &accept_hdr,
            "-w",
            "\n__WINDSYS_META__:%{http_code}|%{url_effective}",
        ]);
        if let Some(u) = proxy_url {
            cmd.args(["-x", u]);
        } else if proxy_mode == "direct" || is_loopback_override {
            cmd.args(["--noproxy", "*"]);
        }
        cmd.arg(url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Ok(out) = cmd.output().await {
            if out.status.success() && !out.stdout.is_empty() {
                let raw = String::from_utf8_lossy(&out.stdout).into_owned();
                if let Some((body_part, meta_part)) = raw.rsplit_once("\n__WINDSYS_META__:") {
                    if let Some((code_s, eff_url)) = meta_part.trim().split_once('|') {
                        if let Ok(code) = code_s.parse::<u16>() {
                            if code == 403 || code == 429 {
                                return Err(AppUpdateFetchError::RateLimited(format!(
                                    "GitHub 接口触发频率限制 (HTTP {code})"
                                )));
                            }
                            if (200..300).contains(&code) && !body_part.trim().is_empty() {
                                return Ok((body_part.to_string(), eff_url.trim().to_string()));
                            }
                            return Err(AppUpdateFetchError::HttpStatus(format!(
                                "GitHub 返回异常状态: HTTP {code}"
                            )));
                        }
                    }
                }
            }
        }
    }

    Err(reqwest_err)
}

fn parse_app_update_from_release_json(
    raw: &str,
    current_version: &str,
    proxy_source: String,
) -> Result<AppUpdateInfo, String> {
    let rel: Value =
        serde_json::from_str(raw).map_err(|e| format!("解析 Release JSON 失败: {e}"))?;
    if rel.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || rel
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Err("最新 Release 为草稿或预发布版本，暂不提醒更新。".into());
    }

    let release_tag = rel
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let release_name = rel
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| release_tag.clone());
    let release_url = sanitize_release_html_url(
        rel.get("html_url").and_then(Value::as_str).unwrap_or(""),
    );
    let published_at = rel
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let body = rel
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let latest_app_version = parse_app_semver_from_release_body(&body)
        .ok_or_else(|| "无法从最新 Release 说明中解析 Windsys Studio 版本号。".to_string())?;
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update =
        compare_semver_str(&latest_app_version, &current_clean) == Some(std::cmp::Ordering::Greater);

    Ok(AppUpdateInfo {
        current_version: current_clean,
        latest_app_version,
        release_tag,
        release_name,
        release_url,
        published_at,
        body,
        has_update,
        proxy_source,
    })
}

pub async fn check_app_update_with_fallback_urls_async(
    api_url: &str,
    web_fallback_url: Option<&str>,
    current_version: &str,
    proxy: Option<&str>,
) -> Result<AppUpdateInfo, String> {
    let trimmed_api = api_url.trim();
    let api_is_loopback = is_loopback_http_url(trimmed_api);
    let (api_proxy_url, api_proxy_mode, api_proxy_source) = if api_is_loopback {
        (None, "direct".to_string(), "direct".to_string())
    } else {
        let resolved = crate::proxy::resolve_effective_proxy(proxy)?;
        (resolved.url, resolved.mode, resolved.source)
    };

    let mut saw_rate_limit = false;
    let first_err = match fetch_app_update_text(
        trimmed_api,
        "application/vnd.github+json",
        api_proxy_url.as_deref(),
        &api_proxy_mode,
        api_is_loopback,
    )
    .await
    {
        Ok((raw, _)) => match parse_app_update_from_release_json(&raw, current_version, api_proxy_source.clone()) {
            Ok(info) => return Ok(info),
            Err(parse_err) => parse_err,
        },
        Err(fetch_err) => {
            if fetch_err.is_rate_limited() {
                saw_rate_limit = true;
            }
            fetch_err.message().to_string()
        }
    };

    if let Some(web_url) = web_fallback_url.map(str::trim).filter(|s| !s.is_empty()) {
        let web_is_loopback = is_loopback_http_url(web_url);
        let (web_proxy_url, web_proxy_mode, web_proxy_source) = if web_is_loopback {
            (None, "direct".to_string(), "direct".to_string())
        } else {
            let resolved = crate::proxy::resolve_effective_proxy(proxy)?;
            (resolved.url, resolved.mode, resolved.source)
        };
        match fetch_app_update_text(
            web_url,
            "text/html,application/xhtml+xml",
            web_proxy_url.as_deref(),
            &web_proxy_mode,
            web_is_loopback,
        )
        .await
        {
            Ok((html, final_url)) => {
                if let Ok(info) = parse_app_update_from_release_html(
                    &html,
                    &final_url,
                    current_version,
                    web_proxy_source,
                ) {
                    return Ok(info);
                }
            }
            Err(fetch_err) => {
                if fetch_err.is_rate_limited() {
                    saw_rate_limit = true;
                }
            }
        }
    }

    if saw_rate_limit {
        Err("GitHub 接口触发频率限制，请稍后重试。".into())
    } else {
        Err(first_err)
    }
}

pub async fn check_app_update_from_url_async(
    api_url: &str,
    current_version: &str,
    proxy: Option<&str>,
) -> Result<AppUpdateInfo, String> {
    check_app_update_with_fallback_urls_async(api_url, None, current_version, proxy).await
}

pub async fn check_app_update_async(
    current_version: &str,
    proxy: Option<&str>,
) -> Result<AppUpdateInfo, String> {
    let custom_api = std::env::var("WINDSYS_APP_UPDATE_API_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let custom_web = std::env::var("WINDSYS_APP_UPDATE_WEB_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(api_url) = custom_api {
        check_app_update_with_fallback_urls_async(
            &api_url,
            custom_web.as_deref(),
            current_version,
            proxy,
        )
        .await
    } else {
        check_app_update_with_fallback_urls_async(
            WINDSYS_LATEST_RELEASE_API_URL,
            Some(WINDSYS_RELEASES_FALLBACK_URL),
            current_version,
            proxy,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn normalizes_7zip_and_tag_versions() {
        assert_eq!(normalize_version_token("7zip", "26.06"), "2606");
        assert!(!test_version_differs("7zip", "2606", "26.06"));
        assert!(test_version_differs("7zip", "2605", "26.06"));
        assert!(!test_version_differs("openhashtab", "v3.1.1", "3.1.1"));
    }

    #[test]
    fn replaces_chrome_exe_and_msi_in_sandbox() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let tools = crate::tools::find_workflow_tools(repo_root);
        let Some(sz) = tools.seven_zip_path else {
            return;
        };
        let root = std::env::temp_dir().join(format!("ws_pm_sb_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("catalog")).unwrap();
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::copy(
            repo_root.join(r"catalog\packs-catalog.yaml"),
            root.join(r"catalog\packs-catalog.yaml"),
        )
        .unwrap();

        let fake_exe = root.join(r"src\ChromeStandaloneSetup64.exe");
        fs::write(&fake_exe, b"MZ                                Chrome").unwrap();
        let rep1 = replace_core_pack_from_file(&root, "chrome", &fake_exe, Some("/silent /install"), Some(&sz)).unwrap();
        assert_eq!(rep1["file"], "Chrome_Standalone_X64_Pack.7z");
        let p1 = PathBuf::from(rep1["path"].as_str().unwrap());
        assert!(p1.is_file());

        let fake_msi = root.join(r"src\googlechromestandaloneenterprise64.msi");
        fs::write(&fake_msi, b"MSI_STUB").unwrap();
        let rep2 = replace_core_pack_from_file(&root, "chrome", &fake_msi, Some("/qn /norestart"), Some(&sz)).unwrap();
        assert_eq!(rep2["file"], "Chrome_Enterprise_X64_Pack.7z");
        assert!(!p1.exists());
        let list = silent_command(&sz).arg("l").arg(rep2["path"].as_str().unwrap()).output().unwrap();
        assert!(String::from_utf8_lossy(&list.stdout).contains("install_msi.cmd"));

        // Replacing directly from an archive already located inside assets\packs must NOT self-delete
        let p2 = PathBuf::from(rep2["path"].as_str().unwrap());
        let rep3 = replace_core_pack_from_file(&root, "chrome", &p2, None, Some(&sz)).unwrap();
        assert_eq!(rep3["source"], "manual_wtdr_pack");
        assert!(PathBuf::from(rep3["path"].as_str().unwrap()).is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replaces_toolbox_bat_nested_exe_and_user_imported() {
        let root = std::env::temp_dir().join(format!("ws_tb_rep_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("catalog")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join(r"catalog\toolbox-catalog.yaml"),
            "tools:\n- id: dnsclear\n  name: DnsClear\n  sourceType: esd_legacy\n  targetExe: DnsClear.bat\n- id: nested\n  name: Nested\n  sourceType: esd_legacy\n  targetExe: sub\\app.exe\n",
        )
        .unwrap();
        crate::toolbox_builder::upsert_custom_toolbox_entry(
            &root,
            json!({
                "id": "mytool",
                "name": "MyTool",
                "sourceType": "user_imported",
                "customRelPath": "mytool",
                "targetExe": "my.msi"
            }),
        )
        .unwrap();

        let bat = root.join(r"src\new.bat");
        fs::write(&bat, b"@echo off\r\nipconfig /flushdns\r\n").unwrap();
        replace_toolbox_tool_from_file(&root, "dnsclear", &bat, None).unwrap();
        assert!(root.join(r"assets\toolbox-cache\dnsclear\DnsClear.bat").is_file());

        let exe = root.join(r"src\app.exe");
        fs::write(&exe, b"MZ").unwrap();
        replace_toolbox_tool_from_file(&root, "nested", &exe, None).unwrap();
        assert!(root.join(r"assets\toolbox-cache\nested\sub\app.exe").is_file());

        let msi = root.join(r"src\my.msi");
        fs::write(&msi, b"MSI_DATA").unwrap();
        replace_toolbox_tool_from_file(&root, "mytool", &msi, None).unwrap();
        assert!(root.join(r"assets\toolbox-custom\mytool\my.msi").is_file());

        // Cross-extension replacement: replacing a .exe targetExe with .bat must NOT rename to .exe
        let cross_bat = root.join(r"src\runner.bat");
        fs::write(&cross_bat, b"@echo off\r\necho ok\r\n").unwrap();
        replace_toolbox_tool_from_file(&root, "nested", &cross_bat, None).unwrap();
        assert!(root.join(r"assets\toolbox-cache\nested\sub\runner.bat").is_file());
        assert!(!root.join(r"assets\toolbox-cache\nested\sub\app.exe").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn direct_url_comparison_handles_missing_url_and_versions_json() {
        let head_etag_only = RemoteHeadInfo {
            url: "https://example.com/app.exe".into(),
            status: "200".into(),
            etag: "\"v2\"".into(),
            last_modified: String::new(),
            last_modified_utc: None,
            content_length: "12345".into(),
        };
        // Missing .versions.json + no Last-Modified must NOT falsely claim up-to-date
        let (upd, _) = compare_direct_url_update("https://example.com/app.exe", &head_etag_only, None, None);
        assert!(upd);

        // Legacy/manual entry without url still compares etag
        let ve_no_url = json!({ "etag": "\"v1\"" });
        let (upd2, _) = compare_direct_url_update("https://example.com/app.exe", &head_etag_only, Some(&ve_no_url), None);
        assert!(upd2);

        let ve_same_etag = json!({ "etag": "\"v2\"" });
        let (upd3, _) = compare_direct_url_update("https://example.com/app.exe", &head_etag_only, Some(&ve_same_etag), None);
        assert!(!upd3);

        // Manual entry without etag/lastModified still falls back to Last-Modified vs local mtime
        let head_lm = RemoteHeadInfo {
            url: "https://example.com/app.exe".into(),
            status: "200".into(),
            etag: String::new(),
            last_modified: "Fri, 25 Dec 2026 12:00:00 GMT".into(),
            last_modified_utc: DateTime::parse_from_rfc2822("Fri, 25 Dec 2026 12:00:00 GMT")
                .ok()
                .map(|d| d.with_timezone(&Utc)),
            content_length: String::new(),
        };
        let ve_manual = json!({ "source": "manual", "tag": "1.0" });
        let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let (upd4, _) = compare_direct_url_update("https://example.com/app.exe", &head_lm, Some(&ve_manual), Some(old_mtime));
        assert!(upd4);
    }

    #[test]
    fn imports_local_tool_binaries_with_sibling_dlls() {
        let root = std::env::temp_dir().join(format!("ws_tool_imp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();

        let osc = src.join("oscdimg.exe");
        fs::write(&osc, b"MZ_OSC").unwrap();
        let r1 = import_local_tool_binary(&root, "oscdimg", &osc).unwrap();
        assert_eq!(r1["ok"], true);
        assert!(root.join(r"tools\oscdimg\oscdimg.exe").is_file());

        let sz = src.join("7z.exe");
        let sz_dll = src.join("7z.dll");
        fs::write(&sz, b"MZ_7Z").unwrap();
        fs::write(&sz_dll, b"DLL_7Z").unwrap();
        let r2 = import_local_tool_binary(&root, "7zip", &sz).unwrap();
        assert_eq!(r2["ok"], true);
        assert!(root.join(r"tools\7zip\7z.exe").is_file());
        assert!(root.join(r"tools\7zip\7z.dll").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replaces_chrome_exe_with_wait_wrapper_in_deploy_phase() {
        let root = std::env::temp_dir().join(format!("ws_chrome_wrap_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("src");
        let cat = root.join("catalog");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&cat).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\catalog\packs-catalog.yaml"),
            cat.join("packs-catalog.yaml"),
        )
        .unwrap();
        let fake_chrome = src.join("ChromeStandaloneSetup64.exe");
        fs::write(&fake_chrome, b"MZ_CHROME_TEST").unwrap();

        let res = replace_core_pack_from_file(&root, "chrome", &fake_chrome, None, None).unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["file"], "Chrome_Standalone_X64_Pack.7z");

        let pack_path = root.join(r"assets\packs\Chrome_Standalone_X64_Pack.7z");
        assert!(pack_path.is_file());
        let tools = crate::tools::find_workflow_tools(&root);
        if let Some(sz) = tools.seven_zip_path {
            let ext = root.join("ext");
            extract_archive_7z(&sz, &pack_path, &ext).unwrap();
            let cfg = crate::encoding::read_text_auto_encoding(&ext.join(r"@@Pack@@\Config.ini")).unwrap();
            assert!(cfg.contains("RunTiming=\r\n"), "Chrome must run in Deploy phase, got:\n{cfg}");
            assert!(cfg.contains("Task1=R|install_chrome.cmd||1"), "got:\n{cfg}");
            let cmd = crate::encoding::read_text_auto_encoding(&ext.join(r"@@Pack@@\install_chrome.cmd")).unwrap();
            assert!(cmd.contains("ChromeInstall.log"));
            assert!(cmd.contains("UpdaterSetup.exe"));
            assert!(cmd.contains("/silent /install"));

            // MSI Enterprise pack must use RunTiming=2 (FirstDesktop) and log to ChromeInstall.log
            let fake_msi = src.join("googlechromestandaloneenterprise64.msi");
            fs::write(&fake_msi, b"MSI_STUB").unwrap();
            let msi_res = replace_core_pack_from_file(&root, "chrome", &fake_msi, None, Some(&sz)).unwrap();
            assert_eq!(msi_res["file"], "Chrome_Enterprise_X64_Pack.7z");
            let ext_msi = root.join("ext_msi");
            extract_archive_7z(&sz, &root.join(r"assets\packs\Chrome_Enterprise_X64_Pack.7z"), &ext_msi).unwrap();
            let msi_cfg = crate::encoding::read_text_auto_encoding(&ext_msi.join(r"@@Pack@@\Config.ini")).unwrap();
            assert!(msi_cfg.contains("RunTiming=2\r\n"), "Chrome MSI must use RunTiming=2, got:\n{msi_cfg}");
            let msi_cmd = crate::encoding::read_text_auto_encoding(&ext_msi.join(r"@@Pack@@\install_msi.cmd")).unwrap();
            assert!(msi_cmd.contains("ChromeInstall.log"));
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn check_updates_skips_disabled_core_packs_without_network() {
        let root = std::env::temp_dir().join(format!("ws_chk_skip_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cat = root.join("catalog");
        fs::create_dir_all(&cat).unwrap();
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\catalog\packs-catalog.yaml"),
            cat.join("packs-catalog.yaml"),
        )
        .unwrap();
        let res = check_updates_async(
            &root,
            "Packs",
            &[],
            Some(&[]),
            None,
            false,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .await
        .unwrap();
        let items = res["items"].as_array().unwrap();
        assert!(!items.is_empty());
        for it in items {
            assert_eq!(it["category"], "skipped", "expected skipped for {:?}", it["id"]);
            assert_eq!(it["hasUpdate"], false);
            if it["id"] == "windsystool" {
                assert!(it["reason"].as_str().unwrap_or("").contains("WindsysTool"));
            } else {
                assert_eq!(it["reason"], "当前方案未勾选启用，跳过在线检查");
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn check_updates_flags_missing_windsys_tools_plus_items() {
        let root = std::env::temp_dir().join(format!("ws_chk_wtplus_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cat = root.join("catalog");
        fs::create_dir_all(&cat).unwrap();
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::write(
            cat.join("packs-catalog.yaml"),
            "packs:\n- id: win32calc\n  name: Win32Calc\n  sourceType: esd_legacy_modernized\n  packFilePattern: Win32Calc_X64_Pack.7z\n  defaultPackFile: Win32Calc_X64_Pack.7z\n",
        )
        .unwrap();
        fs::write(
            cat.join("toolbox-catalog.yaml"),
            "tools:\n- id: aida64\n  name: AIDA64\n  enabled: true\n  sourceType: esd_legacy\n  legacyRelPath: AIDA64\n",
        )
        .unwrap();

        let res = check_updates_async(
            &root,
            "All",
            &[],
            Some(&["win32calc".to_string()]),
            None,
            false,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .await
        .unwrap();
        let items = res["items"].as_array().unwrap();
        let win32 = items.iter().find(|it| it["id"] == "win32calc").unwrap();
        assert_eq!(win32["category"], "cannot_update");
        assert_eq!(win32["status"], "missing");
        assert!(win32["reason"].as_str().unwrap_or("").contains("WindsysTools+.zip"));
        assert_eq!(win32["manualDownloadUrl"], WINDSYS_TOOLS_PLUS_RELEASES_URL);

        let aida = items.iter().find(|it| it["id"] == "aida64").unwrap();
        assert_eq!(aida["category"], "cannot_update");
        assert_eq!(aida["status"], "missing");
        assert!(aida["reason"].as_str().unwrap_or("").contains("WindsysTools+.zip"));
        assert_eq!(aida["manualDownloadUrl"], WINDSYS_TOOLS_PLUS_RELEASES_URL);

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn check_updates_aborts_immediately_when_cancelled() {
        let root = std::env::temp_dir().join(format!("ws_chk_cancel_{}", std::process::id()));
        let cancel = Arc::new(AtomicBool::new(true));
        let res = check_updates_async(&root, "All", &[], None, None, false, cancel, |_, _| {}).await;
        assert_eq!(res.unwrap_err(), CANCELLED_ERR_MSG);
    }

    #[test]
    fn parse_app_semver_extracts_marker_studio_cli_and_ignores_calver() {
        let marked = "<!-- windsys-app-version: 1.1.14 -->\n内置组件版本：`Windsys Studio v1.1.13`";
        assert_eq!(
            parse_app_semver_from_release_body(marked).as_deref(),
            Some("1.1.14")
        );

        let standard = "内置组件版本：`Windsys Studio v1.1.12` · `windsys-cli v1.1.12`\r\n### 新增";
        assert_eq!(
            parse_app_semver_from_release_body(standard).as_deref(),
            Some("1.1.12")
        );

        let cli_only = "更新内容包含 windsys-cli v1.2.3 修复";
        assert_eq!(
            parse_app_semver_from_release_body(cli_only).as_deref(),
            Some("1.2.3")
        );

        assert_eq!(parse_app_semver_from_release_body("v26.12.4 release notes"), None);
    }

    #[test]
    fn compare_semver_orders_numerically() {
        use std::cmp::Ordering;
        assert_eq!(compare_semver_str("1.1.9", "1.1.12"), Some(Ordering::Less));
        assert_eq!(compare_semver_str("v1.1.12", "1.1.13"), Some(Ordering::Less));
        assert_eq!(compare_semver_str("1.1.13", "1.1.13"), Some(Ordering::Equal));
        assert_eq!(compare_semver_str("1.2.0", "1.1.99"), Some(Ordering::Greater));
        assert_eq!(compare_semver_str("1.1.13-beta.1", "1.1.13"), Some(Ordering::Equal));
        assert_eq!(compare_semver_str("invalid", "1.1.13"), None);
    }

    #[tokio::test]
    async fn check_app_update_works_against_loopback_mock_server() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        fn spawn_mock_once(status_line: &'static str, body: String) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            std::thread::spawn(move || {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf);
                    let resp = format!(
                        "HTTP/1.1 {status_line}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
            });
            format!("http://127.0.0.1:{port}/latest")
        }

        let newer_json = json!({
            "tag_name": "v26.12.5",
            "name": "Windsys For You v26.12.5",
            "html_url": "https://evil.example.com/fake",
            "published_at": "2026-12-30T08:00:00Z",
            "draft": false,
            "prerelease": false,
            "body": "<!-- windsys-app-version: 1.2.0 -->\n内置组件版本：`Windsys Studio v1.2.0`"
        })
        .to_string();
        let url1 = spawn_mock_once("200 OK", newer_json);
        let r1 = check_app_update_from_url_async(&url1, "1.1.13", None)
            .await
            .unwrap();
        assert!(r1.has_update);
        assert_eq!(r1.latest_app_version, "1.2.0");
        assert_eq!(r1.release_url, WINDSYS_RELEASES_FALLBACK_URL);
        assert_eq!(r1.proxy_source, "direct");

        let same_json = json!({
            "tag_name": "v26.12.4",
            "name": "Windsys For You v26.12.4 Patch 1",
            "html_url": "https://github.com/ReWindsys/Windsys4U/releases/tag/v26.12.4",
            "published_at": "2026-12-30T08:00:00Z",
            "body": "内置组件版本：`Windsys Studio v1.1.13` · `windsys-cli v1.1.13`"
        })
        .to_string();
        let url2 = spawn_mock_once("200 OK", same_json);
        let r2 = check_app_update_from_url_async(&url2, "1.1.13", None)
            .await
            .unwrap();
        assert!(!r2.has_update);
        assert_eq!(
            r2.release_url,
            "https://github.com/ReWindsys/Windsys4U/releases/tag/v26.12.4"
        );

        let no_ver_json = json!({
            "tag_name": "v26.12.9",
            "body": "No studio version mentioned here"
        })
        .to_string();
        let url3 = spawn_mock_once("200 OK", no_ver_json);
        assert!(check_app_update_from_url_async(&url3, "1.1.13", None)
            .await
            .is_err());

        let url4 = spawn_mock_once("403 Forbidden", r#"{"message":"rate limited"}"#.to_string());
        let err4 = check_app_update_from_url_async(&url4, "1.1.13", None)
            .await
            .unwrap_err();
        assert!(err4.contains("频率限制"), "unexpected err: {err4}");
    }

    #[test]
    fn converts_github_release_html_to_markdown_with_table_and_lists() {
        let html = r##"
        <html>
          <head><title>Release Windsys For You v26.12.5 · ReWindsys/Windsys4U · GitHub</title></head>
          <body>
            <h1 data-view-component="true" class="d-inline mr-3">Windsys For You v26.12.5</h1>
            <relative-time datetime="2026-12-30T08:00:00Z">Dec 30, 2026</relative-time>
            <div data-pjax="true" class="markdown-body my-3">
              <p>内置组件版本：<code>Windsys Studio v1.2.0</code> · <code>windsys-cli v1.2.0</code></p>
              <h3>新增<a class="anchor" href="#new"><svg></svg></a></h3>
              <ul><li>支持免限流回退</li><li>优化错误提示</li></ul>
              <div><span>nested wrapper ok</span></div>
              <h3>下载</h3>
              <ol><li>解压核心包</li></ol>
              <table>
                <thead><tr><th>文件</th><th>大小</th><th>SHA-256</th></tr></thead>
                <tbody><tr><td>app.zip</td><td>19.72 MB</td><td><code>ABCDEF123456</code></td></tr></tbody>
              </table>
            </div>
            <div class="Box-footer">should not appear</div>
          </body>
        </html>"##;
        let info = parse_app_update_from_release_html(
            html,
            "https://github.com/ReWindsys/Windsys4U/releases/tag/v26.12.5",
            "1.1.13",
            "direct".into(),
        )
        .unwrap();
        assert!(info.has_update);
        assert_eq!(info.release_tag, "v26.12.5");
        assert_eq!(info.release_name, "Windsys For You v26.12.5");
        assert_eq!(info.latest_app_version, "1.2.0");
        assert_eq!(info.published_at, "2026-12-30T08:00:00Z");
        assert!(info.body.contains("### 新增"));
        assert!(info.body.contains("- 支持免限流回退"));
        assert!(info.body.contains("1. 解压核心包"));
        assert!(info.body.contains("| 文件 | 大小 | SHA-256 |"));
        assert!(info.body.contains("| app.zip | 19.72 MB | `ABCDEF123456` |"));
        assert!(!info.body.contains("should not appear"));
    }

    #[tokio::test]
    async fn check_app_update_falls_back_to_web_html_on_api_403_rate_limit() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = api_listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let body = r#"{"message":"API rate limit exceeded"}"#;
                let resp = format!(
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let web_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let web_port = web_listener.local_addr().unwrap().port();
        let web_html = r#"<html><head><title>Release Windsys For You v26.12.5 · ReWindsys/Windsys4U</title></head><body><h1 class="d-inline">Windsys For You v26.12.5</h1><relative-time datetime="2026-12-30T08:00:00Z"></relative-time><div class="markdown-body"><p>内置组件版本：<code>Windsys Studio v1.2.0</code></p><ul><li>回退解析成功</li></ul><table><thead><tr><th>文件</th><th>SHA-256</th></tr></thead><tbody><tr><td>pkg.zip</td><td><code>DEADBEEF</code></td></tr></tbody></table></div></body></html>"#.to_string();
        let web_base = format!("http://127.0.0.1:{web_port}");
        std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut stream, _)) = web_listener.accept() {
                    let mut buf = [0u8; 1024];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req_line = String::from_utf8_lossy(&buf[..n]);
                    if req_line.starts_with("GET /releases/latest ") {
                        let resp = format!(
                            "HTTP/1.1 302 Found\r\nLocation: {web_base}/releases/tag/v26.12.5\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    } else {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{web_html}",
                            web_html.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                }
            }
        });

        let api_url = format!("http://127.0.0.1:{api_port}/releases/latest");
        let web_url = format!("http://127.0.0.1:{web_port}/releases/latest");
        let info = check_app_update_with_fallback_urls_async(&api_url, Some(&web_url), "1.1.13", None)
            .await
            .unwrap();
        assert!(info.has_update);
        assert_eq!(info.release_tag, "v26.12.5");
        assert_eq!(info.release_name, "Windsys For You v26.12.5");
        assert_eq!(info.latest_app_version, "1.2.0");
        assert!(info.body.contains("- 回退解析成功"));
        assert!(info.body.contains("| pkg.zip | `DEADBEEF` |"));

        // Both returning 403 -> clean rate-limit message
        let rl1 = TcpListener::bind("127.0.0.1:0").unwrap();
        let p1 = rl1.local_addr().unwrap().port();
        let rl2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let p2 = rl2.local_addr().unwrap().port();
        for l in [rl1, rl2] {
            std::thread::spawn(move || {
                if let Ok((mut s, _)) = l.accept() {
                    let mut b = [0u8; 512];
                    let _ = s.read(&mut b);
                    let _ = s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            });
        }
        let both_err = check_app_update_with_fallback_urls_async(
            &format!("http://127.0.0.1:{p1}/api"),
            Some(&format!("http://127.0.0.1:{p2}/web")),
            "1.1.13",
            None,
        )
        .await
        .unwrap_err();
        assert!(both_err.contains("频率限制"), "unexpected error: {both_err}");
    }
}
