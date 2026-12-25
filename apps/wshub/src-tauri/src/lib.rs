mod sysinfo;

use std::io::Write;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use sysinfo::{
    collect_system_info, read_deploy_message, read_mem_usage, read_windsys_ini, CpuSampler,
    DeployMessage, MemUsage, SystemInfo, WindsysIni,
};
use tauri::{State, WebviewUrl, WebviewWindowBuilder};

const DEPLOY_LOG_PATH: &str = r"C:\Windows\Temp\WSHub_deploy.log";

pub fn is_deploying_mode() -> bool {
    std::env::args().any(|a| {
        a.eq_ignore_ascii_case("deploying")
            || a.eq_ignore_ascii_case("-deploying")
            || a.eq_ignore_ascii_case("--deploying")
    })
}

pub fn resolve_webview_data_dir(is_deploying: bool) -> PathBuf {
    let candidates: Vec<PathBuf> = if is_deploying {
        let win_temp = std::env::var_os("WINDIR")
            .or_else(|| std::env::var_os("SystemRoot"))
            .map(|r| PathBuf::from(r).join("Temp").join("WSHub_WebView2_Deploy"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2_Deploy"));
        let prog_data = std::env::var_os("ProgramData")
            .map(|p| PathBuf::from(p).join("Windsys").join("WSHub_WebView2_Deploy"))
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\Windsys\WSHub_WebView2_Deploy"));
        vec![win_temp, prog_data]
    } else {
        let user_temp = std::env::var_os("TEMP")
            .or_else(|| std::env::var_os("TMP"))
            .map(|p| PathBuf::from(p).join("WSHub_WebView2"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2"));
        vec![user_temp, PathBuf::from(r"C:\Windows\Temp\WSHub_WebView2")]
    };
    for dir in &candidates {
        if std::fs::create_dir_all(dir).is_ok() {
            return dir.clone();
        }
    }
    candidates[0].clone()
}

pub fn deploy_log(msg: &str) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let log_path = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(|r| PathBuf::from(r).join("Temp").join("WSHub_deploy.log"))
        .unwrap_or_else(|| PathBuf::from(DEPLOY_LOG_PATH));
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

#[tauri::command]
fn get_windsys_ini() -> Option<WindsysIni> {
    read_windsys_ini()
}

#[tauri::command]
fn get_deploy_message() -> Option<DeployMessage> {
    read_deploy_message()
}

#[tauri::command]
fn get_cpu_usage(sampler: State<'_, CpuSampler>) -> f64 {
    sampler.sample_percent()
}

#[tauri::command]
fn get_mem_usage() -> MemUsage {
    read_mem_usage()
}

#[tauri::command]
async fn get_system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(collect_system_info)
        .await
        .map_err(|e| format!("Failed collecting system info: {e}"))
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Only http/https URLs are permitted.".into());
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = format!("{trimmed}\0").encode_utf16().collect();
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOW,
        );
    }
    Ok(())
}

pub fn print_cli_info_if_requested() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--version") || a.eq_ignore_ascii_case("-v"))
    {
        println!("WSHub {}", env!("CARGO_PKG_VERSION"));
        return true;
    }
    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--info") || a.eq_ignore_ascii_case("--json"))
    {
        let payload = serde_json::json!({
            "name": "WSHub",
            "version": env!("CARGO_PKG_VERSION"),
            "windsysIni": read_windsys_ini(),
            "systemInfo": collect_system_info()
        });
        println!("{}", payload);
        return true;
    }
    false
}

#[cfg(windows)]
mod native_fallback {
    use super::*;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
        InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, TextOutW,
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
        FW_NORMAL, FW_SEMIBOLD, HDC, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
        GetSystemMetrics, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW, SetTimer,
        ShowWindow, TranslateMessage, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
        WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WM_TIMER, WNDCLASSW,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    const TIMER_ID: usize = 1;
    const HTCAPTION: isize = 2;

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_raw(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    struct FallbackState {
        sampler: CpuSampler,
        start_secs: u64,
        ver_label: String,
        message: String,
        progress: u32,
        elapsed_secs: u64,
        cpu_pct: u32,
        mem_pct: u32,
    }

    thread_local! {
        static STATE: RefCell<Option<FallbackState>> = const { RefCell::new(None) };
    }

    static START_EPOCH: AtomicU64 = AtomicU64::new(0);

    fn format_elapsed(sec: u64) -> String {
        let h = sec / 3600;
        let m = (sec % 3600) / 60;
        let s = sec % 60;
        if h > 0 {
            format!("{h:02}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    unsafe fn make_font(height: i32, weight: i32) -> *mut core::ffi::c_void {
        let face = wide("Microsoft YaHei UI");
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }

    unsafe fn fill_round_card(
        hdc: HDC,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        radius: i32,
        fill_col: COLORREF,
        border_col: COLORREF,
    ) {
        let brush = CreateSolidBrush(fill_col);
        let pen = CreatePen(PS_SOLID, 1, border_col);
        let old_b = SelectObject(hdc, brush);
        let old_p = SelectObject(hdc, pen);
        RoundRect(hdc, left, top, right, bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush);
        DeleteObject(pen);
    }

    unsafe fn draw_text(hdc: HDC, x: i32, y: i32, text: &str, color: COLORREF) {
        SetTextColor(hdc, color);
        let w = wide_raw(text);
        TextOutW(hdc, x, y, w.as_ptr(), w.len() as i32);
    }

    fn refresh_state() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let start = START_EPOCH.load(Ordering::Relaxed);
        let dm = read_deploy_message();
        let mem = read_mem_usage();
        STATE.with(|cell| {
            if let Some(ref mut st) = *cell.borrow_mut() {
                st.elapsed_secs = now.saturating_sub(if start > 0 { start } else { st.start_secs });
                st.cpu_pct = st.sampler.sample_percent().round() as u32;
                st.mem_pct = mem.percent;
                if let Some(d) = dm {
                    let t = if d.hey_wp && !d.wp_message.is_empty() {
                        d.wp_message
                    } else {
                        d.message
                    };
                    if !t.is_empty() {
                        st.message = t;
                    }
                    st.progress = d.progress.min(100);
                }
            }
        });
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CREATE => {
                SetTimer(hwnd, TIMER_ID, 500, None);
                0
            }
            WM_TIMER => {
                refresh_state();
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_ERASEBKGND => 1,
            WM_NCHITTEST => HTCAPTION,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);

                // Right background (#f7fafc)
                let bg_right = CreateSolidBrush(rgb(247, 250, 252));
                FillRect(hdc, &rc, bg_right);
                DeleteObject(bg_right);

                // Left blue sidebar (#2b6cb0, 240px)
                let left_rc = RECT {
                    left: 0,
                    top: 0,
                    right: 240,
                    bottom: rc.bottom,
                };
                let bg_left = CreateSolidBrush(rgb(43, 108, 176));
                FillRect(hdc, &left_rc, bg_left);
                DeleteObject(bg_left);

                SetBkMode(hdc, TRANSPARENT as i32);

                let font_title = make_font(-18, FW_SEMIBOLD as i32);
                let font_msg = make_font(-20, FW_SEMIBOLD as i32);
                let font_sub = make_font(-13, FW_NORMAL as i32);
                let font_val = make_font(-20, FW_SEMIBOLD as i32);
                let old_font = SelectObject(hdc, font_title);

                // Stepper items in left sidebar
                let steps = [
                    ("释放镜像", "已完成", 96, rgb(255, 255, 255)),
                    ("系统部署", "进行中...", 180, rgb(255, 255, 255)),
                    ("进入桌面", "等待中", 264, rgb(191, 219, 254)),
                ];
                for (i, (title, sub, y, col)) in steps.iter().enumerate() {
                    if i < 2 {
                        let line_rc = RECT {
                            left: 55,
                            top: y + 28,
                            right: 57,
                            bottom: y + 74,
                        };
                        let lb = CreateSolidBrush(rgb(147, 197, 253));
                        FillRect(hdc, &line_rc, lb);
                        DeleteObject(lb);
                    }
                    let c_fill = if i == 0 {
                        rgb(34, 197, 94)
                    } else if i == 1 {
                        rgb(255, 255, 255)
                    } else {
                        rgb(59, 130, 246)
                    };
                    fill_round_card(hdc, 42, y - 2, 70, y + 26, 28, c_fill, rgb(219, 234, 254));
                    SelectObject(hdc, font_title);
                    draw_text(hdc, 86, y - 6, title, *col);
                    SelectObject(hdc, font_sub);
                    draw_text(hdc, 86, y + 16, sub, rgb(219, 234, 254));
                }

                // Right panel content
                let (ver_label, message, progress, elapsed, cpu, mem) = STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        (
                            st.ver_label.clone(),
                            st.message.clone(),
                            st.progress,
                            st.elapsed_secs,
                            st.cpu_pct,
                            st.mem_pct,
                        )
                    } else {
                        (
                            "未知".to_string(),
                            "正在准备部署...".to_string(),
                            0,
                            0,
                            0,
                            0,
                        )
                    }
                });

                SelectObject(hdc, font_msg);
                draw_text(hdc, 276, 86, &message, rgb(26, 32, 44));

                // Progress bar track + fill
                let bar_l = 276;
                let bar_t = 132;
                let bar_r = rc.right - 36;
                let bar_b = 144;
                fill_round_card(
                    hdc,
                    bar_l,
                    bar_t,
                    bar_r,
                    bar_b,
                    12,
                    rgb(226, 232, 240),
                    rgb(203, 213, 225),
                );
                let track_w = (bar_r - bar_l).max(1);
                if progress > 0 {
                    let fill_w = (track_w * progress.min(100) as i32) / 100;
                    if fill_w > 0 {
                        fill_round_card(
                            hdc,
                            bar_l,
                            bar_t,
                            bar_l + fill_w.max(12).min(track_w),
                            bar_b,
                            12,
                            rgb(43, 108, 176),
                            rgb(43, 108, 176),
                        );
                    }
                } else {
                    let seg_w = track_w / 3;
                    let phase = ((elapsed * 2) % 3) as i32;
                    let x0 = bar_l + (phase * (track_w - seg_w)) / 2;
                    fill_round_card(
                        hdc,
                        x0,
                        bar_t,
                        x0 + seg_w,
                        bar_b,
                        12,
                        rgb(43, 108, 176),
                        rgb(43, 108, 176),
                    );
                }

                // 2x2 Stat cards
                let card_w = 236;
                let card_h = 84;
                let gap = 16;
                let cards = [
                    (bar_l, 182, "Windsys 版本号", ver_label),
                    (bar_l + card_w + gap, 182, "当前已用时间", format_elapsed(elapsed)),
                    (bar_l, 182 + card_h + gap, "CPU 占用率", format!("{cpu}%")),
                    (bar_l + card_w + gap, 182 + card_h + gap, "内存使用情况", format!("{mem}%")),
                ];
                for (x, y, label, val) in &cards {
                    fill_round_card(
                        hdc,
                        *x,
                        *y,
                        x + card_w,
                        y + card_h,
                        10,
                        rgb(255, 255, 255),
                        rgb(226, 232, 240),
                    );
                    SelectObject(hdc, font_sub);
                    draw_text(hdc, x + 18, y + 16, label, rgb(100, 116, 139));
                    SelectObject(hdc, font_val);
                    draw_text(hdc, x + 18, y + 40, val, rgb(15, 23, 42));
                }

                SelectObject(hdc, old_font);
                DeleteObject(font_title);
                DeleteObject(font_msg);
                DeleteObject(font_sub);
                DeleteObject(font_val);
                EndPaint(hwnd, &ps);
                0
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER_ID);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run_native_deploy_fallback() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        START_EPOCH.store(now, Ordering::Relaxed);
        let ver_label = read_windsys_ini()
            .map(|ini| {
                let c = if ini.code.is_empty() { "未知" } else { &ini.code };
                let v = if ini.ver.is_empty() { "未知" } else { &ini.ver };
                format!("{c} ({v})")
            })
            .unwrap_or_else(|| "未知".to_string());
        STATE.with(|cell| {
            *cell.borrow_mut() = Some(FallbackState {
                sampler: CpuSampler::new(),
                start_secs: now,
                ver_label,
                message: "正在准备部署...".to_string(),
                progress: 0,
                elapsed_secs: 0,
                cpu_pct: 0,
                mem_pct: read_mem_usage().percent,
            });
        });
        refresh_state();

        unsafe {
            let class_name = wide("WSHubNativeDeployFallback");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: null_mut() as HINSTANCE,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let win_w = 800;
            let win_h = 400;
            let sx = GetSystemMetrics(SM_CXSCREEN);
            let sy = GetSystemMetrics(SM_CYSCREEN);
            let x = ((sx - win_w) / 2).max(0);
            let y = ((sy - win_h) / 2).max(0);
            let title = wide("WSHub");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                win_w,
                win_h,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                deploy_log("Native Win32 deploy fallback window creation failed.");
                return;
            }
            ShowWindow(hwnd, SW_SHOW);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let is_deploying = is_deploying_mode();
    let udf_dir = resolve_webview_data_dir(is_deploying);

    if is_deploying {
        deploy_log(&format!(
            "Starting WSHub v{} in -deploying mode (udf={})",
            env!("CARGO_PKG_VERSION"),
            udf_dir.display()
        ));
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            deploy_log(&format!("PANIC: {info}"));
            prev_hook(info);
        }));
    }

    let udf_for_setup = udf_dir.clone();
    let builder_res = tauri::Builder::default()
        .manage(CpuSampler::new())
        .invoke_handler(tauri::generate_handler![
            get_windsys_ini,
            get_deploy_message,
            get_cpu_usage,
            get_mem_usage,
            get_system_info,
            open_url
        ])
        .setup(move |app| {
            let (url, title, w, h) = if is_deploying {
                ("index.html#/deploying", "WSHub", 800.0, 400.0)
            } else {
                ("index.html", "关于系统", 900.0, 500.0)
            };

            let mut wb = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(url.into()))
                .title(title)
                .inner_size(w, h)
                .decorations(false)
                .resizable(false)
                .maximizable(false)
                .center()
                .visible(true)
                .data_directory(udf_for_setup.clone());

            if is_deploying {
                wb = wb
                    .additional_browser_args("--no-sandbox --disable-gpu")
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(true);
            }

            let win = wb.build().map_err(|e| {
                if is_deploying {
                    deploy_log(&format!("WebviewWindowBuilder::build failed: {e}"));
                }
                e
            })?;

            if is_deploying {
                deploy_log("WebView2 deploying window built successfully.");
                let win_top = win.clone();
                std::thread::spawn(move || {
                    for delay_ms in [300u64, 1000] {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                        if win_top.is_visible().is_err() {
                            return;
                        }
                        let _ = win_top.set_always_on_top(true);
                    }
                    loop {
                        std::thread::sleep(Duration::from_millis(1500));
                        if win_top.is_visible().is_err() {
                            return;
                        }
                        let _ = win_top.set_always_on_top(true);
                    }
                });
            }

            Ok(())
        })
        .build(tauri::generate_context!());

    match builder_res {
        Ok(app) => {
            app.run(|_, _| {});
        }
        Err(e) => {
            if is_deploying {
                deploy_log(&format!(
                    "Tauri/WebView2 initialization failed: {e}; starting native Win32 deploy fallback."
                ));
                #[cfg(windows)]
                native_fallback::run_native_deploy_fallback();
            } else {
                eprintln!("error while running WSHub: {e}");
            }
        }
    }
}
