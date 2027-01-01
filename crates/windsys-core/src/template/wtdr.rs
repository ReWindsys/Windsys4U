use crate::encoding::{expand_workflow_template, sanitize_ini_value};
use crate::schema::{
    get_bool, get_i64, get_str, resolve_source_os_template_vars, validate_workflow_hostname,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

pub fn resolve_outdate_config(profile: &Value) -> Value {
    let ui = profile.get("deployUi").unwrap_or(&Value::Null);
    let od = ui.get("outDate").unwrap_or(&Value::Null);
    let enabled = ui
        .get("outDateWarning")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mode = od
        .get("mode")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("days_after_build");
    let expire_days = od.get("expireDays").and_then(Value::as_i64).unwrap_or(180);
    let fixed_date = od.get("fixedDate").and_then(Value::as_str).unwrap_or("");
    let title = od
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("系统镜像版本提醒");
    let message = od
        .get("message")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("当前安装的系统镜像构建于 ${buildDate}（距今已 ${elapsedDays} 天），建议确认是否已有更新版本。");
    let action_url = od.get("actionUrl").and_then(Value::as_str).unwrap_or("");
    let action_button_text = od
        .get("actionButtonText")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("访问发布页");
    let countdown_seconds = od
        .get("countdownSeconds")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    json!({
        "enabled": enabled,
        "mode": mode,
        "expireDays": expire_days,
        "fixedDate": fixed_date,
        "title": title,
        "message": message,
        "actionUrl": action_url,
        "actionButtonText": action_button_text,
        "countdownSeconds": countdown_seconds
    })
}

fn normalize_pack_order_customize(raw: &str, field: &str) -> Result<&'static str, String> {
    match raw.trim() {
        "" => Ok(""),
        "BeforeTask" => Ok("BeforeTask"),
        "AfterTask" => Ok("AfterTask"),
        other => Err(format!(
            "Invalid {field} value '{other}': expected '', 'BeforeTask', or 'AfterTask'."
        )),
    }
}

fn has_any_enabled_pack(profile: &Value) -> bool {
    let Some(packs_obj) = profile.get("packs").and_then(Value::as_object) else {
        return true;
    };
    if let Some(custom) = packs_obj.get("customPacks").and_then(Value::as_array) {
        for item in custom {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    return true;
                }
            } else if let Some(obj) = item.as_object() {
                if obj
                    .get("file")
                    .and_then(Value::as_str)
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
                {
                    return true;
                }
            }
        }
    }
    for (k, v) in packs_obj {
        if k == "customPacks" {
            continue;
        }
        if v.get("enabled").and_then(Value::as_bool) == Some(true) {
            return true;
        }
    }
    false
}

pub fn render_wtdr_config(profile: &Value, volume: &Value) -> Result<String, String> {
    let vars = resolve_source_os_template_vars("", "X64", "Professional");
    render_wtdr_config_with_vars(profile, volume, &vars)
}

pub fn render_wtdr_config_with_vars(
    profile: &Value,
    volume: &Value,
    template_vars: &HashMap<String, String>,
) -> Result<String, String> {
    let mut ready_tasks: Vec<&str> = Vec::new();
    if get_bool(profile, &["deployUi", "outDateWarning"], false) {
        ready_tasks.push(
            r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Show-OutDateWarning.ps1"|1"#,
        );
    }
    if get_bool(profile, &["deployUi", "wshub"], false) {
        ready_tasks.push(r"R|%ProgramFiles%\WSHub\WSHub.exe|-deploying||1");
    }
    ready_tasks.push(r"R|%SystemDrive%\Windsys_Setup\Other\Deploying_Helper.exe|||1");
    let ready_block = ready_tasks
        .iter()
        .enumerate()
        .map(|(i, t)| format!("Task{}={t}", i + 1))
        .collect::<Vec<_>>()
        .join("\r\n");

    let admin_user_val = if get_bool(volume, &["enableAdminUser"], false) {
        "1"
    } else {
        ""
    };
    let custom_user_val = sanitize_ini_value(get_str(volume, &["customUser"]));
    let admin_group_val = if get_bool(volume, &["adminGroup"], false) {
        "1"
    } else {
        ""
    };
    let oobe_bg_black = if get_bool(profile, &["deployUi", "oobeBlackTheme"], true) {
        "1"
    } else {
        "0"
    };
    let host_enabled = get_bool(profile, &["deployUi", "hostname", "enabled"], false);
    let host_mode = get_i64(profile, &["deployUi", "hostname", "mode"], 3);
    let raw_host_name = get_str(profile, &["deployUi", "hostname", "name"]);
    let host_name =
        sanitize_ini_value(&expand_workflow_template(raw_host_name, template_vars));
    validate_workflow_hostname(host_enabled, host_mode, &host_name)?;
    let host_changer = if host_enabled { "1" } else { "0" };
    let uac_lvl = get_i64(profile, &["deployUi", "uacLevel"], 2);
    let drive_letter_use = if get_bool(profile, &["deployUi", "driveLetterRestore"], true) {
        "1"
    } else {
        "0"
    };
    let os_upd_use = if get_bool(profile, &["deployUi", "osUpdateHook"], true) {
        "1"
    } else {
        "0"
    };
    let cleanup = get_bool(profile, &["deployUi", "cleanupSetupDir"], true);
    let pack_use = if has_any_enabled_pack(profile) { "1" } else { "0" };
    let bye_del = if cleanup {
        r"%SystemDrive%\Windsys_Setup\"
    } else {
        ""
    };
    let del_me = if cleanup { "Y" } else { "N" };
    let deploy_order = normalize_pack_order_customize(
        get_str(profile, &["packs", "deployOrderCustomize"]),
        "packs.deployOrderCustomize",
    )?;
    let desktop_order = normalize_pack_order_customize(
        get_str(profile, &["packs", "desktopOrderCustomize"]),
        "packs.desktopOrderCustomize",
    )?;

    let deploy_ps = r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Apply-DeployOpt.ps1"|1"#;
    let deploy_firstlogon_ps = r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Apply-DeployOpt.ps1" -Phase FirstLogon|1"#;
    let desktop_ps = r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Apply-DesktopOpt.ps1"|1"#;

    Ok(format!(
        ";Windsys For You - WTDR Configuration (UTF-8 NoBOM)\r\n\
;==============================\r\n\
[Standard]\r\n\
ConfigVer=1.0\r\n\
[ReadyDeploy]\r\n\
{ready_block}\r\n\
[Deploying]\r\n\
[DeployOK]\r\n\
Task1={deploy_ps}\r\n\
[FirstLogon]\r\n\
Task1=C|taskkill /f /im msedge.exe\r\n\
Task2={deploy_firstlogon_ps}\r\n\
[FirstDesktop]\r\n\
Task1=C|taskkill /f /im msedge.exe\r\n\
Task2={desktop_ps}\r\n\
[OOBE_BG]\r\n\
OOBE_BG=1\r\n\
BlackTheme={oobe_bg_black}\r\n\
[Pack]\r\n\
Pack={pack_use}\r\n\
Deploy_OrderCustomize={deploy_order}\r\n\
Desktop_OrderCustomize={desktop_order}\r\n\
[HostName]\r\n\
Changer={host_changer}\r\n\
Mode={host_mode}\r\n\
Name={host_name}\r\n\
[User]\r\n\
AdminUser={admin_user_val}\r\n\
CustomUser={custom_user_val}\r\n\
AdminGroup={admin_group_val}\r\n\
HandleAdminDotDir=1\r\n\
PassWord=\r\n\
LogonCount=\r\n\
[UAC]\r\n\
UAC=1\r\n\
Level={uac_lvl}\r\n\
[OSUpdate]\r\n\
Use={os_upd_use}\r\n\
UpdateRun=1\r\n\
U_Task1={deploy_ps}\r\n\
UpdateDeskRun=1\r\n\
D_Task1={desktop_ps}\r\n\
Pack={pack_use}\r\n\
ByeDel=1\r\n\
[DriveLetter]\r\n\
Use={drive_letter_use}\r\n\
NoteLetter={drive_letter_use}\r\n\
NoteLetterTip=1\r\n\
[RDP]\r\n\
Enable=\r\n\
Port=\r\n\
LimitBlankPwd=\r\n\
[Other]\r\n\
PureMode=0\r\n\
DelMe={del_me}\r\n\
ByeDel={bye_del}\r\n\
ByeDel_Watch=1\r\n\
OOBEWatchDog=1\r\n\
LogonRunasAdmin=0\r\n"
    ))
}

pub fn normalize_desktop_wallpaper_name(raw_path: &str) -> Option<&'static str> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let ext = Path::new(trimmed)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "jpg" | "jpeg" => Some("Wallpaper.jpg"),
        "bmp" => Some("Wallpaper.bmp"),
        _ => None,
    }
}

pub fn normalize_lockscreen_wallpaper_name(raw_path: &str) -> Option<&'static str> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let ext = Path::new(trimmed)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "jpg" | "jpeg" => Some("LockScreen.jpg"),
        _ => None,
    }
}

pub fn persistent_lockscreen_file_name(raw_path: &str) -> Option<&'static str> {
    normalize_lockscreen_wallpaper_name(raw_path).map(|_| "Windsys_LockScreen.jpg")
}

pub fn render_wtdr_sysopt_with_catalog(
    profile: &Value,
    tweaks_catalog: &Value,
    wallpaper_override: Option<&str>,
) -> String {
    render_wtdr_sysopt_with_overrides(profile, tweaks_catalog, wallpaper_override, None)
}

pub fn render_wtdr_sysopt_with_overrides(
    profile: &Value,
    _tweaks_catalog: &Value,
    wallpaper_override: Option<&str>,
    lockscreen_override: Option<&str>,
) -> String {
    let wallpaper_file = match wallpaper_override {
        Some(ov) => ov,
        None => normalize_desktop_wallpaper_name(get_str(profile, &["deployUi", "wallpaper"]))
            .unwrap_or(""),
    };
    let lockscreen_file = match lockscreen_override {
        Some(ov) => ov,
        None => normalize_lockscreen_wallpaper_name(get_str(
            profile,
            &["deployUi", "lockScreenWallpaper"],
        ))
        .unwrap_or(""),
    };

    format!(
        "[SysOpt]\r\n\
;Windsys For You - WTDR SysOpt (Firewall/SmartScreen/Power/Hibernate/IconCache managed by ModernOpt; Defender untouched)\r\n\
Wallpaper={wallpaper_file}\r\n\
LockScreen={lockscreen_file}\r\n\
OffHiber=\r\n\
ExcellentPF=\r\n\
WUControl=0\r\n\
DisableWD=\r\n\
DisableFireWall=\r\n\
SmartScreen=\r\n\
ClearIconCache=\r\n\
DisableInstallOD=\r\n\
ReservedStorageState=\r\n\
IntelTSX=\r\n\
DisableEdgeDesktopShortcutCreation=\r\n\
DisableExecuteRiskWarn=\r\n\
BypassNRO=\r\n\
UnsupportedHardwareNotification=\r\n\
DisableFeed=\r\n\
ThisPCLnk=\r\n\
UserLnk=\r\n\
HideLnkIcon=\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hostnames_strictly() {
        assert!(validate_workflow_hostname(true, 3, "W11").is_ok());
        assert!(validate_workflow_hostname(true, 1, "My-PC01").is_ok());
        assert!(validate_workflow_hostname(true, 2, "非法!@#").is_ok());
        assert!(validate_workflow_hostname(false, 1, "bad_name").is_ok());

        for (m, n) in [
            (3, "ABCDEFGH"),
            (3, "W11_PC"),
            (3, "主机名"),
            (3, "-W11"),
            (3, "W11-"),
            (1, "12345"),
            (1, "A123456789012345"),
            (1, "MY PC"),
        ] {
            assert!(validate_workflow_hostname(true, m, n).is_err(), "should reject {n}");
        }
    }

    #[test]
    fn renders_wtdr_native_safely() {
        let prof = json!({
            "meta": { "code": "Std", "version": "261225", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
            "bypass": { "oobeBypassNro": true, "hideUnsupportedHardwareWatermark": true },
            "features": { "removeRecall": true, "builtinSudoMode": "inline" },
            "eeaRegion": { "enabled": false, "country": "IE", "syncUserGeo": false, "uninstallEdge": false },
            "likeLtsc": { "pauseFeatureUpdates": false, "targetReleaseVersion": "" },
            "deployUi": { "outDateWarning": true, "outDate": { "title": "自定义提醒标题" }, "wshub": false, "oobeBlackTheme": true, "wallpaper": "", "hostname": { "enabled": true, "mode": 3, "name": "W11" }, "uacLevel": 2, "driveLetterRestore": true, "osUpdateHook": true, "cleanupSetupDir": true },
            "securityAndTweaks": { "defender": "enabled", "firewall": "disabled_profiles", "smartScreen": "disabled", "disableTelemetry": true },
            "packs": { "vcredist": { "enabled": true, "mode": "modern_only" }, "chrome": { "enabled": true } },
            "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "customUser": "", "adminGroup": false, "nameTemplate": "A", "descTemplate": "A" }],
            "output": { "isoLabel": "W11" }
        });

        let wtdr = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(wtdr.contains("Show-OutDateWarning.ps1"));
        assert!(!wtdr.contains("OutDate.exe"));
        assert!(!wtdr.contains("R|powershell.exe|"));
        assert!(wtdr.contains(r"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|"));
        assert!(!wtdr.contains("tis.exe"));
        assert!(!wtdr.contains("RunDll32.exe"));
        assert!(!wtdr.contains("-Phase PreTis"));
        let deploying_sec = wtdr
            .split("[Deploying]\r\n")
            .nth(1)
            .and_then(|s| s.split("[DeployOK]\r\n").next())
            .unwrap_or("");
        assert!(deploying_sec.trim().is_empty());
        let deployok_sec = wtdr
            .split("[DeployOK]\r\n")
            .nth(1)
            .and_then(|s| s.split("[FirstLogon]\r\n").next())
            .unwrap_or("");
        assert!(deployok_sec.contains(r"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|"));
        assert!(deployok_sec.contains("Apply-DeployOpt.ps1"));
        let firstlogon_sec = wtdr
            .split("[FirstLogon]\r\n")
            .nth(1)
            .and_then(|s| s.split("[FirstDesktop]\r\n").next())
            .unwrap_or("");
        assert!(firstlogon_sec.contains("-Phase FirstLogon"));
        let firstdesk_sec = wtdr
            .split("[FirstDesktop]\r\n")
            .nth(1)
            .and_then(|s| s.split("[OOBE_BG]\r\n").next())
            .unwrap_or("");
        assert!(firstdesk_sec.contains("Task1=C|taskkill /f /im msedge.exe\r\nTask2="));
        assert!(firstdesk_sec.contains("Apply-DesktopOpt.ps1\"|1\r\n"));
        assert!(!firstdesk_sec.contains("Task3="));
        let osupd_sec = wtdr
            .split("[OSUpdate]\r\n")
            .nth(1)
            .and_then(|s| s.split("[DriveLetter]\r\n").next())
            .unwrap_or("");
        assert!(osupd_sec.contains("U_Task1="));
        assert!(osupd_sec.contains("Apply-DeployOpt.ps1"));
        assert!(!osupd_sec.contains("U_Task2="));
        assert!(osupd_sec.contains("D_Task1="));
        assert!(osupd_sec.contains("Apply-DesktopOpt.ps1"));
        assert!(!osupd_sec.contains("D_Task2="));

        let mut sysopt_prof = prof.clone();
        sysopt_prof["securityAndTweaks"]["disableHibernate"] = json!(true);
        let sysopt_en = render_wtdr_sysopt_with_catalog(&sysopt_prof, &json!({}), None);
        assert!(sysopt_en.contains("OffHiber=\r\n"));
        assert!(sysopt_en.contains("DisableWD=\r\n"));
        assert!(sysopt_en.contains("ClearIconCache=\r\n"));
        sysopt_prof["securityAndTweaks"]["defender"] = json!("disabled");
        let sysopt_dis = render_wtdr_sysopt_with_catalog(&sysopt_prof, &json!({}), None);
        assert!(sysopt_dis.contains("OffHiber=\r\n"));
        assert!(sysopt_dis.contains("DisableWD=\r\n"));
        assert!(sysopt_dis.contains("ClearIconCache=\r\n"));
        assert!(sysopt_dis.contains("LockScreen=\r\n"));

        // LockScreen and normalized Wallpaper extensions
        sysopt_prof["deployUi"]["wallpaper"] = json!(r"C:\walls\my_desk.JPEG");
        sysopt_prof["deployUi"]["lockScreenWallpaper"] = json!(r"C:\walls\my_lock.jpg");
        let sysopt_ls = render_wtdr_sysopt_with_overrides(&sysopt_prof, &json!({}), None, None);
        assert!(sysopt_ls.contains("Wallpaper=Wallpaper.jpg\r\n"));
        assert!(sysopt_ls.contains("LockScreen=LockScreen.jpg\r\n"));

        sysopt_prof["deployUi"]["wallpaper"] = json!(r"C:\walls\desk.bmp");
        sysopt_prof["deployUi"]["lockScreenWallpaper"] = json!(r"C:\walls\lock.png");
        let sysopt_bmp = render_wtdr_sysopt_with_overrides(&sysopt_prof, &json!({}), None, None);
        assert!(sysopt_bmp.contains("Wallpaper=Wallpaper.bmp\r\n"));
        assert!(sysopt_bmp.contains("LockScreen=\r\n"));

        let sysopt_ovr =
            render_wtdr_sysopt_with_overrides(&sysopt_prof, &json!({}), Some(""), Some(""));
        assert!(sysopt_ovr.contains("Wallpaper=\r\n"));
        assert!(sysopt_ovr.contains("LockScreen=\r\n"));
    }

    #[test]
    fn skips_pack_runner_when_no_packs_enabled() {
        let mut prof = json!({
            "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
            "packs": {
                "vcredist": { "enabled": false },
                "7zip": { "enabled": false },
                "customPacks": []
            },
            "volumes": [{ "key": "Admin", "enableAdminUser": true }]
        });
        let w_none = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(w_none.contains("[Pack]\r\nPack=0\r\n"));
        assert!(w_none.contains("Apply-DesktopOpt.ps1\"|1\r\nPack=0\r\nByeDel=1\r\n"));

        prof["packs"]["7zip"] = json!({ "enabled": true });
        let w_core = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(w_core.contains("[Pack]\r\nPack=1\r\n"));
        assert!(w_core.contains("Apply-DesktopOpt.ps1\"|1\r\nPack=1\r\nByeDel=1\r\n"));

        prof["packs"]["7zip"] = json!({ "enabled": false });
        prof["packs"]["customPacks"] = json!([{ "file": "Extra_Pack.7z", "title": "Extra" }]);
        let w_custom = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(w_custom.contains("[Pack]\r\nPack=1\r\n"));
        assert!(w_custom.contains("Apply-DesktopOpt.ps1\"|1\r\nPack=1\r\nByeDel=1\r\n"));
    }
}
