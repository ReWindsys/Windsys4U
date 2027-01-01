use serde::Serialize;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindsysIni {
    pub code: String,
    pub ver: String,
    pub build_time: String,
    pub website: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployMessage {
    pub hey_wp: bool,
    pub message: String,
    pub wp_message: String,
    pub progress: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemUsage {
    pub total_mb: u64,
    pub used_mb: u64,
    pub percent: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerInfo {
    pub distro: String,
    pub sku: String,
    pub release: String,
    pub ver_code: String,
    pub ubr: u32,
    pub arch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsInfo {
    pub install_date: Option<u64>,
    pub cpu: String,
    pub mem_bytes: u64,
    pub graphics: Option<String>,
    pub graphics_mem_mb: Option<u64>,
    pub host_name: String,
    pub user_name: String,
    pub uefi: bool,
    pub virtual_machine: bool,
    pub active: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub ver: VerInfo,
    pub os: OsInfo,
}

pub struct CpuSampler {
    last: Mutex<Option<(u64, u64, u64)>>,
}

impl CpuSampler {
    pub fn new() -> Self {
        Self {
            last: Mutex::new(read_cpu_times()),
        }
    }

    pub fn sample_percent(&self) -> f64 {
        let now = match read_cpu_times() {
            Some(t) => t,
            None => return 0.0,
        };
        let mut guard = match self.last.lock() {
            Ok(g) => g,
            Err(_) => return 0.0,
        };
        let pct = if let Some(prev) = *guard {
            let idle = now.0.saturating_sub(prev.0);
            let kernel = now.1.saturating_sub(prev.1);
            let user = now.2.saturating_sub(prev.2);
            let total = kernel.saturating_add(user);
            if total > 0 {
                let busy = total.saturating_sub(idle);
                ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        *guard = Some(now);
        pct
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_cpu_times() -> Option<(u64, u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    unsafe {
        let mut idle: FILETIME = std::mem::zeroed();
        let mut kernel: FILETIME = std::mem::zeroed();
        let mut user: FILETIME = std::mem::zeroed();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            Some((ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user)))
        } else {
            None
        }
    }
}

pub fn read_windsys_ini() -> Option<WindsysIni> {
    let win_dir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let path = win_dir.join("Windsys.ini");
    let bytes = fs::read(path).ok()?;
    let raw = String::from_utf8_lossy(&bytes);

    let mut code = String::new();
    let mut ver = String::new();
    let mut build_time = String::new();
    let mut website = String::new();
    let mut in_section = false;

    for line in raw.lines() {
        let t = line.trim().trim_start_matches('\u{feff}');
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            in_section = t[1..t.len() - 1].eq_ignore_ascii_case("Windsys");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let key = k.trim();
            let val = v.trim().to_string();
            if key.eq_ignore_ascii_case("Code") {
                code = val;
            } else if key.eq_ignore_ascii_case("Ver") {
                ver = val;
            } else if key.eq_ignore_ascii_case("BuildTime") {
                build_time = val;
            } else if key.eq_ignore_ascii_case("Website") {
                website = val;
            }
        }
    }

    if code.is_empty() && ver.is_empty() {
        return None;
    }

    Some(WindsysIni {
        code,
        ver,
        build_time,
        website,
    })
}

/// Reads `[OOBE_BG] BlackTheme` from `%SystemDrive%\Windsys_Setup\WTDR\WTDR_Config.ini`.
/// Defaults to `true` (pure black full-screen backdrop) unless explicitly configured as `0`.
pub fn read_oobe_black_theme() -> bool {
    let sys_drive = std::env::var_os("SystemDrive")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\"));
    let cfg_path = sys_drive
        .join("Windsys_Setup")
        .join("WTDR")
        .join("WTDR_Config.ini");
    let Ok(bytes) = fs::read(cfg_path) else {
        return true;
    };
    let raw = String::from_utf8_lossy(&bytes);
    let mut in_section = false;
    for line in raw.lines() {
        let t = line.trim().trim_start_matches('\u{feff}');
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            in_section = t[1..t.len() - 1].trim().eq_ignore_ascii_case("OOBE_BG");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim().eq_ignore_ascii_case("BlackTheme") {
                return v.trim() != "0";
            }
        }
    }
    true
}

#[cfg(windows)]
unsafe fn reg_read_string(
    hkey: windows_sys::Win32::System::Registry::HKEY,
    name: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegQueryValueExW, REG_EXPAND_SZ, REG_SZ};
    let wname = to_wide(name);
    let mut reg_type = 0u32;
    let mut size = 0u32;
    if RegQueryValueExW(
        hkey,
        wname.as_ptr(),
        std::ptr::null_mut(),
        &mut reg_type,
        std::ptr::null_mut(),
        &mut size,
    ) != 0
        || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
        || size == 0
    {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    if RegQueryValueExW(
        hkey,
        wname.as_ptr(),
        std::ptr::null_mut(),
        &mut reg_type,
        buf.as_mut_ptr() as *mut u8,
        &mut size,
    ) != 0
    {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]).trim().to_string())
}

#[cfg(windows)]
unsafe fn reg_read_dword(
    hkey: windows_sys::Win32::System::Registry::HKEY,
    name: &str,
) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegQueryValueExW, REG_DWORD};
    let wname = to_wide(name);
    let mut reg_type = 0u32;
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    if RegQueryValueExW(
        hkey,
        wname.as_ptr(),
        std::ptr::null_mut(),
        &mut reg_type,
        &mut val as *mut u32 as *mut u8,
        &mut size,
    ) != 0
        || reg_type != REG_DWORD
    {
        return None;
    }
    Some(val)
}

#[cfg(windows)]
unsafe fn reg_read_u32_flex(
    hkey: windows_sys::Win32::System::Registry::HKEY,
    name: &str,
) -> Option<u32> {
    reg_read_dword(hkey, name).or_else(|| reg_read_string(hkey, name)?.parse::<u32>().ok())
}

#[cfg(windows)]
pub fn read_deploy_message() -> Option<DeployMessage> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_32KEY,
    };
    let sub = to_wide(r"SOFTWARE\WTDR");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for sam in [KEY_READ, KEY_READ | KEY_WOW64_32KEY] {
            unsafe {
                let mut hkey: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(root, sub.as_ptr(), 0, sam, &mut hkey) == 0 {
                    let hey_wp = reg_read_u32_flex(hkey, "HeyWP").unwrap_or(0) != 0;
                    let message = reg_read_string(hkey, "Message").unwrap_or_default();
                    let wp_message = reg_read_string(hkey, "WPMessage").unwrap_or_default();
                    let progress = reg_read_u32_flex(hkey, "Progress").unwrap_or(0).min(100);
                    RegCloseKey(hkey);
                    if !message.is_empty() || !wp_message.is_empty() || progress > 0 {
                        return Some(DeployMessage {
                            hey_wp,
                            message,
                            wp_message,
                            progress,
                        });
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn read_mem_usage() -> MemUsage {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            let total_mb = st.ullTotalPhys / (1024 * 1024);
            let avail_mb = st.ullAvailPhys / (1024 * 1024);
            let used_mb = total_mb.saturating_sub(avail_mb);
            let percent = if total_mb > 0 {
                ((used_mb as f64 / total_mb as f64) * 100.0).round() as u32
            } else {
                0
            };
            return MemUsage {
                total_mb,
                used_mb,
                percent,
            };
        }
    }
    MemUsage {
        total_mb: 0,
        used_mb: 0,
        percent: 0,
    }
}

#[cfg(windows)]
fn read_total_mem_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            return st.ullTotalPhys;
        }
    }
    0
}

#[cfg(windows)]
fn is_uefi_boot() -> bool {
    use windows_sys::Win32::System::SystemInformation::GetFirmwareType;
    unsafe {
        let mut fw_type: i32 = 0;
        if GetFirmwareType(&mut fw_type) != 0 {
            return fw_type == 2; // FirmwareTypeUefi
        }
    }
    false
}

pub fn is_valid_webview2_version(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && trimmed != "0.0.0.0"
}

#[cfg(windows)]
pub fn has_webview2_runtime() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    const SUBKEY_WOW64: &str =
        r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    const SUBKEY_NATIVE: &str =
        r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

    let targets: &[(HKEY, &str)] = &[
        (HKEY_LOCAL_MACHINE, SUBKEY_WOW64),
        (HKEY_LOCAL_MACHINE, SUBKEY_NATIVE),
        (HKEY_CURRENT_USER, SUBKEY_NATIVE),
    ];

    for &(root, subkey) in targets {
        let wsub = to_wide(subkey);
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(root, wsub.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
                let pv = reg_read_string(hkey, "pv");
                RegCloseKey(hkey);
                if let Some(ver) = pv {
                    if is_valid_webview2_version(&ver) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn has_webview2_runtime() -> bool {
    true
}

#[derive(serde::Deserialize)]
struct ExtendedProbe {
    gpu: Option<String>,
    vram_mb: Option<u64>,
    vm: Option<bool>,
    active: Option<String>,
}

fn probe_extended_cim() -> ExtendedProbe {
    // Pure PowerShell CIM + Display Class registry (zero slmgr.vbs / zero VBS!)
    let ps_cmd = r#"
$ErrorActionPreference = 'SilentlyContinue'
$virtPattern = 'virtual|basic display|parsec|oray|idd|remote|indirect|vnc|citrix|mirror'
$candidates = @()
$dispKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
Get-ChildItem -Path $dispKey | Where-Object { $_.PSChildName -match '^\d{4}$' } | ForEach-Object {
    $p = Get-ItemProperty -LiteralPath $_.PSPath
    if ($p.DriverDesc) {
        $name = [string]$p.DriverDesc
        $vramVal = 0
        $qw = $p.'HardwareInformation.qwMemorySize'
        $ms = $p.'HardwareInformation.MemorySize'
        if ($qw -is [byte[]] -and $qw.Length -ge 8) { $vramVal = [int64][math]::Round(([BitConverter]::ToUInt64($qw, 0)) / 1MB) }
        elseif ($qw -and -not ($qw -is [byte[]])) { $vramVal = [int64][math]::Round(([uint64]$qw) / 1MB) }
        elseif ($ms -is [byte[]] -and $ms.Length -ge 4) { $vramVal = [int64][math]::Round(([BitConverter]::ToUInt32($ms, 0)) / 1MB) }
        elseif ($ms -and -not ($ms -is [byte[]])) { $vramVal = [int64][math]::Round(([uint64]$ms) / 1MB) }
        $isVirt = ($name -match $virtPattern)
        $candidates += [PSCustomObject]@{ Name = $name; Vram = $vramVal; IsVirtual = [bool]$isVirt }
    }
}
if ($candidates.Count -eq 0) {
    Get-CimInstance -ClassName Win32_VideoController | ForEach-Object {
        if ($_.Name) {
            $name = [string]$_.Name
            $vramVal = if ($_.AdapterRAM) { [int64][math]::Round([uint64]$_.AdapterRAM / 1MB) } else { 0 }
            $isVirt = ($name -match $virtPattern)
            $candidates += [PSCustomObject]@{ Name = $name; Vram = $vramVal; IsVirtual = [bool]$isVirt }
        }
    }
}
$gpu = $null; $vram = $null
if ($candidates.Count -gt 0) {
    $best = $candidates | Sort-Object @{ Expression = { if ($_.IsVirtual) { 1 } else { 0 } } }, @{ Expression = { -$_.Vram } } | Select-Object -First 1
    $gpu = $best.Name
    if ($best.Vram -gt 0) { $vram = $best.Vram }
}
$cs = Get-CimInstance -ClassName Win32_ComputerSystem
$vm = $false
if ($cs) {
    $m = ("$($cs.Manufacturer) $($cs.Model)").ToLower()
    if ($m -match 'vmware|virtualbox|qemu|kvm|xen|parallels|hyper-v|virtual machine|bochs') { $vm = $true }
}
$active = '未知'
$lics = @(Get-CimInstance -ClassName SoftwareLicensingProduct -Filter "ApplicationID='55c92734-d682-4d71-983e-d6ec3f16059f' AND PartialProductKey IS NOT NULL")
$lic = $lics | Where-Object { $_.LicenseStatus -eq 1 } | Select-Object -First 1
if (-not $lic) { $lic = $lics | Select-Object -First 1 }
if ($lic) {
    if ($lic.LicenseStatus -eq 1) {
        if ($lic.GracePeriodRemaining -gt 0 -and $lic.GracePeriodRemaining -lt 1000000) {
            $active = '已激活 (KMS)'
        } else {
            $active = '已激活'
        }
    } else {
        $active = '未激活'
    }
}
@{ gpu = $gpu; vram_mb = $vram; vm = $vm; active = $active } | ConvertTo-Json -Compress
"#;

    let out = Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(format!(
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; {ps_cmd}"
        ))
        .output();

    if let Ok(o) = out {
        if o.status.success() {
            let txt = String::from_utf8_lossy(&o.stdout);
            if let Some(line) = txt.lines().rev().find(|l| l.trim().starts_with('{')) {
                if let Ok(parsed) = serde_json::from_str::<ExtendedProbe>(line.trim()) {
                    return parsed;
                }
            }
        }
    }
    ExtendedProbe {
        gpu: None,
        vram_mb: None,
        vm: Some(false),
        active: Some("未知".into()),
    }
}

#[cfg(windows)]
pub fn collect_system_info() -> SystemInfo {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let mut edition_id = String::from("Pro");
    let mut build = String::from("0");
    let mut display_ver = String::new();
    let mut ubr = 0u32;
    let mut install_date: Option<u64> = None;
    let mut cpu_name = String::from("未知");

    unsafe {
        let sub_cv = to_wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_cv.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            if let Some(v) = reg_read_string(hkey, "EditionID") {
                edition_id = v;
            }
            if let Some(v) = reg_read_string(hkey, "CurrentBuild") {
                build = v;
            }
            display_ver = reg_read_string(hkey, "DisplayVersion")
                .or_else(|| reg_read_string(hkey, "ReleaseId"))
                .unwrap_or_default();
            ubr = reg_read_dword(hkey, "UBR").unwrap_or(0);
            install_date = reg_read_dword(hkey, "InstallDate").map(|d| d as u64);
            RegCloseKey(hkey);
        }

        let sub_cpu = to_wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
        let mut hcpu: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_cpu.as_ptr(), 0, KEY_READ, &mut hcpu) == 0 {
            if let Some(v) = reg_read_string(hcpu, "ProcessorNameString") {
                cpu_name = v;
            }
            RegCloseKey(hcpu);
        }
    }

    let build_num = build.parse::<u32>().unwrap_or(0);
    let distro = if build_num >= 22000 {
        String::from("Windows 11")
    } else {
        String::from("Windows 10")
    };

    let sku = match edition_id.as_str() {
        "Professional" => "Pro".into(),
        "ProfessionalWorkstation" => "Pro WS".into(),
        "Enterprise" => "Enterprise".into(),
        "EnterpriseS" => "LTSC".into(),
        "Core" => "Home".into(),
        "CoreCountrySpecific" => "Home CN".into(),
        other => other.into(),
    };

    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        other => other,
    }
    .to_string();

    let host_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "未知".into());
    let user_name = std::env::var("USERNAME").unwrap_or_else(|_| "未知".into());
    let ext = probe_extended_cim();

    SystemInfo {
        ver: VerInfo {
            distro,
            sku,
            release: build,
            ver_code: display_ver,
            ubr,
            arch,
        },
        os: OsInfo {
            install_date,
            cpu: cpu_name,
            mem_bytes: read_total_mem_bytes(),
            graphics: ext.gpu,
            graphics_mem_mb: ext.vram_mb,
            host_name,
            user_name,
            uefi: is_uefi_boot(),
            virtual_machine: ext.vm.unwrap_or(false),
            active: ext.active.unwrap_or_else(|| "未知".into()),
        },
    }
}
