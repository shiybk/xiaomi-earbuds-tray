#include <windows.h>
#include <commctrl.h>
#include <shellapi.h>
#include <wincodec.h>
#include <d2d1_1.h>
#include <dwrite.h>

#include "smtc_ble.h"
#include "ui_glass.h"
#include "ui_icons.h"
#include "ui_theme.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <tuple>
#include <utility>
#include <vector>

namespace hs {

namespace {

constexpr UINT ID_TRAY_ICON     = 1;
constexpr UINT_PTR TIMER_ANIM   = 101;
constexpr UINT_PTR TIMER_IDLE   = 102;
constexpr UINT_PTR TIMER_TOAST  = 103;
constexpr UINT_PTR TIMER_SLEEP  = 104;

enum MenuId : UINT {
    IDM_OPEN       = 1001,
    IDM_SLEEP_0    = 1010,
    IDM_SLEEP_15   = 1011,
    IDM_SLEEP_30   = 1012,
    IDM_SLEEP_60   = 1013,
    IDM_THEME_AUTO = 1016,
    IDM_THEME_LIGHT= 1017,
    IDM_THEME_DARK = 1018,
    IDM_AUTOSTART  = 1020,
    IDM_DIAG       = 1030,
    IDM_REDISCOVER = 1031,
    IDM_QUIT       = 1040,
    IDM_DEV_BASE   = 1100,
};

struct HitZone {
    enum Kind {
        None, CoverArt, SwitchBtn, ExpandBtn,
        DevItem, BatteryChip,
        MuteBtn, VolumeTrack,
        AncPill,
        AncLevelPill, EqPill,
        GameToggle, MultipointToggle,
    } kind = None;
    D2D1_RECT_F rect{};
    int index = 0;
    uint64_t dev_mac = 0;
    bool interactive = true;
    bool enabled = true;
    bool circular = false;
    std::string tooltip;
};

int64_t SteadyMs() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

float Clamp01(float v) { return v < 0.0f ? 0.0f : (v > 1.0f ? 1.0f : v); }
float Lerp(float a, float b, float t) { return a + (b - a) * t; }
float EaseOutCubic(float t) {
    t = Clamp01(t);
    float u = 1.0f - t;
    return 1.0f - u * u * u;
}

bool PtInRectF(const D2D1_RECT_F& r, float x, float y) {
    return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

D2D1_RECT_F InflateRectF(const D2D1_RECT_F& r, float d) {
    return D2D1::RectF(r.left - d, r.top - d, r.right + d, r.bottom + d);
}

// 3-pass O(N) separable box blur (approximates Gaussian without scaling artifacts)
void BoxBlur3Passes(std::vector<uint8_t>& bgra, int w, int h, int radius) {
    if (w <= 2 || h <= 2 || radius < 1) return;
    std::vector<uint8_t> tmp(bgra.size());

    auto pass_h = [&](const std::vector<uint8_t>& src, std::vector<uint8_t>& dst) {
        int win = radius * 2 + 1;
        for (int y = 0; y < h; ++y) {
            const uint8_t* row = src.data() + y * w * 4;
            uint8_t* out = dst.data() + y * w * 4;
            int sb = 0, sg = 0, sr = 0;
            for (int k = -radius; k <= radius; ++k) {
                int x = std::clamp(k, 0, w - 1);
                sb += row[x * 4 + 0];
                sg += row[x * 4 + 1];
                sr += row[x * 4 + 2];
            }
            for (int x = 0; x < w; ++x) {
                out[x * 4 + 0] = static_cast<uint8_t>(sb / win);
                out[x * 4 + 1] = static_cast<uint8_t>(sg / win);
                out[x * 4 + 2] = static_cast<uint8_t>(sr / win);
                out[x * 4 + 3] = 255;
                int x_add = std::clamp(x + radius + 1, 0, w - 1);
                int x_sub = std::clamp(x - radius, 0, w - 1);
                sb += row[x_add * 4 + 0] - row[x_sub * 4 + 0];
                sg += row[x_add * 4 + 1] - row[x_sub * 4 + 1];
                sr += row[x_add * 4 + 2] - row[x_sub * 4 + 2];
            }
        }
    };

    auto pass_v = [&](const std::vector<uint8_t>& src, std::vector<uint8_t>& dst) {
        int win = radius * 2 + 1;
        for (int x = 0; x < w; ++x) {
            int sb = 0, sg = 0, sr = 0;
            for (int k = -radius; k <= radius; ++k) {
                int y = std::clamp(k, 0, h - 1);
                const uint8_t* p = src.data() + (y * w + x) * 4;
                sb += p[0];
                sg += p[1];
                sr += p[2];
            }
            for (int y = 0; y < h; ++y) {
                uint8_t* o = dst.data() + (y * w + x) * 4;
                o[0] = static_cast<uint8_t>(sb / win);
                o[1] = static_cast<uint8_t>(sg / win);
                o[2] = static_cast<uint8_t>(sr / win);
                o[3] = 255;
                int y_add = std::clamp(y + radius + 1, 0, h - 1);
                int y_sub = std::clamp(y - radius, 0, h - 1);
                const uint8_t* pa = src.data() + (y_add * w + x) * 4;
                const uint8_t* ps = src.data() + (y_sub * w + x) * 4;
                sb += pa[0] - ps[0];
                sg += pa[1] - ps[1];
                sr += pa[2] - ps[2];
            }
        }
    };

    for (int i = 0; i < 3; ++i) {
        pass_h(bgra, tmp);
        pass_v(tmp, bgra);
    }
}

bool SaveDibToPng(HBITMAP dib, int pw, int ph, const std::wstring& out_path) {
    IWICImagingFactory* wic = nullptr;
    bool saved = false;
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                   __uuidof(IWICImagingFactory), reinterpret_cast<void**>(&wic))) && wic) {
        IWICBitmap* wbmp = nullptr;
        if (SUCCEEDED(wic->CreateBitmapFromHBITMAP(dib, nullptr, WICBitmapIgnoreAlpha, &wbmp)) && wbmp) {
            IWICStream* stream = nullptr;
            if (SUCCEEDED(wic->CreateStream(&stream)) && stream) {
                if (SUCCEEDED(stream->InitializeFromFilename(out_path.c_str(), GENERIC_WRITE))) {
                    IWICBitmapEncoder* enc = nullptr;
                    if (SUCCEEDED(wic->CreateEncoder(GUID_ContainerFormatPng, nullptr, &enc)) && enc) {
                        if (SUCCEEDED(enc->Initialize(stream, WICBitmapEncoderNoCache))) {
                            IWICBitmapFrameEncode* frm = nullptr;
                            if (SUCCEEDED(enc->CreateNewFrame(&frm, nullptr)) && frm) {
                                frm->Initialize(nullptr);
                                frm->SetSize(static_cast<UINT>(pw), static_cast<UINT>(ph));
                                WICPixelFormatGUID fmt = GUID_WICPixelFormat32bppBGRA;
                                frm->SetPixelFormat(&fmt);
                                frm->WriteSource(wbmp, nullptr);
                                frm->Commit();
                                enc->Commit();
                                frm->Release();
                                saved = true;
                            }
                        }
                        enc->Release();
                    }
                }
                stream->Release();
            }
            wbmp->Release();
        }
        wic->Release();
    }
    return saved;
}

void PaintSyntheticWallpaper(ID2D1RenderTarget* target, float x0, float y0, float w, float h, bool dark_wall) {
    D2D1_RECT_F rc{x0, y0, x0 + w, y0 + h};
    D2D1_GRADIENT_STOP wstops[3] = {
        {0.0f, dark_wall ? Rgba(15, 22, 38) : Rgba(124, 156, 210)},
        {0.5f, dark_wall ? Rgba(28, 36, 58) : Rgba(205, 219, 242)},
        {1.0f, dark_wall ? Rgba(18, 25, 42) : Rgba(142, 160, 196)},
    };
    ID2D1GradientStopCollection* wgsc = nullptr;
    ID2D1LinearGradientBrush* wlg = nullptr;
    if (SUCCEEDED(target->CreateGradientStopCollection(wstops, 3, &wgsc)) && wgsc) {
        if (SUCCEEDED(target->CreateLinearGradientBrush(
                D2D1::LinearGradientBrushProperties(D2D1::Point2F(x0, y0), D2D1::Point2F(x0 + w, y0 + h)),
                wgsc, &wlg)) && wlg) {
            target->FillRectangle(rc, wlg);
            wlg->Release();
        }
        wgsc->Release();
    }

    struct Blob { float fx, fy, fr; D2D1_COLOR_F col; };
    const Blob light_blobs[3] = {
        {0.18f, 0.16f, 0.55f, Rgba(255, 206, 156, 0.82f)},
        {0.86f, 0.34f, 0.52f, Rgba(140, 190, 255, 0.78f)},
        {0.62f, 0.92f, 0.55f, Rgba(182, 150, 240, 0.72f)},
    };
    const Blob dark_blobs[3] = {
        {0.20f, 0.22f, 0.56f, Rgba(56, 114, 232, 0.48f)},
        {0.82f, 0.28f, 0.50f, Rgba(148, 84, 224, 0.42f)},
        {0.55f, 0.88f, 0.54f, Rgba(28, 178, 168, 0.34f)},
    };
    const Blob* blobs = dark_wall ? dark_blobs : light_blobs;
    for (int i = 0; i < 3; ++i) {
        D2D1_GRADIENT_STOP bs[2] = {{0.0f, blobs[i].col}, {1.0f, Rgba(255, 255, 255, 0.0f)}};
        ID2D1GradientStopCollection* bgsc = nullptr;
        ID2D1RadialGradientBrush* brgb = nullptr;
        if (SUCCEEDED(target->CreateGradientStopCollection(bs, 2, &bgsc)) && bgsc) {
            float rad = blobs[i].fr * std::max(w, h);
            if (SUCCEEDED(target->CreateRadialGradientBrush(
                    D2D1::RadialGradientBrushProperties(D2D1::Point2F(x0 + blobs[i].fx * w, y0 + blobs[i].fy * h),
                                                        D2D1::Point2F(0, 0), rad, rad),
                    bgsc, &brgb)) && brgb) {
                target->FillRectangle(rc, brgb);
                brgb->Release();
            }
            bgsc->Release();
        }
    }
}

ID2D1Bitmap* CaptureAndBlurDibRegion(ID2D1RenderTarget* rt, HDC mem_dc, void* dib_bits, int dib_w, int dib_h,
                                     int rx, int ry, int rw, int rh) {
    if (!rt || !dib_bits || rw <= 4 || rh <= 4) return nullptr;
    (void)mem_dc;
    int bw = std::max(8, rw / 2);
    int bh = std::max(8, rh / 2);
    std::vector<uint8_t> px(static_cast<size_t>(bw * bh * 4), 0);
    const uint8_t* src = static_cast<const uint8_t*>(dib_bits);
    for (int y = 0; y < bh; ++y) {
        int sy = std::clamp(ry + y * 2, 0, dib_h - 1);
        for (int x = 0; x < bw; ++x) {
            int sx = std::clamp(rx + x * 2, 0, dib_w - 1);
            const uint8_t* sp = src + (sy * dib_w + sx) * 4;
            uint8_t* dp = px.data() + (y * bw + x) * 4;
            dp[0] = sp[0];
            dp[1] = sp[1];
            dp[2] = sp[2];
            dp[3] = 255;
        }
    }
    BoxBlur3Passes(px, bw, bh, 7);
    ID2D1Bitmap* bmp = nullptr;
    rt->CreateBitmap(D2D1::SizeU(bw, bh), px.data(), bw * 4,
                     D2D1::BitmapProperties(D2D1::PixelFormat(
                         DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)),
                     &bmp);
    return bmp;
}

std::vector<uint8_t> MakeSyntheticArt(uint32_t c0, uint32_t c1) {
    std::vector<uint8_t> out(96 * 96 * 4);
    uint8_t r0 = (c0 >> 16) & 0xFF, g0 = (c0 >> 8) & 0xFF, b0 = c0 & 0xFF;
    uint8_t r1 = (c1 >> 16) & 0xFF, g1 = (c1 >> 8) & 0xFF, b1 = c1 & 0xFF;
    for (int y = 0; y < 96; ++y) {
        for (int x = 0; x < 96; ++x) {
            float u = x / 95.0f, v = y / 95.0f;
            float k = Clamp01(0.55f * u + 0.45f * v);
            uint8_t r = static_cast<uint8_t>(Lerp(r0, r1, k));
            uint8_t g = static_cast<uint8_t>(Lerp(g0, g1, k));
            uint8_t b = static_cast<uint8_t>(Lerp(b0, b1, k));
            size_t idx = static_cast<size_t>((y * 96 + x) * 4);
            out[idx + 0] = b;
            out[idx + 1] = g;
            out[idx + 2] = r;
            out[idx + 3] = 255;
        }
    }
    return out;
}

}  // namespace

// Global hook instance pointer (WH_MOUSE_LL runs on panel thread)
struct GlassPanel::Impl {
    inline static Impl* g_hook_panel = nullptr;
    HINSTANCE hinst = nullptr;
    HWND hwnd = nullptr;
    HWND tooltip_hwnd = nullptr;
    PanelCallbacks cbs;

    ID2D1Factory* d2d_fac = nullptr;
    IDWriteFactory* dw_fac = nullptr;
    ID2D1DCRenderTarget* rt = nullptr;
    ID2D1SolidColorBrush* br = nullptr;
    ID2D1StrokeStyle* round_cap = nullptr;
    IDWriteTypography* typo_tabular = nullptr;

    IDWriteTextFormat* tf_title   = nullptr;
    IDWriteTextFormat* tf_body    = nullptr;
    IDWriteTextFormat* tf_body_b  = nullptr;
    IDWriteTextFormat* tf_batt_val= nullptr;
    IDWriteTextFormat* tf_sub     = nullptr;
    IDWriteTextFormat* tf_micro   = nullptr;
    IDWriteTextFormat* tf_num     = nullptr;

    HDC mem_dc = nullptr;
    HBITMAP dib = nullptr;
    HBITMAP old_bmp = nullptr;
    void* dib_bits = nullptr;
    int dib_w = 0, dib_h = 0;

    ID2D1Bitmap* bg_bmp = nullptr;
    float bg_strip_top_dip = 0.0f;
    float bg_strip_h_dip = 0.0f;
    float bg_bmp_w_px = 0.0f;
    float bg_bmp_h_px = 0.0f;

    ID2D1Bitmap* art_bmp = nullptr;
    uint64_t art_bmp_seq = 0;

    float dpi = 96.0f;
    float card_h = 250.0f;
    int card_x_px = 0;
    int anchor_bottom_px = 0;
    RECT work_rect_px{};

    bool visible = false;
    bool tray_added = false;
    HICON tray_icon = nullptr;
    std::string last_tip;
    std::wstring active_tooltip;

    SystemUiPrefs ui_prefs{};

    // Interactive state
    bool picker_open = false;
    bool dragging_vol = false;
    HitZone::Kind hover_kind = HitZone::None;
    int hover_idx = -1;
    HitZone::Kind pressed_kind = HitZone::None;
    int pressed_idx = -1;
    HitZone::Kind focus_kind = HitZone::None;
    int focus_idx = -1;
    std::vector<HitZone> hits;

    // Animations
    float anc_slider_pos = 0.0f;  // 0=ANC, 1=Trans, 2=Off
    float anc_slider_from = 0.0f;
    float anc_slider_to = 0.0f;
    int64_t anc_anim_start = 0;
    bool anc_animating = false;

    bool lid_playing = false;
    int64_t lid_start = 0;
    int64_t lid_last = -1000000;

    int64_t shake_start = 0;
    int shake_idx = -1;
    bool shaking = false;

    std::string toast_text;
    int64_t toast_until = 0;

    // Click-away hook & grace
    HHOOK mouse_hook = nullptr;
    int64_t grace_until = 0;
    int64_t dismissed_at = 0;
    int64_t activated_at = 0;
    bool was_active = false;

    bool InitD2D() {
        if (rt && br) return true;
        if (!d2d_fac && FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &d2d_fac))) return false;
        if (!dw_fac && FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                                                  reinterpret_cast<IUnknown**>(&dw_fac)))) return false;

        if (!round_cap && d2d_fac) {
            D2D1_STROKE_STYLE_PROPERTIES sp = D2D1::StrokeStyleProperties(
                D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND);
            d2d_fac->CreateStrokeStyle(&sp, nullptr, 0, &round_cap);
        }

        if (!typo_tabular && dw_fac) {
            if (SUCCEEDED(dw_fac->CreateTypography(&typo_tabular)) && typo_tabular) {
                DWRITE_FONT_FEATURE feat{DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, 1};
                typo_tabular->AddFontFeature(feat);
            }
        }

        auto make_tf = [&](float sz, DWRITE_FONT_WEIGHT wt, DWRITE_TEXT_ALIGNMENT align,
                           bool ellipsis, IDWriteTextFormat** out) {
            if (*out) return;
            dw_fac->CreateTextFormat(L"Microsoft YaHei UI", nullptr, wt, DWRITE_FONT_STYLE_NORMAL,
                                     DWRITE_FONT_STRETCH_NORMAL, sz, L"zh-CN", out);
            if (*out) {
                (*out)->SetTextAlignment(align);
                (*out)->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                (*out)->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if (ellipsis) {
                    IDWriteInlineObject* trim = nullptr;
                    if (SUCCEEDED(dw_fac->CreateEllipsisTrimmingSign(*out, &trim)) && trim) {
                        DWRITE_TRIMMING tr{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
                        (*out)->SetTrimming(&tr, trim);
                        trim->Release();
                    }
                }
            }
        };

        make_tf(14.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING,  true,  &tf_title);
        make_tf(12.5f, DWRITE_FONT_WEIGHT_MEDIUM,    DWRITE_TEXT_ALIGNMENT_CENTER,   true,  &tf_body);
        make_tf(12.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,   true,  &tf_body_b);
        make_tf(13.5f, DWRITE_FONT_WEIGHT_BOLD,      DWRITE_TEXT_ALIGNMENT_TRAILING, false, &tf_batt_val);
        make_tf(11.5f, DWRITE_FONT_WEIGHT_MEDIUM,    DWRITE_TEXT_ALIGNMENT_LEADING,  true,  &tf_sub);
        make_tf(10.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,   false, &tf_micro);
        make_tf(24.0f, DWRITE_FONT_WEIGHT_BOLD,      DWRITE_TEXT_ALIGNMENT_TRAILING, false, &tf_num);

        D2D1_RENDER_TARGET_PROPERTIES props = D2D1::RenderTargetProperties(
            D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED),
            96.0f, 96.0f);
        if (FAILED(d2d_fac->CreateDCRenderTarget(&props, &rt)) || !rt) return false;
        rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt->CreateSolidColorBrush(Rgba(15, 23, 42), &br);
        return br != nullptr;
    }

    void ReleaseD2D() {
        if (bg_bmp) { bg_bmp->Release(); bg_bmp = nullptr; }
        if (art_bmp) { art_bmp->Release(); art_bmp = nullptr; }
        art_bmp_seq = 0;
        if (br) { br->Release(); br = nullptr; }
        if (rt) { rt->Release(); rt = nullptr; }
        for (auto** p : {&tf_title, &tf_body, &tf_body_b, &tf_batt_val, &tf_sub, &tf_micro, &tf_num}) {
            if (*p) { (*p)->Release(); *p = nullptr; }
        }
        if (typo_tabular) { typo_tabular->Release(); typo_tabular = nullptr; }
        if (round_cap) { round_cap->Release(); round_cap = nullptr; }
        if (dw_fac) { dw_fac->Release(); dw_fac = nullptr; }
        if (d2d_fac) { d2d_fac->Release(); d2d_fac = nullptr; }
        if (mem_dc) {
            if (old_bmp) SelectObject(mem_dc, old_bmp);
            if (dib) DeleteObject(dib);
            DeleteDC(mem_dc);
            mem_dc = nullptr;
            dib = nullptr;
            old_bmp = nullptr;
            dib_bits = nullptr;
        }
        dib_w = dib_h = 0;
    }

    bool EnsureDib(int pw, int ph) {
        if (mem_dc && dib && dib_w == pw && dib_h == ph) return true;
        if (mem_dc) {
            if (old_bmp) SelectObject(mem_dc, old_bmp);
            if (dib) DeleteObject(dib);
            DeleteDC(mem_dc);
            mem_dc = nullptr;
            dib = nullptr;
            old_bmp = nullptr;
            dib_bits = nullptr;
        }
        HDC sdc = GetDC(nullptr);
        mem_dc = CreateCompatibleDC(sdc);
        BITMAPINFO bmi{};
        bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth = pw;
        bmi.bmiHeader.biHeight = -ph;  // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        void* bits = nullptr;
        dib = CreateDIBSection(sdc, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
        ReleaseDC(nullptr, sdc);
        if (!mem_dc || !dib) return false;
        old_bmp = static_cast<HBITMAP>(SelectObject(mem_dc, dib));
        dib_bits = bits;
        dib_w = pw;
        dib_h = ph;
        return true;
    }

    void EnsureTooltipWindow() {
        if (tooltip_hwnd || !hwnd) return;
        INITCOMMONCONTROLSEX icc{sizeof(INITCOMMONCONTROLSEX), ICC_WIN95_CLASSES};
        InitCommonControlsEx(&icc);
        tooltip_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            TOOLTIPS_CLASSW, nullptr,
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
            hwnd, nullptr, hinst, nullptr);
        if (!tooltip_hwnd) return;
        SetWindowPos(tooltip_hwnd, HWND_TOPMOST, 0, 0, 0, 0,
                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SendMessageW(tooltip_hwnd, TTM_SETMAXTIPWIDTH, 0, 280);
        SendMessageW(tooltip_hwnd, TTM_SETDELAYTIME, TTDT_INITIAL, 380);
        SendMessageW(tooltip_hwnd, TTM_SETDELAYTIME, TTDT_RESHOW, 120);

        TOOLINFOW ti{};
        ti.cbSize = sizeof(TOOLINFOW);
        ti.uFlags = TTF_SUBCLASS | TTF_IDISHWND | TTF_TRANSPARENT;
        ti.hwnd = hwnd;
        ti.uId = reinterpret_cast<UINT_PTR>(hwnd);
        ti.lpszText = const_cast<LPWSTR>(L"");
        SendMessageW(tooltip_hwnd, TTM_ADDTOOLW, 0, reinterpret_cast<LPARAM>(&ti));
    }

    void UpdateHoverTooltip(const HitZone* hz) {
        if (!tooltip_hwnd || !hwnd) return;
        std::wstring next = (hz && !hz->tooltip.empty()) ? Utf8ToWide(hz->tooltip) : L"";
        if (next == active_tooltip) return;
        active_tooltip = next;

        TOOLINFOW ti{};
        ti.cbSize = sizeof(TOOLINFOW);
        ti.hwnd = hwnd;
        ti.uId = reinterpret_cast<UINT_PTR>(hwnd);
        ti.lpszText = const_cast<LPWSTR>(active_tooltip.c_str());
        SendMessageW(tooltip_hwnd, TTM_UPDATETIPTEXTW, 0, reinterpret_cast<LPARAM>(&ti));
        if (active_tooltip.empty()) {
            SendMessageW(tooltip_hwnd, TTM_POP, 0, 0);
        }
    }

    ThemeMode CurrentThemeMode() const {
        int m = cbs.cfg ? std::clamp(cbs.cfg->theme_mode, 0, 2) : 0;
        return static_cast<ThemeMode>(m);
    }

    int AncModeToPillIdx(int m) const {
        if (m == 1) return 0;  // 降噪
        if (m == 2) return 1;  // 通透
        return 2;              // 关闭
    }
    int PillIdxToAncMode(int idx) const {
        if (idx == 0) return 1;
        if (idx == 1) return 2;
        return 0;
    }

    float ComputeCardHeight(const HeadsetSnapshot& hs, size_t paired_count) const {
        float h = Metrics::PAD_TOP + Metrics::HEADER_H;
        if (picker_open && paired_count >= 2) {
            size_t rows = std::min<size_t>(4, paired_count);
            h += 10.0f + static_cast<float>(rows) * Metrics::DEV_ROW_H + 8.0f;
        }
        h += Metrics::GAP_SECTION + Metrics::BATT_H;
        h += Metrics::GAP_SECTION + Metrics::VOL_H;

        bool show_anc = hs.cap_anc || (hs.state == LinkState::Offline) || (hs.transport == TransportKind::None);
        if (show_anc) {
            h += Metrics::GAP_SECTION + Metrics::ANC_H;
        }

        bool has_ext = hs.cap_anc_level || hs.cap_eq || hs.cap_game || hs.cap_multipoint;
        bool show_drawer = has_ext && (!cbs.cfg || cbs.cfg->drawer_open);
        if (show_drawer) {
            h += Metrics::GAP_DIVIDER + 10.0f;
            if (hs.cap_anc_level && (hs.anc_mode == 1 || hs.anc_mode == 2)) {
                h += Metrics::MINI_ROW_H + Metrics::GAP_SIBLING;
            }
            if (hs.cap_eq) {
                h += Metrics::MINI_ROW_H + Metrics::GAP_SIBLING;
            }
            if (hs.cap_game || hs.cap_multipoint) {
                h += Metrics::TOGGLE_H + 4.0f;
            }
        }
        h += Metrics::PAD_BOTTOM;
        return h;
    }

    // Capture a tall vertical backdrop strip anchored to anchor_bottom_px so dynamic expand/collapse never flickers
    void CaptureBackdropStrip() {
        if (bg_bmp) { bg_bmp->Release(); bg_bmp = nullptr; }
        ui_prefs = QuerySystemUiPrefs();
        if (!ui_prefs.transparency_enabled || ui_prefs.high_contrast) return;

        float scale = dpi / 96.0f;
        constexpr float MAX_STRIP_DIP = 560.0f;
        int cw = std::max(16, static_cast<int>(std::lround(Metrics::CARD_W * scale)));
        int max_ch = std::max(16, static_cast<int>(std::lround(MAX_STRIP_DIP * scale)));
        int strip_top_px = std::max(static_cast<int>(work_rect_px.top), anchor_bottom_px - max_ch);
        int strip_h_px = std::max(16, anchor_bottom_px - strip_top_px);

        bg_strip_top_dip = strip_top_px / scale;
        bg_strip_h_dip = strip_h_px / scale;

        int bw = std::max(8, cw / 2);
        int bh = std::max(8, strip_h_px / 2);

        HDC sdc = GetDC(nullptr);
        HDC tmp_dc = CreateCompatibleDC(sdc);
        BITMAPINFO bmi{};
        bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth = bw;
        bmi.bmiHeader.biHeight = -bh;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        void* bits = nullptr;
        HBITMAP hbmp = CreateDIBSection(sdc, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (tmp_dc && hbmp && bits) {
            HBITMAP old = static_cast<HBITMAP>(SelectObject(tmp_dc, hbmp));
            SetStretchBltMode(tmp_dc, HALFTONE);
            StretchBlt(tmp_dc, 0, 0, bw, bh, sdc, card_x_px, strip_top_px, cw, strip_h_px, SRCCOPY);
            SelectObject(tmp_dc, old);

            std::vector<uint8_t> px(static_cast<size_t>(bw * bh * 4));
            std::memcpy(px.data(), bits, px.size());
            BoxBlur3Passes(px, bw, bh, 7);

            if (rt) {
                if (SUCCEEDED(rt->CreateBitmap(D2D1::SizeU(bw, bh), px.data(), bw * 4,
                                               D2D1::BitmapProperties(D2D1::PixelFormat(
                                                   DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)),
                                               &bg_bmp)) && bg_bmp) {
                    bg_bmp_w_px = static_cast<float>(bw);
                    bg_bmp_h_px = static_cast<float>(bh);
                }
            }
        }
        if (hbmp) DeleteObject(hbmp);
        if (tmp_dc) DeleteDC(tmp_dc);
        ReleaseDC(nullptr, sdc);
    }

    void SyncArtBitmap(const MediaSnapshot& m) {
        if (!rt) return;
        if (!m.has_session || m.art_bgra.empty() || m.art_w <= 0 || m.art_h <= 0) {
            if (art_bmp) { art_bmp->Release(); art_bmp = nullptr; }
            art_bmp_seq = 0;
            return;
        }
        if (art_bmp && art_bmp_seq == m.art_seq) return;
        if (art_bmp) { art_bmp->Release(); art_bmp = nullptr; }
        rt->CreateBitmap(
            D2D1::SizeU(static_cast<UINT32>(m.art_w), static_cast<UINT32>(m.art_h)),
            m.art_bgra.data(), static_cast<UINT32>(m.art_w * 4),
            D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)),
            &art_bmp);
        art_bmp_seq = m.art_seq;
    }

    bool HasLowBatteryPulse(const HeadsetSnapshot& hs) const {
        if (!visible || !ui_prefs.animations_enabled || hs.state != LinkState::Live) return false;
        auto low = [](int v) { return v >= 0 && v <= 10; };
        return low(hs.batt_l) || low(hs.batt_r) || low(hs.batt_c);
    }

    void EnsureAnimTimer(const HeadsetSnapshot& hs) {
        if (!hwnd) return;
        bool need = visible && ui_prefs.animations_enabled &&
                    (lid_playing || anc_animating || shaking || HasLowBatteryPulse(hs));
        if (need) {
            SetTimer(hwnd, TIMER_ANIM, 16, nullptr);
        } else {
            KillTimer(hwnd, TIMER_ANIM);
        }
    }

    void DrawTextTabular(ID2D1RenderTarget* target, const std::wstring& txt, IDWriteTextFormat* tf,
                         const D2D1_RECT_F& rc, ID2D1SolidColorBrush* brush) {
        if (!dw_fac || !tf || txt.empty()) return;
        float w = std::max(1.0f, rc.right - rc.left);
        float h = std::max(1.0f, rc.bottom - rc.top);
        IDWriteTextLayout* layout = nullptr;
        if (SUCCEEDED(dw_fac->CreateTextLayout(txt.c_str(), static_cast<UINT32>(txt.size()),
                                               tf, w, h, &layout)) && layout) {
            if (typo_tabular) {
                layout->SetTypography(typo_tabular, DWRITE_TEXT_RANGE{0, static_cast<UINT32>(txt.size())});
            }
            target->DrawTextLayout(D2D1::Point2F(rc.left, rc.top), layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            layout->Release();
        } else {
            target->DrawText(txt.c_str(), static_cast<UINT32>(txt.size()), tf, rc, brush);
        }
    }

    void FillLinearGradRounded(ID2D1RenderTarget* target, const D2D1_RECT_F& rc, float radius,
                               D2D1_COLOR_F top_col, D2D1_COLOR_F bot_col) {
        D2D1_GRADIENT_STOP stops[2] = {{0.0f, top_col}, {1.0f, bot_col}};
        ID2D1GradientStopCollection* gsc = nullptr;
        ID2D1LinearGradientBrush* lgb = nullptr;
        if (SUCCEEDED(target->CreateGradientStopCollection(stops, 2, &gsc)) && gsc) {
            if (SUCCEEDED(target->CreateLinearGradientBrush(
                    D2D1::LinearGradientBrushProperties(D2D1::Point2F(rc.left, rc.top),
                                                        D2D1::Point2F(rc.left, rc.bottom)),
                    gsc, &lgb)) && lgb) {
                target->FillRoundedRectangle(D2D1::RoundedRect(rc, radius, radius), lgb);
                lgb->Release();
            }
            gsc->Release();
        }
    }

    void RenderGlassCard(ID2D1RenderTarget* target, const D2D1_RECT_F& card, const ThemeTokens& theme,
                         const MediaSnapshot& ms, ID2D1Bitmap* bg_override, float card_y_dip) {
        // 1. Soft per-pixel anti-aliased drop shadow
        if (!theme.high_contrast) {
            float shadow_mul = theme.is_dark ? 2.1f : 1.0f;
            for (auto [grow, dy, al] : {std::tuple{13.0f, 6.0f, 0.025f},
                                        {8.0f,  4.0f, 0.045f},
                                        {4.0f,  2.5f, 0.065f},
                                        {1.4f,  1.0f, 0.085f}}) {
                br->SetColor(WithAlpha(theme.shadow_color, std::min(0.42f, al * shadow_mul)));
                D2D1_RECT_F sr{card.left - grow, card.top - grow + dy,
                               card.right + grow, card.bottom + grow + dy};
                target->FillRoundedRectangle(D2D1::RoundedRect(sr, Metrics::CARD_R + grow, Metrics::CARD_R + grow), br);
            }
        }

        // 2. Clipped Glass Body
        ID2D1RoundedRectangleGeometry* clip_geo = nullptr;
        ID2D1Layer* clip_layer = nullptr;
        d2d_fac->CreateRoundedRectangleGeometry(D2D1::RoundedRect(card, Metrics::CARD_R, Metrics::CARD_R), &clip_geo);
        target->CreateLayer(&clip_layer);
        if (clip_geo && clip_layer) {
            target->PushLayer(D2D1::LayerParameters(card, clip_geo), clip_layer);
        }

        ID2D1Bitmap* use_bg = theme.use_blur ? (bg_override ? bg_override : bg_bmp) : nullptr;
        if (use_bg) {
            if (bg_override) {
                target->DrawBitmap(bg_override, card, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            } else if (bg_strip_h_dip > 1.0f && bg_bmp_h_px > 1.0f) {
                float rel_top = std::max(0.0f, card_y_dip - bg_strip_top_dip);
                float src_top = std::clamp((rel_top / bg_strip_h_dip) * bg_bmp_h_px, 0.0f, bg_bmp_h_px - 2.0f);
                float src_bot = std::clamp(((rel_top + card_h) / bg_strip_h_dip) * bg_bmp_h_px,
                                           src_top + 1.0f, bg_bmp_h_px);
                D2D1_RECT_F src_rc{0.0f, src_top, bg_bmp_w_px, src_bot};
                target->DrawBitmap(use_bg, card, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, &src_rc);
            } else {
                target->DrawBitmap(use_bg, card, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            }
        } else {
            br->SetColor(theme.card_bg_fallback);
            target->FillRectangle(card, br);
        }

        // Main glass veil
        {
            D2D1_GRADIENT_STOP stops[3] = {
                {0.0f,  theme.veil_top},
                {0.55f, theme.veil_mid},
                {1.0f,  theme.veil_bot},
            };
            ID2D1GradientStopCollection* gsc = nullptr;
            ID2D1LinearGradientBrush* lgb = nullptr;
            if (SUCCEEDED(target->CreateGradientStopCollection(stops, 3, &gsc)) && gsc) {
                if (SUCCEEDED(target->CreateLinearGradientBrush(
                        D2D1::LinearGradientBrushProperties(D2D1::Point2F(card.left, card.top),
                                                            D2D1::Point2F(card.left, card.bottom)),
                        gsc, &lgb)) && lgb) {
                    target->FillRectangle(card, lgb);
                    lgb->Release();
                }
                gsc->Release();
            }
        }

        // Top-left specular highlight
        if (!theme.high_contrast) {
            D2D1_GRADIENT_STOP stops[3] = {
                {0.0f,  theme.specular_top},
                {0.55f, theme.specular_mid},
                {1.0f,  WithAlpha(theme.specular_mid, 0.0f)},
            };
            ID2D1GradientStopCollection* gsc = nullptr;
            ID2D1RadialGradientBrush* rgb = nullptr;
            if (SUCCEEDED(target->CreateGradientStopCollection(stops, 3, &gsc)) && gsc) {
                if (SUCCEEDED(target->CreateRadialGradientBrush(
                        D2D1::RadialGradientBrushProperties(
                            D2D1::Point2F(card.left + Metrics::CARD_W * 0.28f, card.top + 6.0f),
                            D2D1::Point2F(0, 0), Metrics::CARD_W * 0.95f, card_h * 0.78f),
                        gsc, &rgb)) && rgb) {
                    target->FillRectangle(card, rgb);
                    rgb->Release();
                }
                gsc->Release();
            }
        }

        // Bottom-right dynamic refraction tint from album accent color
        if (theme.refraction_alpha > 0.0f) {
            uint32_t acc = (ms.has_session && !ms.art_bgra.empty()) ? ms.accent_rgb : 0x7EB0FF;
            D2D1_GRADIENT_STOP stops[2] = {
                {0.0f, HexRgb(acc, theme.refraction_alpha)},
                {1.0f, HexRgb(acc, 0.0f)},
            };
            ID2D1GradientStopCollection* gsc = nullptr;
            ID2D1RadialGradientBrush* rgb = nullptr;
            if (SUCCEEDED(target->CreateGradientStopCollection(stops, 2, &gsc)) && gsc) {
                if (SUCCEEDED(target->CreateRadialGradientBrush(
                        D2D1::RadialGradientBrushProperties(
                            D2D1::Point2F(card.right - 34.0f, card.bottom - 8.0f),
                            D2D1::Point2F(0, 0), Metrics::CARD_W * 0.72f, card_h * 0.65f),
                        gsc, &rgb)) && rgb) {
                    target->FillRectangle(card, rgb);
                    rgb->Release();
                }
                gsc->Release();
            }
        }

        if (clip_layer) target->PopLayer();
        if (clip_layer) clip_layer->Release();
        if (clip_geo) clip_geo->Release();

        // Outer & inner glass rims
        br->SetColor(theme.outer_rim);
        target->DrawRoundedRectangle(D2D1::RoundedRect(
            D2D1::RectF(card.left + 0.5f, card.top + 0.5f, card.right - 0.5f, card.bottom - 0.5f),
            Metrics::CARD_R, Metrics::CARD_R), br, theme.high_contrast ? 1.5f : 1.0f);
        if (!theme.high_contrast) {
            br->SetColor(theme.inner_rim);
            target->DrawRoundedRectangle(D2D1::RoundedRect(
                D2D1::RectF(card.left + 1.4f, card.top + 1.4f, card.right - 1.4f, card.bottom - 1.4f),
                Metrics::CARD_R - 1.0f, Metrics::CARD_R - 1.0f), br, 1.15f);
        }
    }

    void RenderHeader(ID2D1RenderTarget* target, const ThemeTokens& theme,
                      const HeadsetSnapshot& hs, const AudioSnapshot& au, const MediaSnapshot& ms,
                      const std::vector<PairedDevice>& paired, float x0, float w_in, float& y,
                      int sleep_left_min) {
        bool live = (hs.state == LinkState::Live);
        bool has_ext = hs.cap_anc_level || hs.cap_eq || hs.cap_game || hs.cap_multipoint;
        bool show_switch = paired.size() >= 2;

        // Album art / device emblem (48x48)
        D2D1_RECT_F art_rc{x0, y, x0 + 48.0f, y + 48.0f};
        bool art_hov = (hover_kind == HitZone::CoverArt);
        bool art_press = (pressed_kind == HitZone::CoverArt);
        D2D1_RECT_F art_draw = art_press ? InflateRectF(art_rc, -0.8f) : art_rc;
        hits.push_back({HitZone::CoverArt, art_rc, 0, 0, true, true, false,
                        "点击重播耳机开盖动画"});
        {
            if (!theme.high_contrast) {
                br->SetColor(WithAlpha(theme.shadow_color, theme.is_dark ? 0.34f : 0.11f));
                target->FillRoundedRectangle(D2D1::RoundedRect(
                    D2D1::RectF(art_draw.left, art_draw.top + 2.0f, art_draw.right, art_draw.bottom + 2.5f),
                    Metrics::CTRL_R, Metrics::CTRL_R), br);
            }
            ID2D1RoundedRectangleGeometry* ag = nullptr;
            ID2D1Layer* al = nullptr;
            d2d_fac->CreateRoundedRectangleGeometry(D2D1::RoundedRect(art_draw, Metrics::CTRL_R, Metrics::CTRL_R), &ag);
            target->CreateLayer(&al);
            if (ag && al) target->PushLayer(D2D1::LayerParameters(art_draw, ag), al);
            if (art_bmp && live && ms.has_session) {
                target->DrawBitmap(art_bmp, art_draw, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            } else {
                br->SetColor(art_hov ? theme.tile_hover : theme.tile_bg);
                target->FillRectangle(art_draw, br);
                DrawGlyph(target, d2d_fac, round_cap, br, "headphone",
                          D2D1::RectF(art_draw.left + 13.0f, art_draw.top + 13.0f,
                                      art_draw.right - 13.0f, art_draw.bottom - 13.0f),
                          theme.ink_secondary, 1.6f);
            }
            if (al) target->PopLayer();
            if (al) al->Release();
            if (ag) ag->Release();

            br->SetColor(art_hov ? WithAlpha(theme.accent, 0.72f) : theme.tile_border);
            target->DrawRoundedRectangle(D2D1::RoundedRect(art_draw, Metrics::CTRL_R, Metrics::CTRL_R),
                                         br, art_hov ? 1.5f : 1.1f);
        }

        // Right 32x32 header circular icon buttons
        float rx_right = x0 + w_in;
        auto draw_header_btn = [&](HitZone::Kind kind, const char* glyph, bool active_state, const char* tip) {
            D2D1_RECT_F br_rc{rx_right - Metrics::HEADER_BTN, y + 8.0f,
                              rx_right, y + 8.0f + Metrics::HEADER_BTN};
            hits.push_back({kind, br_rc, 0, 0, true, true, true, tip});
            bool hov = (hover_kind == kind);
            bool prs = (pressed_kind == kind);
            float rad = prs ? 14.8f : 16.0f;
            D2D1_POINT_2F c{(br_rc.left + br_rc.right) * 0.5f, (br_rc.top + br_rc.bottom) * 0.5f};

            D2D1_COLOR_F fill = active_state ? theme.thumb_grad_top
                                             : (prs ? theme.tile_press : (hov ? theme.tile_hover : theme.tile_bg));
            D2D1_COLOR_F fg = active_state ? theme.on_thumb : theme.ink_secondary;
            br->SetColor(fill);
            target->FillEllipse(D2D1::Ellipse(c, rad, rad), br);
            br->SetColor(active_state ? theme.thumb_border : theme.tile_border);
            target->DrawEllipse(D2D1::Ellipse(c, rad, rad), br, 1.0f);
            DrawGlyph(target, d2d_fac, round_cap, br, glyph,
                      D2D1::RectF(br_rc.left + 8.0f, br_rc.top + 8.0f,
                                  br_rc.right - 8.0f, br_rc.bottom - 8.0f),
                      fg, 1.65f);
            rx_right -= (Metrics::HEADER_BTN + Metrics::GAP_SIBLING);
        };

        if (has_ext) {
            bool open = cbs.cfg ? cbs.cfg->drawer_open : true;
            draw_header_btn(HitZone::ExpandBtn, open ? "chev_up" : "chev_down", false,
                            open ? "收起进阶功能" : "展开进阶功能");
        }
        if (show_switch) {
            draw_header_btn(HitZone::SwitchBtn, "switch", picker_open, "切换已配对蓝牙设备");
        }

        // Title & Subtitle
        float tx = art_rc.right + 12.0f;
        float tw = std::max(40.0f, rx_right - tx - 6.0f);
        std::string dev_title = !hs.name.empty() ? hs.name
                                : (!au.display_name.empty() ? au.display_name : "蓝牙耳机");
        std::string title_str;
        std::string sub_str;
        if (!live) {
            title_str = dev_title;
            sub_str = (hs.state == LinkState::Connecting) ? "正在连接耳机…" : "耳机未连接";
        } else if (ms.has_session) {
            title_str = !ms.title.empty() ? ms.title : (!ms.app.empty() ? ms.app : "正在播放");
            if (!ms.app.empty() && !ms.artist.empty()) sub_str = ms.app + " · " + ms.artist;
            else sub_str = !ms.app.empty() ? ms.app : ms.artist;
        } else {
            title_str = dev_title;
            sub_str = "已连接 · 未播放";
        }

        // Update CoverArt tooltip to also reveal full track/device title when truncated
        if (!hits.empty() && hits.back().kind != HitZone::CoverArt) {
            for (auto& hz : hits) {
                if (hz.kind == HitZone::CoverArt) {
                    hz.tooltip = title_str + (sub_str.empty() ? "" : ("\n" + sub_str)) + "\n（点击重播开盖动画）";
                    break;
                }
            }
        }

        float title_x = tx;
        D2D1_COLOR_F dot_col = live ? theme.status_live
                                    : ((hs.state == LinkState::Connecting) ? theme.status_connecting : theme.status_offline);
        br->SetColor(dot_col);
        target->FillEllipse(D2D1::Ellipse(D2D1::Point2F(tx + 3.5f, y + 14.5f), 3.5f, 3.5f), br);
        title_x += 12.0f;

        std::wstring wt = Utf8ToWide(title_str);
        br->SetColor(theme.ink_primary);
        target->DrawText(wt.c_str(), static_cast<UINT32>(wt.size()), tf_title,
                         D2D1::RectF(title_x, y + 3.0f, tx + tw, y + 25.0f), br);

        // Micro badges on subtitle row (right-aligned): Sleep timer + Codec/Transport
        float sub_right = tx + tw;
        if (sleep_left_min > 0) {
            std::string stxt = std::to_string(sleep_left_min) + "m";
            float sw = std::max(44.0f, static_cast<float>(stxt.size()) * 6.5f + 26.0f);
            D2D1_RECT_F srb{sub_right - sw, y + 26.5f, sub_right, y + 44.5f};
            br->SetColor(theme.sleep_badge_bg);
            target->FillRoundedRectangle(D2D1::RoundedRect(srb, Metrics::MICRO_R, Metrics::MICRO_R), br);
            br->SetColor(theme.sleep_badge_border);
            target->DrawRoundedRectangle(D2D1::RoundedRect(srb, Metrics::MICRO_R, Metrics::MICRO_R), br, 0.85f);
            DrawGlyph(target, d2d_fac, round_cap, br, "moon",
                      D2D1::RectF(srb.left + 5.0f, srb.top + 3.5f, srb.left + 16.0f, srb.bottom - 3.5f),
                      theme.sleep_badge_fg, 1.5f);
            std::wstring wst = Utf8ToWide(stxt);
            br->SetColor(theme.sleep_badge_fg);
            target->DrawText(wst.c_str(), static_cast<UINT32>(wst.size()), tf_micro,
                             D2D1::RectF(srb.left + 16.0f, srb.top, srb.right - 4.0f, srb.bottom), br);
            sub_right -= (sw + 6.0f);
        }

        std::string badge;
        if (live) {
            badge = !hs.codec_name.empty() ? hs.codec_name : TransportLabel(hs.transport);
        }
        if (!badge.empty()) {
            float bw = std::max(36.0f, static_cast<float>(badge.size()) * 6.6f + 14.0f);
            D2D1_RECT_F brc{sub_right - bw, y + 26.5f, sub_right, y + 44.5f};
            br->SetColor(theme.badge_bg);
            target->FillRoundedRectangle(D2D1::RoundedRect(brc, Metrics::MICRO_R, Metrics::MICRO_R), br);
            br->SetColor(theme.badge_border);
            target->DrawRoundedRectangle(D2D1::RoundedRect(brc, Metrics::MICRO_R, Metrics::MICRO_R), br, 0.85f);
            std::wstring wb = Utf8ToWide(badge);
            br->SetColor(theme.ink_secondary);
            target->DrawText(wb.c_str(), static_cast<UINT32>(wb.size()), tf_micro, brc, br);
            sub_right -= (bw + 6.0f);
        }

        if (!sub_str.empty() && sub_right > tx + 10.0f) {
            std::wstring ws = Utf8ToWide(sub_str);
            br->SetColor(theme.ink_secondary);
            target->DrawText(ws.c_str(), static_cast<UINT32>(ws.size()), tf_sub,
                             D2D1::RectF(tx, y + 25.5f, sub_right, y + 45.5f), br);
        }

        y += Metrics::HEADER_H;
    }

    void RenderDevicePicker(ID2D1RenderTarget* target, const ThemeTokens& theme,
                            const HeadsetSnapshot& hs, const std::vector<PairedDevice>& paired,
                            float x0, float w_in, float& y) {
        if (!picker_open || paired.size() < 2) return;
        y += 10.0f;
        size_t rows = std::min<size_t>(4, paired.size());
        D2D1_RECT_F prc{x0, y, x0 + w_in, y + static_cast<float>(rows) * Metrics::DEV_ROW_H + 8.0f};
        br->SetColor(theme.popover_bg);
        target->FillRoundedRectangle(D2D1::RoundedRect(prc, Metrics::CTRL_R, Metrics::CTRL_R), br);
        br->SetColor(theme.popover_border);
        target->DrawRoundedRectangle(D2D1::RoundedRect(prc, Metrics::CTRL_R, Metrics::CTRL_R), br, 1.0f);

        float ry = y + 4.0f;
        for (size_t i = 0; i < rows; ++i) {
            const auto& pd = paired[i];
            D2D1_RECT_F item_rc{x0 + 4.0f, ry + 1.0f, x0 + w_in - 4.0f, ry + Metrics::DEV_ROW_H - 1.0f};
            std::string dstr = pd.name.empty() ? pd.mac_str : pd.name;
            hits.push_back({HitZone::DevItem, item_rc, static_cast<int>(i), pd.mac, true, true, false,
                            "切换到 " + dstr});
            bool active_dev = (pd.mac == hs.mac);
            bool hov = (hover_kind == HitZone::DevItem && hover_idx == static_cast<int>(i));
            bool prs = (pressed_kind == HitZone::DevItem && pressed_idx == static_cast<int>(i));

            if (active_dev || hov || prs) {
                br->SetColor(prs ? theme.tile_press : (active_dev ? theme.tile_hover : theme.tile_bg));
                target->FillRoundedRectangle(D2D1::RoundedRect(item_rc, Metrics::MICRO_R, Metrics::MICRO_R), br);
                if (active_dev) {
                    br->SetColor(theme.tile_border);
                    target->DrawRoundedRectangle(D2D1::RoundedRect(item_rc, Metrics::MICRO_R, Metrics::MICRO_R), br, 0.8f);
                }
            }
            if (active_dev) {
                DrawGlyph(target, d2d_fac, round_cap, br, "check",
                          D2D1::RectF(item_rc.left + 8.0f, ry + 10.0f, item_rc.left + 22.0f, ry + 24.0f),
                          theme.accent, 1.9f);
            }
            std::wstring dname = Utf8ToWide(dstr);
            br->SetColor(theme.ink_primary);
            target->DrawText(dname.c_str(), static_cast<UINT32>(dname.size()), tf_sub,
                             D2D1::RectF(item_rc.left + 26.0f, ry, item_rc.right - 64.0f, ry + Metrics::DEV_ROW_H), br);

            const char* tag = pd.has_rcsp_uuid ? "RCSP" : (pd.has_gfps ? "Fast Pair" : (pd.has_ble ? "BLE" : "系统"));
            D2D1_RECT_F tag_rc{item_rc.right - 60.0f, ry + 8.0f, item_rc.right - 8.0f, ry + Metrics::DEV_ROW_H - 8.0f};
            br->SetColor(theme.badge_bg);
            target->FillRoundedRectangle(D2D1::RoundedRect(tag_rc, 6.0f, 6.0f), br);
            std::wstring wtag = Utf8ToWide(tag);
            br->SetColor(theme.ink_muted);
            target->DrawText(wtag.c_str(), static_cast<UINT32>(wtag.size()), tf_micro, tag_rc, br);
            ry += Metrics::DEV_ROW_H;
        }
        y = prc.bottom;
    }

    void RenderBatteryRow(ID2D1RenderTarget* target, const ThemeTokens& theme,
                          const HeadsetSnapshot& hs, float x0, float w_in, float& y, float pulse_v) {
        y += Metrics::GAP_SECTION;
        bool live = (hs.state == LinkState::Live);
        float chip_w = (w_in - Metrics::GAP_SIBLING * 2.0f) / 3.0f;
        struct ChipDef { const wchar_t* label; const char* full_name; int val; bool chg; } chips[3] = {
            {L"左", "左耳", hs.batt_l, hs.chg_l},
            {L"盒", "充电盒", hs.batt_c, hs.chg_c},
            {L"右", "右耳", hs.batt_r, hs.chg_r},
        };
        for (int i = 0; i < 3; ++i) {
            float cx0 = x0 + static_cast<float>(i) * (chip_w + Metrics::GAP_SIBLING);
            D2D1_RECT_F crc{cx0, y, cx0 + chip_w, y + Metrics::BATT_H};
            float base_op = live ? 1.0f : 0.56f;
            int val = chips[i].val;
            bool low20 = val >= 0 && val <= 20;
            bool low10 = val >= 0 && val <= 10;

            std::string tip = chips[i].full_name;
            if (!live) {
                tip += (val >= 0) ? (" 上次读数 " + std::to_string(val) + "%（耳机未连接）") : " 电量未知（耳机未连接）";
            } else if (val < 0) {
                tip += " 电量未知（合盖或未取出）";
            } else {
                tip += " " + std::to_string(val) + "%";
                if (chips[i].chg) tip += " · 充电中";
                else if (low20) tip += " · 低电量";
            }
            hits.push_back({HitZone::BatteryChip, crc, i, 0, false, false, false, tip});

            D2D1_COLOR_F bg = low10 ? theme.warn_low_bg
                                    : (live ? theme.tile_bg : theme.tile_offline_bg);
            br->SetColor(WithAlpha(bg, base_op));
            target->FillRoundedRectangle(D2D1::RoundedRect(crc, Metrics::CTRL_R, Metrics::CTRL_R), br);

            D2D1_COLOR_F edge = low10 ? theme.warn_low_border : theme.tile_border;
            br->SetColor(WithAlpha(edge, (val < 0 ? 0.55f : 1.0f) * base_op));
            target->DrawRoundedRectangle(D2D1::RoundedRect(crc, Metrics::CTRL_R, Metrics::CTRL_R), br, 0.95f);

            // Top row: label on left, optional charging bolt beside label, tabular value on right
            br->SetColor(WithAlpha(theme.ink_secondary, base_op));
            target->DrawText(chips[i].label, 1, tf_sub,
                             D2D1::RectF(crc.left + 10.0f, crc.top + 5.0f, crc.left + 28.0f, crc.top + 28.0f), br);

            if (chips[i].chg && val >= 0) {
                DrawGlyph(target, d2d_fac, round_cap, br, "bolt",
                          D2D1::RectF(crc.left + 25.0f, crc.top + 10.5f, crc.left + 37.0f, crc.top + 22.5f),
                          WithAlpha(theme.charging, base_op), 1.35f);
            }

            std::wstring vtxt = (val < 0) ? L"—" : (std::to_wstring(val) + L"%");
            D2D1_COLOR_F vcol = (val < 0)
                                ? WithAlpha(theme.ink_muted, 0.72f * base_op)
                                : (low20 ? WithAlpha(theme.warn_low, base_op * (low10 ? pulse_v : 1.0f))
                                         : WithAlpha(theme.ink_primary, base_op));
            br->SetColor(vcol);
            DrawTextTabular(target, vtxt, tf_batt_val,
                            D2D1::RectF(crc.left + 36.0f, crc.top + 5.0f, crc.right - 10.0f, crc.top + 28.0f), br);

            // Bottom liquid progress micro-bar (3.5pt height)
            D2D1_RECT_F tr{crc.left + 10.0f, crc.bottom - 9.5f, crc.right - 10.0f, crc.bottom - 6.0f};
            br->SetColor(WithAlpha(theme.track_bg, (val < 0 ? 0.45f : 1.0f) * base_op));
            target->FillRoundedRectangle(D2D1::RoundedRect(tr, 1.75f, 1.75f), br);
            if (val >= 0) {
                float fw = (tr.right - tr.left) * (static_cast<float>(val) / 100.0f);
                if (fw >= 2.5f) {
                    D2D1_RECT_F fl{tr.left, tr.top, tr.left + fw, tr.bottom};
                    D2D1_COLOR_F fcol = low20 ? theme.warn_low
                                              : (chips[i].chg ? theme.charging : theme.accent);
                    br->SetColor(WithAlpha(fcol, 0.90f * base_op));
                    target->FillRoundedRectangle(D2D1::RoundedRect(fl, 1.75f, 1.75f), br);
                }
            }
        }
        y += Metrics::BATT_H;
    }

    void RenderVolumeRow(ID2D1RenderTarget* target, const ThemeTokens& theme,
                         const AudioSnapshot& au, float x0, float w_in, float& y) {
        y += Metrics::GAP_SECTION;
        D2D1_RECT_F mute_rc{x0, y, x0 + Metrics::VOL_H, y + Metrics::VOL_H};
        bool mute_hov = (hover_kind == HitZone::MuteBtn);
        bool mute_prs = (pressed_kind == HitZone::MuteBtn);
        hits.push_back({HitZone::MuteBtn, mute_rc, 0, 0, true, au.valid, true,
                        au.muted ? "取消静音 (M)" : "静音 (M)"});
        {
            D2D1_POINT_2F mc{mute_rc.left + Metrics::VOL_H * 0.5f, mute_rc.top + Metrics::VOL_H * 0.5f};
            float rad = mute_prs ? 16.5f : 18.0f;
            D2D1_COLOR_F mfill = au.muted ? theme.thumb_grad_top
                                          : (mute_prs ? theme.tile_press : (mute_hov ? theme.tile_hover : theme.tile_bg));
            D2D1_COLOR_F mfg = au.muted ? theme.on_thumb : theme.ink_secondary;
            br->SetColor(WithAlpha(mfill, au.valid ? 1.0f : 0.55f));
            target->FillEllipse(D2D1::Ellipse(mc, rad, rad), br);
            br->SetColor(WithAlpha(au.muted ? theme.thumb_border : theme.tile_border, au.valid ? 1.0f : 0.55f));
            target->DrawEllipse(D2D1::Ellipse(mc, rad, rad), br, 1.0f);

            const char* vol_glyph = au.muted ? "mute" : ((au.volume > 0 && au.volume < 50) ? "vol_low" : "vol");
            DrawGlyph(target, d2d_fac, round_cap, br, vol_glyph,
                      D2D1::RectF(mute_rc.left + 8.5f, mute_rc.top + 8.5f,
                                  mute_rc.right - 8.5f, mute_rc.bottom - 8.5f),
                      WithAlpha(mfg, au.valid ? 1.0f : 0.48f), 1.7f);
        }

        // Fixed 56pt tabular volume readout on right
        D2D1_RECT_F num_rc{x0 + w_in - Metrics::VOL_NUM_W, y, x0 + w_in, y + Metrics::VOL_H};
        {
            std::wstring vnum = au.muted ? L"--" : std::to_wstring(au.volume);
            br->SetColor(au.muted ? theme.ink_muted : theme.ink_primary);
            DrawTextTabular(target, vnum, tf_num,
                            D2D1::RectF(num_rc.left, num_rc.top - 1.0f, num_rc.right - 15.0f, num_rc.bottom), br);
            if (!au.muted) {
                br->SetColor(theme.ink_muted);
                target->DrawText(L"%", 1, tf_micro,
                                 D2D1::RectF(num_rc.right - 15.0f, num_rc.top + 12.0f, num_rc.right, num_rc.bottom - 2.0f), br);
            }
        }

        // Custom glass slider track (full 36pt hit height)
        D2D1_RECT_F sl_hit{mute_rc.right + 10.0f, y, num_rc.left - 10.0f, y + Metrics::VOL_H};
        hits.push_back({HitZone::VolumeTrack, sl_hit, 0, 0, true, au.valid, false,
                        "系统主音量（支持拖拽、滚轮及 ←/→/↑/↓ 调节）"});
        {
            float cy = (sl_hit.top + sl_hit.bottom) * 0.5f;
            float tr_l = sl_hit.left + 8.0f;
            float tr_r = sl_hit.right - 8.0f;
            D2D1_RECT_F groove{tr_l, cy - 4.0f, tr_r, cy + 4.0f};
            br->SetColor(theme.track_bg);
            target->FillRoundedRectangle(D2D1::RoundedRect(groove, 4.0f, 4.0f), br);
            br->SetColor(theme.track_border);
            target->DrawRoundedRectangle(D2D1::RoundedRect(groove, 4.0f, 4.0f), br, 0.8f);

            float frac = Clamp01(static_cast<float>(au.volume) / 100.0f);
            float kx = Lerp(tr_l, tr_r, frac);
            if (kx > tr_l + 2.0f) {
                D2D1_RECT_F fill{tr_l, cy - 4.0f, kx, cy + 4.0f};
                br->SetColor(au.muted ? theme.track_fill_muted : theme.track_fill);
                target->FillRoundedRectangle(D2D1::RoundedRect(fill, 4.0f, 4.0f), br);
            }
            float kr = dragging_vol ? 8.2f : ((hover_kind == HitZone::VolumeTrack) ? 7.8f : 7.0f);
            if (!theme.high_contrast) {
                br->SetColor(theme.knob_shadow);
                target->FillEllipse(D2D1::Ellipse(D2D1::Point2F(kx, cy + 1.2f), kr + 0.8f, kr + 0.8f), br);
            }
            br->SetColor(WithAlpha(theme.knob_bg, au.valid ? 1.0f : 0.65f));
            target->FillEllipse(D2D1::Ellipse(D2D1::Point2F(kx, cy), kr, kr), br);
            br->SetColor(theme.knob_border);
            target->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(kx, cy), kr, kr), br, 1.0f);
        }
        y += Metrics::VOL_H;
    }

    void RenderAncSegment(ID2D1RenderTarget* target, const ThemeTokens& theme,
                          const HeadsetSnapshot& hs, float x0, float w_in, float& y, float shake_x) {
        bool live = (hs.state == LinkState::Live);
        bool show_anc = hs.cap_anc || !live || hs.transport == TransportKind::None;
        if (!show_anc) return;

        y += Metrics::GAP_SECTION;
        D2D1_RECT_F seg_rc{x0, y, x0 + w_in, y + Metrics::ANC_H};
        float op = live ? 1.0f : 0.48f;

        // Recessed trough
        br->SetColor(WithAlpha(theme.trough_bg, op));
        target->FillRoundedRectangle(D2D1::RoundedRect(seg_rc, 14.0f, 14.0f), br);
        br->SetColor(WithAlpha(theme.trough_border, op));
        target->DrawRoundedRectangle(D2D1::RoundedRect(seg_rc, 14.0f, 14.0f), br, 1.0f);
        if (!theme.high_contrast) {
            br->SetColor(WithAlpha(theme.trough_lower_rim, op));
            target->DrawLine(D2D1::Point2F(seg_rc.left + 12.0f, seg_rc.bottom - 0.5f),
                             D2D1::Point2F(seg_rc.right - 12.0f, seg_rc.bottom - 0.5f), br, 0.8f);
        }

        float pad = 3.0f;
        float pw = (w_in - pad * 2.0f) / 3.0f;
        float pos_idx = anc_animating ? anc_slider_pos : static_cast<float>(AncModeToPillIdx(hs.anc_mode));
        float sx = seg_rc.left + pad + pos_idx * pw + (shaking ? shake_x : 0.0f);
        D2D1_RECT_F active_rc{sx, seg_rc.top + pad, sx + pw, seg_rc.bottom - pad};

        // Sliding active thumb
        FillLinearGradRounded(target, active_rc, 11.0f,
                              WithAlpha(theme.thumb_grad_top, op),
                              WithAlpha(theme.thumb_grad_bot, op));
        br->SetColor(WithAlpha(theme.thumb_border, op));
        target->DrawRoundedRectangle(D2D1::RoundedRect(active_rc, 11.0f, 11.0f), br, 0.9f);

        static const wchar_t* kAncNames[3] = {L"降噪", L"通透", L"关闭"};
        static const char* kAncGlyphs[3] = {"anc", "transparency", "anc_off"};
        static const char* kAncTips[3] = {"开启主动降噪", "开启环境通透模式", "关闭降噪与通透"};
        int active_i = AncModeToPillIdx(hs.anc_mode);
        for (int i = 0; i < 3; ++i) {
            float px0 = seg_rc.left + pad + static_cast<float>(i) * pw;
            D2D1_RECT_F prc{px0, seg_rc.top + pad, px0 + pw, seg_rc.bottom - pad};
            hits.push_back({HitZone::AncPill, prc, i, 0, true, live, false,
                            live ? kAncTips[i] : "耳机未连接，暂不可切换模式"});
            bool sel = (i == active_i);
            bool hov = (!sel && live && hover_kind == HitZone::AncPill && hover_idx == i);
            bool prs = (live && pressed_kind == HitZone::AncPill && pressed_idx == i);
            if (!sel && (hov || prs)) {
                br->SetColor(prs ? theme.pill_press : theme.pill_hover);
                target->FillRoundedRectangle(D2D1::RoundedRect(prc, 11.0f, 11.0f), br);
            }
            D2D1_COLOR_F fg = WithAlpha(sel ? theme.on_thumb : theme.ink_secondary, op);
            float cx = (prc.left + prc.right) * 0.5f;
            float cy = (prc.top + prc.bottom) * 0.5f;
            DrawGlyph(target, d2d_fac, round_cap, br, kAncGlyphs[i],
                      D2D1::RectF(cx - 21.5f, cy - 6.5f, cx - 8.5f, cy + 6.5f), fg, 1.55f);
            br->SetColor(fg);
            tf_body_b->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            tf_body->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            target->DrawText(kAncNames[i], static_cast<UINT32>(wcslen(kAncNames[i])),
                             sel ? tf_body_b : tf_body,
                             D2D1::RectF(cx - 4.5f, prc.top, prc.right - 4.0f, prc.bottom), br);
            tf_body_b->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            tf_body->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        y += Metrics::ANC_H;
    }

    void RenderCapabilityDrawer(ID2D1RenderTarget* target, const ThemeTokens& theme,
                                const HeadsetSnapshot& hs, float x0, float w_in, float& y) {
        bool live = (hs.state == LinkState::Live);
        bool has_ext = hs.cap_anc_level || hs.cap_eq || hs.cap_game || hs.cap_multipoint;
        bool show_drawer = has_ext && (!cbs.cfg || cbs.cfg->drawer_open);
        if (!show_drawer) return;

        y += Metrics::GAP_DIVIDER;
        br->SetColor(theme.divider);
        target->DrawLine(D2D1::Point2F(x0 + 2.0f, y), D2D1::Point2F(x0 + w_in - 2.0f, y), br, 1.0f);
        y += 10.0f;

        float op = live ? 1.0f : 0.48f;
        auto draw_mini_row = [&](const wchar_t* label, const wchar_t* const* items, const int* vals,
                                 int count, int cur_val, HitZone::Kind kind) {
            br->SetColor(WithAlpha(theme.ink_secondary, op));
            target->DrawText(label, static_cast<UINT32>(wcslen(label)), tf_sub,
                             D2D1::RectF(x0, y, x0 + 38.0f, y + Metrics::MINI_ROW_H), br);
            D2D1_RECT_F tr{x0 + 40.0f, y + 1.0f, x0 + w_in, y + Metrics::MINI_ROW_H - 1.0f};
            br->SetColor(WithAlpha(theme.trough_bg, op));
            target->FillRoundedRectangle(D2D1::RoundedRect(tr, Metrics::PILL_R, Metrics::PILL_R), br);
            br->SetColor(WithAlpha(theme.trough_border, op));
            target->DrawRoundedRectangle(D2D1::RoundedRect(tr, Metrics::PILL_R, Metrics::PILL_R), br, 0.9f);

            float mw = (tr.right - tr.left - 4.0f) / static_cast<float>(count);
            for (int i = 0; i < count; ++i) {
                D2D1_RECT_F mrc{tr.left + 2.0f + i * mw, tr.top + 2.0f,
                                tr.left + 2.0f + (i + 1) * mw, tr.bottom - 2.0f};
                hits.push_back({kind, mrc, vals[i], 0, true, live, false,
                                live ? (WideToUtf8(label) + ": " + WideToUtf8(items[i]))
                                     : "耳机未连接，暂不可调节"});
                bool sel = (cur_val == vals[i]);
                bool hov = (!sel && live && hover_kind == kind && hover_idx == vals[i]);
                bool prs = (live && pressed_kind == kind && pressed_idx == vals[i]);
                if (sel) {
                    FillLinearGradRounded(target, mrc, Metrics::MICRO_R,
                                          WithAlpha(theme.thumb_grad_top, op),
                                          WithAlpha(theme.thumb_grad_bot, op));
                } else if (hov || prs) {
                    br->SetColor(prs ? theme.pill_press : theme.pill_hover);
                    target->FillRoundedRectangle(D2D1::RoundedRect(mrc, Metrics::MICRO_R, Metrics::MICRO_R), br);
                }
                br->SetColor(WithAlpha(sel ? theme.on_thumb : theme.ink_secondary, op));
                target->DrawText(items[i], static_cast<UINT32>(wcslen(items[i])), tf_sub,
                                 mrc, br);
            }
            y += Metrics::MINI_ROW_H + Metrics::GAP_SIBLING;
        };

        // Ensure tf_sub centers text inside mini pills then restore leading
        tf_sub->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        if (hs.cap_anc_level && (hs.anc_mode == 1 || hs.anc_mode == 2)) {
            if (hs.anc_mode == 1) {
                static const wchar_t* kAncLvlNames[] = {L"轻度", L"均衡", L"深度"};
                static const int kAncLvlVals[] = {1, 0, 2};
                draw_mini_row(L"深度", kAncLvlNames, kAncLvlVals, 3, hs.anc_level, HitZone::AncLevelPill);
            } else {
                static const wchar_t* kTrNames[] = {L"标准", L"人声增强"};
                static const int kTrVals[] = {0, 1};
                draw_mini_row(L"通透", kTrNames, kTrVals, 2, hs.trans_level, HitZone::AncLevelPill);
            }
        }
        if (hs.cap_eq) {
            static const wchar_t* kEqNames[] = {L"默认", L"低音", L"高音", L"人声", L"流行"};
            static const int kEqVals[] = {0, 5, 6, 1, 4};
            draw_mini_row(L"音效", kEqNames, kEqVals, 5, hs.eq_mode, HitZone::EqPill);
        }
        tf_sub->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

        if (hs.cap_game || hs.cap_multipoint) {
            int cnt = (hs.cap_game ? 1 : 0) + (hs.cap_multipoint ? 1 : 0);
            float tw_btn = (cnt == 2) ? (w_in - Metrics::GAP_SIBLING) * 0.5f : w_in;
            float bx = x0;
            auto draw_tog = [&](const wchar_t* label, const char* glyph, bool on,
                                HitZone::Kind kind, const char* tip) {
                D2D1_RECT_F tr{bx, y, bx + tw_btn, y + Metrics::TOGGLE_H};
                hits.push_back({kind, tr, 0, 0, true, live, false,
                                live ? std::string(tip) : "耳机未连接，暂不可切换"});
                bool hov = (live && hover_kind == kind);
                bool prs = (live && pressed_kind == kind);
                if (on) {
                    FillLinearGradRounded(target, tr, Metrics::CTRL_R,
                                          WithAlpha(theme.thumb_grad_top, op),
                                          WithAlpha(theme.thumb_grad_bot, op));
                    br->SetColor(WithAlpha(theme.thumb_border, op));
                } else {
                    br->SetColor(WithAlpha(prs ? theme.tile_press : (hov ? theme.tile_hover : theme.tile_bg), op));
                    target->FillRoundedRectangle(D2D1::RoundedRect(tr, Metrics::CTRL_R, Metrics::CTRL_R), br);
                    br->SetColor(WithAlpha(theme.tile_border, op));
                }
                target->DrawRoundedRectangle(D2D1::RoundedRect(tr, Metrics::CTRL_R, Metrics::CTRL_R), br, 0.95f);

                D2D1_COLOR_F fg = WithAlpha(on ? theme.on_thumb : theme.ink_secondary, op);
                D2D1_COLOR_F gcol = on ? WithAlpha(theme.is_dark ? theme.switch_track_on : theme.charging, op) : fg;
                DrawGlyph(target, d2d_fac, round_cap, br, glyph,
                          D2D1::RectF(tr.left + 11.0f, tr.top + 11.0f, tr.left + 27.0f, tr.top + 27.0f),
                          gcol, 1.55f);
                br->SetColor(fg);
                target->DrawText(label, static_cast<UINT32>(wcslen(label)), tf_sub,
                                 D2D1::RectF(tr.left + 31.0f, tr.top, tr.right - 40.0f, tr.bottom), br);

                // Explicit mini pill switch on the right (shape + position + color)
                float sw_w = 26.0f, sw_h = 15.0f;
                float sw_x = tr.right - 10.0f - sw_w;
                float sw_y = tr.top + (Metrics::TOGGLE_H - sw_h) * 0.5f;
                D2D1_RECT_F sw_rc{sw_x, sw_y, sw_x + sw_w, sw_y + sw_h};
                br->SetColor(WithAlpha(on ? theme.switch_track_on : theme.switch_track_off, op));
                target->FillRoundedRectangle(D2D1::RoundedRect(sw_rc, sw_h * 0.5f, sw_h * 0.5f), br);
                float kx = on ? (sw_rc.right - 7.5f) : (sw_rc.left + 7.5f);
                br->SetColor(WithAlpha(theme.switch_knob, op));
                target->FillEllipse(D2D1::Ellipse(D2D1::Point2F(kx, sw_y + sw_h * 0.5f), 5.3f, 5.3f), br);

                bx += tw_btn + Metrics::GAP_SIBLING;
            };
            if (hs.cap_game) draw_tog(L"游戏低延迟", "gamepad", hs.game_mode, HitZone::GameToggle,
                                      hs.game_mode ? "关闭游戏低延迟模式" : "开启游戏低延迟模式");
            if (hs.cap_multipoint) draw_tog(L"双设备连接", "link", hs.multipoint, HitZone::MultipointToggle,
                                            hs.multipoint ? "关闭双设备同时连接" : "开启双设备同时连接");
            y += Metrics::TOGGLE_H + 4.0f;
        }
    }

    void RenderFocusRing(ID2D1RenderTarget* target, const ThemeTokens& theme) {
        if (focus_kind == HitZone::None) return;
        for (const auto& hz : hits) {
            if (hz.kind == focus_kind && hz.index == focus_idx && hz.interactive && hz.enabled) {
                br->SetColor(theme.focus_ring);
                if (hz.circular) {
                    float cx = (hz.rect.left + hz.rect.right) * 0.5f;
                    float cy = (hz.rect.top + hz.rect.bottom) * 0.5f;
                    float r = (hz.rect.right - hz.rect.left) * 0.5f + 2.5f;
                    target->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy), r, r), br, 2.0f);
                } else {
                    D2D1_RECT_F fr = InflateRectF(hz.rect, 2.0f);
                    float rad = (hz.kind == HitZone::AncLevelPill || hz.kind == HitZone::EqPill ||
                                 hz.kind == HitZone::DevItem) ? 9.5f : 12.5f;
                    target->DrawRoundedRectangle(D2D1::RoundedRect(fr, rad, rad), br, 2.0f);
                }
                break;
            }
        }
    }

    void RenderToast(ID2D1RenderTarget* target, const ThemeTokens& theme,
                     const D2D1_RECT_F& card, float w_in, int64_t now) {
        if (toast_text.empty() || now >= toast_until) return;
        std::wstring wtoast = Utf8ToWide(toast_text);
        float tw_t = std::min(w_in, static_cast<float>(wtoast.size()) * 11.5f + 32.0f);
        D2D1_RECT_F trc{card.left + (Metrics::CARD_W - tw_t) * 0.5f, card.bottom - 18.0f,
                        card.left + (Metrics::CARD_W + tw_t) * 0.5f, card.bottom + 6.0f};
        if (!theme.high_contrast) {
            br->SetColor(WithAlpha(theme.shadow_color, 0.22f));
            target->FillRoundedRectangle(D2D1::RoundedRect(InflateRectF(trc, 1.5f), 13.0f, 13.0f), br);
        }
        br->SetColor(theme.toast_bg);
        target->FillRoundedRectangle(D2D1::RoundedRect(trc, 13.0f, 13.0f), br);
        br->SetColor(theme.toast_border);
        target->DrawRoundedRectangle(D2D1::RoundedRect(trc, 13.0f, 13.0f), br, 1.0f);
        br->SetColor(theme.toast_text);
        target->DrawText(wtoast.c_str(), static_cast<UINT32>(wtoast.size()), tf_micro, trc, br);
    }

    void RenderToTarget(ID2D1RenderTarget* target, float ox, float oy,
                        const HeadsetSnapshot& hs, const AudioSnapshot& au,
                        const MediaSnapshot& ms, const std::vector<PairedDevice>& paired,
                        bool clear_transparent, const ThemeTokens& theme,
                        ID2D1Bitmap* bg_override = nullptr, float card_y_dip = 0.0f,
                        int sleep_left_override = -1) {
        hits.clear();
        int64_t now = SteadyMs();

        if (!ui_prefs.animations_enabled) {
            anc_animating = false;
            lid_playing = false;
        }

        if (anc_animating) {
            float t = static_cast<float>(now - anc_anim_start) / 180.0f;
            if (t >= 1.0f) {
                anc_slider_pos = anc_slider_to;
                anc_animating = false;
            } else {
                anc_slider_pos = Lerp(anc_slider_from, anc_slider_to, EaseOutCubic(t));
            }
        }
        float shake_x = 0.0f;
        if (shaking) {
            int64_t dt = now - shake_start;
            if (dt >= 240) {
                shaking = false;
                shake_idx = -1;
            } else {
                int step = static_cast<int>(dt / 40);
                shake_idx = std::clamp(AncModeToPillIdx(hs.anc_mode), 0, 2);
                shake_x = (step % 2 == 0) ? 2.5f : -2.5f;
            }
        }
        float lid_t = 1.0f;
        if (lid_playing) {
            lid_t = static_cast<float>(now - lid_start) / 900.0f;
            if (lid_t >= 1.0f) {
                lid_playing = false;
                lid_t = 1.0f;
            } else {
                lid_t = EaseOutCubic(lid_t);
            }
        }

        float pulse_v = 1.0f;
        if (HasLowBatteryPulse(hs)) {
            double ph = (now % 1600) / 1600.0 * 6.2831853;
            pulse_v = 0.81f + 0.19f * static_cast<float>(std::sin(ph));
        }

        if (clear_transparent) {
            target->Clear(D2D1::ColorF(0, 0, 0, 0));
        }

        D2D1_RECT_F card{ox, oy, ox + Metrics::CARD_W, oy + card_h};
        RenderGlassCard(target, card, theme, ms, bg_override, card_y_dip);

        float x0 = card.left + Metrics::PAD_X;
        float w_in = Metrics::W_IN;
        float y = card.top + Metrics::PAD_TOP;

        int sleep_left = (sleep_left_override >= 0)
                             ? sleep_left_override
                             : (cbs.on_get_sleep_left ? cbs.on_get_sleep_left() : 0);

        RenderHeader(target, theme, hs, au, ms, paired, x0, w_in, y, sleep_left);
        RenderDevicePicker(target, theme, hs, paired, x0, w_in, y);
        RenderBatteryRow(target, theme, hs, x0, w_in, y, pulse_v);
        RenderVolumeRow(target, theme, au, x0, w_in, y);
        RenderAncSegment(target, theme, hs, x0, w_in, y, shake_x);
        RenderCapabilityDrawer(target, theme, hs, x0, w_in, y);
        RenderFocusRing(target, theme);
        RenderToast(target, theme, card, w_in, now);

        // Lid-open entry overlay
        if (lid_playing) {
            float k = Clamp01((lid_t - 0.70f) / 0.22f);
            float veil_a = 1.0f - k * k * (3.0f - 2.0f * k);
            if (veil_a > 0.0f) {
                br->SetColor(WithAlpha(theme.lid_veil, veil_a));
                target->FillRoundedRectangle(D2D1::RoundedRect(card, Metrics::CARD_R, Metrics::CARD_R), br);
            }
            float stage_op = (lid_t < 0.70f) ? 1.0f : Clamp01(1.0f - (lid_t - 0.70f) / 0.18f);
            if (stage_op > 0.01f) {
                ID2D1Layer* sl = nullptr;
                target->CreateLayer(&sl);
                if (sl) {
                    target->PushLayer(D2D1::LayerParameters(card, nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                                            D2D1::IdentityMatrix(), stage_op), sl);
                }
                DrawLidStage(target, br, theme, card.left + Metrics::CARD_W * 0.5f, card.top + 68.0f, lid_t);
                if (sl) {
                    target->PopLayer();
                    sl->Release();
                }
            }
        }
    }

    void RenderFrame(bool allow_reposition = true) {
        if (!hwnd || !cbs.link || !cbs.audio || !cbs.smtc) return;
        if (!InitD2D()) return;
        ui_prefs = QuerySystemUiPrefs();

        HeadsetSnapshot hs = cbs.link->GetSnapshot();
        AudioSnapshot au = cbs.audio->GetSnapshot();
        MediaSnapshot ms = cbs.smtc->GetSnapshot();
        auto paired = cbs.link->GetPairedDevices();

        float new_h = ComputeCardHeight(hs, paired.size());
        float scale = dpi / 96.0f;
        int pad = static_cast<int>(std::lround(Metrics::SHADOW_PAD * scale));
        int cw = static_cast<int>(std::lround(Metrics::CARD_W * scale));
        int ch = static_cast<int>(std::lround(new_h * scale));
        int ww = cw + pad * 2;
        int wh = ch + pad * 2;

        bool height_changed = std::fabs(new_h - card_h) > 0.5f;
        card_h = new_h;

        // Bottom-anchored dynamic resize so expanding picker/drawer grows upward cleanly
        int card_y_px = anchor_bottom_px - ch;
        if (work_rect_px.bottom > work_rect_px.top) {
            card_y_px = std::clamp(anchor_bottom_px - ch,
                                   static_cast<int>(work_rect_px.top + 8),
                                   static_cast<int>(work_rect_px.bottom - ch - 8));
        }
        int win_x = card_x_px - pad;
        int win_y = card_y_px - pad;

        if (allow_reposition && visible && height_changed) {
            SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, ww, wh, SWP_NOACTIVATE);
        }

        if (!EnsureDib(ww, wh)) return;

        ThemeTokens theme = ResolveTheme(CurrentThemeMode(), ui_prefs, bg_bmp != nullptr);
        rt->SetDpi(dpi, dpi);
        RECT rc{0, 0, ww, wh};
        rt->BindDC(mem_dc, &rc);
        rt->BeginDraw();
        SyncArtBitmap(ms);
        RenderToTarget(rt, Metrics::SHADOW_PAD, Metrics::SHADOW_PAD, hs, au, ms, paired,
                       true, theme, nullptr, card_y_px / scale);
        HRESULT hr = rt->EndDraw();
        if (hr == D2DERR_RECREATE_TARGET) {
            ReleaseD2D();
            InitD2D();
        }

        POINT dst{win_x, win_y};
        SIZE sz{ww, wh};
        POINT src{0, 0};
        BLENDFUNCTION bf{AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
        UpdateLayeredWindow(hwnd, nullptr, &dst, &sz, mem_dc, &src, 0, &bf, ULW_ALPHA);

        EnsureAnimTimer(hs);
    }

    static LRESULT CALLBACK LowLevelMouseProc(int code, WPARAM wp, LPARAM lp) {
        if (code >= 0 && g_hook_panel && g_hook_panel->visible) {
            if (wp == WM_LBUTTONDOWN || wp == WM_RBUTTONDOWN || wp == WM_MBUTTONDOWN) {
                if (SteadyMs() >= g_hook_panel->grace_until) {
                    auto* ms = reinterpret_cast<MSLLHOOKSTRUCT*>(lp);
                    RECT wrc{};
                    GetWindowRect(g_hook_panel->hwnd, &wrc);
                    float scale = g_hook_panel->dpi / 96.0f;
                    int pad = static_cast<int>(std::lround(Metrics::SHADOW_PAD * scale));
                    RECT card_rc{wrc.left + pad, wrc.top + pad, wrc.right - pad, wrc.bottom - pad};
                    if (!PtInRect(&card_rc, ms->pt)) {
                        PostMessageW(g_hook_panel->hwnd, WM_APP_DISMISS_PANEL, 0, 0);
                    }
                }
            }
        }
        return CallNextHookEx(nullptr, code, wp, lp);
    }

    void InstallHook() {
        if (mouse_hook) return;
        g_hook_panel = this;
        mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, LowLevelMouseProc, nullptr, 0);
    }

    void UninstallHook() {
        if (mouse_hook) {
            UnhookWindowsHookEx(mouse_hook);
            mouse_hook = nullptr;
        }
        if (g_hook_panel == this) g_hook_panel = nullptr;
    }

    void ShowTrayMenu() {
        HeadsetSnapshot hs = cbs.link->GetSnapshot();
        auto paired = cbs.link->GetPairedDevices();

        HMENU menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, IDM_OPEN, visible ? L"收起控制面板" : L"打开控制面板");
        AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);

        if (!paired.empty()) {
            HMENU dm = CreatePopupMenu();
            for (size_t i = 0; i < paired.size() && i < 16; ++i) {
                UINT flags = MF_STRING | (paired[i].mac == hs.mac ? MF_CHECKED : 0);
                std::wstring nm = Utf8ToWide(paired[i].name.empty() ? paired[i].mac_str : paired[i].name);
                AppendMenuW(dm, flags, IDM_DEV_BASE + static_cast<UINT>(i), nm.c_str());
            }
            AppendMenuW(menu, MF_POPUP, reinterpret_cast<UINT_PTR>(dm), L"切换耳机");
        }

        HMENU tm = CreatePopupMenu();
        int cur_min = cbs.on_get_sleep_left ? cbs.on_get_sleep_left() : 0;
        AppendMenuW(tm, MF_STRING | (cur_min == 0 ? MF_CHECKED : 0), IDM_SLEEP_0, L"关闭");
        AppendMenuW(tm, MF_STRING, IDM_SLEEP_15, L"15 分钟后静音");
        AppendMenuW(tm, MF_STRING, IDM_SLEEP_30, L"30 分钟后静音");
        AppendMenuW(tm, MF_STRING, IDM_SLEEP_60, L"60 分钟后静音");
        AppendMenuW(menu, MF_POPUP, reinterpret_cast<UINT_PTR>(tm), L"睡眠定时");

        HMENU thm = CreatePopupMenu();
        int cur_theme = cbs.cfg ? std::clamp(cbs.cfg->theme_mode, 0, 2) : 0;
        AppendMenuW(thm, MF_STRING | (cur_theme == 0 ? MF_CHECKED : 0), IDM_THEME_AUTO,  L"跟随系统");
        AppendMenuW(thm, MF_STRING | (cur_theme == 1 ? MF_CHECKED : 0), IDM_THEME_LIGHT, L"浅色玻璃");
        AppendMenuW(thm, MF_STRING | (cur_theme == 2 ? MF_CHECKED : 0), IDM_THEME_DARK,  L"深色玻璃");
        AppendMenuW(menu, MF_POPUP, reinterpret_cast<UINT_PTR>(thm), L"外观主题");

        AppendMenuW(menu, MF_STRING | (IsAutostartEnabled() ? MF_CHECKED : 0), IDM_AUTOSTART, L"开机自动运行");
        AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
        AppendMenuW(menu, MF_STRING, IDM_REDISCOVER, L"重新发现蓝牙设备");
        AppendMenuW(menu, MF_STRING, IDM_DIAG, L"设备能力与协议诊断…");
        AppendMenuW(menu, MF_STRING, IDM_QUIT, L"退出");

        POINT pt{};
        GetCursorPos(&pt);
        SetForegroundWindow(hwnd);
        UINT cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, nullptr);
        DestroyMenu(menu);

        if (cmd == IDM_OPEN) {
            if (visible) HidePanel(false);
            else ShowNearTray();
        } else if (cmd == IDM_SLEEP_0 && cbs.on_set_sleep) {
            cbs.on_set_sleep(0);
        } else if (cmd == IDM_SLEEP_15 && cbs.on_set_sleep) {
            cbs.on_set_sleep(15);
        } else if (cmd == IDM_SLEEP_30 && cbs.on_set_sleep) {
            cbs.on_set_sleep(30);
        } else if (cmd == IDM_SLEEP_60 && cbs.on_set_sleep) {
            cbs.on_set_sleep(60);
        } else if (cmd == IDM_THEME_AUTO || cmd == IDM_THEME_LIGHT || cmd == IDM_THEME_DARK) {
            if (cbs.cfg) {
                cbs.cfg->theme_mode = static_cast<int>(cmd - IDM_THEME_AUTO);
                SaveAncState(*cbs.cfg);
            }
            if (visible) RenderFrame();
        } else if (cmd == IDM_AUTOSTART && cbs.on_toggle_autostart) {
            cbs.on_toggle_autostart();
        } else if (cmd == IDM_REDISCOVER) {
            cbs.link->Rediscover();
        } else if (cmd == IDM_DIAG && cbs.on_show_diagnostics) {
            cbs.on_show_diagnostics();
        } else if (cmd == IDM_QUIT && cbs.on_quit) {
            cbs.on_quit();
        } else if (cmd >= IDM_DEV_BASE && cmd < IDM_DEV_BASE + 16) {
            size_t idx = cmd - IDM_DEV_BASE;
            if (idx < paired.size()) {
                cbs.link->SelectDevice(paired[idx].mac);
                if (cbs.cfg) {
                    cbs.cfg->preferred_mac = paired[idx].mac_str;
                }
            }
        }
    }

    void ShowNearTray() {
        if (visible) {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            SetForegroundWindow(hwnd);
            return;
        }

        cbs.audio->Refresh();
        cbs.smtc->SetVisible(true);
        if (!InitD2D()) return;
        EnsureTooltipWindow();
        ui_prefs = QuerySystemUiPrefs();

        HeadsetSnapshot hs = cbs.link->GetSnapshot();
        auto paired = cbs.link->GetPairedDevices();
        card_h = ComputeCardHeight(hs, paired.size());

        POINT cursor{};
        GetCursorPos(&cursor);
        HMONITOR mon = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
        MONITORINFO mi{sizeof(MONITORINFO)};
        GetMonitorInfoW(mon, &mi);
        work_rect_px = mi.rcWork;

        UINT dx = 96, dy = 96;
        if (auto pGetDpi = reinterpret_cast<HRESULT(WINAPI*)(HMONITOR, int, UINT*, UINT*)>(
                GetProcAddress(GetModuleHandleW(L"shcore.dll"), "GetDpiForMonitor"))) {
            pGetDpi(mon, 0, &dx, &dy);
        }
        dpi = static_cast<float>(dx);
        float scale = dpi / 96.0f;

        int pad = static_cast<int>(std::lround(Metrics::SHADOW_PAD * scale));
        int cw = static_cast<int>(std::lround(Metrics::CARD_W * scale));
        int ch = static_cast<int>(std::lround(card_h * scale));
        int ww = cw + pad * 2;
        int wh = ch + pad * 2;

        // Position near tray icon or bottom-right of work area, storing bottom anchor
        card_x_px = mi.rcWork.right - cw - static_cast<int>(std::lround(10 * scale));
        int card_y = mi.rcWork.bottom - ch - static_cast<int>(std::lround(10 * scale));

        NOTIFYICONIDENTIFIER nii{sizeof(NOTIFYICONIDENTIFIER), hwnd, ID_TRAY_ICON, {}};
        RECT icon_rc{};
        if (SUCCEEDED(Shell_NotifyIconGetRect(&nii, &icon_rc)) && icon_rc.right > icon_rc.left) {
            int icx = (icon_rc.left + icon_rc.right) / 2;
            card_x_px = std::clamp(icx - cw / 2,
                                   static_cast<int>(mi.rcWork.left + 8),
                                   static_cast<int>(mi.rcWork.right - cw - 8));
            if (icon_rc.top > mi.rcWork.top + ch) {
                card_y = icon_rc.top - ch - static_cast<int>(std::lround(8 * scale));
            }
        }
        anchor_bottom_px = card_y + ch;

        int win_x = card_x_px - pad;
        int win_y = card_y - pad;

        CaptureBackdropStrip();
        SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, ww, wh, SWP_NOACTIVATE);

        visible = true;
        grace_until = SteadyMs() + 250;
        was_active = false;
        activated_at = 0;

        PlayLidAnimation(false);
        RenderFrame(false);

        ShowWindow(hwnd, SW_SHOW);
        SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, ww, wh, SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        InstallHook();
        SetTimer(hwnd, TIMER_IDLE, 40000, nullptr);
        cbs.link->SetPanelVisible(true);
    }

    void HidePanel(bool record_dismiss) {
        if (!visible) return;
        visible = false;
        picker_open = false;
        dragging_vol = false;
        pressed_kind = HitZone::None;
        pressed_idx = -1;
        hover_kind = HitZone::None;
        hover_idx = -1;
        lid_playing = false;
        UpdateHoverTooltip(nullptr);
        KillTimer(hwnd, TIMER_ANIM);
        KillTimer(hwnd, TIMER_IDLE);
        UninstallHook();
        ShowWindow(hwnd, SW_HIDE);
        ReleaseD2D();
        if (record_dismiss) dismissed_at = SteadyMs();
        if (cbs.smtc) cbs.smtc->SetVisible(false);
        cbs.link->SetPanelVisible(false);
    }

    std::vector<HitZone> CollectFocusableHits() const {
        std::vector<HitZone> out;
        for (const auto& hz : hits) {
            if (hz.interactive && hz.enabled) out.push_back(hz);
        }
        return out;
    }

    const HitZone* FindHitAt(float lx, float ly) const {
        for (const auto& hz : hits) {
            if (PtInRectF(hz.rect, lx, ly)) return &hz;
        }
        return nullptr;
    }

    void HandleHitClick(const HitZone& hz, float lx) {
        HeadsetSnapshot hs = cbs.link->GetSnapshot();
        bool live = (hs.state == LinkState::Live);

        switch (hz.kind) {
            case HitZone::CoverArt:
                PlayLidAnimation(true);
                RenderFrame();
                break;
            case HitZone::SwitchBtn:
                picker_open = !picker_open;
                RenderFrame();
                break;
            case HitZone::ExpandBtn:
                if (cbs.cfg) {
                    cbs.cfg->drawer_open = !cbs.cfg->drawer_open;
                    SaveAncState(*cbs.cfg);
                }
                RenderFrame();
                break;
            case HitZone::DevItem:
                picker_open = false;
                if (focus_kind == HitZone::DevItem) {
                    focus_kind = HitZone::SwitchBtn;
                    focus_idx = 0;
                }
                if (hz.dev_mac != 0) {
                    cbs.link->SelectDevice(hz.dev_mac);
                    if (cbs.cfg) cbs.cfg->preferred_mac = MacToHex(hz.dev_mac);
                }
                RenderFrame();
                break;
            case HitZone::MuteBtn: {
                AudioSnapshot au = cbs.audio->GetSnapshot();
                cbs.audio->SetMute(!au.muted);
                RenderFrame();
                UpdateTrayTooltip();
                break;
            }
            case HitZone::VolumeTrack: {
                float tr_l = hz.rect.left + 8.0f;
                float tr_r = hz.rect.right - 8.0f;
                float frac = Clamp01((lx - tr_l) / std::max(1.0f, tr_r - tr_l));
                cbs.audio->SetVolume(static_cast<int>(std::lround(frac * 100.0f)));
                RenderFrame();
                break;
            }
            case HitZone::AncPill: {
                if (!live) return;
                int mode = PillIdxToAncMode(hz.index);
                anc_slider_from = anc_animating ? anc_slider_pos : static_cast<float>(AncModeToPillIdx(hs.anc_mode));
                anc_slider_to = static_cast<float>(hz.index);
                anc_anim_start = SteadyMs();
                anc_animating = ui_prefs.animations_enabled;
                if (!anc_animating) anc_slider_pos = anc_slider_to;
                int lvl = (mode == 1) ? hs.anc_level : ((mode == 2) ? hs.trans_level : 0);
                cbs.link->SetAncMode(mode, lvl, false);
                RenderFrame();
                break;
            }
            case HitZone::AncLevelPill:
                if (live) {
                    cbs.link->SetAncMode(hs.anc_mode, hz.index, true);
                    if (cbs.cfg) {
                        if (hs.anc_mode == 1) cbs.cfg->anc_level = hz.index;
                        else if (hs.anc_mode == 2) cbs.cfg->trans_level = hz.index;
                        SaveAncState(*cbs.cfg);
                    }
                    RenderFrame();
                }
                break;
            case HitZone::EqPill:
                if (live) {
                    cbs.link->SetEqMode(hz.index);
                    if (cbs.cfg) {
                        cbs.cfg->eq_mode = hz.index;
                        SaveAncState(*cbs.cfg);
                    }
                    RenderFrame();
                }
                break;
            case HitZone::GameToggle:
                if (live) {
                    cbs.link->SetGameMode(!hs.game_mode);
                    RenderFrame();
                }
                break;
            case HitZone::MultipointToggle:
                if (live) {
                    cbs.link->SetMultipoint(!hs.multipoint);
                    RenderFrame();
                }
                break;
            default:
                break;
        }
    }

    void PlayLidAnimation(bool force) {
        ui_prefs = QuerySystemUiPrefs();
        if (!ui_prefs.animations_enabled) return;
        char env[16]{};
        if (GetEnvironmentVariableA("HS_LID", env, sizeof(env)) > 0) {
            if (std::strcmp(env, "0") == 0 || std::strcmp(env, "off") == 0) return;
        }
        int64_t now = SteadyMs();
        if (!force && std::strcmp(env, "always") != 0 && now - lid_last < 60000) return;
        lid_last = now;
        lid_start = now;
        lid_playing = true;
    }

    void UpdateTrayTooltip() {
        if (!tray_added || !hwnd) return;
        HeadsetSnapshot hs = cbs.link->GetSnapshot();
        AudioSnapshot au = cbs.audio->GetSnapshot();
        MediaSnapshot ms = cbs.smtc->GetSnapshot();

        std::string tip = "耳机控件";
        if (ms.has_session && !ms.title.empty()) {
            tip += " · " + ms.title;
            if (!ms.artist.empty()) tip += " · " + ms.artist;
        } else if (!hs.name.empty()) {
            tip += " · " + hs.name;
        } else if (!au.display_name.empty()) {
            tip += " · " + au.display_name;
        }
        if (au.valid) {
            tip += au.muted ? " · 已静音" : (" · " + std::to_string(au.volume) + "%");
        }
        if (hs.state == LinkState::Live && (hs.batt_l >= 0 || hs.batt_r >= 0)) {
            char b[48];
            std::snprintf(b, sizeof(b), " · L%s R%s",
                          hs.batt_l >= 0 ? (std::to_string(hs.batt_l) + "%").c_str() : "-",
                          hs.batt_r >= 0 ? (std::to_string(hs.batt_r) + "%").c_str() : "-");
            tip += b;
        }
        if (cbs.on_get_sleep_left) {
            int rem_min = cbs.on_get_sleep_left();
            if (rem_min > 0) tip += " · 定时 " + std::to_string(rem_min) + " 分";
        }
        if (tip == last_tip) return;
        last_tip = tip;

        NOTIFYICONDATAW nid{sizeof(NOTIFYICONDATAW)};
        nid.hWnd = hwnd;
        nid.uID = ID_TRAY_ICON;
        nid.uFlags = NIF_TIP;
        std::wstring wt = Utf8ToWide(tip);
        wcsncpy_s(nid.szTip, wt.c_str(), _TRUNCATE);
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }

    static LRESULT CALLBACK WndProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(h, GWLP_USERDATA));
        if (msg == WM_NCCREATE) {
            auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
            self = reinterpret_cast<Impl*>(cs->lpCreateParams);
            SetWindowLongPtrW(h, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
            if (self) self->hwnd = h;
            return DefWindowProcW(h, msg, wp, lp);
        }
        if (!self) return DefWindowProcW(h, msg, wp, lp);

        switch (msg) {
            case WM_APP_TRAY:
                if (lp == WM_LBUTTONUP || lp == WM_LBUTTONDBLCLK) {
                    if (self->visible) self->HidePanel(false);
                    else if (SteadyMs() - self->dismissed_at >= 350) self->ShowNearTray();
                } else if (lp == WM_RBUTTONUP || lp == WM_CONTEXTMENU) {
                    self->ShowTrayMenu();
                }
                return 0;

            case WM_APP_TOGGLE_PANEL:
                if (wp == 1) self->ShowNearTray();
                else if (self->visible) self->HidePanel(false);
                else self->ShowNearTray();
                return 0;

            case WM_APP_DISMISS_PANEL:
                self->HidePanel(true);
                return 0;

            case WM_APP_LINK_UPDATED: {
                HeadsetSnapshot hs = self->cbs.link->GetSnapshot();
                if (!hs.name.empty()) {
                    self->cbs.audio->SetMatchKey(hs.name);
                }
                if (self->visible) self->RenderFrame();
                self->UpdateTrayTooltip();
                return 0;
            }

            case WM_APP_AUDIO_CHANGED:
                if (wp == 1) self->cbs.audio->Refresh();
                if (self->visible) self->RenderFrame();
                self->UpdateTrayTooltip();
                return 0;

            case WM_APP_MEDIA_CHANGED:
                if (self->visible) self->RenderFrame();
                self->UpdateTrayTooltip();
                return 0;

            case WM_APP_CMD_RESULT: {
                bool ok = (wp != 0);
                int mode = static_cast<int>(lp);
                HeadsetSnapshot hs = self->cbs.link->GetSnapshot();
                if (ok) {
                    if (self->cbs.cfg) {
                        self->cbs.cfg->anc_mode = mode;
                        SaveAncState(*self->cbs.cfg);
                    }
                    self->anc_slider_from = self->anc_slider_pos;
                    self->anc_slider_to = static_cast<float>(self->AncModeToPillIdx(hs.anc_mode));
                    self->anc_anim_start = SteadyMs();
                    self->anc_animating = self->ui_prefs.animations_enabled;
                    if (!self->anc_animating) self->anc_slider_pos = self->anc_slider_to;
                } else {
                    self->shaking = self->ui_prefs.animations_enabled;
                    self->shake_start = SteadyMs();
                    self->anc_slider_from = self->anc_slider_pos;
                    self->anc_slider_to = static_cast<float>(self->AncModeToPillIdx(hs.anc_mode));
                    self->anc_anim_start = SteadyMs();
                    self->anc_animating = self->ui_prefs.animations_enabled;
                    if (!self->anc_animating) self->anc_slider_pos = self->anc_slider_to;
                    self->toast_text = "耳机无响应";
                    self->toast_until = SteadyMs() + 2000;
                    SetTimer(h, TIMER_TOAST, 2020, nullptr);
                }
                if (self->visible) self->RenderFrame();
                return 0;
            }

            case WM_SETTINGCHANGE:
            case WM_SYSCOLORCHANGE:
                self->ui_prefs = QuerySystemUiPrefs();
                if (self->visible) {
                    if (self->ui_prefs.transparency_enabled && !self->ui_prefs.high_contrast && !self->bg_bmp) {
                        self->CaptureBackdropStrip();
                    }
                    self->RenderFrame();
                }
                return 0;

            case WM_SETCURSOR: {
                if (LOWORD(lp) == HTCLIENT && self->visible) {
                    const HitZone* hz = nullptr;
                    for (const auto& z : self->hits) {
                        if (z.kind == self->hover_kind && z.index == self->hover_idx) {
                            hz = &z;
                            break;
                        }
                    }
                    bool hand = (hz && hz->interactive && hz->enabled);
                    SetCursor(LoadCursorW(nullptr, hand ? IDC_HAND : IDC_ARROW));
                    return TRUE;
                }
                break;
            }

            case WM_TIMER:
                if (wp == TIMER_ANIM) {
                    if (self->visible) self->RenderFrame();
                    else KillTimer(h, TIMER_ANIM);
                } else if (wp == TIMER_IDLE) {
                    self->HidePanel(false);
                } else if (wp == TIMER_TOAST) {
                    KillTimer(h, TIMER_TOAST);
                    self->toast_text.clear();
                    if (self->visible) self->RenderFrame();
                } else if (wp == TIMER_SLEEP) {
                    if (self->cbs.on_get_sleep_left) {
                        self->cbs.on_get_sleep_left();
                    }
                    if (self->visible) self->RenderFrame();
                    self->UpdateTrayTooltip();
                }
                return 0;

            case WM_ACTIVATE:
                if (LOWORD(wp) != WA_INACTIVE) {
                    self->was_active = true;
                    self->activated_at = SteadyMs();
                } else if (self->visible && self->was_active && SteadyMs() >= self->grace_until) {
                    LASTINPUTINFO li{sizeof(LASTINPUTINFO), 0};
                    GetLastInputInfo(&li);
                    DWORD age = GetTickCount() - li.dwTime;
                    if (SteadyMs() - self->activated_at > 600 && age < 500) {
                        self->was_active = false;
                        self->HidePanel(true);
                    }
                }
                return 0;

            case WM_MOUSEMOVE: {
                if (!self->visible) return 0;
                float scale = self->dpi / 96.0f;
                float lx = static_cast<short>(LOWORD(lp)) / scale;
                float ly = static_cast<short>(HIWORD(lp)) / scale;
                if (self->dragging_vol) {
                    for (const auto& hz : self->hits) {
                        if (hz.kind == HitZone::VolumeTrack) {
                            self->HandleHitClick(hz, lx);
                            break;
                        }
                    }
                    return 0;
                }
                SetTimer(h, TIMER_IDLE, 40000, nullptr);
                const HitZone* hz = self->FindHitAt(lx, ly);
                HitZone::Kind hk = hz ? hz->kind : HitZone::None;
                int hi = hz ? hz->index : -1;
                self->UpdateHoverTooltip(hz);
                if (hk != self->hover_kind || hi != self->hover_idx) {
                    self->hover_kind = hk;
                    self->hover_idx = hi;
                    self->RenderFrame();
                }
                TRACKMOUSEEVENT tme{sizeof(TRACKMOUSEEVENT), TME_LEAVE, h, 0};
                TrackMouseEvent(&tme);
                return 0;
            }

            case WM_MOUSELEAVE:
                self->UpdateHoverTooltip(nullptr);
                if (self->hover_kind != HitZone::None) {
                    self->hover_kind = HitZone::None;
                    self->hover_idx = -1;
                    if (self->visible) self->RenderFrame();
                }
                return 0;

            case WM_LBUTTONDOWN: {
                if (!self->visible) return 0;
                SetTimer(h, TIMER_IDLE, 40000, nullptr);
                float scale = self->dpi / 96.0f;
                float lx = static_cast<short>(LOWORD(lp)) / scale;
                float ly = static_cast<short>(HIWORD(lp)) / scale;
                if (const HitZone* hz = self->FindHitAt(lx, ly)) {
                    if (hz->interactive && hz->enabled) {
                        if (hz->kind == HitZone::VolumeTrack) {
                            self->dragging_vol = true;
                            SetCapture(h);
                            self->HandleHitClick(*hz, lx);
                        } else {
                            self->pressed_kind = hz->kind;
                            self->pressed_idx = hz->index;
                            SetCapture(h);
                            self->RenderFrame();
                        }
                    }
                }
                return 0;
            }

            case WM_LBUTTONUP: {
                float scale = self->dpi / 96.0f;
                float lx = static_cast<short>(LOWORD(lp)) / scale;
                float ly = static_cast<short>(HIWORD(lp)) / scale;
                if (self->dragging_vol) {
                    self->dragging_vol = false;
                    ReleaseCapture();
                    self->RenderFrame();
                    self->UpdateTrayTooltip();
                } else if (self->pressed_kind != HitZone::None) {
                    HitZone::Kind pk = self->pressed_kind;
                    int pi = self->pressed_idx;
                    self->pressed_kind = HitZone::None;
                    self->pressed_idx = -1;
                    ReleaseCapture();
                    const HitZone* hz = self->FindHitAt(lx, ly);
                    if (hz && hz->kind == pk && hz->index == pi && hz->interactive && hz->enabled) {
                        self->HandleHitClick(*hz, lx);
                    } else if (self->visible) {
                        self->RenderFrame();
                    }
                }
                return 0;
            }

            case WM_CAPTURECHANGED:
                if (self->dragging_vol || self->pressed_kind != HitZone::None) {
                    self->dragging_vol = false;
                    self->pressed_kind = HitZone::None;
                    self->pressed_idx = -1;
                    if (self->visible) self->RenderFrame();
                }
                return 0;

            case WM_MOUSEWHEEL: {
                if (!self->visible) return 0;
                SetTimer(h, TIMER_IDLE, 40000, nullptr);
                int delta = GET_WHEEL_DELTA_WPARAM(wp);
                AudioSnapshot au = self->cbs.audio->GetSnapshot();
                if (au.valid) {
                    self->cbs.audio->SetVolume(au.volume + (delta > 0 ? 2 : -2));
                    self->RenderFrame();
                    self->UpdateTrayTooltip();
                }
                return 0;
            }

            case WM_KEYDOWN: {
                if (!self->visible) return 0;
                SetTimer(h, TIMER_IDLE, 40000, nullptr);
                if (wp == VK_ESCAPE) {
                    if (self->picker_open) {
                        self->picker_open = false;
                        self->focus_kind = HitZone::SwitchBtn;
                        self->focus_idx = 0;
                        self->RenderFrame();
                    } else {
                        self->HidePanel(true);
                    }
                } else if (wp == 'M') {
                    AudioSnapshot au = self->cbs.audio->GetSnapshot();
                    if (au.valid) {
                        self->cbs.audio->SetMute(!au.muted);
                        self->RenderFrame();
                        self->UpdateTrayTooltip();
                    }
                } else if (wp == VK_UP || wp == VK_DOWN) {
                    if (self->picker_open && self->focus_kind == HitZone::DevItem) {
                        auto order = self->CollectFocusableHits();
                        int cur = -1;
                        for (int i = 0; i < static_cast<int>(order.size()); ++i) {
                            if (order[i].kind == HitZone::DevItem && order[i].index == self->focus_idx) {
                                cur = i;
                                break;
                            }
                        }
                        if (cur >= 0) {
                            int next = cur + (wp == VK_DOWN ? 1 : -1);
                            if (next >= 0 && next < static_cast<int>(order.size()) &&
                                order[next].kind == HitZone::DevItem) {
                                self->focus_idx = order[next].index;
                                self->RenderFrame();
                                return 0;
                            }
                        }
                    }
                    AudioSnapshot au = self->cbs.audio->GetSnapshot();
                    if (au.valid) {
                        self->cbs.audio->SetVolume(au.volume + (wp == VK_UP ? 5 : -5));
                        self->RenderFrame();
                        self->UpdateTrayTooltip();
                    }
                } else if (wp == VK_LEFT || wp == VK_RIGHT) {
                    int step = (wp == VK_RIGHT) ? 1 : -1;
                    if (self->focus_kind == HitZone::VolumeTrack) {
                        AudioSnapshot au = self->cbs.audio->GetSnapshot();
                        if (au.valid) {
                            self->cbs.audio->SetVolume(au.volume + step * 2);
                            self->RenderFrame();
                            self->UpdateTrayTooltip();
                        }
                    } else if (self->focus_kind == HitZone::AncPill ||
                               self->focus_kind == HitZone::AncLevelPill ||
                               self->focus_kind == HitZone::EqPill) {
                        auto order = self->CollectFocusableHits();
                        std::vector<HitZone> group;
                        int cur = -1;
                        for (const auto& hz : order) {
                            if (hz.kind == self->focus_kind) {
                                if (hz.index == self->focus_idx) cur = static_cast<int>(group.size());
                                group.push_back(hz);
                            }
                        }
                        if (!group.empty() && cur >= 0) {
                            int next = (cur + step + static_cast<int>(group.size())) % static_cast<int>(group.size());
                            self->focus_idx = group[next].index;
                            self->HandleHitClick(group[next], (group[next].rect.left + group[next].rect.right) * 0.5f);
                        }
                    }
                } else if (wp == VK_TAB) {
                    auto order = self->CollectFocusableHits();
                    if (!order.empty()) {
                        int n = static_cast<int>(order.size());
                        int cur = -1;
                        for (int i = 0; i < n; ++i) {
                            if (order[i].kind == self->focus_kind && order[i].index == self->focus_idx) {
                                cur = i;
                                break;
                            }
                        }
                        bool shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
                        int next = (cur < 0) ? (shift ? n - 1 : 0) : ((cur + (shift ? n - 1 : 1)) % n);
                        self->focus_kind = order[next].kind;
                        self->focus_idx = order[next].index;
                        self->RenderFrame();
                    }
                } else if (wp == VK_SPACE || wp == VK_RETURN) {
                    for (const auto& hz : self->hits) {
                        if (hz.kind == self->focus_kind && hz.index == self->focus_idx &&
                            hz.interactive && hz.enabled) {
                            self->HandleHitClick(hz, (hz.rect.left + hz.rect.right) * 0.5f);
                            break;
                        }
                    }
                }
                return 0;
            }

            case WM_DESTROY:
                self->UninstallHook();
                if (self->tooltip_hwnd) {
                    DestroyWindow(self->tooltip_hwnd);
                    self->tooltip_hwnd = nullptr;
                }
                if (self->tray_added) {
                    NOTIFYICONDATAW nid{sizeof(NOTIFYICONDATAW)};
                    nid.hWnd = h;
                    nid.uID = ID_TRAY_ICON;
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                    self->tray_added = false;
                }
                return 0;
        }
        return DefWindowProcW(h, msg, wp, lp);
    }
};

GlassPanel::GlassPanel() : impl_(std::make_unique<Impl>()) {}
GlassPanel::~GlassPanel() {
    if (impl_->hwnd) {
        DestroyWindow(impl_->hwnd);
        impl_->hwnd = nullptr;
    }
    impl_->ReleaseD2D();
}

bool GlassPanel::Create(HINSTANCE hinst, PanelCallbacks cbs) {
    impl_->hinst = hinst;
    impl_->cbs = std::move(cbs);

    WNDCLASSEXW wc{sizeof(WNDCLASSEXW)};
    wc.lpfnWndProc = Impl::WndProc;
    wc.hInstance = hinst;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = PANEL_CLASS_W;
    RegisterClassExW(&wc);

    HWND hw = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        PANEL_CLASS_W, APP_TITLE_W, WS_POPUP,
        0, 0, 100, 100, nullptr, nullptr, hinst, impl_.get());
    if (!hw) return false;

    impl_->tray_icon = static_cast<HICON>(LoadImageW(
        hinst, MAKEINTRESOURCEW(101), IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), 0));
    if (!impl_->tray_icon) impl_->tray_icon = LoadIconW(nullptr, IDI_APPLICATION);

    NOTIFYICONDATAW nid{sizeof(NOTIFYICONDATAW)};
    nid.hWnd = hw;
    nid.uID = ID_TRAY_ICON;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = impl_->tray_icon;
    wcscpy_s(nid.szTip, APP_TITLE_W);
    impl_->tray_added = (Shell_NotifyIconW(NIM_ADD, &nid) != FALSE);
    return true;
}

HWND GlassPanel::Hwnd() const { return impl_->hwnd; }
void GlassPanel::ToggleAtTray() {
    if (impl_->visible) impl_->HidePanel(false);
    else impl_->ShowNearTray();
}
void GlassPanel::ShowNearTray() { impl_->ShowNearTray(); }
void GlassPanel::HidePanel(bool record) { impl_->HidePanel(record); }
bool GlassPanel::IsVisible() const { return impl_->visible; }
void GlassPanel::OnLinkUpdated() { SendMessageW(impl_->hwnd, WM_APP_LINK_UPDATED, 0, 0); }
void GlassPanel::OnAudioUpdated() { SendMessageW(impl_->hwnd, WM_APP_AUDIO_CHANGED, 0, 0); }
void GlassPanel::OnMediaUpdated() { SendMessageW(impl_->hwnd, WM_APP_MEDIA_CHANGED, 0, 0); }
void GlassPanel::OnCommandResult(bool ok, int mode) {
    SendMessageW(impl_->hwnd, WM_APP_CMD_RESULT, ok ? 1 : 0, mode);
}
void GlassPanel::ShowToast(const std::string& text, int duration_ms) {
    impl_->toast_text = text;
    impl_->toast_until = SteadyMs() + duration_ms;
    SetTimer(impl_->hwnd, TIMER_TOAST, static_cast<UINT>(duration_ms), nullptr);
    if (impl_->visible) impl_->RenderFrame();
}
void GlassPanel::PlayLidAnimation(bool force) { impl_->PlayLidAnimation(force); }
void GlassPanel::UpdateTrayTooltip() { impl_->UpdateTrayTooltip(); }

bool GlassPanel::RenderOffscreenShot(const std::wstring& out_path) {
    Impl tmp;
    if (!tmp.InitD2D()) return false;
    tmp.ui_prefs = {false, true, true, false};

    HeadsetSnapshot hs;
    hs.state = LinkState::Live;
    hs.transport = TransportKind::AivsRfcomm;
    hs.name = "Redmi Buds 6 青春版";
    hs.codec_name = "AAC";
    hs.batt_l = 86;
    hs.batt_c = 91;
    hs.batt_r = 83;
    hs.chg_c = true;
    hs.chg_r = true;
    hs.cap_anc = true;
    hs.cap_anc_level = true;
    hs.cap_eq = true;
    hs.cap_game = true;
    hs.cap_multipoint = true;
    hs.anc_mode = 1;
    hs.anc_level = 2;
    hs.eq_mode = 5;
    hs.game_mode = true;
    hs.multipoint = false;

    AudioSnapshot au;
    au.valid = true;
    au.endpoint_matched = true;
    au.volume = 48;
    au.muted = false;

    MediaSnapshot ms;
    ms.has_session = true;
    ms.playing = true;
    ms.title = "Liquid Glass 2.0";
    ms.artist = "Aurora";
    ms.app = "Spotify";
    ms.accent_rgb = 0x7BA7FF;
    ms.art_seq = 1;
    ms.art_w = 96;
    ms.art_h = 96;
    ms.art_bgra = MakeSyntheticArt(0x38D2C8, 0x7E7DFF);

    PersistedConfig cfg;
    cfg.drawer_open = true;
    cfg.theme_mode = 1;
    tmp.cbs.cfg = &cfg;

    std::vector<PairedDevice> paired(2);
    tmp.card_h = tmp.ComputeCardHeight(hs, paired.size());

    float margin = 26.0f;
    float cw = Metrics::CARD_W + margin * 2.0f;
    float ch = tmp.card_h + margin * 2.0f;
    float dpi = 120.0f;  // 125% DPI
    float sc = dpi / 96.0f;
    int pw = static_cast<int>(std::lround(cw * sc));
    int ph = static_cast<int>(std::lround(ch * sc));

    if (!tmp.EnsureDib(pw, ph)) return false;
    tmp.rt->SetDpi(dpi, dpi);
    RECT rc{0, 0, pw, ph};
    tmp.rt->BindDC(tmp.mem_dc, &rc);

    // First pass: paint wallpaper so we can blur the card region accurately
    tmp.rt->BeginDraw();
    PaintSyntheticWallpaper(tmp.rt, 0.0f, 0.0f, cw, ch, false);
    if (FAILED(tmp.rt->EndDraw())) { tmp.ReleaseD2D(); return false; }

    ID2D1Bitmap* blurred_bg = CaptureAndBlurDibRegion(
        tmp.rt, tmp.mem_dc, tmp.dib_bits, pw, ph,
        static_cast<int>(std::lround(margin * sc)),
        static_cast<int>(std::lround(margin * sc)),
        static_cast<int>(std::lround(Metrics::CARD_W * sc)),
        static_cast<int>(std::lround(tmp.card_h * sc)));

    tmp.rt->BeginDraw();
    tmp.SyncArtBitmap(ms);
    ThemeTokens theme = ResolveTheme(ThemeMode::Light, tmp.ui_prefs, blurred_bg != nullptr);
    tmp.RenderToTarget(tmp.rt, margin, margin, hs, au, ms, paired, false, theme, blurred_bg, 0.0f, 0);
    HRESULT hr = tmp.rt->EndDraw();
    if (blurred_bg) blurred_bg->Release();
    if (FAILED(hr)) {
        tmp.ReleaseD2D();
        return false;
    }

    bool saved = SaveDibToPng(tmp.dib, pw, ph, out_path);
    tmp.ReleaseD2D();
    return saved;
}

bool GlassPanel::RenderVerificationBoard(const std::wstring& out_path) {
    Impl tmp;
    if (!tmp.InitD2D()) return false;
    tmp.ui_prefs = {false, true, true, false};

    // 4 verification scenarios
    struct Scenario {
        ThemeMode theme_mode;
        bool dark_wall;
        bool picker_open;
        bool drawer_open;
        bool toast;
        HitZone::Kind focus_kind;
        int focus_idx;
        int sleep_left;
        HeadsetSnapshot hs;
        AudioSnapshot au;
        MediaSnapshot ms;
    };

    std::vector<PairedDevice> paired(2);
    paired[0].mac = 0x112233445566ULL;
    paired[0].mac_str = "112233445566";
    paired[0].name = "Redmi Buds 6 青春版";
    paired[0].has_rcsp_uuid = true;
    paired[1].mac = 0xA4B1C2D3E4F5ULL;
    paired[1].mac_str = "A4B1C2D3E4F5";
    paired[1].name = "Xiaomi Buds 5 Pro";
    paired[1].has_gfps = true;

    Scenario scs[4];

    // 0: Top-Left: Light Liquid Glass - Online, Playing, Charging, Drawer Open
    {
        auto& s = scs[0];
        s.theme_mode = ThemeMode::Light;
        s.dark_wall = false;
        s.picker_open = false;
        s.drawer_open = true;
        s.toast = false;
        s.focus_kind = HitZone::None;
        s.focus_idx = -1;
        s.sleep_left = 0;
        s.hs.state = LinkState::Live;
        s.hs.transport = TransportKind::AivsRfcomm;
        s.hs.mac = paired[0].mac;
        s.hs.name = paired[0].name;
        s.hs.codec_name = "AAC";
        s.hs.batt_l = 86; s.hs.batt_c = 91; s.hs.batt_r = 100;
        s.hs.chg_c = true; s.hs.chg_r = true;
        s.hs.cap_anc = s.hs.cap_anc_level = s.hs.cap_eq = s.hs.cap_game = s.hs.cap_multipoint = true;
        s.hs.anc_mode = 1; s.hs.anc_level = 2; s.hs.eq_mode = 5; s.hs.game_mode = true;
        s.au = {"", s.hs.name, true, true, 48, false, true};
        s.ms = {"Liquid Glass 2.0", "Aurora", "", "Spotify", true, true, 1, 96, 96,
                MakeSyntheticArt(0x38D2C8, 0x7E7DFF), 0x7BA7FF};
    }

    // 1: Top-Right: Dark Obsidian Liquid Glass over dark wallpaper - Online, Playing, Focus Ring visible
    {
        auto& s = scs[1];
        s = scs[0];
        s.theme_mode = ThemeMode::Dark;
        s.dark_wall = true;
        s.focus_kind = HitZone::AncPill;
        s.focus_idx = 1;
        s.hs.anc_mode = 2; s.hs.trans_level = 1; s.hs.eq_mode = 1;
        s.hs.game_mode = false; s.hs.multipoint = true;
        s.au.volume = 64;
        s.ms = {"Midnight Horizon", "Nils Frahm", "", "QQ 音乐", true, true, 2, 96, 96,
                MakeSyntheticArt(0x2F5DF5, 0x9B51E0), 0x60A5FA};
    }

    // 2: Bottom-Left: Light Liquid Glass - Offline, Muted, Low Battery (8%) + Unknown (—), Toast
    {
        auto& s = scs[2];
        s.theme_mode = ThemeMode::Light;
        s.dark_wall = false;
        s.picker_open = false;
        s.drawer_open = false;
        s.toast = true;
        s.focus_kind = HitZone::MuteBtn;
        s.focus_idx = 0;
        s.sleep_left = 0;
        s.hs.state = LinkState::Offline;
        s.hs.transport = TransportKind::AivsRfcomm;
        s.hs.mac = paired[0].mac;
        s.hs.name = paired[0].name;
        s.hs.batt_l = 8; s.hs.batt_c = -1; s.hs.batt_r = 18;
        s.hs.cap_anc = s.hs.cap_anc_level = s.hs.cap_eq = s.hs.cap_game = s.hs.cap_multipoint = true;
        s.hs.anc_mode = 1;
        s.au = {"", s.hs.name, true, true, 32, true, true};
        s.ms.has_session = false;
    }

    // 3: Bottom-Right: Dark Obsidian Liquid Glass - Device Picker Open, Active Sleep Timer Badge, Drawer Collapsed
    {
        auto& s = scs[3];
        s.theme_mode = ThemeMode::Dark;
        s.dark_wall = true;
        s.picker_open = true;
        s.drawer_open = false;
        s.toast = false;
        s.focus_kind = HitZone::VolumeTrack;
        s.focus_idx = 0;
        s.sleep_left = 15;
        s.hs.state = LinkState::Live;
        s.hs.transport = TransportKind::AivsBle;
        s.hs.mac = paired[0].mac;
        s.hs.name = paired[0].name;
        s.hs.codec_name = "LDAC";
        s.hs.batt_l = 74; s.hs.batt_c = 52; s.hs.batt_r = 76;
        s.hs.chg_l = true;
        s.hs.cap_anc = s.hs.cap_anc_level = s.hs.cap_eq = s.hs.cap_game = s.hs.cap_multipoint = true;
        s.hs.anc_mode = 0;
        s.au = {"", s.hs.name, true, true, 56, false, true};
        s.ms.has_session = false;
    }

    float cell_pad = 24.0f;
    float col_w = Metrics::CARD_W + cell_pad * 2.0f;
    float row_h[2] = {0.0f, 0.0f};
    float heights[4] = {};
    for (int i = 0; i < 4; ++i) {
        tmp.picker_open = scs[i].picker_open;
        PersistedConfig c;
        c.drawer_open = scs[i].drawer_open;
        tmp.cbs.cfg = &c;
        heights[i] = tmp.ComputeCardHeight(scs[i].hs, paired.size());
        row_h[i / 2] = std::max(row_h[i / 2], heights[i] + cell_pad * 2.0f);
    }

    float total_w = col_w * 2.0f;
    float total_h = row_h[0] + row_h[1];
    float dpi = 120.0f;  // 125% DPI
    float sc = dpi / 96.0f;
    int pw = static_cast<int>(std::lround(total_w * sc));
    int ph = static_cast<int>(std::lround(total_h * sc));

    if (!tmp.EnsureDib(pw, ph)) return false;
    tmp.rt->SetDpi(dpi, dpi);
    RECT rc{0, 0, pw, ph};
    tmp.rt->BindDC(tmp.mem_dc, &rc);

    // Paint 4 quadrant wallpapers first
    tmp.rt->BeginDraw();
    for (int i = 0; i < 4; ++i) {
        int col = i % 2;
        int row = i / 2;
        float qx = col * col_w;
        float qy = (row == 0) ? 0.0f : row_h[0];
        PaintSyntheticWallpaper(tmp.rt, qx, qy, col_w, row_h[row], scs[i].dark_wall);
    }
    if (FAILED(tmp.rt->EndDraw())) { tmp.ReleaseD2D(); return false; }

    ID2D1Bitmap* bgs[4]{};
    for (int i = 0; i < 4; ++i) {
        int col = i % 2;
        int row = i / 2;
        float cx = col * col_w + cell_pad;
        float cy = ((row == 0) ? 0.0f : row_h[0]) + cell_pad;
        bgs[i] = CaptureAndBlurDibRegion(
            tmp.rt, tmp.mem_dc, tmp.dib_bits, pw, ph,
            static_cast<int>(std::lround(cx * sc)),
            static_cast<int>(std::lround(cy * sc)),
            static_cast<int>(std::lround(Metrics::CARD_W * sc)),
            static_cast<int>(std::lround(heights[i] * sc)));
    }

    tmp.rt->BeginDraw();
    for (int i = 0; i < 4; ++i) {
        int col = i % 2;
        int row = i / 2;
        float cx = col * col_w + cell_pad;
        float cy = ((row == 0) ? 0.0f : row_h[0]) + cell_pad;

        PersistedConfig c;
        c.drawer_open = scs[i].drawer_open;
        c.theme_mode = static_cast<int>(scs[i].theme_mode);
        tmp.cbs.cfg = &c;
        tmp.picker_open = scs[i].picker_open;
        tmp.card_h = heights[i];
        tmp.focus_kind = scs[i].focus_kind;
        tmp.focus_idx = scs[i].focus_idx;
        if (scs[i].toast) {
            tmp.toast_text = "耳机无响应";
            tmp.toast_until = SteadyMs() + 5000;
        } else {
            tmp.toast_text.clear();
            tmp.toast_until = 0;
        }
        tmp.SyncArtBitmap(scs[i].ms);
        ThemeTokens theme = ResolveTheme(scs[i].theme_mode, tmp.ui_prefs, bgs[i] != nullptr);
        tmp.RenderToTarget(tmp.rt, cx, cy, scs[i].hs, scs[i].au, scs[i].ms, paired,
                           false, theme, bgs[i], 0.0f, scs[i].sleep_left);
    }
    HRESULT hr = tmp.rt->EndDraw();
    for (int i = 0; i < 4; ++i) {
        if (bgs[i]) bgs[i]->Release();
    }
    if (FAILED(hr)) {
        tmp.ReleaseD2D();
        return false;
    }

    bool saved = SaveDibToPng(tmp.dib, pw, ph, out_path);
    tmp.ReleaseD2D();
    return saved;
}

}  // namespace hs
