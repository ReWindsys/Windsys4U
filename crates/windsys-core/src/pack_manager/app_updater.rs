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
