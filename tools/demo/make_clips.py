#!/usr/bin/env python3
"""Cut the take record.py made into one clip per marker pair: an MP4 and a JPEG poster for the
website, and for the clips the README shows an animated WebP, which GitHub plays in place.

Each clip spans its start/end markers in timeline.json. In the WebP the window's rounded
corners are transparent; the site rounds its videos itself.
usage: make_clips.py [TAKE_DIR] [OUT_DIR]      (defaults: target/demo, site/public/demo)
Needs ffmpeg and Pillow.
"""

import json
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw

REPO = Path(__file__).resolve().parents[2]
FPS = 30
# Output width per clip: chapters that fill the site's width, and feature rows about half a
# page; a little extra keeps text crisp on HiDPI screens.
WIDTH = {"agents": 1200, "ssh": 1200}
DEFAULT_WIDTH = 1000
README = {"splits", "explorer", "search"}
# Where in a clip its poster frame is taken, 0..1. agents ends on its best frame, with the team
# open; ssh ends with Files and Changes both open on the host.
POSTER_AT = {"agents": 1.0, "ssh": 1.0}
DEFAULT_POSTER_AT = 0.6
CORNER = 13  # the window's rounding, in take pixels


def clips(marks: list[dict]) -> dict[str, tuple[float, float]]:
    spans: dict[str, list[float]] = {}
    for m in marks:
        spans.setdefault(m["clip"], [0.0, 0.0])[0 if m["event"] == "start" else 1] = m["t"]
    return {k: (a, b) for k, (a, b) in spans.items() if b > a}


def ffmpeg(*args) -> None:
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", *map(str, args)], check=True)


def make_mp4(take: Path, out: Path, start: float, end: float, width: int) -> None:
    """H.264 for every browser; faststart so playback begins before the download ends."""
    ffmpeg("-ss", start, "-to", end, "-i", take, "-an", "-vf", f"fps={FPS},scale={width}:-2:flags=lanczos",
           "-c:v", "libx264", "-crf", 24, "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart", out)


def make_webp(take: Path, out: Path, start: float, end: float, width: int) -> None:
    size = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                           "-of", "csv=p=0:s=x", str(take)], check=True, capture_output=True, text=True).stdout
    w, h = map(int, size.strip().split("x"))
    mask = Image.new("L", (w * 2, h * 2), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w * 2 - 1, h * 2 - 1], CORNER * 2, fill=255)
    corners = out.with_suffix(".mask.png")
    mask.resize((width, round(h * width / w)), Image.LANCZOS).save(corners)
    try:
        ffmpeg("-ss", start, "-to", end, "-i", take, "-i", corners, "-filter_complex",
               f"[0:v]fps=20,scale={width}:{round(h * width / w)}:flags=lanczos,format=rgb24[v];"
               "[1:v]format=gray[m];[v][m]alphamerge=repeatlast=1",
               "-an", "-c:v", "libwebp_anim", "-quality", 88, "-compression_level", 5, "-loop", 0, out)
    finally:
        corners.unlink()


def make_poster(take: Path, out: Path, start: float, end: float, width: int) -> None:
    """A frame once the clip has something on screen (never the very end, where there may be no
    frame left to read)."""
    at = min(start + (end - start) * POSTER_AT.get(out.stem, DEFAULT_POSTER_AT), end - 0.1)
    ffmpeg("-ss", at, "-i", take, "-vframes", 1, "-vf", f"scale={width}:-2:flags=lanczos", "-q:v", 4, out)


def main() -> None:
    take_dir = Path(sys.argv[1]) if len(sys.argv) > 1 else REPO / "target" / "demo"
    out_dir = Path(sys.argv[2]) if len(sys.argv) > 2 else REPO / "site" / "public" / "demo"
    out_dir.mkdir(parents=True, exist_ok=True)
    marks = json.loads((take_dir / "timeline.json").read_text())
    for name, (start, end) in clips(marks).items():
        take, width = take_dir / "take.mkv", WIDTH.get(name, DEFAULT_WIDTH)
        made = [("mp4", make_mp4), ("jpg", make_poster)] + ([("webp", make_webp)] if name in README else [])
        for ext, make in made:
            out = out_dir / f"{name}.{ext}"
            make(take, out, start, end, width)
            print(f"{out}  {end - start:5.1f}s  {out.stat().st_size / 1e6:5.1f} MB")


if __name__ == "__main__":
    main()
