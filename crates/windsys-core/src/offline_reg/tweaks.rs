use super::hive::{
    is_win10_build, parse_windows_build_number, read_hklm_reg_sz,
    read_offline_windows_build_number, remove_offline_reg_key, remove_offline_reg_value,
    resolve_offline_control_set, set_offline_reg_default_value, set_offline_reg_value,
    set_offline_reg_value_soft_with_log, OfflineHiveGuard,
};
use super::{PHOTO_VIEWER_FILE_ASSOCS, WTDR_TAKEOVER_CMDLINE};
use crate::schema::{
    get_bool, get_eea_geo_info, get_str, is_eea_full_enabled, is_eea_sync_geo,
    needs_offline_eea_device_region, resolve_eea_mode, resolve_tweak_bool, resolve_tweak_str,
    validate_target_release_version,
};
use crate::template::{normalize_desktop_wallpaper_name, normalize_lockscreen_wallpaper_name};
use serde_json::Value;
use std::path::Path;

struct ResolvedTweaks<'a> {
    firewall_mode: &'a str,
    smart_screen_mode: &'a str,
    taskbar_align: &'a str,
    search_mode: &'a str,
    taskbar_combine: &'a str,
    disable_exec_risk: bool,
    disable_autorun: bool,
    filter_admin_token: bool,
    disable_copilot: bool,
    disable_recall: bool,
    disable_widgets: bool,
    disable_pde: bool,
    disable_onedrive: bool,
    disable_search_sug: bool,
    disable_reserved_storage: bool,
    disable_startup_delay: bool,
    disable_wer: bool,
    disable_ads: bool,
    disable_privacy_exp: bool,
    disable_siuf: bool,
    show_file_ext: bool,
    hide_recent: bool,
    new_shortcut_no_suffix: bool,
    classic_ctx_menu: bool,
    hq_wallpaper: bool,
    disable_comm_ducking: bool,
    numlock_on_login: bool,
    hide_task_view: bool,
    taskbar_end_task: bool,
    disable_app_ai: bool,
    disable_phone_link: bool,
    disable_settings_home: bool,
    eea_full_enabled: bool,
    eea_write_device_region: bool,
    disable_lock_widgets: bool,
    disable_search_highlights: bool,
    disable_win_backup: bool,
    disable_scoobe: bool,
    disable_start_acct_notif: bool,
    hide_explorer_cloud_rec: bool,
    disable_game_dvr: bool,
    disable_fast_startup: bool,
    disable_s0_net: bool,
    disable_pca: bool,
    enable_long_paths: bool,
    disable_sticky_keys: bool,
    disable_mouse_accel: bool,
    hide_gallery: bool,
    hide_dup_removable: bool,
    enable_clip_hist: bool,
    disable_delivery_opt: bool,
    exclude_driver_updates: bool,
    disable_telemetry: bool,
    disable_remote_registry: bool,
    disable_bandwidth_limit: bool,
    open_explorer_this_pc: bool,
    show_this_pc_icon: bool,
    show_user_folder_icon: bool,
    remove_shortcut_arrow: bool,
    hide_frequent: bool,
    disable_start_new_app_highlight: bool,
    enable_photo_viewer: bool,
    enable_developer_mode: bool,
    disable_offline_files_menu: bool,
    disable_sharing_menu: bool,
    ms_pinyin_default_eng: bool,
    ms_pinyin_auto_correction: bool,
    ms_pinyin_fuzzy_input: bool,
    hide_lang_bar_help: bool,
    hide_lang_bar_to_taskbar: bool,
    wu_auto_install_minor: bool,
    wu_no_auto_reboot_logged_on: bool,
    wu_skip_msrt: bool,
    eea_sync_geo: bool,
    eea_nation: u32,
    eea_name: &'static str,
}

impl<'a> ResolvedTweaks<'a> {
    fn from_profile(profile: &'a Value, tweaks_catalog: &'a Value) -> Self {
        let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
        let eea_mode = resolve_eea_mode(profile);
        let eea_full_enabled = is_eea_full_enabled(profile);
        let eea_write_device_region = needs_offline_eea_device_region(profile);
        let (eea_nation, eea_name) = if eea_mode == "edge_only" {
            (68, "IE")
        } else {
            get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]))
        };

        Self {
            firewall_mode: resolve_tweak_str(st, tweaks_catalog, "firewall", "disabled_profiles"),
            smart_screen_mode: resolve_tweak_str(st, tweaks_catalog, "smartScreen", "disabled"),
            taskbar_align: resolve_tweak_str(st, tweaks_catalog, "taskbarAlign", "default"),
            search_mode: resolve_tweak_str(st, tweaks_catalog, "taskbarSearchMode", "iconOnly"),
            taskbar_combine: resolve_tweak_str(st, tweaks_catalog, "taskbarCombine", "default"),
            disable_exec_risk: resolve_tweak_bool(st, tweaks_catalog, "disableExecuteRiskWarn", true),
            disable_autorun: resolve_tweak_bool(st, tweaks_catalog, "disableAutoRun", true),
            filter_admin_token: resolve_tweak_bool(st, tweaks_catalog, "filterAdminToken", true),
            disable_copilot: resolve_tweak_bool(st, tweaks_catalog, "disableCopilot", true),
            disable_recall: resolve_tweak_bool(st, tweaks_catalog, "disableRecall", true),
            disable_widgets: resolve_tweak_bool(st, tweaks_catalog, "disableWidgetsPolicy", true),
            disable_pde: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disablePersonalDataExportNotice",
                true,
            ),
            disable_onedrive: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableOneDriveAutoInstall",
                true,
            ),
            disable_search_sug: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableSearchBoxSuggestions",
                true,
            ),
            disable_reserved_storage: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableReservedStorage",
                false,
            ),
            disable_startup_delay: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableStartupDelay",
                true,
            ),
            disable_wer: resolve_tweak_bool(st, tweaks_catalog, "disableWer", true),
            disable_ads: resolve_tweak_bool(st, tweaks_catalog, "disableAdsAndTips", true),
            disable_privacy_exp: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disablePrivacyExperience",
                true,
            ),
            disable_siuf: resolve_tweak_bool(st, tweaks_catalog, "disableSiufFeedback", true),
            show_file_ext: resolve_tweak_bool(st, tweaks_catalog, "showFileExt", true),
            hide_recent: resolve_tweak_bool(st, tweaks_catalog, "hideQuickAccessRecent", true),
            new_shortcut_no_suffix: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "newShortcutNoSuffix",
                true,
            ),
            classic_ctx_menu: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "enableClassicContextMenu",
                false,
            ),
            hq_wallpaper: resolve_tweak_bool(st, tweaks_catalog, "highQualityWallpaper", true),
            disable_comm_ducking: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableCommDucking",
                true,
            ),
            numlock_on_login: resolve_tweak_bool(st, tweaks_catalog, "numLockOnLogin", true),
            hide_task_view: resolve_tweak_bool(st, tweaks_catalog, "hideTaskView", false),
            taskbar_end_task: resolve_tweak_bool(st, tweaks_catalog, "enableTaskbarEndTask", true),
            disable_app_ai: resolve_tweak_bool(st, tweaks_catalog, "disableAppAiFeatures", false),
            disable_phone_link: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disablePhoneLinkInStart",
                false,
            ),
            disable_settings_home: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableSettingsHomeAndAds",
                false,
            ),
            eea_full_enabled,
            eea_write_device_region,
            disable_lock_widgets: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "disableLockScreenWidgets", true),
            disable_search_highlights: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "disableSearchHighlights", true),
            disable_win_backup: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "disableWindowsBackup", false),
            disable_scoobe: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "disableScoobe", true),
            disable_start_acct_notif: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "disableStartAccountNotifications", true),
            hide_explorer_cloud_rec: eea_full_enabled
                || resolve_tweak_bool(st, tweaks_catalog, "hideExplorerCloudRecommendations", true),
            disable_game_dvr: resolve_tweak_bool(st, tweaks_catalog, "disableGameDvr", false),
            disable_fast_startup: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableFastStartup",
                false,
            ),
            disable_s0_net: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableModernStandbyNet",
                false,
            ),
            disable_pca: resolve_tweak_bool(st, tweaks_catalog, "disablePca", false),
            enable_long_paths: resolve_tweak_bool(st, tweaks_catalog, "enableLongPaths", true),
            disable_sticky_keys: resolve_tweak_bool(st, tweaks_catalog, "disableStickyKeys", true),
            disable_mouse_accel: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableMouseAcceleration",
                false,
            ),
            hide_gallery: resolve_tweak_bool(st, tweaks_catalog, "hideExplorerGallery", false),
            hide_dup_removable: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "hideDuplicateRemovableDrives",
                true,
            ),
            enable_clip_hist: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "enableClipboardHistory",
                false,
            ),
            disable_delivery_opt: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableDeliveryOptimization",
                true,
            ),
            exclude_driver_updates: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "excludeDriverUpdates",
                false,
            ),
            disable_telemetry: resolve_tweak_bool(st, tweaks_catalog, "disableTelemetry", true),
            disable_remote_registry: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableRemoteRegistry",
                true,
            ),
            disable_bandwidth_limit: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableBandwidthLimit",
                true,
            ),
            open_explorer_this_pc: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "openExplorerThisPC",
                true,
            ),
            show_this_pc_icon: resolve_tweak_bool(st, tweaks_catalog, "showThisPCIcon", true),
            show_user_folder_icon: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "showUserFolderIcon",
                true,
            ),
            remove_shortcut_arrow: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "removeShortcutArrow",
                false,
            ),
            hide_frequent: resolve_tweak_bool(st, tweaks_catalog, "hideQuickAccessFrequent", true),
            disable_start_new_app_highlight: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableStartMenuNewAppHighlight",
                true,
            ),
            enable_photo_viewer: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "enablePhotoViewer",
                false,
            ),
            enable_developer_mode: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "enableDeveloperMode",
                false,
            ),
            disable_offline_files_menu: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableOfflineFilesMenu",
                true,
            ),
            disable_sharing_menu: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "disableSharingMenu",
                true,
            ),
            ms_pinyin_default_eng: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "msPinyinDefaultEng",
                true,
            ),
            ms_pinyin_auto_correction: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "msPinyinAutoCorrection",
                true,
            ),
            ms_pinyin_fuzzy_input: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "msPinyinFuzzyInput",
                false,
            ),
            hide_lang_bar_help: resolve_tweak_bool(st, tweaks_catalog, "hideLangBarHelp", true),
            hide_lang_bar_to_taskbar: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "hideLangBarToTaskbar",
                true,
            ),
            wu_auto_install_minor: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "wuAutoInstallMinor",
                true,
            ),
            wu_no_auto_reboot_logged_on: resolve_tweak_bool(
                st,
                tweaks_catalog,
                "wuNoAutoRebootLoggedOn",
                true,
            ),
            wu_skip_msrt: resolve_tweak_bool(st, tweaks_catalog, "wuSkipMsrt", true),
            eea_sync_geo: is_eea_sync_geo(profile),
            eea_nation,
            eea_name,
        }
    }
}

fn resolve_taskbar_search_mode_val(mode: &str, is_win11: bool) -> Option<&'static str> {
    match mode {
        "hide" => Some("0"),
        "iconOnly" => Some("1"),
        "bar" => Some("2"),
        "iconAndLabel" => Some(if is_win11 { "3" } else { "1" }),
        _ => None,
    }
}

fn apply_system_hive_tweaks(
    sys_hive: &Path,
    pid: u32,
    profile: &Value,
    t: &ResolvedTweaks<'_>,
    is_win11: bool,
) -> Result<(), String> {
    let guard = OfflineHiveGuard::load(sys_hive, &format!("WF_SYS_{pid}"))?;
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
    if is_win11 && get_bool(profile, &["bypass", "hardwareChecks"], false) {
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
    let fw_val = if t.firewall_mode == "disabled_profiles" {
        Some("0")
    } else if t.firewall_mode == "enabled" {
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
    if t.disable_fast_startup {
        set_offline_reg_value(
            &format!(r"{rk}\{cs}\Control\Session Manager\Power"),
            "HiberbootEnabled",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.enable_long_paths {
        set_offline_reg_value(
            &format!(r"{rk}\{cs}\Control\FileSystem"),
            "LongPathsEnabled",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_telemetry {
        set_offline_reg_value(
            &format!(r"{rk}\{cs}\Services\DiagTrack"),
            "Start",
            "REG_DWORD",
            "4",
        )?;
    }
    if t.disable_remote_registry {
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
    guard.unload()
}

fn apply_software_hive_tweaks(
    sw_hive: &Path,
    pid: u32,
    profile: &Value,
    t: &ResolvedTweaks<'_>,
    detected_display_version: &str,
    on_log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let guard = OfflineHiveGuard::load(sw_hive, &format!("WF_SW_{pid}"))?;
    let rk = guard.reg_key();
    let cv_sub = format!(r"{}\Microsoft\Windows NT\CurrentVersion", guard.mount_name());
    let build_num = read_hklm_reg_sz(&cv_sub, "CurrentBuildNumber")
        .and_then(|s| parse_windows_build_number(&s))
        .or_else(|| read_hklm_reg_sz(&cv_sub, "CurrentBuild").and_then(|s| parse_windows_build_number(&s)))
        .unwrap_or(22000);
    let is_win11 = !is_win10_build(build_num);

    if is_win11 && get_bool(profile, &["bypass", "oobeBypassNro"], false) {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\OOBE"),
            "BypassNRO",
            "REG_DWORD",
            "1",
        )?;
    }

    if is_win11 {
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
    }

    // EEA / EU DMA Region (or temporary IE=68 for edge_only uninstall; pure registry, NEVER modifies IntegratedServicesRegionPolicySet.json)
    if t.eea_write_device_region {
        set_offline_reg_value_soft_with_log(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"),
            "DeviceRegion",
            "REG_DWORD",
            &t.eea_nation.to_string(),
            guard.mount_name(),
            "EEA DeviceRegion",
            on_log,
        )?;
    }

    // Windows Defender is intentionally left untouched (legacy securityAndTweaks.defender is ignored as a no-op).

    if t.smart_screen_mode == "disabled" {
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
    } else if t.smart_screen_mode == "enabled" {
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

    if t.filter_admin_token {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Policies\System"),
            "FilterAdministratorToken",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_copilot {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\WindowsCopilot"),
            "TurnOffWindowsCopilot",
            "REG_DWORD",
            "1",
        )?;
    }
    if is_win11 && t.disable_recall {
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
    if t.disable_widgets {
        set_offline_reg_value_soft_with_log(
            &format!(r"{rk}\Policies\Microsoft\Dsh"),
            "AllowNewsAndInterests",
            "REG_DWORD",
            "0",
            guard.mount_name(),
            "Widgets machine policy",
            on_log,
        )?;
        // Windows 10 taskbar "News and Interests" official policy
        set_offline_reg_value_soft_with_log(
            &format!(r"{rk}\Policies\Microsoft\Windows\Windows Feeds"),
            "EnableFeeds",
            "REG_DWORD",
            "0",
            guard.mount_name(),
            "Win10 News and Interests policy",
            on_log,
        )?;
    }
    if t.disable_pca {
        // Safe Group Policy only: suppresses PCA dialogs without stopping PcaSvc service
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\AppCompat"),
            "DisablePCA",
            "REG_DWORD",
            "1",
        )?;
    }
    if is_win11 && t.disable_lock_widgets {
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
    if t.disable_search_highlights {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\Windows Search"),
            "EnableDynamicContentInWSB",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_win_backup {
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
    if t.disable_privacy_exp {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\OOBE"),
            "DisablePrivacyExperience",
            "REG_DWORD",
            "1",
        )?;
        if !is_win11 {
            set_offline_reg_value(
                &format!(r"{rk}\Policies\Microsoft\Windows\Windows Search"),
                "AllowCortana",
                "REG_DWORD",
                "0",
            )?;
        }
    }
    if t.disable_pde {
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
    if t.disable_reserved_storage {
        let rm_key = format!(r"{rk}\Microsoft\Windows\CurrentVersion\ReserveManager");
        set_offline_reg_value(&rm_key, "ShippedWithReserves", "REG_DWORD", "0")?;
        set_offline_reg_value(&rm_key, "PassedPolicy", "REG_DWORD", "0")?;
    }
    if t.disable_autorun {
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
    if t.disable_search_sug {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\Explorer"),
            "DisableSearchBoxSuggestions",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_startup_delay {
        let ser = format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Serialize");
        set_offline_reg_value(&ser, "StartupDelayInMSec", "REG_DWORD", "0")?;
        set_offline_reg_value(&ser, "WaitForIdleState", "REG_DWORD", "0")?;
    }
    if t.disable_wer {
        let wer_key = format!(r"{rk}\Policies\Microsoft\Windows\Windows Error Reporting");
        set_offline_reg_value(&wer_key, "Disabled", "REG_DWORD", "1")?;
        set_offline_reg_value(&wer_key, "LoggingDisabled", "REG_DWORD", "1")?;
    }
    if t.disable_telemetry {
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
    if t.disable_bandwidth_limit {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\Psched"),
            "NonBestEffortLimit",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.show_this_pc_icon {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
            "{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.show_user_folder_icon {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
            "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.remove_shortcut_arrow {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons"),
            "29",
            "REG_EXPAND_SZ",
            r"%SystemRoot%\Blank.ico,0",
        )?;
    }
    if t.disable_start_new_app_highlight {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\Explorer"),
            "HideRecentlyAddedApps",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.enable_photo_viewer {
        let assoc_key =
            format!(r"{rk}\Microsoft\Windows Photo Viewer\Capabilities\FileAssociations");
        for ext in PHOTO_VIEWER_FILE_ASSOCS {
            set_offline_reg_value(&assoc_key, ext, "REG_SZ", "PhotoViewer.FileAssoc.Tiff")?;
        }
    }
    if t.enable_developer_mode {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\AppModelUnlock"),
            "AllowDevelopmentWithoutDevLicense",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_offline_files_menu {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"),
            "{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}",
            "REG_SZ",
            "",
        )?;
    }
    if t.disable_sharing_menu {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"),
            "{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}",
            "REG_SZ",
            "",
        )?;
    }
    if t.wu_auto_install_minor {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate\AU"),
            "AutoInstallMinorUpdates",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.wu_no_auto_reboot_logged_on {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate\AU"),
            "NoAutoRebootWithLoggedOnUsers",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.wu_skip_msrt {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\MRT"),
            "DontOfferThroughWUAU",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_siuf {
        set_offline_reg_value(
            &format!(r"{rk}\Microsoft\Siuf\Rules"),
            "NumberOfSIUFInPeriod",
            "REG_DWORD",
            "0",
        )?;
    }
    if is_win11 && t.disable_app_ai {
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
    if is_win11 && t.disable_settings_home {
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
    if t.disable_game_dvr {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\GameDVR"),
            "AllowGameDVR",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_s0_net {
        let pwr_key = format!(
            r"{rk}\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9"
        );
        set_offline_reg_value(&pwr_key, "ACSettingIndex", "REG_DWORD", "0")?;
        set_offline_reg_value(&pwr_key, "DCSettingIndex", "REG_DWORD", "0")?;
    }
    if t.hide_dup_removable {
        remove_offline_reg_key(&format!(
            r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"
        ));
        remove_offline_reg_key(&format!(
            r"{rk}\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"
        ));
    }
    if t.disable_delivery_opt {
        set_offline_reg_value(
            &format!(r"{rk}\Policies\Microsoft\Windows\DeliveryOptimization"),
            "DODownloadMode",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.exclude_driver_updates {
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
            let build_num = read_hklm_reg_sz(
                &format!(r"{}\Microsoft\Windows NT\CurrentVersion", guard.mount_name()),
                "CurrentBuildNumber",
            )
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(22000);
            let product_ver = if (10240..22000).contains(&build_num) {
                "Windows 10"
            } else {
                "Windows 11"
            };
            let wu = format!(r"{rk}\Policies\Microsoft\Windows\WindowsUpdate");
            set_offline_reg_value(&wu, "TargetReleaseVersion", "REG_DWORD", "1")?;
            set_offline_reg_value(&wu, "ProductVersion", "REG_SZ", product_ver)?;
            set_offline_reg_value(&wu, "TargetReleaseVersionInfo", "REG_SZ", &trv)?;
        }
    }
    guard.unload()
}

fn apply_default_hive_tweaks(
    default_hive: &Path,
    pid: u32,
    profile: &Value,
    t: &ResolvedTweaks<'_>,
    is_win11: bool,
) -> Result<(), String> {
    let guard = OfflineHiveGuard::load(default_hive, &format!("WF_DEFAULT_{pid}"))?;
    let rk = guard.reg_key();

    if t.numlock_on_login {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\Keyboard"),
            "InitialKeyboardIndicators",
            "REG_SZ",
            "2147483650",
        )?;
    }
    if is_win11 && get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false) {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\UnsupportedHardwareNotificationCache"),
            "SV2",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.eea_full_enabled && t.eea_sync_geo {
        let geo_key = format!(r"{rk}\Control Panel\International\Geo");
        set_offline_reg_value(&geo_key, "Nation", "REG_SZ", &t.eea_nation.to_string())?;
        set_offline_reg_value(&geo_key, "Name", "REG_SZ", t.eea_name)?;
    }
    guard.unload()
}

fn apply_ntuser_hive_tweaks(
    ntuser_hive: &Path,
    pid: u32,
    profile: &Value,
    t: &ResolvedTweaks<'_>,
    is_win11: bool,
) -> Result<(), String> {
    let guard = OfflineHiveGuard::load(ntuser_hive, &format!("WF_DEFUSER_{pid}"))?;
    let rk = guard.reg_key();

    if t.disable_onedrive {
        remove_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Run"),
            "OneDriveSetup",
        );
    }
    if is_win11 && get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false) {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\UnsupportedHardwareNotificationCache"),
            "SV2",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_exec_risk {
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
    if t.disable_autorun {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers"),
            "DisableAutoplay",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.smart_screen_mode == "disabled" {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\AppHost"),
            "EnableWebContentEvaluation",
            "REG_DWORD",
            "0",
        )?;
    } else if t.smart_screen_mode == "enabled" {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\AppHost"),
            "EnableWebContentEvaluation",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_copilot {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "ShowCopilotButton",
            "REG_DWORD",
            "0",
        )?;
    }
    // Machine-level policies HKLM\SOFTWARE\Policies\Microsoft\Dsh\AllowNewsAndInterests=0 (Win11)
    // and HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Feeds\EnableFeeds=0 (Win10) override
    // per-user preferences TaskbarDa and ShellFeedsTaskbarViewMode (both blocked by UCPD.sys),
    // so we intentionally do not write either user key here or in Apply-DesktopOpt.ps1.
    if t.disable_pde {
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
    if t.disable_startup_delay {
        let ser = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize");
        set_offline_reg_value(&ser, "StartupDelayInMSec", "REG_DWORD", "0")?;
        set_offline_reg_value(&ser, "WaitForIdleState", "REG_DWORD", "0")?;
    }
    if t.disable_ads {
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
    if t.disable_siuf {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Siuf\Rules"),
            "NumberOfSIUFInPeriod",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.show_file_ext {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "HideFileExt",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.hide_recent {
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
    if t.hide_frequent {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"),
            "ShowFrequent",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.open_explorer_this_pc {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "LaunchTo",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.show_this_pc_icon {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
            "{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.show_user_folder_icon {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
            "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_start_new_app_highlight {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "Start_NotifyNewApps",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.ms_pinyin_default_eng {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS"),
            "Default Mode",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.ms_pinyin_auto_correction {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS"),
            "Enable Auto Correction",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.ms_pinyin_fuzzy_input {
        let chs_key = format!(r"{rk}\Software\Microsoft\InputMethod\Settings\CHS");
        set_offline_reg_value(&chs_key, "Enable Fuzzy Input", "REG_DWORD", "1")?;
        set_offline_reg_value(&chs_key, "EnableSmartFuzzyPinyin", "REG_DWORD", "1")?;
    }
    if t.hide_lang_bar_help {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\CTF\LangBar\ItemState\{{ED9D5450-EBE6-4255-8289-F8A31E687228}}"),
            "DemoteLevel",
            "REG_DWORD",
            "3",
        )?;
    }
    if t.hide_lang_bar_to_taskbar {
        let lb_key = format!(r"{rk}\Software\Microsoft\CTF\LangBar");
        set_offline_reg_value(&lb_key, "ShowStatus", "REG_DWORD", "4")?;
        set_offline_reg_value(&lb_key, "ExtraIconsOnMinimized", "REG_DWORD", "0")?;
    }
    if t.new_shortcut_no_suffix {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"),
            "Link",
            "REG_BINARY",
            "00000000",
        )?;
    }
    if is_win11 && t.classic_ctx_menu {
        set_offline_reg_default_value(
            &format!(r"{rk}\Software\Classes\CLSID\{{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}}\InprocServer32"),
            "REG_SZ",
            "",
        )?;
    }
    if t.hq_wallpaper {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\Desktop"),
            "JPEGImportQuality",
            "REG_DWORD",
            "100",
        )?;
    }
    if let Some(wp_name) =
        normalize_desktop_wallpaper_name(get_str(profile, &["deployUi", "wallpaper"]))
    {
        // Prevent Win11 Desktop Spotlight from hijacking the initial custom wallpaper (unlocked; users can still change it later).
        let sp_key = format!(
            r"{rk}\Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings"
        );
        set_offline_reg_value(&sp_key, "EnabledState", "REG_DWORD", "0")?;
        set_offline_reg_value(&sp_key, "OneTimeUpgrade", "REG_DWORD", "1")?;
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager"),
            "SubscribedContent-338387Enabled",
            "REG_DWORD",
            "0",
        )?;
        let desk_key = format!(r"{rk}\Control Panel\Desktop");
        set_offline_reg_value(
            &desk_key,
            "WallPaper",
            "REG_SZ",
            &format!(r"C:\Windows\Web\Wallpaper\Windsys\{wp_name}"),
        )?;
        set_offline_reg_value(&desk_key, "WallpaperStyle", "REG_SZ", "10")?;
        set_offline_reg_value(&desk_key, "TileWallpaper", "REG_SZ", "0")?;
    }
    if normalize_lockscreen_wallpaper_name(get_str(
        profile,
        &["deployUi", "lockScreenWallpaper"],
    ))
    .is_some()
    {
        let cdm = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager");
        set_offline_reg_value(&cdm, "RotatingLockScreenEnabled", "REG_DWORD", "0")?;
        set_offline_reg_value(&cdm, "RotatingLockScreenOverlayEnabled", "REG_DWORD", "0")?;
    }
    if t.disable_comm_ducking {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Multimedia\Audio"),
            "UserDuckingPreference",
            "REG_DWORD",
            "3",
        )?;
    }
    if t.numlock_on_login {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\Keyboard"),
            "InitialKeyboardIndicators",
            "REG_SZ",
            "2",
        )?;
    }
    if is_win11 {
        if t.taskbar_align == "left" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "TaskbarAl",
                "REG_DWORD",
                "0",
            )?;
        } else if t.taskbar_align == "center" {
            set_offline_reg_value(
                &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                "TaskbarAl",
                "REG_DWORD",
                "1",
            )?;
        }
    }
    if let Some(sv) = resolve_taskbar_search_mode_val(t.search_mode, is_win11) {
        let search_key = format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Search");
        set_offline_reg_value(&search_key, "SearchboxTaskbarMode", "REG_DWORD", sv)?;
        // Seed SearchboxTaskbarModeCache=1 so Win11 26H2 Explorer honors Default\NTUSER.DAT instead of resetting 0 -> 2 on first logon
        set_offline_reg_value(&search_key, "SearchboxTaskbarModeCache", "REG_DWORD", "1")?;
    }
    if t.hide_task_view {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "ShowTaskViewButton",
            "REG_DWORD",
            "0",
        )?;
    }
    let glom_val = match t.taskbar_combine {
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
    if is_win11 && t.taskbar_end_task {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings"),
            "TaskbarEndTask",
            "REG_DWORD",
            "1",
        )?;
    }
    if is_win11 && t.disable_phone_link {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe"),
            "IsEnabled",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_game_dvr {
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
    if t.disable_sticky_keys {
        set_offline_reg_value(
            &format!(r"{rk}\Control Panel\Accessibility\StickyKeys"),
            "Flags",
            "REG_SZ",
            "506",
        )?;
    }
    if t.disable_mouse_accel {
        let mouse_key = format!(r"{rk}\Control Panel\Mouse");
        set_offline_reg_value(&mouse_key, "MouseSpeed", "REG_SZ", "0")?;
        set_offline_reg_value(&mouse_key, "MouseThreshold1", "REG_SZ", "0")?;
        set_offline_reg_value(&mouse_key, "MouseThreshold2", "REG_SZ", "0")?;
    }
    if is_win11 && t.hide_gallery {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Classes\CLSID\{{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}}"),
            "System.IsPinnedToNameSpaceTree",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_search_highlights {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\SearchSettings"),
            "IsDynamicSearchBoxEnabled",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.disable_scoobe {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement"),
            "ScoobeSystemSettingEnabled",
            "REG_DWORD",
            "0",
        )?;
    }
    if is_win11 && t.disable_start_acct_notif {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            "Start_AccountNotifications",
            "REG_DWORD",
            "0",
        )?;
    }
    if t.hide_explorer_cloud_rec {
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
    if t.enable_clip_hist {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Microsoft\Clipboard"),
            "EnableClipboardHistory",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.disable_search_sug {
        set_offline_reg_value(
            &format!(r"{rk}\Software\Policies\Microsoft\Windows\Explorer"),
            "DisableSearchBoxSuggestions",
            "REG_DWORD",
            "1",
        )?;
    }
    if t.eea_full_enabled && t.eea_sync_geo {
        let geo_key = format!(r"{rk}\Control Panel\International\Geo");
        set_offline_reg_value(&geo_key, "Nation", "REG_SZ", &t.eea_nation.to_string())?;
        set_offline_reg_value(&geo_key, "Name", "REG_SZ", t.eea_name)?;
    }
    guard.unload()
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
    let resolved = ResolvedTweaks::from_profile(profile, tweaks_catalog);

    let target_build = read_offline_windows_build_number(mount_path);
    let is_win11 = !is_win10_build(target_build);
    if !is_win11 {
        on_log(&format!(
            "  INFO: Target image is Windows 10 (Build {target_build}); skipping Win11-only offline registry policies."
        ));
    }

    // 1. SYSTEM Hive
    apply_system_hive_tweaks(&sys_hive, pid, profile, &resolved, is_win11)?;
    // 2. SOFTWARE Hive
    apply_software_hive_tweaks(&sw_hive, pid, profile, &resolved, detected_display_version, on_log)?;
    // 3. System DEFAULT Hive (HKU\.DEFAULT - Lock/Login screen)
    if default_hive.is_file() {
        apply_default_hive_tweaks(&default_hive, pid, profile, &resolved, is_win11)?;
    }
    // 4. Default User NTUSER.DAT Hive
    if ntuser_hive.is_file() {
        apply_ntuser_hive_tweaks(&ntuser_hive, pid, profile, &resolved, is_win11)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::EEA_COUNTRIES;
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn maps_eea_geo_codes_and_ignores_missing_reg_value() {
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
    fn maps_search_mode_downgrading_icon_and_label_on_win10() {
        assert_eq!(resolve_taskbar_search_mode_val("hide", false), Some("0"));
        assert_eq!(resolve_taskbar_search_mode_val("iconOnly", false), Some("1"));
        assert_eq!(resolve_taskbar_search_mode_val("bar", false), Some("2"));
        assert_eq!(resolve_taskbar_search_mode_val("iconAndLabel", false), Some("1"));
        assert_eq!(resolve_taskbar_search_mode_val("iconAndLabel", true), Some("3"));
        assert_eq!(resolve_taskbar_search_mode_val("unknown", true), None);
    }

    #[test]
    fn photo_viewer_assoc_list_covers_standard_formats() {
        assert_eq!(PHOTO_VIEWER_FILE_ASSOCS.len(), 10);
        for ext in [".bmp", ".jpg", ".jpeg", ".png", ".gif", ".tif"] {
            assert!(PHOTO_VIEWER_FILE_ASSOCS.contains(&ext), "missing {ext}");
        }
    }
}
