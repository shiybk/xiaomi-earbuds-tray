#pragma once

#include <windows.h>
#include <d2d1_1.h>

#include <cstdint>

namespace hs {

enum class ThemeMode : int {
    Auto = 0,
    Light = 1,
    Dark = 2,
};

struct SystemUiPrefs {
    bool system_dark = false;
    bool transparency_enabled = true;
    bool animations_enabled = true;
    bool high_contrast = false;
};

struct Metrics {
    static constexpr float CARD_W     = 368.0f;
    static constexpr float SHADOW_PAD = 18.0f;
    static constexpr float PAD_X      = 20.0f;
    static constexpr float PAD_TOP    = 18.0f;
    static constexpr float PAD_BOTTOM = 18.0f;
    static constexpr float W_IN       = CARD_W - PAD_X * 2.0f;  // 328.0f

    static constexpr float CARD_R     = 24.0f;
    static constexpr float CTRL_R     = 12.0f;
    static constexpr float PILL_R     = 10.0f;
    static constexpr float MICRO_R    = 8.0f;

    static constexpr float HEADER_H   = 48.0f;
    static constexpr float HEADER_BTN = 32.0f;
    static constexpr float BATT_H     = 44.0f;
    static constexpr float VOL_H      = 36.0f;
    static constexpr float VOL_NUM_W  = 56.0f;
    static constexpr float ANC_H      = 40.0f;
    static constexpr float MINI_ROW_H = 34.0f;
    static constexpr float TOGGLE_H   = 38.0f;
    static constexpr float DEV_ROW_H  = 34.0f;

    static constexpr float GAP_SECTION = 16.0f;
    static constexpr float GAP_DIVIDER = 14.0f;
    static constexpr float GAP_SIBLING = 8.0f;
};

inline D2D1_COLOR_F Rgba(uint8_t r, uint8_t g, uint8_t b, float a = 1.0f) {
    return D2D1::ColorF(r / 255.0f, g / 255.0f, b / 255.0f, a);
}

inline D2D1_COLOR_F HexRgb(uint32_t rgb, float a = 1.0f) {
    return D2D1::ColorF(((rgb >> 16) & 0xFF) / 255.0f,
                        ((rgb >> 8) & 0xFF) / 255.0f,
                        (rgb & 0xFF) / 255.0f, a);
}

inline D2D1_COLOR_F WithAlpha(D2D1_COLOR_F c, float a) {
    c.a *= a;
    return c;
}

inline D2D1_COLOR_F SysColorToD2D(int idx, float a = 1.0f) {
    DWORD col = GetSysColor(idx);
    return D2D1::ColorF(GetRValue(col) / 255.0f,
                        GetGValue(col) / 255.0f,
                        GetBValue(col) / 255.0f, a);
}

struct ThemeTokens {
    bool is_dark = false;
    bool use_blur = true;
    bool high_contrast = false;

    // Glass card & background
    D2D1_COLOR_F card_bg_fallback{};
    D2D1_COLOR_F veil_top{};
    D2D1_COLOR_F veil_mid{};
    D2D1_COLOR_F veil_bot{};
    D2D1_COLOR_F specular_top{};
    D2D1_COLOR_F specular_mid{};
    D2D1_COLOR_F outer_rim{};
    D2D1_COLOR_F inner_rim{};
    D2D1_COLOR_F shadow_color{};
    D2D1_COLOR_F divider{};
    float refraction_alpha = 0.20f;

    // Surfaces & troughs
    D2D1_COLOR_F trough_bg{};
    D2D1_COLOR_F trough_border{};
    D2D1_COLOR_F trough_lower_rim{};
    D2D1_COLOR_F tile_bg{};
    D2D1_COLOR_F tile_hover{};
    D2D1_COLOR_F tile_press{};
    D2D1_COLOR_F tile_border{};
    D2D1_COLOR_F tile_offline_bg{};
    D2D1_COLOR_F popover_bg{};
    D2D1_COLOR_F popover_border{};

    // Active / selected thumb & toggles
    D2D1_COLOR_F thumb_grad_top{};
    D2D1_COLOR_F thumb_grad_bot{};
    D2D1_COLOR_F thumb_border{};
    D2D1_COLOR_F on_thumb{};
    D2D1_COLOR_F pill_hover{};
    D2D1_COLOR_F pill_press{};

    // Slider & progress track
    D2D1_COLOR_F track_bg{};
    D2D1_COLOR_F track_border{};
    D2D1_COLOR_F track_fill{};
    D2D1_COLOR_F track_fill_muted{};
    D2D1_COLOR_F knob_bg{};
    D2D1_COLOR_F knob_border{};
    D2D1_COLOR_F knob_shadow{};
    D2D1_COLOR_F switch_track_off{};
    D2D1_COLOR_F switch_track_on{};
    D2D1_COLOR_F switch_knob{};

    // Typography inks
    D2D1_COLOR_F ink_primary{};
    D2D1_COLOR_F ink_secondary{};
    D2D1_COLOR_F ink_muted{};

    // Badges
    D2D1_COLOR_F badge_bg{};
    D2D1_COLOR_F badge_border{};
    D2D1_COLOR_F sleep_badge_bg{};
    D2D1_COLOR_F sleep_badge_border{};
    D2D1_COLOR_F sleep_badge_fg{};

    // Semantic status colors
    D2D1_COLOR_F accent{};
    D2D1_COLOR_F focus_ring{};
    D2D1_COLOR_F status_live{};
    D2D1_COLOR_F status_offline{};
    D2D1_COLOR_F status_connecting{};
    D2D1_COLOR_F warn_low{};
    D2D1_COLOR_F warn_low_bg{};
    D2D1_COLOR_F warn_low_border{};
    D2D1_COLOR_F charging{};

    // Toast
    D2D1_COLOR_F toast_bg{};
    D2D1_COLOR_F toast_border{};
    D2D1_COLOR_F toast_text{};

    // Lid-stage animation tokens
    D2D1_COLOR_F lid_veil{};
    D2D1_COLOR_F lid_case_top{};
    D2D1_COLOR_F lid_case_mid{};
    D2D1_COLOR_F lid_case_bot{};
    D2D1_COLOR_F lid_outline{};
    D2D1_COLOR_F lid_cavity{};
    D2D1_COLOR_F lid_glow{};
    D2D1_COLOR_F lid_bud_fill{};
    D2D1_COLOR_F lid_bud_shade{};
    D2D1_COLOR_F lid_shadow{};
};

inline SystemUiPrefs QuerySystemUiPrefs() {
    SystemUiPrefs p;
    HKEY k = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER,
                      L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                      0, KEY_QUERY_VALUE, &k) == ERROR_SUCCESS) {
        DWORD val = 1, sz = sizeof(val), type = 0;
        if (RegQueryValueExW(k, L"AppsUseLightTheme", nullptr, &type,
                             reinterpret_cast<BYTE*>(&val), &sz) == ERROR_SUCCESS &&
            type == REG_DWORD) {
            p.system_dark = (val == 0);
        }
        val = 1; sz = sizeof(val); type = 0;
        if (RegQueryValueExW(k, L"EnableTransparency", nullptr, &type,
                             reinterpret_cast<BYTE*>(&val), &sz) == ERROR_SUCCESS &&
            type == REG_DWORD) {
            p.transparency_enabled = (val != 0);
        }
        RegCloseKey(k);
    }

    BOOL anim = TRUE;
    if (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &anim, 0)) {
        p.animations_enabled = (anim != FALSE);
    }

    HIGHCONTRASTW hc{};
    hc.cbSize = sizeof(HIGHCONTRASTW);
    if (SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(HIGHCONTRASTW), &hc, 0)) {
        p.high_contrast = ((hc.dwFlags & HCF_HIGHCONTRASTON) != 0);
    }
    return p;
}

inline ThemeTokens ResolveTheme(ThemeMode mode, const SystemUiPrefs& prefs, bool has_backdrop = true) {
    ThemeTokens t;
    t.high_contrast = prefs.high_contrast;
    if (prefs.high_contrast) {
        t.is_dark = true;
        t.use_blur = false;
        D2D1_COLOR_F win = SysColorToD2D(COLOR_WINDOW);
        D2D1_COLOR_F txt = SysColorToD2D(COLOR_WINDOWTEXT);
        D2D1_COLOR_F btn = SysColorToD2D(COLOR_BTNFACE);
        D2D1_COLOR_F btxt = SysColorToD2D(COLOR_BTNTEXT);
        D2D1_COLOR_F hilight = SysColorToD2D(COLOR_HIGHLIGHT);
        D2D1_COLOR_F hitxt = SysColorToD2D(COLOR_HIGHLIGHTTEXT);
        D2D1_COLOR_F gray = SysColorToD2D(COLOR_GRAYTEXT);

        t.card_bg_fallback = win;
        t.veil_top = win;
        t.veil_mid = win;
        t.veil_bot = win;
        t.specular_top = Rgba(0, 0, 0, 0.0f);
        t.specular_mid = Rgba(0, 0, 0, 0.0f);
        t.outer_rim = txt;
        t.inner_rim = txt;
        t.shadow_color = Rgba(0, 0, 0, 0.0f);
        t.divider = txt;
        t.refraction_alpha = 0.0f;

        t.trough_bg = btn;
        t.trough_border = txt;
        t.trough_lower_rim = Rgba(0, 0, 0, 0.0f);
        t.tile_bg = btn;
        t.tile_hover = hilight;
        t.tile_press = hilight;
        t.tile_border = txt;
        t.tile_offline_bg = btn;
        t.popover_bg = win;
        t.popover_border = txt;

        t.thumb_grad_top = hilight;
        t.thumb_grad_bot = hilight;
        t.thumb_border = txt;
        t.on_thumb = hitxt;
        t.pill_hover = WithAlpha(hilight, 0.35f);
        t.pill_press = WithAlpha(hilight, 0.55f);

        t.track_bg = btn;
        t.track_border = txt;
        t.track_fill = hilight;
        t.track_fill_muted = gray;
        t.knob_bg = hitxt;
        t.knob_border = txt;
        t.knob_shadow = Rgba(0, 0, 0, 0.0f);
        t.switch_track_off = gray;
        t.switch_track_on = hilight;
        t.switch_knob = win;

        t.ink_primary = txt;
        t.ink_secondary = btxt;
        t.ink_muted = gray;

        t.badge_bg = btn;
        t.badge_border = txt;
        t.sleep_badge_bg = btn;
        t.sleep_badge_border = txt;
        t.sleep_badge_fg = txt;

        t.accent = hilight;
        t.focus_ring = hilight;
        t.status_live = hilight;
        t.status_offline = gray;
        t.status_connecting = hilight;
        t.warn_low = hilight;
        t.warn_low_bg = btn;
        t.warn_low_border = txt;
        t.charging = hilight;

        t.toast_bg = win;
        t.toast_border = txt;
        t.toast_text = txt;

        t.lid_veil = win;
        t.lid_case_top = btn;
        t.lid_case_mid = btn;
        t.lid_case_bot = btn;
        t.lid_outline = txt;
        t.lid_cavity = win;
        t.lid_glow = hilight;
        t.lid_bud_fill = btn;
        t.lid_bud_shade = gray;
        t.lid_shadow = Rgba(0, 0, 0, 0.0f);
        return t;
    }

    bool dark = (mode == ThemeMode::Dark) || (mode == ThemeMode::Auto && prefs.system_dark);
    t.is_dark = dark;
    t.use_blur = prefs.transparency_enabled && has_backdrop;

    if (!dark) {
        // Light Liquid Glass
        t.card_bg_fallback = HexRgb(0xF1F5FC, 0.98f);
        t.veil_top = Rgba(255, 255, 255, t.use_blur ? 0.80f : 0.97f);
        t.veil_mid = Rgba(248, 251, 255, t.use_blur ? 0.75f : 0.96f);
        t.veil_bot = Rgba(238, 244, 253, t.use_blur ? 0.78f : 0.97f);
        t.specular_top = Rgba(255, 255, 255, 0.54f);
        t.specular_mid = Rgba(255, 255, 255, 0.12f);
        t.outer_rim = Rgba(15, 23, 42, 0.13f);
        t.inner_rim = Rgba(255, 255, 255, 0.92f);
        t.shadow_color = HexRgb(0x0F172A);
        t.divider = Rgba(15, 23, 42, 0.08f);
        t.refraction_alpha = t.use_blur ? 0.20f : 0.08f;

        // Recessed cool-slate troughs so Light mode never washes out white-on-white
        t.trough_bg = Rgba(15, 23, 42, 0.058f);
        t.trough_border = Rgba(15, 23, 42, 0.105f);
        t.trough_lower_rim = Rgba(255, 255, 255, 0.74f);

        // Elevated frosted tiles & buttons
        t.tile_bg = Rgba(255, 255, 255, 0.78f);
        t.tile_hover = Rgba(255, 255, 255, 0.94f);
        t.tile_press = Rgba(226, 234, 246, 0.90f);
        t.tile_border = Rgba(15, 23, 42, 0.115f);
        t.tile_offline_bg = Rgba(241, 245, 249, 0.62f);
        t.popover_bg = Rgba(248, 251, 255, 0.88f);
        t.popover_border = Rgba(15, 23, 42, 0.12f);

        // Obsidian active thumb
        t.thumb_grad_top = HexRgb(0x242D3E, 0.96f);
        t.thumb_grad_bot = HexRgb(0x111722, 0.96f);
        t.thumb_border = Rgba(255, 255, 255, 0.20f);
        t.on_thumb = HexRgb(0xFFFFFF);
        t.pill_hover = Rgba(255, 255, 255, 0.56f);
        t.pill_press = Rgba(15, 23, 42, 0.09f);

        t.track_bg = Rgba(15, 23, 42, 0.12f);
        t.track_border = Rgba(255, 255, 255, 0.70f);
        t.track_fill = HexRgb(0x1E293B, 0.92f);
        t.track_fill_muted = HexRgb(0x1E293B, 0.25f);
        t.knob_bg = HexRgb(0xFFFFFF);
        t.knob_border = Rgba(15, 23, 42, 0.18f);
        t.knob_shadow = Rgba(15, 23, 42, 0.18f);
        t.switch_track_off = Rgba(15, 23, 42, 0.18f);
        t.switch_track_on = HexRgb(0x3B82F6, 0.96f);
        t.switch_knob = HexRgb(0xFFFFFF);

        t.ink_primary = HexRgb(0x0F172A);
        t.ink_secondary = HexRgb(0x3B4659);
        t.ink_muted = HexRgb(0x576378);

        t.badge_bg = Rgba(15, 23, 42, 0.06f);
        t.badge_border = Rgba(15, 23, 42, 0.12f);
        t.sleep_badge_bg = HexRgb(0xDBEAFE, 0.85f);
        t.sleep_badge_border = HexRgb(0x93C5FD, 0.85f);
        t.sleep_badge_fg = HexRgb(0x1D4ED8);

        t.accent = HexRgb(0x2563EB);
        t.focus_ring = HexRgb(0x2563EB, 0.88f);
        t.status_live = HexRgb(0x10B981);
        t.status_offline = HexRgb(0x64748B);
        t.status_connecting = HexRgb(0x3B82F6);
        t.warn_low = HexRgb(0xC2410C);
        t.warn_low_bg = Rgba(255, 237, 226, 0.94f);
        t.warn_low_border = HexRgb(0xFB923C, 0.55f);
        t.charging = HexRgb(0xD97706);

        t.toast_bg = HexRgb(0x1E293B, 0.94f);
        t.toast_border = Rgba(255, 255, 255, 0.16f);
        t.toast_text = HexRgb(0xF8FAFC);

        t.lid_veil = Rgba(247, 250, 255, 0.93f);
        t.lid_case_top = Rgba(255, 255, 255, 0.97f);
        t.lid_case_mid = Rgba(248, 251, 255, 0.95f);
        t.lid_case_bot = Rgba(235, 242, 253, 0.93f);
        t.lid_outline = Rgba(24, 31, 45, 0.90f);
        t.lid_cavity = Rgba(56, 68, 92, 0.72f);
        t.lid_glow = Rgba(120, 170, 255, 0.24f);
        t.lid_bud_fill = Rgba(246, 250, 255, 0.96f);
        t.lid_bud_shade = Rgba(196, 210, 232, 0.36f);
        t.lid_shadow = Rgba(34, 48, 74, 1.0f);
    } else {
        // Dark Obsidian Liquid Glass
        t.card_bg_fallback = HexRgb(0x131926, 0.98f);
        t.veil_top = Rgba(24, 32, 48, t.use_blur ? 0.80f : 0.97f);
        t.veil_mid = Rgba(17, 23, 36, t.use_blur ? 0.78f : 0.96f);
        t.veil_bot = Rgba(13, 18, 29, t.use_blur ? 0.84f : 0.97f);
        t.specular_top = Rgba(255, 255, 255, 0.11f);
        t.specular_mid = Rgba(255, 255, 255, 0.03f);
        t.outer_rim = Rgba(255, 255, 255, 0.16f);
        t.inner_rim = Rgba(255, 255, 255, 0.08f);
        t.shadow_color = HexRgb(0x020617);
        t.divider = Rgba(255, 255, 255, 0.10f);
        t.refraction_alpha = t.use_blur ? 0.24f : 0.10f;

        t.trough_bg = Rgba(255, 255, 255, 0.07f);
        t.trough_border = Rgba(255, 255, 255, 0.12f);
        t.trough_lower_rim = Rgba(255, 255, 255, 0.05f);

        t.tile_bg = Rgba(255, 255, 255, 0.085f);
        t.tile_hover = Rgba(255, 255, 255, 0.145f);
        t.tile_press = Rgba(255, 255, 255, 0.05f);
        t.tile_border = Rgba(255, 255, 255, 0.14f);
        t.tile_offline_bg = Rgba(255, 255, 255, 0.045f);
        t.popover_bg = Rgba(26, 35, 52, 0.92f);
        t.popover_border = Rgba(255, 255, 255, 0.16f);

        // Luminous frosted-ivory active thumb in dark mode (>13:1 text contrast)
        t.thumb_grad_top = HexRgb(0xF8FAFC, 0.96f);
        t.thumb_grad_bot = HexRgb(0xE2E8F0, 0.94f);
        t.thumb_border = Rgba(255, 255, 255, 0.40f);
        t.on_thumb = HexRgb(0x0F172A);
        t.pill_hover = Rgba(255, 255, 255, 0.10f);
        t.pill_press = Rgba(255, 255, 255, 0.05f);

        t.track_bg = Rgba(255, 255, 255, 0.14f);
        t.track_border = Rgba(255, 255, 255, 0.12f);
        t.track_fill = HexRgb(0x60A5FA, 0.94f);
        t.track_fill_muted = HexRgb(0x94A3B8, 0.28f);
        t.knob_bg = HexRgb(0xF8FAFC);
        t.knob_border = Rgba(15, 23, 42, 0.25f);
        t.knob_shadow = Rgba(0, 0, 0, 0.45f);
        t.switch_track_off = Rgba(255, 255, 255, 0.20f);
        t.switch_track_on = HexRgb(0x3B82F6, 0.92f);
        t.switch_knob = HexRgb(0xFFFFFF);

        t.ink_primary = HexRgb(0xF8FAFC);
        t.ink_secondary = HexRgb(0xCBD5E1);
        t.ink_muted = HexRgb(0x94A3B8);

        t.badge_bg = Rgba(255, 255, 255, 0.09f);
        t.badge_border = Rgba(255, 255, 255, 0.15f);
        t.sleep_badge_bg = HexRgb(0x1E3A8A, 0.55f);
        t.sleep_badge_border = HexRgb(0x60A5FA, 0.45f);
        t.sleep_badge_fg = HexRgb(0xBFDBFE);

        t.accent = HexRgb(0x60A5FA);
        t.focus_ring = HexRgb(0x93C5FD, 0.92f);
        t.status_live = HexRgb(0x34D399);
        t.status_offline = HexRgb(0x94A3B8);
        t.status_connecting = HexRgb(0x60A5FA);
        t.warn_low = HexRgb(0xFB923C);
        t.warn_low_bg = Rgba(154, 52, 18, 0.34f);
        t.warn_low_border = HexRgb(0xFB923C, 0.55f);
        t.charging = HexRgb(0xFBBF24);

        t.toast_bg = HexRgb(0xF8FAFC, 0.95f);
        t.toast_border = Rgba(255, 255, 255, 0.24f);
        t.toast_text = HexRgb(0x0F172A);

        t.lid_veil = Rgba(15, 21, 34, 0.92f);
        t.lid_case_top = Rgba(52, 63, 84, 0.97f);
        t.lid_case_mid = Rgba(38, 47, 65, 0.95f);
        t.lid_case_bot = Rgba(26, 33, 48, 0.94f);
        t.lid_outline = Rgba(226, 232, 240, 0.85f);
        t.lid_cavity = Rgba(15, 23, 42, 0.85f);
        t.lid_glow = Rgba(96, 165, 250, 0.32f);
        t.lid_bud_fill = Rgba(226, 232, 240, 0.94f);
        t.lid_bud_shade = Rgba(100, 116, 139, 0.42f);
        t.lid_shadow = Rgba(2, 6, 23, 1.0f);
    }

    return t;
}

}  // namespace hs
