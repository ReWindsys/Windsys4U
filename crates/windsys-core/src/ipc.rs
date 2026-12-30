use crate::encoding::strip_win_verbatim_prefix;
use crate::progress::BuildEvent;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn generate_random_run_id(prefix: &str) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u32(std::process::id());
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    );
    format!("{prefix}-{:016x}{:016x}", h1.finish(), h2.finish())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WorkerControl {
    Cancel,
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn event_pipe_name(base_name: &str) -> String {
    format!(r"\\.\pipe\{base_name}-ev")
}

pub fn control_pipe_name(base_name: &str) -> String {
    format!(r"\\.\pipe\{base_name}-ctl")
}

#[cfg(windows)]
mod win_pipe {
    use super::*;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_BROKEN_PIPE, ERROR_HANDLE_EOF, ERROR_IO_PENDING,
        ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Security::{
        AddAccessAllowedAce, CreateWellKnownSid, GetLengthSid, GetTokenInformation, InitializeAcl,
        InitializeSecurityDescriptor, SetSecurityDescriptorDacl, TokenUser,
        WinBuiltinAdministratorsSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE, ACL, ACL_REVISION,
        SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
        PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, OpenProcessToken, ResetEvent, WaitForSingleObject,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    fn create_manual_event() -> Result<OwnedHandle, String> {
        let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if ev.is_null() {
            return Err(format!("CreateEventW failed (err {})", unsafe {
                GetLastError()
            }));
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(ev as _) })
    }

    fn create_hardened_pipe(pipe_path: &str, open_mode: u32) -> Result<OwnedHandle, String> {
        let w = to_wide_null(pipe_path);
        let h = unsafe {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(format!(
                    "OpenProcessToken failed for pipe DACL (err {})",
                    GetLastError()
                ));
            }
            let mut token_len = 0u32;
            let _ = GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut token_len);
            let mut user_buf = vec![0u8; token_len.max(64) as usize];
            let got_user = GetTokenInformation(
                token,
                TokenUser,
                user_buf.as_mut_ptr().cast(),
                user_buf.len() as u32,
                &mut token_len,
            );
            CloseHandle(token);
            if got_user == 0 {
                return Err(format!(
                    "GetTokenInformation(TokenUser) failed (err {})",
                    GetLastError()
                ));
            }
            let owner_sid = (*(user_buf.as_ptr().cast::<TOKEN_USER>())).User.Sid;

            let mut admin_sid = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
            let mut admin_len = admin_sid.len() as u32;
            if CreateWellKnownSid(
                WinBuiltinAdministratorsSid,
                std::ptr::null_mut(),
                admin_sid.as_mut_ptr().cast(),
                &mut admin_len,
            ) == 0
            {
                return Err(format!(
                    "CreateWellKnownSid(Administrators) failed (err {})",
                    GetLastError()
                ));
            }

            let mut system_sid = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
            let mut system_len = system_sid.len() as u32;
            if CreateWellKnownSid(
                WinLocalSystemSid,
                std::ptr::null_mut(),
                system_sid.as_mut_ptr().cast(),
                &mut system_len,
            ) == 0
            {
                return Err(format!(
                    "CreateWellKnownSid(SYSTEM) failed (err {})",
                    GetLastError()
                ));
            }

            let ace_overhead =
                std::mem::size_of::<ACCESS_ALLOWED_ACE>() - std::mem::size_of::<u32>();
            let raw_acl_size = std::mem::size_of::<ACL>()
                + 3 * ace_overhead
                + GetLengthSid(owner_sid) as usize
                + GetLengthSid(admin_sid.as_mut_ptr().cast()) as usize
                + GetLengthSid(system_sid.as_mut_ptr().cast()) as usize;
            let acl_size = (raw_acl_size + 3) & !3;
            let mut acl_buf = vec![0u8; acl_size];
            let acl_ptr = acl_buf.as_mut_ptr().cast::<ACL>();
            if InitializeAcl(acl_ptr, acl_size as u32, ACL_REVISION) == 0 {
                return Err(format!("InitializeAcl failed (err {})", GetLastError()));
            }
            let access = GENERIC_READ | GENERIC_WRITE;
            for sid in [
                owner_sid,
                admin_sid.as_mut_ptr().cast(),
                system_sid.as_mut_ptr().cast(),
            ] {
                if AddAccessAllowedAce(acl_ptr, ACL_REVISION, access, sid) == 0 {
                    return Err(format!(
                        "AddAccessAllowedAce failed (err {})",
                        GetLastError()
                    ));
                }
            }

            let mut sd_buf = vec![0u8; std::mem::size_of::<SECURITY_DESCRIPTOR>().max(64)];
            let sd_ptr = sd_buf.as_mut_ptr().cast::<SECURITY_DESCRIPTOR>();
            if InitializeSecurityDescriptor(sd_ptr.cast(), 1) == 0 {
                return Err(format!(
                    "InitializeSecurityDescriptor failed (err {})",
                    GetLastError()
                ));
            }
            if SetSecurityDescriptorDacl(sd_ptr.cast(), 1, acl_ptr, 0) == 0 {
                return Err(format!(
                    "SetSecurityDescriptorDacl failed (err {})",
                    GetLastError()
                ));
            }

            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd_ptr.cast(),
                bInheritHandle: 0,
            };

            CreateNamedPipeW(
                w.as_ptr(),
                open_mode | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                0,
                &sa,
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            let err = unsafe { GetLastError() };
            return Err(format!(
                "CreateNamedPipeW failed for {pipe_path} (err {err})"
            ));
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(h as _) })
    }

    pub fn create_inbound_pipe(pipe_path: &str) -> Result<OwnedHandle, String> {
        create_hardened_pipe(pipe_path, PIPE_ACCESS_INBOUND)
    }

    pub fn create_outbound_pipe(pipe_path: &str) -> Result<OwnedHandle, String> {
        create_hardened_pipe(pipe_path, PIPE_ACCESS_OUTBOUND)
    }

    pub fn wait_for_client_timeout(
        handle: &OwnedHandle,
        timeout: Duration,
        abort: &AtomicBool,
    ) -> Result<(), String> {
        let ev = create_manual_event()?;
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = ev.as_raw_handle() as _;

        let h = handle.as_raw_handle() as _;
        let ok = unsafe { ConnectNamedPipe(h, &mut ov) };
        if ok != 0 {
            return Ok(());
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_PIPE_CONNECTED {
            return Ok(());
        }
        if err != ERROR_IO_PENDING {
            return Err(format!("ConnectNamedPipe failed (err {err})"));
        }

        let started = Instant::now();
        loop {
            if abort.load(Ordering::Relaxed) {
                unsafe {
                    let _ = CancelIoEx(h, &ov);
                    let mut dummy = 0u32;
                    let _ = GetOverlappedResult(h, &ov, &mut dummy, 1);
                }
                return Err("已中止等待提权工作进程连接。".into());
            }
            let wait = unsafe { WaitForSingleObject(ov.hEvent, 80) };
            if wait == WAIT_OBJECT_0 {
                let mut dummy = 0u32;
                let res = unsafe { GetOverlappedResult(h, &ov, &mut dummy, 0) };
                if res != 0 {
                    return Ok(());
                }
                let e2 = unsafe { GetLastError() };
                return Err(format!("ConnectNamedPipe overlapped error (err {e2})"));
            }
            if wait != WAIT_TIMEOUT {
                unsafe {
                    let _ = CancelIoEx(h, &ov);
                    let mut dummy = 0u32;
                    let _ = GetOverlappedResult(h, &ov, &mut dummy, 1);
                }
                return Err(format!("WaitForSingleObject failed (code {wait})"));
            }
            if started.elapsed() >= timeout {
                unsafe {
                    let _ = CancelIoEx(h, &ov);
                    let mut dummy = 0u32;
                    let _ = GetOverlappedResult(h, &ov, &mut dummy, 1);
                }
                return Err(
                    "等待提权工作进程连接超时（工作进程可能启动失败或已被终止）。".into(),
                );
            }
        }
    }

    pub fn write_all_overlapped(
        handle: &OwnedHandle,
        mut data: &[u8],
        timeout: Duration,
    ) -> Result<(), String> {
        let ev = create_manual_event()?;
        let h = handle.as_raw_handle() as _;
        let started = Instant::now();

        while !data.is_empty() {
            unsafe {
                let _ = ResetEvent(ev.as_raw_handle() as _);
            }
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = ev.as_raw_handle() as _;
            let mut written = 0u32;
            let chunk_len = data.len().min(u32::MAX as usize) as u32;
            let ok = unsafe { WriteFile(h, data.as_ptr(), chunk_len, &mut written, &mut ov) };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    return Err(format!("WriteFile failed (err {err})"));
                }
                let rem = timeout
                    .saturating_sub(started.elapsed())
                    .as_millis()
                    .min(u32::MAX as u128) as u32;
                let wait = unsafe { WaitForSingleObject(ov.hEvent, rem.max(1)) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        let _ = CancelIoEx(h, &ov);
                        let mut dummy = 0u32;
                        let _ = GetOverlappedResult(h, &ov, &mut dummy, 1);
                    }
                    return Err("WriteFile to control pipe timed out".into());
                }
                let res = unsafe { GetOverlappedResult(h, &ov, &mut written, 0) };
                if res == 0 {
                    let e2 = unsafe { GetLastError() };
                    return Err(format!("GetOverlappedResult(write) failed (err {e2})"));
                }
            }
            if written == 0 {
                return Err("WriteFile wrote 0 bytes to control pipe".into());
            }
            data = &data[written as usize..];
        }
        Ok(())
    }

    pub struct OverlappedPipeReader {
        handle: OwnedHandle,
        event: OwnedHandle,
    }

    impl OverlappedPipeReader {
        pub fn new(handle: OwnedHandle) -> Result<Self, String> {
            let event = create_manual_event()?;
            Ok(Self { handle, event })
        }
    }

    impl io::Read for OverlappedPipeReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            unsafe {
                let _ = ResetEvent(self.event.as_raw_handle() as _);
            }
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = self.event.as_raw_handle() as _;
            let mut read_bytes = 0u32;
            let h = self.handle.as_raw_handle() as _;
            let len = buf.len().min(u32::MAX as usize) as u32;
            let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), len, &mut read_bytes, &mut ov) };
            if ok != 0 {
                return Ok(read_bytes as usize);
            }
            let err = unsafe { GetLastError() };
            if err == ERROR_BROKEN_PIPE || err == ERROR_HANDLE_EOF {
                return Ok(0);
            }
            if err != ERROR_IO_PENDING {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
            let res = unsafe { GetOverlappedResult(h, &ov, &mut read_bytes, 1) };
            if res != 0 {
                return Ok(read_bytes as usize);
            }
            let e2 = unsafe { GetLastError() };
            if e2 == ERROR_BROKEN_PIPE || e2 == ERROR_HANDLE_EOF {
                Ok(0)
            } else {
                Err(io::Error::from_raw_os_error(e2 as i32))
            }
        }
    }
}

#[cfg(windows)]
pub struct PipeServer {
    ev_pipe: Option<std::os::windows::io::OwnedHandle>,
    ctl_pipe_init: Option<std::os::windows::io::OwnedHandle>,
    ctl_pipe_connected: Arc<Mutex<Option<std::os::windows::io::OwnedHandle>>>,
    base_name: String,
    closed: Arc<AtomicBool>,
    pending_cancel: Arc<AtomicBool>,
    abort_waiting: Arc<AtomicBool>,
}

#[cfg(windows)]
impl PipeServer {
    pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

    pub fn bind(base_name: &str) -> Result<Self, String> {
        let ev_path = event_pipe_name(base_name);
        let ctl_path = control_pipe_name(base_name);
        let ev_pipe = win_pipe::create_inbound_pipe(&ev_path)?;
        let ctl_pipe_init = win_pipe::create_outbound_pipe(&ctl_path)?;
        Ok(Self {
            ev_pipe: Some(ev_pipe),
            ctl_pipe_init: Some(ctl_pipe_init),
            ctl_pipe_connected: Arc::new(Mutex::new(None)),
            base_name: base_name.to_string(),
            closed: Arc::new(AtomicBool::new(false)),
            pending_cancel: Arc::new(AtomicBool::new(false)),
            abort_waiting: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn base_name(&self) -> &str {
        &self.base_name
    }

    pub fn cancel_sender(&self) -> PipeCancelSender {
        PipeCancelSender {
            ctl_pipe_connected: Arc::clone(&self.ctl_pipe_connected),
            closed: Arc::clone(&self.closed),
            pending_cancel: Arc::clone(&self.pending_cancel),
            abort_waiting: Arc::clone(&self.abort_waiting),
        }
    }

    pub fn accept_and_read<F>(self, on_event: F) -> Result<(), String>
    where
        F: FnMut(BuildEvent),
    {
        self.accept_and_read_with_timeout(Self::DEFAULT_CONNECT_TIMEOUT, on_event)
    }

    pub fn accept_and_read_with_timeout<F>(
        mut self,
        connect_timeout: Duration,
        mut on_event: F,
    ) -> Result<(), String>
    where
        F: FnMut(BuildEvent),
    {
        let ev_pipe = self.ev_pipe.take().ok_or("Event pipe already consumed")?;
        let ctl_pipe = self
            .ctl_pipe_init
            .take()
            .ok_or("Control pipe already consumed")?;

        // Wait for both client connections WITHOUT holding ctl_pipe_connected mutex (zero deadlock).
        win_pipe::wait_for_client_timeout(&ev_pipe, connect_timeout, &self.abort_waiting)?;
        win_pipe::wait_for_client_timeout(
            &ctl_pipe,
            connect_timeout.min(Duration::from_secs(10)),
            &self.abort_waiting,
        )?;

        // Publish ctl_pipe under lock FIRST, then check pending_cancel inside the same lock
        // so send_cancel() cannot race between the check and storing ctl_pipe.
        if let Ok(mut g) = self.ctl_pipe_connected.lock() {
            if self.pending_cancel.load(Ordering::Acquire) {
                if let Ok(msg) = serde_json::to_string(&WorkerControl::Cancel) {
                    let _ = win_pipe::write_all_overlapped(
                        &ctl_pipe,
                        format!("{msg}\n").as_bytes(),
                        Duration::from_secs(5),
                    );
                }
            }
            *g = Some(ctl_pipe);
        }

        let reader = BufReader::new(win_pipe::OverlappedPipeReader::new(ev_pipe)?);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(ev) = serde_json::from_str::<BuildEvent>(trimmed) {
                on_event(ev);
            }
        }

        self.closed.store(true, Ordering::Relaxed);
        if let Ok(mut g) = self.ctl_pipe_connected.lock() {
            g.take();
        }
        Ok(())
    }
}

#[cfg(windows)]
#[derive(Clone)]
pub struct PipeCancelSender {
    ctl_pipe_connected: Arc<Mutex<Option<std::os::windows::io::OwnedHandle>>>,
    closed: Arc<AtomicBool>,
    pending_cancel: Arc<AtomicBool>,
    abort_waiting: Arc<AtomicBool>,
}

#[cfg(windows)]
impl PipeCancelSender {
    pub fn abort_waiting(&self) {
        self.pending_cancel.store(true, Ordering::Release);
        self.abort_waiting.store(true, Ordering::Release);
    }

    pub fn was_cancel_requested(&self) -> bool {
        self.pending_cancel.load(Ordering::Acquire)
    }

    pub fn send_cancel(&self) -> Result<bool, String> {
        if self.closed.load(Ordering::Acquire) {
            return Ok(false);
        }
        self.pending_cancel.store(true, Ordering::Release);
        self.abort_waiting.store(true, Ordering::Release);

        let Ok(guard) = self.ctl_pipe_connected.lock() else {
            return Ok(false);
        };
        let Some(handle) = guard.as_ref() else {
            // Worker has not connected yet; abort_waiting & pending_cancel are set and will interrupt accept_and_read.
            return Ok(true);
        };
        let msg = serde_json::to_string(&WorkerControl::Cancel).map_err(|e| e.to_string())?;
        win_pipe::write_all_overlapped(handle, format!("{msg}\n").as_bytes(), Duration::from_secs(5))
            .map(|_| true)
            .map_err(|e| format!("发送中止指令失败: {e}"))
    }
}

pub struct WorkerPipeClient {
    ev_writer: Arc<Mutex<Option<std::fs::File>>>,
}

impl WorkerPipeClient {
    pub fn connect(base_name: &str, cancel_flag: Arc<AtomicBool>) -> Result<Self, String> {
        let ev_path = event_pipe_name(base_name);
        let ctl_path = control_pipe_name(base_name);

        let mut last_ev_err = String::new();
        let mut ev_file = None;
        for attempt in 1..=10 {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                use windows_sys::Win32::Storage::FileSystem::{
                    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
                };
                opts.security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION);
            }
            match opts.open(&ev_path) {
                Ok(f) => {
                    ev_file = Some(f);
                    break;
                }
                Err(e) => {
                    last_ev_err = e.to_string();
                    if attempt < 10 {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        let ev_file = ev_file
            .ok_or_else(|| format!("Failed connecting event pipe '{ev_path}': {last_ev_err}"))?;

        let mut last_ctl_err = String::new();
        let mut ctl_file = None;
        for attempt in 1..=10 {
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                use windows_sys::Win32::Storage::FileSystem::{
                    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
                };
                opts.security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION);
            }
            match opts.open(&ctl_path) {
                Ok(f) => {
                    ctl_file = Some(f);
                    break;
                }
                Err(e) => {
                    last_ctl_err = e.to_string();
                    if attempt < 10 {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        let ctl_file = ctl_file
            .ok_or_else(|| format!("Failed connecting control pipe '{ctl_path}': {last_ctl_err}"))?;

        std::thread::spawn(move || {
            let reader = BufReader::new(ctl_file);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(WorkerControl::Cancel) = serde_json::from_str::<WorkerControl>(line.trim())
                {
                    cancel_flag.store(true, Ordering::Relaxed);
                    break;
                }
            }
            // Note: EOF / disconnect does NOT cancel the running build (allows closing Studio safely).
        });

        Ok(Self {
            ev_writer: Arc::new(Mutex::new(Some(ev_file))),
        })
    }

    pub fn send(&self, ev: &BuildEvent) {
        let Ok(line) = serde_json::to_string(ev) else {
            return;
        };
        if let Ok(mut g) = self.ev_writer.lock() {
            if let Some(ref mut f) = *g {
                if f.write_all(format!("{line}\n").as_bytes()).is_err() || f.flush().is_err() {
                    // Studio closed or disconnected; stop writing silently and continue build
                    g.take();
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn launch_elevated_executable(
    exe_path: &Path,
    args_line: &str,
    cwd: &Path,
    hide_window: bool,
) -> Result<(), String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW};

    let verb = to_wide_null("runas");
    let exe = to_wide_null(&strip_win_verbatim_prefix(exe_path));
    let params = to_wide_null(args_line);
    let cwd_w = to_wide_null(&strip_win_verbatim_prefix(cwd));
    let show = if hide_window { SW_HIDE } else { SW_SHOW };

    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            params.as_ptr(),
            cwd_w.as_ptr(),
            show,
        )
    } as isize;

    if res <= 32 {
        return Err(format!("UAC 提权启动失败或被用户取消 (code {res})。"));
    }
    Ok(())
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;

    #[test]
    fn named_pipe_duplex_events_and_cancel_work() {
        let base = format!("windsys-ipc-test-{}-duplex", std::process::id());
        let server = PipeServer::bind(&base).unwrap();
        let cancel_tx = server.cancel_sender();
        let worker_cancel = Arc::new(AtomicBool::new(false));
        let wc_clone = Arc::clone(&worker_cancel);
        let base_c = base.clone();

        let client_thread = std::thread::spawn(move || {
            let client = WorkerPipeClient::connect(&base_c, wc_clone.clone()).unwrap();
            client.send(&BuildEvent::Log {
                stream: "stdout".into(),
                line: "hello-ipc".into(),
            });
            for _ in 0..50 {
                if wc_clone.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            client.send(&BuildEvent::Done {
                code: 0,
                ok: true,
                outputs: Vec::new(),
                error: None,
            });
            wc_clone.load(Ordering::Relaxed)
        });

        let mut received_log = false;
        let mut received_done = false;
        server
            .accept_and_read(|ev| match ev {
                BuildEvent::Log { line, .. } if line == "hello-ipc" => {
                    received_log = true;
                    let _ = cancel_tx.send_cancel();
                }
                BuildEvent::Done { ok, .. } => {
                    received_done = ok;
                }
                _ => {}
            })
            .unwrap();

        let got_cancel = client_thread.join().unwrap();
        assert!(received_log);
        assert!(received_done);
        assert!(got_cancel);
    }

    #[test]
    fn cancel_before_worker_connect_aborts_without_deadlock() {
        let base = format!("windsys-ipc-test-{}-abort", std::process::id());
        let server = PipeServer::bind(&base).unwrap();
        let cancel_tx = server.cancel_sender();

        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            cancel_tx.send_cancel().unwrap()
        });

        let started = Instant::now();
        let res = server.accept_and_read_with_timeout(Duration::from_secs(10), |_| {});
        assert!(res.is_err(), "accept should abort when cancelled before connect");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(trigger.join().unwrap());
    }

    #[test]
    fn connect_times_out_when_worker_never_connects() {
        let base = format!("windsys-ipc-test-{}-timeout", std::process::id());
        let server = PipeServer::bind(&base).unwrap();
        let started = Instant::now();
        let res = server.accept_and_read_with_timeout(Duration::from_millis(250), |_| {});
        assert!(res.is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn first_pipe_instance_rejects_duplicate_bind() {
        let base = format!("windsys-ipc-test-{}-dup", std::process::id());
        let _server = PipeServer::bind(&base).unwrap();
        let dup = PipeServer::bind(&base);
        assert!(dup.is_err(), "FILE_FLAG_FIRST_PIPE_INSTANCE must block duplicate pipe creation");
    }

    #[test]
    fn control_pipe_eof_without_cancel_leaves_cancel_flag_false() {
        let base = format!("windsys-ipc-test-{}-eof", std::process::id());
        let server = PipeServer::bind(&base).unwrap();
        let worker_cancel = Arc::new(AtomicBool::new(false));
        let wc_clone = Arc::clone(&worker_cancel);
        let base_c = base.clone();

        let client_thread = std::thread::spawn(move || {
            let client = WorkerPipeClient::connect(&base_c, wc_clone.clone()).unwrap();
            client.send(&BuildEvent::Done {
                code: 0,
                ok: true,
                outputs: Vec::new(),
                error: None,
            });
            // Keep worker alive briefly after server closes ctl_pipe (EOF)
            std::thread::sleep(Duration::from_millis(120));
            wc_clone.load(Ordering::Relaxed)
        });

        server.accept_and_read(|_| {}).unwrap();

        let cancelled = client_thread.join().unwrap();
        assert!(!cancelled, "EOF on control pipe must NOT cancel the build");
    }
}
