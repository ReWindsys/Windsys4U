use super::{format_cmd_error, log_err, log_out};
use crate::encoding::strip_win_verbatim_prefix;
use crate::progress::{
    run_tracked_command, run_tracked_command_with_phases, BuildEvent, BuildProgressTracker,
};
use crate::tools::silent_command;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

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

pub(super) fn query_wimmount_status(mount_dir: &Path) -> Option<u32> {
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

pub(super) fn cleanup_stale_wim_mounts_if_needed<F>(dism: &Path, on_event: &mut F)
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

pub(super) struct DismMountGuard {
    dism_path: PathBuf,
    mount_dir: PathBuf,
    wim_path: PathBuf,
    wim_index: u32,
    wimlib_path: Option<PathBuf>,
    mounted_at: SystemTime,
    mounted: bool,
}

impl DismMountGuard {
    pub(super) fn new(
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

    pub(super) fn discard_and_cleanup(&mut self) {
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
    pub(super) fn unmount_commit<F>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::find_workflow_tools;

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

}
