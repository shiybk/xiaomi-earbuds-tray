use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HALFTONE,
    HBITMAP, HDC, HGDIOBJ, HPALETTE, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapEncoderNoCache, WICBitmapIgnoreAlpha,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, INITCOMMONCONTROLSEX, ICC_WIN95_CLASSES, TTDT_INITIAL, TTDT_RESHOW,
    TTF_IDISHWND, TTF_SUBCLASS, TTF_TRANSPARENT, TTM_ADDTOOLW, TTM_POP, TTM_SETDELAYTIME,
    TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TOOLTIPS_CLASSW,
    TTTOOLINFOW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, KillTimer,
    LoadCursorW, LoadIconW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    TrackPopupMenu,
    UnhookWindowsHookEx, CW_USEDEFAULT, GWLP_USERDATA, HHOOK, HICON, HWND_TOPMOST, IDC_ARROW,
    IDI_APPLICATION, IMAGE_ICON, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSLLHOOKSTRUCT,
    SM_CXSMICON, SM_CYSMICON, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOW, TPM_RETURNCMD, TPM_RIGHTBUTTON, WH_MOUSE_LL, WM_ACTIVATE, WM_CAPTURECHANGED,
    WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOUSEWHEEL, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_EX_NOACTIVATE,
    WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::audio::{AudioService, AudioSnapshot};
use crate::bluetooth::BluetoothLink;
use crate::common::{
    mac_to_hex, to_wide_null, APP_TITLE, PANEL_CLASS, WM_APP_AUDIO_CHANGED, WM_APP_AUTO_POPUP,
    WM_APP_CMD_RESULT, WM_APP_DISMISS_PANEL, WM_APP_LINK_UPDATED, WM_APP_TOGGLE_PANEL,
    WM_APP_TRAY,
};
use crate::config::{is_autostart_enabled, save_anc_state, PersistedConfig};
use crate::protocol::{
    anc_level_label, eq_mode_label, transport_label, HeadsetSnapshot, LinkState, PairedDevice,
    TransportKind,
};

use super::anim::{clamp01, ease_out_cubic, lerp, Spring};
use super::artwork::{
    draw_airpods_stage, draw_glyph, draw_header_emblem, draw_mini_battery_device,
};
use super::d2d::{inflate_rect, mat_scale_at, mat_translation, mat_mul, pt, pt_in_rect, rect_f, D2dResources};
use super::theme::{
    query_system_ui_prefs, resolve_theme, rgba, with_alpha, Metrics, SystemUiPrefs, ThemeMode,
    ThemeTokens,
};

const ID_TRAY_ICON: u32 = 1;
const TIMER_ANIM: usize = 101;
const TIMER_AUTO_DISMISS: usize = 102;
const TIMER_TOAST: usize = 103;
const TIMER_SLEEP: usize = 104;

const IDM_OPEN: usize = 1001;
const IDM_SLEEP_0: usize = 1010;
const IDM_SLEEP_15: usize = 1011;
const IDM_SLEEP_30: usize = 1012;
const IDM_SLEEP_60: usize = 1013;
const IDM_THEME_AUTO: usize = 1016;
const IDM_THEME_LIGHT: usize = 1017;
const IDM_THEME_DARK: usize = 1018;
const IDM_AUTO_POPUP: usize = 1019;
const IDM_AUTOSTART: usize = 1020;
const IDM_DIAG: usize = 1030;
const IDM_REDISCOVER: usize = 1031;
const IDM_QUIT: usize = 1040;
const IDM_DEV_BASE: usize = 1100;

static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_CARD_RECT: std::sync::Mutex<RECT> = std::sync::Mutex::new(RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
});
static HOOK_GRACE_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static START_INSTANT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn steady_ms() -> i64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    ProximityCard,
    ControlMain,
    ControlSub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitKind {
    None,
    ProximityCard,
    CoverArt,
    MuteBtn,
    VolumeTrack,
    AncBadge,
    NavToSub,
    BackBtn,
    AncLevelPill,
    EqPill,
    GameToggle,
    MultipointToggle,
    DevItem,
}

#[derive(Clone)]
struct HitZone {
    kind: HitKind,
    rect: D2D_RECT_F,
    index: i32,
    dev_mac: u64,
    interactive: bool,
    enabled: bool,
    circular: bool,
    tooltip: String,
}

// 3-pass separable O(N) box blur
fn box_blur_3passes(bgra: &mut [u8], w: usize, h: usize, radius: usize) {
    if w <= 2 || h <= 2 || radius < 1 {
        return;
    }
    let mut tmp = vec![0u8; bgra.len()];
    let win = (radius * 2 + 1) as i32;

    for _ in 0..3 {
        // Horizontal pass
        for y in 0..h {
            let row = y * w * 4;
            let (mut sb, mut sg, mut sr) = (0i32, 0i32, 0i32);
            for k in -(radius as i32)..=(radius as i32) {
                let x = k.clamp(0, (w - 1) as i32) as usize;
                let p = row + x * 4;
                sb += bgra[p] as i32;
                sg += bgra[p + 1] as i32;
                sr += bgra[p + 2] as i32;
            }
            for x in 0..w {
                let o = row + x * 4;
                tmp[o] = (sb / win) as u8;
                tmp[o + 1] = (sg / win) as u8;
                tmp[o + 2] = (sr / win) as u8;
                tmp[o + 3] = 255;
                let xa = (x as i32 + radius as i32 + 1).clamp(0, (w - 1) as i32) as usize;
                let xs = (x as i32 - radius as i32).clamp(0, (w - 1) as i32) as usize;
                sb += bgra[row + xa * 4] as i32 - bgra[row + xs * 4] as i32;
                sg += bgra[row + xa * 4 + 1] as i32 - bgra[row + xs * 4 + 1] as i32;
                sr += bgra[row + xa * 4 + 2] as i32 - bgra[row + xs * 4 + 2] as i32;
            }
        }
        // Vertical pass
        for x in 0..w {
            let (mut sb, mut sg, mut sr) = (0i32, 0i32, 0i32);
            for k in -(radius as i32)..=(radius as i32) {
                let y = k.clamp(0, (h - 1) as i32) as usize;
                let p = (y * w + x) * 4;
                sb += tmp[p] as i32;
                sg += tmp[p + 1] as i32;
                sr += tmp[p + 2] as i32;
            }
            for y in 0..h {
                let o = (y * w + x) * 4;
                bgra[o] = (sb / win) as u8;
                bgra[o + 1] = (sg / win) as u8;
                bgra[o + 2] = (sr / win) as u8;
                bgra[o + 3] = 255;
                let ya = (y as i32 + radius as i32 + 1).clamp(0, (h - 1) as i32) as usize;
                let ys = (y as i32 - radius as i32).clamp(0, (h - 1) as i32) as usize;
                let pa = (ya * w + x) * 4;
                let ps = (ys * w + x) * 4;
                sb += tmp[pa] as i32 - tmp[ps] as i32;
                sg += tmp[pa + 1] as i32 - tmp[ps + 1] as i32;
                sr += tmp[pa + 2] as i32 - tmp[ps + 2] as i32;
            }
        }
    }
}

struct DibSurface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut c_void,
    w: i32,
    h: i32,
}

impl DibSurface {
    fn new() -> Self {
        Self {
            dc: HDC::default(),
            bmp: HBITMAP::default(),
            old: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    fn ensure(&mut self, pw: i32, ph: i32) -> bool {
        if !self.dc.is_invalid() && !self.bmp.is_invalid() && self.w == pw && self.h == ph {
            return true;
        }
        self.release();
        unsafe {
            let sdc = GetDC(HWND::default());
            let dc = CreateCompatibleDC(sdc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: pw,
                    biHeight: -ph, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(sdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
            ReleaseDC(HWND::default(), sdc);
            let Ok(bmp) = bmp else {
                if !dc.is_invalid() {
                    let _ = DeleteDC(dc);
                }
                return false;
            };
            let old = SelectObject(dc, bmp);
            self.dc = dc;
            self.bmp = bmp;
            self.old = old;
            self.bits = bits;
            self.w = pw;
            self.h = ph;
            true
        }
    }

    fn release(&mut self) {
        unsafe {
            if !self.dc.is_invalid() {
                if !self.old.is_invalid() {
                    SelectObject(self.dc, self.old);
                }
                if !self.bmp.is_invalid() {
                    let _ = DeleteObject(self.bmp);
                }
                let _ = DeleteDC(self.dc);
            }
        }
        self.dc = HDC::default();
        self.bmp = HBITMAP::default();
        self.old = HGDIOBJ::default();
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        self.release();
    }
}

fn save_dib_to_png(bmp: HBITMAP, pw: i32, ph: i32, out_path: &str) -> bool {
    unsafe {
        let Ok(wic): Result<IWICImagingFactory, _> =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(wbmp) = wic.CreateBitmapFromHBITMAP(bmp, HPALETTE::default(), WICBitmapIgnoreAlpha)
        else {
            return false;
        };
        let Ok(stream) = wic.CreateStream() else {
            return false;
        };
        let wpath = to_wide_null(out_path);
        // GENERIC_WRITE = 0x40000000
        if stream
            .InitializeFromFilename(PCWSTR(wpath.as_ptr()), 0x40000000)
            .is_err()
        {
            return false;
        }
        let Ok(enc) = wic.CreateEncoder(
            &windows::Win32::Graphics::Imaging::GUID_ContainerFormatPng,
            std::ptr::null(),
        ) else {
            return false;
        };
        if enc.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut frm = None;
        if enc.CreateNewFrame(&mut frm, std::ptr::null_mut()).is_err() {
            return false;
        }
        let Some(frm) = frm else {
            return false;
        };
        if frm.Initialize(None).is_err() {
            return false;
        }
        if frm.SetSize(pw as u32, ph as u32).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        let _ = frm.SetPixelFormat(&mut fmt);
        if frm.WriteSource(&wbmp, std::ptr::null()).is_err() {
            return false;
        }
        frm.Commit().is_ok() && enc.Commit().is_ok()
    }
}

pub struct PanelCallbacks {
    pub link: Rc<RefCell<BluetoothLink>>,
    pub audio: Rc<RefCell<AudioService>>,
    pub cfg: Rc<RefCell<PersistedConfig>>,
    pub on_quit: Box<dyn Fn()>,
    pub on_set_sleep: Box<dyn Fn(i32)>,
    pub on_get_sleep_left: Box<dyn Fn() -> i32>,
    pub on_toggle_autostart: Box<dyn Fn()>,
    pub on_show_diagnostics: Box<dyn Fn()>,
}

struct PanelInner {
    hinst: HINSTANCE,
    hwnd: HWND,
    tooltip_hwnd: HWND,
    cbs: PanelCallbacks,

    d2d: Option<D2dResources>,
    dib: DibSurface,
    bg_bmp: Option<ID2D1Bitmap>,
    bg_strip_top_dip: f32,
    bg_strip_h_dip: f32,
    bg_bmp_w_px: f32,
    bg_bmp_h_px: f32,

    dpi: f32,
    card_x_px: i32,
    anchor_bottom_px: i32,
    work_rect_px: RECT,
    canvas_h_dip: f32,

    visible: bool,
    hiding: bool,
    tray_added: bool,
    tray_icon: HICON,
    last_tip: String,
    active_tooltip: String,
    ui_prefs: SystemUiPrefs,

    // View & interaction state
    view_mode: ViewMode,
    dragging_vol: bool,
    hover_kind: HitKind,
    hover_idx: i32,
    pressed_kind: HitKind,
    pressed_idx: i32,
    focus_kind: HitKind,
    focus_idx: i32,
    hits: Vec<HitZone>,

    // Spring animations
    popup_spring: Spring,
    height_spring: Spring,
    sub_spring: Spring,
    vol_spring: Spring,
    batt_springs: [Spring; 3],
    lid_playing: bool,
    lid_start_ms: i64,
    lid_static_t: Option<f32>,
    last_anim_ms: i64,

    // Feedback shake & toast
    shaking: bool,
    shake_start_ms: i64,
    toast_text: String,
    toast_until_ms: i64,

    // Click-away hook & proximity replay state
    mouse_hook: HHOOK,
    dismissed_at_ms: i64,
    activated_at_ms: i64,
    was_active: bool,
    prox_is_manual_replay: bool,
    prox_shown_at_ms: i64,
    prox_entry_cursor: (f32, f32),
}

impl PanelInner {
    fn current_theme_mode(&self) -> ThemeMode {
        ThemeMode::from_i32(self.cbs.cfg.borrow().theme_mode)
    }

    fn anc_mode_to_idx(m: i32) -> i32 {
        match m {
            1 => 0,
            2 => 1,
            _ => 2,
        }
    }

    fn idx_to_anc_mode(idx: i32) -> i32 {
        match idx {
            0 => 1,
            1 => 2,
            _ => 0,
        }
    }

    fn has_sub_content(hs: &HeadsetSnapshot, paired_count: usize) -> bool {
        hs.cap_anc_level || hs.cap_eq || hs.cap_game || hs.cap_multipoint || paired_count >= 2
    }

    fn compute_proximity_height() -> f32 {
        Metrics::PAD_TOP + 46.0 + Metrics::PROX_STAGE_H + 18.0 + 50.0 + Metrics::PAD_BOTTOM + 14.0
    }

    fn compute_main_height(hs: &HeadsetSnapshot, paired_count: usize) -> f32 {
        let mut h = Metrics::PAD_TOP + Metrics::HEADER_H;
        h += Metrics::GAP_SECTION + Metrics::BATT_TRAY_H;
        h += Metrics::GAP_SECTION + Metrics::VOL_BLOCK_H;
        let show_anc =
            hs.cap_anc || hs.state == LinkState::Offline || hs.transport == TransportKind::None;
        if show_anc {
            h += Metrics::GAP_SECTION + Metrics::ANC_TRAY_H;
        }
        if Self::has_sub_content(hs, paired_count) {
            h += Metrics::GAP_SECTION + Metrics::NAV_ROW_H;
        }
        h += Metrics::PAD_BOTTOM;
        h
    }

    fn compute_sub_height(hs: &HeadsetSnapshot, paired_count: usize) -> f32 {
        let mut h = Metrics::PAD_TOP + Metrics::SUB_HEADER_H + 10.0;
        if hs.cap_anc_level && (hs.anc_mode == 1 || hs.anc_mode == 2) {
            h += 20.0 + Metrics::MINI_SEG_H + 12.0;
        }
        if hs.cap_eq {
            h += 20.0 + Metrics::MINI_SEG_H + 12.0;
        }
        let toggles = usize::from(hs.cap_game) + usize::from(hs.cap_multipoint);
        if toggles > 0 {
            h += toggles as f32 * Metrics::TOGGLE_ROW_H + 10.0;
        }
        let rows = paired_count.min(4);
        if rows > 0 {
            h += 20.0 + rows as f32 * Metrics::DEV_ROW_H + 10.0;
        }
        h += Metrics::PAD_BOTTOM;
        h.max(200.0)
    }

    fn target_height(&self, hs: &HeadsetSnapshot, paired_count: usize) -> f32 {
        match self.view_mode {
            ViewMode::ProximityCard => Self::compute_proximity_height(),
            ViewMode::ControlMain => Self::compute_main_height(hs, paired_count),
            ViewMode::ControlSub => Self::compute_sub_height(hs, paired_count),
        }
    }

    fn init_d2d(&mut self) -> bool {
        if self.d2d.is_some() {
            return true;
        }
        self.d2d = D2dResources::new();
        self.d2d.is_some()
    }

    fn release_d2d(&mut self) {
        self.bg_bmp = None;
        self.d2d = None;
        self.dib.release();
    }

    fn ensure_tooltip_window(&mut self) {
        if !self.tooltip_hwnd.is_invalid() && self.tooltip_hwnd.0 as isize != 0 {
            return;
        }
        unsafe {
            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_WIN95_CLASSES,
            };
            let _ = InitCommonControlsEx(&icc);
            let cls = TOOLTIPS_CLASSW;
            let Ok(tt) = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                cls,
                PCWSTR::null(),
                WS_POPUP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                self.hwnd,
                None,
                self.hinst,
                None,
            ) else {
                return;
            };
            let _ = SetWindowPos(tt, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = PostMessageW(tt, TTM_SETMAXTIPWIDTH, WPARAM(0), LPARAM(280));
            let _ = PostMessageW(tt, TTM_SETDELAYTIME, WPARAM(TTDT_INITIAL as usize), LPARAM(420));
            let _ = PostMessageW(tt, TTM_SETDELAYTIME, WPARAM(TTDT_RESHOW as usize), LPARAM(120));

            let empty = to_wide_null("");
            let ti = TTTOOLINFOW {
                cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_SUBCLASS | TTF_IDISHWND | TTF_TRANSPARENT,
                hwnd: self.hwnd,
                uId: self.hwnd.0 as usize,
                lpszText: PWSTR(empty.as_ptr() as *mut u16),
                ..Default::default()
            };
            let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                tt,
                TTM_ADDTOOLW,
                WPARAM(0),
                LPARAM((&ti as *const TTTOOLINFOW) as isize),
            );
            self.tooltip_hwnd = tt;
        }
    }

    fn update_hover_tooltip(&mut self, tip: &str) {
        if self.tooltip_hwnd.is_invalid() || self.tooltip_hwnd.0 as isize == 0 {
            return;
        }
        if tip == self.active_tooltip {
            return;
        }
        self.active_tooltip = tip.to_string();
        let w = to_wide_null(&self.active_tooltip);
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            hwnd: self.hwnd,
            uId: self.hwnd.0 as usize,
            lpszText: PWSTR(w.as_ptr() as *mut u16),
            ..Default::default()
        };
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                self.tooltip_hwnd,
                TTM_UPDATETIPTEXTW,
                WPARAM(0),
                LPARAM((&ti as *const TTTOOLINFOW) as isize),
            );
            if self.active_tooltip.is_empty() {
                let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                    self.tooltip_hwnd,
                    TTM_POP,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn capture_backdrop_strip(&mut self) {
        self.bg_bmp = None;
        self.ui_prefs = query_system_ui_prefs();
        if !self.ui_prefs.transparency_enabled || self.ui_prefs.high_contrast {
            return;
        }

        let scale = self.dpi / 96.0;
        let max_strip_dip = 540.0_f32;
        let cw = (Metrics::CARD_W * scale).round().max(16.0) as i32;
        let max_ch = (max_strip_dip * scale).round().max(16.0) as i32;
        let strip_top_px = (self.anchor_bottom_px - max_ch).max(self.work_rect_px.top);
        let strip_h_px = (self.anchor_bottom_px - strip_top_px).max(16);

        self.bg_strip_top_dip = strip_top_px as f32 / scale;
        self.bg_strip_h_dip = strip_h_px as f32 / scale;

        let bw = (cw / 2).max(8);
        let bh = (strip_h_px / 2).max(8);

        let mut tmp = DibSurface::new();
        if !tmp.ensure(bw, bh) {
            return;
        }
        unsafe {
            let sdc = GetDC(HWND::default());
            SetStretchBltMode(tmp.dc, HALFTONE);
            let _ = StretchBlt(
                tmp.dc,
                0,
                0,
                bw,
                bh,
                sdc,
                self.card_x_px,
                strip_top_px,
                cw,
                strip_h_px,
                SRCCOPY,
            );
            ReleaseDC(HWND::default(), sdc);
        }

        let total = (bw * bh * 4) as usize;
        let mut px = vec![0u8; total];
        unsafe {
            std::ptr::copy_nonoverlapping(tmp.bits.cast::<u8>(), px.as_mut_ptr(), total);
        }
        box_blur_3passes(&mut px, bw as usize, bh as usize, 9);

        if let Some(ref d2d) = self.d2d {
            self.bg_bmp = d2d.create_bgra_bitmap(bw as u32, bh as u32, &px);
            self.bg_bmp_w_px = bw as f32;
            self.bg_bmp_h_px = bh as f32;
        }
    }

    fn has_low_batt_pulse(&self, hs: &HeadsetSnapshot) -> bool {
        self.visible
            && self.ui_prefs.animations_enabled
            && hs.state == LinkState::Live
            && ((0..=10).contains(&hs.batt_l)
                || (0..=10).contains(&hs.batt_r)
                || (0..=10).contains(&hs.batt_c))
    }

    fn sync_targets(&mut self, hs: &HeadsetSnapshot, au: &AudioSnapshot, paired_count: usize) {
        self.height_spring.target = self.target_height(hs, paired_count);
        self.sub_spring.target = if self.view_mode == ViewMode::ControlSub {
            1.0
        } else {
            0.0
        };
        self.vol_spring.target = if au.muted { 0.0 } else { (au.volume as f32 / 100.0).clamp(0.0, 1.0) };
        let vals = [hs.batt_l, hs.batt_c, hs.batt_r];
        for i in 0..3 {
            self.batt_springs[i].target = if vals[i] >= 0 {
                (vals[i] as f32 / 100.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        if !self.ui_prefs.animations_enabled {
            self.popup_spring.snap(if self.hiding { 0.0 } else { 1.0 });
            self.height_spring.snap(self.height_spring.target);
            self.sub_spring.snap(self.sub_spring.target);
            self.vol_spring.snap(self.vol_spring.target);
            for s in &mut self.batt_springs {
                s.snap(s.target);
            }
            self.lid_playing = false;
        }
    }

    fn ensure_anim_timer(&self, hs: &HeadsetSnapshot) {
        if self.hwnd.0 as isize == 0 {
            return;
        }
        let need = self.visible
            && self.ui_prefs.animations_enabled
            && (self.hiding
                || self.popup_spring.is_active()
                || self.height_spring.is_active()
                || self.sub_spring.is_active()
                || self.vol_spring.is_active()
                || self.batt_springs.iter().any(|s| s.is_active())
                || self.lid_playing
                || self.shaking
                || self.has_low_batt_pulse(hs));
        unsafe {
            if need {
                SetTimer(self.hwnd, TIMER_ANIM, 16, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }

    fn render_glass_card(
        d2d: &D2dResources,
        card: D2D_RECT_F,
        theme: &ThemeTokens,
        bg_bmp: Option<&ID2D1Bitmap>,
        bg_strip_top_dip: f32,
        bg_strip_h_dip: f32,
        bg_bmp_w_px: f32,
        bg_bmp_h_px: f32,
        card_y_dip: f32,
        full_bg: bool,
    ) {
        let card_h = card.bottom - card.top;
        // 1. Smooth 12-layer continuous Gaussian-like drop shadow (no banding rings)
        if !theme.high_contrast {
            let mul = if theme.is_dark { 1.9 } else { 1.0 };
            for step in 1..=12 {
                let t = step as f32 / 12.0;
                let grow = 1.0 + t * 17.5;
                let dy = 0.8 + t * 7.2;
                let al = 0.026 * (1.0 - t).powf(1.75) * mul;
                let sr = rect_f(
                    card.left - grow,
                    card.top - grow + dy,
                    card.right + grow,
                    card.bottom + grow + dy,
                );
                d2d.fill_round_rect(sr, Metrics::CARD_R + grow, with_alpha(theme.shadow, al.min(0.18)));
            }
        }

        // 2. Rounded glass body clip
        d2d.with_rounded_clip(card, Metrics::CARD_R, 1.0, || {
            if theme.use_blur {
                if let Some(bmp) = bg_bmp {
                    if full_bg {
                        d2d.draw_bitmap(bmp, card, None);
                    } else if bg_strip_h_dip > 1.0 && bg_bmp_h_px > 1.0 {
                        let rel_top = (card_y_dip - bg_strip_top_dip).max(0.0);
                        let src_top = ((rel_top / bg_strip_h_dip) * bg_bmp_h_px)
                            .clamp(0.0, (bg_bmp_h_px - 2.0).max(0.0));
                        let src_bot = (((rel_top + card_h) / bg_strip_h_dip) * bg_bmp_h_px)
                            .clamp(src_top + 1.0, bg_bmp_h_px);
                        d2d.draw_bitmap(bmp, card, Some(rect_f(0.0, src_top, bg_bmp_w_px, src_bot)));
                    } else {
                        d2d.draw_bitmap(bmp, card, None);
                    }
                } else {
                    d2d.fill_rect(card, theme.card_fallback);
                }
            } else {
                d2d.fill_rect(card, theme.card_fallback);
            }

            // Frosted veil gradient
            let vstops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: theme.veil_top },
                D2D1_GRADIENT_STOP { position: 0.52, color: theme.veil_mid },
                D2D1_GRADIENT_STOP { position: 1.0, color: theme.veil_bot },
            ];
            d2d.fill_linear_grad_rect(card, pt(card.left, card.top), pt(card.left, card.bottom), &vstops);

            // Top specular sheen
            if !theme.high_contrast {
                let sstops = [
                    D2D1_GRADIENT_STOP { position: 0.0, color: theme.specular_top },
                    D2D1_GRADIENT_STOP { position: 0.55, color: with_alpha(theme.specular_top, 0.16) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.specular_top, 0.0) },
                ];
                d2d.fill_radial_grad_rect(
                    card,
                    card.left + Metrics::CARD_W * 0.30,
                    card.top + 4.0,
                    Metrics::CARD_W * 0.90,
                    card_h * 0.62,
                    &sstops,
                );
            }
        });

        // 3. Outer & inner bevel rims
        d2d.stroke_round_rect(
            inflate_rect(card, -0.5),
            Metrics::CARD_R,
            theme.outer_rim,
            if theme.high_contrast { 1.5 } else { 1.0 },
        );
        if !theme.high_contrast {
            d2d.stroke_round_rect(
                inflate_rect(card, -1.4),
                Metrics::CARD_R - 1.0,
                theme.inner_rim,
                1.1,
            );
        }
    }

    fn draw_battery_ring_item(
        d2d: &D2dResources,
        theme: &ThemeTokens,
        kind: usize,
        cx: f32,
        ring_cy: f32,
        val: i32,
        anim_frac: f32,
        charging: bool,
        live: bool,
        pulse_v: f32,
    ) {
        let radius = 21.0;
        let stroke = 3.8;
        let op = if live { 1.0 } else { 0.58 };
        let low20 = (0..=20).contains(&val);
        let low10 = (0..=10).contains(&val);

        // Background track ring
        d2d.stroke_ellipse(
            cx,
            ring_cy,
            radius,
            radius,
            with_alpha(theme.batt_track, op * if val < 0 { 0.65 } else { 1.0 }),
            stroke,
        );

        // Foreground progress arc (starts at 12 o'clock = -PI/2)
        if val >= 0 && anim_frac > 0.004 {
            let color = if low10 {
                with_alpha(theme.batt_red, op * pulse_v)
            } else if low20 {
                with_alpha(theme.batt_amber, op)
            } else {
                with_alpha(theme.batt_green, op)
            };
            let start = -std::f32::consts::FRAC_PI_2;
            let end = start + std::f32::consts::TAU * anim_frac.clamp(0.0, 1.0);
            d2d.draw_arc(cx, ring_cy, radius, radius, start, end, color, stroke);
        }

        // Center mini device silhouette
        draw_mini_battery_device(d2d, theme, kind, cx, ring_cy, op);

        // Charging bolt badge on top-right edge of ring
        if charging && val >= 0 {
            let bx = cx + 16.5;
            let by = ring_cy - 15.0;
            d2d.fill_ellipse(
                bx,
                by,
                7.2,
                7.2,
                if theme.is_dark { rgba(34, 36, 44, 0.96) } else { rgba(255, 255, 255, 0.98) },
            );
            draw_glyph(
                d2d,
                "bolt",
                rect_f(bx - 5.2, by - 5.2, bx + 5.2, by + 5.2),
                with_alpha(theme.batt_green, op),
                1.5,
            );
        }

        // Readout below ring
        let text = if val < 0 {
            "—".to_string()
        } else {
            format!("{val}%")
        };
        let tcol = if val < 0 {
            with_alpha(theme.ink_muted, op)
        } else if low10 {
            with_alpha(theme.batt_red, op * pulse_v)
        } else if low20 {
            with_alpha(theme.batt_amber, op)
        } else {
            with_alpha(theme.ink_primary, op)
        };
        d2d.draw_text_tabular(
            &text,
            &d2d.tf_batt,
            rect_f(cx - 38.0, ring_cy + radius + 5.0, cx + 38.0, ring_cy + radius + 24.0),
            tcol,
        );
    }

    fn render_proximity_view(
        &mut self,
        d2d: &D2dResources,
        theme: &ThemeTokens,
        hs: &HeadsetSnapshot,
        x0: f32,
        w_in: f32,
        y_top: f32,
        lid_t: f32,
        pulse_v: f32,
    ) {
        let card_rc = rect_f(
            x0 - Metrics::PAD_X,
            y_top - Metrics::PAD_TOP,
            x0 + w_in + Metrics::PAD_X,
            y_top + Metrics::PROX_STAGE_H + Metrics::PROX_BATT_H + 54.0,
        );
        self.hits.push(HitZone {
            kind: HitKind::ProximityCard,
            rect: card_rc,
            index: 0,
            dev_mac: 0,
            interactive: true,
            enabled: true,
            circular: false,
            tooltip: "点击展开完整控制面板".to_string(),
        });

        let title = if !hs.name.is_empty() {
            hs.name.as_str()
        } else {
            "蓝牙耳机"
        };
        d2d.draw_text(
            title,
            &d2d.tf_prox_title,
            rect_f(x0, y_top, x0 + w_in, y_top + 24.0),
            theme.ink_primary,
        );

        let sub = if hs.state == LinkState::Live {
            "已连接 · 悬停或点击展开控制"
        } else {
            "正在连接…"
        };
        d2d.draw_text(
            sub,
            &d2d.tf_sub_center,
            rect_f(x0, y_top + 21.0, x0 + w_in, y_top + 38.0),
            theme.ink_muted,
        );

        let low_any = (0..=20).contains(&hs.batt_l)
            || (0..=20).contains(&hs.batt_r)
            || (0..=20).contains(&hs.batt_c);
        let stage_top = y_top + 46.0;
        draw_airpods_stage(
            d2d,
            theme,
            x0 + w_in * 0.5,
            stage_top,
            lid_t,
            hs.state == LinkState::Live,
            low_any,
        );

        // Three iOS battery rings at bottom
        let ring_cy = stage_top + Metrics::PROX_STAGE_H + 18.0;
        let col_w = w_in / 3.0;
        let items = [
            (0usize, hs.batt_l, hs.chg_l, self.batt_springs[0].pos),
            (1usize, hs.batt_c, hs.chg_c, self.batt_springs[1].pos),
            (2usize, hs.batt_r, hs.chg_r, self.batt_springs[2].pos),
        ];
        for (i, (kind, val, chg, frac)) in items.into_iter().enumerate() {
            let cx = x0 + col_w * (i as f32 + 0.5);
            let sweep = clamp01((lid_t - 0.15) / 0.65);
            Self::draw_battery_ring_item(
                d2d,
                theme,
                kind,
                cx,
                ring_cy,
                val,
                frac * ease_out_cubic(sweep),
                chg,
                hs.state == LinkState::Live,
                pulse_v,
            );
        }
    }

    fn render_main_view(
        &mut self,
        d2d: &D2dResources,
        theme: &ThemeTokens,
        hs: &HeadsetSnapshot,
        au: &AudioSnapshot,
        paired_count: usize,
        x0: f32,
        w_in: f32,
        mut y: f32,
        sleep_left_min: i32,
        pulse_v: f32,
        shake_x: f32,
        register_hits: bool,
    ) {
        let live = hs.state == LinkState::Live;

        // 1. Header row (44x44 3D earbuds emblem + device name + status + badges)
        let art_rc = rect_f(x0, y + 2.0, x0 + 44.0, y + 46.0);
        let art_hov = self.hover_kind == HitKind::CoverArt;
        let art_prs = self.pressed_kind == HitKind::CoverArt;
        let draw_art = if art_prs { inflate_rect(art_rc, -1.0) } else { art_rc };
        draw_header_emblem(d2d, theme, draw_art, art_hov);
        if register_hits {
            self.hits.push(HitZone {
                kind: HitKind::CoverArt,
                rect: art_rc,
                index: 0,
                dev_mac: 0,
                interactive: true,
                enabled: true,
                circular: false,
                tooltip: "点击重播开盖动画".to_string(),
            });
        }

        let tx = art_rc.right + 12.0;
        let mut right_edge = x0 + w_in;

        // Micro badges (sleep timer & codec/transport)
        if sleep_left_min > 0 {
            let txt = format!("{sleep_left_min}m");
            let bw = (txt.len() as f32 * 6.5 + 24.0).max(44.0);
            let brc = rect_f(right_edge - bw, y + 25.0, right_edge, y + 43.0);
            d2d.fill_round_rect(brc, Metrics::MICRO_R, theme.sleep_bg);
            d2d.stroke_round_rect(brc, Metrics::MICRO_R, theme.sleep_border, 0.85);
            draw_glyph(
                d2d,
                "moon",
                rect_f(brc.left + 4.5, brc.top + 3.5, brc.left + 15.5, brc.bottom - 3.5),
                theme.sleep_fg,
                1.5,
            );
            d2d.draw_text(
                &txt,
                &d2d.tf_micro,
                rect_f(brc.left + 14.0, brc.top, brc.right - 3.0, brc.bottom),
                theme.sleep_fg,
            );
            right_edge -= bw + 6.0;
        }

        let badge = if live {
            if !hs.codec_name.is_empty() {
                hs.codec_name.as_str()
            } else {
                transport_label(hs.transport)
            }
        } else {
            ""
        };
        if !badge.is_empty() {
            let bw = (badge.len() as f32 * 6.4 + 14.0).max(36.0);
            let brc = rect_f(right_edge - bw, y + 25.0, right_edge, y + 43.0);
            d2d.fill_round_rect(brc, Metrics::MICRO_R, theme.chip_bg);
            d2d.stroke_round_rect(brc, Metrics::MICRO_R, theme.chip_border, 0.85);
            d2d.draw_text(badge, &d2d.tf_micro, brc, theme.ink_secondary);
            right_edge -= bw + 6.0;
        }

        let dev_title = if !hs.name.is_empty() {
            hs.name.as_str()
        } else if !au.display_name.is_empty() {
            au.display_name.as_str()
        } else {
            "蓝牙耳机"
        };
        d2d.draw_text(
            dev_title,
            &d2d.tf_title,
            rect_f(tx, y + 3.0, x0 + w_in, y + 25.0),
            theme.ink_primary,
        );

        let dot_col = if live {
            theme.status_live
        } else if hs.acl_connected || hs.state == LinkState::Connecting {
            theme.status_connecting
        } else {
            theme.status_offline
        };
        d2d.fill_ellipse(tx + 3.5, y + 34.0, 3.3, 3.3, dot_col);
        let sub_str = if live {
            "已连接"
        } else if hs.acl_connected {
            "已连接 · 建立控制通道…"
        } else if hs.state == LinkState::Connecting {
            "正在连接耳机…"
        } else {
            "未连接"
        };
        if right_edge > tx + 20.0 {
            d2d.draw_text(
                sub_str,
                &d2d.tf_sub,
                rect_f(tx + 12.0, y + 24.0, right_edge, y + 44.0),
                theme.ink_secondary,
            );
        }

        y += Metrics::HEADER_H + Metrics::GAP_SECTION;

        // 2. iOS Three-Ring Battery Tray
        let batt_rc = rect_f(x0, y, x0 + w_in, y + Metrics::BATT_TRAY_H);
        d2d.fill_round_rect(batt_rc, Metrics::TRAY_R, theme.tray_bg);
        d2d.stroke_round_rect(batt_rc, Metrics::TRAY_R, theme.tray_border, 0.9);
        let col_w = w_in / 3.0;
        let ring_cy = batt_rc.top + 33.0;
        let items = [
            (0usize, hs.batt_l, hs.chg_l, self.batt_springs[0].pos),
            (1usize, hs.batt_c, hs.chg_c, self.batt_springs[1].pos),
            (2usize, hs.batt_r, hs.chg_r, self.batt_springs[2].pos),
        ];
        for (i, (kind, val, chg, frac)) in items.into_iter().enumerate() {
            let cx = x0 + col_w * (i as f32 + 0.5);
            Self::draw_battery_ring_item(d2d, theme, kind, cx, ring_cy, val, frac, chg, live, pulse_v);
        }
        y += Metrics::BATT_TRAY_H + Metrics::GAP_SECTION;

        // 3. macOS Thick Pill Volume Slider
        d2d.draw_text(
            "声音",
            &d2d.tf_section,
            rect_f(x0 + 4.0, y, x0 + 80.0, y + 18.0),
            theme.ink_primary,
        );
        let v_label = if au.muted {
            "已静音".to_string()
        } else {
            format!("{}%", au.volume)
        };
        d2d.draw_text_tabular(
            &v_label,
            &d2d.tf_micro_lead,
            rect_f(x0 + w_in - 64.0, y, x0 + w_in - 4.0, y + 18.0),
            if au.muted { theme.ink_muted } else { theme.ink_secondary },
        );

        let pill_rc = rect_f(x0, y + 21.0, x0 + w_in, y + 21.0 + Metrics::VOL_PILL_H);
        let pill_r = Metrics::VOL_PILL_H * 0.5;
        let mute_rc = rect_f(pill_rc.left, pill_rc.top, pill_rc.left + 34.0, pill_rc.bottom);
        if register_hits {
            self.hits.push(HitZone {
                kind: HitKind::MuteBtn,
                rect: mute_rc,
                index: 0,
                dev_mac: 0,
                interactive: true,
                enabled: au.valid,
                circular: false,
                tooltip: if au.muted {
                    "取消静音 (M)".to_string()
                } else {
                    "静音 (M)".to_string()
                },
            });
            self.hits.push(HitZone {
                kind: HitKind::VolumeTrack,
                rect: rect_f(mute_rc.right, pill_rc.top - 3.0, pill_rc.right, pill_rc.bottom + 3.0),
                index: 0,
                dev_mac: 0,
                interactive: true,
                enabled: au.valid,
                circular: false,
                tooltip: "系统主音量（拖拽、滚轮或方向键调节）".to_string(),
            });
        }

        // Recessed capsule track
        d2d.fill_round_rect(pill_rc, pill_r, theme.vol_track_bg);
        let frac = if au.muted {
            0.0
        } else {
            self.vol_spring.pos.clamp(0.0, 1.0)
        };
        let fill_w = (pill_rc.right - pill_rc.left) * frac;
        let fill_col = if au.muted { theme.vol_fill_muted } else { theme.vol_fill };

        d2d.with_rounded_clip(pill_rc, pill_r, 1.0, || {
            if fill_w > 2.0 {
                let fw = fill_w.max(Metrics::VOL_PILL_H * 0.72);
                let fill_rc = rect_f(pill_rc.left, pill_rc.top, pill_rc.left + fw, pill_rc.bottom);
                if !theme.high_contrast {
                    d2d.fill_round_rect(
                        rect_f(fill_rc.left, fill_rc.top, fill_rc.right + 1.5, fill_rc.bottom),
                        pill_r,
                        with_alpha(theme.shadow, if theme.is_dark { 0.25 } else { 0.08 }),
                    );
                }
                d2d.fill_round_rect(fill_rc, pill_r, fill_col);
            }
        });
        d2d.stroke_round_rect(pill_rc, pill_r, theme.vol_track_border, 0.9);

        // Embedded speaker glyph inside left end of pill
        let vol_glyph = if au.muted || au.volume == 0 {
            "mute"
        } else if au.volume < 50 {
            "vol_low"
        } else {
            "vol"
        };
        let icon_col = if fill_w > 22.0 && !au.muted {
            theme.vol_icon_on_fill
        } else {
            theme.vol_icon_on_track
        };
        draw_glyph(
            d2d,
            vol_glyph,
            rect_f(pill_rc.left + 8.5, pill_rc.top + 6.5, pill_rc.left + 25.5, pill_rc.bottom - 6.5),
            with_alpha(icon_col, if au.valid { 1.0 } else { 0.45 }),
            1.65,
        );

        y += Metrics::VOL_BLOCK_H + Metrics::GAP_SECTION;

        // 4. Apple circular blue badge Noise Control tray
        let show_anc =
            hs.cap_anc || !live || hs.transport == TransportKind::None;
        if show_anc {
            let anc_rc = rect_f(x0, y, x0 + w_in, y + Metrics::ANC_TRAY_H);
            d2d.fill_round_rect(anc_rc, Metrics::TRAY_R, theme.tray_bg);
            d2d.stroke_round_rect(anc_rc, Metrics::TRAY_R, theme.tray_border, 0.9);

            let active_idx = Self::anc_mode_to_idx(hs.anc_mode);
            let op = if live { 1.0 } else { 0.48 };
            let defs = [
                ("降噪", "anc", "开启主动降噪"),
                ("通透", "transparency", "开启环境通透模式"),
                ("关闭", "anc_off", "关闭降噪与通透"),
            ];
            let slot_w = w_in / 3.0;
            for (i, (label, glyph, tip)) in defs.into_iter().enumerate() {
                let is_active = i as i32 == active_idx;
                let dx = if is_active && self.shaking { shake_x } else { 0.0 };
                let cx = x0 + slot_w * (i as f32 + 0.5) + dx;
                let cy = anc_rc.top + 34.0;
                let hov = live && self.hover_kind == HitKind::AncBadge && self.hover_idx == i as i32;
                let prs = live && self.pressed_kind == HitKind::AncBadge && self.pressed_idx == i as i32;
                let r = if prs { 20.0 } else if hov { 22.8 } else { 21.8 };

                if register_hits {
                    self.hits.push(HitZone {
                        kind: HitKind::AncBadge,
                        rect: rect_f(cx - 34.0, cy - 24.0, cx + 34.0, cy + 46.0),
                        index: i as i32,
                        dev_mac: 0,
                        interactive: true,
                        enabled: live,
                        circular: true,
                        tooltip: if live {
                            tip.to_string()
                        } else {
                            "耳机未连接，暂不可切换".to_string()
                        },
                    });
                }

                if is_active {
                    if !theme.high_contrast && live {
                        let gstops = [
                            D2D1_GRADIENT_STOP { position: 0.0, color: theme.apple_blue_glow },
                            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.apple_blue_glow, 0.0) },
                        ];
                        d2d.fill_radial_grad_ellipse(cx, cy + 3.0, r + 9.0, r + 9.0, &gstops);
                    }
                    let bstops = [
                        D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.apple_blue, op) },
                        D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.apple_blue_bot, op) },
                    ];
                    d2d.fill_linear_grad_ellipse(cx, cy, r, r, pt(cx, cy - r), pt(cx, cy + r), &bstops);
                } else {
                    let bg = if prs {
                        theme.badge_idle_press
                    } else if hov {
                        theme.badge_idle_hover
                    } else {
                        theme.badge_idle_bg
                    };
                    d2d.fill_ellipse(cx, cy, r, r, with_alpha(bg, op));
                    d2d.stroke_ellipse(cx, cy, r, r, with_alpha(theme.badge_idle_border, op), 0.9);
                }

                let fg = with_alpha(if is_active { theme.on_accent } else { theme.ink_primary }, op);
                draw_glyph(
                    d2d,
                    glyph,
                    rect_f(cx - 10.5, cy - 10.5, cx + 10.5, cy + 10.5),
                    fg,
                    1.65,
                );
                d2d.draw_text(
                    label,
                    &if is_active { d2d.tf_body_b.clone() } else { d2d.tf_sub_center.clone() },
                    rect_f(cx - 34.0, cy + 25.0, cx + 34.0, cy + 46.0),
                    with_alpha(if is_active { theme.ink_primary } else { theme.ink_secondary }, op),
                );
            }
            y += Metrics::ANC_TRAY_H + Metrics::GAP_SECTION;
        }

        // 5. Navigation row into secondary sheet
        if Self::has_sub_content(hs, paired_count) {
            let nav_rc = rect_f(x0, y, x0 + w_in, y + Metrics::NAV_ROW_H);
            let hov = self.hover_kind == HitKind::NavToSub;
            let prs = self.pressed_kind == HitKind::NavToSub;
            if register_hits {
                self.hits.push(HitZone {
                    kind: HitKind::NavToSub,
                    rect: nav_rc,
                    index: 0,
                    dev_mac: 0,
                    interactive: true,
                    enabled: true,
                    circular: false,
                    tooltip: "调整降噪深度、音效、游戏模式与切换设备".to_string(),
                });
            }
            d2d.fill_round_rect(
                nav_rc,
                14.0,
                if prs {
                    theme.tray_press
                } else if hov {
                    theme.tray_hover
                } else {
                    theme.tray_bg
                },
            );
            d2d.stroke_round_rect(nav_rc, 14.0, theme.tray_border, 0.9);
            draw_glyph(
                d2d,
                "sliders",
                rect_f(nav_rc.left + 12.0, nav_rc.top + 13.0, nav_rc.left + 28.0, nav_rc.bottom - 13.0),
                theme.apple_blue,
                1.6,
            );
            d2d.draw_text(
                "音频与连接",
                &d2d.tf_body,
                rect_f(nav_rc.left + 36.0, nav_rc.top, nav_rc.left + 150.0, nav_rc.bottom),
                theme.ink_primary,
            );

            // Compact summary on right
            let mut parts = Vec::new();
            if hs.cap_anc_level && (hs.anc_mode == 1 || hs.anc_mode == 2) {
                parts.push(anc_level_label(hs.anc_mode, hs.anc_level, hs.trans_level));
            }
            if hs.cap_eq {
                parts.push(eq_mode_label(hs.eq_mode));
            }
            let summary = if !parts.is_empty() {
                parts.join(" · ")
            } else if paired_count >= 2 {
                format!("{paired_count} 台设备")
            } else {
                String::new()
            };
            if !summary.is_empty() {
                d2d.draw_text_tabular(
                    &summary,
                    &d2d.tf_micro_lead,
                    rect_f(nav_rc.right - 150.0, nav_rc.top, nav_rc.right - 26.0, nav_rc.bottom),
                    theme.ink_muted,
                );
            }
            draw_glyph(
                d2d,
                "chev_right",
                rect_f(nav_rc.right - 24.0, nav_rc.top + 14.0, nav_rc.right - 10.0, nav_rc.bottom - 14.0),
                theme.ink_muted,
                1.8,
            );
        }
    }

    fn render_sub_view(
        &mut self,
        d2d: &D2dResources,
        theme: &ThemeTokens,
        hs: &HeadsetSnapshot,
        paired: &[PairedDevice],
        x0: f32,
        w_in: f32,
        mut y: f32,
        register_hits: bool,
    ) {
        let live = hs.state == LinkState::Live;
        let op = if live { 1.0 } else { 0.48 };

        // 1. Back header
        let back_rc = rect_f(x0 - 4.0, y + 2.0, x0 + 68.0, y + Metrics::SUB_HEADER_H - 2.0);
        let back_hov = self.hover_kind == HitKind::BackBtn;
        if register_hits {
            self.hits.push(HitZone {
                kind: HitKind::BackBtn,
                rect: back_rc,
                index: 0,
                dev_mac: 0,
                interactive: true,
                enabled: true,
                circular: false,
                tooltip: "返回主面板 (Backspace)".to_string(),
            });
        }
        if back_hov {
            d2d.fill_round_rect(back_rc, 10.0, theme.tray_hover);
        }
        draw_glyph(
            d2d,
            "chev_left",
            rect_f(back_rc.left + 4.0, back_rc.top + 8.0, back_rc.left + 20.0, back_rc.bottom - 8.0),
            theme.apple_blue,
            2.0,
        );
        d2d.draw_text(
            "返回",
            &d2d.tf_body,
            rect_f(back_rc.left + 20.0, back_rc.top, back_rc.right, back_rc.bottom),
            theme.apple_blue,
        );
        d2d.draw_text(
            "音频与连接",
            &d2d.tf_body_b,
            rect_f(x0 + 68.0, y, x0 + w_in - 68.0, y + Metrics::SUB_HEADER_H),
            theme.ink_primary,
        );
        y += Metrics::SUB_HEADER_H + 10.0;

        // Helper for iOS segmented pill rows
        let mut draw_seg = |title: &str,
                            labels: &[&str],
                            vals: &[i32],
                            cur: i32,
                            kind: HitKind| {
            d2d.draw_text(
                title,
                &d2d.tf_section,
                rect_f(x0 + 4.0, y, x0 + w_in, y + 18.0),
                with_alpha(theme.ink_secondary, op),
            );
            y += 20.0;
            let tr = rect_f(x0, y, x0 + w_in, y + Metrics::MINI_SEG_H);
            d2d.fill_round_rect(tr, Metrics::PILL_R, with_alpha(theme.trough_bg, op));
            d2d.stroke_round_rect(tr, Metrics::PILL_R, with_alpha(theme.trough_border, op), 0.8);

            let mw = (tr.right - tr.left - 4.0) / labels.len() as f32;
            for (i, (&lab, &val)) in labels.iter().zip(vals.iter()).enumerate() {
                let mrc = rect_f(
                    tr.left + 2.0 + i as f32 * mw,
                    tr.top + 2.0,
                    tr.left + 2.0 + (i + 1) as f32 * mw,
                    tr.bottom - 2.0,
                );
                if register_hits {
                    self.hits.push(HitZone {
                        kind,
                        rect: mrc,
                        index: val,
                        dev_mac: 0,
                        interactive: true,
                        enabled: live,
                        circular: false,
                        tooltip: if live {
                            format!("{title}: {lab}")
                        } else {
                            "耳机未连接，暂不可调节".to_string()
                        },
                    });
                }
                let sel = cur == val;
                let hov = !sel && live && self.hover_kind == kind && self.hover_idx == val;
                if sel {
                    d2d.fill_round_rect(mrc, Metrics::MICRO_R + 1.0, with_alpha(theme.seg_thumb_bg, op));
                    d2d.stroke_round_rect(mrc, Metrics::MICRO_R + 1.0, with_alpha(theme.seg_thumb_border, op), 0.75);
                } else if hov {
                    d2d.fill_round_rect(mrc, Metrics::MICRO_R + 1.0, with_alpha(theme.tray_hover, 0.55));
                }
                d2d.draw_text(
                    lab,
                    &d2d.tf_sub_center,
                    mrc,
                    with_alpha(if sel { theme.seg_thumb_fg } else { theme.ink_secondary }, op),
                );
            }
            y += Metrics::MINI_SEG_H + 12.0;
        };

        // 2. ANC depth / Transparency level
        if hs.cap_anc_level && (hs.anc_mode == 1 || hs.anc_mode == 2) {
            if hs.anc_mode == 1 {
                draw_seg("降噪深度", &["轻度", "均衡", "深度"], &[1, 0, 2], hs.anc_level, HitKind::AncLevelPill);
            } else {
                draw_seg("通透模式", &["标准", "人声增强"], &[0, 1], hs.trans_level, HitKind::AncLevelPill);
            }
        }

        // 3. EQ preset
        if hs.cap_eq {
            draw_seg(
                "均衡器音效",
                &["默认", "低音", "高音", "人声", "流行"],
                &[0, 5, 6, 1, 4],
                hs.eq_mode,
                HitKind::EqPill,
            );
        }

        // 4. iOS Toggle rows (Game Mode & Multipoint)
        let toggle_rows = usize::from(hs.cap_game) + usize::from(hs.cap_multipoint);
        if toggle_rows > 0 {
            let tray_rc = rect_f(x0, y, x0 + w_in, y + toggle_rows as f32 * Metrics::TOGGLE_ROW_H);
            d2d.fill_round_rect(tray_rc, Metrics::CTRL_R + 2.0, theme.tray_bg);
            d2d.stroke_round_rect(tray_rc, Metrics::CTRL_R + 2.0, theme.tray_border, 0.85);

            let mut draw_idx = 0usize;
            let mut draw_toggle = |label: &str, glyph: &str, on: bool, kind: HitKind, tip: &str| {
                let row_rc = rect_f(
                    x0,
                    y + draw_idx as f32 * Metrics::TOGGLE_ROW_H,
                    x0 + w_in,
                    y + (draw_idx + 1) as f32 * Metrics::TOGGLE_ROW_H,
                );
                if draw_idx > 0 {
                    d2d.draw_line(row_rc.left + 42.0, row_rc.top, row_rc.right - 12.0, row_rc.top, theme.divider, 0.8);
                }
                if register_hits {
                    self.hits.push(HitZone {
                        kind,
                        rect: row_rc,
                        index: 0,
                        dev_mac: 0,
                        interactive: true,
                        enabled: live,
                        circular: false,
                        tooltip: if live {
                            tip.to_string()
                        } else {
                            "耳机未连接，暂不可切换".to_string()
                        },
                    });
                }
                let cy = (row_rc.top + row_rc.bottom) * 0.5;
                d2d.fill_ellipse(
                    row_rc.left + 21.0,
                    cy,
                    11.5,
                    11.5,
                    with_alpha(if on { theme.apple_blue } else { theme.badge_idle_bg }, op),
                );
                draw_glyph(
                    d2d,
                    glyph,
                    rect_f(row_rc.left + 13.5, cy - 7.5, row_rc.left + 28.5, cy + 7.5),
                    with_alpha(if on { theme.on_accent } else { theme.ink_secondary }, op),
                    1.55,
                );
                d2d.draw_text(
                    label,
                    &d2d.tf_body,
                    rect_f(row_rc.left + 40.0, row_rc.top, row_rc.right - 58.0, row_rc.bottom),
                    with_alpha(theme.ink_primary, op),
                );

                // iOS capsule switch (40x22)
                let sw_rc = rect_f(row_rc.right - 52.0, cy - 11.0, row_rc.right - 12.0, cy + 11.0);
                d2d.fill_round_rect(
                    sw_rc,
                    11.0,
                    with_alpha(if on { theme.switch_on } else { theme.switch_off }, op),
                );
                let kx = if on { sw_rc.right - 11.0 } else { sw_rc.left + 11.0 };
                d2d.fill_ellipse(kx, cy + 0.8, 9.2, 9.2, with_alpha(theme.shadow, 0.14));
                d2d.fill_ellipse(kx, cy, 8.8, 8.8, with_alpha(theme.switch_knob, op));

                draw_idx += 1;
            };

            if hs.cap_game {
                draw_toggle(
                    "游戏低延迟",
                    "gamepad",
                    hs.game_mode,
                    HitKind::GameToggle,
                    if hs.game_mode { "关闭游戏低延迟模式" } else { "开启游戏低延迟模式" },
                );
            }
            if hs.cap_multipoint {
                draw_toggle(
                    "双设备连接",
                    "link",
                    hs.multipoint,
                    HitKind::MultipointToggle,
                    if hs.multipoint { "关闭双设备连接" } else { "开启双设备连接" },
                );
            }
            y += toggle_rows as f32 * Metrics::TOGGLE_ROW_H + 10.0;
        }

        // 5. Paired device list
        let rows = paired.len().min(4);
        if rows > 0 {
            d2d.draw_text(
                "已配对设备",
                &d2d.tf_section,
                rect_f(x0 + 4.0, y, x0 + w_in, y + 18.0),
                theme.ink_secondary,
            );
            y += 20.0;
            let tray_rc = rect_f(x0, y, x0 + w_in, y + rows as f32 * Metrics::DEV_ROW_H);
            d2d.fill_round_rect(tray_rc, Metrics::CTRL_R + 2.0, theme.tray_bg);
            d2d.stroke_round_rect(tray_rc, Metrics::CTRL_R + 2.0, theme.tray_border, 0.85);

            for (i, pd) in paired.iter().take(rows).enumerate() {
                let row_rc = rect_f(
                    x0,
                    y + i as f32 * Metrics::DEV_ROW_H,
                    x0 + w_in,
                    y + (i + 1) as f32 * Metrics::DEV_ROW_H,
                );
                if i > 0 {
                    d2d.draw_line(row_rc.left + 34.0, row_rc.top, row_rc.right - 12.0, row_rc.top, theme.divider, 0.8);
                }
                let active_dev = pd.mac == hs.mac;
                let hov = self.hover_kind == HitKind::DevItem && self.hover_idx == i as i32;
                let name = if pd.name.is_empty() { &pd.mac_str } else { &pd.name };
                if register_hits {
                    self.hits.push(HitZone {
                        kind: HitKind::DevItem,
                        rect: row_rc,
                        index: i as i32,
                        dev_mac: pd.mac,
                        interactive: true,
                        enabled: true,
                        circular: false,
                        tooltip: format!("切换到 {name}"),
                    });
                }
                if hov {
                    d2d.fill_round_rect(inflate_rect(row_rc, -2.0), 10.0, theme.tray_hover);
                }
                if active_dev {
                    draw_glyph(
                        d2d,
                        "check",
                        rect_f(row_rc.left + 11.0, row_rc.top + 12.0, row_rc.left + 26.0, row_rc.bottom - 12.0),
                        theme.apple_blue,
                        2.0,
                    );
                }
                d2d.draw_text(
                    name,
                    &d2d.tf_body,
                    rect_f(row_rc.left + 34.0, row_rc.top, row_rc.right - 68.0, row_rc.bottom),
                    theme.ink_primary,
                );
                let tag_rc = rect_f(row_rc.right - 62.0, row_rc.top + 11.0, row_rc.right - 10.0, row_rc.bottom - 11.0);
                d2d.fill_round_rect(tag_rc, 6.0, theme.chip_bg);
                d2d.draw_text(pd.protocol_tag(), &d2d.tf_micro, tag_rc, theme.ink_muted);
            }
        }
    }

    fn render_to_target(
        &mut self,
        ox: f32,
        oy: f32,
        card_h: f32,
        hs: &HeadsetSnapshot,
        au: &AudioSnapshot,
        paired: &[PairedDevice],
        theme: &ThemeTokens,
        clear_transparent: bool,
        bg_override: Option<&ID2D1Bitmap>,
        card_y_dip: f32,
        sleep_left_override: Option<i32>,
    ) {
        self.hits.clear();
        let now = steady_ms();

        let mut shake_x = 0.0;
        if self.shaking {
            let dt = now - self.shake_start_ms;
            if dt >= 240 {
                self.shaking = false;
            } else {
                shake_x = if (dt / 40) % 2 == 0 { 2.8 } else { -2.8 };
            }
        }

        let lid_t = if let Some(st) = self.lid_static_t {
            st
        } else if self.lid_playing {
            let p = (now - self.lid_start_ms) as f32 / 1050.0;
            if p >= 1.0 {
                self.lid_playing = false;
                1.0
            } else {
                p
            }
        } else {
            1.0
        };

        let pulse_v = if self.has_low_batt_pulse(hs) {
            let ph = (now % 1500) as f32 / 1500.0 * std::f32::consts::TAU;
            0.78 + 0.22 * ph.sin()
        } else {
            1.0
        };

        let sleep_left = sleep_left_override.unwrap_or_else(|| (self.cbs.on_get_sleep_left)());

        // Clone d2d handle ref carefully via borrow split
        let Some(d2d) = self.d2d.take() else {
            return;
        };

        if clear_transparent {
            d2d.clear_transparent();
        }

        let popup_p = self.popup_spring.pos.clamp(0.0, 1.08);
        let scale = lerp(0.91, 1.0, popup_p);
        let offset_y = lerp(12.0, 0.0, popup_p);
        let anchor_cx = ox + Metrics::CARD_W * 0.5;
        let anchor_cy = oy + card_h;
        let popup_mat = mat_mul(
            mat_scale_at(scale, scale, anchor_cx, anchor_cy),
            mat_translation(0.0, offset_y),
        );

        let card = rect_f(ox, oy, ox + Metrics::CARD_W, oy + card_h);
        let bg_use = bg_override.cloned().or_else(|| self.bg_bmp.clone());

        d2d.with_transform(popup_mat, || {
            Self::render_glass_card(
                &d2d,
                card,
                theme,
                bg_use.as_ref(),
                self.bg_strip_top_dip,
                self.bg_strip_h_dip,
                self.bg_bmp_w_px,
                self.bg_bmp_h_px,
                card_y_dip,
                bg_override.is_some(),
            );

            let x0 = card.left + Metrics::PAD_X;
            let w_in = Metrics::W_IN;
            let y0 = card.top + Metrics::PAD_TOP;

            d2d.with_rounded_clip(card, Metrics::CARD_R, 1.0, || {
                if self.view_mode == ViewMode::ProximityCard {
                    self.render_proximity_view(&d2d, theme, hs, x0, w_in, y0, lid_t, pulse_v);
                } else {
                    let slide = self.sub_spring.pos.clamp(0.0, 1.0);
                    // Main view slides slightly left & fades out when sub-sheet enters
                    if slide < 0.995 {
                        let main_dx = -slide * Metrics::CARD_W * 0.34;
                        let main_op = clamp01(1.0 - slide * 1.15);
                        d2d.with_opacity_layer(card, main_op, || {
                            d2d.with_transform(mat_translation(main_dx, 0.0), || {
                                self.render_main_view(
                                    &d2d,
                                    theme,
                                    hs,
                                    au,
                                    paired.len(),
                                    x0,
                                    w_in,
                                    y0,
                                    sleep_left,
                                    pulse_v,
                                    shake_x,
                                    slide < 0.5,
                                );
                            });
                        });
                    }
                    // Sub-sheet pushes in from the right
                    if slide > 0.005 {
                        let sub_dx = (1.0 - slide) * Metrics::CARD_W;
                        let sub_op = clamp01(slide * 1.2);
                        d2d.with_opacity_layer(card, sub_op, || {
                            d2d.with_transform(mat_translation(sub_dx, 0.0), || {
                                self.render_sub_view(
                                    &d2d,
                                    theme,
                                    hs,
                                    paired,
                                    x0,
                                    w_in,
                                    y0,
                                    slide >= 0.5,
                                );
                            });
                        });
                    }
                }
            });

            // Keyboard focus ring
            if self.focus_kind != HitKind::None {
                if let Some(hz) = self.hits.iter().find(|h| {
                    h.kind == self.focus_kind && h.index == self.focus_idx && h.interactive && h.enabled
                }) {
                    if hz.circular {
                        let cx = (hz.rect.left + hz.rect.right) * 0.5;
                        let cy = (hz.rect.top + hz.rect.bottom) * 0.5;
                        d2d.stroke_ellipse(cx, cy - 11.0, 24.5, 24.5, theme.focus_ring, 2.0);
                    } else {
                        d2d.stroke_round_rect(inflate_rect(hz.rect, 2.0), 12.0, theme.focus_ring, 2.0);
                    }
                }
            }

            // Toast pill
            if !self.toast_text.is_empty() && now < self.toast_until_ms {
                let tw = (self.toast_text.chars().count() as f32 * 11.5 + 30.0).min(w_in);
                let trc = rect_f(
                    card.left + (Metrics::CARD_W - tw) * 0.5,
                    card.bottom - 34.0,
                    card.left + (Metrics::CARD_W + tw) * 0.5,
                    card.bottom - 8.0,
                );
                d2d.fill_round_rect(trc, 13.0, theme.toast_bg);
                d2d.stroke_round_rect(trc, 13.0, theme.toast_border, 0.8);
                d2d.draw_text(&self.toast_text, &d2d.tf_micro, trc, theme.toast_text);
            }
        });

        self.d2d = Some(d2d);
    }

    fn render_frame(&mut self) {
        if self.hwnd.0 as isize == 0 {
            return;
        }
        if !self.init_d2d() {
            return;
        }
        self.ui_prefs = query_system_ui_prefs();

        let hs = self.cbs.link.borrow().get_snapshot();
        let au = self.cbs.audio.borrow().get_snapshot();
        let paired = self.cbs.link.borrow().get_paired_devices();

        self.sync_targets(&hs, &au, paired.len());
        let card_h = self.height_spring.pos.max(160.0);
        let needed_h = card_h.max(self.height_spring.target);
        if needed_h > self.canvas_h_dip {
            self.canvas_h_dip = needed_h;
        }

        let scale = self.dpi / 96.0;
        let pad = (Metrics::SHADOW_PAD * scale).round() as i32;
        let cw = (Metrics::CARD_W * scale).round() as i32;
        let ch = (self.canvas_h_dip * scale).round() as i32;
        let ww = cw + pad * 2;
        let wh = ch + pad * 2;

        let win_x = self.card_x_px - pad;
        let win_y = self.anchor_bottom_px - ch - pad;

        if !self.dib.ensure(ww, wh) {
            return;
        }

        let card_y_in_canvas = self.canvas_h_dip - card_h;
        let card_top_screen_dip = (self.anchor_bottom_px as f32 / scale) - card_h;

        let theme = resolve_theme(self.current_theme_mode(), self.ui_prefs, self.bg_bmp.is_some());
        let bind_ok = self
            .d2d
            .as_ref()
            .is_some_and(|d| d.bind_and_begin(self.dib.dc, ww, wh, self.dpi));
        if !bind_ok {
            return;
        }

        self.render_to_target(
            Metrics::SHADOW_PAD,
            Metrics::SHADOW_PAD + card_y_in_canvas,
            card_h,
            &hs,
            &au,
            &paired,
            &theme,
            true,
            None,
            card_top_screen_dip,
            None,
        );

        let end_res = self.d2d.as_ref().unwrap().end_draw();
        if end_res.is_err() {
            self.release_d2d();
            return;
        }

        // Update click-away hit rect to actual card bounds on screen
        let card_top_px = self.anchor_bottom_px - (card_h * scale).round() as i32;
        if let Ok(mut g) = HOOK_CARD_RECT.lock() {
            *g = RECT {
                left: self.card_x_px,
                top: card_top_px,
                right: self.card_x_px + cw,
                bottom: self.anchor_bottom_px,
            };
        }

        let alpha = (self.popup_spring.pos.clamp(0.0, 1.0) * 255.0).round() as u8;
        let dst = POINT { x: win_x, y: win_y };
        let sz = SIZE { cx: ww, cy: wh };
        let src = POINT { x: 0, y: 0 };
        let bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                HDC::default(),
                Some(&dst),
                Some(&sz),
                self.dib.dc,
                Some(&src),
                COLORREF(0),
                Some(&bf),
                ULW_ALPHA,
            );
        }

        self.ensure_anim_timer(&hs);
    }

    fn show_panel(&mut self, mode: ViewMode, auto_dismiss_ms: Option<u32>, take_focus: bool) {
        if self.visible && !self.hiding {
            if mode == ViewMode::ControlMain && self.view_mode == ViewMode::ProximityCard {
                self.expand_to_main();
                return;
            }
            if take_focus {
                unsafe {
                    let _ = SetForegroundWindow(self.hwnd);
                }
            }
            return;
        }

        self.cbs.audio.borrow_mut().refresh();
        if !self.init_d2d() {
            return;
        }
        self.ensure_tooltip_window();
        self.ui_prefs = query_system_ui_prefs();

        let hs = self.cbs.link.borrow().get_snapshot();
        let au = self.cbs.audio.borrow().get_snapshot();
        let paired = self.cbs.link.borrow().get_paired_devices();

        self.view_mode = mode;
        self.hiding = false;
        self.canvas_h_dip = Self::compute_main_height(&hs, paired.len())
            .max(Self::compute_sub_height(&hs, paired.len()))
            .max(Self::compute_proximity_height());

        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let mon = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetMonitorInfoW(mon, &mut mi);
        }
        self.work_rect_px = mi.rcWork;

        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = unsafe { GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        self.dpi = dx as f32;
        let scale = self.dpi / 96.0;

        let pad = (Metrics::SHADOW_PAD * scale).round() as i32;
        let cw = (Metrics::CARD_W * scale).round() as i32;
        let ch = (self.canvas_h_dip * scale).round() as i32;

        self.card_x_px = mi.rcWork.right - cw - (12.0 * scale).round() as i32;
        self.anchor_bottom_px = mi.rcWork.bottom - (10.0 * scale).round() as i32;

        let nii = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: ID_TRAY_ICON,
            ..Default::default()
        };
        if let Ok(icon_rc) = unsafe { Shell_NotifyIconGetRect(&nii) } {
            if icon_rc.right > icon_rc.left {
                let icx = (icon_rc.left + icon_rc.right) / 2;
                self.card_x_px = (icx - cw / 2)
                    .clamp(mi.rcWork.left + 8, mi.rcWork.right - cw - 8);
                if icon_rc.top > mi.rcWork.top + (180.0 * scale) as i32 {
                    self.anchor_bottom_px = icon_rc.top - (8.0 * scale).round() as i32;
                }
            }
        }

        let target_h = self.target_height(&hs, paired.len());
        self.height_spring.snap(target_h);
        self.sub_spring.snap(if mode == ViewMode::ControlSub { 1.0 } else { 0.0 });
        self.vol_spring.snap(if au.muted { 0.0 } else { au.volume as f32 / 100.0 });
        let bvals = [hs.batt_l, hs.batt_c, hs.batt_r];
        for i in 0..3 {
            let tgt = if bvals[i] >= 0 { bvals[i] as f32 / 100.0 } else { 0.0 };
            if mode == ViewMode::ProximityCard {
                self.batt_springs[i].snap(0.0);
                self.batt_springs[i].target = tgt;
            } else {
                self.batt_springs[i].snap(tgt);
            }
        }

        if mode == ViewMode::ProximityCard {
            self.prox_is_manual_replay = false;
            self.prox_shown_at_ms = steady_ms();
            self.prox_entry_cursor = (cursor.x as f32 / scale, cursor.y as f32 / scale);
        }

        if mode == ViewMode::ProximityCard && self.ui_prefs.animations_enabled {
            self.lid_playing = true;
            self.lid_start_ms = steady_ms();
        } else {
            self.lid_playing = false;
        }

        if self.ui_prefs.animations_enabled {
            self.popup_spring = Spring::new(0.0, 320.0, 26.0);
            self.popup_spring.target = 1.0;
        } else {
            self.popup_spring.snap(1.0);
        }

        self.capture_backdrop_strip();
        let win_x = self.card_x_px - pad;
        let win_y = self.anchor_bottom_px - ch - pad;
        let ww = cw + pad * 2;
        let wh = ch + pad * 2;

        self.visible = true;
        self.last_anim_ms = steady_ms();
        self.was_active = false;
        self.activated_at_ms = 0;
        HOOK_GRACE_MS.store(steady_ms() + 260, Ordering::SeqCst);

        self.render_frame();
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, win_x, win_y, ww, wh, SWP_NOACTIVATE);
            let _ = ShowWindow(self.hwnd, if take_focus { SW_SHOW } else { windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE });
            if take_focus {
                let _ = SetForegroundWindow(self.hwnd);
            }
            if let Some(ms) = auto_dismiss_ms {
                SetTimer(self.hwnd, TIMER_AUTO_DISMISS, ms, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_AUTO_DISMISS);
            }
        }
        self.install_hook();
        self.cbs.link.borrow().set_panel_visible(true);
    }

    fn expand_to_main(&mut self) {
        if self.view_mode != ViewMode::ProximityCard {
            return;
        }
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTO_DISMISS);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.view_mode = ViewMode::ControlMain;
        self.prox_is_manual_replay = false;
        self.lid_playing = false;
        self.render_frame();
    }

    fn hide_panel(&mut self, record_dismiss: bool, immediate: bool) {
        if !self.visible {
            return;
        }
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTO_DISMISS);
        }
        if !immediate && self.ui_prefs.animations_enabled && !self.hiding {
            self.hiding = true;
            self.popup_spring = Spring::new(self.popup_spring.pos, 420.0, 34.0);
            self.popup_spring.target = 0.0;
            self.last_anim_ms = steady_ms();
            let hs = self.cbs.link.borrow().get_snapshot();
            self.ensure_anim_timer(&hs);
            return;
        }

        self.visible = false;
        self.hiding = false;
        self.dragging_vol = false;
        self.pressed_kind = HitKind::None;
        self.pressed_idx = -1;
        self.hover_kind = HitKind::None;
        self.hover_idx = -1;
        self.lid_playing = false;
        self.update_hover_tooltip("");
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ANIM);
        }
        self.uninstall_hook();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.release_d2d();
        if record_dismiss {
            self.dismissed_at_ms = steady_ms();
        }
        self.cbs.link.borrow().set_panel_visible(false);
    }

    fn install_hook(&mut self) {
        if self.mouse_hook.0 as isize != 0 {
            return;
        }
        HOOK_HWND.store(self.hwnd.0 as isize, Ordering::SeqCst);
        if let Ok(h) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) } {
            self.mouse_hook = h;
        }
    }

    fn uninstall_hook(&mut self) {
        if self.mouse_hook.0 as isize != 0 {
            unsafe {
                let _ = UnhookWindowsHookEx(self.mouse_hook);
            }
            self.mouse_hook = HHOOK::default();
        }
        HOOK_HWND.store(0, Ordering::SeqCst);
    }

    fn update_tray_tooltip(&mut self) {
        if !self.tray_added {
            return;
        }
        let hs = self.cbs.link.borrow().get_snapshot();
        let sleep_left = (self.cbs.on_get_sleep_left)();
        let mut tip = if hs.name.is_empty() {
            APP_TITLE.to_string()
        } else {
            hs.name.clone()
        };
        if hs.state == LinkState::Live {
            let fmt = |v: i32| if v < 0 { "—".to_string() } else { format!("{v}%") };
            tip.push_str(&format!(
                "\n左 {}  盒 {}  右 {}",
                fmt(hs.batt_l),
                fmt(hs.batt_c),
                fmt(hs.batt_r)
            ));
        } else {
            tip.push_str("\n未连接");
        }
        if sleep_left > 0 {
            tip.push_str(&format!(" · 定时 {}m", sleep_left));
        }
        if tip == self.last_tip {
            return;
        }
        self.last_tip = tip.clone();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ID_TRAY_ICON,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        let wide: Vec<u16> = tip.encode_utf16().take(nid.szTip.len() - 1).collect();
        nid.szTip[..wide.len()].copy_from_slice(&wide);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn show_tray_menu(&mut self) {
        let hs = self.cbs.link.borrow().get_snapshot();
        let paired = self.cbs.link.borrow().get_paired_devices();

        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let open_lbl = to_wide_null(if self.visible { "收起控制面板" } else { "打开控制面板" });
            let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN, PCWSTR(open_lbl.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            if !paired.is_empty() {
                if let Ok(dm) = CreatePopupMenu() {
                    for (i, pd) in paired.iter().take(16).enumerate() {
                        let flags = MF_STRING | if pd.mac == hs.mac { MF_CHECKED } else { Default::default() };
                        let nm = to_wide_null(if pd.name.is_empty() { &pd.mac_str } else { &pd.name });
                        let _ = AppendMenuW(dm, flags, IDM_DEV_BASE + i, PCWSTR(nm.as_ptr()));
                    }
                    let lbl = to_wide_null("切换耳机");
                    let _ = AppendMenuW(menu, MF_POPUP, dm.0 as usize, PCWSTR(lbl.as_ptr()));
                }
            }

            if let Ok(tm) = CreatePopupMenu() {
                let cur_min = (self.cbs.on_get_sleep_left)();
                for (id, text, chk) in [
                    (IDM_SLEEP_0, "关闭", cur_min == 0),
                    (IDM_SLEEP_15, "15 分钟后静音", false),
                    (IDM_SLEEP_30, "30 分钟后静音", false),
                    (IDM_SLEEP_60, "60 分钟后静音", false),
                ] {
                    let lbl = to_wide_null(text);
                    let f = MF_STRING | if chk { MF_CHECKED } else { Default::default() };
                    let _ = AppendMenuW(tm, f, id, PCWSTR(lbl.as_ptr()));
                }
                let lbl = to_wide_null("睡眠定时");
                let _ = AppendMenuW(menu, MF_POPUP, tm.0 as usize, PCWSTR(lbl.as_ptr()));
            }

            if let Ok(thm) = CreatePopupMenu() {
                let cur_theme = self.cbs.cfg.borrow().theme_mode.clamp(0, 2);
                for (id, text, idx) in [
                    (IDM_THEME_AUTO, "跟随系统", 0),
                    (IDM_THEME_LIGHT, "浅色毛玻璃", 1),
                    (IDM_THEME_DARK, "深色毛玻璃", 2),
                ] {
                    let lbl = to_wide_null(text);
                    let f = MF_STRING | if cur_theme == idx { MF_CHECKED } else { Default::default() };
                    let _ = AppendMenuW(thm, f, id, PCWSTR(lbl.as_ptr()));
                }
                let lbl = to_wide_null("外观主题");
                let _ = AppendMenuW(menu, MF_POPUP, thm.0 as usize, PCWSTR(lbl.as_ptr()));
            }

            let auto_popup = self.cbs.cfg.borrow().auto_popup;
            let ap_lbl = to_wide_null("连接时自动弹窗");
            let _ = AppendMenuW(
                menu,
                MF_STRING | if auto_popup { MF_CHECKED } else { Default::default() },
                IDM_AUTO_POPUP,
                PCWSTR(ap_lbl.as_ptr()),
            );

            let as_lbl = to_wide_null("开机自动运行");
            let _ = AppendMenuW(
                menu,
                MF_STRING | if is_autostart_enabled() { MF_CHECKED } else { Default::default() },
                IDM_AUTOSTART,
                PCWSTR(as_lbl.as_ptr()),
            );

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let rd_lbl = to_wide_null("重新发现蓝牙设备");
            let _ = AppendMenuW(menu, MF_STRING, IDM_REDISCOVER, PCWSTR(rd_lbl.as_ptr()));
            let dg_lbl = to_wide_null("设备能力与协议诊断…");
            let _ = AppendMenuW(menu, MF_STRING, IDM_DIAG, PCWSTR(dg_lbl.as_ptr()));
            let qt_lbl = to_wide_null("退出");
            let _ = AppendMenuW(menu, MF_STRING, IDM_QUIT, PCWSTR(qt_lbl.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, self.hwnd, None).0 as usize;
            let _ = DestroyMenu(menu);

            match cmd {
                IDM_OPEN => {
                    if self.visible && !self.hiding {
                        self.hide_panel(false, false);
                    } else {
                        self.show_panel(ViewMode::ControlMain, None, true);
                    }
                }
                IDM_SLEEP_0 => (self.cbs.on_set_sleep)(0),
                IDM_SLEEP_15 => (self.cbs.on_set_sleep)(15),
                IDM_SLEEP_30 => (self.cbs.on_set_sleep)(30),
                IDM_SLEEP_60 => (self.cbs.on_set_sleep)(60),
                IDM_THEME_AUTO | IDM_THEME_LIGHT | IDM_THEME_DARK => {
                    {
                        let mut cfg = self.cbs.cfg.borrow_mut();
                        cfg.theme_mode = (cmd - IDM_THEME_AUTO) as i32;
                        save_anc_state(&cfg);
                    }
                    if self.visible {
                        self.render_frame();
                    }
                }
                IDM_AUTO_POPUP => {
                    let mut cfg = self.cbs.cfg.borrow_mut();
                    cfg.auto_popup = !cfg.auto_popup;
                    save_anc_state(&cfg);
                }
                IDM_AUTOSTART => (self.cbs.on_toggle_autostart)(),
                IDM_REDISCOVER => self.cbs.link.borrow().rediscover(),
                IDM_DIAG => (self.cbs.on_show_diagnostics)(),
                IDM_QUIT => (self.cbs.on_quit)(),
                c if (IDM_DEV_BASE..IDM_DEV_BASE + 16).contains(&c) => {
                    let idx = c - IDM_DEV_BASE;
                    if let Some(pd) = paired.get(idx) {
                        self.cbs.link.borrow().select_device(pd.mac);
                        self.cbs.cfg.borrow_mut().preferred_mac = pd.mac_str.clone();
                    }
                }
                _ => {}
            }
        }
    }

    fn find_hit_at(&self, lx: f32, ly: f32) -> Option<HitZone> {
        // Iterate reverse so topmost controls win
        self.hits
            .iter()
            .rev()
            .find(|h| pt_in_rect(h.rect, lx, ly))
            .cloned()
    }

    fn collect_focusable_hits(&self) -> Vec<HitZone> {
        self.hits
            .iter()
            .filter(|h| h.interactive && h.enabled)
            .cloned()
            .collect()
    }

    fn handle_volume_drag(&mut self, lx: f32) {
        let Some(hz) = self.hits.iter().find(|h| h.kind == HitKind::VolumeTrack) else {
            return;
        };
        let pill_left = hz.rect.left - 34.0;
        let pill_right = hz.rect.right;
        let frac = ((lx - pill_left) / (pill_right - pill_left).max(1.0)).clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as i32;
        if self.cbs.audio.borrow_mut().set_volume(pct) {
            self.vol_spring.target = pct as f32 / 100.0;
            self.render_frame();
        }
    }

    fn handle_hit_click(&mut self, hz: &HitZone, lx: f32) {
        let hs = self.cbs.link.borrow().get_snapshot();
        let live = hs.state == LinkState::Live;

        match hz.kind {
            HitKind::ProximityCard => {
                self.expand_to_main();
            }
            HitKind::CoverArt => {
                self.view_mode = ViewMode::ProximityCard;
                self.prox_is_manual_replay = true;
                self.prox_shown_at_ms = steady_ms();
                let bvals = [hs.batt_l, hs.batt_c, hs.batt_r];
                for i in 0..3 {
                    let tgt = if bvals[i] >= 0 { bvals[i] as f32 / 100.0 } else { 0.0 };
                    self.batt_springs[i].snap(0.0);
                    self.batt_springs[i].target = tgt;
                }
                if self.ui_prefs.animations_enabled {
                    self.lid_playing = true;
                    self.lid_start_ms = steady_ms();
                }
                unsafe {
                    SetTimer(self.hwnd, TIMER_AUTO_DISMISS, 2200, None);
                }
                self.render_frame();
            }
            HitKind::MuteBtn => {
                let muted = self.cbs.audio.borrow().get_snapshot().muted;
                self.cbs.audio.borrow_mut().set_mute(!muted);
                self.render_frame();
            }
            HitKind::VolumeTrack => {
                self.handle_volume_drag(lx);
            }
            HitKind::AncBadge if live => {
                let mode = Self::idx_to_anc_mode(hz.index);
                let lv = match mode {
                    1 => hs.anc_level,
                    2 => hs.trans_level,
                    _ => 0,
                };
                self.cbs.link.borrow().set_anc_mode(mode, lv, false);
                {
                    let mut cfg = self.cbs.cfg.borrow_mut();
                    cfg.anc_mode = mode;
                    save_anc_state(&cfg);
                }
                self.render_frame();
            }
            HitKind::NavToSub => {
                self.view_mode = ViewMode::ControlSub;
                self.focus_kind = HitKind::None;
                self.render_frame();
            }
            HitKind::BackBtn => {
                self.view_mode = ViewMode::ControlMain;
                self.focus_kind = HitKind::None;
                self.render_frame();
            }
            HitKind::AncLevelPill if live => {
                self.cbs.link.borrow().set_anc_mode(hs.anc_mode, hz.index, true);
                {
                    let mut cfg = self.cbs.cfg.borrow_mut();
                    if hs.anc_mode == 2 {
                        cfg.trans_level = hz.index;
                    } else {
                        cfg.anc_level = hz.index;
                    }
                    save_anc_state(&cfg);
                }
                self.render_frame();
            }
            HitKind::EqPill if live => {
                self.cbs.link.borrow().set_eq_mode(hz.index);
                {
                    let mut cfg = self.cbs.cfg.borrow_mut();
                    cfg.eq_mode = hz.index;
                    save_anc_state(&cfg);
                }
                self.render_frame();
            }
            HitKind::GameToggle if live => {
                self.cbs.link.borrow().set_game_mode(!hs.game_mode);
                self.render_frame();
            }
            HitKind::MultipointToggle if live => {
                self.cbs.link.borrow().set_multipoint(!hs.multipoint);
                self.render_frame();
            }
            HitKind::DevItem => {
                if hz.dev_mac != 0 {
                    self.cbs.link.borrow().select_device(hz.dev_mac);
                    self.cbs.cfg.borrow_mut().preferred_mac = mac_to_hex(hz.dev_mac);
                }
                self.view_mode = ViewMode::ControlMain;
                self.render_frame();
            }
            _ => {}
        }
    }

    fn show_toast(&mut self, text: &str, duration_ms: u32) {
        self.toast_text = text.to_string();
        self.toast_until_ms = steady_ms() + duration_ms as i64;
        unsafe {
            SetTimer(self.hwnd, TIMER_TOAST, duration_ms, None);
        }
        if self.visible {
            self.render_frame();
        }
    }

    fn step_animations(&mut self) {
        let now = steady_ms();
        let dt = ((now - self.last_anim_ms).clamp(1, 50) as f32) / 1000.0;
        self.last_anim_ms = now;

        let mut any = false;
        any |= self.popup_spring.step(dt);
        any |= self.height_spring.step(dt);
        any |= self.sub_spring.step(dt);
        any |= self.vol_spring.step(dt);
        for s in &mut self.batt_springs {
            any |= s.step(dt);
        }

        if self.hiding && !self.popup_spring.is_active() && self.popup_spring.pos <= 0.02 {
            self.hide_panel(true, true);
            return;
        }

        let _ = any;
        self.render_frame();
    }

    fn dip_from_lparam(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
        let scale = self.dpi / 96.0;
        (x / scale, y / scale)
    }
}

unsafe extern "system" fn low_level_mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let hwnd_raw = HOOK_HWND.load(Ordering::SeqCst);
        if hwnd_raw != 0
            && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
            && steady_ms() >= HOOK_GRACE_MS.load(Ordering::SeqCst)
        {
            let ms = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let card_rc = *HOOK_CARD_RECT.lock().unwrap();
            let inside = ms.pt.x >= card_rc.left
                && ms.pt.x <= card_rc.right
                && ms.pt.y >= card_rc.top
                && ms.pt.y <= card_rc.bottom;
            if !inside {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut c_void),
                    WM_APP_DISMISS_PANEL,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wp, lp)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lp.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        let inner = &mut *(cs.lpCreateParams as *mut PanelInner);
        inner.hwnd = hwnd;
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PanelInner;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let inner = &mut *ptr;

    match msg {
        WM_APP_TRAY => {
            let ev = (lp.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONDOWN || ev == windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP {
                if ev == windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP {
                    inner.show_tray_menu();
                }
            } else if ev == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP {
                if inner.visible && !inner.hiding {
                    inner.hide_panel(false, false);
                } else if steady_ms() - inner.dismissed_at_ms > 220 {
                    inner.show_panel(ViewMode::ControlMain, None, true);
                }
            }
            LRESULT(0)
        }
        WM_APP_TOGGLE_PANEL => {
            if inner.visible && !inner.hiding {
                inner.hide_panel(false, false);
            } else {
                inner.show_panel(ViewMode::ControlMain, None, true);
            }
            LRESULT(0)
        }
        WM_APP_DISMISS_PANEL => {
            inner.hide_panel(true, false);
            LRESULT(0)
        }
        WM_APP_AUTO_POPUP => {
            if inner.cbs.cfg.borrow().auto_popup && !inner.visible {
                inner.show_panel(ViewMode::ProximityCard, Some(3600), false);
            }
            LRESULT(0)
        }
        WM_APP_LINK_UPDATED => {
            let dev_name = inner.cbs.link.borrow().get_snapshot().name;
            if !dev_name.is_empty() {
                inner.cbs.audio.borrow_mut().set_match_key(&dev_name);
            }
            inner.update_tray_tooltip();
            if inner.visible {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_APP_AUDIO_CHANGED => {
            if wp.0 != 0 {
                inner.cbs.audio.borrow_mut().refresh();
            }
            if inner.visible {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_APP_CMD_RESULT => {
            let hs = inner.cbs.link.borrow().get_snapshot();
            {
                let mut cfg = inner.cbs.cfg.borrow_mut();
                cfg.anc_mode = hs.anc_mode;
                cfg.anc_level = hs.anc_level;
                cfg.trans_level = hs.trans_level;
                save_anc_state(&cfg);
            }
            if wp.0 == 0 {
                inner.shaking = true;
                inner.shake_start_ms = steady_ms();
                inner.show_toast("耳机无响应", 1800);
            }
            if inner.visible {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            inner.ui_prefs = query_system_ui_prefs();
            if inner.visible {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wp.0 & 0xFFFF) != 0;
            if active {
                inner.was_active = true;
                inner.activated_at_ms = steady_ms();
            } else if inner.visible
                && !inner.hiding
                && inner.view_mode != ViewMode::ProximityCard
                && inner.was_active
                && steady_ms() - inner.activated_at_ms > 200
            {
                inner.hide_panel(true, false);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_ANIM => inner.step_animations(),
                TIMER_AUTO_DISMISS => {
                    let _ = KillTimer(hwnd, TIMER_AUTO_DISMISS);
                    if inner.visible && inner.view_mode == ViewMode::ProximityCard {
                        if inner.prox_is_manual_replay {
                            inner.expand_to_main();
                        } else {
                            inner.hide_panel(false, false);
                        }
                    }
                }
                TIMER_TOAST => {
                    let _ = KillTimer(hwnd, TIMER_TOAST);
                    inner.toast_text.clear();
                    if inner.visible {
                        inner.render_frame();
                    }
                }
                TIMER_SLEEP => {
                    let _ = (inner.cbs.on_get_sleep_left)();
                    inner.update_tray_tooltip();
                    if inner.visible {
                        inner.render_frame();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (lx, ly) = inner.dip_from_lparam(lp);
            if inner.dragging_vol {
                inner.handle_volume_drag(lx);
                return LRESULT(0);
            }
            if inner.view_mode == ViewMode::ProximityCard {
                if !inner.prox_is_manual_replay && steady_ms() - inner.prox_shown_at_ms > 450 {
                    let dx = lx - inner.prox_entry_cursor.0;
                    let dy = ly - inner.prox_entry_cursor.1;
                    if (dx * dx + dy * dy) > 36.0 {
                        inner.expand_to_main();
                    }
                }
                return LRESULT(0);
            }
            let found = inner.find_hit_at(lx, ly);
            let (nk, ni, tip) = match found {
                Some(ref h) => (h.kind, h.index, h.tooltip.as_str()),
                None => (HitKind::None, -1, ""),
            };
            inner.update_hover_tooltip(tip);
            if nk != inner.hover_kind || ni != inner.hover_idx {
                inner.hover_kind = nk;
                inner.hover_idx = ni;
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (lx, ly) = inner.dip_from_lparam(lp);
            if let Some(hz) = inner.find_hit_at(lx, ly) {
                if hz.interactive && hz.enabled {
                    inner.pressed_kind = hz.kind;
                    inner.pressed_idx = hz.index;
                    if hz.kind == HitKind::VolumeTrack {
                        inner.dragging_vol = true;
                        SetCapture(hwnd);
                        inner.handle_volume_drag(lx);
                    } else {
                        inner.render_frame();
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (lx, ly) = inner.dip_from_lparam(lp);
            let was_drag = inner.dragging_vol;
            let pk = inner.pressed_kind;
            let pi = inner.pressed_idx;
            inner.dragging_vol = false;
            inner.pressed_kind = HitKind::None;
            inner.pressed_idx = -1;
            if was_drag {
                let _ = ReleaseCapture();
            } else if let Some(hz) = inner.find_hit_at(lx, ly) {
                if hz.kind == pk && hz.index == pi && hz.interactive && hz.enabled {
                    inner.handle_hit_click(&hz, lx);
                } else {
                    inner.render_frame();
                }
            } else {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            inner.dragging_vol = false;
            inner.pressed_kind = HitKind::None;
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as u16 as i16) as i32;
            let step = if delta > 0 { 4 } else { -4 };
            let cur = inner.cbs.audio.borrow().get_snapshot().volume;
            if inner.cbs.audio.borrow_mut().set_volume(cur + step) {
                inner.render_frame();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = wp.0 as u16;
            if key == VK_ESCAPE.0 {
                inner.hide_panel(true, false);
            } else if key == VK_BACK.0 && inner.view_mode == ViewMode::ControlSub {
                inner.view_mode = ViewMode::ControlMain;
                inner.focus_kind = HitKind::None;
                inner.render_frame();
            } else if key == b'M' as u16 {
                let muted = inner.cbs.audio.borrow().get_snapshot().muted;
                inner.cbs.audio.borrow_mut().set_mute(!muted);
                inner.render_frame();
            } else if key == VK_UP.0 || key == VK_DOWN.0 {
                let step = if key == VK_UP.0 { 5 } else { -5 };
                let cur = inner.cbs.audio.borrow().get_snapshot().volume;
                inner.cbs.audio.borrow_mut().set_volume(cur + step);
                inner.render_frame();
            } else if key == VK_LEFT.0 || key == VK_RIGHT.0 {
                let step = if key == VK_RIGHT.0 { 1 } else { -1 };
                if inner.focus_kind == HitKind::None || inner.focus_kind == HitKind::VolumeTrack {
                    let cur = inner.cbs.audio.borrow().get_snapshot().volume;
                    inner.cbs.audio.borrow_mut().set_volume(cur + step * 2);
                    inner.render_frame();
                } else {
                    let group: Vec<HitZone> = inner
                        .collect_focusable_hits()
                        .into_iter()
                        .filter(|h| h.kind == inner.focus_kind)
                        .collect();
                    if let Some(cur) = group.iter().position(|h| h.index == inner.focus_idx) {
                        let next = (cur as i32 + step).rem_euclid(group.len() as i32) as usize;
                        inner.focus_idx = group[next].index;
                        let target = group[next].clone();
                        let mid = (target.rect.left + target.rect.right) * 0.5;
                        inner.handle_hit_click(&target, mid);
                    }
                }
            } else if key == VK_TAB.0 {
                let order = inner.collect_focusable_hits();
                if !order.is_empty() {
                    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let cur = order
                        .iter()
                        .position(|h| h.kind == inner.focus_kind && h.index == inner.focus_idx);
                    let next = match cur {
                        None => if shift { order.len() - 1 } else { 0 },
                        Some(i) => {
                            let d = if shift { -1 } else { 1 };
                            (i as i32 + d).rem_euclid(order.len() as i32) as usize
                        }
                    };
                    inner.focus_kind = order[next].kind;
                    inner.focus_idx = order[next].index;
                    inner.render_frame();
                }
            } else if key == VK_SPACE.0 || key == VK_RETURN.0 {
                if let Some(hz) = inner
                    .hits
                    .iter()
                    .find(|h| h.kind == inner.focus_kind && h.index == inner.focus_idx && h.interactive && h.enabled)
                    .cloned()
                {
                    let mid = (hz.rect.left + hz.rect.right) * 0.5;
                    inner.handle_hit_click(&hz, mid);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            inner.uninstall_hook();
            if inner.tooltip_hwnd.0 as isize != 0 {
                let _ = DestroyWindow(inner.tooltip_hwnd);
                inner.tooltip_hwnd = HWND::default();
            }
            if inner.tray_added {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: ID_TRAY_ICON,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                inner.tray_added = false;
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub struct GlassPanel {
    inner: Box<PanelInner>,
}

impl GlassPanel {
    pub fn create(hinst: HINSTANCE, cbs: PanelCallbacks) -> Option<Self> {
        let mut inner = Box::new(PanelInner {
            hinst,
            hwnd: HWND::default(),
            tooltip_hwnd: HWND::default(),
            cbs,
            d2d: None,
            dib: DibSurface::new(),
            bg_bmp: None,
            bg_strip_top_dip: 0.0,
            bg_strip_h_dip: 0.0,
            bg_bmp_w_px: 0.0,
            bg_bmp_h_px: 0.0,
            dpi: 96.0,
            card_x_px: 0,
            anchor_bottom_px: 0,
            work_rect_px: RECT::default(),
            canvas_h_dip: 420.0,
            visible: false,
            hiding: false,
            tray_added: false,
            tray_icon: HICON::default(),
            last_tip: String::new(),
            active_tooltip: String::new(),
            ui_prefs: query_system_ui_prefs(),
            view_mode: ViewMode::ControlMain,
            dragging_vol: false,
            hover_kind: HitKind::None,
            hover_idx: -1,
            pressed_kind: HitKind::None,
            pressed_idx: -1,
            focus_kind: HitKind::None,
            focus_idx: -1,
            hits: Vec::new(),
            popup_spring: Spring::new(1.0, 320.0, 26.0),
            height_spring: Spring::new(360.0, 340.0, 30.0),
            sub_spring: Spring::new(0.0, 340.0, 31.0),
            vol_spring: Spring::new(0.5, 420.0, 36.0),
            batt_springs: [
                Spring::new(0.0, 180.0, 22.0),
                Spring::new(0.0, 180.0, 22.0),
                Spring::new(0.0, 180.0, 22.0),
            ],
            lid_playing: false,
            lid_start_ms: 0,
            lid_static_t: None,
            last_anim_ms: steady_ms(),
            shaking: false,
            shake_start_ms: 0,
            toast_text: String::new(),
            toast_until_ms: 0,
            mouse_hook: HHOOK::default(),
            dismissed_at_ms: 0,
            activated_at_ms: 0,
            was_active: false,
            prox_is_manual_replay: false,
            prox_shown_at_ms: 0,
            prox_entry_cursor: (0.0, 0.0),
        });

        let cls_w = to_wide_null(PANEL_CLASS);
        let title_w = to_wide_null(APP_TITLE);
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                100,
                100,
                None,
                None,
                hinst,
                Some((inner.as_mut() as *mut PanelInner).cast()),
            )
            .ok()?;
            inner.hwnd = hwnd;

            let _ = GetCurrentThreadId();
            let hmod = GetModuleHandleW(None).unwrap_or(hinst.into());
            let icon = LoadImageW(
                hmod,
                PCWSTR(101 as *const u16),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                Default::default(),
            )
            .map(|h| HICON(h.0))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
            inner.tray_icon = icon;

            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: ID_TRAY_ICON,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_APP_TRAY,
                hIcon: icon,
                ..Default::default()
            };
            let tip_w: Vec<u16> = APP_TITLE.encode_utf16().take(nid.szTip.len() - 1).collect();
            nid.szTip[..tip_w.len()].copy_from_slice(&tip_w);
            inner.tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
        Some(Self { inner })
    }

    pub fn hwnd(&self) -> HWND {
        self.inner.hwnd
    }

    pub fn show_near_tray(&mut self) {
        self.inner.show_panel(ViewMode::ControlMain, None, true);
    }

    pub fn update_tray_tooltip(&mut self) {
        self.inner.update_tray_tooltip();
    }
}

impl Drop for GlassPanel {
    fn drop(&mut self) {
        if self.inner.hwnd.0 as isize != 0 {
            unsafe {
                let _ = DestroyWindow(self.inner.hwnd);
            }
            self.inner.hwnd = HWND::default();
        }
        self.inner.release_d2d();
    }
}

// ------------------------------------------------ Offscreen Screenshot & Verification Board

fn paint_sequoia_wallpaper(d2d: &D2dResources, x0: f32, y0: f32, w: f32, h: f32, dark: bool) {
    let rc = rect_f(x0, y0, x0 + w, y0 + h);
    let base = if dark {
        [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgba(14, 20, 36, 1.0) },
            D2D1_GRADIENT_STOP { position: 0.5, color: rgba(24, 34, 58, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(16, 22, 38, 1.0) },
        ]
    } else {
        [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgba(132, 168, 224, 1.0) },
            D2D1_GRADIENT_STOP { position: 0.5, color: rgba(212, 226, 248, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(154, 174, 214, 1.0) },
        ]
    };
    d2d.fill_linear_grad_rect(rc, pt(x0, y0), pt(x0 + w, y0 + h), &base);

    let blobs: [(f32, f32, f32, D2D1_COLOR_F); 3] = if dark {
        [
            (0.22, 0.22, 0.58, rgba(52, 118, 242, 0.52)),
            (0.84, 0.26, 0.52, rgba(162, 82, 232, 0.44)),
            (0.56, 0.88, 0.56, rgba(34, 192, 174, 0.36)),
        ]
    } else {
        [
            (0.18, 0.16, 0.58, rgba(255, 202, 152, 0.86)),
            (0.86, 0.32, 0.54, rgba(126, 186, 255, 0.82)),
            (0.60, 0.92, 0.56, rgba(186, 148, 246, 0.74)),
        ]
    };
    let max_d = w.max(h);
    for (fx, fy, fr, col) in blobs {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: col },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(255, 255, 255, 0.0) },
        ];
        d2d.fill_radial_grad_rect(rc, x0 + fx * w, y0 + fy * h, fr * max_d, fr * max_d, &stops);
    }
}

fn capture_and_blur_dib(
    d2d: &D2dResources,
    dib: &DibSurface,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
) -> Option<ID2D1Bitmap> {
    if dib.bits.is_null() || rw <= 4 || rh <= 4 {
        return None;
    }
    let bw = (rw / 2).max(8) as usize;
    let bh = (rh / 2).max(8) as usize;
    let mut px = vec![0u8; bw * bh * 4];
    let src = unsafe { std::slice::from_raw_parts(dib.bits.cast::<u8>(), (dib.w * dib.h * 4) as usize) };
    for y in 0..bh {
        let sy = (ry + (y * 2) as i32).clamp(0, dib.h - 1) as usize;
        for x in 0..bw {
            let sx = (rx + (x * 2) as i32).clamp(0, dib.w - 1) as usize;
            let sp = (sy * dib.w as usize + sx) * 4;
            let dp = (y * bw + x) * 4;
            px[dp] = src[sp];
            px[dp + 1] = src[sp + 1];
            px[dp + 2] = src[sp + 2];
            px[dp + 3] = 255;
        }
    }
    box_blur_3passes(&mut px, bw, bh, 9);
    d2d.create_bgra_bitmap(bw as u32, bh as u32, &px)
}

fn make_offscreen_panel() -> Option<PanelInner> {
    let d2d = D2dResources::new()?;
    let cbs = PanelCallbacks {
        link: Rc::new(RefCell::new(BluetoothLink::new())),
        audio: Rc::new(RefCell::new(AudioService::new())),
        cfg: Rc::new(RefCell::new(PersistedConfig::default())),
        on_quit: Box::new(|| {}),
        on_set_sleep: Box::new(|_| {}),
        on_get_sleep_left: Box::new(|| 0),
        on_toggle_autostart: Box::new(|| {}),
        on_show_diagnostics: Box::new(|| {}),
    };
    Some(PanelInner {
        hinst: HINSTANCE::default(),
        hwnd: HWND::default(),
        tooltip_hwnd: HWND::default(),
        cbs,
        d2d: Some(d2d),
        dib: DibSurface::new(),
        bg_bmp: None,
        bg_strip_top_dip: 0.0,
        bg_strip_h_dip: 0.0,
        bg_bmp_w_px: 0.0,
        bg_bmp_h_px: 0.0,
        dpi: 120.0,
        card_x_px: 0,
        anchor_bottom_px: 0,
        work_rect_px: RECT::default(),
        canvas_h_dip: 420.0,
        visible: false,
        hiding: false,
        tray_added: false,
        tray_icon: HICON::default(),
        last_tip: String::new(),
        active_tooltip: String::new(),
        ui_prefs: SystemUiPrefs::default(),
        view_mode: ViewMode::ControlMain,
        dragging_vol: false,
        hover_kind: HitKind::None,
        hover_idx: -1,
        pressed_kind: HitKind::None,
        pressed_idx: -1,
        focus_kind: HitKind::None,
        focus_idx: -1,
        hits: Vec::new(),
        popup_spring: Spring::new(1.0, 320.0, 26.0),
        height_spring: Spring::new(360.0, 340.0, 30.0),
        sub_spring: Spring::new(0.0, 340.0, 31.0),
        vol_spring: Spring::new(0.56, 420.0, 36.0),
        batt_springs: [
            Spring::new(0.86, 180.0, 22.0),
            Spring::new(0.91, 180.0, 22.0),
            Spring::new(0.83, 180.0, 22.0),
        ],
        lid_playing: false,
        lid_start_ms: 0,
        lid_static_t: None,
        last_anim_ms: steady_ms(),
        shaking: false,
        shake_start_ms: 0,
        toast_text: String::new(),
        toast_until_ms: 0,
        mouse_hook: HHOOK::default(),
        dismissed_at_ms: 0,
        activated_at_ms: 0,
        was_active: false,
        prox_is_manual_replay: false,
        prox_shown_at_ms: 0,
        prox_entry_cursor: (0.0, 0.0),
    })
}

fn sample_paired() -> Vec<PairedDevice> {
    vec![
        PairedDevice {
            mac: 0x0CED_C88C_7DE6,
            mac_str: "0CEDC88C7DE6".to_string(),
            name: "Redmi Buds 6 青春版".to_string(),
            has_rcsp_uuid: true,
            has_audio: true,
            looks_xiaomi: true,
            ..Default::default()
        },
        PairedDevice {
            mac: 0xA4B1_C2D3_E4F5,
            mac_str: "A4B1C2D3E4F5".to_string(),
            name: "Xiaomi Buds 5 Pro".to_string(),
            has_gfps: true,
            has_audio: true,
            looks_xiaomi: true,
            ..Default::default()
        },
    ]
}

pub fn render_offscreen_shot(out_path: &str) -> bool {
    let Some(mut tmp) = make_offscreen_panel() else {
        return false;
    };
    let paired = sample_paired();
    let hs = HeadsetSnapshot {
        state: LinkState::Live,
        transport: TransportKind::AivsRfcomm,
        mac: paired[0].mac,
        name: paired[0].name.clone(),
        codec_name: "AAC".to_string(),
        batt_l: 86,
        batt_c: 91,
        batt_r: 100,
        chg_c: true,
        chg_r: true,
        cap_anc: true,
        cap_anc_level: true,
        cap_eq: true,
        cap_game: true,
        cap_multipoint: true,
        anc_mode: 1,
        anc_level: 2,
        eq_mode: 5,
        game_mode: true,
        ..Default::default()
    };
    let au = AudioSnapshot {
        valid: true,
        volume: 56,
        muted: false,
        ..Default::default()
    };
    let card_h = PanelInner::compute_main_height(&hs, paired.len());
    let margin = 28.0_f32;
    let cw = Metrics::CARD_W + margin * 2.0;
    let ch = card_h + margin * 2.0;
    let dpi = 120.0_f32;
    let sc = dpi / 96.0;
    let pw = (cw * sc).round() as i32;
    let ph = (ch * sc).round() as i32;

    if !tmp.dib.ensure(pw, ph) {
        return false;
    }
    if !tmp.d2d.as_ref().unwrap().bind_and_begin(tmp.dib.dc, pw, ph, dpi) {
        return false;
    }
    paint_sequoia_wallpaper(tmp.d2d.as_ref().unwrap(), 0.0, 0.0, cw, ch, false);
    if tmp.d2d.as_ref().unwrap().end_draw().is_err() {
        return false;
    }

    let blurred = capture_and_blur_dib(
        tmp.d2d.as_ref().unwrap(),
        &tmp.dib,
        (margin * sc).round() as i32,
        (margin * sc).round() as i32,
        (Metrics::CARD_W * sc).round() as i32,
        (card_h * sc).round() as i32,
    );
    let theme = resolve_theme(ThemeMode::Light, tmp.ui_prefs, blurred.is_some());
    tmp.view_mode = ViewMode::ControlMain;
    tmp.sub_spring.snap(0.0);
    tmp.vol_spring.snap(au.volume as f32 / 100.0);
    tmp.batt_springs[0].snap(hs.batt_l as f32 / 100.0);
    tmp.batt_springs[1].snap(hs.batt_c as f32 / 100.0);
    tmp.batt_springs[2].snap(hs.batt_r as f32 / 100.0);

    if !tmp.d2d.as_ref().unwrap().bind_and_begin(tmp.dib.dc, pw, ph, dpi) {
        return false;
    }
    tmp.render_to_target(
        margin,
        margin,
        card_h,
        &hs,
        &au,
        &paired,
        &theme,
        false,
        blurred.as_ref(),
        0.0,
        Some(0),
    );
    if tmp.d2d.as_ref().unwrap().end_draw().is_err() {
        return false;
    }
    save_dib_to_png(tmp.dib.bmp, pw, ph, out_path)
}

pub fn render_verification_board(out_path: &str) -> bool {
    let Some(mut tmp) = make_offscreen_panel() else {
        return false;
    };
    let paired = sample_paired();

    struct Scn {
        mode: ThemeMode,
        dark_wall: bool,
        view: ViewMode,
        sleep_left: i32,
        lid_t: Option<f32>,
        hs: HeadsetSnapshot,
        au: AudioSnapshot,
    }

    let base_hs = HeadsetSnapshot {
        state: LinkState::Live,
        transport: TransportKind::AivsRfcomm,
        mac: paired[0].mac,
        name: paired[0].name.clone(),
        codec_name: "AAC".to_string(),
        batt_l: 86,
        batt_c: 91,
        batt_r: 100,
        chg_c: true,
        chg_r: true,
        cap_anc: true,
        cap_anc_level: true,
        cap_eq: true,
        cap_game: true,
        cap_multipoint: true,
        anc_mode: 1,
        anc_level: 2,
        eq_mode: 5,
        game_mode: true,
        ..Default::default()
    };

    let scns = [
        // Top-Left: Light macOS Main Control Center
        Scn {
            mode: ThemeMode::Light,
            dark_wall: false,
            view: ViewMode::ControlMain,
            sleep_left: 0,
            lid_t: None,
            hs: base_hs.clone(),
            au: AudioSnapshot {
                valid: true,
                volume: 56,
                muted: false,
                ..Default::default()
            },
        },
        // Top-Right: Dark macOS Main (low/amber/unknown rings + Transparency + Sleep badge)
        Scn {
            mode: ThemeMode::Dark,
            dark_wall: true,
            view: ViewMode::ControlMain,
            sleep_left: 15,
            lid_t: None,
            hs: HeadsetSnapshot {
                codec_name: "LDAC".to_string(),
                batt_l: 8,
                batt_c: -1,
                batt_r: 18,
                chg_c: false,
                chg_r: false,
                anc_mode: 2,
                trans_level: 1,
                eq_mode: 1,
                ..base_hs.clone()
            },
            au: AudioSnapshot {
                valid: true,
                volume: 72,
                muted: false,
                ..Default::default()
            },
        },
        // Bottom-Left: Light iOS Proximity Auto-Popup (3D open case + rising earbuds)
        Scn {
            mode: ThemeMode::Light,
            dark_wall: false,
            view: ViewMode::ProximityCard,
            sleep_left: 0,
            lid_t: Some(0.85),
            hs: base_hs.clone(),
            au: AudioSnapshot {
                valid: true,
                volume: 56,
                muted: false,
                ..Default::default()
            },
        },
        // Bottom-Right: Dark Secondary Sheet ("音频与连接")
        Scn {
            mode: ThemeMode::Dark,
            dark_wall: true,
            view: ViewMode::ControlSub,
            sleep_left: 0,
            lid_t: None,
            hs: HeadsetSnapshot {
                anc_mode: 1,
                anc_level: 2,
                eq_mode: 5,
                game_mode: true,
                multipoint: true,
                ..base_hs
            },
            au: AudioSnapshot {
                valid: true,
                volume: 56,
                muted: false,
                ..Default::default()
            },
        },
    ];

    let cell_pad = 26.0_f32;
    let col_w = Metrics::CARD_W + cell_pad * 2.0;
    let mut heights = [0.0_f32; 4];
    let mut row_h = [0.0_f32; 2];
    for (i, s) in scns.iter().enumerate() {
        heights[i] = match s.view {
            ViewMode::ProximityCard => PanelInner::compute_proximity_height(),
            ViewMode::ControlMain => PanelInner::compute_main_height(&s.hs, paired.len()),
            ViewMode::ControlSub => PanelInner::compute_sub_height(&s.hs, paired.len()),
        };
        row_h[i / 2] = row_h[i / 2].max(heights[i] + cell_pad * 2.0);
    }

    let total_w = col_w * 2.0;
    let total_h = row_h[0] + row_h[1];
    let dpi = 120.0_f32;
    let sc = dpi / 96.0;
    let pw = (total_w * sc).round() as i32;
    let ph = (total_h * sc).round() as i32;

    if !tmp.dib.ensure(pw, ph) {
        return false;
    }

    // Pass 1: paint 4 quadrant wallpapers
    if !tmp.d2d.as_ref().unwrap().bind_and_begin(tmp.dib.dc, pw, ph, dpi) {
        return false;
    }
    for (i, s) in scns.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = i / 2;
        let qx = col * col_w;
        let qy = if row == 0 { 0.0 } else { row_h[0] };
        paint_sequoia_wallpaper(tmp.d2d.as_ref().unwrap(), qx, qy, col_w, row_h[row], s.dark_wall);
    }
    if tmp.d2d.as_ref().unwrap().end_draw().is_err() {
        return false;
    }

    // Pass 2: blur each card region
    let mut bgs: [Option<ID2D1Bitmap>; 4] = [None, None, None, None];
    for i in 0..4 {
        let col = (i % 2) as f32;
        let row = i / 2;
        let cx = col * col_w + cell_pad;
        let cy = (if row == 0 { 0.0 } else { row_h[0] }) + cell_pad;
        bgs[i] = capture_and_blur_dib(
            tmp.d2d.as_ref().unwrap(),
            &tmp.dib,
            (cx * sc).round() as i32,
            (cy * sc).round() as i32,
            (Metrics::CARD_W * sc).round() as i32,
            (heights[i] * sc).round() as i32,
        );
    }

    // Pass 3: render 4 Apple-style cards
    if !tmp.d2d.as_ref().unwrap().bind_and_begin(tmp.dib.dc, pw, ph, dpi) {
        return false;
    }
    for (i, s) in scns.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = i / 2;
        let cx = col * col_w + cell_pad;
        let cy = (if row == 0 { 0.0 } else { row_h[0] }) + (row_h[row] - heights[i]) * 0.5;

        tmp.view_mode = s.view;
        tmp.sub_spring
            .snap(if s.view == ViewMode::ControlSub { 1.0 } else { 0.0 });
        tmp.lid_static_t = s.lid_t;
        tmp.vol_spring.snap(if s.au.muted { 0.0 } else { s.au.volume as f32 / 100.0 });
        tmp.batt_springs[0].snap(if s.hs.batt_l >= 0 { s.hs.batt_l as f32 / 100.0 } else { 0.0 });
        tmp.batt_springs[1].snap(if s.hs.batt_c >= 0 { s.hs.batt_c as f32 / 100.0 } else { 0.0 });
        tmp.batt_springs[2].snap(if s.hs.batt_r >= 0 { s.hs.batt_r as f32 / 100.0 } else { 0.0 });

        let theme = resolve_theme(s.mode, tmp.ui_prefs, bgs[i].is_some());
        tmp.render_to_target(
            cx,
            cy,
            heights[i],
            &s.hs,
            &s.au,
            &paired,
            &theme,
            false,
            bgs[i].as_ref(),
            0.0,
            Some(s.sleep_left),
        );
    }
    if tmp.d2d.as_ref().unwrap().end_draw().is_err() {
        return false;
    }
    save_dib_to_png(tmp.dib.bmp, pw, ph, out_path)
}
