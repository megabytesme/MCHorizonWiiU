#!/usr/bin/env python3
"""Generate original, Night-themed, version-agnostic Horizon Wii U boot assets.

Color palette matches `wiiu/pregame/themes/night/theme.rs` directly so the
CafeOS boot splash transitions seamlessly into Horizon Night:
  - PAGE   : #0E0B26 (14, 11, 38)
  - PLATE  : #15112E (21, 17, 46)
  - RAISED : #231C4A (35, 28, 74)
  - ACCENT : #7656FA (118, 86, 250)
  - FOCUS  : #A08CFF (160, 140, 255)
  - INK    : #F4F2FF (244, 242, 255)
  - MUTED  : #A59FC6 (165, 159, 198)

Uses pure Python standard library (zero external dependencies) to emit:
  - wiiu/assets/boot/iconTex.png    (128x128 RGBA)
  - wiiu/assets/boot/bootTvTex.png  (1280x720 RGBA)
  - wiiu/assets/boot/bootDrcTex.png (854x480 RGBA)

No copyrighted Mojang textures, no hardcoded version numbers, and no boot audio.
"""
from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "wiiu" / "assets" / "boot"

# Exact Horizon Night palette from wiiu/pregame/themes/night/theme.rs
PAGE = (0x0E, 0x0B, 0x26)
PLATE = (0x15, 0x11, 0x2E)
RAISED = (0x23, 0x1C, 0x4A)
ACCENT = (0x76, 0x56, 0xFA)
FOCUS = (0xA0, 0x8C, 0xFF)
INK = (0xF4, 0xF2, 0xFF)
SOFT = (0xCF, 0xC9, 0xEA)
MUTED = (0xA5, 0x9F, 0xC6)

FONT_5X7: dict[str, tuple[int, ...]] = {
    " ": (0, 0, 0, 0, 0, 0, 0),
    "A": (0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001),
    "B": (0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110),
    "C": (0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110),
    "D": (0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110),
    "E": (0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111),
    "F": (0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000),
    "G": (0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110),
    "H": (0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001),
    "I": (0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111),
    "L": (0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111),
    "M": (0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001),
    "N": (0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001),
    "O": (0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110),
    "R": (0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001),
    "S": (0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110),
    "T": (0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100),
    "U": (0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110),
    "V": (0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100),
    "W": (0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001),
    "Z": (0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111),
}


class Canvas:
    def __init__(self, w: int, h: int) -> None:
        self.w = w
        self.h = h
        self.buf = bytearray(w * h * 4)

    def fill_vertical_gradient(self, stops: list[tuple[float, tuple[int, int, int]]]) -> None:
        w, h, buf = self.w, self.h, self.buf
        for y in range(h):
            t = y / max(h - 1, 1)
            c0 = stops[0][1]
            c1 = stops[-1][1]
            u = 0.0
            for i in range(len(stops) - 1):
                t0, s0 = stops[i]
                t1, s1 = stops[i + 1]
                if t0 <= t <= t1:
                    c0, c1 = s0, s1
                    u = (t - t0) / max(t1 - t0, 1e-6)
                    break
            r = int(round(c0[0] + (c1[0] - c0[0]) * u))
            g = int(round(c0[1] + (c1[1] - c0[1]) * u))
            b = int(round(c0[2] + (c1[2] - c0[2]) * u))
            row = bytes((r, g, b, 255)) * w
            start = y * w * 4
            buf[start : start + w * 4] = row

    def blend_pixel(self, x: int, y: int, r: int, g: int, b: int, a: int) -> None:
        if x < 0 or y < 0 or x >= self.w or y >= self.h or a <= 0:
            return
        idx = (y * self.w + x) * 4
        if a >= 255:
            self.buf[idx] = r
            self.buf[idx + 1] = g
            self.buf[idx + 2] = b
            self.buf[idx + 3] = 255
            return
        inv = 255 - a
        self.buf[idx] = (r * a + self.buf[idx] * inv) // 255
        self.buf[idx + 1] = (g * a + self.buf[idx + 1] * inv) // 255
        self.buf[idx + 2] = (b * a + self.buf[idx + 2] * inv) // 255
        self.buf[idx + 3] = 255

    def fill_rect(self, x0: int, y0: int, x1: int, y1: int, color: tuple[int, int, int, int]) -> None:
        x0 = max(0, x0)
        y0 = max(0, y0)
        x1 = min(self.w, x1)
        y1 = min(self.h, y1)
        if x0 >= x1 or y0 >= y1:
            return
        r, g, b, a = color
        if a >= 255:
            row = bytes((r, g, b, 255)) * (x1 - x0)
            for y in range(y0, y1):
                start = (y * self.w + x0) * 4
                self.buf[start : start + len(row)] = row
        else:
            for y in range(y0, y1):
                for x in range(x0, x1):
                    self.blend_pixel(x, y, r, g, b, a)

    def stroke_rect(self, x0: int, y0: int, x1: int, y1: int, width: int, color: tuple[int, int, int, int]) -> None:
        self.fill_rect(x0, y0, x1, y0 + width, color)
        self.fill_rect(x0, y1 - width, x1, y1, color)
        self.fill_rect(x0, y0, x0 + width, y1, color)
        self.fill_rect(x1 - width, y0, x1, y1, color)

    def fill_circle(
        self, cx: int, cy: int, radius: int, color: tuple[int, int, int, int], upper_half_only: bool = False
    ) -> None:
        r2 = radius * radius
        y_end = cy if upper_half_only else cy + radius
        for y in range(cy - radius, y_end + 1):
            dy = y - cy
            dx_max = int(math.isqrt(max(0, r2 - dy * dy)))
            self.fill_rect(cx - dx_max, y, cx + dx_max + 1, y + 1, color)

    def stroke_circle(self, cx: int, cy: int, radius: int, width: int, color: tuple[int, int, int, int]) -> None:
        outer2 = (radius + width) * (radius + width)
        inner2 = max(0, radius - width) * max(0, radius - width)
        r, g, b, a = color
        for y in range(cy - radius - width, cy + radius + width + 1):
            dy = y - cy
            for x in range(cx - radius - width, cx + radius + width + 1):
                d2 = (x - cx) * (x - cx) + dy * dy
                if inner2 <= d2 <= outer2:
                    self.blend_pixel(x, y, r, g, b, a)

    def draw_text_centered(self, cy: int, text: str, scale: int, color: tuple[int, int, int, int], shadow: bool = True) -> None:
        text = text.upper()
        glyph_w = 5 * scale
        spacing = max(1, scale)
        total_w = len(text) * (glyph_w + spacing) - spacing
        x_start = (self.w - total_w) // 2
        if shadow:
            off = max(1, scale // 2)
            self._draw_text_at(x_start + off, cy + off, text, scale, (8, 6, 20, 200))
        self._draw_text_at(x_start, cy, text, scale, color)

    def _draw_text_at(self, x0: int, y0: int, text: str, scale: int, color: tuple[int, int, int, int]) -> None:
        step = 6 * scale
        for idx, ch in enumerate(text):
            rows = FONT_5X7.get(ch, FONT_5X7[" "])
            gx = x0 + idx * step
            for r_i, bits in enumerate(rows):
                for c_i in range(5):
                    if bits & (1 << (4 - c_i)):
                        self.fill_rect(
                            gx + c_i * scale,
                            y0 + r_i * scale,
                            gx + (c_i + 1) * scale,
                            y0 + (r_i + 1) * scale,
                            color,
                        )

    def save_png(self, path: Path) -> None:
        raw = bytearray()
        stride = self.w * 4
        for y in range(self.h):
            raw.append(0)
            start = y * stride
            raw.extend(self.buf[start : start + stride])

        def chunk(tag: bytes, data: bytes) -> bytes:
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

        ihdr = struct.pack(">IIBBBBB", self.w, self.h, 8, 6, 0, 0, 0)
        idat = zlib.compress(bytes(raw), level=9)
        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
        path.write_bytes(png)


def draw_night_emblem(c: Canvas, cx: int, cy: int, radius: int) -> None:
    """Clean geometric Horizon Night emblem matching theme.rs indigo/violet palette."""
    c.stroke_circle(cx, cy, radius + max(4, radius // 8), 2, (*ACCENT, 55))
    c.fill_circle(cx, cy, radius, (*PLATE, 245))
    c.stroke_circle(cx, cy, radius, max(1, radius // 22), (*FOCUS, 225))

    horizon_y = cy + int(radius * 0.12)
    # Soft violet moon/orb rising above the Night horizon
    orb_r = int(radius * 0.42)
    c.fill_circle(cx, horizon_y, orb_r, (*ACCENT, 255), upper_half_only=True)
    c.fill_circle(cx, horizon_y, int(orb_r * 0.66), (*FOCUS, 255), upper_half_only=True)
    c.fill_circle(cx, horizon_y, int(orb_r * 0.34), (*INK, 235), upper_half_only=True)

    # Subtle stepped geometric horizon silhouette
    step = max(4, radius // 8)
    for bx, bh in ((-4, 1), (-3, 2), (-2, 1), (2, 1), (3, 2), (4, 1)):
        x0 = cx + bx * step - step // 2
        c.fill_rect(x0, horizon_y - bh * (step // 2), x0 + step, horizon_y + int(radius * 0.34), (*RAISED, 255))

    # Crisp lavender horizon rule & reflection bars
    line_half = int(radius * 0.78)
    lw = max(2, radius // 18)
    c.fill_rect(cx - line_half, horizon_y, cx + line_half, horizon_y + lw, (*FOCUS, 255))
    for i, frac in enumerate((0.50, 0.32, 0.16)):
        ry = horizon_y + lw + (i + 1) * max(4, radius // 10)
        rw = int(radius * frac)
        c.fill_rect(cx - rw, ry, cx + rw, ry + max(2, radius // 24), (*ACCENT, 190 - i * 48))


def make_splash(w: int, h: int) -> Canvas:
    c = Canvas(w, h)
    # Seamless Horizon Night deep indigo gradient (#0E0B26 -> #15112E -> #0E0B26)
    c.fill_vertical_gradient([
        (0.0, PAGE),
        (0.42, (0x12, 0x0E, 0x2D)),
        (0.70, PLATE),
        (0.86, (0x1B, 0x15, 0x3B)),
        (1.0, PAGE),
    ])
    # Subtle starfield in Night lavender/ink
    for i in range(56):
        sx = int(((i * 197 + 43) % 997) / 997.0 * w)
        sy = int(((i * 313 + 17) % 601) / 601.0 * (h * 0.56))
        sr = 1 if i % 3 else 2
        col = FOCUS if i % 4 == 0 else INK
        c.fill_rect(sx - sr, sy - sr, sx + sr + 1, sy + sr + 1, (*col, 75 + (i * 21) % 105))

    # Centered Night surface card (matches theme.rs PLATE + RULE border)
    card_w = int(w * 0.62)
    card_h = int(h * 0.66)
    cx0 = (w - card_w) // 2
    cy0 = (h - card_h) // 2
    c.fill_rect(cx0, cy0, cx0 + card_w, cy0 + card_h, (*PLATE, 225))
    c.stroke_rect(cx0, cy0, cx0 + card_w, cy0 + card_h, max(2, h // 320), (185, 172, 255, 64))
    # Subtle violet top accent bar on card
    c.fill_rect(cx0, cy0, cx0 + card_w, cy0 + max(3, h // 180), (*ACCENT, 235))

    emblem_r = int(min(w, h) * 0.145)
    emblem_cy = cy0 + int(card_h * 0.34)
    draw_night_emblem(c, w // 2, emblem_cy, emblem_r)

    title_scale = max(6, h // 72)
    sub_scale = max(3, h // 180)
    title_y = emblem_cy + emblem_r + int(h * 0.055)
    c.draw_text_centered(title_y, "HORIZON", title_scale, (*INK, 255))
    c.draw_text_centered(title_y + 9 * title_scale, "HORIZON NIGHT", sub_scale, (*FOCUS, 245))

    # Subtle bottom horizon rule
    rule_y = int(h * 0.90)
    rule_half = int(w * 0.24)
    c.fill_rect(w // 2 - rule_half, rule_y, w // 2 + rule_half, rule_y + max(2, h // 360), (*ACCENT, 130))
    return c


def make_icon() -> Canvas:
    c = Canvas(128, 128)
    c.fill_vertical_gradient([
        (0.0, PAGE),
        (0.55, PLATE),
        (1.0, PAGE),
    ])
    c.stroke_rect(2, 2, 126, 126, 3, (*ACCENT, 235))
    c.stroke_rect(6, 6, 122, 122, 1, (185, 172, 255, 70))
    draw_night_emblem(c, 64, 52, 33)
    c.draw_text_centered(100, "HORIZON", 2, (*INK, 255))
    return c


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name, canvas in (
        ("iconTex.png", make_icon()),
        ("bootTvTex.png", make_splash(1280, 720)),
        ("bootDrcTex.png", make_splash(854, 480)),
    ):
        path = OUT_DIR / name
        canvas.save_png(path)
        print(f"Wrote {path} ({canvas.w}x{canvas.h}, {path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
