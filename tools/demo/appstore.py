#!/usr/bin/env python3
"""Take the App Store's iPhone screenshots of nex, with nothing real in them.

The iPhone app is nex's own window on a phone: every pane works on an ssh host. `nex --remote`
is the same thin client on a desktop, so this runs it at an iPhone's size (402 x 874 points,
3x) on a throwaway headless Hyprland output and connects it to a private
sshd on this machine whose home is a throwaway folder: the demo todo repo with the stub
pipeline (see agents/), an uncommitted change for the Changes pane, and a nex-host of its
own. Your own ~/.ssh, ~/.nex and ~/.config/nex are left alone.

Each scene in SHOTS drives the app with keys and takes one screenshot. A shot is nex's
window under a drawn iPhone status bar (9:41) and over the home indicator, 1206 x 2622: the
size App Store Connect's 6.3" slot takes, and uses for every iPhone. With captions (the
default), that screen is set in a rounded frame on backdrop.py's dusk landscape under a
headline; the plain screens are kept beside them.

The iPhone app keeps the flat look (no see-through window, no Liquid Glass), so the config
written here says `background-style = solid` and `glass = false`. Keys go in with wtype.

Besides OUT_DIR, the plain screens are written beside it (with the default OUT_DIR, into
nex-ios/appstore/screenshots/): `6.3/`, the set to upload without captions (both Agents shots,
inside an agent, the shell, and nex's connect screen, which a second `nex --remote=` with no
saved server shows), and `source/`, the two Agents shots as PNG.

What isn't the iPhone app's: the status bar and home indicator are drawn here, and the
on-screen keyboard and its button aren't shown.

Needs Hyprland, grim, wtype, /usr/sbin/sshd, ssh-keygen, git, Pillow, and the
x86_64-unknown-linux-musl Rust target.
Usage: tools/demo/appstore.py [OUT_DIR] [--plain] [--only NAME[,NAME...]] [--background IMAGE]
       (default OUT_DIR: nex-ios/appstore/screenshots/promo; --plain leaves out the captions)
Writes OUT_DIR/NN-name.jpg (captioned) and OUT_DIR/screen/NN-name.png (the bare screens),
plus 6.3/ and source/ as above.
"""

import argparse
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

sys.path.insert(0, str(Path(__file__).parent))
from devhost import Server  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
OUTPUT = "NEXSHOT"
HOST_TRIPLE = "x86_64-unknown-linux-musl"  # the "server" is this machine
# An iPhone 17 Pro's screen in points, its scale, and the safe area's insets: nex's window
# covers the part between the status bar and the home indicator.
PT_W, PT_H, SCALE = 402, 874, 3
SAFE_TOP, SAFE_BOTTOM = 62, 34
WIN_H = PT_H - SAFE_TOP - SAFE_BOTTOM
# A desktop nex window is never narrower than this (`platform::WINDOW.min_size`), a little
# wider than the phone. The window is then made taller by as much, and the grab scaled down
# to the phone's pixels: everything in it comes out 4% smaller than on the phone.
MIN_W = 420
MAX_H = -(-WIN_H * MIN_W // PT_W)
MARGIN = 60  # logical pixels around the window on the headless output
FONT = "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf"
TASK = "add stats, search and export"

CTRL_SHIFT, CTRL_ALT = "CTRL_SHIFT", "CTRL_ALT"


# ── the window, in your own Hyprland session ─────────────────────────────────────────────────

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


# ── the phone: nex on a headless output, driven with keys ───────────────────────────────────


class Phone:
    """What scenes use: keys, typing, waiting, and a screenshot of the window."""

    def __init__(self, window: str, geometry: str, server: Server):
        self.window, self.geometry, self.server = window, geometry, server

    def key(self, key: str, mods: str = "", after: float = 0.3) -> None:
        send_key(self.window, key, mods)
        time.sleep(after)

    def type(self, text: str, enter: bool = True, after: float = 0.5) -> None:
        send_text(self.window, text, enter)
        time.sleep(after)

    def wait(self, seconds: float) -> None:
        time.sleep(seconds)

    def host(self, *argv: str) -> str:
        """Run a command on the "server", in the demo repo, outside the window."""
        env = {**os.environ, "HOME": str(self.server.home), "SHELL": "/bin/bash"}
        return subprocess.run(argv, cwd=self.server.repo, env=env, capture_output=True, text=True).stdout

    def shot(self) -> Image.Image:
        png = subprocess.run(["grim", "-t", "png", "-g", self.geometry, "-"], check=True, capture_output=True).stdout
        return Image.open(io.BytesIO(png)).convert("RGB")


def add_output() -> tuple[int, int, int, int]:
    """The headless output, to the right of the real monitors. The window
    goes below every real monitor's height, where your pointer (which Hyprland draws on the
    headless output too) can't follow. Returns (workspace, x, y, top) in layout coordinates."""
    top = max((round(m["height"] / m["scale"]) for m in hypr_json("monitors")), default=0) + MARGIN
    width, height = MIN_W + 2 * MARGIN, top + MAX_H + MARGIN
    hypr("output", "create", "headless", OUTPUT)
    hypr("keyword", "monitor", f"{OUTPUT},{width * SCALE}x{height * SCALE}@60,auto-right,{SCALE}")
    time.sleep(1.0)
    for m in hypr_json("monitors"):
        if m["name"] == OUTPUT:
            if m["scale"] != SCALE or round(m["height"] / m["scale"]) < top + MAX_H:
                raise SystemExit(f"the headless output came up {m['width']}x{m['height']} at scale "
                                 f"{m['scale']}, not {width * SCALE}x{height * SCALE} at {SCALE}")
            return m["activeWorkspace"]["id"], m["x"], m["y"], top
    raise SystemExit("headless output never appeared")


# ── the shots ───────────────────────────────────────────────────────────────────────────────
# Each scene starts where the one before it left the app and returns the screen to keep.


ZOOM = ("Return", CTRL_SHIFT)  # a pane fills the tab, as a phone's one pane at a time


def shell(p: Phone) -> Image.Image:
    """A shell on the server, in the repo."""
    p.type("clear", after=0.4)
    p.type("git log --oneline -5", after=0.8)
    p.type("git status --short", after=0.8)
    p.type("python3 -m app.cli ls", after=1.2)
    return p.shot()


def changes(p: Phone) -> Image.Image:
    """The Changes pane on the server: what git sees changed, and a file's diff."""
    p.key("G", "CTRL", after=1.5)
    p.key(*ZOOM, after=0.8)
    p.key("Down", after=0.4)
    p.key("Return", after=1.5)
    return p.shot()


def files(p: Phone) -> Image.Image:
    """The file explorer on the server, a couple of files selected."""
    p.key("T", CTRL_SHIFT, after=1.5)
    p.key("E", "CTRL", after=1.5)
    p.key(*ZOOM, after=0.8)
    for k in ("Down", "space", "Down", "space"):
        p.key(k, after=0.2)
    p.wait(0.6)
    return p.shot()


def agent_states(p: Phone) -> dict[str, str]:
    """The team's agents by name and their state, from `nex-host ls` on the server: lines
    like `82deb9ab  working    claude    └ stats  ~/path` (the state may be two words)."""
    out = p.host(str(p.server.home / ".nex/bin/nex-host"), "ls")
    states = {}
    for line in out.splitlines():
        head, sep, tail = line.partition("└ ")
        if sep and tail.split():
            cols = head.split(None, 1)
            states[tail.split()[0]] = " ".join(cols[1].split()[:-1]) if len(cols) > 1 else ""
    return states


def wait_for(p: Phone, want: dict[str, str], tries: int = 150) -> None:
    """Poll the server's agents until each named one is in its wanted state."""
    for _ in range(tries):
        states = agent_states(p)
        if all(states.get(n) == s for n, s in want.items()):
            return
        p.wait(0.1)
    raise SystemExit(f"the demo pipeline's agents never got to {want}")


def agents_pipeline(p: Phone) -> Image.Image:
    """The Agents pane: the stub pipeline's three builders working in parallel."""
    p.key("T", CTRL_SHIFT, after=1.5)
    p.host(str(p.server.home / ".nex/bin/nex-host"), "pipe", "demo", TASK, "--bg")
    p.key("A", CTRL_SHIFT, after=1.5)
    p.key(*ZOOM, after=0.8)
    p.key("Down", after=0.4)
    p.key("space", after=0.6)                    # open the team: plan, builders, merge
    wait_for(p, {"stats": "working", "search": "working", "export": "working"})
    p.wait(0.6)                                  # let the rows settle
    return p.shot()


def agents_review(p: Phone) -> Image.Image:
    """The same run later: review and merge, one agent waiting on you."""
    wait_for(p, {"export": "needs you"})         # the export agent has a question for you
    p.wait(0.8)
    return p.shot()


def agent(p: Phone) -> Image.Image:
    """Inside one of the pipeline's agents, in a tab of its own."""
    p.key("Down", after=0.5)
    p.key("Return", after=3.0)
    return p.shot()


# (name, headline, scene), in upload order. Scenes run in RUN order: the shell first (the
# app starts in one), the pipeline last (it leaves agents behind).
SHOTS = [
    ("agents-pipeline", "Every agent\nin one place", agents_pipeline),
    ("agents-review", "See who\nneeds you", agents_review),
    ("agent", "Step into\nany agent", agent),
    ("changes", "Review the diff\nfrom anywhere", changes),
    ("files", "Browse your\nserver's files", files),
    ("shell", "Your server,\nin your pocket", shell),
]
RUN = [shell, changes, files, agents_pipeline, agents_review, agent]
# The upload set in 6.3/, in order: (file name, shot name). "connect" is main()'s own.
UPLOAD = [("01-agents-pipeline", "agents-pipeline"), ("02-agents-review", "agents-review"),
          ("03-claude", "agent"), ("04-shell", "shell"), ("05-connect", "connect")]
SOURCE = ["agents-pipeline", "agents-review"]  # also kept as PNG in source/


# ── from a window grab to an App Store screenshot ───────────────────────────────────────────


def font(size: float, weight: int) -> ImageFont.FreeTypeFont:
    f = ImageFont.truetype(FONT, round(size))
    try:
        f.set_variation_by_axes([100, weight])  # width, weight
    except OSError:
        pass
    return f


def status_bar(d: ImageDraw.ImageDraw) -> None:
    """9:41, full signal, Wi-Fi and a full battery, as Apple's own screenshots show."""
    s, white = SCALE, (255, 255, 255)
    mid = 33 * s  # the row's center
    d.text((66 * s, mid), "9:41", font=font(17 * s, 600), fill=white, anchor="mm")
    # Signal: four bars, rising.
    x = 281 * s
    for i in range(4):
        h = (4 + 2.6 * i) * s
        d.rounded_rectangle([x, mid + 6 * s - h, x + 3 * s, mid + 6 * s], radius=1 * s, fill=white)
        x += 4.7 * s
    # Wi-Fi: three arcs over a dot.
    cx, base = 314 * s, mid + 6 * s
    for r, w in ((11.5, 2.6), (7.6, 2.6)):
        d.arc([cx - r * s, base - r * s, cx + r * s, base + r * s], 225, 315, fill=white, width=round(w * s))
    d.pieslice([cx - 3.9 * s, base - 3.9 * s, cx + 3.9 * s, base + 3.9 * s], 225, 315, fill=white)
    # Battery: a full cell in its outline, and the cap.
    x0, y0, w, h = 331 * s, mid - 6.5 * s, 25 * s, 13 * s
    d.rounded_rectangle([x0, y0, x0 + w, y0 + h], radius=4 * s, outline=(255, 255, 255, 110), width=round(1 * s))
    d.rounded_rectangle([x0 + 2 * s, y0 + 2 * s, x0 + w - 2 * s, y0 + h - 2 * s], radius=2.2 * s, fill=white)
    d.rounded_rectangle([x0 + w + 1.2 * s, mid - 2.2 * s, x0 + w + 2.6 * s, mid + 2.2 * s], radius=0.8 * s,
                        fill=(255, 255, 255, 110))


def screen(window: Image.Image) -> Image.Image:
    """The whole iPhone screen: black, the status bar, nex's window, the home indicator."""
    img = Image.new("RGB", (PT_W * SCALE, PT_H * SCALE), (0, 0, 0))
    img.paste(window.resize((PT_W * SCALE, WIN_H * SCALE), Image.LANCZOS), (0, SAFE_TOP * SCALE))
    d = ImageDraw.Draw(img, "RGBA")
    status_bar(d)
    s = SCALE
    d.rounded_rectangle([(PT_W - 139) / 2 * s, (PT_H - 13) * s, (PT_W + 139) / 2 * s, (PT_H - 8) * s],
                        radius=2.5 * s, fill=(255, 255, 255, 235))
    return img


def captioned(shot: Image.Image, headline: str, backdrop: Image.Image) -> Image.Image:
    """The screen in a rounded frame on the backdrop, under its headline."""
    W, H = shot.size
    img = backdrop.copy()
    d = ImageDraw.Draw(img)
    f = font(104, 700)
    d.multiline_text((W / 2, 150), headline, font=f, fill=(255, 255, 255), anchor="ma", align="center", spacing=14)
    # The phone: the screen at 80%, its bottom running off the canvas, in a thin bezel.
    k = 0.80
    w, h = round(W * k), round(H * k)
    x, y = (W - w) // 2, 520
    radius, bezel = round(55 * SCALE * k), 14
    shadow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle([x - bezel, y - bezel + 30, x + w + bezel, y + h + bezel + 30],
                                             radius=radius + bezel, fill=(0, 0, 0, 150))
    img = Image.alpha_composite(img.convert("RGBA"), shadow.filter(ImageFilter.GaussianBlur(50)))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([x - bezel, y - bezel, x + w + bezel, y + h + bezel], radius=radius + bezel,
                        fill=(16, 16, 20), outline=(72, 72, 84), width=3)
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w, h], radius=radius, fill=255)
    img.paste(shot.resize((w, h), Image.LANCZOS), (x, y), mask)
    return img.convert("RGB")


def make_backdrop(image: str | None) -> Image.Image:
    """backdrop.py's dusk landscape (or `image`), cropped to the screenshot's shape."""
    from PIL import ImageOps
    size = (PT_W * SCALE, PT_H * SCALE)
    if image:
        return ImageOps.fit(Image.open(image).convert("RGB"), size, Image.LANCZOS)
    import backdrop
    land = backdrop.landscape().convert("RGB")
    # The landscape is 16:9: take a phone-shaped slice around the sun's glow, then darken the
    # top a little so the headline reads.
    slice_w = round(land.height * size[0] / size[1])
    left = round(land.width * 0.42 - slice_w / 2)
    img = land.crop((left, 0, left + slice_w, land.height)).resize(size, Image.LANCZOS)
    shade = Image.new("L", (1, size[1]))
    for y in range(size[1]):
        shade.putpixel((0, y), round(90 * max(0.0, 1 - y / (size[1] * 0.35))))
    img.paste((8, 10, 30), (0, 0), shade.resize(size))
    return img


# ── a nex window at the phone's shape ───────────────────────────────────────────────────────


def open_nex(base: Path, config_home: Path, remote: str, ws: int, x: int, y: int) -> str:
    """Start `nex --remote=REMOTE` with `config_home` on the headless output; its window."""
    state = base / f"state-{config_home.name}"
    state.mkdir()
    rules = f"workspace {ws} silent; float; size {PT_W} {WIN_H}; move {x} {y}"
    cmd = (f"env -C {base} XDG_CONFIG_HOME={config_home} XDG_STATE_HOME={state} NEX_HOST_DIR={base}/host "
           f"{REPO}/target/release/nex --remote={remote}")
    hypr("dispatch", "exec", f"[{rules}] {cmd}")
    marker, client = f"XDG_CONFIG_HOME={config_home}", None
    for _ in range(50):
        client = find_window(marker)
        if client:
            break
        time.sleep(0.2)
    if not client:
        raise SystemExit("nex window never appeared")
    window = f"address:{client['address']}"
    for prop in ("opaque", "no_blur", "noblur", "rounding 0", "no_rounding", "norounding", "no_border", "noborder",
                 "no_shadow", "noshadow"):
        name, _, value = prop.partition(" ")
        subprocess.run(["hyprctl", "dispatch", "setprop", window, name, value or "1"], capture_output=True)
    return window


def fit(config_home: Path, window: str, x: int, y: int) -> str:
    """The window came up as wide as nex lets it be: keep the phone's shape at that width.
    Focuses it and returns its geometry for grim."""
    marker = f"XDG_CONFIG_HOME={config_home}"
    width = find_window(marker)["size"][0]
    height = round(WIN_H * width / PT_W)
    if not PT_W <= width <= MIN_W:
        raise SystemExit(f"nex's window is {width} wide: expected {PT_W} to {MIN_W}")
    hypr("dispatch", "resizewindowpixel", f"exact {width} {height},{window}")
    hypr("dispatch", "movewindowpixel", f"exact {x} {y},{window}")
    focus(window)
    time.sleep(3.0)
    client = find_window(marker)
    cx, cy = client["at"]
    cw, ch = client["size"]
    if (cx, cy, cw, ch) != (x, y, width, height):
        raise SystemExit(f"nex is {cw}x{ch} at {cx},{cy}, not {width}x{height} at {x},{y} on the headless "
                         "output: the shots would show your own screen or pointer")
    return f"{cx},{cy} {cw}x{ch}"


# ── main ────────────────────────────────────────────────────────────────────────────────────


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("out_dir", nargs="?", default=str(REPO / "nex-ios/appstore/screenshots/promo"))
    ap.add_argument("--plain", action="store_true", help="the bare screens, no headline or backdrop")
    ap.add_argument("--only", default="", help="comma-separated shot names to write (all scenes still run)")
    ap.add_argument("--background", help="an image to use instead of the generated landscape")
    args = ap.parse_args()
    out_dir = Path(args.out_dir).resolve()
    only = {s for s in args.only.split(",") if s}
    unknown = only - {name for name, _, _ in SHOTS} - {"connect"}
    if unknown:
        raise SystemExit(f"no shot called {', '.join(sorted(unknown))}: there are {', '.join(n for n, _, _ in SHOTS)}")

    cargo = ["cargo", "build", "--release", "-q", "--manifest-path", str(REPO / "Cargo.toml")]
    subprocess.run(cargo, check=True)
    subprocess.run([*cargo, "-p", "nex-host", "--target", HOST_TRIPLE], check=True)

    base = Path(tempfile.mkdtemp(prefix="nex-appstore-"))
    config_home, fresh_home = base / "config", base / "fresh"
    server = Server(base)
    grabs: dict[str, Image.Image] = {}
    warps = hypr_json("getoption", "cursor:no_warps")["int"]
    made_output = False
    windows: list[str] = []
    try:
        server.start(config_home / "nex")
        (fresh_home / "nex").mkdir(parents=True)     # no saved server: the connect screen
        for home in (config_home, fresh_home):
            (home / "nex" / "config").write_text(
                "font-size = 12\n"
                "background-style = solid\n"         # the iPhone app keeps the flat look
                "glass = false\n"
                "window-decorations = false\n"
                "window-controls = false\n"
                "cursor-style-blink = false\n"
                "agents-tab = icon\n"                # the phones' default: the dog alone
                "ssh-agent-shim = off\n")
        (base / "host").mkdir()
        shutil.copy(REPO / "target" / HOST_TRIPLE / "release" / "nex-host", base / "host" / f"nex-host-{HOST_TRIPLE}")

        ws, mon_x, mon_y, top = add_output()
        made_output = True
        hypr("keyword", "cursor:no_warps", "true")
        x, y = mon_x + MARGIN, mon_y + top
        window = open_nex(base, config_home, f"{server.user}@{server.host}:{server.port}", ws, x, y)
        windows.append(window)
        # Logging in, installing nex-host in the throwaway home, the first shell.
        nex_host = server.home / ".nex/bin/nex-host"
        for _ in range(100):
            if nex_host.exists():
                break
            time.sleep(0.2)
        else:
            raise SystemExit("nex never connected to the private sshd (nex-host wasn't installed there)")
        phone = Phone(window, fit(config_home, window, x, y), server)
        names = {scene: name for name, _, scene in SHOTS}
        for scene in RUN:
            print(f"  {names[scene]}", flush=True)
            grabs[names[scene]] = scene(phone)
        hypr("dispatch", "closewindow", window)
        time.sleep(1.0)

        print("  connect", flush=True)
        window = open_nex(base, fresh_home, "", ws, x, y)
        windows.append(window)
        time.sleep(1.5)
        grabs["connect"] = Phone(window, fit(fresh_home, window, x, y), server).shot()
    finally:
        time.sleep(0.5)
        for window in windows:  # the last is still open
            subprocess.run(["hyprctl", "dispatch", "closewindow", window], capture_output=True)
        # A nex that never showed a window, or ignored closewindow (a scene failed).
        for home in (config_home, fresh_home):
            subprocess.run(["pkill", "-f", f"XDG_CONFIG_HOME={home}"], capture_output=True)
        if made_output:
            hypr("output", "remove", OUTPUT)
        hypr("keyword", "cursor:no_warps", str(warps))
        server.stop()
        shutil.rmtree(base, ignore_errors=True)

    (out_dir / "screen").mkdir(parents=True, exist_ok=True)
    backdrop = None if args.plain else make_backdrop(args.background)
    for n, (name, headline, _) in enumerate(SHOTS, 1):
        if only and name not in only:
            continue
        shot = screen(grabs[name])
        shot.save(out_dir / "screen" / f"{n:02}-{name}.png")
        final = shot if backdrop is None else captioned(shot, headline, backdrop)
        # App Store Connect wants no alpha: JPEG has none.
        final.save(out_dir / f"{n:02}-{name}.jpg", quality=92)
        print(out_dir / f"{n:02}-{name}.jpg")

    upload, source = out_dir.parent / "6.3", out_dir.parent / "source"
    upload.mkdir(exist_ok=True)
    source.mkdir(exist_ok=True)
    for file, name in UPLOAD:
        if not only or name in only:
            screen(grabs[name]).save(upload / f"{file}.jpg", quality=90)
            print(upload / f"{file}.jpg")
    for name in SOURCE:
        if not only or name in only:
            screen(grabs[name]).save(source / f"{name}.png")
            print(source / f"{name}.png")


if __name__ == "__main__":
    main()
