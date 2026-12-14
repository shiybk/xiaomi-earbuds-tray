#pragma once

#include "ui_theme.h"

#include <d2d1_1.h>

namespace hs {

void DrawGlyph(ID2D1RenderTarget* rt, ID2D1Factory* fac, ID2D1StrokeStyle* round_cap,
               ID2D1SolidColorBrush* br, const char* kind,
               const D2D1_RECT_F& box, const D2D1_COLOR_F& col, float weight = 1.6f);

void DrawLidStage(ID2D1RenderTarget* rt, ID2D1SolidColorBrush* br,
                  const ThemeTokens& theme, float cx, float top, float t);

}  // namespace hs
