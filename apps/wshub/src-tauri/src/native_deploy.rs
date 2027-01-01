use super::deploy_log;
use super::sysinfo::{
    read_deploy_message, read_mem_usage, read_oobe_black_theme, read_windsys_ini, CpuSampler,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    COLORREF, FreeLibrary, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC, GetDeviceCaps,
    InvalidateRect, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor, TextOutW,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
    FW_NORMAL, FW_SEMIBOLD, HDC, LOGPIXELSX, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, HWND_TOPMOST, IDC_ARROW, MSG, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WM_CLOSE,
    WM_CREATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const LOGICAL_W: i32 = 800;
const LOGICAL_H: i32 = 400;

const TIMER_ANIM: usize = 1;
const TIMER_POLL: usize = 2;
const TIMER_TOPMOST: usize = 3;
const HTCAPTION: isize = 2;
const WM_DPICHANGED: u32 = 0x02E0;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_raw(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn rgb_ref(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn should_show_long_deploy_warning(elapsed_secs: u64) -> bool {
    elapsed_secs >= 1800
}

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

// ============================================================================
// Dynamic GDI+ Flat API bindings (zero link dependency on MSVC or MinGW)
// ============================================================================

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

type GpStatus = i32;
type GpPtr = *mut c_void;

const SMOOTHING_MODE_ANTI_ALIAS: i32 = 4;
const TEXT_RENDERING_CLEARTYPE_GRID_FIT: i32 = 5;
const MATRIX_ORDER_PREPEND: i32 = 0;
const UNIT_PIXEL: i32 = 2;
const FONT_STYLE_REGULAR: i32 = 0;
const FONT_STYLE_BOLD: i32 = 1;
const LINE_CAP_ROUND: i32 = 2;
const LINE_JOIN_ROUND: i32 = 2;
const STRING_FORMAT_FLAGS_NO_WRAP: i32 = 0x00001000;
const STRING_TRIMMING_ELLIPSIS_CHARACTER: i32 = 3;
const STRING_ALIGNMENT_NEAR: i32 = 0;
const STRING_ALIGNMENT_CENTER: i32 = 1;
const COMBINE_MODE_REPLACE: i32 = 0;

struct GdiPlusApi {
    module: HMODULE,
    token: usize,
    shutdown: unsafe extern "system" fn(usize),
    create_from_hdc: unsafe extern "system" fn(HDC, *mut GpPtr) -> GpStatus,
    delete_graphics: unsafe extern "system" fn(GpPtr) -> GpStatus,
    set_smoothing_mode: unsafe extern "system" fn(GpPtr, i32) -> GpStatus,
    set_text_rendering_hint: unsafe extern "system" fn(GpPtr, i32) -> GpStatus,
    scale_world_transform: unsafe extern "system" fn(GpPtr, f32, f32, i32) -> GpStatus,
    reset_world_transform: unsafe extern "system" fn(GpPtr) -> GpStatus,
    graphics_clear: unsafe extern "system" fn(GpPtr, u32) -> GpStatus,
    save_graphics: unsafe extern "system" fn(GpPtr, *mut u32) -> GpStatus,
    restore_graphics: unsafe extern "system" fn(GpPtr, u32) -> GpStatus,
    set_clip_path: unsafe extern "system" fn(GpPtr, GpPtr, i32) -> GpStatus,
    create_solid_fill: unsafe extern "system" fn(u32, *mut GpPtr) -> GpStatus,
    delete_brush: unsafe extern "system" fn(GpPtr) -> GpStatus,
    create_pen1: unsafe extern "system" fn(u32, f32, i32, *mut GpPtr) -> GpStatus,
    set_pen_start_cap: unsafe extern "system" fn(GpPtr, i32) -> GpStatus,
    set_pen_end_cap: unsafe extern "system" fn(GpPtr, i32) -> GpStatus,
    set_pen_line_join: unsafe extern "system" fn(GpPtr, i32) -> GpStatus,
    delete_pen: unsafe extern "system" fn(GpPtr) -> GpStatus,
    create_path: unsafe extern "system" fn(i32, *mut GpPtr) -> GpStatus,
    delete_path: unsafe extern "system" fn(GpPtr) -> GpStatus,
    add_path_arc: unsafe extern "system" fn(GpPtr, f32, f32, f32, f32, f32, f32) -> GpStatus,
    close_path_figure: unsafe extern "system" fn(GpPtr) -> GpStatus,
    fill_path: unsafe extern "system" fn(GpPtr, GpPtr, GpPtr) -> GpStatus,
    draw_path: unsafe extern "system" fn(GpPtr, GpPtr, GpPtr) -> GpStatus,
    fill_ellipse: unsafe extern "system" fn(GpPtr, GpPtr, f32, f32, f32, f32) -> GpStatus,
    draw_ellipse: unsafe extern "system" fn(GpPtr, GpPtr, f32, f32, f32, f32) -> GpStatus,
    draw_arc: unsafe extern "system" fn(GpPtr, GpPtr, f32, f32, f32, f32, f32, f32) -> GpStatus,
    draw_line: unsafe extern "system" fn(GpPtr, GpPtr, f32, f32, f32, f32) -> GpStatus,
    draw_rectangle: unsafe extern "system" fn(GpPtr, GpPtr, f32, f32, f32, f32) -> GpStatus,
    delete_font_family: unsafe extern "system" fn(GpPtr) -> GpStatus,
    delete_font: unsafe extern "system" fn(GpPtr) -> GpStatus,
    delete_string_format: unsafe extern "system" fn(GpPtr) -> GpStatus,
    draw_string: unsafe extern "system" fn(
        GpPtr,
        *const u16,
        i32,
        GpPtr,
        *const RectF,
        GpPtr,
        GpPtr,
    ) -> GpStatus,
    measure_string: unsafe extern "system" fn(
        GpPtr,
        *const u16,
        i32,
        GpPtr,
        *const RectF,
        GpPtr,
        *mut RectF,
        *mut i32,
        *mut i32,
    ) -> GpStatus,
    font_family: GpPtr,
    font_step_title: GpPtr,
    font_step_sub: GpPtr,
    font_msg: GpPtr,
    font_warn: GpPtr,
    font_card_label: GpPtr,
    font_card_val: GpPtr,
    font_pill: GpPtr,
    fmt_nowrap_ellipsis: GpPtr,
    fmt_center: GpPtr,
    fmt_warn: GpPtr,
}

unsafe fn proc_sym<T: Copy>(module: HMODULE, name: &[u8]) -> Option<T> {
    let p = GetProcAddress(module, name.as_ptr())?;
    Some(std::mem::transmute_copy(&p))
}

impl GdiPlusApi {
    unsafe fn load() -> Option<Self> {
        const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
        let dll = wide("gdiplus.dll");
        let module = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let startup: unsafe extern "system" fn(
            *mut usize,
            *const GdiplusStartupInput,
            *mut c_void,
        ) -> GpStatus = match proc_sym(module, b"GdiplusStartup\0") {
            Some(f) => f,
            None => {
                FreeLibrary(module);
                return None;
            }
        };
        let shutdown: unsafe extern "system" fn(usize) = match proc_sym(module, b"GdiplusShutdown\0")
        {
            Some(f) => f,
            None => {
                FreeLibrary(module);
                return None;
            }
        };

        let mut token = 0usize;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        if startup(&mut token, &input, null_mut()) != 0 {
            FreeLibrary(module);
            return None;
        }

        macro_rules! sym {
            ($name:literal) => {
                match proc_sym(module, $name) {
                    Some(f) => f,
                    None => {
                        shutdown(token);
                        FreeLibrary(module);
                        return None;
                    }
                }
            };
        }

        let create_from_hdc = sym!(b"GdipCreateFromHDC\0");
        let delete_graphics = sym!(b"GdipDeleteGraphics\0");
        let set_smoothing_mode = sym!(b"GdipSetSmoothingMode\0");
        let set_text_rendering_hint = sym!(b"GdipSetTextRenderingHint\0");
        let scale_world_transform = sym!(b"GdipScaleWorldTransform\0");
        let reset_world_transform = sym!(b"GdipResetWorldTransform\0");
        let graphics_clear = sym!(b"GdipGraphicsClear\0");
        let save_graphics = sym!(b"GdipSaveGraphics\0");
        let restore_graphics = sym!(b"GdipRestoreGraphics\0");
        let set_clip_path = sym!(b"GdipSetClipPath\0");
        let create_solid_fill = sym!(b"GdipCreateSolidFill\0");
        let delete_brush = sym!(b"GdipDeleteBrush\0");
        let create_pen1 = sym!(b"GdipCreatePen1\0");
        let set_pen_start_cap = sym!(b"GdipSetPenStartCap\0");
        let set_pen_end_cap = sym!(b"GdipSetPenEndCap\0");
        let set_pen_line_join = sym!(b"GdipSetPenLineJoin\0");
        let delete_pen = sym!(b"GdipDeletePen\0");
        let create_path = sym!(b"GdipCreatePath\0");
        let delete_path = sym!(b"GdipDeletePath\0");
        let add_path_arc = sym!(b"GdipAddPathArc\0");
        let close_path_figure = sym!(b"GdipClosePathFigure\0");
        let fill_path = sym!(b"GdipFillPath\0");
        let draw_path = sym!(b"GdipDrawPath\0");
        let fill_ellipse = sym!(b"GdipFillEllipse\0");
        let draw_ellipse = sym!(b"GdipDrawEllipse\0");
        let draw_arc = sym!(b"GdipDrawArc\0");
        let draw_line = sym!(b"GdipDrawLine\0");
        let draw_rectangle = sym!(b"GdipDrawRectangle\0");
        let create_font_family_from_name: unsafe extern "system" fn(
            *const u16,
            GpPtr,
            *mut GpPtr,
        ) -> GpStatus = sym!(b"GdipCreateFontFamilyFromName\0");
        let get_generic_font_family_sans_serif: unsafe extern "system" fn(*mut GpPtr) -> GpStatus =
            sym!(b"GdipGetGenericFontFamilySansSerif\0");
        let delete_font_family: unsafe extern "system" fn(GpPtr) -> GpStatus =
            sym!(b"GdipDeleteFontFamily\0");
        let create_font: unsafe extern "system" fn(GpPtr, f32, i32, i32, *mut GpPtr) -> GpStatus =
            sym!(b"GdipCreateFont\0");
        let delete_font: unsafe extern "system" fn(GpPtr) -> GpStatus = sym!(b"GdipDeleteFont\0");
        let create_string_format: unsafe extern "system" fn(i32, u16, *mut GpPtr) -> GpStatus =
            sym!(b"GdipCreateStringFormat\0");
        let delete_string_format: unsafe extern "system" fn(GpPtr) -> GpStatus =
            sym!(b"GdipDeleteStringFormat\0");
        let set_string_format_align: unsafe extern "system" fn(GpPtr, i32) -> GpStatus =
            sym!(b"GdipSetStringFormatAlign\0");
        let set_string_format_line_align: unsafe extern "system" fn(GpPtr, i32) -> GpStatus =
            sym!(b"GdipSetStringFormatLineAlign\0");
        let set_string_format_trimming: unsafe extern "system" fn(GpPtr, i32) -> GpStatus =
            sym!(b"GdipSetStringFormatTrimming\0");
        let draw_string = sym!(b"GdipDrawString\0");
        let measure_string = sym!(b"GdipMeasureString\0");

        let mut font_family: GpPtr = null_mut();
        for name in ["Microsoft YaHei UI", "Segoe UI", "Microsoft YaHei"] {
            let wn = wide(name);
            let mut fam: GpPtr = null_mut();
            if create_font_family_from_name(wn.as_ptr(), null_mut(), &mut fam) == 0 && !fam.is_null()
            {
                font_family = fam;
                break;
            }
        }
        if font_family.is_null() {
            let _ = get_generic_font_family_sans_serif(&mut font_family);
        }

        let make_gp_font = |px: f32, style: i32| -> GpPtr {
            let mut f: GpPtr = null_mut();
            if !font_family.is_null() {
                let _ = create_font(font_family, px, style, UNIT_PIXEL, &mut f);
            }
            f
        };

        let font_step_title = make_gp_font(15.0, FONT_STYLE_BOLD);
        let font_step_sub = make_gp_font(12.5, FONT_STYLE_REGULAR);
        let font_msg = make_gp_font(13.5, FONT_STYLE_REGULAR);
        let font_warn = make_gp_font(12.0, FONT_STYLE_REGULAR);
        let font_card_label = make_gp_font(12.5, FONT_STYLE_REGULAR);
        let font_card_val = make_gp_font(22.0, FONT_STYLE_BOLD);
        let font_pill = make_gp_font(11.0, FONT_STYLE_BOLD);

        let mut fmt_nowrap_ellipsis: GpPtr = null_mut();
        if create_string_format(STRING_FORMAT_FLAGS_NO_WRAP, 0, &mut fmt_nowrap_ellipsis) == 0 {
            set_string_format_align(fmt_nowrap_ellipsis, STRING_ALIGNMENT_NEAR);
            set_string_format_line_align(fmt_nowrap_ellipsis, STRING_ALIGNMENT_CENTER);
            set_string_format_trimming(fmt_nowrap_ellipsis, STRING_TRIMMING_ELLIPSIS_CHARACTER);
        }

        let mut fmt_center: GpPtr = null_mut();
        if create_string_format(STRING_FORMAT_FLAGS_NO_WRAP, 0, &mut fmt_center) == 0 {
            set_string_format_align(fmt_center, STRING_ALIGNMENT_CENTER);
            set_string_format_line_align(fmt_center, STRING_ALIGNMENT_CENTER);
        }

        let mut fmt_warn: GpPtr = null_mut();
        if create_string_format(0, 0, &mut fmt_warn) == 0 {
            set_string_format_align(fmt_warn, STRING_ALIGNMENT_NEAR);
            set_string_format_line_align(fmt_warn, STRING_ALIGNMENT_CENTER);
        }

        Some(Self {
            module,
            token,
            shutdown,
            create_from_hdc,
            delete_graphics,
            set_smoothing_mode,
            set_text_rendering_hint,
            scale_world_transform,
            reset_world_transform,
            graphics_clear,
            save_graphics,
            restore_graphics,
            set_clip_path,
            create_solid_fill,
            delete_brush,
            create_pen1,
            set_pen_start_cap,
            set_pen_end_cap,
            set_pen_line_join,
            delete_pen,
            create_path,
            delete_path,
            add_path_arc,
            close_path_figure,
            fill_path,
            draw_path,
            fill_ellipse,
            draw_ellipse,
            draw_arc,
            draw_line,
            draw_rectangle,
            delete_font_family,
            delete_font,
            delete_string_format,
            draw_string,
            measure_string,
            font_family,
            font_step_title,
            font_step_sub,
            font_msg,
            font_warn,
            font_card_label,
            font_card_val,
            font_pill,
            fmt_nowrap_ellipsis,
            fmt_center,
            fmt_warn,
        })
    }

    unsafe fn make_round_rect_path(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> GpPtr {
        let mut path: GpPtr = null_mut();
        if (self.create_path)(0, &mut path) != 0 || path.is_null() {
            return null_mut();
        }
        let rad = r.min(w * 0.5).min(h * 0.5).max(0.5);
        let d = rad * 2.0;
        (self.add_path_arc)(path, x, y, d, d, 180.0, 90.0);
        (self.add_path_arc)(path, x + w - d, y, d, d, 270.0, 90.0);
        (self.add_path_arc)(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        (self.add_path_arc)(path, x, y + h - d, d, d, 90.0, 90.0);
        (self.close_path_figure)(path);
        path
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn fill_round_rect(&self, g: GpPtr, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        let path = self.make_round_rect_path(x, y, w, h, r);
        if path.is_null() {
            return;
        }
        let mut brush: GpPtr = null_mut();
        if (self.create_solid_fill)(color, &mut brush) == 0 && !brush.is_null() {
            (self.fill_path)(g, brush, path);
            (self.delete_brush)(brush);
        }
        (self.delete_path)(path);
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn stroke_round_rect(
        &self,
        g: GpPtr,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: u32,
        width: f32,
    ) {
        let path = self.make_round_rect_path(x, y, w, h, r);
        if path.is_null() {
            return;
        }
        let mut pen: GpPtr = null_mut();
        if (self.create_pen1)(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
            (self.draw_path)(g, pen, path);
            (self.delete_pen)(pen);
        }
        (self.delete_path)(path);
    }

    unsafe fn fill_circle(&self, g: GpPtr, cx: f32, cy: f32, d: f32, color: u32) {
        let mut brush: GpPtr = null_mut();
        if (self.create_solid_fill)(color, &mut brush) == 0 && !brush.is_null() {
            (self.fill_ellipse)(g, brush, cx - d * 0.5, cy - d * 0.5, d, d);
            (self.delete_brush)(brush);
        }
    }

    unsafe fn draw_text(
        &self,
        g: GpPtr,
        text: &str,
        font: GpPtr,
        rect: RectF,
        fmt: GpPtr,
        color: u32,
    ) {
        if font.is_null() || text.is_empty() {
            return;
        }
        let w = wide_raw(text);
        let mut brush: GpPtr = null_mut();
        if (self.create_solid_fill)(color, &mut brush) == 0 && !brush.is_null() {
            (self.draw_string)(g, w.as_ptr(), w.len() as i32, font, &rect, fmt, brush);
            (self.delete_brush)(brush);
        }
    }

    unsafe fn measure_text_width(&self, g: GpPtr, text: &str, font: GpPtr, fmt: GpPtr) -> f32 {
        if font.is_null() || text.is_empty() {
            return 0.0;
        }
        let w = wide_raw(text);
        let layout = RectF {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 100.0,
        };
        let mut bounds = RectF {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        let mut chars = 0i32;
        let mut lines = 0i32;
        (self.measure_string)(
            g,
            w.as_ptr(),
            w.len() as i32,
            font,
            &layout,
            fmt,
            &mut bounds,
            &mut chars,
            &mut lines,
        );
        bounds.width
    }

    unsafe fn render(&self, hdc: HDC, phys_w: i32, phys_h: i32, scale: f32, st: &DeployState) {
        let mut g: GpPtr = null_mut();
        if (self.create_from_hdc)(hdc, &mut g) != 0 || g.is_null() {
            return;
        }
        (self.set_smoothing_mode)(g, SMOOTHING_MODE_ANTI_ALIAS);
        (self.set_text_rendering_hint)(g, TEXT_RENDERING_CLEARTYPE_GRID_FIT);
        (self.scale_world_transform)(g, scale, scale, MATRIX_ORDER_PREPEND);

        // Background (#f7fafc)
        (self.graphics_clear)(g, argb(255, 0xF7, 0xFA, 0xFC));

        // ================= Left Stepper (x = 0..248, vertically centered) =================
        let circle_d = 44.0_f32;
        let circle_x = 54.0_f32; // center x
        let step_centers = [118.0_f32, 200.0_f32, 282.0_f32];
        let step_gap = 4.0_f32;

        // Vertical connector lines (#cbd5e0, 1.5px)
        let mut line_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0xCB, 0xD5, 0xE0), 1.5, UNIT_PIXEL, &mut line_pen) == 0 {
            (self.draw_line)(
                g,
                line_pen,
                circle_x,
                step_centers[0] + circle_d * 0.5 + step_gap,
                circle_x,
                step_centers[1] - circle_d * 0.5 - step_gap,
            );
            (self.draw_line)(
                g,
                line_pen,
                circle_x,
                step_centers[1] + circle_d * 0.5 + step_gap,
                circle_x,
                step_centers[2] - circle_d * 0.5 - step_gap,
            );
            (self.delete_pen)(line_pen);
        }

        // Step 1: Done green circle (#38a169) + white checkmark
        self.fill_circle(g, circle_x, step_centers[0], circle_d, argb(255, 0x38, 0xA1, 0x69));
        let mut check_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0xFF, 0xFF, 0xFF), 2.4, UNIT_PIXEL, &mut check_pen) == 0 {
            (self.set_pen_start_cap)(check_pen, LINE_CAP_ROUND);
            (self.set_pen_end_cap)(check_pen, LINE_CAP_ROUND);
            (self.set_pen_line_join)(check_pen, LINE_JOIN_ROUND);
            let cy = step_centers[0];
            (self.draw_line)(g, check_pen, circle_x - 6.8, cy + 0.5, circle_x - 2.0, cy + 5.2);
            (self.draw_line)(g, check_pen, circle_x - 2.0, cy + 5.2, circle_x + 7.2, cy - 4.8);
            (self.delete_pen)(check_pen);
        }

        // Step 2: Spinner track (#e2e8f0) + rotating arc (#3182ce)
        let ring_d = 38.0_f32;
        let ring_x = circle_x - ring_d * 0.5;
        let ring_y = step_centers[1] - ring_d * 0.5;
        let mut track_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0xE2, 0xE8, 0xF0), 3.5, UNIT_PIXEL, &mut track_pen) == 0 {
            (self.draw_ellipse)(g, track_pen, ring_x, ring_y, ring_d, ring_d);
            (self.delete_pen)(track_pen);
        }
        let mut arc_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0x31, 0x82, 0xCE), 3.5, UNIT_PIXEL, &mut arc_pen) == 0 {
            (self.set_pen_start_cap)(arc_pen, LINE_CAP_ROUND);
            (self.set_pen_end_cap)(arc_pen, LINE_CAP_ROUND);
            (self.draw_arc)(
                g,
                arc_pen,
                ring_x,
                ring_y,
                ring_d,
                ring_d,
                st.spin_angle,
                105.0,
            );
            (self.delete_pen)(arc_pen);
        }

        // Step 3: Pending gray circle (#e2e8f0) + monitor icon (#718096)
        self.fill_circle(g, circle_x, step_centers[2], circle_d, argb(255, 0xE2, 0xE8, 0xF0));
        let mc = step_centers[2];
        self.stroke_round_rect(
            g,
            circle_x - 8.5,
            mc - 7.5,
            17.0,
            11.5,
            1.8,
            argb(255, 0x71, 0x80, 0x96),
            1.7,
        );
        let mut mon_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0x71, 0x80, 0x96), 1.7, UNIT_PIXEL, &mut mon_pen) == 0 {
            (self.set_pen_start_cap)(mon_pen, LINE_CAP_ROUND);
            (self.set_pen_end_cap)(mon_pen, LINE_CAP_ROUND);
            (self.draw_line)(g, mon_pen, circle_x, mc + 4.0, circle_x, mc + 7.2);
            (self.draw_line)(g, mon_pen, circle_x - 5.0, mc + 7.4, circle_x + 5.0, mc + 7.4);
            (self.delete_pen)(mon_pen);
        }

        let steps_text = [
            ("释放镜像", "已完成", step_centers[0]),
            ("系统部署", "进行中...", step_centers[1]),
            ("进入桌面", "等待中", step_centers[2]),
        ];
        for (title, sub, cy) in steps_text {
            self.draw_text(
                g,
                title,
                self.font_step_title,
                RectF {
                    x: 92.0,
                    y: cy - 20.0,
                    width: 144.0,
                    height: 22.0,
                },
                self.fmt_nowrap_ellipsis,
                argb(255, 0x2D, 0x37, 0x48),
            );
            self.draw_text(
                g,
                sub,
                self.font_step_sub,
                RectF {
                    x: 92.0,
                    y: cy + 1.0,
                    width: 144.0,
                    height: 19.0,
                },
                self.fmt_nowrap_ellipsis,
                argb(255, 0x71, 0x80, 0x96),
            );
        }

        // ================= Right Main Area (x = 268..756, w = 488) =================
        let rx = 268.0_f32;
        let rw = 488.0_f32;
        let show_warn = should_show_long_deploy_warning(st.elapsed_secs);
        let msg_y = if show_warn { 114.0_f32 } else { 88.0_f32 };

        if show_warn {
            self.fill_round_rect(g, rx, 62.0, rw, 42.0, 8.0, argb(255, 0xFE, 0xFC, 0xBF));
            self.draw_text(
                g,
                "系统部署已超过 30 分钟，若长时间无变化建议检查是否已格式化系统盘后重试。",
                self.font_warn,
                RectF {
                    x: rx + 12.0,
                    y: 62.0,
                    width: rw - 24.0,
                    height: 42.0,
                },
                self.fmt_warn,
                argb(255, 0x74, 0x42, 0x10),
            );
        }

        // Deploy status message
        self.draw_text(
            g,
            &st.message,
            self.font_msg,
            RectF {
                x: rx,
                y: msg_y,
                width: rw,
                height: 22.0,
            },
            self.fmt_nowrap_ellipsis,
            argb(255, 0x2D, 0x37, 0x48),
        );

        // Capsule progress bar (h = 6px, r = 3px)
        let bar_y = msg_y + 29.0;
        let bar_h = 6.0_f32;
        self.fill_round_rect(g, rx, bar_y, rw, bar_h, 3.0, argb(255, 0xDB, 0xEA, 0xFE));

        let clip_path = self.make_round_rect_path(rx, bar_y, rw, bar_h, 3.0);
        if !clip_path.is_null() {
            let mut state = 0u32;
            (self.save_graphics)(g, &mut state);
            (self.set_clip_path)(g, clip_path, COMBINE_MODE_REPLACE);
            if st.progress > 0 {
                let pct = st.progress.min(100) as f32 / 100.0;
                let fill_w = (rw * pct).max(6.0).min(rw);
                self.fill_round_rect(
                    g,
                    rx,
                    bar_y,
                    fill_w,
                    bar_h,
                    3.0,
                    argb(255, 0x31, 0x82, 0xCE),
                );
            } else {
                // Smooth sliding 38% capsule matching CSS indeterminate-slide (1.35s cycle)
                let seg_w = rw * 0.38;
                let x0 = rx + (-0.40 + 1.42 * st.bar_phase) * rw;
                self.fill_round_rect(
                    g,
                    x0,
                    bar_y,
                    seg_w,
                    bar_h,
                    3.0,
                    argb(255, 0x31, 0x82, 0xCE),
                );
            }
            (self.restore_graphics)(g, state);
            (self.delete_path)(clip_path);
        }

        // 2x2 Stat Cards (gap = 18, card_w = 235, card_h = 84, r = 10)
        let card_w = 235.0_f32;
        let card_h = 84.0_f32;
        let gap = 18.0_f32;
        let row1_y = bar_y + bar_h + 32.0;
        let row2_y = row1_y + card_h + gap;

        let elapsed_str = format_elapsed(st.elapsed_secs);
        let cpu_str = format!("{}%", st.cpu_pct);
        let mem_str = format!("{}%", st.mem_pct);

        let cards = [
            (rx, row1_y, "Windsys 版本号", st.ver_code.as_str(), st.ver_pill.as_str()),
            (rx + card_w + gap, row1_y, "当前已用时间", elapsed_str.as_str(), ""),
            (rx, row2_y, "CPU 占用率", cpu_str.as_str(), ""),
            (rx + card_w + gap, row2_y, "内存使用情况", mem_str.as_str(), ""),
        ];

        for (cx, cy, label, value, pill) in cards {
            // Two-layer subtle shadow matching CSS box-shadow
            self.fill_round_rect(g, cx, cy + 2.0, card_w, card_h, 10.0, argb(10, 0, 0, 0));
            self.fill_round_rect(g, cx, cy + 1.0, card_w, card_h, 10.0, argb(14, 0, 0, 0));
            // Card fill (#ffffff) & hairline border (#edf2f7)
            self.fill_round_rect(g, cx, cy, card_w, card_h, 10.0, argb(255, 0xFF, 0xFF, 0xFF));
            self.stroke_round_rect(
                g,
                cx,
                cy,
                card_w,
                card_h,
                10.0,
                argb(255, 0xED, 0xF2, 0xF7),
                1.0,
            );
            // Label
            self.draw_text(
                g,
                label,
                self.font_card_label,
                RectF {
                    x: cx + 20.0,
                    y: cy + 15.0,
                    width: card_w - 40.0,
                    height: 19.0,
                },
                self.fmt_nowrap_ellipsis,
                argb(255, 0x71, 0x80, 0x96),
            );

            if pill.is_empty() {
                self.draw_text(
                    g,
                    value,
                    self.font_card_val,
                    RectF {
                        x: cx + 20.0,
                        y: cy + 38.0,
                        width: card_w - 40.0,
                        height: 30.0,
                    },
                    self.fmt_nowrap_ellipsis,
                    argb(255, 0x1A, 0x20, 0x2C),
                );
            } else {
                // Measure code width so pill sits right next to it with 8px gap
                let code_w = self.measure_text_width(
                    g,
                    value,
                    self.font_card_val,
                    self.fmt_nowrap_ellipsis,
                );
                let pill_text_w =
                    self.measure_text_width(g, pill, self.font_pill, self.fmt_center);
                let pill_w = (pill_text_w + 14.0).clamp(36.0, 96.0);
                let max_code_w = (card_w - 40.0 - 8.0 - pill_w).max(60.0);
                let actual_code_w = code_w.min(max_code_w);
                self.draw_text(
                    g,
                    value,
                    self.font_card_val,
                    RectF {
                        x: cx + 20.0,
                        y: cy + 38.0,
                        width: max_code_w,
                        height: 30.0,
                    },
                    self.fmt_nowrap_ellipsis,
                    argb(255, 0x1A, 0x20, 0x2C),
                );
                let px = cx + 20.0 + actual_code_w + 8.0;
                let py = cy + 43.0;
                let ph = 20.0_f32;
                self.fill_round_rect(g, px, py, pill_w, ph, 5.0, argb(255, 0xED, 0xF2, 0xF7));
                self.draw_text(
                    g,
                    pill,
                    self.font_pill,
                    RectF {
                        x: px,
                        y: py,
                        width: pill_w,
                        height: ph,
                    },
                    self.fmt_center,
                    argb(255, 0x2D, 0x37, 0x48),
                );
            }
        }

        // Outer crisp 1px physical border (#e2e8f0) aligned after resetting world transform
        // so HiDPI scaling (125%/150%/175%) never creates sub-pixel bright edge seams
        (self.reset_world_transform)(g);
        let mut border_pen: GpPtr = null_mut();
        if (self.create_pen1)(argb(255, 0xE2, 0xE8, 0xF0), 1.0, UNIT_PIXEL, &mut border_pen) == 0 {
            let bw = (phys_w.max(2) - 1) as f32;
            let bh = (phys_h.max(2) - 1) as f32;
            (self.draw_rectangle)(g, border_pen, 0.5, 0.5, bw, bh);
            (self.delete_pen)(border_pen);
        }

        (self.delete_graphics)(g);
    }
}

impl Drop for GdiPlusApi {
    fn drop(&mut self) {
        unsafe {
            for f in [
                self.font_step_title,
                self.font_step_sub,
                self.font_msg,
                self.font_warn,
                self.font_card_label,
                self.font_card_val,
                self.font_pill,
            ] {
                if !f.is_null() {
                    (self.delete_font)(f);
                }
            }
            for fmt in [self.fmt_nowrap_ellipsis, self.fmt_center, self.fmt_warn] {
                if !fmt.is_null() {
                    (self.delete_string_format)(fmt);
                }
            }
            if !self.font_family.is_null() {
                (self.delete_font_family)(self.font_family);
            }
            (self.shutdown)(self.token);
            FreeLibrary(self.module);
        }
    }
}

// ============================================================================
// Pure GDI32 fallback (only used if gdiplus.dll itself cannot be loaded)
// ============================================================================

unsafe fn gdi32_fallback_render(hdc: HDC, w: i32, h: i32, st: &DeployState) {
    let rc = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    let bg = CreateSolidBrush(rgb_ref(0xF7, 0xFA, 0xFC));
    FillRect(hdc, &rc, bg);
    DeleteObject(bg);

    SetBkMode(hdc, TRANSPARENT as i32);
    let make_f = |px: i32, wt: i32| {
        let face = wide("Microsoft YaHei UI");
        CreateFontW(
            px,
            0,
            0,
            0,
            wt,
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
    };
    let f_title = make_f(-16, FW_SEMIBOLD as i32);
    let f_sub = make_f(-13, FW_NORMAL as i32);
    let f_val = make_f(-22, FW_SEMIBOLD as i32);
    let old_f = SelectObject(hdc, f_title);

    let draw_round = |l: i32, t: i32, r: i32, b: i32, rad: i32, fill: COLORREF, brd: COLORREF| {
        let br = CreateSolidBrush(fill);
        let pn = CreatePen(PS_SOLID, 1, brd);
        let ob = SelectObject(hdc, br);
        let op = SelectObject(hdc, pn);
        RoundRect(hdc, l, t, r, b, rad, rad);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        DeleteObject(br);
        DeleteObject(pn);
    };
    let put_txt = |x: i32, y: i32, s: &str, col: COLORREF| {
        SetTextColor(hdc, col);
        let ws = wide_raw(s);
        TextOutW(hdc, x, y, ws.as_ptr(), ws.len() as i32);
    };

    for (title, sub, cy, col) in [
        ("释放镜像", "已完成", 118, rgb_ref(0x38, 0xA1, 0x69)),
        ("系统部署", "进行中...", 200, rgb_ref(0x31, 0x82, 0xCE)),
        ("进入桌面", "等待中", 282, rgb_ref(0xE2, 0xE8, 0xF0)),
    ] {
        draw_round(32, cy - 22, 76, cy + 22, 44, col, col);
        SelectObject(hdc, f_title);
        put_txt(92, cy - 18, title, rgb_ref(0x2D, 0x37, 0x48));
        SelectObject(hdc, f_sub);
        put_txt(92, cy + 3, sub, rgb_ref(0x71, 0x80, 0x96));
    }

    SelectObject(hdc, f_sub);
    put_txt(268, 90, &st.message, rgb_ref(0x2D, 0x37, 0x48));
    draw_round(
        268,
        118,
        756,
        124,
        6,
        rgb_ref(0xDB, 0xEA, 0xFE),
        rgb_ref(0xDB, 0xEA, 0xFE),
    );
    let fill_w = if st.progress > 0 {
        (488 * st.progress.min(100) as i32) / 100
    } else {
        160
    };
    draw_round(
        268,
        118,
        268 + fill_w.max(12),
        124,
        6,
        rgb_ref(0x31, 0x82, 0xCE),
        rgb_ref(0x31, 0x82, 0xCE),
    );

    let ver_full = if st.ver_pill.is_empty() {
        st.ver_code.clone()
    } else {
        format!("{}  {}", st.ver_code, st.ver_pill)
    };
    let cards = [
        (268, 156, "Windsys 版本号", ver_full),
        (521, 156, "当前已用时间", format_elapsed(st.elapsed_secs)),
        (268, 258, "CPU 占用率", format!("{}%", st.cpu_pct)),
        (521, 258, "内存使用情况", format!("{}%", st.mem_pct)),
    ];
    for (x, y, label, val) in cards {
        draw_round(
            x,
            y,
            x + 235,
            y + 84,
            16,
            rgb_ref(0xFF, 0xFF, 0xFF),
            rgb_ref(0xE2, 0xE8, 0xF0),
        );
        SelectObject(hdc, f_sub);
        put_txt(x + 20, y + 16, label, rgb_ref(0x71, 0x80, 0x96));
        SelectObject(hdc, f_val);
        put_txt(x + 20, y + 40, &val, rgb_ref(0x1A, 0x20, 0x2C));
    }

    SelectObject(hdc, old_f);
    DeleteObject(f_title);
    DeleteObject(f_sub);
    DeleteObject(f_val);
}

// ============================================================================
// Window state & Win32 message loop
// ============================================================================

struct DeployState {
    sampler: CpuSampler,
    gdip: Option<GdiPlusApi>,
    scale: f32,
    backdrop_hwnd: usize,
    last_vrect: (i32, i32, i32, i32),
    last_screen: (i32, i32),
    start_instant: Instant,
    poll_ticks: u64,
    ver_code: String,
    ver_pill: String,
    message: String,
    progress: u32,
    elapsed_secs: u64,
    cpu_pct: u32,
    mem_pct: u32,
    spin_angle: f32,
    bar_phase: f32,
}

unsafe fn enable_per_monitor_dpi_awareness() -> &'static str {
    let dll = wide("user32.dll");
    let user32 = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if !user32.is_null() {
        let ctx_fn: Option<unsafe extern "system" fn(*mut c_void) -> i32> =
            proc_sym(user32, b"SetProcessDpiAwarenessContext\0");
        if let Some(f) = ctx_fn {
            if f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as *mut c_void) != 0 {
                FreeLibrary(user32);
                return "per_monitor_v2";
            }
        }
        let legacy_fn: Option<unsafe extern "system" fn() -> i32> =
            proc_sym(user32, b"SetProcessDPIAware\0");
        if let Some(f) = legacy_fn {
            if f() != 0 {
                FreeLibrary(user32);
                return "system_aware";
            }
        }
        FreeLibrary(user32);
    }
    "unaware"
}

unsafe fn query_dpi_for_window_or_screen(hwnd: HWND) -> u32 {
    if !hwnd.is_null() {
        let dll = wide("user32.dll");
        let user32 = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if !user32.is_null() {
            let get_dpi: Option<unsafe extern "system" fn(HWND) -> u32> =
                proc_sym(user32, b"GetDpiForWindow\0");
            let res = get_dpi.map(|f| f(hwnd)).unwrap_or(0);
            FreeLibrary(user32);
            if res > 0 {
                return res;
            }
        }
    }
    let screen_dc = GetDC(null_mut());
    if !screen_dc.is_null() {
        let d = GetDeviceCaps(screen_dc, LOGPIXELSX as i32);
        ReleaseDC(null_mut(), screen_dc);
        if d > 0 {
            return d as u32;
        }
    }
    96
}

unsafe fn apply_dwm_no_border_no_round(hwnd: HWND) {
    let dll = wide("dwmapi.dll");
    let dwm = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if dwm.is_null() {
        return;
    }
    let set_attr: Option<unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32> =
        proc_sym(dwm, b"DwmSetWindowAttribute\0");
    if let Some(f) = set_attr {
        let corner = DWMWCP_DONOTROUND;
        let _ = f(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let border = DWMWA_COLOR_NONE;
        let _ = f(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
    FreeLibrary(dwm);
}

fn current_virtual_rect() -> (i32, i32, i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
        (vx, vy, vw, vh)
    }
}

fn current_primary_screen() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

unsafe fn reposition_deploy_windows(card_hwnd: HWND, reason: &str) {
    let vrect = current_virtual_rect();
    let (sx, sy) = current_primary_screen();
    let dpi = query_dpi_for_window_or_screen(card_hwnd);
    let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);
    let win_w = (LOGICAL_W as f32 * scale).round() as i32;
    let win_h = (LOGICAL_H as f32 * scale).round() as i32;
    let x = ((sx - win_w) / 2).max(0);
    let y = ((sy - win_h) / 2).max(0);

    let backdrop_ptr = STATE.with(|cell| {
        if let Some(ref mut st) = *cell.borrow_mut() {
            st.scale = scale;
            st.last_vrect = vrect;
            st.last_screen = (sx, sy);
            st.backdrop_hwnd as HWND
        } else {
            null_mut()
        }
    });

    if !backdrop_ptr.is_null() {
        // Overscan by 2px on all sides to prevent sub-pixel or DWM rounding gaps exposing white edges
        SetWindowPos(
            backdrop_ptr,
            HWND_TOPMOST,
            vrect.0 - 2,
            vrect.1 - 2,
            vrect.2 + 4,
            vrect.3 + 4,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    SetWindowPos(
        card_hwnd,
        HWND_TOPMOST,
        x,
        y,
        win_w,
        win_h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    InvalidateRect(card_hwnd, null(), 0);
    deploy_log(&format!(
        "Repositioned deploy UI ({reason}): primary={sx}x{sy} virtual=({},{},{},{}) dpi={dpi} card={win_w}x{win_h}@({x},{y})",
        vrect.0, vrect.1, vrect.2, vrect.3
    ));
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            if !hdc.is_null() {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let brush = CreateSolidBrush(rgb_ref(0, 0, 0));
                FillRect(hdc, &rc, brush);
                DeleteObject(brush);
                return 1;
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let brush = CreateSolidBrush(rgb_ref(0, 0, 0));
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CLOSE => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

thread_local! {
    static STATE: RefCell<Option<DeployState>> = const { RefCell::new(None) };
}

fn poll_deploy_registry(update_sys_stats: bool) {
    let dm = read_deploy_message();
    let mem = if update_sys_stats {
        Some(read_mem_usage())
    } else {
        None
    };
    STATE.with(|cell| {
        if let Some(ref mut st) = *cell.borrow_mut() {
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
            if update_sys_stats {
                st.elapsed_secs = st.start_instant.elapsed().as_secs();
                st.cpu_pct = st.sampler.sample_percent().round() as u32;
                if let Some(m) = mem {
                    st.mem_pct = m.percent;
                }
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
            SetTimer(hwnd, TIMER_ANIM, 50, None);
            SetTimer(hwnd, TIMER_POLL, 500, None);
            SetTimer(hwnd, TIMER_TOPMOST, 1200, None);
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_ANIM => {
                    STATE.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            st.spin_angle = (st.spin_angle + 17.0) % 360.0;
                            st.bar_phase = (st.bar_phase + (0.05 / 1.35)) % 1.0;
                        }
                    });
                    InvalidateRect(hwnd, null(), 0);
                }
                TIMER_POLL => {
                    let do_stats = STATE.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            st.poll_ticks = st.poll_ticks.wrapping_add(1);
                            st.poll_ticks % 2 == 0
                        } else {
                            false
                        }
                    });
                    poll_deploy_registry(do_stats);
                    InvalidateRect(hwnd, null(), 0);
                }
                TIMER_TOPMOST => {
                    let (changed, backdrop_ptr) = STATE.with(|cell| {
                        if let Some(ref st) = *cell.borrow() {
                            let vr = current_virtual_rect();
                            let sc = current_primary_screen();
                            (
                                vr != st.last_vrect || sc != st.last_screen,
                                st.backdrop_hwnd as HWND,
                            )
                        } else {
                            (false, null_mut())
                        }
                    });
                    if changed {
                        reposition_deploy_windows(hwnd, "display_metrics_changed");
                    } else {
                        if !backdrop_ptr.is_null() {
                            SetWindowPos(
                                backdrop_ptr,
                                HWND_TOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                        }
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
                _ => {}
            }
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            let reason = if msg == WM_DISPLAYCHANGE {
                "WM_DISPLAYCHANGE"
            } else {
                "WM_DPICHANGED"
            };
            reposition_deploy_windows(hwnd, reason);
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => HTCAPTION,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);

            let mem_dc = CreateCompatibleDC(hdc);
            let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = SelectObject(mem_dc, mem_bmp);

            STATE.with(|cell| {
                if let Some(ref st) = *cell.borrow() {
                    if let Some(ref gdip) = st.gdip {
                        gdip.render(mem_dc, w, h, st.scale, st);
                    } else {
                        gdi32_fallback_render(mem_dc, w, h, st);
                    }
                }
            });

            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(mem_bmp);
            DeleteDC(mem_dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_ANIM);
            KillTimer(hwnd, TIMER_POLL);
            KillTimer(hwnd, TIMER_TOPMOST);
            let backdrop_ptr = STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    let b = st.backdrop_hwnd as HWND;
                    st.backdrop_hwnd = 0;
                    b
                } else {
                    null_mut()
                }
            });
            if !backdrop_ptr.is_null() {
                DestroyWindow(backdrop_ptr);
            }
            deploy_log("Native Win32/GDI+ deploy window and backdrop destroyed cleanly.");
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_native_deploy_ui() {
    let start_instant = Instant::now();

    let (ver_code, ver_pill) = read_windsys_ini()
        .map(|ini| {
            let c = if ini.code.trim().is_empty() {
                "未知".to_string()
            } else {
                ini.code.trim().to_string()
            };
            let v = ini.ver.trim().to_string();
            (c, v)
        })
        .unwrap_or_else(|| ("未知".to_string(), String::new()));

    unsafe {
        // Must run BEFORE any GetDC/GetSystemMetrics/CreateWindowExW so 2K/HiDPI scaling & coordinates are physical
        let dpi_mode = enable_per_monitor_dpi_awareness();
        let black_theme = read_oobe_black_theme();
        let vrect = current_virtual_rect();
        let (sx, sy) = current_primary_screen();
        let dpi = query_dpi_for_window_or_screen(null_mut());
        let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);
        let win_w = (LOGICAL_W as f32 * scale).round() as i32;
        let win_h = (LOGICAL_H as f32 * scale).round() as i32;

        let gdip = GdiPlusApi::load();
        let mode_label = if gdip.is_some() {
            "native_gdi+"
        } else {
            "native_gdi32_fallback"
        };

        let mut backdrop_hwnd: HWND = null_mut();
        if black_theme {
            let bg_class = wide("WSHubDeployBackdrop");
            let bg_wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(backdrop_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: null_mut() as HINSTANCE,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: bg_class.as_ptr(),
            };
            RegisterClassW(&bg_wc);
            let bg_title = wide("WSHubBackdrop");
            backdrop_hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                bg_class.as_ptr(),
                bg_title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                vrect.0 - 2,
                vrect.1 - 2,
                vrect.2 + 4,
                vrect.3 + 4,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if !backdrop_hwnd.is_null() {
                apply_dwm_no_border_no_round(backdrop_hwnd);
                ShowWindow(backdrop_hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    backdrop_hwnd,
                    HWND_TOPMOST,
                    vrect.0 - 2,
                    vrect.1 - 2,
                    vrect.2 + 4,
                    vrect.3 + 4,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(DeployState {
                sampler: CpuSampler::new(),
                gdip,
                scale,
                backdrop_hwnd: backdrop_hwnd as usize,
                last_vrect: vrect,
                last_screen: (sx, sy),
                start_instant,
                poll_ticks: 0,
                ver_code,
                ver_pill,
                message: "正在准备部署...".to_string(),
                progress: 0,
                elapsed_secs: 0,
                cpu_pct: 0,
                mem_pct: read_mem_usage().percent,
                spin_angle: 270.0,
                bar_phase: 0.0,
            });
        });
        poll_deploy_registry(true);

        let class_name = wide("WSHubNativeDeployUI");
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

        let x = ((sx - win_w) / 2).max(0);
        let y = ((sy - win_h) / 2).max(0);
        let title = wide("WSHub");
        // Set backdrop_hwnd as owner so OS always keeps the card directly above the black backdrop
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            win_w,
            win_h,
            backdrop_hwnd,
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            deploy_log("ERROR: Native Win32/GDI+ deploy window creation failed.");
            if !backdrop_hwnd.is_null() {
                DestroyWindow(backdrop_hwnd);
            }
            STATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
            return;
        }
        apply_dwm_no_border_no_round(hwnd);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        reposition_deploy_windows(hwnd, "initial");
        deploy_log(&format!(
            "Created deploy window mode={mode_label} dpiMode={dpi_mode} dpi={dpi} blackTheme={black_theme} size={win_w}x{win_h} hwnd={hwnd:?} backdrop={backdrop_hwnd:?}"
        ));
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetThreadExecutionState(ES_CONTINUOUS);
        // Release GDI+ resources before returning from main
        STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_formatting_and_warning_threshold_are_consistent() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(65), "01:05");
        assert_eq!(format_elapsed(1799), "29:59");
        assert!(!should_show_long_deploy_warning(1799));
        assert_eq!(format_elapsed(1800), "30:00");
        assert!(should_show_long_deploy_warning(1800));
        assert_eq!(format_elapsed(3661), "01:01:01");
        let t0 = Instant::now();
        let t1 = Instant::now();
        assert!(t1 >= t0);
        assert!(t0.elapsed().as_secs() < 5);
    }
}
