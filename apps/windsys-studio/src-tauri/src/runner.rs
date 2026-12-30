use crate::workspace::strip_win_verbatim_prefix;
use serde::Serialize;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use windsys_core::ipc::PipeCancelSender;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub enum TaskCancelHandle {
    AtomicToken(Arc<AtomicBool>),
    #[cfg(windows)]
    Pipe(PipeCancelSender),
}

#[derive(Default)]
pub struct TaskRegistry {
    handles: Arc<Mutex<HashMap<String, TaskCancelHandle>>>,
}

impl TaskRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, task_id: String, handle: TaskCancelHandle) {
        if let Ok(mut g) = self.handles.lock() {
            g.insert(task_id, handle);
        }
    }

    pub fn remove(&self, task_id: &str) {
        if let Ok(mut g) = self.handles.lock() {
            g.remove(task_id);
        }
    }

    pub fn clone_arc(&self) -> Arc<Mutex<HashMap<String, TaskCancelHandle>>> {
        Arc::clone(&self.handles)
    }

    pub fn cancel(&self, task_id: &str) -> Result<bool, String> {
        let handle = self
            .handles
            .lock()
            .map_err(|e| e.to_string())?
            .get(task_id)
            .cloned();
        let Some(handle) = handle else {
            return Ok(false);
        };
        match handle {
            TaskCancelHandle::AtomicToken(flag) => {
                flag.store(true, Ordering::Release);
                Ok(true)
            }
            #[cfg(windows)]
            TaskCancelHandle::Pipe(sender) => sender.send_cancel(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct TaskLogEvent {
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub stream: String,
    pub line: String,
}

#[derive(Clone, Serialize)]
pub struct TaskDoneEvent {
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub code: i32,
    pub ok: bool,
    pub cancelled: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdateEvent {
    pub task_id: String,
    pub event: windsys_core::pack_manager::UpdateEvent,
}

pub fn ps_quote(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 2);
    out.push('\'');
    for ch in val.chars() {
        match ch {
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => {
                out.push(ch);
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

pub fn reveal_path_in_explorer(raw_path: &str) -> Result<(), String> {
    let clean = raw_path.trim().trim_matches('"');
    if clean.is_empty() {
        return Err("路径为空。".into());
    }
    let p = Path::new(clean);
    if !p.exists() {
        return Err(format!("路径不存在: {clean}"));
    }
    let mut cmd = Command::new("explorer.exe");
    if p.is_dir() {
        cmd.arg(strip_win_verbatim_prefix(p));
    } else {
        cmd.arg(format!("/select,{}", strip_win_verbatim_prefix(p)));
    }
    cmd.spawn().map_err(|e| format!("无法打开资源管理器: {e}"))?;
    Ok(())
}

pub fn send_windows_toast(title: &str, body: &str) {
    let t = title.to_string();
    let b = body.to_string();
    std::thread::spawn(move || {
        let script = concat!(
            "$t = [string]$env:WS_TOAST_TITLE; $b = [string]$env:WS_TOAST_BODY; ",
            "try { ",
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; ",
            "[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; ",
            "$escT = [System.Security.SecurityElement]::Escape($t); ",
            "$escB = [System.Security.SecurityElement]::Escape($b); ",
            "$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; ",
            "$xml.LoadXml(\"<toast><visual><binding template='ToastGeneric'><text>$escT</text><text>$escB</text></binding></visual></toast>\"); ",
            "$toast = New-Object Windows.UI.Notifications.ToastNotification $xml; ",
            "$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe'; ",
            "[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast); ",
            "} catch { }"
        );
        let _ = Command::new(windsys_core::tools::system32_powershell())
            .creation_flags(CREATE_NO_WINDOW)
            .env("WS_TOAST_TITLE", &t)
            .env("WS_TOAST_BODY", &b)
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_registry_insert_cancel_remove_and_missing() {
        let reg = TaskRegistry::new();
        assert_eq!(reg.cancel("missing").unwrap(), false);

        let flag = Arc::new(AtomicBool::new(false));
        reg.insert("t1".into(), TaskCancelHandle::AtomicToken(Arc::clone(&flag)));
        assert_eq!(reg.cancel("t1").unwrap(), true);
        assert!(flag.load(Ordering::Acquire));

        reg.remove("t1");
        assert_eq!(reg.cancel("t1").unwrap(), false);
    }

    #[test]
    fn ps_quote_wraps_and_escapes_ascii_and_unicode_single_quotes() {
        assert_eq!(ps_quote("hello"), "'hello'");
        assert_eq!(ps_quote("it's"), "'it''s'");
        assert_eq!(ps_quote("a\u{2018}b\u{2019}c"), "'a\u{2018}\u{2018}b\u{2019}\u{2019}c'");
        assert_eq!(ps_quote("\u{201A}\u{201B}"), "'\u{201A}\u{201A}\u{201B}\u{201B}'");
    }

    #[test]
    fn task_update_event_serializes_camel_case_envelope() {
        let ev = TaskUpdateEvent {
            task_id: "update_packs-1".into(),
            event: windsys_core::pack_manager::UpdateEvent::UpdateOk {
                kind: "pack".into(),
                id: "7zip".into(),
                detail: "7Zip-2606_X64_Pack.7z".into(),
            },
        };
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["taskId"], "update_packs-1");
        assert_eq!(v["event"]["type"], "update_ok");
        assert_eq!(v["event"]["kind"], "pack");
        assert_eq!(v["event"]["id"], "7zip");
        assert_eq!(v["event"]["detail"], "7Zip-2606_X64_Pack.7z");
    }
}
