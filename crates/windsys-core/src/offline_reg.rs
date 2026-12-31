pub use crate::schema::{get_eea_geo_info, EEA_COUNTRIES};
use crate::schema::{
    get_bool, get_str, resolve_tweak_bool, resolve_tweak_str, validate_target_release_version,
};
use crate::tools::silent_command;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

pub const WTDR_TAKEOVER_CMDLINE: &str = r"..\..\Windsys_Setup\WTDR\WindsysTakeover.exe";

pub const PHOTO_VIEWER_FILE_ASSOCS: &[&str] = &[
    ".bmp", ".dib", ".gif", ".jfif", ".jpe", ".jpeg", ".jpg", ".jxr", ".png", ".tif",
];

/// Generates a valid 1,150-byte 16x16 32bpp RGBA fully transparent Windows ICO file.
/// Used for `removeShortcutArrow` (`%SystemRoot%\Blank.ico`) without relying on AutoIt3 hex blobs.
pub fn build_transparent_ico_16x16() -> Vec<u8> {
    let mut ico = Vec::with_capacity(1150);
    // ICONDIR (6 bytes): reserved=0, type=1 (icon), count=1
    ico.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x01, 0x00]);
    // ICONDIRENTRY (16 bytes): 16x16, 0 colors, reserved=0, planes=1, bpp=32, bytesInRes=1128, offset=22
    ico.extend_from_slice(&[
        16, 16, 0, 0, 0x01, 0x00, 32, 0x00,
    ]);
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
    tweaks_catalog: &Value,
    detected_display_version: &str,
) -> Result<(), String> {
    apply_offline_registry_tweaks_with_log(
        mount_path,
        profile,
        tweaks_catalog,
        detected_display_version,
        &mut |msg| println!("{msg}"),
    )
}

pub fn apply_offline_registry_tweaks_with_log(
    mount_path: &Path,
    profile: &Value,
    tweaks_catalog: &Value,
    detected_display_version: &str,
    on_log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let pid = std::process::id();
    let sys_hive = mount_path.join(r"Windows\System32\config\SYSTEM");
    let sw_hive = mount_path.join(r"Windows\System32\config\SOFTWARE");
    let default_hive = mount_path.join(r"Windows\System32\config\DEFAULT");
    let ntuser_hive = mount_path.join(r"Users\Default\NTUSER.DAT");
    let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);

    let defender_mode = resolve_tweak_str(st, tweaks_catalog, "defender", "enabled");
    let firewall_mode = resolve_tweak_str(st, tweaks_catalog, "firewall", "disabled_profiles");
    let smart_screen_mode = resolve_tweak_str(st, tweaks_catalog, "smartScreen", "disabled");
    let taskbar_align = resolve_tweak_str(st, tweaks_catalog, "taskbarAlign", "default");
    let search_mode = resolve_tweak_str(st, tweaks_catalog, "taskbarSearchMode", "iconOnly");

    let disable_exec_risk = resolve_tweak_bool(st, tweaks_catalog, "disableExecuteRiskWarn", true);
    let disable_autorun = resolve_tweak_bool(st, tweaks_catalog, "disableAutoRun", true);
    let filter_admin_token = resolve_tweak_bool(st, tweaks_catalog, "filterAdminToken", true);
    let disable_copilot = resolve_tweak_bool(st, tweaks_catalog, "disableCopilot", true);
    let disable_recall = resolve_tweak_bool(st, tweaks_catalog, "disableRecall", true);
    let disable_widgets = resolve_tweak_bool(st, tweaks_catalog, "disableWidgetsPolicy", true);
    let disable_pde =
        resolve_tweak_bool(st, tweaks_catalog, "disablePersonalDataExportNotice", true);
    let disable_onedrive =
        resolve_tweak_bool(st, tweaks_catalog, "disableOneDriveAutoInstall", true);
    let disable_search_sug =
        resolve_tweak_bool(st, tweaks_catalog, "disableSearchBoxSuggestions", true);
    let disable_reserved_storage =
        resolve_tweak_bool(st, tweaks_catalog, "disableReservedStorage", false);
    let disable_startup_delay =
        resolve_tweak_bool(st, tweaks_catalog, "disableStartupDelay", true);
    let disable_wer = resolve_tweak_bool(st, tweaks_catalog, "disableWer", true);
    let disable_ads = resolve_tweak_bool(st, tweaks_catalog, "disableAdsAndTips", true);
    let disable_privacy_exp =
        resolve_tweak_bool(st, tweaks_catalog, "disablePrivacyExperience", true);
    let disable_siuf = resolve_tweak_bool(st, tweaks_catalog, "disableSiufFeedback", true);
    let show_file_ext = resolve_tweak_bool(st, tweaks_catalog, "showFileExt", true);
    let hide_recent = resolve_tweak_bool(st, tweaks_catalog, "hideQuickAccessRecent", true);
    let new_shortcut_no_suffix =
        resolve_tweak_bool(st, tweaks_catalog, "newShortcutNoSuffix", true);
    let classic_ctx_menu =
        resolve_tweak_bool(st, tweaks_catalog, "enableClassicContextMenu", false);
    let hq_wallpaper = resolve_tweak_bool(st, tweaks_catalog, "highQualityWallpaper", true);
    let disable_comm_ducking =
        resolve_tweak_bool(st, tweaks_catalog, "disableCommDucking", true);
    let numlock_on_login = resolve_tweak_bool(st, tweaks_catalog, "numLockOnLogin", true);
    let hide_task_view = resolve_tweak_bool(st, tweaks_catalog, "hideTaskView", false);
    let taskbar_combine = resolve_tweak_str(st, tweaks_catalog, "taskbarCombine", "default");
    let taskbar_end_task = resolve_tweak_bool(st, tweaks_catalog, "enableTaskbarEndTask", true);
    let disable_app_ai = resolve_tweak_bool(st, tweaks_catalog, "disableAppAiFeatures", false);
    let disable_phone_link =
        resolve_tweak_bool(st, tweaks_catalog, "disablePhoneLinkInStart", false);
    let disable_settings_home =
        resolve_tweak_bool(st, tweaks_catalog, "disableSettingsHomeAndAds", false);
    let eea_enabled = get_bool(profile, &["eeaRegion", "enabled"], false);
    let disable_lock_widgets =
        eea_enabled || resolve_tweak_bool(st, tweaks_catalog, "disableLockScreenWidgets", true);
    let disable_search_highlights =
        eea_enabled || resolve_tweak_bool(st, tweaks_catalog, "disableSearchHighlights", true);
    let disable_win_backup =
        eea_enabled || resolve_tweak_bool(st, tweaks_catalog, "disableWindowsBackup", false);
    let disable_scoobe =
        eea_enabled || resolve_tweak_bool(st, tweaks_catalog, "disableScoobe", true);
    let disable_start_acct_notif = eea_enabled
        || resolve_tweak_bool(st, tweaks_catalog, "disableStartAccountNotifications", true);
    let hide_explorer_cloud_rec = eea_enabled
        || resolve_tweak_bool(st, tweaks_catalog, "hideExplorerCloudRecommendations", true);
    let disable_game_dvr = resolve_tweak_bool(st, tweaks_catalog, "disableGameDvr", false);
    let disable_fast_startup = resolve_tweak_bool(st, tweaks_catalog, "disableFastStartup", false);
    let disable_s0_net =
        resolve_tweak_bool(st, tweaks_catalog, "disableModernStandbyNet", false);
    let enable_long_paths = resolve_tweak_bool(st, tweaks_catalog, "enableLongPaths", true);
    let disable_sticky_keys = resolve_tweak_bool(st, tweaks_catalog, "disableStickyKeys", true);
    let disable_mouse_accel =
        resolve_tweak_bool(st, tweaks_catalog, "disableMouseAcceleration", false);
    let hide_gallery = resolve_tweak_bool(st, tweaks_catalog, "hideExplorerGallery", false);
    let hide_dup_removable =
        resolve_tweak_bool(st, tweaks_catalog, "hideDuplicateRemovableDrives", true);
    let enable_clip_hist = resolve_tweak_bool(st, tweaks_catalog, "enableClipboardHistory", false);
    let disable_delivery_opt =
        resolve_tweak_bool(st, tweaks_catalog, "disableDeliveryOptimization", true);
    let exclude_driver_updates =
        resolve_tweak_bool(st, tweaks_catalog, "excludeDriverUpdates", false);
    let disable_telemetry = resolve_tweak_bool(st, tweaks_catalog, "disableTelemetry", true);
    let disable_remote_registry =
        resolve_tweak_bool(st, tweaks_catalog, "disableRemoteRegistry", true);
    let disable_bandwidth_limit =
        resolve_tweak_bool(st, tweaks_catalog, "disableBandwidthLimit", true);
    let open_explorer_this_pc =
        resolve_tweak_bool(st, tweaks_catalog, "openExplorerThisPC", true);
    let show_this_pc_icon = resolve_tweak_bool(st, tweaks_catalog, "showThisPCIcon", true);
    let show_user_folder_icon =
        resolve_tweak_bool(st, tweaks_catalog, "showUserFolderIcon", true);
    let remove_shortcut_arrow =
        resolve_tweak_bool(st, tweaks_catalog, "removeShortcutArrow", false);
    let hide_frequent = resolve_tweak_bool(st, tweaks_catalog, "hideQuickAccessFrequent", true);
    let disable_start_new_app_highlight =
        resolve_tweak_bool(st, tweaks_catalog, "disableStartMenuNewAppHighlight", true);
    let enable_photo_viewer = resolve_tweak_bool(st, tweaks_catalog, "enablePhotoViewer", false);
    let enable_developer_mode =
        resolve_tweak_bool(st, tweaks_catalog, "enableDeveloperMode", false);
    let disable_offline_files_menu =
        resolve_tweak_bool(st, tweaks_catalog, "disableOfflineFilesMenu", true);
    let disable_sharing_menu = resolve_tweak_bool(st, tweaks_catalog, "disableSharingMenu", true);
    let ms_pinyin_default_eng = resolve_tweak_bool(st, tweaks_catalog, "msPinyinDefaultEng", true);
    let ms_pinyin_auto_correction =
        resolve_tweak_bool(st, tweaks_catalog, "msPinyinAutoCorrection", true);
    let ms_pinyin_fuzzy_input = resolve_tweak_bool(st, tweaks_catalog, "msPinyinFuzzyInput", false);
    let hide_lang_bar_help = resolve_tweak_bool(st, tweaks_catalog, "hideLangBarHelp", true);
    let hide_lang_bar_to_taskbar =
        resolve_tweak_bool(st, tweaks_catalog, "hideLangBarToTaskbar", true);
    let wu_auto_install_minor = resolve_tweak_bool(st, tweaks_catalog, "wuAutoInstallMinor", true);
    let wu_no_auto_reboot_logged_on =
        resolve_tweak_bool(st, tweaks_catalog, "wuNoAutoRebootLoggedOn", true);
    let wu_skip_msrt = resolve_tweak_bool(st, tweaks_catalog, "wuSkipMsrt", true);
    let eea_sync_geo = get_bool(profile, &["eeaRegion", "syncUserGeo"], false);
    let (eea_nation, eea_name) = get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]));

    // 1. SYSTEM Hive
    {
        let guard = OfflineHiveGuard::load(&sys_hive, &format!("WF_SYS_{pid}"))?;
        let rk = guard.reg_key();
        let cs = resolve_offline_control_set(guard.mount_name());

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
                &format!(r"{rk}\{cs}\Control\BitLocker"),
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
        // Keep mpssvc running; only toggle firewall profiles
        let fw_val = if firewall_mode == "disabled_profiles" {
            Some("0")
        } else if firewall_mode == "enabled" {
            Some("1")
        } else {
            None
        };
        if let Some(fv) = fw_val {
            for prof in ["DomainProfile", "StandardProfile", "PublicProfile"] {
                set_offline_reg_value(
                    &format!(r"{rk}\{cs}\Services\SharedAccess\Parameters\FirewallPolicy\{prof}"),
                    "EnableFirewall",
                    "REG_DWORD",
                    fv,
                )?;
            }
        }
        if disable_fast_startup {
            set_offline_reg_value(
                &format!(r"{rk}\{cs}\Control\Session Manager\Power"),
                "HiberbootEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if enable_long_paths {
            set_offline_reg_value(
                &format!(r"{rk}\{cs}\Control\FileSystem"),
                "LongPathsEnabled",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_telemetry {
            set_offline_reg_value(
                &format!(r"{rk}\{cs}\Services\DiagTrack"),
                "Start",
                "REG_DWORD",
                "4",
            )?;
        }
        if disable_remote_registry {
            set_offline_reg_value(
                &format!(r"{rk}\{cs}\Control\SecurePipeServers\winreg"),
                "RemoteRegAccess",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\{cs}\Services\RemoteRegistry"),
                "Start",
                "REG_DWORD",
                "4",
            )?;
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

        let sudo_raw = get_str(profile, &["features", "builtinSudoMode"]).trim();
        let sudo_val = match sudo_raw.to_ascii_lowercase().as_str() {
            "off" => Some("0"),
            "newwindow" => Some("1"),
            "disableinput" => Some("2"),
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
        if eea_enabled {
            set_offline_reg_value_soft_with_log(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"),
                "DeviceRegion",
                "REG_DWORD",
                &eea_nation.to_string(),
                guard.mount_name(),
                "EEA DeviceRegion",
                on_log,
            )?;
        }

        if defender_mode == "disabled" {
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
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender Security Center\Notifications"),
                "DisableNotifications",
                "REG_DWORD",
                "1",
            )?;
        } else {
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender"),
                "DisableAntiSpyware",
            );
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender\Real-Time Protection"),
                "DisableRealtimeMonitoring",
            );
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows Defender Security Center\Notifications"),
                "DisableNotifications",
            );
        }

        if smart_screen_mode == "disabled" {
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
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Edge"),
                "SmartScreenEnabled",
                "REG_DWORD",
                "0",
            )?;
        } else if smart_screen_mode == "enabled" {
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\System"),
                "EnableSmartScreen",
            );
            remove_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Edge"),
                "SmartScreenEnabled",
            );
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer"),
                "SmartScreenEnabled",
                "REG_SZ",
                "Warn",
            )?;
        }

        if filter_admin_token {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\System"),
                "FilterAdministratorToken",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_copilot {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsCopilot"),
                "TurnOffWindowsCopilot",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_recall {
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
        if disable_widgets {
            set_offline_reg_value_soft_with_log(
                &format!(r"{rk}\Policies\Microsoft\Dsh"),
                "AllowNewsAndInterests",
                "REG_DWORD",
                "0",
                guard.mount_name(),
                "Widgets machine policy",
                on_log,
            )?;
        }
        if disable_lock_widgets {
            set_offline_reg_value_soft_with_log(
                &format!(r"{rk}\Policies\Microsoft\Dsh"),
                "DisableWidgetsOnLockScreen",
                "REG_DWORD",
                "1",
                guard.mount_name(),
                "Lock screen widgets policy",
                on_log,
            )?;
        }
        if disable_search_highlights {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Windows Search"),
                "EnableDynamicContentInWSB",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_win_backup {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\SettingSync"),
                "EnableWindowsBackup",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\WindowsBackupAndRestore\NodeValues"),
                "EnableWindowsRestore",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\OneDrive"),
                "KFMBlockOptIn",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_privacy_exp {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\OOBE"),
                "DisablePrivacyExperience",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_pde {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\DataCollection"),
                "PersonalDataExportedNoticeShown",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\OOBE"),
                "DisableVoice",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_reserved_storage {
            let rm_key = format!(r"{rk}\Microsoft\Windows\CurrentVersion\ReserveManager");
            set_offline_reg_value(&rm_key, "ShippedWithReserves", "REG_DWORD", "0")?;
            set_offline_reg_value(&rm_key, "PassedPolicy", "REG_DWORD", "0")?;
        }
        if disable_autorun {
            let pol_exp = format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\Explorer");
            set_offline_reg_value(&pol_exp, "NoDriveTypeAutoRun", "REG_DWORD", "255")?;
            set_offline_reg_value(&pol_exp, "NoAutorun", "REG_DWORD", "1")?;
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Explorer"),
                "NoAutoplayfornonVolume",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_search_sug {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Explorer"),
                "DisableSearchBoxSuggestions",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_startup_delay {
            let ser = format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Serialize");
            set_offline_reg_value(&ser, "StartupDelayInMSec", "REG_DWORD", "0")?;
            set_offline_reg_value(&ser, "WaitForIdleState", "REG_DWORD", "0")?;
        }
        if disable_wer {
            let wer_key = format!(r"{rk}\Policies\Microsoft\Windows\Windows Error Reporting");
            set_offline_reg_value(&wer_key, "Disabled", "REG_DWORD", "1")?;
            set_offline_reg_value(&wer_key, "LoggingDisabled", "REG_DWORD", "1")?;
        }
        if disable_telemetry {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\DataCollection"),
                "AllowTelemetry",
                "REG_DWORD",
                "0",
            )?;
            let dc_pol = format!(r"{rk}\Policies\Microsoft\Windows\DataCollection");
            set_offline_reg_value(&dc_pol, "AllowTelemetry", "REG_DWORD", "0")?;
            set_offline_reg_value(&dc_pol, "DoNotShowFeedbackNotifications", "REG_DWORD", "1")?;
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\CloudContent"),
                "DisableWindowsConsumerFeatures",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_bandwidth_limit {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Psched"),
                "NonBestEffortLimit",
                "REG_DWORD",
                "0",
            )?;
        }
        if show_this_pc_icon {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
                "{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
                "REG_DWORD",
                "0",
            )?;
        }
        if show_user_folder_icon {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
                "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
                "REG_DWORD",
                "0",
            )?;
        }
        if remove_shortcut_arrow {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons"),
                "29",
                "REG_EXPAND_SZ",
                r"%SystemRoot%\Blank.ico,0",
            )?;
        }
        if disable_start_new_app_highlight {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Explorer"),
                "HideRecentlyAddedApps",
                "REG_DWORD",
                "1",
            )?;
        }
        if enable_photo_viewer {
            let assoc_key =
                format!(r"{rk}\Microsoft\Windows Photo Viewer\Capabilities\FileAssociations");
            for ext in PHOTO_VIEWER_FILE_ASSOCS {
                set_offline_reg_value(&assoc_key, ext, "REG_SZ", "PhotoViewer.FileAssoc.Tiff")?;
            }
        }
        if enable_developer_mode {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\AppModelUnlock"),
                "AllowDevelopmentWithoutDevLicense",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_offline_files_menu {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"),
                "{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}",
                "REG_SZ",
                "",
            )?;
        }
        if disable_sharing_menu {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"),
                "{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}",
                "REG_SZ",
                "",
            )?;
        }
        if wu_auto_install_minor {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate\AU"),
                "AutoInstallMinorUpdates",
                "REG_DWORD",
                "1",
            )?;
        }
        if wu_no_auto_reboot_logged_on {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate\AU"),
                "NoAutoRebootWithLoggedOnUsers",
                "REG_DWORD",
                "1",
            )?;
        }
        if wu_skip_msrt {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\MRT"),
                "DontOfferThroughWUAU",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_siuf {
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Siuf\Rules"),
                "NumberOfSIUFInPeriod",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_app_ai {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\WindowsNotepad"),
                "DisableAIFeatures",
                "REG_DWORD",
                "1",
            )?;
            let paint_key = format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\Paint");
            for val in [
                "DisableCocreator",
                "DisableGenerativeFill",
                "DisableImageCreator",
                "DisableGenerativeErase",
                "DisableRemoveBackground",
            ] {
                set_offline_reg_value(&paint_key, val, "REG_DWORD", "1")?;
            }
        }
        if disable_settings_home {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\CloudContent"),
                "DisableConsumerAccountStateContent",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\Explorer"),
                "SettingsPageVisibility",
                "REG_SZ",
                "hide:home",
            )?;
        }
        if disable_game_dvr {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\GameDVR"),
                "AllowGameDVR",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_s0_net {
            let pwr_key = format!(
                r"{rk}\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9"
            );
            set_offline_reg_value(&pwr_key, "ACSettingIndex", "REG_DWORD", "0")?;
            set_offline_reg_value(&pwr_key, "DCSettingIndex", "REG_DWORD", "0")?;
        }
        if hide_dup_removable {
            remove_offline_reg_key(&format!(
                r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"
            ));
            remove_offline_reg_key(&format!(
                r"{rk}\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"
            ));
        }
        if disable_delivery_opt {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\DeliveryOptimization"),
                "DODownloadMode",
                "REG_DWORD",
                "0",
            )?;
        }
        if exclude_driver_updates {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate"),
                "ExcludeWUDriversInQualityUpdate",
                "REG_DWORD",
                "1",
            )?;
        }

        if get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false) {
            let trv_prof = get_str(profile, &["likeLtsc", "targetReleaseVersion"]);
            let validated = validate_target_release_version(true, trv_prof)?;
            let trv = if validated.is_empty() {
                detected_display_version.trim().to_ascii_uppercase()
            } else {
                validated
            };
            if !trv.is_empty() {
                let wu = format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate");
                set_offline_reg_value(&wu, "TargetReleaseVersion", "REG_DWORD", "1")?;
                set_offline_reg_value(&wu, "ProductVersion", "REG_SZ", "Windows 11")?;
                set_offline_reg_value(&wu, "TargetReleaseVersionInfo", "REG_SZ", &trv)?;
            }
        }
        guard.unload()?;
    }

    // 3. System DEFAULT Hive (HKU\.DEFAULT - Lock/Login screen)
    if default_hive.is_file() {
        let guard = OfflineHiveGuard::load(&default_hive, &format!("WF_DEFAULT_{pid}"))?;
        let rk = guard.reg_key();

        if numlock_on_login {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\Keyboard"),
                "InitialKeyboardIndicators",
                "REG_SZ",
                "2147483650",
            )?;
        }
        if get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\UnsupportedHardwareNotificationCache"),
                "SV2",
                "REG_DWORD",
                "0",
            )?;
        }
        if eea_enabled && eea_sync_geo {
            let geo_key = format!(r"{rk}\Control Panel\International\Geo");
            set_offline_reg_value(&geo_key, "Nation", "REG_SZ", &eea_nation.to_string())?;
            set_offline_reg_value(&geo_key, "Name", "REG_SZ", eea_name)?;
        }
        guard.unload()?;
    }

    // 4. Default User NTUSER.DAT Hive
    if ntuser_hive.is_file() {
        let guard = OfflineHiveGuard::load(&ntuser_hive, &format!("WF_DEFUSER_{pid}"))?;
        let rk = guard.reg_key();

        if disable_onedrive {
            remove_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Run"),
                "OneDriveSetup",
            );
        }
        if get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false) {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\UnsupportedHardwareNotificationCache"),
                "SV2",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_exec_risk {
            let assoc_key =
                format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Policies\Associations");
            remove_offline_reg_value(&assoc_key, "ModRiskFileTypes");
            set_offline_reg_value(
                &assoc_key,
                "LowRiskFileTypes",
                "REG_SZ",
                ".exe;.msi;.bat;.cmd;.reg;.chm;.js;.7z;.zip",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Policies\Attachments"),
                "SaveZoneInformation",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_autorun {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers"),
                "DisableAutoplay",
                "REG_DWORD",
                "1",
            )?;
        }
        if smart_screen_mode == "disabled" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\AppHost"),
                "EnableWebContentEvaluation",
                "REG_DWORD",
                "0",
            )?;
        } else if smart_screen_mode == "enabled" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\AppHost"),
                "EnableWebContentEvaluation",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_copilot {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "ShowCopilotButton",
                "REG_DWORD",
                "0",
            )?;
        }
        // Machine policy HKLM\SOFTWARE\Policies\Microsoft\Dsh\AllowNewsAndInterests=0 already
        // disables and hides taskbar widgets. Skip redundant offline NTUSER.DAT\...\TaskbarDa
        // because host Win11 UCPD.sys blocks reg.exe writes to it even on offline hives;
        // Apply-DesktopOpt.ps1 handles online fallback silently if ever allowed.
        if disable_pde {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\CloudExperienceHost\Intent\PersonalDataExport"),
                "PDEShown",
                "REG_DWORD",
                "2",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Privacy"),
                "TailoredExperiencesWithDiagnosticDataEnabled",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\International\User Profile"),
                "HttpAcceptLanguageOptOut",
                "REG_DWORD",
                "1",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager"),
                "SubscribedContent-310093Enabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_startup_delay {
            let ser = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize");
            set_offline_reg_value(&ser, "StartupDelayInMSec", "REG_DWORD", "0")?;
            set_offline_reg_value(&ser, "WaitForIdleState", "REG_DWORD", "0")?;
        }
        if disable_ads {
            let cdm = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager");
            for val_name in [
                "SystemPaneSuggestionsEnabled",
                "SubscribedContent-338388Enabled",
                "SubscribedContent-338389Enabled",
                "SubscribedContent-338393Enabled",
                "SubscribedContent-353694Enabled",
                "SubscribedContent-353696Enabled",
                "SilentInstalledAppsEnabled",
                "SoftLandingEnabled",
                "RotatingLockScreenEnabled",
                "RotatingLockScreenOverlayEnabled",
                "OemPreInstalledAppsEnabled",
                "PreInstalledAppsEnabled",
            ] {
                set_offline_reg_value(&cdm, val_name, "REG_DWORD", "0")?;
            }
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "Start_IrisRecommendations",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_siuf {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Siuf\Rules"),
                "NumberOfSIUFInPeriod",
                "REG_DWORD",
                "0",
            )?;
        }
        if show_file_ext {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "HideFileExt",
                "REG_DWORD",
                "0",
            )?;
        }
        if hide_recent {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"),
                "ShowRecent",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "Start_TrackDocs",
                "REG_DWORD",
                "0",
            )?;
        }
        if hide_frequent {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"),
                "ShowFrequent",
                "REG_DWORD",
                "0",
            )?;
        }
        if open_explorer_this_pc {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "LaunchTo",
                "REG_DWORD",
                "1",
            )?;
        }
        if show_this_pc_icon {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
                "{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
                "REG_DWORD",
                "0",
            )?;
        }
        if show_user_folder_icon {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
                "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_start_new_app_highlight {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "Start_NotifyNewApps",
                "REG_DWORD",
                "0",
            )?;
        }
        if ms_pinyin_default_eng {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS"),
                "Default Mode",
                "REG_DWORD",
                "1",
            )?;
        }
        if ms_pinyin_auto_correction {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS"),
                "Enable Auto Correction",
                "REG_DWORD",
                "1",
            )?;
        }
        if ms_pinyin_fuzzy_input {
            let chs_key = format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS");
            set_offline_reg_value(&chs_key, "Enable Fuzzy Input", "REG_DWORD", "1")?;
            set_offline_reg_value(&chs_key, "EnableSmartFuzzyPinyin", "REG_DWORD", "1")?;
        }
        if hide_lang_bar_help {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\CTF\LangBar\ItemState\{{ED9D5450-EBE6-4255-8289-F8A31E687228}}"),
                "DemoteLevel",
                "REG_DWORD",
                "3",
            )?;
        }
        if hide_lang_bar_to_taskbar {
            let lb_key = format!(r"{rk}\Software\Microsoft\CTF\LangBar");
            set_offline_reg_value(&lb_key, "ShowStatus", "REG_DWORD", "4")?;
            set_offline_reg_value(&lb_key, "ExtraIconsOnMinimized", "REG_DWORD", "0")?;
        }
        if new_shortcut_no_suffix {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"),
                "Link",
                "REG_BINARY",
                "00000000",
            )?;
        }
        if classic_ctx_menu {
            set_offline_reg_default_value(
                &format!(r"{rk}\Software\Classes\CLSID\{{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}}\InprocServer32"),
                "REG_SZ",
                "",
            )?;
        }
        if hq_wallpaper {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\Desktop"),
                "JPEGImportQuality",
                "REG_DWORD",
                "100",
            )?;
        }
        if disable_comm_ducking {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Multimedia\Audio"),
                "UserDuckingPreference",
                "REG_DWORD",
                "3",
            )?;
        }
        if numlock_on_login {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\Keyboard"),
                "InitialKeyboardIndicators",
                "REG_SZ",
                "2",
            )?;
        }
        if taskbar_align == "left" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "TaskbarAl",
                "REG_DWORD",
                "0",
            )?;
        } else if taskbar_align == "center" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "TaskbarAl",
                "REG_DWORD",
                "1",
            )?;
        }
        let sm_val = match search_mode {
            "hide" => Some("0"),
            "iconOnly" => Some("1"),
            "bar" => Some("2"),
            "iconAndLabel" => Some("3"),
            _ => None,
        };
        if let Some(sv) = sm_val {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Search"),
                "SearchboxTaskbarMode",
                "REG_DWORD",
                sv,
            )?;
        }
        if hide_task_view {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "ShowTaskViewButton",
                "REG_DWORD",
                "0",
            )?;
        }
        let glom_val = match taskbar_combine {
            "always" => Some("0"),
            "whenFull" => Some("1"),
            "never" => Some("2"),
            _ => None,
        };
        if let Some(gv) = glom_val {
            let adv = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
            set_offline_reg_value(&adv, "TaskbarGlomLevel", "REG_DWORD", gv)?;
            set_offline_reg_value(&adv, "MMTaskbarGlomLevel", "REG_DWORD", gv)?;
        }
        if taskbar_end_task {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings"),
                "TaskbarEndTask",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_phone_link {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe"),
                "IsEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_game_dvr {
            set_offline_reg_value(
                &format!(r"{rk}\System\GameConfigStore"),
                "GameDVR_Enabled",
                "REG_DWORD",
                "0",
            )?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\GameDVR"),
                "AppCaptureEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_sticky_keys {
            set_offline_reg_value(
                &format!(r"{rk}\Control Panel\Accessibility\StickyKeys"),
                "Flags",
                "REG_SZ",
                "506",
            )?;
        }
        if disable_mouse_accel {
            let mouse_key = format!(r"{rk}\Control Panel\Mouse");
            set_offline_reg_value(&mouse_key, "MouseSpeed", "REG_SZ", "0")?;
            set_offline_reg_value(&mouse_key, "MouseThreshold1", "REG_SZ", "0")?;
            set_offline_reg_value(&mouse_key, "MouseThreshold2", "REG_SZ", "0")?;
        }
        if hide_gallery {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Classes\CLSID\{{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}}"),
                "System.IsPinnedToNameSpaceTree",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_search_highlights {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\SearchSettings"),
                "IsDynamicSearchBoxEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_scoobe {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement"),
                "ScoobeSystemSettingEnabled",
                "REG_DWORD",
                "0",
            )?;
        }
        if disable_start_acct_notif {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "Start_AccountNotifications",
                "REG_DWORD",
                "0",
            )?;
        }
        if hide_explorer_cloud_rec {
            let exp_key = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer");
            set_offline_reg_value(&exp_key, "ShowCloudFilesInQuickAccess", "REG_DWORD", "0")?;
            set_offline_reg_value(&exp_key, "ShowRecommendations", "REG_DWORD", "0")?;
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "ShowSyncProviderNotifications",
                "REG_DWORD",
                "0",
            )?;
        }
        if enable_clip_hist {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Clipboard"),
                "EnableClipboardHistory",
                "REG_DWORD",
                "1",
            )?;
        }
        if disable_search_sug {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Policies\Microsoft\Windows\Explorer"),
                "DisableSearchBoxSuggestions",
                "REG_DWORD",
                "1",
            )?;
        }
        if eea_enabled && eea_sync_geo {
            let geo_key = format!(r"{rk}\Control Panel\International\Geo");
            set_offline_reg_value(&geo_key, "Nation", "REG_SZ", &eea_nation.to_string())?;
            set_offline_reg_value(&geo_key, "Name", "REG_SZ", eea_name)?;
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
        use std::collections::HashSet;
        assert_eq!(EEA_COUNTRIES.len(), 30);
        let mut codes = HashSet::new();
        let mut geo_ids = HashSet::new();
        for &(code, id) in EEA_COUNTRIES {
            assert!(codes.insert(code), "duplicate EEA code: {code}");
            assert!(geo_ids.insert(id), "duplicate EEA geoId: {id}");
        }
        assert_eq!(get_eea_geo_info("AT"), (14, "AT"));
        assert_eq!(get_eea_geo_info("IE"), (68, "IE"));
        assert_eq!(get_eea_geo_info("de"), (94, "DE"));
        assert_eq!(get_eea_geo_info("fr"), (84, "FR"));
        assert_eq!(get_eea_geo_info("IS"), (110, "IS"));
        assert_eq!(get_eea_geo_info("LI"), (145, "LI"));
        assert_eq!(get_eea_geo_info("NO"), (177, "NO"));
        assert_eq!(get_eea_geo_info("se"), (221, "SE"));
        assert_eq!(get_eea_geo_info("ES"), (217, "ES"));
        assert_eq!(get_eea_geo_info("SK"), (143, "SK"));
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

    #[test]
    fn photo_viewer_assoc_list_covers_standard_formats() {
        assert_eq!(PHOTO_VIEWER_FILE_ASSOCS.len(), 10);
        for ext in [".bmp", ".jpg", ".jpeg", ".png", ".gif", ".tif"] {
            assert!(PHOTO_VIEWER_FILE_ASSOCS.contains(&ext), "missing {ext}");
        }
    }
}
