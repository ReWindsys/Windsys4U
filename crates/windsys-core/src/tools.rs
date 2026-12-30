use crate::encoding::decode_text_auto;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTools {
    pub seven_zip_path: Option<PathBuf>,
    pub oscdimg_path: Option<PathBuf>,
    pub wimlib_path: Option<PathBuf>,
    pub dism_path: Option<PathBuf>,
    pub curl_path: Option<PathBuf>,
    pub wshub_built: bool,
    pub is_admin: bool,
}

impl WorkflowTools {
    pub fn has_seven_zip(&self) -> bool {
        self.seven_zip_path.is_some()
    }
    pub fn has_oscdimg(&self) -> bool {
        self.oscdimg_path.is_some()
    }
    pub fn has_wimlib(&self) -> bool {
        self.wimlib_path.is_some()
    }
    pub fn has_dism(&self) -> bool {
        self.dism_path.is_some()
    }
}

pub fn silent_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn system_root_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

pub fn system32_exe(exe_name: &str) -> PathBuf {
    system_root_dir().join("System32").join(exe_name)
}

pub fn system32_powershell() -> PathBuf {
    system_root_dir()
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

pub fn system32_or_path_exe(exe_name: &str) -> Option<PathBuf> {
    let sys = system32_exe(exe_name);
    if sys.is_file() {
        Some(sys)
    } else {
        find_in_path(exe_name)
    }
}

pub fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(exe_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Inspects a PE32/PE32+ binary's Import Directory to determine whether it dynamically
/// imports `dll_name` (case-insensitive). Returns `false` if the file cannot be read or
/// is not a PE image, or if the DLL is statically linked / not imported.
pub fn pe_imports_dll(path: &Path, dll_name: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
    if pe_off + 24 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return false;
    }
    let num_sections = u16::from_le_bytes(bytes[pe_off + 6..pe_off + 8].try_into().unwrap()) as usize;
    let opt_size = u16::from_le_bytes(bytes[pe_off + 20..pe_off + 22].try_into().unwrap()) as usize;
    let opt_off = pe_off + 24;
    if opt_off + opt_size > bytes.len() || opt_size < 2 {
        return false;
    }
    let magic = u16::from_le_bytes(bytes[opt_off..opt_off + 2].try_into().unwrap());
    let dd_off = match magic {
        0x10B => opt_off + 96,  // PE32
        0x20B => opt_off + 112, // PE32+
        _ => return false,
    };
    // Import Table is DataDirectory[1] (offset +8, 8 bytes: RVA + Size)
    if dd_off + 16 > opt_off + opt_size {
        return false;
    }
    let import_rva = u32::from_le_bytes(bytes[dd_off + 8..dd_off + 12].try_into().unwrap());
    if import_rva == 0 {
        return false;
    }

    let sec_table_off = opt_off + opt_size;
    if sec_table_off + num_sections * 40 > bytes.len() {
        return false;
    }
    let mut sections: Vec<(u32, u32, u32)> = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let s = sec_table_off + i * 40;
        let virt_size = u32::from_le_bytes(bytes[s + 8..s + 12].try_into().unwrap());
        let virt_addr = u32::from_le_bytes(bytes[s + 12..s + 16].try_into().unwrap());
        let raw_size = u32::from_le_bytes(bytes[s + 16..s + 20].try_into().unwrap());
        let raw_ptr = u32::from_le_bytes(bytes[s + 20..s + 24].try_into().unwrap());
        let span = virt_size.max(raw_size);
        sections.push((virt_addr, span, raw_ptr));
    }

    let rva_to_off = |rva: u32| -> Option<usize> {
        for &(va, span, raw) in &sections {
            if rva >= va && rva < va.saturating_add(span) {
                let off = (raw as usize).checked_add((rva - va) as usize)?;
                if off < bytes.len() {
                    return Some(off);
                }
            }
        }
        None
    };

    let Some(mut desc_off) = rva_to_off(import_rva) else {
        return false;
    };
    while desc_off + 20 <= bytes.len() {
        let name_rva = u32::from_le_bytes(bytes[desc_off + 12..desc_off + 16].try_into().unwrap());
        let first_thunk = u32::from_le_bytes(bytes[desc_off + 16..desc_off + 20].try_into().unwrap());
        if name_rva == 0 && first_thunk == 0 {
            break;
        }
        if let Some(name_off) = rva_to_off(name_rva) {
            if let Some(end_rel) = bytes[name_off..].iter().position(|&b| b == 0) {
                if let Ok(name_str) = std::str::from_utf8(&bytes[name_off..name_off + end_rel]) {
                    if name_str.eq_ignore_ascii_case(dll_name) {
                        return true;
                    }
                }
            }
        }
        desc_off += 20;
    }
    false
}

pub fn is_wshub_ready(repo_root: &Path) -> bool {
    let wshub_dir = repo_root.join("runtime").join("wshub");
    let exe = wshub_dir.join("WSHub.exe");
    if !exe.is_file() {
        return false;
    }
    // MSVC builds statically link WebView2LoaderStatic.lib (no DLL needed);
    // MinGW GNU builds dynamically import WebView2Loader.dll.
    if pe_imports_dll(&exe, "WebView2Loader.dll") {
        wshub_dir.join("WebView2Loader.dll").is_file()
    } else {
        true
    }
}

fn first_existing(candidates: &[Option<PathBuf>]) -> Option<PathBuf> {
    for c in candidates {
        if let Some(p) = c {
            if p.is_file() {
                return Some(p.clone());
            }
        }
    }
    None
}

pub fn find_workflow_tools(repo_root: &Path) -> WorkflowTools {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    let seven_zip = first_existing(&[
        Some(repo_root.join("tools").join("7zip").join("7z.exe")),
        find_in_path("7z.exe"),
        Some(PathBuf::from(r"C:\Program Files\7-Zip\7z.exe")),
        Some(PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe")),
    ]);

    let oscdimg = first_existing(&[
        Some(repo_root.join("tools").join("oscdimg").join("oscdimg.exe")),
        find_in_path("oscdimg.exe"),
        Some(local_app_data.join(r"Microsoft\WinGet\Links\oscdimg.exe")),
        Some(PathBuf::from(
            r"C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
        )),
        Some(PathBuf::from(
            r"C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\x86\Oscdimg\oscdimg.exe",
        )),
    ]);

    let wimlib = first_existing(&[
        Some(repo_root.join("tools").join("wimlib").join("wimlib-imagex.exe")),
        find_in_path("wimlib-imagex.exe"),
        Some(PathBuf::from(r"C:\Program Files\wimlib\wimlib-imagex.exe")),
    ]);

    let dism = first_existing(&[
        Some(sys_root.join("System32").join("Dism.exe")),
        find_in_path("dism.exe"),
    ]);

    let curl = first_existing(&[
        Some(sys_root.join("System32").join("curl.exe")),
        find_in_path("curl.exe"),
    ]);

    let wshub_built = is_wshub_ready(repo_root);

    WorkflowTools {
        seven_zip_path: seven_zip,
        oscdimg_path: oscdimg,
        wimlib_path: wimlib,
        dism_path: dism,
        curl_path: curl,
        wshub_built,
        is_admin: is_current_process_admin(),
    }
}

pub fn get_tool_version_line(exe: &Path, args: &[&str]) -> Option<String> {
    let out = silent_command(exe)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    let text = if !out.stdout.is_empty() {
        decode_text_auto(&out.stdout)
    } else {
        decode_text_auto(&out.stderr)
    };
    let line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    if line.is_empty() {
        None
    } else if line.chars().count() > 120 {
        Some(line.chars().take(120).collect())
    } else {
        Some(line)
    }
}

#[cfg(windows)]
pub fn is_current_process_admin() -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_current_process_admin() -> bool {
    false
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;

    #[test]
    fn pe_import_scanner_detects_known_dlls_accurately() {
        let cur_exe = std::env::current_exe().expect("current test exe");
        assert!(pe_imports_dll(&cur_exe, "kernel32.dll"));
        assert!(!pe_imports_dll(&cur_exe, "WebView2Loader.dll"));

        let cmd = Path::new(r"C:\Windows\System32\cmd.exe");
        if cmd.is_file() {
            assert!(pe_imports_dll(cmd, "ntdll.dll"));
            assert!(!pe_imports_dll(cmd, "WebView2Loader.dll"));
        }
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let wshub = repo_root.join(r"runtime\wshub\WSHub.exe");
        if wshub.is_file() {
            // is_wshub_ready should agree with current runtime/wshub layout
            assert!(is_wshub_ready(repo_root));
        }
        let takeover = repo_root.join(r"runtime\wtdr\WindsysTakeover.exe");
        if takeover.is_file() {
            for bad_dll in [
                "VCRUNTIME140.dll",
                "VCRUNTIME140_1.dll",
                "MSVCP140.dll",
                "WebView2Loader.dll",
                "libgcc_s_seh-1.dll",
                "libwinpthread-1.dll",
            ] {
                assert!(
                    !pe_imports_dll(&takeover, bad_dll),
                    "WindsysTakeover.exe must not dynamically import {bad_dll}"
                );
            }
        }
    }
}
