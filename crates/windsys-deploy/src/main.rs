#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod policy;

#[cfg(windows)]
mod win {
    use crate::policy::{SystemSnapshot, WatcherAction, WatcherConfig, WatcherState};
    use std::ffi::c_void;
    use std::fs::{create_dir_all, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, FALSE, HANDLE, LUID, SYSTEMTIME, TRUE,
    };
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegFlushKey, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, HKEY,
        HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_READ, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
        REG_NOTIFY_CHANGE_LAST_SET, REG_SZ,
    };
    use windows_sys::Win32::System::Shutdown::{
        ExitWindowsEx, InitiateSystemShutdownExW, EWX_FORCE, EWX_REBOOT,
        SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OPERATINGSYSTEM, SHTDN_REASON_MINOR_RECONFIG,
    };
    use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateProcessW, GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess,
        OpenProcess, OpenProcessToken, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
        DETACHED_PROCESS, INFINITE, PROCESS_INFORMATION, PROCESS_TERMINATE, STARTUPINFOW,
    };

    const ERROR_SUCCESS: u32 = 0;
    const SE_SHUTDOWN_PRIV_NAME: &str = "SeShutdownPrivilege";
    const POLL_WAIT_MS: u32 = 2_500;
    const MAX_REBOOT_ATTEMPTS: u32 = 3;

    #[repr(C)]
    struct RtlOsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_slice_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn resolve_log_path() -> PathBuf {
        if let Some(custom) = std::env::var_os("WINDSYS_TAKEOVER_LOG") {
            let p = PathBuf::from(custom);
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
        std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .map(|r| PathBuf::from(r).join("Temp").join("WindsysTakeover.log"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp\WindsysTakeover.log"))
    }

    pub fn log_line(msg: &str) {
        let path = resolve_log_path();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = create_dir_all(parent);
            }
        }
        let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut st) };
        let line = format!(
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}\r\n",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, msg
        );
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    pub fn get_os_version() -> String {
        let ntdll = to_wide_null("ntdll.dll");
        unsafe {
            let hmod = GetModuleHandleW(ntdll.as_ptr());
            if !hmod.is_null() {
                if let Some(proc_ptr) = GetProcAddress(hmod, b"RtlGetVersion\0".as_ptr()) {
                    let rtl_get_version: unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32 =
                        std::mem::transmute_copy(&proc_ptr);
                    let mut info: RtlOsVersionInfoW = std::mem::zeroed();
                    info.dw_os_version_info_size = std::mem::size_of::<RtlOsVersionInfoW>() as u32;
                    if rtl_get_version(&mut info) == 0 {
                        return format!(
                            "{}.{}.{}",
                            info.dw_major_version, info.dw_minor_version, info.dw_build_number
                        );
                    }
                }
            }
        }
        "unknown".into()
    }

    fn read_hklm_reg_sz(subkey: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide_null(subkey);
        let val_w = to_wide_null(value_name);
        unsafe {
            let mut hkey: HKEY = null_mut();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut hkey,
            ) != ERROR_SUCCESS
            {
                return None;
            }
            let mut reg_type = 0u32;
            let mut buf_bytes = 0u32;
            let rc = RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                null(),
                &mut reg_type,
                null_mut(),
                &mut buf_bytes,
            );
            if rc != ERROR_SUCCESS
                || buf_bytes == 0
                || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
            {
                RegCloseKey(hkey);
                return if rc == ERROR_SUCCESS && buf_bytes == 0 {
                    Some(String::new())
                } else {
                    None
                };
            }
            let mut buf = vec![0u16; (buf_bytes as usize + 1) / 2];
            let rc2 = RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                null(),
                &mut reg_type,
                buf.as_mut_ptr().cast(),
                &mut buf_bytes,
            );
            RegCloseKey(hkey);
            if rc2 != ERROR_SUCCESS {
                return None;
            }
            Some(wide_slice_to_string(&buf))
        }
    }

    fn read_hklm_reg_dword(subkey: &str, value_name: &str) -> Option<u32> {
        let sub_w = to_wide_null(subkey);
        let val_w = to_wide_null(value_name);
        unsafe {
            let mut hkey: HKEY = null_mut();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut hkey,
            ) != ERROR_SUCCESS
            {
                return None;
            }
            let mut reg_type = 0u32;
            let mut val = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let rc = RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                null(),
                &mut reg_type,
                (&mut val as *mut u32).cast(),
                &mut size,
            );
            RegCloseKey(hkey);
            if rc == ERROR_SUCCESS && reg_type == REG_DWORD {
                Some(val)
            } else {
                None
            }
        }
    }

    fn list_running_processes() -> Vec<(u32, String)> {
        let mut procs = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return procs;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let name = wide_slice_to_string(&entry.szExeFile).to_ascii_lowercase();
                    procs.push((entry.th32ProcessID, name));
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        procs
    }

    pub fn collect_system_snapshot() -> SystemSnapshot {
        let running_processes = list_running_processes()
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        SystemSnapshot {
            os_version: get_os_version(),
            system_setup_in_progress: read_hklm_reg_dword(
                r"SYSTEM\Setup",
                "SystemSetupInProgress",
            ),
            audit_boot: read_hklm_reg_dword(r"SYSTEM\Setup", "AuditBoot"),
            setup_shutdown_required: read_hklm_reg_dword(
                r"SYSTEM\Setup",
                "SetupShutdownRequired",
            ),
            child_setup_complete: read_hklm_reg_dword(
                r"SYSTEM\Setup\Status\ChildCompletion",
                "setup.exe",
            ),
            image_state: read_hklm_reg_sz(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Setup\State",
                "ImageState",
            )
            .unwrap_or_default(),
            cmd_line: read_hklm_reg_sz(r"SYSTEM\Setup", "CmdLine").unwrap_or_default(),
            running_processes,
        }
    }

    fn terminate_processes_by_name(target_lower: &str) -> usize {
        let self_pid = unsafe { GetCurrentProcessId() };
        let mut killed = 0usize;
        for (pid, name) in list_running_processes() {
            if pid == 0 || pid == self_pid || !name.eq_ignore_ascii_case(target_lower) {
                continue;
            }
            unsafe {
                let hproc = OpenProcess(PROCESS_TERMINATE, FALSE, pid);
                if !hproc.is_null() {
                    if TerminateProcess(hproc, 0) != 0 {
                        killed += 1;
                        log_line(&format!("Terminated hung {name} (PID {pid})."));
                    } else {
                        log_line(&format!(
                            "WARN: TerminateProcess failed for {name} (PID {pid}), GLE={}.",
                            GetLastError()
                        ));
                    }
                    CloseHandle(hproc);
                } else {
                    log_line(&format!(
                        "WARN: OpenProcess(PROCESS_TERMINATE) failed for {name} (PID {pid}), GLE={}.",
                        GetLastError()
                    ));
                }
            }
        }
        killed
    }

    fn enable_shutdown_privilege() -> Result<(), String> {
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            ) == 0
            {
                return Err(format!("OpenProcessToken failed GLE={}", GetLastError()));
            }
            let priv_w = to_wide_null(SE_SHUTDOWN_PRIV_NAME);
            let mut luid = LUID {
                LowPart: 0,
                HighPart: 0,
            };
            if LookupPrivilegeValueW(null(), priv_w.as_ptr(), &mut luid) == 0 {
                let err = GetLastError();
                CloseHandle(token);
                return Err(format!("LookupPrivilegeValueW failed GLE={err}"));
            }
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let ok = AdjustTokenPrivileges(token, FALSE, &tp, 0, null_mut(), null_mut());
            let err = GetLastError();
            CloseHandle(token);
            if ok == 0 || err != ERROR_SUCCESS {
                return Err(format!("AdjustTokenPrivileges failed ok={ok} GLE={err}"));
            }
        }
        Ok(())
    }

    fn trigger_clean_reboot() -> bool {
        unsafe {
            let rc_flush = RegFlushKey(HKEY_LOCAL_MACHINE);
            log_line(&format!("RegFlushKey(HKLM) returned {rc_flush}."));
        }

        if let Err(e) = enable_shutdown_privilege() {
            log_line(&format!("WARN: enable_shutdown_privilege: {e}"));
        }

        let reason = SHTDN_REASON_MAJOR_OPERATINGSYSTEM
            | SHTDN_REASON_MINOR_RECONFIG
            | SHTDN_REASON_FLAG_PLANNED;

        unsafe {
            if InitiateSystemShutdownExW(null(), null(), 0, TRUE, TRUE, reason) != 0 {
                log_line("InitiateSystemShutdownExW succeeded.");
                return true;
            }
            log_line(&format!(
                "WARN: InitiateSystemShutdownExW failed GLE={}; trying ExitWindowsEx.",
                GetLastError()
            ));

            if ExitWindowsEx(EWX_REBOOT | EWX_FORCE, reason) != 0 {
                log_line("ExitWindowsEx(EWX_REBOOT|EWX_FORCE) succeeded.");
                return true;
            }
            log_line(&format!(
                "WARN: ExitWindowsEx failed GLE={}; trying hidden shutdown.exe.",
                GetLastError()
            ));
        }

        let sys_root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let shutdown_exe = sys_root.join("System32").join("shutdown.exe");
        let cmd_line = format!("\"{}\" /r /f /t 0", shutdown_exe.display());
        match spawn_process(&cmd_line, CREATE_NO_WINDOW) {
            Ok((hproc, hthread)) => {
                unsafe {
                    CloseHandle(hthread);
                    CloseHandle(hproc);
                }
                log_line("Spawned fallback shutdown.exe /r /f /t 0.");
                true
            }
            Err(e) => {
                log_line(&format!("ERROR: shutdown.exe fallback failed: {e}"));
                false
            }
        }
    }

    fn spawn_process(cmd_line: &str, creation_flags: u32) -> Result<(HANDLE, HANDLE), String> {
        let mut cmd_w = to_wide_null(cmd_line);
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let ok = CreateProcessW(
                null(),
                cmd_w.as_mut_ptr(),
                null(),
                null(),
                FALSE,
                creation_flags,
                null() as *const c_void,
                null(),
                &si,
                &mut pi,
            );
            if ok == 0 {
                return Err(format!("CreateProcessW failed GLE={}", GetLastError()));
            }
            Ok((pi.hProcess, pi.hThread))
        }
    }

    pub fn spawn_detached_watcher() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
        let cmd = format!("\"{}\" --watch-cmdline", exe.display());
        let (hproc, hthread) = spawn_process(&cmd, CREATE_NO_WINDOW | DETACHED_PROCESS)?;
        unsafe {
            CloseHandle(hthread);
            CloseHandle(hproc);
        }
        Ok(())
    }

    pub fn run_wtdr_sync(wtdr_path: &std::path::Path) -> Result<u32, String> {
        let cmd = format!("\"{}\" -Deploy", wtdr_path.display());
        let (hproc, hthread) = spawn_process(&cmd, 0)?;
        unsafe {
            CloseHandle(hthread);
            WaitForSingleObject(hproc, INFINITE);
            let mut code = 0u32;
            let got = GetExitCodeProcess(hproc, &mut code);
            CloseHandle(hproc);
            if got == 0 {
                return Err(format!("GetExitCodeProcess failed GLE={}", GetLastError()));
            }
            Ok(code)
        }
    }

    fn wait_event_or_sleep(hevent: HANDLE, ms: u32) {
        if !hevent.is_null() {
            unsafe {
                WaitForSingleObject(hevent, ms);
            }
        } else {
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        }
    }

    pub fn run_watcher_loop() -> i32 {
        let os_ver = get_os_version();
        log_line(&format!(
            "CmdLine watcher started (v{}, OS={os_ver}).",
            env!("CARGO_PKG_VERSION")
        ));

        let cfg = WatcherConfig::default();
        let mut state = WatcherState::default();
        let start_tick = unsafe { GetTickCount64() };

        // Fast-exit check before waiting or holding registry notification handles.
        let initial = collect_system_snapshot();
        if let WatcherAction::Stop(reason) = state.evaluate_tick(&initial, 0, &cfg) {
            log_line(&reason);
            return 0;
        }

        let setup_key_w = to_wide_null(r"SYSTEM\Setup");
        let mut hkey: HKEY = null_mut();
        let hevent: HANDLE = unsafe { CreateEventW(null(), FALSE, FALSE, null()) };
        unsafe {
            let rc = RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                setup_key_w.as_ptr(),
                0,
                KEY_READ | KEY_NOTIFY | KEY_WOW64_64KEY,
                &mut hkey,
            );
            if rc != ERROR_SUCCESS {
                hkey = null_mut();
                log_line(&format!(
                    "WARN: RegOpenKeyExW(SYSTEM\\Setup, KEY_NOTIFY) returned {rc}; using polling fallback."
                ));
            }
        }

        let exit_code = loop {
            if !hkey.is_null() && !hevent.is_null() {
                unsafe {
                    let _ = RegNotifyChangeKeyValue(
                        hkey,
                        FALSE,
                        REG_NOTIFY_CHANGE_LAST_SET,
                        hevent,
                        TRUE,
                    );
                }
            }

            let now_ms = unsafe { GetTickCount64() }.saturating_sub(start_tick);
            let snap = collect_system_snapshot();
            match state.evaluate_tick(&snap, now_ms, &cfg) {
                WatcherAction::Stop(reason) => {
                    log_line(&reason);
                    break 0;
                }
                WatcherAction::Wait(opt_msg) => {
                    if let Some(m) = opt_msg {
                        log_line(&m);
                    }
                    wait_event_or_sleep(hevent, POLL_WAIT_MS);
                }
                WatcherAction::TerminateHungWtdr(reason) => {
                    log_line(&reason);
                    let killed = terminate_processes_by_name("wtdr.exe");
                    if killed == 0 {
                        log_line("INFO: No active WTDR.exe process found during handoff.");
                    }
                    wait_event_or_sleep(hevent, POLL_WAIT_MS);
                }
                WatcherAction::TriggerReboot(reason) => {
                    // Re-check once right before initiating reboot to prevent races.
                    let recheck = collect_system_snapshot();
                    if let Some(stop_reason) = recheck.setup_completed_or_oobe_active() {
                        log_line(&format!(
                            "Aborting fallback reboot: {stop_reason}."
                        ));
                        break 0;
                    }
                    if !recheck.cmdline_targets_windeploy()
                        || recheck.has_process("wtdr.pack.exe")
                        || recheck.has_process("tis.exe")
                    {
                        log_line("Aborting fallback reboot: state changed back to active.");
                        wait_event_or_sleep(hevent, POLL_WAIT_MS);
                        continue;
                    }

                    log_line(&reason);
                    let mut ok = false;
                    for attempt in 1..=MAX_REBOOT_ATTEMPTS {
                        log_line(&format!(
                            "Reboot attempt {attempt}/{MAX_REBOOT_ATTEMPTS}..."
                        ));
                        if trigger_clean_reboot() {
                            ok = true;
                            break;
                        }
                        if attempt < MAX_REBOOT_ATTEMPTS {
                            std::thread::sleep(std::time::Duration::from_secs(5));
                        }
                    }
                    break if ok { 0 } else { 1 };
                }
            }
        };

        unsafe {
            if !hkey.is_null() {
                RegCloseKey(hkey);
            }
            if !hevent.is_null() {
                CloseHandle(hevent);
            }
        }
        exit_code
    }

    fn json_escape(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out
    }

    pub fn format_check_json() -> String {
        let snap = collect_system_snapshot();
        let stop_reason = snap.setup_completed_or_oobe_active();
        let should_stop = stop_reason.is_some();
        let opt_u32 = |v: Option<u32>| -> String {
            v.map(|n| n.to_string()).unwrap_or_else(|| "null".into())
        };
        let reason_json = stop_reason
            .map(|r| format!("\"{}\"", json_escape(r)))
            .unwrap_or_else(|| "null".into());
        format!(
            "{{\"name\":\"WindsysTakeover\",\"version\":\"{}\",\"osVersion\":\"{}\",\"shouldStop\":{should_stop},\"stopReason\":{reason_json},\"systemSetupInProgress\":{},\"auditBoot\":{},\"setupShutdownRequired\":{},\"childSetupComplete\":{},\"imageState\":\"{}\",\"cmdLine\":\"{}\",\"targetsWindeploy\":{}}}",
            json_escape(env!("CARGO_PKG_VERSION")),
            json_escape(&snap.os_version),
            opt_u32(snap.system_setup_in_progress),
            opt_u32(snap.audit_boot),
            opt_u32(snap.setup_shutdown_required),
            opt_u32(snap.child_setup_complete),
            json_escape(&snap.image_state),
            json_escape(&snap.cmd_line),
            snap.cmdline_targets_windeploy(),
        )
    }
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--version") || a.eq_ignore_ascii_case("-v"))
    {
        let _ = std::io::Write::write_all(
            &mut std::io::stdout(),
            format!("WindsysTakeover {}\r\n", env!("CARGO_PKG_VERSION")).as_bytes(),
        );
        std::process::exit(0);
    }

    if args.iter().any(|a| a.eq_ignore_ascii_case("--check")) {
        let json = win::format_check_json();
        let _ = std::io::Write::write_all(&mut std::io::stdout(), format!("{json}\r\n").as_bytes());
        std::process::exit(0);
    }

    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--watch-cmdline"))
    {
        std::process::exit(win::run_watcher_loop());
    }

    let os_ver = win::get_os_version();
    win::log_line(&format!(
        "WindsysTakeover v{} started (OS={os_ver}).",
        env!("CARGO_PKG_VERSION")
    ));

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let wtdr_path = exe_dir.join("WTDR.exe");
    if !wtdr_path.is_file() {
        win::log_line(&format!(
            "ERROR: WTDR.exe not found at {}",
            wtdr_path.display()
        ));
        std::process::exit(1);
    }

    if let Err(e) = win::spawn_detached_watcher() {
        win::log_line(&format!("WARN: Failed spawning CmdLine watcher: {e}"));
    }

    win::log_line(&format!("Launching {} -Deploy...", wtdr_path.display()));
    match win::run_wtdr_sync(&wtdr_path) {
        Ok(code) => {
            win::log_line(&format!("WTDR.exe -Deploy exited with code {code}."));
            std::process::exit(code as i32);
        }
        Err(e) => {
            win::log_line(&format!("ERROR: Failed running WTDR.exe -Deploy: {e}"));
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WindsysTakeover is Windows-only.");
    std::process::exit(1);
}

#[cfg(all(test, windows))]
mod tests {
    use super::win;
    use std::fs;

    #[test]
    fn live_host_snapshot_and_watcher_exit_safely() {
        let snap = win::collect_system_snapshot();
        assert!(!snap.os_version.is_empty());
        assert_ne!(snap.os_version, "unknown");
        assert!(
            snap.setup_completed_or_oobe_active().is_some(),
            "expected booted OS to report setup completed or OOBE/desktop active: {snap:?}"
        );

        let log_path = std::env::temp_dir().join(format!(
            "windsys_takeover_unit_{}.log",
            std::process::id()
        ));
        let _ = fs::remove_file(&log_path);
        std::env::set_var("WINDSYS_TAKEOVER_LOG", &log_path);
        let code = win::run_watcher_loop();
        let text = fs::read_to_string(&log_path).unwrap_or_default();
        let _ = fs::remove_file(&log_path);
        std::env::remove_var("WINDSYS_TAKEOVER_LOG");

        assert_eq!(code, 0);
        assert!(text.contains("CmdLine watcher started ("), "log: {text}");
        assert!(text.contains("stopping watcher safely."), "log: {text}");
    }
}
