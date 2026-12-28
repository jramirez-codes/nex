#!/usr/bin/env python3
"""The product trailer, from nothing to the finished files, in one command: builds nex, films
every shot of shots.py in the real app (session.py), synthesizes the score (music.py), cuts it
together here and writes promo.mp4 (1920x1080, 60 fps, with sound), promo.jpg (the poster) and
promo.webp (the README's silent loop) to site/public/demo, with promo-720.mp4 (for phones) and
og.jpg (the picture shown with a link to the site).

usage: trailer.py [--only SHOT[,SHOT...]] [--edit] [--draft] [--out DIR]
  --only    film just these shots again, keep the others' takes (target/demo/trailer), and edit
  --edit    film nothing: cut the takes there are
  --draft   960x540 at 30 fps, promo.mp4 only, to target/demo/draft: a quick look

Needs what session.py needs (all but ffmpeg only to film), plus Pillow and the Ubuntu Sans font (fonts-ubuntu).

How it is cut: STORY lists the clips. A clip maps moments its shot marked to seconds of the
trailer, so the action lands on the music's beats (120 a minute) however long the app took, and
moves a camera over the window. The window, its shadow and the camera are sampled at sub-pixel
positions, so slow moves don't shimmer.
"""

import argparse
import json
import math
import os
import subprocess
from bisect import bisect_right
from concurrent.futures import ProcessPoolExecutor
from dataclasses import dataclass, field
from functools import cache
from itertools import chain, islice
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

import backdrop
from session import REPO, Session, build, check

WINDOW, SCALE = (1200, 750), 2       # logical pixels, and how many real ones each is filmed with
TAKES = REPO / "target" / "demo" / "trailer"
FONT = "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf"
ICON = REPO / "site" / "public" / "icon-512.png"
W, H = 1920, 1080
TAKE_FPS = 60                        # the takes' nominal rate; Recorder.times has the real times
DURATION = 30.0
INTRO, FINALE = 2.5, 27.0            # the title card's end, the end card's start
BASE_W, BASE_Y = 1368, 48            # the window at rest: its width and top on the 1080p canvas
SLIDE = 0.7                          # seconds a cut takes: one window pushes the other out
LOOP_AT = 3.6                        # where the README's loop starts: the agents, lit and at work
WORKERS = int(os.environ.get("DEMO_WORKERS", "2"))  # each takes two cores and about 1.5 GB


@dataclass
class Clip:
    shot: str
    start: float
    captions: list[tuple[float, str, str]]          # (trailer second, title, the rest of the line)
    beats: list[tuple[float, str, float]]           # (trailer second, moment of the shot, offset)
    camera: list[tuple[float, float, float, float]] = field(default_factory=list)
    # (trailer second, zoom, and the spot of the window to look at, 0..1 across and down)


STORY = [
    # The agents and their notes come first and get most of the time: they are what nex is about.
    Clip("agents", 2.5,
         [(2.5, "Your agents, working together.", "Claude Code, Codex and Pi."),
          (6.0, "One needs you.", "Its terminal is a click away.")],
         [(2.5, "start", 0.0), (6.0, "ask", 0.0), (7.0, "jump", 0.0), (8.4, "answered", 0.0), (8.8, "working", 0.0), (10.2, "working", 1.4)],
         [(2.5, 1.1, 0.5, .08), (3.6, 1.1, 0.5, .08), (4.7, 1.45, 1.0, .08), (7.1, 1.45, 1.0, .08),
          (7.9, 1.22, 0.0, .08), (10.2, 1.22, 0.0, .08)]),
    Clip("notes", 9.5,
         [(9.5, "Notes you share.", "Type while an agent updates them."),
          (13.5, "Ready to run.", "The commands in a note have a Run button.")],
         [(9.5, "start", 0.0), (10.5, "start", 0.85), (11.5, "type", 0.0), (13.5, "typed", 0.0),
          (14.5, "run", 0.0), (15.5, "run", 1.0), (17.7, "end", 0.0)],
         [(9.5, 1.2, 1.0, .3), (10.5, 1.2, 1.0, .3), (11.4, 1.45, 0.0, .08), (14.7, 1.45, 0.0, .08),
          (15.7, 1.25, 0.0, .08), (17.7, 1.25, 0.0, .08)]),
    # The rest of it, quicker.
    Clip("changes", 17.0, [(17.0, "Every change.", "The diff, as your agents work.")],
         [(17.0, "start", 0.0), (18.0, "edit", 0.0), (18.2, "edit", 0.4), (18.3, "diff", -0.2), (20.2, "diff", 1.7)],
         [(17.0, 1.1, .5, .08), (17.8, 1.1, .5, .08), (18.6, 1.35, .8, .08), (20.2, 1.35, .8, .08)]),
    Clip("ssh", 19.5, [(19.5, "SSH that follows you.", "Same folder, files too.")],
         [(19.5, "start", 0.0), (20.3, "in", 0.0), (20.9, "files", 0.0), (21.2, "listed", 0.0), (22.7, "end", 0.0)],
         [(19.5, 1.18, .2, .15), (20.2, 1.18, .2, .15), (21.0, 1.0, .5, .5), (22.7, 1.0, .5, .5)]),
    Clip("splits", 22.0, [(22.0, "Split anything.", "Tabs and panes, built in.")],
         [(22.0, "start", -0.6), (22.5, "start", 0.0), (23.5, "down", 0.0), (24.3, "zoom", 0.0), (25.2, "end", -0.3)],
         [(22.0, 1.0, .5, .5), (23.1, 1.0, .5, .5), (24.0, 1.12, .3, .75), (25.2, 1.12, .3, .7)]),
    Clip("search", 24.5, [(24.5, "Find it.", "Every match in the scrollback.")],
         [(24.5, "start", -0.3), (27.0, "end", 0.0)],
         [(24.5, 1.0, .5, .5), (25.2, 1.0, .5, .5), (26.2, 1.05, .5, .3), (27.0, 1.05, .5, .3)]),
]
TURNS = [at for c in STORY for at, _, _ in c.captions if at != c.start]  # a new caption, the same window
BUILD = (6.0, 9.5, 17.0)             # where the music's kicks, its ticks and its quicker notes join


def smooth(k: float) -> float:
    """0..1 to 0..1, at rest at both ends."""
    k = min(1.0, max(0.0, k))
    return k * k * k * (k * (6 * k - 15) + 10)


def track(keys: list[tuple], t: float) -> tuple[float, ...]:
    """The values of `keys` (second, value, ...) at `t`, easing from each to the next."""
    if t <= keys[0][0]:
        return keys[0][1:]
    for a, b in zip(keys, keys[1:]):
        if t < b[0]:
            k = smooth((t - a[0]) / (b[0] - a[0]))
            return tuple(x + (y - x) * k for x, y in zip(a[1:], b[1:]))
    return keys[-1][1:]


@cache
def take(shot: str) -> tuple[dict[str, float], list, list[float]]:
    """A shot's moments, where its pointer went, and when each of its frames was on screen."""
    data = json.loads((TAKES / f"{shot}.json").read_text())
    return {m["event"]: m["t"] for m in data["marks"]}, data["pointer"], data["times"]


def end_of(i: int) -> float:
    """When clip `i` has left the screen."""
    return (STORY[i + 1].start if i + 1 < len(STORY) else FINALE) + SLIDE


def take_time(clip: Clip, t: float) -> float:
    """The second of the shot's take to show at second `t` of the trailer."""
    marks = take(clip.shot)[0]
    beats = [(at, marks[moment] + offset) for at, moment, offset in clip.beats]
    for (a, x), (b, y) in zip(beats, beats[1:]):
        if t < b:
            return x + (y - x) * max(0.0, t - a) / (b - a)
    return beats[-1][1]                          # held while it leaves


# ── pictures ────────────────────────────────────────────────────────────────────────────────

SRC = (WINDOW[0] * SCALE, WINDOW[1] * SCALE)
PER = SRC[0] / BASE_W                            # filmed pixels per canvas pixel, at rest
PAD = 700                                        # room around the window for the camera to see


@cache
def font(size: float, weight: int) -> ImageFont.FreeTypeFont:
    f = ImageFont.truetype(FONT, size)
    f.set_variation_by_axes([100, weight])
    return f


@cache
def scenery() -> Image.Image:
    """The landscape, a little larger than the canvas, so it can drift."""
    return backdrop.landscape().convert("RGB").resize((W * 9 // 8, H * 9 // 8), Image.LANCZOS)


@cache
def stage() -> tuple[Image.Image, Image.Image, Image.Image]:
    """The window's surroundings at the size it was filmed: its shadow and rim, and the masks
    that round its corners, on a transparent margin of PAD."""
    size = (SRC[0] + 2 * PAD, SRC[1] + 2 * PAD)
    box = (PAD, PAD, PAD + SRC[0] - 1, PAD + SRC[1] - 1)
    radius = 13 * SCALE
    small = tuple(n // 4 for n in size)
    alpha = Image.new("L", small, 0)
    for off, blur, a in ((60, 80, 150), (14, 20, 110)):
        layer = Image.new("L", small, 0)
        ImageDraw.Draw(layer).rounded_rectangle([v // 4 + (off // 4 if i % 2 else 0) for i, v in enumerate(box)],
                                                radius // 4, fill=a)
        alpha = Image.composite(Image.new("L", small, 255), alpha,
                                layer.filter(ImageFilter.GaussianBlur(blur // 4)))
    base = Image.new("RGBA", size, (4, 4, 14, 0))
    base.putalpha(alpha.resize(size, Image.BICUBIC))
    ImageDraw.Draw(base).rounded_rectangle([box[0] - 2, box[1] - 2, box[2] + 2, box[3] + 2], radius + 2,
                                           fill=(150, 150, 185, 255))
    mask = Image.new("L", (SRC[0] * 2, SRC[1] * 2), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, mask.width - 1, mask.height - 1], radius * 2, fill=255)
    return base, mask.resize(SRC, Image.LANCZOS), pointer_shape()


def pointer_shape() -> Image.Image:
    """An arrow pointer, 36 logical pixels tall, drawn large and scaled down."""
    k = 8
    pts = [(2, 1), (2, 25), (8, 19.5), (12, 28.5), (16, 26.8), (12.2, 18), (20, 18)]
    big = Image.new("RGBA", (24 * k, 32 * k), (0, 0, 0, 0))
    d = ImageDraw.Draw(big)
    shape = [(x * k, y * k) for x, y in pts]
    d.polygon(shape, fill=(20, 20, 24, 255))
    d.line([*shape, shape[0], shape[1]], fill=(255, 255, 255, 255), width=round(1.7 * k), joint="curve")
    return big.resize((24 * SCALE, 32 * SCALE), Image.LANCZOS)


class Footage:
    """A take's frames, forward from any point: decoded by one ffmpeg."""

    def __init__(self, shot: str, at: float):
        self.name, self.times = shot, take(shot)[2]
        self.next = self._index(at)
        self.frame: Image.Image | None = None
        self.pad: Image.Image | None = None
        self.dressed: tuple[int, Image.Image] | None = None
        self.proc = subprocess.Popen(
            ["ffmpeg", "-loglevel", "fatal", "-threads", "2", "-ss", f"{max(0.0, (self.next - 0.5) / TAKE_FPS):.4f}",
             "-i", str(TAKES / f"{shot}.mkv"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
            stdout=subprocess.PIPE)

    def _index(self, t: float) -> int:
        """Which frame was on screen at second `t` of the take."""
        return max(0, bisect_right(self.times, t) - 1)

    def at(self, t: float) -> Image.Image:
        n = SRC[0] * SRC[1] * 3
        while self.frame is None or self.next <= self._index(t):
            data = self.proc.stdout.read(n)
            if len(data) < n:
                raise SystemExit(f"{self.name}: frame {self.next} of {len(self.times)} can't be read")
            self.frame = Image.frombytes("RGB", SRC, data)
            self.next += 1
        if self.frame is None:
            raise SystemExit(f"no footage at {t:.2f} s")
        return self.frame

    def window(self, t: float) -> Image.Image:
        """The window at second `t` with its corners, rim and shadow, kept while it's unchanged."""
        picture = self.at(t)
        if self.dressed is None or self.dressed[0] != self.next:
            base, corners, _ = stage()
            self.pad = self.pad or base.copy()
            self.pad.paste(picture, (PAD, PAD), corners)
            # Premultiplied, which is what scaling needs: done once here, not at every resize.
            self.dressed = self.next, self.pad.convert("RGBa")
        return self.dressed[1]

    def close(self) -> None:
        self.proc.kill()
        self.proc.wait()


def add_pointer(pad: Image.Image, clip: Clip, at: float) -> Image.Image:
    """`pad` with the pointer where the shot had it, if the shot used one: it fades in and out
    with use."""
    moves = take(clip.shot)[1]
    before = [m for m in moves if m[0] <= at]
    if not before or at - before[-1][0] > 1.2:
        return pad
    since, x, y, down = before[-1]
    shape = stage()[2]
    fade = min(1.0, (at - moves[0][0]) / 0.2, (1.2 - (at - since)) / 0.3)
    if down:
        shape = shape.resize((round(shape.width * 0.86), round(shape.height * 0.86)), Image.LANCZOS)
    if fade < 1:
        shape = shape.copy()
        shape.putalpha(shape.getchannel("A").point(lambda v: round(v * fade)))
    pad = pad.copy()
    spot = (round(PAD + (x - 2) * SCALE), round(PAD + (y - 1) * SCALE))
    under = pad.crop((*spot, spot[0] + shape.width, spot[1] + shape.height)).convert("RGBA")
    pad.paste(Image.alpha_composite(under, shape).convert("RGBa"), spot)
    return pad


def window_layer(clip: Clip, footage: Footage, t: float, size: tuple[int, int], shift: float,
                 lift: float = 0.0) -> Image.Image:
    """The clip's window at second `t` as the camera sees it, `shift` canvas widths to the side
    and `lift` canvas pixels down."""
    at = take_time(clip, t)
    pad = add_pointer(footage.window(at), clip, at)
    zoom, fx, fy = track(clip.camera, t)
    zoom *= 1 + 0.004 * (t - clip.start)         # never quite still
    per = PER / zoom
    # Zoom about the spot (fx, fy) of the window at rest: it stays where it is on the canvas.
    rest_x, rest_y = (W - BASE_W) / 2 + fx * BASE_W, BASE_Y + fy * BASE_W * SRC[1] / SRC[0]
    left = PAD + fx * SRC[0] - (rest_x + shift * W) * per
    top = PAD + fy * SRC[1] - (rest_y + lift) * per
    return sample(pad, (left, top, left + W * per, top + H * per), size)


def sample(img: Image.Image, box: tuple[float, float, float, float], size: tuple[int, int]) -> Image.Image:
    """`box` of `img` (which may reach past its edges, into nothing) scaled to `size`."""
    x0, y0, x1, y1 = box
    sx, sy = (x1 - x0) / size[0], (y1 - y0) / size[1]
    # Only whole output pixels can be left out, so nothing inside moves.
    a, b = max(0, math.ceil(-x0 / sx)), max(0, math.ceil(-y0 / sy))
    c = min(size[0], math.floor((img.width - x0) / sx))
    d = min(size[1], math.floor((img.height - y0) / sy))
    out = Image.new(img.mode, size, 0)
    if c > a and d > b:
        part = img.resize((c - a, d - b), Image.BICUBIC,
                          (x0 + a * sx, y0 + b * sy, x0 + c * sx, y0 + d * sy))
        out.paste(part, (a, b))
    return out.convert("RGBA")


def fade(layer: Image.Image, k: float) -> Image.Image:
    if k < 1:
        layer.putalpha(layer.getchannel("A").point(lambda v: round(v * k)))
    return layer


@cache
def scrim(size: tuple[int, int]) -> Image.Image:
    """A shade rising from the bottom, for the captions to stand on."""
    column = Image.new("L", (1, size[1]))
    for y in range(size[1]):
        column.putpixel((0, y), round(215 * smooth((y / size[1] - 0.74) / 0.2)))
    layer = Image.new("RGBA", size, (7, 7, 22, 0))
    layer.putalpha(column.resize(size))
    return layer


@cache
def words(title: str, line: str, size: tuple[int, int]) -> Image.Image:
    """A caption: the title in bold, the rest beside it, lighter."""
    k = size[1] / H
    bold, light = font(50 * k, 700), font(50 * k, 400)
    gap = 16 * k
    wide = bold.getlength(title) + gap + light.getlength(line)
    layer = Image.new("RGBA", size, (255, 255, 255, 0))
    d = ImageDraw.Draw(layer)
    x, y = (size[0] - wide) / 2, 1000 * k
    d.text((x, y), title, font=bold, anchor="lm", fill=(255, 255, 255, 255))
    d.text((x + bold.getlength(title) + gap, y), line, font=light, anchor="lm", fill=(222, 220, 238, 255))
    return layer


@cache
def card(title: str, line: str, small: str, size: tuple[int, int]) -> Image.Image:
    """The title and end cards: the icon, the name and a line under it."""
    k = size[1] / H
    layer = Image.new("RGBA", size, (255, 255, 255, 0))
    icon = Image.open(ICON).convert("RGBA").resize((round(210 * k),) * 2, Image.LANCZOS)
    layer.alpha_composite(icon, ((size[0] - icon.width) // 2, round(232 * k)))
    d = ImageDraw.Draw(layer)
    d.text((size[0] / 2, 540 * k), title, font=font(150 * k, 750), anchor="mm", fill=(255, 255, 255, 255))
    d.text((size[0] / 2, 672 * k), line, font=font(54 * k, 450), anchor="mm", fill=(238, 236, 250, 255))
    if small:
        for n, text in enumerate(small.split("\n")):
            d.text((size[0] / 2, (776 + 58 * n) * k), text, font=font(33 * k, 450), anchor="mm",
                   fill=(214, 212, 234, 255))
    return layer


def rise(layer: Image.Image, pixels: float) -> Image.Image:
    return layer.transform(layer.size, Image.AFFINE, (1, 0, 0, 0, 1, -pixels), Image.BILINEAR)


def text_at(img: Image.Image, layer: Image.Image, start: float, end: float, t: float, move: float) -> None:
    """Lay `layer` over `img`, up from below as it comes at `start`, away by `end`."""
    k = min(smooth((t - start) / 0.6), 1 - smooth((t - end + 0.35) / 0.35))
    if k > 0:
        shown = rise(layer, (1 - smooth((t - start) / 0.6)) * move) if t < start + 0.6 else layer.copy()
        img.alpha_composite(fade(shown, k))


# ── a frame ─────────────────────────────────────────────────────────────────────────────────

class Cutter:
    """Draws frames in order; keeps the footage of the clips on screen open."""

    def __init__(self, size: tuple[int, int]):
        self.size = size
        self.open: dict[int, Footage] = {}

    def frame(self, t: float) -> Image.Image:
        size = self.size
        k = t / DURATION
        land = scenery()
        room_x, room_y = land.width - W, land.height - H
        x, y = room_x * (0.1 + 0.8 * k), room_y * (0.6 - 0.3 * k)
        img = land.resize(size, Image.BICUBIC, (x, y, x + W, y + H)).convert("RGBA")

        shown = [i for i, c in enumerate(STORY) if c.start <= t < end_of(i)]
        for i in [i for i in self.open if i not in shown]:
            self.open.pop(i).close()
        for i in shown:
            clip = STORY[i]
            if i not in self.open:
                self.open[i] = Footage(clip.shot, take_time(clip, t))
            coming, going = (t - clip.start) / SLIDE, (t - end_of(i) + SLIDE) / SLIDE
            if i == 0 and coming < 1.3:          # the first window rises out of the title
                come = smooth(coming / 1.3)
                layer = fade(window_layer(clip, self.open[i], t, size, 0.0, (1 - come) * 260), come)
            elif going > 0 and i == len(STORY) - 1:
                layer = fade(window_layer(clip, self.open[i], t, size, 0.0, smooth(going) * 120),
                             1 - smooth(going))
            else:
                shift = (1 - smooth(coming)) - smooth(going)
                layer = self.sliding(clip, i, t, shift, coming, going)
            img.alpha_composite(layer)

        dark = min(smooth((t - INTRO) / 0.6), 1 - smooth((t - FINALE) / 0.5))
        if dark > 0:
            img.alpha_composite(fade(scrim(size).copy(), dark))
        for i in shown:
            clip = STORY[i]
            until = STORY[i + 1].start if i + 1 < len(STORY) else FINALE
            for (at, title, line), end in zip(clip.captions, [c[0] for c in clip.captions[1:]] + [until]):
                text_at(img, words(title, line, size), at + 0.35, end + 0.2, t, 22 * size[1] / H)
        up = 26 * size[1] / H
        text_at(img, card("nex", "The terminal, with your agents built in.", "", size), 0.15, INTRO + 0.3, t, up)
        text_at(img, card("nex", "Free and open source.", "Linux  ·  macOS  ·  Android  ·  iPhone beta\ngithub.com/jramirez-codes/nex", size),
                FINALE + 0.35, DURATION + 1, t, up)
        # In from black, and out to it.
        light = min(1.0, t / 0.5, (DURATION - t) / 0.6)
        if light < 1:
            img = Image.blend(Image.new("RGBA", size, (0, 0, 0, 255)), img, max(0.0, light))
        return img.convert("RGB")

    def sliding(self, clip: Clip, i: int, t: float, shift: float, coming: float, going: float) -> Image.Image:
        """The window on its way in or out, blurred along its path as a camera would."""
        layer = window_layer(clip, self.open[i], t, self.size, shift)
        if not (0 < coming < 1 or 0 < going < 1):
            return layer
        step = 1 / (60 * SLIDE)
        ahead = (1 - smooth(coming + step)) - smooth(going + step)
        reach = round(abs(ahead - shift) * self.size[0] * 0.5)
        if reach < 2:
            return layer
        # A box blur along x only: squeeze it by the blur's length and stretch it back.
        small = layer.resize((max(1, self.size[0] // reach), self.size[1]), Image.BOX)
        return Image.blend(layer, small.resize(self.size, Image.BILINEAR), 0.55)


def segment(job: tuple[int, int, int, tuple[int, int], str]) -> str:
    """Frames first..last of the trailer as a lossless file (one worker's share)."""
    first, last, fps, size, path = job
    enc = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
                            "-s", f"{size[0]}x{size[1]}", "-framerate", str(fps), "-i", "-", "-c:v", "libx264rgb",
                            "-preset", "ultrafast", "-qp", "0", "-threads", "2", path], stdin=subprocess.PIPE)
    cutter = Cutter(size)
    for n in range(first, last):
        enc.stdin.write(cutter.frame(n / fps).tobytes())
    enc.stdin.close()
    if code := enc.wait():
        raise RuntimeError(f"ffmpeg exited with {code} writing {path}")
    for footage in cutter.open.values():
        footage.close()
    return path


# ── filming and export ──────────────────────────────────────────────────────────────────────

def film(names: list[str]) -> None:
    import shots
    from record import Driver, Recorder
    wall = TAKES / "wall.png"
    backdrop.wallpaper(SRC).save(wall)
    for shot in shots.SHOTS:
        if shot.__name__ not in names:
            continue
        print(f"filming {shot.__name__}", flush=True)
        with Session(*WINDOW, SCALE, wall) as s:
            filmed = TAKES / f"{shot.__name__}.part.mkv"
            rec = Recorder(s, filmed)
            driver = Driver(s, rec)
            rec.start()
            try:
                shot(driver)
            finally:
                rec.finish()
            s.check()
        # Only a whole take replaces the last one, and never leaves it with the other's marks.
        marks = TAKES / f"{shot.__name__}.json"
        marks.unlink(missing_ok=True)
        filmed.replace(TAKES / f"{shot.__name__}.mkv")
        marks.write_text(json.dumps({"marks": driver.marks, "pointer": driver.pointer, "times": rec.times}))


def loop(source: list[str], out: Path) -> None:
    """The README's silent loop: 960 wide, 15 frames a second. Every frame is stored whole
    (kmax=1): the encoder otherwise keeps blocks of the last one that are nearly the same, and
    a moving camera leaves a trail of them. It starts at LOOP_AT and ends with what comes before
    that, the title card: the first frame is what shows while it loads, and where it doesn't play."""
    w, h, fps = 960, 540, 15
    read = subprocess.Popen([*source, "-vf", f"fps={fps},scale={w}:{h}:flags=lanczos",
                             "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE)
    frames = (Image.frombytes("RGB", (w, h), data) for data in iter(lambda: read.stdout.read(w * h * 3), b""))
    opening = list(islice(frames, round(LOOP_AT * fps)))
    first = next(frames, None)
    if first is None:
        raise SystemExit("the cut can't be read back for the WebP")
    first.save(out, save_all=True, append_images=chain(frames, opening), duration=67, loop=0, quality=50,
               method=4, kmin=0, kmax=1)
    if code := read.wait():
        raise SystemExit(f"ffmpeg exited with {code} reading the cut for the WebP")


def score(out: Path) -> None:
    """The music for this cut."""
    import music
    music.render(out, DURATION, [c.start for c in STORY], FINALE, TURNS, BUILD)


def cut(out: Path, draft: bool) -> None:
    fps, size = (30, (960, 540)) if draft else (60, (W, H))
    total, share = round(DURATION * fps), fps // 2 * 3
    jobs = [(a, min(total, a + share), fps, size, str(TAKES / f"cut-{a:05}.mkv")) for a in range(0, total, share)]
    music = TAKES / "score.wav"
    with ProcessPoolExecutor(WORKERS) as pool:
        scored = pool.submit(score, music)
        parts = list(pool.map(segment, jobs))
        scored.result()
    listing = TAKES / "cut.txt"
    listing.write_text("".join(f"file '{p}'\n" for p in parts))
    joined = ["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(listing)]
    subprocess.run([*joined, "-i", str(music), "-c:v", "libx264", "-preset", "slow" if not draft else "fast", "-threads", "4",
                    "-crf", "24", "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
                    "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
                    "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", str(out / "promo.mp4")], check=True)
    if not draft:
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(out / "promo.mp4"), "-vf",
                        "fps=30,scale=1280:720:flags=lanczos", "-c:v", "libx264", "-preset", "slow", "-threads", "4",
                        "-crf", "26", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart",
                        str(out / "promo-720.mp4")], check=True)
        loop(joined, out / "promo.webp")
        cutter = Cutter(size)
        cutter.frame(POSTER_AT).save(out / "promo.jpg", quality=86, optimize=True, progressive=True)
        share = cutter.frame(SHARE_AT).crop((0, 36, W, 36 + W * 630 // 1200))
        share.resize((1200, 630), Image.LANCZOS).save(out / "og.jpg", quality=88, optimize=True)
    for p in parts:
        Path(p).unlink()
    for name in ("promo.mp4", "promo-720.mp4", "promo.webp", "promo.jpg", "og.jpg"):
        if (out / name).exists():
            print(f"{out / name}  {(out / name).stat().st_size / 1e6:.1f} MB")


POSTER_AT = SHARE_AT = LOOP_AT


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", default="", help="film only these shots (comma-separated)")
    ap.add_argument("--edit", action="store_true", help="film nothing")
    ap.add_argument("--draft", action="store_true", help="a small, quick export")
    ap.add_argument("--out", type=Path, help="default: site/public/demo; a draft's: target/demo/draft")
    args = ap.parse_args()
    out = args.out or (TAKES.parent / "draft" if args.draft else REPO / "site" / "public" / "demo")
    TAKES.mkdir(parents=True, exist_ok=True)
    out.mkdir(parents=True, exist_ok=True)
    names = [c.shot for c in STORY]
    only = [s for s in args.only.split(",") if s]
    if unknown := set(only) - set(names):
        raise SystemExit(f"no shot called {', '.join(sorted(unknown))}: there are {', '.join(names)}")
    if missing := [str(f) for f in (FONT, ICON) if not Path(f).exists()]:
        raise SystemExit(f"missing: {', '.join(missing)} (the font is in Debian's fonts-ubuntu)")
    if not args.edit:
        check()
        build()
        film(only or names)
    cut(out, args.draft)


if __name__ == "__main__":
    main()
