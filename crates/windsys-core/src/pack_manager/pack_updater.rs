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
use super::helpers::*;
use super::tool_installer::{install_portable_7zip_async, update_wimlib_tool};

pub async fn run_update_packs_async<F>(
    repo_root: &Path,
    opts: &UpdatePacksOptions,
    cancel: Arc<AtomicBool>,
    on_log: F,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
{
    run_update_packs_inner_async(repo_root, opts, true, cancel, on_log, |_| {}).await
}

pub async fn run_update_packs_with_events_async<F, E>(
    repo_root: &Path,
    opts: &UpdatePacksOptions,
    cancel: Arc<AtomicBool>,
    on_log: F,
    on_update_event: E,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
    E: FnMut(UpdateEvent),
{
    run_update_packs_inner_async(repo_root, opts, false, cancel, on_log, on_update_event).await
}

async fn run_update_packs_inner_async<F, E>(
    repo_root: &Path,
    opts: &UpdatePacksOptions,
    emit_legacy_markers: bool,
    cancel: Arc<AtomicBool>,
    mut on_log: F,
    mut on_update_event: E,
) -> Result<(), String>
where
    F: FnMut(&str, &str),
    E: FnMut(UpdateEvent),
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
                on_update_event(UpdateEvent::UpdateStart {
                    kind: "pack".into(),
                    id: id.to_string(),
                    name: name.to_string(),
                });
                if emit_legacy_markers {
                    on_log("stdout", &format!("[UPDATE_START] pack:{id}|{name}"));
                }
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
                let staged_main_name = if id == "vcredist" {
                    let inner = meta
                        .get("innerExe")
                        .and_then(Value::as_str)
                        .unwrap_or("VisualCppRedist_AIO_x86_x64.exe")
                        .to_string();
                    if lower.ends_with(".zip") {
                        extract_archive_7z(&sz, &dl_path, &meta_payload)?;
                    } else {
                        fs::copy(&dl_path, meta_payload.join(&inner)).map_err(|e| e.to_string())?;
                    }
                    inner
                } else {
                    fs::copy(&dl_path, meta_payload.join(&file_name)).map_err(|e| e.to_string())?;
                    file_name.clone()
                };

                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED_ERR_MSG.into());
                }
                let built = stage_and_build_core_pack(
                    &stage_dir,
                    &meta_payload,
                    &packs_dir,
                    &reg_dir,
                    &sz,
                    id,
                    &meta,
                    &staged_main_name,
                    &tag_label,
                    &file_name,
                    None,
                    false,
                    Some(&mut |s, m| on_log(s, m)),
                )?;
                let out_name = built.out_name;
                let out_path = built.out_path;
                tag_label = built.tag_label;
                let chrome_inner_installer = built.chrome_inner_installer;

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
                on_update_event(UpdateEvent::UpdateOk {
                    kind: "pack".into(),
                    id: id.to_string(),
                    detail: out_name.clone(),
                });
                if emit_legacy_markers {
                    on_log("stdout", &format!("[UPDATE_OK] pack:{id}|{out_name}"));
                }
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
                on_update_event(UpdateEvent::UpdateFail {
                    kind: "pack".into(),
                    id: id.to_string(),
                    error: one_line.clone(),
                });
                if emit_legacy_markers {
                    on_log("stdout", &format!("[UPDATE_FAIL] pack:{id}|{one_line}"));
                }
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
                    on_update_event(UpdateEvent::UpdateStart {
                        kind: "toolbox".into(),
                        id: id.to_string(),
                        name: name.to_string(),
                    });
                    if emit_legacy_markers {
                        on_log("stdout", &format!("[UPDATE_START] toolbox:{id}|{name}"));
                    }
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
                    on_update_event(UpdateEvent::UpdateOk {
                        kind: "toolbox".into(),
                        id: id.to_string(),
                        detail: file_name.clone(),
                    });
                    if emit_legacy_markers {
                        on_log("stdout", &format!("[UPDATE_OK] toolbox:{id}|{file_name}"));
                    }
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
                        on_update_event(UpdateEvent::UpdateFail {
                            kind: "toolbox".into(),
                            id: id.to_string(),
                            error: one_line.clone(),
                        });
                        if emit_legacy_markers {
                            on_log("stdout", &format!("[UPDATE_FAIL] toolbox:{id}|{one_line}"));
                        }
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

    // Case 1: Pre-built WTDR.Pack (.7z or .pack)
    if ext == ".7z" || ext == ".pack" {
        let mut list_cmd = silent_command(sz);
        list_cmd.arg("l");
        if ext == ".pack" {
            list_cmd.arg("-t7z");
        }
        list_cmd.args(["-slt", "-sccUTF-8"]).arg(source_path);
        let out = list_cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!(
                "Failed inspecting WTDR.Pack archive '{}' (exit {:?}): {}",
                source_path.display(),
                out.status.code(),
                crate::encoding::decode_text_auto(&out.stderr).trim()
            ));
        }
        let slt_listing = String::from_utf8_lossy(&out.stdout).into_owned();
        crate::pack_builder::validate_7z_slt_entries(&slt_listing)?;
        if archive_has_vbs_entry_after_separator(&slt_listing) {
            return Err(
                "出于安全与 Win11 兼容性规范，该 WTDR.Pack 内含禁止携带的 .vbs 脚本，已拒绝替换。".into(),
            );
        }
        static PACK_INI_RE: OnceLock<Regex> = OnceLock::new();
        if !PACK_INI_RE
            .get_or_init(|| Regex::new(r"(?i)@@Pack@@[\\/]Config\.ini").unwrap())
            .is_match(&slt_listing)
        {
            return Err(
                "Selected archive does not contain @@Pack@@\\Config.ini (not a valid WTDR.Pack).".into(),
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
            "Unsupported file type '{ext}' for core pack replacement. Supported: .exe, .msi, .zip, .pack, or WTDR .7z."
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
                cands.sort_by_key(|b| std::cmp::Reverse(b.0));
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

        let mut initial_tag = extract_version_from_file_name(pack_id, &leaf);
        if initial_tag.is_empty() {
            if let Some(pe_ver) = read_pe_file_version(&meta_payload.join(&main_file)) {
                initial_tag = pe_ver;
            }
        }
        let built = stage_and_build_core_pack(
            &stage_dir,
            &meta_payload,
            &packs_dir,
            &reg_dir,
            sz,
            id,
            meta,
            &main_file,
            &initial_tag,
            &leaf,
            silent_args,
            true,
            None,
        )?;
        let out_name = built.out_name;
        let out_path = built.out_path;
        let ver_token = built.tag_label;
        let used_args = built.used_args;
        let chrome_inner_installer = built.chrome_inner_installer;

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

        let mut ver_tag = extract_version_from_file_name(tool_id, &leaf);
        if ver_tag.is_empty() {
            if let Some(te) = tool
                .get("targetExe")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Ok(safe_te) = crate::encoding::sanitize_safe_rel_path(te) {
                    ver_tag = read_pe_file_version(&tool_dest.join(safe_te)).unwrap_or_default();
                }
            }
            if ver_tag.is_empty() {
                ver_tag = read_pe_file_version(source_path).unwrap_or_default();
            }
        }
        set_toolbox_version_entry(
            repo_root,
            id,
            json!({
                "source": "manual",
                "fileName": leaf,
                "tag": ver_tag,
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


#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn replaces_core_pack_with_dot_pack_and_blocks_vbs() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let tools = crate::tools::find_workflow_tools(repo_root);
        let Some(sz) = tools.seven_zip_path else {
            return;
        };
        let root = std::env::temp_dir().join(format!("ws_replace_dotpack_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("catalog")).unwrap();
        fs::create_dir_all(root.join(r"assets\packs")).unwrap();
        fs::copy(
            repo_root.join(r"catalog\packs-catalog.yaml"),
            root.join(r"catalog\packs-catalog.yaml"),
        )
        .unwrap();

        let clean_stage = root.join("clean_stage");
        fs::create_dir_all(clean_stage.join("@@Pack@@")).unwrap();
        fs::write(clean_stage.join(r"@@Pack@@\demo.exe"), b"MZ").unwrap();
        let clean_pack = root.join("7Zip-2606_X64_Pack.pack");
        new_wtdr_pack(
            &clean_stage,
            &clean_pack,
            "7-Zip",
            &sz,
            "",
            "X64",
            "",
            "",
            &["R|demo.exe|/S".into()],
            &[],
        )
        .unwrap();
        let res = replace_core_pack_from_file(&root, "7zip", &clean_pack, None, Some(&sz)).unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["source"], "manual_wtdr_pack");
        assert!(Path::new(res["path"].as_str().unwrap()).is_file());

        // .Pack containing a .vbs script must be rejected
        let vbs_stage = root.join("vbs_stage");
        fs::create_dir_all(vbs_stage.join("@@Pack@@")).unwrap();
        fs::write(vbs_stage.join(r"@@Pack@@\evil.vbs"), b"MsgBox 1").unwrap();
        let vbs_pack = root.join("7Zip-2607_X64_Pack.Pack");
        new_wtdr_pack(
            &vbs_stage,
            &vbs_pack,
            "7-Zip",
            &sz,
            "",
            "X64",
            "",
            "",
            &[],
            &[],
        )
        .unwrap();
        assert!(replace_core_pack_from_file(&root, "7zip", &vbs_pack, None, Some(&sz)).is_err());

        let _ = fs::remove_dir_all(&root);
    }

}
