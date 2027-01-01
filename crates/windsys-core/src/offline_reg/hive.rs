use crate::tools::silent_command;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// Generates a valid 1,350-byte multi-size (16x16, 32x32, 48x48) 1bpp indexed transparent Windows ICO.
/// Avoids the Win11 26H2 opaque-black-square bug triggered by 32bpp all-zero-alpha ICOs in `Shell Icons\29`.
pub fn build_transparent_ico_16x16() -> Vec<u8> {
    let specs: &[(u8, u32, usize, u32)] = &[
        // (size, bytes_in_res, row_bytes_per_mask, data_offset)
        // Each image: 40B BITMAPINFOHEADER + 8B 2-color BGRA palette + XOR (all 0x00) + AND (all 0xFF)
        (16, 176, 4, 54),
        (32, 304, 4, 230),
        (48, 816, 8, 534),
    ];
    let mut ico = Vec::with_capacity(1350);
    // ICONDIR (6 bytes): reserved=0, type=1 (icon), count=3
    ico.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x03, 0x00]);
    for &(sz, bytes_in_res, _stride, offset) in specs {
        // ICONDIRENTRY (16 bytes): width, height, 2 colors, reserved=0, planes=1, bpp=1, bytesInRes, offset
        ico.extend_from_slice(&[sz, sz, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00]);
        ico.extend_from_slice(&bytes_in_res.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
    }
    for &(sz, _bytes_in_res, stride, _offset) in specs {
        let mask_len = stride * (sz as usize);
        // BITMAPINFOHEADER (40 bytes): biSize=40, width=sz, height=2*sz (XOR+AND), planes=1, bpp=1
        ico.extend_from_slice(&(40u32).to_le_bytes());
        ico.extend_from_slice(&(sz as i32).to_le_bytes());
        ico.extend_from_slice(&((sz as i32) * 2).to_le_bytes());
        ico.extend_from_slice(&(1u16).to_le_bytes());
        ico.extend_from_slice(&(1u16).to_le_bytes());
        ico.extend_from_slice(&[0u8; 16]); // compression=0, sizeImage=0, pelsPerMeter=0
        ico.extend_from_slice(&(2u32).to_le_bytes()); // biClrUsed=2
        ico.extend_from_slice(&[0u8; 4]); // biClrImportant=0
        // 2-color BGRA palette: index 0 = black (0,0,0,0), index 1 = white (255,255,255,0)
        ico.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x00]);
        // XOR mask: all 0x00; AND mask: all 0xFF (fully transparent)
        ico.resize(ico.len() + mask_len, 0x00);
        ico.resize(ico.len() + mask_len, 0xFF);
    }
    ico
}

#[derive(Debug, Clone, Default)]
pub struct OfflineWindowsVersion {
    pub display_version: String,
    pub current_build: String,
}

pub fn parse_windows_build_number(raw: &str) -> Option<u32> {
    let head = raw.trim().split('.').next()?.trim();
    if head.is_empty() {
        return None;
    }
    head.parse::<u32>().ok().filter(|&n| n >= 10240)
}

pub fn is_win10_build(build: u32) -> bool {
    (10240..22000).contains(&build)
}

pub struct OfflineHiveGuard {
    reg_mount_key: String,
    loaded: bool,
}

impl OfflineHiveGuard {
    pub fn load(hive_path: &Path, mount_name: &str) -> Result<Self, String> {
        if !hive_path.is_file() {
            return Err(format!(
                "Offline registry hive not found: {}",
                hive_path.display()
            ));
        }
        let reg_mount_key = format!(r"HKLM\{mount_name}");
        let out = silent_command(crate::tools::system32_exe("reg.exe"))
            .args(["load", &reg_mount_key])
            .arg(hive_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Failed spawning reg.exe load: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "Failed to load offline hive '{}' into '{}' (exit {:?}): {}",
                hive_path.display(),
                reg_mount_key,
                out.status.code(),
                crate::encoding::decode_text_auto(&out.stderr).trim()
            ));
        }
        Ok(Self {
            reg_mount_key,
            loaded: true,
        })
    }

    pub fn reg_key(&self) -> &str {
        &self.reg_mount_key
    }

    pub fn mount_name(&self) -> &str {
        self.reg_mount_key
            .strip_prefix(r"HKLM\")
            .unwrap_or(&self.reg_mount_key)
    }

    fn unload_inner(&mut self, max_attempts: usize) -> Result<(), String> {
        if !self.loaded {
            return Ok(());
        }
        let delays_ms = [300u64, 500, 800, 1000, 1500];
        let mut last_err = String::new();
        for attempt in 1..=max_attempts {
            match silent_command(crate::tools::system32_exe("reg.exe"))
                .args(["unload", &self.reg_mount_key])
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
            {
                Ok(out) if out.status.success() => {
                    self.loaded = false;
                    return Ok(());
                }
                Ok(out) => {
                    if !hklm_subkey_exists(self.mount_name()) {
                        self.loaded = false;
                        return Ok(());
                    }
                    last_err = crate::encoding::decode_text_auto(&out.stderr)
                        .trim()
                        .to_string();
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
            if attempt < max_attempts {
                let d = delays_ms[(attempt - 1).min(delays_ms.len() - 1)];
                std::thread::sleep(Duration::from_millis(d));
            }
        }
        self.loaded = false;
        Err(format!(
            "无法卸载离线注册表配置单元 '{}'（已重试 {max_attempts} 次）: {last_err}。请检查是否有杀毒软件或注册表编辑器占用了该挂载键。",
            self.reg_mount_key
        ))
    }

    pub fn unload(mut self) -> Result<(), String> {
        self.unload_inner(12)
    }
}

impl Drop for OfflineHiveGuard {
    fn drop(&mut self) {
        if let Err(err) = self.unload_inner(5) {
            eprintln!("WARN: {err}");
        }
    }
}

#[cfg(windows)]
fn hklm_subkey_exists(subkey: &str) -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let sub_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) == ERROR_SUCCESS
        {
            RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

#[cfg(not(windows))]
fn hklm_subkey_exists(_subkey: &str) -> bool {
    false
}

pub fn set_offline_reg_value(
    key_path: &str,
    name: &str,
    reg_type: &str,
    value: &str,
) -> Result<(), String> {
    let out = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["add", key_path, "/v", name, "/t", reg_type, "/d", value, "/f"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed spawning reg.exe add: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "reg add failed for {key_path}\\{name} (exit {:?}): {}",
            out.status.code(),
            crate::encoding::decode_text_auto(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn has_word_token(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let end = abs + nb.len();
        let left_ok = abs == 0 || !hb[abs - 1].is_ascii_alphanumeric();
        let right_ok = end == hb.len() || !hb[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn is_access_denied_reg_err(err: &str) -> bool {
    let lower = err.to_lowercase();
    const PATTERNS: &[&str] = &[
        "access is denied",
        "access denied",
        "error 5",
        "error: 5",
        "zugriff verweigert",
        "accès refusé",
        "acceso denegado",
        "отказано в доступе",
        "拒绝访问",
        "存取被拒",
        "アクセスが拒否",
        "액세스가 거부",
    ];
    PATTERNS.iter().any(|p| {
        if *p == "error 5" || *p == "error: 5" {
            has_word_token(&lower, p)
        } else {
            lower.contains(p)
        }
    }) || has_word_token(&lower, "0x5")
}

pub fn set_offline_reg_value_soft_with_log(
    key_path: &str,
    name: &str,
    reg_type: &str,
    value: &str,
    mount_name: &str,
    note: &str,
    on_log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    match set_offline_reg_value(key_path, name, reg_type, value) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = mount_name;
            if is_access_denied_reg_err(&err) {
                on_log(&format!(
                    "  INFO: Host UCPD blocked offline write to {name} ({note}); online policy/fallback will handle it."
                ));
                Ok(())
            } else {
                Err(err)
            }
        }
    }
}

pub fn set_offline_reg_value_soft(
    key_path: &str,
    name: &str,
    reg_type: &str,
    value: &str,
    mount_name: &str,
    note: &str,
) -> Result<(), String> {
    set_offline_reg_value_soft_with_log(
        key_path,
        name,
        reg_type,
        value,
        mount_name,
        note,
        &mut |msg| println!("{msg}"),
    )
}

pub fn set_offline_reg_default_value(
    key_path: &str,
    reg_type: &str,
    value: &str,
) -> Result<(), String> {
    let out = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["add", key_path, "/ve", "/t", reg_type, "/d", value, "/f"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed spawning reg.exe add /ve: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "reg add /ve failed for {key_path} (exit {:?}): {}",
            out.status.code(),
            crate::encoding::decode_text_auto(&out.stderr).trim()
        ));
    }
    Ok(())
}

pub fn resolve_offline_control_set(mount_name: &str) -> String {
    let sel_key = format!(r"{mount_name}\Select");
    match read_hklm_reg_dword(&sel_key, "Default") {
        Some(n) if n > 0 => format!("ControlSet{n:03}"),
        _ => "ControlSet001".to_string(),
    }
}

pub fn remove_offline_reg_value(key_path: &str, name: &str) {
    let _ = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["delete", key_path, "/v", name, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn remove_offline_reg_key(key_path: &str) {
    let _ = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["delete", key_path, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
pub fn read_hklm_reg_sz(subkey: &str, value_name: &str) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_EXPAND_SZ, REG_SZ,
    };

    let sub_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return None;
        }
        let mut reg_type = 0u32;
        let mut buf_bytes = 0u32;
        let rc = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut buf_bytes,
        );
        if rc != ERROR_SUCCESS || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
            RegCloseKey(hkey);
            return None;
        }
        if buf_bytes == 0 {
            RegCloseKey(hkey);
            return Some(String::new());
        }
        let mut buf = vec![0u16; (buf_bytes as usize).div_ceil(2)];
        let rc2 = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr().cast(),
            &mut buf_bytes,
        );
        RegCloseKey(hkey);
        if rc2 != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

#[cfg(windows)]
pub fn read_hklm_reg_dword(subkey: &str, value_name: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_DWORD,
    };

    let sub_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return None;
        }
        let mut reg_type = 0u32;
        let mut val = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            (&mut val as *mut u32).cast(),
            &mut size,
        );
        RegCloseKey(hkey);
        if rc == ERROR_SUCCESS && reg_type == REG_DWORD {
            Some(val)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn read_hklm_reg_sz(_subkey: &str, _value_name: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn read_hklm_reg_dword(_subkey: &str, _value_name: &str) -> Option<u32> {
    None
}

pub fn get_offline_windows_display_version(
    mount_path: &Path,
) -> Result<OfflineWindowsVersion, String> {
    let sw_hive = mount_path.join(r"Windows\System32\config\SOFTWARE");
    let mount_name = format!("WF_READVER_{}", std::process::id());
    let guard = OfflineHiveGuard::load(&sw_hive, &mount_name)?;
    let cv_sub = format!(r"{}\Microsoft\Windows NT\CurrentVersion", guard.mount_name());
    let cur_build = read_hklm_reg_sz(&cv_sub, "CurrentBuildNumber")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_hklm_reg_sz(&cv_sub, "CurrentBuild"))
        .unwrap_or_default();
    let ver = OfflineWindowsVersion {
        display_version: read_hklm_reg_sz(&cv_sub, "DisplayVersion").unwrap_or_default(),
        current_build: cur_build,
    };
    guard.unload()?;
    Ok(ver)
}

pub fn read_offline_windows_build_number(mount_path: &Path) -> u32 {
    let sw_hive = mount_path.join(r"Windows\System32\config\SOFTWARE");
    let mount_name = format!("WF_READBLD_{}", std::process::id());
    let Ok(guard) = OfflineHiveGuard::load(&sw_hive, &mount_name) else {
        return 22000;
    };
    let cv_sub = format!(r"{}\Microsoft\Windows NT\CurrentVersion", guard.mount_name());
    let parsed = read_hklm_reg_sz(&cv_sub, "CurrentBuildNumber")
        .and_then(|s| parse_windows_build_number(&s))
        .or_else(|| {
            read_hklm_reg_sz(&cv_sub, "CurrentBuild").and_then(|s| parse_windows_build_number(&s))
        })
        .unwrap_or(22000);
    let _ = guard.unload();
    parsed
}

pub fn apply_boot_wim_labconfig(boot_mount_path: &Path) -> Result<bool, String> {
    let sys_hive = boot_mount_path.join(r"Windows\System32\config\SYSTEM");
    if !sys_hive.is_file() {
        return Ok(false);
    }
    let guard = OfflineHiveGuard::load(&sys_hive, &format!("WF_BOOTSYS_{}", std::process::id()))?;
    let lab_key = format!(r"{}\Setup\LabConfig", guard.reg_key());
    for name in [
        "BypassTPMCheck",
        "BypassSecureBootCheck",
        "BypassRAMCheck",
        "BypassCPUCheck",
        "BypassStorageCheck",
    ] {
        set_offline_reg_value(&lab_key, name, "REG_DWORD", "1")?;
    }
    guard.unload()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_build_numbers_and_detects_win10() {
        assert_eq!(parse_windows_build_number("19045"), Some(19045));
        assert_eq!(parse_windows_build_number("19045.7943"), Some(19045));
        assert_eq!(parse_windows_build_number(" 26300.10253 "), Some(26300));
        assert_eq!(parse_windows_build_number(""), None);
        assert_eq!(parse_windows_build_number("abc"), None);
        assert!(is_win10_build(19045));
        assert!(is_win10_build(10240));
        assert!(!is_win10_build(22000));
        assert!(!is_win10_build(26300));
    }

    #[test]
    fn detects_ucpd_access_denied_errors() {
        assert!(is_access_denied_reg_err("ERROR: Access is denied."));
        assert!(is_access_denied_reg_err("reg add failed (exit Some(1)): access denied"));
        assert!(is_access_denied_reg_err("Win32 error 5"));
        assert!(is_access_denied_reg_err("HRESULT 0x5"));
        assert!(is_access_denied_reg_err("错误: 拒绝访问。"));
        assert!(is_access_denied_reg_err("錯誤: 存取被拒。"));
        assert!(is_access_denied_reg_err("エラー: アクセスが拒否されました。"));
        assert!(!is_access_denied_reg_err("ERROR: Invalid syntax."));
        assert!(!is_access_denied_reg_err("reg add failed (exit Some(1)): ERROR: The system was unable to find the specified registry key or value."));
        assert!(!is_access_denied_reg_err("ERROR: 0x57 invalid parameter"));
        assert!(!is_access_denied_reg_err("Win32 error 50"));
    }

    #[test]
    fn builds_valid_transparent_16x16_ico() {
        let ico = build_transparent_ico_16x16();
        assert_eq!(ico.len(), 1350);
        // ICONDIR header: reserved=0, type=1, count=3
        assert_eq!(&ico[0..6], &[0x00, 0x00, 0x01, 0x00, 0x03, 0x00]);
        let expected: &[(usize, u8, u32, u32, usize)] = &[
            (6, 16, 176, 54, 64),
            (22, 32, 304, 230, 128),
            (38, 48, 816, 534, 384),
        ];
        for &(entry_off, sz, bytes_in_res, data_off, mask_len) in expected {
            assert_eq!(ico[entry_off], sz);
            assert_eq!(ico[entry_off + 1], sz);
            assert_eq!(ico[entry_off + 2], 2);
            assert_eq!(u16::from_le_bytes([ico[entry_off + 6], ico[entry_off + 7]]), 1);
            assert_eq!(
                u32::from_le_bytes([
                    ico[entry_off + 8],
                    ico[entry_off + 9],
                    ico[entry_off + 10],
                    ico[entry_off + 11]
                ]),
                bytes_in_res
            );
            assert_eq!(
                u32::from_le_bytes([
                    ico[entry_off + 12],
                    ico[entry_off + 13],
                    ico[entry_off + 14],
                    ico[entry_off + 15]
                ]),
                data_off
            );
            let o = data_off as usize;
            assert_eq!(u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]), 40);
            assert_eq!(
                i32::from_le_bytes([ico[o + 4], ico[o + 5], ico[o + 6], ico[o + 7]]),
                sz as i32
            );
            assert_eq!(
                i32::from_le_bytes([ico[o + 8], ico[o + 9], ico[o + 10], ico[o + 11]]),
                (sz as i32) * 2
            );
            assert_eq!(u16::from_le_bytes([ico[o + 12], ico[o + 13]]), 1);
            assert_eq!(u16::from_le_bytes([ico[o + 14], ico[o + 15]]), 1);
            assert_eq!(
                &ico[o + 40..o + 48],
                &[0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x00]
            );
            assert!(ico[o + 48..o + 48 + mask_len].iter().all(|&b| b == 0x00));
            assert!(ico[o + 48 + mask_len..o + 48 + mask_len * 2]
                .iter()
                .all(|&b| b == 0xFF));
        }
    }
}
