"""The trailer's shots: each is filmed on its own, in a fresh session, by driving nex with keys
and the pointer. trailer.py says how they are cut together.

A shot marks the moments the edit lines up with the music (`d.mark(shot, moment)`); what comes
before its "start" is setup and never shown. Coordinates are the window's logical pixels
(trailer.WINDOW).
"""

import json
import subprocess

from scenes import CTRL_ALT, CTRL_SHIFT, folders_before

FAST = 0.028  # seconds a character, typed on camera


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
    d.log_in(after=0.5, delay=0.04)
    d.mark("ssh", "in")
    shown = d.prompts()
    d.key("O", CTRL_SHIFT)
    d.wait_for_prompt(shown, after=0.5)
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
    d.log_in()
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
    d.log_in()
    d.wait_for_host()
    d.mark("agents", "start")
    d.wait(0.2)
    d.type("nex-host pipe demo 'add stats, search and export'", after=0.5, delay=FAST)
    d.mark("agents", "pane")
    d.key("A", CTRL_SHIFT, after=0.9)
    d.key("Down", after=0.3)
    d.key("space", after=0.8)
    d.mark("agents", "team")
    d.wait_for_agents("stats", "search", "export")
    d.mark("agents", "building")
    d.wait(1.2)
    d.mark("agents", "walk")
    for _ in range(3):
        d.key("Down", after=0.45)
    d.mark("agents", "jump")
    d.key("Return", after=2.5)
    d.mark("agents", "end")


RELEASE = """Stats, search and export, one PR each.

- [x] `stats` command
- [ ] `search` command
- [ ] `export` to CSV

## Before the tag

```sh
python3 -m unittest
python3 -m app.cli ls
```
"""


PLANS = {  # the last one edited is listed first
    "Export": "\n- [ ] One row for each todo\n",
    "Stats": "\n- [x] Count what is done and what is left\n",
    "Release 0.3": RELEASE,
}
# Where the notes shot points: a folder and a note in the Agents pane, the note's Run button,
# and an empty spot of a line the agent changes.
FOLDER_ROW, NOTE_ROW, RUN_BUTTON, EDITED_LINE = (970, 263), (980, 309), (682, 390), (620, 232)


def notes(d) -> None:
    """The project's notes, in folders, beside the agent that keeps them: it ticks a box and adds
    a line, which light up, and the note's Run button runs the tests in a new tab."""
    home = d.server.home
    claude = home / ".demo-bin" / "claude"
    claude.write_text(f"#!/bin/sh\nexec {d.server.repo}/.nex/stub-agent notes 1\n")
    claude.chmod(0o755)
    d.log_in()
    d.wait_for_host()
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    folder = d.server.repo / ".nex" / "notes"
    for title, text in PLANS.items():
        for args in (["new", title], ["edit", title, "--append", "-"]):
            subprocess.run([home / ".nex/bin/nex-host", "note", *args], cwd=d.server.repo, env=env, check=True,
                           input=text, text=True, capture_output=True)
    (folder / "plans").mkdir()  # `nex-host note` has no command that makes a folder
    index = json.loads((folder / "index.json").read_text())
    for name in [n for n in index["notes"]]:
        (folder / name).rename(folder / "plans" / name)
        index["notes"][f"plans/{name}"] = index["notes"].pop(name)
    (folder / "index.json").write_text(json.dumps(index))
    d.type("nex-host run --name release -- claude", after=1.2)
    d.key("A", CTRL_SHIFT, after=0.8)
    for _ in range(3):
        d.key("Right", "CTRL_SHIFT_ALT", after=0.08)
    d.key("P", CTRL_SHIFT, after=0.5)
    d.key("Down", after=0.3)
    d.key("space", after=1.2)
    d.glide(*FOLDER_ROW, 0.3)
    d.click(after=0.8)  # the folder starts out open
    d.glide(FOLDER_ROW[0] - 300, FOLDER_ROW[1] + 300, 0.3)
    d.wait(1.0)
    d.mark("notes", "start")
    d.wait(0.2)
    d.glide(*FOLDER_ROW, 0.7)
    d.click(after=0.7)
    d.mark("notes", "folder")
    d.glide(*NOTE_ROW, 0.5)
    d.click(after=1.2)
    d.mark("notes", "open")
    (home / ".demo-go").touch()
    d.wait_for_change(*EDITED_LINE)  # nex asks the server for changes every few seconds
    d.mark("notes", "edited")
    d.wait(1.3)
    d.glide(*RUN_BUTTON, 0.8)
    d.mark("notes", "run")
    shown = d.prompts()
    d.click()
    d.wait_for_prompt(shown + 1, after=2.0)  # one before the commands, one after
    d.mark("notes", "end")


SHOTS = [splits, search, files, changes, ssh, agents, notes]
