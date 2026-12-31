use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use url::Url;

pub const USER_AGENT: &str = "WindsysModernWorkflow/1.0";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedProxy {
    /// "auto" | "manual" | "direct"
    pub mode: String,
    pub url: Option<String>,
    /// "manual" | "windows_system" | "windows_pac" | "env" | "direct"
    pub source: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalProxyCandidate {
    pub url: String,
    pub port: u16,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDiagnostics {
    pub effective: ResolvedProxy,
    pub system_proxy_enabled: bool,
    pub system_proxy_raw: String,
    pub pac_url: String,
    pub env_proxy: Option<String>,
    pub local_candidates: Vec<LocalProxyCandidate>,
}

#[derive(Debug, Clone, Default)]
struct InternetSettingsProxy {
    enabled: bool,
    server: String,
    pac_url: String,
}

const KNOWN_LOCAL_PROXY_PORTS: &[(u16, &str)] = &[
    (7897, "Clash Verge / Mihomo"),
    (7890, "Clash"),
    (10809, "v2rayN HTTP"),
    (10808, "v2rayN 混合端口"),
    (2080, "NekoBox / Sing-box"),
    (7899, "FlClash"),
    (1080, "本地代理 1080"),
    (1081, "本地代理 1081"),
];

pub fn normalize_proxy_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("代理地址不能为空。".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("socks4://")
        || lower.starts_with("socks4a://")
        || lower.starts_with("socks5://")
        || lower.starts_with("socks5h://")
    {
        return Err(format!(
            "当前下载引擎暂不支持 SOCKS 代理 '{trimmed}'，请填写 HTTP 或混合端口地址，例如 http://127.0.0.1:7897 或 http://127.0.0.1:10809。"
        ));
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = Url::parse(&candidate)
        .map_err(|e| format!("代理地址格式无效 '{trimmed}': {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "不支持的代理协议 '{other}://'，请使用 http:// 或 https:// 代理地址。"
            ));
        }
    }
    if parsed.host_str().map(str::is_empty).unwrap_or(true) {
        return Err(format!("代理地址缺少主机名: '{trimmed}'"));
    }
    let s = parsed.as_str();
    if parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none() {
        Ok(s.trim_end_matches('/').to_string())
    } else {
        Ok(s.to_string())
    }
}

pub fn parse_windows_proxy_server(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed.contains('=') {
        return normalize_proxy_url(trimmed).map(Some);
    }
    let mut https_val: Option<&str> = None;
    let mut http_val: Option<&str> = None;
    let mut has_socks = false;
    for part in trimmed.split(';') {
        let entry = part.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((k, v)) = entry.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        match key.as_str() {
            "https" => https_val = Some(val),
            "http" => http_val = Some(val),
            "socks" | "socks4" | "socks5" => has_socks = true,
            _ => {}
        }
    }
    if let Some(v) = https_val.or(http_val) {
        return normalize_proxy_url(v).map(Some);
    }
    if has_socks {
        return Err(
            "系统代理仅配置了 SOCKS 端口，请改用 HTTP 或混合端口，例如 http://127.0.0.1:7897。".into(),
        );
    }
    Ok(None)
}

pub fn parse_winhttp_proxy_list(raw: &str) -> Option<String> {
    for part in raw.split(';') {
        let item = part.trim();
        if item.is_empty() || item.eq_ignore_ascii_case("DIRECT") {
            continue;
        }
        let lower = item.to_ascii_lowercase();
        if lower.starts_with("socks") {
            continue;
        }
        let owned_https: String;
        let addr = if let Some(rest) = item
            .strip_prefix("PROXY ")
            .or_else(|| item.strip_prefix("proxy "))
        {
            rest.trim()
        } else if let Some(rest) = item
            .strip_prefix("HTTPS ")
            .or_else(|| item.strip_prefix("https "))
        {
            let r = rest.trim();
            if r.contains("://") {
                r
            } else {
                owned_https = format!("https://{r}");
                owned_https.as_str()
            }
        } else if let Some(rest) = item
            .strip_prefix("HTTP ")
            .or_else(|| item.strip_prefix("http "))
        {
            rest.trim()
        } else {
            let mut parts = item.split_whitespace();
            let first = parts.next()?;
            if let Some(second) = parts.next() {
                if first.eq_ignore_ascii_case("https") && !second.contains("://") {
                    owned_https = format!("https://{second}");
                    owned_https.as_str()
                } else if first.eq_ignore_ascii_case("proxy")
                    || first.eq_ignore_ascii_case("http")
                    || first.eq_ignore_ascii_case("https")
                {
                    second
                } else {
                    continue;
                }
            } else {
                first
            }
        };
        if let Ok(norm) = normalize_proxy_url(addr) {
            return Some(norm);
        }
    }
    None
}

fn read_env_proxy() -> Option<(String, String)> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(norm) = normalize_proxy_url(trimmed) {
                return Some((key.to_string(), norm));
            }
        }
    }
    None
}

#[cfg(windows)]
fn read_hkcu_internet_settings() -> InternetSettingsProxy {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    };

    let sub_w: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return InternetSettingsProxy::default();
        }

        let read_dword = |name: &str| -> Option<u32> {
            let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut reg_type = 0u32;
            let mut val = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let rc = RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut reg_type,
                (&mut val as *mut u32).cast(),
                &mut size,
            );
            (rc == ERROR_SUCCESS && reg_type == REG_DWORD).then_some(val)
        };

        let read_sz = |name: &str| -> String {
            let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut reg_type = 0u32;
            let mut bytes = 0u32;
            let rc = RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut reg_type,
                std::ptr::null_mut(),
                &mut bytes,
            );
            if rc != ERROR_SUCCESS || bytes == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
            {
                return String::new();
            }
            let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
            let rc2 = RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut reg_type,
                buf.as_mut_ptr().cast(),
                &mut bytes,
            );
            if rc2 != ERROR_SUCCESS {
                return String::new();
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len]).trim().to_string()
        };

        let settings = InternetSettingsProxy {
            enabled: read_dword("ProxyEnable").unwrap_or(0) != 0,
            server: read_sz("ProxyServer"),
            pac_url: read_sz("AutoConfigURL"),
        };
        RegCloseKey(hkey);
        settings
    }
}

#[cfg(not(windows))]
fn read_hkcu_internet_settings() -> InternetSettingsProxy {
    InternetSettingsProxy::default()
}

#[cfg(windows)]
fn resolve_pac_proxy(pac_url: &str, target_url: &str) -> Option<String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{FreeLibrary, GlobalFree, BOOL, TRUE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};

    #[repr(C)]
    struct WinHttpAutoProxyOptions {
        dw_flags: u32,
        dw_auto_detect_flags: u32,
        lpsz_auto_config_url: *const u16,
        lpv_reserved: *mut c_void,
        dw_reserved: u32,
        f_auto_logon_if_challenged: BOOL,
    }

    #[repr(C)]
    struct WinHttpProxyInfo {
        dw_access_type: u32,
        lpsz_proxy: *mut u16,
        lpsz_proxy_bypass: *mut u16,
    }

    type FnWinHttpOpen =
        unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> *mut c_void;
    type FnWinHttpSetTimeouts =
        unsafe extern "system" fn(*mut c_void, i32, i32, i32, i32) -> BOOL;
    type FnWinHttpGetProxyForUrl = unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const WinHttpAutoProxyOptions,
        *mut WinHttpProxyInfo,
    ) -> BOOL;
    type FnWinHttpCloseHandle = unsafe extern "system" fn(*mut c_void) -> BOOL;

    const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
    const WINHTTP_AUTOPROXY_CONFIG_URL: u32 = 0x0000_0002;
    const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;

    let pac_trimmed = pac_url.trim();
    if pac_trimmed.is_empty() {
        return None;
    }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let utf16_ptr_to_string = |p: *mut u16| -> String {
        if p.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while unsafe { *p.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(p, len) };
        String::from_utf16_lossy(slice)
    };

    unsafe {
        const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
        let dll_w = wide("winhttp.dll");
        let hmod = LoadLibraryExW(dll_w.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }

        let open_p = GetProcAddress(hmod, c"WinHttpOpen".as_ptr().cast());
        let timeouts_p = GetProcAddress(hmod, c"WinHttpSetTimeouts".as_ptr().cast());
        let proxy_p = GetProcAddress(hmod, c"WinHttpGetProxyForUrl".as_ptr().cast());
        let close_p = GetProcAddress(hmod, c"WinHttpCloseHandle".as_ptr().cast());

        let result = if let (Some(open_p), Some(timeouts_p), Some(proxy_p), Some(close_p)) =
            (open_p, timeouts_p, proxy_p, close_p)
        {
            let f_open: FnWinHttpOpen = std::mem::transmute_copy(&open_p);
            let f_timeouts: FnWinHttpSetTimeouts = std::mem::transmute_copy(&timeouts_p);
            let f_get_proxy: FnWinHttpGetProxyForUrl = std::mem::transmute_copy(&proxy_p);
            let f_close: FnWinHttpCloseHandle = std::mem::transmute_copy(&close_p);

            let ua_w = wide(USER_AGENT);
            let session = f_open(ua_w.as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0);
            if !session.is_null() {
                let _ = f_timeouts(session, 1500, 1500, 1500, 1500);
                let pac_w = wide(pac_trimmed);
                let target_w = wide(target_url);
                let opts = WinHttpAutoProxyOptions {
                    dw_flags: WINHTTP_AUTOPROXY_CONFIG_URL,
                    dw_auto_detect_flags: 0,
                    lpsz_auto_config_url: pac_w.as_ptr(),
                    lpv_reserved: null_mut(),
                    dw_reserved: 0,
                    f_auto_logon_if_challenged: TRUE,
                };
                let mut info = WinHttpProxyInfo {
                    dw_access_type: 0,
                    lpsz_proxy: null_mut(),
                    lpsz_proxy_bypass: null_mut(),
                };
                let ok = f_get_proxy(session, target_w.as_ptr(), &opts, &mut info);
                let parsed = if ok != 0 && info.dw_access_type == WINHTTP_ACCESS_TYPE_NAMED_PROXY {
                    let proxy_list = utf16_ptr_to_string(info.lpsz_proxy);
                    parse_winhttp_proxy_list(&proxy_list)
                } else {
                    None
                };
                if !info.lpsz_proxy.is_null() {
                    let _ = GlobalFree(info.lpsz_proxy.cast());
                }
                if !info.lpsz_proxy_bypass.is_null() {
                    let _ = GlobalFree(info.lpsz_proxy_bypass.cast());
                }
                let _ = f_close(session);
                parsed
            } else {
                None
            }
        } else {
            None
        };

        FreeLibrary(hmod);
        result
    }
}

#[cfg(not(windows))]
fn resolve_pac_proxy(_pac_url: &str, _target_url: &str) -> Option<String> {
    None
}

fn resolve_auto_from_sources(
    settings: &InternetSettingsProxy,
    env_proxy: Option<(String, String)>,
    pac_resolver: impl FnOnce(&str) -> Option<String>,
) -> ResolvedProxy {
    if settings.enabled {
        if let Ok(Some(url)) = parse_windows_proxy_server(&settings.server) {
            return ResolvedProxy {
                mode: "auto".into(),
                detail: format!("Windows 系统代理 {url}"),
                url: Some(url),
                source: "windows_system".into(),
            };
        }
    }
    if !settings.pac_url.trim().is_empty() {
        if let Some(url) = pac_resolver(settings.pac_url.trim()) {
            return ResolvedProxy {
                mode: "auto".into(),
                detail: format!("PAC 自动代理 {url}"),
                url: Some(url),
                source: "windows_pac".into(),
            };
        }
    }
    if let Some((var_name, url)) = env_proxy {
        return ResolvedProxy {
            mode: "auto".into(),
            detail: format!("环境变量 {var_name} {url}"),
            url: Some(url),
            source: "env".into(),
        };
    }
    ResolvedProxy {
        mode: "auto".into(),
        url: None,
        source: "direct".into(),
        detail: "未检测到系统代理，当前直连".into(),
    }
}

pub fn resolve_effective_proxy(proxy_arg: Option<&str>) -> Result<ResolvedProxy, String> {
    let trimmed = proxy_arg.map(str::trim).unwrap_or("");
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "direct" | "none" | "off") {
        return Ok(ResolvedProxy {
            mode: "direct".into(),
            url: None,
            source: "direct".into(),
            detail: "强制直连".into(),
        });
    }
    if trimmed.is_empty() || lower == "auto" {
        let settings = read_hkcu_internet_settings();
        let env_proxy = read_env_proxy();
        return Ok(resolve_auto_from_sources(&settings, env_proxy, |pac| {
            resolve_pac_proxy(pac, "https://api.github.com")
        }));
    }
    let normalized = normalize_proxy_url(trimmed)?;
    Ok(ResolvedProxy {
        mode: "manual".into(),
        detail: format!("手动代理 {normalized}"),
        url: Some(normalized),
        source: "manual".into(),
    })
}

fn extract_loopback_port(raw: &str) -> Option<u16> {
    let candidate = parse_windows_proxy_server(raw).ok().flatten()?;
    let parsed = Url::parse(&candidate).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]" {
        parsed.port()
    } else {
        None
    }
}

pub fn probe_local_proxy_candidates(remembered_proxy_raw: &str) -> Vec<LocalProxyCandidate> {
    let mut targets: Vec<(u16, String)> = Vec::new();
    let mut seen: HashSet<u16> = HashSet::new();

    if let Some(port) = extract_loopback_port(remembered_proxy_raw) {
        if port > 0 && seen.insert(port) {
            let label = KNOWN_LOCAL_PROXY_PORTS
                .iter()
                .find(|(p, _)| *p == port)
                .map(|(_, l)| (*l).to_string())
                .unwrap_or_else(|| format!("系统曾记录端口 {port}"));
            targets.push((port, label));
        }
    }
    for &(port, label) in KNOWN_LOCAL_PROXY_PORTS {
        if seen.insert(port) {
            targets.push((port, label.to_string()));
        }
    }

    let timeout = Duration::from_millis(50);
    let mut found: Vec<LocalProxyCandidate> = std::thread::scope(|scope| {
        let handles: Vec<_> = targets
            .into_iter()
            .map(|(port, label)| {
                scope.spawn(move || {
                    let addr = SocketAddr::from(([127, 0, 0, 1], port));
                    if TcpStream::connect_timeout(&addr, timeout).is_ok() {
                        Some(LocalProxyCandidate {
                            url: format!("http://127.0.0.1:{port}"),
                            port,
                            label,
                        })
                    } else {
                        None
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });
    found.sort_by_key(|c| {
        KNOWN_LOCAL_PROXY_PORTS
            .iter()
            .position(|(p, _)| *p == c.port)
            .unwrap_or(usize::MAX)
    });
    found
}

pub fn inspect_proxy_diagnostics(proxy_arg: Option<&str>) -> ProxyDiagnostics {
    let settings = read_hkcu_internet_settings();
    let env_proxy_pair = read_env_proxy();
    let env_proxy = env_proxy_pair.as_ref().map(|(_, u)| u.clone());
    let effective = match resolve_effective_proxy(proxy_arg) {
        Ok(res) => res,
        Err(err) => ResolvedProxy {
            mode: "manual".into(),
            url: None,
            source: "manual".into(),
            detail: err,
        },
    };
    let local_candidates = probe_local_proxy_candidates(&settings.server);
    ProxyDiagnostics {
        effective,
        system_proxy_enabled: settings.enabled,
        system_proxy_raw: settings.server,
        pac_url: settings.pac_url,
        env_proxy,
        local_candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_proxy_urls_and_rejects_socks() {
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7897").unwrap(),
            "http://127.0.0.1:7897"
        );
        assert_eq!(
            normalize_proxy_url("http://127.0.0.1:7890/").unwrap(),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            normalize_proxy_url("https://proxy.example.com:8443").unwrap(),
            "https://proxy.example.com:8443"
        );
        assert_eq!(
            normalize_proxy_url("[::1]:7897").unwrap(),
            "http://[::1]:7897"
        );
        assert!(normalize_proxy_url("").is_err());
        assert!(normalize_proxy_url("socks5://127.0.0.1:10808").is_err());
        assert!(normalize_proxy_url("socks5h://127.0.0.1:7897").is_err());
        assert!(normalize_proxy_url("socks4://127.0.0.1:1080").is_err());
        assert!(normalize_proxy_url("ftp://127.0.0.1:21").is_err());
    }

    #[test]
    fn parses_windows_proxy_server_single_and_per_protocol() {
        assert_eq!(parse_windows_proxy_server("").unwrap(), None);
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7897").unwrap(),
            Some("http://127.0.0.1:7897".into())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892")
                .unwrap(),
            Some("http://127.0.0.1:7891".into())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:10809;socks=127.0.0.1:10808").unwrap(),
            Some("http://127.0.0.1:10809".into())
        );
        assert!(parse_windows_proxy_server("socks=127.0.0.1:10808").is_err());
    }

    #[test]
    fn parses_winhttp_pac_proxy_lists() {
        assert_eq!(parse_winhttp_proxy_list("DIRECT"), None);
        assert_eq!(parse_winhttp_proxy_list("SOCKS 127.0.0.1:1080; DIRECT"), None);
        assert_eq!(
            parse_winhttp_proxy_list("PROXY 127.0.0.1:7897; DIRECT"),
            Some("http://127.0.0.1:7897".into())
        );
        assert_eq!(
            parse_winhttp_proxy_list("SOCKS5 127.0.0.1:1080; HTTPS proxy.corp.local:8080; DIRECT"),
            Some("https://proxy.corp.local:8080".into())
        );
        assert_eq!(
            parse_winhttp_proxy_list("https\tproxy.corp.local:8443"),
            Some("https://proxy.corp.local:8443".into())
        );
    }

    #[test]
    fn resolves_direct_manual_and_auto_modes() {
        let direct = resolve_effective_proxy(Some("direct")).unwrap();
        assert_eq!(direct.mode, "direct");
        assert_eq!(direct.url, None);
        assert_eq!(direct.source, "direct");

        let manual = resolve_effective_proxy(Some("127.0.0.1:7897")).unwrap();
        assert_eq!(manual.mode, "manual");
        assert_eq!(manual.url.as_deref(), Some("http://127.0.0.1:7897"));
        assert_eq!(manual.source, "manual");

        let sys_on = InternetSettingsProxy {
            enabled: true,
            server: "127.0.0.1:7897".into(),
            pac_url: "http://127.0.0.1/pac".into(),
        };
        let r_sys = resolve_auto_from_sources(&sys_on, Some(("HTTPS_PROXY".into(), "http://127.0.0.1:8888".into())), |_| Some("http://127.0.0.1:9999".into()));
        assert_eq!(r_sys.source, "windows_system");
        assert_eq!(r_sys.url.as_deref(), Some("http://127.0.0.1:7897"));

        let pac_only = InternetSettingsProxy {
            enabled: false,
            server: "127.0.0.1:7897".into(),
            pac_url: "http://127.0.0.1/pac".into(),
        };
        let r_pac = resolve_auto_from_sources(&pac_only, Some(("HTTPS_PROXY".into(), "http://127.0.0.1:8888".into())), |_| Some("http://127.0.0.1:9999".into()));
        assert_eq!(r_pac.source, "windows_pac");
        assert_eq!(r_pac.url.as_deref(), Some("http://127.0.0.1:9999"));

        let env_only = InternetSettingsProxy::default();
        let r_env = resolve_auto_from_sources(&env_only, Some(("HTTPS_PROXY".into(), "http://127.0.0.1:8888".into())), |_| None);
        assert_eq!(r_env.source, "env");
        assert_eq!(r_env.url.as_deref(), Some("http://127.0.0.1:8888"));

        let none_set = InternetSettingsProxy::default();
        let r_none = resolve_auto_from_sources(&none_set, None, |_| None);
        assert_eq!(r_none.mode, "auto");
        assert_eq!(r_none.source, "direct");
        assert_eq!(r_none.url, None);
    }

    #[test]
    #[cfg(windows)]
    fn inspects_live_windows_proxy_diagnostics_cleanly() {
        let diag = inspect_proxy_diagnostics(Some("auto"));
        assert_eq!(diag.effective.mode, "auto");
        assert!(!diag.effective.detail.is_empty());
        let direct = inspect_proxy_diagnostics(Some("direct"));
        assert_eq!(direct.effective.mode, "direct");
        assert!(direct.effective.url.is_none());
    }
}
