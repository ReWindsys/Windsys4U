use crate::appx::{get_appx_selection_summary, resolve_appx_removal_list};
use crate::encoding::{
    ensure_dir_exists, ensure_parent_dir, expand_workflow_template, is_win_drive_root,
    read_text_auto_encoding, resolve_normalized_dir_path, strip_win_verbatim_prefix,
    write_text_utf8_nobom,
};
use crate::offline_reg::{
    apply_boot_wim_labconfig, apply_offline_registry_tweaks_with_log,
    get_offline_windows_display_version, read_hklm_reg_dword, read_hklm_reg_sz, OfflineHiveGuard,
};
use crate::profiles::{read_yaml_as_json, resolve_profile_path};
use crate::progress::{
    compute_output_stage_plan, run_tracked_command, run_tracked_command_with_phases, BuildEvent,
    BuildProgressOutput, BuildProgressTracker, OutputStagePlan,
};
use crate::template::{
    extract_pack_names_from_config_text, get_bool, get_i64, get_str, new_profile_snapshot_yaml,
    render_modernopt_config_json, render_workflow_artifacts, render_wtdr_sysopt_with_catalog,
};
use crate::toolbox_builder::copy_dir_recursive;
use crate::tools::{find_workflow_tools, is_current_process_admin, silent_command, WorkflowTools};
use crate::wim_xml::{read_wim_xml_images, select_image_for_build};
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WimMountRegEntry {
    pub mount_path: String,
    pub wim_path: String,
    pub status: u32,
}

fn normalize_win_path_key(raw: &str) -> String {
    let stripped = strip_win_verbatim_prefix(Path::new(raw.trim()));
    stripped
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub fn parse_wimmount_registry_output(text: &str) -> Vec<WimMountRegEntry> {
    let mut entries = Vec::new();
    let mut cur_mount = String::new();
    let mut cur_wim = String::new();
    let mut cur_status: Option<u32> = None;

    let flush = |m: &mut String, w: &mut String, s: &mut Option<u32>, out: &mut Vec<WimMountRegEntry>| {
        if !m.is_empty() {
            out.push(WimMountRegEntry {
                mount_path: std::mem::take(m),
                wim_path: std::mem::take(w),
                status: s.take().unwrap_or(0),
            });
        } else {
            m.clear();
            w.clear();
            *s = None;
        }
    };

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("HKEY_") {
            flush(&mut cur_mount, &mut cur_wim, &mut cur_status, &mut entries);
            continue;
        }
        if let Some(idx) = t.find("REG_SZ") {
            let name = t[..idx].trim();
            let val = t[idx + "REG_SZ".len()..].trim();
            if name.eq_ignore_ascii_case("Mount Path") {
                cur_mount = val.to_string();
            } else if name.eq_ignore_ascii_case("WIM Path") {
                cur_wim = val.to_string();
            }
        } else if let Some(idx) = t.find("REG_DWORD") {
            let name = t[..idx].trim();
            let raw_val = t[idx + "REG_DWORD".len()..].trim();
            if name.eq_ignore_ascii_case("Status") {
                let parsed = if let Some(hex) = raw_val
                    .strip_prefix("0x")
                    .or_else(|| raw_val.strip_prefix("0X"))
                {
                    u32::from_str_radix(hex.trim(), 16).ok()
                } else {
                    raw_val.parse::<u32>().ok()
                };
                cur_status = parsed;
            }
        }
    }
    flush(&mut cur_mount, &mut cur_wim, &mut cur_status, &mut entries);
    entries
}

fn list_wimmount_entries() -> Vec<WimMountRegEntry> {
    let Ok(out) = silent_command(crate::tools::system32_exe("reg.exe"))
        .args(["query", r"HKLM\SOFTWARE\Microsoft\WIMMount\Mounted Images", "/s"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = crate::encoding::decode_text_auto(&out.stdout);
    parse_wimmount_registry_output(&text)
}

fn query_wimmount_status(mount_dir: &Path) -> Option<u32> {
    let target = normalize_win_path_key(&strip_win_verbatim_prefix(mount_dir));
    list_wimmount_entries()
        .into_iter()
        .find(|e| normalize_win_path_key(&e.mount_path) == target)
        .map(|e| e.status)
}

fn run_dism_cleanup_wim(dism: &Path) -> bool {
    silent_command(dism)
        .arg("/Cleanup-Wim")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn cleanup_stale_wim_mounts_if_needed<F>(dism: &Path, on_event: &mut F)
where
    F: FnMut(BuildEvent),
{
    let stale: Vec<WimMountRegEntry> = list_wimmount_entries()
        .into_iter()
        .filter(|e| e.status == 3)
        .collect();
    if stale.is_empty() {
        return;
    }
    log_out(
        on_event,
        &format!(
            "  >> Detected {} stale invalid WIM mount(s); running DISM /Cleanup-Wim...",
            stale.len()
        ),
    );
    let _ = run_dism_cleanup_wim(dism);
}

pub fn is_dism_file_in_use_exit(code: i32, stdout: &str, stderr: &str) -> bool {
    if matches!(code, -1052638953 | -1052638948 | 32 | -2147024864) {
        return true;
    }
    let low_out = stdout.to_ascii_lowercase();
    let low_err = stderr.to_ascii_lowercase();
    low_out.contains("0xc1420117")
        || low_out.contains("0xc142011c")
        || low_err.contains("0xc1420117")
        || low_err.contains("0xc142011c")
}

fn sleep_cancellable(ms: u64, cancel: &Arc<AtomicBool>) -> bool {
    let mut elapsed = 0u64;
    while elapsed < ms {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        let step = (ms - elapsed).min(250);
        std::thread::sleep(Duration::from_millis(step));
        elapsed += step;
    }
    cancel.load(Ordering::Relaxed)
}

pub fn verify_committed_wim(
    wim_path: &Path,
    wim_index: u32,
    wimlib_path: Option<&Path>,
    dism_path: &Path,
    sentinel: Option<(&str, &[u8])>,
    mounted_at: SystemTime,
    dism_stdout: &str,
) -> Result<(), String> {
    if !wim_path.is_file() {
        return Err(format!("目标 WIM 文件不存在: {}", wim_path.display()));
    }
    let min_mtime = mounted_at
        .checked_sub(Duration::from_secs(2))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    if let Some(wl) = wimlib_path {
        let ver_out = silent_command(wl)
            .args(["verify", &strip_win_verbatim_prefix(wim_path)])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("无法启动 wimlib verify: {e}"))?;
        if !ver_out.status.success() {
            let err_txt = crate::encoding::decode_text_auto(&ver_out.stderr);
            return Err(format!(
                "wimlib verify 校验失败 (exit {:?}): {}",
                ver_out.status.code(),
                err_txt.trim()
            ));
        }

        if let Some((wim_rel, expected)) = sentinel {
            let ex_out = silent_command(wl)
                .args([
                    "extract",
                    &strip_win_verbatim_prefix(wim_path),
                    &wim_index.to_string(),
                    wim_rel,
                    "--to-stdout",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("无法启动 wimlib extract 校验提交文件: {e}"))?;
            if !ex_out.status.success() {
                let err_txt = crate::encoding::decode_text_auto(&ex_out.stderr);
                return Err(format!(
                    "wimlib 提取校验文件 '{wim_rel}' 失败 (exit {:?}): {}",
                    ex_out.status.code(),
                    err_txt.trim()
                ));
            }
            if ex_out.stdout.as_slice() != expected {
                return Err(format!(
                    "WIM 内校验文件 '{wim_rel}' 与本次提交内容不一致（{} != {} 字节）",
                    ex_out.stdout.len(),
                    expected.len()
                ));
            }
        } else {
            let mtime = fs::metadata(wim_path)
                .and_then(|m| m.modified())
                .map_err(|e| format!("无法读取 WIM 修改时间: {e}"))?;
            if mtime < min_mtime {
                return Err("WIM 文件修改时间未在挂载后更新，提交可能未落盘。".into());
            }
        }
        Ok(())
    } else {
        let info_out = silent_command(dism_path)
            .args([
                "/Get-WimInfo",
                &format!("/WimFile:{}", strip_win_verbatim_prefix(wim_path)),
                &format!("/Index:{wim_index}"),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("无法启动 DISM /Get-WimInfo: {e}"))?;
        if !info_out.status.success() {
            return Err(format!(
                "DISM /Get-WimInfo 校验失败 (exit {:?})",
                info_out.status.code()
            ));
        }
        let mtime = fs::metadata(wim_path)
            .and_then(|m| m.modified())
            .map_err(|e| format!("无法读取 WIM 修改时间: {e}"))?;
        if mtime < min_mtime {
            return Err("WIM 文件修改时间未在挂载后更新，提交可能未落盘。".into());
        }
        if !dism_stdout.contains("100.0%") {
            return Err("DISM 提交输出未达到 100.0%，无法确认提交已完成。".into());
        }
        Ok(())
    }
}

struct DismMountGuard {
    dism_path: PathBuf,
    mount_dir: PathBuf,
    wim_path: PathBuf,
    wim_index: u32,
    wimlib_path: Option<PathBuf>,
    mounted_at: SystemTime,
    mounted: bool,
}

impl DismMountGuard {
    fn new(
        dism_path: PathBuf,
        mount_dir: PathBuf,
        wim_path: PathBuf,
        wim_index: u32,
        wimlib_path: Option<PathBuf>,
    ) -> Self {
        Self {
            dism_path,
            mount_dir,
            wim_path,
            wim_index,
            wimlib_path,
            mounted_at: SystemTime::now(),
            mounted: true,
        }
    }

    fn discard_and_cleanup(&mut self) {
        if !self.mounted {
            return;
        }
        self.mounted = false;
        let st = silent_command(&self.dism_path)
            .args([
                "/Unmount-Image",
                &format!("/MountDir:{}", strip_win_verbatim_prefix(&self.mount_dir)),
                "/Discard",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !st.map(|s| s.success()).unwrap_or(false) {
            let _ = run_dism_cleanup_wim(&self.dism_path);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn unmount_commit<F>(
        &mut self,
        tracker: Option<&mut BuildProgressTracker>,
        stage_key: &str,
        sub_start: f64,
        sub_end: f64,
        verify_sentinel: Option<(&str, &[u8])>,
        cancel: &Arc<AtomicBool>,
        on_event: &mut F,
    ) -> Result<(), String>
    where
        F: FnMut(BuildEvent),
    {
        if !self.mounted {
            return Ok(());
        }
        if sleep_cancellable(1500, cancel) {
            self.discard_and_cleanup();
            return Err("构建已中止。".into());
        }

        let mount_str = strip_win_verbatim_prefix(&self.mount_dir);
        let commit_args = vec![
            "/Unmount-Image".into(),
            format!("/MountDir:{mount_str}"),
            "/Commit".into(),
        ];

        let r = run_tracked_command_with_phases(
            &self.dism_path,
            &commit_args,
            None,
            tracker,
            stage_key,
            sub_start,
            sub_end,
            "DISM 提交并卸载",
            &[0.75],
            &["DISM 保存映像", "DISM 卸载映像"],
            false,
            cancel,
            on_event,
        )?;
        if r.cancelled {
            self.discard_and_cleanup();
            return Err("构建已中止。".into());
        }
        if r.exit_code == 0 {
            self.mounted = false;
            return Ok(());
        }

        let first_stdout = r.stdout_tail.clone();
        let mut last_code = r.exit_code;
        let mut last_detail = format_cmd_error("DISM /Unmount-Image /Commit", &r);
        log_err(
            on_event,
            &format!(
                "  WARN: {last_detail} (hex=0x{:08X})",
                last_code as u32
            ),
        );

        if is_dism_file_in_use_exit(r.exit_code, &r.stdout_tail, &r.stderr) {
            let retry_delays_ms = [3000u64, 6000, 10000];
            let mut st_now = query_wimmount_status(&self.mount_dir);
            for (idx, delay_ms) in retry_delays_ms.iter().enumerate() {
                if matches!(st_now, Some(3) | None) {
                    break;
                }
                log_out(
                    on_event,
                    &format!(
                        "  >> Mount directory busy (WIMMount Status={:?}); waiting {}s before retry {}/{}...",
                        st_now,
                        delay_ms / 1000,
                        idx + 1,
                        retry_delays_ms.len()
                    ),
                );
                if sleep_cancellable(*delay_ms, cancel) {
                    self.discard_and_cleanup();
                    return Err("构建已中止。".into());
                }
                if st_now == Some(2) {
                    log_out(on_event, "  >> WIMMount Status=NeedsRemount; running DISM /Remount-Image...");
                    let _ = silent_command(&self.dism_path)
                        .args(["/Remount-Image", &format!("/MountDir:{mount_str}")])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                let rr = run_tracked_command(
                    &self.dism_path,
                    &commit_args,
                    None,
                    None,
                    "",
                    0.0,
                    0.0,
                    "DISM 重试提交并卸载",
                    false,
                    cancel,
                    on_event,
                )?;
                if rr.cancelled {
                    self.discard_and_cleanup();
                    return Err("构建已中止。".into());
                }
                if rr.exit_code == 0 {
                    self.mounted = false;
                    return Ok(());
                }
                last_code = rr.exit_code;
                last_detail = format_cmd_error("DISM /Unmount-Image /Commit retry", &rr);
                st_now = query_wimmount_status(&self.mount_dir);
            }

            if matches!(st_now, Some(3) | None) {
                log_out(
                    on_event,
                    "  >> DISM commit reached unmount cleanup with 0xC1420117; cleaning stale mount and verifying WIM integrity...",
                );
                for cleanup_try in 1..=3 {
                    let _ = run_dism_cleanup_wim(&self.dism_path);
                    let _ = fs::remove_dir_all(&self.mount_dir);
                    if query_wimmount_status(&self.mount_dir).is_none() {
                        break;
                    }
                    if cleanup_try < 3 && sleep_cancellable(2000, cancel) {
                        self.discard_and_cleanup();
                        return Err("构建已中止。".into());
                    }
                }
                if query_wimmount_status(&self.mount_dir).is_none() {
                    match verify_committed_wim(
                        &self.wim_path,
                        self.wim_index,
                        self.wimlib_path.as_deref(),
                        &self.dism_path,
                        verify_sentinel,
                        self.mounted_at,
                        &first_stdout,
                    ) {
                        Ok(()) => {
                            log_out(
                                on_event,
                                "  OK: WIM 完整性及本次提交文件校验通过，残留挂载点已清理，继续后续构建。",
                            );
                            self.mounted = false;
                            return Ok(());
                        }
                        Err(verr) => {
                            log_err(
                                on_event,
                                &format!("  ERROR: 提交后 WIM 完整性校验未通过: {verr}"),
                            );
                            last_detail = format!("{last_detail} | {verr}");
                        }
                    }
                }
            }
        }

        self.discard_and_cleanup();
        Err(format!(
            "DISM /Unmount-Image /Commit 失败（退出码 {last_code} / 0x{:08X}）：{last_detail}。提示：常见原因为 Windows Defender / 杀毒实时扫描、资源管理器或搜索索引占用了挂载目录，建议将工作目录加入排除项后重试。",
            last_code as u32
        ))
    }
}

impl Drop for DismMountGuard {
    fn drop(&mut self) {
        self.discard_and_cleanup();
    }
}

struct ProvisionedAppx {
    display_name: String,
    package_name: String,
}

fn list_provisioned_appx_via_dism(dism: &Path, mount_dir: &Path) -> Result<Vec<ProvisionedAppx>, String> {
    let out = silent_command(dism)
        .args([
            &format!("/Image:{}", strip_win_verbatim_prefix(mount_dir)),
            "/Get-ProvisionedAppxPackages",
            "/English",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("DISM Get-ProvisionedAppxPackages failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "DISM Get-ProvisionedAppxPackages exited {:?}",
            out.status.code()
        ));
    }
    let text = crate::encoding::decode_text_auto(&out.stdout);
    let mut list = Vec::new();
    let mut cur_display = String::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("DisplayName :") {
            cur_display = rest.trim().to_string();
        } else if let Some(rest) = t.strip_prefix("PackageName :") {
            let pkg = rest.trim().to_string();
            if !pkg.is_empty() {
                list.push(ProvisionedAppx {
                    display_name: std::mem::take(&mut cur_display),
                    package_name: pkg,
                });
            }
        }
    }
    Ok(list)
}

fn is_recall_feature_enabled(dism: &Path, mount_dir: &Path) -> bool {
    let Ok(out) = silent_command(dism)
        .args([
            &format!("/Image:{}", strip_win_verbatim_prefix(mount_dir)),
            "/Get-FeatureInfo",
            "/FeatureName:Recall",
            "/English",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = crate::encoding::decode_text_auto(&out.stdout);
    text.lines().any(|l| {
        let t = l.trim();
        t.eq_ignore_ascii_case("State : Enabled")
            || t.eq_ignore_ascii_case("State : Enable Pending")
    })
}

fn has_any_inf(dir: &Path) -> bool {
    dir.is_dir()
        && WalkDir::new(dir).into_iter().filter_map(Result::ok).any(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("inf"))
                    .unwrap_or(false)
        })
}

fn set_wim_image_metadata<F: FnMut(BuildEvent)>(
    wim_path: &Path,
    index: usize,
    name: &str,
    desc: &str,
    flags: &str,
    tools: &WorkflowTools,
    on_event: &mut F,
) {
    if let Some(ref wimlib) = tools.wimlib_path {
        match silent_command(wimlib)
            .args([
                "info",
                &strip_win_verbatim_prefix(wim_path),
                &index.to_string(),
                "--image-property",
                &format!("NAME={name}"),
                "--image-property",
                &format!("DESCRIPTION={desc}"),
                "--image-property",
                &format!("DISPLAYNAME={name}"),
                "--image-property",
                &format!("DISPLAYDESCRIPTION={desc}"),
                "--image-property",
                &format!("FLAGS={flags}"),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(out) if !out.status.success() => {
                let err = crate::encoding::decode_text_auto(&out.stderr);
                log_err(
                    on_event,
                    &format!(
                        "  WARN: wimlib metadata update for index {index} failed (exit {:?}): {}",
                        out.status.code(),
                        err.trim()
                    ),
                );
            }
            Err(e) => {
                log_err(
                    on_event,
                    &format!("  WARN: Failed invoking wimlib info for index {index}: {e}"),
                );
            }
            _ => {}
        }
    } else if index == 1 {
        log_err(
            on_event,
            "  WARN: wimlib not installed; DISM fallback sets NAME via /DestinationName only (DISPLAYNAME/DESCRIPTION/FLAGS require wimlib).",
        );
    }
}

pub const MODERNOPT_DEPLOY_SCRIPTS: &[&str] = &[
    "Common-OptLib.ps1",
    "Apply-DeployOpt.ps1",
    "Apply-DesktopOpt.ps1",
    "Show-OutDateWarning.ps1",
];

fn copy_deploy_ps1_only(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_dir).map_err(|e| format!("Failed creating '{}': {e}", dst_dir.display()))?;
    for name in MODERNOPT_DEPLOY_SCRIPTS {
        let src = src_dir.join(name);
        if !src.is_file() {
            return Err(format!(
                "Required ModernOpt deploy script missing: '{}'",
                src.display()
            ));
        }
        fs::copy(&src, dst_dir.join(name)).map_err(|e| {
            format!("Failed copying deploy script '{}': {e}", src.display())
        })?;
    }
    Ok(())
}

fn format_cmd_error(prefix: &str, out: &crate::progress::TrackedCmdOutput) -> String {
    let detail = out.failure_detail();
    if detail.is_empty() {
        format!("{prefix} (exit {})", out.exit_code)
    } else {
        format!("{prefix} (exit {}): {detail}", out.exit_code)
    }
}

fn invoke_dism_esd_export<F>(
    source_wim: &Path,
    dest_esd: &Path,
    volume_count: usize,
    compress_mode: &str,
    dism: &Path,
    mut tracker: Option<&mut BuildProgressTracker>,
    cancel: &Arc<AtomicBool>,
    on_event: &mut F,
) -> Result<(), String>
where
    F: FnMut(BuildEvent),
{
    if dest_esd.exists() {
        let _ = fs::remove_file(dest_esd);
    }
    let dism_comp = if compress_mode == "none" {
        "max"
    } else {
        "recovery"
    };
    log_out(on_event, &format!("  >> Compressing to ESD ({dism_comp}) via DISM..."));
    for export_idx in 1..=volume_count {
        let sub_s = ((export_idx - 1) as f64 / volume_count as f64) * 100.0;
        let sub_e = (export_idx as f64 / volume_count as f64) * 100.0;
        let args = vec![
            "/Export-Image".into(),
            format!("/SourceImageFile:{}", strip_win_verbatim_prefix(source_wim)),
            format!("/SourceIndex:{export_idx}"),
            format!("/DestinationImageFile:{}", strip_win_verbatim_prefix(dest_esd)),
            format!("/Compress:{dism_comp}"),
        ];
        let r = run_tracked_command(
            dism,
            &args,
            None,
            tracker.as_deref_mut(),
            "esd",
            sub_s,
            sub_e,
            &format!("DISM 卷 {export_idx}/{volume_count}"),
            false,
            cancel,
            on_event,
        )?;
        if r.cancelled {
            return Err("构建已中止。".into());
        }
        if r.exit_code != 0 {
            return Err(format!(
                "DISM ESD export failed for index {export_idx} (exit {})",
                r.exit_code
            ));
        }
    }
    Ok(())
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut s = String::with_capacity(digest.len() * 2);
    for b in digest {
        s.push_str(&format!("{b:02X}"));
    }
    Ok(s)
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

pub fn run_build_pipeline<F>(
    req: &BuildRequest,
    cancel: &Arc<AtomicBool>,
    mut on_event: F,
) -> Result<BuildResult, String>
where
    F: FnMut(BuildEvent),
{
    let repo_root = PathBuf::from(resolve_normalized_dir_path(&req.repo_root, None));
    let profile_path = resolve_profile_path(&repo_root, &req.profile)?;
    let profile_base = profile_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("profile")
        .to_string();

    let tools = find_workflow_tools(&repo_root);
    let profile = read_yaml_as_json(&profile_path)?;
    let appx_catalog = read_yaml_as_json(&repo_root.join(r"catalog\appx-catalog.yaml"))?;
    let tweaks_catalog = read_yaml_as_json(&repo_root.join(r"catalog\tweaks-catalog.yaml"))?;
    let packs_catalog = read_yaml_as_json(&repo_root.join(r"catalog\packs-catalog.yaml"))?;
    let packs_dir = repo_root.join(r"assets\packs");
    let appx_summary = get_appx_selection_summary(&profile, &appx_catalog);

    log_out(&mut on_event, "============================================================");
    log_out(&mut on_event, &format!("  Windsys For You (Rust Core)  |  Profile: {profile_base}"));
    log_out(&mut on_event, "============================================================");
    log_out(
        &mut on_event,
        &format!(
            "  7-Zip   : {}",
            tools
                .seven_zip_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        ),
    );
    log_out(
        &mut on_event,
        &format!(
            "  oscdimg : {}",
            tools
                .oscdimg_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING".into())
        ),
    );
    log_out(
        &mut on_event,
        &format!(
            "  wimlib  : {}",
            tools
                .wimlib_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "MISSING (will fallback to DISM)".into())
        ),
    );
    log_out(&mut on_event, &format!("  Admin   : {}", tools.is_admin));

    if req.dry_run {
        let stage_dir = repo_root.join("work").join(format!("dryrun_{profile_base}"));
        let mut vars = HashMap::new();
        vars.insert("buildver".into(), "26200.0000".into());
        vars.insert("code".into(), get_str(&profile, &["meta", "code"]).to_string());
        vars.insert(
            "edition".into(),
            get_str(&profile, &["source", "editionName"]).to_string(),
        );
        vars.insert("arch".into(), "X64".into());

        let rendered = render_workflow_artifacts(
            &stage_dir,
            &profile,
            &tweaks_catalog,
            &packs_catalog,
            &packs_dir,
            &vars,
            "25H2",
            false,
        )?;
        let mut name_vars = vars.clone();
        name_vars.insert("code".into(), rendered.code.clone());
        let base_name =
            expand_workflow_template(get_str(&profile, &["output", "imageName"]), &name_vars);

        log_out(&mut on_event, "\n=== DRY-RUN EXECUTION PLAN ===");
        log_out(&mut on_event, &format!("  Output Name   : {base_name}"));
        log_out(&mut on_event, &format!("  ISO Label     : {}", rendered.iso_label));
        log_out(
            &mut on_event,
            &format!(
                "  Outputs       : ISO={}, ESD={}, WIM={}",
                get_bool(&profile, &["output", "iso"], false),
                get_bool(&profile, &["output", "esd"], false),
                get_bool(&profile, &["output", "wim"], false)
            ),
        );
        log_out(&mut on_event, &format!("  Volumes ({})  :", rendered.volumes.len()));
        for v in &rendered.volumes {
            log_out(
                &mut on_event,
                &format!("    - [{}] inherit={} name='{}'", v.key, v.inherit, v.name),
            );
        }
        log_out(
            &mut on_event,
            &format!(
                "  Appx Policy   : mode={} | Keep={} | Remove={} (strict={})",
                appx_summary.mode,
                appx_summary.keep_count,
                appx_summary.remove_count,
                get_bool(&profile, &["appx", "strict"], false)
            ),
        );
        log_out(
            &mut on_event,
            &format!("  Recall Remove : {}", get_bool(&profile, &["features", "removeRecall"], false)),
        );
        log_out(
            &mut on_event,
            &format!("  Native sudo   : {}", get_str(&profile, &["features", "builtinSudoMode"])),
        );
        log_out(
            &mut on_event,
            &format!(
                "  EEA Region    : enabled={} country={} syncUserGeo={} uninstallEdge={}",
                get_bool(&profile, &["eeaRegion", "enabled"], false),
                get_str(&profile, &["eeaRegion", "country"]),
                get_bool(&profile, &["eeaRegion", "syncUserGeo"], false),
                get_bool(&profile, &["eeaRegion", "uninstallEdge"], false)
            ),
        );
        log_out(
            &mut on_event,
            &format!("  WTDR.Pack     : {} active entry(ies)", rendered.pack_count),
        );
        if !rendered.missing_packs.is_empty() {
            log_err(
                &mut on_event,
                &format!("  Missing pack archive(s): {}", rendered.missing_packs.join(", ")),
            );
        } else {
            log_out(&mut on_event, "  Pack Check    : ALL enabled pack archives exist locally!");
        }
        log_out(&mut on_event, &format!("  Staged Configs: {}", stage_dir.display()));

        return Ok(BuildResult {
            ok: true,
            outputs: Vec::new(),
            stage_dir: Some(strip_win_verbatim_prefix(&stage_dir)),
        });
    }

    // Real build preconditions
    if !is_current_process_admin() {
        return Err("Real image build requires Administrator privileges!".into());
    }
    let seven_zip = tools
        .seven_zip_path
        .clone()
        .ok_or_else(|| "7z.exe is required.".to_string())?;
    let dism = tools
        .dism_path
        .clone()
        .ok_or_else(|| "dism.exe is required.".to_string())?;
    if req.iso_path.trim().is_empty()
        && req.mounted_drive.trim().is_empty()
        && req.wim_path.trim().is_empty()
    {
        return Err(
            "Please specify one source image: --iso-path <file.iso>, --mounted-drive <G:>, or --wim-path <install.wim|install.esd>."
                .into(),
        );
    }

    let has_iso_input = !req.iso_path.trim().is_empty() || !req.mounted_drive.trim().is_empty();
    let want_iso = get_bool(&profile, &["output", "iso"], false);
    let want_esd = get_bool(&profile, &["output", "esd"], false);
    let want_wim = get_bool(&profile, &["output", "wim"], false);
    if !want_iso && !want_esd && !want_wim {
        return Err("Profile disables all output formats (iso/esd/wim); enable at least one output format.".into());
    }
    if want_iso && !has_iso_input && !want_esd && !want_wim {
        return Err(
            "Source input is standalone WIM/ESD, which cannot create an ISO, and both ESD/WIM outputs are disabled."
                .into(),
        );
    }
    if want_iso && has_iso_input && !tools.has_oscdimg() {
        return Err(
            "ISO output is enabled, but oscdimg.exe was not found! Install Windows ADK Deployment Tools or import oscdimg.exe into tools\\oscdimg\\ before building."
                .into(),
        );
    }

    let output_dir = ensure_dir_exists(&req.output_dir, Some(&repo_root))?;
    let output_dir_str = strip_win_verbatim_prefix(&output_dir);
    log_out(&mut on_event, &format!("  Output Dir    : {output_dir_str}"));

    let work_dir = if req.work_dir.trim().is_empty() {
        repo_root
            .join("work")
            .join(format!("build_{}", Local::now().format("%Y%m%d_%H%M%S")))
    } else {
        PathBuf::from(resolve_normalized_dir_path(&req.work_dir, Some(&repo_root)))
    };
    fs::create_dir_all(&work_dir).map_err(|e| format!("Failed creating WorkDir: {e}"))?;
    mark_dir_not_content_indexed(&work_dir);

    let preflight_plan = compute_output_stage_plan(&profile, has_iso_input, tools.has_wimlib());
    let wk_vol = volume_key(&work_dir);
    let out_vol = volume_key(&output_dir);
    let same_volume = !wk_vol.is_empty() && wk_vol == out_vol;
    let work_free_gb = get_disk_free_space_gb(&work_dir);
    let output_free_gb = if same_volume {
        work_free_gb
    } else {
        get_disk_free_space_gb(&output_dir)
    };
    if same_volume {
        if let Some(gb) = work_free_gb {
            log_out(&mut on_event, &format!("  Free Space    : {gb:.1} GB ({wk_vol})"));
        }
    } else {
        if let Some(gb) = work_free_gb {
            log_out(&mut on_event, &format!("  Work Free     : {gb:.1} GB ({wk_vol})"));
        }
        if let Some(gb) = output_free_gb {
            log_out(&mut on_event, &format!("  Output Free   : {gb:.1} GB ({out_vol})"));
        }
    }
    let disk_check = evaluate_disk_space(work_free_gb, output_free_gb, same_volume, &preflight_plan);
    for w in &disk_check.warnings {
        log_err(&mut on_event, &format!("  WARN: {w}"));
    }
    if let Some(err) = disk_check.error {
        if !req.keep_work_dir && work_dir.exists() {
            let _ = fs::remove_dir_all(&work_dir);
        }
        return Err(err);
    }

    let mut tracker = BuildProgressTracker::new(
        &profile_base,
        &output_dir_str,
        repo_root.join(r"work\_build_progress.json"),
        has_iso_input,
        &profile,
        tools.has_wimlib(),
        req.run_id.clone(),
    );

    let build_res = (|| -> Result<Vec<PathBuf>, String> {
        // Stage 1: Resolve source image
        let iso_stage_dir = work_dir.join("_iso");
        let has_iso_structure: bool;
        let raw_install_path: PathBuf;

        if !req.iso_path.trim().is_empty() {
            let iso_p = PathBuf::from(req.iso_path.trim().trim_matches('"'));
            if !iso_p.is_file() {
                return Err(format!("ISO file not found: {}", iso_p.display()));
            }
            log_out(&mut on_event, &format!("  >> Extracting ISO to {}...", iso_stage_dir.display()));
            tracker.update("resolve", 2.0, "正在解压 ISO 镜像...", true, &mut on_event);
            fs::create_dir_all(&iso_stage_dir).map_err(|e| e.to_string())?;
            let r7 = run_tracked_command(
                &seven_zip,
                &[
                    "x".into(),
                    "-y".into(),
                    "-bsp1".into(),
                    format!("-o{}", strip_win_verbatim_prefix(&iso_stage_dir)),
                    strip_win_verbatim_prefix(&iso_p),
                ],
                None,
                Some(&mut tracker),
                "resolve",
                2.0,
                55.0,
                "7-Zip 解压 ISO",
                false,
                cancel,
                &mut on_event,
            )?;
            if r7.cancelled {
                return Err("构建已中止。".into());
            }
            if r7.exit_code != 0 {
                return Err(format!("7-Zip failed to extract ISO (exit {})", r7.exit_code));
            }
            clear_readonly_recursive(&iso_stage_dir);
            has_iso_structure = true;
        } else if !req.mounted_drive.trim().is_empty() {
            let letter = is_win_drive_root(&req.mounted_drive).ok_or_else(|| {
                format!(
                    "Invalid --mounted-drive '{}': expected a Windows drive letter such as 'G:' or 'G:\\'.",
                    req.mounted_drive
                )
            })?;
            let drv = format!("{letter}:\\");
            let drv_path = Path::new(&drv);
            if !drv_path.is_dir() {
                return Err(format!("Mounted drive not accessible: {drv}"));
            }
            if drv_path.join(r"Windows\System32").is_dir() {
                return Err(format!(
                    "Refusing to copy OS drive '{drv}' as a mounted Windows ISO."
                ));
            }
            let has_install_img = drv_path.join(r"sources\install.wim").is_file()
                || drv_path.join(r"sources\install.esd").is_file();
            if !has_install_img {
                return Err(format!(
                    "Mounted drive '{drv}' does not look like a Windows installation ISO (missing sources\\install.wim or sources\\install.esd)."
                ));
            }
            let stage_norm = strip_win_verbatim_prefix(&iso_stage_dir).to_ascii_uppercase();
            if stage_norm.starts_with(&drv) {
                return Err(format!(
                    "Work staging directory '{}' cannot reside inside mounted source drive '{drv}'.",
                    iso_stage_dir.display()
                ));
            }
            log_out(&mut on_event, &format!("  >> Copying mounted ISO {drv} to {}...", iso_stage_dir.display()));
            tracker.update("resolve", 10.0, &format!("正在复制已挂载 ISO {drv}..."), true, &mut on_event);
            copy_dir_recursive(drv_path, &iso_stage_dir)?;
            clear_readonly_recursive(&iso_stage_dir);
            has_iso_structure = true;
            tracker.update("resolve", 55.0, "ISO 文件复制完成", true, &mut on_event);
        } else {
            let wp = PathBuf::from(req.wim_path.trim().trim_matches('"'));
            if !wp.is_file() {
                return Err(format!("WIM/ESD file not found: {}", wp.display()));
            }
            tracker.update("resolve", 55.0, "读取独立 WIM/ESD 元数据...", true, &mut on_event);
            raw_install_path = wp;
            has_iso_structure = false;
            return finish_with_source(
                raw_install_path,
                has_iso_structure,
                iso_stage_dir,
                &repo_root,
                &work_dir,
                &output_dir,
                &profile_base,
                &profile,
                &appx_catalog,
                &tweaks_catalog,
                &packs_catalog,
                &packs_dir,
                &tools,
                &seven_zip,
                &dism,
                req,
                &mut tracker,
                cancel,
                &mut on_event,
            );
        }

        let wim_cand = iso_stage_dir.join(r"sources\install.wim");
        let esd_cand = iso_stage_dir.join(r"sources\install.esd");
        raw_install_path = if wim_cand.is_file() {
            wim_cand
        } else if esd_cand.is_file() {
            esd_cand
        } else {
            return Err("Neither sources\\install.wim nor sources\\install.esd found inside ISO.".into());
        };

        finish_with_source(
            raw_install_path,
            has_iso_structure,
            iso_stage_dir,
            &repo_root,
            &work_dir,
            &output_dir,
            &profile_base,
            &profile,
            &appx_catalog,
            &tweaks_catalog,
            &packs_catalog,
            &packs_dir,
            &tools,
            &seven_zip,
            &dism,
            req,
            &mut tracker,
            cancel,
            &mut on_event,
        )
    })();

    if !req.keep_work_dir && work_dir.exists() {
        log_out(&mut on_event, &format!("  >> Cleaning working directory {} ...", work_dir.display()));
        let mut cleaned = false;
        for attempt in 1..=3 {
            if fs::remove_dir_all(&work_dir).is_ok() || !work_dir.exists() {
                cleaned = true;
                break;
            }
            if attempt < 3 {
                std::thread::sleep(Duration::from_millis(1000));
            }
        }
        if !cleaned {
            log_err(
                &mut on_event,
                &format!(
                    "  WARN: 工作目录 '{}' 部分文件仍被占用，未能完全清理，可稍后手动删除。",
                    work_dir.display()
                ),
            );
        }
    }

    match build_res {
        Ok(paths) => {
            let outs = tracker.complete("completed", "", &paths, &mut on_event);
            Ok(BuildResult {
                ok: true,
                outputs: outs,
                stage_dir: None,
            })
        }
        Err(err) => {
            let _ = tracker.complete("failed", &err, &[], &mut on_event);
            Err(err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_with_source<F>(
    raw_install_path: PathBuf,
    has_iso_structure: bool,
    iso_stage_dir: PathBuf,
    repo_root: &Path,
    work_dir: &Path,
    output_dir: &Path,
    profile_base: &str,
    profile: &Value,
    appx_catalog: &Value,
    tweaks_catalog: &Value,
    packs_catalog: &Value,
    packs_dir: &Path,
    tools: &WorkflowTools,
    _seven_zip: &Path,
    dism: &Path,
    req: &BuildRequest,
    tracker: &mut BuildProgressTracker,
    cancel: &Arc<AtomicBool>,
    on_event: &mut F,
) -> Result<Vec<PathBuf>, String>
where
    F: FnMut(BuildEvent),
{
    let xml_images = read_wim_xml_images(&raw_install_path, tools)?;
    let pref_idx = get_i64(profile, &["source", "editionIndex"], 1).max(1) as u32;
    let pref_ed = get_str(profile, &["source", "editionName"]);
    let img_node = select_image_for_build(&xml_images, pref_idx, pref_ed)?.clone();

    let working_wim = work_dir.join("_source_install.wim");
    let _ = ensure_parent_dir(&working_wim);
    if working_wim.exists() {
        let _ = fs::remove_file(&working_wim);
    }
    let is_esd = raw_install_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("esd"))
        .unwrap_or(false);

    if let Some(ref wimlib) = tools.wimlib_path {
        log_out(
            on_event,
            &format!(
                "  >> Exporting {} index {} -> working WIM via wimlib...",
                if is_esd { "ESD" } else { "WIM" },
                img_node.index
            ),
        );
        let r = run_tracked_command(
            wimlib,
            &[
                "export".into(),
                strip_win_verbatim_prefix(&raw_install_path),
                img_node.index.to_string(),
                strip_win_verbatim_prefix(&working_wim),
                "--compress=LZX".into(),
            ],
            None,
            Some(tracker),
            "resolve",
            55.0,
            100.0,
            if is_esd { "wimlib ESD->WIM" } else { "wimlib 导出工作 WIM" },
            false,
            cancel,
            on_event,
        )?;
        if r.cancelled {
            return Err("构建已中止。".into());
        }
        if r.exit_code != 0 {
            return Err(format!("wimlib export failed (exit {})", r.exit_code));
        }
    } else {
        log_out(
            on_event,
            &format!("  >> Exporting index {} -> working WIM via DISM...", img_node.index),
        );
        let mut args = vec![
            "/Export-Image".into(),
            format!("/SourceImageFile:{}", strip_win_verbatim_prefix(&raw_install_path)),
            format!("/SourceIndex:{}", img_node.index),
            format!("/DestinationImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
            "/Compress:max".into(),
        ];
        if is_esd {
            args.push("/CheckIntegrity".into());
        }
        let r = run_tracked_command(
            dism,
            &args,
            None,
            Some(tracker),
            "resolve",
            55.0,
            100.0,
            "DISM 导出工作 WIM",
            false,
            cancel,
            on_event,
        )?;
        if r.cancelled {
            return Err("构建已中止。".into());
        }
        if r.exit_code != 0 {
            return Err(format!("DISM Export-Image failed (exit {})", r.exit_code));
        }
    }
    if has_iso_structure && raw_install_path.starts_with(&iso_stage_dir) && raw_install_path.is_file() {
        let _ = fs::remove_file(&raw_install_path);
    }
    tracker.update(
        "resolve",
        100.0,
        &format!("已准备 {} ({})", img_node.edition_id, img_node.build_ver),
        true,
        on_event,
    );
    log_out(
        on_event,
        &format!(
            "  Source Edition: {} | Build: {} | Arch: {}",
            img_node.edition_id, img_node.build_ver, img_node.arch
        ),
    );

    let mut vars = HashMap::new();
    vars.insert("buildver".into(), img_node.build_ver.clone());
    vars.insert("code".into(), get_str(profile, &["meta", "code"]).to_string());
    vars.insert("edition".into(), img_node.edition_id.clone());
    vars.insert("arch".into(), img_node.arch.clone());

    let stage_dir = work_dir.join("_rendered");
    let rendered = render_workflow_artifacts(
        &stage_dir,
        profile,
        tweaks_catalog,
        packs_catalog,
        packs_dir,
        &vars,
        "",
        true,
    )?;

    let mut name_vars = vars.clone();
    name_vars.insert("code".into(), rendered.code.clone());
    let base_image_name = crate::encoding::sanitize_safe_filename(&expand_workflow_template(
        get_str(profile, &["output", "imageName"]),
        &name_vars,
    ))?;
    let snapshot_yaml = new_profile_snapshot_yaml(
        profile,
        profile_base,
        &img_node.build_ver,
        &img_node.edition_id,
        &img_node.arch,
    )?;

    let mount_dir = work_dir.join("_mount");
    let boot_mount_dir = work_dir.join("_boot_mount");
    let temp_out_wim = work_dir.join("_temp_out.wim");
    if temp_out_wim.exists() {
        let _ = fs::remove_file(&temp_out_wim);
    }
    fs::create_dir_all(&mount_dir).map_err(|e| e.to_string())?;
    mark_dir_not_content_indexed(&mount_dir);
    cleanup_stale_wim_mounts_if_needed(dism, on_event);

    let runtime_dir = repo_root.join("runtime");
    let drv_raw = get_str(profile, &["drivers", "path"]);
    let drivers_dir = if drv_raw.trim().is_empty() {
        None
    } else if Path::new(drv_raw).is_absolute() {
        Some(PathBuf::from(drv_raw))
    } else {
        Some(repo_root.join(drv_raw))
    };
    let custom_overlay = repo_root.join(r"assets\custom-overlay");
    let deploy_scripts_dir = repo_root.join("deploy");
    let volumes = &rendered.volumes;
    if volumes.is_empty() {
        return Err("Profile defines zero volumes.".into());
    }

    // Stage 2: Mount working WIM
    log_out(on_event, &format!("\n[1/5] Mounting working WIM to {} ...", mount_dir.display()));
    tracker.update("mount", 0.0, "DISM 正在挂载工作 WIM...", true, on_event);
    let r_mnt = run_tracked_command(
        dism,
        &[
            "/Mount-Image".into(),
            format!("/ImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
            "/Index:1".into(),
            format!("/MountDir:{}", strip_win_verbatim_prefix(&mount_dir)),
        ],
        None,
        Some(tracker),
        "mount",
        0.0,
        100.0,
        "DISM 挂载镜像",
        false,
        cancel,
        on_event,
    )?;
    if r_mnt.cancelled {
        if query_wimmount_status(&mount_dir).is_some() {
            let mut partial_guard = DismMountGuard::new(
                dism.to_path_buf(),
                mount_dir.clone(),
                working_wim.clone(),
                1,
                tools.wimlib_path.clone(),
            );
            partial_guard.discard_and_cleanup();
        }
        return Err("构建已中止。".into());
    }
    if r_mnt.exit_code != 0 {
        if query_wimmount_status(&mount_dir).is_some() {
            let mut partial_guard = DismMountGuard::new(
                dism.to_path_buf(),
                mount_dir.clone(),
                working_wim.clone(),
                1,
                tools.wimlib_path.clone(),
            );
            partial_guard.discard_and_cleanup();
        }
        return Err(format!("DISM mount failed (exit {})", r_mnt.exit_code));
    }
    let mut mount_guard = DismMountGuard::new(
        dism.to_path_buf(),
        mount_dir.clone(),
        working_wim.clone(),
        1,
        tools.wimlib_path.clone(),
    );
    tracker.update("mount", 100.0, "工作 WIM 挂载完成", true, on_event);

    let off_ver = get_offline_windows_display_version(&mount_dir)?;
    if !off_ver.display_version.is_empty() {
        log_out(
            on_event,
            &format!(
                "  >> Detected OS DisplayVersion: {} (Build {})",
                off_ver.display_version, off_ver.current_build
            ),
        );
    }
    if get_bool(profile, &["likeLtsc", "pauseFeatureUpdates"], false)
        && get_str(profile, &["likeLtsc", "targetReleaseVersion"]).trim().is_empty()
    {
        if !off_ver.display_version.is_empty() {
            let updated_json = render_modernopt_config_json(
                profile,
                tweaks_catalog,
                &off_ver.display_version,
                &rendered.code,
                &rendered.version,
            )?;
            write_text_utf8_nobom(
                &rendered.common_dir.join(r"Windsys_Setup\ModernOpt\config.json"),
                &updated_json,
            )?;
        } else {
            log_err(
                on_event,
                "  WARN: likeLtsc.pauseFeatureUpdates 已开启但未能从源镜像读取 DisplayVersion，且未手动指定 targetReleaseVersion。",
            );
        }
    }

    // Stage 3: Remove Appx, Recall & inject drivers
    log_out(on_event, "\n[2/5] Removing configured inbox Appx packages & Recall feature...");
    tracker.update("appx", 0.0, "正在读取预装 UWP 清单...", true, on_event);
    let remove_list = resolve_appx_removal_list(profile, appx_catalog);
    let strict_appx = get_bool(profile, &["appx", "strict"], false);
    if !remove_list.is_empty() {
        let prov_pkgs = list_provisioned_appx_via_dism(dism, &mount_dir)?;
        for (ri, target) in remove_list.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("构建已中止。".into());
            }
            let pct = ((ri + 1) as f64 / remove_list.len() as f64) * 75.0;
            let t_lower = target.to_ascii_lowercase();
            let t_prefix = format!("{t_lower}_");
            let matched: Vec<&ProvisionedAppx> = prov_pkgs
                .iter()
                .filter(|p| {
                    let pkg_lower = p.package_name.to_ascii_lowercase();
                    p.display_name.eq_ignore_ascii_case(target)
                        || pkg_lower == t_lower
                        || pkg_lower.starts_with(&t_prefix)
                })
                .collect();
            if !matched.is_empty() {
                for mp in matched {
                    log_out(on_event, &format!("  >> Remove-Appx: {}", mp.package_name));
                    tracker.update("appx", pct, &format!("移除 UWP: {target}"), false, on_event);
                    let rm_out = silent_command(dism)
                        .args([
                            &format!("/Image:{}", strip_win_verbatim_prefix(&mount_dir)),
                            "/Remove-ProvisionedAppxPackage",
                            &format!("/PackageName:{}", mp.package_name),
                        ])
                        .stdout(Stdio::null())
                        .stderr(Stdio::piped())
                        .output()
                        .map_err(|e| e.to_string())?;
                    if !rm_out.status.success() {
                        log_err(
                            on_event,
                            &format!(
                                "  WARN: Remove-ProvisionedAppxPackage failed for {} (exit {:?})",
                                mp.package_name,
                                rm_out.status.code()
                            ),
                        );
                    }
                }
            } else if strict_appx {
                return Err(format!("Strict Appx removal failed: '{target}' not found."));
            }
        }
    }

    tracker.update("appx", 78.0, "检查并禁用 Recall 可选特性...", true, on_event);
    if get_bool(profile, &["features", "removeRecall"], false)
        && is_recall_feature_enabled(dism, &mount_dir)
    {
        log_out(on_event, "  >> Disabling Windows optional feature: Recall");
        match silent_command(dism)
            .args([
                &format!("/Image:{}", strip_win_verbatim_prefix(&mount_dir)),
                "/Disable-Feature",
                "/FeatureName:Recall",
                "/NoRestart",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(out) if !out.status.success() => {
                log_err(
                    on_event,
                    &format!(
                        "  WARN: DISM /Disable-Feature Recall exited {:?}: {}",
                        out.status.code(),
                        crate::encoding::decode_text_auto(&out.stderr).trim()
                    ),
                );
            }
            Err(e) => {
                log_err(on_event, &format!("  WARN: Failed invoking DISM Recall disable: {e}"));
            }
            _ => {}
        }
    }

    if get_bool(profile, &["drivers", "injectToInstallWim"], false) {
        if let Some(ref drv_dir) = drivers_dir {
            if has_any_inf(drv_dir) {
                log_out(
                    on_event,
                    &format!("  >> Injecting drivers into install.wim from {} ...", drv_dir.display()),
                );
                let r_drv = run_tracked_command(
                    dism,
                    &[
                        format!("/Image:{}", strip_win_verbatim_prefix(&mount_dir)),
                        "/Add-Driver".into(),
                        format!("/Driver:{}", strip_win_verbatim_prefix(drv_dir)),
                        "/Recurse".into(),
                    ],
                    None,
                    Some(tracker),
                    "appx",
                    85.0,
                    100.0,
                    "注入驱动",
                    false,
                    cancel,
                    on_event,
                )?;
                if r_drv.cancelled {
                    return Err("构建已中止。".into());
                }
                if r_drv.exit_code != 0 {
                    log_err(
                        on_event,
                        &format!("  WARN: DISM Add-Driver returned exit code {} (some drivers may be skipped).", r_drv.exit_code),
                    );
                }
            }
        }
    }
    tracker.update("appx", 100.0, "UWP、Recall 与驱动阶段完成", true, on_event);

    // Stage 4: Inject runtime components, packs, deploy scripts, overlay & offline registry
    log_out(on_event, "\n[3/5] Injecting WTDR, WSHub, TIS, ModernOpt, packs & configs...");
    tracker.update("inject", 10.0, "正在注入 WTDR / WSHub / TIS / ModernOpt 与软件包...", true, on_event);

    let wtdr_dest = mount_dir.join(r"Windsys_Setup\WTDR");
    let wtdr_pack_dest = wtdr_dest.join("WTDR.Pack");
    fs::create_dir_all(&wtdr_pack_dest).map_err(|e| e.to_string())?;
    let wtdr_exe = runtime_dir.join(r"wtdr\WTDR.exe");
    if !wtdr_exe.is_file() {
        return Err(format!(
            "Required runtime binary missing: {}. Run scripts\\Init-FromOldEsd.ps1 to restore runtime\\.",
            wtdr_exe.display()
        ));
    }
    fs::copy(&wtdr_exe, wtdr_dest.join("WTDR.exe")).map_err(|e| e.to_string())?;
    let takeover_exe = runtime_dir.join(r"wtdr\WindsysTakeover.exe");
    if get_bool(profile, &["deployUi", "wtdrTakeover"], false) {
        if !takeover_exe.is_file() {
            return Err(format!(
                "Required runtime binary missing: {}. Run `cargo build --release -p windsys-deploy` and copy target\\release\\windsys-takeover.exe to runtime\\wtdr\\WindsysTakeover.exe.",
                takeover_exe.display()
            ));
        }
        fs::copy(&takeover_exe, wtdr_dest.join("WindsysTakeover.exe"))
            .map_err(|e| e.to_string())?;
    } else if takeover_exe.is_file() {
        fs::copy(&takeover_exe, wtdr_dest.join("WindsysTakeover.exe"))
            .map_err(|e| e.to_string())?;
    }
    fs::copy(runtime_dir.join(r"wtdr\Wallpaper.jpg"), wtdr_dest.join("Wallpaper.jpg"))
        .map_err(|e| e.to_string())?;
    fs::copy(
        runtime_dir.join(r"wtdr\WTDR.Pack.exe"),
        wtdr_pack_dest.join("WTDR.Pack.exe"),
    )
    .map_err(|e| e.to_string())?;

    let tis_src = runtime_dir.join("tis");
    if !tis_src.join("tis.exe").is_file() {
        return Err(format!(
            "Required runtime binary missing: {}",
            tis_src.join("tis.exe").display()
        ));
    }
    copy_dir_recursive(&tis_src, &mount_dir.join(r"Windsys_Setup\tis"))?;

    let other_src = runtime_dir.join("other");
    if !other_src.join("Deploying_Helper.exe").is_file() {
        return Err(format!(
            "Required runtime binary missing: {}",
            other_src.join("Deploying_Helper.exe").display()
        ));
    }
    copy_dir_recursive(&other_src, &mount_dir.join(r"Windsys_Setup\Other"))?;

    if get_bool(profile, &["securityAndTweaks", "runOOSU10"], false) {
        let priv_src = runtime_dir.join("privacy");
        if priv_src.join("OOSU10.exe").is_file() {
            copy_dir_recursive(&priv_src, &mount_dir.join(r"Windsys_Setup\Privacy"))?;
        } else {
            log_err(on_event, "  WARN: runOOSU10 enabled, but runtime\\privacy\\OOSU10.exe not found; skipping.");
        }
    }

    if get_bool(profile, &["deployUi", "wshub"], false) {
        let wshub_dir = runtime_dir.join("wshub");
        if wshub_dir.join("WSHub.exe").is_file() {
            let wshub_dest = mount_dir.join(r"Program Files\WSHub");
            fs::create_dir_all(&wshub_dest).map_err(|e| e.to_string())?;
            for entry in fs::read_dir(&wshub_dir).map_err(|e| e.to_string())?.flatten() {
                let p = entry.path();
                if p.is_file() && p.file_name().and_then(|s| s.to_str()) != Some(".gitkeep") {
                    fs::copy(&p, wshub_dest.join(entry.file_name())).map_err(|e| e.to_string())?;
                }
            }
        } else {
            log_err(on_event, "  WARN: WSHub enabled in profile, but runtime\\wshub\\WSHub.exe not found; skipping.");
        }
    }

    copy_deploy_ps1_only(&deploy_scripts_dir, &mount_dir.join(r"Windsys_Setup\ModernOpt"))?;

    let dest_pack_dir = mount_dir.join(r"Windsys_Setup\WTDR\WTDR.Pack\Pack");
    fs::create_dir_all(&dest_pack_dir).map_err(|e| e.to_string())?;
    let pack_cfg_txt = read_text_auto_encoding(
        &rendered
            .common_dir
            .join(r"Windsys_Setup\WTDR\WTDR.Pack\Pack_Config.ini"),
    )?;
    for pn in extract_pack_names_from_config_text(&pack_cfg_txt) {
        let src_pack = packs_dir.join(&pn);
        if src_pack.is_file() {
            fs::copy(&src_pack, dest_pack_dir.join(&pn)).map_err(|e| e.to_string())?;
            log_out(on_event, &format!("  >> Bundled pack: {pn}"));
        }
    }

    let wp_cfg = get_str(profile, &["deployUi", "wallpaper"]);
    let mut wallpaper_missing = false;
    if !wp_cfg.trim().is_empty() {
        let wp_full = if Path::new(wp_cfg).is_absolute() {
            PathBuf::from(wp_cfg)
        } else {
            repo_root.join(wp_cfg)
        };
        if wp_full.is_file() {
            if let Some(leaf) = wp_full.file_name() {
                fs::copy(&wp_full, wtdr_dest.join(leaf)).map_err(|e| e.to_string())?;
            }
        } else {
            wallpaper_missing = true;
            log_err(
                on_event,
                &format!(
                    "  WARN: Configured wallpaper not found: {}; clearing Wallpaper= in WTDR_SysOpt.ini.",
                    wp_full.display()
                ),
            );
        }
    }

    if custom_overlay.is_dir() {
        copy_dir_recursive(&custom_overlay, &mount_dir)?;
    }
    copy_dir_recursive(&rendered.common_dir, &mount_dir)?;
    if wallpaper_missing {
        let fallback_sysopt = render_wtdr_sysopt_with_catalog(profile, tweaks_catalog, Some(""));
        write_text_utf8_nobom(&wtdr_dest.join("WTDR_SysOpt.ini"), &fallback_sysopt)?;
    }

    if !req.no_embed_profile {
        write_text_utf8_nobom(
            &mount_dir.join(r"Windsys_Setup\Windsys_Profile.yaml"),
            &snapshot_yaml,
        )?;
        log_out(on_event, "  >> Embedded profile snapshot: Windsys_Setup\\Windsys_Profile.yaml");
    }

    tracker.update("inject", 60.0, "正在写入离线注册表策略...", true, on_event);
    apply_offline_registry_tweaks_with_log(
        &mount_dir,
        profile,
        tweaks_catalog,
        &off_ver.display_version,
        &mut |msg| log_out(on_event, msg),
    )?;
    tracker.update("inject", 100.0, "组件与离线策略注入完成", true, on_event);

    // Stage 5: Commit Volume 1 and build subsequent volumes (honoring inherit: true/false)
    let any_non_inherit = volumes.iter().skip(1).any(|v| !v.inherit);
    let clean_base_wim = work_dir.join("_clean_common_base.wim");
    log_out(
        on_event,
        &format!("\n[4/5] Building {} volume(s)...", volumes.len()),
    );
    tracker.update("commit", 0.0, "正在提交卷 1 变更...", true, on_event);
    let v1 = &volumes[0];

    let apply_vol_dir_wimlib = |wimlib: &Path,
                                target_wim: &Path,
                                out_idx: usize,
                                vol_dir: &Path,
                                on_ev: &mut F|
     -> Result<(), String> {
        let mut cmds = Vec::new();
        for entry in WalkDir::new(vol_dir).into_iter().filter_map(Result::ok) {
            if entry.file_type().is_file() {
                let rel = entry
                    .path()
                    .strip_prefix(vol_dir)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .replace('/', "\\");
                cmds.push(format!(
                    "add \"{}\" \"\\{rel}\"",
                    strip_win_verbatim_prefix(entry.path())
                ));
            }
        }
        let script_body = format!("{}\r\n", cmds.join("\r\n"));
        let upd = run_tracked_command(
            wimlib,
            &[
                "update".into(),
                strip_win_verbatim_prefix(target_wim),
                out_idx.to_string(),
            ],
            Some(script_body.as_bytes()),
            None,
            "",
            0.0,
            0.0,
            "",
            false,
            cancel,
            on_ev,
        )?;
        if upd.cancelled {
            return Err("构建已中止。".into());
        }
        if upd.exit_code != 0 {
            return Err(format_cmd_error(
                &format!("wimlib update volume {out_idx} failed"),
                &upd,
            ));
        }
        Ok(())
    };

    if any_non_inherit {
        // Commit the common layer BEFORE overlaying v1.dir so independent (inherit=false) volumes
        // start from a clean common base without Volume 1's per-volume files.
        let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\ModernOpt\config.json")).ok();
        let sentinel = sentinel_bytes
            .as_deref()
            .map(|b| (r"\Windsys_Setup\ModernOpt\config.json", b));
        mount_guard.unmount_commit(Some(tracker), "commit", 0.0, 50.0, sentinel, cancel, on_event)?;
        if tools.wimlib_path.is_none() {
            fs::copy(&working_wim, &clean_base_wim).map_err(|e| e.to_string())?;
        }
    } else {
        copy_dir_recursive(&v1.dir, &mount_dir)?;
        let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini")).ok();
        let sentinel = sentinel_bytes
            .as_deref()
            .map(|b| (r"\Windsys_Setup\WTDR\WTDR_Config.ini", b));
        mount_guard.unmount_commit(Some(tracker), "commit", 0.0, 55.0, sentinel, cancel, on_event)?;
    }

    let v1_end = if volumes.len() > 1 { 80.0 } else { 100.0 };
    if let Some(ref wimlib) = tools.wimlib_path {
        let r_v1 = run_tracked_command(
            wimlib,
            &[
                "export".into(),
                strip_win_verbatim_prefix(&working_wim),
                "1".into(),
                strip_win_verbatim_prefix(&temp_out_wim),
                v1.name.clone(),
                v1.description.clone(),
                "--compress=LZX".into(),
            ],
            None,
            Some(tracker),
            "commit",
            55.0,
            v1_end,
            "导出卷 1",
            false,
            cancel,
            on_event,
        )?;
        if r_v1.cancelled {
            return Err("构建已中止。".into());
        }
        if r_v1.exit_code != 0 {
            return Err(format_cmd_error("Failed exporting Volume 1", &r_v1));
        }
        if any_non_inherit {
            apply_vol_dir_wimlib(wimlib, &temp_out_wim, 1, &v1.dir, on_event)?;
        }
    } else {
        if any_non_inherit {
            let r_m1 = run_tracked_command(
                dism,
                &[
                    "/Mount-Image".into(),
                    format!("/ImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
                    "/Index:1".into(),
                    format!("/MountDir:{}", strip_win_verbatim_prefix(&mount_dir)),
                ],
                None,
                Some(tracker),
                "commit",
                50.0,
                56.0,
                "挂载卷 1",
                false,
                cancel,
                on_event,
            )?;
            if r_m1.cancelled {
                return Err("构建已中止。".into());
            }
            if r_m1.exit_code != 0 {
                return Err(format_cmd_error("DISM remount for Volume 1 failed", &r_m1));
            }
            let mut g1 = DismMountGuard::new(
                dism.to_path_buf(),
                mount_dir.clone(),
                working_wim.clone(),
                1,
                tools.wimlib_path.clone(),
            );
            copy_dir_recursive(&v1.dir, &mount_dir)?;
            let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini")).ok();
            let sentinel = sentinel_bytes
                .as_deref()
                .map(|b| (r"\Windsys_Setup\WTDR\WTDR_Config.ini", b));
            g1.unmount_commit(Some(tracker), "commit", 56.0, 62.0, sentinel, cancel, on_event)?;
        }
        let r_v1 = run_tracked_command(
            dism,
            &[
                "/Export-Image".into(),
                format!("/SourceImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
                "/SourceIndex:1".into(),
                format!("/DestinationImageFile:{}", strip_win_verbatim_prefix(&temp_out_wim)),
                format!("/DestinationName:{}", v1.name),
                "/Compress:max".into(),
            ],
            None,
            Some(tracker),
            "commit",
            if any_non_inherit { 62.0 } else { 55.0 },
            v1_end,
            "导出卷 1",
            false,
            cancel,
            on_event,
        )?;
        if r_v1.cancelled {
            return Err("构建已中止。".into());
        }
        if r_v1.exit_code != 0 {
            return Err(format_cmd_error("Failed exporting Volume 1", &r_v1));
        }
    }
    set_wim_image_metadata(
        &temp_out_wim,
        1,
        &v1.name,
        &v1.description,
        &img_node.edition_id,
        tools,
        on_event,
    );

    for vi in 1..volumes.len() {
        let vol = &volumes[vi];
        let out_idx = vi + 1;
        let span_s = 80.0 + ((vi - 1) as f64 / (volumes.len() - 1) as f64) * 20.0;
        let span_e = 80.0 + (vi as f64 / (volumes.len() - 1) as f64) * 20.0;
        let mode_label = if vol.inherit { "继承卷" } else { "独立卷" };
        log_out(
            on_event,
            &format!(
                "  >> Building {} {out_idx} ({}, inherit={})...",
                if vol.inherit { "inherited volume" } else { "independent volume" },
                vol.key,
                vol.inherit
            ),
        );
        tracker.update(
            "commit",
            span_s,
            &format!("正在构建{mode_label} {out_idx} ({})...", vol.key),
            true,
            on_event,
        );

        if let Some(ref wimlib) = tools.wimlib_path {
            let (src_wim, src_idx) = if vol.inherit && any_non_inherit {
                (&temp_out_wim, vi.to_string())
            } else {
                (&working_wim, "1".to_string())
            };
            let r_clone = run_tracked_command(
                wimlib,
                &[
                    "export".into(),
                    strip_win_verbatim_prefix(src_wim),
                    src_idx,
                    strip_win_verbatim_prefix(&temp_out_wim),
                    vol.name.clone(),
                    vol.description.clone(),
                    "--compress=LZX".into(),
                ],
                None,
                Some(tracker),
                "commit",
                span_s,
                span_s + (span_e - span_s) * 0.8,
                &format!("克隆卷 {out_idx}"),
                false,
                cancel,
                on_event,
            )?;
            if r_clone.cancelled {
                return Err("构建已中止。".into());
            }
            if r_clone.exit_code != 0 {
                return Err(format_cmd_error(
                    &format!("wimlib clone volume -> {out_idx} failed"),
                    &r_clone,
                ));
            }
            apply_vol_dir_wimlib(wimlib, &temp_out_wim, out_idx, &vol.dir, on_event)?;
        } else {
            if !vol.inherit && clean_base_wim.is_file() {
                fs::copy(&clean_base_wim, &working_wim).map_err(|e| e.to_string())?;
            }
            let mid1 = span_s + (span_e - span_s) * 0.3;
            let mid2 = span_s + (span_e - span_s) * 0.65;
            let r_m = run_tracked_command(
                dism,
                &[
                    "/Mount-Image".into(),
                    format!("/ImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
                    "/Index:1".into(),
                    format!("/MountDir:{}", strip_win_verbatim_prefix(&mount_dir)),
                ],
                None,
                Some(tracker),
                "commit",
                span_s,
                mid1,
                &format!("DISM 挂载卷 {out_idx}"),
                false,
                cancel,
                on_event,
            )?;
            if r_m.cancelled {
                return Err("构建已中止。".into());
            }
            if r_m.exit_code != 0 {
                return Err(format_cmd_error(
                    &format!("DISM remount for volume {out_idx} failed"),
                    &r_m,
                ));
            }
            let mut guard_vi = DismMountGuard::new(
                dism.to_path_buf(),
                mount_dir.clone(),
                working_wim.clone(),
                1,
                tools.wimlib_path.clone(),
            );
            copy_dir_recursive(&vol.dir, &mount_dir)?;
            let sentinel_bytes = fs::read(mount_dir.join(r"Windsys_Setup\WTDR\WTDR_Config.ini")).ok();
            let sentinel = sentinel_bytes
                .as_deref()
                .map(|b| (r"\Windsys_Setup\WTDR\WTDR_Config.ini", b));
            guard_vi.unmount_commit(Some(tracker), "commit", mid1, mid2, sentinel, cancel, on_event)?;
            let r_ex = run_tracked_command(
                dism,
                &[
                    "/Export-Image".into(),
                    format!("/SourceImageFile:{}", strip_win_verbatim_prefix(&working_wim)),
                    "/SourceIndex:1".into(),
                    format!("/DestinationImageFile:{}", strip_win_verbatim_prefix(&temp_out_wim)),
                    format!("/DestinationName:{}", vol.name),
                    "/Compress:max".into(),
                ],
                None,
                Some(tracker),
                "commit",
                mid2,
                span_e,
                &format!("DISM 导出卷 {out_idx}"),
                false,
                cancel,
                on_event,
            )?;
            if r_ex.cancelled {
                return Err("构建已中止。".into());
            }
            if r_ex.exit_code != 0 {
                return Err(format_cmd_error(
                    &format!("DISM export volume {out_idx} failed"),
                    &r_ex,
                ));
            }
        }
        set_wim_image_metadata(
            &temp_out_wim,
            out_idx,
            &vol.name,
            &vol.description,
            &img_node.edition_id,
            tools,
            on_event,
        );
    }
    if clean_base_wim.exists() {
        let _ = fs::remove_file(&clean_base_wim);
    }
    if working_wim.exists() {
        let _ = fs::remove_file(&working_wim);
    }
    tracker.update("commit", 100.0, "全部卷构建完成", true, on_event);

    // Stage 6: Optimize & package final outputs
    log_out(on_event, &format!("\n[5/5] Optimizing and packaging outputs to {} ...", output_dir.display()));
    let cfg_threads = match profile.get("output").and_then(|o| o.get("threads")) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => "auto".to_string(),
    };
    let thread_tag = if cfg_threads.eq_ignore_ascii_case("auto") || cfg_threads == "0" {
        "auto".to_string()
    } else {
        format!("manual={cfg_threads}")
    };

    let plan = compute_output_stage_plan(profile, has_iso_structure, tools.has_wimlib());
    let compress_mode = get_str(profile, &["output", "compress"]);

    if plan.do_optimize_wim {
        if let Some(ref wimlib) = tools.wimlib_path {
            let lzx_threads = get_safe_wimlib_threads("lzx", &cfg_threads, 0, get_free_physical_memory_gb());
            log_out(on_event, &format!("  >> Optimizing WIM (LZX, threads={lzx_threads} [{thread_tag}])..."));
            tracker.update("optimize", 0.0, &format!("正在优化 WIM (LZX, {lzx_threads} 线程)..."), true, on_event);
            let r_opt = run_tracked_command(
                wimlib,
                &[
                    "optimize".into(),
                    strip_win_verbatim_prefix(&temp_out_wim),
                    "--recompress".into(),
                    format!("--threads={lzx_threads}"),
                ],
                None,
                Some(tracker),
                "optimize",
                0.0,
                100.0,
                "wimlib 优化 WIM",
                false,
                cancel,
                on_event,
            )?;
            if r_opt.cancelled {
                return Err("构建已中止。".into());
            }
            if r_opt.exit_code != 0 {
                log_err(
                    on_event,
                    &format!("  WARN: wimlib optimize failed (exit {}); continuing with intact WIM.", r_opt.exit_code),
                );
            }
            tracker.update("optimize", 100.0, "WIM 优化完成", true, on_event);
        }
    } else if get_bool(profile, &["output", "optimizeWim"], false) && tools.has_wimlib() {
        log_out(
            on_event,
            "  >> Skipping WIM optimize: no .wim output kept, proceeding directly to ESD.",
        );
    }

    let out_wim_path = output_dir.join(format!("{base_image_name}.wim"));
    let out_esd_path = output_dir.join(format!("{base_image_name}.esd"));
    let out_iso_path = output_dir.join(format!("{base_image_name}.iso"));
    let mut generated_files = Vec::new();

    if plan.do_wim {
        if !plan.need_esd && !plan.use_wim_in_iso {
            move_or_copy_file(&temp_out_wim, &out_wim_path)?;
        } else {
            fs::copy(&temp_out_wim, &out_wim_path).map_err(|e| e.to_string())?;
        }
        generated_files.push(out_wim_path);
    }

    let work_esd = work_dir.join("_final.esd");

    if plan.need_esd {
        if work_esd.exists() {
            let _ = fs::remove_file(&work_esd);
        }
        if let Some(ref wimlib) = tools.wimlib_path {
            if compress_mode == "none" {
                let lzx_threads = get_safe_wimlib_threads("lzx", &cfg_threads, 0, get_free_physical_memory_gb());
                log_out(on_event, &format!("  >> Exporting ESD (LZX, no solid, threads={lzx_threads} [{thread_tag}]) via wimlib..."));
                tracker.update("esd", 0.0, &format!("wimlib LZX 导出 ESD ({lzx_threads} 线程)..."), true, on_event);
                let r_esd = run_tracked_command(
                    wimlib,
                    &[
                        "export".into(),
                        strip_win_verbatim_prefix(&temp_out_wim),
                        "all".into(),
                        strip_win_verbatim_prefix(&work_esd),
                        "--compress=LZX".into(),
                        format!("--threads={lzx_threads}"),
                    ],
                    None,
                    Some(tracker),
                    "esd",
                    0.0,
                    100.0,
                    "wimlib LZX ESD",
                    false,
                    cancel,
                    on_event,
                )?;
                if r_esd.cancelled {
                    return Err("构建已中止。".into());
                }
                if r_esd.exit_code != 0 {
                    log_err(on_event, &format!("  WARN: wimlib LZX export failed (exit {}). Falling back to DISM...", r_esd.exit_code));
                    invoke_dism_esd_export(&temp_out_wim, &work_esd, volumes.len(), compress_mode, dism, Some(tracker), cancel, on_event)?;
                }
            } else {
                let free_gb = get_free_physical_memory_gb();
                let solid_threads = get_safe_wimlib_threads("lzms_solid", &cfg_threads, 0, free_gb);
                let mut solid_args = vec![
                    "export".into(),
                    strip_win_verbatim_prefix(&temp_out_wim),
                    "all".into(),
                    strip_win_verbatim_prefix(&work_esd),
                    "--solid".into(),
                    "--solid-chunk-size=64M".into(),
                ];
                if compress_mode == "fast" {
                    solid_args.push("--solid-compress=LZMS:20".into());
                }
                log_out(
                    on_event,
                    &format!(
                        "  >> Compressing to ESD (LZMS {}, 64M chunks, threads={solid_threads} [{thread_tag}], free RAM={free_gb:.1} GB) via wimlib...",
                        if compress_mode == "fast" { "fast" } else { "solid" }
                    ),
                );
                tracker.update(
                    "esd",
                    0.0,
                    &format!("wimlib LZMS 固实压缩 ({solid_threads} 线程, 可用内存 {free_gb:.1} GB)..."),
                    true,
                    on_event,
                );
                let mut current_threads = solid_threads;
                loop {
                    let mut args_try = solid_args.clone();
                    args_try.push(format!("--threads={current_threads}"));
                    let label = if current_threads == solid_threads {
                        format!("wimlib ESD ({current_threads} 线程)")
                    } else {
                        format!("wimlib ESD 重试 ({current_threads} 线程)")
                    };
                    let r_solid = run_tracked_command(
                        wimlib,
                        &args_try,
                        None,
                        Some(tracker),
                        "esd",
                        0.0,
                        100.0,
                        &label,
                        false,
                        cancel,
                        on_event,
                    )?;
                    if r_solid.cancelled {
                        return Err("构建已中止。".into());
                    }
                    if r_solid.exit_code == 0 {
                        break;
                    }
                    let _ = fs::remove_file(&work_esd);
                    if r_solid.exit_code == WIMLIB_ERR_DECOMPRESSION {
                        log_err(
                            on_event,
                            &format!(
                                "  WARN: wimlib ESD compression failed with exit 2 (WIMLIB_ERR_DECOMPRESSION) at threads={current_threads}: 中间 WIM 存在损坏压缩块，降线程重试无效，直接回退原生 DISM /Compress:recovery..."
                            ),
                        );
                        tracker.reset_stage("esd", "检测到 WIM 损坏块，直接回退原生 DISM...", on_event);
                        invoke_dism_esd_export(&temp_out_wim, &work_esd, volumes.len(), compress_mode, dism, Some(tracker), cancel, on_event)?;
                        break;
                    }
                    log_err(
                        on_event,
                        &format!(
                            "  WARN: wimlib ESD compression failed (exit {}) with threads={current_threads}.",
                            r_solid.exit_code
                        ),
                    );
                    if let Some(next_threads) = next_wimlib_esd_retry_threads(current_threads, r_solid.exit_code) {
                        log_out(
                            on_event,
                            &format!("  >> Retrying wimlib ESD compression with safe threads={next_threads}..."),
                        );
                        tracker.reset_stage(
                            "esd",
                            &format!("wimlib 异常，降级为 {next_threads} 线程重试..."),
                            on_event,
                        );
                        current_threads = next_threads;
                    } else {
                        log_err(
                            on_event,
                            &format!(
                                "  WARN: wimlib ESD still failed (exit {}). Falling back to native DISM /Compress:recovery...",
                                r_solid.exit_code
                            ),
                        );
                        tracker.reset_stage("esd", "回退至原生 DISM /Compress:recovery...", on_event);
                        invoke_dism_esd_export(&temp_out_wim, &work_esd, volumes.len(), compress_mode, dism, Some(tracker), cancel, on_event)?;
                        break;
                    }
                }
            }
        } else {
            invoke_dism_esd_export(&temp_out_wim, &work_esd, volumes.len(), compress_mode, dism, Some(tracker), cancel, on_event)?;
        }
        tracker.update("esd", 100.0, "ESD 压缩导出完成", true, on_event);
        if !plan.use_wim_in_iso && temp_out_wim.exists() {
            let _ = fs::remove_file(&temp_out_wim);
        }
    }

    if plan.do_esd {
        if plan.do_iso && !plan.use_wim_in_iso {
            fs::copy(&work_esd, &out_esd_path).map_err(|e| e.to_string())?;
        } else {
            move_or_copy_file(&work_esd, &out_esd_path)?;
        }
        generated_files.push(out_esd_path);
    }

    if get_bool(profile, &["output", "iso"], false) && !has_iso_structure {
        log_err(on_event, "  WARN: Source input was standalone WIM/ESD; skipping ISO creation.");
    } else if plan.do_iso {
            tracker.update("iso", 0.0, "准备修补 boot.wim...", true, on_event);
            let boot_wim = iso_stage_dir.join(r"sources\boot.wim");
            let need_boot_patch = get_bool(profile, &["bypass", "hardwareChecks"], false)
                || (get_bool(profile, &["drivers", "injectToBootWim"], false)
                    && drivers_dir.as_deref().is_some_and(has_any_inf));
            if boot_wim.is_file() && need_boot_patch {
                fs::create_dir_all(&boot_mount_dir).map_err(|e| e.to_string())?;
                mark_dir_not_content_indexed(&boot_mount_dir);
                log_out(on_event, "  >> Patching boot.wim Index 2 (LabConfig + storage drivers)...");
                let r_bm = run_tracked_command(
                    dism,
                    &[
                        "/Mount-Image".into(),
                        format!("/ImageFile:{}", strip_win_verbatim_prefix(&boot_wim)),
                        "/Index:2".into(),
                        format!("/MountDir:{}", strip_win_verbatim_prefix(&boot_mount_dir)),
                    ],
                    None,
                    Some(tracker),
                    "iso",
                    0.0,
                    15.0,
                    "挂载 boot.wim",
                    false,
                    cancel,
                    on_event,
                )?;
                if r_bm.cancelled {
                    return Err("构建已中止。".into());
                }
                if r_bm.exit_code != 0 {
                    return Err(format!("DISM mount boot.wim Index 2 failed (exit {})", r_bm.exit_code));
                }
                let mut boot_guard = DismMountGuard::new(
                    dism.to_path_buf(),
                    boot_mount_dir.clone(),
                    boot_wim.clone(),
                    2,
                    tools.wimlib_path.clone(),
                );
                if get_bool(profile, &["bypass", "hardwareChecks"], false) {
                    if apply_boot_wim_labconfig(&boot_mount_dir)? {
                        log_out(on_event, "  OK Injected LabConfig hardware bypasses into boot.wim Index 2.");
                    }
                }
                if get_bool(profile, &["drivers", "injectToBootWim"], false) {
                    if let Some(ref drv_dir) = drivers_dir {
                        if has_any_inf(drv_dir) {
                            let r_bdrv = run_tracked_command(
                                dism,
                                &[
                                    format!("/Image:{}", strip_win_verbatim_prefix(&boot_mount_dir)),
                                    "/Add-Driver".into(),
                                    format!("/Driver:{}", strip_win_verbatim_prefix(drv_dir)),
                                    "/Recurse".into(),
                                ],
                                None,
                                Some(tracker),
                                "iso",
                                15.0,
                                25.0,
                                "boot.wim 注入驱动",
                                false,
                                cancel,
                                on_event,
                            )?;
                            if r_bdrv.cancelled {
                                return Err("构建已中止。".into());
                            }
                            if r_bdrv.exit_code != 0 {
                                log_err(
                                    on_event,
                                    &format!(
                                        "  WARN: {}",
                                        format_cmd_error("DISM boot.wim Add-Driver returned non-zero", &r_bdrv)
                                    ),
                                );
                            }
                        }
                    }
                }
                boot_guard.unmount_commit(Some(tracker), "iso", 25.0, 35.0, None, cancel, on_event)?;
            }

            if get_bool(profile, &["drivers", "copyToIso"], false) {
                if let Some(ref drv_dir) = drivers_dir {
                    if drv_dir.is_dir() {
                        copy_dir_recursive(drv_dir, &iso_stage_dir.join("drivers"))?;
                    }
                }
            }

            tracker.update("iso", 38.0, "正在移入 install 镜像到 ISO 暂存区...", true, on_event);
            let old_wim = iso_stage_dir.join(r"sources\install.wim");
            let old_esd = iso_stage_dir.join(r"sources\install.esd");
            if old_wim.is_file() {
                let _ = fs::remove_file(&old_wim);
            }
            if old_esd.is_file() {
                let _ = fs::remove_file(&old_esd);
            }
            if plan.use_wim_in_iso {
                move_or_copy_file(&temp_out_wim, &old_wim)?;
            } else {
                move_or_copy_file(&work_esd, &old_esd)?;
            }

            if !req.no_embed_profile {
                write_text_utf8_nobom(&iso_stage_dir.join("Windsys_Profile.yaml"), &snapshot_yaml)?;
            }

            let oscdimg = tools.oscdimg_path.as_ref().ok_or_else(|| {
                "oscdimg.exe not found! Install via WinGet (Microsoft.WindowsADK) or place in tools\\oscdimg\\."
                    .to_string()
            })?;
            let bios_boot = iso_stage_dir.join(r"boot\etfsboot.com");
            let mut uefi_boot = iso_stage_dir.join(r"efi\microsoft\boot\efisys_noprompt.bin");
            if !uefi_boot.is_file() {
                uefi_boot = iso_stage_dir.join(r"efi\microsoft\boot\efisys.bin");
            }
            if !bios_boot.is_file() || !uefi_boot.is_file() {
                return Err(format!(
                    "ISO boot files missing in {} (need etfsboot.com and efisys*.bin).",
                    iso_stage_dir.display()
                ));
            }
            let label: String = rendered.iso_label.chars().take(32).collect();
            ensure_parent_dir(&out_iso_path)?;
            if out_iso_path.exists() {
                let _ = fs::remove_file(&out_iso_path);
            }
            log_out(on_event, &format!("  >> Building dual BIOS+UEFI bootable ISO: {}", out_iso_path.display()));
            // IMPORTANT: Do NOT embed `"` inside `-bootdata:...`; Rust's Windows argv escaping
            // turns inner quotes into literal `\"` and causes OSCDIMG 2.56 Error 123.
            // When paths contain spaces, Command::arg quotes the whole `-bootdata:...` argument cleanly.
            let boot_data = format!(
                "-bootdata:2#p0,e,b{}#pEF,e,b{}",
                strip_win_verbatim_prefix(&bios_boot),
                strip_win_verbatim_prefix(&uefi_boot)
            );
            let r_iso = run_tracked_command(
                oscdimg,
                &[
                    "-m".into(),
                    "-o".into(),
                    "-u2".into(),
                    "-udfver102".into(),
                    format!("-l{label}"),
                    boot_data,
                    strip_win_verbatim_prefix(&iso_stage_dir),
                    strip_win_verbatim_prefix(&out_iso_path),
                ],
                None,
                Some(tracker),
                "iso",
                50.0,
                100.0,
                "oscdimg 封装 ISO",
                false,
                cancel,
                on_event,
            )?;
            if r_iso.cancelled {
                return Err("构建已中止。".into());
            }
            if r_iso.exit_code != 0 {
                let msg = format_cmd_error("oscdimg failed", &r_iso);
                log_err(on_event, &format!("  ERROR: {msg}"));
                return Err(msg);
            }
            generated_files.push(out_iso_path);
            tracker.update("iso", 100.0, "ISO 封装完成", true, on_event);
    }

    if !req.no_profile_sidecar {
        let sidecar = output_dir.join(format!("{base_image_name}.profile.yaml"));
        write_text_utf8_nobom(&sidecar, &snapshot_yaml)?;
        log_out(on_event, &format!("  >> Saved sidecar profile snapshot: {}", sidecar.display()));
        generated_files.push(sidecar);
    }

    log_out(on_event, "\n=== Build Complete ===");
    for gf in &generated_files {
        let sz_gb = fs::metadata(gf).map(|m| m.len()).unwrap_or(0) as f64 / 1_073_741_824.0;
        let hash = sha256_file_hex(gf).unwrap_or_else(|_| "ERROR".into());
        log_out(
            on_event,
            &format!("  {} ({sz_gb:.2} GB)  SHA256={hash}", strip_win_verbatim_prefix(gf)),
        );
    }

    Ok(generated_files)
}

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

    #[test]
    fn parses_wimmount_registry_entries_and_normalizes_paths() {
        let sample = "\r\n\
HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\WIMMount\\Mounted Images\\8c13de63-10b4-4502-90dd-1e185df142b0\r\n\
    Status    REG_DWORD    0x3\r\n\
    Mount Path    REG_SZ    D:\\t4u\\work\\build_20261229_093635\\_mount\r\n\
    WIM Path    REG_SZ    D:\\t4u\\work\\build_20261229_093635\\_source_install.wim\r\n\
\r\n\
HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\WIMMount\\Mounted Images\\11111111-2222-3333-4444-555555555555\r\n\
    Status    REG_DWORD    0\r\n\
    Mount Path    REG_SZ    C:\\Work\\mount\\\r\n\
    WIM Path    REG_SZ    C:\\Work\\install.wim\r\n";
        let entries = parse_wimmount_registry_output(sample);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].status, 3);
        assert_eq!(
            normalize_win_path_key(&entries[0].mount_path),
            r"d:\t4u\work\build_20261229_093635\_mount"
        );
        assert_eq!(entries[1].status, 0);
        assert_eq!(
            normalize_win_path_key(r"\\?\c:/work/mount/"),
            normalize_win_path_key(&entries[1].mount_path)
        );
    }

    #[test]
    fn detects_dism_file_in_use_exit_codes() {
        assert!(is_dism_file_in_use_exit(-1052638953, "", ""));
        assert!(is_dism_file_in_use_exit(-1052638948, "", ""));
        assert!(is_dism_file_in_use_exit(32, "", ""));
        assert!(is_dism_file_in_use_exit(-2147024864, "", ""));
        assert!(is_dism_file_in_use_exit(1, "hr:0xC1420117", ""));
        assert!(is_dism_file_in_use_exit(1, "", "error 0xc142011c"));
        assert!(!is_dism_file_in_use_exit(0, "", ""));
        assert!(!is_dism_file_in_use_exit(2, "file not found", ""));
    }

    #[test]
    fn verifies_committed_wim_sentinel_and_rejects_mismatch() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..");
        let tools = find_workflow_tools(&repo_root);
        let (Some(wimlib), Some(dism)) = (tools.wimlib_path, tools.dism_path) else {
            return;
        };
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ws_ver_wim_{nanos}"));
        let src = dir.join("src");
        let wim = dir.join("test.wim");
        fs::create_dir_all(src.join(r"Windsys_Setup\WTDR")).unwrap();
        let expected = b"[General]\r\nTest=OK\r\n";
        fs::write(src.join(r"Windsys_Setup\WTDR\WTDR_Config.ini"), expected).unwrap();

        let cap = silent_command(&wimlib)
            .args([
                "capture",
                &strip_win_verbatim_prefix(&src),
                &strip_win_verbatim_prefix(&wim),
                "TestVol",
                "--no-acls",
            ])
            .status()
            .unwrap();
        assert!(cap.success());

        assert!(verify_committed_wim(
            &wim,
            1,
            Some(&wimlib),
            &dism,
            Some((r"\Windsys_Setup\WTDR\WTDR_Config.ini", expected)),
            SystemTime::now(),
            "",
        )
        .is_ok());

        assert!(verify_committed_wim(
            &wim,
            1,
            Some(&wimlib),
            &dism,
            Some((r"\Windsys_Setup\WTDR\WTDR_Config.ini", b"WRONG")),
            SystemTime::now(),
            "",
        )
        .is_err());

        fs::write(&wim, b"corrupt-wim-bytes").unwrap();
        assert!(verify_committed_wim(
            &wim,
            1,
            Some(&wimlib),
            &dism,
            Some((r"\Windsys_Setup\WTDR\WTDR_Config.ini", expected)),
            SystemTime::now(),
            "",
        )
        .is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_deploy_ps1_only_enforces_modernopt_allowlist() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("ws_copy_deploy_{nanos}"));
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(&src).unwrap();
        for name in MODERNOPT_DEPLOY_SCRIPTS {
            fs::write(src.join(name), format!("# {name}")).unwrap();
        }
        fs::write(src.join("SuperfetchSet.ps1"), b"# toolbox only").unwrap();
        fs::write(src.join("Create-Win32CalcShortcut.ps1"), b"# pack only").unwrap();

        copy_deploy_ps1_only(&src, &dst).unwrap();
        for name in MODERNOPT_DEPLOY_SCRIPTS {
            assert!(dst.join(name).is_file(), "expected allowlisted script {name}");
        }
        assert!(!dst.join("SuperfetchSet.ps1").exists());
        assert!(!dst.join("Create-Win32CalcShortcut.ps1").exists());

        // Missing required script must error cleanly
        let _ = fs::remove_file(src.join("Common-OptLib.ps1"));
        assert!(copy_deploy_ps1_only(&src, &base.join("dst2")).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
