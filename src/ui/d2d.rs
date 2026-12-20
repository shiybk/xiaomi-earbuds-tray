use windows::core::{PCWSTR, PWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;

use crate::common::to_wide_null;

#[inline]
pub fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

#[inline]
pub fn rect_f(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

#[inline]
pub fn inflate_rect(r: D2D_RECT_F, d: f32) -> D2D_RECT_F {
    rect_f(r.left - d, r.top - d, r.right + d, r.bottom + d)
}

#[inline]
pub fn pt_in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

#[inline]
pub fn rounded(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    }
}

pub fn mat_identity() -> Matrix3x2 {
    Matrix3x2::identity()
}

pub fn mat_translation(tx: f32, ty: f32) -> Matrix3x2 {
    Matrix3x2::translation(tx, ty)
}

pub fn mat_scale_at(sx: f32, sy: f32, cx: f32, cy: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: sx,
        M12: 0.0,
        M21: 0.0,
        M22: sy,
        M31: cx - cx * sx,
        M32: cy - cy * sy,
    }
}

pub fn mat_rotation_at(deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    let rad = deg.to_radians();
    let (s, c) = rad.sin_cos();
    Matrix3x2 {
        M11: c,
        M12: s,
        M21: -s,
        M22: c,
        M31: cx - cx * c + cy * s,
        M32: cy - cx * s - cy * c,
    }
}

pub fn mat_mul(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

pub struct D2dResources {
    pub d2d_fac: ID2D1Factory,
    pub dw_fac: IDWriteFactory,
    pub rt: ID2D1DCRenderTarget,
    pub brush: ID2D1SolidColorBrush,
    pub round_cap: ID2D1StrokeStyle,
    pub typo_tabular: Option<IDWriteTypography>,

    pub tf_prox_title: IDWriteTextFormat,
    pub tf_title: IDWriteTextFormat,
    pub tf_section: IDWriteTextFormat,
    pub tf_body: IDWriteTextFormat,
    pub tf_body_b: IDWriteTextFormat,
    pub tf_sub: IDWriteTextFormat,
    pub tf_sub_center: IDWriteTextFormat,
    pub tf_batt: IDWriteTextFormat,
    pub tf_micro: IDWriteTextFormat,
    pub tf_micro_lead: IDWriteTextFormat,
}

impl D2dResources {
    pub fn new() -> Option<Self> {
        let d2d_fac: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
        let dw_fac: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok()?;

        let sp = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        let round_cap = unsafe { d2d_fac.CreateStrokeStyle(&sp, None) }.ok()?;

        let typo_tabular = unsafe { dw_fac.CreateTypography() }.ok().inspect(|t| {
            let feat = DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            };
            unsafe {
                let _ = t.AddFontFeature(feat);
            }
        });

        let make_tf = |sz: f32,
                       weight: DWRITE_FONT_WEIGHT,
                       align: DWRITE_TEXT_ALIGNMENT,
                       ellipsis: bool|
         -> Option<IDWriteTextFormat> {
            let font = to_wide_null("Microsoft YaHei UI");
            let locale = to_wide_null("zh-CN");
            let tf = unsafe {
                dw_fac.CreateTextFormat(
                    PCWSTR(font.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    sz,
                    PCWSTR(locale.as_ptr()),
                )
            }
            .ok()?;
            unsafe {
                let _ = tf.SetTextAlignment(align);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if ellipsis {
                    if let Ok(trim) = dw_fac.CreateEllipsisTrimmingSign(&tf) {
                        let opts = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        };
                        let _ = tf.SetTrimming(&opts, &trim);
                    }
                }
            }
            Some(tf)
        };

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = unsafe { d2d_fac.CreateDCRenderTarget(&props) }.ok()?;
        unsafe {
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        let brush = unsafe {
            rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.1,
                    g: 0.1,
                    b: 0.1,
                    a: 1.0,
                },
                None,
            )
        }
        .ok()?;

        let tf_prox_title = make_tf(16.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
        let tf_title = make_tf(14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
        let tf_section = make_tf(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?;
        let tf_body = make_tf(12.5, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
        let tf_body_b = make_tf(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
        let tf_sub = make_tf(11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
        let tf_sub_center = make_tf(11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, false)?;
        let tf_batt = make_tf(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, false)?;
        let tf_micro = make_tf(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, false)?;
        let tf_micro_lead = make_tf(10.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, false)?;

        Some(Self {
            d2d_fac,
            dw_fac,
            rt,
            brush,
            round_cap,
            typo_tabular,
            tf_prox_title,
            tf_title,
            tf_section,
            tf_body,
            tf_body_b,
            tf_sub,
            tf_sub_center,
            tf_batt,
            tf_micro,
            tf_micro_lead,
        })
    }

    pub fn bind_and_begin(&self, hdc: HDC, pw: i32, ph: i32, dpi: f32) -> bool {
        let rc = RECT {
            left: 0,
            top: 0,
            right: pw,
            bottom: ph,
        };
        unsafe {
            self.rt.SetDpi(dpi, dpi);
            if self.rt.BindDC(hdc, &rc).is_err() {
                return false;
            }
            self.rt.BeginDraw();
        }
        true
    }

    pub fn end_draw(&self) -> Result<(), windows::core::Error> {
        unsafe { self.rt.EndDraw(None, None) }
    }

    pub fn clear_transparent(&self) {
        unsafe {
            self.rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn create_bgra_bitmap(&self, w: u32, h: u32, pixels: &[u8]) -> Option<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            self.rt
                .CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(pixels.as_ptr().cast()),
                    w * 4,
                    &props,
                )
                .ok()
        }
    }

    pub fn draw_bitmap(&self, bmp: &ID2D1Bitmap, dst: D2D_RECT_F, src: Option<D2D_RECT_F>) {
        unsafe {
            self.rt.DrawBitmap(
                bmp,
                Some(&dst),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                src.as_ref().map(|r| r as *const _),
            );
        }
    }

    pub fn fill_rect(&self, r: D2D_RECT_F, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt.FillRectangle(&r, &self.brush);
        }
    }

    pub fn fill_round_rect(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt.FillRoundedRectangle(&rounded(r, radius), &self.brush);
        }
    }

    pub fn stroke_round_rect(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt
                .DrawRoundedRectangle(&rounded(r, radius), &self.brush, width, None);
        }
    }

    pub fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: rx,
                    radiusY: ry,
                },
                &self.brush,
            );
        }
    }

    pub fn stroke_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: rx,
                    radiusY: ry,
                },
                &self.brush,
                width,
                None,
            );
        }
    }

    pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, color: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt
                .DrawLine(pt(x0, y0), pt(x1, y1), &self.brush, width, Some(&self.round_cap));
        }
    }

    pub fn fill_linear_grad_rect(
        &self,
        r: D2D_RECT_F,
        p0: D2D_POINT_2F,
        p1: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(gsc) = self
                .rt
                .CreateGradientStopCollection(stops, Default::default(), Default::default())
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: p0,
                endPoint: p1,
            };
            if let Ok(br) = self.rt.CreateLinearGradientBrush(&props, None, &gsc) {
                self.rt.FillRectangle(&r, &br);
            }
        }
    }

    pub fn fill_linear_grad_round_rect(
        &self,
        r: D2D_RECT_F,
        radius: f32,
        p0: D2D_POINT_2F,
        p1: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(gsc) = self
                .rt
                .CreateGradientStopCollection(stops, Default::default(), Default::default())
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: p0,
                endPoint: p1,
            };
            if let Ok(br) = self.rt.CreateLinearGradientBrush(&props, None, &gsc) {
                self.rt.FillRoundedRectangle(&rounded(r, radius), &br);
            }
        }
    }

    pub fn fill_linear_grad_ellipse(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        p0: D2D_POINT_2F,
        p1: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(gsc) = self
                .rt
                .CreateGradientStopCollection(stops, Default::default(), Default::default())
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: p0,
                endPoint: p1,
            };
            if let Ok(br) = self.rt.CreateLinearGradientBrush(&props, None, &gsc) {
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(cx, cy),
                        radiusX: rx,
                        radiusY: ry,
                    },
                    &br,
                );
            }
        }
    }

    pub fn fill_radial_grad_rect(
        &self,
        r: D2D_RECT_F,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(gsc) = self
                .rt
                .CreateGradientStopCollection(stops, Default::default(), Default::default())
            else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(br) = self.rt.CreateRadialGradientBrush(&props, None, &gsc) {
                self.rt.FillRectangle(&r, &br);
            }
        }
    }

    pub fn fill_radial_grad_ellipse(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(gsc) = self
                .rt
                .CreateGradientStopCollection(stops, Default::default(), Default::default())
            else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(br) = self.rt.CreateRadialGradientBrush(&props, None, &gsc) {
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(cx, cy),
                        radiusX: rx,
                        radiusY: ry,
                    },
                    &br,
                );
            }
        }
    }

    pub fn draw_arc(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        a0_rad: f32,
        a1_rad: f32,
        color: D2D1_COLOR_F,
        stroke_w: f32,
    ) {
        let sweep = a1_rad - a0_rad;
        if sweep.abs() < 0.001 {
            return;
        }
        // If nearly full circle, draw ellipse directly to avoid degenerate arc endpoints
        if sweep.abs() >= std::f32::consts::TAU - 0.01 {
            self.stroke_ellipse(cx, cy, rx, ry, color, stroke_w);
            return;
        }
        let p0 = pt(cx + rx * a0_rad.cos(), cy + ry * a0_rad.sin());
        let p1 = pt(cx + rx * a1_rad.cos(), cy + ry * a1_rad.sin());
        let dir = if sweep >= 0.0 {
            D2D1_SWEEP_DIRECTION_CLOCKWISE
        } else {
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
        };
        let arc_sz = if sweep.abs() > std::f32::consts::PI {
            D2D1_ARC_SIZE_LARGE
        } else {
            D2D1_ARC_SIZE_SMALL
        };
        unsafe {
            let Ok(geo) = self.d2d_fac.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F {
                    width: rx,
                    height: ry,
                },
                rotationAngle: 0.0,
                sweepDirection: dir,
                arcSize: arc_sz,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            self.brush.SetColor(&color);
            self.rt
                .DrawGeometry(&geo, &self.brush, stroke_w, Some(&self.round_cap));
        }
    }

    pub fn fill_polygon(&self, pts: &[D2D_POINT_2F], color: D2D1_COLOR_F) {
        if pts.len() < 3 {
            return;
        }
        unsafe {
            let Ok(geo) = self.d2d_fac.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
            for p in &pts[1..] {
                sink.AddLine(*p);
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.brush.SetColor(&color);
            self.rt.FillGeometry(&geo, &self.brush, None);
        }
    }

    pub fn stroke_shield(&self, ox: f32, oy: f32, u: f32, color: D2D1_COLOR_F, sw: f32) {
        let p = |x: f32, y: f32| pt(ox + x * u, oy + y * u);
        unsafe {
            let Ok(geo) = self.d2d_fac.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            sink.BeginFigure(p(9.0, 2.6), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(p(14.3, 4.7));
            sink.AddLine(p(14.3, 9.1));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: p(14.3, 12.5),
                point2: p(11.7, 14.6),
                point3: p(9.0, 15.5),
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: p(6.3, 14.6),
                point2: p(3.7, 12.5),
                point3: p(3.7, 9.1),
            });
            sink.AddLine(p(3.7, 4.7));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.brush.SetColor(&color);
            self.rt
                .DrawGeometry(&geo, &self.brush, sw, Some(&self.round_cap));
        }
    }

    pub fn stroke_moon(&self, ox: f32, oy: f32, u: f32, color: D2D1_COLOR_F, sw: f32) {
        let p = |x: f32, y: f32| pt(ox + x * u, oy + y * u);
        unsafe {
            let Ok(geo) = self.d2d_fac.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            sink.BeginFigure(p(11.6, 3.4), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p(14.7, 12.2),
                size: D2D_SIZE_F {
                    width: 5.8 * u,
                    height: 5.8 * u,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_LARGE,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p(11.6, 3.4),
                size: D2D_SIZE_F {
                    width: 4.4 * u,
                    height: 4.4 * u,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.brush.SetColor(&color);
            self.rt
                .DrawGeometry(&geo, &self.brush, sw, Some(&self.round_cap));
        }
    }

    pub fn draw_text(&self, text: &str, tf: &IDWriteTextFormat, rc: D2D_RECT_F, color: D2D1_COLOR_F) {
        if text.is_empty() {
            return;
        }
        let w: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.brush.SetColor(&color);
            self.rt.DrawText(
                &w,
                tf,
                &rc,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );
        }
    }

    pub fn draw_text_tabular(
        &self,
        text: &str,
        tf: &IDWriteTextFormat,
        rc: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        if text.is_empty() {
            return;
        }
        let w: Vec<u16> = text.encode_utf16().collect();
        let rw = (rc.right - rc.left).max(1.0);
        let rh = (rc.bottom - rc.top).max(1.0);
        unsafe {
            self.brush.SetColor(&color);
            if let Ok(layout) = self.dw_fac.CreateTextLayout(&w, tf, rw, rh) {
                if let Some(ref typo) = self.typo_tabular {
                    let _ = layout.SetTypography(
                        typo,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: w.len() as u32,
                        },
                    );
                }
                self.rt.DrawTextLayout(
                    pt(rc.left, rc.top),
                    &layout,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            } else {
                self.rt.DrawText(
                    &w,
                    tf,
                    &rc,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
            }
        }
    }

    pub fn with_rounded_clip<F: FnOnce()>(&self, r: D2D_RECT_F, radius: f32, opacity: f32, f: F) {
        let Ok(geo) = (unsafe { self.d2d_fac.CreateRoundedRectangleGeometry(&rounded(r, radius)) })
        else {
            f();
            return;
        };
        let Ok(layer) = (unsafe { self.rt.CreateLayer(None) }) else {
            f();
            return;
        };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: r,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mat_identity(),
            opacity,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe {
            self.rt.PushLayer(&params, &layer);
        }
        f();
        unsafe {
            self.rt.PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
    }

    pub fn with_opacity_layer<F: FnOnce()>(&self, bounds: D2D_RECT_F, opacity: f32, f: F) {
        if opacity >= 0.995 {
            f();
            return;
        }
        if opacity <= 0.005 {
            return;
        }
        let Ok(layer) = (unsafe { self.rt.CreateLayer(None) }) else {
            f();
            return;
        };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: bounds,
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mat_identity(),
            opacity,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe {
            self.rt.PushLayer(&params, &layer);
        }
        f();
        unsafe {
            self.rt.PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
    }

    pub fn with_transform<F: FnOnce()>(&self, transform: Matrix3x2, f: F) {
        let mut prev = mat_identity();
        unsafe {
            self.rt.GetTransform(&mut prev);
            self.rt.SetTransform(&mat_mul(transform, prev));
        }
        f();
        unsafe {
            self.rt.SetTransform(&prev);
        }
    }

    #[allow(dead_code)]
    pub fn unused_pwstr_check(_p: PWSTR) {}
}
