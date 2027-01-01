use crate::encoding::{ensure_parent_dir, strip_win_verbatim_prefix};
use crate::schema::{get_bool, get_str};
use crate::tools::silent_command;
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProgressOutput {
    pub path: String,
    pub name: String,
    pub size_gb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProgressSnapshot {
    pub run_id: String,
    pub pid: u32,
    pub state: String, // "running" | "completed" | "failed"
    pub profile: String,
    pub output_dir: String,
    pub stage_index: usize,
    pub stage_total: usize,
    pub stage_key: String,
    pub stage_name: String,
    pub stage_percent: f64,
    pub overall_percent: f64,
    pub elapsed_sec: f64,
    pub eta_sec: f64,
    pub detail: String,
    pub error: String,
    pub updated_at: String,
    pub outputs: Vec<BuildProgressOutput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum BuildEvent {
    Log {
        stream: String,
        line: String,
    },
    Progress {
        snapshot: BuildProgressSnapshot,
    },
    Done {
        code: i32,
        ok: bool,
        outputs: Vec<BuildProgressOutput>,
        error: Option<String>,
    },
}

pub fn format_build_duration(seconds: f64) -> String {
    if seconds < 0.0 || !seconds.is_finite() {
        return "计算中...".into();
    }
    let total = seconds.round().max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn parse_tool_progress_percent(line: &str) -> Option<f64> {
    if line.trim().is_empty() {
        return None;
    }
    static PAREN_RE: OnceLock<Regex> = OnceLock::new();
    static COMP_RE: OnceLock<Regex> = OnceLock::new();
    static LEAD_RE: OnceLock<Regex> = OnceLock::new();
    static ANY_RE: OnceLock<Regex> = OnceLock::new();

    let val = PAREN_RE
        .get_or_init(|| Regex::new(r"\((\d+(?:\.\d+)?)%\)").unwrap())
        .captures(line)
        .or_else(|| {
            COMP_RE
                .get_or_init(|| Regex::new(r"(?i)(\d+(?:\.\d+)?)%\s+complete").unwrap())
                .captures(line)
        })
        .or_else(|| {
            LEAD_RE
                .get_or_init(|| Regex::new(r"^\s*(\d+(?:\.\d+)?)%").unwrap())
                .captures(line)
        })
        .or_else(|| {
            ANY_RE
                .get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)%").unwrap())
                .captures(line)
        })
        .and_then(|c| c[1].parse::<f64>().ok())?;

    if (0.0..=100.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct StageDef {
    pub index: usize,
    pub key: String,
    pub name: String,
    pub start_pct: f64,
    pub weight_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputStagePlan {
    pub do_wim: bool,
    pub do_esd: bool,
    pub do_iso: bool,
    pub use_wim_in_iso: bool,
    pub need_esd: bool,
    pub do_optimize_wim: bool,
}

pub fn compute_output_stage_plan(
    profile: &Value,
    has_iso_structure: bool,
    has_wimlib: bool,
) -> OutputStagePlan {
    let out_cfg = profile.get("output").unwrap_or(&Value::Null);
    let do_wim = get_bool(out_cfg, &["wim"], false);
    let do_esd = get_bool(out_cfg, &["esd"], false);
    let do_iso = get_bool(out_cfg, &["iso"], false) && has_iso_structure;
    let compress_mode = get_str(out_cfg, &["compress"]);
    let use_wim_in_iso = do_iso && !do_esd && compress_mode == "none";
    let need_esd = do_esd || (do_iso && !use_wim_in_iso);
    let do_optimize_wim =
        get_bool(out_cfg, &["optimizeWim"], false) && has_wimlib && (do_wim || use_wim_in_iso);
    OutputStagePlan {
        do_wim,
        do_esd,
        do_iso,
        use_wim_in_iso,
        need_esd,
        do_optimize_wim,
    }
}

pub struct BuildProgressTracker {
    pub run_id: String,
    pub pid: u32,
    pub profile_name: String,
    pub output_dir: String,
    pub state_path: PathBuf,
    pub stages: Vec<StageDef>,
    stage_map: HashMap<String, usize>,
    current_key: String,
    current_stage_percent: f64,
    overall_percent: f64,
    smoothed_eta_sec: f64,
    last_emit_ms: u128,
    last_pct_emit: f64,
    started: Instant,
    stage_started: Instant,
}

impl BuildProgressTracker {
    pub fn new(
        profile_name: &str,
        output_dir: &str,
        state_path: PathBuf,
        has_iso_structure: bool,
        profile: &Value,
        has_wimlib: bool,
        run_id: Option<String>,
    ) -> Self {
        let plan = compute_output_stage_plan(profile, has_iso_structure, has_wimlib);

        let mut raw: Vec<(&str, &str, f64)> = vec![
            (
                "resolve",
                "解析与准备源镜像",
                if has_iso_structure { 12.0 } else { 6.0 },
            ),
            ("mount", "挂载 install.wim", 8.0),
            ("appx", "清理 UWP、Recall 与驱动注入", 12.0),
            ("inject", "注入组件、软件包与离线注册表", 6.0),
            ("commit", "提交镜像与构建多卷", 18.0),
        ];
        if plan.do_optimize_wim {
            raw.push(("optimize", "优化 WIM (LZX)", 10.0));
        }
        if plan.need_esd {
            raw.push(("esd", "压缩导出 ESD", 28.0));
        }
        if plan.do_iso {
            raw.push(("iso", "修补 boot.wim 与封装 ISO", 6.0));
        }

        let total_w: f64 = raw.iter().map(|x| x.2).sum::<f64>().max(1.0);
        let mut stages = Vec::with_capacity(raw.len());
        let mut stage_map = HashMap::new();
        let mut cursor = 0.0;
        for (i, (k, n, w)) in raw.into_iter().enumerate() {
            let norm_w = (w / total_w) * 100.0;
            stages.push(StageDef {
                index: i + 1,
                key: k.to_string(),
                name: n.to_string(),
                start_pct: cursor,
                weight_pct: norm_w,
            });
            stage_map.insert(k.to_string(), i);
            cursor += norm_w;
        }

        let id = run_id.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            format!(
                "build-{}-{}",
                Local::now().format("%Y%m%d-%H%M%S"),
                std::process::id()
            )
        });
        let tracker = Self {
            run_id: id,
            pid: std::process::id(),
            profile_name: profile_name.to_string(),
            output_dir: output_dir.to_string(),
            state_path,
            stages,
            stage_map,
            current_key: String::new(),
            current_stage_percent: 0.0,
            overall_percent: 0.0,
            smoothed_eta_sec: -1.0,
            last_emit_ms: 0,
            last_pct_emit: -10.0,
            started: Instant::now(),
            stage_started: Instant::now(),
        };
        let init_snap = BuildProgressSnapshot {
            run_id: tracker.run_id.clone(),
            pid: tracker.pid,
            state: "running".into(),
            profile: tracker.profile_name.clone(),
            output_dir: tracker.output_dir.clone(),
            stage_index: 1,
            stage_total: tracker.stages.len(),
            stage_key: tracker.stages[0].key.clone(),
            stage_name: tracker.stages[0].name.clone(),
            stage_percent: 0.0,
            overall_percent: 0.0,
            elapsed_sec: 0.0,
            eta_sec: -1.0,
            detail: "正在初始化构建...".into(),
            error: String::new(),
            updated_at: Local::now().to_rfc3339(),
            outputs: Vec::new(),
        };
        tracker.write_state(&init_snap);
        tracker
    }

    fn write_state(&self, snap: &BuildProgressSnapshot) {
        if self.state_path.as_os_str().is_empty() {
            return;
        }
        let _ = ensure_parent_dir(&self.state_path);
        if let Ok(json) = serde_json::to_string(snap) {
            let tmp = PathBuf::from(format!("{}.tmp", self.state_path.display()));
            if fs::write(&tmp, json.as_bytes()).is_ok() {
                let _ = fs::rename(&tmp, &self.state_path);
            }
        }
    }

    pub fn update<F>(
        &mut self,
        stage_key: &str,
        stage_percent: f64,
        detail: &str,
        force: bool,
        on_event: &mut F,
    ) where
        F: FnMut(BuildEvent),
    {
        let Some(&idx) = self.stage_map.get(stage_key) else {
            return;
        };
        let stage = self.stages[idx].clone();
        let stage_changed = self.current_key != stage_key;
        if stage_changed {
            self.current_key = stage_key.to_string();
            self.current_stage_percent = 0.0;
            self.stage_started = Instant::now();
            self.smoothed_eta_sec = -1.0;
        }

        let pct = stage_percent
            .clamp(0.0, 100.0)
            .max(self.current_stage_percent);
        let overall = (stage.start_pct + stage.weight_pct * (pct / 100.0))
            .clamp(0.0, 99.9)
            .max(self.overall_percent);
        let now_ms = self.started.elapsed().as_millis();
        let pct_delta = (overall - self.last_pct_emit).abs();
        if !force && !stage_changed && (now_ms.saturating_sub(self.last_emit_ms)) < 350 && pct_delta < 1.0 {
            return;
        }

        let total_elapsed = self.started.elapsed().as_secs_f64();
        let stage_elapsed = self.stage_started.elapsed().as_secs_f64();
        let raw_eta = if pct >= 3.0 && stage_elapsed >= 4.0 {
            let stage_rem = stage_elapsed * (100.0 - pct) / pct;
            let future_w = (100.0 - (stage.start_pct + stage.weight_pct)).max(0.0);
            let future_rem = if overall >= 3.0 {
                future_w * (total_elapsed / overall)
            } else {
                0.0
            };
            stage_rem + future_rem
        } else if overall >= 3.0 && total_elapsed >= 6.0 {
            total_elapsed * (100.0 - overall) / overall
        } else {
            -1.0
        };

        if raw_eta >= 0.0 {
            if self.smoothed_eta_sec >= 0.0 {
                self.smoothed_eta_sec = 0.65 * self.smoothed_eta_sec + 0.35 * raw_eta;
            } else {
                self.smoothed_eta_sec = raw_eta;
            }
        }

        self.current_stage_percent = pct;
        self.overall_percent = overall;
        self.last_emit_ms = now_ms;
        self.last_pct_emit = overall;

        let snap = BuildProgressSnapshot {
            run_id: self.run_id.clone(),
            pid: self.pid,
            state: "running".into(),
            profile: self.profile_name.clone(),
            output_dir: self.output_dir.clone(),
            stage_index: stage.index,
            stage_total: self.stages.len(),
            stage_key: stage.key,
            stage_name: stage.name.clone(),
            stage_percent: (pct * 10.0).round() / 10.0,
            overall_percent: (overall * 10.0).round() / 10.0,
            elapsed_sec: (total_elapsed * 10.0).round() / 10.0,
            eta_sec: if self.smoothed_eta_sec >= 0.0 {
                (self.smoothed_eta_sec * 10.0).round() / 10.0
            } else {
                -1.0
            },
            detail: if detail.trim().is_empty() {
                stage.name
            } else {
                detail.to_string()
            },
            error: String::new(),
            updated_at: Local::now().to_rfc3339(),
            outputs: Vec::new(),
        };
        self.write_state(&snap);
        on_event(BuildEvent::Progress { snapshot: snap });
    }

    pub fn reset_stage<F>(&mut self, stage_key: &str, detail: &str, on_event: &mut F)
    where
        F: FnMut(BuildEvent),
    {
        let Some(&idx) = self.stage_map.get(stage_key) else {
            return;
        };
        let stage = self.stages[idx].clone();
        self.current_key = stage_key.to_string();
        self.current_stage_percent = 0.0;
        self.overall_percent = stage.start_pct.clamp(0.0, 99.9);
        self.last_pct_emit = -10.0;
        self.stage_started = Instant::now();
        self.smoothed_eta_sec = -1.0;
        self.update(stage_key, 0.0, detail, true, on_event);
    }

    pub fn complete<F>(
        &self,
        state: &str,
        error_message: &str,
        output_paths: &[PathBuf],
        on_event: &mut F,
    ) -> Vec<BuildProgressOutput>
    where
        F: FnMut(BuildEvent),
    {
        let outputs: Vec<BuildProgressOutput> = output_paths
            .iter()
            .filter(|p| p.is_file())
            .map(|p| {
                let len = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                let gb = ((len as f64 / 1_073_741_824.0) * 100.0).round() / 100.0;
                BuildProgressOutput {
                    path: strip_win_verbatim_prefix(p),
                    name: p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string(),
                    size_gb: gb,
                }
            })
            .collect();

        let elapsed = self.started.elapsed().as_secs_f64();
        let stage = self
            .stage_map
            .get(&self.current_key)
            .and_then(|&i| self.stages.get(i))
            .unwrap_or_else(|| self.stages.last().unwrap());
        let ok = state == "completed";
        let snap = BuildProgressSnapshot {
            run_id: self.run_id.clone(),
            pid: self.pid,
            state: state.to_string(),
            profile: self.profile_name.clone(),
            output_dir: self.output_dir.clone(),
            stage_index: if ok { self.stages.len() } else { stage.index },
            stage_total: self.stages.len(),
            stage_key: stage.key.clone(),
            stage_name: if ok {
                "构建完成".into()
            } else {
                stage.name.clone()
            },
            stage_percent: if ok { 100.0 } else { 0.0 },
            overall_percent: if ok {
                100.0
            } else {
                (self.overall_percent * 10.0).round() / 10.0
            },
            elapsed_sec: (elapsed * 10.0).round() / 10.0,
            eta_sec: 0.0,
            detail: if ok {
                format!("构建完成，总耗时 {}", format_build_duration(elapsed))
            } else {
                format!("构建失败：{error_message}")
            },
            error: error_message.to_string(),
            updated_at: Local::now().to_rfc3339(),
            outputs: outputs.clone(),
        };
        self.write_state(&snap);
        on_event(BuildEvent::Progress { snapshot: snap });
        outputs
    }
}

pub struct TrackedCmdOutput {
    pub exit_code: i32,
    pub stderr: String,
    pub stdout_tail: String,
    pub cancelled: bool,
}

impl TrackedCmdOutput {
    /// Returns a concise diagnostic snippet from stderr and/or stdout_tail for error reporting.
    pub fn failure_detail(&self) -> String {
        let mut parts = Vec::new();
        if !self.stderr.trim().is_empty() {
            parts.push(self.stderr.trim().to_string());
        }
        if !self.stdout_tail.trim().is_empty() {
            parts.push(self.stdout_tail.trim().to_string());
        }
        parts.join(" | ")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_tracked_command<F>(
    exe: &Path,
    args: &[String],
    stdin_bytes: Option<&[u8]>,
    tracker: Option<&mut BuildProgressTracker>,
    stage_key: &str,
    sub_start_pct: f64,
    sub_end_pct: f64,
    label: &str,
    echo_output: bool,
    cancel: &Arc<AtomicBool>,
    on_event: &mut F,
) -> Result<TrackedCmdOutput, String>
where
    F: FnMut(BuildEvent),
{
    run_tracked_command_with_phases(
        exe,
        args,
        stdin_bytes,
        tracker,
        stage_key,
        sub_start_pct,
        sub_end_pct,
        label,
        &[],
        &[],
        echo_output,
        cancel,
        on_event,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_tracked_command_with_phases<F>(
    exe: &Path,
    args: &[String],
    stdin_bytes: Option<&[u8]>,
    tracker: Option<&mut BuildProgressTracker>,
    stage_key: &str,
    sub_start_pct: f64,
    sub_end_pct: f64,
    label: &str,
    phase_splits: &[f64],
    phase_labels: &[&str],
    echo_output: bool,
    cancel: &Arc<AtomicBool>,
    on_event: &mut F,
) -> Result<TrackedCmdOutput, String>
where
    F: FnMut(BuildEvent),
{
    if cancel.load(Ordering::Relaxed) {
        return Ok(TrackedCmdOutput {
            exit_code: -1,
            stderr: "Cancelled before start".into(),
            stdout_tail: String::new(),
            cancelled: true,
        });
    }

    let mut cmd = silent_command(exe);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start native process '{}': {e}", exe.display()))?;
    let pid = child.id();

    if let Some(input) = stdin_bytes {
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(input);
        }
    }

    let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
    let stdout_handle = child.stdout.take().map(|stdout| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = [0u8; 512];
            let mut line_bytes: Vec<u8> = Vec::with_capacity(256);
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if b == b'\r' || b == b'\n' {
                        if !line_bytes.is_empty() {
                            let s = crate::encoding::decode_text_auto(&line_bytes);
                            let _ = tx.send((false, s));
                            line_bytes.clear();
                        }
                    } else {
                        line_bytes.push(b);
                    }
                }
            }
            if !line_bytes.is_empty() {
                let s = crate::encoding::decode_text_auto(&line_bytes);
                let _ = tx.send((false, s));
            }
        })
    });
    let stderr_handle = child.stderr.take().map(|stderr| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = [0u8; 512];
            let mut line_bytes: Vec<u8> = Vec::with_capacity(256);
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if b == b'\r' || b == b'\n' {
                        if !line_bytes.is_empty() {
                            let s = crate::encoding::decode_text_auto(&line_bytes);
                            let _ = tx.send((true, s));
                            line_bytes.clear();
                        }
                    } else {
                        line_bytes.push(b);
                    }
                }
            }
            if !line_bytes.is_empty() {
                let s = crate::encoding::decode_text_auto(&line_bytes);
                let _ = tx.send((true, s));
            }
        })
    });
    drop(tx);

    let mut stderr_acc: Vec<String> = Vec::new();
    let mut stdout_tail: Vec<String> = Vec::new();
    let mut cancelled = false;
    let mut tracker_opt = tracker;
    let mut bounds: Vec<f64> = Vec::with_capacity(phase_splits.len() + 2);
    bounds.push(0.0);
    let mut prev_bound = 0.0f64;
    for &s in phase_splits {
        let clamped = s.clamp(prev_bound, 1.0);
        bounds.push(clamped);
        prev_bound = clamped;
    }
    bounds.push(1.0);
    let mut phase_idx: usize = 0;
    let mut phase_max_raw_pct: f64 = 0.0;
    let mut cmd_max_mapped_pct: f64 = sub_start_pct;

    loop {
        if cancel.load(Ordering::Relaxed) && !cancelled {
            cancelled = true;
            let _ = silent_command(crate::tools::system32_exe("taskkill.exe"))
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            on_event(BuildEvent::Log {
                stream: "system".into(),
                line: format!("> 收到中止指令，已终止子进程 PID={pid}"),
            });
        }
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok((is_err, seg)) => {
                let trimmed = seg.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(pct) = parse_tool_progress_percent(trimmed) {
                    if !phase_splits.is_empty()
                        && phase_idx + 1 < bounds.len() - 1
                        && phase_max_raw_pct >= 20.0
                        && pct + 15.0 < phase_max_raw_pct
                    {
                        phase_idx += 1;
                        phase_max_raw_pct = pct;
                    } else {
                        phase_max_raw_pct = phase_max_raw_pct.max(pct);
                    }
                    if let Some(trk) = tracker_opt.as_deref_mut() {
                        if !stage_key.is_empty() {
                            let p0 = bounds[phase_idx];
                            let p1 = bounds[phase_idx + 1];
                            let frac = (p0 + (p1 - p0) * (pct / 100.0)).clamp(0.0, 1.0);
                            let raw_mapped =
                                sub_start_pct + (sub_end_pct - sub_start_pct) * frac;
                            let mapped = raw_mapped.max(cmd_max_mapped_pct);
                            cmd_max_mapped_pct = mapped;
                            let effective_label = phase_labels
                                .get(phase_idx)
                                .copied()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(label);
                            let det = if effective_label.trim().is_empty() {
                                trimmed.to_string()
                            } else {
                                format!("{effective_label} {trimmed}")
                            };
                            trk.update(stage_key, mapped, &det, false, on_event);
                        }
                    }
                    if is_err {
                        let low = trimmed.to_ascii_lowercase();
                        if low.contains("error") || low.contains("fail") || low.contains("warn") {
                            if stderr_acc.len() >= 100 {
                                stderr_acc.remove(0);
                            }
                            stderr_acc.push(trimmed.to_string());
                        }
                    }
                    continue;
                }
                if is_err {
                    if stderr_acc.len() >= 100 {
                        stderr_acc.remove(0);
                    }
                    stderr_acc.push(trimmed.to_string());
                    if echo_output {
                        on_event(BuildEvent::Log {
                            stream: "stderr".into(),
                            line: format!("    {trimmed}"),
                        });
                    }
                } else {
                    if stdout_tail.len() >= 40 {
                        stdout_tail.remove(0);
                    }
                    stdout_tail.push(trimmed.to_string());
                    if echo_output {
                        on_event(BuildEvent::Log {
                            stream: "stdout".into(),
                            line: format!("    {trimmed}"),
                        });
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    if let Some(h) = stderr_handle {
        let _ = h.join();
    }
    let exit_code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);

    Ok(TrackedCmdOutput {
        exit_code,
        stderr: stderr_acc.join("\n"),
        stdout_tail: stdout_tail.join("\n"),
        cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_tool_percentages() {
        assert_eq!(
            parse_tool_progress_percent("Archiving file data: 4096 KiB of 4096 KiB (100%) done"),
            Some(100.0)
        );
        assert_eq!(parse_tool_progress_percent("[=====  12.5%  ]"), Some(12.5));
        assert_eq!(
            parse_tool_progress_percent("  42% 15 - sources\\install.wim"),
            Some(42.0)
        );
        assert_eq!(parse_tool_progress_percent("52% complete"), Some(52.0));
        assert_eq!(parse_tool_progress_percent("no percent here"), None);
    }

    #[test]
    fn normalizes_stage_weights_and_tracks_completion() {
        let tmp = std::env::temp_dir().join(format!("ws_prog_core_{}.json", std::process::id()));
        let prof = json!({ "output": { "iso": true, "esd": true, "optimizeWim": true, "compress": "max" } });
        let mut trk = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &prof,
            true,
            None,
        );
        let sum_w: f64 = trk.stages.iter().map(|s| s.weight_pct).sum();
        assert!((sum_w - 100.0).abs() < 0.05);
        let mut evs = Vec::new();
        trk.update("resolve", 50.0, "Testing", true, &mut |e| evs.push(e));
        let mid: BuildProgressSnapshot =
            serde_json::from_str(&fs::read_to_string(&tmp).unwrap()).unwrap();
        assert_eq!(mid.state, "running");
        assert!(mid.overall_percent > 0.0);
        let _ = trk.complete("completed", "", &[], &mut |e| evs.push(e));
        let end: BuildProgressSnapshot =
            serde_json::from_str(&fs::read_to_string(&tmp).unwrap()).unwrap();
        assert_eq!(end.state, "completed");
        assert_eq!(end.overall_percent, 100.0);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn computes_output_stage_plan_and_skips_redundant_optimize() {
        let tmp = std::env::temp_dir().join(format!("ws_prog_plan_{}.json", std::process::id()));

        let iso_esd = json!({
            "output": { "iso": true, "esd": true, "wim": false, "optimizeWim": true, "compress": "max" }
        });
        let p1 = compute_output_stage_plan(&iso_esd, true, true);
        assert!(!p1.do_optimize_wim);
        assert!(p1.need_esd);
        assert!(p1.do_iso);
        let trk1 = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &iso_esd,
            true,
            None,
        );
        let keys1: Vec<&str> = trk1.stages.iter().map(|s| s.key.as_str()).collect();
        assert!(!keys1.contains(&"optimize"));
        assert!(keys1.contains(&"esd"));
        assert!(keys1.contains(&"iso"));
        let sum1: f64 = trk1.stages.iter().map(|s| s.weight_pct).sum();
        assert!((sum1 - 100.0).abs() < 0.05);

        let wim_in_iso = json!({
            "output": { "iso": true, "esd": false, "wim": false, "optimizeWim": true, "compress": "none" }
        });
        let p2 = compute_output_stage_plan(&wim_in_iso, true, true);
        assert!(p2.use_wim_in_iso);
        assert!(p2.do_optimize_wim);
        assert!(!p2.need_esd);
        let trk2 = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &wim_in_iso,
            true,
            None,
        );
        let keys2: Vec<&str> = trk2.stages.iter().map(|s| s.key.as_str()).collect();
        assert!(keys2.contains(&"optimize"));
        assert!(keys2.contains(&"iso"));
        assert!(!keys2.contains(&"esd"));

        let all_out = json!({
            "output": { "iso": true, "esd": true, "wim": true, "optimizeWim": true, "compress": "max" }
        });
        let p3 = compute_output_stage_plan(&all_out, true, true);
        assert!(p3.do_optimize_wim && p3.need_esd && p3.do_iso);

        let wim_only = json!({
            "output": { "iso": false, "esd": false, "wim": true, "optimizeWim": true, "compress": "max" }
        });
        let p4 = compute_output_stage_plan(&wim_only, false, true);
        assert!(p4.do_optimize_wim && !p4.need_esd && !p4.do_iso);

        let no_wimlib = compute_output_stage_plan(&all_out, true, false);
        assert!(!no_wimlib.do_optimize_wim);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    #[cfg(windows)]
    fn parses_stderr_progress_and_captures_stdout_tail() {
        let tmp = std::env::temp_dir().join(format!("ws_prog_stderr_{}.json", std::process::id()));
        let prof = json!({ "output": { "iso": true, "esd": false, "optimizeWim": false, "compress": "none" } });
        let mut trk = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &prof,
            false,
            None,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let mut max_stage_pct = 0.0f64;
        let out = run_tracked_command(
            Path::new("cmd.exe"),
            &[
                "/C".into(),
                "echo Error 123: simulated stdout failure & echo 50% complete 1>&2 & exit /b 2"
                    .into(),
            ],
            None,
            Some(&mut trk),
            "iso",
            0.0,
            100.0,
            "oscdimg",
            false,
            &cancel,
            &mut |ev| {
                if let BuildEvent::Progress { snapshot } = ev {
                    if snapshot.stage_key == "iso" && snapshot.stage_percent > max_stage_pct {
                        max_stage_pct = snapshot.stage_percent;
                    }
                }
            },
        )
        .unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(out.exit_code, 2);
        assert!(max_stage_pct >= 49.9, "expected stderr progress >= 50%, got {max_stage_pct}");
        assert!(out.stdout_tail.contains("Error 123"));
        assert!(out.failure_detail().contains("Error 123"));
    }

    #[test]
    fn prevents_regression_on_monotonic_update_and_allows_explicit_reset() {
        let tmp = std::env::temp_dir().join(format!("ws_prog_mono_{}.json", std::process::id()));
        let prof = json!({ "output": { "iso": true, "esd": false, "optimizeWim": false, "compress": "none" } });
        let mut trk = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &prof,
            false,
            None,
        );
        let mut snaps = Vec::new();
        trk.update("commit", 60.0, "step 1", true, &mut |ev| {
            if let BuildEvent::Progress { snapshot } = ev {
                snaps.push(snapshot);
            }
        });
        trk.update("commit", 15.0, "regressed", true, &mut |ev| {
            if let BuildEvent::Progress { snapshot } = ev {
                snaps.push(snapshot);
            }
        });
        assert_eq!(snaps.len(), 2);
        assert!((snaps[0].stage_percent - 60.0).abs() < 0.05);
        assert!(
            (snaps[1].stage_percent - 60.0).abs() < 0.05,
            "expected monotonic clamp at 60%, got {}",
            snaps[1].stage_percent
        );
        assert!(snaps[1].overall_percent >= snaps[0].overall_percent);

        trk.reset_stage("commit", "retry", &mut |ev| {
            if let BuildEvent::Progress { snapshot } = ev {
                snaps.push(snapshot);
            }
        });
        assert_eq!(snaps[2].stage_percent, 0.0);
        assert!(snaps[2].overall_percent < snaps[0].overall_percent);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    #[cfg(windows)]
    fn splits_two_phase_command_progress_monotonically() {
        let tmp = std::env::temp_dir().join(format!("ws_prog_2ph_{}.json", std::process::id()));
        let prof = json!({ "output": { "iso": true, "esd": false, "optimizeWim": false, "compress": "none" } });
        let mut trk = BuildProgressTracker::new(
            "pro-standard",
            r"D:\WindsysForYou\output",
            tmp.clone(),
            true,
            &prof,
            false,
            None,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let mut snaps = Vec::new();
        let out = run_tracked_command_with_phases(
            Path::new("cmd.exe"),
            &[
                "/C".into(),
                "echo 10% complete & echo 50% complete & echo 100% complete & echo 5% complete & echo 60% complete & echo 100% complete".into(),
            ],
            None,
            Some(&mut trk),
            "commit",
            0.0,
            100.0,
            "DISM 提交并卸载",
            &[0.75],
            &["DISM 保存映像", "DISM 卸载映像"],
            false,
            &cancel,
            &mut |ev| {
                if let BuildEvent::Progress { snapshot } = ev {
                    snaps.push(snapshot);
                }
            },
        )
        .unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(out.exit_code, 0);
        assert!(!snaps.is_empty());
        for w in snaps.windows(2) {
            assert!(
                w[1].stage_percent + 0.001 >= w[0].stage_percent,
                "stage_percent regressed: {} -> {}",
                w[0].stage_percent,
                w[1].stage_percent
            );
            assert!(
                w[1].overall_percent + 0.001 >= w[0].overall_percent,
                "overall_percent regressed: {} -> {}",
                w[0].overall_percent,
                w[1].overall_percent
            );
        }
        assert!(
            snaps.iter().any(|s| s.detail.contains("DISM 保存映像") && s.stage_percent <= 75.0),
            "expected phase 0 snapshot in 0..=75%, got {snaps:?}"
        );
        assert!(
            snaps.iter().any(|s| s.detail.contains("DISM 卸载映像") && s.stage_percent >= 75.0),
            "expected phase 1 snapshot in 75..=100%, got {snaps:?}"
        );
        assert!(snaps.last().unwrap().stage_percent >= 99.9);
    }
}
