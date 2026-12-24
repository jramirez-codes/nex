"""Driving a window in your own Hyprland session: what appstore.py uses. record.py and
trailer.py have a headless session of their own instead (session.py)."""

import json
import subprocess
import time
from pathlib import Path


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
