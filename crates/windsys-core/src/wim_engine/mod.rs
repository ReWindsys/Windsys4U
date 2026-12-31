mod dism_guard;
mod elevated_selftest;
mod pipeline;

pub use dism_guard::{
    is_dism_file_in_use_exit, parse_wimmount_registry_output, verify_committed_wim,
    WimMountRegEntry,
};
pub use elevated_selftest::run_elevated_self_test;
pub use pipeline::{run_build_pipeline, MODERNOPT_DEPLOY_SCRIPTS};

use crate::encoding::{ensure_parent_dir, strip_win_verbatim_prefix};
use crate::progress::{BuildEvent, BuildProgressOutput, OutputStagePlan, TrackedCmdOutput};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildRequest {
    pub repo_root: String,
    pub profile: String,
    pub iso_path: String,
    pub mounted_drive: String,
    pub wim_path: String,
    pub output_dir: String,
    pub work_dir: String,
    pub dry_run: bool,
    pub keep_work_dir: bool,
    pub no_profile_sidecar: bool,
    pub no_embed_profile: bool,
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildResult {
    pub ok: bool,
    pub outputs: Vec<BuildProgressOutput>,
    pub stage_dir: Option<String>,
}

pub fn get_free_physical_memory_gb() -> f64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        unsafe {
            let mut ms = std::mem::zeroed::<MEMORYSTATUSEX>();
            ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut ms) != 0 && ms.ullAvailPhys > 0 {
                return ms.ullAvailPhys as f64 / 1_073_741_824.0;
            }
        }
    }
    8.0
}

pub fn get_safe_wimlib_threads(
    mode: &str,
    configured: &str,
    cpu_count: usize,
    free_ram_gb: f64,
) -> usize {
    let cpu = if cpu_count > 0 {
        cpu_count
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .max(1)
    };
    let cfg = configured.trim();
    if !cfg.is_empty() && !cfg.eq_ignore_ascii_case("auto") && cfg != "0" {
        if let Ok(manual) = cfg.parse::<usize>() {
            if manual > 0 {
                return manual.clamp(1, cpu);
            }
        }
    }
    if mode == "lzms_solid" {
        let mem_cap = ((free_ram_gb - 2.0) / 1.5).floor() as isize;
        mem_cap.max(1).min(cpu as isize) as usize
    } else {
        cpu.max(1)
    }
}

pub const WIMLIB_ERR_DECOMPRESSION: i32 = 2;

pub fn next_wimlib_esd_retry_threads(current_threads: usize, exit_code: i32) -> Option<usize> {
    if exit_code == 0 || exit_code == WIMLIB_ERR_DECOMPRESSION {
        return None;
    }
    if current_threads > 2 {
        Some(2)
    } else if current_threads > 1 {
        Some(1)
    } else {
        None
    }
}

pub fn get_disk_free_space_gb(path: &Path) -> Option<f64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let mut cur = path;
        while !cur.exists() {
            cur = cur.parent()?;
        }
        let mut wide: Vec<u16> = cur.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if ok != 0 {
            return Some(free_avail as f64 / 1_073_741_824.0);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    None
}

pub fn volume_key(path: &Path) -> String {
    let norm = strip_win_verbatim_prefix(path);
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let mut parts = rest.split('\\').filter(|s| !s.is_empty());
        if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
            return format!(
                r"\\{}\{}",
                server.to_ascii_lowercase(),
                share.to_ascii_lowercase()
            );
        }
        return String::new();
    }
    let bytes = norm.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}:", (bytes[0] as char).to_ascii_uppercase());
    }
    String::new()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSpaceAssessment {
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

pub fn evaluate_disk_space(
    work_free_gb: Option<f64>,
    output_free_gb: Option<f64>,
    same_volume: bool,
    plan: &OutputStagePlan,
) -> DiskSpaceAssessment {
    const WORK_HARD_MIN_GB: f64 = 12.0;
    const WORK_WARN_GB: f64 = 25.0;

    let est_output_gb = (if plan.do_wim { 6.5 } else { 0.0 })
        + (if plan.do_esd { 5.5 } else { 0.0 })
        + (if plan.do_iso { 6.0 } else { 0.0 });
    let mut warnings = Vec::new();
    let mut error = None;

    if same_volume {
        if let Some(free) = work_free_gb {
            if free < WORK_HARD_MIN_GB {
                error = Some(format!(
                    "工作与输出目录所在分区可用空间不足：当前仅剩 {free:.1} GB，构建至少需要 {WORK_HARD_MIN_GB:.0} GB。请清理磁盘或将工作目录与输出目录切换至空间充足的分区。"
                ));
            } else {
                let warn_thr = WORK_WARN_GB.max(est_output_gb + 10.0);
                if free < warn_thr {
                    warnings.push(format!(
                        "工作与输出目录所在分区可用空间偏紧：当前剩余 {free:.1} GB，建议预留至少 {warn_thr:.0} GB。"
                    ));
                }
            }
        }
    } else {
        if let Some(free) = work_free_gb {
            if free < WORK_HARD_MIN_GB {
                error = Some(format!(
                    "工作目录所在分区可用空间不足：当前仅剩 {free:.1} GB，工作目录至少需要 {WORK_HARD_MIN_GB:.0} GB。请清理磁盘或更换工作目录所在分区。"
                ));
            } else if free < WORK_WARN_GB {
                warnings.push(format!(
                    "工作目录所在分区可用空间偏紧：当前剩余 {free:.1} GB，建议预留至少 {WORK_WARN_GB:.0} GB。"
                ));
            }
        }
        if error.is_none() {
            let out_hard_min = (est_output_gb * 0.75).max(4.0);
            let out_warn_thr = est_output_gb + 4.0;
            if let Some(free) = output_free_gb {
                if free < out_hard_min {
                    error = Some(format!(
                        "输出目录所在分区可用空间不足：当前仅剩 {free:.1} GB，预计产物至少需要 {out_hard_min:.1} GB。请清理磁盘或更换输出目录。"
                    ));
                } else if free < out_warn_thr {
                    warnings.push(format!(
                        "输出目录所在分区可用空间偏紧：当前剩余 {free:.1} GB，建议预留至少 {out_warn_thr:.0} GB。"
                    ));
                }
            }
        }
    }

    DiskSpaceAssessment { warnings, error }
}

fn move_or_copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    ensure_parent_dir(dst)?;
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    if fs::rename(src, dst).is_err() {
        fs::copy(src, dst).map_err(|e| {
            format!(
                "Failed copying '{}' -> '{}': {e}",
                src.display(),
                dst.display()
            )
        })?;
        let _ = fs::remove_file(src);
    }
    Ok(())
}

fn clear_readonly_recursive(path: &Path) {
    for entry in WalkDir::new(path).into_iter().filter_map(Result::ok) {
        if let Ok(meta) = entry.metadata() {
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(entry.path(), perms);
            }
        }
    }
}

#[cfg(windows)]
fn mark_dir_not_content_indexed(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
        INVALID_FILE_ATTRIBUTES,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let attrs = GetFileAttributesW(wide.as_ptr());
        if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED) == 0 {
            let _ = SetFileAttributesW(wide.as_ptr(), attrs | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
        }
    }
}

#[cfg(not(windows))]
fn mark_dir_not_content_indexed(_path: &Path) {}


fn format_cmd_error(prefix: &str, out: &TrackedCmdOutput) -> String {
    let detail = out.failure_detail();
    if detail.is_empty() {
        format!("{prefix} (exit {})", out.exit_code)
    } else {
        format!("{prefix} (exit {}): {detail}", out.exit_code)
    }
}

fn log_out<F: FnMut(BuildEvent)>(on_event: &mut F, line: &str) {
    on_event(BuildEvent::Log {
        stream: "stdout".into(),
        line: line.to_string(),
    });
}

fn log_err<F: FnMut(BuildEvent)>(on_event: &mut F, line: &str) {
    on_event(BuildEvent::Log {
        stream: "stderr".into(),
        line: line.to_string(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_wimlib_threads_by_cpu_and_ram() {
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "auto", 8, 3.0), 1);
        assert_eq!(get_safe_wimlib_threads("lzx", "auto", 8, 3.0), 8);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "auto", 16, 9.4), 4);
        assert_eq!(get_safe_wimlib_threads("lzx", "auto", 16, 9.4), 16);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "auto", 32, 64.0), 32);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "auto", 32, 24.0), 14);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "6", 16, 9.4), 6);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "64", 16, 64.0), 16);
        assert_eq!(get_safe_wimlib_threads("lzms_solid", "auto", 16, 9.4), 4);
    }

    #[test]
    #[cfg(windows)]
    fn queries_windows_disk_free_space() {
        let tmp = std::env::temp_dir();
        let gb = get_disk_free_space_gb(&tmp).expect("expected disk free space");
        assert!(gb > 0.0, "expected positive free space, got {gb}");
        let nested = tmp.join("windsys_nonexistent_dir_check").join("leaf");
        let gb_nested = get_disk_free_space_gb(&nested).expect("expected parent disk free space");
        assert!(gb_nested > 0.0);
    }

    #[test]
    fn parses_volume_keys() {
        assert_eq!(volume_key(Path::new(r"C:\Work")), "C:");
        assert_eq!(volume_key(Path::new(r"c:\output")), "C:");
        assert_eq!(volume_key(Path::new(r"D:\Out")), "D:");
        assert_eq!(volume_key(Path::new(r"\\?\C:\foo")), "C:");
        assert_eq!(volume_key(Path::new(r"\\Server\Share\dir")), r"\\server\share");
        assert_eq!(volume_key(Path::new("relative/path")), "");
    }

    #[test]
    fn evaluates_disk_space_thresholds() {
        let plan_iso_esd = OutputStagePlan {
            do_wim: false,
            do_esd: true,
            do_iso: true,
            use_wim_in_iso: false,
            need_esd: true,
            do_optimize_wim: false,
        };
        let same_fail = evaluate_disk_space(Some(10.0), Some(10.0), true, &plan_iso_esd);
        assert!(same_fail.error.is_some());

        let same_warn = evaluate_disk_space(Some(20.0), Some(20.0), true, &plan_iso_esd);
        assert!(same_warn.error.is_none());
        assert_eq!(same_warn.warnings.len(), 1);

        let same_ok = evaluate_disk_space(Some(40.0), Some(40.0), true, &plan_iso_esd);
        assert!(same_ok.error.is_none());
        assert!(same_ok.warnings.is_empty());

        let diff_work_fail = evaluate_disk_space(Some(11.9), Some(50.0), false, &plan_iso_esd);
        assert!(diff_work_fail.error.is_some());

        let diff_out_fail = evaluate_disk_space(Some(40.0), Some(8.0), false, &plan_iso_esd);
        assert!(diff_out_fail.error.is_some());

        let diff_out_warn = evaluate_disk_space(Some(40.0), Some(12.0), false, &plan_iso_esd);
        assert!(diff_out_warn.error.is_none());
        assert_eq!(diff_out_warn.warnings.len(), 1);

        let diff_ok = evaluate_disk_space(Some(40.0), Some(20.0), false, &plan_iso_esd);
        assert!(diff_ok.error.is_none());
        assert!(diff_ok.warnings.is_empty());
    }

    #[test]
    fn moves_or_copies_file_cleanly() {
        let dir = std::env::temp_dir().join(format!("ws_mv_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.bin");
        let dst = dir.join("nested").join("dst.bin");
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::write(&src, b"new-content").unwrap();
        fs::write(&dst, b"stale-content").unwrap();
        move_or_copy_file(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"new-content");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn computes_wimlib_esd_retry_threads() {
        assert_eq!(next_wimlib_esd_retry_threads(4, 2), None);
        assert_eq!(next_wimlib_esd_retry_threads(2, 2), None);
        assert_eq!(next_wimlib_esd_retry_threads(4, 46), Some(2));
        assert_eq!(next_wimlib_esd_retry_threads(3, -1073741819), Some(2));
        assert_eq!(next_wimlib_esd_retry_threads(2, 46), Some(1));
        assert_eq!(next_wimlib_esd_retry_threads(1, 46), None);
        assert_eq!(next_wimlib_esd_retry_threads(4, 0), None);
    }

}
