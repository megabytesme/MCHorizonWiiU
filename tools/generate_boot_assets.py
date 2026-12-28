#!/usr/bin/env python3
"""Generate original, 100% redistributable Horizon Wii U Edition boot assets.

Uses pure Python standard library (zero external dependencies) to emit:
  - wiiu/assets/boot/iconTex.png    (128x128 RGBA)
  - wiiu/assets/boot/bootTvTex.png  (1280x720 RGBA)
  - wiiu/assets/boot/bootDrcTex.png (854x480 RGBA)

No copyrighted textures or boot audio are included.
"""
from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "wiiu" / "assets" / "boot"

# Crisp 5x7 uppercase/digits/symbol bitmap font (each row is a 5-bit mask).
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
    "0": (0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110),
    "1": (0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110),
    "2": (0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111),
    "3": (0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110),
    "4": (0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010),
    "6": (0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110),
    ".": (0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100),
    "-": (0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000),
    "|": (0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100),
    "&": (0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101),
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
            self._draw_text_at(x_start + off, cy + off, text, scale, (6, 10, 20, 190))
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
            raw.append(0)  # Filter type 0 (None)
            start = y * stride
            raw.extend(self.buf[start : start + stride])

        def chunk(tag: bytes, data: bytes) -> bytes:
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

        ihdr = struct.pack(">IIBBBBB", self.w, self.h, 8, 6, 0, 0, 0)
        idat = zlib.compress(bytes(raw), level=9)
        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
        path.write_bytes(png)


def draw_emblem(c: Canvas, cx: int, cy: int, radius: int) -> None:
    c.stroke_circle(cx, cy, radius + 6, 2, (92, 198, 255, 65))
    c.fill_circle(cx, cy, radius, (14, 24, 44, 245))
    c.stroke_circle(cx, cy, radius, max(1, radius // 22), (116, 214, 255, 235))

    horizon_y = cy + int(radius * 0.10)
    sun_r = int(radius * 0.44)
    c.fill_circle(cx, horizon_y, sun_r, (255, 184, 77, 255), upper_half_only=True)
    c.fill_circle(cx, horizon_y, int(sun_r * 0.65), (255, 232, 150, 255), upper_half_only=True)

    step = max(4, radius // 8)
    for bx, bh in ((-4, 1), (-3, 2), (-2, 1), (2, 1), (3, 2), (4, 1)):
        x0 = cx + bx * step - step // 2
        c.fill_rect(x0, horizon_y - bh * (step // 2), x0 + step, horizon_y + int(radius * 0.34), (26, 48, 82, 255))

    line_half = int(radius * 0.78)
    lw = max(2, radius // 18)
    c.fill_rect(cx - line_half, horizon_y, cx + line_half, horizon_y + lw, (96, 216, 255, 255))
    for i, frac in enumerate((0.52, 0.34, 0.18)):
        ry = horizon_y + lw + (i + 1) * max(4, radius // 10)
        rw = int(radius * frac)
        c.fill_rect(cx - rw, ry, cx + rw, ry + max(2, radius // 24), (96, 216, 255, 185 - i * 45))


def make_splash(w: int, h: int) -> Canvas:
    c = Canvas(w, h)
    c.fill_vertical_gradient([
        (0.0, (9, 14, 28)),
        (0.45, (16, 30, 58)),
        (0.72, (28, 56, 94)),
        (0.86, (44, 78, 118)),
        (1.0, (12, 20, 38)),
    ])
    for i in range(60):
        sx = int(((i * 197 + 43) % 997) / 997.0 * w)
        sy = int(((i * 313 + 17) % 601) / 601.0 * (h * 0.50))
        sr = 1 if i % 3 else 2
        c.fill_rect(sx - sr, sy - sr, sx + sr + 1, sy + sr + 1, (210, 234, 255, 130 + (i * 23) % 110))

    horizon_y = int(h * 0.74)
    tile = max(16, w // 40)
    for col in range(0, w + tile, tile):
        ridge_h = int((math.sin(col * 0.012) * 0.5 + 0.5) * (h * 0.09))
        ridge_h = (ridge_h // (tile // 2)) * (tile // 2)
        c.fill_rect(col, horizon_y - ridge_h, col + tile, h, (14, 26, 48, 225))
    c.fill_rect(0, horizon_y, w, horizon_y + max(2, h // 240), (82, 204, 255, 200))

    emblem_r = int(min(w, h) * 0.15)
    emblem_cy = int(h * 0.32)
    draw_emblem(c, w // 2, emblem_cy, emblem_r)

    title_scale = max(6, h // 72)
    sub_scale = max(3, h // 180)
    foot_scale = max(2, h // 240)
    title_y = emblem_cy + emblem_r + int(h * 0.05)
    c.draw_text_centered(title_y, "HORIZON", title_scale, (242, 248, 255, 255))
    c.draw_text_centered(title_y + 9 * title_scale, "WII U EDITION", sub_scale, (134, 214, 255, 250))
    c.draw_text_centered(int(h * 0.87), "UNIFIED LAUNCHER | 26.3 & 26.4.1", foot_scale, (182, 212, 238, 220))
    return c


def make_icon() -> Canvas:
    c = Canvas(128, 128)
    c.fill_vertical_gradient([
        (0.0, (12, 22, 44)),
        (0.6, (22, 46, 82)),
        (1.0, (10, 18, 34)),
    ])
    # Crisp border frame
    c.fill_rect(2, 2, 126, 5, (104, 212, 255, 235))
    c.fill_rect(2, 123, 126, 126, (104, 212, 255, 235))
    c.fill_rect(2, 2, 5, 126, (104, 212, 255, 235))
    c.fill_rect(123, 2, 126, 126, (104, 212, 255, 235))
    draw_emblem(c, 64, 52, 34)
    c.draw_text_centered(100, "HORIZON", 2, (240, 248, 255, 255))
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
