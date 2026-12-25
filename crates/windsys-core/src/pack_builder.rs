use crate::encoding::{ensure_parent_dir, wildcard_match, write_text_gbk};
use crate::tools::silent_command;
use futures_util::StreamExt;
use regex::Regex;
use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use url::Url;

pub const USER_AGENT: &str = "WindsysModernWorkflow/1.0";
static PART_COUNTER: AtomicU64 = AtomicU64::new(1);

fn unique_part_path(dest_path: &Path) -> PathBuf {
    let seq = PART_COUNTER.fetch_add(1, Ordering::Relaxed);
    PathBuf::from(format!(
        "{}.{}.{}.part",
        dest_path.display(),
        std::process::id(),
        seq
    ))
}

pub fn validate_https_download_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url.trim()).map_err(|e| format!("Invalid download URL '{url}': {e}"))?;
    if !parsed.scheme().eq_ignore_ascii_case("https") {
        return Err(format!(
            "Refusing non-HTTPS download URL '{url}' (only https:// downloads are permitted)."
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubReleaseAsset {
    pub tag_name: String,
    pub name: String,
    pub url: String,
    pub size: u64,
}

pub fn build_http_client(proxy: Option<&str>, timeout_sec: u64) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(timeout_sec.max(5)))
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(10));
    if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        let px = Proxy::all(p).map_err(|e| format!("Invalid proxy '{p}': {e}"))?;
        builder = builder.proxy(px);
    }
    builder
        .build()
        .map_err(|e| format!("Failed building HTTP client: {e}"))
}

pub fn is_downloaded_file_not_html(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "zip" | "7z" | "exe" | "msi") {
        return true;
    }
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 512];
    let Ok(n) = f.read(&mut buf) else {
        return false;
    };
    if n < 2 {
        return false;
    }
    let head = String::from_utf8_lossy(&buf[..n])
        .trim_start()
        .to_ascii_lowercase();
    if head.starts_with("<!doctype")
        || head.starts_with("<html")
        || head.starts_with("<!--")
        || head.starts_with("<head")
    {
        return false;
    }
    // Validate expected binary magic header to reject error pages / truncated garbage
    match ext.as_str() {
        "exe" => &buf[..2] == b"MZ",
        "msi" => n >= 8 && buf[..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
        "zip" => n >= 4 && (&buf[..4] == b"PK\x03\x04" || &buf[..4] == b"PK\x05\x06"),
        "7z" => n >= 6 && buf[..6] == [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C],
        _ => true,
    }
}

pub async fn http_get_text(
    client: &Client,
    url: &str,
    accept: Option<&str>,
) -> Result<String, String> {
    let mut req = client.get(url);
    if let Some(a) = accept {
        req = req.header("Accept", a);
    }
    if url.contains("api.github.com") {
        if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
            if !tok.trim().is_empty() {
                req = req.bearer_auth(tok.trim());
            }
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("HTTP GET failed for '{url}': {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for '{url}'", resp.status()));
    }
    resp.text()
        .await
        .map_err(|e| format!("Failed reading response body from '{url}': {e}"))
}

pub async fn http_download_file(
    client: &Client,
    url: &str,
    dest_path: &Path,
    proxy: Option<&str>,
    timeout_sec: u64,
    retries: usize,
) -> Result<PathBuf, String> {
    validate_https_download_url(url)?;
    ensure_parent_dir(dest_path)?;
    let mut last_err = String::new();
    for attempt in 1..=retries.max(1) {
        match download_once(client, url, dest_path).await {
            Ok(()) => {
                if fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0) > 0 {
                    if !is_downloaded_file_not_html(dest_path) {
                        let _ = fs::remove_file(dest_path);
                        return Err(format!(
                            "Downloaded file for '{url}' failed binary magic validation (HTML error page or corrupted payload)."
                        ));
                    }
                    return Ok(dest_path.to_path_buf());
                }
            }
            Err(e) => {
                last_err = e;
                if attempt < retries {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }

    // Fallback to curl.exe if available (writes to unique .part temp file first)
    if let Some(curl) = crate::tools::find_in_path("curl.exe") {
        let tmp_part = unique_part_path(dest_path);
        let mut cmd = silent_command(curl);
        cmd.args([
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            &timeout_sec.to_string(),
            "-A",
            USER_AGENT,
            "-o",
        ])
        .arg(&tmp_part);
        if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.args(["-x", p]);
        }
        cmd.arg(url).stdout(Stdio::null()).stderr(Stdio::null());
        if let Ok(status) = cmd.status() {
            if status.success() && fs::metadata(&tmp_part).map(|m| m.len()).unwrap_or(0) > 0 {
                // Validate magic against dest_path extension before committing
                let valid = validate_part_magic(&tmp_part, dest_path);
                if !valid {
                    let _ = fs::remove_file(&tmp_part);
                    return Err(format!(
                        "Downloaded file for '{url}' failed binary magic validation (HTML error page or corrupted payload)."
                    ));
                }
                if dest_path.exists() {
                    let _ = fs::remove_file(dest_path);
                }
                fs::rename(&tmp_part, dest_path).map_err(|e| {
                    let _ = fs::remove_file(&tmp_part);
                    e.to_string()
                })?;
                return Ok(dest_path.to_path_buf());
            }
        }
        let _ = fs::remove_file(&tmp_part);
    }

    Err(format!("Failed to download '{url}': {last_err}"))
}

fn validate_part_magic(tmp_part: &Path, dest_path: &Path) -> bool {
    let ext = dest_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "zip" | "7z" | "exe" | "msi") {
        return true;
    }
    let Ok(mut f) = File::open(tmp_part) else {
        return false;
    };
    let mut buf = [0u8; 512];
    let Ok(n) = f.read(&mut buf) else {
        return false;
    };
    if n < 2 {
        return false;
    }
    match ext.as_str() {
        "exe" => &buf[..2] == b"MZ",
        "msi" => n >= 8 && buf[..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
        "zip" => n >= 4 && (&buf[..4] == b"PK\x03\x04" || &buf[..4] == b"PK\x05\x06"),
        "7z" => n >= 6 && buf[..6] == [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C],
        _ => true,
    }
}

async fn download_once(client: &Client, url: &str, dest_path: &Path) -> Result<(), String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if !resp.url().scheme().eq_ignore_ascii_case("https") {
        return Err(format!("Redirect downgraded download to non-HTTPS URL '{}'", resp.url()));
    }
    let tmp = unique_part_path(dest_path);
    let write_res = async {
        let mut file = File::create(&tmp).map_err(|e| e.to_string())?;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| e.to_string())?;
            file.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        file.flush().map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    }
    .await;
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if !validate_part_magic(&tmp, dest_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "Downloaded file for '{url}' failed binary magic validation (HTML error page or corrupted payload)."
        ));
    }
    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    if let Err(e) = fs::rename(&tmp, dest_path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

pub async fn resolve_github_release_asset(
    client: &Client,
    repo: &str,
    asset_regex: &str,
) -> Result<GitHubReleaseAsset, String> {
    let re = Regex::new(asset_regex)
        .map_err(|e| format!("Invalid assetRegex '{asset_regex}': {e}"))?;

    // 1. GitHub REST API first
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    if let Ok(raw) = http_get_text(client, &api_url, Some("application/vnd.github+json")).await {
        if let Ok(rel) = serde_json::from_str::<Value>(&raw) {
            let tag = rel
                .get("tag_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(assets) = rel.get("assets").and_then(Value::as_array) {
                for a in assets {
                    let name = a.get("name").and_then(Value::as_str).unwrap_or("");
                    if re.is_match(name) {
                        return Ok(GitHubReleaseAsset {
                            tag_name: tag,
                            name: name.to_string(),
                            url: a
                                .get("browser_download_url")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                        });
                    }
                }
            }
        }
    }

    // 2. Fallback: rate-limit-free redirect -> expanded_assets/<tag>
    let latest_url = format!("https://github.com/{repo}/releases/latest");
    let resp = client
        .get(&latest_url)
        .send()
        .await
        .map_err(|e| format!("GitHub redirect lookup failed for {repo}: {e}"))?;
    let final_url = resp.url().as_str().to_string();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"/releases/tag/([^/?#]+)").unwrap());
    let Some(caps) = tag_re.captures(&final_url) else {
        return Err(format!(
            "Could not resolve latest release tag for {repo} (API rate-limited and redirect lookup failed)."
        ));
    };
    let tag = percent_decode(&caps[1]);
    let exp_url = format!("https://github.com/{repo}/releases/expanded_assets/{tag}");
    let exp_html = http_get_text(client, &exp_url, None).await?;
    let link_re = Regex::new(&format!(
        r#"href="(/{}/releases/download/[^"]+)""#,
        regex::escape(repo)
    ))
    .unwrap();
    for lk in link_re.captures_iter(&exp_html) {
        let rel_path = decode_html_entities(&lk[1]);
        let leaf = rel_path.rsplit('/').next().unwrap_or(&rel_path);
        if re.is_match(leaf) {
            return Ok(GitHubReleaseAsset {
                tag_name: tag,
                name: leaf.to_string(),
                url: format!("https://github.com{rel_path}"),
                size: 0,
            });
        }
    }
    Err(format!(
        "No asset matching '{asset_regex}' found in expanded_assets of {repo} (tag {tag})."
    ))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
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

pub async fn resolve_scraped_download_url(
    client: &Client,
    page_url: &str,
    link_regex: &str,
    base_url: &str,
) -> Result<String, String> {
    let html = http_get_text(client, page_url, None).await?;
    let re = Regex::new(&format!("(?i){link_regex}"))
        .map_err(|e| format!("Invalid linkRegex '{link_regex}': {e}"))?;
    let Some(caps) = re.captures(&html) else {
        return Err(format!(
            "Regex '{link_regex}' did not match any link on {page_url}"
        ));
    };
    let raw = caps
        .get(1)
        .or_else(|| caps.get(0))
        .map(|m| m.as_str())
        .unwrap_or("");
    let decoded = decode_html_entities(raw);
    if decoded.starts_with("http://") || decoded.starts_with("https://") {
        return Ok(decoded);
    }
    if !base_url.trim().is_empty() {
        return Ok(format!(
            "{}/{}",
            base_url.trim_end_matches('/'),
            decoded.trim_start_matches('/')
        ));
    }
    let base = Url::parse(page_url).map_err(|e| format!("Invalid pageUrl '{page_url}': {e}"))?;
    base.join(&decoded)
        .map(|u| u.to_string())
        .map_err(|e| format!("Failed joining relative URL '{decoded}': {e}"))
}

pub fn resolve_core_pack_output_name(
    pack_meta: &Value,
    tag_label: &str,
    file_name: &str,
) -> Result<String, String> {
    let id = pack_meta.get("id").and_then(Value::as_str).unwrap_or("");
    let sanitize_ver = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            .collect()
    };

    let version_token = if id == "7zip" {
        static Z7_RE: OnceLock<Regex> = OnceLock::new();
        let re = Z7_RE.get_or_init(|| Regex::new(r"7z(\d+)-x64").unwrap());
        if let Some(c) = re.captures(file_name) {
            c[1].to_string()
        } else if !tag_label.trim().is_empty() && tag_label != "latest" {
            sanitize_ver(tag_label)
        } else {
            String::new()
        }
    } else if !tag_label.trim().is_empty() && tag_label != "latest" {
        sanitize_ver(tag_label)
    } else {
        String::new()
    };

    let mut out_name = pack_meta
        .get("defaultPackFile")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if let Some(tmpl) = pack_meta.get("packNameTemplate").and_then(Value::as_str) {
        if !tmpl.trim().is_empty() && tmpl.contains("{version}") && !version_token.is_empty() {
            out_name = tmpl.replace("{version}", &version_token);
        }
    }

    let pattern = pack_meta
        .get("packFilePattern")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !pattern.trim().is_empty() && !wildcard_match(&out_name, pattern) {
        return Err(format!(
            "Resolved output pack filename '{out_name}' for pack '{id}' does not match catalog packFilePattern '{pattern}'."
        ));
    }
    Ok(out_name)
}

#[allow(clippy::too_many_arguments)]
pub fn new_wtdr_pack(
    stage_dir: &Path,
    output_pack_path: &Path,
    title: &str,
    seven_zip_path: &Path,
    sys: &str,
    arch: &str,
    apply_path: &str,
    run_timing: &str,
    before_tasks: &[String],
    after_tasks: &[String],
) -> Result<PathBuf, String> {
    let meta_dir = stage_dir.join("@@Pack@@");
    fs::create_dir_all(&meta_dir).map_err(|e| e.to_string())?;

    let safe_title = title.replace(['\r', '\n', '\0'], " ");
    let mut lines: Vec<String> = vec![
        "[Pack]".into(),
        "ConfigVer=2".into(),
        format!("Title={safe_title}"),
        format!("Sys={sys}"),
        format!("Arch={arch}"),
        format!("Apply_Path={apply_path}"),
        format!("RunTiming={run_timing}"),
        "SetupPath=".into(),
        "[Pack.Before]".into(),
    ];
    let mut idx = 1usize;
    for bt in before_tasks {
        if !bt.trim().is_empty() {
            lines.push(format!("Task{idx}={bt}"));
            idx += 1;
        }
    }
    lines.push("[Pack.After]".into());
    idx = 1;
    for at in after_tasks {
        if !at.trim().is_empty() {
            lines.push(format!("Task{idx}={at}"));
            idx += 1;
        }
    }

    // STRICT: GBK / CP936 encoding for @@Pack@@\Config.ini
    write_text_gbk(
        &meta_dir.join("Config.ini"),
        &format!("{}\r\n", lines.join("\r\n")),
    )?;

    ensure_parent_dir(output_pack_path)?;
    // Pack into a unique sibling temp file first so existing archive stays intact on failure.
    let tmp_out = unique_part_path(output_pack_path);
    let status = silent_command(seven_zip_path)
        .current_dir(stage_dir)
        .args(["a", "-t7z", "-mx=5", "-y"])
        .arg(&tmp_out)
        .arg("*")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| {
            let _ = fs::remove_file(&tmp_out);
            format!("Failed spawning 7z.exe: {e}")
        })?;
    if !status.status.success() {
        let _ = fs::remove_file(&tmp_out);
        return Err(format!(
            "7-Zip failed creating pack '{}' (exit {:?}): {}",
            output_pack_path.display(),
            status.status.code(),
            crate::encoding::decode_text_auto(&status.stderr).trim()
        ));
    }
    if output_pack_path.exists() {
        if let Err(e) = fs::remove_file(output_pack_path) {
            let _ = fs::remove_file(&tmp_out);
            return Err(e.to_string());
        }
    }
    if let Err(e) = fs::rename(&tmp_out, output_pack_path) {
        let _ = fs::remove_file(&tmp_out);
        return Err(e.to_string());
    }
    Ok(output_pack_path.to_path_buf())
}

pub fn extract_archive_7z(seven_zip_path: &Path, archive: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let out_flag = format!("-o{}", crate::encoding::strip_win_verbatim_prefix(dest_dir));
    let out = silent_command(seven_zip_path)
        .args(["x", "-y", &out_flag])
        .arg(archive)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed spawning 7z.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Failed extracting '{}' (exit {:?}): {}",
            archive.display(),
            out.status.code(),
            crate::encoding::decode_text_auto(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_core_pack_names_and_catches_drift() {
        let samples = [
            ("vcredist", "VisualCppRedist_*_abbodi1406_Pack.7z", "VisualCppRedist_{version}_abbodi1406_Pack.7z", "VisualCppRedist_AIO_abbodi1406_Pack.7z", "v0.107.0", "VisualCppRedist_AIO_x86_x64_107.zip", "VisualCppRedist_v0.107.0_abbodi1406_Pack.7z"),
            ("7zip", "7Zip*_X64_Pack.7z", "7Zip-{version}_X64_Pack.7z", "7Zip_X64_Pack.7z", "26.06", "7z2606-x64.exe", "7Zip-2606_X64_Pack.7z"),
            ("openhashtab", "OpenHashTab*_X64_Pack.7z", "OpenHashTab_{version}_X64_Pack.7z", "OpenHashTab_X64_Pack.7z", "v3.1.1", "OpenHashTab_Machine_x64.msi", "OpenHashTab_v3.1.1_X64_Pack.7z"),
            ("imageglass", "ImageGlass*_X64_Pack.7z", "ImageGlass_{version}_X64_Pack.7z", "ImageGlass_X64_Pack.7z", "9.4.0.1120", "ImageGlass_9.4.0.1120_win-x64.msi", "ImageGlass_9.4.0.1120_X64_Pack.7z"),
            ("chrome", "Chrome*_X64_Pack.7z", "", "Chrome_Standalone_X64_Pack.7z", "latest", "ChromeStandaloneSetup64.exe", "Chrome_Standalone_X64_Pack.7z"),
            ("potplayer", "PotPlayer*_X64_Pack.7z", "", "PotPlayer_X64_Pack.7z", "latest", "PotPlayerSetup64.exe", "PotPlayer_X64_Pack.7z"),
        ];
        for (id, pat, tmpl, def, tag, file, expect) in samples {
            let mut meta = json!({
                "id": id,
                "packFilePattern": pat,
                "defaultPackFile": def
            });
            if !tmpl.is_empty() {
                meta["packNameTemplate"] = json!(tmpl);
            }
            assert_eq!(resolve_core_pack_output_name(&meta, tag, file).unwrap(), expect);
            assert_eq!(resolve_core_pack_output_name(&meta, "", "").unwrap(), def);
        }

        let bad = json!({
            "id": "drift_test",
            "packFilePattern": "Drift_*_X64_Pack.7z",
            "packNameTemplate": "Drift_{version}_X64_Pack.7z",
            "defaultPackFile": "Drift_X64_Pack.7z"
        });
        assert!(resolve_core_pack_output_name(&bad, "", "").is_err());
    }

    #[test]
    fn rejects_html_fake_downloads() {
        let dir = std::env::temp_dir().join(format!("ws_html_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let fake_zip = dir.join("fake.zip");
        let fake_exe = dir.join("fake.exe");
        let real_zip = dir.join("real.zip");
        let real_exe = dir.join("real.exe");
        fs::write(&fake_zip, b"<!DOCTYPE html><html><body>blocked</body></html>").unwrap();
        fs::write(&fake_exe, b"  <html><head></head></html>").unwrap();
        fs::write(&real_zip, [0x50u8, 0x4B, 0x03, 0x04, 0x14, 0x00]).unwrap();
        fs::write(&real_exe, [0x4Du8, 0x5A, 0x90, 0x00, 0x03, 0x00]).unwrap();
        assert!(!is_downloaded_file_not_html(&fake_zip));
        assert!(!is_downloaded_file_not_html(&fake_exe));
        assert!(is_downloaded_file_not_html(&real_zip));
        assert!(is_downloaded_file_not_html(&real_exe));
        let _ = fs::remove_dir_all(&dir);
    }
}
