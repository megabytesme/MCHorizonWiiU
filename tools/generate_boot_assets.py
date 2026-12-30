#!/usr/bin/env python3
"""Generate official Horizon Wii U WUHB boot and Home Menu assets.

Uses upstream Horizon's official logo (`docs/media/logo.png`) and official
Horizon Night sky backdrop (matching `wiiu/pregame/themes/night/bake.py`) to
emit the three WUHB textures consumed by `wuhbtool`:
  - wiiu/assets/boot/iconTex.png    (128x128 RGBA) — centered Horizon logo
  - wiiu/assets/boot/bootTvTex.png  (1280x720 RGBA) — Horizon logo over Night backdrop
  - wiiu/assets/boot/bootDrcTex.png (854x480 RGBA) — pure Horizon Night backdrop
"""
from __future__ import annotations

import argparse
from itertools import chain
from math import isqrt
from pathlib import Path
from random import Random

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "wiiu" / "assets" / "boot"
DEFAULT_HORIZON = ROOT.parent / "upstream-horizon"

SCENE = (256, 144)
PAGE = (0x0E, 0x0B, 0x26, 255)
INK = (0xF4, 0xF2, 0xFF, 255)
ACCENT = (0x76, 0x56, 0xFA, 255)


def skyline(draw: ImageDraw.ImageDraw, runs: tuple[tuple[int, int], ...], color: str) -> None:
    x = 0
    for width, y in runs:
        draw.rectangle((x, y, x + width - 1, SCENE[1] - 1), fill=color)
        x += width
    assert x == SCENE[0]


def make_night_scene() -> Image.Image:
    """Exact Horizon Night sky backdrop from `wiiu/pregame/themes/night/bake.py`."""
    image = Image.new("RGBA", SCENE)
    draw = ImageDraw.Draw(image)
    bands = (
        (0, "#07061a"),
        (29, "#140f38"),
        (55, "#2a1656"),
        (79, "#5b2a78"),
        (102, "#b0477d"),
        (117, "#f08a5d"),
    )
    ends = chain((y for y, _ in bands[1:]), (SCENE[1],))
    for (start, color), end in zip(bands, ends):
        draw.rectangle((0, start, SCENE[0] - 1, end - 1), fill=color)

    rng = Random(0x484F52495A4F4E)
    for _ in range(108):
        x, y = rng.randrange(256), rng.randrange(63)
        if x < 145 and 27 <= y < 49:
            continue
        draw.point((x, y), fill=rng.choice(("#473975", "#7564a0", "#b2a4d8", "#493b74")))
    for x, y in ((27, 17), (72, 30), (109, 12), (164, 24), (233, 33), (225, 54)):
        draw.line((x - 1, y, x + 1, y), fill="#a094c8")
        draw.line((x, y - 1, x, y + 1), fill="#cfc9ea")
        draw.point((x, y), fill="#f4f2ff")

    for x, y, width, color, edge in (
        (24, 61, 35, "#382468", "#523581"),
        (112, 70, 45, "#432576", "#603387"),
        (202, 67, 36, "#432576", "#61378b"),
        (40, 89, 53, "#69367c", "#89508f"),
        (159, 97, 60, "#7d3e83", "#a25591"),
        (219, 88, 41, "#69347d", "#8b4a8b"),
        (6, 108, 37, "#aa567e", "#cb7191"),
        (89, 114, 41, "#b75d87", "#de879d"),
        (226, 108, 32, "#a1517f", "#cc7392"),
    ):
        draw.rectangle((x + 7, y - 1, x + width - 10, y), fill=color)
        draw.rectangle((x + 3, y, x + width - 4, y + 2), fill=color)
        draw.line((x, y + 2, x + width - 1, y + 2), fill=color)
        draw.line((x + 6, y + 3, x + width - 7, y + 3), fill=edge)
        draw.line((x + 11, y + 4, x + width - 13, y + 4), fill=color)

    sun_x, sun_y, radius = 198, 126, 21
    for y in range(sun_y - radius, sun_y + 1):
        if y in (116, 119, 122, 125):
            continue
        half = isqrt(radius * radius - (sun_y - y) ** 2)
        color = "#ffe28c" if y < 110 else "#ffbf66" if y < 119 else "#ff944f"
        draw.line((sun_x - half, y, sun_x + half, y), fill=color)

    skyline(
        draw,
        (
            (18, 127), (18, 124), (17, 121), (14, 123), (21, 127),
            (19, 130), (23, 127), (13, 124), (15, 125), (21, 129),
            (18, 130), (10, 127), (12, 124), (18, 123), (19, 126),
        ),
        "#3a1f5e",
    )
    skyline(
        draw,
        (
            (16, 132), (9, 130), (18, 132), (11, 135), (17, 138),
            (18, 136), (17, 134), (14, 135), (12, 137), (20, 139),
            (17, 137), (22, 134), (17, 135), (21, 132), (7, 134), (20, 136),
        ),
        "#150f2e",
    )
    for x, y in ((15, 132), (27, 132), (42, 132), (105, 134), (173, 137), (221, 132), (237, 136)):
        draw.rectangle((x, y - 6, x + 1, y), fill="#150f2e")
        draw.line((x - 2, y - 4, x + 3, y - 4), fill="#150f2e")
        draw.line((x - 3, y - 2, x + 4, y - 2), fill="#150f2e")
    return image


def load_official_logo(horizon_dir: Path) -> Image.Image:
    for rel in (
        "docs/media/brand/icon-1024.png",
        "docs/media/logo.png",
        "docs/media/icon-256.png",
        "crates/horizon-theme/icons/horizon-64.png",
    ):
        candidate = horizon_dir / rel
        if candidate.is_file():
            return Image.open(candidate).convert("RGBA")
    raise FileNotFoundError(f"Could not find official Horizon logo under {horizon_dir}")


def make_icon(logo: Image.Image) -> Image.Image:
    """128x128 Wii U Home Menu icon: full-bleed official Horizon logo (Wii U applies its own rounding)."""
    # Sample the logo's interior background color so rounded corners blend seamlessly edge-to-edge.
    bg_rgba = logo.getpixel((logo.width // 2, logo.height // 8))
    bg_opaque = (bg_rgba[0], bg_rgba[1], bg_rgba[2], 255)
    canvas = Image.new("RGBA", (128, 128), bg_opaque)
    resized = logo.resize((128, 128), Image.Resampling.LANCZOS)
    canvas.alpha_composite(resized, (0, 0))
    return canvas


def make_tv_splash(scene: Image.Image, logo: Image.Image, horizon_dir: Path) -> Image.Image:
    """1280x720 TV Boot Splash: official Horizon logo centered over the Night backdrop."""
    # Exact 5x integer scale from 256x144 -> 1280x720 preserves crisp Night pixel art.
    bg = scene.resize((1280, 720), Image.Resampling.NEAREST)

    # Subtle radial dark halo behind the centered logo for crisp contrast.
    halo = Image.new("RGBA", (1280, 720), (0, 0, 0, 0))
    hdraw = ImageDraw.Draw(halo)
    hdraw.ellipse((390, 110, 890, 610), fill=(10, 7, 28, 155))
    halo = halo.filter(ImageFilter.GaussianBlur(radius=48))
    bg = Image.alpha_composite(bg, halo)

    # Soft shadow + official Horizon logo centered.
    logo_sz = 236
    logo_x = (1280 - logo_sz) // 2
    logo_y = 178
    shadow = Image.new("RGBA", (1280, 720), (0, 0, 0, 0))
    sdraw = ImageDraw.Draw(shadow)
    sdraw.rounded_rectangle(
        (logo_x, logo_y + 10, logo_x + logo_sz, logo_y + logo_sz + 10),
        radius=52,
        fill=(6, 4, 18, 185),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=18))
    bg = Image.alpha_composite(bg, shadow)

    logo_img = logo.resize((logo_sz, logo_sz), Image.Resampling.LANCZOS)
    bg.alpha_composite(logo_img, (logo_x, logo_y))

    # Official Horizon wordmark in BricolageGrotesqueDisplay-Bold below the logo.
    font_path = horizon_dir / "crates/horizon-theme/fonts/BricolageGrotesqueDisplay-Bold.ttf"
    if font_path.is_file():
        font = ImageFont.truetype(str(font_path), 76)
        overlay = Image.new("RGBA", (1280, 720), (0, 0, 0, 0))
        odraw = ImageDraw.Draw(overlay)
        label = "Horizon"
        bbox = odraw.textbbox((0, 0), label, font=font)
        tw = bbox[2] - bbox[0]
        tx = (1280 - tw) // 2 - bbox[0]
        ty = logo_y + logo_sz + 28
        odraw.text((tx, ty + 4), label, font=font, fill=(8, 6, 22, 190))
        odraw.text((tx, ty), label, font=font, fill=INK)
        bg = Image.alpha_composite(bg, overlay)

    return bg


def make_drc_splash(scene: Image.Image) -> Image.Image:
    """854x480 GamePad/DRC Boot Splash: pure Horizon Night background (no duplicate logo)."""
    # Upscale 5x exact first (1280x720) then crisp Lanczos down to 854x480 so pixel
    # edges remain uniform without uneven nearest-neighbor shimmer.
    hi = scene.resize((1280, 720), Image.Resampling.NEAREST)
    return hi.resize((854, 480), Image.Resampling.LANCZOS)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--horizon-source", type=Path, default=DEFAULT_HORIZON)
    args = parser.parse_args()

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    scene = make_night_scene()
    logo = load_official_logo(args.horizon_source)

    outputs = (
        ("iconTex.png", make_icon(logo)),
        ("bootTvTex.png", make_tv_splash(scene, logo, args.horizon_source)),
        ("bootDrcTex.png", make_drc_splash(scene)),
    )
    for name, img in outputs:
        path = OUT_DIR / name
        img.save(path, format="PNG", optimize=True)
        print(f"Wrote {path} ({img.width}x{img.height} {img.mode}, {path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
