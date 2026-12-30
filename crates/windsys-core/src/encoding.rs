use chrono::{DateTime, Local};
use encoding_rs::GBK;
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn sanitize_ini_value(raw: &str) -> String {
    raw.chars()
        .filter_map(|c| match c {
            '\0' => None,
            '\r' | '\n' => Some(' '),
            other => Some(other),
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn sanitize_wtdr_task_field(raw: &str) -> String {
    raw.chars()
        .filter_map(|c| match c {
            '\0' | '|' => None,
            '\r' | '\n' => Some(' '),
            other => Some(other),
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn sanitize_safe_filename(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() || s == "." || s == ".." || s.ends_with('.') {
        return Err(format!("非法文件名: '{raw}'"));
    }
    if s.chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(format!("文件名包含非法字符: '{raw}'"));
    }
    Ok(s.to_string())
}

pub fn sanitize_safe_rel_path(raw: &str) -> Result<String, String> {
    let norm = raw.trim().replace('/', "\\");
    if norm.is_empty() {
        return Err("相对路径不能为空".into());
    }
    if norm
        .chars()
        .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(format!("相对路径包含非法字符: '{raw}'"));
    }
    if norm.starts_with('\\') {
        return Err(format!("相对路径不能为绝对路径: '{raw}'"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in norm.split('\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("相对路径不允许包含 '..': '{raw}'"));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Err(format!("非法相对路径: '{raw}'"));
    }
    Ok(parts.join("\\"))
}

pub fn strip_win_verbatim_prefix(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

pub fn resolve_normalized_dir_path(raw: &str, base_dir: Option<&Path>) -> String {
    let clean = raw.trim().trim_matches('"').trim();
    if clean.is_empty() {
        return String::new();
    }
    let bytes = clean.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
    }
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && clean[2..].chars().all(|c| c == '\\' || c == '/')
    {
        return format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
    }

    let has_root = (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || clean.starts_with(r"\\");

    let resolved = if !has_root {
        if let Some(base) = base_dir {
            let mut rel = clean;
            loop {
                if let Some(r) = rel.strip_prefix(r".\").or_else(|| rel.strip_prefix("./")) {
                    rel = r;
                } else {
                    break;
                }
            }
            let rel = rel.trim_start_matches(['\\', '/']);
            let joined = if rel.is_empty() || rel == "." {
                base.to_path_buf()
            } else {
                normalize_lexically(&base.join(rel))
            };
            strip_win_verbatim_prefix(&joined)
        } else {
            clean.to_string()
        }
    } else {
        clean.to_string()
    };

    let rb = resolved.as_bytes();
    if rb.len() >= 3
        && rb[0].is_ascii_alphabetic()
        && rb[1] == b':'
        && resolved[2..].chars().all(|c| c == '\\' || c == '/')
    {
        return format!("{}:\\", (rb[0] as char).to_ascii_uppercase());
    }
    resolved.trim_end_matches(['\\', '/']).to_string()
}

fn normalize_lexically(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn ensure_dir_exists(raw: &str, base_dir: Option<&Path>) -> Result<PathBuf, String> {
    let norm = resolve_normalized_dir_path(raw, base_dir);
    if norm.is_empty() {
        return Err("Output directory path cannot be empty.".into());
    }
    let p = PathBuf::from(&norm);
    let b = norm.as_bytes();
    let is_drive_root = b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    if is_drive_root {
        if !p.is_dir() {
            return Err(format!(
                "Drive root does not exist or is not accessible: {norm}"
            ));
        }
        return Ok(p);
    }
    if !p.is_dir() {
        fs::create_dir_all(&p)
            .map_err(|e| format!("Failed creating directory '{}': {e}", p.display()))?;
    }
    Ok(p)
}

pub fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    let ps = parent.to_string_lossy();
    if ps.is_empty() {
        return Ok(());
    }
    let b = ps.as_bytes();
    let is_drive_root = (b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || (b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'));
    if is_drive_root {
        return Ok(());
    }
    if !parent.is_dir() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory '{}': {e}", parent.display()))?;
    }
    Ok(())
}

pub fn normalize_crlf(content: &str) -> String {
    let mut out = String::with_capacity(content.len() + 32);
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push_str("\r\n");
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else if bytes[i] == b'\n' {
            out.push_str("\r\n");
            i += 1;
        } else {
            let ch = content[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn write_text_utf8_nobom(path: &Path, content: &str) -> Result<(), String> {
    ensure_parent_dir(path)?;
    let normalized = normalize_crlf(content);
    fs::write(path, normalized.as_bytes())
        .map_err(|e| format!("Failed writing UTF-8 file '{}': {e}", path.display()))
}

pub fn write_text_utf8_bom(path: &Path, content: &str) -> Result<(), String> {
    ensure_parent_dir(path)?;
    let mut buf = Vec::with_capacity(content.len() + 3);
    buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    buf.extend_from_slice(content.as_bytes());
    fs::write(path, &buf)
        .map_err(|e| format!("Failed writing UTF-8 BOM file '{}': {e}", path.display()))
}

pub fn encode_gbk_checked(content: &str) -> (Vec<u8>, bool) {
    let normalized = normalize_crlf(content);
    let (cow, _enc, had_unmappable) = GBK.encode(&normalized);
    (cow.into_owned(), had_unmappable)
}

pub fn encode_gbk(content: &str) -> Vec<u8> {
    let (bytes, had_unmappable) = encode_gbk_checked(content);
    if had_unmappable {
        eprintln!(
            "WARN: GBK (CP936) encoding encountered unmappable Unicode character(s) and substituted numeric entities."
        );
    }
    bytes
}

pub fn write_text_gbk(path: &Path, content: &str) -> Result<(), String> {
    ensure_parent_dir(path)?;
    let (bytes, had_unmappable) = encode_gbk_checked(content);
    if had_unmappable {
        eprintln!(
            "WARN: GBK (CP936) encoding for '{}' encountered unmappable Unicode character(s).",
            path.display()
        );
    }
    fs::write(path, &bytes)
        .map_err(|e| format!("Failed writing GBK file '{}': {e}", path.display()))
}

pub fn read_text_auto_encoding(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("Failed reading '{}': {e}", path.display()))?;
    Ok(decode_text_auto(&bytes))
}

pub fn decode_text_auto(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let mut units = Vec::with_capacity((bytes.len() - 2) / 2);
        for chunk in bytes[2..].chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        return String::from_utf16_lossy(&units);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let mut units = Vec::with_capacity((bytes.len() - 2) / 2);
        for chunk in bytes[2..].chunks_exact(2) {
            units.push(u16::from_be_bytes([chunk[0], chunk[1]]));
        }
        return String::from_utf16_lossy(&units);
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let (cow, _, _) = GBK.decode(bytes);
    cow.into_owned()
}

pub fn test_file_has_utf8_bom(path: &Path) -> bool {
    fs::read(path)
        .map(|b| b.len() >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF)
        .unwrap_or(false)
}

pub fn test_file_is_valid_gbk(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return false;
    }
    let (_cow, had_errors) = GBK.decode_without_bom_handling(&bytes);
    !had_errors
}

pub fn expand_workflow_template(template: &str, vars: &HashMap<String, String>) -> String {
    expand_workflow_template_with_time(template, vars, Local::now())
}

pub fn expand_workflow_template_with_time(
    template: &str,
    vars: &HashMap<String, String>,
    now: DateTime<Local>,
) -> String {
    let re = Regex::new(r"\$\{date\(([^)]+)\)\}").unwrap();
    let mut result = re
        .replace_all(template, |caps: &regex::Captures<'_>| {
            let fmt = &caps[1];
            let chrono_fmt = convert_dotnet_date_fmt(fmt);
            now.format(&chrono_fmt).to_string()
        })
        .into_owned();

    for (k, v) in vars {
        let token = format!("${{{k}}}");
        if result.contains(&token) {
            result = result.replace(&token, v);
        }
    }
    result
}

fn convert_dotnet_date_fmt(fmt: &str) -> String {
    // Handle longer tokens first so YYMMDD / YYYY-MM-DD / HHmmss map accurately
    let mut out = String::with_capacity(fmt.len() + 8);
    let bytes = fmt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &fmt[i..];
        if rest.starts_with("YYYY") || rest.starts_with("yyyy") {
            out.push_str("%Y");
            i += 4;
        } else if rest.starts_with("YY") || rest.starts_with("yy") {
            out.push_str("%y");
            i += 2;
        } else if rest.starts_with("MM") {
            out.push_str("%m");
            i += 2;
        } else if rest.starts_with("DD") || rest.starts_with("dd") {
            out.push_str("%d");
            i += 2;
        } else if rest.starts_with("HH") {
            out.push_str("%H");
            i += 2;
        } else if rest.starts_with("mm") {
            out.push_str("%M");
            i += 2;
        } else if rest.starts_with("ss") {
            out.push_str("%S");
            i += 2;
        } else if bytes[i] == b'%' {
            out.push_str("%%");
            i += 1;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Case-insensitive wildcard match supporting `*` and `?` (matches PowerShell `-like`).
pub fn wildcard_match(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Detects a Windows drive root specifier (`G:`, `G:\`, `G:/`, `"g:\\"`, etc.)
/// and returns the uppercase drive letter. Rejects paths with subdirectories like `G:\foo`.
pub fn is_win_drive_root(raw: &str) -> Option<char> {
    let stripped = raw.trim().trim_matches('"').trim();
    let bytes = stripped.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some((bytes[0] as char).to_ascii_uppercase());
    }
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && stripped[2..].chars().all(|c| c == '\\' || c == '/')
    {
        return Some((bytes[0] as char).to_ascii_uppercase());
    }
    None
}

/// Quotes a single argument following Windows `CommandLineToArgvW` / MSVC CRT rules,
/// properly escaping backslashes before embedded quotes and trailing backslashes before
/// the closing quote (e.g. `D:\My Dir\` -> `"D:\My Dir\\"`).
/// Arguments without whitespace, quotes, or shell metacharacters (such as `D:\` or `--profile`)
/// are returned unquoted so they remain safe in `ShellExecuteW`, CMD, and PowerShell alike.
pub fn quote_win32_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    let needs_quotes = arg.chars().any(|c| {
        c.is_whitespace() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '(' | ')' | ';' | '$')
    });
    if !needs_quotes {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 4);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

pub fn clean_win_arg(raw: &str) -> String {
    let stripped = raw.trim().replace('"', "");
    if let Some(letter) = is_win_drive_root(&stripped) {
        return format!("{letter}:");
    }
    stripped.trim_end_matches(['\\', '/']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn normalizes_drive_roots_and_relative_dirs() {
        let base = Path::new(r"D:\WindsysForYou");
        assert_eq!(resolve_normalized_dir_path("D:", Some(base)), r"D:\");
        assert_eq!(resolve_normalized_dir_path(r"D:\", Some(base)), r"D:\");
        assert_eq!(resolve_normalized_dir_path(r#""d:\\""#, Some(base)), r"D:\");
        assert_eq!(
            resolve_normalized_dir_path("output", Some(base)),
            r"D:\WindsysForYou\output"
        );
        assert_eq!(
            resolve_normalized_dir_path(r".\output", Some(base)),
            r"D:\WindsysForYou\output"
        );
        assert_eq!(
            resolve_normalized_dir_path(r"D:\Builds\", Some(base)),
            r"D:\Builds"
        );
    }

    #[test]
    fn expands_date_and_variable_tokens() {
        let mut vars = HashMap::new();
        vars.insert("code".into(), "Standard".into());
        vars.insert("buildver".into(), "26300.10253".into());
        let fixed = Local.with_ymd_and_hms(2026, 12, 25, 9, 5, 7).unwrap();
        assert_eq!(
            expand_workflow_template_with_time(
                "Windsys_${code}_${buildver}_${date(YYMMDD)}_${date(YYYY-MM-DD)}",
                &vars,
                fixed
            ),
            "Windsys_Standard_26300.10253_261225_2026-12-25"
        );
    }

    #[test]
    fn gbk_encoding_roundtrip_and_crlf() {
        let text = "[Pack]\nTitle=中文测试\r\n";
        let bytes = encode_gbk(text);
        assert_eq!(decode_text_auto(&bytes), "[Pack]\r\nTitle=中文测试\r\n");
        let tmp = std::env::temp_dir().join(format!("ws_gbk_{}.ini", std::process::id()));
        write_text_gbk(&tmp, text).unwrap();
        assert!(test_file_is_valid_gbk(&tmp));
        assert!(!test_file_has_utf8_bom(&tmp));
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn wildcard_matches_powershell_like() {
        assert!(wildcard_match("7Zip-2606_X64_Pack.7z", "7Zip*_X64_Pack.7z"));
        assert!(wildcard_match("chrome_standalone_x64_pack.7z", "Chrome*_X64_Pack.7z"));
        assert!(!wildcard_match("PotPlayer_X64_Pack.7z", "Chrome*_X64_Pack.7z"));
        assert!(wildcard_match("abc", "a?c"));
    }

    #[test]
    fn handles_drive_roots_and_win32_quoting() {
        assert_eq!(is_win_drive_root("g:"), Some('G'));
        assert_eq!(is_win_drive_root(r"G:\"), Some('G'));
        assert_eq!(is_win_drive_root(r#""d:\\""#), Some('D'));
        assert_eq!(is_win_drive_root(r"G:\sources"), None);

        assert_eq!(clean_win_arg("g:"), "G:");
        assert_eq!(clean_win_arg(r"G:\"), "G:");
        assert_eq!(clean_win_arg(r"D:\ISO\Win11.iso"), r"D:\ISO\Win11.iso");

        assert_eq!(quote_win32_arg(r"D:\"), r"D:\");
        assert_eq!(quote_win32_arg(r"D:\My Builds\"), r#""D:\My Builds\\""#);
        assert_eq!(quote_win32_arg(r#"a "b" c"#), r#""a \"b\" c""#);
        assert_eq!(quote_win32_arg(""), r#""""#);
    }

    #[test]
    fn detects_gbk_unmappable_characters() {
        let (_, unmap_ok) = encode_gbk_checked("中文正常 ABC");
        assert!(!unmap_ok);
        let (_, unmap_emoji) = encode_gbk_checked("测试 🚀 Emoji");
        assert!(unmap_emoji);
    }

    #[test]
    fn sanitizes_ini_task_filename_and_rel_paths() {
        assert_eq!(sanitize_ini_value("a\r\nb\0c"), "a  bc");
        assert!(!sanitize_ini_value("Foo\r\nAdminUser=1\0").contains(['\r', '\n', '\0']));
        assert_eq!(sanitize_wtdr_task_field("arg|1\r\n\0"), "arg1");
        assert_eq!(sanitize_safe_filename("Win11_Pro-26H2.iso").unwrap(), "Win11_Pro-26H2.iso");
        assert!(sanitize_safe_filename("").is_err());
        assert!(sanitize_safe_filename("..").is_err());
        assert!(sanitize_safe_filename("a/b.exe").is_err());
        assert!(sanitize_safe_filename("a\\b.exe").is_err());
        assert!(sanitize_safe_filename("C:evil.exe").is_err());
        assert_eq!(sanitize_safe_rel_path("Custom/my_tool/app.exe").unwrap(), r"Custom\my_tool\app.exe");
        assert!(sanitize_safe_rel_path(r"..\secret").is_err());
        assert!(sanitize_safe_rel_path(r"a\..\b").is_err());
        assert!(sanitize_safe_rel_path(r"C:\Windows\System32").is_err());
        assert!(sanitize_safe_rel_path(r"\\server\share").is_err());
    }
}
