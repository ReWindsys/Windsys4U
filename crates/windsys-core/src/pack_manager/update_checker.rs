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

#[allow(clippy::too_many_arguments)]
pub async fn check_updates_async<F>(
    repo_root: &Path,
    scope: &str,
    only: &[String],
    enabled_packs: Option<&[String]>,
    proxy: Option<&str>,
    emit_stream: bool,
    cancel: Arc<AtomicBool>,
    on_log: F,
) -> Result<Value, String>
where
    F: FnMut(&str, &str),
{
    check_updates_inner_async(
        repo_root,
        scope,
        only,
        enabled_packs,
        proxy,
        emit_stream,
        true,
        cancel,
        on_log,
        |_| {},
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn check_updates_with_events_async<F, E>(
    repo_root: &Path,
    scope: &str,
    only: &[String],
    enabled_packs: Option<&[String]>,
    proxy: Option<&str>,
    emit_stream: bool,
    cancel: Arc<AtomicBool>,
    on_log: F,
    on_update_event: E,
) -> Result<Value, String>
where
    F: FnMut(&str, &str),
    E: FnMut(UpdateEvent),
{
    check_updates_inner_async(
        repo_root,
        scope,
        only,
        enabled_packs,
        proxy,
        emit_stream,
        false,
        cancel,
        on_log,
        on_update_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn check_updates_inner_async<F, E>(
    repo_root: &Path,
    scope: &str,
    only: &[String],
    enabled_packs: Option<&[String]>,
    proxy: Option<&str>,
    emit_stream: bool,
    emit_legacy_markers: bool,
    cancel: Arc<AtomicBool>,
    mut on_log: F,
    mut on_update_event: E,
) -> Result<Value, String>
where
    F: FnMut(&str, &str),
    E: FnMut(UpdateEvent),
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
                let pack_local_avail = hit.is_some();
                let pack_local_source = if pack_local_avail { "pack" } else { "missing" }.to_string();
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
                        status: if pack_local_avail { "local_only" } else { "missing" }.into(),
                        reason: "由工具箱子项动态打包生成，请在「WindsysTool 工具箱」页签检查".into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        local_available: pack_local_avail,
                        local_source: pack_local_source,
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
                                status: if pack_local_avail { "local_only" } else { "missing" }.into(),
                                reason: "当前方案未勾选启用，跳过在线检查".into(),
                                local_version: local_ver,
                                remote_version: String::new(),
                                local_file: local_name,
                                local_available: pack_local_avail,
                                local_source: pack_local_source,
                                error: String::new(),
                                manual_download_url: manual_url,
                            });
                        }
                    }
                }

                if matches!(src_type, "esd_legacy" | "esd_legacy_modernized") {
                    if !pack_local_avail && pack_item_requires_windsys_tools_plus(&meta) {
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
                            local_available: false,
                            local_source: "missing".into(),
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
                        status: if pack_local_avail { "local_only" } else { "missing" }.into(),
                        reason: reason.into(),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        local_available: pack_local_avail,
                        local_source: pack_local_source,
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }

                // Honor manual replacements: skip online overwrite checks while keeping single-item re-fetch available
                if pack_local_avail
                    && ver_entry.and_then(|e| e.get("source").and_then(Value::as_str))
                        == Some("manual")
                {
                    let display_ver = if !local_ver.is_empty() {
                        local_ver.as_str()
                    } else if !local_name.is_empty() {
                        local_name.as_str()
                    } else {
                        "手动版"
                    };
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "pack".into(),
                        category: "skipped".into(),
                        updatable: true,
                        has_update: false,
                        status: "local_only".into(),
                        reason: format!(
                            "已手动替换（{display_ver}），跳过自动更新检查；如需恢复在线更新请点击「重新拉取」"
                        ),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: local_name,
                        local_available: true,
                        local_source: "pack".into(),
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
                            status: if pack_local_avail { "local_only" } else { "missing" }.into(),
                            reason: "无在线检查规则".into(),
                            local_version: local_ver,
                            remote_version: String::new(),
                            local_file: local_name,
                            local_available: pack_local_avail,
                            local_source: pack_local_source,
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
                        status: if !pack_local_avail {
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
                        local_available: pack_local_avail,
                        local_source: pack_local_source,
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
                        local_available: pack_local_avail,
                        local_source: pack_local_source,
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
                    on_update_event(UpdateEvent::CheckItem { item: it.clone() });
                    if emit_legacy_markers {
                        if let Ok(line) = serde_json::to_string(&it) {
                            on_log("stdout", &format!("[CHECK_ITEM] {line}"));
                        }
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
                let tb_resolved_src = resolve_toolbox_item_source(&tool, &repo_root_owned);
                let tb_local_avail = has_cache || tb_resolved_src.is_some();
                let tb_local_source = match src_type {
                    "built_in_script" => {
                        if tb_resolved_src.is_some() { "builtin" } else { "missing" }
                    }
                    "user_imported" => {
                        if tb_resolved_src.is_some() { "custom" } else { "missing" }
                    }
                    "local_runtime" => {
                        if has_cache {
                            "cache"
                        } else if tb_resolved_src.is_some() {
                            "runtime"
                        } else {
                            "missing"
                        }
                    }
                    _ => {
                        if has_cache {
                            "cache"
                        } else if tb_resolved_src.is_some() {
                            "legacy"
                        } else {
                            "missing"
                        }
                    }
                }
                .to_string();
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
                        local_available: tb_local_avail,
                        local_source: tb_local_source,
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
                        && tb_resolved_src.is_none()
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
                            local_available: false,
                            local_source: "missing".into(),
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
                        local_available: tb_local_avail,
                        local_source: tb_local_source,
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }
                let scrape_only = tool.get("scrapeOnly").and_then(Value::as_bool).unwrap_or(false);
                // Honor manual replacements: skip online overwrite checks while preserving re-fetch
                if has_cache
                    && ver_entry.and_then(|e| e.get("source").and_then(Value::as_str))
                        == Some("manual")
                {
                    let ver_file = ver_entry
                        .and_then(|e| e.get("fileName").and_then(Value::as_str))
                        .unwrap_or("");
                    let display_ver = if !local_ver.is_empty() {
                        local_ver.as_str()
                    } else if !ver_file.is_empty() {
                        ver_file
                    } else {
                        "手动版"
                    };
                    return Some(SoftwareUpdateItem {
                        id,
                        name,
                        kind: "toolbox".into(),
                        category: "skipped".into(),
                        updatable: !scrape_only,
                        has_update: false,
                        status: "local_only".into(),
                        reason: format!(
                            "已手动替换（{display_ver}），跳过自动更新检查；{}",
                            if scrape_only {
                                "如需更换请继续手动替换"
                            } else {
                                "如需恢复在线更新请点击「重新拉取」"
                            }
                        ),
                        local_version: local_ver,
                        remote_version: String::new(),
                        local_file: ver_file.to_string(),
                        local_available: true,
                        local_source: "cache".into(),
                        error: String::new(),
                        manual_download_url: manual_url,
                    });
                }
                if scrape_only {
                    if toolbox_item_requires_windsys_tools_plus(&tool)
                        && tb_resolved_src.is_none()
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
                            local_available: false,
                            local_source: "missing".into(),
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
                        local_available: tb_local_avail,
                        local_source: tb_local_source,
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
                        local_available: tb_local_avail,
                        local_source: tb_local_source,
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
                        local_available: tb_local_avail,
                        local_source: tb_local_source,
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
                    on_update_event(UpdateEvent::CheckItem { item: it.clone() });
                    if emit_legacy_markers {
                        if let Ok(line) = serde_json::to_string(&it) {
                            on_log("stdout", &format!("[CHECK_ITEM] {line}"));
                        }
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
        on_update_event(UpdateEvent::CheckSummary {
            total: items.len(),
            updatable: avail_cnt,
            up_to_date: latest_cnt,
            cannot_update: cannot_cnt,
        });
        if emit_legacy_markers {
            if let Ok(s) = serde_json::to_string(&summary_obj) {
                on_log("stdout", &format!("[CHECK_SUMMARY] {s}"));
            }
        }
    }

    Ok(summary_obj)
}


#[cfg(test)]
mod tests {
    use super::*;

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

    #[tokio::test]
    async fn check_updates_skips_manual_replacements_without_network() {
        let root = std::env::temp_dir().join(format!("ws_chk_manual_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cat = root.join("catalog");
        let packs = root.join(r"assets\packs");
        let tb_cache = root.join(r"assets\toolbox-cache");
        fs::create_dir_all(&cat).unwrap();
        fs::create_dir_all(&packs).unwrap();
        fs::create_dir_all(tb_cache.join("gh_tool")).unwrap();
        fs::create_dir_all(tb_cache.join("scrape_tool")).unwrap();
        fs::create_dir_all(tb_cache.join("direct_tool")).unwrap();

        fs::write(packs.join("Chrome_Standalone_X64_Pack.7z"), b"fake").unwrap();
        fs::write(packs.join("7Zip_X64_Pack.7z"), b"fake").unwrap();
        fs::write(packs.join("Scrape_X64_Pack.7z"), b"fake").unwrap();
        fs::write(
            packs.join(".versions.json"),
            serde_json::to_string(&json!({
                "chrome": { "source": "manual", "tag": "159.0.8154.113", "fileName": "Chrome_Standalone_X64_Pack.7z" },
                "7zip": { "source": "manual", "tag": "", "fileName": "7Zip_X64_Pack.7z" },
                "scrape_pack": { "source": "manual", "tag": "1.2.3", "fileName": "Scrape_X64_Pack.7z" }
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(tb_cache.join(r"gh_tool\tool.exe"), b"MZ").unwrap();
        fs::write(tb_cache.join(r"scrape_tool\tool.exe"), b"MZ").unwrap();
        fs::write(tb_cache.join(r"direct_tool\tool.exe"), b"MZ").unwrap();
        fs::write(
            tb_cache.join(".versions.json"),
            serde_json::to_string(&json!({
                "gh_tool": { "source": "manual", "tag": "2.0", "fileName": "gh_tool.exe" },
                "scrape_tool": { "source": "manual", "tag": "", "fileName": "my_custom_dir" },
                "direct_tool": { "source": "manual", "tag": "3.1", "fileName": "direct_tool.zip" }
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            cat.join("packs-catalog.yaml"),
            "packs:\n\
- id: chrome\n  name: Chrome\n  sourceType: direct_url\n  downloadUrl: https://invalid.local/chrome.exe\n  packFilePattern: Chrome*_X64_Pack.7z\n  defaultPackFile: Chrome_Standalone_X64_Pack.7z\n\
- id: 7zip\n  name: 7-Zip\n  sourceType: github_release\n  repo: invalid/repo\n  assetRegex: .*\n  packFilePattern: 7Zip*_X64_Pack.7z\n  defaultPackFile: 7Zip_X64_Pack.7z\n\
- id: scrape_pack\n  name: ScrapePack\n  sourceType: page_scrape\n  pageUrl: https://invalid.local/\n  linkRegex: href=\"([^\"]+)\"\n  packFilePattern: Scrape*_X64_Pack.7z\n  defaultPackFile: Scrape_X64_Pack.7z\n",
        )
        .unwrap();
        fs::write(
            cat.join("toolbox-catalog.yaml"),
            "tools:\n\
- id: gh_tool\n  name: GhTool\n  enabled: true\n  sourceType: github_release\n  repo: invalid/repo\n  assetRegex: .*\n\
- id: scrape_tool\n  name: ScrapeTool\n  enabled: true\n  sourceType: page_scrape\n  pageUrl: https://invalid.local/\n  linkRegex: href=\"([^\"]+)\"\n\
- id: direct_tool\n  name: DirectTool\n  enabled: true\n  sourceType: direct_url\n  downloadUrl: https://invalid.local/d.zip\n",
        )
        .unwrap();

        let res = check_updates_async(
            &root,
            "All",
            &[],
            Some(&["chrome".into(), "7zip".into(), "scrape_pack".into()]),
            None,
            false,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )
        .await
        .unwrap();
        let items = res["items"].as_array().unwrap();
        assert_eq!(items.len(), 6);
        for it in items {
            assert_eq!(it["category"], "skipped", "id={:?}", it["id"]);
            assert_eq!(it["hasUpdate"], false, "id={:?}", it["id"]);
            assert_eq!(it["updatable"], true, "id={:?}", it["id"]);
            assert_eq!(it["localAvailable"], true, "id={:?}", it["id"]);
            assert!(
                it["reason"].as_str().unwrap_or("").contains("已手动替换"),
                "id={:?} reason={:?}",
                it["id"],
                it["reason"]
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

}
