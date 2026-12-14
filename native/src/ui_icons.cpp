#include "ui_icons.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <tuple>
#include <utility>

namespace hs {

namespace {

float Clamp01(float v) { return v < 0.0f ? 0.0f : (v > 1.0f ? 1.0f : v); }
float Lerp(float a, float b, float t) { return a + (b - a) * t; }
float EaseOutCubic(float t) {
    t = Clamp01(t);
    float u = 1.0f - t;
    return 1.0f - u * u * u;
}
float EaseBack(float t, float s = 1.18f) {
    t = Clamp01(t) - 1.0f;
    return 1.0f + t * t * ((s + 1.0f) * t + s);
}

void DrawArcSegment(ID2D1RenderTarget* rt, ID2D1Factory* fac, ID2D1StrokeStyle* round_cap,
                    ID2D1SolidColorBrush* br, float cx, float cy, float rx, float ry,
                    float a0_rad, float a1_rad, float sw) {
    if (!fac) return;
    D2D1_POINT_2F p0{cx + rx * std::cos(a0_rad), cy + ry * std::sin(a0_rad)};
    D2D1_POINT_2F p1{cx + rx * std::cos(a1_rad), cy + ry * std::sin(a1_rad)};
    ID2D1PathGeometry* ap = nullptr;
    if (SUCCEEDED(fac->CreatePathGeometry(&ap)) && ap) {
        ID2D1GeometrySink* sink = nullptr;
        if (SUCCEEDED(ap->Open(&sink)) && sink) {
            sink->BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            D2D1_ARC_SIZE arc_sz = (std::fabs(a1_rad - a0_rad) > 3.14159265f)
                                       ? D2D1_ARC_SIZE_LARGE
                                       : D2D1_ARC_SIZE_SMALL;
            sink->AddArc(D2D1::ArcSegment(p1, D2D1::SizeF(rx, ry), 0.0f,
                                          D2D1_SWEEP_DIRECTION_CLOCKWISE, arc_sz));
            sink->EndFigure(D2D1_FIGURE_END_OPEN);
            sink->Close();
            sink->Release();
            rt->DrawGeometry(ap, br, sw, round_cap);
        }
        ap->Release();
    }
}

}  // namespace

void DrawGlyph(ID2D1RenderTarget* rt, ID2D1Factory* fac, ID2D1StrokeStyle* round_cap,
               ID2D1SolidColorBrush* br, const char* kind,
               const D2D1_RECT_F& box, const D2D1_COLOR_F& col, float weight) {
    if (!rt || !br || !kind) return;
    float bw = box.right - box.left;
    float bh = box.bottom - box.top;
    float s = std::min(bw, bh);
    if (s <= 0.5f) return;
    float u = s / 18.0f;
    float ox = box.left + (bw - s) * 0.5f;
    float oy = box.top + (bh - s) * 0.5f;
    auto pt = [&](float x, float y) { return D2D1::Point2F(ox + x * u, oy + y * u); };
    auto rc = [&](float x, float y, float w, float h) {
        return D2D1::RectF(ox + x * u, oy + y * u, ox + (x + w) * u, oy + (y + h) * u);
    };

    br->SetColor(col);
    float sw = std::max(1.0f, weight * u);

    if (std::strcmp(kind, "vol") == 0 || std::strcmp(kind, "vol_low") == 0 || std::strcmp(kind, "mute") == 0) {
        if (fac) {
            ID2D1PathGeometry* path = nullptr;
            if (SUCCEEDED(fac->CreatePathGeometry(&path)) && path) {
                ID2D1GeometrySink* sink = nullptr;
                if (SUCCEEDED(path->Open(&sink)) && sink) {
                    sink->BeginFigure(pt(2.6f, 7.2f), D2D1_FIGURE_BEGIN_FILLED);
                    sink->AddLine(pt(5.9f, 7.2f));
                    sink->AddLine(pt(9.4f, 4.0f));
                    sink->AddLine(pt(9.4f, 14.0f));
                    sink->AddLine(pt(5.9f, 10.8f));
                    sink->AddLine(pt(2.6f, 10.8f));
                    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink->Close();
                    sink->Release();
                    rt->FillGeometry(path, br);
                }
                path->Release();
            }
            if (std::strcmp(kind, "vol") == 0) {
                DrawArcSegment(rt, fac, round_cap, br, ox + 10.2f * u, oy + 9.0f * u, 2.7f * u, 2.7f * u, -0.85f, 0.85f, sw);
                DrawArcSegment(rt, fac, round_cap, br, ox + 10.2f * u, oy + 9.0f * u, 4.7f * u, 4.7f * u, -0.85f, 0.85f, sw);
            } else if (std::strcmp(kind, "vol_low") == 0) {
                DrawArcSegment(rt, fac, round_cap, br, ox + 10.2f * u, oy + 9.0f * u, 2.8f * u, 2.8f * u, -0.85f, 0.85f, sw);
            } else {
                rt->DrawLine(pt(11.6f, 6.8f), pt(15.6f, 11.2f), br, sw, round_cap);
                rt->DrawLine(pt(15.6f, 6.8f), pt(11.6f, 11.2f), br, sw, round_cap);
            }
        }
    } else if (std::strcmp(kind, "headphone") == 0) {
        DrawArcSegment(rt, fac, round_cap, br, ox + 9.0f * u, oy + 9.1f * u, 6.1f * u, 6.1f * u, -3.14159265f, 0.0f, sw);
        rt->FillRoundedRectangle(D2D1::RoundedRect(rc(2.2f, 9.4f, 3.4f, 5.6f), 1.7f * u, 1.7f * u), br);
        rt->FillRoundedRectangle(D2D1::RoundedRect(rc(12.4f, 9.4f, 3.4f, 5.6f), 1.7f * u, 1.7f * u), br);
    } else if (std::strcmp(kind, "bolt") == 0) {
        if (fac) {
            ID2D1PathGeometry* path = nullptr;
            if (SUCCEEDED(fac->CreatePathGeometry(&path)) && path) {
                ID2D1GeometrySink* sink = nullptr;
                if (SUCCEEDED(path->Open(&sink)) && sink) {
                    sink->BeginFigure(pt(10.4f, 2.6f), D2D1_FIGURE_BEGIN_FILLED);
                    sink->AddLine(pt(4.6f, 10.4f));
                    sink->AddLine(pt(8.2f, 10.4f));
                    sink->AddLine(pt(7.4f, 15.4f));
                    sink->AddLine(pt(13.4f, 7.4f));
                    sink->AddLine(pt(9.7f, 7.4f));
                    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink->Close();
                    sink->Release();
                    rt->FillGeometry(path, br);
                }
                path->Release();
            }
        }
    } else if (std::strcmp(kind, "switch") == 0) {
        rt->DrawLine(pt(3.5f, 6.2f), pt(14.5f, 6.2f), br, sw, round_cap);
        rt->DrawLine(pt(11.5f, 3.5f), pt(14.5f, 6.2f), br, sw, round_cap);
        rt->DrawLine(pt(11.5f, 8.9f), pt(14.5f, 6.2f), br, sw, round_cap);
        rt->DrawLine(pt(14.5f, 11.8f), pt(3.5f, 11.8f), br, sw, round_cap);
        rt->DrawLine(pt(6.5f, 9.1f), pt(3.5f, 11.8f), br, sw, round_cap);
        rt->DrawLine(pt(6.5f, 14.5f), pt(3.5f, 11.8f), br, sw, round_cap);
    } else if (std::strcmp(kind, "chev_down") == 0) {
        rt->DrawLine(pt(4.5f, 6.8f), pt(9.0f, 11.5f), br, sw, round_cap);
        rt->DrawLine(pt(9.0f, 11.5f), pt(13.5f, 6.8f), br, sw, round_cap);
    } else if (std::strcmp(kind, "chev_up") == 0) {
        rt->DrawLine(pt(4.5f, 11.2f), pt(9.0f, 6.5f), br, sw, round_cap);
        rt->DrawLine(pt(9.0f, 6.5f), pt(13.5f, 11.2f), br, sw, round_cap);
    } else if (std::strcmp(kind, "link") == 0) {
        rt->DrawRoundedRectangle(D2D1::RoundedRect(rc(2.4f, 6.0f, 7.2f, 6.0f), 3.0f * u, 3.0f * u), br, sw);
        rt->DrawRoundedRectangle(D2D1::RoundedRect(rc(8.4f, 6.0f, 7.2f, 6.0f), 3.0f * u, 3.0f * u), br, sw);
    } else if (std::strcmp(kind, "anc") == 0) {
        // Shield-like acoustic isolation badge + quiet core dot
        if (fac) {
            ID2D1PathGeometry* path = nullptr;
            if (SUCCEEDED(fac->CreatePathGeometry(&path)) && path) {
                ID2D1GeometrySink* sink = nullptr;
                if (SUCCEEDED(path->Open(&sink)) && sink) {
                    sink->BeginFigure(pt(9.0f, 2.5f), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink->AddLine(pt(14.5f, 4.7f));
                    sink->AddLine(pt(14.5f, 9.2f));
                    sink->AddBezier(D2D1::BezierSegment(pt(14.5f, 12.6f), pt(11.8f, 14.7f), pt(9.0f, 15.6f)));
                    sink->AddBezier(D2D1::BezierSegment(pt(6.2f, 14.7f), pt(3.5f, 12.6f), pt(3.5f, 9.2f)));
                    sink->AddLine(pt(3.5f, 4.7f));
                    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink->Close();
                    sink->Release();
                    rt->DrawGeometry(path, br, sw, round_cap);
                }
                path->Release();
            }
        }
        rt->FillEllipse(D2D1::Ellipse(pt(9.0f, 9.0f), 2.1f * u, 2.1f * u), br);
    } else if (std::strcmp(kind, "transparency") == 0) {
        // Open center + dual acoustic pass-through waves
        rt->FillEllipse(D2D1::Ellipse(pt(9.0f, 9.0f), 2.0f * u, 2.0f * u), br);
        DrawArcSegment(rt, fac, round_cap, br, ox + 9.0f * u, oy + 9.0f * u, 4.2f * u, 4.2f * u, -0.82f, 0.82f, sw);
        DrawArcSegment(rt, fac, round_cap, br, ox + 9.0f * u, oy + 9.0f * u, 6.4f * u, 6.4f * u, -0.78f, 0.78f, sw);
        DrawArcSegment(rt, fac, round_cap, br, ox + 9.0f * u, oy + 9.0f * u, 4.2f * u, 4.2f * u, 2.32f, 3.96f, sw);
    } else if (std::strcmp(kind, "anc_off") == 0) {
        rt->DrawEllipse(D2D1::Ellipse(pt(9.0f, 9.0f), 5.6f * u, 5.6f * u), br, sw);
        rt->DrawLine(pt(6.0f, 9.0f), pt(12.0f, 9.0f), br, sw, round_cap);
    } else if (std::strcmp(kind, "gamepad") == 0) {
        rt->DrawRoundedRectangle(D2D1::RoundedRect(rc(2.4f, 5.2f, 13.2f, 7.6f), 3.6f * u, 3.6f * u), br, sw);
        rt->DrawLine(pt(5.2f, 9.0f), pt(7.6f, 9.0f), br, sw, round_cap);
        rt->DrawLine(pt(6.4f, 7.8f), pt(6.4f, 10.2f), br, sw, round_cap);
        rt->FillEllipse(D2D1::Ellipse(pt(11.3f, 8.2f), 1.0f * u, 1.0f * u), br);
        rt->FillEllipse(D2D1::Ellipse(pt(13.0f, 9.8f), 1.0f * u, 1.0f * u), br);
    } else if (std::strcmp(kind, "moon") == 0) {
        if (fac) {
            ID2D1PathGeometry* path = nullptr;
            if (SUCCEEDED(fac->CreatePathGeometry(&path)) && path) {
                ID2D1GeometrySink* sink = nullptr;
                if (SUCCEEDED(path->Open(&sink)) && sink) {
                    sink->BeginFigure(pt(11.6f, 3.4f), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink->AddArc(D2D1::ArcSegment(pt(14.7f, 12.2f), D2D1::SizeF(5.8f * u, 5.8f * u), 0.0f,
                                                  D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_ARC_SIZE_LARGE));
                    sink->AddArc(D2D1::ArcSegment(pt(11.6f, 3.4f), D2D1::SizeF(4.4f * u, 4.4f * u), 0.0f,
                                                  D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
                    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink->Close();
                    sink->Release();
                    rt->DrawGeometry(path, br, sw, round_cap);
                }
                path->Release();
            }
        }
    } else if (std::strcmp(kind, "check") == 0) {
        rt->DrawLine(pt(4.0f, 9.3f), pt(7.4f, 12.7f), br, sw, round_cap);
        rt->DrawLine(pt(7.4f, 12.7f), pt(14.2f, 5.4f), br, sw, round_cap);
    }
}

void DrawLidStage(ID2D1RenderTarget* rt, ID2D1SolidColorBrush* br,
                  const ThemeTokens& theme, float cx, float top, float t) {
    t = Clamp01(t);
    constexpr float BODY_W = 118.0f;
    constexpr float BODY_H = 128.0f;
    constexpr float LID_H  = 52.0f;
    constexpr float RADIUS = 30.0f;
    constexpr float T_LID = 0.45f;
    constexpr float T_RISE_START = 0.27f;
    constexpr float T_RISE_SPAN  = 0.43f;
    constexpr float STAGGER      = 0.09f;
    constexpr float T_RIPPLE     = 0.85f;

    D2D1_RECT_F body{cx - BODY_W * 0.5f, top, cx + BODY_W * 0.5f, top + BODY_H};
    float lid_t = std::min(1.0f, t / T_LID);
    float rise_t = std::max(0.0f, (t - T_RISE_START) / T_RISE_SPAN);
    float ripple_t = t / T_RIPPLE;

    // Outer glow shadow around case
    for (auto [grow, a] : {std::pair{7.0f, 0.035f}, {4.0f, 0.055f}, {2.0f, 0.08f}}) {
        br->SetColor(WithAlpha(theme.lid_shadow, a));
        D2D1_RECT_F sr{body.left - grow, body.top - grow + 2.0f,
                       body.right + grow, body.bottom + grow + 3.0f};
        rt->FillRoundedRectangle(D2D1::RoundedRect(sr, RADIUS + grow, RADIUS + grow), br);
    }

    // Ground shadow
    for (auto [i, a] : {std::pair{0.0f, 0.04f}, {7.0f, 0.03f}, {15.0f, 0.02f}, {24.0f, 0.012f}}) {
        br->SetColor(WithAlpha(theme.lid_shadow, a));
        D2D1_ELLIPSE el{D2D1::Point2F(cx, body.bottom + 3.0f + i * 0.85f),
                        58.0f + i * 1.4f, 7.0f + i * 0.55f};
        rt->FillEllipse(el, br);
    }

    // Ripple
    if (ripple_t > 0.0f && ripple_t < 1.0f) {
        float rt_e = EaseOutCubic(ripple_t);
        float rx = Lerp(BODY_W * 0.52f, BODY_W * 0.95f, rt_e);
        float al = 0.42f * std::pow(1.0f - rt_e, 1.4f);
        br->SetColor(WithAlpha(theme.accent, al));
        rt->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(cx, body.bottom - 3.0f), rx, rx * 0.24f), br, 1.1f);
    }

    // Case body gradient
    {
        D2D1_GRADIENT_STOP stops[3] = {
            {0.0f, theme.lid_case_top},
            {0.52f, theme.lid_case_mid},
            {1.0f, theme.lid_case_bot},
        };
        ID2D1GradientStopCollection* gsc = nullptr;
        ID2D1LinearGradientBrush* lgb = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(stops, 3, &gsc)) && gsc) {
            if (SUCCEEDED(rt->CreateLinearGradientBrush(
                    D2D1::LinearGradientBrushProperties(D2D1::Point2F(body.left, body.top),
                                                        D2D1::Point2F(body.left, body.bottom)),
                    gsc, &lgb)) && lgb) {
                rt->FillRoundedRectangle(D2D1::RoundedRect(body, RADIUS, RADIUS), lgb);
                lgb->Release();
            }
            gsc->Release();
        }
        br->SetColor(theme.lid_outline);
        rt->DrawRoundedRectangle(D2D1::RoundedRect(body, RADIUS, RADIUS), br, 1.6f);
    }

    float theta = EaseBack(lid_t, 1.05f) * 96.0f * (3.14159265f / 180.0f);
    float open_k = (lid_t > 0.001f) ? std::sin(theta) : 0.0f;

    // Inner cavity + glow
    if (open_k > 0.02f) {
        float op = std::min(1.0f, open_k * 1.8f);
        D2D1_RECT_F slot{body.left + 9.0f, body.top + 5.0f, body.right - 9.0f, body.top + 27.0f};
        br->SetColor(WithAlpha(theme.lid_cavity, op));
        rt->FillRoundedRectangle(D2D1::RoundedRect(slot, 10.0f, 10.0f), br);
        for (float dx : {-26.0f, 26.0f}) {
            br->SetColor(WithAlpha(theme.lid_cavity, op * 0.42f));
            rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(cx + dx, body.top + 28.5f), 14.0f, 10.5f), br);
        }
        D2D1_GRADIENT_STOP gs[2] = {
            {0.0f, WithAlpha(theme.lid_glow, op)},
            {1.0f, WithAlpha(theme.lid_glow, 0.0f)},
        };
        ID2D1GradientStopCollection* gsc = nullptr;
        ID2D1RadialGradientBrush* rgb = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(gs, 2, &gsc)) && gsc) {
            if (SUCCEEDED(rt->CreateRadialGradientBrush(
                    D2D1::RadialGradientBrushProperties(D2D1::Point2F(cx, body.top + 30.0f),
                                                        D2D1::Point2F(0, 0), 62.0f, 27.0f),
                    gsc, &rgb)) && rgb) {
                rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(cx, body.top + 31.0f), 62.0f, 27.0f), rgb);
                rgb->Release();
            }
            gsc->Release();
        }
    }

    // Lid
    if (lid_t < 0.995f) {
        float proj = std::max(3.0f, LID_H * std::cos(theta) + 3.0f * std::sin(theta));
        float narrow = 1.0f - 0.07f * std::sin(theta);
        float lw = BODY_W * narrow;
        D2D1_RECT_F lid{cx - lw * 0.5f, body.top - proj, cx + lw * 0.5f, body.top};
        float rr = std::min({RADIUS, lw * 0.5f, std::max(2.0f, proj * 0.45f)});
        br->SetColor(theme.lid_case_mid);
        rt->FillRoundedRectangle(D2D1::RoundedRect(lid, rr, rr), br);
        br->SetColor(WithAlpha(theme.lid_outline, std::min(1.0f, lid_t * 2.0f + 0.25f)));
        rt->DrawRoundedRectangle(D2D1::RoundedRect(lid, rr, rr), br, 1.6f);
    }

    // Rising earbuds clipped above case lip
    rt->PushAxisAlignedClip(D2D1::RectF(0.0f, 0.0f, 2000.0f, body.top + 9.0f),
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (auto [dx, rot, delay] : {std::tuple{-26.0f, -5.0f, 0.0f}, {26.0f, 5.0f, STAGGER}}) {
        float bt = Clamp01((rise_t - delay) / (1.0f - delay));
        if (bt <= 0.0f) continue;
        float e = EaseBack(bt);
        float y = body.top + BODY_H * 0.56f - BODY_H * 0.60f * e;
        float al = Clamp01(bt * 2.4f);

        D2D1_MATRIX_3X2_F prev;
        rt->GetTransform(&prev);
        rt->SetTransform(D2D1::Matrix3x2F::Rotation(rot * (0.35f + 0.65f * e), D2D1::Point2F(cx + dx, y)) *
                         D2D1::Matrix3x2F::Translation(cx + dx, y) * prev);

        float u = 1.08f;
        float hr = 11.5f * u;
        float sw = 9.0f * u, sh = 30.0f * u;
        float hy = -14.0f * u;

        br->SetColor(WithAlpha(theme.lid_bud_fill, al));
        rt->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(-sw * 0.5f, hy + 4.0f * u, sw * 0.5f, hy + 4.0f * u + sh),
                                                   sw * 0.5f, sw * 0.5f), br);
        rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(0, hy), hr, hr * 1.05f), br);

        br->SetColor(WithAlpha(theme.lid_outline, al));
        rt->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(-sw * 0.5f, hy + 4.0f * u, sw * 0.5f, hy + 4.0f * u + sh),
                                                   sw * 0.5f, sw * 0.5f), br, 1.4f);
        rt->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(0, hy), hr, hr * 1.05f), br, 1.5f);

        br->SetColor(WithAlpha(theme.lid_bud_shade, al));
        rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(-hr * 0.1f, hy - hr * 0.1f), hr * 0.62f, hr * 0.62f), br);

        rt->SetTransform(prev);
    }
    rt->PopAxisAlignedClip();

    // Hinge + bright seam
    if (lid_t > 0.05f) {
        br->SetColor(WithAlpha(theme.lid_outline, std::min(1.0f, lid_t * 3.0f) * 0.45f));
        rt->DrawLine(D2D1::Point2F(body.left + 10.0f, body.top + 0.6f),
                     D2D1::Point2F(body.right - 10.0f, body.top + 0.6f), br, 1.0f);
    }
    if (lid_t > 0.02f) {
        float w = (BODY_W - 14.0f) * std::min(1.0f, lid_t * 2.2f);
        br->SetColor(WithAlpha(theme.inner_rim, 0.85f * open_k));
        rt->FillRoundedRectangle(D2D1::RoundedRect(
            D2D1::RectF(cx - w * 0.5f, body.top - 1.2f, cx + w * 0.5f, body.top + 1.2f), 1.2f, 1.2f), br);
    }
}

}  // namespace hs
