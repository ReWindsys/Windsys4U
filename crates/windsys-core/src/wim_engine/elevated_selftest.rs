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
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use walkdir::WalkDir;

/// Real elevated synthetic WIM pipeline self-test (replaces scripts\Test-ElevatedPipeline.ps1).
pub fn run_elevated_self_test(
    repo_root: &Path,
    log_path: Option<&Path>,
    done_marker: Option<&Path>,
) -> Result<(), String> {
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
        for d in [
            src_dir.join(r"Windows\System32\config"),
            src_dir.join(r"Users\Default"),
            src_dir.join(r"Windows\Panther"),
            src_dir.join(r"Windsys_Setup\WTDR"),
            mount_dir.clone(),
        ] {
            fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        }

        for args in [
            vec!["add".into(), format!(r"{hk_base}\SYS\ControlSet001\Control"), "/f".into()],
            vec!["add".into(), format!(r"{hk_base}\SYS\Select"), "/v".into(), "Default".into(), "/t".into(), "REG_DWORD".into(), "/d".into(), "1".into(), "/f".into()],
            vec!["add".into(), format!(r"{hk_base}\SYS\Setup"), "/f".into()],
            vec!["save".into(), format!(r"{hk_base}\SYS"), strip_win_verbatim_prefix(&src_dir.join(r"Windows\System32\config\SYSTEM")), "/y".into()],
            vec!["add".into(), format!(r"{hk_base}\SW\Microsoft\Windows NT\CurrentVersion"), "/v".into(), "DisplayVersion".into(), "/t".into(), "REG_SZ".into(), "/d".into(), "26H2".into(), "/f".into()],
            vec!["add".into(), format!(r"{hk_base}\SW\Microsoft\Windows NT\CurrentVersion"), "/v".into(), "CurrentBuild".into(), "/t".into(), "REG_SZ".into(), "/d".into(), "26300".into(), "/f".into()],
            vec!["save".into(), format!(r"{hk_base}\SW"), strip_win_verbatim_prefix(&src_dir.join(r"Windows\System32\config\SOFTWARE")), "/y".into()],
            vec!["add".into(), format!(r"{hk_base}\DEF\Control Panel\Keyboard"), "/f".into()],
            vec!["save".into(), format!(r"{hk_base}\DEF"), strip_win_verbatim_prefix(&src_dir.join(r"Windows\System32\config\DEFAULT")), "/y".into()],
            vec!["add".into(), format!(r"{hk_base}\USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "/f".into()],
            vec!["save".into(), format!(r"{hk_base}\USER"), strip_win_verbatim_prefix(&src_dir.join(r"Users\Default\NTUSER.DAT")), "/y".into()],
        ] {
            let st = silent_command(crate::tools::system32_exe("reg.exe")).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| e.to_string())?;
            if !st.success() {
                return Err(format!("reg.exe failed for {args:?}"));
            }
        }
        let _ = silent_command(crate::tools::system32_exe("reg.exe")).args(["delete", &hk_base, "/f"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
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

        let tweaks_cat = read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml"))?;
        let mut ltsc = read_yaml_as_json(&repo_root.join(r"profiles\pro-ltsc-like.yaml"))?;
        ltsc["securityAndTweaks"]["disableReservedStorage"] = serde_json::json!(true);
        ltsc["securityAndTweaks"]["enableClassicContextMenu"] = serde_json::json!(true);
        ltsc["securityAndTweaks"]["removeShortcutArrow"] = serde_json::json!(true);
        ltsc["securityAndTweaks"]["enablePhotoViewer"] = serde_json::json!(true);
        ltsc["securityAndTweaks"]["enableDeveloperMode"] = serde_json::json!(true);
        ltsc["securityAndTweaks"]["msPinyinFuzzyInput"] = serde_json::json!(true);
        let blank_ico_dir = mount_dir.join("Windows");
        fs::create_dir_all(&blank_ico_dir).map_err(|e| e.to_string())?;
        let blank_ico_path = blank_ico_dir.join("Blank.ico");
        fs::write(&blank_ico_path, crate::offline_reg::build_transparent_ico_16x16()).map_err(|e| e.to_string())?;
        let blank_ico_len = fs::metadata(&blank_ico_path).map(|m| m.len()).unwrap_or(0);
        rep.check(blank_ico_len == 1150, "Windows\\Blank.ico written (1150 bytes)", &blank_ico_len.to_string());
        apply_offline_registry_tweaks_with_log(
            &mount_dir,
            &ltsc,
            &tweaks_cat,
            &off_ver.display_version,
            &mut |msg| println!("{msg}"),
        )?;
        let _ = apply_boot_wim_labconfig(&mount_dir)?;
        rep.check(true, "apply_offline_registry_tweaks & apply_boot_wim_labconfig succeeded", "");

        {
            let g = OfflineHiveGuard::load(&mount_dir.join(r"Windows\System32\config\SYSTEM"), &format!("WF_CHK_SYS_{pid}"))?;
            let m = g.mount_name();
            let cmdline = read_hklm_reg_sz(&format!(r"{m}\Setup"), "CmdLine").unwrap_or_default();
            rep.check(
                cmdline == crate::offline_reg::WTDR_TAKEOVER_CMDLINE,
                "SYSTEM Setup\\CmdLine injected (WindsysTakeover.exe)",
                &cmdline,
            );
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\BitLocker"), "PreventDeviceEncryption") == Some(1), "SYSTEM BitLocker PreventDeviceEncryption=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Setup\LabConfig"), "BypassTPMCheck") == Some(1), "SYSTEM LabConfig BypassTPMCheck=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\SharedAccess\Parameters\FirewallPolicy\DomainProfile"), "EnableFirewall") == Some(0), "SYSTEM Firewall DomainProfile EnableFirewall=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\FileSystem"), "LongPathsEnabled") == Some(1), "SYSTEM FileSystem LongPathsEnabled=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\DiagTrack"), "Start") == Some(4), "SYSTEM Services\\DiagTrack Start=4", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Control\SecurePipeServers\winreg"), "RemoteRegAccess") == Some(1), "SYSTEM winreg RemoteRegAccess=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\ControlSet001\Services\RemoteRegistry"), "Start") == Some(4), "SYSTEM Services\\RemoteRegistry Start=4", "");
            g.unload()?;
        }
        {
            let g = OfflineHiveGuard::load(&mount_dir.join(r"Windows\System32\config\SOFTWARE"), &format!("WF_CHK_SW_{pid}"))?;
            let m = g.mount_name();
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\OOBE"), "BypassNRO") == Some(1), "SOFTWARE OOBE BypassNRO=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Sudo"), "Enabled") == Some(3), "SOFTWARE native sudo Enabled=3", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsAI"), "DisableAIDataAnalysis") == Some(1), "SOFTWARE Recall DisableAIDataAnalysis=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\System"), "FilterAdministratorToken") == Some(1), "SOFTWARE FilterAdministratorToken=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\ReserveManager"), "ShippedWithReserves") == Some(0), "SOFTWARE ReserveManager ShippedWithReserves=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\ReserveManager"), "PassedPolicy") == Some(0), "SOFTWARE ReserveManager PassedPolicy=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Explorer"), "NoDriveTypeAutoRun") == Some(255), "SOFTWARE NoDriveTypeAutoRun=255", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Policies\Explorer"), "NoAutorun") == Some(1), "SOFTWARE NoAutorun=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "NoAutoplayfornonVolume") == Some(1), "SOFTWARE NoAutoplayfornonVolume=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "DisableSearchBoxSuggestions") == Some(1), "SOFTWARE DisableSearchBoxSuggestions=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\DeliveryOptimization"), "DODownloadMode") == Some(0), "SOFTWARE DeliveryOptimization DODownloadMode=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender\Real-Time Protection"), "DisableRealtimeMonitoring").is_none(), "SOFTWARE Defender DisableRealtimeMonitoring absent", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows Defender Security Center\Notifications"), "DisableNotifications").is_none(), "SOFTWARE Defender Security Center DisableNotifications absent", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Windows Error Reporting"), "LoggingDisabled") == Some(1), "SOFTWARE WER LoggingDisabled=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Psched"), "NonBestEffortLimit") == Some(0), "SOFTWARE Psched NonBestEffortLimit=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"), "{20D04FE0-3AEA-1069-A2D8-08002B30309D}") == Some(0), "SOFTWARE ThisPC desktop icon enabled", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"), "{59031a47-3f72-44a7-89c5-5595fe6b30ee}") == Some(0), "SOFTWARE UserFolder desktop icon enabled", "");
            let shell_icon_29 = read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons"), "29").unwrap_or_default();
            rep.check(shell_icon_29 == r"%SystemRoot%\Blank.ico,0", "SOFTWARE Shell Icons\\29 = %SystemRoot%\\Blank.ico,0", &shell_icon_29);
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\Explorer"), "HideRecentlyAddedApps") == Some(1), "SOFTWARE HideRecentlyAddedApps=1", "");
            let pv_png = read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows Photo Viewer\Capabilities\FileAssociations"), ".png").unwrap_or_default();
            rep.check(pv_png == "PhotoViewer.FileAssoc.Tiff", "SOFTWARE PhotoViewer .png assoc set", &pv_png);
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Microsoft\Windows\CurrentVersion\AppModelUnlock"), "AllowDevelopmentWithoutDevLicense") == Some(1), "SOFTWARE DeveloperMode enabled", "");
            let blk_off = read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"), "{474C98EE-CF3D-41f5-80E3-4AAB0AB04301}");
            let blk_shr = read_hklm_reg_sz(&format!(r"{m}\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked"), "{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}");
            rep.check(blk_off.as_deref() == Some(""), "SOFTWARE Shell Extensions\\Blocked OfflineFiles", &format!("{blk_off:?}"));
            rep.check(blk_shr.as_deref() == Some(""), "SOFTWARE Shell Extensions\\Blocked Sharing", &format!("{blk_shr:?}"));
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate\AU"), "AutoInstallMinorUpdates") == Some(1), "SOFTWARE WU AutoInstallMinorUpdates=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate\AU"), "NoAutoRebootWithLoggedOnUsers") == Some(1), "SOFTWARE WU NoAutoRebootWithLoggedOnUsers=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Policies\Microsoft\MRT"), "DontOfferThroughWUAU") == Some(1), "SOFTWARE MRT DontOfferThroughWUAU=1", "");
            let trv = read_hklm_reg_sz(&format!(r"{m}\Policies\Microsoft\Windows\WindowsUpdate"), "TargetReleaseVersionInfo").unwrap_or_default();
            rep.check(trv == "26H2", "SOFTWARE LikeLTSC TargetReleaseVersionInfo=26H2", &trv);
            g.unload()?;
        }
        {
            let g = OfflineHiveGuard::load(&mount_dir.join(r"Windows\System32\config\DEFAULT"), &format!("WF_CHK_DEF_{pid}"))?;
            let m = g.mount_name();
            let ik = read_hklm_reg_sz(&format!(r"{m}\Control Panel\Keyboard"), "InitialKeyboardIndicators").unwrap_or_default();
            rep.check(ik == "2147483650", "DEFAULT InitialKeyboardIndicators=2147483650", &ik);
            g.unload()?;
        }
        {
            let g = OfflineHiveGuard::load(&mount_dir.join(r"Users\Default\NTUSER.DAT"), &format!("WF_CHK_USR_{pid}"))?;
            let m = g.mount_name();
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "HideFileExt") == Some(0), "NTUSER.DAT HideFileExt=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Control Panel\UnsupportedHardwareNotificationCache"), "SV2") == Some(0), "NTUSER.DAT UnsupportedHardwareNotificationCache SV2=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "ShowRecent") == Some(0), "NTUSER.DAT Explorer ShowRecent=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "ShowFrequent") == Some(0), "NTUSER.DAT Explorer ShowFrequent=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "LaunchTo") == Some(1), "NTUSER.DAT Explorer LaunchTo=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), "Start_NotifyNewApps") == Some(0), "NTUSER.DAT Explorer Start_NotifyNewApps=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"), "{20D04FE0-3AEA-1069-A2D8-08002B30309D}") == Some(0), "NTUSER.DAT ThisPC desktop icon enabled", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"), "{59031a47-3f72-44a7-89c5-5595fe6b30ee}") == Some(0), "NTUSER.DAT UserFolder desktop icon enabled", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\InputMethod\Settings\CHS"), "Default Mode") == Some(1), "NTUSER.DAT MSPinyin Default Mode=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\InputMethod\Settings\CHS"), "Enable Auto Correction") == Some(1), "NTUSER.DAT MSPinyin Enable Auto Correction=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\InputMethod\Settings\CHS"), "Enable Fuzzy Input") == Some(1), "NTUSER.DAT MSPinyin Enable Fuzzy Input=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\InputMethod\Settings\CHS"), "EnableSmartFuzzyPinyin") == Some(1), "NTUSER.DAT MSPinyin EnableSmartFuzzyPinyin=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\CTF\LangBar\ItemState\{{ED9D5450-EBE6-4255-8289-F8A31E687228}}"), "DemoteLevel") == Some(3), "NTUSER.DAT LangBar Help DemoteLevel=3", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\CTF\LangBar"), "ShowStatus") == Some(4), "NTUSER.DAT LangBar ShowStatus=4", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\CTF\LangBar"), "ExtraIconsOnMinimized") == Some(0), "NTUSER.DAT LangBar ExtraIconsOnMinimized=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\CloudExperienceHost\Intent\PersonalDataExport"), "PDEShown") == Some(2), "NTUSER.DAT PDEShown=2", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager"), "RotatingLockScreenEnabled") == Some(0), "NTUSER.DAT RotatingLockScreenEnabled=0", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Control Panel\Desktop"), "JPEGImportQuality") == Some(100), "NTUSER.DAT JPEGImportQuality=100", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers"), "DisableAutoplay") == Some(1), "NTUSER.DAT DisableAutoplay=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Policies\Attachments"), "SaveZoneInformation") == Some(1), "NTUSER.DAT SaveZoneInformation=1", "");
            rep.check(read_hklm_reg_dword(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings"), "TaskbarEndTask") == Some(1), "NTUSER.DAT TaskbarEndTask=1", "");
            let sticky_flags = read_hklm_reg_sz(&format!(r"{m}\Control Panel\Accessibility\StickyKeys"), "Flags").unwrap_or_default();
            rep.check(sticky_flags == "506", "NTUSER.DAT StickyKeys Flags=506", &sticky_flags);
            let low_risk = read_hklm_reg_sz(&format!(r"{m}\Software\Microsoft\Windows\CurrentVersion\Policies\Associations"), "LowRiskFileTypes").unwrap_or_default();
            rep.check(!low_risk.is_empty() && !low_risk.to_ascii_lowercase().contains(".vbs"), "NTUSER.DAT LowRiskFileTypes set cleanly", &low_risk);
            let link_out = silent_command(crate::tools::system32_exe("reg.exe"))
                .args(["query", &format!(r"HKLM\{m}\Software\Microsoft\Windows\CurrentVersion\Explorer"), "/v", "Link"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            let link_txt = link_out.map(|o| crate::encoding::decode_text_auto(&o.stdout)).unwrap_or_default();
            rep.check(link_txt.contains("REG_BINARY") && link_txt.contains("00000000") && !link_txt.contains("30303030"), "NTUSER.DAT Explorer\\Link is 4-byte binary 00000000", link_txt.trim());
            g.unload()?;
        }

        let packs_cat = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
        let mut vars = HashMap::new();
        vars.insert("buildver".into(), "26300.0".into());
        vars.insert("code".into(), "LTSC".into());
        vars.insert("edition".into(), "Professional".into());
        vars.insert("arch".into(), "X64".into());
        let rendered = render_workflow_artifacts(&stage_dir, &ltsc, &tweaks_cat, &packs_cat, &repo_root.join(r"assets\packs"), &vars, "26H2", false)?;
        rep.check(
            !rendered.common_dir.join(r"Windsys_Setup\tis\config.ini").exists(),
            "M2 cutover: tis\\config.ini not emitted in stage",
            "",
        );
        let sysopt_stage = fs::read_to_string(rendered.common_dir.join(r"Windsys_Setup\WTDR\WTDR_SysOpt.ini")).unwrap_or_default();
        rep.check(
            sysopt_stage.contains("OffHiber=\r\n"),
            "M2 cutover: WTDR_SysOpt.ini leaves OffHiber empty",
            "",
        );
        rep.check(
            repo_root.join(r"runtime\wtdr\WindsysTakeover.exe").is_file(),
            "runtime\\wtdr\\WindsysTakeover.exe present",
            "",
        );
        let v1 = &rendered.volumes[0];
        let v2 = &rendered.volumes[1];
        copy_dir_recursive(&v1.dir, &mount_dir)?;
        let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini")).ok();
        let sentinel = sentinel_bytes
            .as_deref()
            .map(|b| (r"\Windsys_Setup\WTDR\WTDR_Config.ini", b));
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
        rep.check(
            !v1_cfg_str.contains("tis.exe") && !v1_cfg_str.contains("RunDll32.exe") && !v1_cfg_str.contains("-Phase PreTis"),
            "ESD Vol 1 WTDR_Config.ini uses native path without tis.exe/PreTis/RunDll32",
            "",
        );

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
