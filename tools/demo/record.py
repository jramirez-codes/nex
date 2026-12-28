#!/usr/bin/env python3
"""Record the site's and README's demo clips: the real nex, in a headless session of its own
(session.py), driven by the scenes in scenes.py.

usage: record.py [OUT_DIR]          default target/demo; DEMO_SCENES=splits,search for some

Writes OUT_DIR/take.mkv and OUT_DIR/timeline.json (where each clip starts and ends).
make_clips.py turns them into site/public/demo. The trailer has its own script, trailer.py,
which uses the Recorder and Driver here.
"""

import json
import os
import queue
import subprocess
import sys
import threading
import time
from pathlib import Path

import backdrop
import session
from session import REPO, Session

FPS = 60
CLIP_SIZE = (1440, 900)


class Recorder:
    """Films the window: every new frame it shows goes into `out`, and the second it was shown
    into `times`. An encoder that can't keep up (a busy machine) so never shifts the picture
    against the marks: play frame n from times[n] until times[n + 1], not at the file's rate."""

    def __init__(self, s: Session, out: Path):
        self.camera = s.camera()
        self.times: list[float] = []
        self.last = b""                          # the newest frame
        self.stop = threading.Event()
        self.queue: queue.Queue[bytes | None] = queue.Queue(maxsize=60)
        self.ffmpeg = subprocess.Popen(
            ["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", self.camera.pix_fmt,
             "-s", f"{self.camera.width}x{self.camera.height}", "-framerate", str(FPS), "-i", "-",
             # A keyframe twice a second, so an edit can start anywhere quickly.
             "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-g", str(FPS // 2),
             "-pix_fmt", "yuv444p", str(out)], stdin=subprocess.PIPE)
        self.errors: list[BaseException] = []    # from the threads, raised by check()
        self.film = threading.Thread(target=self._film, daemon=True)
        self.encode = threading.Thread(target=self._encode, daemon=True)
        self.t0 = 0.0

    def start(self) -> None:
        self.t0 = time.monotonic()
        self.times.append(0.0)
        self.last = self.camera.frame()
        self.queue.put(self.last)
        self.film.start()
        self.encode.start()

    def now(self) -> float:
        """Seconds since the first frame."""
        return time.monotonic() - self.t0

    def check(self) -> None:
        """Raise what went wrong in a thread, if anything did."""
        if self.errors:
            raise RuntimeError(f"the recording failed: {self.errors[0]!r}") from self.errors[0]

    def finish(self) -> None:
        """Write what is left and stop. Raises if any of the take was lost."""
        seconds = self.now()
        self.stop.set()
        self.film.join(timeout=0.5)              # it may be waiting for a change that never comes
        self._put(None)
        self.encode.join()
        try:
            self.ffmpeg.stdin.close()
        except OSError as e:                     # it is gone, with frames still to write
            self.errors.append(e)
        if code := self.ffmpeg.wait():
            self.errors.append(RuntimeError(f"ffmpeg exited with {code}"))
        print(f"  {len(self.times)} new frames in {seconds:.1f} s")
        self.check()

    def _put(self, frame: bytes | None) -> bool:
        """Queue a frame, for as long as there is an encoder to take it."""
        while self.encode.is_alive():
            try:
                self.queue.put(frame, timeout=0.2)
                return True
            except queue.Full:
                if frame is not None and self.stop.is_set():
                    break
        return False

    def _film(self) -> None:
        try:
            while True:
                frame = self.camera.frame(changed=True)
                if self.stop.is_set():
                    return
                now = round(self.now(), 4)
                if not self._put(frame):
                    return
                self.times.append(now)
                self.last = frame
        except Exception as e:                   # noqa: BLE001 - whatever it is, check() raises it
            if not self.stop.is_set():
                self.errors.append(e)

    def _encode(self) -> None:
        try:
            while (frame := self.queue.get()) is not None:
                self.ffmpeg.stdin.write(frame)
        except OSError as e:
            self.errors.append(e)


def steady(take: Path, times: list[float], size: tuple[int, int], end: float, out: Path) -> None:
    """The take at a constant FPS, each frame held for as long as it was on screen."""
    pipe = {"stdout": subprocess.PIPE}
    read = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-i", str(take), "-f", "rawvideo",
                             "-pix_fmt", "yuv444p", "-"], **pipe)
    write = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "yuv444p",
                              "-s", f"{size[0]}x{size[1]}", "-framerate", str(FPS), "-i", "-", "-c:v", "libx264",
                              "-preset", "ultrafast", "-crf", "8", "-g", str(FPS // 2), str(out)],
                             stdin=subprocess.PIPE)
    frame, at, whole = b"", 0, size[0] * size[1] * 3
    try:
        for n in range(int(end * FPS)):
            while at < len(times) and times[at] <= n / FPS:
                frame, at = read.stdout.read(whole), at + 1
                if len(frame) < whole:
                    raise SystemExit(f"{take} ends at frame {at - 1} of {len(times)}")
            write.stdin.write(frame)
        write.stdin.close()
        if code := write.wait():
            raise SystemExit(f"ffmpeg exited with {code} writing {out}")
    finally:
        for proc in (read, write):               # the reader may have frames left past `end`
            proc.kill()
            proc.wait()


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

    def check(self) -> None:
        """Stop the take as soon as nex, sway or the recording has failed."""
        self.session.check()
        self.rec.check()

    def key(self, key: str, mods: str = "", after: float = 0.25) -> None:
        self.check()
        self.session.input.key(key, mods)
        time.sleep(after)

    def type(self, text: str, enter: bool = True, after: float = 0.4, delay: float = 0.045) -> None:
        self.check()
        self.session.input.type(text, delay)
        if enter:
            time.sleep(0.2)
            self.session.input.key("Return")
        time.sleep(after)

    def wait(self, seconds: float) -> None:
        time.sleep(seconds)

    def wait_until(self, ready, what: str, most: float = 30.0) -> None:
        t0 = time.monotonic()
        while not ready():
            self.check()
            if time.monotonic() - t0 > most:
                raise SystemExit(f"{what}: not after {most:.0f} s")
            time.sleep(1 / 60)

    def prompts(self, home: Path | None = None) -> int:
        """How many prompts the server's shells have shown, or those of another `home` (each
        shell's PROMPT_COMMAND writes a line for one)."""
        file = (home or self.server.home) / ".demo-prompts"
        return len(file.read_text()) if file.exists() else 0

    def wait_for_prompt(self, shown: int, after: float = 0.4, home: Path | None = None) -> None:
        """Until the server's shells (or those of `home`) have shown more than `shown` prompts."""
        self.wait_until(lambda: self.prompts(home) > shown, "a prompt here" if home else "a prompt on the server")
        time.sleep(after)

    def log_in(self, after: float = 0.6, delay: float = 0.045) -> None:
        """`ssh devbox`, until its prompt is there."""
        shown = self.prompts()
        self.type("ssh devbox", after=0, delay=delay)
        self.wait_for_prompt(shown, after)

    def wait_for_host(self) -> None:
        """Until nex has put its nex-host on the server and it answers."""
        nex_host = self.server.home / ".nex" / "bin" / "nex-host"
        env = {"HOME": str(self.server.home), "PATH": "/usr/bin:/bin"}
        self.wait_until(lambda: nex_host.exists() and not subprocess.run(
            [nex_host, "ls"], env=env, capture_output=True).returncode, "nex-host on the server")

    def wait_for_agents(self, *names: str) -> None:
        """Until the stand-in agents `names` are at work (they leave a file saying so)."""
        files = [self.server.home / f".demo-working-{n}" for n in names]
        self.wait_until(lambda: all(f.exists() for f in files), f"agents at work: {', '.join(names)}")

    def cue(self, name: str) -> None:
        """Tell the stand-in agents that wait for the cue `name` to go on."""
        (self.server.home / f".demo-{name}").touch()

    def pixel(self, x: float, y: float) -> tuple[int, ...]:
        camera = self.rec.camera
        scale = camera.width / self.session.width
        at = (int(y * scale) * camera.width + int(x * scale)) * 4
        return tuple(self.rec.last[at:at + 3])

    def wait_for_change(self, x: float, y: float, most: float = 10.0, before: tuple[int, ...] | None = None) -> None:
        """Until the pixel at (x, y) takes on another color than it has, or had (`before`): for what
        comes when it comes."""
        before = before or self.pixel(x, y)
        self.wait_until(lambda: max(abs(a - b) for a, b in zip(before, self.pixel(x, y))) >= 12,
                        f"a change at ({x}, {y})", most)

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
    session.check()
    session.build()
    wall = out_dir / "wall.png"
    backdrop.wallpaper(CLIP_SIZE).save(wall)
    with Session(*CLIP_SIZE, 1, wall) as s:
        filmed = out_dir / "filmed.mkv"
        rec = Recorder(s, filmed)
        drv = Driver(s, rec)
        print(f"recording → {out_dir / 'take.mkv'}")
        rec.start()
        try:
            for scene in SCENES:
                if not only or scene.__name__ in only:
                    scene(drv)
        finally:
            rec.finish()
        s.check()
    # Only a whole take replaces the last one, so make_clips.py never gets half of one.
    whole = out_dir / "take.part.mkv"
    steady(filmed, rec.times, CLIP_SIZE, drv.marks[-1]["t"] + 0.5, whole)
    filmed.unlink()
    (out_dir / "timeline.json").unlink(missing_ok=True)
    whole.replace(out_dir / "take.mkv")
    (out_dir / "timeline.json").write_text(json.dumps(drv.marks, indent=2))
    print(f"done: {out_dir / 'take.mkv'}, {out_dir / 'timeline.json'}")


if __name__ == "__main__":
    main()
