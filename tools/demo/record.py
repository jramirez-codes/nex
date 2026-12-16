#!/usr/bin/env python3
"""Record a scripted session of the real nex app, for the website's GIFs.

nex runs on a throwaway headless Hyprland output, so your own screen and windows are left
alone. Keystrokes go in through `wtype`, frames come out of `grim` and are piped into ffmpeg
at a steady frame rate. The window is nex as it comes: see-through, with Liquid Glass, over
promo.py's dusk landscape (a swaybg on the output). The scenes themselves live in scenes.py;
each one leaves a marker in the timeline so make_gifs.py can cut the take into clips.

Scenes, in order (each becomes a clip of the same name):
  tour, splits, explorer, search   local panes, in this repo
  agents   the stub pipeline starts over ssh, Ctrl+Shift+A opens the Agents pane, the team
           opens and Enter jumps into one of its helpers
  ssh      ssh devbox, a split right on the same host and folder, Files (Ctrl+E) with a
           file's Properties and its Download, then Changes (Ctrl+G) on the host
  promo    every built-in in one pass (also cut as `hero`); last, since it doesn't tidy up

nex runs with a throwaway HOME, config and state, in a clean clone of origin/main, so none of
your own files, sessions or agents show. agents, ssh and promo run on a "server": devhost.py's
private sshd on this machine, reached as `ssh devbox` through an ssh_config of its own, with a
throwaway home, the demo todo repo, nex-host and stub agents. Your ~/.ssh is not touched.

Needs Hyprland, grim, ffmpeg, wtype, swaybg, /usr/sbin/sshd, ssh-keygen, Pillow, the
x86_64-unknown-linux-musl Rust target, plus the programs the scenes run (git, btop, nvim, tree).
Usage: tools/demo/record.py [OUT_DIR]   (default: target/demo)
       DEMO_SCENES=search,explorer tools/demo/record.py   records only those scenes
Then:  tools/demo/make_gifs.py, tools/demo/promo.py
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from devhost import Server  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
OUTPUT = "NEXREC"
W, H = 1440, 900  # window size, in pixels: big enough for btop in half the window
# Pane animations last 0.12–0.18 s, so frames have to come often to show them: one grim
# takes ~30 ms, and a few running side by side reach ~47 fps.
OUT_W, OUT_MARGIN = 1920, 60  # the headless output's width, and the room around the window
FPS = 50
GRABBERS = 3
HOST_TRIPLE = "x86_64-unknown-linux-musl"  # the "server" is this machine


def hypr(*args: str) -> str:
    return subprocess.run(["hyprctl", *args], check=True, capture_output=True, text=True).stdout


def hypr_json(*args: str):
    return json.loads(hypr("-j", *args))


def send_key(window: str, key: str, mods: str = "") -> None:
    """Press `key` (with Hyprland-style `mods`, e.g. CTRL_SHIFT) in the focused window, which
    should be `window` (an `address:0x…`). One wtype process per call: each uploads a keymap of
    its own, and the first key after that is lost unless a pause comes before it."""
    focus(window)
    held = [m.lower() for m in mods.split("_") if m]
    args = ["wtype", "-s", "120"]
    for m in held:
        args += ["-M", m]
    args += ["-k", key]
    for m in reversed(held):
        args += ["-m", m]
    subprocess.run(args, check=True)


def send_text(window: str, text: str, enter: bool) -> None:
    """Type `text` into `window` (focused first) in one wtype call (one process a character drops
    keys), then Return if `enter`. Quote with ' rather than ": nex reads a key egui has no
    name for by its place on the keyboard, and wtype's made-up keymap can put " on Backspace."""
    focus(window)
    args = ["wtype", "-s", "120", "-d", "55", text]
    if enter:
        args += ["-s", "250", "-k", "Return"]
    subprocess.run(args, check=True)


def focus(window: str) -> None:
    """Focus `window` (an `address:0x…`) and make sure it has the focus: wtype types into
    whatever window does, so a key sent while another one had it would land there. Stops the
    take if it can't."""
    want = window.removeprefix("address:")
    for _ in range(10):
        hypr("dispatch", "focuswindow", window)
        if (hypr_json("activewindow") or {}).get("address") == want:
            return
        time.sleep(0.1)
    raise SystemExit(f"couldn't focus nex's window ({want}): stopping rather than typing into another window")


class Recorder:
    """Grabs the window with several grim processes at once and feeds ffmpeg a constant FPS
    stream of the newest frame, repeating it when no newer one has arrived in time."""

    def __init__(self, geometry: str, out: Path):
        self.geometry = geometry
        self.latest: bytes | None = None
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
        self.latest = self._shot()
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
        print(f"grabbed {self.grabs / self.now():.0f} frames/s for a {FPS} fps recording")

    def _shot(self) -> bytes:
        return subprocess.run(["grim", "-t", "ppm", "-g", self.geometry, "-"],
                              check=True, capture_output=True).stdout

    def _grab(self) -> None:
        while not self.stop.is_set():
            at = time.monotonic()
            frame = self._shot()
            with self.lock:  # grabs finish out of order; keep the one that started last
                self.grabs += 1
                if at > self.latest_at:
                    self.latest, self.latest_at = frame, at

    def _emit(self) -> None:
        n = 0
        while not self.stop.is_set():
            due = self.t0 + n / FPS
            delay = due - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            self.ffmpeg.stdin.write(self.latest)
            n += 1


class Driver:
    """What scenes use to drive nex: keys, typing, waiting and timeline markers, plus the
    "server" and the local repo they run in."""

    def __init__(self, window: str, recorder: Recorder, server: Server, repo: Path):
        self.window = window
        self.rec = recorder
        self.server = server
        self.repo = repo
        self.marks: list[dict] = []
        self.extra_panes = 0  # panes a scene opened beyond the first, for its cleanup

    def key(self, key: str, mods: str = "", after: float = 0.25) -> None:
        send_key(self.window, key, mods)
        time.sleep(after)

    def type(self, text: str, enter: bool = True, after: float = 0.4) -> None:
        send_text(self.window, text, enter)
        time.sleep(after)

    def wait(self, seconds: float) -> None:
        time.sleep(seconds)

    def mark(self, name: str, event: str) -> None:
        """`event` is "start" or "end" of the clip called `name`."""
        self.marks.append({"clip": name, "event": event, "t": round(self.rec.now(), 3)})
        print(f"  {self.rec.now():6.2f}s  {event:5} {name}", flush=True)


def clone_repo(home: Path) -> Path:
    """A clean clone of origin/main with no remote, as `home`/nex: what the local scenes work
    in, so prompts say `main` and git log shows no other branches."""
    repo = home / "nex"
    head = subprocess.run(["git", "-C", str(REPO), "rev-parse", "origin/main"], check=True,
                          capture_output=True, text=True).stdout.strip()
    subprocess.run(["git", "clone", "-q", "--no-checkout", str(REPO), str(repo)], check=True)
    subprocess.run(["git", "-C", str(repo), "checkout", "-q", "-B", "main", head], check=True)
    subprocess.run(["git", "-C", str(repo), "remote", "remove", "origin"], check=True)
    return repo


def write_config(tmp: Path, ssh_config: Path) -> None:
    """A throwaway home and nex config (yours are left alone), and a bash with a tidy prompt,
    starting in the clone, whose `ssh` knows the "server"."""
    (tmp / "home").mkdir()
    (tmp / "home" / ".gitconfig").write_text("[user]\n\tname = demo\n\temail = demo@example.com\n")
    (tmp / "nex").mkdir()
    (tmp / "nex" / "config").write_text(
        "font-size = 14\n"
        "adjust-cell-height = 12%\n"
        "window-decorations = false\n"
        "cursor-style-blink = false\n"
        "tab-animation = glide\n"
        # The promo's ssh pane: don't stop to offer the claude/codex shim (a dialog mid-take).
        "ssh-agent-shim = off\n"
        f"command = bash --rcfile {tmp}/rc\n"
    )
    # As if nex had already been let share ssh connections: else a split over ssh stops to
    # offer it. Only nex reads this; ssh uses the ssh_config the alias below names.
    (tmp / "home" / ".ssh").mkdir()
    (tmp / "home" / ".ssh" / "config").write_text("# Added by nex: (demo, so it doesn't ask)\n")
    # btop's process box would show this machine's users, and its net box the LAN address.
    (tmp / "btop").mkdir()
    (tmp / "btop" / "btop.conf").write_text('shown_boxes = "cpu mem"\ntheme_background = false\n')
    (tmp / "rc").write_text(
        # Only the first shell (started from your home) moves to the repo; later ones keep the
        # folder nex opened them in, e.g. a shell split off a file explorer.
        '[ "$PWD" = "$HOME" ] && cd "$HOME/nex"\n'
        "export HISTFILE=/dev/null\n"
        f"alias ssh='ssh -F {ssh_config}'\n"
        r"PS1='\[\e[1;35m\]nex\[\e[0m\] \[\e[2m\]on\[\e[0m\] \[\e[36m\] $(git branch --show-current)"
        r"\[\e[0m\] \[\e[1;32m\]❯\[\e[0m\] '" "\n"
        "clear\n"
    )


def add_output() -> tuple[int, int, int, int]:
    """Create the headless output to the right of the real monitors (so they keep their
    positions). Returns (workspace, x, y, top): the output's place in the layout, and how
    far down it the window has to start.

    Hyprland draws your pointer on the headless output too, at the spot it has on your own
    monitor. So the output is taller than any real monitor and the window goes below their
    height, where the pointer can't follow."""
    top = max((round(m["height"] / m["scale"]) for m in hypr_json("monitors")), default=0) + OUT_MARGIN
    hypr("output", "create", "headless", OUTPUT)
    hypr("keyword", "monitor", f"{OUTPUT},{OUT_W}x{top + H + OUT_MARGIN}@60,auto-right,1")
    time.sleep(1.0)
    for m in hypr_json("monitors"):
        if m["name"] == OUTPUT:
            if m["height"] < top + H:
                raise SystemExit(f"the headless output came up {m['width']}x{m['height']}, too short "
                                 f"to keep the window below your pointer's reach ({top + H} needed)")
            return m["activeWorkspace"]["id"], m["x"], m["y"], top
    raise SystemExit("headless output never appeared")


def find_window(marker: str) -> dict | None:
    """The client whose process was started with our config dir in its environment."""
    for c in hypr_json("clients"):
        try:
            env = Path(f"/proc/{c['pid']}/environ").read_bytes()
        except OSError:
            continue
        if marker.encode() in env:
            return c
    return None


def main() -> None:
    from scenes import SCENES

    out_dir = Path(sys.argv[1] if len(sys.argv) > 1 else REPO / "target" / "demo").resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cargo", "build", "--release", "-q", "--manifest-path", str(REPO / "Cargo.toml")],
                   check=True)
    # The nex-host this nex installs on the "server" when the one there is older: a release
    # build only looks for it beside itself or in NEX_HOST_DIR, and without it the Agents
    # pane has nothing to talk to.
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "nex-host", "--target", HOST_TRIPLE,
                    "--manifest-path", str(REPO / "Cargo.toml")], check=True)

    only = [s for s in os.environ.get("DEMO_SCENES", "").split(",") if s]
    tmp = Path(tempfile.mkdtemp(prefix="nex-demo-"))
    wall = tmp / "wall.png"
    server = Server(tmp / "devhost")
    warps = hypr_json("getoption", "cursor:no_warps")["int"]
    made_output = False
    window = None
    try:
        server.start()
        write_config(tmp, server.ssh_config(tmp / "ssh"))
        repo = clone_repo(tmp / "home")
        subprocess.run([sys.executable, str(REPO / "tools/demo/promo.py"), "--still", str(wall)], check=True)
        ws, mon_x, mon_y, top = add_output()
        made_output = True
        hypr("dispatch", "exec", f"swaybg -o {OUTPUT} -i {wall} -m fill")
        # Focusing the window would warp your pointer onto the hidden output (and into the
        # frames). Keep it where it is until we are done.
        hypr("keyword", "cursor:no_warps", "true")
        time.sleep(1.0)
        # On the headless output, in layout coordinates: a `move` rule is absolute, and a
        # window left over your own monitor is drawn there (and under your windows).
        x, y = mon_x + (OUT_W - W) // 2, mon_y + top
        rules = f"workspace {ws} silent; float; size {W} {H}; move {x} {y}"
        # Its own state folder too: your saved session and remembered ssh hosts (whose
        # agents would show in the Agents pane) are left out of the take, and alone.
        (tmp / "state").mkdir()
        (tmp / "host").mkdir()
        shutil.copy(REPO / "target" / HOST_TRIPLE / "release" / "nex-host", tmp / "host" / f"nex-host-{HOST_TRIPLE}")
        cmd = (f"env -C {tmp}/home -u XDG_DATA_HOME -u XDG_CACHE_HOME HOME={tmp}/home XDG_CONFIG_HOME={tmp} "
               f"XDG_STATE_HOME={tmp}/state NEX_HOST_DIR={tmp}/host {REPO}/target/release/nex")
        hypr("dispatch", "exec", f"[{rules}] {cmd}")
        client = None
        for _ in range(50):
            client = find_window(f"XDG_CONFIG_HOME={tmp}")
            if client:
                break
            time.sleep(0.2)
        if not client:
            raise SystemExit("nex window never appeared")
        window = f"address:{client['address']}"
        time.sleep(1.5)  # first shell and prompt
        client = find_window(f"XDG_CONFIG_HOME={tmp}")
        cx, cy = client["at"]
        if not (mon_x <= cx <= mon_x + OUT_W - W and cy >= mon_y + top):
            raise SystemExit(f"nex is at {cx},{cy}, not at {x},{y} on the headless output: "
                             "the take would show your own screen or pointer")
        geometry = f"{cx},{cy} {W}x{H}"
        focus(window)

        rec = Recorder(geometry, out_dir / "take.mkv")
        drv = Driver(window, rec, server, repo)
        print(f"recording {geometry} → {out_dir / 'take.mkv'}")
        rec.start()
        try:
            for scene in SCENES:
                if not only or scene.__name__ in only:
                    scene(drv)
        finally:
            rec.finish()
            (out_dir / "timeline.json").write_text(json.dumps(drv.marks, indent=2))
        hypr("dispatch", "closewindow", window)
    finally:
        time.sleep(0.5)
        if window:  # still open if a scene failed
            subprocess.run(["hyprctl", "dispatch", "closewindow", window], capture_output=True)
        subprocess.run(["pkill", "-f", str(wall)], capture_output=True)
        if made_output:
            hypr("output", "remove", OUTPUT)
        hypr("keyword", "cursor:no_warps", str(warps))
        server.stop()
        shutil.rmtree(tmp, ignore_errors=True)
    print(f"done: {out_dir / 'take.mkv'}, {out_dir / 'timeline.json'}")


if __name__ == "__main__":
    main()
