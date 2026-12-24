"""The trailer's shots: each is filmed on its own, in a fresh session, by driving nex with keys
and the pointer. trailer.py says how they are cut together.

A shot marks the moments the edit lines up with the music (`d.mark(shot, moment)`); what comes
before its "start" is setup and never shown. Coordinates are the window's logical pixels
(trailer.WINDOW).
"""

import subprocess

from scenes import CTRL_ALT, CTRL_SHIFT, folders_before

FAST = 0.028  # seconds a character, typed on camera


def ssh_in(d) -> None:
    """Log in to the "server", off camera."""
    d.type("ssh devbox", after=2.2)


def splits(d) -> None:
    """One shell becomes three panes; one is zoomed; a second tab glides in and out."""
    d.type("git short -14", after=0.8)
    d.mark("splits", "start")
    d.wait(0.3)
    d.key("O", CTRL_SHIFT, after=0.55)
    d.type("btop", after=0.9, delay=FAST)
    d.key("Left", CTRL_ALT, after=0.15)
    d.mark("splits", "down")
    d.key("E", CTRL_SHIFT, after=0.55)
    d.type("nvim +60 src/jobs.rs", after=0.9, delay=FAST)
    d.mark("splits", "zoom")
    d.key("Return", CTRL_SHIFT, after=1.0)
    d.key("Return", CTRL_SHIFT, after=0.9)
    d.mark("splits", "end")


def search(d) -> None:
    """Scrollback search: every match lights up, Enter steps through them."""
    d.type("git log --oneline -80", after=0.8)
    d.mark("search", "start")
    d.key("F", CTRL_SHIFT, after=0.45)
    d.type("pane", enter=False, after=0.5, delay=0.06)
    for _ in range(3):
        d.key("Return", after=0.45)
    d.wait(0.5)
    d.mark("search", "end")


def files(d) -> None:
    """Ctrl+E: the file explorer, into src, three files marked, then the grid."""
    d.type("ls", after=0.5)
    d.mark("files", "start")
    d.wait(0.2)
    d.key("E", "CTRL", after=0.8)
    for _ in range(folders_before(d.repo, "src")):
        d.key("Down", after=0.06)
    d.wait(0.15)
    d.key("Return", after=0.6)
    d.mark("files", "inside")
    for _ in range(sum(p.is_dir() for p in (d.repo / "src").iterdir())):
        d.key("Down", after=0.03)
    for _ in range(3):
        d.key("space", after=0.12)
        d.key("Down", after=0.12)
    d.wait(0.3)
    d.mark("files", "grid")
    d.key("G", CTRL_SHIFT, after=1.4)
    d.mark("files", "end")


def ssh(d) -> None:
    """Plain ssh, then a split that lands on the same server and folder, and Files there."""
    d.mark("ssh", "start")
    d.wait(0.2)
    d.type("ssh devbox", after=1.1, delay=0.04)
    d.mark("ssh", "in")
    d.key("O", CTRL_SHIFT, after=1.1)
    d.type("git status --short", after=0.5, delay=FAST)
    d.mark("ssh", "files")
    d.key("E", "CTRL", after=1.5)
    d.mark("ssh", "end")


CHANGES = {
    "app/commands/ls.py": [
        ("    for t in store.load():\n",
         '    """What is left first, then what is done."""\n'
         '    todos = sorted(store.load(), key=lambda t: t["done"])\n    for t in todos:\n'),
        ("    return 0", """    print(f"{sum(not t['done'] for t in todos)} left of {len(todos)}")\n    return 0""")],
    "app/cli.py": [("{name:<10}", "{name:<12}")],
}


def changes(d) -> None:
    """Ctrl+G: what git sees changed, file by file, on the server."""
    for file, edits in CHANGES.items():
        path = d.server.repo / file
        text = path.read_text()
        for old, new in edits:
            if old not in text:
                raise SystemExit(f"{file} has no {old!r}: update shots.CHANGES")
            text = text.replace(old, new, 1)
        path.write_text(text)
    ssh_in(d)
    d.type("git status --short", after=0.5)
    d.mark("changes", "start")
    d.wait(0.2)
    d.key("G", "CTRL", after=0.9)
    for _ in range(4):
        d.key("Left", "CTRL_SHIFT_ALT", after=0.05)
    d.mark("changes", "diff")
    d.wait(0.7)
    d.key("Down", after=1.0)
    d.key("Down", after=1.2)
    d.mark("changes", "end")


def agents(d) -> None:
    """A pipeline of agents, watched in the Agents pane, and a jump into one of them."""
    ssh_in(d)
    d.mark("agents", "start")
    d.wait(0.2)
    d.type("nex-host pipe demo 'add stats, search and export'", after=0.5, delay=FAST)
    d.mark("agents", "pane")
    d.key("A", CTRL_SHIFT, after=0.9)
    d.key("Down", after=0.3)
    d.key("space", after=0.8)
    d.mark("agents", "team")
    d.wait(6.0)
    d.mark("agents", "walk")
    for _ in range(3):
        d.key("Down", after=0.45)
    d.mark("agents", "jump")
    d.key("Return", after=2.5)
    d.mark("agents", "end")


NOTE = """Stats, search and export, one PR each.

- [x] `stats` command
- [ ] `search` command
- [ ] `export` to CSV

## Before the tag

```sh
python3 -m unittest
python3 -m app.cli ls
```
"""


def notes(d) -> None:
    """The project's note, open beside the agent that keeps it: the agent ticks a box and adds
    a line while it is on screen."""
    home = d.server.home
    claude = home / ".demo-bin" / "claude"
    claude.write_text(f"#!/bin/sh\nexec {d.server.repo}/.nex/stub-agent notes 1\n")
    claude.chmod(0o755)
    ssh_in(d)
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    for args in (["new", "Release 0.3"], ["edit", "release-0-3.md", "--append", "-"]):
        subprocess.run([home / ".nex/bin/nex-host", "note", *args], cwd=d.server.repo, env=env, check=True,
                       input=NOTE, text=True, capture_output=True)
    d.type("nex-host run --name release -- claude", after=1.2)
    d.key("A", CTRL_SHIFT, after=0.8)
    for _ in range(3):
        d.key("Right", "CTRL_SHIFT_ALT", after=0.08)
    d.key("P", CTRL_SHIFT, after=0.5)
    d.key("Down", after=0.3)
    d.key("space", after=0.8)
    d.mark("notes", "start")
    d.wait(0.4)
    d.key("Down", after=0.25)
    d.key("Down", after=0.35)
    d.key("Return", after=1.2)
    d.mark("notes", "open")
    (home / ".demo-go").touch()
    d.wait(3.0)
    d.mark("notes", "end")


SHOTS = [splits, search, files, changes, ssh, agents, notes]
