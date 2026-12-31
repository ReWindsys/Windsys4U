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

pub(super) async fn install_portable_7zip_async<F>(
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn update_wimlib_tool<F>(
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


#[cfg(test)]
mod tests {
    use super::*;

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

}
