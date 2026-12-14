//! Минималистичное вертикальное меню трея (Win32 `WS_POPUP` + 32-bit DIB + ClearType).
//!
//! Классический вертикальный список с мягким градиентным фоном в стиле
//! Liquid Glass, скруглением DWM и точным отображением квот `G XX% · C YY%`.

use super::{TrayCommand, TraySnapshot, TARGETS};
use core::ffi::c_void;
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

type Hwnd = isize;
type Hdc = isize;
type Hbitmap = isize;
type Hfont = isize;
type Hgdiobj = isize;
type Hmonitor = isize;
type Hinstance = isize;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WndClassW {
    style: u32,
    wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Hinstance,
    icon: isize,
    cursor: isize,
    background: isize,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct PaintStruct {
    hdc: Hdc,
    f_erase: i32,
    rc_paint: WinRect,
    f_restore: i32,
    f_inc_update: i32,
    rgb_reserved: [u8; 32],
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: WinRect,
    rc_work: WinRect,
    dw_flags: u32,
}

#[repr(C)]
struct TrackMouseEvent {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: Hwnd,
    dw_hover_time: u32,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WndClassW) -> u16;
    #[allow(clippy::too_many_arguments)]
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: isize,
        inst: Hinstance,
        param: *const c_void,
    ) -> Hwnd;
    fn DestroyWindow(h: Hwnd) -> i32;
    fn DefWindowProcW(h: Hwnd, msg: u32, w: Wparam, l: Lparam) -> Lresult;
    fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
    fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn SetForegroundWindow(h: Hwnd) -> i32;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn GetClientRect(h: Hwnd, r: *mut WinRect) -> i32;
    fn BeginPaint(h: Hwnd, ps: *mut PaintStruct) -> Hdc;
    fn EndPaint(h: Hwnd, ps: *const PaintStruct) -> i32;
    fn InvalidateRect(h: Hwnd, r: *const WinRect, erase: i32) -> i32;
    fn GetDC(h: Hwnd) -> Hdc;
    fn ReleaseDC(h: Hwnd, dc: Hdc) -> i32;
    fn LoadCursorW(inst: Hinstance, name: *const u16) -> isize;
    fn MonitorFromPoint(pt: Point, flags: u32) -> Hmonitor;
    fn GetMonitorInfoW(mon: Hmonitor, info: *mut MonitorInfo) -> i32;
    fn TrackMouseEvent(lp: *mut TrackMouseEvent) -> i32;
    fn DrawTextW(hdc: Hdc, text: *const u16, count: i32, r: *mut WinRect, format: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: isize,
        offset: u32,
    ) -> Hbitmap;
    fn SelectObject(hdc: Hdc, obj: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(obj: Hgdiobj) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn BitBlt(
        dst: Hdc,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        src: Hdc,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        height: i32,
        width: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u8,
        underline: u8,
        strike: u8,
        charset: u8,
        out_prec: u8,
        clip_prec: u8,
        quality: u8,
        pitch: u8,
        face: *const u16,
    ) -> Hfont;
    fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
    fn SetTextColor(hdc: Hdc, color: u32) -> u32;
    fn GetDeviceCaps(hdc: Hdc, index: i32) -> i32;
}

const WS_POPUP: u32 = 0x8000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

const SW_SHOWNORMAL: i32 = 1;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const HWND_TOPMOST: Hwnd = -1;

const WM_DESTROY: u32 = 0x0002;
const WM_ACTIVATE: u32 = 0x0006;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_KEYDOWN: u32 = 0x0100;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSELEAVE: u32 = 0x02A3;

const VK_ESCAPE: usize = 0x1B;
const TME_LEAVE: u32 = 0x0000_0002;
const MONITOR_DEFAULTTONEAREST: u32 = 2;

const SRCCOPY: u32 = 0x00CC_0020;
const TRANSPARENT_BK: i32 = 1;
const CLEARTYPE_QUALITY: u8 = 5;
const LOGPIXELSX: i32 = 88;
const IDC_ARROW: u16 = 32512;

const DT_LEFT: u32 = 0x0000;
const DT_CENTER: u32 = 0x0001;
const DT_RIGHT: u32 = 0x0002;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DT_END_ELLIPSIS: u32 = 0x8000;

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_ROUND: i32 = 2;

const LOGICAL_WIDTH: i32 = 268;
const MAX_VISIBLE_ACCOUNTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitId {
    ShowWindow,
    Account(usize),
    RefreshQuotas,
    ToggleAutoSwitch,
    ToggleAutostart,
    Quit,
}

#[derive(Clone, Copy, Debug)]
struct HitRect {
    id: HitId,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl HitRect {
    fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

struct PopupLayout {
    width: i32,
    height: i32,
    hits: Vec<HitRect>,
    show_rect: WinRect,
    dividers_y: [i32; 3],
    account_rows: Vec<AccountRowLayout>,
    no_accounts_rect: Option<WinRect>,
    refresh_rect: WinRect,
    autoswitch_rect: WinRect,
    autostart_rect: WinRect,
    quit_rect: WinRect,
}

struct AccountRowLayout {
    index: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    active: bool,
    display_name: String,
    quota_label: Option<(String, u8)>,
}

struct PopupState {
    hwnd: Hwnd,
    snap: TraySnapshot,
    hover: Option<HitId>,
    tracking_leave: bool,
    on_cmd: fn(TrayCommand),
    on_show: fn(),
}

thread_local! {
    static ACTIVE_POPUP: RefCell<Option<PopupState>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn show_popup(snap: TraySnapshot, on_show: fn(), on_cmd: fn(TrayCommand)) {
    unsafe {
        let prev = ACTIVE_POPUP.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
        if let Some(h) = prev {
            if h != 0 {
                DestroyWindow(h);
            }
        }

        let hinst = GetModuleHandleW(std::ptr::null());
        let cls = wide("AntManagerGlassTrayPopup");
        static CLASS_REG: AtomicBool = AtomicBool::new(false);
        if !CLASS_REG.swap(true, Ordering::SeqCst) {
            let wc = WndClassW {
                style: 0,
                wnd_proc: Some(popup_wnd_proc),
                cls_extra: 0,
                wnd_extra: 0,
                instance: hinst,
                icon: 0,
                cursor: LoadCursorW(0, IDC_ARROW as usize as *const u16),
                background: 0,
                menu_name: std::ptr::null(),
                class_name: cls.as_ptr(),
            };
            RegisterClassW(&wc);
        }

        let state = PopupState {
            hwnd: 0,
            snap: snap.clone(),
            hover: None,
            tracking_leave: false,
            on_cmd,
            on_show,
        };
        ACTIVE_POPUP.with(|cell| *cell.borrow_mut() = Some(state));

        let title = wide("Ant Manager");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CLIPSIBLINGS,
            0,
            0,
            LOGICAL_WIDTH,
            260,
            0,
            0,
            hinst,
            std::ptr::null(),
        );
        if hwnd == 0 {
            ACTIVE_POPUP.with(|cell| *cell.borrow_mut() = None);
            return;
        }

        ACTIVE_POPUP.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.hwnd = hwnd;
            }
        });

        apply_dwm_chrome(hwnd, snap.dark_mode);

        let dc = GetDC(hwnd);
        let dpi = if dc != 0 {
            let d = GetDeviceCaps(dc, LOGPIXELSX);
            ReleaseDC(hwnd, dc);
            d.max(96)
        } else {
            96
        };

        let layout = compute_layout(&snap, dpi);

        let mut pt = Point { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let work = monitor_work_area(pt);
        let (px, py) = clamp_popup_pos(pt.x, pt.y, layout.width, layout.height, work);

        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            px,
            py,
            layout.width,
            layout.height,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

unsafe fn apply_dwm_chrome(hwnd: Hwnd, dark_mode: bool) {
    let dark_val: i32 = if dark_mode { 1 } else { 0 };
    let _ = DwmSetWindowAttribute(
        hwnd as _,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark_val as *const i32 as *const c_void,
        4,
    );
    let corner: i32 = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd as _,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const i32 as *const c_void,
        4,
    );
    // COLORREF: 0x00BBGGRR
    let border: u32 = if dark_mode { 0x0058_3A2C } else { 0x00E4_D8CE };
    let _ = DwmSetWindowAttribute(
        hwnd as _,
        DWMWA_BORDER_COLOR,
        &border as *const u32 as *const c_void,
        4,
    );
}

unsafe fn monitor_work_area(pt: Point) -> (i32, i32, i32, i32) {
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    if mon != 0 {
        let mut mi: MonitorInfo = zeroed();
        mi.cb_size = size_of::<MonitorInfo>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            return (
                mi.rc_work.left,
                mi.rc_work.top,
                mi.rc_work.right,
                mi.rc_work.bottom,
            );
        }
    }
    (0, 0, 1920, 1080)
}

fn clamp_popup_pos(
    cursor_x: i32,
    cursor_y: i32,
    w: i32,
    h: i32,
    work: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (wl, wt, wr, wb) = work;
    let margin = 10;
    let max_x = (wr - w - margin).max(wl + margin);
    let max_y = (wb - h - margin).max(wt + margin);

    let mut x = cursor_x - w + 24;
    let mut y = if cursor_y - h - 10 >= wt + margin {
        cursor_y - h - 10
    } else {
        cursor_y + 10
    };

    x = x.clamp(wl + margin, max_x);
    y = y.clamp(wt + margin, max_y);
    (x, y)
}

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn scale_f(px: f32, dpi: i32) -> i32 {
    ((px * dpi as f32) / 96.0).round() as i32
}

fn format_quota_label(gemini: Option<u8>, claude: Option<u8>) -> Option<(String, u8)> {
    match (gemini, claude) {
        (Some(g), Some(c)) => Some((format!("G {g}% · C {c}%"), g.min(c))),
        (Some(g), None) => Some((format!("G {g}%"), g)),
        (None, Some(c)) => Some((format!("C {c}%"), c)),
        (None, None) => None,
    }
}

fn compute_layout(snap: &TraySnapshot, dpi: i32) -> PopupLayout {
    let s = |v: i32| scale(v, dpi);
    let width = s(LOGICAL_WIDTH);
    let pad = s(6);
    let inner_w = width - pad * 2;
    let row_h = s(30);
    let mut hits = Vec::new();
    let mut y = pad;

    let mut push_row = |id: HitId, y_pos: i32, h: i32| -> WinRect {
        hits.push(HitRect {
            id,
            x: pad,
            y: y_pos,
            w: inner_w,
            h,
        });
        WinRect {
            left: pad,
            top: y_pos,
            right: pad + inner_w,
            bottom: y_pos + h,
        }
    };

    // 1. Показать окно
    let show_rect = push_row(HitId::ShowWindow, y, row_h);
    y += row_h + s(3);

    let div1_y = y;
    y += s(4);

    // 2. Список аккаунтов
    let mut account_rows = Vec::new();
    let mut no_accounts_rect = None;

    if snap.accounts.is_empty() {
        let empty_h = s(28);
        no_accounts_rect = Some(WinRect {
            left: pad,
            top: y,
            right: pad + inner_w,
            bottom: y + empty_h,
        });
        y += empty_h + s(2);
    } else {
        for (idx, acc) in snap.accounts.iter().take(MAX_VISIBLE_ACCOUNTS).enumerate() {
            let active = snap
                .active
                .iter()
                .any(|x| x.as_deref() == Some(acc.id.as_str()));
            let trimmed_name = acc.name.trim();
            let display_name = if !trimmed_name.is_empty() {
                trimmed_name.to_string()
            } else {
                acc.email.clone()
            };
            let quota_label = format_quota_label(acc.gemini_pct, acc.claude_pct);
            account_rows.push(AccountRowLayout {
                index: idx,
                x: pad,
                y,
                w: inner_w,
                h: row_h,
                active,
                display_name,
                quota_label,
            });
            let _ = push_row(HitId::Account(idx), y, row_h);
            y += row_h + s(1);
        }
    }

    y += s(3);
    let div2_y = y;
    y += s(4);

    // 3. Действия и переключатели галочками
    let refresh_rect = push_row(HitId::RefreshQuotas, y, row_h);
    y += row_h + s(1);

    let autoswitch_rect = push_row(HitId::ToggleAutoSwitch, y, row_h);
    y += row_h + s(1);

    let autostart_rect = push_row(HitId::ToggleAutostart, y, row_h);
    y += row_h + s(3);

    let div3_y = y;
    y += s(4);

    // 4. Выход
    let quit_rect = push_row(HitId::Quit, y, row_h);
    y += row_h + pad;

    PopupLayout {
        width,
        height: y,
        hits,
        show_rect,
        dividers_y: [div1_y, div2_y, div3_y],
        account_rows,
        no_accounts_rect,
        refresh_rect,
        autoswitch_rect,
        autostart_rect,
        quit_rect,
    }
}

#[derive(Clone, Copy)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl Rgba {
    const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    fn colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }
}

struct Palette {
    bg_top: Rgba,
    bg_bottom: Rgba,
    glow_a: Rgba,
    glow_b: Rgba,
    top_rim: Rgba,
    hover_bg: Rgba,
    divider: Rgba,
    text: Rgba,
    text_sec: Rgba,
    muted: Rgba,
    check_accent: Rgba,
    green: Rgba,
    amber: Rgba,
    red: Rgba,
    red_bg: Rgba,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg_top: Rgba::new(22, 29, 48, 255),
            bg_bottom: Rgba::new(14, 18, 30, 255),
            glow_a: Rgba::new(72, 138, 255, 34),
            glow_b: Rgba::new(126, 92, 240, 22),
            top_rim: Rgba::new(255, 255, 255, 26),
            hover_bg: Rgba::new(255, 255, 255, 22),
            divider: Rgba::new(255, 255, 255, 18),
            text: Rgba::new(242, 246, 254, 255),
            text_sec: Rgba::new(196, 206, 226, 255),
            muted: Rgba::new(132, 144, 170, 255),
            check_accent: Rgba::new(98, 168, 255, 255),
            green: Rgba::new(72, 224, 164, 255),
            amber: Rgba::new(250, 198, 68, 255),
            red: Rgba::new(250, 118, 128, 255),
            red_bg: Rgba::new(240, 72, 86, 36),
        }
    } else {
        Palette {
            bg_top: Rgba::new(249, 252, 255, 255),
            bg_bottom: Rgba::new(236, 242, 252, 255),
            glow_a: Rgba::new(78, 146, 255, 26),
            glow_b: Rgba::new(146, 116, 244, 16),
            top_rim: Rgba::new(255, 255, 255, 180),
            hover_bg: Rgba::new(28, 56, 110, 16),
            divider: Rgba::new(28, 48, 86, 20),
            text: Rgba::new(22, 30, 48, 255),
            text_sec: Rgba::new(66, 78, 102, 255),
            muted: Rgba::new(118, 130, 154, 255),
            check_accent: Rgba::new(42, 108, 244, 255),
            green: Rgba::new(14, 138, 86, 255),
            amber: Rgba::new(172, 94, 8, 255),
            red: Rgba::new(194, 34, 50, 255),
            red_bg: Rgba::new(232, 56, 72, 24),
        }
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    w: i32,
    h: i32,
}

impl<'a> Canvas<'a> {
    fn blend_px(&mut self, x: i32, y: i32, c: Rgba, alpha_scale: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let a = ((c.a as f32 / 255.0) * alpha_scale).clamp(0.0, 1.0);
        if a <= 0.002 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        let dst = self.pixels[idx];
        let db = (dst & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let dr = ((dst >> 16) & 0xFF) as f32;

        let inv = 1.0 - a;
        let r = (c.r as f32 * a + dr * inv).round().clamp(0.0, 255.0) as u32;
        let g = (c.g as f32 * a + dg * inv).round().clamp(0.0, 255.0) as u32;
        let b = (c.b as f32 * a + db * inv).round().clamp(0.0, 255.0) as u32;
        self.pixels[idx] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
    }

    fn fill_backdrop(&mut self, pal: &Palette) {
        let wf = (self.w - 1).max(1) as f32;
        let hf = (self.h - 1).max(1) as f32;
        let ax = wf * 0.16;
        let ay = hf * 0.10;
        let bx = wf * 0.86;
        let by = hf * 0.88;
        let r_max = (wf * wf + hf * hf).sqrt().max(1.0);
        let ga = pal.glow_a.a as f32 / 255.0;
        let gb = pal.glow_b.a as f32 / 255.0;

        for y in 0..self.h {
            let ty = y as f32 / hf;
            let base_r = pal.bg_top.r as f32 + (pal.bg_bottom.r as f32 - pal.bg_top.r as f32) * ty;
            let base_g = pal.bg_top.g as f32 + (pal.bg_bottom.g as f32 - pal.bg_top.g as f32) * ty;
            let base_b = pal.bg_top.b as f32 + (pal.bg_bottom.b as f32 - pal.bg_top.b as f32) * ty;
            let row_off = (y * self.w) as usize;
            let dy_a = y as f32 - ay;
            let dy_b = y as f32 - by;

            for x in 0..self.w {
                let dx_a = x as f32 - ax;
                let dx_b = x as f32 - bx;
                let wa = (1.0 - (dx_a * dx_a + dy_a * dy_a).sqrt() / (r_max * 0.72)).max(0.0);
                let wb = (1.0 - (dx_b * dx_b + dy_b * dy_b).sqrt() / (r_max * 0.68)).max(0.0);
                let ka = wa * wa * ga;
                let kb = wb * wb * gb;

                let r = (base_r * (1.0 - ka) + pal.glow_a.r as f32 * ka) * (1.0 - kb)
                    + pal.glow_b.r as f32 * kb;
                let g = (base_g * (1.0 - ka) + pal.glow_a.g as f32 * ka) * (1.0 - kb)
                    + pal.glow_b.g as f32 * kb;
                let b = (base_b * (1.0 - ka) + pal.glow_a.b as f32 * ka) * (1.0 - kb)
                    + pal.glow_b.b as f32 * kb;

                self.pixels[row_off + x as usize] = 0xFF00_0000
                    | ((r.round().clamp(0.0, 255.0) as u32) << 16)
                    | ((g.round().clamp(0.0, 255.0) as u32) << 8)
                    | (b.round().clamp(0.0, 255.0) as u32);
            }
        }
        self.hline(0, self.w, 0, pal.top_rim);
    }

    fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, fill: Rgba) {
        let hw = w as f32 * 0.5;
        let hh = h as f32 * 0.5;
        let cx = x as f32 + hw;
        let cy = y as f32 + hh;
        let rad = r.min(hw).min(hh).max(0.0);

        let x0 = (x - 1).max(0);
        let y0 = (y - 1).max(0);
        let x1 = (x + w + 1).min(self.w - 1);
        let y1 = (y + h + 1).min(self.h - 1);

        for py in y0..=y1 {
            for px in x0..=x1 {
                let qx = (px as f32 + 0.5 - cx).abs() - hw + rad;
                let qy = (py as f32 + 0.5 - cy).abs() - hh + rad;
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(px, py, fill, cov);
                }
            }
        }
    }

    fn hline(&mut self, x0: i32, x1: i32, y: i32, col: Rgba) {
        for x in x0..x1 {
            self.blend_px(x, y, col, 1.0);
        }
    }
}

unsafe fn paint_popup(hwnd: Hwnd, state: &PopupState) {
    let mut rc: WinRect = zeroed();
    if GetClientRect(hwnd, &mut rc) == 0 {
        return;
    }
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let mut ps: PaintStruct = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc == 0 {
        return;
    }

    let dpi = GetDeviceCaps(hdc, LOGPIXELSX).max(96);
    let s = |v: i32| scale(v, dpi);
    let pal = palette(state.snap.dark_mode);
    let layout = compute_layout(&state.snap, dpi);

    let mem_dc = CreateCompatibleDC(hdc);
    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: size_of::<BitmapInfoHeader>() as u32,
            bi_width: w,
            bi_height: -h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0],
    };

    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(mem_dc, &bmi, 0, &mut bits_ptr, 0, 0);
    if bmp == 0 || bits_ptr.is_null() {
        if mem_dc != 0 {
            DeleteDC(mem_dc);
        }
        EndPaint(hwnd, &ps);
        return;
    }
    let old_bmp = SelectObject(mem_dc, bmp);

    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (w * h) as usize);
    let mut canvas = Canvas { pixels, w, h };

    canvas.fill_backdrop(&pal);

    // Мягкие hover-подсветки пунктов меню (r = 6)
    let hover_radius = s(6) as f32;
    for &(id, r) in &[
        (HitId::ShowWindow, layout.show_rect),
        (HitId::RefreshQuotas, layout.refresh_rect),
        (HitId::ToggleAutoSwitch, layout.autoswitch_rect),
        (HitId::ToggleAutostart, layout.autostart_rect),
    ] {
        if state.hover == Some(id) {
            canvas.round_rect(
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                hover_radius,
                pal.hover_bg,
            );
        }
    }

    for row in &layout.account_rows {
        if state.hover == Some(HitId::Account(row.index)) {
            canvas.round_rect(row.x, row.y, row.w, row.h, hover_radius, pal.hover_bg);
        }
    }

    if state.hover == Some(HitId::Quit) {
        canvas.round_rect(
            layout.quit_rect.left,
            layout.quit_rect.top,
            layout.quit_rect.right - layout.quit_rect.left,
            layout.quit_rect.bottom - layout.quit_rect.top,
            hover_radius,
            pal.red_bg,
        );
    }

    for &div_y in &layout.dividers_y {
        canvas.hline(s(10), w - s(10), div_y, pal.divider);
    }

    // ClearType-текст вертикального списка
    SetBkMode(mem_dc, TRANSPARENT_BK);
    let font_semi = create_font(scale_f(12.5, dpi), 600);
    let font_reg = create_font(scale_f(12.5, dpi), 400);
    let font_quota = create_font(scale_f(11.0, dpi), 600);
    let old_font = SelectObject(mem_dc, font_semi);

    let gutter_w = s(22);
    let draw_gutter_check = |hdc: Hdc, r: WinRect, col: Rgba| {
        draw_text(
            hdc,
            "✓",
            WinRect {
                left: r.left + s(4),
                top: r.top,
                right: r.left + gutter_w,
                bottom: r.bottom,
            },
            col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    };

    let lang = state.snap.lang;

    // 1. Показать окно
    draw_text(
        mem_dc,
        crate::i18n::tr(lang, "Показать окно", "Show Window"),
        WinRect {
            left: layout.show_rect.left + gutter_w + s(2),
            top: layout.show_rect.top,
            right: layout.show_rect.right - s(8),
            bottom: layout.show_rect.bottom,
        },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // 2. Список аккаунтов
    if let Some(nr) = layout.no_accounts_rect {
        SelectObject(mem_dc, font_reg);
        draw_text(
            mem_dc,
            crate::i18n::tr(lang, "Нет аккаунтов", "No accounts"),
            nr,
            pal.muted,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    } else {
        for row in &layout.account_rows {
            let row_rect = WinRect {
                left: row.x,
                top: row.y,
                right: row.x + row.w,
                bottom: row.y + row.h,
            };
            if row.active {
                SelectObject(mem_dc, font_semi);
                draw_gutter_check(mem_dc, row_rect, pal.green);
            } else {
                SelectObject(mem_dc, font_reg);
            }

            let right_reserve = if row.quota_label.is_some() { s(106) } else { s(8) };
            let left_x = row.x + gutter_w + s(2);
            let right_x = row.x + row.w - right_reserve;

            draw_text(
                mem_dc,
                &row.display_name,
                WinRect {
                    left: left_x,
                    top: row.y,
                    right: right_x,
                    bottom: row.y + row.h,
                },
                if row.active { pal.text } else { pal.text_sec },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            if let Some((q_text, min_pct)) = &row.quota_label {
                let qfg = if *min_pct >= 60 {
                    pal.green
                } else if *min_pct >= 20 {
                    pal.amber
                } else {
                    pal.red
                };
                SelectObject(mem_dc, font_quota);
                draw_text(
                    mem_dc,
                    q_text,
                    WinRect {
                        left: right_x,
                        top: row.y,
                        right: row.x + row.w - s(8),
                        bottom: row.y + row.h,
                    },
                    qfg,
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
    }

    // 3. Действия и переключатели
    SelectObject(mem_dc, font_reg);
    draw_text(
        mem_dc,
        if state.snap.busy {
            crate::i18n::tr(lang, "Обновить квоты…", "Refreshing quotas…")
        } else {
            crate::i18n::tr(lang, "Обновить квоты", "Refresh Quotas")
        },
        WinRect {
            left: layout.refresh_rect.left + gutter_w + s(2),
            top: layout.refresh_rect.top,
            right: layout.refresh_rect.right - s(8),
            bottom: layout.refresh_rect.bottom,
        },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    if state.snap.auto_switch {
        SelectObject(mem_dc, font_semi);
        draw_gutter_check(mem_dc, layout.autoswitch_rect, pal.check_accent);
    }
    SelectObject(mem_dc, font_reg);
    draw_text(
        mem_dc,
        crate::i18n::tr(lang, "Автосмена при лимите", "Auto-switch on limit"),
        WinRect {
            left: layout.autoswitch_rect.left + gutter_w + s(2),
            top: layout.autoswitch_rect.top,
            right: layout.autoswitch_rect.right - s(8),
            bottom: layout.autoswitch_rect.bottom,
        },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    if state.snap.autostart {
        SelectObject(mem_dc, font_semi);
        draw_gutter_check(mem_dc, layout.autostart_rect, pal.check_accent);
    }
    SelectObject(mem_dc, font_reg);
    draw_text(
        mem_dc,
        crate::i18n::tr(lang, "Запускать с Windows", "Run with Windows"),
        WinRect {
            left: layout.autostart_rect.left + gutter_w + s(2),
            top: layout.autostart_rect.top,
            right: layout.autostart_rect.right - s(8),
            bottom: layout.autostart_rect.bottom,
        },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // 4. Выход
    let quit_hov = state.hover == Some(HitId::Quit);
    draw_text(
        mem_dc,
        crate::i18n::tr(lang, "Выход", "Exit"),
        WinRect {
            left: layout.quit_rect.left + gutter_w + s(2),
            top: layout.quit_rect.top,
            right: layout.quit_rect.right - s(8),
            bottom: layout.quit_rect.bottom,
        },
        if quit_hov { pal.red } else { pal.text_sec },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    SelectObject(mem_dc, old_font);
    DeleteObject(font_semi);
    DeleteObject(font_reg);
    DeleteObject(font_quota);

    BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem_dc);
    EndPaint(hwnd, &ps);
}

unsafe fn create_font(px_height: i32, weight: i32) -> Hfont {
    let face = wide("Segoe UI");
    CreateFontW(
        -px_height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        CLEARTYPE_QUALITY,
        0,
        face.as_ptr(),
    )
}

unsafe fn draw_text(hdc: Hdc, text: &str, mut rect: WinRect, col: Rgba, flags: u32) {
    let w = wide(text);
    SetTextColor(hdc, col.colorref());
    DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rect, flags);
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w: Wparam,
    l: Lparam,
) -> Lresult {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ACTIVE_POPUP.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    paint_popup(hwnd, st);
                } else {
                    let mut ps: PaintStruct = zeroed();
                    let _ = BeginPaint(hwnd, &mut ps);
                    EndPaint(hwnd, &ps);
                }
            });
            0
        }
        WM_MOUSEMOVE => {
            let mx = (l as i16) as i32;
            let my = ((l >> 16) as i16) as i32;
            let dc = GetDC(hwnd);
            let dpi = if dc != 0 {
                let d = GetDeviceCaps(dc, LOGPIXELSX);
                ReleaseDC(hwnd, dc);
                d.max(96)
            } else {
                96
            };

            let mut need_repaint = false;
            ACTIVE_POPUP.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if !st.tracking_leave {
                        let mut tme = TrackMouseEvent {
                            cb_size: size_of::<TrackMouseEvent>() as u32,
                            dw_flags: TME_LEAVE,
                            hwnd_track: hwnd,
                            dw_hover_time: 0,
                        };
                        TrackMouseEvent(&mut tme);
                        st.tracking_leave = true;
                    }
                    let layout = compute_layout(&st.snap, dpi);
                    let next = layout.hits.iter().find(|h| h.contains(mx, my)).map(|h| h.id);
                    if st.hover != next {
                        st.hover = next;
                        need_repaint = true;
                    }
                }
            });
            if need_repaint {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut need_repaint = false;
            ACTIVE_POPUP.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.tracking_leave = false;
                    if st.hover.take().is_some() {
                        need_repaint = true;
                    }
                }
            });
            if need_repaint {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let mx = (l as i16) as i32;
            let my = ((l >> 16) as i16) as i32;
            let dc = GetDC(hwnd);
            let dpi = if dc != 0 {
                let d = GetDeviceCaps(dc, LOGPIXELSX);
                ReleaseDC(hwnd, dc);
                d.max(96)
            } else {
                96
            };

            let mut close_now = false;
            let mut repaint_now = false;
            let mut pending_show: Option<fn()> = None;
            let mut pending_cmd: Option<(fn(TrayCommand), TrayCommand)> = None;

            ACTIVE_POPUP.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let layout = compute_layout(&st.snap, dpi);
                    if let Some(hit) = layout.hits.iter().find(|h| h.contains(mx, my)) {
                        match hit.id {
                            HitId::ShowWindow => {
                                pending_show = Some(st.on_show);
                                close_now = true;
                            }
                            HitId::Account(ai) => {
                                if !st.snap.busy {
                                    if let Some(acc) = st.snap.accounts.get(ai) {
                                        pending_cmd = Some((
                                            st.on_cmd,
                                            TrayCommand::Switch {
                                                account_id: acc.id.clone(),
                                                target: TARGETS[0].0,
                                            },
                                        ));
                                    }
                                    close_now = true;
                                }
                            }
                            HitId::RefreshQuotas => {
                                pending_cmd = Some((st.on_cmd, TrayCommand::RefreshQuotas));
                                close_now = true;
                            }
                            HitId::ToggleAutoSwitch => {
                                st.snap.auto_switch = !st.snap.auto_switch;
                                pending_cmd = Some((st.on_cmd, TrayCommand::ToggleAutoSwitch));
                                repaint_now = true;
                            }
                            HitId::ToggleAutostart => {
                                st.snap.autostart = !st.snap.autostart;
                                pending_cmd = Some((st.on_cmd, TrayCommand::ToggleAutostart));
                                repaint_now = true;
                            }
                            HitId::Quit => {
                                pending_cmd = Some((st.on_cmd, TrayCommand::Quit));
                                close_now = true;
                            }
                        }
                    }
                }
            });

            if let Some(f) = pending_show {
                f();
            }
            if let Some((f, cmd)) = pending_cmd {
                f(cmd);
            }
            if close_now {
                DestroyWindow(hwnd);
            } else if repaint_now {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            if w == VK_ESCAPE {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_ACTIVATE => {
            if (w & 0xFFFF) == 0 {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            ACTIVE_POPUP.with(|cell| {
                let is_this = cell.borrow().as_ref().is_some_and(|s| s.hwnd == hwnd);
                if is_this {
                    *cell.borrow_mut() = None;
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::TrayAccount;

    #[test]
    fn clamps_popup_inside_monitor_work_area() {
        let work = (0, 0, 1920, 1040);
        let (x, y) = clamp_popup_pos(1915, 1075, LOGICAL_WIDTH, 300, work);
        assert!(x >= 10 && x + LOGICAL_WIDTH <= 1920 - 10);
        assert!(y >= 10 && y + 300 <= 1040 - 10);

        let (x2, y2) = clamp_popup_pos(5, 5, LOGICAL_WIDTH, 300, work);
        assert!(x2 >= 10 && y2 >= 10);
    }

    #[test]
    fn formats_family_quotas_accurately() {
        assert_eq!(
            format_quota_label(Some(76), Some(100)),
            Some(("G 76% · C 100%".to_string(), 76))
        );
        assert_eq!(
            format_quota_label(Some(88), Some(1)),
            Some(("G 88% · C 1%".to_string(), 1))
        );
        assert_eq!(
            format_quota_label(Some(92), None),
            Some(("G 92%".to_string(), 92))
        );
        assert_eq!(format_quota_label(None, None), None);
    }

    #[test]
    fn computes_vertical_menu_hits_for_all_rows() {
        let snap = TraySnapshot {
            accounts: vec![
                TrayAccount {
                    id: "a1".into(),
                    name: "Alice".into(),
                    email: "alice@example.com".into(),
                    gemini_pct: Some(76),
                    claude_pct: Some(100),
                },
                TrayAccount {
                    id: "a2".into(),
                    name: "Bob".into(),
                    email: "bob@example.com".into(),
                    gemini_pct: Some(12),
                    claude_pct: None,
                },
            ],
            active: [None, Some("a2".into()), None],
            autostart: true,
            auto_switch: false,
            busy: false,
            dark_mode: true,
            lang: crate::i18n::Lang::Ru,
        };
        let layout = compute_layout(&snap, 96);
        assert_eq!(layout.width, LOGICAL_WIDTH);
        assert_eq!(layout.account_rows.len(), 2);
        assert!(!layout.account_rows[0].active);
        assert!(layout.account_rows[1].active);
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::ShowWindow)));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::Account(0))));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::Account(1))));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::RefreshQuotas)));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::ToggleAutoSwitch)));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::ToggleAutostart)));
        assert!(layout.hits.iter().any(|h| matches!(h.id, HitId::Quit)));
    }
}
