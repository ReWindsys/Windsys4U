use super::dism_guard::DismMountGuard;
use crate::encoding::{strip_win_verbatim_prefix, write_text_utf8_nobom};
use crate::offline_reg::{
    apply_boot_wim_labconfig, apply_offline_registry_tweaks_with_log,
    get_offline_windows_display_version, read_hklm_reg_dword, read_hklm_reg_sz, OfflineHiveGuard,
};
use crate::profiles::read_yaml_as_json;
use crate::progress::run_tracked_command;
use crate::template::render_workflow_artifacts;
use crate::toolbox_builder::copy_dir_recursive;
use crate::tools::{find_workflow_tools, is_current_process_admin, silent_command};
use chrono::Local;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use walkdir::WalkDir;

struct Reporter {
    logs: Vec<String>,
    passed: usize,
    failed: usize,
}

impl Reporter {
    fn log(&mut self, msg: impl Into<String>) {
        let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), msg.into());
        println!("{line}");
        self.logs.push(line);
    }
    fn check(&mut self, cond: bool, name: &str, detail: &str) {
        if cond {
            self.passed += 1;
            self.log(format!("[PASS] {name}"));
        } else {
            self.failed += 1;
            self.log(format!("[FAIL] {name} -> {detail}"));
        }
    }
}

fn reg_run(args: &[String]) -> Result<(), String> {
    let st = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    if !st.status.success() {
        return Err(format!(
            "reg.exe failed for {args:?}: {}",
            crate::encoding::decode_text_auto(&st.stderr).trim()
        ));
    }
    Ok(())
}

fn reg_key_exists(full_key: &str) -> bool {
    silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["query", full_key])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn reg_query_value(full_key: &str, value_name: &str) -> Option<String> {
    let out = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["query", full_key, "/v", value_name])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(crate::encoding::decode_text_auto(&out.stdout))
}

fn create_synthetic_hive_tree(
    root: &Path,
    hk_base: &str,
    seed_deletables: bool,
    seed_revertables: bool,
) -> Result<(), String> {
    for d in [
        root.join(r"Windows\System32\config"),
        root.join(r"Users\Default"),
    ] {
        fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    }
    let _ = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["delete", hk_base, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let mut cmds: Vec<Vec<String>> = vec![
        vec!["add".into(), format!(r"{hk_base}\SYS\ControlSet001\Control"), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\SYS\Select"), "/v".into(), "Default".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "1".into(), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\SYS\Setup"), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\SW\Microsoft\Windows NT\CurrentVersion"), "/v".into(), "DisplayVersion".into(), "/t".into(), "REG_SZ".into(), "/d".into(), "26H2".into(), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\SW\Microsoft\Windows NT\CurrentVersion"), "/v".into(), "CurrentBuild".into(), "/t".into(), "REG_SZ".into(), "/d".into(), "26300".into(), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\DEF\Control Panel\Keyboard"), "/f".into()],
        vec!["add".into(), format!(r"{hk_base}\USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "/f".into()],
    ];

    if seed_deletables {
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}"), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\USER\Software\Microsoft\Windows\CurrentVersion\Run"), "/v".into(), "OneDriveSetup".into(), "/t".into(), "REG_SZ".into(), "/d".into(), r"C:\Windows\System32\OneDriveSetup.exe".into(), "/f".into()]);
    }
    if seed_revertables {
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Policies\Microsoft\Windows Defender"), "/v".into(), "DisableAntiSpyware".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "1".into(), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Policies\Microsoft\Windows Defender\Real-Time Protection"), "/v".into(), "DisableRealtimeMonitoring".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "1".into(), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Policies\Microsoft\Windows Defender Security Center\Notifications"), "/v".into(), "DisableNotifications".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "1".into(), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Policies\Microsoft\Windows\System"), "/v".into(), "EnableSmartScreen".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "0".into(), "/f".into()]);
        cmds.push(vec!["add".into(), format!(r"{hk_base}\SW\Policies\Microsoft\Edge"), "/v".into(), "SmartScreenEnabled".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "0".into(), "/f".into()]);
    }

    cmds.push(vec!["save".into(), format!(r"{hk_base}\SYS"), strip_win_verbatim_prefix(&root.join(r"Windows\System32\config\SYSTEM")), "/y".into()]);
    cmds.push(vec!["save".into(), format!(r"{hk_base}\SW"), strip_win_verbatim_prefix(&root.join(r"Windows\System32\config\SOFTWARE")), "/y".into()]);
    cmds.push(vec!["save".into(), format!(r"{hk_base}\DEF"), strip_win_verbatim_prefix(&root.join(r"Windows\System32\config\DEFAULT")), "/y".into()]);
    cmds.push(vec!["save".into(), format!(r"{hk_base}\USER"), strip_win_verbatim_prefix(&root.join(r"Users\Default\NTUSER.DAT")), "/y".into()]);

    for c in &cmds {
        reg_run(c)?;
    }
    let _ = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["delete", hk_base, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

fn build_all_tweaks_json(tcat: &Value, bool_val: bool, enum_overrides: &[(&str, &str)]) -> Value {
    let mut map = Map::new();
    let overrides: HashMap<&str, &str> = enum_overrides.iter().copied().collect();
    if let Some(arr) = tcat.get("tweaks").and_then(Value::as_array) {
        for entry in arr {
            let id = entry["id"].as_str().unwrap_or_default();
            if entry["type"] == "bool" {
                map.insert(id.to_string(), Value::Bool(bool_val));
            } else if entry["type"] == "enum" {
                let v = overrides
                    .get(id)
                    .copied()
                    .unwrap_or_else(|| entry["defaultValue"].as_str().unwrap_or(""));
                map.insert(id.to_string(), Value::String(v.to_string()));
            }
        }
    }
    Value::Object(map)
}

fn run_matrix_3pass_synthetic_hives(
    tmp_root: &Path,
    pid: u32,
    tweaks_cat: &Value,
    rep: &mut Reporter,
) -> Result<(), String> {
    rep.log("--- Unit 2C: 3-Pass Bidirectional Synthetic 4-Hive Matrix ---");

    // Pass 1: M-ALL-ON
    let p1_dir = tmp_root.join("matrix_all_on");
    let hk1 = format!(r"HKCU\Software\_WindsysElevM1_{pid}");
    create_synthetic_hive_tree(&p1_dir, &hk1, true, false)?;
    let mut m1_tweaks = build_all_tweaks_json(
        tweaks_cat,
        true,
        &[
            ("firewall", "enabled"),
            ("smartScreen", "enabled"),
            ("powerPlan", "ultimate"),
            ("taskbarAlign", "left"),
            ("taskbarSearchMode", "bar"),
            ("taskbarCombine", "never"),
        ],
    );
    m1_tweaks["defender"] = json!("disabled");
    let prof_on = json!({
        "deployUi": { "wtdrTakeover": true },
        "bypass": {
            "hardwareChecks": true,
            "oobeBypassNro": true,
            "preventBitLockerAutoEncrypt": true,
            "hideUnsupportedHardwareWatermark": true
        },
        "features": { "removeRecall": true, "builtinSudoMode": "newWindow" },
        "eeaRegion": { "enabled": true, "country": "DE", "syncUserGeo": true, "uninstallEdge": true },
        "likeLtsc": { "pauseFeatureUpdates": true, "targetReleaseVersion": "" },
        "securityAndTweaks": m1_tweaks
    });
    let mut p1_logs = Vec::new();
    apply_offline_registry_tweaks_with_log(&p1_dir, &prof_on, tweaks_cat, "26H2", &mut |msg| {
        p1_logs.push(msg.to_string());
    })?;
    let ucpd_blocked = |name: &str| {
        p1_logs
            .iter()
            .any(|l| l.contains("Host UCPD blocked") && l.contains(name))
    };
    {
        let g = OfflineHiveGuard::load(&p1_dir.join(r"Windows\System32\config\SYSTEM"), &format!("WF_M1_SYS_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Setup"), "CmdLine").as_deref() == Some(crate::offline_reg::WTDR_TAKEOVER_CMDLINE), "M1 SYSTEM Setup\\CmdLine", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\BitLocker"), "PreventDeviceEncryption") == Some(1), "M1 SYSTEM PreventDeviceEncryption=1", "");
        for lc in ["BypassTPMCheck", "BypassSecureBootCheck", "BypassRAMCheck", "BypassCPUCheck", "BypassStorageCheck"] {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Setup\LabConfig"), lc) == Some(1), &format!("M1 SYSTEM LabConfig\\{lc}=1"), "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Setup\MoSetup"), "AllowUpgradesWithUnsupportedTPMOrCPU") == Some(1), "M1 SYSTEM MoSetup AllowUpgrades=1", "");
        for pf in ["DomainProfile", "StandardProfile", "PublicProfile"] {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\SharedAccess\Parameters\FirewallPolicy\{pf}"), "EnableFirewall") == Some(1), &format!("M1 SYSTEM Firewall {pf}=1"), "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\Session Manager\Power"), "HiberbootEnabled") == Some(0), "M1 SYSTEM HiberbootEnabled=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\FileSystem"), "LongPathsEnabled") == Some(1), "M1 SYSTEM LongPathsEnabled=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\DiagTrack"), "Start") == Some(4), "M1 SYSTEM DiagTrack Start=4", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\SecurePipeServers\winreg"), "RemoteRegAccess") == Some(1), "M1 SYSTEM RemoteRegAccess=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\RemoteRegistry"), "Start") == Some(4), "M1 SYSTEM RemoteRegistry Start=4", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p1_dir.join(r"Windows\System32\config\SOFTWARE"), &format!("WF_M1_SW_{pid}"))?;
        let m = g.mount_name();
        let rk = g.reg_key();
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\OOBE"), "BypassNRO") == Some(1), "M1 SW BypassNRO=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Sudo"), "Enabled") == Some(1), "M1 SW Sudo=1 (newWindow)", "");
        if ucpd_blocked("DeviceRegion") {
            rep.log("[INFO] M1 SW DeviceRegion blocked by host UCPD (expected on 24H2-26H2 host)");
        } else {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"), "DeviceRegion") == Some(94), "M1 SW EEA DeviceRegion=94 (DE)", "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender"), "DisableAntiSpyware").is_none(), "M1 SW legacy defender=disabled ignored (DisableAntiSpyware absent)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender\Real-Time Protection"), "DisableRealtimeMonitoring").is_none(), "M1 SW legacy defender=disabled ignored (DisableRealtimeMonitoring absent)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender Security Center\Notifications"), "DisableNotifications").is_none(), "M1 SW legacy defender=disabled ignored (DisableNotifications absent)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\System"), "EnableSmartScreen").is_none(), "M1 SW EnableSmartScreen removed (enabled)", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer"), "SmartScreenEnabled").as_deref() == Some("Warn"), "M1 SW Explorer SmartScreenEnabled=Warn", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\System"), "FilterAdministratorToken") == Some(1), "M1 SW FilterAdministratorToken=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsCopilot"), "TurnOffWindowsCopilot") == Some(1), "M1 SW TurnOffWindowsCopilot=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsAI"), "DisableAIDataAnalysis") == Some(1), "M1 SW DisableAIDataAnalysis=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsAI"), "AllowRecallEnablement") == Some(0), "M1 SW AllowRecallEnablement=0", "");
        if ucpd_blocked("AllowNewsAndInterests") {
            rep.log("[INFO] M1 SW AllowNewsAndInterests blocked by host UCPD");
        } else {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Dsh"), "AllowNewsAndInterests") == Some(0), "M1 SW AllowNewsAndInterests=0", "");
        }
        if ucpd_blocked("DisableWidgetsOnLockScreen") {
            rep.log("[INFO] M1 SW DisableWidgetsOnLockScreen blocked by host UCPD");
        } else {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Dsh"), "DisableWidgetsOnLockScreen") == Some(1), "M1 SW DisableWidgetsOnLockScreen=1", "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Windows Search"), "EnableDynamicContentInWSB") == Some(0), "M1 SW EnableDynamicContentInWSB=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\SettingSync"), "EnableWindowsBackup") == Some(0), "M1 SW EnableWindowsBackup=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\WindowsBackupAndRestore\NodeValues"), "EnableWindowsRestore") == Some(0), "M1 SW EnableWindowsRestore=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\OneDrive"), "KFMBlockOptIn") == Some(1), "M1 SW KFMBlockOptIn=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\OOBE"), "DisablePrivacyExperience") == Some(1), "M1 SW DisablePrivacyExperience=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\DataCollection"), "PersonalDataExportedNoticeShown") == Some(1), "M1 SW PersonalDataExportedNoticeShown=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\OOBE"), "DisableVoice") == Some(1), "M1 SW OOBE DisableVoice=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\ReserveManager"), "ShippedWithReserves") == Some(0), "M1 SW ShippedWithReserves=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\ReserveManager"), "PassedPolicy") == Some(0), "M1 SW PassedPolicy=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Explorer"), "NoDriveTypeAutoRun") == Some(255), "M1 SW NoDriveTypeAutoRun=255", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Explorer"), "NoAutorun") == Some(1), "M1 SW NoAutorun=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "NoAutoplayfornonVolume") == Some(1), "M1 SW NoAutoplayfornonVolume=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "DisableSearchBoxSuggestions") == Some(1), "M1 SW DisableSearchBoxSuggestions=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer\Serialize"), "StartupDelayInMSec") == Some(0), "M1 SW StartupDelayInMSec=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Windows Error Reporting"), "Disabled") == Some(1), "M1 SW WER Disabled=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\DataCollection"), "AllowTelemetry") == Some(0), "M1 SW AllowTelemetry=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\CloudContent"), "DisableWindowsConsumerFeatures") == Some(1), "M1 SW DisableWindowsConsumerFeatures=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Psched"), "NonBestEffortLimit") == Some(0), "M1 SW NonBestEffortLimit=0", "");
        let si29 = reg_query_value(&format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons"), "29").unwrap_or_default();
        rep.check(si29.contains("REG_EXPAND_SZ") && si29.contains(r"%SystemRoot%\Blank.ico,0"), "M1 SW Shell Icons\\29 REG_EXPAND_SZ", si29.trim());
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "HideRecentlyAddedApps") == Some(1), "M1 SW HideRecentlyAddedApps=1", "");
        for ext in crate::offline_reg::PHOTO_VIEWER_FILE_ASSOCS {
            rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows Photo Viewer\Capabilities\FileAssociations"), ext).as_deref() == Some("PhotoViewer.FileAssoc.Tiff"), &format!("M1 SW PhotoViewer {ext}"), "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\AppModelUnlock"), "AllowDevelopmentWithoutDevLicense") == Some(1), "M1 SW DeveloperMode=1", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"), "{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}").as_deref() == Some(""), "M1 SW Blocked OfflineFiles", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"), "{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}").as_deref() == Some(""), "M1 SW Blocked Sharing", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate\AU"), "AutoInstallMinorUpdates") == Some(1), "M1 SW AutoInstallMinorUpdates=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate\AU"), "NoAutoRebootWithLoggedOnUsers") == Some(1), "M1 SW NoAutoRebootWithLoggedOnUsers=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\MRT"), "DontOfferThroughWUAU") == Some(1), "M1 SW DontOfferThroughWUAU=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Siuf\Rules"), "NumberOfSIUFInPeriod") == Some(0), "M1 SW NumberOfSIUFInPeriod=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\WindowsNotepad"), "DisableAIFeatures") == Some(1), "M1 SW Notepad DisableAIFeatures=1", "");
        for pv in ["DisableCocreator", "DisableGenerativeFill", "DisableImageCreator", "DisableGenerativeErase", "DisableRemoveBackground"] {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Paint"), pv) == Some(1), &format!("M1 SW Paint {pv}=1"), "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\CloudContent"), "DisableConsumerAccountStateContent") == Some(1), "M1 SW DisableConsumerAccountStateContent=1", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Explorer"), "SettingsPageVisibility").as_deref() == Some("hide:home"), "M1 SW SettingsPageVisibility=hide:home", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\GameDVR"), "AllowGameDVR") == Some(0), "M1 SW AllowGameDVR=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9"), "ACSettingIndex") == Some(0), "M1 SW S0ix AC=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9"), "DCSettingIndex") == Some(0), "M1 SW S0ix DC=0", "");
        rep.check(!reg_key_exists(&format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}")), "M1 SW DelegateFolders x64 deleted", "");
        rep.check(!reg_key_exists(&format!(r"{rk}\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}")), "M1 SW DelegateFolders WOW6432 deleted", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\DeliveryOptimization"), "DODownloadMode") == Some(0), "M1 SW DODownloadMode=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate"), "ExcludeWUDriversInQualityUpdate") == Some(1), "M1 SW ExcludeWUDriversInQualityUpdate=1", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate"), "TargetReleaseVersionInfo").as_deref() == Some("26H2"), "M1 SW LikeLTSC auto TargetReleaseVersionInfo=26H2", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p1_dir.join(r"Windows\System32\config\DEFAULT"), &format!("WF_M1_DEF_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\Keyboard"), "InitialKeyboardIndicators").as_deref() == Some("2147483650"), "M1 DEFAULT NumLock=2147483650", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Control Panel\UnsupportedHardwareNotificationCache"), "SV2") == Some(0), "M1 DEFAULT SV2=0", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").as_deref() == Some("94"), "M1 DEFAULT Geo Nation=94", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Name").as_deref() == Some("DE"), "M1 DEFAULT Geo Name=DE", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p1_dir.join(r"Users\Default\NTUSER.DAT"), &format!("WF_M1_USR_{pid}"))?;
        let m = g.mount_name();
        let rk = g.reg_key();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Run"), "OneDriveSetup").is_none(), "M1 NTUSER OneDriveSetup deleted", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\AppHost"), "EnableWebContentEvaluation") == Some(1), "M1 NTUSER SmartScreen WebContent=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "ShowCopilotButton") == Some(0), "M1 NTUSER ShowCopilotButton=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarAl") == Some(0), "M1 NTUSER TaskbarAl=0 (left)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Search"), "SearchboxTaskbarMode") == Some(2), "M1 NTUSER SearchboxTaskbarMode=2 (bar)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "ShowTaskViewButton") == Some(0), "M1 NTUSER ShowTaskViewButton=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarGlomLevel") == Some(2), "M1 NTUSER TaskbarGlomLevel=2 (never)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "MMTaskbarGlomLevel") == Some(2), "M1 NTUSER MMTaskbarGlomLevel=2 (never)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe"), "IsEnabled") == Some(0), "M1 NTUSER PhoneLink IsEnabled=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\System\GameConfigStore"), "GameDVR_Enabled") == Some(0), "M1 NTUSER GameDVR_Enabled=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\GameDVR"), "AppCaptureEnabled") == Some(0), "M1 NTUSER AppCaptureEnabled=0", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\Mouse"), "MouseSpeed").as_deref() == Some("0"), "M1 NTUSER MouseSpeed=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Classes\CLSID\{{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}}"), "System.IsPinnedToNameSpaceTree") == Some(0), "M1 NTUSER Gallery hidden", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\SearchSettings"), "IsDynamicSearchBoxEnabled") == Some(0), "M1 NTUSER IsDynamicSearchBoxEnabled=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement"), "ScoobeSystemSettingEnabled") == Some(0), "M1 NTUSER ScoobeSystemSettingEnabled=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "Start_AccountNotifications") == Some(0), "M1 NTUSER Start_AccountNotifications=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "ShowCloudFilesInQuickAccess") == Some(0), "M1 NTUSER ShowCloudFilesInQuickAccess=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "ShowRecommendations") == Some(0), "M1 NTUSER ShowRecommendations=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "ShowSyncProviderNotifications") == Some(0), "M1 NTUSER ShowSyncProviderNotifications=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Clipboard"), "EnableClipboardHistory") == Some(1), "M1 NTUSER EnableClipboardHistory=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Multimedia\Audio"), "UserDuckingPreference") == Some(3), "M1 NTUSER UserDuckingPreference=3", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\Keyboard"), "InitialKeyboardIndicators").as_deref() == Some("2"), "M1 NTUSER NumLock=2", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").as_deref() == Some("94"), "M1 NTUSER Geo Nation=94", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Software\Classes\CLSID\{{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}}\InprocServer32"), "").as_deref() == Some(""), "M1 NTUSER ClassicContextMenu default=''", "");
        let lnk_q = reg_query_value(&format!(r"{rk}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "Link").unwrap_or_default();
        rep.check(lnk_q.contains("REG_BINARY") && lnk_q.contains("00000000"), "M1 NTUSER Explorer\\Link REG_BINARY 00000000", lnk_q.trim());
        g.unload()?;
    }

    // Pass 2: M-ALL-OFF (zero leakage + smartScreen without GPO lock + preserve deletables + Defender untouched)
    let p2_dir = tmp_root.join("matrix_all_off");
    let hk2 = format!(r"HKCU\Software\_WindsysElevM2_{pid}");
    create_synthetic_hive_tree(&p2_dir, &hk2, true, false)?;
    let prof_off = json!({
        "deployUi": { "wtdrTakeover": false },
        "bypass": {
            "hardwareChecks": false,
            "oobeBypassNro": false,
            "preventBitLockerAutoEncrypt": false,
            "hideUnsupportedHardwareWatermark": false
        },
        "features": { "removeRecall": false, "builtinSudoMode": "off" },
        "eeaRegion": { "mode": "off", "enabled": false, "country": "IE", "syncUserGeo": false, "uninstallEdge": false },
        "likeLtsc": { "pauseFeatureUpdates": false, "targetReleaseVersion": "" },
        "securityAndTweaks": build_all_tweaks_json(
            tweaks_cat,
            false,
            &[
                ("firewall", "disabled_profiles"),
                ("smartScreen", "disabled"),
                ("powerPlan", "balanced"),
                ("taskbarAlign", "center"),
                ("taskbarSearchMode", "hide"),
                ("taskbarCombine", "whenFull")
            ]
        )
    });
    apply_offline_registry_tweaks_with_log(&p2_dir, &prof_off, tweaks_cat, "26H2", &mut |_| {})?;
    {
        let g = OfflineHiveGuard::load(&p2_dir.join(r"Windows\System32\config\SYSTEM"), &format!("WF_M2_SYS_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Setup"), "CmdLine").is_none(), "M2 SYSTEM CmdLine absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\BitLocker"), "PreventDeviceEncryption").is_none(), "M2 SYSTEM BitLocker absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Setup\LabConfig"), "BypassTPMCheck").is_none(), "M2 SYSTEM LabConfig absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\SharedAccess\Parameters\FirewallPolicy\DomainProfile"), "EnableFirewall") == Some(0), "M2 SYSTEM Firewall=0 (disabled_profiles)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\Session Manager\Power"), "HiberbootEnabled").is_none(), "M2 SYSTEM HiberbootEnabled absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\FileSystem"), "LongPathsEnabled").is_none(), "M2 SYSTEM LongPathsEnabled absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\DiagTrack"), "Start").is_none(), "M2 SYSTEM DiagTrack absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\RemoteRegistry"), "Start").is_none(), "M2 SYSTEM RemoteRegistry absent", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p2_dir.join(r"Windows\System32\config\SOFTWARE"), &format!("WF_M2_SW_{pid}"))?;
        let m = g.mount_name();
        let rk = g.reg_key();
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\OOBE"), "BypassNRO").is_none(), "M2 SW BypassNRO absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Sudo"), "Enabled") == Some(0), "M2 SW Sudo=0 (off)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"), "DeviceRegion").is_none(), "M2 SW DeviceRegion absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender"), "DisableAntiSpyware").is_none(), "M2 SW DisableAntiSpyware absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender\Real-Time Protection"), "DisableRealtimeMonitoring").is_none(), "M2 SW DisableRealtimeMonitoring absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender Security Center\Notifications"), "DisableNotifications").is_none(), "M2 SW DisableNotifications absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\System"), "EnableSmartScreen").is_none(), "M2 SW EnableSmartScreen absent (no GPO lock)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Edge"), "SmartScreenEnabled") == Some(0), "M2 SW Edge SmartScreenEnabled=0", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer"), "SmartScreenEnabled").as_deref() == Some("Off"), "M2 SW SmartScreenEnabled=Off", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsCopilot"), "TurnOffWindowsCopilot").is_none(), "M2 SW Copilot policy absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsAI"), "DisableAIDataAnalysis").is_none(), "M2 SW Recall policy absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\SettingSync"), "EnableWindowsBackup").is_none(), "M2 SW WindowsBackup absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate"), "TargetReleaseVersion").is_none(), "M2 SW LikeLTSC absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\DeliveryOptimization"), "DODownloadMode").is_none(), "M2 SW DODownloadMode absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Psched"), "NonBestEffortLimit").is_none(), "M2 SW Psched absent", "");
        rep.check(reg_key_exists(&format!(r"{rk}\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}")), "M2 SW DelegateFolders x64 preserved", "");
        rep.check(reg_key_exists(&format!(r"{rk}\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}}")), "M2 SW DelegateFolders WOW6432 preserved", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p2_dir.join(r"Windows\System32\config\DEFAULT"), &format!("WF_M2_DEF_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\Keyboard"), "InitialKeyboardIndicators").is_none(), "M2 DEFAULT NumLock absent", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").is_none(), "M2 DEFAULT Geo absent", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p2_dir.join(r"Users\Default\NTUSER.DAT"), &format!("WF_M2_USR_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Run"), "OneDriveSetup").is_some(), "M2 NTUSER OneDriveSetup preserved", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\AppHost"), "EnableWebContentEvaluation") == Some(0), "M2 NTUSER WebContentEval=0", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarAl") == Some(1), "M2 NTUSER TaskbarAl=1 (center)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Search"), "SearchboxTaskbarMode") == Some(0), "M2 NTUSER SearchboxTaskbarMode=0 (hide)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Search"), "SearchboxTaskbarModeCache") == Some(1), "M2 NTUSER SearchboxTaskbarModeCache=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarGlomLevel") == Some(1), "M2 NTUSER TaskbarGlomLevel=1 (whenFull)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "MMTaskbarGlomLevel") == Some(1), "M2 NTUSER MMTaskbarGlomLevel=1 (whenFull)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "HideFileExt").is_none(), "M2 NTUSER HideFileExt absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Clipboard"), "EnableClipboardHistory").is_none(), "M2 NTUSER ClipboardHistory absent", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement"), "ScoobeSystemSettingEnabled").is_none(), "M2 NTUSER Scoobe absent", "");
        g.unload()?;
    }

    // Pass 3: M-ENUM-ALT (SE full EEA forces syncUserGeo=true, disableInput sudo, smartScreen enabled revert, default align, iconAndLabel, always combine)
    let p3_dir = tmp_root.join("matrix_enum_alt");
    let hk3 = format!(r"HKCU\Software\_WindsysElevM3_{pid}");
    create_synthetic_hive_tree(&p3_dir, &hk3, false, true)?;
    let prof_alt = json!({
        "features": { "removeRecall": false, "builtinSudoMode": "disableInput" },
        "eeaRegion": { "enabled": true, "country": "SE", "syncUserGeo": false, "uninstallEdge": false },
        "securityAndTweaks": build_all_tweaks_json(
            tweaks_cat,
            false,
            &[
                ("firewall", "enabled"),
                ("smartScreen", "enabled"),
                ("taskbarAlign", "default"),
                ("taskbarSearchMode", "iconAndLabel"),
                ("taskbarCombine", "always")
            ]
        )
    });
    let mut p3_logs = Vec::new();
    apply_offline_registry_tweaks_with_log(&p3_dir, &prof_alt, tweaks_cat, "26H2", &mut |msg| {
        p3_logs.push(msg.to_string());
    })?;
    {
        let g = OfflineHiveGuard::load(&p3_dir.join(r"Windows\System32\config\SOFTWARE"), &format!("WF_M3_SW_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Sudo"), "Enabled") == Some(2), "M3 SW Sudo=2 (disableInput)", "");
        if p3_logs.iter().any(|l| l.contains("Host UCPD blocked") && l.contains("DeviceRegion")) {
            rep.log("[INFO] M3 SW DeviceRegion=221 blocked by host UCPD");
        } else {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"), "DeviceRegion") == Some(221), "M3 SW DeviceRegion=221 (SE)", "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\System"), "EnableSmartScreen").is_none(), "M3 SW EnableSmartScreen removed", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Edge"), "SmartScreenEnabled").is_none(), "M3 SW Edge SmartScreenEnabled removed", "");
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer"), "SmartScreenEnabled").as_deref() == Some("Warn"), "M3 SW SmartScreenEnabled=Warn", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p3_dir.join(r"Windows\System32\config\DEFAULT"), &format!("WF_M3_DEF_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").as_deref() == Some("221"), "M3 DEFAULT Geo=221 forced in full EEA", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p3_dir.join(r"Users\Default\NTUSER.DAT"), &format!("WF_M3_USR_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").as_deref() == Some("221"), "M3 NTUSER Geo=221 forced in full EEA", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\AppHost"), "EnableWebContentEvaluation") == Some(1), "M3 NTUSER WebContentEval=1", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarAl").is_none(), "M3 NTUSER TaskbarAl absent (default)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Search"), "SearchboxTaskbarMode") == Some(3), "M3 NTUSER SearchboxTaskbarMode=3 (iconAndLabel)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "TaskbarGlomLevel") == Some(0), "M3 NTUSER TaskbarGlomLevel=0 (always)", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "MMTaskbarGlomLevel") == Some(0), "M3 NTUSER MMTaskbarGlomLevel=0 (always)", "");
        g.unload()?;
    }

    // Pass 4: M-EDGE-ONLY (temporary IE=68 written, Geo untouched, 6 eea_benefits unlocked)
    let p4_dir = tmp_root.join("matrix_edge_only");
    let hk4 = format!(r"HKCU\Software\_WindsysElevM4_{pid}");
    create_synthetic_hive_tree(&p4_dir, &hk4, false, false)?;
    let prof_eo = json!({
        "eeaRegion": { "mode": "edge_only", "enabled": false, "country": "DE", "syncUserGeo": true, "uninstallEdge": false },
        "securityAndTweaks": build_all_tweaks_json(
            tweaks_cat,
            false,
            &[
                ("firewall", "disabled_profiles"),
                ("smartScreen", "disabled"),
                ("taskbarAlign", "default"),
                ("taskbarSearchMode", "iconOnly"),
                ("taskbarCombine", "default")
            ]
        )
    });
    let mut p4_logs = Vec::new();
    apply_offline_registry_tweaks_with_log(&p4_dir, &prof_eo, tweaks_cat, "26H2", &mut |msg| {
        p4_logs.push(msg.to_string());
    })?;
    {
        let g = OfflineHiveGuard::load(&p4_dir.join(r"Windows\System32\config\SOFTWARE"), &format!("WF_M4_SW_{pid}"))?;
        let m = g.mount_name();
        if p4_logs.iter().any(|l| l.contains("Host UCPD blocked") && l.contains("DeviceRegion")) {
            rep.log("[INFO] M4 SW temp DeviceRegion=68 blocked by host UCPD");
        } else {
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion"), "DeviceRegion") == Some(68), "M4 SW edge_only temp DeviceRegion=68 (IE)", "");
        }
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Dsh"), "DisableWidgetsOnLockScreen").is_none(), "M4 SW edge_only does not force lock widgets", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p4_dir.join(r"Windows\System32\config\DEFAULT"), &format!("WF_M4_DEF_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").is_none(), "M4 DEFAULT Geo absent in edge_only", "");
        g.unload()?;
    }
    {
        let g = OfflineHiveGuard::load(&p4_dir.join(r"Users\Default\NTUSER.DAT"), &format!("WF_M4_USR_{pid}"))?;
        let m = g.mount_name();
        rep.check(read_hklm_reg_sz(&format!(r"{m}\Control Panel\International\Geo"), "Nation").is_none(), "M4 NTUSER Geo absent in edge_only", "");
        rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement"), "ScoobeSystemSettingEnabled").is_none(), "M4 NTUSER Scoobe not forced in edge_only", "");
        g.unload()?;
    }

    Ok(())
}

/// Real elevated synthetic WIM pipeline self-test (replaces scripts\Test-ElevatedPipeline.ps1).
pub fn run_elevated_self_test(
    repo_root: &Path,
    log_path: Option<&Path>,
    done_marker: Option<&Path>,
) -> Result<(), String> {
    let mut rep = Reporter {
        logs: Vec::new(),
        passed: 0,
        failed: 0,
    };

    if !is_current_process_admin() {
        let err = "ERROR: elevated self-test requires Administrator privileges.".to_string();
        rep.log(err.clone());
        if let Some(lp) = log_path {
            let _ = write_text_utf8_nobom(lp, &format!("{}\r\n", rep.logs.join("\r\n")));
        }
        if let Some(dm) = done_marker {
            let _ = fs::write(dm, "1");
        }
        return Err(err);
    }

    let tools = find_workflow_tools(repo_root);
    let wimlib = tools
        .wimlib_path
        .clone()
        .ok_or_else(|| "wimlib-imagex.exe is required for elevated self-test.".to_string())?;
    let dism = tools
        .dism_path
        .clone()
        .ok_or_else(|| "dism.exe is required for elevated self-test.".to_string())?;

    let pid = std::process::id();
    let tmp_root = std::env::temp_dir().join(format!("ws_elev_rust_{pid}"));
    let src_dir = tmp_root.join("src");
    let mount_dir = tmp_root.join("mount");
    let stage_dir = tmp_root.join("rendered");
    let src_wim = tmp_root.join("test_src.wim");
    let out_wim = tmp_root.join("test_out.wim");
    let out_esd = tmp_root.join("test_out.esd");
    let hk_base = format!(r"HKCU\Software\_WindsysElevHiveTmp_{pid}");

    let test_res = (|| -> Result<(), String> {
        rep.log("=== Windsys Rust Elevated Pipeline Verification ===");
        let tweaks_cat = read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml"))?;

        // Unit 2C: 3-pass bidirectional synthetic 4-hive matrix
        run_matrix_3pass_synthetic_hives(&tmp_root, pid, &tweaks_cat, &mut rep)?;

        // Existing DISM mount/commit + multi-volume ESD integration check
        for d in [
            src_dir.join(r"Windows\Panther"),
            src_dir.join(r"Windsys_Setup\WTDR"),
            mount_dir.clone(),
        ] {
            fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        }
        create_synthetic_hive_tree(&src_dir, &hk_base, false, false)?;
        fs::write(src_dir.join(r"Windsys_Setup\WTDR\marker.txt"), "windsys-elev-test").map_err(|e| e.to_string())?;

        let st_cap = silent_command(&wimlib)
            .args(["capture", &strip_win_verbatim_prefix(&src_dir), &strip_win_verbatim_prefix(&src_wim), "SyntheticWin11", "--no-acls"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .status()
            .map_err(|e| e.to_string())?;
        if !st_cap.success() {
            return Err("wimlib capture failed".into());
        }
        let st_mnt = silent_command(&dism)
            .args([
                "/Mount-Image",
                &format!("/ImageFile:{}", strip_win_verbatim_prefix(&src_wim)),
                "/Index:1",
                &format!("/MountDir:{}", strip_win_verbatim_prefix(&mount_dir)),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .status()
            .map_err(|e| e.to_string())?;
        rep.check(st_mnt.success(), "DISM /Mount-Image succeeded", "");
        if !st_mnt.success() {
            return Err("DISM mount failed".into());
        }
        let mut guard = DismMountGuard::new(
            dism.clone(),
            mount_dir.clone(),
            src_wim.clone(),
            1,
            Some(wimlib.clone()),
        );

        let off_ver = get_offline_windows_display_version(&mount_dir)?;
        rep.check(
            off_ver.display_version == "26H2" && off_ver.current_build == "26300",
            "Get-OfflineWindowsDisplayVersion reads 26H2 / 26300",
            &format!("{}/{}", off_ver.display_version, off_ver.current_build),
        );

        let mut ltsc = read_yaml_as_json(&repo_root.join(r"profiles\pro-ltsc-like.yaml"))?;
        ltsc["securityAndTweaks"]["disableReservedStorage"] = json!(true);
        ltsc["securityAndTweaks"]["enableClassicContextMenu"] = json!(true);
        ltsc["securityAndTweaks"]["removeShortcutArrow"] = json!(true);
        ltsc["securityAndTweaks"]["enablePhotoViewer"] = json!(true);
        ltsc["securityAndTweaks"]["enableDeveloperMode"] = json!(true);
        ltsc["securityAndTweaks"]["msPinyinFuzzyInput"] = json!(true);
        let blank_ico_dir = mount_dir.join("Windows");
        fs::create_dir_all(&blank_ico_dir).map_err(|e| e.to_string())?;
        let blank_ico_path = blank_ico_dir.join("Blank.ico");
        fs::write(&blank_ico_path, crate::offline_reg::build_transparent_ico_16x16()).map_err(|e| e.to_string())?;
        let blank_ico_len = fs::metadata(&blank_ico_path).map(|m| m.len()).unwrap_or(0);
        rep.check(blank_ico_len == 1350, "Windows\\Blank.ico written (1350 bytes)", &blank_ico_len.to_string());
        apply_offline_registry_tweaks_with_log(
            &mount_dir,
            &ltsc,
            &tweaks_cat,
            &off_ver.display_version,
            &mut |msg| println!("{msg}"),
        )?;
        let _ = apply_boot_wim_labconfig(&mount_dir)?;
        rep.check(true, "apply_offline_registry_tweaks & apply_boot_wim_labconfig succeeded", "");

        let packs_cat = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
        let mut vars = HashMap::new();
        vars.insert("buildver".into(), "26300.0".into());
        vars.insert("code".into(), "LTSC".into());
        vars.insert("edition".into(), "Professional".into());
        vars.insert("arch".into(), "X64".into());
        let rendered = render_workflow_artifacts(&stage_dir, &ltsc, &tweaks_cat, &packs_cat, &repo_root.join(r"assets\packs"), &vars, "26H2", false)?;
        rep.check(!rendered.common_dir.join(r"Windsys_Setup\tis\config.ini").exists(), "M2 cutover: tis\\config.ini not emitted in stage", "");
        let sysopt_stage = fs::read_to_string(rendered.common_dir.join(r"Windsys_Setup\WTDR\WTDR_SysOpt.ini")).unwrap_or_default();
        rep.check(sysopt_stage.contains("OffHiber=\r\n"), "M2 cutover: WTDR_SysOpt.ini leaves OffHiber empty", "");
        rep.check(repo_root.join(r"runtime\wtdr\WindsysTakeover.exe").is_file(), "runtime\\wtdr\\WindsysTakeover.exe present", "");

        let v1 = &rendered.volumes[0];
        let v2 = &rendered.volumes[1];
        copy_dir_recursive(&v1.dir, &mount_dir)?;
        let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini")).ok();
        let sentinel = sentinel_bytes.as_deref().map(|b| (r"\Windsys_Setup\WTDR\WTDR_Config.ini", b));
        let cancel = Arc::new(AtomicBool::new(false));
        guard.unmount_commit(None, "", 0.0, 0.0, sentinel, &cancel, &mut |_| {})?;
        rep.check(true, "DISM /Unmount-Image /Commit succeeded", "");

        let st1 = silent_command(&wimlib).args(["export", &strip_win_verbatim_prefix(&src_wim), "1", &strip_win_verbatim_prefix(&out_wim), &v1.name, &v1.description, "--compress=LZX"]).status().map_err(|e| e.to_string())?;
        let st2 = silent_command(&wimlib).args(["export", &strip_win_verbatim_prefix(&src_wim), "1", &strip_win_verbatim_prefix(&out_wim), &v2.name, &v2.description, "--compress=LZX"]).status().map_err(|e| e.to_string())?;
        if !st1.success() || !st2.success() {
            return Err("wimlib multi-volume export failed".into());
        }
        let mut cmds = Vec::new();
        for e in WalkDir::new(&v2.dir).into_iter().filter_map(Result::ok) {
            if e.file_type().is_file() {
                let rel = e.path().strip_prefix(&v2.dir).map_err(|er| er.to_string())?.to_string_lossy().replace('/', "\\");
                cmds.push(format!("add \"{}\" \"\\{rel}\"", strip_win_verbatim_prefix(e.path())));
            }
        }
        let script_body = format!("{}\r\n", cmds.join("\r\n"));
        let upd = run_tracked_command(&wimlib, &["update".into(), strip_win_verbatim_prefix(&out_wim), "2".into()], Some(script_body.as_bytes()), None, "", 0.0, 0.0, "", false, &cancel, &mut |_| {})?;
        if upd.exit_code != 0 {
            return Err("wimlib update vol2 failed".into());
        }
        let st_opt = silent_command(&wimlib).args(["optimize", &strip_win_verbatim_prefix(&out_wim), "--recompress"]).status().map_err(|e| e.to_string())?;
        let st_esd = silent_command(&wimlib).args(["export", &strip_win_verbatim_prefix(&out_wim), "all", &strip_win_verbatim_prefix(&out_esd), "--solid"]).status().map_err(|e| e.to_string())?;
        if !st_opt.success() || !st_esd.success() {
            return Err("wimlib optimize or solid ESD export failed".into());
        }

        let v1_cfg = silent_command(&wimlib).args(["extract", &strip_win_verbatim_prefix(&out_esd), "1", r"\Windsys_Setup\WTDR\WTDR_Config.ini", "--to-stdout"]).output().map_err(|e| e.to_string())?;
        let v2_cfg = silent_command(&wimlib).args(["extract", &strip_win_verbatim_prefix(&out_esd), "2", r"\Windsys_Setup\WTDR\WTDR_Config.ini", "--to-stdout"]).output().map_err(|e| e.to_string())?;
        let re_adm1 = Regex::new(r"(?m)^AdminUser=1\r?$").unwrap();
        let re_adm0 = Regex::new(r"(?m)^AdminUser=\r?$").unwrap();
        rep.check(re_adm1.is_match(&String::from_utf8_lossy(&v1_cfg.stdout)), "ESD Vol 1 has AdminUser=1", "");
        rep.check(re_adm0.is_match(&String::from_utf8_lossy(&v2_cfg.stdout)), "ESD Vol 2 has AdminUser= (empty)", "");
        let v1_cfg_str = String::from_utf8_lossy(&v1_cfg.stdout);
        rep.check(!v1_cfg_str.contains("tis.exe") && !v1_cfg_str.contains("RunDll32.exe") && !v1_cfg_str.contains("-Phase PreTis"), "ESD Vol 1 WTDR_Config.ini uses native path without tis.exe/PreTis/RunDll32", "");

        rep.log(format!("ELEVATED RESULT: {} passed, {} failed", rep.passed, rep.failed));
        Ok(())
    })();

    let _ = silent_command(crate::tools::system32_exe("reg.exe")).args(["delete", &hk_base, "/f"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = fs::remove_dir_all(&tmp_root);

    let exit_ok = test_res.is_ok() && rep.failed == 0;
    if let Err(ref e) = test_res {
        rep.log(format!("EXCEPTION: {e}"));
    }
    if let Some(lp) = log_path {
        let _ = write_text_utf8_nobom(lp, &format!("{}\r\n", rep.logs.join("\r\n")));
    }
    if let Some(dm) = done_marker {
        let _ = fs::write(dm, if exit_ok { "0" } else { "1" });
    }
    if exit_ok {
        Ok(())
    } else {
        Err(test_res.err().unwrap_or_else(|| format!("{} elevated checks failed", rep.failed)))
    }
}
