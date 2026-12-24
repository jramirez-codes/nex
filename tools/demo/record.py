#!/usr/bin/env python3
"""Record the site's and README's demo clips: the real nex, in a headless session of its own
(session.py), driven by the scenes in scenes.py.

usage: record.py [OUT_DIR]          default target/demo; DEMO_SCENES=splits,search for some

Writes OUT_DIR/take.mkv and OUT_DIR/timeline.json (where each clip starts and ends).
make_gifs.py turns them into site/public/demo. The trailer has its own script, trailer.py,
which uses the Recorder and Driver here.
"""

import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import backdrop
import session
from session import REPO, Session

FPS = 60
GRABBERS = 4
CLIP_SIZE = (1440, 900)


class Recorder:
    """Grabs the window with several grim processes at once and feeds ffmpeg a constant FPS
    stream of the newest frame, repeating it when no newer one has arrived in time."""

    def __init__(self, s: Session, out: Path):
        self.session = s
        self.latest: bytes = b""
        self.latest_at = 0.0  # when the newest frame's grab started
        self.grabs = 0
        self.lock = threading.Lock()
        self.stop = threading.Event()
        self.ffmpeg = subprocess.Popen(
            ["ffmpeg", "-loglevel", "error", "-y", "-f", "image2pipe", "-c:v", "ppm",
             "-framerate", str(FPS), "-i", "-", "-c:v", "libx264", "-preset", "ultrafast",
             "-crf", "8", "-pix_fmt", "yuv444p", str(out)],
            stdin=subprocess.PIPE,
        )
        self.threads = [threading.Thread(target=self._grab) for _ in range(GRABBERS)]
        self.threads.append(threading.Thread(target=self._emit))
        self.t0 = 0.0

    def start(self) -> None:
        self.latest = self.session.grab()
        self.t0 = time.monotonic()
        for t in self.threads:
            t.start()

    def now(self) -> float:
        """Seconds since the first frame."""
        return time.monotonic() - self.t0

    def finish(self) -> None:
        self.stop.set()
        for t in self.threads:
            t.join()
        self.ffmpeg.stdin.close()
        self.ffmpeg.wait()
        print(f"  grabbed {self.grabs / self.now():.0f} frames/s for a {FPS} fps recording")

    def _grab(self) -> None:
        while not self.stop.is_set():
            at = time.monotonic()
            frame = self.session.grab()
            with self.lock:  # grabs finish out of order; keep the one that started last
                self.grabs += 1
                if at > self.latest_at:
                    self.latest, self.latest_at = frame, at

    def _emit(self) -> None:
        n = 0
        while not self.stop.is_set():
            delay = self.t0 + n / FPS - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            self.ffmpeg.stdin.write(self.latest)
            n += 1


class Driver:
    """What scenes use to drive nex: keys, typing, the pointer, waiting and timeline markers,
    plus the "server" and the local repo they run in."""

    def __init__(self, s: Session, recorder: Recorder):
        self.session, self.rec = s, recorder
        self.server, self.repo = s.server, s.repo
        self.marks: list[dict] = []
        self.pointer: list[tuple] = []           # (time, x, y, pressed), for drawing it in the edit
        self.at = (s.width - 2.0, s.height - 2.0)
        self.extra_panes = 0  # panes a scene opened beyond the first, for its cleanup

    def key(self, key: str, mods: str = "", after: float = 0.25) -> None:
        self.session.input.key(key, mods)
        time.sleep(after)

    def type(self, text: str, enter: bool = True, after: float = 0.4, delay: float = 0.045) -> None:
        self.session.input.type(text, delay)
        if enter:
            time.sleep(0.2)
            self.session.input.key("Return")
        time.sleep(after)

    def wait(self, seconds: float) -> None:
        time.sleep(seconds)

    def _point(self, x: float, y: float, down: bool) -> None:
        self.at = (x, y)
        self.pointer.append((round(self.rec.now(), 3), round(x, 1), round(y, 1), down))

    def glide(self, x: float, y: float, seconds: float = 0.7) -> None:
        """The pointer to (x, y), easing in and out, on a slight arc as a hand moves it."""
        (x0, y0), t0 = self.at, time.monotonic()
        while (k := (time.monotonic() - t0) / seconds) < 1:
            e = k * k * k * (k * (6 * k - 15) + 10)
            bend = 0.06 * 4 * e * (1 - e)
            px, py = x0 + (x - x0) * e - (y - y0) * bend, y0 + (y - y0) * e + (x - x0) * bend
            self.session.input.move(px, py)
            self._point(px, py, False)
            time.sleep(1 / 90)
        self.session.input.move(x, y)
        self._point(x, y, False)

    def click(self, after: float = 0.4) -> None:
        self._point(*self.at, True)
        self.session.input.button(True)
        time.sleep(0.09)
        self.session.input.button(False)
        self._point(*self.at, False)
        time.sleep(after)

    def mark(self, name: str, event: str) -> None:
        """`event` is "start" or "end" of the clip called `name`, or anything an edit needs."""
        self.marks.append({"clip": name, "event": event, "t": round(self.rec.now(), 3)})
        print(f"  {self.rec.now():6.2f}s  {event:5} {name}", flush=True)


def main() -> None:
    from scenes import SCENES

    out_dir = Path(sys.argv[1] if len(sys.argv) > 1 else REPO / "target" / "demo").resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    only = [s for s in os.environ.get("DEMO_SCENES", "").split(",") if s]
    session.build()
    wall = out_dir / "wall.png"
    backdrop.wallpaper(CLIP_SIZE).save(wall)
    with Session(*CLIP_SIZE, 1, wall) as s:
        rec = Recorder(s, out_dir / "take.mkv")
        drv = Driver(s, rec)
        print(f"recording → {out_dir / 'take.mkv'}")
        rec.start()
        try:
            for scene in SCENES:
                if not only or scene.__name__ in only:
                    scene(drv)
        finally:
            rec.finish()
            (out_dir / "timeline.json").write_text(json.dumps(drv.marks, indent=2))
    print(f"done: {out_dir / 'take.mkv'}, {out_dir / 'timeline.json'}")


if __name__ == "__main__":
    main()
