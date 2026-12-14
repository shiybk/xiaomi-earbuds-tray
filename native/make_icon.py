"""Generate native/app.ico using Python stdlib only (PNG-compressed multi-size ICO)."""
import math
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "app.ico")


def _clamp01(v):
    return 0.0 if v < 0.0 else (1.0 if v > 1.0 else v)


def _sd_round_rect(px, py, cx, cy, hw, hh, r):
    dx = abs(px - cx) - (hw - r)
    dy = abs(py - cy) - (hh - r)
    ox = max(dx, 0.0)
    oy = max(dy, 0.0)
    return math.hypot(ox, oy) + min(max(dx, dy), 0.0) - r


def _sd_arc_band(px, py, cx, cy, radius, half_thick):
    # Upper semicircle (y <= cy)
    if py <= cy:
        d = abs(math.hypot(px - cx, py - cy) - radius) - half_thick
    else:
        dl = math.hypot(px - (cx - radius), py - cy) - half_thick
        dr = math.hypot(px - (cx + radius), py - cy) - half_thick
        d = min(dl, dr)
    return d


def _render_icon(size):
    # Reference coordinate system: 32x32
    s = size / 32.0
    aa = 1.0 / max(1.0, s) * 0.85
    raw = bytearray()
    for y in range(size):
        raw.append(0)  # PNG filter type 0
        py = (y + 0.5) / s
        for x in range(size):
            px = (x + 0.5) / s
            # Background rounded square (#151b26)
            d_bg = _sd_round_rect(px, py, 16.0, 16.0, 15.5, 15.5, 9.0)
            a_bg = _clamp01(0.5 - d_bg / aa)

            # White headphone glyph
            d_arc = _sd_arc_band(px, py, 16.0, 15.0, 7.5, 1.05)
            d_left = _sd_round_rect(px, py, 9.1, 18.6, 2.1, 3.6, 2.1)
            d_right = _sd_round_rect(px, py, 22.9, 18.6, 2.1, 3.6, 2.1)
            d_fg = min(d_arc, d_left, d_right)
            a_fg = _clamp01(0.5 - d_fg / aa)

            # Composite white over #151b26
            bg_r, bg_g, bg_b = 0x15, 0x1B, 0x26
            r = int(round(bg_r * (1.0 - a_fg) + 255.0 * a_fg))
            g = int(round(bg_g * (1.0 - a_fg) + 255.0 * a_fg))
            b = int(round(bg_b * (1.0 - a_fg) + 255.0 * a_fg))
            a = int(round(255.0 * a_bg))
            raw.extend((r, g, b, a))

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def main():
    sizes = [16, 24, 32, 48, 64, 128, 256]
    pngs = [(s, _render_icon(s)) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries = bytearray()
    body = bytearray()
    for sz, data in pngs:
        w = 0 if sz >= 256 else sz
        entries.extend(struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(data), offset))
        body.extend(data)
        offset += len(data)
    with open(OUT, "wb") as f:
        f.write(header + entries + body)
    print("generated", OUT, os.path.getsize(OUT), "bytes")


if __name__ == "__main__":
    main()
