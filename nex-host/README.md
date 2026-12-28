# nex-host

The small helper nex runs on your ssh hosts so coding agents (Claude Code, Codex, Pi,
OpenCode or any other program) **keep running after the pane they were started in closes**. Close the pane,
lose your wifi, or quit nex, and the agent keeps working on the server. Open it again and the
screen is redrawn where it left off.

It runs as your user. It needs no root, no system packages, and no config. Everything lives in
`~/.nex`:

```text
~/.nex/
  bin/nex-host     the program (nex installs it here; it's one static binary)
  run/             0700: only you can reach the daemon
    sock           the daemon's socket
    lock           held by the running daemon
    daemon.log     errors, if any
```

To remove it, run `rm -rf ~/.nex`.

## How it works

```text
nex (local)                                   server
───────────                                   ──────
Agents pane ◄── nex-host watch ◄───────────── nex-host daemon ── pty ── claude / codex
 "New agent" ── nex-host launch ────────────► │  (one per user, started on demand,
 click a card ─► ssh -t host nex-host attach ─► │   in its own session so ssh hanging
                 (the pane is the agent's       │   up doesn't reach it)
                  terminal)
```

- **daemon:** owns every agent's pty and process. It feeds the output into a terminal emulator
  (`alacritty_terminal`, the same one nex uses), so it always knows the agent's screen,
  scrollback, title, bell and modes. It exits about 30 s after its last agent has ended and
  nobody is connected, or as soon as none is running once a newer nex-host is installed (see
  [Building](#building)).
- **attach:** turns the pane into the agent's terminal. It sends a redraw first (scrollback,
  screen, colors, cursor, and modes such as bracketed paste, mouse and the kitty keyboard),
  then the live output. Keys and resizes go back to the agent. Closing the pane only ends the
  attach. If you attach from a second pane, it takes the agent over from the first one.
- **watch:** streams every agent as JSON lines whenever something changes (and every 15 s
  regardless), with a blank line every 2 s that nothing else is sent: nex counts a watch
  that's quiet for 7 s as a lost connection. For Claude Code it includes the status from its own session file
  (`~/.claude/sessions/<pid>.json`). A line also has `mail`: the messages sent in the last 5 s
  (at most 64), each with its id, sender, recipient, kind, verdict and time but never its text;
  nex's Agents pane runs a ball along the line between two agents for each. It's left out when
  there are none. The format is defined in [`src/proto/`](src/proto/),
  which nex shares.

## Sleeping

An idle Claude Code process holds about 200 MB, so the daemon puts agents to sleep that
nobody is using. Every 2 s it checks each agent, and puts one to sleep once it has been all of
these for `NEX_HOST_SLEEP_AFTER` (default `10m`; also `600`, `30s`, `1h`; `0` turns sleeping
off), set where the daemon starts:

- **a Claude Code agent,** started as `claude` itself (not a wrapper script) with no flag
  that resuming would drop. Every setting carries over when it wakes (`--model`,
  `--allowedTools`, `--disallowedTools`, `--system-prompt`, `--append-system-prompt`,
  `--mcp-config`, `--strict-mcp-config`, `--dangerously-skip-permissions` and the like): one
  with a flag nex-host doesn't know never sleeps, so it can't wake with fewer restrictions,
  and neither does one in print mode (`-p`), which ending would cut short.
  Codex, Pi and OpenCode agents, plain shells and pipelines never sleep: only Claude Code can be resumed into
  the same conversation.
- **idle,** as its status says.
- **detached:** no pane has been attached the whole time.
- **not running anything.** Claude Code can say it's idle while a background Bash command, a
  Monitor, a dev server or a watcher keeps running. Any process the agent started that sits in
  a process group other than the agent's own counts as work: Claude Code starts every Bash tool
  command in a session of its own, while the helpers it keeps for itself (MCP servers) stay in
  its group, so those don't count. Its idle time starts over when the last one ends.

To sleep, the daemon notes the agent's conversation id (from Claude Code's session file) and
the command that resumes it (`claude --resume <id>` and the flags it was started with, not
its first prompt), then ends the process (SIGTERM, then SIGKILL after 5 s; it's asleep once the process has
ended, even if something outside it still holds its terminal open). The agent stays
listed under the same id, name, parent, role and folder, as `sleeping`: it hasn't exited, so
`@parent`, `@children`, teams and pipelines still find it, and it still ends when its parent
does. To clients from before sleeping existed it reads as idle.

It wakes when it's wanted:

- **attaching a pane** (from the Agents pane or `nex-host attach`) restarts it in a new pty with
  the same environment (`NEX_AGENT_ID` and the rest), showing `waking…` until it draws;
- **a message for it** wakes it, waits until it's idle and ready (for up to a minute after
  it started), then types the message in as usual.

`nex-host read` shows its last screen without waking it. If resuming fails (the process ends
within 5 s), it's tried once more with `claude --continue` (the folder's latest conversation);
if that ends too, the agent has exited, as the daemon's log says. Messages waiting for it stay
in its mailbox.

A daemon with sleeping agents doesn't retire for a newer nex-host: the agents live in its
memory only, so a new daemon couldn't wake them (see [Building](#building)).

### Usage limits

Claude Code stopped by a usage limit continues by itself a minute or two after the limit
resets, but only while its process is alive. An agent that was put to sleep while limited is
continued by the daemon instead: 30 s after the reset it's woken and, once it's ready, told to
carry on with its task without repeating finished work. Agents that share a reset are woken 5 s
apart.

- The limit and its reset are read from the end of the conversation's transcript when the agent
  goes to sleep. Only one whose latest turn ended on a usage limit is continued, not one that was
  simply idle or stopped on another error. With no usable reset time, it's left asleep.
- It's told once per limit. The transcript is read again just before: an agent that has moved on
  since (you, a message or Claude Code's own timer got there first) isn't told, and one that hit
  the limit again is continued at the later reset.
- One you woke before the reset gets three and a half minutes after it to continue by itself. If
  it's still stopped then, the daemon tells it.
- One that hadn't slept when its limit reset is left to Claude Code's own timer, unless it goes to
  sleep within those three and a half minutes, before the timer had its chance.
- A limit that had already reset when the agent was started (an old conversation opened again) is
  ignored. One whose reset is still ahead, as after restoring a limited agent's pane, isn't.
- An agent held for one conversation and then found in another, because its own couldn't be
  resumed or you switched, is never continued in that other one: it may be another agent's.
- One that was woken but isn't ready for its message within 30 minutes is left as it is.
- A reset that passes while the computer is suspended is acted on when it's back.
- With `NEX_HOST_SLEEP_AFTER=0` nothing sleeps, so Claude Code's own timer does it all.

Agents started with `launch` run under your login shell (`$SHELL -l -c 'exec …'`), so they get
the `PATH` you'd have after logging in. Agents started with `run` get the environment of the
shell `run` was typed in.

## Using it by hand

```sh
nex-host run -- claude            # start an agent and show it here
nex-host launch --cwd ~/code/app -- codex   # start one in the background; prints its id
nex-host list                     # what's running
nex-host attach 3fa91c0e          # show it here; closing the terminal leaves it running
nex-host subagent 3fa91c0e a1b2   # follow one of its sub-agents (its transcript, read-only)
nex-host kill 3fa91c0e            # end it
nex-host forget 3fa91c0e          # drop an exited one from the list
nex-host savings [--json]         # symdex's token-savings dashboard
```

## The shim

`nex-host shim install` adds a few marked lines to `~/.bashrc` and `~/.zshrc` (and, for fish,
`~/.config/fish/conf.d/nex-host.fish`). They make `claude`, `codex`, `pi` and
`opencode` run through `nex-host run` (`nex-host run -- claude …`), but only when:

- the terminal is nex (`LC_TERMINAL=nex`, which nex sets and ssh passes on where the server
  accepts `LC_*`),
- the shell isn't already inside a nex-host session (`NEX_HOST` is set there), and
- `~/.nex/bin/nex-host` still exists.

`run` passes the shell's environment along, so the agent sees the same `PATH`, API keys and
other variables it would without the shim. `command claude` skips the shim. `nex-host shim
remove` takes it out, and `nex-host shim status` prints `on` or `off`. nex offers to install it
(see `ssh-agent-shim` in nex's config).

## Agents working together

Every agent nex-host starts knows who it is (`NEX_AGENT_ID`, `NEX_AGENT_NAME`) and can run
`nex-host` (its folder is put first on the agent's `PATH`). The daemon is their post office.
Everything they say to each other is a message: a task, a question (`ask`), an answer
(`reply`), a report (`done`) or a `note`. Each message goes in the recipient's mailbox
(`~/.nex/run/mail/`) and is typed into its input straight away, as a bracketed paste and
then Enter.

```sh
nex-host spawn reviewer --kind codex "Review the diff against PLAN.md. done --verdict approved|changes."
nex-host send reviewer --ask "Did you check the tests?"
nex-host done "Renamed foo to bar in 3 files" --verdict approved --files src/a.rs   # inside an agent
nex-host recv --from reviewer --kind done        # from a script or a shell
nex-host read reviewer --lines 40                # its screen, as text
nex-host ls                                      # a tree: each agent under the one that spawned it
```

A message reaches the agent as one XML block that makes sense on its own:

```text
<nex-message from="reviewer (b7c1d2e3)" id="m12" kind="done" verdict="changes" reply-to="m9">
<re>m9 (you → reviewer): Review the diff against PLAN.md</re>
Two issues: …
</nex-message>
```

- Its `kind` says what's expected.
- `verdict`, `files` and `pr` (`--pr 42` or a URL) are fields, not wording conventions.
- Long text is cut short. The whole of it goes in a file named in `<more path=…/>`.
- `task` and `ask` messages end with the exact command to answer with.
- It says it comes from an agent, so it's never mistaken for the user's say-so.

Delivery rules:

- An agent asking the user something (a permission prompt) doesn't get messages typed in.
  They wait in its mailbox until it's free (`--force` overrides).
- A message that a waiting `recv` matches goes to the `recv` instead of being typed in.
- Helpers end when the agent that spawned them does.
- An agent that exits without reporting sends a `done` with `verdict="failed"` on its way
  out.
- One that goes quiet for 45 s after working, without reporting, is reminded once. One stopped
  by a [usage limit](#usage-limits) isn't, until it has continued.
- Claude Code spawned this way may run `nex-host` commands without asking:
  `--allowedTools "Bash(nex-host:*)"`.

`nex-host skill` prints the manual for agents. `nex-host skill install` makes Claude Code
(`~/.claude/skills/nex/SKILL.md`), Codex (a marked block in `~/.codex/AGENTS.md`) and OpenCode
(`~/.config/opencode/skills/nex/SKILL.md`) find it on their own, and `skill remove` takes them
out. OpenCode's folder is `$OPENCODE_CONFIG_DIR`, else `$XDG_CONFIG_HOME/opencode`, when set.

### Pipelines

A pipeline is a list of stages in `.nex/pipelines/NAME.toml` (or
`~/.config/nex/pipelines/`). Each stage is an agent given a task, and its `done` report
feeds the stages after it:

```toml
worktree = true                       # one git worktree for the run
[[stage]]
name = "plan"
task = "Plan this: {task}. Write PLAN.md."
[[stage]]
name = "build"
task = "Implement PLAN.md. The plan in short: {plan}"
[[stage]]
name = "tests"
parallel = true                       # alongside the stage before it
task = "Write tests for what PLAN.md describes."
[[stage]]
name = "review"
kind = "codex"
task = "Review the diff. Finish with done --verdict approved|changes."
retry = { stage = "build", unless = "approved", max = 3 }
```

- `nex-host pipe feature "add --json to ls"` runs it in a session of its own and shows it.
  Add `--bg` to only start it. `nex-host pipe ls` lists the pipelines it can find.
- In a task, `{task}` is what the pipeline was run with, `{<stage>}` that stage's report,
  and `{<stage>.verdict}`, `{<stage>.files}` and `{<stage>.pr}` its fields. Anything else
  in braces stays as it is.
- At the top, `kind` is the agent stages run when they don't say (default `claude`), and
  `timeout` how long a stage may take, like `90m` (default `2h`). Time its agent spends stopped
  by a [usage limit](#usage-limits) doesn't count.
- The runner uses the same `spawn`, `send` and `recv` as any agent.
- When `retry` sends the run back, agents still running get the new task as a message, so
  they keep their context.
- `worktree = true` on a stage gives it a git worktree and branch of its own, so stages
  running in parallel don't edit one checkout.
- `command = ["prog", "arg"]` runs that program instead of `kind`'s; the task is typed in.
- `env = { NAME = "value" }` sets environment variables for that stage's agent, on top of the
  runner's, and so for anything it spawns.

#### Many builders, one merger, first come first served

A last stage with `each = true` is a queue: every report from the stages before it gets
in line in the order they arrive, and one agent of its own takes them one at a time, each
as a new task. Builders open PRs and report them with `done --pr N`; the first one done is
the first one reviewed and merged. Every report counts, not only a builder's first: a
re-report after a send-back, or a second PR, gets in line too.
`worktree = true` on the `each` stage gives the reviewer a checkout of its own to look at
each PR in:

```toml
[[stage]]
name = "build-a"
worktree = true
task = "Add --json to ls. Commit, push, open a PR, then: nex-host done \"<summary>\" --pr <number>"
[[stage]]
name = "build-b"
parallel = true
worktree = true
task = "…"
[[stage]]
name = "merge"
each = true
worktree = true
task = "Review PR {pr} from {from}: {report}. Merged before it: {merged}. Merge it and report approved, or report changes saying what to fix."
```

- An `each` stage's task can use `{from}`, `{report}`, `{pr}`, `{files}` and `{merged}`.
- When it reports `changes` (a conflict, a failing check), that goes back to the builder
  as a new task. The builder is still running, so it keeps its context. Its next report
  joins the back of the line. After three send-backs it counts as not merged.
- When the stages before the `each` one all run at once (one build stage, say), running
  `nex-host pipe NAME TASK` again from the same repository joins the run that's going
  instead of starting another. Its builder starts in that run, so `nex-host ls` and nex's
  Agents pane show one group, and its PR joins the same line for the same reviewer.
  Such a run stays up for more until you press Enter in it.
- A `pipe` run from an agent (with `$NEX_AGENT_ID` set) shows under that agent, in
  `nex-host ls` and in nex's Agents pane: one card with the agent, and its pipeline's
  stages as steps. Unlike a helper it spawned, the run outlives the agent: it still ends
  only when you press Enter in it.
- `examples/pr-team/` is a full run of this with real Claude agents and GitHub PRs.
- `examples/feature/pipeline.toml` is a general one for any GitHub repository: build a
  feature in a worktree, open a PR, review and merge it, with its agents in full auto. Each
  feature's lead plans it and splits it into parts that touch separate files, then spawns a
  builder per part (`NEX_BUILDER` in the stage's `env`, Sonnet by default), all at once, each with a written spec and a worktree of its
  own; the lead merges their branches, tests the whole and opens one PR. Its
  reviewer checks each PR against the request as asked, runs the build and tests on it
  merged with the base, waits for CI, gets a second review from `/code-review`, and posts
  what it found on the PR. Risky PRs it approves with a `needs-human` label and leaves for
  you to merge.
- `examples/mockups/pipeline.toml` is for design ideas, not code: three designers (`calm`,
  `bold`, `dense`) each write a self-contained `mockups/<slug>-<direction>/index.html` at
  once, with screenshots when Playwright or Chromium is installed, and a `critic` ranks
  them in `mockups/<slug>-review.md`, sending weak ones back up to twice. Its agents may
  write files and run only a few commands, and are refused the rest instead of asked.
  `nex-host pipe mockups "a settings page for a podcast app"`

`nex-host worktree ls` lists the worktrees `--worktree` made. `nex-host worktree prune`
removes the ones no agent is working in, with nothing uncommitted, whose branch is merged
(or deleted upstream, as `gh pr merge --delete-branch` leaves it), and their branches.
`--all` skips the merged check; `--dry-run` only says what would go.

## symdex

[`symdex`](https://github.com/jramirez-codes/symdex) is a code-intelligence MCP server, a separate program that nex-host knows only by
its command line. When an executable `symdex` is on the `PATH` an agent runs with, every
Claude Code or Codex agent nex-host starts (`spawn`, `run`, `launch`, the shim, pipelines) gets
it as an MCP server named `symdex`. Your own MCP servers stay:

- **Claude Code** gets `--mcp-config ~/.nex/run/symdex-<hash>.mcp.json`, a file nex-host writes (one per `symdex` binary).
  It adds to the servers in `~/.claude.json`, `.mcp.json` and any `--mcp-config` you passed
  instead of replacing them. When nex-host chose the command line itself (a `spawn` without
  `-- CMD`), the agent also gets `--allowedTools mcp__symdex`, so the tools don't stop at a
  permission prompt.
- **Codex** gets `-c mcp_servers.symdex.command="…"` and
  `-c mcp_servers.symdex.args=["serve"]`, which merge into the servers in your
  `config.toml`.

symdex isn't added for OpenCode: it has no option for an MCP server on its command line.

Without `symdex` on the `PATH`, nothing changes. The agents' manual (`nex-host skill`)
tells them that when they have its tools, such as `get_file_summary`, `get_symbol_source`,
`search_symbols` and `find_usages`, to prefer them to reading whole files.

`nex-host savings [--json]` shows its token-savings dashboard (it runs `symdex savings`).
Without symdex installed, it exits with status 1 and prints:

```text
nex-host: symdex isn't installed (no `symdex` on PATH); install it to see its token savings
```

## Building

```sh
cargo build -p nex-host --release                                      # this machine
cargo build -p nex-host --release --target x86_64-unknown-linux-musl   # a static Linux binary
```

Its version is kept equal to nex's. nex reinstalls the helper on a host whenever the two
differ.

A daemon started before an update keeps running the old code, and it can't simply be
restarted: it owns the agents' terminals. So:

- Every command that may start the daemon first asks the running one its version
  (`{"op":"version"}`; one from before that request answers `bad request`, which counts as
  older). If it's older than the command and none of its agents is running, the command ends
  it and starts the new one. If agents are running, it's kept, and the command says so on
  stderr. A newer daemon is never replaced.
- The daemon checks its own program file when an agent ends and while nothing runs. Once a
  newer version is installed there (or the file is gone) and none of its agents is running
  (exited ones don't count; sleeping ones do, see [Sleeping](#sleeping)), it stops listening and exits; a `launch` or `spawn` that reaches
  it meanwhile is told `nex-host is restarting`, and the client asks the new daemon instead.
  Exited sessions and their unread mail go with it (the mail stays in `run/mail/`).
- `watch` against an older daemon adds `"daemon_version"` to each line, and nex's Agents pane
  shows "nex-host update pending" for that host until the daemon hands over.

Releases build it for `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`,
`aarch64-apple-darwin` and `x86_64-apple-darwin`, and every nex package carries all four as
`nex-host-<target>`. They go in `share/nex/host/` (tarball and .deb) or
`nex.app/Contents/Resources/host/`. nex picks the one matching the host's `uname -sm`, and looks
in `$NEX_HOST_DIR` first. To install nex from source with them, build each into
`target/host/nex-host-<target>` before running `./install.sh`.

## Limits

- Linux and macOS hosts only.
- On hosts where systemd-logind has `KillUserProcesses=yes`, logging out ends everything you
  started, the daemon included. Run `loginctl enable-linger` once to keep it alive.
- Agents end when the server reboots.
