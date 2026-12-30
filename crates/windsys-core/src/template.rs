use crate::encoding::{
    expand_workflow_template, sanitize_ini_value, wildcard_match, write_text_gbk,
    write_text_utf8_nobom,
};
use crate::profiles::is_windows_reserved_device_name;
use chrono::Local;
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedVolume {
    pub key: String,
    pub inherit: bool,
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedArtifacts {
    pub stage_dir: PathBuf,
    pub common_dir: PathBuf,
    pub volumes: Vec<RenderedVolume>,
    pub missing_packs: Vec<String>,
    pub pack_count: usize,
    pub code: String,
    pub version: String,
    pub iso_label: String,
}

pub fn get_str<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return "";
        };
        cur = next;
    }
    cur.as_str().unwrap_or("")
}

pub fn get_bool(v: &Value, path: &[&str], default: bool) -> bool {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return default;
        };
        cur = next;
    }
    cur.as_bool().unwrap_or(default)
}

pub fn get_i64(v: &Value, path: &[&str], default: i64) -> i64 {
    let mut cur = v;
    for p in path {
        let Some(next) = cur.get(*p) else {
            return default;
        };
        cur = next;
    }
    if let Some(i) = cur.as_i64() {
        i
    } else if let Some(s) = cur.as_str() {
        s.trim().parse::<i64>().unwrap_or(default)
    } else {
        default
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn validate_xml_well_formed(xml: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => return Ok(()),
            Err(e) => return Err(format!("Generated unattend.xml is invalid XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
}

pub fn resolve_pack_archive_file(packs_dir: &Path, pack_meta: &Value) -> String {
    let pattern = get_str(pack_meta, &["packFilePattern"]);
    let default_file = get_str(pack_meta, &["defaultPackFile"]);
    if packs_dir.is_dir() && !pattern.is_empty() {
        if let Ok(rd) = fs::read_dir(packs_dir) {
            let mut hits: Vec<(std::time::SystemTime, String)> = rd
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if !p.is_file() {
                        return None;
                    }
                    let name = p.file_name()?.to_string_lossy().to_string();
                    if !wildcard_match(&name, pattern) {
                        return None;
                    }
                    let mtime = p
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    Some((mtime, name))
                })
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((_, best)) = hits.into_iter().next() {
                return best;
            }
        }
    }
    default_file.to_string()
}

pub fn validate_workflow_hostname(enabled: bool, mode: i64, name: &str) -> Result<(), String> {
    if !enabled || mode == 2 {
        return Ok(());
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(
            "Invalid hostname: value cannot be empty when hostname mode 1 or 3 is enabled.".into(),
        );
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!(
            "Invalid hostname '{trimmed}': only ASCII letters (A-Z, a-z), digits (0-9), and hyphen (-) are allowed."
        ));
    }
    if trimmed.starts_with('-') || trimmed.ends_with('-') {
        return Err(format!(
            "Invalid hostname '{trimmed}': cannot start or end with a hyphen (-)."
        ));
    }
    if mode == 1 {
        if trimmed.len() > 15 {
            return Err(format!(
                "Invalid hostname '{trimmed}': mode 1 allows at most 15 characters."
            ));
        }
        if trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "Invalid hostname '{trimmed}': Windows NetBIOS hostname cannot be all digits."
            ));
        }
    } else if mode == 3 && trimmed.len() > 7 {
        return Err(format!(
            "Invalid hostname prefix '{trimmed}': mode 3 allows at most 7 characters (<prefix>-YYMMDD<rand> = 15 max)."
        ));
    }
    Ok(())
}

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

pub fn render_unattend_xml(profile: &Value, volume: &Value) -> Result<String, String> {
    let org = xml_escape(get_str(profile, &["meta", "registeredOrganization"]));
    let owner = xml_escape(get_str(profile, &["meta", "registeredOwner"]));
    let tz = xml_escape(get_str(profile, &["meta", "timeZone"]));
    let wg = xml_escape(get_str(profile, &["meta", "workgroup"]));
    let skip_oobe = get_bool(volume, &["skipOobe"], false);

    let oobe_block = if skip_oobe {
        "            <OOBE>\r\n                <HideEULAPage>true</HideEULAPage>\r\n                <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>\r\n                <NetworkLocation>Work</NetworkLocation>\r\n                <ProtectYourPC>2</ProtectYourPC>\r\n                <SkipMachineOOBE>true</SkipMachineOOBE>\r\n                <SkipUserOOBE>true</SkipUserOOBE>\r\n            </OOBE>"
    } else {
        "            <OOBE>\r\n                <HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>\r\n                <NetworkLocation>Work</NetworkLocation>\r\n                <ProtectYourPC>2</ProtectYourPC>\r\n            </OOBE>"
    };

    let xml = format!(
        "<?xml version='1.0' encoding='utf-8'?>\r\n\
<unattend xmlns=\"urn:schemas-microsoft-com:unattend\">\r\n\
    <settings pass=\"specialize\">\r\n\
        <component name=\"Microsoft-Windows-Deployment\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <RunSynchronous>\r\n\
                <RunSynchronousCommand wcm:action=\"add\">\r\n\
                    <Description>WTDR.InDeploy</Description>\r\n\
                    <Order>1</Order>\r\n\
                    <Path>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -Deploying</Path>\r\n\
                </RunSynchronousCommand>\r\n\
            </RunSynchronous>\r\n\
        </component>\r\n\
        <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <CopyProfile>true</CopyProfile>\r\n\
            <RegisteredOrganization>{org}</RegisteredOrganization>\r\n\
            <RegisteredOwner>{owner}</RegisteredOwner>\r\n\
            <TimeZone>{tz}</TimeZone>\r\n\
            <ComputerName>*</ComputerName>\r\n\
        </component>\r\n\
        <component name=\"Microsoft-Windows-UnattendedJoin\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <Identification>\r\n\
                <JoinWorkgroup>{wg}</JoinWorkgroup>\r\n\
            </Identification>\r\n\
        </component>\r\n\
    </settings>\r\n\
    <settings pass=\"oobeSystem\">\r\n\
        <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <FirstLogonCommands>\r\n\
                <SynchronousCommand wcm:action=\"add\">\r\n\
                    <CommandLine>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -FirstLogon</CommandLine>\r\n\
                    <Description>WTDR.FirstLogon</Description>\r\n\
                    <Order>1</Order>\r\n\
                </SynchronousCommand>\r\n\
            </FirstLogonCommands>\r\n\
            <LogonCommands>\r\n\
                <AsynchronousCommand wcm:action=\"add\">\r\n\
                    <CommandLine>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -FirstDesktop</CommandLine>\r\n\
                    <Description>WTDR.FirstDesktop</Description>\r\n\
                    <Order>1</Order>\r\n\
                </AsynchronousCommand>\r\n\
            </LogonCommands>\r\n\
{oobe_block}\r\n\
            <RegisteredOrganization>{org}</RegisteredOrganization>\r\n\
            <RegisteredOwner>{owner}</RegisteredOwner>\r\n\
            <TimeZone>{tz}</TimeZone>\r\n\
        </component>\r\n\
    </settings>\r\n\
</unattend>\r\n"
    );
    validate_xml_well_formed(&xml)?;
    Ok(xml)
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

pub fn render_wtdr_config(profile: &Value, volume: &Value) -> Result<String, String> {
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
    let host_name = get_str(profile, &["deployUi", "hostname", "name"]);
    validate_workflow_hostname(host_enabled, host_mode, host_name)?;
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
    let desktop_pretis_ps = r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Apply-DesktopOpt.ps1" -Phase PreTis|1"#;
    let desktop_ps = r#"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%SystemDrive%\Windsys_Setup\ModernOpt\Apply-DesktopOpt.ps1"|1"#;

    Ok(format!(
        ";Windsys For You - WTDR Configuration (UTF-8 NoBOM)\r\n\
;==============================\r\n\
[Standard]\r\n\
ConfigVer=1.0\r\n\
[ReadyDeploy]\r\n\
{ready_block}\r\n\
[Deploying]\r\n\
Task1=R|%SystemDrive%\\Windsys_Setup\\tis\\tis.exe|/tweak|1\r\n\
[DeployOK]\r\n\
Task1={deploy_ps}\r\n\
[FirstLogon]\r\n\
Task1=C|taskkill /f /im msedge.exe\r\n\
Task2={deploy_firstlogon_ps}\r\n\
[FirstDesktop]\r\n\
Task1=C|taskkill /f /im msedge.exe\r\n\
Task2={desktop_pretis_ps}\r\n\
Task3=R|%SystemDrive%\\Windsys_Setup\\tis\\tis.exe|/tweak|1\r\n\
Task4={desktop_ps}\r\n\
Task5=C|RunDll32.exe USER32.DLL,UpdatePerUserSystemParameters\r\n\
[OOBE_BG]\r\n\
OOBE_BG=1\r\n\
BlackTheme={oobe_bg_black}\r\n\
[Pack]\r\n\
Pack=1\r\n\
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
U_Task1=R|%SystemDrive%\\Windsys_Setup\\tis\\tis.exe|/tweak|1\r\n\
U_Task2={deploy_ps}\r\n\
UpdateDeskRun=1\r\n\
D_Task1={desktop_pretis_ps}\r\n\
D_Task2=R|%SystemDrive%\\Windsys_Setup\\tis\\tis.exe|/tweak|1\r\n\
D_Task3={desktop_ps}\r\n\
D_Task4=C|RunDll32.exe USER32.DLL,UpdatePerUserSystemParameters\r\n\
Pack=1\r\n\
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

pub fn resolve_tweak_bool(st: &Value, tweaks_catalog: &Value, id: &str, fallback: bool) -> bool {
    if let Some(b) = st.get(id).and_then(Value::as_bool) {
        return b;
    }
    if let Some(tweaks) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        if let Some(entry) = tweaks.iter().find(|t| get_str(t, &["id"]) == id) {
            return get_bool(entry, &["defaultValue"], fallback);
        }
    }
    fallback
}

pub fn resolve_tweak_str<'a>(
    st: &'a Value,
    tweaks_catalog: &'a Value,
    id: &str,
    fallback: &'a str,
) -> &'a str {
    if let Some(s) = st.get(id).and_then(Value::as_str) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    if let Some(tweaks) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        if let Some(entry) = tweaks.iter().find(|t| get_str(t, &["id"]) == id) {
            let def = get_str(entry, &["defaultValue"]).trim();
            if !def.is_empty() {
                return def;
            }
        }
    }
    fallback
}

pub fn render_wtdr_sysopt(profile: &Value) -> String {
    render_wtdr_sysopt_with_catalog(profile, &Value::Null, None)
}

pub fn render_wtdr_sysopt_with_wallpaper(
    profile: &Value,
    wallpaper_override: Option<&str>,
) -> String {
    render_wtdr_sysopt_with_catalog(profile, &Value::Null, wallpaper_override)
}

pub fn render_wtdr_sysopt_with_catalog(
    profile: &Value,
    tweaks_catalog: &Value,
    wallpaper_override: Option<&str>,
) -> String {
    let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
    let disable_wd = if resolve_tweak_str(st, tweaks_catalog, "defender", "enabled") == "disabled" {
        "1"
    } else {
        "0"
    };
    let off_hiber = if resolve_tweak_bool(st, tweaks_catalog, "disableHibernate", false) {
        "1"
    } else {
        "0"
    };
    let wallpaper_file = match wallpaper_override {
        Some(ov) => ov,
        None => {
            let wp = get_str(profile, &["deployUi", "wallpaper"]);
            if wp.trim().is_empty() {
                ""
            } else {
                Path::new(wp)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
            }
        }
    };

    format!(
        "[SysOpt]\r\n\
;Windsys For You - WTDR SysOpt (Defender/Firewall/SmartScreen/Power managed by ModernOpt)\r\n\
Wallpaper={wallpaper_file}\r\n\
LockScreen=\r\n\
OffHiber={off_hiber}\r\n\
ExcellentPF=\r\n\
WUControl=0\r\n\
DisableWD={disable_wd}\r\n\
DisableFireWall=\r\n\
SmartScreen=\r\n\
ClearIconCache=1\r\n\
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

pub struct PackConfigOutput {
    pub content: String,
    pub missing_packs: Vec<String>,
    pub pack_count: usize,
}

pub fn render_pack_config(
    profile: &Value,
    packs_catalog: &Value,
    packs_dir: &Path,
    strict_check: bool,
) -> Result<PackConfigOutput, String> {
    let mut lines: Vec<String> = vec![
        ";WTDR.Pack Configuration (GBK / CP936)".into(),
        ";Auto-generated by Windsys For You - Do NOT hand-edit pack filenames".into(),
        "[Standard]".into(),
        "ConfigVer=1.0".into(),
        "NotToANSI=0".into(),
        "[Office]".into(),
        "FindOffice=1".into(),
    ];

    let pack_profiles = profile.get("packs").unwrap_or(&Value::Null);
    let mut missing = Vec::new();
    let mut pack_idx = 1usize;

    let cat_packs = packs_catalog
        .get("packs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    enum PackEntryKind<'a> {
        Core {
            id: &'a str,
            meta: &'a Value,
            cfg: &'a Value,
            archive_name: String,
        },
        Custom {
            file: String,
            title: String,
            run_timing: Option<&'static str>,
            os_update: bool,
        },
    }

    struct PendingPackEntry<'a> {
        default_pos: usize,
        order_keys: Vec<String>,
        kind: PackEntryKind<'a>,
    }

    let mut entries: Vec<PendingPackEntry<'_>> = Vec::new();

    for meta in cat_packs {
        let id = get_str(meta, &["id"]);
        let Some(cfg) = pack_profiles.get(id) else {
            continue;
        };
        if !cfg.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let archive_name = resolve_pack_archive_file(packs_dir, meta);
        let full_path = packs_dir.join(&archive_name);
        if !full_path.is_file() {
            missing.push(format!("{id} ({archive_name})"));
            if strict_check {
                return Err(format!(
                    "Enabled WTDR.Pack archive not found: {}. Run Update-Packs.ps1 or windsys-cli update first.",
                    full_path.display()
                ));
            }
        }
        let pos = entries.len();
        entries.push(PendingPackEntry {
            default_pos: pos,
            order_keys: vec![id.to_ascii_lowercase()],
            kind: PackEntryKind::Core {
                id,
                meta,
                cfg,
                archive_name,
            },
        });
    }

    if let Some(custom_packs) = pack_profiles.get("customPacks").and_then(Value::as_array) {
        for cp in custom_packs {
            let (cp_id, cp_name, cp_title, run_timing, os_update) = if let Some(s) = cp.as_str() {
                let title = Path::new(s)
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .unwrap_or(s)
                    .to_string();
                (String::new(), s.to_string(), title, None, false)
            } else if cp.is_object() {
                let f = get_str(cp, &["file"]).to_string();
                let id_str = get_str(cp, &["id"]).trim().to_string();
                let t = get_str(cp, &["title"]);
                let title = if t.is_empty() {
                    Path::new(&f)
                        .file_stem()
                        .and_then(|x| x.to_str())
                        .unwrap_or(&f)
                        .to_string()
                } else {
                    t.to_string()
                };
                let rt = match cp
                    .get("runTiming")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some("deploy") => Some("deploy"),
                    Some("desktop") => Some("desktop"),
                    Some("pack_default") => Some("pack_default"),
                    Some(other) => {
                        return Err(format!(
                            "Invalid runTiming '{other}' for custom pack '{f}' (expected 'pack_default', 'deploy', or 'desktop')."
                        ));
                    }
                    None => {
                        if get_bool(cp, &["firstDesktop"], false) {
                            Some("desktop")
                        } else {
                            None
                        }
                    }
                };
                (
                    id_str,
                    f,
                    title,
                    rt,
                    get_bool(cp, &["osUpdate"], false),
                )
            } else {
                continue;
            };
            let trimmed_name = cp_name.trim().to_string();
            if trimmed_name.is_empty() {
                continue;
            }
            if trimmed_name.contains("..")
                || trimmed_name.contains(['/', '\\', ':', '\r', '\n', '\0'])
            {
                return Err(format!("非法自定义软件包文件名: {trimmed_name}"));
            }
            let cp_path = packs_dir.join(&trimmed_name);
            if !cp_path.is_file() {
                missing.push(format!("custom:{trimmed_name}"));
                if strict_check {
                    return Err(format!("Custom pack not found: {}", cp_path.display()));
                }
            }
            let mut keys = Vec::new();
            if !cp_id.is_empty() {
                keys.push(format!("custom:{}", cp_id.to_ascii_lowercase()));
            }
            keys.push(format!("custom:{}", trimmed_name.to_ascii_lowercase()));
            keys.push(trimmed_name.to_ascii_lowercase());
            let pos = entries.len();
            entries.push(PendingPackEntry {
                default_pos: pos,
                order_keys: keys,
                kind: PackEntryKind::Custom {
                    file: trimmed_name,
                    title: cp_title,
                    run_timing,
                    os_update,
                },
            });
        }
    }

    if let Some(order_arr) = pack_profiles.get("packOrder").and_then(Value::as_array) {
        let mut rank_map: HashMap<String, usize> = HashMap::new();
        for (idx, item) in order_arr.iter().enumerate() {
            if let Some(s) = item.as_str() {
                let k = s.trim().to_ascii_lowercase();
                if !k.is_empty() {
                    rank_map.entry(k).or_insert(idx);
                }
            }
        }
        if !rank_map.is_empty() {
            entries.sort_by_key(|e| {
                let rank = e
                    .order_keys
                    .iter()
                    .filter_map(|k| rank_map.get(k).copied())
                    .min()
                    .unwrap_or(usize::MAX);
                (rank, e.default_pos)
            });
        }
    }

    for entry in entries {
        match entry.kind {
            PackEntryKind::Core {
                id,
                meta,
                cfg,
                archive_name,
            } => {
                if id == "vcredist" {
                    let mode = cfg
                        .get("mode")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("modern_only");
                    if mode == "full_aio" {
                        lines.push(format!("[Pack{pack_idx}]"));
                        lines.push("Run=1".into());
                        lines.push(format!("Pack_Name={archive_name}"));
                        lines.push("Pack_Title=Visual C++ 运行库 (2010-2026 / VSTOR / Extra)".into());
                        lines.push("OSUpdate=1".into());
                        lines.push("FirstDesktop=0".into());
                        lines.push("Pack.After.Task1=R|VisualCppRedist_AIO_x86_x64.exe|/aiX239TE /gm2".into());
                        pack_idx += 1;

                        lines.push(format!("[Pack{pack_idx}]"));
                        lines.push("Run=1".into());
                        lines.push(format!("Pack_Name={archive_name}"));
                        lines.push("Pack_Title=Visual C++ 运行库 (2005/2008)".into());
                        lines.push("OSUpdate=1".into());
                        lines.push("FirstDesktop=1".into());
                        lines.push("Pack.After.Task1=R|VisualCppRedist_AIO_x86_x64.exe|/ai58 /gm2".into());
                        pack_idx += 1;
                    } else {
                        // modern_only: ONLY v14 (2015-2026) via /ai9 /gm2 (NEVER /aiR!)
                        lines.push(format!("[Pack{pack_idx}]"));
                        lines.push("Run=1".into());
                        lines.push(format!("Pack_Name={archive_name}"));
                        lines.push("Pack_Title=Visual C++ 运行库 v14 (2015-2026)".into());
                        lines.push("OSUpdate=1".into());
                        lines.push("FirstDesktop=0".into());
                        lines.push("Pack.After.Task1=R|VisualCppRedist_AIO_x86_x64.exe|/ai9 /gm2".into());
                        pack_idx += 1;
                    }
                    continue;
                }

                lines.push(format!("[Pack{pack_idx}]"));
                lines.push("Run=1".into());
                lines.push(format!("Pack_Name={archive_name}"));
                lines.push(format!("Pack_Title={}", sanitize_ini_value(get_str(meta, &["name"]))));
                if get_bool(meta, &["osUpdate"], false) {
                    lines.push("OSUpdate=1".into());
                }
                let first_desktop = if id == "chrome"
                    && archive_name.eq_ignore_ascii_case("Chrome_Enterprise_X64_Pack.7z")
                {
                    true
                } else {
                    get_bool(meta, &["firstDesktop"], false)
                };
                if first_desktop {
                    lines.push("FirstDesktop=1".into());
                }
                pack_idx += 1;
            }
            PackEntryKind::Custom {
                file,
                title,
                run_timing,
                os_update,
            } => {
                lines.push(format!("[Pack{pack_idx}]"));
                lines.push("Run=1".into());
                lines.push(format!("Pack_Name={file}"));
                lines.push(format!("Pack_Title={}", sanitize_ini_value(&title)));
                if os_update {
                    lines.push("OSUpdate=1".into());
                }
                match run_timing {
                    Some("deploy") => lines.push("FirstDesktop=0".into()),
                    Some("desktop") => lines.push("FirstDesktop=1".into()),
                    // pack_default or legacy false omits FirstDesktop so WTDR.Pack follows pack-internal RunTiming
                    _ => {}
                }
                pack_idx += 1;
            }
        }
    }

    Ok(PackConfigOutput {
        content: format!("{}\r\n", lines.join("\r\n")),
        missing_packs: missing,
        pack_count: pack_idx - 1,
    })
}

pub fn render_tis_config(profile: &Value, tweaks_catalog: &Value) -> String {
    let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
    let mut rules: BTreeMap<String, bool> = BTreeMap::new();

    if let Some(forced) = tweaks_catalog
        .get("forcedDisabledTisKeys")
        .and_then(Value::as_array)
    {
        for fk in forced {
            if let Some(s) = fk.as_str() {
                rules.insert(s.to_string(), false);
            }
        }
    }

    if let Some(tweaks) = tweaks_catalog.get("tweaks").and_then(Value::as_array) {
        for t in tweaks {
            if get_str(t, &["target"]) != "tis" {
                continue;
            }
            let tis_key = get_str(t, &["tisKey"]);
            if tis_key.is_empty() || rules.contains_key(tis_key) {
                continue;
            }
            let id = get_str(t, &["id"]);
            let val = st
                .get(id)
                .and_then(Value::as_bool)
                .unwrap_or_else(|| get_bool(t, &["defaultValue"], false));
            rules.insert(tis_key.to_string(), val);
        }
    }

    // Explicit cross-component sync rules
    rules.insert(
        "OOBE/BypassNRO".into(),
        get_bool(profile, &["bypass", "oobeBypassNro"], false),
    );
    rules.insert(
        "Shell/UnsupportedHardwareNotification".into(),
        get_bool(
            profile,
            &["bypass", "hideUnsupportedHardwareWatermark"],
            false,
        ),
    );
    rules.insert(
        "Security/DisableSecurityCenterNotifications".into(),
        resolve_tweak_str(st, tweaks_catalog, "defender", "enabled") == "disabled",
    );
    // SmartScreen, ExecuteRiskWarn, AutoRun, AdsAndTips, NewShortcutNoSuffix, HighQualityWallpaper,
    // NumLockOnLogin, and DisableHibernate are managed directly by OfflineRegistry / ModernOpt scripts.
    rules.insert("Security/DisableSmartScreen".into(), false);
    // Firewall profiles are managed exclusively by OfflineRegistry & Apply-DeployOpt.ps1 (keeps mpssvc running)
    rules.insert("Security/Network_DisableFireWall".into(), false);
    rules.insert(
        "Service/DisableDiagTrackService".into(),
        resolve_tweak_bool(st, tweaks_catalog, "disableTelemetry", true),
    );
    rules.insert("OOBE/SetPersonalDataExportIsShow".into(), false);

    let mut lines: Vec<String> = vec![
        "; TIS https://tis.whatk.me (Generated by Windsys For You - UTF-8 NoBOM)".into(),
    ];
    for (k, v) in rules {
        let bit = if v { "1" } else { "0" };
        lines.push(String::new());
        lines.push(format!("[{k}]"));
        lines.push(format!("apply={bit}"));
        lines.push(format!("applyDefaultUser={bit}"));
    }
    format!("{}\r\n", lines.join("\r\n"))
}

pub const EEA_LINKED_TWEAK_IDS: &[&str] = &[
    "disableLockScreenWidgets",
    "disableSearchHighlights",
    "disableWindowsBackup",
    "disableScoobe",
    "disableStartAccountNotifications",
    "hideExplorerCloudRecommendations",
];

pub fn render_modernopt_config_json(
    profile: &Value,
    tweaks_catalog: &Value,
    target_release_version: &str,
    resolved_code: &str,
    resolved_version: &str,
) -> Result<String, String> {
    let st = profile.get("securityAndTweaks").unwrap_or(&Value::Null);
    let trv_prof = get_str(profile, &["likeLtsc", "targetReleaseVersion"]);
    let trv = if trv_prof.trim().is_empty() {
        target_release_version.trim().to_ascii_uppercase()
    } else {
        trv_prof.trim().to_ascii_uppercase()
    };
    let eea_country_raw = get_str(profile, &["eeaRegion", "country"]);
    let (_, eea_country_code) = crate::offline_reg::get_eea_geo_info(eea_country_raw);
    let eea_country = eea_country_code.to_string();
    let sudo_mode_raw = get_str(profile, &["features", "builtinSudoMode"]).trim();
    let sudo_mode = match sudo_mode_raw.to_ascii_lowercase().as_str() {
        "off" => "off",
        "newwindow" => "newWindow",
        "disableinput" => "disableInput",
        "inline" => "inline",
        "" => "inline",
        _ => sudo_mode_raw,
    };
    let empty_vars = HashMap::new();
    let meta_code = if resolved_code.trim().is_empty() {
        expand_workflow_template(get_str(profile, &["meta", "code"]), &empty_vars)
    } else {
        resolved_code.to_string()
    };
    let meta_ver = if resolved_version.trim().is_empty() {
        expand_workflow_template(get_str(profile, &["meta", "version"]), &empty_vars)
    } else {
        resolved_version.to_string()
    };
    let build_date = Local::now().format("%Y-%m-%d").to_string();

    let eea_enabled = get_bool(profile, &["eeaRegion", "enabled"], false);
    let mut tweaks_map = serde_json::Map::new();
    for (k, fb) in [
        ("defender", "enabled"),
        ("firewall", "disabled_profiles"),
        ("smartScreen", "disabled"),
        ("powerPlan", "auto"),
        ("taskbarAlign", "default"),
        ("taskbarSearchMode", "iconOnly"),
        ("taskbarCombine", "default"),
    ] {
        tweaks_map.insert(
            k.to_string(),
            Value::String(resolve_tweak_str(st, tweaks_catalog, k, fb).to_string()),
        );
    }
    for (k, fb) in [
        ("disableExecuteRiskWarn", true),
        ("disableAutoRun", true),
        ("disableCopilot", true),
        ("disableRecall", true),
        ("disableWidgetsPolicy", true),
        ("disablePersonalDataExportNotice", true),
        ("disableOneDriveAutoInstall", true),
        ("disableSearchBoxSuggestions", true),
        ("disableAppAiFeatures", false),
        ("disablePhoneLinkInStart", false),
        ("disableSettingsHomeAndAds", false),
        ("disableLockScreenWidgets", true),
        ("disableSearchHighlights", true),
        ("disableWindowsBackup", false),
        ("disableReservedStorage", false),
        ("disableHibernate", false),
        ("disableStartupDelay", true),
        ("disableGameDvr", false),
        ("disableFastStartup", false),
        ("disableModernStandbyNet", false),
        ("disableWer", true),
        ("disableTelemetry", true),
        ("disableAdsAndTips", true),
        ("disablePrivacyExperience", true),
        ("disableSiufFeedback", true),
        ("disableScoobe", true),
        ("disableStartAccountNotifications", true),
        ("runOOSU10", false),
        ("newShortcutNoSuffix", true),
        ("hideQuickAccessRecent", true),
        ("enableClassicContextMenu", false),
        ("highQualityWallpaper", true),
        ("disableCommDucking", true),
        ("numLockOnLogin", true),
        ("enableLongPaths", true),
        ("disableStickyKeys", true),
        ("disableMouseAcceleration", false),
        ("hideExplorerGallery", false),
        ("hideExplorerCloudRecommendations", true),
        ("hideDuplicateRemovableDrives", true),
        ("enableClipboardHistory", false),
        ("hideTaskView", false),
        ("enableTaskbarEndTask", true),
        ("disableDeliveryOptimization", true),
        ("excludeDriverUpdates", false),
    ] {
        let val = if eea_enabled && EEA_LINKED_TWEAK_IDS.contains(&k) {
            true
        } else {
            resolve_tweak_bool(st, tweaks_catalog, k, fb)
        };
        tweaks_map.insert(k.to_string(), Value::Bool(val));
    }

    let obj = json!({
        "meta": {
            "code": meta_code,
            "version": meta_ver,
            "buildDate": build_date
        },
        "outDate": resolve_outdate_config(profile),
        "bypass": {
            "hardwareChecks": get_bool(profile, &["bypass", "hardwareChecks"], false),
            "oobeBypassNro": get_bool(profile, &["bypass", "oobeBypassNro"], false),
            "preventBitLockerAutoEncrypt": get_bool(profile, &["bypass", "preventBitLockerAutoEncrypt"], false),
            "hideUnsupportedHardwareWatermark": get_bool(profile, &["bypass", "hideUnsupportedHardwareWatermark"], false)
        },
        "features": {
            "removeRecall": get_bool(profile, &["features", "removeRecall"], false),
            "builtinSudoMode": sudo_mode
        },
        "eeaRegion": {
            "enabled": get_bool(profile, &["eeaRegion", "enabled"], false),
            "country": eea_country,
            "syncUserGeo": get_bool(profile, &["eeaRegion", "syncUserGeo"], false),
            "uninstallEdge": get_bool(profile, &["eeaRegion", "uninstallEdge"], false)
        },
        "likeLtsc": {
            "pauseFeatureUpdates": get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false),
            "targetReleaseVersion": trv
        },
        "tweaks": Value::Object(tweaks_map)
    });
    serde_json::to_string_pretty(&obj)
        .map(|s| format!("{s}\r\n"))
        .map_err(|e| format!("Failed serializing ModernOpt config.json: {e}"))
}

pub fn validate_volume_key(key: &str) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains("..")
        || trimmed.contains(['/', '\\', ':'])
        || is_windows_reserved_device_name(trimmed)
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!(
            "Invalid volume key '{key}': must be a safe ASCII identifier (A-Z, a-z, 0-9, ., _, -) without path separators or reserved device names."
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn render_oobe_xml(geo_id: u32) -> Result<String, String> {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n\
<FirstExperience>\r\n\
  <oobe>\r\n\
    <defaults>\r\n\
      <location>{geo_id}</location>\r\n\
    </defaults>\r\n\
  </oobe>\r\n\
</FirstExperience>\r\n"
    );
    validate_xml_well_formed(&xml)
        .map_err(|e| format!("Generated Oobe.xml is invalid XML: {e}"))?;
    Ok(xml)
}

pub fn render_workflow_artifacts(
    stage_dir: &Path,
    profile: &Value,
    tweaks_catalog: &Value,
    packs_catalog: &Value,
    packs_dir: &Path,
    template_vars: &HashMap<String, String>,
    target_release_version: &str,
    strict_pack_check: bool,
) -> Result<RenderedArtifacts, String> {
    if stage_dir.exists() {
        fs::remove_dir_all(stage_dir)
            .map_err(|e| format!("Failed cleaning stage dir '{}': {e}", stage_dir.display()))?;
    }
    fs::create_dir_all(stage_dir)
        .map_err(|e| format!("Failed creating stage dir '{}': {e}", stage_dir.display()))?;

    let code = sanitize_ini_value(&expand_workflow_template(
        get_str(profile, &["meta", "code"]),
        template_vars,
    ));
    let ver = sanitize_ini_value(&expand_workflow_template(
        get_str(profile, &["meta", "version"]),
        template_vars,
    ));
    let mut effective_vars = template_vars.clone();
    effective_vars.insert("code".into(), code.clone());
    effective_vars.insert("version".into(), ver.clone());
    let website = sanitize_ini_value(get_str(profile, &["meta", "website"]));
    let build_time = Local::now().format("%Y/%m/%d %H:%M:%S").to_string();

    let common_dir = stage_dir.join("common");

    // 1. Windows\Windsys.ini (UTF-8 NoBOM)
    let windsys_ini = format!(
        "[Windsys]\r\nCode={code}\r\nVer={ver}\r\nBuildTime={build_time}\r\nWebsite={website}\r\n"
    );
    write_text_utf8_nobom(&common_dir.join(r"Windows\Windsys.ini"), &windsys_ini)?;

    // 2. WTDR_SysOpt.ini (UTF-8 NoBOM)
    write_text_utf8_nobom(
        &common_dir.join(r"Windsys_Setup\WTDR\WTDR_SysOpt.ini"),
        &render_wtdr_sysopt_with_catalog(profile, tweaks_catalog, None),
    )?;

    // 3. WTDR.Pack\Pack_Config.ini (GBK / CP936!)
    let pack_res = render_pack_config(profile, packs_catalog, packs_dir, strict_pack_check)?;
    write_text_gbk(
        &common_dir.join(r"Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini"),
        &pack_res.content,
    )?;

    // 4. tis\config.ini (UTF-8 NoBOM)
    write_text_utf8_nobom(
        &common_dir.join(r"Windsys_Setup\tis\config.ini"),
        &render_tis_config(profile, tweaks_catalog),
    )?;

    // 5. ModernOpt\config.json (UTF-8 NoBOM)
    let modern_json = render_modernopt_config_json(
        profile,
        tweaks_catalog,
        target_release_version,
        &code,
        &ver,
    )?;
    write_text_utf8_nobom(
        &common_dir.join(r"Windsys_Setup\ModernOpt\config.json"),
        &modern_json,
    )?;

    // 5b. Oobe.xml pre-selected location when EEA & syncUserGeo are enabled (UTF-8 NoBOM)
    if get_bool(profile, &["eeaRegion", "enabled"], false)
        && get_bool(profile, &["eeaRegion", "syncUserGeo"], false)
    {
        let (geo_id, _) =
            crate::offline_reg::get_eea_geo_info(get_str(profile, &["eeaRegion", "country"]));
        let oobe_xml = render_oobe_xml(geo_id)?;
        write_text_utf8_nobom(
            &common_dir.join(r"Windows\System32\Oobe\Info\Oobe.xml"),
            &oobe_xml,
        )?;
        write_text_utf8_nobom(
            &common_dir.join(r"Windows\System32\Oobe\Info\default\Oobe.xml"),
            &oobe_xml,
        )?;
    }

    // 6. Per-volume unattend.xml & WTDR_Config.ini (UTF-8 NoBOM)
    let mut vol_results = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let vols = profile
        .get("volumes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for vol in vols {
        let vol_key = get_str(vol, &["key"]).trim().to_string();
        validate_volume_key(&vol_key)?;
        if !seen_keys.insert(vol_key.to_ascii_lowercase()) {
            return Err(format!("Duplicate volume key in profile: '{vol_key}'"));
        }
        let vol_dir = stage_dir.join("volumes").join(&vol_key);
        let unattend = render_unattend_xml(profile, vol)?;
        let wtdr_cfg = render_wtdr_config(profile, vol)?;

        write_text_utf8_nobom(&vol_dir.join(r"Windows\Panther\unattend.xml"), &unattend)?;
        write_text_utf8_nobom(
            &vol_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini"),
            &wtdr_cfg,
        )?;

        let vol_name = expand_workflow_template(get_str(vol, &["nameTemplate"]), &effective_vars);
        let vol_desc = expand_workflow_template(get_str(vol, &["descTemplate"]), &effective_vars);
        vol_results.push(RenderedVolume {
            key: vol_key,
            inherit: get_bool(vol, &["inherit"], false),
            name: vol_name,
            description: vol_desc,
            dir: vol_dir,
        });
    }

    let iso_label =
        expand_workflow_template(get_str(profile, &["output", "isoLabel"]), &effective_vars);

    Ok(RenderedArtifacts {
        stage_dir: stage_dir.to_path_buf(),
        common_dir,
        volumes: vol_results,
        missing_packs: pack_res.missing_packs,
        pack_count: pack_res.pack_count,
        code,
        version: ver,
        iso_label,
    })
}

pub fn new_profile_snapshot_yaml(
    profile: &Value,
    profile_name: &str,
    build_ver: &str,
    edition_id: &str,
    arch: &str,
) -> Result<String, String> {
    let stamp = Local::now().to_rfc3339();
    let header = format!(
        "# Windsys-Profile-Snapshot\r\n\
# GeneratedAt: {stamp}\r\n\
# SourceProfile: {profile_name}\r\n\
# SourceBuild: {build_ver}\r\n\
# SourceEdition: {edition_id}\r\n\
# SourceArch: {arch}\r\n\
# Note: Load this file at Step 1 in Windsys Studio or pass via Build.ps1 -Profile <path>\r\n"
    );
    let body = serde_yaml_ng::to_string(profile)
        .map_err(|e| format!("Failed serializing snapshot YAML: {e}"))?;
    Ok(format!("{header}{}\r\n", body.trim_end()))
}

pub fn extract_pack_names_from_config_text(pack_cfg_text: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?m)^Pack_Name=(.+)$").unwrap());
    let mut names = Vec::new();
    for caps in re.captures_iter(pack_cfg_text) {
        let name = caps[1].trim().to_string();
        if !name.is_empty() && !names.iter().any(|x: &String| x.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names.sort_by_key(|s| s.to_ascii_lowercase());
    names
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
    fn renders_vcredist_and_tis_safely() {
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
        let pcat = json!({
            "packs": [
                { "id": "vcredist", "name": "VC++", "packFilePattern": "VisualCppRedist_*_Pack.7z", "defaultPackFile": "VisualCppRedist_AIO_Pack.7z" },
                { "id": "chrome", "name": "Chrome", "packFilePattern": "Chrome*_X64_Pack.7z", "defaultPackFile": "Chrome_Enterprise_X64_Pack.7z", "firstDesktop": false }
            ]
        });
        let pk = render_pack_config(&prof, &pcat, Path::new("nonexistent"), false).unwrap();
        assert!(pk.content.contains("/ai9 /gm2"));
        assert!(!pk.content.contains("/aiR"));
        assert!(pk.content.contains("Pack_Name=Chrome_Enterprise_X64_Pack.7z\r\nPack_Title=Chrome\r\nFirstDesktop=1"));

        let wtdr = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(wtdr.contains("Show-OutDateWarning.ps1"));
        assert!(!wtdr.contains("OutDate.exe"));
        assert!(!wtdr.contains("R|powershell.exe|"));
        assert!(wtdr.contains(r"R|%SystemDrive%\Windows\System32\WindowsPowerShell\v1.0\powershell.exe|"));
        assert!(wtdr.contains("D_Task4="));
        let deploying_sec = wtdr
            .split("[Deploying]\r\n")
            .nth(1)
            .and_then(|s| s.split("[DeployOK]\r\n").next())
            .unwrap_or("");
        assert!(deploying_sec.contains("tis.exe"));
        assert!(!deploying_sec.contains("Apply-DeployOpt.ps1"));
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
        let pos_pretis = firstdesk_sec.find("-Phase PreTis").unwrap();
        let pos_tis = firstdesk_sec.find("tis.exe").unwrap();
        let pos_main = firstdesk_sec.find("Task4=").unwrap();
        let pos_rundll = firstdesk_sec.find("RunDll32.exe").unwrap();
        assert!(pos_pretis < pos_tis && pos_tis < pos_main && pos_main < pos_rundll);
        let osupd_sec = wtdr
            .split("[OSUpdate]\r\n")
            .nth(1)
            .and_then(|s| s.split("[DriveLetter]\r\n").next())
            .unwrap_or("");
        let od1 = osupd_sec.find("D_Task1=").unwrap();
        let od2 = osupd_sec.find("D_Task2=").unwrap();
        let od3 = osupd_sec.find("D_Task3=").unwrap();
        let od4 = osupd_sec.find("D_Task4=").unwrap();
        assert!(od1 < od2 && od2 < od3 && od3 < od4);
        assert!(osupd_sec[od1..od2].contains("-Phase PreTis"));
        assert!(osupd_sec[od2..od3].contains("tis.exe"));
        assert!(osupd_sec[od3..od4].contains("Apply-DesktopOpt.ps1"));
        assert!(osupd_sec[od4..].contains("RunDll32.exe"));

        let tcat = json!({
            "forcedDisabledTisKeys": ["Optimize/DeleteScheduledDefrag", "Security/DisableSpectreMeltdownPatch"],
            "tweaks": []
        });
        let tis = render_tis_config(&prof, &tcat);
        assert!(tis.contains("[Optimize/DeleteScheduledDefrag]\r\napply=0"));
        assert!(tis.contains("[Security/Network_DisableFireWall]\r\napply=0"));
        assert!(tis.contains("[Security/DisableSmartScreen]\r\napply=0"));
    }

    #[test]
    fn real_catalog_quarantines_buggy_rules_and_fills_partial_snapshot_defaults() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let real_tcat = crate::profiles::read_yaml_as_json(
            &repo_root.join(r"catalog\tweaks-catalog.yaml"),
        )
        .unwrap();
        let empty_prof = json!({
            "meta": { "code": "Min", "version": "261229" },
            "likeLtsc": { "pauseFeatureUpdates": true, "targetReleaseVersion": "26h2" },
            "eeaRegion": { "enabled": true, "country": "de" },
            "securityAndTweaks": {}
        });
        let tis = render_tis_config(&empty_prof, &real_tcat);
        for quarantined in [
            "Security/DisableSmartScreen",
            "Security/DisableExecuteRiskWarn",
            "Security/DisbaleAutoRun",
            "Shell/DismPP_DisableWinSomePromotionTips",
            "Shell/Explorer/DismPP_NewShortcutNotAddNotes",
            "Shell/DismPP_SetWallpaperHighQuality",
            "Settings/DismPP_EnableKeypad",
            "Optimize/DisableHibernate",
        ] {
            assert!(
                tis.contains(&format!("[{quarantined}]\r\napply=0\r\napplyDefaultUser=0")),
                "Expected quarantined rule {quarantined} disabled in tis config"
            );
        }
        let mo_raw =
            render_modernopt_config_json(&empty_prof, &real_tcat, "25h2", "Min", "261229")
                .unwrap();
        let mo: Value = serde_json::from_str(&mo_raw).unwrap();
        assert_eq!(mo["likeLtsc"]["targetReleaseVersion"], "26H2");
        assert_eq!(mo["eeaRegion"]["country"], "DE");
        assert_eq!(mo["features"]["builtinSudoMode"], "inline");
        assert_eq!(mo["tweaks"]["defender"], "enabled");
        assert_eq!(mo["tweaks"]["firewall"], "disabled_profiles");
        assert_eq!(mo["tweaks"]["smartScreen"], "disabled");
        assert_eq!(mo["tweaks"]["disableExecuteRiskWarn"], true);
        assert_eq!(mo["tweaks"]["disableAutoRun"], true);
        assert_eq!(mo["tweaks"]["disableHibernate"], false);
        assert_eq!(mo["tweaks"]["disableOneDriveAutoInstall"], true);
        assert_eq!(mo["tweaks"]["disableSearchBoxSuggestions"], true);
        assert_eq!(mo["tweaks"]["newShortcutNoSuffix"], true);
        assert_eq!(mo["tweaks"]["highQualityWallpaper"], true);
        assert_eq!(mo["tweaks"]["numLockOnLogin"], true);
        assert_eq!(mo["tweaks"]["disableAdsAndTips"], true);
        assert_eq!(mo["tweaks"]["disableCommDucking"], true);
        assert_eq!(mo["tweaks"]["disableReservedStorage"], false);
        assert_eq!(mo["tweaks"]["disableStartupDelay"], true);
        assert_eq!(mo["tweaks"]["disableWer"], true);
        assert_eq!(mo["tweaks"]["taskbarCombine"], "default");
        assert_eq!(mo["tweaks"]["enableTaskbarEndTask"], true);
        assert_eq!(mo["tweaks"]["disableAppAiFeatures"], false);
        assert_eq!(mo["tweaks"]["disablePhoneLinkInStart"], false);
        assert_eq!(mo["tweaks"]["disableSettingsHomeAndAds"], false);
        assert_eq!(mo["tweaks"]["disableLockScreenWidgets"], true);
        assert_eq!(mo["tweaks"]["disableSearchHighlights"], true);
        assert_eq!(mo["tweaks"]["disableWindowsBackup"], true);
        assert_eq!(mo["tweaks"]["disableScoobe"], true);
        assert_eq!(mo["tweaks"]["disableStartAccountNotifications"], true);
        assert_eq!(mo["tweaks"]["hideExplorerCloudRecommendations"], true);
        assert_eq!(mo["tweaks"]["disableGameDvr"], false);
        assert_eq!(mo["tweaks"]["disableFastStartup"], false);
        assert_eq!(mo["tweaks"]["disableModernStandbyNet"], false);
        assert_eq!(mo["tweaks"]["enableLongPaths"], true);
        assert_eq!(mo["tweaks"]["disableStickyKeys"], true);
        assert_eq!(mo["tweaks"]["disableMouseAcceleration"], false);
        assert_eq!(mo["tweaks"]["hideExplorerGallery"], false);
        assert_eq!(mo["tweaks"]["hideDuplicateRemovableDrives"], true);
        assert_eq!(mo["tweaks"]["enableClipboardHistory"], false);
        assert_eq!(mo["tweaks"]["disableDeliveryOptimization"], true);
        assert_eq!(mo["tweaks"]["excludeDriverUpdates"], false);
        assert!(mo["tweaks"].get("disableBackgroundApps").is_none());

        // Explicit false overrides must stay forced true when EEA is enabled
        let eea_override_prof = json!({
            "meta": { "code": "Eea", "version": "261230" },
            "eeaRegion": { "enabled": true, "country": "de" },
            "securityAndTweaks": {
                "disableLockScreenWidgets": false,
                "disableSearchHighlights": false,
                "disableWindowsBackup": false,
                "disableScoobe": false,
                "disableStartAccountNotifications": false,
                "hideExplorerCloudRecommendations": false
            }
        });
        let mo_eea_raw =
            render_modernopt_config_json(&eea_override_prof, &real_tcat, "26H2", "Eea", "261230")
                .unwrap();
        let mo_eea: Value = serde_json::from_str(&mo_eea_raw).unwrap();
        for id in EEA_LINKED_TWEAK_IDS {
            assert_eq!(
                mo_eea["tweaks"][*id], true,
                "Expected EEA-linked tweak {id} forced true when EEA enabled"
            );
        }

        // When EEA is disabled, defaults and explicit user overrides are respected freely
        let non_eea_def_prof = json!({
            "meta": { "code": "NoEea", "version": "261230" },
            "eeaRegion": { "enabled": false, "country": "de" },
            "securityAndTweaks": {}
        });
        let mo_off_def: Value = serde_json::from_str(
            &render_modernopt_config_json(&non_eea_def_prof, &real_tcat, "26H2", "NoEea", "261230")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(mo_off_def["tweaks"]["disableLockScreenWidgets"], true);
        assert_eq!(mo_off_def["tweaks"]["disableSearchHighlights"], true);
        assert_eq!(mo_off_def["tweaks"]["disableWindowsBackup"], false);
        assert_eq!(mo_off_def["tweaks"]["disableScoobe"], true);
        assert_eq!(mo_off_def["tweaks"]["disableStartAccountNotifications"], true);
        assert_eq!(mo_off_def["tweaks"]["hideExplorerCloudRecommendations"], true);

        let non_eea_ovr_prof = json!({
            "meta": { "code": "NoEeaOvr", "version": "261230" },
            "eeaRegion": { "enabled": false, "country": "de" },
            "securityAndTweaks": { "disableScoobe": false, "disableWindowsBackup": true }
        });
        let mo_off_ovr: Value = serde_json::from_str(
            &render_modernopt_config_json(
                &non_eea_ovr_prof,
                &real_tcat,
                "26H2",
                "NoEeaOvr",
                "261230",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(mo_off_ovr["tweaks"]["disableScoobe"], false);
        assert_eq!(mo_off_ovr["tweaks"]["disableWindowsBackup"], true);
    }

    #[test]
    fn validates_volume_keys_and_expands_meta_code_templates() {
        for bad in ["", ".", "..", r"..\evil", "a/b", "CON", "NUL", "bad name"] {
            assert!(validate_volume_key(bad).is_err(), "should reject '{bad}'");
        }
        assert!(validate_volume_key("Admin").is_ok());
        assert!(validate_volume_key("New_Account-2").is_ok());

        let stage = std::env::temp_dir().join(format!("ws_tmpl_test_{}", std::process::id()));
        let prof = json!({
            "meta": { "code": "Std_${date(YYYY)}", "version": "${date(YYMMDD)}", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
            "bypass": {},
            "features": { "builtinSudoMode": "inline" },
            "eeaRegion": {},
            "likeLtsc": {},
            "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
            "securityAndTweaks": { "disableWer": true, "hideQuickAccessRecent": false },
            "packs": {},
            "volumes": [
                { "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "Vol_${code}", "descTemplate": "Desc_${code}" }
            ],
            "output": { "isoLabel": "W11_${code}" }
        });
        let vars = HashMap::new();
        let res = render_workflow_artifacts(&stage, &prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars, "", false).unwrap();
        assert!(!res.code.contains("${date("));
        assert_eq!(res.volumes[0].name, format!("Vol_{}", res.code));
        assert_eq!(res.iso_label, format!("W11_{}", res.code));

        // Duplicate volume keys (case-insensitive) must be rejected
        let mut dup_prof = prof.clone();
        dup_prof["volumes"] = json!([
            { "key": "Admin", "inherit": false, "nameTemplate": "A", "descTemplate": "A" },
            { "key": "admin", "inherit": true, "nameTemplate": "B", "descTemplate": "B" }
        ]);
        assert!(render_workflow_artifacts(&stage, &dup_prof, &json!({}), &json!({}), Path::new("nonexistent"), &vars, "", false).is_err());
        let _ = fs::remove_dir_all(&stage);
    }

    #[test]
    fn renders_pack_order_tristate_timing_and_stage_order() {
        let pcat = json!({
            "packs": [
                { "id": "vcredist", "name": "VC++", "packFilePattern": "VisualCppRedist_*_Pack.7z", "defaultPackFile": "VisualCppRedist_AIO_Pack.7z" },
                { "id": "7zip", "name": "7-Zip", "packFilePattern": "7Zip*_X64_Pack.7z", "defaultPackFile": "7Zip_X64_Pack.7z" }
            ]
        });
        let prof = json!({
            "meta": { "code": "Std", "version": "261227", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
            "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
            "packs": {
                "deployOrderCustomize": "BeforeTask",
                "desktopOrderCustomize": "AfterTask",
                "vcredist": { "enabled": true, "mode": "full_aio" },
                "7zip": { "enabled": true },
                "packOrder": ["custom:pre-tool", "vcredist", "7zip", "custom:post-script"],
                "customPacks": [
                    { "id": "post-script", "file": "Post.Pack", "title": "Post", "runTiming": "pack_default", "osUpdate": true },
                    { "id": "pre-tool", "file": "Pre_Pack.7z", "title": "Pre", "runTiming": "deploy", "osUpdate": false },
                    { "id": "legacy-desk", "file": "Legacy_Pack.7z", "title": "Legacy", "firstDesktop": true }
                ]
            },
            "volumes": [{ "key": "Admin", "inherit": false, "enableAdminUser": true, "skipOobe": true, "nameTemplate": "A", "descTemplate": "A" }]
        });

        let pk = render_pack_config(&prof, &pcat, Path::new("nonexistent"), false).unwrap();
        assert_eq!(pk.pack_count, 6);
        let p1 = pk.content.find("[Pack1]\r\nRun=1\r\nPack_Name=Pre_Pack.7z").unwrap();
        let p2 = pk.content.find("[Pack2]\r\nRun=1\r\nPack_Name=VisualCppRedist_AIO_Pack.7z").unwrap();
        let p3 = pk.content.find("[Pack3]\r\nRun=1\r\nPack_Name=VisualCppRedist_AIO_Pack.7z").unwrap();
        let p4 = pk.content.find("[Pack4]\r\nRun=1\r\nPack_Name=7Zip_X64_Pack.7z").unwrap();
        let p5 = pk.content.find("[Pack5]\r\nRun=1\r\nPack_Name=Post.Pack").unwrap();
        let p6 = pk.content.find("[Pack6]\r\nRun=1\r\nPack_Name=Legacy_Pack.7z").unwrap();
        assert!(p1 < p2 && p2 < p3 && p3 < p4 && p4 < p5 && p5 < p6);
        assert!(pk.content.contains("Pack_Name=Pre_Pack.7z\r\nPack_Title=Pre\r\nFirstDesktop=0"));
        assert!(pk.content.contains("Pack_Name=Post.Pack\r\nPack_Title=Post\r\nOSUpdate=1\r\n[Pack6]"));
        assert!(pk.content.contains("Pack_Name=Legacy_Pack.7z\r\nPack_Title=Legacy\r\nFirstDesktop=1"));

        let wtdr = render_wtdr_config(&prof, &prof["volumes"][0]).unwrap();
        assert!(wtdr.contains("Deploy_OrderCustomize=BeforeTask\r\nDesktop_OrderCustomize=AfterTask"));

        let mut bad_stage = prof.clone();
        bad_stage["packs"]["deployOrderCustomize"] = json!("InvalidVal");
        assert!(render_wtdr_config(&bad_stage, &bad_stage["volumes"][0]).is_err());

        let mut bad_rt = prof.clone();
        bad_rt["packs"]["customPacks"][0]["runTiming"] = json!("bogus");
        assert!(render_pack_config(&bad_rt, &pcat, Path::new("nonexistent"), false).is_err());
    }

    #[test]
    fn renders_oobe_xml_only_when_eea_sync_geo_enabled() {
        let pcat = json!({ "packs": [] });
        let tcat = json!({ "forcedDisabledTisKeys": [], "tweaks": [] });
        let base_dir = std::env::temp_dir().join(format!("ws_oobe_xml_{}", std::process::id()));
        let vars = HashMap::new();

        let make_prof = |enabled: bool, sync: bool, country: &str| {
            json!({
                "meta": { "code": "T", "version": "261230", "website": "", "registeredOrganization": "W", "registeredOwner": "U", "timeZone": "China Standard Time", "workgroup": "WORKGROUP" },
                "eeaRegion": { "enabled": enabled, "country": country, "syncUserGeo": sync, "uninstallEdge": false },
                "deployUi": { "hostname": { "enabled": false, "mode": 3, "name": "W11" } },
                "packs": {},
                "volumes": [{ "key": "NewAccount", "inherit": false, "enableAdminUser": false, "skipOobe": false, "nameTemplate": "N", "descTemplate": "N" }]
            })
        };

        let s_on = base_dir.join("on");
        let prof_on = make_prof(true, true, "se");
        render_workflow_artifacts(&s_on, &prof_on, &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        let o1 = s_on.join(r"common\Windows\System32\Oobe\Info\Oobe.xml");
        let o2 = s_on.join(r"common\Windows\System32\Oobe\Info\default\Oobe.xml");
        assert!(o1.is_file());
        assert!(o2.is_file());
        let txt = fs::read_to_string(&o1).unwrap();
        assert!(!txt.starts_with('\u{feff}'));
        assert!(validate_xml_well_formed(&txt).is_ok());
        assert!(txt.contains("<location>221</location>"));
        assert_eq!(fs::read_to_string(&o2).unwrap(), txt);

        let s_off_en = base_dir.join("off_en");
        render_workflow_artifacts(&s_off_en, &make_prof(false, true, "se"), &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        assert!(!s_off_en.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());

        let s_off_sync = base_dir.join("off_sync");
        render_workflow_artifacts(&s_off_sync, &make_prof(true, false, "se"), &tcat, &pcat, Path::new("nonexistent"), &vars, "26H2", false).unwrap();
        assert!(!s_off_sync.join(r"common\Windows\System32\Oobe\Info\Oobe.xml").exists());

        let _ = fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn rendered_artifacts_enforce_byte_level_encodings_and_minimal_profile_defaults() {
        let pcat = json!({
            "packs": [
                { "id": "7zip", "name": "7-Zip", "packFilePattern": "7Zip*_X64_Pack.7z", "defaultPackFile": "7Zip_X64_Pack.7z", "firstDesktop": false, "osUpdate": true }
            ]
        });
        let tcat = json!({
            "forcedDisabledTisKeys": ["Optimize/DeleteScheduledDefrag"],
            "tweaks": [
                { "id": "showFileExt", "target": "tis", "tisKey": "Shell/Explorer/DismPP_ShowFileExtName", "defaultValue": true }
            ]
        });
        // Minimal partial legacy profile missing optional sections
        let minimal_prof = json!({
            "meta": { "code": "MIN", "version": "261230" },
            "packs": {
                "7zip": { "enabled": true },
                "customPacks": [
                    { "id": "legacy-only", "file": "Legacy_中文_Pack.7z", "title": "旧版测试包", "firstDesktop": true }
                ]
            },
            "volumes": [
                { "key": "Admin", "enableAdminUser": true, "skipOobe": true, "nameTemplate": "Win11" }
            ]
        });
        let stage = std::env::temp_dir().join(format!("ws_enc_stage_{}", std::process::id()));
        let _ = fs::remove_dir_all(&stage);
        let vars = HashMap::new();
        render_workflow_artifacts(&stage, &minimal_prof, &tcat, &pcat, Path::new("nonexistent"), &vars, "25H2", false).unwrap();

        let nobom_files = [
            r"common\Windows\Windsys.ini",
            r"common\Windsys_Setup\WTDR\WTDR_SysOpt.ini",
            r"common\Windsys_Setup\tis\config.ini",
            r"common\Windsys_Setup\ModernOpt\config.json",
            r"volumes\Admin\Windows\Panther\unattend.xml",
            r"volumes\Admin\Windsys_Setup\WTDR\WTDR_Config.ini",
        ];
        for rel in nobom_files {
            let bytes = fs::read(stage.join(rel)).unwrap();
            assert!(
                !(bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF),
                "{rel} must NOT contain UTF-8 BOM"
            );
            let txt = std::str::from_utf8(&bytes).unwrap();
            assert!(txt.contains("\r\n"), "{rel} must use CRLF line endings");
        }

        let pk_bytes = fs::read(stage.join(r"common\Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini")).unwrap();
        let (decoded, _, had_err) = encoding_rs::GBK.decode(&pk_bytes);
        assert!(!had_err, "Pack_Config.ini must be valid GBK/CP936");
        assert!(decoded.contains("\r\n"), "Pack_Config.ini must use CRLF");
        assert!(decoded.contains("旧版测试包"));
        assert!(decoded.contains("FirstDesktop=1"));

        let _ = fs::remove_dir_all(&stage);
    }
}
