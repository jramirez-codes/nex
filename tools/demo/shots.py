"""The trailer's shots: each is filmed on its own, in a fresh session, by driving nex with keys
and the pointer. trailer.py says how they are cut together.

A shot marks the moments the edit lines up with the music (`d.mark(shot, moment)`); what comes
before its "start" is setup and never shown. Coordinates are the window's logical pixels
(trailer.WINDOW).
"""

import shutil
import subprocess

from scenes import CTRL_ALT, CTRL_SHIFT
from session import REPO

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


def ssh(d) -> None:
    """Plain ssh, then a split that lands on the same server and folder, and Files there."""
    d.mark("ssh", "start")
    d.wait(0.2)
    d.log_in(after=0.5, delay=0.04)
    d.mark("ssh", "in")
    shown = d.prompts()
    d.key("O", CTRL_SHIFT)
    d.wait_for_prompt(shown, after=0.6)
    d.mark("ssh", "files")
    d.key("E", "CTRL")
    d.wait_until(lambda: blue(d.pixel(*FIRST_FILE)), "Files' first row selected", most=10)  # listed, over ssh
    d.wait(0.8)
    d.mark("ssh", "listed")
    d.wait(1.5)
    d.mark("ssh", "end")


# What the agent of `changes` does, in two goes: (file, old, new). team-agent's `ls` says the same.
FIRST_EDIT = [("app/cli.py", "{name:<10}", "{name:<12}"),
              ("app/commands/ls.py", "    for t in store.load():\n",
               '    """What is left first, then what is done."""\n'
               '    todos = sorted(store.load(), key=lambda t: t["done"])\n    for t in todos:\n')]
SECOND_EDIT = [("app/commands/ls.py", "    return 0",
                """    print(f"{sum(not t['done'] for t in todos)} left of {len(todos)}")\n    return 0""")]
# Changes' second row: its icon.
SECOND_FILE = (414, 198)
# Where the two edits of ls.py show in the diff: on a line the first adds, and on the one the second adds.
FIRST_LINE, SECOND_LINE = (645, 333), (645, 399)
# In Files, right of its first row's name.
FIRST_FILE = (1100, 127)


def blue(pixel: tuple[int, ...]) -> bool:  # Driver.pixel's are blue, green, red
    return pixel[0] > pixel[2] + 25


def green(pixel: tuple[int, ...]) -> bool:
    return pixel[1] > max(pixel[0], pixel[2]) + 4


def stand_in(d, role: str) -> None:
    """`claude` on the server is agents/team-agent as `role`."""
    agent = d.server.repo / ".nex" / "team-agent"
    shutil.copy(REPO / "tools" / "demo" / "agents" / "team-agent", agent)
    claude = d.server.home / ".demo-bin" / "claude"
    claude.write_text(f"#!/bin/sh\nexec {agent} {role}\n")
    claude.chmod(0o755)


def write(d, edits: list[tuple[str, str, str]]) -> None:
    for file, old, new in edits:
        path = d.server.repo / file
        text = path.read_text()
        if old not in text:
            raise SystemExit(f"{file} has no {old!r}: update shots.FIRST_EDIT and SECOND_EDIT")
        path.write_text(text.replace(old, new, 1))


def changes(d) -> None:
    """Ctrl+G: the diff on the server, growing beside the agent that writes it."""
    stand_in(d, "ls")
    # Only the agent's changes are to be listed: what it says and what git says then agree.
    git = ["git", "-c", "user.name=demo", "-c", "user.email=demo@example.com"]
    subprocess.run([*git, "add", "app", "NOTES.md"], cwd=d.server.repo, check=True)
    subprocess.run([*git, "commit", "-qm", "--version"], cwd=d.server.repo, check=True)
    d.log_in()
    d.wait_for_host()
    d.type("nex-host run --name ls -- claude", after=0.8)
    d.key("G", "CTRL", after=0.9)
    for _ in range(4):
        d.key("Left", "CTRL_SHIFT_ALT", after=0.05)
    d.wait(0.5)
    before = d.pixel(*SECOND_FILE)
    write(d, FIRST_EDIT)
    d.cue("edit")
    d.wait_for_change(*SECOND_FILE, before=before)  # nex asks the server every few seconds
    d.wait(0.5)
    d.key("Down", after=0.6)
    d.wait_until(lambda: green(d.pixel(*FIRST_LINE)), "the first edit's diff", most=10)
    d.wait(0.8)
    d.mark("changes", "start")
    d.wait(1.0)
    d.mark("changes", "edit")
    write(d, SECOND_EDIT)
    d.cue("more")
    d.wait_until(lambda: green(d.pixel(*SECOND_LINE)), "the second edit's diff", most=10)
    d.mark("changes", "diff")
    d.wait(2.4)
    d.mark("changes", "end")


# Where the team's shots point: the chevron of the team's card, its first agent and its note, and
# an empty spot of the pane.
CHEVRON, FIRST_ROW, NOTE_ROW, ASIDE = (1151, 158), (760, 255), (760, 494), (1000, 690)
# In the pane beside it: a spot below a terminal's text, the end of the note's last item, a line of
# the note the agent changes (past its text), and the note's Run button.
IN_TERMINAL, LAST_ITEM, EDITED_LINE, RUN_BUTTON = (330, 520), (480, 283), (550, 257), (506, 439)
ITS_BADGE = (678, 389)  # of the agent that asked, once it's answered
TICKED_BOX = (57, 204)  # of the note's first task, done from the start


def team(d) -> None:
    """The trailer's team (agents/team.toml), started by `claude` in this pane, and at work."""
    stand_in(d, "lead")
    (d.server.repo / ".nex" / "pipelines" / "team.toml").write_text(
        (REPO / "tools" / "demo" / "agents" / "team.toml").read_text()
        .replace("@AGENT@", str(d.server.repo / ".nex" / "team-agent")))
    d.log_in()
    d.wait_for_host()
    d.type("nex-host run --name release -- claude", after=0)
    d.wait_for_agents("stats", "search", "export")


def open_card(d) -> None:
    """The Agents pane, with the team's card open."""
    d.key("A", CTRL_SHIFT, after=0.8)
    d.key("P", CTRL_SHIFT, after=0.8)  # pinned: it stays beside whatever opens
    d.glide(*CHEVRON, 0.3)
    d.click(after=0.5)
    d.glide(*ASIDE, 0.3)
    d.wait(2.0)  # the card has opened, and the pointer faded out


def agents(d) -> None:
    """A team at work in the Agents pane: its agents message each other, one asks something, and a
    click on its card leads to its terminal, to answer it there."""
    team(d)
    open_card(d)
    d.cue("talk")
    d.wait(0.4)
    d.mark("agents", "start")
    d.wait(3.6)
    d.mark("agents", "ask")
    d.cue("ask")
    d.wait(0.7)
    d.glide(*FIRST_ROW, 0.7)  # whoever needs you comes first
    d.mark("agents", "jump")
    d.click(after=0.2)
    d.glide(*IN_TERMINAL, 0.6)
    d.type("only when needed", after=0.3, delay=0.05)
    d.mark("agents", "answered")
    # Its badge is green again after a moment, and breathes: at its brightest it can't be missed.
    d.wait_until(lambda: green(p := d.pixel(*ITS_BADGE)) and p[1] > 180, "export's badge at work again", most=10)
    d.mark("agents", "working")
    d.wait(1.5)
    d.mark("agents", "end")


RELEASE = """Stats, search and export, one PR each.

- [x] Pick three commands
- [ ] Plan who builds what
- [ ] `export` to CSV
- [ ] The README names all three

## Before the tag

```sh
python3 -m unittest
python3 -m app.cli ls
```
"""


MY_LINE = "Thank everyone who tested it"


def notes(d) -> None:
    """The project's note, opened from the card of the agent that leads the team: the agent ticks a
    box in it while someone types a line there, and its Run button runs the tests in a new tab."""
    home = d.server.home
    team(d)
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    subprocess.run([home / ".nex/bin/nex-host", "note", "new", "Release 0.2", "-"], cwd=d.server.repo, env=env,
                   check=True, input=RELEASE, text=True, capture_output=True)
    d.wait(3)  # until nex has seen it
    open_card(d)
    d.cue("talk")
    d.mark("notes", "start")
    d.glide(*NOTE_ROW, 0.8)
    before = d.pixel(*TICKED_BOX)
    d.click(after=0.9)
    d.wait_for_change(*TICKED_BOX, before=before)  # on a busy machine the note takes longer to show
    d.mark("notes", "open")
    d.cue("note")
    before = d.pixel(*EDITED_LINE)
    d.glide(*LAST_ITEM, 0.6)
    d.click(after=0.15)
    d.key("Return", after=0.15)
    d.mark("notes", "type")
    d.type(MY_LINE, enter=False, after=0, delay=0.07)
    d.mark("notes", "typed")
    d.wait_for_change(*EDITED_LINE, before=before)
    d.wait(0.8)
    d.glide(*RUN_BUTTON, 0.8)
    d.mark("notes", "run")
    shown = d.prompts()
    d.click()
    d.wait_for_prompt(shown + 1, after=2.0)  # one before the commands, one after
    d.mark("notes", "end")
    text = (d.server.repo / ".nex" / "notes" / "release-0-2.md").read_text()
    if lost := [line for line in (MY_LINE, "- [x] Plan", "quoting only when needed") if line not in text]:
        raise SystemExit(f"the note lost {lost}")


SHOTS = [agents, notes, changes, ssh, splits, search]
