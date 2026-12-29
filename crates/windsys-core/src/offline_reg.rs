use crate::template::{get_bool, get_str};
use crate::tools::silent_command;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

pub const WTDR_TAKEOVER_CMDLINE: &str = r"..\..\Windsys_Setup\WTDR\WindsysTakeover.exe";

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
        let out = silent_command("reg.exe")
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
            match silent_command("reg.exe")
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
    let out = silent_command("reg.exe")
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

pub fn remove_offline_reg_value(key_path: &str, name: &str) {
    let _ = silent_command("reg.exe")
        .args(["delete", key_path, "/v", name, "/f"])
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
        if rc != ERROR_SUCCESS || buf_bytes == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
        {
            RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (buf_bytes as usize + 1) / 2];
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

pub fn get_offline_windows_display_version(mount_path: &Path) -> Result<OfflineWindowsVersion, String> {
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

pub fn get_eea_geo_info(country_code: &str) -> (u32, &'static str) {
    match country_code.trim().to_ascii_uppercase().as_str() {
        "DE" => (94, "DE"),
        "FR" => (84, "FR"),
        _ => (68, "IE"),
    }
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

pub fn apply_offline_registry_tweaks(
    mount_path: &Path,
    profile: &Value,
    detected_display_version: &str,
) -> Result<(), String> {
    let pid = std::process::id();
    let sys_hive = mount_path.join(r"Windows\System32\config\SYSTEM");
    let sw_hive = mount_path.join(r"Windows\System32\config\SOFTWARE");
    let ntuser_hive = mount_path.join(r"Users\Default\NTUSER.DAT");

    // 1. SYSTEM Hive
    {
        let guard = OfflineHiveGuard::load(&sys_hive, &format!("WF_SYS_{pid}"))?;
        let rk = guard.reg_key();

        if get_bool(profile, &["deployUi", "wtdrTakeover"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Setup"),
                "CmdLine",
                "REG_SZ",
                WTDR_TAKEOVER_CMDLINE,
            )?;
        }
        if get_bool(profile, &["bypass", "preventBitLockerAutoEncrypt"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\ControlSet001\Control\BitLocker"),
                "PreventDeviceEncryption",
                "REG_DWORD",
                "1",
            )?;
        }
        if get_bool(profile, &["bypass", "hardwareChecks"], false) {
            let lab_key = format!(r"{rk}\Setup\LabConfig");
            for name in [
                "BypassTPMCheck",
                "BypassSecureBootCheck",
                "BypassRAMCheck",
                "BypassCPUCheck",
                "BypassStorageCheck",
            ] {
                set_offline_reg_value(&lab_key, name, "REG_DWORD", "1")?;
            }
            set_offline_reg_value(
                &format!(r"{rk}\Setup\MoSetup"),
                "AllowUpgradesWithUnsupportedTPMOrCPU",
                "REG_DWORD",
                "1",
            )?;
        }
        if get_str(profile, &["securityAndTweaks", "firewall"]) == "disabled_profiles" {
            // Keep mpssvc running; only disable firewall profiles
            for prof in ["DomainProfile", "StandardProfile", "PublicProfile"] {
                set_offline_reg_value(
                    &format!(r"{rk}\ControlSet001\Services\SharedAccess\Parameters\FirewallPolicy\{prof}"),
                    "EnableFirewall",
                    "REG_DWORD",
                    "0",
                )?;
            }
        }
        guard.unload()?;
    }

    // 2. SOFTWARE Hive
    {
        let guard = OfflineHiveGuard::load(&sw_hive, &format!("WF_SW_{pid}"))?;
        let rk = guard.reg_key();

        if get_bool(profile, &["bypass", "oobeBypassNro"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\OOBE"),
                "BypassNRO",
                "REG_DWORD",
                "1",
            )?;
        }

        let sudo_val = match get_str(profile, &["features", "builtinSudoMode"]) {
            "off" => Some("0"),
            "newWindow" => Some("1"),
            "disableInput" => Some("2"),
            "inline" => Some("3"),
            _ => None,
        };
        if let Some(sv) = sudo_val {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Sudo"),
                "Enabled",
                "REG_DWORD",
                sv,
            )?;
        }

        // EEA / EU DMA Region (pure registry, NEVER modifies IntegratedServicesRegionPolicySet.json)
        if get_bool(profile, &["eeaRegion", "enabled"], false) {
            let (nation, _) = get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]));
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"),
                "DeviceRegion",
                "REG_DWORD",
                &nation.to_string(),
            )?;
        }

        let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
        if get_str(st, &["defender"]) == "disabled" {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender"),
                "DisableAntiSpyware",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender\Real-Time Protection"),
                "DisableRealtimeMonitoring",
                "REG_DWORD",
                "1",
            )?;
        } else {
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender"),
                "DisableAntiSpyware",
            );
        }

        if get_str(st, &["smartScreen"]) == "disabled" {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\System"),
                "EnableSmartScreen",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer"),
                "SmartScreenEnabled",
                "REG_SZ",
                "Off",
            )?;
        }

        if get_bool(st, &["filterAdminToken"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\System"),
                "FilterAdministratorToken",
                "REG_DWORD",
                "1",
            )?;
        }
        if get_bool(st, &["disableCopilot"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsCopilot"),
                "TurnOffWindowsCopilot",
                "REG_DWORD",
                "1",
            )?;
        }
        if get_bool(st, &["disableRecall"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsAI"),
                "DisableAIDataAnalysis",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsAI"),
                "AllowRecallEnablement",
                "REG_DWORD",
                "0",
            )?;
        }
        if get_bool(st, &["disableWidgetsPolicy"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Dsh"),
                "AllowNewsAndInterests",
                "REG_DWORD",
                "0",
            )?;
        }
        if get_bool(st, &["disablePrivacyExperience"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\OOBE"),
                "DisablePrivacyExperience",
                "REG_DWORD",
                "1",
            )?;
        }
        if get_bool(st, &["disablePersonalDataExportNotice"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\DataCollection"),
                "PersonalDataExportedNoticeShown",
                "REG_DWORD",
                "1",
            )?;
        }

        if get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false) {
            let trv_prof = get_str(profile, &["likeLtsc", "targetReleaseVersion"]);
            let trv = if trv_prof.trim().is_empty() {
                detected_display_version
            } else {
                trv_prof
            };
            if !trv.trim().is_empty() {
                let wu = format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate");
                set_offline_reg_value(&wu, "TargetReleaseVersion", "REG_DWORD", "1")?;
                set_offline_reg_value(&wu, "ProductVersion", "REG_SZ", "Windows 11")?;
                set_offline_reg_value(&wu, "TargetReleaseVersionInfo", "REG_SZ", trv)?;
            }
        }
        guard.unload()?;
    }

    // 3. Default User NTUSER.DAT Hive
    if ntuser_hive.is_file() {
        let guard = OfflineHiveGuard::load(&ntuser_hive, &format!("WF_DEFUSER_{pid}"))?;
        let rk = guard.reg_key();

        if get_bool(
            profile,
            &["securityAndTweaks", "disableOneDriveAutoInstall"],
            false,
        ) {
            remove_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Run"),
                "OneDriveSetup",
            );
        }
        if get_bool(profile, &["securityAndTweaks", "showFileExt"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "HideFileExt",
                "REG_DWORD",
                "0",
            )?;
        }
        if get_bool(
            profile,
            &["securityAndTweaks", "disablePersonalDataExportNotice"],
            false,
        ) {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Privacy"),
                "TailoredExperiencesWithDiagnosticDataEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if get_bool(profile, &["eeaRegion", "enabled"], false)
            && get_bool(profile, &["eeaRegion", "syncUserGeo"], false)
        {
            let (nation, name) = get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]));
            let geo_key = format!(r"{rk}\Control Panel\International\Geo");
            set_offline_reg_value(&geo_key, "Nation", "REG_SZ", &nation.to_string())?;
            set_offline_reg_value(&geo_key, "Name", "REG_SZ", name)?;
        }
        guard.unload()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_eea_geo_codes_and_ignores_missing_reg_value() {
        assert_eq!(get_eea_geo_info("IE"), (68, "IE"));
        assert_eq!(get_eea_geo_info("de"), (94, "DE"));
        assert_eq!(get_eea_geo_info("fr"), (84, "FR"));
        assert_eq!(get_eea_geo_info("XX"), (68, "IE"));
        remove_offline_reg_value(r"HKCU\Software\__WindsysNonExistent__", "NoSuchValue");
    }

    #[test]
    fn validates_wtdr_takeover_cmdline() {
        assert_eq!(
            WTDR_TAKEOVER_CMDLINE,
            r"..\..\Windsys_Setup\WTDR\WindsysTakeover.exe"
        );
        let lower = WTDR_TAKEOVER_CMDLINE.to_ascii_lowercase();
        assert!(!lower.contains(".vbs"));
        assert!(!lower.contains("cmd.exe"));
    }
}
