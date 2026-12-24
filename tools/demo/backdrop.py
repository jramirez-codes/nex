#!/usr/bin/env python3
"""The still, macOS-style dusk landscape behind the recordings: layered hills fading into haze
under a warm horizon glow, drawn here (nothing downloaded). The trailer's window floats over
it, and `wallpaper` is the same landscape blurred, for the desktop nex sits on while it is
recorded, so its see-through window looks like frosted glass over the landscape.

usage: backdrop.py OUT.png                the landscape, to look at. Needs Pillow.
"""

import math
import random
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageOps

W, H = 1920, 1080

# Dusk sky, top to horizon, as (position 0..1 of the height, color).
SKY = [(0.00, (12, 16, 44)), (0.30, (34, 38, 96)), (0.50, (92, 70, 150)),
       (0.62, (196, 120, 150)), (0.70, (250, 176, 140)), (0.74, (255, 206, 160))]
HORIZON = 0.72
# Hills, far to near: (ridge height 0..1, amplitude px, top color, bottom color, blur px).
HILLS = [
    (0.60, 60, (176, 128, 170), (150, 108, 160), 4),
    (0.66, 70, (126, 92, 150), (98, 72, 132), 2.5),
    (0.73, 80, (78, 58, 116), (56, 42, 94), 1.5),
    (0.81, 90, (46, 34, 82), (30, 24, 58), 1.2),
    (0.90, 70, (22, 18, 46), (10, 9, 24), 0.8),
]


def lerp(a, b, k):
    return tuple(round(x + (y - x) * k) for x, y in zip(a, b))


def vertical_gradient(stops, top: int = 0, bottom: int = H) -> Image.Image:
    img = Image.new("RGB", (1, H))
    for y in range(H):
        k = min(1.0, max(0.0, (y - top) / max(1, bottom - top)))
        for (p0, c0), (p1, c1) in zip(stops, stops[1:]):
            if k <= p1 or (p1 == stops[-1][0]):
                img.putpixel((0, y), lerp(c0, c1, min(1.0, max(0.0, (k - p0) / (p1 - p0)))))
                break
    return img.resize((W, H))


def landscape(seed: int = 3) -> Image.Image:
    rnd = random.Random(seed)
    img = vertical_gradient(SKY).convert("RGBA")

    # The sun's glow just under the horizon, a little left of center.
    glow = Image.new("L", (W, H), 0)
    cx, cy = W * 0.42, H * HORIZON
    ImageDraw.Draw(glow).ellipse([cx - 800, cy - 300, cx + 800, cy + 220], fill=200)
    glow = glow.filter(ImageFilter.GaussianBlur(180))
    warm = Image.new("RGBA", (W, H), (255, 214, 170, 0))
    warm.putalpha(glow)
    img = Image.alpha_composite(img, warm)

    for i, (ridge, amp, top_c, bot_c, blur) in enumerate(HILLS):
        waves = [(rnd.uniform(0.6, 1.0) * amp, rnd.uniform(1.0, 2.2), rnd.uniform(0, 2 * math.pi)),
                 (rnd.uniform(0.25, 0.45) * amp, rnd.uniform(2.5, 4.5), rnd.uniform(0, 2 * math.pi)),
                 (rnd.uniform(0.05, 0.12) * amp, rnd.uniform(7, 11), rnd.uniform(0, 2 * math.pi))]
        pts = [(x, ridge * H - sum(a * math.sin(2 * math.pi * f * x / W + p) for a, f, p in waves))
               for x in range(-20, W + 21, 8)]
        mask = Image.new("L", (W, H), 0)
        ImageDraw.Draw(mask).polygon(pts + [(W + 20, H + 20), (-20, H + 20)], fill=255)
        if blur:
            mask = mask.filter(ImageFilter.GaussianBlur(blur))
        top = int(min(y for _, y in pts))
        fill = vertical_gradient([(0.0, top_c), (1.0, bot_c)], top, H).convert("RGBA")
        fill.putalpha(mask)
        img = Image.alpha_composite(img, fill)
        # Haze settling in the valley in front of every hill but the nearest.
        if i < len(HILLS) - 1:
            haze = Image.new("L", (W, H), 0)
            y = ridge * H + amp * 0.6
            ImageDraw.Draw(haze).rectangle([0, y - 30, W, y + 50], fill=110 - i * 18)
            haze = haze.filter(ImageFilter.GaussianBlur(40))
            mist = Image.new("RGBA", (W, H), (*lerp(SKY[-1][1], top_c, 0.5), 0))
            mist.putalpha(haze)
            img = Image.alpha_composite(img, mist)

    # A gentle vignette pulls the eye to the window.
    vig = Image.new("L", (W, H), 0)
    ImageDraw.Draw(vig).ellipse([-W * 0.15, -H * 0.25, W * 1.15, H * 1.2], fill=255)
    vig = ImageOps.invert(vig.filter(ImageFilter.GaussianBlur(220)))
    shade = Image.new("RGBA", (W, H), (6, 6, 18, 0))
    shade.putalpha(vig.point(lambda v: v * 0.55))
    return Image.alpha_composite(img, shade)


def wallpaper(size: tuple[int, int]) -> Image.Image:
    """The middle of the landscape, blurred, at `size`."""
    img = landscape().convert("RGB").filter(ImageFilter.GaussianBlur(28))
    w = round(H * 0.86 * size[0] / size[1])
    return img.crop(((W - w) // 2, round(H * 0.07), (W + w) // 2, round(H * 0.93))).resize(size, Image.LANCZOS)


if __name__ == "__main__":
    landscape().convert("RGB").save(sys.argv[1])
