"""A private, headless sway session with the real nex running in it, for the recordings.

`Session` makes a throwaway home, config and "server" (devhost.py), starts sway with one
headless output at 60 Hz (set explicitly: without a refresh rate animations get a frame a
second) and nex filling it. Nothing of yours is read, changed or shown, and it needs no
display: it works over ssh and beside your own desktop.

Needs sway, swaybg, grim and /usr/sbin/sshd (`apt install sway swaybg grim openssh-server`),
and a GPU you may use (the `render` group). When you aren't in that group, DEMO_PREFIX is a
command to run sway and nex through, for example
DEMO_PREFIX="sudo -n setpriv --reuid=1000 --regid=1000 --groups=1000,$(getent group render | cut -d: -f3)".
"""

import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from devhost import Server
from wayinput import Input

REPO = Path(__file__).resolve().parents[2]
HOST_TRIPLE = "x86_64-unknown-linux-musl"


def build() -> None:
    """nex, and the nex-host it installs on the "server": a release build only looks for that
    beside itself or in NEX_HOST_DIR, and without it the Agents pane has nothing to talk to."""
    cargo = ["cargo", "build", "--release", "--locked", "-q", "--manifest-path", str(REPO / "Cargo.toml")]
    subprocess.run(cargo, check=True)
    subprocess.run([*cargo, "-p", "nex-host", "--target", HOST_TRIPLE], check=True)


def clone_repo(home: Path) -> Path:
    """A clean clone of origin/main (or DEMO_REF) with no remote, as `home`/nex: what the local
    scenes work in, so prompts say `main` and git log shows no other branches."""
    repo = home / "nex"
    head = subprocess.run(["git", "-C", str(REPO), "rev-parse", os.environ.get("DEMO_REF", "origin/main")],
                          check=True, capture_output=True, text=True).stdout.strip()
    subprocess.run(["git", "clone", "-q", "--no-checkout", str(REPO), str(repo)], check=True)
    subprocess.run(["git", "-C", str(repo), "checkout", "-q", "-B", "main", head], check=True)
    subprocess.run(["git", "-C", str(repo), "remote", "remove", "origin"], check=True)
    return repo


def write_config(tmp: Path, ssh_config: Path, font_size: float) -> None:
    """A throwaway home and nex config, and a bash with a tidy prompt, starting in the clone,
    whose `ssh` knows the "server"."""
    (tmp / "home" / ".gitconfig").write_text("[user]\n\tname = demo\n\temail = demo@example.com\n")
    (tmp / "nex").mkdir()
    (tmp / "nex" / "config").write_text(
        f"font-size = {font_size}\n"
        "adjust-cell-height = 12%\n"
        "window-decorations = false\n"
        "cursor-style-blink = false\n"
        "tab-animation = glide\n"
        "ssh-agent-shim = off\n"                 # don't stop to offer it: a dialog mid-take
        f"command = bash --rcfile {tmp}/rc\n"
    )
    # As if nex had already been let share ssh connections: else a split over ssh stops to
    # offer it. Only nex reads this; ssh uses the ssh_config the alias below names.
    (tmp / "home" / ".ssh").mkdir()
    (tmp / "home" / ".ssh" / "config").write_text("# Added by nex: (demo, so it doesn't ask)\n")
    # btop's process box would show this machine's users, and its net box the LAN address.
    (tmp / "btop").mkdir()
    (tmp / "btop" / "btop.conf").write_text('shown_boxes = "cpu mem"\ntheme_background = false\n'
                                            "show_disks = false\nshow_uptime = false\n")
    (tmp / "rc").write_text(
        # Only the first shell (started from home) moves to the repo; later ones keep the
        # folder nex opened them in, e.g. a shell split off a file explorer.
        '[ "$PWD" = "$HOME" ] && cd "$HOME/nex"\n'
        "export HISTFILE=/dev/null\n"
        f"alias ssh='ssh -F {ssh_config}'\n"
        r"PS1='\[\e[1;35m\]nex\[\e[0m\] \[\e[2m\]on\[\e[0m\] \[\e[36m\] $(git branch --show-current)"
        r"\[\e[0m\] \[\e[1;32m\]❯\[\e[0m\] '" "\n"
        "clear\n"
    )


class Session:
    """`with Session(...) as s:` nex is up, filling a WIDTH x HEIGHT window drawn at SCALE."""

    def __init__(self, width: int, height: int, scale: int, wallpaper: Path, font_size: float = 14):
        self.width, self.height, self.scale = width, height, scale
        self.wallpaper, self.font_size = wallpaper.resolve(), font_size
        # Not in your home folder: its path would show in panes that print whole paths.
        self.tmp = Path(tempfile.mkdtemp(prefix="nex-demo-", dir="/var/tmp"))
        self.run_dir = self.tmp / "run"
        self.server = Server(self.tmp / "devhost")
        self.input: Input | None = None
        self.sway: subprocess.Popen | None = None
        self.log = (self.tmp / "log").open("w")

    def _spawn(self, cmd: list[str], **env: str) -> subprocess.Popen:
        full = {"PATH": "/usr/local/bin:/usr/bin:/bin", "LANG": "C.UTF-8", "SHELL": "/bin/bash",
                "HOME": str(self.tmp / "home"), "XDG_RUNTIME_DIR": str(self.run_dir),
                "XDG_CONFIG_HOME": str(self.tmp), "XDG_STATE_HOME": str(self.tmp / "state"), **env}
        prefix = shlex.split(os.environ.get("DEMO_PREFIX", ""))
        return subprocess.Popen([*prefix, "env", "-i", *(f"{k}={v}" for k, v in full.items()), *cmd],
                                cwd=self.tmp / "home", stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log)

    def __enter__(self) -> "Session":
        try:
            self._start()
        except BaseException:
            self.log.flush()
            print((self.tmp / "log").read_text()[-3000:], file=sys.stderr)
            self.__exit__()
            raise
        return self

    def _start(self) -> None:
        for d in ("run", "home", "state", "host"):
            (self.tmp / d).mkdir(mode=0o700)
        self.server.start()
        write_config(self.tmp, self.server.ssh_config(self.tmp / "ssh"), self.font_size)
        self.repo = clone_repo(self.tmp / "home")
        shutil.copy(REPO / "target" / HOST_TRIPLE / "release" / "nex-host",
                    self.tmp / "host" / f"nex-host-{HOST_TRIPLE}")
        config = self.tmp / "sway.conf"
        config.write_text(
            f"output HEADLESS-1 mode --custom {self.width * self.scale}x{self.height * self.scale}@60Hz "
            f"scale {self.scale}\n"
            f"output HEADLESS-1 bg {self.wallpaper} fill\n"
            "xwayland disable\ndefault_border none\ndefault_floating_border none\n")
        self.sway = self._spawn(["sway", "-c", str(config)], WLR_BACKENDS="headless", WLR_LIBINPUT_NO_DEVICES="1")
        self.display = self._wait(lambda: next((p for p in self.run_dir.glob("wayland-*")
                                                if p.suffix != ".lock"), None), "sway")
        self.ipc = self._wait(lambda: next(self.run_dir.glob("sway-ipc.*"), None), "sway")
        time.sleep(0.5)
        self.input = Input(str(self.display), self.width, self.height)
        self.input.move(self.width - 2, self.height - 2)
        self._spawn([str(REPO / "target/release/nex")], WAYLAND_DISPLAY=self.display.name,
                    NEX_HOST_DIR=str(self.tmp / "host"))
        rect = self._wait(self._window, "nex's window")["rect"]
        if (rect["width"], rect["height"]) != (self.width, self.height):
            raise SystemExit(f"nex's window is {rect}, not {self.width}x{self.height}")
        time.sleep(2.0)                          # first shell and prompt

    def _wait(self, ready, what: str):
        for _ in range(100):
            if found := ready():
                return found
            time.sleep(0.1)
        raise SystemExit(f"{what} never appeared")

    def _window(self) -> dict | None:
        out = subprocess.run(["swaymsg", "-s", str(self.ipc), "-t", "get_tree"], capture_output=True, text=True)
        nodes = [json.loads(out.stdout)] if out.returncode == 0 else []
        while nodes:
            node = nodes.pop()
            if node.get("app_id"):
                return node
            nodes += node.get("nodes", []) + node.get("floating_nodes", [])
        return None

    def grab(self, kind: str = "ppm") -> bytes:
        """The window now, as an image file's bytes (without the pointer)."""
        env = {**os.environ, "XDG_RUNTIME_DIR": str(self.run_dir), "WAYLAND_DISPLAY": self.display.name}
        return subprocess.run(["grim", "-t", kind, "-"], check=True, capture_output=True, env=env).stdout

    def __exit__(self, *_exc) -> None:
        if self.input:
            self.input.close()
        for ipc in self.run_dir.glob("sway-ipc.*"):
            subprocess.run(["swaymsg", "-s", str(ipc), "exit"], capture_output=True)
        self.server.stop()
        # Whatever is left was started from the throwaway folder.
        subprocess.run(["pkill", "-KILL", "-f", str(self.tmp)], capture_output=True)
        self.log.close()
        time.sleep(0.3)
        shutil.rmtree(self.tmp, ignore_errors=True)
