use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
    COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
    REG_DWORD, REG_VALUE_TYPE,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::common::to_wide_null;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Auto = 0,
    Light = 1,
    Dark = 2,
}

impl ThemeMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SystemUiPrefs {
    pub system_dark: bool,
    pub transparency_enabled: bool,
    pub animations_enabled: bool,
    pub high_contrast: bool,
}

impl Default for SystemUiPrefs {
    fn default() -> Self {
        Self {
            system_dark: false,
            transparency_enabled: true,
            animations_enabled: true,
            high_contrast: false,
        }
    }
}

pub struct Metrics;

impl Metrics {
    pub const CARD_W: f32 = 356.0;
    pub const SHADOW_PAD: f32 = 22.0;
    pub const PAD_X: f32 = 18.0;
    pub const PAD_TOP: f32 = 16.0;
    pub const PAD_BOTTOM: f32 = 16.0;
    pub const W_IN: f32 = Self::CARD_W - Self::PAD_X * 2.0; // 320.0

    pub const CARD_R: f32 = 26.0;
    pub const TRAY_R: f32 = 18.0;
    pub const CTRL_R: f32 = 13.0;
    pub const PILL_R: f32 = 10.0;
    pub const MICRO_R: f32 = 7.0;

    // Proximity card
    pub const PROX_STAGE_H: f32 = 136.0;
    pub const PROX_BATT_H: f32 = 82.0;

    // Main control center sheet
    pub const HEADER_H: f32 = 48.0;
    pub const BATT_TRAY_H: f32 = 86.0;
    pub const VOL_BLOCK_H: f32 = 52.0;
    pub const VOL_PILL_H: f32 = 30.0;
    pub const ANC_TRAY_H: f32 = 88.0;
    pub const NAV_ROW_H: f32 = 42.0;

    // Sub-sheet
    pub const SUB_HEADER_H: f32 = 36.0;
    pub const MINI_SEG_H: f32 = 32.0;
    pub const TOGGLE_ROW_H: f32 = 44.0;
    pub const DEV_ROW_H: f32 = 40.0;

    pub const GAP_SECTION: f32 = 12.0;
}

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub const fn hex_rgb(rgb: u32, a: f32) -> D2D1_COLOR_F {
    rgba(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        a,
    )
}

pub const fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a *= a;
    c
}

fn sys_color(idx: windows::Win32::Graphics::Gdi::SYS_COLOR_INDEX, a: f32) -> D2D1_COLOR_F {
    let col = unsafe { GetSysColor(idx) };
    rgba(
        (col & 0xFF) as u8,
        ((col >> 8) & 0xFF) as u8,
        ((col >> 16) & 0xFF) as u8,
        a,
    )
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub use_blur: bool,
    pub high_contrast: bool,

    // Card glass
    pub card_fallback: D2D1_COLOR_F,
    pub veil_top: D2D1_COLOR_F,
    pub veil_mid: D2D1_COLOR_F,
    pub veil_bot: D2D1_COLOR_F,
    pub specular_top: D2D1_COLOR_F,
    pub outer_rim: D2D1_COLOR_F,
    pub inner_rim: D2D1_COLOR_F,
    pub shadow: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,

    // Embedded frosted trays & rows
    pub tray_bg: D2D1_COLOR_F,
    pub tray_border: D2D1_COLOR_F,
    pub tray_hover: D2D1_COLOR_F,
    pub tray_press: D2D1_COLOR_F,
    pub trough_bg: D2D1_COLOR_F,
    pub trough_border: D2D1_COLOR_F,

    // Apple blue accent & active buttons
    pub apple_blue: D2D1_COLOR_F,
    pub apple_blue_bot: D2D1_COLOR_F,
    pub apple_blue_glow: D2D1_COLOR_F,
    pub on_accent: D2D1_COLOR_F,
    pub badge_idle_bg: D2D1_COLOR_F,
    pub badge_idle_hover: D2D1_COLOR_F,
    pub badge_idle_press: D2D1_COLOR_F,
    pub badge_idle_border: D2D1_COLOR_F,

    // Segmented thumb
    pub seg_thumb_bg: D2D1_COLOR_F,
    pub seg_thumb_border: D2D1_COLOR_F,
    pub seg_thumb_fg: D2D1_COLOR_F,

    // macOS thick volume pill
    pub vol_track_bg: D2D1_COLOR_F,
    pub vol_track_border: D2D1_COLOR_F,
    pub vol_fill: D2D1_COLOR_F,
    pub vol_fill_muted: D2D1_COLOR_F,
    pub vol_icon_on_fill: D2D1_COLOR_F,
    pub vol_icon_on_track: D2D1_COLOR_F,

    // iOS toggle switch
    pub switch_off: D2D1_COLOR_F,
    pub switch_on: D2D1_COLOR_F,
    pub switch_knob: D2D1_COLOR_F,

    // Typography
    pub ink_primary: D2D1_COLOR_F,
    pub ink_secondary: D2D1_COLOR_F,
    pub ink_muted: D2D1_COLOR_F,

    // Badges & semantic colors
    pub chip_bg: D2D1_COLOR_F,
    pub chip_border: D2D1_COLOR_F,
    pub sleep_bg: D2D1_COLOR_F,
    pub sleep_border: D2D1_COLOR_F,
    pub sleep_fg: D2D1_COLOR_F,

    pub batt_green: D2D1_COLOR_F,
    pub batt_amber: D2D1_COLOR_F,
    pub batt_red: D2D1_COLOR_F,
    pub batt_track: D2D1_COLOR_F,
    pub status_live: D2D1_COLOR_F,
    pub status_connecting: D2D1_COLOR_F,
    pub status_offline: D2D1_COLOR_F,
    pub focus_ring: D2D1_COLOR_F,

    // Toast
    pub toast_bg: D2D1_COLOR_F,
    pub toast_border: D2D1_COLOR_F,
    pub toast_text: D2D1_COLOR_F,

    // 3D AirPods & charging case palette
    pub hw_top: D2D1_COLOR_F,
    pub hw_mid: D2D1_COLOR_F,
    pub hw_bot: D2D1_COLOR_F,
    pub hw_shade: D2D1_COLOR_F,
    pub hw_rim: D2D1_COLOR_F,
    pub hw_cavity_dark: D2D1_COLOR_F,
    pub hw_cavity_mid: D2D1_COLOR_F,
    pub hw_grille: D2D1_COLOR_F,
    pub hw_metal: D2D1_COLOR_F,
}

pub fn query_system_ui_prefs() -> SystemUiPrefs {
    let mut p = SystemUiPrefs::default();
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    }
    .is_ok()
    {
        let mut val = 1u32;
        let mut sz = 4u32;
        let mut ty = REG_VALUE_TYPE(0);
        let dark_name = to_wide_null("AppsUseLightTheme");
        if unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(dark_name.as_ptr()),
                None,
                Some(&mut ty),
                Some((&mut val as *mut u32).cast::<u8>()),
                Some(&mut sz),
            )
        }
        .is_ok()
            && ty == REG_DWORD
        {
            p.system_dark = val == 0;
        }

        val = 1;
        sz = 4;
        ty = REG_VALUE_TYPE(0);
        let tr_name = to_wide_null("EnableTransparency");
        if unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(tr_name.as_ptr()),
                None,
                Some(&mut ty),
                Some((&mut val as *mut u32).cast::<u8>()),
                Some(&mut sz),
            )
        }
        .is_ok()
            && ty == REG_DWORD
        {
            p.transparency_enabled = val != 0;
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
    }

    let mut anim: i32 = 1;
    if unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut anim as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
    {
        p.animations_enabled = anim != 0;
    }

    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    if unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
    {
        p.high_contrast = (hc.dwFlags.0 & HCF_HIGHCONTRASTON.0) != 0;
    }
    p
}

pub fn resolve_theme(mode: ThemeMode, prefs: SystemUiPrefs, has_backdrop: bool) -> ThemeTokens {
    if prefs.high_contrast {
        let win = sys_color(COLOR_WINDOW, 1.0);
        let txt = sys_color(COLOR_WINDOWTEXT, 1.0);
        let btn = sys_color(COLOR_BTNFACE, 1.0);
        let btxt = sys_color(COLOR_BTNTEXT, 1.0);
        let hi = sys_color(COLOR_HIGHLIGHT, 1.0);
        let hitxt = sys_color(COLOR_HIGHLIGHTTEXT, 1.0);
        let gray = sys_color(COLOR_GRAYTEXT, 1.0);
        return ThemeTokens {
            is_dark: true,
            use_blur: false,
            high_contrast: true,
            card_fallback: win,
            veil_top: win,
            veil_mid: win,
            veil_bot: win,
            specular_top: rgba(0, 0, 0, 0.0),
            outer_rim: txt,
            inner_rim: txt,
            shadow: rgba(0, 0, 0, 0.0),
            divider: txt,
            tray_bg: btn,
            tray_border: txt,
            tray_hover: hi,
            tray_press: hi,
            trough_bg: btn,
            trough_border: txt,
            apple_blue: hi,
            apple_blue_bot: hi,
            apple_blue_glow: rgba(0, 0, 0, 0.0),
            on_accent: hitxt,
            badge_idle_bg: btn,
            badge_idle_hover: hi,
            badge_idle_press: hi,
            badge_idle_border: txt,
            seg_thumb_bg: hi,
            seg_thumb_border: txt,
            seg_thumb_fg: hitxt,
            vol_track_bg: btn,
            vol_track_border: txt,
            vol_fill: hi,
            vol_fill_muted: gray,
            vol_icon_on_fill: hitxt,
            vol_icon_on_track: txt,
            switch_off: gray,
            switch_on: hi,
            switch_knob: win,
            ink_primary: txt,
            ink_secondary: btxt,
            ink_muted: gray,
            chip_bg: btn,
            chip_border: txt,
            sleep_bg: btn,
            sleep_border: txt,
            sleep_fg: txt,
            batt_green: hi,
            batt_amber: hi,
            batt_red: hi,
            batt_track: gray,
            status_live: hi,
            status_connecting: hi,
            status_offline: gray,
            focus_ring: hi,
            toast_bg: win,
            toast_border: txt,
            toast_text: txt,
            hw_top: btn,
            hw_mid: btn,
            hw_bot: btn,
            hw_shade: gray,
            hw_rim: txt,
            hw_cavity_dark: win,
            hw_cavity_mid: gray,
            hw_grille: txt,
            hw_metal: txt,
        };
    }

    let dark = matches!(mode, ThemeMode::Dark)
        || (matches!(mode, ThemeMode::Auto) && prefs.system_dark);
    let use_blur = prefs.transparency_enabled && has_backdrop;

    if !dark {
        // Light macOS Sequoia Frosted Glass
        ThemeTokens {
            is_dark: false,
            use_blur,
            high_contrast: false,
            card_fallback: hex_rgb(0xF5F6F8, 0.98),
            veil_top: rgba(255, 255, 255, if use_blur { 0.80 } else { 0.97 }),
            veil_mid: rgba(246, 248, 252, if use_blur { 0.74 } else { 0.96 }),
            veil_bot: rgba(240, 243, 249, if use_blur { 0.78 } else { 0.97 }),
            specular_top: rgba(255, 255, 255, 0.65),
            outer_rim: rgba(0, 0, 0, 0.11),
            inner_rim: rgba(255, 255, 255, 0.88),
            shadow: hex_rgb(0x0B1220, 1.0),
            divider: rgba(0, 0, 0, 0.08),

            tray_bg: rgba(255, 255, 255, if use_blur { 0.56 } else { 0.88 }),
            tray_border: rgba(0, 0, 0, 0.065),
            tray_hover: rgba(255, 255, 255, 0.82),
            tray_press: rgba(0, 0, 0, 0.06),
            trough_bg: rgba(0, 0, 0, 0.062),
            trough_border: rgba(0, 0, 0, 0.06),

            apple_blue: hex_rgb(0x0A84FF, 1.0),
            apple_blue_bot: hex_rgb(0x0066EE, 1.0),
            apple_blue_glow: hex_rgb(0x007AFF, 0.30),
            on_accent: hex_rgb(0xFFFFFF, 1.0),
            badge_idle_bg: rgba(0, 0, 0, 0.07),
            badge_idle_hover: rgba(0, 0, 0, 0.12),
            badge_idle_press: rgba(0, 0, 0, 0.16),
            badge_idle_border: rgba(255, 255, 255, 0.55),

            seg_thumb_bg: rgba(255, 255, 255, 0.96),
            seg_thumb_border: rgba(0, 0, 0, 0.06),
            seg_thumb_fg: hex_rgb(0x1D1D1F, 1.0),

            vol_track_bg: rgba(0, 0, 0, 0.11),
            vol_track_border: rgba(0, 0, 0, 0.05),
            vol_fill: rgba(255, 255, 255, 0.96),
            vol_fill_muted: rgba(255, 255, 255, 0.45),
            vol_icon_on_fill: hex_rgb(0x3A3A3C, 1.0),
            vol_icon_on_track: hex_rgb(0x48484A, 1.0),

            switch_off: rgba(0, 0, 0, 0.16),
            switch_on: hex_rgb(0x34C759, 1.0),
            switch_knob: hex_rgb(0xFFFFFF, 1.0),

            ink_primary: hex_rgb(0x1D1D1F, 1.0),
            ink_secondary: hex_rgb(0x515154, 1.0),
            ink_muted: hex_rgb(0x7B7B80, 1.0),

            chip_bg: rgba(0, 0, 0, 0.055),
            chip_border: rgba(0, 0, 0, 0.08),
            sleep_bg: hex_rgb(0xE8F1FF, 0.92),
            sleep_border: hex_rgb(0x9BC5FF, 0.85),
            sleep_fg: hex_rgb(0x0066CC, 1.0),

            batt_green: hex_rgb(0x34C759, 1.0),
            batt_amber: hex_rgb(0xFF9500, 1.0),
            batt_red: hex_rgb(0xFF3B30, 1.0),
            batt_track: rgba(0, 0, 0, 0.095),
            status_live: hex_rgb(0x34C759, 1.0),
            status_connecting: hex_rgb(0x007AFF, 1.0),
            status_offline: hex_rgb(0x8E8E93, 1.0),
            focus_ring: hex_rgb(0x007AFF, 0.85),

            toast_bg: rgba(29, 29, 31, 0.92),
            toast_border: rgba(255, 255, 255, 0.14),
            toast_text: hex_rgb(0xFFFFFF, 1.0),

            // Pearl-white AirPods ceramic look
            hw_top: rgba(255, 255, 255, 1.0),
            hw_mid: rgba(242, 244, 247, 1.0),
            hw_bot: rgba(221, 226, 234, 1.0),
            hw_shade: rgba(154, 165, 182, 0.55),
            hw_rim: rgba(0, 0, 0, 0.11),
            hw_cavity_dark: rgba(145, 152, 164, 0.92),
            hw_cavity_mid: rgba(196, 202, 212, 0.88),
            hw_grille: rgba(42, 44, 48, 0.92),
            hw_metal: rgba(176, 182, 192, 0.95),
        }
    } else {
        // Dark macOS Sequoia Frosted Glass
        ThemeTokens {
            is_dark: true,
            use_blur,
            high_contrast: false,
            card_fallback: hex_rgb(0x1E1F24, 0.98),
            veil_top: rgba(42, 44, 52, if use_blur { 0.78 } else { 0.97 }),
            veil_mid: rgba(30, 32, 39, if use_blur { 0.76 } else { 0.96 }),
            veil_bot: rgba(24, 26, 32, if use_blur { 0.82 } else { 0.97 }),
            specular_top: rgba(255, 255, 255, 0.14),
            outer_rim: rgba(255, 255, 255, 0.18),
            inner_rim: rgba(255, 255, 255, 0.08),
            shadow: hex_rgb(0x000000, 1.0),
            divider: rgba(255, 255, 255, 0.10),

            tray_bg: rgba(255, 255, 255, 0.085),
            tray_border: rgba(255, 255, 255, 0.095),
            tray_hover: rgba(255, 255, 255, 0.145),
            tray_press: rgba(255, 255, 255, 0.06),
            trough_bg: rgba(0, 0, 0, 0.24),
            trough_border: rgba(255, 255, 255, 0.075),

            apple_blue: hex_rgb(0x1C8EFF, 1.0),
            apple_blue_bot: hex_rgb(0x0A74E6, 1.0),
            apple_blue_glow: hex_rgb(0x0A84FF, 0.42),
            on_accent: hex_rgb(0xFFFFFF, 1.0),
            badge_idle_bg: rgba(255, 255, 255, 0.12),
            badge_idle_hover: rgba(255, 255, 255, 0.20),
            badge_idle_press: rgba(255, 255, 255, 0.08),
            badge_idle_border: rgba(255, 255, 255, 0.11),

            seg_thumb_bg: rgba(255, 255, 255, 0.24),
            seg_thumb_border: rgba(255, 255, 255, 0.18),
            seg_thumb_fg: hex_rgb(0xFFFFFF, 1.0),

            vol_track_bg: rgba(255, 255, 255, 0.15),
            vol_track_border: rgba(255, 255, 255, 0.08),
            vol_fill: rgba(255, 255, 255, 0.94),
            vol_fill_muted: rgba(255, 255, 255, 0.30),
            vol_icon_on_fill: hex_rgb(0x2C2C2E, 1.0),
            vol_icon_on_track: rgba(255, 255, 255, 0.85),

            switch_off: rgba(255, 255, 255, 0.22),
            switch_on: hex_rgb(0x30D158, 1.0),
            switch_knob: hex_rgb(0xFFFFFF, 1.0),

            ink_primary: hex_rgb(0xF5F5F7, 1.0),
            ink_secondary: hex_rgb(0xC7C7CC, 1.0),
            ink_muted: hex_rgb(0x98989D, 1.0),

            chip_bg: rgba(255, 255, 255, 0.10),
            chip_border: rgba(255, 255, 255, 0.14),
            sleep_bg: rgba(10, 132, 255, 0.24),
            sleep_border: rgba(100, 178, 255, 0.42),
            sleep_fg: hex_rgb(0xA6D2FF, 1.0),

            batt_green: hex_rgb(0x30D158, 1.0),
            batt_amber: hex_rgb(0xFF9F0A, 1.0),
            batt_red: hex_rgb(0xFF453A, 1.0),
            batt_track: rgba(255, 255, 255, 0.14),
            status_live: hex_rgb(0x30D158, 1.0),
            status_connecting: hex_rgb(0x0A84FF, 1.0),
            status_offline: hex_rgb(0x8E8E93, 1.0),
            focus_ring: hex_rgb(0x64B5FF, 0.92),

            toast_bg: rgba(245, 245, 247, 0.94),
            toast_border: rgba(255, 255, 255, 0.30),
            toast_text: hex_rgb(0x1D1D1F, 1.0),

            // Soft ceramic pearl even in dark mode (signature Apple AirPods contrast)
            hw_top: rgba(250, 251, 254, 0.98),
            hw_mid: rgba(226, 230, 238, 0.96),
            hw_bot: rgba(186, 194, 208, 0.94),
            hw_shade: rgba(12, 16, 26, 0.55),
            hw_rim: rgba(255, 255, 255, 0.32),
            hw_cavity_dark: rgba(66, 72, 86, 0.96),
            hw_cavity_mid: rgba(124, 132, 148, 0.90),
            hw_grille: rgba(34, 36, 42, 0.95),
            hw_metal: rgba(196, 202, 214, 0.95),
        }
    }
}
