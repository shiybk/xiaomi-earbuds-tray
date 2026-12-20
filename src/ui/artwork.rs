use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

use super::anim::{clamp01, ease_out_back, ease_out_cubic, lerp};
use super::d2d::{mat_rotation_at, mat_translation, pt, rect_f, D2dResources};
use super::theme::{rgba, with_alpha, ThemeTokens};

/// Draw a single 3D-shaded AirPod-style earbud centered around (0, 0) in local coordinates.
/// `mirror` = -1.0 for Left earbud (stem on outer-left, head pointing right),
/// `mirror` = +1.0 for Right earbud (stem on outer-right, head pointing left).
pub fn draw_earbud_3d(
    d2d: &D2dResources,
    theme: &ThemeTokens,
    cx: f32,
    cy: f32,
    scale: f32,
    mirror: f32,
    angle_deg: f32,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }
    let m = super::d2d::mat_mul(mat_rotation_at(angle_deg, 0.0, 0.0), mat_translation(cx, cy));
    d2d.with_transform(m, || {
        let s = scale;
        // Stem geometry (slightly tapered pill)
        let stem_w = 8.2 * s;
        let stem_h = 28.0 * s;
        let stem_x = mirror * 3.8 * s - stem_w * 0.5;
        let stem_y = -2.0 * s;
        let stem_rc = rect_f(stem_x, stem_y, stem_x + stem_w, stem_y + stem_h);

        // Soft drop shadow behind earbud
        if !theme.high_contrast {
            d2d.fill_round_rect(
                rect_f(stem_rc.left + 1.0 * s, stem_rc.top + 2.0 * s, stem_rc.right + 1.0 * s, stem_rc.bottom + 2.5 * s),
                stem_w * 0.5,
                with_alpha(theme.hw_shade, 0.25 * alpha),
            );
        }

        // Stem linear gradient (cylindrical highlight)
        let stem_stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.hw_bot, alpha) },
            D2D1_GRADIENT_STOP { position: 0.35, color: with_alpha(theme.hw_top, alpha) },
            D2D1_GRADIENT_STOP { position: 0.72, color: with_alpha(theme.hw_mid, alpha) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.hw_bot, alpha) },
        ];
        d2d.fill_linear_grad_round_rect(
            stem_rc,
            stem_w * 0.5,
            pt(stem_rc.left, stem_rc.top),
            pt(stem_rc.right, stem_rc.top),
            &stem_stops,
        );
        d2d.stroke_round_rect(stem_rc, stem_w * 0.5, with_alpha(theme.hw_rim, alpha), 0.75 * s.max(0.7));

        // Metallic bottom charging ring tip
        let tip_h = 3.2 * s;
        let tip_rc = rect_f(stem_rc.left + 0.5 * s, stem_rc.bottom - tip_h, stem_rc.right - 0.5 * s, stem_rc.bottom);
        d2d.fill_round_rect(tip_rc, tip_h * 0.5, with_alpha(theme.hw_metal, alpha));

        // Acoustic head (rounded bulb facing inward)
        let head_cx = -mirror * 1.4 * s;
        let head_cy = -8.5 * s;
        let head_rx = 11.4 * s;
        let head_ry = 9.2 * s;

        let head_stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.hw_top, alpha) },
            D2D1_GRADIENT_STOP { position: 0.58, color: with_alpha(theme.hw_mid, alpha) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.hw_bot, alpha) },
        ];
        d2d.fill_radial_grad_ellipse(head_cx, head_cy, head_rx, head_ry, &head_stops);
        d2d.stroke_ellipse(head_cx, head_cy, head_rx, head_ry, with_alpha(theme.hw_rim, alpha), 0.8 * s.max(0.7));

        // Specular pearl sheen on top-outer curve
        d2d.fill_ellipse(
            head_cx + mirror * 2.5 * s,
            head_cy - 3.6 * s,
            4.2 * s,
            2.1 * s,
            rgba(255, 255, 255, 0.75 * alpha),
        );

        // Dark speaker mesh grille facing inward
        let grille_cx = head_cx - mirror * 6.2 * s;
        let grille_cy = head_cy + 0.5 * s;
        d2d.fill_ellipse(
            grille_cx,
            grille_cy,
            2.6 * s,
            4.2 * s,
            with_alpha(theme.hw_grille, 0.88 * alpha),
        );

        // Tiny top acoustic vent
        d2d.fill_round_rect(
            rect_f(head_cx - 2.6 * s, head_cy - 6.8 * s, head_cx + 2.6 * s, head_cy - 5.2 * s),
            0.8 * s,
            with_alpha(theme.hw_grille, 0.55 * alpha),
        );
    });
}

/// Draw the Apple AirPods charging case opening stage with rising 3D earbuds and LED glow.
/// `t` ranges from 0.0 (closed) to 1.0 (fully open with earbuds floating gently).
pub fn draw_airpods_stage(
    d2d: &D2dResources,
    theme: &ThemeTokens,
    cx: f32,
    top: f32,
    t: f32,
    is_live: bool,
    low_batt: bool,
) {
    let t = clamp01(t);
    const BODY_W: f32 = 106.0;
    const BODY_H: f32 = 74.0;
    const LID_H: f32 = 44.0;
    const BODY_R: f32 = 24.0;

    let body_top = top + 42.0;
    let body = rect_f(cx - BODY_W * 0.5, body_top, cx + BODY_W * 0.5, body_top + BODY_H);

    let lid_t = (t / 0.48).min(1.0);
    let open_ease = ease_out_back(lid_t, 1.02);
    let theta = open_ease * 98.0_f32.to_radians();
    let open_k = if lid_t > 0.001 { theta.sin().max(0.0) } else { 0.0 };
    let rise_t = ((t - 0.20) / 0.52).max(0.0);

    // 1. Soft ambient floor shadow beneath case
    if !theme.high_contrast {
        for (rx_add, ry, a) in [(18.0_f32, 9.5_f32, 0.06_f32), (8.0, 6.5, 0.09), (0.0, 4.0, 0.13)] {
            d2d.fill_ellipse(
                cx,
                body.bottom + 5.0,
                BODY_W * 0.46 + rx_add,
                ry,
                with_alpha(theme.shadow, if theme.is_dark { a * 2.2 } else { a }),
            );
        }
    }

    // 2. Back lid (when open past 10 degrees, rendered behind earbuds)
    if lid_t > 0.05 {
        let proj = (LID_H * open_k * 0.96).max(8.0);
        let lw = BODY_W * lerp(1.0, 0.96, open_k);
        let lid_rc = rect_f(cx - lw * 0.5, body.top - proj + 2.0, cx + lw * 0.5, body.top + 8.0);
        let lid_r = (BODY_R * 0.90).min(proj * 0.55);
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: theme.hw_top },
            D2D1_GRADIENT_STOP { position: 0.65, color: theme.hw_mid },
            D2D1_GRADIENT_STOP { position: 1.0, color: theme.hw_bot },
        ];
        d2d.fill_linear_grad_round_rect(
            lid_rc,
            lid_r,
            pt(lid_rc.left, lid_rc.top),
            pt(lid_rc.left, lid_rc.bottom),
            &stops,
        );
        // Inner lid recess + twin acoustic earbud cradle wells for crisp pearl contrast
        if open_k > 0.18 {
            let inner = rect_f(lid_rc.left + 7.0, lid_rc.top + 5.0, lid_rc.right - 7.0, lid_rc.bottom - 1.0);
            let inner_stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.hw_cavity_dark, 0.68 * open_k) },
                D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.hw_cavity_mid, 0.42 * open_k) },
            ];
            d2d.fill_linear_grad_round_rect(
                inner,
                (lid_r - 5.0).max(6.0),
                pt(inner.left, inner.top),
                pt(inner.left, inner.bottom),
                &inner_stops,
            );
            for dx in [-22.0_f32, 22.0_f32] {
                d2d.fill_ellipse(
                    cx + dx,
                    lid_rc.top + proj * 0.50,
                    15.5,
                    13.5 * open_k,
                    with_alpha(theme.hw_cavity_dark, 0.46 * open_k),
                );
            }
        }
        d2d.stroke_round_rect(lid_rc, lid_r, theme.hw_rim, 0.9);
    }

    // 3. Soft open-case inner cavity lip behind rising earbuds
    if open_k > 0.05 {
        let cavity = rect_f(body.left + 7.0, body.top - 5.0, body.right - 7.0, body.top + 16.0);
        let cstops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.hw_cavity_dark, 0.85 * open_k) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.hw_cavity_mid, 0.45 * open_k) },
        ];
        d2d.fill_linear_grad_round_rect(
            cavity,
            10.0,
            pt(cavity.left, cavity.top),
            pt(cavity.left, cavity.bottom),
            &cstops,
        );
    }

    // 4. Rising earbuds clipped cleanly above the case front lip
    unsafe {
        d2d.rt.PushAxisAlignedClip(
            &rect_f(0.0, 0.0, 2000.0, body.top + 10.0),
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }
    for (dx, mirror, rot, delay) in [(-21.5_f32, -1.0_f32, -6.0_f32, 0.0_f32), (21.5, 1.0, 6.0, 0.08)] {
        let bt = clamp01((rise_t - delay) / (1.0 - delay));
        if bt <= 0.001 {
            continue;
        }
        let e = ease_out_back(bt, 1.10);
        let y = body.top + 26.0 - 28.0 * e;
        let alpha = clamp01(bt * 2.5);
        draw_earbud_3d(
            d2d,
            theme,
            cx + dx,
            y,
            1.06,
            mirror,
            rot * lerp(0.3, 1.0, ease_out_cubic(bt)),
            alpha,
        );
    }
    unsafe {
        d2d.rt.PopAxisAlignedClip();
    }

    // 5. Case front body (smooth rounded pebble gradient)
    let body_stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: theme.hw_top },
        D2D1_GRADIENT_STOP { position: 0.55, color: theme.hw_mid },
        D2D1_GRADIENT_STOP { position: 1.0, color: theme.hw_bot },
    ];
    d2d.fill_linear_grad_round_rect(
        body,
        BODY_R,
        pt(body.left, body.top),
        pt(body.left, body.bottom),
        &body_stops,
    );

    // Subtle side shading for 3D pillow depth
    if !theme.high_contrast {
        let side_stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(theme.hw_shade, 0.22) },
            D2D1_GRADIENT_STOP { position: 0.22, color: rgba(255, 255, 255, 0.16) },
            D2D1_GRADIENT_STOP { position: 0.78, color: rgba(255, 255, 255, 0.06) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(theme.hw_shade, 0.22) },
        ];
        d2d.fill_linear_grad_round_rect(
            body,
            BODY_R,
            pt(body.left, body.top),
            pt(body.right, body.top),
            &side_stops,
        );
        // Top-front lip bevel highlight
        d2d.draw_line(
            body.left + 18.0,
            body.top + 1.2,
            body.right - 18.0,
            body.top + 1.2,
            rgba(255, 255, 255, 0.85),
            1.4,
        );
    }

    // Subtle thumb-notch groove on front lip
    let notch = rect_f(cx - 17.0, body.top - 0.5, cx + 17.0, body.top + 4.5);
    d2d.fill_round_rect(notch, 2.5, with_alpha(theme.hw_shade, 0.35));

    // Metallic rim outline
    d2d.stroke_round_rect(body, BODY_R, theme.hw_rim, 1.0);

    // Front status LED with soft halo
    let led_col = if !is_live {
        theme.status_offline
    } else if low_batt {
        theme.batt_amber
    } else {
        theme.batt_green
    };
    let led_y = body.top + 26.0;
    let led_a = if lid_t > 0.1 { clamp01((lid_t - 0.1) * 2.0) } else { 0.65 };
    if !theme.high_contrast {
        let gstops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: with_alpha(led_col, 0.42 * led_a) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(led_col, 0.0) },
        ];
        d2d.fill_radial_grad_ellipse(cx, led_y, 11.0, 11.0, &gstops);
    }
    d2d.fill_ellipse(cx, led_y, 2.8, 2.8, with_alpha(led_col, led_a));
    d2d.fill_ellipse(cx - 0.7, led_y - 0.7, 0.9, 0.9, rgba(255, 255, 255, 0.75 * led_a));

    // 6. Front lid cap while still mostly closed (0..0.32)
    if lid_t < 0.25 {
        let closed_k = 1.0 - lid_t / 0.25;
        let ch = (LID_H * closed_k).max(4.0);
        let cap_rc = rect_f(body.left, body.top - ch + 2.0, body.right, body.top + 2.0);
        d2d.fill_linear_grad_round_rect(
            cap_rc,
            BODY_R.min(ch * 0.65),
            pt(cap_rc.left, cap_rc.top),
            pt(cap_rc.left, cap_rc.bottom),
            &body_stops,
        );
        d2d.stroke_round_rect(cap_rc, BODY_R.min(ch * 0.65), theme.hw_rim, 1.0);
    }
}

/// Compact 44x44 emblem for the main control center header.
pub fn draw_header_emblem(d2d: &D2dResources, theme: &ThemeTokens, rc: D2D_RECT_F, hovered: bool) {
    let cx = (rc.left + rc.right) * 0.5;
    let cy = (rc.top + rc.bottom) * 0.5;
    let r = 13.0;
    let bg = if hovered { theme.tray_hover } else { theme.tray_bg };
    d2d.fill_round_rect(rc, r, bg);
    d2d.stroke_round_rect(
        rc,
        r,
        if hovered { with_alpha(theme.apple_blue, 0.55) } else { theme.tray_border },
        1.0,
    );
    draw_earbud_3d(d2d, theme, cx - 8.5, cy + 1.5, 0.52, -1.0, -5.0, 1.0);
    draw_earbud_3d(d2d, theme, cx + 8.5, cy + 1.5, 0.52, 1.0, 5.0, 1.0);
}

/// Mini crisp silhouettes drawn inside each iOS battery ring.
/// `kind`: 0 = Left bud, 1 = Charging case, 2 = Right bud.
pub fn draw_mini_battery_device(
    d2d: &D2dResources,
    theme: &ThemeTokens,
    kind: usize,
    cx: f32,
    cy: f32,
    alpha: f32,
) {
    let ink = with_alpha(theme.ink_primary, 0.88 * alpha);
    match kind {
        0 => {
            // Left earbud silhouette (bulb facing right, stem on left)
            d2d.fill_ellipse(cx + 1.5, cy - 3.6, 4.4, 3.6, ink);
            d2d.fill_round_rect(rect_f(cx - 4.4, cy - 2.0, cx - 0.8, cy + 7.4), 1.8, ink);
            d2d.fill_ellipse(
                cx + 3.7,
                cy - 3.6,
                1.0,
                1.6,
                with_alpha(if theme.is_dark { rgba(25, 28, 34, 1.0) } else { rgba(255, 255, 255, 1.0) }, 0.65 * alpha),
            );
        }
        2 => {
            // Right earbud silhouette (bulb facing left, stem on right)
            d2d.fill_ellipse(cx - 1.5, cy - 3.6, 4.4, 3.6, ink);
            d2d.fill_round_rect(rect_f(cx + 0.8, cy - 2.0, cx + 4.4, cy + 7.4), 1.8, ink);
            d2d.fill_ellipse(
                cx - 3.7,
                cy - 3.6,
                1.0,
                1.6,
                with_alpha(if theme.is_dark { rgba(25, 28, 34, 1.0) } else { rgba(255, 255, 255, 1.0) }, 0.65 * alpha),
            );
        }
        _ => {
            // Charging case silhouette with hinge seam and tiny LED dot
            let c = rect_f(cx - 8.5, cy - 6.5, cx + 8.5, cy + 6.5);
            d2d.stroke_round_rect(c, 4.4, ink, 1.6);
            d2d.draw_line(c.left + 1.0, cy - 1.5, c.right - 1.0, cy - 1.5, ink, 1.1);
            d2d.fill_ellipse(cx, cy + 2.0, 1.15, 1.15, with_alpha(theme.batt_green, alpha));
        }
    }
}

/// Draw SF-Symbols style crisp vector icons inside `box_rc` on an 18x18 virtual grid.
pub fn draw_glyph(
    d2d: &D2dResources,
    kind: &str,
    box_rc: D2D_RECT_F,
    color: D2D1_COLOR_F,
    weight: f32,
) {
    let bw = box_rc.right - box_rc.left;
    let bh = box_rc.bottom - box_rc.top;
    let s = bw.min(bh);
    if s <= 0.5 {
        return;
    }
    let u = s / 18.0;
    let ox = box_rc.left + (bw - s) * 0.5;
    let oy = box_rc.top + (bh - s) * 0.5;
    let p = |x: f32, y: f32| pt(ox + x * u, oy + y * u);
    let sw = (weight * u).max(1.0);

    match kind {
        "vol" | "vol_low" | "mute" => {
            let body = [
                p(2.6, 7.2),
                p(5.8, 7.2),
                p(9.3, 4.1),
                p(9.3, 13.9),
                p(5.8, 10.8),
                p(2.6, 10.8),
            ];
            d2d.fill_polygon(&body, color);
            if kind == "vol" {
                d2d.draw_arc(ox + 10.1 * u, oy + 9.0 * u, 2.7 * u, 2.7 * u, -0.85, 0.85, color, sw);
                d2d.draw_arc(ox + 10.1 * u, oy + 9.0 * u, 4.8 * u, 4.8 * u, -0.85, 0.85, color, sw);
            } else if kind == "vol_low" {
                d2d.draw_arc(ox + 10.1 * u, oy + 9.0 * u, 2.8 * u, 2.8 * u, -0.85, 0.85, color, sw);
            } else {
                d2d.draw_line(ox + 11.7 * u, oy + 6.9 * u, ox + 15.6 * u, oy + 11.1 * u, color, sw);
                d2d.draw_line(ox + 15.6 * u, oy + 6.9 * u, ox + 11.7 * u, oy + 11.1 * u, color, sw);
            }
        }
        "anc" => {
            d2d.stroke_shield(ox, oy, u, color, sw);
            d2d.fill_ellipse(ox + 9.0 * u, oy + 9.0 * u, 2.1 * u, 2.1 * u, color);
        }
        "transparency" => {
            d2d.fill_ellipse(ox + 9.0 * u, oy + 9.0 * u, 2.0 * u, 2.0 * u, color);
            d2d.draw_arc(ox + 9.0 * u, oy + 9.0 * u, 4.2 * u, 4.2 * u, -0.82, 0.82, color, sw);
            d2d.draw_arc(ox + 9.0 * u, oy + 9.0 * u, 6.4 * u, 6.4 * u, -0.78, 0.78, color, sw);
            d2d.draw_arc(ox + 9.0 * u, oy + 9.0 * u, 4.2 * u, 4.2 * u, 2.32, 3.96, color, sw);
        }
        "anc_off" => {
            d2d.stroke_ellipse(ox + 9.0 * u, oy + 9.0 * u, 5.5 * u, 5.5 * u, color, sw);
            d2d.draw_line(ox + 6.0 * u, oy + 9.0 * u, ox + 12.0 * u, oy + 9.0 * u, color, sw);
        }
        "bolt" => {
            let pts = [
                p(10.5, 2.2),
                p(4.4, 10.3),
                p(8.2, 10.3),
                p(7.3, 15.8),
                p(13.6, 7.5),
                p(9.7, 7.5),
            ];
            d2d.fill_polygon(&pts, color);
        }
        "chev_right" => {
            d2d.draw_line(ox + 6.8 * u, oy + 4.4 * u, ox + 11.4 * u, oy + 9.0 * u, color, sw);
            d2d.draw_line(ox + 11.4 * u, oy + 9.0 * u, ox + 6.8 * u, oy + 13.6 * u, color, sw);
        }
        "chev_left" => {
            d2d.draw_line(ox + 11.2 * u, oy + 4.4 * u, ox + 6.6 * u, oy + 9.0 * u, color, sw);
            d2d.draw_line(ox + 6.6 * u, oy + 9.0 * u, ox + 11.2 * u, oy + 13.6 * u, color, sw);
        }
        "check" => {
            d2d.draw_line(ox + 3.8 * u, oy + 9.4 * u, ox + 7.4 * u, oy + 12.9 * u, color, sw);
            d2d.draw_line(ox + 7.4 * u, oy + 12.9 * u, ox + 14.3 * u, oy + 5.3 * u, color, sw);
        }
        "gamepad" => {
            d2d.stroke_round_rect(
                rect_f(ox + 2.4 * u, oy + 5.2 * u, ox + 15.6 * u, oy + 12.8 * u),
                3.6 * u,
                color,
                sw,
            );
            d2d.draw_line(ox + 5.2 * u, oy + 9.0 * u, ox + 7.6 * u, oy + 9.0 * u, color, sw);
            d2d.draw_line(ox + 6.4 * u, oy + 7.8 * u, ox + 6.4 * u, oy + 10.2 * u, color, sw);
            d2d.fill_ellipse(ox + 11.3 * u, oy + 8.2 * u, 1.0 * u, 1.0 * u, color);
            d2d.fill_ellipse(ox + 13.0 * u, oy + 9.8 * u, 1.0 * u, 1.0 * u, color);
        }
        "link" => {
            d2d.stroke_round_rect(
                rect_f(ox + 2.4 * u, oy + 6.0 * u, ox + 9.6 * u, oy + 12.0 * u),
                3.0 * u,
                color,
                sw,
            );
            d2d.stroke_round_rect(
                rect_f(ox + 8.4 * u, oy + 6.0 * u, ox + 15.6 * u, oy + 12.0 * u),
                3.0 * u,
                color,
                sw,
            );
        }
        "moon" => {
            d2d.stroke_moon(ox, oy, u, color, sw);
        }
        "sliders" => {
            d2d.draw_line(ox + 3.0 * u, oy + 6.2 * u, ox + 15.0 * u, oy + 6.2 * u, color, sw);
            d2d.draw_line(ox + 3.0 * u, oy + 11.8 * u, ox + 15.0 * u, oy + 11.8 * u, color, sw);
            d2d.fill_ellipse(ox + 6.5 * u, oy + 6.2 * u, 2.0 * u, 2.0 * u, color);
            d2d.fill_ellipse(ox + 11.5 * u, oy + 11.8 * u, 2.0 * u, 2.0 * u, color);
        }
        _ => {}
    }
}
