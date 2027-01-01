use super::sysinfo::{collect_system_info, read_windsys_ini, SystemInfo, WindsysIni};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, FreeLibrary, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetDC, GetDeviceCaps, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HFONT, LOGPIXELSX, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, IsDialogMessageW, LoadCursorW, PostQuitMessage, RegisterClassW, SendMessageW,
    ShowWindow, TranslateMessage, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_COMMAND,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const WEBVIEW2_DOWNLOAD_URL: &str = "https://developer.microsoft.com/en-us/microsoft-edge/webview2";
const LOGICAL_W: i32 = 720;
const LOGICAL_H: i32 = 500;
const ID_BTN_DOWNLOAD: usize = 101;
const ID_BTN_CLOSE: usize = 102;
const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;
const VK_ESCAPE: usize = 0x1B;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

struct AboutState {
    scale: f32,
    ini: Option<WindsysIni>,
    info: SystemInfo,
    font_title: HFONT,
    font_body: HFONT,
    font_label: HFONT,
    font_value: HFONT,
    font_banner: HFONT,
}

thread_local! {
    static ABOUT_STATE: RefCell<Option<AboutState>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn scaled(px: i32, scale: f32) -> i32 {
    ((px as f32) * scale).round() as i32
}

fn enable_per_monitor_dpi_v2() {
    unsafe {
        let user32 = wide("user32.dll");
        let hmod = LoadLibraryExW(user32.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return;
        }
        if let Some(proc_ptr) = GetProcAddress(hmod, c"SetProcessDpiAwarenessContext".as_ptr().cast()) {
            let f: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute_copy(&proc_ptr);
            let _ = f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let _ = FreeLibrary(hmod);
    }
}

unsafe fn query_primary_dpi_scale() -> f32 {
    let hdc = GetDC(null_mut());
    if hdc.is_null() {
        return 1.0;
    }
    let dpi = GetDeviceCaps(hdc, LOGPIXELSX as i32);
    ReleaseDC(null_mut(), hdc);
    if dpi > 0 {
        (dpi as f32) / 96.0
    } else {
        1.0
    }
}

unsafe fn make_font(px: i32, weight: i32, scale: f32) -> HFONT {
    let face = wide("Microsoft YaHei UI");
    CreateFontW(
        -scaled(px, scale),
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

unsafe fn draw_round_box(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    rc: RECT,
    radius: i32,
    fill: COLORREF,
    border: COLORREF,
) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush);
    DeleteObject(pen);
}

unsafe fn draw_text_rect(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    text: &str,
    mut rc: RECT,
    font: HFONT,
    color: COLORREF,
    flags: u32,
) {
    let w = wide(text);
    let old_f = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT as i32);
    DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rc, flags | DT_NOPREFIX);
    SelectObject(hdc, old_f);
}

fn build_info_rows(ini: Option<&WindsysIni>, info: &SystemInfo) -> Vec<(String, String)> {
    let os_ver = format!(
        "{} {} {} ({}.{}) {}",
        info.ver.distro.trim(),
        info.ver.sku.trim(),
        info.ver.ver_code.trim(),
        info.ver.release.trim(),
        info.ver.ubr,
        info.ver.arch.trim()
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");

    let mem_gb = (info.os.mem_bytes as f64) / 1_073_741_824.0;
    let graphics = info
        .os
        .graphics
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("未检测到")
        .to_string();
    let boot = if info.os.uefi { "UEFI" } else { "Legacy BIOS" };
    let host_user = format!("{} / {}", info.os.host_name, info.os.user_name);

    let mut rows = vec![
        ("操作系统".into(), os_ver),
        ("激活状态".into(), info.os.active.clone()),
        ("处理器".into(), info.os.cpu.clone()),
        ("物理内存".into(), format!("{mem_gb:.1} GB")),
        ("图形适配器".into(), graphics),
        ("主机 / 用户".into(), host_user),
        ("引导模式".into(), boot.into()),
    ];
    if let Some(w) = ini {
        let tag = [w.code.as_str(), w.ver.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        rows.insert(
            0,
            (
                "Windsys 版本".into(),
                if w.build_time.is_empty() {
                    tag
                } else {
                    format!("{tag} ({})", w.build_time)
                },
            ),
        );
    }
    rows
}

unsafe fn paint_about(hwnd: HWND, st: &AboutState) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);

    let s = st.scale;
    let bg = CreateSolidBrush(rgb(245, 247, 250));
    FillRect(hdc, &client, bg);
    DeleteObject(bg);

    let pad = scaled(24, s);
    let content_r = client.right - pad;

    // Header title
    draw_text_rect(
        hdc,
        "关于系统 · Windsys For You",
        RECT {
            left: pad,
            top: scaled(18, s),
            right: content_r,
            bottom: scaled(48, s),
        },
        st.font_title,
        rgb(15, 23, 42),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
    );

    // Subtle WebView2 fallback notice banner
    let banner_rc = RECT {
        left: pad,
        top: scaled(56, s),
        right: content_r,
        bottom: scaled(108, s),
    };
    draw_round_box(hdc, banner_rc, scaled(8, s), rgb(239, 246, 255), rgb(191, 219, 254));
    draw_text_rect(
        hdc,
        "当前系统未安装 Microsoft Edge WebView2 Runtime，已自动降级为原生系统信息视图。\n仅影响此关于窗口的视觉外观，系统部署界面与全部功能均正常运行。",
        RECT {
            left: banner_rc.left + scaled(14, s),
            top: banner_rc.top + scaled(8, s),
            right: banner_rc.right - scaled(14, s),
            bottom: banner_rc.bottom - scaled(6, s),
        },
        st.font_banner,
        rgb(30, 64, 175),
        DT_LEFT | DT_WORDBREAK,
    );

    // System details card
    let card_rc = RECT {
        left: pad,
        top: scaled(124, s),
        right: content_r,
        bottom: scaled(404, s),
    };
    draw_round_box(hdc, card_rc, scaled(10, s), rgb(255, 255, 255), rgb(226, 232, 240));

    let rows = build_info_rows(st.ini.as_ref(), &st.info);
    let row_h = scaled(32, s);
    let mut y = card_rc.top + scaled(12, s);
    let divider_pen = CreatePen(PS_SOLID, 1, rgb(241, 245, 249));
    let old_pen = SelectObject(hdc, divider_pen);

    for (idx, (label, val)) in rows.iter().enumerate() {
        draw_text_rect(
            hdc,
            label,
            RECT {
                left: card_rc.left + scaled(18, s),
                top: y,
                right: card_rc.left + scaled(142, s),
                bottom: y + row_h,
            },
            st.font_label,
            rgb(100, 116, 139),
            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        );
        draw_text_rect(
            hdc,
            val,
            RECT {
                left: card_rc.left + scaled(150, s),
                top: y,
                right: card_rc.right - scaled(18, s),
                bottom: y + row_h,
            },
            st.font_value,
            rgb(15, 23, 42),
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
        if idx + 1 < rows.len() {
            windows_sys::Win32::Graphics::Gdi::MoveToEx(
                hdc,
                card_rc.left + scaled(16, s),
                y + row_h,
                null_mut(),
            );
            windows_sys::Win32::Graphics::Gdi::LineTo(
                hdc,
                card_rc.right - scaled(16, s),
                y + row_h,
            );
        }
        y += row_h;
    }

    SelectObject(hdc, old_pen);
    DeleteObject(divider_pen);

    let _ = st.font_body;
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ABOUT_STATE.with(|cell| {
                if let Some(ref st) = *cell.borrow() {
                    paint_about(hwnd, st);
                }
            });
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if id == ID_BTN_DOWNLOAD {
                let verb = wide("open");
                let target = wide(WEBVIEW2_DOWNLOAD_URL);
                ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOW);
                return 0;
            }
            if id == ID_BTN_CLOSE {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_native_about_ui() {
    enable_per_monitor_dpi_v2();
    let ini = read_windsys_ini();
    let info = collect_system_info();

    unsafe {
        let scale = query_primary_dpi_scale();
        let font_title = make_font(18, FW_BOLD as i32, scale);
        let font_body = make_font(13, FW_NORMAL as i32, scale);
        let font_label = make_font(12, FW_NORMAL as i32, scale);
        let font_value = make_font(12, FW_SEMIBOLD as i32, scale);
        let font_banner = make_font(12, FW_NORMAL as i32, scale);

        ABOUT_STATE.with(|cell| {
            *cell.borrow_mut() = Some(AboutState {
                scale,
                ini,
                info,
                font_title,
                font_body,
                font_label,
                font_value,
                font_banner,
            });
        });

        let class_name = wide("WSHubNativeAboutClass");
        let title = wide("关于系统 · Windsys For You");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            lpszClassName: class_name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hInstance: null_mut() as HINSTANCE,
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let win_w = scaled(LOGICAL_W, scale);
        let win_h = scaled(LOGICAL_H, scale);
        let scr_w = GetSystemMetrics(SM_CXSCREEN);
        let scr_h = GetSystemMetrics(SM_CYSCREEN);
        let x = ((scr_w - win_w) / 2).max(0);
        let y = ((scr_h - win_h) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            x,
            y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );

        if !hwnd.is_null() {
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);
            let pad = scaled(24, scale);
            let btn_h = scaled(34, scale);
            let btn_y = client.bottom - pad - btn_h;
            let btn_close_w = scaled(96, scale);
            let btn_dl_w = scaled(176, scale);
            let gap = scaled(10, scale);

            let btn_class = wide("BUTTON");
            let dl_text = wide("下载 WebView2 运行时");
            let close_text = wide("关闭");

            let btn_dl = CreateWindowExW(
                0,
                btn_class.as_ptr(),
                dl_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
                client.right - pad - btn_close_w - gap - btn_dl_w,
                btn_y,
                btn_dl_w,
                btn_h,
                hwnd,
                ID_BTN_DOWNLOAD as _,
                null_mut(),
                null(),
            );
            let btn_close = CreateWindowExW(
                0,
                btn_class.as_ptr(),
                close_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON,
                client.right - pad - btn_close_w,
                btn_y,
                btn_close_w,
                btn_h,
                hwnd,
                ID_BTN_CLOSE as _,
                null_mut(),
                null(),
            );
            if !btn_dl.is_null() {
                SendMessageW(btn_dl, WM_SETFONT, font_body as usize, 1);
            }
            if !btn_close.is_null() {
                SendMessageW(btn_close, WM_SETFONT, font_body as usize, 1);
            }

            ShowWindow(hwnd, SW_SHOW);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if IsDialogMessageW(hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        ABOUT_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().take() {
                for f in [
                    st.font_title,
                    st.font_body,
                    st.font_label,
                    st.font_value,
                    st.font_banner,
                ] {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
            }
        });
    }
}
