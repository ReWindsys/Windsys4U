#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::encoding::{
    ensure_parent_dir, read_text_auto_encoding, strip_win_verbatim_prefix, wildcard_match,
    write_text_gbk, write_text_utf8_nobom,
};
#[allow(unused_imports)]
use crate::importer::{
    flatten_single_wrapper_dir, inspect_software_import_source, sanitize_cmd_token,
};
#[allow(unused_imports)]
use crate::pack_builder::{
    build_http_client_with_info, extract_archive_7z, http_download_file, http_get_text,
    is_cancelled, is_downloaded_file_not_html, new_wtdr_pack, race_cancel,
    resolve_core_pack_output_name, resolve_github_release_asset, resolve_scraped_download_url,
    wait_until_cancelled, CANCELLED_ERR_MSG,
};
#[allow(unused_imports)]
use crate::profiles::read_yaml_as_json;
#[allow(unused_imports)]
use crate::toolbox_builder::{
    build_custom_toolbox_pack, copy_dir_recursive, load_effective_toolbox_catalog,
    pack_item_requires_windsys_tools_plus, resolve_toolbox_item_source,
    toolbox_item_requires_windsys_tools_plus, WINDSYS_TOOLS_PLUS_RELEASES_URL,
};
#[allow(unused_imports)]
use crate::tools::{get_tool_version_line, silent_command};
#[allow(unused_imports)]
use chrono::{DateTime, Local, Utc};
#[allow(unused_imports)]
use futures_util::stream::{self, StreamExt};
#[allow(unused_imports)]
use regex::Regex;
#[allow(unused_imports)]
use reqwest::Client;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::{json, Value};
#[allow(unused_imports)]
use std::collections::{BTreeMap, HashSet};
#[allow(unused_imports)]
use std::fs;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::process::Stdio;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, OnceLock};
#[allow(unused_imports)]
use std::time::{Duration, SystemTime};
#[allow(unused_imports)]
use walkdir::WalkDir;

pub(super) fn write_chrome_exe_wrapper(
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
pub(super) fn extract_chrome_mini_installer(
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
        cands.sort_by_key(|b| std::cmp::Reverse(b.0));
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

pub(super) fn read_versions_state_file(path: &Path) -> BTreeMap<String, Value> {
    if !path.is_file() {
        return BTreeMap::new();
    }
    let Ok(raw) = read_text_auto_encoding(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str::<BTreeMap<String, Value>>(raw.trim_start_matches('\u{feff}'))
        .unwrap_or_default()
}

pub(super) fn write_versions_state_file(path: &Path, state: &BTreeMap<String, Value>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    write_text_utf8_nobom(path, &format!("{json}\r\n"))
}

pub(super) fn set_pack_version_entry(repo_root: &Path, pack_id: &str, entry: Value) -> Result<(), String> {
    let path = repo_root.join(r"assets\packs\.versions.json");
    let mut state = read_versions_state_file(&path);
    state.insert(pack_id.to_string(), entry);
    write_versions_state_file(&path, &state)
}

pub(super) fn set_toolbox_version_entry(repo_root: &Path, tool_id: &str, entry: Value) -> Result<(), String> {
    let path = repo_root.join(r"assets\toolbox-cache\.versions.json");
    let mut state = read_versions_state_file(&path);
    state.insert(tool_id.to_string(), entry);
    write_versions_state_file(&path, &state)
}

pub(super) fn make_only_set(only: &[String]) -> HashSet<String> {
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

/// Reads the Win32 PE `VS_FIXEDFILEINFO` FileVersion string (`a.b.c.d`, stripping trailing `.0`
/// only for the 4th component if zero) using dynamically loaded `version.dll`.
/// Returns `None` on non-Windows, missing files, or files without a version resource.
#[cfg(windows)]
pub(super) fn read_pe_file_version(path: &Path) -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};

    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;

    #[repr(C)]
    struct VsFixedFileInfo {
        dw_signature: u32,
        dw_struc_version: u32,
        dw_file_version_ms: u32,
        dw_file_version_ls: u32,
        dw_product_version_ms: u32,
        dw_product_version_ls: u32,
        dw_file_flags_mask: u32,
        dw_file_flags: u32,
        dw_file_os: u32,
        dw_file_type: u32,
        dw_file_subtype: u32,
        dw_file_date_ms: u32,
        dw_file_date_ls: u32,
    }

    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "exe" | "dll") {
        return None;
    }

    let path_str = strip_win_verbatim_prefix(path);
    let path_w: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();
    let dll_w: Vec<u16> = "version.dll\0".encode_utf16().collect();
    let root_w: Vec<u16> = "\\\0".encode_utf16().collect();

    unsafe {
        let ver_dll = LoadLibraryExW(dll_w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if ver_dll.is_null() {
            return None;
        }
        let get_size_ptr = GetProcAddress(ver_dll, b"GetFileVersionInfoSizeW\0".as_ptr());
        let get_info_ptr = GetProcAddress(ver_dll, b"GetFileVersionInfoW\0".as_ptr());
        let query_val_ptr = GetProcAddress(ver_dll, b"VerQueryValueW\0".as_ptr());
        let (Some(get_size_p), Some(get_info_p), Some(query_val_p)) =
            (get_size_ptr, get_info_ptr, query_val_ptr)
        else {
            FreeLibrary(ver_dll);
            return None;
        };

        let get_size: unsafe extern "system" fn(*const u16, *mut u32) -> u32 =
            std::mem::transmute_copy(&get_size_p);
        let get_info: unsafe extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32 =
            std::mem::transmute_copy(&get_info_p);
        let query_val: unsafe extern "system" fn(
            *const c_void,
            *const u16,
            *mut *mut c_void,
            *mut u32,
        ) -> i32 = std::mem::transmute_copy(&query_val_p);

        let mut handle = 0u32;
        let size = get_size(path_w.as_ptr(), &mut handle);
        if size == 0 || size > 4 * 1024 * 1024 {
            FreeLibrary(ver_dll);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let ok_info = get_info(path_w.as_ptr(), 0, size, buf.as_mut_ptr().cast());
        if ok_info == 0 {
            FreeLibrary(ver_dll);
            return None;
        }
        let mut lp_buf: *mut c_void = std::ptr::null_mut();
        let mut u_len = 0u32;
        let ok_q = query_val(buf.as_ptr().cast(), root_w.as_ptr(), &mut lp_buf, &mut u_len);
        let result = if ok_q != 0
            && !lp_buf.is_null()
            && (u_len as usize) >= std::mem::size_of::<VsFixedFileInfo>()
        {
            let info = &*(lp_buf as *const VsFixedFileInfo);
            if info.dw_signature == VS_FFI_SIGNATURE {
                let maj = (info.dw_file_version_ms >> 16) & 0xFFFF;
                let min = info.dw_file_version_ms & 0xFFFF;
                let bld = (info.dw_file_version_ls >> 16) & 0xFFFF;
                let rev = info.dw_file_version_ls & 0xFFFF;
                if maj == 0 && min == 0 && bld == 0 && rev == 0 {
                    None
                } else if rev == 0 {
                    Some(format!("{maj}.{min}.{bld}"))
                } else {
                    Some(format!("{maj}.{min}.{bld}.{rev}"))
                }
            } else {
                None
            }
        } else {
            None
        };
        FreeLibrary(ver_dll);
        result
    }
}

#[cfg(not(windows))]
pub(super) fn read_pe_file_version(_path: &Path) -> Option<String> {
    None
}

pub(super) fn get_local_pack_version_token(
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

pub(super) fn find_latest_matching_pack(packs_dir: &Path, pattern: &str) -> Option<(String, SystemTime)> {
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
    hits.sort_by_key(|b| std::cmp::Reverse(b.0));
    hits.into_iter().next().map(|(t, n)| (n, t))
}

pub(super) fn format_check_item_log(it: &SoftwareUpdateItem) -> String {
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

pub(super) fn format_system_time_ymd(t: SystemTime) -> String {
    let dt: DateTime<Utc> = t.into();
    dt.format("%Y-%m-%d").to_string()
}

pub(super) fn remove_matching_old_packs_except(packs_dir: &Path, pattern: &str, keep_name: &str) {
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
pub(super) fn commit_staged_pack(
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

pub(super) fn compare_direct_url_update(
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

pub(super) struct CorePackBuildResult {
    pub out_name: String,
    pub out_path: PathBuf,
    pub tag_label: String,
    pub used_args: String,
    pub chrome_inner_installer: bool,
}

pub(super) fn archive_has_vbs_entry_after_separator(slt_stdout: &str) -> bool {
    let mut in_entries = false;
    for raw_line in slt_stdout.lines() {
        let line = raw_line.trim_end_matches('\r');
        if !in_entries {
            if line.trim() == "----------" {
                in_entries = true;
            }
            continue;
        }
        if let Some(val) = line.strip_prefix("Path = ") {
            let norm = val.trim().replace('/', "\\");
            if Path::new(&norm)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("vbs"))
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    false
}

/// Shared core-pack packaging primitive used by both automated updates (`run_update_packs_async`)
/// and manual replacements (`replace_core_pack_from_file`). Expects caller to have already staged
/// `main_file` (or extracted the zip payload for `vcredist`) into `meta_payload`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn stage_and_build_core_pack(
    stage_dir: &Path,
    meta_payload: &Path,
    packs_dir: &Path,
    reg_dir: &Path,
    sz: &Path,
    id: &str,
    meta: &Value,
    main_file: &str,
    initial_tag: &str,
    original_leaf: &str,
    override_silent_args: Option<&str>,
    fallback_inspect_silent_args: bool,
    mut log_cb: Option<&mut dyn FnMut(&str, &str)>,
) -> Result<CorePackBuildResult, String> {
    let id_low = id.to_ascii_lowercase();
    let main_lower = main_file.to_ascii_lowercase();
    let pattern = meta
        .get("packFilePattern")
        .and_then(Value::as_str)
        .unwrap_or("");
    let default_out = meta
        .get("defaultPackFile")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut effective_run_timing = if meta
        .get("firstDesktop")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        "2"
    } else {
        ""
    };
    let mut tag_label = initial_tag.to_string();
    let mut before_tasks = Vec::new();
    let mut after_tasks = Vec::new();
    let mut chrome_inner_installer = false;
    let used_args: String;

    if id_low == "vcredist" {
        after_tasks.push(format!("R|{main_file}|/ai9 /gm2"));
        used_args = "/ai9 /gm2".into();
    } else if main_lower.ends_with(".msi") {
        let msi_args = override_silent_args
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                meta.get("msiArgs")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or("/qn /norestart");
        used_args = msi_args.to_string();
        let safe_main = sanitize_cmd_token(main_file, "MSI 文件名", true)?;
        let safe_args = sanitize_cmd_token(msi_args, "MSI 参数", false)?;
        let log_flag = if id_low == "chrome" {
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
    } else if id_low == "chrome" {
        let staged_main = meta_payload.join(main_file);
        if let Some((mini_name, detected_ver)) =
            extract_chrome_mini_installer(sz, &staged_main, meta_payload)?
        {
            chrome_inner_installer = true;
            if staged_main != meta_payload.join(&mini_name) {
                let _ = fs::remove_file(&staged_main);
            }
            if !detected_ver.is_empty() {
                tag_label = detected_ver;
            }
            if let Some(ref mut cb) = log_cb {
                cb(
                    "stdout",
                    &format!("  >> [chrome] Extracted native mini_installer ({mini_name}, ver={tag_label})"),
                );
            }
            let mini_args = "--system-level --do-not-launch-chrome --verbose-logging";
            used_args = mini_args.to_string();
            after_tasks.push(format!("R|{mini_name}|{mini_args}"));
        } else {
            let resolved_args = override_silent_args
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
                .unwrap_or_else(|| "/silent /install".to_string());
            used_args = resolved_args.clone();
            write_chrome_exe_wrapper(meta_payload, main_file, &resolved_args)?;
            after_tasks.push("R|install_chrome.cmd||1".into());
        }
    } else {
        let resolved_args = override_silent_args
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
                if fallback_inspect_silent_args {
                    inspect_software_import_source(&meta_payload.join(main_file), Some(sz))
                        .map(|i| i.SuggestedSilentArgs)
                        .unwrap_or_default()
                } else {
                    String::new()
                }
            });
        used_args = resolved_args.clone();

        if id_low == "7zip" {
            let safe_mf = crate::encoding::sanitize_wtdr_task_field(main_file);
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
            let safe_main = sanitize_cmd_token(main_file, "主安装文件名", true)?;
            let safe_args = sanitize_cmd_token(&resolved_args, "静默参数", false)?;
            write_text_gbk(
                &meta_payload.join("install.cmd"),
                &format!("@echo off\r\n\"%~dp0{safe_main}\" {safe_args}\r\n"),
            )?;
            after_tasks.push("R|install.cmd||1".into());
        } else {
            let safe_mf = crate::encoding::sanitize_wtdr_task_field(main_file);
            let safe_ra = crate::encoding::sanitize_wtdr_task_field(&resolved_args);
            after_tasks.push(format!("R|{safe_mf}|{safe_ra}"));
        }
    }

    let out_name = if id_low == "chrome" {
        let cand = if main_lower.ends_with(".msi") {
            "Chrome_Enterprise_X64_Pack.7z"
        } else {
            "Chrome_Standalone_X64_Pack.7z"
        };
        if pattern.is_empty() || wildcard_match(cand, pattern) {
            cand.to_string()
        } else {
            default_out.to_string()
        }
    } else {
        resolve_core_pack_output_name(meta, &tag_label, original_leaf)?
    };

    let staged_out = packs_dir.join(format!(".{out_name}.{}.tmp", std::process::id()));
    new_wtdr_pack(
        stage_dir,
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
    let out_path = commit_staged_pack(packs_dir, &staged_out, &out_name, pattern)?;

    Ok(CorePackBuildResult {
        out_name,
        out_path,
        tag_label,
        used_args,
        chrome_inner_installer,
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_7zip_and_tag_versions() {
        assert_eq!(normalize_version_token("7zip", "26.06"), "2606");
        assert!(!test_version_differs("7zip", "2606", "26.06"));
        assert!(test_version_differs("7zip", "2605", "26.06"));
        assert!(!test_version_differs("openhashtab", "v3.1.1", "3.1.1"));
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

}
