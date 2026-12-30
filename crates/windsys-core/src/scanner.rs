use crate::appx::is_appx_framework_package;
use crate::encoding::{decode_text_auto, is_win_drive_root, strip_win_verbatim_prefix};
use crate::tools::{silent_command, WorkflowTools};
use crate::wim_xml::{read_wim_xml_images, select_image_for_scan, WimImageInfo};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedAppxPackage {
    pub id: String,
    pub version: String,
    pub in_catalog: bool,
    pub catalog_group: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownAppxPackage {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageAppxScanResult {
    pub ok: bool,
    pub source_path: String,
    pub resolved_wim_path: String,
    pub selected_index: u32,
    pub selected_edition: String,
    pub build_ver: String,
    pub arch: String,
    pub scanner: String,
    pub elapsed_ms: u64,
    pub total_found: usize,
    pub framework_count: usize,
    pub editions: Vec<WimImageInfo>,
    pub packages: Vec<ScannedAppxPackage>,
    pub unknown_packages: Vec<UnknownAppxPackage>,
    pub missing_catalog_ids: Vec<String>,
    pub has_embedded_profile: bool,
    pub embedded_profile_yaml: String,
}

enum MountBackend {
    #[cfg(windows)]
    VhdHandle {
        handle: usize,
        iso_path: PathBuf,
    },
    PowerShell {
        iso_path: PathBuf,
    },
}

struct IsoMountGuard {
    backend: Option<MountBackend>,
    drive_root: PathBuf,
}

impl IsoMountGuard {
    fn mount_readonly(iso_path: &Path) -> Result<Self, String> {
        #[cfg(windows)]
        {
            if let Ok(guard) = mount_iso_via_vhd_api(iso_path) {
                return Ok(guard);
            }
        }
        mount_iso_via_powershell_fallback(iso_path)
    }

    fn root(&self) -> &Path {
        &self.drive_root
    }
}

impl Drop for IsoMountGuard {
    fn drop(&mut self) {
        let Some(backend) = self.backend.take() else {
            return;
        };
        match backend {
            #[cfg(windows)]
            MountBackend::VhdHandle { handle, iso_path } => {
                unsafe {
                    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
                    use windows_sys::Win32::Storage::Vhd::{
                        DetachVirtualDisk, DETACH_VIRTUAL_DISK_FLAG_NONE,
                    };
                    let h = handle as HANDLE;
                    let _ = DetachVirtualDisk(h, DETACH_VIRTUAL_DISK_FLAG_NONE, 0);
                    CloseHandle(h);
                }
                let _ = iso_path;
            }
            MountBackend::PowerShell { iso_path } => {
                let p = strip_win_verbatim_prefix(&iso_path).replace('\'', "''");
                let _ = silent_command("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-Command",
                        &format!(
                            "Dismount-DiskImage -ImagePath '{}' -ErrorAction SilentlyContinue | Out-Null",
                            p
                        ),
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn mount_iso_via_vhd_api(iso_path: &Path) -> Result<IsoMountGuard, String> {
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SHARING_VIOLATION, ERROR_SUCCESS, GENERIC_READ, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::Storage::Vhd::{
        AttachVirtualDisk, DetachVirtualDisk, GetVirtualDiskPhysicalPath, OpenVirtualDisk,
        ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY, DETACH_VIRTUAL_DISK_FLAG_NONE,
        OPEN_VIRTUAL_DISK_FLAG_NONE, VIRTUAL_DISK_ACCESS_ATTACH_RO, VIRTUAL_DISK_ACCESS_GET_INFO,
        VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
    };
    use windows_sys::Win32::System::Ioctl::{IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    // Microsoft Vendor GUID for ISO/VHD: {EC984AEC-A0F9-47E9-901F-71415A66345B}
    let vendor_ms = GUID {
        data1: 0xEC98_4AEC,
        data2: 0xA0F9,
        data3: 0x47E9,
        data4: [0x90, 0x1F, 0x71, 0x41, 0x5A, 0x66, 0x34, 0x5B],
    };
    let vst = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VendorId: vendor_ms,
    };

    let wide_iso = to_wide_null(&strip_win_verbatim_prefix(iso_path));
    let mut handle: HANDLE = std::ptr::null_mut();
    let access = VIRTUAL_DISK_ACCESS_ATTACH_RO | VIRTUAL_DISK_ACCESS_GET_INFO;
    let open_rc = unsafe {
        OpenVirtualDisk(
            &vst,
            wide_iso.as_ptr(),
            access,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            std::ptr::null(),
            &mut handle,
        )
    };
    if open_rc != ERROR_SUCCESS || handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(format!("OpenVirtualDisk failed (err {open_rc})"));
    }

    let attach_flags = ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY;
    let attach_rc = unsafe {
        AttachVirtualDisk(handle, std::ptr::null_mut(), attach_flags, 0, std::ptr::null(), std::ptr::null())
    };
    if attach_rc != ERROR_SUCCESS {
        unsafe { CloseHandle(handle) };
        if attach_rc == ERROR_SHARING_VIOLATION {
            return Err("ISO already attached or locked".into());
        }
        return Err(format!("AttachVirtualDisk failed (err {attach_rc})"));
    }

    // Read physical device path (e.g., \\.\CDROM1) and match drive letter by STORAGE_DEVICE_NUMBER
    let mut found_drive: Option<PathBuf> = None;
    let mut path_buf = vec![0u16; 260];
    let mut bytes_size = (path_buf.len() * 2) as u32;
    let phys_rc = unsafe { GetVirtualDiskPhysicalPath(handle, &mut bytes_size, path_buf.as_mut_ptr()) };
    if phys_rc == ERROR_SUCCESS {
        let nul = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        let phys_path = String::from_utf16_lossy(&path_buf[..nul]);
        let phys_wide = to_wide_null(&phys_path);

        let target_dev_num = unsafe {
            let h_dev = CreateFileW(
                phys_wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h_dev == INVALID_HANDLE_VALUE {
                None
            } else {
                let mut sdn = std::mem::zeroed::<STORAGE_DEVICE_NUMBER>();
                let mut ret = 0u32;
                let ok = DeviceIoControl(
                    h_dev,
                    IOCTL_STORAGE_GET_DEVICE_NUMBER,
                    std::ptr::null(),
                    0,
                    (&mut sdn as *mut STORAGE_DEVICE_NUMBER).cast(),
                    std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                    &mut ret,
                    std::ptr::null_mut(),
                );
                CloseHandle(h_dev);
                if ok != 0 {
                    Some((sdn.DeviceType, sdn.DeviceNumber))
                } else {
                    None
                }
            }
        };

        if let Some((dev_type, dev_num)) = target_dev_num {
            const DRIVE_CDROM: u32 = 5;
            for _attempt in 0..16 {
                let mask = unsafe { GetLogicalDrives() };
                for bit in 0..26u32 {
                    if (mask & (1 << bit)) == 0 {
                        continue;
                    }
                    let letter = (b'A' + bit as u8) as char;
                    let root_str = format!("{letter}:\\");
                    let root_w = to_wide_null(&root_str);
                    if unsafe { GetDriveTypeW(root_w.as_ptr()) } != DRIVE_CDROM {
                        continue;
                    }
                    let vol_w = to_wide_null(&format!(r"\\.\{letter}:"));
                    let matched = unsafe {
                        let hv = CreateFileW(
                            vol_w.as_ptr(),
                            GENERIC_READ,
                            FILE_SHARE_READ | FILE_SHARE_WRITE,
                            std::ptr::null(),
                            OPEN_EXISTING,
                            0,
                            std::ptr::null_mut(),
                        );
                        if hv == INVALID_HANDLE_VALUE {
                            false
                        } else {
                            let mut sdn = std::mem::zeroed::<STORAGE_DEVICE_NUMBER>();
                            let mut ret = 0u32;
                            let ok = DeviceIoControl(
                                hv,
                                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                                std::ptr::null(),
                                0,
                                (&mut sdn as *mut STORAGE_DEVICE_NUMBER).cast(),
                                std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                                &mut ret,
                                std::ptr::null_mut(),
                            );
                            CloseHandle(hv);
                            ok != 0 && sdn.DeviceType == dev_type && sdn.DeviceNumber == dev_num
                        }
                    };
                    if matched {
                        found_drive = Some(PathBuf::from(root_str));
                        break;
                    }
                }
                if found_drive.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }

    if let Some(drive_root) = found_drive {
        Ok(IsoMountGuard {
            backend: Some(MountBackend::VhdHandle {
                handle: handle as usize,
                iso_path: iso_path.to_path_buf(),
            }),
            drive_root,
        })
    } else {
        unsafe {
            let _ = DetachVirtualDisk(handle, DETACH_VIRTUAL_DISK_FLAG_NONE, 0);
            CloseHandle(handle);
        }
        Err("VHD API mounted ISO but failed resolving assigned drive letter".into())
    }
}

fn mount_iso_via_powershell_fallback(iso_path: &Path) -> Result<IsoMountGuard, String> {
    let abs = strip_win_verbatim_prefix(iso_path);
    let escaped = abs.replace('\'', "''");
    let script = format!(
        "$p = '{escaped}'; \
         $did = $false; \
         $img = Get-DiskImage -ImagePath $p -ErrorAction SilentlyContinue; \
         if (-not ($img -and $img.Attached)) {{ Mount-DiskImage -ImagePath $p -PassThru | Out-Null; $did = $true }}; \
         $dl = $null; \
         for ($i = 0; $i -lt 16; $i++) {{ \
           $v = Get-DiskImage -ImagePath $p -ErrorAction SilentlyContinue | Get-Volume -ErrorAction SilentlyContinue | Where-Object {{ $_.DriveLetter }} | Select-Object -First 1; \
           if ($v -and $v.DriveLetter) {{ $dl = [string]$v.DriveLetter; break }}; \
           Start-Sleep -Milliseconds 250; \
         }}; \
         if (-not $dl) {{ throw 'NO_DRIVE_LETTER' }}; \
         Write-Output \"$did|$dl\""
    );
    let out = silent_command("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法调用 PowerShell 挂载 ISO: {e}"))?;
    if !out.status.success() {
        let err = decode_text_auto(&out.stderr).trim().to_string();
        return Err(format!("挂载 ISO 失败: {err}"));
    }
    let stdout = decode_text_auto(&out.stdout);
    let last = stdout.lines().rev().find(|l| l.contains('|')).unwrap_or("");
    let mut parts = last.trim().splitn(2, '|');
    let did = parts
        .next()
        .map(|s| s.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let letter = parts.next().unwrap_or("").trim();
    if letter.len() != 1 {
        return Err(format!("挂载 ISO 后未获取到盘符: {abs}"));
    }
    Ok(IsoMountGuard {
        backend: if did {
            Some(MountBackend::PowerShell {
                iso_path: iso_path.to_path_buf(),
            })
        } else {
            None
        },
        drive_root: PathBuf::from(format!("{letter}:\\")),
    })
}

fn find_install_image_in_root(root_dir: &Path) -> Result<PathBuf, String> {
    let wim = root_dir.join("sources").join("install.wim");
    if wim.is_file() {
        return Ok(wim);
    }
    let esd = root_dir.join("sources").join("install.esd");
    if esd.is_file() {
        return Ok(esd);
    }
    Err(format!(
        "在 '{}' 下未找到 sources\\install.wim 或 sources\\install.esd。",
        root_dir.display()
    ))
}

fn list_windows_apps_entries(
    image_path: &Path,
    index: u32,
    tools: &WorkflowTools,
) -> Result<(String, Vec<String>), String> {
    if let Some(ref wimlib) = tools.wimlib_path {
        if let Ok(out) = silent_command(wimlib)
            .arg("dir")
            .arg(image_path)
            .arg(index.to_string())
            .arg(r"--path=\Program Files\WindowsApps")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            if out.status.success() {
                static RE: OnceLock<Regex> = OnceLock::new();
                let re = RE.get_or_init(|| {
                    Regex::new(r"(?i)^\\Program Files\\WindowsApps\\([^\\]+)$").unwrap()
                });
                let text = decode_text_auto(&out.stdout);
                let entries: Vec<String> = text
                    .lines()
                    .filter_map(|l| re.captures(l.trim()).map(|c| c[1].to_string()))
                    .collect();
                return Ok(("wimlib".into(), entries));
            }
        }
    }

    if let Some(ref sz) = tools.seven_zip_path {
        static RE7: OnceLock<Regex> = OnceLock::new();
        let re = RE7.get_or_init(|| {
            Regex::new(r"(?i)^(?:\d+\\)?Program Files\\WindowsApps\\([^\\]+)$").unwrap()
        });
        let patterns: Vec<String> = if index == 1 {
            vec![
                format!(r"{index}\Program Files\WindowsApps\*"),
                r"Program Files\WindowsApps\*".into(),
            ]
        } else {
            vec![format!(r"{index}\Program Files\WindowsApps\*")]
        };
        for pat in patterns {
            if let Ok(out) = silent_command(sz)
                .args(["l", "-ba", "-sccUTF-8"])
                .arg(image_path)
                .arg(&pat)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
            {
                if out.status.success() {
                    let text = decode_text_auto(&out.stdout);
                    let mut entries = Vec::new();
                    for line in text.lines() {
                        if let Some((byte_idx, _)) = line.char_indices().nth(53) {
                            let rel = line[byte_idx..].trim();
                            if let Some(c) = re.captures(rel) {
                                entries.push(c[1].to_string());
                            }
                        }
                    }
                    if !entries.is_empty() {
                        return Ok(("7zip".into(), entries));
                    }
                }
            }
        }
    }

    Err("无法列出源镜像中的 \\Program Files\\WindowsApps（请确认已安装 wimlib 或 7-Zip）。".into())
}

fn read_embedded_profile_snapshot(
    iso_root_dir: Option<&Path>,
    wim_file: &Path,
    index: u32,
    tools: &WorkflowTools,
) -> String {
    if let Some(root) = iso_root_dir {
        let iso_snap = root.join("Windsys_Profile.yaml");
        if iso_snap.is_file() {
            if let Ok(txt) = fs::read_to_string(&iso_snap) {
                let clean = txt.trim_start_matches('\u{feff}').to_string();
                if !clean.trim().is_empty() {
                    return clean;
                }
            }
        }
    }

    if let Some(ref wimlib) = tools.wimlib_path {
        if let Ok(out) = silent_command(wimlib)
            .arg("extract")
            .arg(wim_file)
            .arg(index.to_string())
            .arg(r"\Windsys_Setup\Windsys_Profile.yaml")
            .arg("--to-stdout")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() && !out.stdout.is_empty() {
                let txt = decode_text_auto(&out.stdout);
                if txt.lines().any(|l| l.starts_with("meta:")) {
                    return txt;
                }
            }
        }
    }

    if let Some(ref sz) = tools.seven_zip_path {
        let paths: Vec<String> = if index == 1 {
            vec![
                format!(r"{index}\Windsys_Setup\Windsys_Profile.yaml"),
                r"Windsys_Setup\Windsys_Profile.yaml".into(),
            ]
        } else {
            vec![format!(r"{index}\Windsys_Setup\Windsys_Profile.yaml")]
        };
        for inner_path in paths {
            if let Ok(out) = silent_command(sz)
                .args(["x", "-so"])
                .arg(wim_file)
                .arg(&inner_path)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
            {
                if out.status.success() && !out.stdout.is_empty() {
                    let txt = decode_text_auto(&out.stdout);
                    if txt.lines().any(|l| l.starts_with("meta:")) {
                        return txt;
                    }
                }
            }
        }
    }

    String::new()
}

pub fn scan_source_image_appx(
    source_path: &str,
    appx_catalog: &Value,
    tools: &WorkflowTools,
    image_index: u32,
    preferred_edition: &str,
) -> Result<ImageAppxScanResult, String> {
    let started = Instant::now();
    let clean = source_path.trim().trim_matches('"').trim();
    if clean.is_empty() {
        return Err("请先提供源镜像路径（.iso / .wim / .esd 或已挂载盘符）。".into());
    }

    let _iso_guard: Option<IsoMountGuard>;
    let iso_root: Option<PathBuf>;
    let wim_file: PathBuf;

    if let Some(letter) = is_win_drive_root(clean) {
        let drv = PathBuf::from(format!("{letter}:\\"));
        if !drv.is_dir() {
            return Err(format!("无法访问挂载盘符: {}", drv.display()));
        }
        wim_file = find_install_image_in_root(&drv)?;
        iso_root = Some(drv);
        _iso_guard = None;
    } else {
        let p = PathBuf::from(clean);
        if p.is_dir() {
            let abs = PathBuf::from(strip_win_verbatim_prefix(&p.canonicalize().unwrap_or(p)));
            wim_file = find_install_image_in_root(&abs)?;
            iso_root = Some(abs);
            _iso_guard = None;
        } else if p.is_file() {
            let abs = PathBuf::from(strip_win_verbatim_prefix(&p.canonicalize().unwrap_or(p)));
            let ext = abs
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "wim" || ext == "esd" {
                wim_file = abs;
                iso_root = None;
                _iso_guard = None;
            } else if ext == "iso" {
                let guard = IsoMountGuard::mount_readonly(&abs)?;
                let root = guard.root().to_path_buf();
                wim_file = find_install_image_in_root(&root)?;
                iso_root = Some(root);
                _iso_guard = Some(guard);
            } else {
                return Err(format!(
                    "不支持的源镜像类型 '.{ext}'（仅支持 .iso / .wim / .esd 或已挂载盘符）。"
                ));
            }
        } else {
            return Err(format!("源镜像路径不存在: {clean}"));
        }
    }

    let editions = read_wim_xml_images(&wim_file, tools)?;
    let selected = select_image_for_scan(&editions, image_index, preferred_edition)?.clone();
    let (scanner_name, raw_entries) =
        list_windows_apps_entries(&wim_file, selected.index, tools)?;

    let mut catalog_map: HashMap<String, &Value> = HashMap::new();
    let cat_apps = appx_catalog
        .get("apps")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for app in cat_apps {
        if let Some(id) = app.get("id").and_then(Value::as_str).map(str::trim) {
            if !id.is_empty() {
                catalog_map.insert(id.to_ascii_lowercase(), app);
            }
        }
    }

    static PKG_RE: OnceLock<Regex> = OnceLock::new();
    let pkg_re = PKG_RE.get_or_init(|| {
        Regex::new(r"^([A-Za-z0-9.\-]+)_([0-9]+\.[0-9]+\.[0-9]+\.[0-9]+)_([^_]+)_([^_]*)_([a-z0-9]+)$")
            .unwrap()
    });

    // Priority: 0 = main concrete arch package, 1 = other concrete, 2 = neutral_~ bundle stub, 3 = split resource
    let mut pkg_best: HashMap<String, (String, String, u8)> = HashMap::new();
    let mut fw_seen: HashSet<String> = HashSet::new();

    for entry in &raw_entries {
        if let Some(caps) = pkg_re.captures(entry) {
            let pkg_id = &caps[1];
            let ver = &caps[2];
            let arch_tok = &caps[3];
            let res_id = &caps[4];

            if is_appx_framework_package(pkg_id) {
                fw_seen.insert(pkg_id.to_ascii_lowercase());
                continue;
            }

            let rank: u8 = if res_id.is_empty() && !arch_tok.eq_ignore_ascii_case("neutral") {
                0
            } else if res_id.is_empty() {
                1
            } else if res_id == "~" {
                2
            } else {
                3
            };

            let key = pkg_id.to_ascii_lowercase();
            let replace = pkg_best
                .get(&key)
                .map(|(_, _, old_rank)| rank < *old_rank)
                .unwrap_or(true);
            if replace {
                pkg_best.insert(key, (pkg_id.to_string(), ver.to_string(), rank));
            }
        }
    }

    let mut sorted_items: Vec<(String, String)> = pkg_best
        .into_values()
        .map(|(id, ver, _)| (id, ver))
        .collect();
    sorted_items.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    let mut packages = Vec::new();
    let mut unknown_packages = Vec::new();
    let mut present_lower: HashSet<String> = HashSet::new();

    for (pkg_id, ver) in sorted_items {
        let lk = pkg_id.to_ascii_lowercase();
        present_lower.insert(lk.clone());
        if let Some(cat) = catalog_map.get(&lk) {
            packages.push(ScannedAppxPackage {
                id: cat
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(&pkg_id)
                    .to_string(),
                version: ver,
                in_catalog: true,
                catalog_group: cat
                    .get("group")
                    .and_then(Value::as_str)
                    .unwrap_or("system_inbox")
                    .to_string(),
                name: cat
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&pkg_id)
                    .to_string(),
                description: cat
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
        } else {
            packages.push(ScannedAppxPackage {
                id: pkg_id.clone(),
                version: ver.clone(),
                in_catalog: false,
                catalog_group: "discovered".into(),
                name: pkg_id.clone(),
                description: "源镜像中检测到、尚未收录进静态目录的预装应用。".into(),
            });
            unknown_packages.push(UnknownAppxPackage {
                id: pkg_id,
                version: ver,
            });
        }
    }

    let mut missing_catalog_ids = Vec::new();
    for app in cat_apps {
        if let Some(cid) = app.get("id").and_then(Value::as_str).map(str::trim) {
            if !cid.is_empty() && !present_lower.contains(&cid.to_ascii_lowercase()) {
                missing_catalog_ids.push(cid.to_string());
            }
        }
    }

    let embedded_profile_yaml =
        read_embedded_profile_snapshot(iso_root.as_deref(), &wim_file, selected.index, tools);
    let has_embedded_profile = !embedded_profile_yaml.trim().is_empty();

    let result = ImageAppxScanResult {
        ok: true,
        source_path: clean.to_string(),
        resolved_wim_path: strip_win_verbatim_prefix(&wim_file),
        selected_index: selected.index,
        selected_edition: selected.edition_id,
        build_ver: selected.build_ver,
        arch: selected.arch,
        scanner: scanner_name,
        elapsed_ms: started.elapsed().as_millis() as u64,
        total_found: packages.len(),
        framework_count: fw_seen.len(),
        editions,
        packages,
        unknown_packages,
        missing_catalog_ids,
        has_embedded_profile,
        embedded_profile_yaml,
    };

    drop(_iso_guard);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_install_image_prefers_wim_over_esd_and_errors_when_missing() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ws_scan_test_{nanos}"));
        let sources = root.join("sources");
        fs::create_dir_all(&sources).unwrap();

        assert!(find_install_image_in_root(&root).is_err());

        let esd = sources.join("install.esd");
        fs::write(&esd, b"esd").unwrap();
        assert_eq!(find_install_image_in_root(&root).unwrap(), esd);

        let wim = sources.join("install.wim");
        fs::write(&wim, b"wim").unwrap();
        assert_eq!(find_install_image_in_root(&root).unwrap(), wim);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn framework_filter_identifies_dependencies_and_keeps_user_apps() {
        assert!(is_appx_framework_package("Microsoft.VCLibs.140.00"));
        assert!(is_appx_framework_package("Microsoft.UI.Xaml.2.8"));
        assert!(!is_appx_framework_package("Microsoft.WindowsStore"));
        assert!(!is_appx_framework_package("Microsoft.WindowsTerminal"));
    }

    #[test]
    fn read_embedded_profile_snapshot_reads_iso_root_file_without_bom() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ws_scan_snap_{nanos}"));
        fs::create_dir_all(&root).unwrap();
        let snap = "\u{feff}meta:\n  code: SNAP\n";
        fs::write(root.join("Windsys_Profile.yaml"), snap.as_bytes()).unwrap();

        let tools = WorkflowTools {
            seven_zip_path: None,
            oscdimg_path: None,
            wimlib_path: None,
            dism_path: None,
            curl_path: None,
            wshub_built: false,
            is_admin: false,
        };
        let got = read_embedded_profile_snapshot(Some(&root), Path::new("nonexistent.wim"), 1, &tools);
        assert!(got.starts_with("meta:"));
        assert!(got.contains("code: SNAP"));

        let _ = fs::remove_dir_all(&root);
    }
}
