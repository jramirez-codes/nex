"""The scripted session record.py plays, one function per website clip.

Every scene starts and ends on the same footing: a single tab, focused on a shell, so they
can be reordered or recorded on their own. `d.mark` brackets the part that becomes the clip;
make_gifs.py names each GIF after it.
"""

from pathlib import Path

CTRL_SHIFT, CTRL_ALT = "CTRL_SHIFT", "CTRL_ALT"


def folders_before(repo: Path, name: str) -> int:
    """How many rows the explorer lists above the repo's folder `name` (folders come first,
    by name, hidden ones left out): the Down presses that reach it from the top row."""
    folders = sorted(p.name for p in repo.iterdir() if p.is_dir() and not p.name.startswith("."))
    return folders.index(name)


def close_others(d) -> None:
    """Back to one tab with one fresh shell: open a new tab, then close every pane of the
    first one (whatever is running in them). Assumes the scene's panes are all in tab 1."""
    d.key("T", CTRL_SHIFT, after=0.6)
    d.key("1", "ALT", after=0.3)
    for _ in range(d.extra_panes + 1):
        d.key("W", CTRL_SHIFT, after=0.35)
    d.extra_panes = 0
    d.wait(0.6)


def tour(d) -> None:
    """Hero: a pane per program, the header deck turning as focus moves, tabs gliding."""
    d.extra_panes = 0
    d.mark("tour", "start")
    d.wait(0.8)
    d.type("git log --oneline -8", after=1.0)
    d.key("O", CTRL_SHIFT, after=0.9)            # split right: btop gets the full-height column
    d.extra_panes += 1
    for _ in range(3):                           # zoom this pane out so all of btop fits
        d.key("minus", "CTRL", after=0.25)
    d.type("btop", after=2.2)
    d.key("Left", CTRL_ALT, after=0.6)
    d.key("E", CTRL_SHIFT, after=0.9)            # split the left pane down
    d.extra_panes += 1
    d.type("nvim src/main.rs", after=1.8)
    # Walk focus around the panes: the tab header's pane-icon deck turns with it.
    d.key("Right", CTRL_ALT, after=1.1)
    d.key("Left", CTRL_ALT, after=1.1)
    d.key("Up", CTRL_ALT, after=1.1)
    d.key("Right", CTRL_ALT, after=1.2)
    # A second tab, then back and forth: the glass pill glides between them, and each tab's
    # panes glide out as the other's glide in.
    d.key("T", CTRL_SHIFT, after=1.0)
    d.type("tree -L 1 --dirsfirst src", after=1.6)
    d.key("1", "ALT", after=1.4)
    d.key("2", "ALT", after=1.4)
    d.key("1", "ALT", after=1.6)
    d.mark("tour", "end")
    d.key("2", "ALT", after=0.4)                  # close the second tab first
    d.key("W", CTRL_SHIFT, after=0.6)
    close_others(d)


def splits(d) -> None:
    """Spotlight 1: panes slide out of the seam as they split, zoom, resize and equalize,
    then close (collapsing and fading) back down to one."""
    d.extra_panes = 0
    d.mark("splits", "start")
    d.wait(0.6)
    d.type("git log --oneline --graph -12", after=0.8)
    d.key("O", CTRL_SHIFT, after=0.9)
    d.extra_panes += 1
    d.type("ls -lgG src", after=0.9)              # no owner: this is your account
    d.key("E", CTRL_SHIFT, after=0.9)
    d.extra_panes += 1
    d.type("nvim src/config/schema.rs", after=1.6)
    d.key("Return", CTRL_SHIFT, after=1.6)       # zoom it
    d.key("Return", CTRL_SHIFT, after=1.2)       # and back
    for _ in range(3):
        d.key("Left", "CTRL_SHIFT_ALT", after=0.25)  # grow the right column
    d.wait(0.8)
    d.key("equal", "CTRL_SHIFT_ALT", after=1.2)  # equalize
    d.key("Up", CTRL_ALT, after=0.9)             # focus fades across to ls...
    d.key("Left", CTRL_ALT, after=0.9)           # ...and to git log
    d.key("Right", CTRL_ALT, after=0.6)
    d.key("W", CTRL_SHIFT, after=1.0)            # close ls: nvim grows into its space
    d.key("W", CTRL_SHIFT, after=1.4)            # close nvim: back to one pane
    d.extra_panes -= 2
    d.mark("splits", "end")
    close_others(d)


def explorer(d) -> None:
    """Spotlight 2: Ctrl+E file explorer, browse, multi-select, grid view, shell in a folder."""
    d.extra_panes = 0
    d.mark("explorer", "start")
    d.wait(0.6)
    d.type("git status --short", after=0.8)
    d.key("E", "CTRL", after=1.4)                # explorer splits off, at the shell's folder
    d.extra_panes += 1
    for _ in range(folders_before(d.repo, "src")):       # down the repo's folders to src
        d.key("Down", after=0.18)
    d.key("Return", after=1.0)                   # into src/
    for _ in range(sum(p.is_dir() for p in (d.repo / "src").iterdir()) - 1):
        d.key("Down", after=0.08)                # past its folders: the marks go on files
    d.key("Down", after=0.3)
    d.key("space", after=0.3)
    d.key("Down", after=0.3)
    d.key("space", after=0.3)
    d.key("Down", after=0.3)
    d.key("space", after=1.0)                    # three files marked
    d.key("G", CTRL_SHIFT, after=1.6)            # grid view
    d.key("G", CTRL_SHIFT, after=1.0)            # list view
    d.key("E", CTRL_SHIFT, after=1.0)            # split a shell off the explorer, in src/
    d.extra_panes += 1
    d.type("ls --color=always", after=1.8)
    d.mark("explorer", "end")
    close_others(d)


def search(d) -> None:
    """Spotlight 3: scrollback search highlighting every match, stepping through them."""
    d.extra_panes = 0
    d.mark("search", "start")
    d.wait(0.6)
    d.type("git log --oneline -60", after=1.0)
    d.key("F", CTRL_SHIFT, after=0.6)
    d.type("pane", enter=False, after=1.0)
    for _ in range(4):
        d.key("Return", after=0.7)
    d.wait(0.6)
    d.key("Escape", after=0.8)
    d.mark("search", "end")
    close_others(d)


def leave_ssh(d, panes: int) -> None:
    """Back to one tab with one local shell after a scene that ran over ssh: walk to the
    leftmost pane (the one ssh was typed in), stop whatever runs there and `exit` back to the
    local shell, so the tab close_others opens from it is local too. `panes` is how many
    panes the tab has besides that one."""
    for _ in range(panes + 1):
        d.key("Left", CTRL_ALT, after=0.2)
    d.key("C", "CTRL", after=0.4)
    d.type("exit", after=1.0)
    d.extra_panes = panes
    close_others(d)


def agents(d) -> None:
    """Agents section: the stub pipeline starts over ssh (the promo's setup, see agents/),
    Ctrl+Shift+A opens the Agents pane, the run's team opens to show its stages, and Enter
    jumps into one of its helpers, in a tab of its own. The "server" is reset afterwards so the
    promo starts from a clean run."""
    d.extra_panes = 0
    # Off the clip: into the "server" (devhost.py's sshd, on this machine).
    d.type("ssh devbox", after=2.5)
    d.mark("agents", "start")
    d.wait(0.3)
    d.type("nex-host pipe demo 'add stats, search and export'", after=1.2)
    d.key("A", CTRL_SHIFT, after=1.5)            # the Agents pane splits off, focused
    d.wait(1.5)                                  # the pipeline card: its segmented progress bar
    d.key("Down", after=0.4)                     # onto the run
    d.key("space", after=1.0)                    # open its team
    d.wait(5.0)                                  # the builders at work, then export asks: orange
    for k in ("Down", "Down", "Down", "Down", "Up", "Up"):
        d.key(k, after=0.7)                      # the glass glides from card to card
    d.key("Return", after=2.0)                   # ...and into that agent, in a new tab
    d.key("1", "ALT", after=2.0)                 # back: the tab switch glides the glass too
    d.mark("agents", "end")
    d.key("2", "ALT", after=0.6)
    d.key("W", CTRL_SHIFT, after=0.8)            # close the helper's tab (the agent runs on)
    leave_ssh(d, panes=1)                        # Ctrl+C stops `nex-host pipe`, then exit
    d.server.reset()


def ssh(d) -> None:
    """SSH section: `ssh devbox`, a split right that opens on the same host and folder, then
    Files (Ctrl+E) on the host with a file marked, its Properties (Alt+Enter), which on a host
    offer Download (to Downloads here), then Changes (Ctrl+G) on the host.
    The demo repo has an uncommitted change for Changes to show. The login itself is off the
    clip, as in the promo: the remote shell's prompt is tidy and says where it is (OSC 7), so
    the split follows to the same folder."""
    d.extra_panes = 0
    d.type("ssh devbox", after=2.5)
    d.mark("ssh", "start")
    d.wait(0.4)
    d.type("git status --short", after=1.2)
    d.key("O", CTRL_SHIFT, after=1.6)            # split right: same host, same folder
    d.type("pwd", after=1.2)
    d.key("E", "CTRL", after=1.6)                # Files, on the host
    for k in ("Down", "Down", "space"):
        d.key(k, after=0.3)
    d.wait(0.8)
    d.key("Return", "ALT", after=2.0)            # its Properties, with Download on an ssh host
    d.key("Escape", after=0.6)                   # (the button takes a tap or click, not keys)
    d.key("Left", CTRL_ALT, after=0.3)           # back to the right-hand ssh pane...
    d.key("Left", CTRL_ALT, after=0.3)           # ...and the first one
    d.key("G", "CTRL", after=1.4)                # Changes, on the host
    d.key("Down", after=0.4)
    d.key("Return", after=2.0)                   # a file's diff
    d.mark("ssh", "end")
    leave_ssh(d, panes=3)


def promo(d) -> None:
    """Social post and site hero: every built-in in one quick pass. A pipeline of agents
    (stub agents, see agents/) starts over ssh first, so it works on while the rest plays:
    the Agents pane opens, narrows and is pinned; a new tab follows ssh to the same folder
    and opens the Changes pane; another splits off a file explorer; then, from the pinned
    pane (it is on every tab), the run's team opens and Enter on a helper jumps into that
    agent: its own prompt in a new tab, its row marked as the one on screen. The clip never
    goes back to the shell `nex-host pipe` runs in. The "server" has the demo repo (with an
    uncommitted change for Changes)."""
    d.extra_panes = 0
    # Off the clip: into the "server" (devhost.py's sshd, on this machine).
    d.type("ssh devbox", after=2.5)
    d.mark("promo", "start")
    d.mark("hero", "start")                      # the same span, real time, for the site's hero
    d.wait(0.3)
    d.type("nex-host pipe demo 'add stats, search and export'", after=0.8)
    d.key("A", CTRL_SHIFT, after=0.5)            # the Agents pane splits off, focused
    for _ in range(5):                           # narrow it to a quarter of the width
        d.key("Right", "CTRL_SHIFT_ALT", after=0.08)
    d.key("P", CTRL_SHIFT, after=0.8)            # pin it: it follows to every tab
    d.key("Left", CTRL_ALT, after=0.2)           # back to the ssh pane...
    d.key("T", CTRL_SHIFT, after=1.2)            # ...so the new tab opens on the server, here
    d.key("G", "CTRL", after=1.0)                # the Changes pane: what git sees changed
    d.key("Down", after=0.4)
    d.key("Return", after=1.1)                   # its diff (a narrow pane shows one at a time)
    d.key("Left", CTRL_ALT, after=0.2)           # back to the shell
    d.key("T", CTRL_SHIFT, after=1.0)            # another tab on the server
    d.key("E", "CTRL", after=0.9)                # a file explorer splits off at its folder
    for k in ("Down", "space", "Down", "space"):
        d.key(k, after=0.15)
    d.wait(0.8)
    d.key("Right", CTRL_ALT, after=0.3)          # into the pinned Agents pane
    d.key("Down", after=0.3)
    d.key("space", after=1.4)                    # open the team: plan, builders, merge
    d.key("Down", after=0.5)                     # its first helper...
    d.key("Down", after=0.5)                     # ...the next (the glass glides)...
    d.key("Return", after=3.0)                   # ...and into that agent
    d.mark("hero", "end")
    d.mark("promo", "end")
    # No way back to one tab from here worth scripting, so promo stays last: record.py
    # closes the window and ends the run's agents.


SCENES = [tour, splits, explorer, search, agents, ssh, promo]  # promo last: it doesn't tidy up
