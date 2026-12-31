use crate::tools::silent_command;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// Generates a valid 1,150-byte 16x16 32bpp RGBA fully transparent Windows ICO file.
/// Used for `removeShortcutArrow` (`%SystemRoot%\Blank.ico`) without relying on AutoIt3 hex blobs.
pub fn build_transparent_ico_16x16() -> Vec<u8> {
    let mut ico = Vec::with_capacity(1150);
    // ICONDIR (6 bytes): reserved=0, type=1 (icon), count=1
    ico.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x01, 0x00]);
    // ICONDIRENTRY (16 bytes): 16x16, 0 colors, reserved=0, planes=1, bpp=32, bytesInRes=1128, offset=22
    ico.extend_from_slice(&[16, 16, 0, 0, 0x01, 0x00, 32, 0x00]);
    ico.extend_from_slice(&(1128u32).to_le_bytes());
    ico.extend_from_slice(&(22u32).to_le_bytes());
    // BITMAPINFOHEADER (40 bytes): size=40, width=16, height=32 (XOR+AND), planes=1, bpp=32, rest=0
    ico.extend_from_slice(&(40u32).to_le_bytes());
    ico.extend_from_slice(&(16i32).to_le_bytes());
    ico.extend_from_slice(&(32i32).to_le_bytes());
    ico.extend_from_slice(&(1u16).to_le_bytes());
    ico.extend_from_slice(&(32u16).to_le_bytes());
    ico.extend_from_slice(&[0u8; 24]);
    // XOR pixel mask: 16x16x4 = 1024 zeroed RGBA bytes (alpha=0 => fully transparent)
    ico.resize(ico.len() + 1024, 0x00);
    // AND mask: 16 rows x 4-byte padded row = 64 bytes of 0xFF (fully transparent)
    ico.resize(ico.len() + 64, 0xFF);
    ico
}

#[derive(Debug, Clone, Default)]
pub struct OfflineWindowsVersion {
    pub display_version: String,
    pub current_build: String,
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
    let ver = OfflineWindowsVersion {
        display_version: read_hklm_reg_sz(&cv_sub, "DisplayVersion").unwrap_or_default(),
        current_build: read_hklm_reg_sz(&cv_sub, "CurrentBuild").unwrap_or_default(),
    };
    guard.unload()?;
    Ok(ver)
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
        assert_eq!(ico.len(), 1150);
        // ICONDIR header: reserved=0, type=1, count=1
        assert_eq!(&ico[0..6], &[0x00, 0x00, 0x01, 0x00, 0x01, 0x00]);
        // ICONDIRENTRY: 16x16, 32bpp, bytesInRes=1128, offset=22
        assert_eq!(ico[6], 16);
        assert_eq!(ico[7], 16);
        assert_eq!(u16::from_le_bytes([ico[12], ico[13]]), 32);
        assert_eq!(u32::from_le_bytes([ico[14], ico[15], ico[16], ico[17]]), 1128);
        assert_eq!(u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]), 22);
        // BITMAPINFOHEADER: biSize=40, width=16, height=32, planes=1, bpp=32
        assert_eq!(u32::from_le_bytes([ico[22], ico[23], ico[24], ico[25]]), 40);
        assert_eq!(i32::from_le_bytes([ico[26], ico[27], ico[28], ico[29]]), 16);
        assert_eq!(i32::from_le_bytes([ico[30], ico[31], ico[32], ico[33]]), 32);
        assert_eq!(u16::from_le_bytes([ico[34], ico[35]]), 1);
        assert_eq!(u16::from_le_bytes([ico[36], ico[37]]), 32);
        // XOR mask: 1024 zeroed RGBA bytes; AND mask: 64 0xFF bytes
        assert!(ico[62..1086].iter().all(|&b| b == 0x00));
        assert!(ico[1086..1150].iter().all(|&b| b == 0xFF));
    }
}
